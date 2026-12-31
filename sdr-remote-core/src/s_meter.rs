// SPDX-License-Identifier: GPL-2.0-or-later
//! The S reading as text, for every meter on every screen (build 218). Six
//! places used to compute it, with three ways of rounding: the phone said
//! `S9+19dB` where the desktop said `S9+20dB` for the same signal, and the
//! Yaesu bar said S5 where the compact Yaesu label said S6.
//! The desktop uses these functions directly; Android gets `text` through the
//! bridge.
//!
//! Rounding (2026-10-16): to the nearest, for everything.
//! Above S9 the dB (19.6 dB over S9 is `S9+20dB`); since build 222 also the S
//! step below S9 - it was rounded down, and with the needle on S8 the spectrum
//! read S7 half the time.

/// S9 in dBm (HF, IARU Region 1); 6 dB per S unit below it, S0 = -127 dBm.
const S9_DBM: f32 = -73.0;
const S0_DBM: f32 = -127.0;

/// The reading for a level in dBm: `S0`..`S9`, then `S9+<n>dB`.
pub fn text(dbm: f32) -> String {
    if dbm <= S9_DBM {
        let s_unit = ((dbm - S0_DBM) / 6.0).round().clamp(0.0, 9.0) as u8;
        format!("S{}", s_unit)
    } else {
        let db_over = (dbm - S9_DBM).round() as i32;
        format!("S9+{}dB", db_over.max(0))
    }
}

/// A Yaesu CAT S-meter value in dBm. The radio's value is already on the 0-228
/// display scale (S0 = 0, S9 = 108, S9+60 = 228): 2 units per dB, like
/// `dbm_to_display`, of which this is the inverse.
pub fn yaesu_raw_to_dbm(raw: u16) -> f32 {
    let disp = (raw as f32).clamp(0.0, 228.0);
    if disp <= 108.0 { disp / 2.0 + S0_DBM } else { (disp - 108.0) / 2.0 + S9_DBM }
}

/// The scale of a bar S-meter, the same on every screen that draws one as a bar (the desktop's,
/// the Yaesu's and a panel's strip): a share of the bar from 0 at S0 to 1 at S9+60, on the
/// 0-228 display scale of `dbm_to_display`.
pub mod scale {
    use crate::{DISPLAY_MAX, DISPLAY_S9};

    /// Where S9 is: green below it, red above.
    pub const S9_SHARE: f32 = DISPLAY_S9 as f32 / DISPLAY_MAX as f32;

    /// Where a value on the display scale lies (a Yaesu's reading is one already).
    pub fn share_of_display(display: f32) -> f32 {
        (display / DISPLAY_MAX as f32).clamp(0.0, 1.0)
    }

    /// Where a level in dBm lies.
    pub fn share_of_dbm(dbm: f32) -> f32 {
        share_of_display(crate::dbm_to_display(dbm) as f32)
    }

    /// A mark on the scale: where it is, its number, and whether it is over S9 (`+10`..`+60`,
    /// drawn in red and under the bar) or an S unit (`1`..`9`, above it).
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub struct Tick {
        pub share: f32,
        pub label: &'static str,
        pub over_s9: bool,
    }

    /// The marks: S1 to S9, 12 display units apart, then every 10 dB over S9 (2 units per dB).
    pub fn ticks() -> [Tick; 15] {
        const S: [&str; 9] = ["1", "2", "3", "4", "5", "6", "7", "8", "9"];
        const OVER: [&str; 6] = ["+10", "+20", "+30", "+40", "+50", "+60"];
        let mut out = [Tick { share: 0.0, label: "", over_s9: false }; 15];
        for (i, label) in S.iter().enumerate() {
            out[i] = Tick { share: share_of_display((i as f32 + 1.0) * 12.0), label, over_s9: false };
        }
        for (i, label) in OVER.iter().enumerate() {
            out[9 + i] = Tick { share: share_of_display(DISPLAY_S9 as f32 + (i as f32 + 1.0) * 20.0), label, over_s9: true };
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::{scale, text, yaesu_raw_to_dbm};

    /// The scale's marks are where the meters drew them by hand: S9 on 108 of 228, every S unit 12
    /// further, +60 at the end; a level in dBm on the same place as its S reading.
    #[test]
    fn the_bar_scale_is_the_one_the_meters_drew() {
        let t = scale::ticks();
        // Every mark where the meters drew it by hand: S n at n * 12, +d dB at 108 + 2 * d.
        let drawn: Vec<(f32, String, bool)> = (1..=9)
            .map(|n| (n as f32 * 12.0 / 228.0, n.to_string(), false))
            .chain((10..=60).step_by(10).map(|d| ((108.0 + d as f32 * 2.0) / 228.0, format!("+{d}"), true)))
            .collect();
        let ours: Vec<(f32, String, bool)> = t.iter().map(|t| (t.share, t.label.to_string(), t.over_s9)).collect();
        assert_eq!(ours, drawn);
        assert_eq!((t[0].label, t[8].label, t[9].label, t[14].label), ("1", "9", "+10", "+60"));
        assert_eq!(t[8].share, scale::S9_SHARE);
        assert_eq!(t[8].share, 108.0 / 228.0);
        assert_eq!(t[0].share, 12.0 / 228.0);
        assert_eq!(t[14].share, 1.0);
        assert!(t.iter().take(9).all(|t| !t.over_s9) && t.iter().skip(9).all(|t| t.over_s9));
        assert!(t.windows(2).all(|w| w[0].share < w[1].share), "in order");
        assert_eq!(scale::share_of_dbm(-73.0), scale::S9_SHARE, "S9");
        assert_eq!(scale::share_of_dbm(-13.0), 1.0, "S9+60");
        assert_eq!(scale::share_of_dbm(-200.0), 0.0);
        assert_eq!(scale::share_of_display(300.0), 1.0);
    }

    #[test]
    fn the_s_reading_rounds_the_step_and_the_db_to_nearest() {
        assert_eq!(text(-130.0), "S0");
        assert_eq!(text(-115.0), "S2");
        assert_eq!(text(-109.1), "S3", "S2.98 is S3 (build 222)");
        assert_eq!(text(-79.5), "S8", "S7.92: the needle on S8 read S7 (seen on 2026-10-16)");
        assert_eq!(text(-81.5), "S8", "S7.58");
        assert_eq!(text(-82.5), "S7", "S7.42");
        assert_eq!(text(-74.0), "S9", "S8.83");
        assert_eq!(text(-73.0), "S9");
        assert_eq!(text(-53.4), "S9+20dB", "19.6 dB over S9");
        assert_eq!(text(-52.6), "S9+20dB", "20.4 dB over S9");
        assert_eq!(text(-67.4), "S9+6dB", "5.6 dB over S9: the phone said S9+5");
    }

    #[test]
    fn a_yaesu_value_reads_as_the_same_s_as_its_dbm() {
        assert_eq!(text(yaesu_raw_to_dbm(66)), "S6", "5.5 S units, rounded (build 222)");
        assert_eq!(text(yaesu_raw_to_dbm(64)), "S5", "5.33 S units");
        assert_eq!(text(yaesu_raw_to_dbm(108)), "S9");
        assert_eq!(text(yaesu_raw_to_dbm(148)), "S9+20dB");
        assert_eq!(text(yaesu_raw_to_dbm(255)), "S9+60dB", "the scale ends at S9+60");
        for raw in 0..=228u16 {
            assert_eq!(crate::dbm_to_display(yaesu_raw_to_dbm(raw)), raw, "the inverse of dbm_to_display at {raw}");
        }
    }
}
