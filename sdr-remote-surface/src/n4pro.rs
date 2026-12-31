// SPDX-License-Identifier: GPL-2.0-or-later
//! The Stream Dock N4 Pro (sold as Movatrix among others): what differs from the Streonor S6
//! Mini, whose commands it shares (`CRT`, `ACK`, `CONNECT`, `LIG`, `BAT`/`STP`, in
//! [`crate::streonor`]). Bytes in, controls out; no I/O here.
//!
//! Measured on the panel (2026-12-15, Windows): its ids, the report (`ACK\0\0OK\0\0`, code in
//! byte 9 and state in byte 10), the ten keys (1-5 top row, 6-10 bottom, each with a release),
//! the four knobs (one report per click) and their presses, which have no release, and the touch
//! strip: a finger down is code 0x00 with its x (bytes 11-12, big-endian, 0 left to about 800
//! right), then `ACK\0ARX` reports with the x (bytes 10-11) while it moves, and at the end a tap
//! (0x40-0x43 for zone 1-4, left to right) or a swipe (0x38, the same code both ways). Seen on the
//! panel with build 92: the key pictures (112x112 JPEG, turned half a turn, picture numbers 11-15
//! for the top row and 6-10 for the bottom row, unlike the input codes), the brightness and the
//! vibration command (`QUCMD`, six settings at once). Taken from public protocol descriptions, and
//! seen on the panel with build 93: a strip zone's picture (four zones of 176x112, picture
//! numbers 1-4, turned the same, JPEG taken) and the knob rings (`SETLB` with red, green and blue
//! per ring, `LBLIG` with their brightness 0-100), true in colour from brightness 2 up. No code
//! taken over.

use crate::InputValue;

/// USB vendor id of the panel.
pub const VENDOR_ID: u16 = 0x5548;
/// Product id of the N4 Pro as measured; the other ids it is said to come with are not known here
/// until one is measured.
pub const N4_PRO: u16 = 0x1021;
/// The device name in a mapping line.
pub const DEVICE: &str = "n4pro";
/// The screen keys are 112x112; a picture goes half a turn round.
pub const KEY_PIXELS: u32 = 112;
/// The number of screen keys.
pub const SCREEN_KEYS: u8 = 10;
/// The zones of the touch strip, each a screen after the keys (`strip0`..`strip3`, left to right).
pub const STRIP_ZONES: u8 = 4;
/// A zone of the strip is this wide, and as high as a key.
pub const ZONE_WIDTH: u32 = 176;
/// The strip behind its zones, as one picture (`BGPIC`) under them: a screen after the zones. Measured
/// on the panel (2026-12-17): the zones lie over it, a zone cleared (`CLE`) shows it, a new one
/// leaves the zones as they are, and taking it away (`BGCLE`) leaves the zones too.
pub const STRIP_SCREEN: u8 = SCREEN_KEYS + STRIP_ZONES;
/// The strip's picture is this wide and high.
pub const STRIP_WIDTH: u32 = 800;
pub const STRIP_HEIGHT: u32 = 148;
/// Where the zones are on it: zone `z` from `ZONE_LEFT + z * ZONE_PITCH`, `ZONE_WIDTH` wide. Read
/// from a photo of the panel with zone 1 over the strip's picture (its left edge some 8 pixels in);
/// spread evenly over the width.
pub const ZONE_PITCH: u32 = 200;
pub const ZONE_LEFT: u32 = 12;
/// The number of knob rings, left to right.
pub const RINGS: usize = 4;
/// The lowest brightness above off at which a ring still shows its colour, seen on the panel: below
/// it the colour, dimmed to a few steps of 255, is no longer the colour.
pub const RING_LEAST: f32 = 2.0;
/// A swipe counts when the finger moved at least this far (the strip is about 800 wide); a
/// shorter one gives nothing.
pub const SWIPE_LEAST: u16 = 100;
/// A swipe is reported in steps of this many pixels, so that its length goes along: a whole
/// strip is about a hundred of them, the shortest that counts (`SWIPE_LEAST`) twelve.
pub const SWIPE_UNIT: i32 = 8;
/// The knob presses: they report a press and never its release.
const KNOB_PRESSES: [(u8, &str); 4] = [(0x37, "knobpress0"), (0x35, "knobpress1"), (0x33, "knobpress2"), (0x36, "knobpress3")];

/// The picture number of screen `screen`: keys 0..=9 (top row first) 11..=15 on top and 6..=10
/// below, the strip's zones 10..=13 1..=4.
pub fn picture_number(screen: u8) -> Option<u8> {
    match screen {
        0..=4 => Some(screen + 11),
        5..=9 => Some(screen + 1),
        10..=13 => Some(screen - 9),
        _ => None,
    }
}

/// Whether screen `screen` is a zone of the strip, not a key.
pub fn is_zone(screen: u8) -> bool {
    (SCREEN_KEYS..SCREEN_KEYS + STRIP_ZONES).contains(&screen)
}

/// A picture on screen `screen` (a key, a zone of the strip, or the strip behind them). An empty
/// picture clears a zone (so that the strip behind it shows) and the strip; nothing for a screen
/// that is not there.
pub fn image_reports(screen: u8, jpeg: &[u8]) -> Vec<Vec<u8>> {
    use crate::streonor::command;
    match (screen, jpeg.is_empty(), picture_number(screen)) {
        (STRIP_SCREEN, true, _) => vec![command(&[b'B', b'G', b'C', b'L', b'E', 3, 0])],
        (STRIP_SCREEN, false, _) => strip_reports(jpeg),
        (_, true, Some(n)) if is_zone(screen) => vec![command(&[b'C', b'L', b'E', 0, 0, 0, n]), command(b"STP")],
        (_, _, Some(n)) => crate::streonor::picture_reports(n, jpeg),
        _ => Vec::new(),
    }
}

/// The strip's picture: `BGPIC` with its size and its place (the whole strip), the JPEG in reports of
/// 1024 bytes after report id 0, then `STP`.
fn strip_reports(jpeg: &[u8]) -> Vec<Vec<u8>> {
    let mut head = b"BGPIC".to_vec();
    head.extend((jpeg.len() as u32).to_be_bytes());
    for v in [0u16, 0, STRIP_WIDTH as u16, STRIP_HEIGHT as u16] {
        head.extend(v.to_be_bytes());
    }
    head.extend([0, 0]);
    let mut out = vec![crate::streonor::command(&head)];
    for chunk in jpeg.chunks(1024) {
        let mut r = vec![0u8; 1025];
        r[1..1 + chunk.len()].copy_from_slice(chunk);
        out.push(r);
    }
    out.push(crate::streonor::command(b"STP"));
    out
}

/// Vibration of the panel on (`true`) or off: one command that writes six settings, the other
/// five as the maker's software sends them. The panel is taken to keep it.
pub fn vibration(on: bool) -> Vec<u8> {
    let level = if on { 0x11 } else { 0xff };
    crate::streonor::command(&[b'Q', b'U', b'C', b'M', b'D', 0x1f, 0x11, 0x00, level, 0x00, 0x11])
}

/// The knob rings in their colours, left to right: one command, red, green and blue per ring.
pub fn rings(colours: [[u8; 3]; RINGS]) -> Vec<u8> {
    let mut body = b"SETLB".to_vec();
    body.extend(colours.iter().flatten());
    crate::streonor::command(&body)
}

/// The rings' colours from the LEDs a front-end works out (`panel_leds`), each colour and its
/// brightness 0..=100: the colour dimmed by its brightness, for the rings have one brightness
/// together (`ring_brightness`: 100 while any ring has a colour, 0 while all are black, for then
/// the panel shows a glow of its own). A ring without an LED is dark.
pub fn ring_colours(leds: &[([u8; 3], u8)]) -> [[u8; 3]; RINGS] {
    let mut out = [[0u8; 3]; RINGS];
    for (ring, (colour, brightness)) in out.iter_mut().zip(leds) {
        let b = u16::from((*brightness).min(100));
        *ring = colour.map(|c| (u16::from(c) * b / 100) as u8);
    }
    out
}

/// The brightness of the knob rings, in percent.
pub fn ring_brightness(percent: u8) -> Vec<u8> {
    crate::streonor::command(&[b'L', b'B', b'L', b'I', b'G', percent.min(100)])
}

/// Whether a control of this panel reports its release: not a knob press, and not a zone of the
/// strip, which reports only that a tap ended. Also of a place of a swipe list past the four knobs
/// (`knobpress4`, `strip5`): that is a knob's press or a zone, swiped there.
pub fn reports_release(control: &str) -> bool {
    let numbered = |part: &str| control.strip_prefix(part).is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    !numbered("knobpress") && !numbered("strip")
}

/// Where a finger on the strip came down and where it was last; what a swipe's direction is
/// read from, for the panel says only that one ended.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Touch {
    down: Option<u16>,
    last: Option<u16>,
}

/// Whether `control` of a panel with mapping lines of `device` never reports its release, so a
/// function held while it is down (a PTT) cannot go there: a knob press of this panel.
pub fn has_no_release(device: &str, control: &str) -> bool {
    device == DEVICE && !reports_release(control)
}

/// What an input report means, as `(control, value)`, or `None` for a report not known here: the
/// caller says so once. The screen keys are `key0`..`key9` (left to right, top row first), the
/// knobs `knob0`..`knob3` (left to right) with their presses `knobpress0`..`knobpress3`. A turn
/// right is +1. A knob press is a press and its release at once, for it never reports the release;
/// so is a tap on a zone of the strip (`strip0`..`strip3`). A swipe is `swipe`, +1 to the right,
/// read from where the finger came down and where it was last (`touch`); one whose start was not
/// seen, or that moved less than `SWIPE_LEAST`, gives nothing.
pub fn decode(touch: &mut Touch, report: &[u8]) -> Option<Vec<(String, InputValue)>> {
    let at = |i: usize| report.get(i..i + 2).map(|b| u16::from_be_bytes([b[0], b[1]]));
    if report.len() >= 12 && &report[0..7] == b"ACK\0ARX" {
        touch.last = at(10).or(touch.last);
        return Some(Vec::new());
    }
    if report.len() < 11 || &report[0..9] != b"ACK\0\0OK\0\0" {
        return None;
    }
    let (code, state) = (report[9], report[10]);
    match code {
        0x00 => {
            *touch = Touch { down: at(11), last: None };
            return Some(Vec::new());
        }
        0x40..=0x43 => {
            *touch = Touch::default();
            let name = format!("strip{}", code - 0x40);
            return Some(vec![(name.clone(), InputValue::Press(true)), (name, InputValue::Press(false))]);
        }
        0x38 | 0x39 => {
            let swipe = match std::mem::take(touch) {
                Touch { down: Some(from), last: Some(to) } => {
                    let moved = i32::from(to) - i32::from(from);
                    (moved.abs() >= i32::from(SWIPE_LEAST)).then(|| (moved / SWIPE_UNIT).clamp(-127, 127) as i8)
                }
                _ => None,
            };
            return Some(swipe.map(|steps| vec![("swipe".to_string(), InputValue::Relative(steps))]).unwrap_or_default());
        }
        _ => {}
    }
    let turn = |knob: u8, steps: i8| Some(vec![(format!("knob{knob}"), InputValue::Relative(steps))]);
    if let Some((_, name)) = KNOB_PRESSES.iter().find(|(c, _)| *c == code) {
        return Some(vec![(name.to_string(), InputValue::Press(true)), (name.to_string(), InputValue::Press(false))]);
    }
    match code {
        1..=10 => Some(vec![(format!("key{}", code - 1), InputValue::Press(state != 0))]),
        0xa0 => turn(0, -1),
        0xa1 => turn(0, 1),
        0x50 => turn(1, -1),
        0x51 => turn(1, 1),
        0x90 => turn(2, -1),
        0x91 => turn(2, 1),
        0x70 => turn(3, -1),
        0x71 => turn(3, 1),
        _ => None,
    }
}

/// Turns an RGB picture half a turn, as the panel wants it: the last pixel first. A turn of half
/// round is the same for any width and height.
pub fn rotate_half(rgb: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; rgb.len()];
    let n = rgb.len() / 3;
    for i in 0..n {
        let to = (n - 1 - i) * 3;
        out[to..to + 3].copy_from_slice(&rgb[i * 3..i * 3 + 3]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The strip's commands as measured with them on the panel: `BGPIC` with the length and the whole
    /// strip as its place, `BGCLE` for an empty one, `CLE` with the zone's picture number for an
    /// empty zone; a key's empty picture is nothing.
    #[test]
    fn the_strip_and_its_zones_are_written_and_cleared() {
        use crate::streonor::command;
        // A picture whose every byte tells where it is, so a block lost, moved or emptied shows.
        let jpeg: Vec<u8> = (0..2500u32).map(|i| (i % 251) as u8 + 1).collect();
        let r = image_reports(STRIP_SCREEN, &jpeg);
        assert_eq!(r.len(), 5, "the command, three of 1024, STP");
        assert!(r.iter().all(|x| x.len() == 1025), "each of them 1025 bytes long");
        assert_eq!(r[0], command(&[b'B', b'G', b'P', b'I', b'C', 0, 0, 9, 196, 0, 0, 0, 0, 3, 32, 0, 148, 0, 0]));
        let mut back = Vec::new();
        for (n, block) in r[1..4].iter().enumerate() {
            assert_eq!(block[0], 0, "report id 0 before block {n}");
            back.extend_from_slice(&block[1..]);
        }
        assert_eq!(&back[..2500], &jpeg[..], "the whole picture, in order");
        assert!(back[2500..].iter().all(|b| *b == 0), "the last block padded with nothing else");
        assert_eq!(r[4], command(b"STP"));
        assert_eq!(image_reports(STRIP_SCREEN, &[]), [command(&[b'B', b'G', b'C', b'L', b'E', 3, 0])], "BGCLE alone");
        for (zone, number) in [(10u8, 1u8), (11, 2), (12, 3), (13, 4)] {
            assert_eq!(image_reports(zone, &[]), [command(&[b'C', b'L', b'E', 0, 0, 0, number]), command(b"STP")], "zone {zone}");
        }
        assert!(image_reports(0, &[]).is_empty(), "a key has nothing to clear");
        assert_eq!(image_reports(10, &jpeg), crate::streonor::picture_reports(1, &jpeg), "a zone's picture as before");
    }

    fn report(code: u8, state: u8) -> Vec<u8> {
        let mut r = vec![0u8; crate::masterhub::Module::N4Pro.input_report_len()];
        r[..9].copy_from_slice(b"ACK\0\0OK\0\0");
        r[9] = code;
        r[10] = state;
        r
    }

    /// The codes as measured on the panel.
    #[test]
    fn each_measured_code_is_its_control() {
        let all = |code, state| decode(&mut Touch::default(), &report(code, state)).unwrap();
        let one = |code, state| all(code, state).remove(0);
        assert_eq!(one(1, 1), ("key0".to_string(), InputValue::Press(true)));
        assert_eq!(one(5, 0), ("key4".to_string(), InputValue::Press(false)));
        assert_eq!(one(6, 1), ("key5".to_string(), InputValue::Press(true)));
        assert_eq!(one(10, 0), ("key9".to_string(), InputValue::Press(false)));
        assert_eq!(one(0xa1, 0), ("knob0".to_string(), InputValue::Relative(1)));
        assert_eq!(one(0xa0, 0), ("knob0".to_string(), InputValue::Relative(-1)));
        assert_eq!(one(0x51, 0), ("knob1".to_string(), InputValue::Relative(1)));
        assert_eq!(one(0x90, 0), ("knob2".to_string(), InputValue::Relative(-1)));
        assert_eq!(one(0x71, 0), ("knob3".to_string(), InputValue::Relative(1)));
        for (code, name) in [(0x37, "knobpress0"), (0x35, "knobpress1"), (0x33, "knobpress2"), (0x36, "knobpress3")] {
            let press = vec![(name.to_string(), InputValue::Press(true)), (name.to_string(), InputValue::Press(false))];
            assert_eq!(all(code, 1), press, "a press and its release at once");
            assert!(!reports_release(name), "{name}");
        }
        assert!(reports_release("key0") && reports_release("knob0"));
        assert!(has_no_release(DEVICE, "knobpress0"));
        assert!(!has_no_release(crate::streonor::DEVICE, "knobpress0"), "the S6's press says when it is up");
        assert!(!has_no_release(DEVICE, "key0"));
        assert_eq!(decode(&mut Touch::default(), &report(0x77, 1)), None, "an unknown code");
        assert_eq!(decode(&mut Touch::default(), &report(11, 1)), None, "no eleventh key");
        assert_eq!(decode(&mut Touch::default(), b"ACK\0\0OK\0\0"), None, "too short");
    }

    /// The strip as measured: a tap is its zone's press and release; a swipe is its distance in
    /// `SWIPE_UNIT`s, positive to the right and negative to the left, read from where the finger came
    /// down and where it was last; a short one, or
    /// one whose start was not seen, gives nothing. A position report is not read as a key, and a
    /// report with another head is not known. Each gesture twice on one touch.
    #[test]
    fn the_strip_taps_and_swipes() {
        let down = |x: u16| {
            let mut r = report(0x00, 1);
            r[11..13].copy_from_slice(&x.to_be_bytes());
            r
        };
        let moved = |x: u16| {
            let mut r = vec![0u8; 512];
            r[..7].copy_from_slice(b"ACK\0ARX");
            r[10..12].copy_from_slice(&x.to_be_bytes());
            r[13] = 0x5a;
            r
        };
        let swipe = |steps| Some(vec![("swipe".to_string(), InputValue::Relative(steps))]);
        let mut t = Touch::default();
        for _ in 0..2 {
            // The first measured swipe: down at 12, last at 716.
            assert_eq!(decode(&mut t, &down(12)), Some(Vec::new()));
            for x in [14, 300, 716] {
                assert_eq!(decode(&mut t, &moved(x)), Some(Vec::new()), "a position, not a key");
            }
            assert_eq!(decode(&mut t, &report(0x38, 0)), swipe(88), "704 px");
            // The second: down at 796, last at 44.
            decode(&mut t, &down(796));
            decode(&mut t, &moved(44));
            assert_eq!(decode(&mut t, &report(0x38, 0)), swipe(-94), "752 px to the left");
            assert_eq!(decode(&mut t, &report(0x39, 0)), Some(Vec::new()), "its start is gone with it");
            // Too short either way.
            decode(&mut t, &down(400));
            decode(&mut t, &moved(400 + SWIPE_LEAST - 1));
            assert_eq!(decode(&mut t, &report(0x38, 0)), Some(Vec::new()));
            decode(&mut t, &down(400));
            decode(&mut t, &moved(400 - SWIPE_LEAST + 1));
            assert_eq!(decode(&mut t, &report(0x38, 0)), Some(Vec::new()));
            decode(&mut t, &down(400));
            decode(&mut t, &moved(400 + SWIPE_LEAST));
            assert_eq!(decode(&mut t, &report(0x38, 0)), swipe(12), "at the least");
            decode(&mut t, &down(400));
            decode(&mut t, &moved(400 - SWIPE_LEAST));
            assert_eq!(decode(&mut t, &report(0x38, 0)), swipe(-12), "at the least the other way");
            // The other code the strip is said to end a swipe with reads the same.
            decode(&mut t, &down(100));
            decode(&mut t, &moved(600));
            assert_eq!(decode(&mut t, &report(0x39, 0)), swipe(62), "0x39 as 0x38");
            // A position at the top of the range, or one that did not move, is no swipe.
            decode(&mut t, &down(u16::MAX));
            decode(&mut t, &moved(u16::MAX));
            assert_eq!(decode(&mut t, &report(0x38, 0)), Some(Vec::new()), "no move at the top");
            // A finger down starts afresh: a position seen before it is not where it was last.
            decode(&mut t, &moved(716));
            decode(&mut t, &down(400));
            assert_eq!(decode(&mut t, &report(0x38, 0)), Some(Vec::new()), "no position from before the finger came down");
            // A tap: measured at x 74 in zone 1 and 734 in zone 4; it ends the touch.
            decode(&mut t, &down(74));
            decode(&mut t, &moved(700));
            let mut tap = report(0x40, 0);
            tap[11..13].copy_from_slice(&74u16.to_be_bytes());
            let zone = |n: &str| Some(vec![(n.to_string(), InputValue::Press(true)), (n.to_string(), InputValue::Press(false))]);
            assert_eq!(decode(&mut t, &tap), zone("strip0"));
            assert_eq!(decode(&mut t, &report(0x38, 0)), Some(Vec::new()), "no swipe left over from the tap");
            assert_eq!(decode(&mut t, &report(0x43, 0)), zone("strip3"));
        }
        let mut other = report(1, 1);
        other[5] = b'X';
        assert_eq!(decode(&mut t, &other), None);
        // A position report with another head is not one, nor one too short to hold its x.
        let mut odd = moved(300);
        odd[3] = b'X';
        assert_eq!(decode(&mut t, &odd), None);
        assert_eq!(decode(&mut t, &moved(300)[..11]), None, "too short");
        assert_eq!(decode(&mut t, &moved(300)[..12]), Some(Vec::new()), "just long enough");
        // A swipe from the left edge, x 0, counts as any other.
        decode(&mut t, &down(0));
        decode(&mut t, &moved(SWIPE_LEAST));
        assert_eq!(decode(&mut t, &report(0x38, 0)), swipe(12), "from x 0");
        for z in 0..STRIP_ZONES {
            assert!(!reports_release(&format!("strip{z}")) && has_no_release(DEVICE, &format!("strip{z}")));
        }
        // A place of a swipe list past the four knobs is one of them, swiped there: no release.
        for name in ["strip4", "strip9", "knobpress4", "knobpress12"] {
            assert!(!reports_release(name) && has_no_release(DEVICE, name), "{name}");
        }
        assert!(reports_release("swipe") && reports_release("knob4") && reports_release("strip") && reports_release("knobpress"));
    }

    /// The knob rings: SETLB with red, green and blue per ring, left to right; LBLIG with the
    /// brightness, at most 100.
    #[test]
    fn the_rings_get_their_colours_in_order() {
        let r = rings([[1, 2, 3], [4, 5, 6], [7, 8, 9], [250, 0, 0]]);
        assert_eq!(&r[..23], b"\0CRT\0\0SETLB\x01\x02\x03\x04\x05\x06\x07\x08\x09\xfa\x00\x00");
        assert!(r[23..].iter().all(|&b| b == 0) && r.len() == 1025);
        assert_eq!(&ring_brightness(40)[..12], b"\0CRT\0\0LBLIG\x28");
        assert_eq!(ring_brightness(200)[11], 100);
        // Each ring its colour dimmed by its own brightness; one without an LED is dark.
        let leds = [([200, 100, 50], 100), ([200, 100, 50], 50), ([255, 0, 0], 0)];
        assert_eq!(ring_colours(&leds), [[200, 100, 50], [100, 50, 25], [0, 0, 0], [0, 0, 0]]);
        assert_eq!(ring_colours(&[([10, 20, 30], 200)])[0], [10, 20, 30], "no brighter than full");
    }

    /// The whole output for every code and state: each code is one control with its value, a knob
    /// press is exactly its press and its release, and every other code gives nothing or is not known.
    #[test]
    fn every_code_gives_exactly_its_control() {
        let press = |name: &str, down: bool| (name.to_string(), InputValue::Press(down));
        let turn = |name: &str, steps: i8| (name.to_string(), InputValue::Relative(steps));
        for code in 0..=255u8 {
            for state in [0u8, 1, 2] {
                let want: Option<Vec<(String, InputValue)>> = match code {
                    1..=10 => Some(vec![press(&format!("key{}", code - 1), state != 0)]),
                    0xa0 => Some(vec![turn("knob0", -1)]),
                    0xa1 => Some(vec![turn("knob0", 1)]),
                    0x50 => Some(vec![turn("knob1", -1)]),
                    0x51 => Some(vec![turn("knob1", 1)]),
                    0x90 => Some(vec![turn("knob2", -1)]),
                    0x91 => Some(vec![turn("knob2", 1)]),
                    0x70 => Some(vec![turn("knob3", -1)]),
                    0x71 => Some(vec![turn("knob3", 1)]),
                    0x37 => Some(vec![press("knobpress0", true), press("knobpress0", false)]),
                    0x35 => Some(vec![press("knobpress1", true), press("knobpress1", false)]),
                    0x33 => Some(vec![press("knobpress2", true), press("knobpress2", false)]),
                    0x36 => Some(vec![press("knobpress3", true), press("knobpress3", false)]),
                    0x40..=0x43 => Some(vec![press(&format!("strip{}", code - 0x40), true), press(&format!("strip{}", code - 0x40), false)]),
                    // A finger down, and a swipe whose start was not seen.
                    0x00 | 0x38 | 0x39 => Some(Vec::new()),
                    _ => None,
                };
                assert_eq!(decode(&mut Touch::default(), &report(code, state)), want, "code {code:#04x} state {state}");
            }
        }
    }

    /// Every control the decoder names turns exactly when it does not report presses, over every
    /// code and state; four knobs, four presses, ten keys.
    #[test]
    fn a_control_turns_exactly_when_it_is_not_pressed() {
        let mut names = std::collections::BTreeSet::new();
        for code in 0..=255u8 {
            for state in [0u8, 1, 2] {
                for (control, value) in decode(&mut Touch::default(), &report(code, state)).unwrap_or_default() {
                    assert_eq!(crate::mapping::turns(&control), !matches!(value, InputValue::Press(_)), "{control}");
                    names.insert(control);
                }
            }
        }
        assert_eq!(names.len(), 22, "{names:?}");
        assert!(crate::mapping::turns("swipe"), "a swipe is a turn");
    }

    /// Picture numbers 11..15 on top and 6..10 below, framed as the S6's; none after the strip.
    #[test]
    fn pictures_go_to_their_numbers() {
        let numbers: Vec<_> = (0..10).map(|k| picture_number(k).unwrap()).collect();
        assert_eq!(numbers, [11, 12, 13, 14, 15, 6, 7, 8, 9, 10]);
        let jpeg = vec![0xab; 1500];
        let r = image_reports(0, &jpeg);
        assert_eq!(r, crate::streonor::picture_reports(11, &jpeg));
        assert_eq!(&r[0][..14], &[0, b'C', b'R', b'T', 0, 0, b'B', b'A', b'T', 0, 0, 0x05, 0xdc, 11][..]);
        assert_eq!(image_reports(9, &jpeg)[0][13], 10);
        assert_eq!((10..14).map(|z| image_reports(z, &jpeg)[0][13]).collect::<Vec<_>>(), [1, 2, 3, 4], "the strip's zones");
        assert!((0..10).all(|k| !is_zone(k)) && (10..14).all(is_zone) && !is_zone(14));
        assert!(image_reports(15, &jpeg).is_empty(), "none after the strip (14)");
    }

    /// The vibration command: CRT, QUCMD and its six bytes, on and off.
    #[test]
    fn vibration_on_and_off() {
        assert_eq!(&vibration(true)[..17], b"\0CRT\0\0QUCMD\x1f\x11\x00\x11\x00\x11");
        assert_eq!(&vibration(false)[..17], b"\0CRT\0\0QUCMD\x1f\x11\x00\xff\x00\x11");
        assert_eq!(vibration(true).len(), 1025);
    }

    /// Half a turn: each corner goes to the opposite one, and the picture is whole, not mirrored.
    #[test]
    fn a_picture_turns_half_round() {
        // Four pixels, each its own colour: top left, top right, bottom left, bottom right.
        let rgb = [1u8, 1, 1, 2, 2, 2, 3, 3, 3, 4, 4, 4];
        assert_eq!(rotate_half(&rgb), [4u8, 4, 4, 3, 3, 3, 2, 2, 2, 1, 1, 1]);
        let rgb: Vec<u8> = (0..27).collect();
        let turned = rotate_half(&rgb);
        assert_eq!(&turned[..3], &rgb[24..27], "the bottom right comes top left");
        assert_eq!(&turned[12..15], &rgb[12..15], "the middle stays");
        assert_eq!(rotate_half(&turned), rgb, "twice is round");
        // Two wide and one high, as a zone is wider than high.
        assert_eq!(rotate_half(&[1, 1, 1, 2, 2, 2]), [2, 2, 2, 1, 1, 1]);
    }
}
