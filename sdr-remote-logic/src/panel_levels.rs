// SPDX-License-Identifier: GPL-2.0-or-later
//! The audio levels as a panel shows them. A panel's screen is a picture over USB, so a level goes
//! there a few times a second and in steps, with the loudest since the last time. Which source has a
//! level now is in `radio_state` (`RadioView::audio_level`).

use sdr_remote_surface::RadioFunction;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// How long the highest level stays as the number, on the bars and on the panels.
pub const PEAK_HOLD: Duration = Duration::from_millis(1500);
/// How often a panel gets a new level at most.
pub const LEVEL_EVERY: Duration = Duration::from_millis(300);
/// The bar of a panel goes in steps of this share: about one pixel of a key's bar.
const BAR_STEP: f32 = 0.02;

/// The functions that show a level.
pub const LEVELS: [RadioFunction; 7] = {
    use RadioFunction::*;
    [MicLevel, Rx1Level, Rx2Level, Vrx1Level, Vrx2Level, Radio1Level, Radio2Level]
};

/// One level as a panel shows it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LevelShown {
    /// The bar, 0 to 1, in steps.
    pub bar: f32,
    /// The highest level of the last `PEAK_HOLD`, for the number.
    pub peak: f32,
    /// It is the microphone's, in place of a receiver's (`RadioView::panel_level`).
    pub mic: bool,
    peak_at: Instant,
    shown_at: Instant,
    /// The loudest since `shown_at`.
    loudest: f32,
}

impl LevelShown {
    fn new(level: f32, mic: bool, now: Instant) -> Self {
        Self { bar: in_steps(level), peak: level, mic, peak_at: now, shown_at: now, loudest: 0.0 }
    }

    /// Takes a level in; the bar and the number move only every `LEVEL_EVERY`.
    fn take(&mut self, level: f32, now: Instant) {
        self.loudest = self.loudest.max(level);
        if now.duration_since(self.shown_at) < LEVEL_EVERY {
            return;
        }
        if self.loudest >= self.peak || now.duration_since(self.peak_at) > PEAK_HOLD {
            (self.peak, self.peak_at) = (self.loudest, now);
        }
        (self.bar, self.shown_at, self.loudest) = (in_steps(self.loudest), now, 0.0);
    }
}

fn in_steps(level: f32) -> f32 {
    (level.clamp(0.0, 1.0) / BAR_STEP).round() * BAR_STEP
}

/// The levels the panels of a front-end show, by level function; only of a source that has one.
#[derive(Clone, Debug, Default)]
pub struct PanelLevels(HashMap<RadioFunction, LevelShown>);

impl PanelLevels {
    /// Takes the levels of now in, each with whether it is the microphone's. A source without one is
    /// forgotten, and one that became the microphone or is it no longer starts anew too.
    pub fn take(&mut self, level_of: impl Fn(RadioFunction) -> Option<(f32, bool)>, now: Instant) {
        for f in LEVELS {
            match level_of(f) {
                Some((level, mic)) => {
                    let shown = self.0.entry(f).or_insert_with(|| LevelShown::new(level, mic, now));
                    if shown.mic != mic {
                        *shown = LevelShown::new(level, mic, now);
                    }
                    shown.take(level, now);
                }
                None => {
                    self.0.remove(&f);
                }
            }
        }
    }

    /// What is shown for a level that is `level` now, the microphone's (`mic`) or not: what was taken
    /// in of the same, else that itself.
    pub fn shown(&self, f: RadioFunction, level: f32, mic: bool) -> LevelShown {
        self.0.get(&f).copied().filter(|shown| shown.mic == mic).unwrap_or_else(|| LevelShown::new(level, mic, Instant::now()))
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::radio_state::level_text;

    /// A panel gets the loudest since the last time, at most every `LEVEL_EVERY`, and the number
    /// keeps the highest for its hold. Twice.
    #[test]
    fn a_panel_level_moves_a_few_times_a_second() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut l = LevelShown::new(0.0, false, start);
        for t in [0, 10_000] {
            l.take(0.0, at(t));
            l.take(0.5, at(t + 100));
            assert_eq!(l.bar, 0.0, "not yet");
            l.take(0.1, at(t + 310));
            assert_eq!((l.bar, level_text(l.peak)), (0.5, "-6 dB".to_string()), "the loudest since");
            l.take(0.1, at(t + 700));
            assert!((l.bar - 0.1).abs() < 0.001 && l.peak == 0.5, "the bar falls, the number holds");
            l.take(0.1, at(t + 2_100));
            assert_eq!(level_text(l.peak), "-20 dB", "until its hold is over");
            l.take(0.0, at(t + 4_000));
            assert_eq!((l.bar, level_text(l.peak)), (0.0, "-80 dB".to_string()));
        }
        assert_eq!(in_steps(0.111), in_steps(0.115), "a step");
        assert!(in_steps(7.0) <= 1.0);
    }
}
