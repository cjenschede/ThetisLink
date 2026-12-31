// SPDX-License-Identifier: GPL-2.0-or-later
//! The colours of a spectrum and its waterfall: the desktop's panels and a control panel's strip
//! draw from here.

/// Map 8-bit power value to RGB color (waterfall colormap)
/// Black -> Blue -> Cyan -> Yellow -> Red -> White
pub fn waterfall_colormap(value: u8) -> (u8, u8, u8) {
    let v = value as f32 / 255.0;
    let (r, g, b) = if v < 0.2 {
        // Black -> Blue
        let t = v / 0.2;
        (0.0, 0.0, t)
    } else if v < 0.4 {
        // Blue -> Cyan
        let t = (v - 0.2) / 0.2;
        (0.0, t, 1.0)
    } else if v < 0.6 {
        // Cyan -> Yellow
        let t = (v - 0.4) / 0.2;
        (t, 1.0, 1.0 - t)
    } else if v < 0.8 {
        // Yellow -> Red
        let t = (v - 0.6) / 0.2;
        (1.0, 1.0 - t, 0.0)
    } else {
        // Red -> White
        let t = (v - 0.8) / 0.2;
        (1.0, t, t)
    };
    ((r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8)
}

/// Where the level colours of every spectrum panel start on the waterfall
/// colormap: the darkest quarter is skipped (0.0 = from black, 0.3 = from
/// cyan, 0.5 = from yellow). One value for RX1, RX2 and the VRX, line, fill and
/// waterfall alike, and a panel's strip; the phone has the same number in `SpectrumView.kt`
/// (a test on the desktop holds the two the same).
pub const SPECTRUM_COLOR_FLOOR: f32 = 0.25;

/// Map normalized level (0.0=bottom/weak -> 1.0=top/strong) to RGB for the
/// spectrum line, fill and waterfall, from `SPECTRUM_COLOR_FLOOR` up.
pub fn level_colour(level: f32) -> (u8, u8, u8) {
    let mapped = SPECTRUM_COLOR_FLOOR + level.clamp(0.0, 1.0) * (1.0 - SPECTRUM_COLOR_FLOOR);
    waterfall_colormap((mapped * 255.0) as u8)
}
