// SPDX-License-Identifier: GPL-2.0-or-later
//! Where each MasterHub module lies on its base (`base_place`), by the USB ports the system gives
//! for it and for the base: worked out when a module of the base comes or goes, and said in the log
//! when it changes. Every front-end with panels has it; the desktop draws it.

use std::collections::HashMap;

use sdr_remote_surface::base_place::{self, BaseSpot, NoPlace};
use sdr_remote_surface::masterhub::Module;

/// Each module's serial with its USB ports, the whole way from the computer (on Linux and Android
/// the bus first).
pub type Ports = Vec<(String, Vec<u8>)>;

/// Per module of the base: its contact and its place, or why it has none.
pub type Spots = HashMap<String, Result<(u8, BaseSpot), NoPlace>>;

/// The ports of every device of the MasterHub's vendor, as Linux and Android list them
/// (`/sys/bus/usb/devices/<bus>-<port>.<port>`, with `idVendor` and `serial`); why not, when the
/// list cannot be read.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub fn system_ports() -> Result<Ports, String> {
    let dir = std::fs::read_dir("/sys/bus/usb/devices").map_err(|e| format!("/sys/bus/usb/devices: {e}"))?;
    let read = |path: &std::path::Path, name: &str| std::fs::read_to_string(path.join(name)).map(|s| s.trim().to_string());
    let mut out = Vec::new();
    for entry in dir.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let Some((bus, ports)) = base_place::ports_of_sysfs_name(&name) else { continue };
        let path = entry.path();
        // Whose it is; one that cannot be read is said, as its serial below.
        match read(&path, "idVendor") {
            Ok(v) if u16::from_str_radix(&v, 16).ok() == Some(sdr_remote_surface::masterhub::VENDOR_ID) => {}
            Ok(_) => continue,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => {
                log::info!("Surface: {name}/idVendor of a USB device not read, so not known whether it is a MasterHub module: {e}");
                continue;
            }
        }
        // A device of the maker without a serial is no module of the base (they go by it); one whose
        // serial is there but cannot be read is said, else it reads as no device at all.
        match read(&path, "serial") {
            Ok(serial) => out.push((serial, std::iter::once(bus).chain(ports).collect())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => log::info!("Surface: {name}/serial of a MasterHub device not read: {e}"),
        }
    }
    Ok(out)
}

/// Elsewhere the front-end gives them (`PanelFrameHost::panel_usb_ports`).
#[cfg(not(any(target_os = "linux", target_os = "android")))]
pub fn system_ports() -> Result<Ports, String> {
    Err("not read on this system".to_string())
}

/// Where each module of the base in `modules` lies, by `ports`.
pub fn spots_of(modules: &[(String, Module, bool)], ports: &Result<Ports, String>) -> Spots {
    // Windows writes a serial in its device id in capitals.
    let of = |serial: &str| ports.as_ref().ok().and_then(|p| p.iter().find(|(s, _)| s.eq_ignore_ascii_case(serial)).map(|(_, p)| p.clone()));
    let base = modules.iter().find(|m| m.1 == Module::Base).map(|m| of(&m.0));
    modules
        .iter()
        .filter(|m| base_place::footprint(m.1).is_some())
        .map(|(serial, module, _)| {
            let spot = match (&base, of(serial)) {
                (None, _) => Err(NoPlace::NoBase),
                (Some(None), _) | (_, None) => Err(NoPlace::NoPorts),
                (Some(Some(b)), Some(p)) => base_place::base_spot(*module, b, &p),
            };
            (serial.clone(), spot)
        })
        .collect()
}

/// The log lines for what changed from `before` to `now`, one per module: without ports, why the
/// system gave none, or which serials it did give (a serial written otherwise than the module's).
pub fn changes(before: &Spots, now: &Spots, modules: &[(String, Module, bool)], ports: &Result<Ports, String>) -> Vec<String> {
    let why = match ports {
        Err(e) => e.clone(),
        Ok(p) => format!("the system lists {}", if p.is_empty() { "none".to_string() } else { p.iter().map(|(s, _)| s.as_str()).collect::<Vec<_>>().join(", ") }),
    };
    let kind = |serial: &str| modules.iter().find(|m| m.0 == serial).map_or("?", |m| m.1.name());
    let mut out: Vec<String> = now
        .iter()
        .filter(|(serial, spot)| before.get(*serial) != Some(*spot))
        .map(|(serial, spot)| match spot {
            Ok((c, s)) => format!("Surface: MasterHub {serial} {} on contact {c}: column {}, row {} as the base lies, turned {}", kind(serial), s.column + 1, s.row + 1, u16::from(s.turn) * 90),
            Err(NoPlace::NoPorts) => format!("Surface: MasterHub {serial} {} has no place: no USB ports ({why})", kind(serial)),
            Err(e) => format!("Surface: MasterHub {serial} {} has no place: {e:?}", kind(serial)),
        })
        .collect();
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn modules() -> Vec<(String, Module, bool)> {
        [("B", Module::Base), ("K", Module::Knob), ("P", Module::Keypad), ("S6", Module::StreonorS6)].iter().map(|(s, m)| (s.to_string(), *m, true)).collect()
    }

    /// The modules of the base each get their place from the ports, a panel of its own none; without
    /// the base, without ports, or with a module's ports missing, each says why. Twice, and the
    /// second time nothing changed says nothing.
    #[test]
    fn each_module_of_the_base_gets_its_place_or_why_not() {
        let ports: Result<Ports, String> = Ok(vec![("B".into(), vec![1, 1, 1, 1, 4, 4]), ("K".into(), vec![1, 1, 1, 1, 4, 3]), ("P".into(), vec![1, 1, 1, 2, 2]), ("S6".into(), vec![1, 2])]);
        let mut before = Spots::new();
        for pass in 0..2 {
            let now = spots_of(&modules(), &ports);
            assert_eq!(now.len(), 2, "pass {pass}: the knob and the keypad");
            assert_eq!(now["K"], Ok((5, BaseSpot { column: 4, row: 0, turn: 0 })), "top right as the base lies");
            assert_eq!(now["P"].map(|s| s.0), Ok(16));
            let said = changes(&before, &now, &modules(), &ports);
            assert_eq!(said.len(), if pass == 0 { 2 } else { 0 }, "pass {pass}: {said:?}");
            if pass == 0 {
                assert_eq!(said[0], "Surface: MasterHub K 3 knobs on contact 5: column 5, row 1 as the base lies, turned 0");
            }
            before = now;
        }
        let capitals: Result<Ports, String> = Ok(vec![("B".into(), vec![1, 1, 1, 1, 4, 4]), ("P".into(), vec![1, 1, 1, 2, 2])]);
        let small: Vec<_> = modules().into_iter().map(|(s, m, o)| (s.to_lowercase(), m, o)).collect();
        assert_eq!(spots_of(&small, &capitals)["p"].map(|s| s.0), Ok(16), "a serial in capitals is the same");
        let without_base: Vec<_> = modules().into_iter().filter(|m| m.1 != Module::Base).collect();
        assert_eq!(spots_of(&without_base, &ports)["K"], Err(NoPlace::NoBase));
        let refused: Result<Ports, String> = Err("/sys/bus/usb/devices: Permission denied".into());
        let now = spots_of(&modules(), &refused);
        assert_eq!(now["K"], Err(NoPlace::NoPorts));
        let said = changes(&before, &now, &modules(), &refused);
        assert!(said.iter().all(|l| l.contains("no USB ports (/sys/bus/usb/devices: Permission denied)")), "{said:?}");
        let one_missing: Result<Ports, String> = Ok(vec![("B".into(), vec![1, 1, 1, 1, 4, 4])]);
        let now = spots_of(&modules(), &one_missing);
        assert_eq!(now["P"], Err(NoPlace::NoPorts));
        assert!(changes(&Spots::new(), &now, &modules(), &one_missing).iter().any(|l| l.ends_with("no USB ports (the system lists B)")));
    }
}
