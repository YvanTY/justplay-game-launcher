//! Hides the real controllers from every other app while the setting is on, so games, Steam
//! and Windows see only the launcher's virtual Xbox twins (no double input, no Steam chords or
//! Guide button from the real pad). Uses the HidHide driver's control device: a list of hidden
//! devices (blacklist), a list of programs that still see them (whitelist: the launcher itself)
//! and an on/off switch.
//!
//! HidHide only stops a program from opening a device: one that opened it before (Steam, at
//! the controller's connection) keeps it. So a controller stays hidden across launcher restarts
//! and reboots while the setting is on, and is shown again only when it is turned off. What the
//! launcher hid is written down, so turning the setting off later shows exactly those again.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use windows_sys::Win32::Foundation::{CloseHandle, GENERIC_READ, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    OPEN_EXISTING,
};
use windows_sys::Win32::System::IO::DeviceIoControl;

/// CTL_CODE(32769, function, METHOD_BUFFERED, FILE_READ_DATA), from HidHideIoctlContract.h.
const fn ioctl(function: u32) -> u32 {
    (32769 << 16) | (1 << 14) | (function << 2)
}
const GET_WHITELIST: u32 = ioctl(2048);
const SET_WHITELIST: u32 = ioctl(2049);
const GET_BLACKLIST: u32 = ioctl(2050);
const SET_BLACKLIST: u32 = ioctl(2051);
const GET_ACTIVE: u32 = ioctl(2052);
const SET_ACTIVE: u32 = ioctl(2053);

/// Device instance ids the launcher hid, and whether it had to switch hiding on.
static HIDDEN: Mutex<Hidden> = Mutex::new(Hidden {
    ids: BTreeSet::new(),
    switched_on: false,
});

struct Hidden {
    ids: BTreeSet<String>,
    switched_on: bool,
}

struct Control(HANDLE);

impl Drop for Control {
    fn drop(&mut self) {
        // SAFETY: the handle came from CreateFileW and is closed once.
        unsafe { CloseHandle(self.0) };
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn open() -> Result<Control, String> {
    let name = wide(r"\\.\HidHide");
    // SAFETY: `name` is NUL-terminated and outlives the call.
    let handle = unsafe {
        CreateFileW(
            name.as_ptr(),
            GENERIC_READ,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            std::ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(format!(
            "HidHide is not installed (error {})",
            std::io::Error::last_os_error()
        ));
    }
    Ok(Control(handle))
}

/// True when the HidHide driver answers.
pub fn installed() -> bool {
    open().is_ok()
}

impl Control {
    fn call(&self, code: u32, input: &[u8], output: &mut [u8]) -> Result<usize, String> {
        let mut returned = 0u32;
        // SAFETY: both buffers are valid for the lengths passed; the call is synchronous.
        let ok = unsafe {
            DeviceIoControl(
                self.0,
                code,
                if input.is_empty() { std::ptr::null() } else { input.as_ptr().cast() },
                input.len() as u32,
                if output.is_empty() { std::ptr::null_mut() } else { output.as_mut_ptr().cast() },
                output.len() as u32,
                &mut returned,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err(format!("HidHide refused a request: {}", std::io::Error::last_os_error()));
        }
        Ok(returned as usize)
    }

    fn get_list(&self, code: u32) -> Result<Vec<String>, String> {
        // The first call reports the size needed, the second fills it.
        let needed = self.call(code, &[], &mut [])?;
        let mut buffer = vec![0u8; needed.max(2)];
        let got = self.call(code, &[], &mut buffer)?;
        let units: Vec<u16> = buffer[..got.min(buffer.len())]
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        Ok(from_multi_string(&units))
    }

    fn set_list(&self, code: u32, items: &[String]) -> Result<(), String> {
        let bytes: Vec<u8> = to_multi_string(items)
            .into_iter()
            .flat_map(u16::to_le_bytes)
            .collect();
        self.call(code, &bytes, &mut []).map(|_| ())
    }

    fn active(&self) -> Result<bool, String> {
        let mut flag = [0u8; 1];
        self.call(GET_ACTIVE, &[], &mut flag)?;
        Ok(flag[0] != 0)
    }

    fn set_active(&self, on: bool) -> Result<(), String> {
        self.call(SET_ACTIVE, &[on as u8], &mut []).map(|_| ())
    }
}

/// A REG_MULTI_SZ: strings each ending in NUL, then one more NUL.
fn to_multi_string(items: &[String]) -> Vec<u16> {
    let mut units: Vec<u16> = items
        .iter()
        .flat_map(|item| item.encode_utf16().chain([0]))
        .collect();
    units.push(0);
    if items.is_empty() {
        units.push(0);
    }
    units
}

fn from_multi_string(units: &[u16]) -> Vec<String> {
    units
        .split(|&unit| unit == 0)
        .filter(|item| !item.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

/// The launcher's exe as HidHide names programs: `\Device\HarddiskVolumeN\path\to.exe`.
fn full_image_name(exe: &Path) -> Option<String> {
    use windows_sys::Win32::Storage::FileSystem::{
        GetVolumeNameForVolumeMountPointW, GetVolumePathNameW, QueryDosDeviceW,
    };
    let path = exe.to_string_lossy().to_string();
    let wide_path = wide(&path);
    let mut mount = [0u16; 260];
    let mut volume = [0u16; 64];
    let mut device = [0u16; 260];
    // SAFETY: every buffer is valid for the length passed and NUL-terminated on success.
    unsafe {
        if GetVolumePathNameW(wide_path.as_ptr(), mount.as_mut_ptr(), mount.len() as u32) == 0 {
            return None;
        }
        if GetVolumeNameForVolumeMountPointW(mount.as_ptr(), volume.as_mut_ptr(), volume.len() as u32)
            == 0
        {
            return None;
        }
    }
    let text = |buffer: &[u16]| {
        let end = buffer.iter().position(|&u| u == 0).unwrap_or(buffer.len());
        String::from_utf16_lossy(&buffer[..end])
    };
    let mount = text(&mount);
    // "\\?\Volume{guid}\" → "Volume{guid}" for QueryDosDevice.
    let volume = text(&volume);
    let volume = volume.trim_start_matches(r"\\?\").trim_end_matches('\\');
    let wide_volume = wide(volume);
    // SAFETY: as above.
    if unsafe { QueryDosDeviceW(wide_volume.as_ptr(), device.as_mut_ptr(), device.len() as u32) }
        == 0
    {
        return None;
    }
    let rest = path.get(mount.len()..)?;
    Some(format!("{}\\{rest}", text(&device)))
}

/// The device instance id (what HidHide hides) of a HID device path such as
/// `\\?\HID#VID_054C&PID_0CE6&MI_03#7&2d2e&0&0000#{4d1e55b2-...}`.
pub fn instance_id(device_path: &str) -> Option<String> {
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
        CM_Get_Device_Interface_PropertyW, CR_SUCCESS,
    };
    use windows_sys::Win32::Devices::Properties::{DEVPKEY_Device_InstanceId, DEVPROPTYPE};
    if !device_path.to_ascii_uppercase().starts_with(r"\\?\HID") {
        return None;
    }
    let path = wide(device_path);
    let mut kind: DEVPROPTYPE = 0;
    let mut buffer = [0u16; 512];
    let mut size = std::mem::size_of_val(&buffer) as u32;
    // SAFETY: `path` is NUL-terminated; the buffer is valid for `size` bytes.
    let result = unsafe {
        CM_Get_Device_Interface_PropertyW(
            path.as_ptr(),
            &DEVPKEY_Device_InstanceId,
            &mut kind,
            buffer.as_mut_ptr().cast(),
            &mut size,
            0,
        )
    };
    if result != CR_SUCCESS {
        return None;
    }
    let end = buffer.iter().position(|&u| u == 0).unwrap_or(buffer.len());
    Some(String::from_utf16_lossy(&buffer[..end])).filter(|id| !id.is_empty())
}

fn record_path() -> PathBuf {
    crate::config::data_dir().join("hidden-controllers.txt")
}

fn write_record(hidden: &Hidden) {
    let path = record_path();
    if hidden.ids.is_empty() && !hidden.switched_on {
        let _ = std::fs::remove_file(path);
        return;
    }
    let mut text: String = hidden.ids.iter().map(|id| format!("{id}\n")).collect();
    if hidden.switched_on {
        text.push_str("*switched-on\n");
    }
    if let Err(e) = std::fs::write(&path, text) {
        crate::diag::log(&format!("could not note the hidden controllers: {e}"));
    }
}

/// Takes over what an earlier run hid (the setting is still on): it stays hidden.
pub fn keep_hidden() {
    let Ok(text) = std::fs::read_to_string(record_path()) else {
        return;
    };
    let mut hidden = HIDDEN.lock().unwrap_or_else(|e| e.into_inner());
    for line in text.lines().filter(|line| !line.is_empty()) {
        if line == "*switched-on" {
            hidden.switched_on = true;
        } else if !line.starts_with('*') {
            hidden.ids.insert(line.to_string());
        }
    }
}

/// Hides the device from every program but the launcher. True when it wasn't hidden before
/// (programs that already have it open keep it until it reconnects).
pub fn hide(id: &str) -> Result<bool, String> {
    let mut hidden = HIDDEN.lock().unwrap_or_else(|e| e.into_inner());
    let control = open()?;
    if hidden.ids.contains(id)
        && control.active()?
        && control
            .get_list(GET_BLACKLIST)?
            .iter()
            .any(|entry| entry.eq_ignore_ascii_case(id))
    {
        return Ok(false);
    }
    // The launcher must keep seeing the pad it reads, including after a reconnect.
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let me = full_image_name(&exe).ok_or("could not name the launcher for HidHide")?;
    let mut whitelist = control.get_list(GET_WHITELIST)?;
    if !whitelist.iter().any(|entry| entry.eq_ignore_ascii_case(&me)) {
        whitelist.push(me);
        control.set_list(SET_WHITELIST, &whitelist)?;
    }
    // Noted first, so turning the setting off later shows it again whatever happens next.
    hidden.ids.insert(id.to_string());
    let switch_on = !control.active()?;
    hidden.switched_on |= switch_on;
    write_record(&hidden);
    let mut blacklist = control.get_list(GET_BLACKLIST)?;
    if !blacklist.iter().any(|entry| entry.eq_ignore_ascii_case(id)) {
        blacklist.push(id.to_string());
        control.set_list(SET_BLACKLIST, &blacklist)?;
    }
    if switch_on {
        control.set_active(true)?;
    }
    crate::diag::log(&format!("controller hidden from other apps: {id}"));
    Ok(true)
}

/// Shows a device the launcher hid to every program again.
pub fn unhide(id: &str) -> Result<(), String> {
    let mut hidden = HIDDEN.lock().unwrap_or_else(|e| e.into_inner());
    if !hidden.ids.contains(id) {
        return Ok(());
    }
    let control = open()?;
    remove(&control, &[id.to_string()])?;
    hidden.ids.remove(id);
    if hidden.ids.is_empty() && hidden.switched_on {
        control.set_active(false)?;
        hidden.switched_on = false;
    }
    write_record(&hidden);
    crate::diag::log(&format!("controller shown to other apps again: {id}"));
    Ok(())
}

fn remove(control: &Control, ids: &[String]) -> Result<(), String> {
    let blacklist = control.get_list(GET_BLACKLIST)?;
    let kept: Vec<String> = blacklist
        .iter()
        .filter(|entry| !ids.iter().any(|id| id.eq_ignore_ascii_case(entry)))
        .cloned()
        .collect();
    if kept.len() != blacklist.len() {
        control.set_list(SET_BLACKLIST, &kept)?;
    }
    Ok(())
}

/// Shows every controller the launcher hid again: when the setting is turned off, and at start
/// when it is off (whatever an older launcher left hidden).
pub fn unhide_all() {
    let mut hidden = HIDDEN.lock().unwrap_or_else(|e| e.into_inner());
    let path = record_path();
    let Ok(text) = std::fs::read_to_string(&path) else {
        return;
    };
    let ids: Vec<String> = text
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('*'))
        .map(str::to_string)
        .collect();
    let switched_on = text.lines().any(|line| line == "*switched-on");
    let Ok(control) = open() else {
        // Without the driver nothing is hidden any more.
        let _ = std::fs::remove_file(path);
        return;
    };
    let done = remove(&control, &ids).and_then(|()| {
        if switched_on {
            control.set_active(false)
        } else {
            Ok(())
        }
    });
    match done {
        Ok(()) => {
            hidden.ids.clear();
            hidden.switched_on = false;
            let _ = std::fs::remove_file(path);
            if !ids.is_empty() {
                crate::diag::log(&format!("controllers shown to other apps again: {ids:?}"));
            }
        }
        Err(e) => crate::diag::log(&format!("could not show the hidden controllers again: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_codes_match_hidhide() {
        // CTL_CODE(32769, 2048, METHOD_BUFFERED, FILE_READ_DATA)
        assert_eq!(GET_WHITELIST, 0x8001_6000);
        assert_eq!(SET_BLACKLIST, 0x8001_600C);
        assert_eq!(SET_ACTIVE, 0x8001_6014);
    }

    #[test]
    fn multi_strings_round_trip() {
        let items = vec![r"HID\VID_054C&PID_0CE6\7&1".to_string(), "b".to_string()];
        let units = to_multi_string(&items);
        assert_eq!(units.iter().rev().take(2).collect::<Vec<_>>(), [&0, &0]);
        assert_eq!(from_multi_string(&units), items);
        assert_eq!(from_multi_string(&to_multi_string(&[])), Vec::<String>::new());
    }

    #[test]
    fn programs_are_named_by_their_volume_device() {
        let exe = std::env::current_exe().unwrap();
        let name = full_image_name(&exe).expect("a device name");
        assert!(name.starts_with(r"\Device\"), "{name}");
        assert!(name.to_lowercase().ends_with(".exe"), "{name}");
    }

    #[test]
    fn only_hid_paths_have_instance_ids() {
        assert_eq!(instance_id("XInput#0"), None);
    }
}
