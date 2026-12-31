// SPDX-License-Identifier: GPL-2.0-or-later
//! Where a MasterHub module sits on its base, and which way it is turned. The base is a tree of
//! USB hubs inside; each of its 27 contacts is a port of its own, so the ports a module hangs from
//! say which contact it is on, and the kind of module and the contact say where it lies. Measured
//! on the base (2026-12-07) and on a phone (2026-12-24). Ports in, a place out; no I/O here.

use crate::masterhub::Module;

/// The base upright, as the table is measured: four cells across, six down. As it is drawn and
/// logged: `base_size`.
const COLUMNS: u8 = 4;
const ROWS: u8 = 6;

/// How the base lies on the desk, in quarters clockwise from upright: on its side, six across and
/// four down, the keypad of the measured layout upright (`landscape-keypad-rechtop`).
pub const LIES: u8 = 1;

/// The cells across and down of the base as it lies.
pub fn base_size() -> (u8, u8) {
    if LIES % 2 == 1 { (ROWS, COLUMNS) } else { (COLUMNS, ROWS) }
}

/// The ports of the base's own controller inside the base. What comes before them is the way to
/// the base, which differs per computer and adapter.
const BASE_INSIDE: [u8; 3] = [1, 4, 4];

/// Each contact by the ports to it inside the base.
const CONTACTS: [(&[u8], u8); 27] = [
    (&[1, 1, 1], 15), (&[1, 1, 2], 8), (&[1, 1, 3], 10), (&[1, 1, 4], 14),
    (&[1, 2, 1], 25), (&[1, 2, 2], 27), (&[1, 2, 3], 26), (&[1, 2, 4], 22),
    (&[1, 3, 1], 3), (&[1, 3, 2], 6), (&[1, 3, 3], 4), (&[1, 3, 4], 7),
    (&[1, 4, 1], 1), (&[1, 4, 2], 2), (&[1, 4, 3], 5),
    (&[2, 1], 13), (&[2, 2], 16), (&[2, 3], 17), (&[2, 4], 18),
    (&[3, 1], 20), (&[3, 2], 12), (&[3, 3], 11), (&[3, 4], 9),
    (&[4, 1], 24), (&[4, 2], 21), (&[4, 3], 19), (&[4, 4], 23),
];

/// Where a module lies on the base: the cell of its top left corner (from 0), and how far it is
/// turned, in quarters clockwise seen from above. Turned 0, its connector is at its bottom right
/// and it lies as `panel_layout` draws it. Upright in the table, as the base lies elsewhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BaseSpot {
    pub column: u8,
    pub row: u8,
    pub turn: u8,
}

/// Why a module has no place on the base.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoPlace {
    /// Not a module that sits on the base.
    NotOnTheBase,
    /// No base is there to sit on.
    NoBase,
    /// The system did not give the module's ports, or the base's.
    NoPorts,
    /// Its ports do not go through the base's.
    NotUnderTheBase,
    /// Under the base, but not on one of its contacts.
    NoContact,
    /// On a contact where this kind of module cannot lie.
    NotForThisKind(u8),
}

/// The cells a module takes, upright (turn 0): across, down.
pub fn footprint(module: Module) -> Option<(u8, u8)> {
    match module {
        Module::Knob | Module::Dial => Some((2, 2)),
        Module::Fader => Some((4, 2)),
        Module::Keypad => Some((4, 3)),
        Module::Roller => Some((4, 1)),
        Module::Base | Module::StreonorS6 | Module::N4Pro => None,
    }
}

/// The cells it takes as it lies: across and down swap when it is turned a quarter.
pub fn footprint_turned(module: Module, turn: u8) -> Option<(u8, u8)> {
    footprint(module).map(|(w, h)| if turn % 2 == 1 { (h, w) } else { (w, h) })
}

/// For one kind, each contact it can be on with its place: column, row (from 1, as measured) and
/// degrees clockwise.
fn places_of(module: Module) -> &'static [(u8, u8, u8, u16)] {
    const KNOB: [(u8, u8, u8, u16); 24] = [
        (1, 1, 1, 180), (2, 2, 1, 180), (3, 3, 1, 180), (5, 1, 1, 270), (6, 2, 1, 270), (7, 3, 1, 270),
        (8, 3, 2, 270), (9, 1, 1, 0), (10, 3, 1, 0), (11, 1, 3, 180), (12, 2, 3, 180), (13, 3, 3, 180),
        (15, 1, 3, 270), (16, 2, 3, 270), (17, 3, 3, 270), (18, 3, 2, 0), (19, 3, 4, 270), (20, 1, 3, 0),
        (21, 3, 3, 0), (22, 1, 5, 270), (23, 3, 5, 270), (24, 3, 4, 0), (26, 1, 5, 0), (27, 3, 5, 0),
    ];
    const FADER: [(u8, u8, u8, u16); 14] = [
        (1, 1, 1, 180), (5, 1, 1, 270), (6, 2, 1, 270), (7, 3, 1, 270), (8, 3, 2, 270), (10, 1, 1, 0),
        (11, 1, 3, 180), (15, 1, 3, 270), (16, 2, 3, 270), (17, 3, 3, 270), (18, 1, 2, 0), (21, 1, 3, 0),
        (24, 1, 4, 0), (27, 1, 5, 0),
    ];
    const KEYPAD: [(u8, u8, u8, u16); 11] = [
        (1, 1, 1, 180), (6, 1, 1, 270), (7, 2, 1, 270), (8, 2, 2, 270), (11, 1, 3, 180), (16, 1, 3, 270),
        (17, 2, 3, 270), (18, 1, 1, 0), (21, 1, 2, 0), (24, 1, 3, 0), (27, 1, 4, 0),
    ];
    const ROLLER: [(u8, u8, u8, u16); 19] = [
        (1, 1, 1, 270), (2, 2, 1, 270), (3, 3, 1, 270), (4, 4, 1, 270), (7, 1, 1, 0), (8, 1, 2, 0),
        (11, 1, 3, 270), (12, 2, 3, 270), (13, 3, 3, 270), (14, 4, 3, 270), (17, 1, 3, 0), (19, 1, 4, 0),
        (20, 2, 1, 90), (21, 4, 1, 90), (23, 1, 5, 0), (24, 4, 2, 90), (25, 1, 6, 0), (26, 2, 3, 90),
        (27, 4, 3, 90),
    ];
    match module {
        Module::Knob | Module::Dial => &KNOB,
        Module::Fader => &FADER,
        Module::Keypad => &KEYPAD,
        Module::Roller => &ROLLER,
        Module::Base | Module::StreonorS6 | Module::N4Pro => &[],
    }
}

/// The contact of a module, by its ports and the base's (each the whole way from the computer).
pub fn contact(base_ports: &[u8], module_ports: &[u8]) -> Result<u8, NoPlace> {
    let way = base_ports.strip_suffix(&BASE_INSIDE[..]).ok_or(NoPlace::NotUnderTheBase)?;
    let inside = module_ports.strip_prefix(way).ok_or(NoPlace::NotUnderTheBase)?;
    CONTACTS.iter().find(|(p, _)| *p == inside).map(|(_, c)| *c).ok_or(NoPlace::NoContact)
}

/// Where a module lies, by its kind, its ports and the base's.
pub fn base_spot(module: Module, base_ports: &[u8], module_ports: &[u8]) -> Result<(u8, BaseSpot), NoPlace> {
    if footprint(module).is_none() {
        return Err(NoPlace::NotOnTheBase);
    }
    let c = contact(base_ports, module_ports)?;
    let upright = upright_spot(module, c).ok_or(NoPlace::NotForThisKind(c))?;
    Ok((c, as_it_lies(module, upright)))
}

/// Where a kind of module lies on a contact, the base upright, as the table has it.
fn upright_spot(module: Module, c: u8) -> Option<BaseSpot> {
    let &(_, column, row, degrees) = places_of(module).iter().find(|p| p.0 == c)?;
    Some(BaseSpot { column: column - 1, row: row - 1, turn: (degrees / 90) as u8 })
}

/// A spot on the upright base as the base lies (`LIES`): its cells turned with the base, and the
/// module with them.
fn as_it_lies(module: Module, upright: BaseSpot) -> BaseSpot {
    let Some((w, h)) = footprint_turned(module, upright.turn) else { return upright };
    let (columns, rows) = (f32::from(COLUMNS), f32::from(ROWS));
    let a = turned_point(f32::from(upright.column), f32::from(upright.row), columns, rows, LIES);
    let b = turned_point(f32::from(upright.column + w), f32::from(upright.row + h), columns, rows, LIES);
    BaseSpot { column: a.0.min(b.0) as u8, row: a.1.min(b.1) as u8, turn: (upright.turn + LIES) % 4 }
}

/// The ports in a Linux USB device name (`1-1.4.2`: bus 1, ports 1, 4, 2), with its bus.
pub fn ports_of_sysfs_name(name: &str) -> Option<(u8, Vec<u8>)> {
    let (bus, ports) = name.split_once('-')?;
    let ports: Option<Vec<u8>> = ports.split('.').map(|p| p.parse().ok()).collect();
    Some((bus.parse().ok()?, ports?)).filter(|(_, p)| !p.is_empty())
}

/// The ports in a Windows location path (`PCIROOT(0)#PCI(1400)#USBROOT(0)#USB(2)#USB(4)`): each
/// `USB(n)` step, the root hub not counted.
pub fn ports_of_location_path(path: &str) -> Option<Vec<u8>> {
    let ports: Option<Vec<u8>> = path.split('#').filter_map(|s| s.strip_prefix("USB(")).map(|s| s.strip_suffix(')').and_then(|n| n.parse().ok())).collect();
    ports.filter(|p| !p.is_empty())
}

/// A point of a module's upright drawing (`w` by `h`) as it lies turned `turn` quarters clockwise,
/// in a drawing that is then `h` by `w` for an odd turn.
pub fn turned_point(x: f32, y: f32, w: f32, h: f32, turn: u8) -> (f32, f32) {
    let (mut x, mut y, mut size) = (x, y, (w, h));
    for _ in 0..turn % 4 {
        (x, y) = (size.1 - y, x);
        size = (size.1, size.0);
    }
    (x, y)
}

#[cfg(test)]
mod tests {
    use super::*;

    const KINDS: [Module; 5] = [Module::Knob, Module::Dial, Module::Fader, Module::Keypad, Module::Roller];

    /// Every contact has its own ports, none is the base's, and every place in the table lies
    /// within the base, for every kind, upright and as the base lies.
    #[test]
    fn every_place_lies_on_the_base() {
        let mut seen: Vec<u8> = CONTACTS.iter().map(|c| c.1).collect();
        seen.sort();
        assert_eq!(seen, (1..=27).collect::<Vec<u8>>());
        assert!(CONTACTS.iter().all(|(p, _)| *p != BASE_INSIDE));
        for module in KINDS {
            for &(c, column, row, degrees) in places_of(module) {
                assert!(degrees % 90 == 0 && degrees < 360, "{module:?} {c}");
                let (w, h) = footprint_turned(module, (degrees / 90) as u8).unwrap();
                assert!(column >= 1 && row >= 1 && column - 1 + w <= COLUMNS && row - 1 + h <= ROWS, "{module:?} on {c}");
                let lying = as_it_lies(module, upright_spot(module, c).unwrap());
                let ((lw, lh), (columns, rows)) = (footprint_turned(module, lying.turn).unwrap(), base_size());
                assert!(lying.column + lw <= columns && lying.row + lh <= rows, "{module:?} on {c} as the base lies: {lying:?}");
            }
        }
    }

    /// How often each cell of a base `size` is taken by `spots`.
    fn cells_taken(spots: &[(Module, BaseSpot)], size: (u8, u8)) -> Vec<Vec<u8>> {
        let mut cells = vec![vec![0u8; size.0 as usize]; size.1 as usize];
        for (module, spot) in spots {
            let (w, h) = footprint_turned(*module, spot.turn).unwrap();
            for row in spot.row..spot.row + h {
                for column in spot.column..spot.column + w {
                    cells[row as usize][column as usize] += 1;
                }
            }
        }
        cells
    }

    /// The modules as they hung from a phone (2026-12-24): each on the contact measured on the base,
    /// and the four fill the base as it lies without lying over each other.
    #[test]
    fn the_modules_on_the_phone_fill_the_base() {
        let base = ports_of_sysfs_name("1-1.1.1.4.4").unwrap();
        assert_eq!(base, (1, vec![1, 1, 1, 4, 4]));
        let on = [(Module::Roller, "1-1.1.1.1.4", 14), (Module::Dial, "1-1.1.1.3.4", 7), (Module::Knob, "1-1.1.1.4.3", 5), (Module::Keypad, "1-1.1.2.2", 16)];
        for pass in 0..2 {
            let mut spots = Vec::new();
            for (module, name, c) in on {
                let (_, ports) = ports_of_sysfs_name(name).unwrap();
                let (contact, spot) = base_spot(module, &base.1, &ports).unwrap();
                assert_eq!(contact, c, "pass {pass}: {module:?}");
                spots.push((module, spot));
            }
            let (columns, rows) = base_size();
            assert_eq!(cells_taken(&spots, base_size()), vec![vec![1; columns as usize]; rows as usize], "pass {pass}: every cell once");
        }
        assert_eq!(base_spot(Module::Knob, &base.1, &[1, 1, 1, 4, 3]), Ok((5, BaseSpot { column: 4, row: 0, turn: 0 })), "top right, upright");
    }

    /// The layouts measured on the base (`stand-tabel.csv`, 2026-12-07; the three with a module on
    /// each part): each fills the base, upright as the table has it and as the base lies, every
    /// cell once. And in the one named for it, the keypad is upright as the base lies.
    #[test]
    fn the_measured_layouts_fill_the_base() {
        let layouts: [[(Module, u8); 4]; 3] = [
            [(Module::Dial, 5), (Module::Knob, 7), (Module::Roller, 17), (Module::Keypad, 27)],
            [(Module::Dial, 9), (Module::Knob, 10), (Module::Roller, 17), (Module::Keypad, 27)],
            [(Module::Dial, 7), (Module::Knob, 5), (Module::Roller, 14), (Module::Keypad, 16)],
        ];
        for (n, layout) in layouts.iter().enumerate() {
            let upright: Vec<(Module, BaseSpot)> = layout.iter().map(|&(m, c)| (m, upright_spot(m, c).unwrap())).collect();
            assert_eq!(cells_taken(&upright, (COLUMNS, ROWS)), vec![vec![1; COLUMNS as usize]; ROWS as usize], "layout {n} upright");
            let lying: Vec<(Module, BaseSpot)> = upright.iter().map(|&(m, s)| (m, as_it_lies(m, s))).collect();
            let (columns, rows) = base_size();
            assert_eq!(cells_taken(&lying, base_size()), vec![vec![1; columns as usize]; rows as usize], "layout {n} as the base lies");
        }
        assert_eq!(as_it_lies(Module::Keypad, upright_spot(Module::Keypad, 16).unwrap()).turn, 0, "landscape-keypad-rechtop");
    }

    /// The contacts of the trials of 2026-12-07 (`stand-tabel.csv`), by the ports inside the base.
    #[test]
    fn the_trials_on_the_base_give_their_contacts() {
        let base = [2, 4, 1, 4, 4];
        for (inside, c) in [(&[3, 4][..], 9), (&[1, 4, 3], 5), (&[1, 3, 4], 7), (&[2, 3], 17), (&[1, 2, 2], 27), (&[1, 1, 3], 10), (&[1, 1, 4], 14), (&[2, 2], 16), (&[1, 4, 1], 1), (&[3, 3], 11)] {
            let ports: Vec<u8> = [2, 4].iter().chain(inside).copied().collect();
            assert_eq!(contact(&base, &ports), Ok(c), "{inside:?}");
        }
    }

    /// Every contact as the measured map writes it (hub, then the contact on each of its four
    /// ports; "-" the base itself). A second copy of `CONTACTS` on purpose: the map is the measured
    /// fact, outside this tree, and a swap of two contacts in the table shows nowhere else.
    #[test]
    fn every_contact_is_where_the_map_has_it() {
        let map: [(&[u8], [Option<u8>; 4]); 7] = [
            (&[1, 1], [Some(15), Some(8), Some(10), Some(14)]),
            (&[1, 2], [Some(25), Some(27), Some(26), Some(22)]),
            (&[1, 3], [Some(3), Some(6), Some(4), Some(7)]),
            (&[1, 4], [Some(1), Some(2), Some(5), None]),
            (&[2], [Some(13), Some(16), Some(17), Some(18)]),
            (&[3], [Some(20), Some(12), Some(11), Some(9)]),
            (&[4], [Some(24), Some(21), Some(19), Some(23)]),
        ];
        let base = [7, 1, 4, 4];
        let mut seen = Vec::new();
        for (hub, ports) in map {
            for (k, c) in ports.iter().enumerate() {
                let module: Vec<u8> = [7].iter().chain(hub).chain([k as u8 + 1].iter()).copied().collect();
                assert_eq!(contact(&base, &module).ok(), *c, "{hub:?} port {}", k + 1);
                seen.extend(*c);
            }
        }
        seen.sort();
        assert_eq!(seen, (1..=27).collect::<Vec<u8>>());
    }

    /// No place: not a module of the base, not under the base, under it but no contact, a contact
    /// where the kind cannot lie.
    #[test]
    fn without_a_place_it_says_why() {
        let base = [1, 1, 4, 4];
        assert_eq!(base_spot(Module::N4Pro, &base, &[1, 2, 2]), Err(NoPlace::NotOnTheBase));
        assert_eq!(base_spot(Module::Knob, &base, &[2, 2, 2]), Err(NoPlace::NotUnderTheBase));
        assert_eq!(base_spot(Module::Knob, &[1, 2], &[1, 2, 2]), Err(NoPlace::NotUnderTheBase), "a base without its own ports");
        assert_eq!(base_spot(Module::Knob, &base, &[1, 1, 4, 4]), Err(NoPlace::NoContact), "the base itself");
        assert_eq!(base_spot(Module::Knob, &base, &[1, 1, 3, 3]), Err(NoPlace::NotForThisKind(4)));
        assert_eq!(base_spot(Module::Roller, &base, &[1, 1, 3, 3]).map(|s| s.0), Ok(4));
    }

    /// The two ways the systems write the ports.
    #[test]
    fn ports_are_read_as_each_system_writes_them() {
        assert_eq!(ports_of_sysfs_name("2-1.12.3"), Some((2, vec![1, 12, 3])));
        assert_eq!(ports_of_sysfs_name("usb1"), None);
        assert_eq!(ports_of_sysfs_name("1-1.1:1.0"), None, "an interface");
        assert_eq!(ports_of_location_path("PCIROOT(0)#PCI(1400)#USBROOT(0)#USB(2)#USB(4)#USB(1)#USB(4)#USB(3)"), Some(vec![2, 4, 1, 4, 3]));
        assert_eq!(ports_of_location_path("PCIROOT(0)#PCI(1400)#USBROOT(0)"), None);
        assert_eq!(ports_of_location_path("ACPI(_SB_)#USB(X)"), None);
    }

    /// A point turned a quarter at a time comes back after four; a corner goes to the next corner.
    #[test]
    fn a_turn_goes_clockwise() {
        assert_eq!(turned_point(0.0, 0.0, 4.0, 2.0, 1), (2.0, 0.0), "top left to top right");
        assert_eq!(turned_point(4.0, 0.0, 4.0, 2.0, 1), (2.0, 4.0), "top right to bottom right");
        assert_eq!(turned_point(1.0, 0.5, 4.0, 2.0, 4), (1.0, 0.5));
        assert_eq!(turned_point(1.0, 0.5, 4.0, 2.0, 2), (3.0, 1.5));
    }
}
