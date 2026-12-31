// SPDX-License-Identifier: GPL-2.0-or-later
//! A step of a turning control, for every front-end: a function with a step of its own takes it, one
//! with a position is moved a share from where it stands. Where that is, right after a change, the
//! server does not say yet: the front-end holds its readback off, and here the position set last is
//! kept for as long.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use sdr_remote_surface::RadioFunction;

use crate::radio_function::{run_absolute, run_relative, RadioHost};

/// A step of a turning control on a position function: 50 steps from bottom to top.
const STEP_SHARE: f32 = 0.02;

/// How long after a TCI control is changed here the server's values for the
/// controls are not taken, so the echo of an older value cannot undo the change.
pub const TCI_ACCEPT_AFTER: Duration = Duration::from_millis(1000);

/// How long after a Yaesu slider (squelch, RF gain, power), its mode or its AGC or pre-amp is
/// changed here the radio's values for them are not taken: its CAT readback is slower than the
/// change. A next step within it goes on from the value set here.
pub const YAESU_ACCEPT_AFTER: Duration = Duration::from_millis(1000);

/// Where a step on a position function starts: from what this panel set last while the
/// readback of that field is still held off (`hold` after the change), else from the field.
/// The field is written back with the old value every frame until the echo comes.
fn step_start(memory: Option<(f32, Instant)>, field: Option<f32>, hold: Duration, now: Instant) -> Option<f32> {
    memory.filter(|(_, at)| now.saturating_duration_since(*at) < hold).map(|(p, _)| p).or(field)
}

/// How long the readback of a function's field is held off after a change made here: the
/// Yaesu sliders' own time, else the TCI controls'.
fn readback_hold(f: RadioFunction) -> Duration {
    use RadioFunction::*;
    match f {
        YaesuRfGain | YaesuSquelch | YaesuRfPower | Radio2RfGain | Radio2Squelch | Radio2RfPower => {
            YAESU_ACCEPT_AFTER
        }
        _ => TCI_ACCEPT_AFTER,
    }
}

/// The position a control set last on each function, and when.
#[derive(Debug, Default)]
pub struct StepMemory(HashMap<RadioFunction, (f32, Instant)>);

impl StepMemory {
    /// A control set `f` to `frac`, 0..1 from bottom to top.
    pub fn set(&mut self, f: RadioFunction, frac: f32, now: Instant) {
        self.0.insert(f, (frac, now));
    }

    /// A new session: the next step goes on from what the server says.
    pub fn clear(&mut self) {
        self.0.clear();
    }

    /// A control turned `steps` on `f`, positive clockwise.
    pub fn turn(&mut self, h: &mut impl RadioHost, f: RadioFunction, steps: i8, now: Instant) {
        if run_relative(h, f, steps) {
            return;
        }
        if let Some(p) = step_start(self.0.get(&f).copied(), h.position(f), readback_hold(f), now) {
            let next = (p + STEP_SHARE * steps as f32).clamp(0.0, 1.0);
            run_absolute(h, f, next);
            self.set(f, next, now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A step goes on from what this panel set while the readback is held off, and from the
    /// field once it is not; without a memory, from the field.
    #[test]
    fn a_step_starts_from_the_panel_while_the_readback_is_held() {
        let hold = Duration::from_millis(1000);
        let set = Instant::now();
        let memory = Some((0.7, set));
        assert_eq!(step_start(memory, Some(0.2), hold, set + Duration::from_millis(999)), Some(0.7));
        assert_eq!(step_start(memory, Some(0.2), hold, set + Duration::from_millis(1000)), Some(0.2));
        assert_eq!(step_start(None, Some(0.2), hold, set), Some(0.2));
        assert_eq!(step_start(memory, None, hold, set), Some(0.7));
        assert_eq!(step_start(None, None, hold, set), None);
    }

    /// The Yaesu sliders' fields are held off for the Yaesu time, the others for the TCI time.
    #[test]
    fn each_field_is_held_for_its_own_readback() {
        use RadioFunction::*;
        for f in [YaesuRfGain, YaesuSquelch, YaesuRfPower, Radio2RfGain, Radio2Squelch, Radio2RfPower] {
            assert_eq!(readback_hold(f), YAESU_ACCEPT_AFTER, "{f:?}");
        }
        assert_eq!(readback_hold(Drive), TCI_ACCEPT_AFTER);
    }
}
