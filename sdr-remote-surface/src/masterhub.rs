// SPDX-License-Identifier: GPL-2.0-or-later
//! The Cooler Master MasterHub: which module is which, how a module is put in software
//! mode, and what its input reports mean. Bytes in, controls out; no I/O here.
//!
//! Written from measurements on the modules (2026-12-07) and the MIT-licensed protocol
//! description of the openmasterhub project. Every module is its own USB HID device of
//! vendor 0x2516; a module is known by its serial number, never by its path (the path
//! changes when a module is put back).

use crate::InputValue;

/// USB vendor id of every MasterHub module.
pub const VENDOR_ID: u16 = 0x2516;

/// The device name in a mapping line.
pub const DEVICE: &str = "masterhub";

/// The side in pixels of the dial's screen: square, of which only the round part shows.
pub const DIAL_PIXELS: u32 = 240;

/// The side in pixels of the screen of a key: square. A key's layout is drawn for this size and
/// scaled to the keys of other panels.
pub const KEY_PIXELS: u32 = 72;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Module {
    /// The board the modules sit on. No controls; its ring can be put out (`RING_OFF`).
    Base,
    /// 15 keys with a screen each, five across (4x3 places on the base).
    Keypad,
    /// 5 faders (4x2 places on the base).
    Fader,
    /// 3 turn-and-press knobs (2x2 places on the base).
    Knob,
    /// 2 rollers side by side, as wide as the keypad's five keys (4x1 places on the base).
    Roller,
    /// One large knob with a round screen, which can be pressed (2x2 places on the base).
    Dial,
    /// Not a MasterHub module: a Streonor S6 Mini (six screen keys, three keys, three knobs),
    /// a panel of its own read by [`crate::streonor`]. Here so the panel screen handles both
    /// kinds alike.
    StreonorS6,
    /// Not a MasterHub module either: a Stream Dock N4 Pro (ten screen keys, four knobs), read by
    /// [`crate::n4pro`] with the S6's commands.
    N4Pro,
}

/// What a USB device is to the panels, by its vendor and product id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Known {
    /// A module or panel ThetisLink works.
    Module(Module),
    /// Of a vendor of ours, but a product that was never measured: said and left out.
    Unknown,
    /// Nothing of the panels.
    NotOurs,
}

/// The vendors whose devices can be panels: the MasterHub's, the S6 Mini's and the N4 Pro's. The
/// app's USB filter lists the same (a test there holds it to this).
pub const VENDORS: [u16; 3] = [VENDOR_ID, crate::streonor::VENDOR_ID, crate::n4pro::VENDOR_ID];

/// Which panel a device is, by its ids: one place for every front-end that looks for them.
pub fn known(vendor: u16, product: u16) -> Known {
    let module = match vendor {
        VENDOR_ID => Module::from_product_id(product),
        crate::streonor::VENDOR_ID => (product == crate::streonor::S6_MINI).then_some(Module::StreonorS6),
        crate::n4pro::VENDOR_ID => (product == crate::n4pro::N4_PRO).then_some(Module::N4Pro),
        _ => return Known::NotOurs,
    };
    module.map_or(Known::Unknown, Known::Module)
}

/// The panel of a module: a panel of its own on its own (by its serial), every MasterHub module
/// together.
pub fn panel_name(module: Module, serial: &str) -> String {
    if module.own_panel() {
        format!("{}:{serial}", module.device())
    } else {
        DEVICE.to_string()
    }
}

impl Module {
    /// Every kind, MasterHub modules and the panels of their own.
    pub const ALL: [Module; 8] = [
        Module::Base, Module::Keypad, Module::Fader, Module::Knob, Module::Roller, Module::Dial, Module::StreonorS6, Module::N4Pro,
    ];

    /// The device name of the module's mapping lines: a panel of its own has its own, every
    /// MasterHub module the MasterHub's.
    pub fn device(&self) -> &'static str {
        match self {
            Module::StreonorS6 => crate::streonor::DEVICE,
            Module::N4Pro => crate::n4pro::DEVICE,
            Module::Base | Module::Keypad | Module::Fader | Module::Knob | Module::Roller | Module::Dial => DEVICE,
        }
    }

    /// The turning controls of this kind a Layer carousel can be on: the outer knobs of an N4 Pro
    /// (so that its strip keeps three zones side by side next to the carousel's own), every knob
    /// of an S6 and of a knob module, the dial, and each roller. The one place that says so, for
    /// the file and for the setup.
    pub fn carousel_knobs(&self) -> &'static [&'static str] {
        match self {
            Module::N4Pro => &["knob0", "knob3"],
            Module::StreonorS6 | Module::Knob => &["knob0", "knob1", "knob2"],
            Module::Dial => &["dial"],
            Module::Roller => &["roller0", "roller1"],
            Module::Base | Module::Keypad | Module::Fader => &[],
        }
    }

    /// Whether a panel of this kind takes the vibration command: the one place that says so, for
    /// what is sent, what its thread does with it and what the settings show.
    pub fn vibrates(&self) -> bool {
        match self {
            Module::N4Pro => true,
            Module::StreonorS6 | Module::Base | Module::Keypad | Module::Fader | Module::Knob | Module::Roller | Module::Dial => false,
        }
    }

    /// The length of one input report, report number included: what one read asks for where the
    /// bytes come raw from the bus (the phone), so that a read is one report and not the next
    /// ones as well. The desktop's HID driver gives one report a read whatever is asked.
    pub fn input_report_len(&self) -> usize {
        match self {
            Module::Base | Module::Keypad | Module::Fader | Module::Knob | Module::Roller | Module::Dial => 64,
            Module::StreonorS6 | Module::N4Pro => 512,
        }
    }

    /// Whether the module is a panel of its own, known by its serial, and not one of the MasterHub's.
    pub fn own_panel(&self) -> bool {
        self.device() != DEVICE
    }

    /// The panel of its own whose mapping lines carry `device`.
    pub fn own_panel_of(device: &str) -> Option<Module> {
        Module::ALL.into_iter().find(|m| m.own_panel() && m.device() == device)
    }

    pub fn from_product_id(pid: u16) -> Option<Self> {
        match pid {
            0x01f6 => Some(Module::Base),
            0x01fe => Some(Module::Keypad),
            0x0200 => Some(Module::Fader),
            0x0202 => Some(Module::Knob),
            0x0204 => Some(Module::Roller),
            0x0206 => Some(Module::Dial),
            _ => None,
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            Module::Base => "Base",
            Module::Keypad => "15 keys",
            Module::Fader => "5 faders",
            Module::Knob => "3 knobs",
            Module::Roller => "2 rollers",
            Module::Dial => "Dial",
            Module::StreonorS6 => "Streonor S6 Mini",
            Module::N4Pro => "Stream Dock N4 Pro",
        }
    }

    /// The feature report that puts the module in software mode, for the modules that
    /// need it (their keys report nothing without it). Never the hardware-mode form
    /// (`.. 00`): after that a module ignores software mode until it is unplugged.
    /// Padded to 32 bytes by the sender.
    pub fn software_mode(&self) -> Option<&'static [u8]> {
        match self {
            Module::Keypad => Some(&[0x03, 0x3a, 0x01, 0x00]),
            Module::Dial => Some(&[0x03, 0x49, 0x01]),
            Module::Base | Module::Fader | Module::Knob | Module::Roller | Module::StreonorS6 | Module::N4Pro => None,
        }
    }
}

/// The range of a screen's brightness (percent), of either make.
pub const SCREEN_BRIGHTNESS: std::ops::RangeInclusive<u8> = 5..=100;

/// The FEATURE report that sets the brightness of a module's screens; the read-back of feature 0x03
/// shows it was taken, as with software mode. Only ever as a feature report: an OUTPUT report that
/// begins with the same second byte (`02 34`, `02 44`) starts a firmware update. Padded to 32 bytes
/// by the sender.
pub fn screen_brightness(module: Module, percent: u8) -> Option<[u8; 3]> {
    let percent = percent.clamp(*SCREEN_BRIGHTNESS.start(), *SCREEN_BRIGHTNESS.end());
    match module {
        Module::Keypad => Some([0x03, 0x34, percent]),
        Module::Dial => Some([0x03, 0x44, percent]),
        Module::Base | Module::Fader | Module::Knob | Module::Roller | Module::StreonorS6 | Module::N4Pro => None,
    }
}

/// The output reports that give the ring of the base a brightness in percent: its own colour cycle,
/// as at power on (mode 9), and at 0 out (one steady colour, black, brightness 0). The base keeps it
/// until its power goes.
pub fn ring(percent: u8) -> Vec<Vec<u8>> {
    let level = [0x02, 0x2e, 0, 0, percent.min(100)];
    let out: [&[u8]; 3] = [&[0x02, 0x2c, 0, 0, 1, 0], &[0x02, 0x2d, 0, 0, 0, 0, 0, 0], &level];
    let on: [&[u8]; 2] = [&[0x02, 0x2c, 0, 0, 9, 0], &level];
    let bodies = if percent == 0 { &out[..] } else { &on[..] };
    bodies
        .iter()
        .map(|body| {
            let mut r = vec![0u8; 64];
            r[..body.len()].copy_from_slice(body);
            r
        })
        .collect()
}

/// Did the module take the software-mode SET? It is applied only once feature 0x03 is
/// read back, and a refused SET reads back as nothing (measured: `03 00 ...`, 32 bytes).
pub fn software_mode_confirmed(read_back: &[u8]) -> bool {
    read_back.first() == Some(&0x03) && read_back.len() > 1
}

/// The state of one module between its reports: the keypad and the knob presses report
/// their whole state each time, the faders their five positions.
pub struct Decoder {
    module: Module,
    /// The key, knob-press and dial-press states, `None` until the first report: that
    /// one only sets where the controls are. A key held while the module was put back
    /// would otherwise read as a fresh press, and a PTT key would key again by itself.
    keys: Option<[bool; 15]>,
    knob_press: Option<[bool; 3]>,
    dial_press: Option<bool>,
    faders: Option<[u8; 5]>,
}

impl Decoder {
    pub fn new(module: Module) -> Self {
        Self { module, keys: None, knob_press: None, dial_press: None, faders: None }
    }

    /// What changed in this input report, as `(control, value)`, or `None` for a report
    /// this decoder does not know (another firmware, another module): the caller says so
    /// once, so a silent panel shows up in the log. The control names are the ones a
    /// mapping line stores (see [`control_name`]).
    ///
    /// The first report of a kind only sets the starting point: a fader report carries all
    /// five positions (sending them would move four functions nobody touched), and a key
    /// report the state of every key (a key held through putting the module back is not a
    /// new press).
    pub fn decode(&mut self, report: &[u8]) -> Option<Vec<(String, InputValue)>> {
        let mut out = Vec::new();
        if report.len() < 7 || report[0] != 0x01 {
            return None;
        }
        let at = |i: usize| report.get(i).copied().unwrap_or(0xff);
        match (self.module, report[1]) {
            (Module::Keypad, 0x34) => {
                let now: [bool; 15] = std::array::from_fn(|k| at(6 + k) == 1);
                if let Some(before) = self.keys {
                    for k in 0..15 {
                        if now[k] != before[k] {
                            out.push((control_name("key", k), InputValue::Press(now[k])));
                        }
                    }
                }
                self.keys = Some(now);
            }
            (Module::Fader, 0x2a) => {
                let now = [at(6), at(7), at(8), at(9), at(10)];
                if let Some(before) = self.faders {
                    for f in 0..5 {
                        if now[f] != before[f] && now[f] <= 100 {
                            out.push((control_name("fader", f), InputValue::Absolute(now[f] as f32 / 100.0)));
                        }
                    }
                }
                self.faders = Some(now);
            }
            (Module::Roller, 0x2a) => {
                // Byte 6 the right roller, byte 7 the left; 0 away, 1 toward, 0xff still.
                for (index, byte) in [(0, 7), (1, 6)] {
                    match at(byte) {
                        0 => out.push((control_name("roller", index), InputValue::Relative(1))),
                        1 => out.push((control_name("roller", index), InputValue::Relative(-1))),
                        _ => {}
                    }
                }
            }
            (Module::Knob, 0x2a) if at(4) == 0x00 => {
                // Knob 0 bottom left, 1 bottom right, 2 top (the LED order too);
                // 1 clockwise, 0 the other way, 0xff still.
                for k in 0..3 {
                    match at(6 + k) {
                        1 => out.push((control_name("knob", k), InputValue::Relative(1))),
                        0 => out.push((control_name("knob", k), InputValue::Relative(-1))),
                        _ => {}
                    }
                }
            }
            (Module::Knob, 0x2a) if at(4) == 0x03 => {
                let now: [bool; 3] = std::array::from_fn(|k| at(6 + k) == 1);
                if let Some(before) = self.knob_press {
                    for k in 0..3 {
                        if now[k] != before[k] {
                            out.push((control_name("knobpress", k), InputValue::Press(now[k])));
                        }
                    }
                }
                self.knob_press = Some(now);
            }
            (Module::Dial, 0x44) if at(4) == 0x03 => match at(6) {
                // The other way round from the knobs: 0 clockwise.
                0 => out.push(("dial".to_string(), InputValue::Relative(1))),
                1 => out.push(("dial".to_string(), InputValue::Relative(-1))),
                _ => {}
            },
            (Module::Dial, 0x44) if at(4) == 0x04 => {
                let down = at(6) == 1;
                if self.dial_press.is_some_and(|before| before != down) {
                    out.push(("dialpress".to_string(), InputValue::Press(down)));
                }
                self.dial_press = Some(down);
            }
            _ => return None,
        }
        Some(out)
    }
}

/// A JPEG for one screen as the output reports to write: report 0x02, 320 bytes each,
/// 312 bytes of JPEG per report, the last one flagged (measured on both modules). `key` is
/// the keypad key, 0 for the dial. Baseline JFIF, upright, not mirrored.
pub fn image_reports(module: Module, key: u8, jpeg: &[u8]) -> Vec<Vec<u8>> {
    let cmd = match module {
        Module::Keypad => 0x36,
        Module::Dial => 0x45,
        _ => return Vec::new(),
    };
    let index = if module == Module::Dial { 0 } else { key };
    let chunks: Vec<&[u8]> = jpeg.chunks(312).collect();
    chunks
        .iter()
        .enumerate()
        .map(|(seq, c)| {
            let mut out = vec![0u8; 320];
            out[0] = 0x02;
            out[1] = cmd;
            out[2..4].copy_from_slice(&(seq as u16).to_le_bytes());
            out[4..6].copy_from_slice(&(c.len() as u16).to_le_bytes());
            out[6] = index;
            out[7] = (seq + 1 == chunks.len()) as u8;
            out[8..8 + c.len()].copy_from_slice(c);
            out
        })
        .collect()
}

/// The LEDs of a fader or knob module: one static colour and a brightness (0..=100) per LED
/// (index 0..4 faders from the left, 0..2 knobs bottom left, bottom right, top), not stored in
/// the module (it goes back to its own colours when put back, so this is sent at every
/// appearance). 64-byte reports.
pub fn led_reports(module: Module, leds: &[([u8; 3], u8)]) -> Vec<Vec<u8>> {
    let group = match module {
        Module::Fader => 1u8,
        Module::Knob => 2,
        _ => return Vec::new(),
    };
    let mut out = Vec::new();
    for (i, (c, brightness)) in leds.iter().enumerate() {
        for body in [
            vec![0x02, 0x2c, group, i as u8, 1, 0],
            vec![0x02, 0x2d, group, i as u8, c[0], c[1], c[2], 0],
            vec![0x02, 0x2e, group, i as u8, (*brightness).min(100)],
        ] {
            let mut r = vec![0u8; 64];
            r[..body.len()].copy_from_slice(&body);
            out.push(r);
        }
    }
    out
}

/// The name of a control in a mapping line: the part and its index, `fader2`, `key14`.
pub fn control_name(part: &str, index: usize) -> String {
    format!("{part}{index}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every kind is found by its ids, a product of ours that was never measured is said, and
    /// every other device is not ours; each vendor of [`VENDORS`] has a panel.
    #[test]
    fn a_device_is_known_by_its_ids() {
        let ids = [
            (VENDOR_ID, 0x01f6, Module::Base),
            (VENDOR_ID, 0x01fe, Module::Keypad),
            (VENDOR_ID, 0x0200, Module::Fader),
            (VENDOR_ID, 0x0202, Module::Knob),
            (VENDOR_ID, 0x0204, Module::Roller),
            (VENDOR_ID, 0x0206, Module::Dial),
            (crate::streonor::VENDOR_ID, crate::streonor::S6_MINI, Module::StreonorS6),
            (crate::n4pro::VENDOR_ID, crate::n4pro::N4_PRO, Module::N4Pro),
        ];
        for m in Module::ALL {
            let (v, p, _) = ids.iter().find(|i| i.2 == m).expect("every kind has its ids");
            assert_eq!(known(*v, *p), Known::Module(m));
        }
        for v in VENDORS {
            assert!(ids.iter().any(|i| i.0 == v), "{v:04x}");
            assert_eq!(known(v, 0x7777), Known::Unknown, "{v:04x}");
        }
        assert_eq!(known(0x046d, 0x0825), Known::NotOurs);
    }

    /// A report as the module sends it: the first bytes, then zeros up to 64.
    fn report(head: &[u8]) -> Vec<u8> {
        let mut r = head.to_vec();
        r.resize(Module::Keypad.input_report_len(), 0);
        r
    }

    fn input(c: &str, v: InputValue) -> (String, InputValue) {
        (c.to_string(), v)
    }

    #[test]
    fn every_module_is_known_by_its_product_id() {
        for (pid, m) in [
            (0x01f6, Module::Base),
            (0x01fe, Module::Keypad),
            (0x0200, Module::Fader),
            (0x0202, Module::Knob),
            (0x0204, Module::Roller),
            (0x0206, Module::Dial),
        ] {
            assert_eq!(Module::from_product_id(pid), Some(m));
        }
        assert_eq!(Module::from_product_id(0x0201), None);
    }

    #[test]
    fn software_mode_is_only_ever_switched_on() {
        assert_eq!(Module::Keypad.software_mode(), Some(&[0x03, 0x3a, 0x01, 0x00][..]));
        assert_eq!(Module::Dial.software_mode(), Some(&[0x03, 0x49, 0x01][..]));
        for m in [Module::Base, Module::Fader, Module::Knob, Module::Roller] {
            assert_eq!(m.software_mode(), None);
        }
        let mut read_back = vec![0x03];
        read_back.resize(32, 0);
        assert!(software_mode_confirmed(&read_back));
        assert!(!software_mode_confirmed(&[]));
        assert!(!software_mode_confirmed(&[0x03]));
    }

    /// The brightness goes as feature report 0x03, inside its range; and no output report of ours
    /// begins as a firmware update does (`02 34`, `02 44`).
    #[test]
    fn the_brightness_is_never_an_output_report() {
        assert_eq!(screen_brightness(Module::Keypad, 60), Some([0x03, 0x34, 60]));
        assert_eq!(screen_brightness(Module::Dial, 60), Some([0x03, 0x44, 60]));
        assert_eq!((screen_brightness(Module::Keypad, 0), screen_brightness(Module::Dial, 255)), (Some([0x03, 0x34, 5]), Some([0x03, 0x44, 100])));
        let bodies = |percent| ring(percent).iter().map(|r| r[..8].to_vec()).collect::<Vec<_>>();
        assert_eq!(bodies(0), [[2, 0x2c, 0, 0, 1, 0, 0, 0], [2, 0x2d, 0, 0, 0, 0, 0, 0], [2, 0x2e, 0, 0, 0, 0, 0, 0]], "out");
        for (percent, level) in [(1, 1), (60, 60), (100, 100), (255, 100)] {
            assert_eq!(bodies(percent), [[2, 0x2c, 0, 0, 9, 0, 0, 0], [2, 0x2e, 0, 0, level, 0, 0, 0]], "its colour cycle");
        }
        for m in [Module::Base, Module::Keypad, Module::Fader, Module::Knob, Module::Roller, Module::Dial, Module::StreonorS6, Module::N4Pro] {
            assert_eq!(screen_brightness(m, 50).is_some(), matches!(m, Module::Keypad | Module::Dial), "{m:?}");
            let all = [ring(0), ring(60), led_reports(m, &[([1, 2, 3], 4); 5]), image_reports(m, 0, &[0xaa; 700])].concat();
            for r in all {
                assert!(r[0] == 0x02 && r[1] != 0x34 && r[1] != 0x44, "{m:?}: {:02x?}", &r[..4]);
            }
        }
    }

    /// Every kind is in `ALL` once, and each panel of its own is found by its device name.
    #[test]
    fn every_kind_is_listed_and_found_by_its_device() {
        use Module::*;
        // A new kind stops the build here, beside the list.
        let _listed = |m: Module| match m {
            Base | Keypad | Fader | Knob | Roller | Dial | StreonorS6 | N4Pro => (),
        };
        let kinds: std::collections::BTreeSet<String> = Module::ALL.iter().map(|m| format!("{m:?}")).collect();
        assert_eq!(kinds.len(), 8);
        assert_eq!(Module::own_panel_of("streonor"), Some(StreonorS6));
        assert_eq!(Module::own_panel_of("n4pro"), Some(N4Pro));
        assert_eq!(Module::own_panel_of(DEVICE), None, "the MasterHub is not a panel of its own");
        assert!(Module::ALL.iter().filter(|m| !m.own_panel()).all(|m| m.device() == DEVICE));
    }

    /// Keys 3 and 14 down, then 3 up: measured layout `01 34 11 00 02 0f` + 15 states.
    #[test]
    fn a_key_reports_its_edges() {
        let mut d = Decoder::new(Module::Keypad);
        assert_eq!(d.decode(&report(&[0x01, 0x34, 0x11, 0x00, 0x02, 0x0f])), Some(vec![]), "the first report is the start");
        let mut down = report(&[0x01, 0x34, 0x11, 0x00, 0x02, 0x0f]);
        down[6 + 3] = 1;
        down[6 + 14] = 1;
        assert_eq!(d.decode(&down), Some(vec![input("key3", InputValue::Press(true)), input("key14", InputValue::Press(true))]));
        assert_eq!(d.decode(&down), Some(vec![]));
        down[6 + 3] = 0;
        assert_eq!(d.decode(&down), Some(vec![input("key3", InputValue::Press(false))]));
    }

    /// Measured: `01 2a 07 00 02 05` + five positions 0..100.
    #[test]
    fn a_fader_reports_where_it_moved_after_the_first_report() {
        let mut d = Decoder::new(Module::Fader);
        assert_eq!(d.decode(&report(&[0x01, 0x2a, 0x07, 0x00, 0x02, 0x05, 49, 45, 47, 50, 42])), Some(vec![]));
        assert_eq!(
            d.decode(&report(&[0x01, 0x2a, 0x07, 0x00, 0x02, 0x05, 49, 45, 47, 50, 100])), Some(vec![input("fader4", InputValue::Absolute(1.0))]));
        assert_eq!(d.decode(&report(&[0x01, 0x2a, 0x07, 0x00, 0x02, 0x05, 0, 45, 47, 50, 100])), Some(vec![input("fader0", InputValue::Absolute(0.0))]));
    }

    /// Measured: byte 6 the right roller, byte 7 the left, 0 away, 1 toward.
    #[test]
    fn a_roller_reports_a_step() {
        let mut d = Decoder::new(Module::Roller);
        let mut r = report(&[0x01, 0x2a, 0x04, 0x00, 0x00, 0x02, 0xff, 0x00]);
        assert_eq!(d.decode(&r), Some(vec![input("roller0", InputValue::Relative(1))]));
        r[6] = 1;
        r[7] = 0xff;
        assert_eq!(d.decode(&r), Some(vec![input("roller1", InputValue::Relative(-1))]));
    }

    /// Measured: turn `01 2a 05 00 00 03` + 1 clockwise / 0 other way / ff still per knob;
    /// press `01 2a 05 00 03 03` + states.
    #[test]
    fn a_knob_reports_turns_and_presses() {
        let mut d = Decoder::new(Module::Knob);
        d.decode(&report(&[0x01, 0x2a, 0x05, 0x00, 0x03, 0x03, 0x00, 0x00, 0x00]));
        assert_eq!(d.decode(&report(&[0x01, 0x2a, 0x05, 0x00, 0x00, 0x03, 0x00, 0xff, 0x01])), Some(vec![input("knob0", InputValue::Relative(-1)), input("knob2", InputValue::Relative(1))]));
        assert_eq!(d.decode(&report(&[0x01, 0x2a, 0x05, 0x00, 0x03, 0x03, 0x01, 0x00, 0x00])), Some(vec![input("knobpress0", InputValue::Press(true))]));
        assert_eq!(d.decode(&report(&[0x01, 0x2a, 0x05, 0x00, 0x03, 0x03, 0x00, 0x00, 0x00])), Some(vec![input("knobpress0", InputValue::Press(false))]));
    }

    /// Measured: turn `01 44 .. .. 03` byte 6 0 clockwise / 1 the other way; button `.. 04`.
    #[test]
    fn the_dial_reports_turns_and_its_button() {
        let mut d = Decoder::new(Module::Dial);
        d.decode(&report(&[0x01, 0x44, 0x03, 0x00, 0x04, 0x01, 0x00]));
        assert_eq!(d.decode(&report(&[0x01, 0x44, 0x03, 0x00, 0x03, 0x01, 0x00])), Some(vec![input("dial", InputValue::Relative(1))]));
        assert_eq!(d.decode(&report(&[0x01, 0x44, 0x03, 0x00, 0x03, 0x01, 0x01])), Some(vec![input("dial", InputValue::Relative(-1))]));
        assert_eq!(d.decode(&report(&[0x01, 0x44, 0x03, 0x00, 0x04, 0x01, 0x01])), Some(vec![input("dialpress", InputValue::Press(true))]));
        // The button reports its state; only a change is a press.
        assert_eq!(d.decode(&report(&[0x01, 0x44, 0x03, 0x00, 0x04, 0x01, 0x01])), Some(vec![]));
        assert_eq!(d.decode(&report(&[0x01, 0x44, 0x03, 0x00, 0x04, 0x01, 0x00])), Some(vec![input("dialpress", InputValue::Press(false))]));
    }

    /// Every control the decoder names turns exactly when it does not report presses, so only
    /// a turning control can be shown on another screen. The reports are every kind the
    /// decoder knows with every state, so a new control in one of them is seen here; a new
    /// kind of report is added to the list below with the decoder.
    #[test]
    fn a_control_turns_exactly_when_it_is_not_pressed() {
        use Module::*;
        let modules = [Base, Keypad, Fader, Knob, Roller, Dial];
        // A new module stops the build here, beside the list above.
        let _listed = |m: Module| match m {
            Base | Keypad | Fader | Knob | Roller | Dial => (),
            // Read by `streonor::decode` and `n4pro::decode`; the same check is in their tests.
            StreonorS6 | N4Pro => (),
        };
        let mut seen = std::collections::BTreeMap::new();
        for m in modules {
            for kind in [0x2a, 0x34, 0x44] {
                for sub in 0..=4u8 {
                    let mut d = Decoder::new(m);
                    for fill in [0u8, 1, 0, 0xff, 100, 1] {
                        let mut r = report(&[0x01, kind, 0x11, 0x00, sub, 0x0f]);
                        r[6..].fill(fill);
                        for (control, value) in d.decode(&r).unwrap_or_default() {
                            seen.insert(control, matches!(value, InputValue::Press(_)));
                        }
                    }
                }
            }
        }
        for prefix in ["key", "fader", "roller", "knob", "knobpress", "dial", "dialpress"] {
            assert!(seen.keys().any(|c| c.trim_end_matches(|ch: char| ch.is_ascii_digit()) == prefix), "{prefix} not reported: {seen:?}");
        }
        for (control, pressed) in &seen {
            assert_eq!(crate::mapping::turns(control), !pressed, "{control}");
        }
    }

    #[test]
    fn a_report_it_does_not_know_is_said_to_be_unknown() {
        assert_eq!(Decoder::new(Module::Base).decode(&report(&[0x01, 0x2b, 0x01, 0x00, 0x01])), None);
        assert_eq!(Decoder::new(Module::Fader).decode(&report(&[0x02, 0x2a])), None);
        assert_eq!(Decoder::new(Module::Keypad).decode(&[0x01, 0x34]), None);
        assert_eq!(Decoder::new(Module::Keypad).decode(&report(&[0x01, 0x35, 0x11, 0x00, 0x02, 0x0f])), None);
        assert_eq!(Decoder::new(Module::Knob).decode(&report(&[0x01, 0x2a, 0x05, 0x00, 0x02, 0x03])), None);
    }

    /// A key is down at exactly 1: a report cut short reads the missing keys as up, never
    /// as a press that nobody made.
    #[test]
    fn a_short_keypad_report_presses_nothing_extra() {
        let mut d = Decoder::new(Module::Keypad);
        d.decode(&report(&[0x01, 0x34, 0x11, 0x00, 0x02, 0x0f]));
        assert_eq!(
            d.decode(&[0x01, 0x34, 0x11, 0x00, 0x02, 0x0f, 0x00, 0x00, 0x00, 0x01]),
            Some(vec![input("key3", InputValue::Press(true))])
        );
    }

    /// A fader value outside 0..100 is not a position.
    #[test]
    fn a_fader_value_above_100_is_left_out() {
        let mut d = Decoder::new(Module::Fader);
        d.decode(&report(&[0x01, 0x2a, 0x07, 0x00, 0x02, 0x05, 10, 10, 10, 10, 10]));
        assert_eq!(d.decode(&report(&[0x01, 0x2a, 0x07, 0x00, 0x02, 0x05, 10, 10, 10, 10, 101])), Some(vec![]));
    }

    /// A key held while the module is put back: the first report has it down, and that is
    /// where the key is, not a press. Only a change after it is.
    #[test]
    fn a_key_held_through_putting_the_module_back_is_no_press() {
        for (module, held) in [
            (Module::Keypad, report(&[0x01, 0x34, 0x11, 0x00, 0x02, 0x0f, 1])),
            (Module::Knob, report(&[0x01, 0x2a, 0x05, 0x00, 0x03, 0x03, 1, 0, 0])),
            (Module::Dial, report(&[0x01, 0x44, 0x03, 0x00, 0x04, 0x01, 1])),
        ] {
            let mut d = Decoder::new(module);
            assert_eq!(d.decode(&held), Some(vec![]), "{module:?}");
        }
    }

    /// Measured: 320-byte reports, 312 bytes of JPEG each, sequence and length little
    /// endian, the key at byte 6 (0 for the dial), the last one flagged.
    #[test]
    fn an_image_goes_out_in_312_byte_pieces() {
        let jpeg: Vec<u8> = (0..700u32).map(|i| i as u8).collect();
        let r = image_reports(Module::Keypad, 14, &jpeg);
        assert_eq!(r.len(), 3);
        assert!(r.iter().all(|p| p.len() == 320));
        assert_eq!(&r[0][..8], &[0x02, 0x36, 0, 0, 0x38, 0x01, 14, 0]);
        assert_eq!(&r[2][..8], &[0x02, 0x36, 2, 0, 76, 0, 14, 1]);
        assert_eq!(&r[1][8..10], &jpeg[312..314]);
        assert_eq!(image_reports(Module::Dial, 9, &jpeg)[0][..8], [0x02, 0x45, 0, 0, 0x38, 0x01, 0, 0]);
        assert!(image_reports(Module::Fader, 0, &jpeg).is_empty());
    }

    /// Measured: static mode, the colour, the brightness (60 from the maker's software), per
    /// LED; group 1 faders, 2 knobs. A brightness over 100 goes as 100.
    #[test]
    fn leds_get_a_static_colour_each() {
        let r = led_reports(Module::Knob, &[([1, 2, 3], 60), ([4, 5, 6], 0)]);
        assert_eq!(r.len(), 6);
        assert_eq!(&r[0][..6], &[0x02, 0x2c, 2, 0, 1, 0]);
        assert_eq!(&r[2][..5], &[0x02, 0x2e, 2, 0, 60]);
        assert_eq!(&r[4][..8], &[0x02, 0x2d, 2, 1, 4, 5, 6, 0]);
        assert_eq!(&r[5][..5], &[0x02, 0x2e, 2, 1, 0]);
        assert_eq!(led_reports(Module::Fader, &[([0, 0, 0], 200)])[2][4], 100);
        assert_eq!(led_reports(Module::Fader, &[([0, 0, 0], 60)])[0][2], 1);
        assert!(led_reports(Module::Keypad, &[([0, 0, 0], 60)]).is_empty());
    }
}
