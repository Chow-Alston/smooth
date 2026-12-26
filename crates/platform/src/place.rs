use crate::util::{reg_text, reg_u32};
use windows::core::h;
use windows::Devices::Geolocation::{GeolocationAccessStatus, Geolocator};
use windows::Foundation::TimeSpan;
use windows::Security::Authorization::AppCapabilityAccess::{AppCapability, AppCapabilityAccessStatus};
use windows::Win32::Foundation::E_ACCESSDENIED;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};

const FRESH: i64 = 10 * 60;
const PATIENCE: i64 = 20;
const POLICY: &str = r"Software\Policies\Microsoft\Windows\LocationAndSensors";
const SWITCH: &str = r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\location";
const DESKTOP: &str = r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\location\NonPackaged";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fix {
    Here { lat: f64, lon: f64, metres: f64 },
    Off,
    Locked,
    Refused,
    Unknown,
}

fn judge(policies: [Option<u32>; 2], switches: [Option<String>; 3]) -> Option<Fix> {
    if policies.contains(&Some(1)) {
        return Some(Fix::Locked);
    }
    switches.iter().flatten().any(|v| v.eq_ignore_ascii_case("deny")).then_some(Fix::Off)
}

pub fn closed() -> Option<Fix> {
    let (pc, user) = (HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER);
    let policies = [pc, user].map(|k| reg_u32(k, POLICY, "DisableLocation"));
    judge(policies, [(pc, SWITCH), (user, SWITCH), (user, DESKTOP)].map(|(k, p)| reg_text(k, p, "Value")))
}
fn unasked() -> bool {
    AppCapability::Create(h!("location")).and_then(|c| c.CheckAccess()) == Ok(AppCapabilityAccessStatus::UserPromptRequired)
}

pub fn find(ask: bool) -> Fix {
    let shut = closed();
    if shut == Some(Fix::Locked) {
        return Fix::Locked;
    }
    if !ask && (shut.is_some() || unasked()) {
        return Fix::Off;
    }
    if ask && Geolocator::RequestAccessAsync().and_then(|a| a.join()) == Ok(GeolocationAccessStatus::Denied) {
        return closed().unwrap_or(Fix::Refused);
    }
    let seconds = |s: i64| TimeSpan { Duration: s * 10_000_000 };
    let ask = || {
        let c = Geolocator::new()?.GetGeopositionAsyncWithAgeAndTimeout(seconds(FRESH), seconds(PATIENCE))?.join()?.Coordinate()?;
        let p = c.Point()?.Position()?;
        windows::core::Result::Ok(Fix::Here { lat: p.Latitude, lon: p.Longitude, metres: c.Accuracy()? })
    };
    ask().unwrap_or_else(|e| if e.code() == E_ACCESSDENIED { Fix::Refused } else { Fix::Unknown })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn windows_is_not_asked_while_a_switch_is_off() {
        let on = || Some("Allow".to_string());
        let off = || Some("Deny".to_string());
        assert_eq!(judge([None, None], [on(), on(), on()]), None);
        assert_eq!(judge([Some(0), None], [None, None, None]), None);
        assert_eq!(judge([None, None], [on(), off(), on()]), Some(Fix::Off));
        assert_eq!(judge([None, None], [on(), on(), off()]), Some(Fix::Off));
        assert_eq!(judge([Some(1), None], [off(), off(), on()]), Some(Fix::Locked));
        assert_eq!(judge([None, Some(1)], [on(), on(), on()]), Some(Fix::Locked));
    }
}
