// SPDX-License-Identifier: GPL-2.0-or-later

//! Which USB device is behind a COM port on Windows, so a saved port can be
//! found again when Windows hands it another number.
//!
//! Windows keeps a COM number only for a device it recognises again. A device
//! without a serial number of its own is recognised by where it is plugged in,
//! and on the station the dual FTDI of the UltraBeam went from COM35 to COM33
//! and then COM37 after a USB cable moved to another socket of the laptop,
//! while every other device kept its number (field 2026-11-26). The settings
//! then pointed at a port that was gone.
//!
//! So next to the COM name the conf keeps what the device is (`PortId`: vendor,
//! product, interface or channel, and a real serial number when there is one),
//! and at start a saved port that is not there is looked for under that
//! identity (`follow`). One candidate: taken, said, and written back. More than
//! one: not guessed. On Linux the `/dev/serial/by-id/` name already is such an
//! identity (`serial_ports`), and nothing here runs.
//!
//! `serialport` cannot do this by itself: for a device without a serial number
//! it reports the first piece of Windows' instance id as one ("9", "A"), and
//! for an FTDI it does not say which channel a port is.

/// What a USB serial port is, as far as Windows can tell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortId {
    pub vid: u16,
    pub pid: u16,
    /// The interface of a composite device (`MI_01`), or the channel of a
    /// dual FTDI (the last field of its instance id).
    pub interface: Option<u8>,
    /// The device's own serial number, only when it has one (no `&` in it:
    /// Windows makes those up from the place it is plugged in).
    pub serial: Option<String>,
}

impl PortId {
    /// As written in the conf: `0403:6010:if=1`, `0403:6001:sn=AB0MWYOVA`.
    pub fn to_conf(&self) -> String {
        let mut s = format!("{:04x}:{:04x}", self.vid, self.pid);
        if let Some(i) = self.interface {
            s.push_str(&format!(":if={i}"));
        }
        if let Some(sn) = &self.serial {
            s.push_str(&format!(":sn={sn}"));
        }
        s
    }

    /// Read back what `to_conf` wrote; anything else is no identity.
    pub fn from_conf(text: &str) -> Option<Self> {
        let mut parts = text.trim().split(':');
        let vid = u16::from_str_radix(parts.next()?, 16).ok()?;
        let pid = u16::from_str_radix(parts.next()?, 16).ok()?;
        let mut id = PortId { vid, pid, interface: None, serial: None };
        for p in parts {
            if let Some(i) = p.strip_prefix("if=") {
                id.interface = Some(i.parse().ok()?);
            } else if let Some(sn) = p.strip_prefix("sn=") {
                id.serial = Some(sn.to_string()).filter(|s| !s.is_empty());
            } else {
                return None;
            }
        }
        Some(id)
    }

    /// How a log line names it.
    pub fn describe(&self) -> String {
        let mut s = format!("USB {:04x}:{:04x}", self.vid, self.pid);
        if let Some(i) = self.interface {
            s.push_str(&format!(" port {i}"));
        }
        if let Some(sn) = &self.serial {
            s.push_str(&format!(" serial {sn}"));
        }
        s
    }
}

/// The identity of a port from Windows' instance id of the port and, for a
/// composite device, of its parent. Pure, so the forms seen on the station are
/// tests:
///
/// ```text
///   USB\VID_26AA&PID_0030\0000000000001              serial of its own
///   USB\VID_10C4&PID_EA70&MI_01\A&6DA9C61&0&0001     interface 1, serial from the parent if it has one
///   FTDIBUS\VID_0403+PID_6001+AB0MWYOVA\0000         FTDI with a serial
///   FTDIBUS\VID_0403+PID_6010+9&C3A15C4&0&2&1\0000   dual FTDI without one: channel 1
/// ```
pub fn from_instance_ids(instance: &str, parent: Option<&str>) -> Option<PortId> {
    let upper = instance.to_ascii_uppercase();
    let (bus, rest) = upper.split_once('\\')?;
    let hex = |s: &str| u16::from_str_radix(s.get(..4)?, 16).ok();
    let real_serial = |s: &str| (!s.is_empty() && !s.contains('&')).then(|| s.to_string());
    match bus {
        "USB" => {
            let (hwid, inst) = rest.split_once('\\')?;
            let vid = hex(hwid.strip_prefix("VID_")?)?;
            let pid = hex(hwid.split("&PID_").nth(1)?)?;
            let interface = hwid.split("&MI_").nth(1).and_then(|m| u8::from_str_radix(m.get(..2)?, 16).ok());
            let serial = match interface {
                None => real_serial(inst),
                Some(_) => parent
                    .map(|p| p.to_ascii_uppercase())
                    .and_then(|p| p.rsplit_once('\\').map(|(_, s)| s.to_string()))
                    .and_then(|s| real_serial(&s)),
            };
            Some(PortId { vid, pid, interface, serial })
        }
        "FTDIBUS" => {
            let (hwid, _) = rest.split_once('\\')?;
            let mut fields = hwid.split('+');
            let vid = hex(fields.next()?.strip_prefix("VID_")?)?;
            let pid = hex(fields.next()?.strip_prefix("PID_")?)?;
            let tail = fields.next().unwrap_or("");
            match real_serial(tail) {
                Some(serial) => Some(PortId { vid, pid, interface: None, serial: Some(serial) }),
                None => {
                    let channel = tail.rsplit('&').next().and_then(|c| c.parse::<u8>().ok());
                    Some(PortId { vid, pid, interface: channel, serial: None })
                }
            }
        }
        _ => None,
    }
}

/// What became of a saved port.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Follow {
    /// There, and (as far as is known) the same device.
    Same,
    /// Not there, or another device holds the number now; the same device is
    /// this port.
    Moved(String),
    /// Not there, and no port has its identity.
    Missing,
    /// Not there, and this many ports have its identity: two of the same
    /// device without a serial number. Not guessed.
    Ambiguous(usize),
}

/// What became of the port saved as `saved`, with identity `id`, among the
/// ports there are now (`present`: name and identity).
pub fn follow(saved: &str, id: Option<&PortId>, present: &[(String, Option<PortId>)]) -> Follow {
    let here = present.iter().find(|(name, _)| name.eq_ignore_ascii_case(saved));
    let Some(id) = id else {
        return if here.is_some() { Follow::Same } else { Follow::Missing };
    };
    if let Some((_, now)) = here {
        if now.as_ref().is_none_or(|now| now == id) {
            return Follow::Same;
        }
    }
    let same: Vec<&String> = present.iter().filter(|(_, p)| p.as_ref() == Some(id)).map(|(n, _)| n).collect();
    match same.as_slice() {
        [] => Follow::Missing,
        [one] => Follow::Moved((*one).clone()),
        more => Follow::Ambiguous(more.len()),
    }
}

/// The identities to keep for the COM ports `config` names
/// (`ServerConfig::com_ports_mut`): from the ports there are now, or, for a
/// name that is not there now, the one kept before.
pub fn ids_for(config: &crate::config::ServerConfig, before: &[(String, String)]) -> Vec<(String, String)> {
    let names = config.com_port_names();
    let chosen: Vec<&str> = names.iter().map(String::as_str).collect();
    ids_among(&chosen, before, &present())
}

fn ids_among(chosen: &[&str], before: &[(String, String)], present: &[(String, Option<PortId>)]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for name in chosen.iter().map(|n| n.trim()).filter(|n| !n.is_empty()) {
        if out.iter().any(|(n, _)| n.eq_ignore_ascii_case(name)) {
            continue;
        }
        let now = present.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).and_then(|(_, id)| id.as_ref()).map(PortId::to_conf);
        let kept = || before.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, id)| id.clone());
        if let Some(id) = now.or_else(kept) {
            out.push((name.to_string(), id));
        }
    }
    out
}

/// Every COM port of `config` followed (`follow`) among the ports there are
/// now: one that moved is changed in `config`, with its identity, and said.
/// True when something changed, so the caller writes the conf.
pub fn follow_ports(config: &mut crate::config::ServerConfig) -> bool {
    let present = present();
    if present.is_empty() {
        return false;
    }
    follow_ports_among(config, &present)
}

/// `follow_ports` with the ports given, so a test can hand them over.
///
/// Two steps, so that no port is decided on half the picture: first what
/// became of every port, then the outcome taken only where it leaves the ports
/// apart. Two twins without a serial number of their own have one identity;
/// with one of them unplugged the other one's port is the only candidate, and
/// a move there would hang two devices on one port. Two ports that swapped
/// numbers are taken, for then each lands where the other left.
fn follow_ports_among(config: &mut crate::config::ServerConfig, present: &[(String, Option<PortId>)]) -> bool {
    let ids = config.port_ids.clone();
    let id_of = |name: &str| ids.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).and_then(|(_, t)| PortId::from_conf(t));
    // What became of each port, and the name it would have after.
    let saved: Vec<(&'static str, Option<String>)> =
        config.com_ports_mut().into_iter().map(|(label, p)| (label, p.clone().filter(|p| !p.trim().is_empty()))).collect();
    let mut after: Vec<Option<String>> = saved.iter().map(|(_, p)| p.clone()).collect();
    let mut moves: Vec<Option<String>> = vec![None; saved.len()];
    for (i, (label, port)) in saved.iter().enumerate() {
        let Some(port) = port else { continue };
        let id = id_of(port);
        let what = id.as_ref().map(PortId::describe).unwrap_or_default();
        match follow(port, id.as_ref(), present) {
            Follow::Moved(now) => {
                after[i] = Some(now.clone());
                moves[i] = Some(now);
            }
            Follow::Ambiguous(n) => {
                log::warn!("{label}: {port} is not there, and {n} ports are this device ({what}) without a serial number of its own: not guessed; choose it again in the settings");
            }
            Follow::Missing => {
                // The number is there, but another device holds it, and its
                // own is nowhere: said, for TL now talks to that other device.
                if let Some(other) = present.iter().find(|(n, _)| n.eq_ignore_ascii_case(port)).and_then(|(_, o)| o.as_ref()) {
                    if id.is_some() {
                        log::warn!("{label}: {port} is another device now ({}), and its own ({what}) is not there; choose it again in the settings", other.describe());
                    }
                }
            }
            Follow::Same => {}
        }
    }
    // A move onto a name another port ends up with is not taken. In rounds,
    // each round deciding on the picture before it and reverting all its
    // refusals at once: a refusal puts a port back on its saved name, and
    // that can be a name another one just moved onto, which the next round
    // sees. Ends, for every round takes a move back; after it the ports that
    // moved are apart from every other.
    loop {
        let refused: Vec<(usize, usize)> = (0..saved.len())
            .filter_map(|i| {
                let to = moves[i].as_deref()?;
                (0..saved.len()).find(|&j| j != i && after[j].as_deref().is_some_and(|a| a.eq_ignore_ascii_case(to))).map(|j| (i, j))
            })
            .collect();
        if refused.is_empty() {
            break;
        }
        for (i, j) in refused {
            let (label, port) = (&saved[i].0, saved[i].1.as_deref().unwrap_or(""));
            let to = moves[i].take().unwrap_or_default();
            log::warn!("{label}: {port} is not its device any more; that device is now {to}, which {} also claims: not guessed; choose it again in the settings", saved[j].0);
            after[i] = saved[i].1.clone();
        }
    }
    let renamed: Vec<(String, String)> = saved
        .iter()
        .zip(&moves)
        .filter_map(|((_, from), to)| Some((from.clone()?, to.clone()?)))
        .collect();
    if renamed.is_empty() {
        return false;
    }
    for (i, (label, port)) in config.com_ports_mut().into_iter().enumerate() {
        if let (Some(from), Some(to)) = (&saved[i].1, &moves[i]) {
            let what = id_of(from).as_ref().map(PortId::describe).unwrap_or_default();
            log::info!("{label}: {from} is not this device any more; the same device ({what}) is {to} now: taken and saved");
            *port = Some(to.clone());
        }
    }
    // In one pass: a row is renamed once, by the name it had before.
    for (name, _) in config.port_ids.iter_mut() {
        if let Some((_, to)) = renamed.iter().find(|(from, _)| from.eq_ignore_ascii_case(name)) {
            *name = to.clone();
        }
    }
    true
}

/// The COM ports there are now, each with its identity when it is a USB port.
#[cfg(windows)]
pub fn present() -> Vec<(String, Option<PortId>)> {
    windows_ports::list()
}

/// Not on Linux: the port name already is the identity.
#[cfg(not(windows))]
pub fn present() -> Vec<(String, Option<PortId>)> {
    Vec::new()
}

#[cfg(windows)]
mod windows_ports {
    use super::{from_instance_ids, PortId};
    use windows::core::w;
    use windows::Win32::Devices::DeviceAndDriverInstallation::{
        CM_Get_Device_IDW, CM_Get_Parent, SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInfo, SetupDiGetClassDevsW,
        SetupDiGetDeviceInstanceIdW, SetupDiOpenDevRegKey, CR_SUCCESS, DICS_FLAG_GLOBAL, DIGCF_PRESENT, DIREG_DEV,
        GUID_DEVCLASS_PORTS, SP_DEVINFO_DATA,
    };
    use windows::Win32::System::Registry::{RegCloseKey, RegQueryValueExW, KEY_READ};

    fn text(buf: &[u16]) -> String {
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..end])
    }

    /// Every present device of the Ports class: its `PortName` (COMn), and its
    /// identity from its instance id and its parent's.
    pub(super) fn list() -> Vec<(String, Option<PortId>)> {
        let mut out = Vec::new();
        // SAFETY: the set is created here and destroyed below; every buffer is
        // owned by this frame and passed with its length.
        unsafe {
            let Ok(set) = SetupDiGetClassDevsW(Some(&GUID_DEVCLASS_PORTS), None, None, DIGCF_PRESENT) else {
                return out;
            };
            let mut index = 0u32;
            loop {
                let mut info = SP_DEVINFO_DATA { cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
                if SetupDiEnumDeviceInfo(set, index, &mut info).is_err() {
                    break;
                }
                index += 1;
                let mut id = [0u16; 512];
                if SetupDiGetDeviceInstanceIdW(set, &info, Some(&mut id), None).is_err() {
                    continue;
                }
                let instance = text(&id);
                let Ok(key) = SetupDiOpenDevRegKey(set, &info, DICS_FLAG_GLOBAL.0, 0, DIREG_DEV, KEY_READ.0) else {
                    continue;
                };
                let mut name = [0u16; 64];
                let mut len = (name.len() * 2) as u32;
                let read = RegQueryValueExW(key, w!("PortName"), None, None, Some(name.as_mut_ptr().cast()), Some(&mut len));
                let _ = RegCloseKey(key);
                if read.is_err() {
                    continue;
                }
                let port = text(&name);
                let mut parent_inst = 0u32;
                let parent = if CM_Get_Parent(&mut parent_inst, info.DevInst, 0) == CR_SUCCESS {
                    let mut p = [0u16; 512];
                    (CM_Get_Device_IDW(parent_inst, &mut p, 0) == CR_SUCCESS).then(|| text(&p))
                } else {
                    None
                };
                out.push((port, from_instance_ids(&instance, parent.as_deref())));
            }
            let _ = SetupDiDestroyDeviceInfoList(set);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ports of the station's Windows laptop (2026-11-26), as Windows
    /// names them.
    #[test]
    fn the_stations_ports_read_as_what_they_are() {
        let id = |i: &str, p: Option<&str>| from_instance_ids(i, p).expect(i);
        assert_eq!(
            id(r"USB\VID_26AA&PID_0030\0000000000001", None),
            PortId { vid: 0x26aa, pid: 0x0030, interface: None, serial: Some("0000000000001".into()) }
        );
        assert_eq!(
            id(r"FTDIBUS\VID_0403+PID_6001+AB0MWYOVA\0000", None),
            PortId { vid: 0x0403, pid: 0x6001, interface: None, serial: Some("AB0MWYOVA".into()) }
        );
        // The UltraBeam's dual FTDI, before and after the cable moved: the same
        // identity, channel 1 and 2 apart.
        let before = id(r"FTDIBUS\VID_0403+PID_6010+9&C3A15C4&0&2&1\0000", None);
        let after = id(r"FTDIBUS\VID_0403+PID_6010+9&23CE956A&0&2&1\0000", None);
        assert_eq!(before, after);
        assert_eq!(before, PortId { vid: 0x0403, pid: 0x6010, interface: Some(1), serial: None });
        assert_ne!(before, id(r"FTDIBUS\VID_0403+PID_6010+9&23CE956A&0&2&2\0000", None));
        // A CP2105 interface: its serial from the parent when that has one,
        // none when the parent's id is made up too.
        let cp = r"USB\VID_10C4&PID_EA70&MI_01\A&6DA9C61&0&0001";
        assert_eq!(id(cp, Some(r"USB\VID_10C4&PID_EA70\00E3D9F1")).serial.as_deref(), Some("00E3D9F1"));
        assert_eq!(id(cp, Some(r"USB\VID_10C4&PID_EA70\9&2A1B&0&3")), PortId { vid: 0x10c4, pid: 0xea70, interface: Some(1), serial: None });
        assert_eq!(id(cp, None).serial, None);
        // An MCP2221 serial port, and Bluetooth, which is not USB.
        assert_eq!(id(r"USB\VID_04D8&PID_00DD&MI_00\9&C86161F&0&0000", None).interface, Some(0));
        assert_eq!(from_instance_ids(r"BTHENUM\{00001101-0000-1000-8000-00805F9B34FB}_LOCALMFG&0000\7&1&0&000000000000_00000000", None), None);
    }

    /// The conf form goes there and back, and nothing else reads as one.
    #[test]
    fn an_identity_goes_through_the_conf_unchanged() {
        for id in [
            PortId { vid: 0x0403, pid: 0x6010, interface: Some(1), serial: None },
            PortId { vid: 0x0403, pid: 0x6001, interface: None, serial: Some("AB0MWYOVA".into()) },
            PortId { vid: 0x10c4, pid: 0xea70, interface: Some(0), serial: Some("00E3D9F1".into()) },
            PortId { vid: 0x26aa, pid: 0x0030, interface: None, serial: None },
        ] {
            assert_eq!(PortId::from_conf(&id.to_conf()), Some(id.clone()), "{}", id.to_conf());
        }
        assert_eq!(PortId::from_conf("0403:6010:if=1").map(|i| i.interface), Some(Some(1)));
        for bad in ["", "COM37", "0403", "0403:zz", "0403:6010:x=1", "0403:6010:if=z"] {
            assert_eq!(PortId::from_conf(bad), None, "{bad}");
        }
    }

    /// Both standings and every way out: there, moved, gone, two alike; and a
    /// number that another device took over is not the saved device.
    #[test]
    fn a_saved_port_is_followed_to_where_its_device_went() {
        let ub = PortId { vid: 0x0403, pid: 0x6010, interface: Some(1), serial: None };
        let ub2 = PortId { interface: Some(2), ..ub.clone() };
        let other = PortId { vid: 0x10c4, pid: 0xea70, interface: Some(0), serial: None };
        let p = |v: &[(&str, Option<&PortId>)]| v.iter().map(|(n, i)| (n.to_string(), i.cloned())).collect::<Vec<_>>();
        let now = p(&[("COM37", Some(&ub)), ("COM38", Some(&ub2)), ("COM13", Some(&other))]);
        assert_eq!(follow("COM37", Some(&ub), &now), Follow::Same);
        assert_eq!(follow("com37", Some(&ub), &now), Follow::Same, "Windows names regardless of case");
        assert_eq!(follow("COM35", Some(&ub), &now), Follow::Moved("COM37".into()), "the field case");
        assert_eq!(follow("COM35", Some(&ub2), &now), Follow::Moved("COM38".into()), "the other channel");
        assert_eq!(follow("COM13", Some(&ub), &now), Follow::Moved("COM37".into()), "its number is another device's now");
        assert_eq!(follow("COM35", None, &now), Follow::Missing, "no identity saved: nothing to look for");
        assert_eq!(follow("COM13", None, &now), Follow::Same);
        assert_eq!(follow("COM35", Some(&ub), &p(&[("COM13", Some(&other))])), Follow::Missing);
        let twins = p(&[("COM40", Some(&ub)), ("COM41", Some(&ub))]);
        assert_eq!(follow("COM35", Some(&ub), &twins), Follow::Ambiguous(2), "not guessed");
        // A port Windows lists without an identity is taken as it is.
        assert_eq!(follow("COM37", Some(&ub), &p(&[("COM37", None)])), Follow::Same);
    }

    /// The identities kept at a save: of the chosen ports only, from now, or
    /// the one kept before for a port that is unplugged at that moment; a port
    /// chosen twice is kept once.
    #[test]
    fn the_identities_kept_are_those_of_the_chosen_ports() {
        let ub = PortId { vid: 0x0403, pid: 0x6010, interface: Some(1), serial: None };
        let now = vec![("COM37".to_string(), Some(ub.clone())), ("COM9".to_string(), None)];
        let before = vec![("COM13".to_string(), "10c4:ea70:if=0".to_string())];
        let kept = ids_among(&["COM37", "", "COM13", "COM9", "com37"], &before, &now);
        assert_eq!(kept, vec![("COM37".to_string(), "0403:6010:if=1".to_string()), ("COM13".to_string(), "10c4:ea70:if=0".to_string())]);
    }

    /// The COM ports of the conf come from one list (`com_ports_mut`), and both
    /// the save and the start read it: a port added there is kept and followed
    /// both. And both are wired.
    #[test]
    fn the_ports_kept_are_the_ports_followed() {
        let startup = include_str!("ui/startup.rs");
        assert!(startup.contains("config.port_ids = crate::usb_identity::ids_for(&config, &crate::config::load().port_ids);"));
        let here = &sdr_remote_core::source_text::production_code(include_str!("usb_identity.rs"));
        assert!(here.contains("let names = config.com_port_names();"));
        assert_eq!(here.matches("config.com_ports_mut()").count(), 2, "what became of each port, and taking it");
        assert!(!here.contains("&mut config.yaesu_port"), "a second list of the ports");
        let app = include_str!("ui/app_state.rs");
        assert!(app.contains("if crate::usb_identity::follow_ports(&mut config) {\n            crate::config::save(&config);"));
        // Every `Option<String>` port field of the conf is in the list.
        let mut c = crate::config::ServerConfig::default();
        for (i, (_, p)) in c.com_ports_mut().into_iter().enumerate() {
            *p = Some(format!("COM{}", 10 + i));
        }
        assert_eq!(c.com_port_names(), ["COM10", "COM11", "COM12", "COM13", "COM14"]);
        assert_eq!(
            (c.yaesu_port.as_deref(), c.yaesu2_port.as_deref(), c.amplitec_port.as_deref(), c.spe_port.as_deref(), c.ultrabeam_port.as_deref()),
            (Some("COM10"), Some("COM11"), Some("COM12"), Some("COM13"), Some("COM14"))
        );
    }

    fn conf(ports: &[(usize, &str)], ids: &[(&str, &PortId)]) -> crate::config::ServerConfig {
        let mut c = crate::config::ServerConfig::default();
        for (i, (_, p)) in c.com_ports_mut().into_iter().enumerate() {
            *p = ports.iter().find(|(j, _)| *j == i).map(|(_, n)| n.to_string());
        }
        c.port_ids = ids.iter().map(|(n, id)| (n.to_string(), id.to_conf())).collect();
        c
    }

    fn now(v: &[(&str, &PortId)]) -> Vec<(String, Option<PortId>)> {
        v.iter().map(|(n, i)| (n.to_string(), Some((*i).clone()))).collect()
    }

    /// Two followed ports that swapped numbers: both taken, and the kept
    /// identities renamed in one pass, so a second start with the same conf
    /// (no save between) finds nothing to change. Built as the measurement of
    /// the field case: radio 1 and the UltraBeam swapping COM37 and COM38.
    #[test]
    fn two_ports_that_swapped_numbers_are_followed_and_stay_followed() {
        let radio = PortId { vid: 0x10c4, pid: 0xea70, interface: Some(0), serial: None };
        let ub = PortId { vid: 0x0403, pid: 0x6010, interface: Some(1), serial: None };
        let mut c = conf(&[(0, "COM37"), (4, "COM38")], &[("COM37", &radio), ("COM38", &ub)]);
        let swapped = now(&[("COM38", &radio), ("COM37", &ub)]);
        assert!(follow_ports_among(&mut c, &swapped));
        assert_eq!((c.yaesu_port.as_deref(), c.ultrabeam_port.as_deref()), (Some("COM38"), Some("COM37")));
        let mut kept = c.port_ids.clone();
        kept.sort();
        assert_eq!(kept, vec![("COM37".to_string(), ub.to_conf()), ("COM38".to_string(), radio.to_conf())], "one row per port, each its own");
        assert!(!follow_ports_among(&mut c, &swapped), "the second start has nothing to follow");
        assert_eq!((c.yaesu_port.as_deref(), c.ultrabeam_port.as_deref()), (Some("COM38"), Some("COM37")));
    }

    /// Two twins without a serial number, one unplugged: its only candidate is
    /// its brother's port, and that is not taken. Neither is a move onto a port
    /// another one keeps.
    #[test]
    fn a_twin_does_not_take_its_brothers_port() {
        let twin = PortId { vid: 0x0403, pid: 0x6001, interface: None, serial: None };
        let mut c = conf(&[(2, "COM5"), (3, "COM6")], &[("COM5", &twin), ("COM6", &twin)]);
        assert!(!follow_ports_among(&mut c, &now(&[("COM6", &twin)])));
        assert_eq!((c.amplitec_port.as_deref(), c.spe_port.as_deref()), (Some("COM5"), Some("COM6")));
        // One moved and the other stayed: taken, nothing in common.
        let other = PortId { vid: 0x26aa, pid: 0x0030, interface: None, serial: Some("1".into()) };
        let mut c = conf(&[(2, "COM5"), (3, "COM6")], &[("COM5", &twin), ("COM6", &other)]);
        assert!(follow_ports_among(&mut c, &now(&[("COM9", &twin), ("COM6", &other)])));
        assert_eq!((c.amplitec_port.as_deref(), c.spe_port.as_deref()), (Some("COM9"), Some("COM6")));
    }

    /// Two twins, neither on its saved number, one of their devices there:
    /// neither takes it (it could be either's). And the twin in the later
    /// field as in the earlier one.
    #[test]
    fn no_twin_takes_a_port_that_could_be_its_brothers() {
        let twin = PortId { vid: 0x0403, pid: 0x6001, interface: None, serial: None };
        let mut c = conf(&[(2, "COM5"), (3, "COM6")], &[("COM5", &twin), ("COM6", &twin)]);
        assert!(!follow_ports_among(&mut c, &now(&[("COM9", &twin)])));
        assert_eq!((c.amplitec_port.as_deref(), c.spe_port.as_deref()), (Some("COM5"), Some("COM6")));
        // The loose twin in the later field: its brother keeps COM5.
        let mut c = conf(&[(2, "COM5"), (3, "COM6")], &[("COM5", &twin), ("COM6", &twin)]);
        assert!(!follow_ports_among(&mut c, &now(&[("COM5", &twin)])));
        assert_eq!((c.amplitec_port.as_deref(), c.spe_port.as_deref()), (Some("COM5"), Some("COM6")));
    }

    /// A chain and a twin at once: radio 1 moves onto the Amplitec's old
    /// number, the Amplitec's only candidate is the SPE's port and is refused;
    /// put back on its saved name it would share that name with radio 1, so
    /// radio 1's move is taken back too. No two ports on one name, and the
    /// kept identities one row each.
    #[test]
    fn a_chain_and_a_twin_leave_no_two_ports_on_one_name() {
        let a = PortId { vid: 0x10c4, pid: 0xea70, interface: Some(0), serial: None };
        let twin = PortId { vid: 0x0403, pid: 0x6001, interface: None, serial: None };
        let mut c = conf(&[(0, "COM1"), (2, "COM2"), (3, "COM3")], &[("COM1", &a), ("COM2", &twin), ("COM3", &twin)]);
        let present = now(&[("COM2", &a), ("COM3", &twin)]);
        follow_ports_among(&mut c, &present);
        let names = c.com_port_names();
        let mut apart = names.clone();
        apart.sort();
        apart.dedup();
        assert_eq!(apart.len(), names.len(), "no two ports on one name: {names:?}");
        let mut rows: Vec<&String> = c.port_ids.iter().map(|(n, _)| n).collect();
        rows.sort();
        rows.dedup();
        assert_eq!(rows.len(), c.port_ids.len(), "one row per name: {:?}", c.port_ids);
        // And a second start changes nothing more.
        assert!(!follow_ports_among(&mut c, &present));
    }

    /// The saved number is another device now and its own is not there:
    /// nothing changes (TL does not take a port it cannot place). And the
    /// identity kept at a save is the one there now, before the one kept
    /// before.
    #[test]
    fn missing_takes_no_port_and_the_identity_of_now_wins() {
        let ub = PortId { vid: 0x0403, pid: 0x6010, interface: Some(1), serial: None };
        let other = PortId { vid: 0x26aa, pid: 0x0030, interface: None, serial: Some("1".into()) };
        let mut c = conf(&[(4, "COM37")], &[("COM37", &ub)]);
        assert!(!follow_ports_among(&mut c, &now(&[("COM37", &other), ("COM40", &other)])));
        assert_eq!(c.ultrabeam_port.as_deref(), Some("COM37"));
        let kept = ids_among(&["COM37"], &[("COM37".to_string(), ub.to_conf())], &now(&[("COM37", &other)]));
        assert_eq!(kept, vec![("COM37".to_string(), other.to_conf())], "the device there now");
    }

    /// The kept identities go through the conf and back.
    #[test]
    fn the_kept_identities_go_through_the_conf() {
        let ub = PortId { vid: 0x0403, pid: 0x6010, interface: Some(1), serial: None };
        let c = conf(&[(4, "COM37")], &[("COM37", &ub)]);
        let back = crate::config::parse_conf(&crate::config::render_conf(&c));
        assert_eq!(back.port_ids, vec![("COM37".to_string(), "0403:6010:if=1".to_string())]);
        assert_eq!(back.ultrabeam_port.as_deref(), Some("COM37"));
    }
}
