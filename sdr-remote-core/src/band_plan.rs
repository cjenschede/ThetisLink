// SPDX-License-Identifier: GPL-2.0-or-later
//! The amateur bands by their edges: one table for every place that asks which band a frequency
//! is on - the band buttons and the band memory, the waterfall contrast per band on the desktop and
//! in the app, and the server's DX spots on the band of a VFO.
//!
//! The edges are the widest of the three IARU regions, so a frequency in any region's band is on it.
//! 60 m is wide on purpose: the band is channelised and the channels differ per country (WRC-15
//! gives 5351.5-5366.5 kHz, the US has five discrete ones from 5330.5 to 5403.5); this covers
//! every one of them. The table labels and keys local preferences and spots; it does not decide
//! what is transmitted.

/// Each band: its name and its lowest and highest frequency in Hz, both on the band.
pub const BAND_EDGES: &[(&str, u64, u64)] = &[
    ("160m", 1_800_000, 2_000_000),
    ("80m", 3_500_000, 4_000_000),
    ("60m", 5_250_000, 5_450_000),
    ("40m", 7_000_000, 7_300_000),
    ("30m", 10_100_000, 10_150_000),
    ("20m", 14_000_000, 14_350_000),
    ("17m", 18_068_000, 18_168_000),
    ("15m", 21_000_000, 21_450_000),
    ("12m", 24_890_000, 24_990_000),
    ("10m", 28_000_000, 29_700_000),
    ("6m", 50_000_000, 54_000_000),
];

/// The band `hz` is on, or `None` outside every band.
pub fn band_of(hz: u64) -> Option<&'static str> {
    BAND_EDGES.iter().find(|&&(_, low, high)| (low..=high).contains(&hz)).map(|&(name, _, _)| name)
}

/// The band `hz` is on in metres (160, 80, ... 6), or 0 outside every band.
pub fn band_metres(hz: u64) -> u16 {
    band_of(hz).and_then(|b| b.trim_end_matches('m').parse().ok()).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each edge is on its band and one Hz past it is not; the bands do not overlap and go up.
    #[test]
    fn each_band_holds_its_edges() {
        for &(name, low, high) in BAND_EDGES {
            assert_eq!((band_of(low), band_of(high)), (Some(name), Some(name)), "{name}");
            assert_eq!((band_of(low - 1), band_of(high + 1)), (None, None), "{name}");
            assert_eq!(band_metres(low).to_string() + "m", name);
        }
        for pair in BAND_EDGES.windows(2) {
            assert!(pair[0].2 < pair[1].1, "{pair:?}");
        }
        assert_eq!((band_of(3_850_000), band_of(5_354_000), band_of(53_000_000)), (Some("80m"), Some("60m"), Some("6m")));
        assert_eq!((band_of(0), band_metres(4_500_000)), (None, 0));
    }
}
