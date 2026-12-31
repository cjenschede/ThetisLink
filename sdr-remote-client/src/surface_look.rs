// SPDX-License-Identifier: GPL-2.0-or-later
//! When the bus is searched for control surfaces, and for the board of a Morse paddle. A search
//! opens every HID device and asks it for its names over USB, and that breaks off a write to a
//! panel that happens to be going on. So the list the operating system keeps itself, which asks
//! the devices nothing, is compared first, and the bus is searched only when something changed or
//! a device is still missing.

/// The rounds that search after the list changed, the first of them 0: a panel just put on may not
/// answer the first time, and a search leaves out what it could not open, without a word.
const ROUNDS_AFTER_A_CHANGE: [u32; 5] = [0, 1, 2, 10, 30];
/// A panel that does not open (another program has it) is tried this many rounds in a row, and then
/// once in as many.
const ROUNDS_FOR_A_MISSING: u32 = 10;

/// The HID devices as the operating system lists them; `None` where it cannot be asked without
/// asking the devices.
pub type DeviceList = Option<String>;

/// Whether the list has a device of this vendor and product, in the way either system writes it.
pub fn lists(list: &DeviceList, vendor: u16, product: u16) -> bool {
    list.as_ref().is_some_and(|l| {
        let l = l.to_ascii_lowercase();
        l.contains(&format!("vid_{vendor:04x}&pid_{product:04x}")) || l.contains(&format!(":{vendor:04x}:{product:04x}."))
    })
}

#[derive(Default)]
pub struct Looking {
    last: DeviceList,
    /// Rounds since the list changed.
    since: u32,
    missing_for: u32,
}

impl Looking {
    /// Whether this round searches the bus: the first time, at some rounds after the list changed,
    /// always without a list, and while a device that is there is `missing` (not open).
    pub fn now(&mut self, list: DeviceList, missing: bool) -> bool {
        if list.is_none() || list != self.last {
            self.last = list;
            self.since = 0;
            self.missing_for = 0;
        } else {
            self.since = self.since.saturating_add(1);
        }
        self.missing_for = if missing { self.missing_for.saturating_add(1) } else { 0 };
        ROUNDS_AFTER_A_CHANGE.contains(&self.since) || missing && (self.missing_for <= ROUNDS_FOR_A_MISSING || self.missing_for.is_multiple_of(ROUNDS_FOR_A_MISSING))
    }
}

#[cfg(windows)]
pub fn device_list() -> DeviceList {
    use windows::core::{GUID, PCWSTR};
    use windows::Win32::Devices::DeviceAndDriverInstallation as cm;
    const HID: GUID = GUID::from_u128(0x4D1E55B2_F16F_11CF_88CB_001111000030);
    let mut len = 0u32;
    // SAFETY: `len` and `list` live across the calls, and the list is as long as it is said to be.
    unsafe {
        if cm::CM_Get_Device_Interface_List_SizeW(&mut len, &HID, PCWSTR::null(), cm::CM_GET_DEVICE_INTERFACE_LIST_PRESENT) != cm::CR_SUCCESS {
            return None;
        }
        let mut list = vec![0u16; len as usize];
        if cm::CM_Get_Device_Interface_ListW(&HID, PCWSTR::null(), &mut list, cm::CM_GET_DEVICE_INTERFACE_LIST_PRESENT) != cm::CR_SUCCESS {
            return None;
        }
        Some(String::from_utf16_lossy(&list))
    }
}

/// The USB ports of every MasterHub device, by its serial: the `USB(n)` steps of the location path
/// of its USB device (`USB\VID_2516&PID_xxxx\<serial>`), for where each lies on its base
/// (`panel_base`). Why not, when Windows does not give them.
#[cfg(windows)]
pub fn masterhub_ports() -> Result<sdr_remote_logic::panel_base::Ports, String> {
    usb_ports(sdr_remote_surface::masterhub::VENDOR_ID)
}

/// The serial in a USB device id (`USB\\VID_2516&PID_0202\\<serial>`): its last part. None when
/// Windows made that part itself (with a `&` in it), for a device without a serial of its own.
#[cfg(windows)]
fn serial_of_id(id: &str) -> Option<&str> {
    id.rsplit('\\').next().filter(|s| !s.is_empty() && !s.contains('&'))
}

/// The same for any vendor.
#[cfg(windows)]
fn usb_ports(vendor: u16) -> Result<sdr_remote_logic::panel_base::Ports, String> {
    use windows::core::{w, PCWSTR};
    use windows::Win32::Devices::DeviceAndDriverInstallation as cm;
    use windows::Win32::Devices::Properties::{DEVPKEY_Device_LocationPaths, DEVPROPTYPE};
    let flags = cm::CM_GETIDLIST_FILTER_ENUMERATOR | cm::CM_GETIDLIST_FILTER_PRESENT;
    // A device that comes between asking the size and the list makes the list too small: again.
    let mut tries = 0;
    let ids = loop {
        let mut len = 0u32;
        // SAFETY: every buffer lives across the call it is given to and is as long as it is said to be.
        let (r, list) = unsafe {
            if cm::CM_Get_Device_ID_List_SizeW(&mut len, w!("USB"), flags) != cm::CR_SUCCESS {
                return Err("the size of the list of USB devices".into());
            }
            let mut list = vec![0u16; len as usize];
            (cm::CM_Get_Device_ID_ListW(w!("USB"), &mut list, flags), list)
        };
        tries += 1;
        if r == cm::CR_SUCCESS {
            break String::from_utf16_lossy(&list);
        }
        if r != cm::CR_BUFFER_SMALL || tries == 3 {
            return Err(format!("the list of USB devices: {r:?}"));
        }
    };
    let prefix = format!("USB\\VID_{vendor:04X}&PID_");
    let mut out = Vec::new();
    for id in ids.split('\0').filter(|id| id.to_ascii_uppercase().starts_with(&prefix)) {
        let Some(serial) = serial_of_id(id) else { continue };
        let wide: Vec<u16> = id.encode_utf16().chain(std::iter::once(0)).collect();
        let mut node = 0u32;
        let mut kind = DEVPROPTYPE::default();
        let mut buffer = vec![0u8; 2048];
        let mut size = buffer.len() as u32;
        // SAFETY: as above; `wide` ends in a 0.
        let read = unsafe {
            cm::CM_Locate_DevNodeW(&mut node, PCWSTR(wide.as_ptr()), cm::CM_LOCATE_DEVNODE_NORMAL) == cm::CR_SUCCESS
                && cm::CM_Get_DevNode_PropertyW(node, &DEVPKEY_Device_LocationPaths, &mut kind, Some(buffer.as_mut_ptr()), &mut size, 0) == cm::CR_SUCCESS
        };
        if !read {
            continue;
        }
        let units: Vec<u16> = buffer[..size as usize].chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
        // The first of the paths (a list of strings, each ending in a 0).
        let first = String::from_utf16_lossy(&units).split('\0').next().unwrap_or_default().to_string();
        if let Some(ports) = sdr_remote_surface::base_place::ports_of_location_path(&first) {
            out.push((serial.to_string(), ports));
        }
    }
    Ok(out)
}

#[cfg(target_os = "linux")]
pub fn device_list() -> DeviceList {
    // Each entry links to its device in the USB tree, so a panel back under the same number on
    // another port is a change as well.
    let mut names: Vec<String> = std::fs::read_dir("/sys/class/hidraw")
        .ok()?
        .flatten()
        .map(|e| format!("{:?} {:?}\n", e.file_name(), std::fs::read_link(e.path()).ok()))
        .collect();
    names.sort();
    Some(names.concat())
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn device_list() -> DeviceList {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bus is left alone while nothing changes: searched at the start, at some rounds after a
    /// change, and for a panel that does not open often at first and now and then later. Twice.
    #[test]
    fn the_bus_is_searched_only_for_a_reason() {
        let mut look = Looking::default();
        let mut rounds = |list: &DeviceList, missing: bool, n: u32| (0..n).filter(|_| look.now(list.clone(), missing)).collect::<Vec<u32>>();
        for pass in 0..2u8 {
            let (with, without) = (Some(format!("{pass} and a panel")), Some(format!("{pass}")));
            assert_eq!(rounds(&with, false, 600), [0, 1, 2, 10, 30], "put on, then ten minutes of nothing");
            assert_eq!(rounds(&without, false, 600), [0, 1, 2, 10, 30], "taken off");
            let (often, seldom): (Vec<u32>, Vec<u32>) = rounds(&without, true, 60).into_iter().partition(|r| *r < 10);
            assert_eq!(often, (0..10).collect::<Vec<u32>>(), "one does not open");
            assert_eq!(seldom, [19, 29, 39, 49, 59], "it still does not");
            assert_eq!(rounds(&without, false, 60), [0u32; 0], "it did");
            assert_eq!(rounds(&without, true, 5).len(), 5, "and went again");
            assert_eq!(rounds(&None, false, 60).len(), 60, "no list to go by");
            // A change while one is missing: often at first again.
            rounds(&without, true, 60);
            assert_eq!(rounds(&with, true, 20), [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 19]);
        }
    }

    /// The board of the paddle in the list as Windows writes it and as Linux does; another board
    /// of the same maker is not it.
    #[test]
    fn a_device_is_found_in_either_list() {
        let windows = r"\\?\HID#VID_04D8&PID_00DD&MI_02#8&1a2b&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        let linux = r#""hidraw3" Some("../../devices/usb1/1-1/1-1:1.2/0003:04D8:00DD.0007/hidraw/hidraw3")"#;
        for list in [windows, linux] {
            let list = Some(list.to_string());
            assert_eq!((lists(&list, 0x04d8, 0x00dd), lists(&list, 0x04d8, 0x00de), lists(&list, 0x2516, 0x00dd)), (true, false, false));
        }
        assert!(!lists(&None, 0x04d8, 0x00dd));
    }

    /// Windows gives the ports of the MasterHub's devices, by their serial: none when none is on,
    /// and each one there read as its location path writes it. Which are on this computer is not
    /// known here.
    #[cfg(windows)]
    #[test]
    fn windows_gives_the_ports_by_serial() {
        let ports = masterhub_ports().unwrap();
        assert!(ports.iter().all(|(s, p)| !s.is_empty() && !s.contains('\\') && !p.is_empty()), "{ports:?}");
    }

    /// The serial of a device is the last part of its id, in the form Windows writes the MasterHub's
    /// ids; a last part Windows made itself is none.
    #[cfg(windows)]
    #[test]
    fn the_serial_is_the_last_part_of_the_id() {
        for (id, serial) in [
            ("USB\\VID_2516&PID_01F6\\MHBS01AA000000000001", "MHBS01AA000000000001"),
            ("USB\\VID_2516&PID_0202\\MHKB03AA000000000002", "MHKB03AA000000000002"),
            ("USB\\VID_2516&PID_0204\\MHRR02AA000000000003", "MHRR02AA000000000003"),
            ("USB\\VID_2516&PID_0206\\MHDD01AA000000000004", "MHDD01AA000000000004"),
            ("USB\\VID_2516&PID_01FE\\MHKD15AA000000000005", "MHKD15AA000000000005"),
        ] {
            assert_eq!(serial_of_id(id), Some(serial), "{id}");
        }
        assert_eq!(serial_of_id("USB\\VID_2516&PID_0202\\5&1A2B3C4D&0&3"), None, "made by Windows");
        assert_eq!(serial_of_id("USB\\VID_2516&PID_0202\\"), None, "empty");
    }

    /// The list is there where it can be, and is the same again when nothing changed.
    #[test]
    fn the_list_of_the_system_stands_still() {
        let first = device_list();
        assert_eq!(first.is_some(), cfg!(windows) || std::path::Path::new("/sys/class/hidraw").exists());
        assert!((0..5).any(|_| device_list() == first), "nothing was put on or taken off");
    }
}
