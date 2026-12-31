// SPDX-License-Identifier: GPL-2.0-or-later
//! The Streonor S6 Mini: its commands, its pictures and what its input reports mean. Bytes in,
//! controls out; no I/O here.
//!
//! Written from our own measurements on the panel (2026-12-07, Windows) and the MIT-licensed
//! protocol description of the s6deck project (the picture: `BAT` with size and key, the JPEG,
//! `STP`); no code taken over. A command is report id 0 followed by 1024 bytes, `CRT\0\0` and the
//! command; an input report starts with `ACK`, byte 9 is the code and byte 10 the state (1 down,
//! 0 up, for the keys and the knob presses alike). Without a `CONNECT` every 10 s the panel goes
//! back to its own picture after a few seconds.

use crate::InputValue;

/// USB vendor id of the Streonor panels.
pub const VENDOR_ID: u16 = 0x1500;
/// Product id of the S6 Mini.
pub const S6_MINI: u16 = 0x3006;
/// The device name in a mapping line.
pub const DEVICE: &str = "streonor";
/// The vendor collection the panel is driven through (Windows lists a keyboard beside it).
pub const VENDOR_USAGE_PAGE: u16 = 0xffa0;
/// The panel goes back to its own picture without a `CONNECT` within some seconds.
pub const HEARTBEAT_EVERY: std::time::Duration = std::time::Duration::from_secs(10);
/// The six screen keys are 64x64; a picture goes 90 degrees clockwise (measured).
pub const KEY_PIXELS: u32 = 64;
/// The number of screen keys.
pub const SCREEN_KEYS: u8 = 6;

/// A report to the panel: report id 0, then `CRT\0\0` and the command, padded to 1024 bytes.
pub fn command(body: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; 1025];
    let head = b"CRT\0\0";
    out[1..1 + head.len()].copy_from_slice(head);
    let n = body.len().min(1024 - head.len());
    out[1 + head.len()..1 + head.len() + n].copy_from_slice(&body[..n]);
    out
}

/// What starts the panel: show (`DIS`) and the brightness of the screens, 0..=100.
pub fn start(brightness: u8) -> Vec<Vec<u8>> {
    vec![command(b"DIS"), screen_brightness(brightness)]
}

/// The brightness of the panel's screens, 0..=100.
pub fn screen_brightness(percent: u8) -> Vec<u8> {
    command(&[b'L', b'I', b'G', 0, 0, percent.min(100)])
}

/// The keep-alive, every `HEARTBEAT_EVERY`.
pub fn heartbeat() -> Vec<u8> {
    command(b"CONNECT")
}

/// A picture on screen key `screen` (0..=5, `key0`..`key5`): picture number 1..=6. Nothing for a
/// key that is not there.
pub fn image_reports(screen: u8, jpeg: &[u8]) -> Vec<Vec<u8>> {
    if screen >= SCREEN_KEYS {
        return Vec::new();
    }
    picture_reports(screen + 1, jpeg)
}

/// A picture under picture number `number`, for every panel of this family (the N4 Pro too):
/// `BAT` with the size and the number, the JPEG in reports of 1024 bytes after report id 0, then
/// `STP`. Nothing for an empty picture or one too large for the size field.
pub fn picture_reports(number: u8, jpeg: &[u8]) -> Vec<Vec<u8>> {
    if jpeg.is_empty() || jpeg.len() > u16::MAX as usize {
        return Vec::new();
    }
    let len = jpeg.len() as u16;
    let mut out = vec![command(&[b'B', b'A', b'T', 0, 0, (len >> 8) as u8, len as u8, number])];
    for chunk in jpeg.chunks(1024) {
        let mut r = vec![0u8; 1025];
        r[1..1 + chunk.len()].copy_from_slice(chunk);
        out.push(r);
    }
    out.push(command(b"STP"));
    out
}

/// What an input report means, as `(control, value)`, or `None` for a report not known here
/// (no `ACK`, an unknown code): the caller says so once. The screen keys are `key0`..`key5`
/// (left to right, top row first), the plain keys `button0`..`button2` (left to right), the
/// knobs `knob0` (the large one), `knob1` (left small) and `knob2` (right small) with their
/// presses `knobpress0`..`knobpress2`. A turn right is +1.
pub fn decode(report: &[u8]) -> Option<Vec<(String, InputValue)>> {
    if report.len() < 11 || &report[0..3] != b"ACK" {
        return None;
    }
    let (code, state) = (report[9], report[10]);
    let press = |name: String| Some(vec![(name, InputValue::Press(state != 0))]);
    let turn = |knob: u8, steps: i8| Some(vec![(format!("knob{knob}"), InputValue::Relative(steps))]);
    match code {
        1..=6 => press(format!("key{}", code - 1)),
        0x25 => press("button0".to_string()),
        0x30 => press("button1".to_string()),
        0x31 => press("button2".to_string()),
        0x50 => turn(0, -1),
        0x51 => turn(0, 1),
        0x90 => turn(1, -1),
        0x91 => turn(1, 1),
        0x60 => turn(2, -1),
        0x61 => turn(2, 1),
        0x35 => press("knobpress0".to_string()),
        0x33 => press("knobpress1".to_string()),
        0x34 => press("knobpress2".to_string()),
        _ => None,
    }
}

/// Turns an RGB picture of `size` x `size` 90 degrees clockwise, as the panel wants it.
pub fn rotate_clockwise(rgb: &[u8], size: usize) -> Vec<u8> {
    let mut out = vec![0u8; rgb.len()];
    for y in 0..size {
        for x in 0..size {
            // The pixel at (x, y) lands at (size - 1 - y, x).
            let (nx, ny) = (size - 1 - y, x);
            let from = (y * size + x) * 3;
            let to = (ny * size + nx) * 3;
            out[to..to + 3].copy_from_slice(&rgb[from..from + 3]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(code: u8, state: u8) -> Vec<u8> {
        let mut r = vec![0u8; crate::masterhub::Module::StreonorS6.input_report_len()];
        r[..9].copy_from_slice(b"ACK\0\0OK\0\0");
        r[9] = code;
        r[10] = state;
        r
    }

    /// The codes as measured on the panel.
    #[test]
    fn each_measured_code_is_its_control() {
        let one = |code, state| decode(&report(code, state)).unwrap().remove(0);
        assert_eq!(one(1, 1), ("key0".to_string(), InputValue::Press(true)));
        assert_eq!(one(6, 0), ("key5".to_string(), InputValue::Press(false)));
        assert_eq!(one(0x25, 1).0, "button0");
        assert_eq!(one(0x31, 1).0, "button2");
        assert_eq!(one(0x50, 0), ("knob0".to_string(), InputValue::Relative(-1)));
        assert_eq!(one(0x51, 0), ("knob0".to_string(), InputValue::Relative(1)));
        assert_eq!(one(0x91, 0), ("knob1".to_string(), InputValue::Relative(1)));
        assert_eq!(one(0x60, 0), ("knob2".to_string(), InputValue::Relative(-1)));
        assert_eq!(one(0x35, 1), ("knobpress0".to_string(), InputValue::Press(true)));
        assert_eq!(one(0x33, 1).0, "knobpress1");
        assert_eq!(one(0x34, 0), ("knobpress2".to_string(), InputValue::Press(false)));
        assert_eq!(decode(&report(0x77, 1)), None, "an unknown code");
        assert_eq!(decode(b"XYZ\0\0OK\0\0\x01\x01"), None, "no ACK");
        assert_eq!(decode(b"ACK"), None, "too short");
    }

    /// A command is report id 0, CRT and the command, 1025 bytes; a picture is BAT with its
    /// size and key 1..6, the JPEG in 1024-byte reports, then STP.
    #[test]
    fn commands_and_pictures_have_the_measured_form() {
        let c = command(b"CONNECT");
        assert_eq!((c.len(), &c[..13]), (1025, &b"\0CRT\0\0CONNECT"[..]));
        assert_eq!(&start(50)[1][..10], b"\0CRT\0\0LIG\0");
        assert_eq!(start(50)[1][10], 0);
        assert_eq!(start(150)[1][11], 100);
        assert_eq!(start(70)[1], screen_brightness(70), "later as at the start");
        let jpeg = vec![0xab; 1500];
        let r = image_reports(5, &jpeg);
        assert_eq!(r.len(), 4);
        assert_eq!(&r[0][..14], &[0, b'C', b'R', b'T', 0, 0, b'B', b'A', b'T', 0, 0, 0x05, 0xdc, 6][..]);
        assert_eq!((r[1][0], r[1][1], r[1][1024]), (0, 0xab, 0xab));
        assert_eq!((r[2][1], r[2][476], r[2][477]), (0xab, 0xab, 0));
        assert_eq!(&r[3][..9], b"\0CRT\0\0STP");
        assert!(image_reports(6, &jpeg).is_empty(), "no seventh key");
        assert!(image_reports(0, &[]).is_empty());
    }

    /// Every control the decoder names turns exactly when it does not report presses (as the
    /// MasterHub's), over every code and state.
    #[test]
    fn a_control_turns_exactly_when_it_is_not_pressed() {
        let mut names = std::collections::BTreeSet::new();
        for code in 0..=255u8 {
            for state in [0u8, 1, 2] {
                for (control, value) in decode(&report(code, state)).unwrap_or_default() {
                    assert_eq!(crate::mapping::turns(&control), !matches!(value, InputValue::Press(_)), "{control}");
                    names.insert(control);
                }
            }
        }
        assert_eq!(names.len(), 15, "6 screen keys, 3 keys, 3 knobs, 3 knob presses: {names:?}");
    }

    /// Clockwise: the top-left pixel goes to the top right, the top right to the bottom right.
    #[test]
    fn a_picture_turns_clockwise() {
        let mut rgb = vec![0u8; 2 * 2 * 3];
        rgb[0] = 1; // (0,0)
        rgb[3] = 2; // (1,0)
        let r = rotate_clockwise(&rgb, 2);
        assert_eq!((r[3], r[9]), (1, 2), "top-left to top-right, top-right to bottom-right");
    }
}
