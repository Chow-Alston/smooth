use serde_json::Value;
use smooth_core::mail::Secret;
use smooth_platform::{util, vault, web};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const CLIENT: &str = "Ov23limObvgYaUscUxS1";
const VERIFY: &str = "https://github.com/login/device";
const KIND: &str = "github-connect";
const NAME: &str = "oauth";

#[derive(Default)]
struct State {
    generation: u64,
    running: bool,
    message: String,
    quota: Option<(u64, u64, u64)>,
    blocked: u64,
    etag: Option<String>,
    release: Option<String>,
}
static STATE: Mutex<Option<State>> = Mutex::new(None);

fn state<T>(f: impl FnOnce(&mut State) -> T) -> T {
    f(STATE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default())
}
fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}
fn valid(s: &str) -> bool {
    !s.is_empty() && s.len() <= 2048 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}
fn credential() -> Option<(String, Secret)> {
    let stored = vault::recall(KIND, NAME)?;
    let value: Value = serde_json::from_str(stored.reveal()).ok()?;
    let token = value["token"].as_str().filter(|s| valid(s))?;
    Some((value["login"].as_str()?.to_owned(), Secret::read(token.as_bytes())?))
}
fn record(s: &mut State, r: &web::GithubReply) {
    if let (Some(left), Some(limit), Some(reset)) = (r.remaining, r.limit, r.reset) {
        s.quota = Some((left, limit, reset));
        if left == 0 {
            s.blocked = reset;
        }
    }
    if matches!(r.code, 403 | 429) {
        if let Some(wait) = r.retry_after.or_else(|| (r.code == 429).then_some(60)) {
            s.blocked = s.blocked.max(now().saturating_add(wait.max(1)));
        }
    }
}
pub fn description() -> String {
    state(|s| {
        let name = credential().map_or_else(|| "Anonymous".into(), |(login, _)| login);
        let quota = s.quota.map(|(left, limit, reset)| format!(" · {left}/{limit}, reset in {} min", reset.saturating_sub(now()).div_ceil(60))).unwrap_or_default();
        if s.message.is_empty() {
            format!("{name}{quota}")
        } else {
            format!("{}{quota}", s.message)
        }
    })
}
pub fn button() -> &'static str {
    if state(|s| s.running) {
        "Cancel"
    } else if credential().is_some() {
        "Sign out"
    } else {
        "Sign in"
    }
}
pub fn click() {
    let start = state(|s| {
        s.generation = s.generation.wrapping_add(1);
        if s.running {
            s.running = false;
            s.message = "Authorization cancelled".into();
            return None;
        }
        if credential().is_some() {
            vault::forget(KIND, NAME);
            s.message = if credential().is_some() { "Credential deletion failed".into() } else { String::new() };
            s.quota = None;
            s.etag = None;
            s.release = None;
            s.blocked = 0;
            return None;
        }
        s.running = true;
        s.message = "Requesting GitHub authorization…".into();
        Some(s.generation)
    });
    if let Some(generation) = start {
        util::thread("github-connect", move || {
            if let Err(e) = authorize(generation) {
                state(|s| {
                    if s.generation == generation {
                        s.running = false;
                        s.message = e;
                    }
                });
            }
        });
    }
}
fn active(generation: u64) -> bool {
    state(|s| s.running && s.generation == generation)
}
fn json(r: &web::GithubReply) -> Result<Value, String> {
    serde_json::from_slice(&r.body).map_err(|_| "Invalid GitHub response".into())
}
fn call(endpoint: &str, body: Option<&str>, token: Option<&str>) -> Result<web::GithubReply, String> {
    web::github_request(endpoint, body, token, None).map_err(|_| "GitHub connection failed".into())
}
fn authorize(generation: u64) -> Result<(), String> {
    let r = call("device", Some(&format!("client_id={CLIENT}")), None)?;
    let data = json(&r)?;
    if r.code != 200 || data["verification_uri"].as_str() != Some(VERIFY) {
        return Err("GitHub device authorization unavailable".into());
    }
    let device = data["device_code"].as_str().filter(|s| valid(s)).ok_or("Missing device code")?;
    let code = data["user_code"].as_str().filter(|s| valid(s)).ok_or("Missing user code")?;
    let deadline = Instant::now() + Duration::from_secs(data["expires_in"].as_u64().unwrap_or(900).min(1800));
    let mut interval = data["interval"].as_u64().unwrap_or(5).max(5);
    if !state(|s| {
        if s.generation != generation || !s.running {
            return false;
        }
        s.message = format!("Enter code {code} at github.com/login/device");
        true
    }) {
        return Ok(());
    }
    util::open(VERIFY);
    while Instant::now() < deadline {
        let next = Instant::now() + Duration::from_secs(interval.min(1800));
        while Instant::now() < next {
            if !active(generation) {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err("Authorization expired".into());
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        let body = format!("client_id={CLIENT}&device_code={device}&grant_type=urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Adevice_code");
        let r = call("token", Some(&body), None)?;
        let value = json(&r)?;
        if let Some(token) = value["access_token"].as_str().filter(|s| valid(s)) {
            let r = call("user", None, Some(token))?;
            let user = json(&r)?;
            let login = user["login"].as_str().filter(|s| valid(s)).ok_or("Missing GitHub identity")?;
            if r.code != 200 {
                return Err("GitHub identity verification failed".into());
            }
            let secret = Secret::read(serde_json::json!({"login":login,"token":token}).to_string().as_bytes()).ok_or("Invalid credential")?;
            return state(|s| {
                if s.generation != generation || !s.running {
                    return Ok(());
                }
                vault::keep(KIND, NAME, &secret).map_err(|_| "Windows Credential Manager failed".to_owned())?;
                s.running = false;
                s.message.clear();
                s.etag = None;
                s.release = None;
                s.blocked = 0;
                record(s, &r);
                Ok(())
            });
        }
        match value["error"].as_str() {
            Some("authorization_pending") => {}
            Some("slow_down") => interval = interval.saturating_add(5).max(value["interval"].as_u64().unwrap_or(0)),
            Some("access_denied") => return Err("Authorization denied".into()),
            Some("expired_token") => return Err("Authorization expired".into()),
            _ if r.code == 429 => interval = interval.saturating_add(5),
            _ => return Err("GitHub authorization failed".into()),
        }
    }
    Err("Authorization expired".into())
}
pub fn release() -> Result<Option<String>, String> {
    let (generation, etag, blocked) = state(|s| (s.generation, s.etag.clone(), s.blocked));
    if blocked > now() {
        return Err("GitHub rate limit; retry after reset".into());
    }
    let token = credential().map(|(_, secret)| secret);
    let r = web::github_request("release", None, token.as_ref().map(Secret::reveal), etag.as_deref()).map_err(|_| "GitHub release check failed")?;
    state(|s| {
        if generation != s.generation {
            return Err("GitHub connection changed".into());
        }
        record(s, &r);
        match r.code {
            200 => {
                let body = String::from_utf8(r.body).map_err(|_| "Invalid release response")?;
                s.etag = r.etag;
                s.release = Some(body.clone());
                Ok(Some(body))
            }
            304 => Ok(s.release.clone()),
            404 => Ok(None),
            401 => {
                s.message = "GitHub authorization expired; sign out and reconnect".into();
                Err(s.message.clone())
            }
            403 | 429 => {
                s.message = if s.blocked > now() { "GitHub rate limited".into() } else { "GitHub access denied".into() };
                Err(s.message.clone())
            }
            _ => Err(format!("GitHub HTTP {}", r.code)),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_header_injection() {
        assert!(valid("gho_example"));
        assert!(!valid("token\r\nHeader"));
        assert!(!valid(""));
    }
}
