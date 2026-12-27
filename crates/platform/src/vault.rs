use smooth_core::mail::Secret;
use smooth_core::APP;
use windows::core::*;
use windows::Win32::Security::Credentials::*;

fn target(kind: &str, name: &str) -> HSTRING {
    HSTRING::from(format!("{APP}/{kind}/{name}"))
}

pub fn keep(kind: &str, name: &str, secret: &Secret) -> Result<()> {
    let (target, user) = (target(kind, name), HSTRING::from(name));
    let bytes = secret.reveal().as_bytes();
    let c = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: PWSTR(target.as_ptr() as _),
        CredentialBlobSize: bytes.len() as u32,
        CredentialBlob: bytes.as_ptr() as _,
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        UserName: PWSTR(user.as_ptr() as _),
        ..Default::default()
    };
    unsafe { CredWriteW(&c, 0) }
}

pub fn read(kind: &str, name: &str) -> Option<Secret> {
    unsafe {
        let mut c = std::ptr::null_mut();
        CredReadW(&target(kind, name), CRED_TYPE_GENERIC, None, &mut c).ok()?;
        let (at, n) = ((*c).CredentialBlob, (*c).CredentialBlobSize as usize);
        let secret = if at.is_null() { None } else { Secret::read(std::slice::from_raw_parts(at, n)) };
        CredFree(c as _);
        secret
    }
}

pub fn forget_all(kind: &str) {
    unsafe {
        let (mut n, mut all) = (0, std::ptr::null_mut());
        if CredEnumerateW(&target(kind, "*"), None, &mut n, &mut all).is_err() {
            return;
        }
        for c in std::slice::from_raw_parts(all, n as usize) {
            let _ = CredDeleteW(PCWSTR((**c).TargetName.0), (**c).Type, None);
        }
        CredFree(all as _);
    }
}

pub fn forget(kind: &str, name: &str) {
    unsafe {
        let _ = CredDeleteW(&target(kind, name), CRED_TYPE_GENERIC, None);
    }
}
