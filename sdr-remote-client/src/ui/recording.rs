// SPDX-License-Identifier: GPL-2.0-or-later
//! Recording and playing back: the one way to start and stop either, for the buttons of the server
//! tab and for a key.

use super::SdrRemoteApp;
use sdr_remote_logic::commands::Command;
use std::time::{Duration, Instant};

/// How long the record and the play button show what was asked before the engine says the same.
const ASKED_FOR: Duration = Duration::from_secs(1);

/// What can be recorded, in the order of the ticks: RX1, RX2, radio 1, radio 2, VRX1, VRX2.
pub(super) const REC_SOURCES: usize = 6;

impl SdrRemoteApp {
    /// Whether a source is at this station, and whether this client hears it: a recording is what
    /// the client receives.
    pub(super) fn rec_source_state(&self, source: usize) -> (bool, bool) {
        let thetis = self.thetis_configured;
        let both_rx = thetis && self.rx2_present;
        match source {
            0 => (thetis, self.rx1_enabled),
            1 => (both_rx, self.rx2_enabled),
            2 => (self.yaesu_present_last, self.yaesu_enabled),
            3 => (self.yaesu2_present_last, self.yaesu2_enabled),
            4 => (thetis, self.vrx1_enabled),
            _ => (both_rx, self.vrx2_enabled),
        }
    }

    /// The tick of a source.
    pub(super) fn rec_tick(&mut self, source: usize) -> &mut bool {
        match source {
            0 => &mut self.rec_rx1,
            1 => &mut self.rec_rx2,
            2 => &mut self.rec_yaesu,
            3 => &mut self.rec_yaesu2,
            4 => &mut self.rec_vrx1,
            _ => &mut self.rec_vrx2,
        }
    }

    /// What a recording would take now: ticked, there and heard. A tick stands while its source is
    /// not heard, and counts again when it is.
    fn rec_sources(&self) -> [bool; REC_SOURCES] {
        let ticks = [self.rec_rx1, self.rec_rx2, self.rec_yaesu, self.rec_yaesu2, self.rec_vrx1, self.rec_vrx2];
        std::array::from_fn(|i| {
            let (exists, audio_on) = self.rec_source_state(i);
            ticks[i] && exists && audio_on
        })
    }

    pub(super) fn record_usable(&self) -> bool {
        self.recording || self.rec_sources().contains(&true)
    }

    /// Starts a recording of the ticked sources next to the program, or ends it.
    pub(super) fn toggle_recording(&mut self) {
        if self.recording {
            let _ = self.cmd_tx.send(Command::StopRecording);
            self.recording = false;
            self.record_asked = Some((false, Instant::now()));
            return;
        }
        if !self.record_usable() {
            return;
        }
        let [rx1, rx2, yaesu, yaesu2, vrx1, vrx2] = self.rec_sources();
        let path = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())).unwrap_or_default();
        let path = path.to_string_lossy().to_string();
        let _ = self.cmd_tx.send(Command::StartRecording { rx1, rx2, yaesu, yaesu2, vrx1, vrx2, path });
        self.recording = true;
        self.record_asked = Some((true, Instant::now()));
    }

    /// The ticked files of the last recording.
    fn play_paths(&self) -> Vec<String> {
        let ticked = |i: usize| self.play_ticked.get(i).copied().unwrap_or(true);
        self.last_recorded.iter().enumerate().filter(|(i, _)| ticked(*i)).map(|(_, (_, path))| path.clone()).collect()
    }

    /// Not while recording: the files are still being written then.
    pub(super) fn play_usable(&self) -> bool {
        self.playing || (!self.recording && !self.play_paths().is_empty())
    }

    /// Plays the ticked files of the last recording, or ends that.
    pub(super) fn toggle_playback(&mut self) {
        if !self.play_usable() {
            return;
        }
        let play = !self.playing;
        let _ = self.cmd_tx.send(if play { Command::PlayRecording { paths: self.play_paths() } } else { Command::StopPlayback });
        self.playing = play;
        self.play_asked = Some((play, Instant::now()));
    }

    /// Takes over whether the engine records (a file is open) and plays.
    pub(super) fn sync_recording_and_playing(&mut self, recording: bool, playing: bool) {
        take_over(&mut self.record_asked, &mut self.recording, recording);
        take_over(&mut self.play_asked, &mut self.playing, playing);
    }
}

/// Right after a press the engine does not know yet: what was asked stands until it says the same,
/// or for `ASKED_FOR` (a file that could not be opened or read).
fn take_over(asked: &mut Option<(bool, Instant)>, shown: &mut bool, engine: bool) {
    if asked.is_some_and(|(asked, at)| asked != engine && at.elapsed() < ASKED_FOR) {
        return;
    }
    *asked = None;
    *shown = engine;
}
