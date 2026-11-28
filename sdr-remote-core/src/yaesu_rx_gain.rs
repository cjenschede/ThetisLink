// SPDX-License-Identifier: GPL-2.0-or-later
//! The receive gain of a Yaesu radio, in dB (2.14.2-dev build 18): one number
//! per radio, set on the server and applied there, before the audio is encoded,
//! so the recording, the level bar, the speaker of the desktop and the phone all
//! hear the same. Each server has its own, for the operating system decides how
//! loud a radio's USB sound card delivers: Windows and a Raspberry Pi differ by
//! more than ten dB for the same radio (2026-11-27).
//!
//! Until build 18 the client applied a correction of its own, from a table per
//! model and the server's "tuned" box (`default_db` is that table, moved here).
//! A client still does that for a server that does not apply the gain itself
//! (`YaesuPresencePacket::rx_gain_on_server`).
//!
//! The level button measures what the radio delivers and sets the gain so a
//! station's peaks land at `TARGET_PEAK_DBFS` (`Leveller`).

/// The lowest and highest gain the slider and the level button can set, in dB.
pub const MIN_DB: f32 = -12.0;
pub const MAX_DB: f32 = 30.0;
/// The slider's step, in dB.
pub const STEP_DB: f32 = 0.5;
/// Where the level button puts a station's peaks, in dBFS: as Thetis's RX1
/// arrives (measured 2026-11-02, about -10 dBFS).
pub const TARGET_PEAK_DBFS: f32 = -10.0;
/// Below this the level button finds no station: a gain to reach the target
/// would only lift the noise.
pub const QUIETEST_DBFS: f32 = -60.0;
/// How long the level button listens, in 20 ms frames (three seconds).
pub const LEVEL_FRAMES: usize = 150;
/// How long the level button waits for those frames before it gives up: no
/// client listens to the radio, or the one that did went (six seconds).
pub const LEVEL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(6);

/// The gain a radio gets until someone sets one: the client's table of builds
/// 62 to 17. Factory: the radios as they come. Tuned: set by the installation
/// guide (991A OUT LEVEL 100 and Windows 0 dB, FTX-1 Windows +23 dB). Measured
/// 2026-11-02 against Thetis RX1 with a -73 dBm carrier.
pub fn default_db(model: u8, tuned: bool) -> f32 {
    match (model, tuned) {
        (1, false) => 24.5, // FTX-1
        (_, false) => 10.0, // FT-991A
        (1, true) => 2.0,
        (_, true) => 6.0,
    }
}

/// A gain within the range, on the slider's step; NaN is the lowest.
pub fn clamp_db(db: f32) -> f32 {
    if db.is_nan() {
        return MIN_DB;
    }
    ((db / STEP_DB).round() * STEP_DB).clamp(MIN_DB, MAX_DB)
}

/// The factor of a gain in dB.
pub fn factor(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

/// The gain applied to samples: each sample times `factor`, held at full
/// scale so a gain that is too high clips and does not wrap.
pub fn apply(samples: &mut [f32], factor: f32) {
    for s in samples {
        *s = (*s * factor).clamp(-1.0, 1.0);
    }
}

/// What the level button found.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Levelled {
    /// The gain that puts the peaks at the target, and the peak it measured
    /// before any gain, in dBFS.
    Gain { db: f32, peak_dbfs: f32 },
    /// No station: the loudest it heard, in dBFS.
    TooQuiet { peak_dbfs: f32 },
    /// Not enough audio from the radio within `LEVEL_TIMEOUT`: nobody listened
    /// to it. The gain stays.
    NoAudio,
}

/// The level button's measurement: the peak of every 20 ms frame of what the
/// radio delivers, before the gain. Not the single loudest frame, which a click
/// can be, but the tenth from the top of three seconds.
#[derive(Debug, Default)]
pub struct Leveller {
    peaks: Vec<f32>,
}

impl Leveller {
    /// One frame's samples, before the gain. True once it has heard enough.
    pub fn feed(&mut self, frame: &[f32]) -> bool {
        if self.peaks.len() < LEVEL_FRAMES {
            self.peaks.push(frame.iter().fold(0.0f32, |m, s| m.max(s.abs())));
        }
        self.peaks.len() >= LEVEL_FRAMES
    }

    /// The gain, from what it heard.
    pub fn result(&self) -> Levelled {
        let mut p = self.peaks.clone();
        p.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
        let at = p.get(p.len() / 10).copied().unwrap_or(0.0);
        let peak_dbfs = if at > 0.0 { 20.0 * at.log10() } else { f32::NEG_INFINITY };
        if peak_dbfs < QUIETEST_DBFS {
            return Levelled::TooQuiet { peak_dbfs };
        }
        Levelled::Gain { db: clamp_db(TARGET_PEAK_DBFS - peak_dbfs), peak_dbfs }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The table of builds 62 to 17, unchanged; a gain kept in range and on
    /// its step; the factor of 0 dB is one; a sample is held at full scale.
    #[test]
    fn the_defaults_and_the_range() {
        assert_eq!((default_db(0, false), default_db(1, false), default_db(0, true), default_db(1, true)), (10.0, 24.5, 6.0, 2.0));
        assert!((factor(6.0) - 1.995).abs() < 0.01 && (factor(0.0) - 1.0).abs() < 1e-6);
        assert_eq!((clamp_db(40.0), clamp_db(-20.0), clamp_db(f32::NAN), clamp_db(3.3)), (MAX_DB, MIN_DB, MIN_DB, 3.5));
        let mut s = [0.5, -0.5, 0.1];
        apply(&mut s, 4.0);
        assert_eq!(s, [1.0, -1.0, 0.4]);
    }

    /// The level button: a station at -27 dBFS gets +17 dB; a click does not
    /// count; nothing but noise is no station; a gain beyond the range is held
    /// at its edge.
    #[test]
    fn the_level_button_puts_the_peaks_at_the_target() {
        let frame = |peak: f32| vec![peak, -peak / 2.0, 0.0];
        let at = |dbfs: f32| 10f32.powf(dbfs / 20.0);
        let mut l = Leveller::default();
        let mut done = false;
        for i in 0..LEVEL_FRAMES {
            done = l.feed(&frame(if i == 7 { 0.99 } else { at(-27.0) }));
        }
        assert!(done, "three seconds heard");
        match l.result() {
            Levelled::Gain { db, peak_dbfs } => {
                assert!((peak_dbfs + 27.0).abs() < 0.1, "the click is not the peak: {peak_dbfs}");
                assert_eq!(db, 17.0);
            }
            other => panic!("{other:?}"),
        }
        let mut quiet = Leveller::default();
        for _ in 0..LEVEL_FRAMES {
            quiet.feed(&frame(at(-70.0)));
        }
        assert!(matches!(quiet.result(), Levelled::TooQuiet { .. }), "noise is no station");
        let mut faint = Leveller::default();
        for _ in 0..LEVEL_FRAMES {
            faint.feed(&frame(at(-55.0)));
        }
        assert_eq!(faint.result(), Levelled::Gain { db: MAX_DB, peak_dbfs: faint_peak(&faint) });
        assert!(!Leveller::default().feed(&[]) || LEVEL_FRAMES <= 1);
    }

    /// The tenth from the top, on a skewed station: twenty loud frames and the
    /// rest soft give the soft level, for the sixteenth from the top is soft; a
    /// station that is loud in more than a tenth of the frames gives the loud
    /// one. And the constants the button rests on, written out.
    #[test]
    fn the_level_button_takes_the_tenth_from_the_top() {
        let at = |dbfs: f32| 10f32.powf(dbfs / 20.0);
        let measure = |loud: usize| {
            let mut l = Leveller::default();
            for i in 0..LEVEL_FRAMES {
                l.feed(&[if i < loud { at(-12.0) } else { at(-30.0) }]);
            }
            match l.result() {
                Levelled::Gain { peak_dbfs, .. } => peak_dbfs,
                other => panic!("{other:?}"),
            }
        };
        assert!((measure(10) + 30.0).abs() < 0.1, "ten loud frames are clicks");
        assert!((measure(20) + 12.0).abs() < 0.1, "twenty loud frames are the station");
        assert_eq!((LEVEL_FRAMES, QUIETEST_DBFS, TARGET_PEAK_DBFS), (150, -60.0, -10.0));
        assert_eq!((MIN_DB, MAX_DB, STEP_DB), (-12.0, 30.0, 0.5));
        assert_eq!(LEVEL_TIMEOUT, std::time::Duration::from_secs(6));
    }

    fn faint_peak(l: &Leveller) -> f32 {
        match l.result() {
            Levelled::Gain { peak_dbfs, .. } | Levelled::TooQuiet { peak_dbfs } => peak_dbfs,
            Levelled::NoAudio => panic!("the leveller itself never says no audio"),
        }
    }
}
