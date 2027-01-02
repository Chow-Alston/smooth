use std::ffi::c_void;
use windows::core::*;
use windows::Win32::Foundation::{ERROR_FILE_TOO_LARGE, E_INVALIDARG};
use windows::Win32::Networking::WinHttp::*;

struct Handle(*mut c_void);
impl Handle {
    fn new(p: *mut c_void) -> Result<Handle> {
        if p.is_null() {
            Err(Error::from_thread())
        } else {
            Ok(Handle(p))
        }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

const LIMIT: usize = 8 << 20;

pub fn get(url: &str) -> Result<String> {
    get_up_to(url, LIMIT)
}
pub fn get_up_to(url: &str, limit: usize) -> Result<String> {
    fetch(url, limit, |_| {}).map(|b| String::from_utf8_lossy(&b).into_owned())
}
pub fn missing(e: &Error) -> bool {
    e.code() == status(404)
}
fn status(code: u32) -> HRESULT {
    HRESULT(0x8019_0000u32 as i32 | code as i32)
}

pub fn fetch(url: &str, limit: usize, so_far: impl FnMut(usize)) -> Result<Vec<u8>> {
    fetch_with(url, limit, so_far, None)
}

// Credentials are used only for the fixed subscription endpoint; never follow redirects.
pub fn codex_usage(token: &str, account: Option<&str>) -> Result<String> {
    let valid = |s: &str| !s.is_empty() && s.bytes().all(|b| (33..=126).contains(&b));
    if !valid(token) || account.is_some_and(|a| !valid(a)) {
        return Err(E_INVALIDARG.into());
    }
    let mut headers = format!("Authorization: Bearer {token}\r\nAccept: application/json\r\n");
    if let Some(id) = account {
        headers.push_str(&format!("ChatGPT-Account-Id: {id}\r\n"));
    }
    fetch_with("https://chatgpt.com/backend-api/wham/usage", 1 << 20, |_| {}, Some(&headers)).map(|b| String::from_utf8_lossy(&b).into_owned())
}

fn fetch_with(url: &str, limit: usize, so_far: impl FnMut(usize), headers: Option<&str>) -> Result<Vec<u8>> {
    let reply = request(url, limit, so_far, headers, None)?;
    if reply.code != 200 {
        return Err(Error::new(status(reply.code), format!("HTTP {}", reply.code)));
    }
    Ok(reply.body)
}

pub struct GithubReply {
    pub code: u32,
    pub body: Vec<u8>,
    pub etag: Option<String>,
    pub remaining: Option<u64>,
    pub limit: Option<u64>,
    pub reset: Option<u64>,
    pub retry_after: Option<u64>,
}

fn header(r: *mut c_void, name: &str) -> Option<String> {
    let mut buf = [0u16; 256];
    let mut n = (buf.len() * 2) as u32;
    unsafe { WinHttpQueryHeaders(r, WINHTTP_QUERY_CUSTOM, &HSTRING::from(name), Some(buf.as_mut_ptr().cast()), &mut n, std::ptr::null_mut()).ok()? };
    Some(String::from_utf16_lossy(&buf[..(n as usize / 2).min(buf.len())]).trim_matches('\0').trim().to_owned())
}

pub fn github_request(endpoint: &str, body: Option<&str>, token: Option<&str>, etag: Option<&str>) -> Result<GithubReply> {
    let url = match endpoint {
        "device" => "https://github.com/login/device/code".to_owned(),
        "token" => "https://github.com/login/oauth/access_token".to_owned(),
        "user" => "https://api.github.com/user".to_owned(),
        "release" => format!("https://api.github.com/repos/{}/releases?per_page=20", smooth_core::release::REPO),
        _ => return Err(E_INVALIDARG.into()),
    };
    let mut headers = String::from("Accept: application/json\r\n");
    if body.is_some() {
        if !matches!(endpoint, "device" | "token") {
            return Err(E_INVALIDARG.into());
        }
        headers.push_str("Content-Type: application/x-www-form-urlencoded\r\n");
    }
    if let Some(t) = token {
        if !matches!(endpoint, "user" | "release") || t.is_empty() || !t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') {
            return Err(E_INVALIDARG.into());
        }
        headers.push_str(&format!("Authorization: Bearer {t}\r\n"));
    }
    if let Some(e) = etag.filter(|e| endpoint == "release" && e.bytes().all(|b| (32..=126).contains(&b))) {
        headers.push_str(&format!("If-None-Match: {e}\r\n"));
    }
    request(&url, LIMIT, |_| {}, Some(&headers), body.map(str::as_bytes))
}

fn request(url: &str, limit: usize, mut so_far: impl FnMut(usize), headers: Option<&str>, body: Option<&[u8]>) -> Result<GithubReply> {
    unsafe {
        let wide: Vec<u16> = url.encode_utf16().collect();
        if wide.is_empty() {
            return Err(E_INVALIDARG.into());
        }
        let mut u = URL_COMPONENTS { dwStructSize: size_of::<URL_COMPONENTS>() as u32, dwHostNameLength: u32::MAX, dwUrlPathLength: u32::MAX, ..Default::default() };
        WinHttpCrackUrl(&wide, 0, &mut u)?;
        if u.nScheme != WINHTTP_INTERNET_SCHEME_HTTPS {
            return Err(E_INVALIDARG.into());
        }
        let host = HSTRING::from_wide(std::slice::from_raw_parts(u.lpszHostName.0, u.dwHostNameLength as usize));
        let after = u.lpszHostName.0.offset_from(wide.as_ptr()) as usize + u.dwHostNameLength as usize;
        let path = HSTRING::from_wide(&request_path(&wide[after..]));
        let agent = HSTRING::from(if url == "https://chatgpt.com/backend-api/wham/usage" { "codex-cli/Smooth" } else { concat!("Smooth/", env!("CARGO_PKG_VERSION")) });
        let s = Handle::new(WinHttpOpen(&agent, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None, None, 0))?;
        WinHttpSetTimeouts(s.0, 5000, 5000, 5000, 10000)?;
        let c = Handle::new(WinHttpConnect(s.0, &host, u.nPort, 0))?;
        let r = Handle::new(WinHttpOpenRequest(c.0, if body.is_some() { w!("POST") } else { w!("GET") }, &path, None, None, std::ptr::null(), WINHTTP_FLAG_SECURE))?;
        let wide_headers: Option<Vec<u16>> = headers.map(|h| h.encode_utf16().collect());
        if headers.is_some() {
            let policy = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
            WinHttpSetOption(Some(r.0), WINHTTP_OPTION_REDIRECT_POLICY, Some(&policy.to_ne_bytes()))?;
        }
        let len = body.map_or(0, |b| b.len() as u32);
        WinHttpSendRequest(r.0, wide_headers.as_deref(), body.map(|b| b.as_ptr().cast()), len, len, 0)?;
        WinHttpReceiveResponse(r.0, std::ptr::null_mut())?;
        let (mut code, mut n) = (0u32, 4u32);
        WinHttpQueryHeaders(r.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, None, Some(&mut code as *mut _ as _), &mut n, std::ptr::null_mut())?;
        let mut out = vec![];
        let mut b = [0u8; 16384];
        loop {
            let mut n = 0;
            WinHttpReadData(r.0, b.as_mut_ptr() as _, b.len() as u32, &mut n)?;
            if n == 0 {
                break;
            }
            if out.len() + n as usize > limit {
                return Err(ERROR_FILE_TOO_LARGE.into());
            }
            out.extend_from_slice(&b[..n as usize]);
            so_far(out.len());
        }
        let number = |name: &str| header(r.0, name).and_then(|v| v.parse().ok());
        Ok(GithubReply {
            code,
            body: out,
            etag: header(r.0, "ETag"),
            remaining: number("X-RateLimit-Remaining"),
            limit: number("X-RateLimit-Limit"),
            reset: number("X-RateLimit-Reset"),
            retry_after: number("Retry-After"),
        })
    }
}

fn request_path(rest: &[u16]) -> Vec<u16> {
    let rest = rest.strip_prefix(&[b':' as u16]).map_or(rest, |r| {
        let n = r.iter().take_while(|c| (b'0' as u16..=b'9' as u16).contains(c)).count();
        &r[n..]
    });
    let rest = &rest[..rest.iter().position(|c| *c == b'#' as u16).unwrap_or(rest.len())];
    let mut out = vec![];
    if rest.first() != Some(&(b'/' as u16)) {
        out.push(b'/' as u16);
    }
    out.extend_from_slice(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn path(s: &str) -> String {
        String::from_utf16(&request_path(&s.encode_utf16().collect::<Vec<_>>())).unwrap()
    }
    #[test]
    fn a_missing_path_is_the_root() {
        assert_eq!(path(""), "/");
        assert_eq!(path("?ics=1"), "/?ics=1");
        assert_eq!(path(":8443"), "/");
        assert_eq!(path(":8443?x=1#f"), "/?x=1");
    }
    #[test]
    fn paths_stay_and_fragments_go() {
        assert_eq!(path("/a/b?x=1#frag"), "/a/b?x=1");
        assert_eq!(path(":443/cal.ics#top"), "/cal.ics");
    }
    #[test]
    fn only_https_is_fetched() {
        assert!(fetch("http://example.com/a", 10, |_| {}).is_err());
        assert!(fetch("", 10, |_| {}).is_err());
    }
}
