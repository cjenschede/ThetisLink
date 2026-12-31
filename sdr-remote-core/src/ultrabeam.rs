// SPDX-License-Identifier: GPL-2.0-or-later

//! The Ultrabeam's band buttons, one list for the server window, the desktop client and its
//! panel keys. The Android app has the same list in Kotlin, kept alike by the test here.

/// The bands a button goes to and the frequency it sets (kHz), lowest first.
pub const BANDS: [(&str, u16); 8] = [
    ("40m", 7100),
    ("30m", 10125),
    ("20m", 14175),
    ("17m", 18118),
    ("15m", 21225),
    ("12m", 24940),
    ("10m", 28500),
    ("6m", 50150),
];

/// The frequencies the controller takes (kHz).
pub const RANGE_KHZ: std::ops::RangeInclusive<u16> = 1800..=54000;

/// The band button `steps` bands up (down when negative) from `khz`, which need not be on one;
/// it stops at the lowest and the highest. `None` for no steps, or while `khz` is not known (0).
pub fn band_step(khz: u16, steps: i32) -> Option<u16> {
    if khz == 0 || steps == 0 {
        return None;
    }
    // The button whose band `khz` is in: at most a twelfth of its frequency away, which takes in
    // each band whole and no other button's.
    let at = BANDS.iter().position(|(_, centre)| centre.abs_diff(khz) as u32 * 12 <= *centre as u32);
    let from = match at {
        Some(i) => i as i32,
        // Between two buttons: the first step goes to the next one in its direction.
        None => {
            let above = BANDS.iter().filter(|(_, centre)| *centre < khz).count() as i32;
            if steps > 0 { above - 1 } else { above }
        }
    };
    Some(BANDS[(from + steps).clamp(0, BANDS.len() as i32 - 1) as usize].1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_goes_to_the_next_band_and_stops_at_the_ends() {
        assert_eq!(band_step(14_200, 1), Some(18118));
        assert_eq!(band_step(14_200, -1), Some(10125));
        assert_eq!(band_step(14_200, 3), Some(24940));
        assert_eq!(band_step(7_100, -1), Some(7100), "the lowest");
        assert_eq!(band_step(50_150, 2), Some(50150), "the highest");
        assert_eq!(band_step(29_600, 1), Some(50150), "the top of 10 m is 10 m");
        assert_eq!(band_step(53_900, -1), Some(28500), "the top of 6 m is 6 m");
        assert_eq!(band_step(5_350, 1), Some(7100), "below the lowest");
        assert_eq!(band_step(16_000, 1), Some(18118), "between two");
        assert_eq!(band_step(16_000, -1), Some(14175), "between two");
        assert_eq!(band_step(0, 1), None, "not known");
        assert_eq!(band_step(14_200, 0), None);
    }

    /// Two languages, so no one source: the app's buttons are these.
    #[test]
    fn the_app_has_the_same_bands() {
        let kt = include_str!("../../sdr-remote-android/android/app/src/main/java/com/sdrremote/ui/screens/ExternalDevicesScreen.kt");
        let from = kt.find("\"40m\" to ").expect("the list");
        let list = &kt[from..from + kt[from..].find(')').expect("its end")];
        let app: Vec<String> = list.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
        let here: Vec<String> = BANDS.iter().map(|(name, khz)| format!("\"{name}\" to {khz}")).collect();
        assert_eq!(app, here);
    }
}
