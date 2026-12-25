use crate::util;
use smooth_core::nightlight::{is_on, switched};
use windows::Win32::System::Registry::HKEY_CURRENT_USER;

const PATH: &str = r"Software\Microsoft\Windows\CurrentVersion\CloudStore\Store\DefaultAccount\Current\default$windows.data.bluelightreduction.bluelightreductionstate\windows.data.bluelightreduction.bluelightreductionstate";
const DATA: &str = "Data";

pub fn on() -> Option<bool> {
    is_on(&util::reg_bytes(HKEY_CURRENT_USER, PATH, DATA)?)
}
pub fn set(on: bool) -> bool {
    let new = util::reg_bytes(HKEY_CURRENT_USER, PATH, DATA).and_then(|d| switched(&d, on, util::now() as u64));
    new.is_some_and(|d| util::reg_set_bytes(HKEY_CURRENT_USER, PATH, DATA, &d).is_ok())
}
