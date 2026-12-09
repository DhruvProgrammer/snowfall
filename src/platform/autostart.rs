//! "Start with Windows" via the per-user Run key.

use std::os::windows::ffi::OsStrExt;
use std::ptr;

use super::wide;
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SZ,
};

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE_NAME: &str = "Snowfall";

fn open_key(access: u32, create: bool) -> Option<HKEY> {
    let mut key: HKEY = ptr::null_mut();
    let subkey = wide(RUN_KEY);
    let status = unsafe {
        if create {
            let mut disposition = 0u32;
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                subkey.as_ptr(),
                0,
                ptr::null(),
                0,
                access,
                ptr::null(),
                &mut key,
                &mut disposition,
            )
        } else {
            RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, access, &mut key)
        }
    };
    if status == 0 {
        Some(key)
    } else {
        None
    }
}

/// The command line that should run at login: the quoted exe path as UTF-16
/// (wide chars are preserved exactly, even for non-Unicode paths).
fn launch_command() -> Option<Vec<u16>> {
    let exe = std::env::current_exe().ok()?;
    let mut cmd = vec![b'"' as u16];
    cmd.extend(exe.as_os_str().encode_wide());
    cmd.push(b'"' as u16);
    cmd.push(0);
    Some(cmd)
}

/// Is Snowfall registered to start with Windows?
pub fn is_enabled() -> bool {
    let Some(key) = open_key(KEY_QUERY_VALUE, false) else {
        return false;
    };
    let name = wide(VALUE_NAME);
    let mut ty = 0u32;
    let mut len = 0u32;
    // First ask for the required buffer size.
    let status = unsafe {
        RegQueryValueExW(
            key,
            name.as_ptr(),
            ptr::null(),
            &mut ty,
            ptr::null_mut(),
            &mut len,
        )
    };
    if status != 0 || ty != REG_SZ || len == 0 || len > 64 * 1024 {
        unsafe { RegCloseKey(key) };
        return false;
    }
    let mut buf = vec![0u8; len as usize];
    let status = unsafe {
        RegQueryValueExW(
            key,
            name.as_ptr(),
            ptr::null(),
            &mut ty,
            buf.as_mut_ptr(),
            &mut len,
        )
    };
    unsafe { RegCloseKey(key) };
    if status != 0 || ty != REG_SZ {
        return false;
    }
    let existing: Vec<u16> = buf[..len as usize]
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let existing = existing
        .iter()
        .copied()
        .take_while(|&c| c != 0)
        .collect::<Vec<u16>>();
    match launch_command() {
        Some(mut expected) => {
            expected.pop(); // drop the terminator
            existing == expected
        }
        None => false,
    }
}

/// Add or remove the Run entry. Returns true on success.
pub fn set_enabled(on: bool) -> bool {
    if on {
        let Some(cmd) = launch_command() else {
            return false;
        };
        let Some(key) = open_key(KEY_SET_VALUE, true) else {
            return false;
        };
        let status = unsafe {
            RegSetValueExW(
                key,
                wide(VALUE_NAME).as_ptr(),
                0,
                REG_SZ,
                cmd.as_ptr() as *const u8,
                (cmd.len() * 2) as u32,
            )
        };
        unsafe { RegCloseKey(key) };
        status == 0
    } else {
        let Some(key) = open_key(KEY_SET_VALUE, false) else {
            // Nothing to delete if the key does not exist.
            return true;
        };
        let status = unsafe { RegDeleteValueW(key, wide(VALUE_NAME).as_ptr()) };
        unsafe { RegCloseKey(key) };
        status == 0 || status == 2 // 2 = ERROR_FILE_NOT_FOUND, already gone
    }
}
