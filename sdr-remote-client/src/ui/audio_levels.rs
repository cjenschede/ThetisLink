// SPDX-License-Identifier: GPL-2.0-or-later
//! The audio levels of the desktop: each source as the bars of the server tab and the level keys of
//! the panels read it. Whether a source has a level now is in `RadioView::audio_level`, that a panel
//! shows the microphone in its place in `RadioView::panel_level`, and what it shows of it in
//! `sdr_remote_logic::panel_levels`.

use super::SdrRemoteApp;
pub(super) use sdr_remote_logic::panel_levels::{LEVELS, LEVEL_EVERY, PEAK_HOLD};
pub(super) use sdr_remote_logic::radio_state::{level_text, RadioView, LEVEL_RED};
use sdr_remote_logic::radio_fields::HeardLevels;
use sdr_remote_surface::RadioFunction;
use std::time::Instant;

impl SdrRemoteApp {
    /// The microphone's level and whose it is now, as the server tab names it.
    pub(super) fn mic_level_now(&self) -> (String, f32) {
        let level = self.heard_levels().microphone(self.yaesu_ptt_last_sent);
        if self.yaesu_ptt_last_sent.contains(&true) {
            ("Yaesu Mic:".to_string(), level)
        } else if self.ptt && self.thetis_configured {
            (format!("{} Mic:", self.radio_software_name()), level)
        } else {
            ("Mic:".to_string(), level)
        }
    }

    /// The levels the engine said last, as the phone reads them too (`HeardLevels`).
    pub(super) fn heard_levels(&self) -> HeardLevels {
        HeardLevels {
            capture: self.capture_level,
            rx1: self.playback_level,
            rx1_right: self.playback_level_bin_r,
            rx2: self.playback_level_rx2,
            vrx: [self.playback_level_vrx1, self.playback_level_vrx2],
            yaesu: [self.playback_level_yaesu, self.playback_level_yaesu2],
            yaesu_mic_now: self.yaesu_mic_level,
            yaesu_mic: self.yaesu_mic_levels,
        }
    }

    /// The level of a level function's source, on or not; `None` for another function.
    pub(super) fn source_level(&self, f: RadioFunction) -> Option<f32> {
        self.heard_levels().source_level(f, self.binaural, self.yaesu_ptt_last_sent)
    }

    /// Whether a level is on a panel, so the levels have to keep coming while nothing else redraws.
    pub(super) fn surface_levels_wanted(&self) -> bool {
        self.connected && self.surface_config.mappings.iter().any(|m| LEVELS.contains(&m.function))
    }

    /// Takes the levels of this frame in for the panels.
    pub(super) fn surface_levels_take(&mut self) {
        let mut levels = std::mem::take(&mut self.surface_levels);
        levels.take(|f| self.panel_level(f), Instant::now());
        self.surface_levels = levels;
    }
}
