// SPDX-License-Identifier: GPL-2.0-or-later
//! `SdrRemoteApp::sync_state`: pulls the latest `RadioState` from the server watch
//! channel and fans it out into the UI-side app state each frame (frequencies, modes,
//! meters, Yaesu/VRX/relay/amplitec status, pending-write reconciliation). Extracted
//! verbatim from `ui/mod.rs` - pure relocation, no behaviour change. `pub(super)` keeps
//! it callable from the parent module tree; `use super::*;` brings in the types/imports.

use super::*;
use sdr_remote_logic::panel_look::PanelView;
use sdr_remote_logic::held_fields::{kept_in_new_session, mode_accepts, pending_freq_ends, yaesu_accepts, yaesu_power_pending_ends};

/// A hold on a value set here is over and the radio says another: the hold was shorter than its
/// readback, the radio did not take the value, or it was changed elsewhere meanwhile. Logged as
/// the radio's value is taken, so once per difference.
fn log_hold_over(what: &str, here: u8, radio: u8, since: Option<Instant>) {
    if let Some(t) = since {
        if here != radio {
            log::info!("Hold over: {what} {here} here, the radio says {radio}, {} ms after the last change here; taken", t.elapsed().as_millis());
        }
    }
}

/// One step of the peak a Yaesu's window holds of its raw S reading, as the SDR's meter and the
/// panels hold theirs (`smeter_peak_step`, so one hold time). Never cleared for a transmission: the
/// reading is the radio's own. A new session starts it over, as it does the panels'
/// (`start_the_peaks_over`).
fn yaesu_peak_step(peak: &mut u16, since: &mut Instant, value: u16) {
    let (_, restart) = sdr_remote_logic::state::smeter_peak_step(f32::from(*peak), since.elapsed().as_secs_f32(), f32::from(value), false);
    if restart {
        *peak = value;
        *since = Instant::now();
    }
}

impl SdrRemoteApp {
    /// Every S meter's needle on the desktop starts over in a new session, as the panels' do
    /// (`PanelMemory::new_session`): a needle of the last session is not shown next to a bar that
    /// began again. RX1, RX2 and both Yaesu windows here, each at its first value; the VRX channels
    /// in their own `new_session`, called in the same block.
    fn start_the_peaks_over(&mut self) {
        let now = Instant::now();
        (self.smeter_peak, self.smeter_peak_time) = (sdr_remote_logic::state::SMETER_NO_DATA_DBM, now);
        (self.rx2_smeter_peak, self.rx2_smeter_peak_time) = (sdr_remote_logic::state::SMETER_NO_DATA_DBM, now);
        (self.yaesu_smeter_peak, self.yaesu_smeter_peak_time) = (0, now);
        (self.yaesu2_smeter_peak, self.yaesu2_smeter_peak_time) = (0, now);
    }
}

/// Content fingerprint of a pushed blob. Cheaper to keep than the blob itself, and
/// all we need to know: "is this the same list I already parsed?"
fn blob_hash(text: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut h);
    h.finish()
}

/// Why a slot is being let go.
///
/// One parameter that says the reason, rather than two that say the
/// consequences. Both consequences follow from it: which exit of the shared
/// type runs, and whether the server has to be told.
///
/// It used to call `radio_left_tx()` for all three. That was harmless while the
/// exits only cleared latches; it stopped being harmless the moment one of them
/// grew a rule of its own - a refusal would then have demanded a fresh press,
/// which is exactly the behaviour that was chosen the other way round.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PttRelease {
    /// The server refused. A held key may keep asking - see `PttIntent::want_tx`.
    Refused,
    /// There is no server any more. Nobody to tell.
    LinkGone,
    /// The radio stopped on its own: a time-out timer, the front panel, a fault.
    RadioLeftTx,
}


impl SdrRemoteApp {
    /// Optimistic audio-enable reconciliation (RX1/RX2 share this one path). The
    /// client shows the requested value immediately (set on the toggle / at startup,
    /// even before a connection); the server is authoritative and corrects it, but a
    /// short grace window stops the server's pre-request default from clobbering a
    /// just-made request - which made RX2 flip off-then-on for ~1 s on startup.
    /// `pending` carries (since, want): it clears once the server confirms `want`, or
    /// after the grace window (then the server value wins, so an enable the server
    /// can't or didn't honour turns back off).
    ///
    /// DESIGN NOTE - INVARIANT: the six audio enables (RX1, RX2, VRX1, VRX2, Yaesu1,
    /// Yaesu2) must all show IDENTICAL behaviour - the value the user set (or the
    /// persisted value at startup) appears at once, even before a connection, and the
    /// server may only veto it, never introduce a visible lag. VRX audio (`vrx*_enabled`)
    /// and the Yaesu audio chips (`yaesu*_enabled`) are already client-optimistic: the
    /// server keeps no enabled mirror for them, so the client owns the value outright.
    /// RX1/RX2 are the only two the server also tracks, so they route through this
    /// reconcile to LOOK the same (immediate) while the server can still turn them off.
    /// If VRX or Yaesu ever gain a server-side enabled state, send them through THIS
    /// helper too - never a bespoke server-clobber path (a direct `self.x = state.x`
    /// is exactly what gave RX2 the ~1 s off-then-on lag this fixes).
    fn reconcile_audio_enable(cur: &mut bool, pending: &mut Option<(Instant, bool)>, server: bool) {
        const GRACE: std::time::Duration = std::time::Duration::from_secs(3);
        match *pending {
            Some((since, want)) => {
                if server == want || since.elapsed() >= GRACE {
                    *cur = server;
                    *pending = None;
                } else {
                    *cur = want; // still optimistic within the grace window
                }
            }
            None => *cur = server,
        }
    }

    /// The radio stopped transmitting without us asking, so let go of the local PTT
    /// latch too.
    ///
    /// It stops on its own more often than you would think: a TX time-out timer runs
    /// out, a fault trips, someone keys the set's own PTT. The button already goes
    /// grey (it follows the reported state), but the latch behind it stayed held, so
    /// the next click only released a PTT that was no longer transmitting and it took
    /// a second click to key again - exactly the moment you did not want to press
    /// twice.
    ///
    /// Caller checks for a confirmed transmitting -> not transmitting edge. Acting on
    /// "not transmitting" alone would unlatch in the gap between keying and the server
    /// confirming it.
    /// Let go of every PTT, whatever the reason.
    ///
    /// One function for one exit, because there is more than one way out and
    /// they kept being wired one at a time. Two of them are here now: the link
    /// dying, and the operator pressing Disconnect.
    ///
    /// That second one used to miss it. The button sets `self.connected = false`
    /// straight away so the label flips at once, and the block below then reads
    /// `was_connected` - already false - so the release never ran. Disconnecting
    /// while transmitting left the latches standing, and the next connect keyed
    /// the radio on its own.
    pub(super) fn release_all_ptt(&mut self) {
        // The link is gone, so there is nobody to tell. Marking it as sent is
        // right here and only here: a reconnect starts a fresh session in which
        // this client holds nothing. All three transmitters through the one
        // exit - until build 77 Thetis was three booleans here, and the
        // Bluetooth button's was missing.
        for tx in 0..3 {
            self.release_tx_latch(tx, PttRelease::LinkGone, false);
        }
        // Nor does a key of a panel that is still down hold anything in the next session.
        self.surface_memory.ptt.clear();
    }

    /// Which sources the Thetis transmitter re-reads every frame: the spacebar
    /// always, the mouse only in momentary mode - see `resampled_sources`.
    pub(super) fn thetis_resampled_sources(&self) -> &'static [sdr_remote_logic::ptt_intent::PttSource] {
        use sdr_remote_logic::ptt_intent::PttSource;
        if self.ptt_toggle_mode {
            &[PttSource::Space]
        } else {
            &[PttSource::Space, PttSource::Mouse]
        }
    }

    /// Which sources this client re-reads out of the input state every frame,
    /// for this slot.
    ///
    /// The spacebar always. The mouse only in momentary mode - a click in
    /// toggle mode flips a latch and nothing ever reports it released, so a
    /// wait on it would never end. See `PttIntent::stop_and_wait_for_release`.
    pub(super) fn resampled_sources(&self, slot: u8) -> &'static [sdr_remote_logic::ptt_intent::PttSource] {
        use sdr_remote_logic::ptt_intent::PttSource;
        let toggle = if slot == 0 { self.yaesu_ptt_toggle_mode } else { self.yaesu2_ptt_toggle_mode };
        if toggle {
            &[PttSource::Space]
        } else {
            &[PttSource::Space, PttSource::Mouse]
        }
    }

    /// Let go of one slot.
    ///
    /// `tell_the_server` is the difference between "we stopped" and "we stopped
    /// and nobody else knows". Faking `yaesu_ptt_last_sent = false` makes the
    /// next frame compare a want of false against a last-sent of false, find no
    /// change, and send nothing - so this client's button went grey while the
    /// server still had it down as the holder of that transmitter. Every other
    /// client then saw "TX in use" for good, and it only cleared when this one
    /// did a real press and released it (2026-09-04, measured on a 991A
    /// running into its time-out timer).
    ///
    /// Leaving `last_sent` alone lets the ordinary path notice the change and
    /// send the release. Only a dead link suppresses that, because there is
    /// nobody to tell.
    /// `mixed` only reaches the log line, and it has to: on a jump the exit is
    /// chosen conservatively, so the line named a cause that was not
    /// necessarily the one that happened. This log is the only thing anyone has
    /// to judge the behaviour by, and a proof that cannot fail is not a proof.
    fn release_ptt_latch(&mut self, slot: u8, why: PttRelease, mixed: bool) {
        self.release_tx_latch(slot as usize + 1, why, mixed);
    }

    /// Let go of one transmitter, in `PttTarget` order: 0 Thetis, 1 and 2 the
    /// Yaesu slots. One function for all three since build 77; before that the
    /// Thetis exits were hand-written booleans at every call site.
    pub(super) fn release_tx_latch(&mut self, tx: usize, why: PttRelease, mixed: bool) {
        let name = ["thetis", "yaesu1", "yaesu2"][tx];
        let l = if tx == 0 { self.thetis_latches } else { self.yaesu_latches[tx - 1] };
        log::info!(
            "PTT release {} ({}{}) latches mouse={} space={} midi={} bluetooth={} surface={} wait={}",
            name,
            match why {
                PttRelease::Refused => "refused by the server",
                PttRelease::LinkGone => "link gone",
                PttRelease::RadioLeftTx => "radio left TX",
            },
            if mixed { ", more than one refusal missed" } else { "" },
            l.mouse,
            l.space,
            l.midi,
            l.bluetooth,
            l.surface,
            l.needs_new_press,
        );
        // Every latch, not just the mouse: they are OR-ed into one request now,
        // so one left standing keys the radio again on the next frame.
        // An exit of the shared type, and then one assignment. Not eight lines with one
        // that can be forgotten - which is exactly the fault that was found here and
        // that no test saw.
        let resampled = if tx == 0 {
            self.thetis_resampled_sources()
        } else {
            self.resampled_sources((tx - 1) as u8)
        };
        let mut intent = l.intent();
        match why {
            PttRelease::Refused => intent.refused(),
            PttRelease::LinkGone => intent.link_gone(resampled),
            PttRelease::RadioLeftTx => intent.radio_left_tx(resampled),
        }
        let next = sdr_remote_logic::ptt_intent::Latches::from_intent(&intent);
        if tx == 0 {
            self.thetis_latches = next;
            if why == PttRelease::LinkGone {
                self.ptt = false;
            }
        } else {
            self.yaesu_latches[tx - 1] = next;
            if why == PttRelease::LinkGone {
                self.yaesu_ptt_last_sent[tx - 1] = false;
            }
        }
        // With the link gone nothing is on any more, and the mute goes with it.
        self.mute_playback_while(self.ptt || self.yaesu_ptt_last_sent.contains(&true));
    }

    /// Is the "USB lost" notice up for this radio slot?
    ///
    /// The rule itself lives in `sdr_remote_logic::usb_lost` so it can be
    /// tested; this only feeds it the two facts and the clock.
    pub(super) fn usb_lost_showing(&self, slot: usize) -> bool {
        let absent = if slot == 0 { !self.yaesu_present_last } else { !self.yaesu2_present_last };
        let holding = self.yaesu_ptt_last_sent[slot];
        sdr_remote_logic::usb_lost::showing(
            absent,
            holding,
            self.usb_lost_last_true[slot].map(|t| t.elapsed()),
        )
    }

    /// RX1's or RX2's (`rx2`) mode `mode` was sent from here: taken at once, the server's mode
    /// held off for `MODE_ACCEPT_AFTER`, and the filter edges of the new mode taken again.
    pub(super) fn mode_taken_here(&mut self, rx2: bool, mode: u8) {
        if rx2 {
            self.rx2_mode = mode;
            self.rx2_filter_changed_at = None;
        } else {
            self.mode = mode;
            self.filter_changed_at = None;
        }
        self.tci_control_changed_at = Some(Instant::now());
    }

    /// A value of radio `slot` was set from here: its readback held off for `YAESU_ACCEPT_AFTER`.
    pub(super) fn yaesu_held_here(&mut self, slot: u8) {
        let at = Some(Instant::now());
        if slot == 1 { self.yaesu2_control_changed_at = at } else { self.yaesu_control_changed_at = at }
    }

    pub(super) fn sync_state(&mut self) {
        let state = self.state_rx.borrow().clone();
        self.state_heard = [state.rx2_heard, state.yaesu_heard, state.yaesu2_heard];
        // What a panel reads that follows the server as it comes in: one list, the app's too
        // (`panel_follow`). A field with a rule of its own is followed further down.
        macro_rules! follow {
            ($(($f:ident): $t:ty),* $(,)?) => { $(self.$f = state.$f.clone();)* };
        }
        sdr_remote_logic::with_server_followed_fields!(follow);
        // The STATE subscriptions. A Yaesu's (freq/s-meter/CAT) follows the OPEN window, separate
        // from the audio checkbox -> a muted window stays live, and a panel layer that shows
        // something of the radio asks for it as an open window does. RX2's is only such a layer's:
        // its sound and its spectrum bring it along. Reset on disconnect so
        // it is re-sent after reconnect (server default is off).
        // Cleared by the session counter above rather than by `!state.connected`:
        // this was a fourth path with the same weakness. After a quick restart
        // the server has forgotten the subscription while this side still
        // believes it was sent, and then the comparison below finds nothing to
        // do and the window stays dead.
        for (i, of) in sdr_remote_surface::StateOf::ALL.into_iter().enumerate() {
            use sdr_remote_surface::StateOf;
            let (name, control, window) = match of {
                // The window of VRX2 has a key that takes the frequency of RX2.
                StateOf::Rx2 => ("RX2", ControlId::Rx2StateEnable, self.vrx2_popout),
                StateOf::Radio1 => ("Radio 1", ControlId::YaesuStateEnable, self.yaesu_popout),
                StateOf::Radio2 => ("Radio 2", ControlId::Yaesu2StateEnable, self.yaesu2_popout),
            };
            let panel = self.surface_shows(of);
            let want = window || panel;
            if self.state_asked[i] != Some(want) {
                self.state_asked[i] = Some(want);
                let _ = self.cmd_tx.send(Command::SetControl(control, want as u16));
                log::info!("{name} state asked for: {want} (window {window}, panel {panel})");
            }
        }
        // Send Yaesu enable on first connect if persisted as enabled
        if state.connected && self.yaesu_enabled && !self.yaesu_enable_sent {
            let _ = self.cmd_tx.send(Command::SetControl(
                ControlId::YaesuEnable, 1));
            let _ = self.cmd_tx.send(Command::SetYaesuVolume(self.yaesu_volume));
            // Sync local mic gain to engine
            let _ = self.cmd_tx.send(Command::SetYaesuTxGain(self.yaesu_mic_gain));
            // Sync client-side TX chain (compressor + AGC) radio 1.
            let _ = self.cmd_tx.send(Command::SetYaesuCompressor(self.yaesu_compressor));
            let _ = self.cmd_tx.send(Command::SetYaesuCompTiming(self.yaesu_comp_attack_ms, self.yaesu_comp_release_ms));
            let _ = self.cmd_tx.send(Command::SetYaesuTxAgc(self.yaesu_tx_agc));
            // Once per session: the engine logs only a change, and these are
            // the same values again after a network switch.
            log::info!("Yaesu TX chain: EQ {}, comp {}, attack {:.3} ms, release {:.1} ms, AGC {}",
                if !self.yaesu_eq_enabled { "off" } else if self.yaesu_eq_advanced { "advanced" } else { "standard" },
                self.yaesu_compressor, self.yaesu_comp_attack_ms, self.yaesu_comp_release_ms,
                if self.yaesu_tx_agc { "on" } else { "off" });
            self.yaesu_enable_sent = true;
        }
        // 991A memory auto-read on radio DETECTION (yaesu_connected rising edge),
        // INDEPENDENT of audio-enable - just like the FTX-1. The enable block above
        // is gated on yaesu_enabled; with audio off the auto-read didn't fire and the
        // client showed the loaded file (e.g. 24) instead of the radio (23).
        // `self.yaesu_connected` = previous-frame value (updated further down).
        if state.yaesu_connected && !self.yaesu_connected {
            self.yaesu_mem_radio_received = false;
            // value 1 = "the server's copy is fine". The server reads the radio once
            // when the radio connects; asking it to walk 117 channels again for every
            // client that turns up repeats work whose answer has not changed, and
            // blocks the CAT link while it does. The Read radio button still sends 0
            // and forces a real read. An older server ignores the value and reads the
            // radio, which is simply today's behaviour.
            let _ = self.cmd_tx.send(Command::SetControl(ControlId::YaesuReadMemories, 1));
            log::info!("[radio0] 991A detected (yaesu_connected rising): asked the server for its memory list");
        }
        // Dual-radio slot 1: the same Yaesu-enable also switches on the 2nd radio.
        // The client is dual-radio-aware -> sends Yaesu2Enable=1 (arrives on
        // yaesu2_addrs, gets RadioInfo + slot-1 data) and sets the muted-started
        // slot-1 volume to the UI value (unmute, build-88 lesson).
        if state.connected && self.yaesu2_enabled && !self.yaesu2_enable_sent {
            let _ = self.cmd_tx.send(Command::SetYaesu2Enable(true));
            let _ = self.cmd_tx.send(Command::SetYaesu2Volume(self.yaesu2_volume));
            // Sync local mic-gain to engine (like the 991A).
            let _ = self.cmd_tx.send(Command::SetYaesu2TxGain(self.yaesu2_mic_gain));
            // Sync client-side TX chain (compressor + AGC) radio 2 (FTX-1).
            let _ = self.cmd_tx.send(Command::SetYaesu2Compressor(self.yaesu2_compressor));
            let _ = self.cmd_tx.send(Command::SetYaesu2CompTiming(self.yaesu2_comp_attack_ms, self.yaesu2_comp_release_ms));
            let _ = self.cmd_tx.send(Command::SetYaesu2TxAgc(self.yaesu2_tx_agc));
            log::info!("Yaesu2 TX chain: EQ {}, comp {}, attack {:.3} ms, release {:.1} ms, AGC {}",
                if !self.yaesu2_eq_enabled { "off" } else if self.yaesu2_eq_advanced { "advanced" } else { "standard" },
                self.yaesu2_compressor, self.yaesu2_comp_attack_ms, self.yaesu2_comp_release_ms,
                if self.yaesu2_tx_agc { "on" } else { "off" });
            // FT0 = MAIN as active RX/TX -> audio follows A/MAIN (doesn't jump to SUB).
            let _ = self.cmd_tx.send(Command::SetControl(ControlId::Yaesu2Button, 11));
            self.yaesu2_enable_sent = true;
        }
        // FTX-1 memory auto-read on CAT DETECTION (yaesu2_connected rising edge),
        // INDEPENDENT of audio-enable: the memory loads as soon as the radio is
        // detected. The enable block above is gated on yaesu2_enabled (audio)
        // and therefore didn't run when the FTX-1 audio is off - hence the
        // auto-read never fired. `self.yaesu2_connected` = previous-frame value
        // (updated further down), so this is a real rising edge. Deferred
        // ~1.5s so radio+server settle.
        if state.yaesu2_connected && !self.yaesu2_connected {
            // FTX-1 detected -> read the memory NOW. No client-side timer:
            // it doesn't fire while the client is idle (no repaint, audio off +
            // windows closed). The server does a whole-scan retry for the cold radio.
            self.yaesu2_mem_radio_received = false;
            let _ = self.cmd_tx.send(Command::SetControl(ControlId::Yaesu2ReadMemories, 1));
            log::info!("[radio1] FTX-1 detected (yaesu2_connected rising): asked the server for its memory list");
        }
        // A new session, counted rather than sensed. Everything that has to be
        // asked for again hangs off this one line now.
        //
        // It used to hang off `!state.connected`, and that is a flank: it
        // exists at an instant, it arrives through a watch channel that keeps
        // only the latest value, and this loop reads that once a frame. A
        // server that restarted and came back quickly therefore never happened
        // here - so VRX and both Yaesu slots were never asked for again, while
        // the engine's own restore (which reads its own variable and cannot
        // miss anything) brought RX1 and RX2 back. That is precisely the
        // "only RX comes back, VRX stays silent" that was reported, and it
        // got worse rather than better when the engine side was fixed first
        // (2026-08-16).
        // A new session: the server authenticated us again. That happens on a
        // first connect, on a server restarted inside the time-out and on a
        // network switch - in the last two `connected` never goes down. What
        // THIS side holds per session (the PTT latches, the subscriptions it
        // asks for again below) hangs on this edge. What the server has to be
        // told again, the engine replays itself (session_intent).
        //
        // A server without a password never authenticates, so this edge never
        // fires there and nothing below runs - nor the engine's replay. Known,
        // list point 17; the GUI requires a password.
        let new_session = state.session_generation != self.session_generation_seen;
        if new_session {
            self.session_generation_seen = state.session_generation;
            // A new session on a link that never went down: the server
            // authenticated us again (a restart inside the time-out, a network
            // switch). The engine let go of its transmit flags there
            // (session_lost!() on AUTH_ACCEPTED, build 60) - and without this
            // the latch here stayed shut with the finger still on the key, so
            // the button was red and the engine asked for nothing.
            // The one exit for every PTT; a no-op on a first connect.
            self.release_all_ptt();
            // A full-band row of the last session is not of now: the panels wait for this one's,
            // as the app does. On a link that went down the view was reset already.
            (self.full_row_at, self.rx2_full_row_at) = (None, None);
            // What was set here in the last session may never have reached the radio: the
            // server's values are taken again at once, and a next step goes on from those. A
            // change made since this session began, before this frame saw it, belongs to it and
            // keeps its hold (`kept_in_new_session`), as in the app.
            let started = state.session_started_at;
            let kept = |stamp: Option<Instant>| kept_in_new_session(stamp, started);
            self.tci_control_changed_at = kept(self.tci_control_changed_at);
            (self.filter_changed_at, self.rx2_filter_changed_at) = (kept(self.filter_changed_at), kept(self.rx2_filter_changed_at));
            // The TX filter of this station was not set from here yet.
            self.last_tx_follow_sent = None;
            self.yaesu_control_changed_at = kept(self.yaesu_control_changed_at);
            self.yaesu2_control_changed_at = kept(self.yaesu2_control_changed_at);
            // A value waiting for its answer goes with the stamp of when it was sent.
            fn pending<T>(value: &mut Option<T>, at: &mut Option<Instant>, started: Option<Instant>) {
                *at = kept_in_new_session(*at, started);
                if at.is_none() {
                    *value = None;
                }
            }
            pending(&mut self.yaesu_power_pending, &mut self.yaesu_power_pending_at, started);
            pending(&mut self.yaesu2_power_pending, &mut self.yaesu2_power_pending_at, started);
            pending(&mut self.pending_freq, &mut self.pending_freq_at, started);
            pending(&mut self.rx2_pending_freq, &mut self.rx2_pending_freq_at, started);
            pending(&mut self.yaesu_pending_freq, &mut self.yaesu_pending_freq_at, started);
            pending(&mut self.yaesu2_pending_freq, &mut self.yaesu2_pending_freq_at, started);
            // What the panels hold of the last session, in the one place every front-end calls.
            sdr_remote_logic::panel_frame::new_session(self);
            self.start_the_peaks_over();
            // The last session's spectrum is not this one's: a panel takes none of it as new, and
            // the next one to come is taken (the engine cleared its own copy, so that is this
            // session's).
            self.spectrum_bins_at = None;
            for spectrum in [&mut self.rx1_spectrum, &mut self.rx2_spectrum, &mut self.vrx1_spectrum, &mut self.vrx2_spectrum] {
                spectrum.new_session();
            }
            self.vrx_state_sync_pending = true;
            self.yaesu_enable_sent = false;
            self.yaesu2_enable_sent = false;
            self.yaesu2_autoread_at = None;
            self.state_asked = [None; 3];
            log::info!(
                "new session {}: asking for VRX and Yaesu again",
                state.session_generation
            );
        }
        // Force HF to A (FTX-1): HF always wins the USB-audio. If HF is on B
        // while A is VHF/UHF, you'd transmit on A (FT0) but hear HF on B =
        // split. An A/B-swap (SV) brings HF to A/MAIN -> audio + TX + control
        // back together on A. (<100 MHz = HF/low incl. 6m/4m = the SDR receiver;
        // >100 MHz = VHF/UHF.) 2s cooldown prevents repeated swapping before the
        // state update is in.
        if state.yaesu2_connected {
            let a_hf = state.yaesu2_freq_a > 0 && state.yaesu2_freq_a < 100_000_000;
            let b_hf = state.yaesu2_freq_b > 0 && state.yaesu2_freq_b < 100_000_000;
            let cooldown_ok = self.yaesu2_hf_swap_at
                .map_or(true, |t| t.elapsed().as_millis() > 2000);
            if b_hf && !a_hf && cooldown_ok {
                let _ = self.cmd_tx.send(Command::SetControl(ControlId::Yaesu2SelectVfo, 2));
                self.yaesu2_hf_swap_at = Some(std::time::Instant::now());
            }
        }
        // VRX1+VRX2 state sync: when the server reconnects, push the
        // locally-persisted state for BOTH channels (enable + freq +
        // mode + volume) so the server matches what the client thinks
        // it has. Without this, a client-only restart would leave the
        // GUI showing defaults while the server still ran the previous
        // session's VRX state (or vice versa).
        if state.connected && self.vrx_state_sync_pending {
            // Re-send wideband audio toggle on (re)connect. App::new fires
            // it before server_addr is set, which drops the command -
            // server then defaults to NB until user toggles. Resending
            // here after handshake fixes the startup mismatch.
            let _ = self.cmd_tx.send(Command::SetThetisWidebandAudio(self.thetis_wideband_audio));
            // Same reason as the wideband toggle: the send at App::new is dropped
            // because server_addr is not set yet, so the server would keep its
            // default (on) while the GUI shows off.
            let _ = self.cmd_tx.send(Command::SetFullSpectrumEnabled(self.full_spectrum_enabled));
            // And the view itself. The client starts at 32x and assumed the
            // server did too; the server starts at 1x. Nothing sent it the
            // difference, because zoom and pan are only sent when they change
            // and neither had. So the server cut a window the client was not
            // drawing, and the band edges sat wrong until something forced a
            // send - which switching the full-band spectrum on happened to do,
            // permanently, which is why that looked like the cure (2026-08-14).
            //
            // Sent on every (re)connect, not once at startup: the server keeps
            // this per client and forgets it when the client goes away.
            let _ = self.cmd_tx.send(Command::SetSpectrumZoom(self.spectrum_zoom));
            let _ = self.cmd_tx.send(Command::SetSpectrumPan(self.spectrum_pan));
            self.last_sent_zoom = self.spectrum_zoom;
            self.last_sent_pan = self.spectrum_pan;
            let _ = self.cmd_tx.send(Command::SetRx2SpectrumZoom(self.rx2_spectrum_zoom));
            let _ = self.cmd_tx.send(Command::SetRx2SpectrumPan(self.rx2_spectrum_pan));
            self.rx2_last_sent_zoom = self.rx2_spectrum_zoom;
            self.rx2_last_sent_pan = self.rx2_spectrum_pan;
            let _ = self.cmd_tx.send(Command::SetVrxMode(self.vrx1_mode));
            // The server keeps the VRX window offset per client and forgets it
            // when the client goes; 0 here matches its own default.
            self.vrx1_last_sent_pan_hz = 0;
            self.vrx2_last_sent_pan_hz = 0;
            if self.vrx1_freq_hz > 0 {
                let _ = self.cmd_tx.send(Command::SetVrxFrequency(self.vrx1_freq_hz));
            }
            let _ = self.cmd_tx.send(Command::SetVrxVolume(self.vrx1_volume));
            let _ = self.cmd_tx.send(Command::SetVrxEnabled(self.vrx1_enabled));

            let _ = self.cmd_tx.send(Command::SetVrx2Mode(self.vrx2_mode));
            if self.vrx2_freq_hz > 0 {
                let _ = self.cmd_tx.send(Command::SetVrx2Frequency(self.vrx2_freq_hz));
            }
            let _ = self.cmd_tx.send(Command::SetVrx2Volume(self.vrx2_volume));
            let _ = self.cmd_tx.send(Command::SetVrx2Enabled(self.vrx2_enabled));
            let _ = self.cmd_tx.send(Command::SetVrxFilter(0, self.vrx1_filter_low_hz, self.vrx1_filter_high_hz));
            let _ = self.cmd_tx.send(Command::SetVrxFilter(1, self.vrx2_filter_low_hz, self.vrx2_filter_high_hz));
            // VRX rate-mode + SAM auto-tune - resync.
            let _ = self.cmd_tx.send(Command::SetVrxRateMode(self.vrx_rate_mode));
            let _ = self.cmd_tx.send(Command::SetVrxRateMode2(self.vrx_rate_mode2));
            let _ = self.cmd_tx.send(Command::SetVrxAutoTune(0, self.vrx1_auto_tune));
            let _ = self.cmd_tx.send(Command::SetVrxAutoTune(1, self.vrx2_auto_tune));
            // Re-send high-res spectrum subscription on (re)connect; SEPARATE from the
            // VRX audio checkbox (checkbox model): gated on high_res, not on vrx_enabled.
            if self.vrx1_high_res_spectrum {
                let span_hz = self.vrx_requested_span_hz(VrxChannel::Vrx1);
                self.vrx1_high_res_last_span_hz = span_hz;
                let _ = self.cmd_tx.send(Command::SetVrxHighResSpectrum(0, true, span_hz));
            }
            if self.vrx2_high_res_spectrum {
                let span_hz = self.vrx_requested_span_hz(VrxChannel::Vrx2);
                self.vrx2_high_res_last_span_hz = span_hz;
                let _ = self.cmd_tx.send(Command::SetVrxHighResSpectrum(1, true, span_hz));
            }
            self.vrx_state_sync_pending = false;
        }
        // MEASUREMENT ONLY (2026-08-16, onderzoek reconnect). Held against what
        // the server says it has, for the two families this side owns and the
        // engine cannot see: VRX and the two Yaesu slots.
        //
        // The prediction being tested is that these go quiet together with the
        // VRX restore, because both hang on the same sampled edge - `connected`
        // arrives through a watch channel that only keeps the latest value, and
        // this loop reads it once a frame (twice a second while disconnected).
        // A `false` between two frames never existed here. Nothing is corrected;
        // that comes after this line has shown when it happens.
        if let Some(theirs) = state.server_subs {
            use sdr_remote_core::protocol::SubscriptionMask as M;
            let mut ours = M::default();
            ours.set(M::VRX1, self.vrx1_enabled);
            ours.set(M::VRX2, self.vrx2_enabled);
            ours.set(M::YAESU, self.yaesu_enabled);
            ours.set(M::YAESU2, self.yaesu2_enabled);
            const MINE: u16 = M::VRX1 | M::VRX2 | M::YAESU | M::YAESU2;
            let differ = (ours.0 ^ theirs.0) & MINE;
            if differ != self.subs_differ_seen {
                self.subs_differ_seen = differ;
                if differ == 0 {
                    log::info!("UI subscriptions agree again");
                } else {
                    log::warn!(
                        "UI subscriptions disagree on {:?}: we want {:#06x}, the server has {:#06x}",
                        M::names_of(differ), ours.0 & MINE, theirs.0 & MINE
                    );
                }
            }
        }

        // Note for whoever looks here for the zoom: the zoom flags are
        // deliberately NOT reset on a new session. Resetting them meant every
        // reconnect derived the opening zoom again and threw away whatever the
        // operator had set - and with a relay in the path, a link that drops
        // for a moment costs them their view. The width is matched once per
        // session; after that the zoom is the operator's, and a reconnect
        // re-sends it rather than replacing it (2026-08-15).
        // TL2-1 ctun-auto-recenter: snapshot previous connected-state before mutation,
        // otherwise we don't detect false->true reconnects (an older
        // `state.connected && !self.connected` check never worked because
        // self.connected would already be mutated here). Bug was latent - the
        // zoom-reset block on reconnect was probably skipped for a while.
        let was_connected = self.connected;
        self.connected = state.connected;
        // The connection went away. Let go of every PTT.
        //
        // There were two ways out of a standing PTT - a refusal, and the radio
        // dropping out of TX - and neither of them is "the link died". So the
        // button stayed red on a client that was talking to nobody, until it
        // reconnected and the radio state came back to clear it. Observed on
        // 2026-09-03 with the network pulled mid-transmission.
        if was_connected && !state.connected {
            self.release_all_ptt();
            // A rotor heading chosen on a panel is for this session only.
            self.surface_rotor_target = None;
        }
        // An Ultrabeam frequency being chosen is for the antenna as it was there.
        if !state.connected || !state.ub_connected {
            self.ub_chosen = None;
        }
        // A refusal means this client is not transmitting, so the local
        // optimistic PTT has to come back down. Showing a "blocked" label while
        // the button stays red says two things at once, and only one of them is
        // true. The red is local on purpose - a press must not wait for a round
        // trip - which is exactly why something has to take it back when the
        // answer arrives (part A-2).
        // On the counter, not on the flag. A refusal can be raised and
        // settled again between two frames - the engine publishes per packet,
        // the screen looks once a frame, and a `watch` channel keeps only the
        // newest value. Reading the level meant reading straight past it, and
        // that is what happened on 2026-09-05: the refusal arrived, the engine
        // logged that it had understood it, and this block never ran.
        let missed = state.ptt_denial.seq.wrapping_sub(self.ptt_denial_seq);
        if missed != 0 {
            self.ptt_denial_seq = state.ptt_denial.seq;
            // More than one refusal since the last frame: the record carries
            // the newest one's payload only. `PttDenial::releases` answers what
            // that means - the newest refusal plus whatever is still refused,
            // which reaches the missed refusals that still matter and leaves
            // the transmitters that were never involved alone.
            //
            // Letting go of everything was the first answer and it was too
            // broad: a held Thetis being refused produces refusals at audio
            // rate, so two in a frame is ordinary, and it dragged both radios
            // along every time.
            //
            // The counter is what makes any of this visible. Reading the flag,
            // such a frame looked exactly like a frame with one refusal in it.
            let mixed = missed > 1;
            // Which exit depends on WHO let go, and the server now says so.
            //
            // Another client holding it lets a held key keep asking - it gets
            // its turn. The server stepping off because the radio stopped or is
            // about to means the opposite: asking again walks straight back into
            // the same time-out, so the key has to be released first.
            let why = if mixed || state.ptt_denial.server_released {
                PttRelease::RadioLeftTx
            } else {
                PttRelease::Refused
            };
            // Only the transmitters the refusal is about. Both radios were
            // released on every refusal before, so a refusal on radio 2 let go
            // of radio 1 as well.
            //
            // The numbering differs on purpose and is worth reading twice:
            // the refusal counts transmitters (0 Thetis, 1 radio one,
            // 2 radio two), the latches count radio slots (0 radio one,
            // 1 radio two).
            if state.ptt_denial.releases(missed, 0) {
                // The same exit as the Yaesu slots, with the same reason: a
                // refusal lets a held key keep asking, the radio stopping on its
                // own makes it wait for a fresh press (build 77; before that
                // Thetis cleared three booleans whatever the reason).
                self.release_tx_latch(0, why, mixed);
            }
            if state.ptt_denial.releases(missed, 1) {
                self.release_ptt_latch(0, why, mixed);
                // And the sign on that radio's own button, as a refusal by this
                // client itself already set it. Without this a server refusal
                // of a Yaesu - a PTT, or since build 124 a CW key sent to it - was
                // only seen in the general label beside Thetis's PTT.
                self.yaesu_refused_at[0] = Some(std::time::Instant::now());
            }
            if state.ptt_denial.releases(missed, 2) {
                self.release_ptt_latch(1, why, mixed);
                self.yaesu_refused_at[1] = Some(std::time::Instant::now());
            }
        }
        // The clock for the "USB lost" notice. Stamped while it is happening,
        // read for as long as the notice has to stay up afterwards.
        for slot in 0usize..2 {
            let absent = if slot == 0 { !self.yaesu_present_last } else { !self.yaesu2_present_last };
            if absent && self.yaesu_ptt_last_sent[slot] {
                self.usb_lost_last_true[slot] = Some(Instant::now());
            }
        }
        // The sign itself stays a level: it says "something is refused right
        // now", which is exactly what a level means.
        self.ptt_denied = state.ptt_denial.active();
        self.server_build = state.server_build.clone();
        self.server_fine_spectrum_view = state.server_fine_spectrum_view;
        self.measurement_file = state.measurement_file.clone();
        self.rtt_ms = state.rtt_ms;
        self.jitter_ms = state.jitter_ms;
        self.buffer_depth = state.buffer_depth;
        self.rx_packets = state.rx_packets;
        self.yaesu_audio_packets = state.yaesu_audio_packets;
        self.yaesu_jitter_ms = state.yaesu_jitter_ms;
        self.yaesu_buffer_depth = state.yaesu_buffer_depth;
        self.yaesu2_audio_packets = state.yaesu2_audio_packets;
        self.yaesu2_jitter_ms = state.yaesu2_jitter_ms;
        self.yaesu2_buffer_depth = state.yaesu2_buffer_depth;
        self.vrx1_audio_packets = state.vrx1_audio_packets;
        self.vrx1_jitter_ms = state.vrx1_jitter_ms;
        self.vrx1_buffer_depth = state.vrx1_buffer_depth;
        self.vrx2_audio_packets = state.vrx2_audio_packets;
        self.vrx2_jitter_ms = state.vrx2_jitter_ms;
        self.vrx2_buffer_depth = state.vrx2_buffer_depth;
        self.down_kbps = state.down_kbps;
        self.up_kbps = state.up_kbps;
        self.bw_breakdown = state.bw_breakdown.clone();
        self.loss_percent = state.loss_percent;
        self.capture_level = state.capture_level;
        self.playback_level = state.playback_level;
        self.playback_level_bin_r = state.playback_level_bin_r;
        self.playback_level_rx2 = state.playback_level_rx2;
        self.playback_level_yaesu = state.playback_level_yaesu;
        self.playback_level_yaesu2 = state.playback_level_yaesu2;
        self.playback_level_vrx1 = state.playback_level_vrx1;
        self.playback_level_vrx2 = state.playback_level_vrx2;
        self.yaesu_mic_level = state.yaesu_mic_level;
        self.yaesu_mic_levels = state.yaesu_mic_levels;
        self.mic_input_clip = state.mic_input_clip;
        // Clear pending freq: must be at least 200ms old AND (exact match or >1s stale)
        if let Some(pf) = self.pending_freq {
            if pending_freq_ends(pf, self.pending_freq_at, state.frequency_hz, Instant::now()) {
                self.pending_freq = None;
                self.pending_freq_at = None;
                self.rx1_force_full_tuning = false;
            }
        }
        // Accept server frequency only when no pending change
        if self.pending_freq.is_none() {
            self.frequency_hz = state.frequency_hz;
        }
        // UltraBeam auto-track: send SetFrequency when tracked VFO changes by >= 25 kHz
        if self.ub_auto_track && self.ub_connected {
            let (track_hz, _) = self.ub_track_vfo();
            let track_khz = (track_hz / 1000) as u16;
            let diff = (track_khz as i32 - self.ub_last_auto_khz as i32).unsigned_abs();
            if track_khz >= 1800 && track_khz <= 54000 && diff >= 25 {
                self.ub_last_auto_khz = track_khz;
                let _ = self.cmd_tx.send(Command::UbSetFrequency(track_khz, self.ub_direction));
            }
        }
        // Accept mode from server only if no recent local change
        let mode_accept = mode_accepts(self.tci_control_changed_at, Instant::now());
        // The controls block below may clear the stamp; RX2's mode further down logs against it.
        let mode_held_since = self.tci_control_changed_at;
        if mode_accept {
            log_hold_over("RX1 mode", self.mode, state.mode, mode_held_since);
        }
        if mode_accept && state.mode != self.mode {
            self.filter_changed_at = None; // accept new filter values on mode change
            self.mode = state.mode;
        }
        sdr_remote_logic::state::smeter_peak_hold(&mut self.smeter_peak, &mut self.smeter_peak_time, state.smeter, state.smeter_tx || state.other_tx);
        // Reset zoom on reconnect or power ON. Span is reset to 0 so the first
        // spectrum packet triggers zoom calculation. Use `was_connected`
        // snapshot - see comment above on connected-state mutation.
        //
        // Only the rising edge of `connected`, on purpose. A new session on a
        // link that never went down (`new_session` above) needs nothing from
        // here: AllowZoomBelow2x and the S-meter source are in
        // SESSION_SCOPED_CONTROLS and the engine replays them itself at the
        // authentication (session_intent), and SetMultiTx never leaves the
        // engine. This edge is easily read as a gap; it is not.
        let reconnected = state.connected && !was_connected;
        if reconnected {
            // The engine starts off and remembers nothing across a session, so this choice
            // has to travel with every connection. Forgetting it means the checkbox is on and
            // the fan-out does not work - a setting that lies is worse than one that is not
            // there.
            let _ = self.cmd_tx.send(Command::SetMultiTx(self.multi_tx));
        }
        if reconnected || (state.power_on && !self.power_on) {
            // The bins are cleared with the span they belong to. Setting the
            // span to 0 alone left the previous session's full-band picture in
            // place, and two decisions further down read `is_empty()` on it to
            // choose what to draw (2026-08-15).
            self.reset_view_for_new_session();
            // Reset TCI control states to defaults - server will push current values
            self.vfo_sync = false;
            self.mon_on = false;
            self.nb_enable = false;
            self.nb_level = 0;
            self.anf_on = false;
            self.rx2_nb_level = 0;
            self.rx2_anf_on = false;
            self.ddc_sample_rate_rx1 = 0;
            self.ddc_sample_rate_rx2 = 0;
            self.ddc_centre_rx1_hz = 0;
            self.ddc_centre_rx2_hz = 0;
            // TL2-1 ctun-auto-recenter: push allow_zoom_below_2x on every
            // (re)connect so the server-strictest-checkbox policy can be
            // computed correctly WITHOUT waiting for a manual toggle.
            let _ = self.cmd_tx.send(Command::SetControl(
                sdr_remote_core::protocol::ControlId::AllowZoomBelow2x,
                if self.allow_zoom_below_2x { 1 } else { 0 },
            ));
            // Also push S-meter source choice on (re)connect - engine state
            // and UI state must agree so the right subscription mask is sent.
            let _ = self.cmd_tx.send(Command::SetSmeterSource(self.smeter_source));
        }
        self.power_on = state.power_on;
        self.tx_profile = state.tx_profile;
        // The radio software's TX profiles in this connection (TCI mode); the
        // engine forgets them with the session, so a list of another server
        // is never used here. Without one there is nothing to choose: a place
        // in a hand-written list means another profile in the radio software.
        if state.tx_profile_names != self.server_tx_profile_names {
            self.server_tx_profile_names = state.tx_profile_names.clone();
            self.tx_profiles = self.server_tx_profile_names.iter().enumerate().map(|(i, n)| (i as u8, n.clone())).collect();
        }
        self.anf_on = state.anf_on;
        // Once the server has said it, 0 % included: a 0 is a volume.
        if state.rx_volume_synced {
            self.rx_volume = state.rx_af_gain as f32 / 100.0;
        }
        self.audio_error = state.audio_error;
        self.mic_missing = state.mic_missing.clone();
        self.server_tx = state.server_tx;
        self.radio_transmits = state.radio_transmits();
        self.tune_watts = state.tune_meter.watts();
        self.smeter_after_tx = state.tune_meter.after_watts();
        self.tx_window_open = state.tx_window_open;
        self.auto_ref_paused = state.auto_ref_paused;
        self.sync_recording_and_playing(state.recording, state.playing);
        if !state.last_recorded.is_empty() && state.last_recorded != self.last_recorded {
            self.last_recorded = state.last_recorded.clone();
            // Everything just recorded starts ticked: it was asked for a
            // moment ago, so wanting to hear it is the safe assumption.
            self.play_ticked = vec![true; self.last_recorded.len()];
        }
        // Only a server that is answering may change these two. Between
        // sessions the shared RadioState still carries its constructor default
        // - both `true` - so copying them while disconnected would overwrite
        // the remembered values on the very first frame, put the optimistic
        // display straight back, and then persist the lie. Only the heartbeat
        // ack sets them for real (engine.rs), and that cannot arrive before
        // `connected`.
        if self.connected {
            let was_thetis_configured = self.thetis_configured;
            self.thetis_configured = state.thetis_configured;
            // Single-receiver radio (server set to 1): show RX2 + VRX2 nowhere. On the
            // true->false transition disable the subscriptions once so the server
            // sends nothing more and the server-tab rows drain. VRX1 stays (on RX1).
            let was_rx2_present = self.rx2_present;
            self.rx2_present = state.rx2_present;
            self.dx_cluster_available = state.dx_cluster_available;
            if was_rx2_present && !self.rx2_present {
                if self.rx2_enabled {
                    self.rx2_enabled = false;
                    // Client-initiated off (RX2 receiver gone): mark pending so the reconcile
                    // below confirms it and does not hold a stale optimistic "on".
                    self.rx2_enabled_pending = Some((Instant::now(), false));
                    let _ = self.cmd_tx.send(Command::SetRx2Enabled(false));
                }
                self.rx2_spectrum_enabled = false;
                self.rx2_popout = false;
                if self.vrx2_enabled { self.toggle_vrx_audio(VrxChannel::Vrx2); }
                if self.vrx2_high_res_spectrum { self.toggle_vrx_spectrum(VrxChannel::Vrx2); }
                self.save_full_config();
            }
            // Both of these seed the next start's pre-connect display, so they are
            // written the moment the server changes our mind about them. Hanging it
            // on the change and not on some later unrelated save is the difference
            // between "usually remembered" and remembered: connect, close the
            // window, and nothing else would have triggered a write.
            if was_thetis_configured != self.thetis_configured || was_rx2_present != self.rx2_present {
                self.save_full_config();
            }
        }
        // A local filter change outranks the server only until it has had time to
        // reach Thetis and come back (`filter_width::accept_server_filter`). Until
        // build 47 it held until the next mode change: the desktop stopped
        // following Thetis after one press and wrote its stale edges back with the
        // next. A mode change still clears it at once (above).
        if sdr_remote_logic::filter_width::accept_server_filter(self.filter_changed_at, std::time::Instant::now()) {
            self.filter_changed_at = None;
            self.filter_low_hz = state.filter_low_hz;
            self.filter_high_hz = state.filter_high_hz;
        }
        self.thetis_starting = state.thetis_starting;
        self.radio_name_is_hpsdr_rs = state.radio_name_is_hpsdr_rs;
        self.server_signed_agc_gain = state.server_signed_agc_gain;
        self.live_buffers.feed(&state, Instant::now());
        // The TUNE button follows the server: `tick_thetis_tune`, from `frame_ptt_with`.
        // TCI controls: the server's values are not taken within
        // `TCI_ACCEPT_AFTER` of a change made here. The fields and the rule are the app's too
        // (`tci_window`); the stamp is shared with the mode's shorter hold above, so only this
        // block clears it.
        let tci_accept = sdr_remote_logic::tci_window::accepts(self.tci_control_changed_at, Instant::now());
        if tci_accept {
            self.tci_control_changed_at = None;
            sdr_remote_logic::tci_window_take!(self, state);
            self.ddc_sample_rate_rx1 = state.ddc_sample_rate_rx1;
            // Match the zoom to the receiver, the moment its width is known.
            //
            // This used to wait for the first full-band spectrum row, so with
            // the full-band option off it never happened at all: the client
            // opened at a fixed 32x whatever the receiver was, and the picture
            // was wrong until the option was switched on once - which set it,
            // and left it right afterwards. That is why turning full-band on
            // and off again "cured" it, and why fixing the zoom handshake in
            // build 68 did not: this is the value, that was the agreement.
            //
            // The width is in the state already; VRX has derived its own zoom
            // from it since it was written.
            // Once per session, and only against a live link. The flag used to
            // be cleared on disconnect, which made this run off the previous
            // session's rate the moment the link dropped: the slider went to
            // the opening zoom while the picture stayed frozen where the
            // operator had left it. The flag survives a disconnect now, so this
            // fires on the first connection and not again - the guard is what
            // states that deriving a width belongs to a live session, and it is
            // what keeps a stale rate from doing it (2026-08-15).
            if Self::should_derive_opening_zoom(
                state.connected,
                self.rx_zoom_initialized,
                self.ddc_sample_rate_rx1,
            ) {
                self.adopt_opening_zoom_rx1(self.ddc_sample_rate_rx1 as u32 * 1000);
            }
            self.ddc_sample_rate_rx2 = state.ddc_sample_rate_rx2;
            // RX2 gets its width the same way, and for the same reason: its
            // rate is in the state already, so waiting for a full-band row it
            // may never receive left it on the opening 32x whatever receiver
            // it was looking at. The one difference is that RX2 was never the
            // receiver anyone watched while the picture was wrong, so it kept
            // the fault RX1 was cured of in build 79.
            if Self::should_derive_opening_zoom(
                state.connected,
                self.rx2_zoom_initialized,
                self.ddc_sample_rate_rx2,
            ) {
                self.adopt_opening_zoom_rx2(self.ddc_sample_rate_rx2 as u32 * 1000);
            }
        }
        // Spectrum. The first of a session is taken whatever its sequence: the server of a new
        // session may count from where the last one's stood.
        if (state.spectrum_sequence != self.last_spectrum_seq || self.spectrum_bins_at.is_none()) && !state.spectrum_bins.is_empty() {
            self.spectrum_bins = state.spectrum_bins;
            self.spectrum_bins_at = Some(Instant::now());
            self.spectrum_center_hz = state.spectrum_center_hz;
            self.spectrum_span_hz = state.spectrum_span_hz;
            self.spectrum_ref_level = state.spectrum_ref_level;
            self.spectrum_db_per_unit = state.spectrum_db_per_unit;
            self.last_spectrum_seq = state.spectrum_sequence;
            // Same bins into the channel type, so RX1 carries its identity the
            // way VRX already does. Rendering still reads the fields above;
            // what moves here is the derivation (auto-ref) below.
            // Does the view the server sends match the one this client asked
            // for? It should: the server cuts `DDC / zoom`. When it does not,
            // the two are working from different numbers and every frequency,
            // marker and band edge on screen is drawn against the wrong scale.
            //
            // This is checked rather than assumed because the setting is sent
            // once, on connect, and `set_spectrum_zoom` on the server drops it
            // without a word if the session is not in its map yet. Whether it
            // lands is a matter of timing - which is why the same build was
            // sometimes right and sometimes wrong, and why anything that forced
            // a resend appeared to cure it (2026-08-14).
            //
            // Detecting it needs nothing that is not already here, and unlike a
            // better-timed send it cannot lose a race.
            //
            // When to speak lives in `view_mismatch_worth_reporting`, where it
            // can be tested one condition at a time - the two mistakes this
            // check made in the field were both a missing condition, and both
            // would have been caught by a test that could not be written while
            // it sat here (2026-08-15).
            let ddc_span_hz = self.ddc_sample_rate_rx1 as f64 * 1000.0;
            if ddc_span_hz > 0.0 && self.spectrum_span_hz > 0 && self.spectrum_zoom >= 1.0 {
                let expected = ddc_span_hz / self.spectrum_zoom as f64;
                let got = self.spectrum_span_hz as f64;
                let since_report = self
                    .view_mismatch_at
                    .map_or(u128::MAX, |t| t.elapsed().as_millis());
                let since_send = self
                    .view_sent_at
                    .map_or(u128::MAX, |t| t.elapsed().as_millis());
                if Self::view_mismatch_worth_reporting(
                    expected,
                    got,
                    since_report,
                    since_send,
                    self.zoom_pan_changed_at.is_some(),
                ) {
                    self.view_mismatch_at = Some(Instant::now());
                    log::warn!(
                        "RX1 view disagrees: asked for {:.0} Hz at {:.1}x, receiving {} Hz; sending zoom and pan again",
                        expected, self.spectrum_zoom, self.spectrum_span_hz
                    );
                    let _ = self.cmd_tx.send(Command::SetSpectrumZoom(self.spectrum_zoom));
                    let _ = self.cmd_tx.send(Command::SetSpectrumPan(self.spectrum_pan));
                    self.last_sent_zoom = self.spectrum_zoom;
                    self.last_sent_pan = self.spectrum_pan;
                    self.view_sent_at = Some(Instant::now());
                }
            }
            self.rx1_spectrum.ingest(SpectrumSnapshot {
                channel: ChannelId::Rx1,
                bins: self.spectrum_bins.clone(),
                center_hz: self.spectrum_center_hz,
                span_hz: self.spectrum_span_hz,
                sequence: state.spectrum_sequence,
            });
        }
        if self.rx2_spectrum.takes(state.rx2_spectrum_sequence)
            && !state.rx2_spectrum_bins.is_empty()
        {
            self.rx2_spectrum.ingest(SpectrumSnapshot {
                channel: ChannelId::Rx2,
                bins: state.rx2_spectrum_bins.clone(),
                center_hz: state.rx2_spectrum_center_hz,
                span_hz: state.rx2_spectrum_span_hz,
                sequence: state.rx2_spectrum_sequence,
            });
        }
        // Full-band backdrop for the VRX waterfalls. VRX1 lives in the RX1 DDC and
        // VRX2 in the RX2 DDC, and that is exactly the row the RX window already
        // receives - the same bytes, routed to a second window instead of asked
        // for twice. Set before ingest, so the row that arrives in this frame is
        // the one laid under this frame's view.
        //
        // Only a row of now, per receiver (`RowLive`, build 235): the
        // engine keeps a row that stopped coming (a window closed),
        // and the RX2 row also over a lost session, so on reopening the old
        // band lay under the waterfall.
        if self.full_row_live(self.full_row_at) {
            if !state.full_spectrum_bins.is_empty() {
                self.vrx1_spectrum.set_backdrop(
                    &state.full_spectrum_bins,
                    state.full_spectrum_center_hz,
                    state.full_spectrum_span_hz,
                );
            }
        } else {
            self.vrx1_spectrum.clear_backdrop();
        }
        if self.full_row_live(self.rx2_full_row_at) {
            if !state.rx2_full_spectrum_bins.is_empty() {
                self.vrx2_spectrum.set_backdrop(
                    &state.rx2_full_spectrum_bins,
                    state.rx2_full_spectrum_center_hz,
                    state.rx2_full_spectrum_span_hz,
                );
            }
        } else {
            self.vrx2_spectrum.clear_backdrop();
        }
        // VRX's own extracted spectrum → typed input of the channel type.
        // The ChannelSpectrum pushes into its own waterfall itself.
        if self.vrx1_spectrum.takes(state.vrx1_extracted_sequence)
            && !state.vrx1_extracted_bins.is_empty()
        {
            self.vrx1_spectrum.ingest(SpectrumSnapshot {
                channel: ChannelId::Vrx1,
                bins: state.vrx1_extracted_bins.clone(),
                center_hz: state.vrx1_extracted_center_hz,
                span_hz: state.vrx1_extracted_span_hz,
                sequence: state.vrx1_extracted_sequence,
            });
        }
        if self.vrx2_spectrum.takes(state.vrx2_extracted_sequence)
            && !state.vrx2_extracted_bins.is_empty()
        {
            self.vrx2_spectrum.ingest(SpectrumSnapshot {
                channel: ChannelId::Vrx2,
                bins: state.vrx2_extracted_bins.clone(),
                center_hz: state.vrx2_extracted_center_hz,
                span_hz: state.vrx2_extracted_span_hz,
                sequence: state.vrx2_extracted_sequence,
            });
        }
        // SAM auto-tune: mirror the server-followed carrier freq onto the VRX
        // VFO display (display-only; we do NOT echo it back as a tune command,
        // so there's no feedback loop with the server's AFC).
        if state.vrx1_autotune_freq_hz != 0
            && state.vrx1_autotune_freq_hz != self.last_vrx1_autotune_hz
        {
            self.last_vrx1_autotune_hz = state.vrx1_autotune_freq_hz;
            self.vrx1_freq_hz = state.vrx1_autotune_freq_hz;
        }
        if state.vrx2_autotune_freq_hz != 0
            && state.vrx2_autotune_freq_hz != self.last_vrx2_autotune_hz
        {
            self.last_vrx2_autotune_hz = state.vrx2_autotune_freq_hz;
            self.vrx2_freq_hz = state.vrx2_autotune_freq_hz;
        }
        // TX modulation filter: mirror server-reported support + value. The
        // editable fields follow the server's pair whenever it changes (until
        // 2.14.2-dev build 3 only its first push of the process, so a filter
        // changed in the radio software or a second session showed the old
        // one), except within a second of an edit here.
        self.tx_filter_supported = state.tx_filter_supported;
        let seed = TxFilterSeed {
            seeded: self.tx_filter_seeded,
            server: state.tx_filter_supported.then_some((state.tx_filter_low_hz, state.tx_filter_high_hz)),
            editing: self.tx_filter_edited_at.is_some_and(|t| t.elapsed().as_millis() < 1000),
        };
        self.tx_filter_seeded = seed.seeded_after();
        if let Some((low, high)) = seed.take() {
            self.tx_filter_low_hz = low;
            self.tx_filter_high_hz = high;
        }
        // Follow-RX: while enabled, keep TX = RX filter. The TX filter is a
        // POSITIVE audio passband (Thetis applies the sideband per mode);
        // `filter_fit::tx_band_from_edges` converts the RX edges, incl. the straddle-zero case
        // for AM/SAM/FM so a symmetric band doesn't collapse to zero width.
        // Rate-limited to ~7/s so a spectrum drag doesn't spam Thetis with
        // tx_filter_band_ex; the dedupe still guarantees the final value lands.
        // Not from the edges of the last session: the server said both in this one.
        if self.tx_filter_follow_rx && self.tx_filter_supported && state.rx1_filter_heard {
            let cur = (self.filter_low_hz, self.filter_high_hz);
            if self.last_tx_follow_sent != Some(cur) {
                let ready = self.tx_follow_last_send_at
                    .map_or(true, |t| t.elapsed().as_millis() >= 150);
                let (tlo, thi) = sdr_remote_core::filter_fit::tx_band_from_edges(cur.0, cur.1);
                // A filter without width is no filter yet: the server says 0 and 0 until its
                // radio software has said its own, which can come after the TX filter's.
                if ready && thi > tlo {
                    self.last_tx_follow_sent = Some(cur);
                    self.tx_follow_last_send_at = Some(Instant::now());
                    let _ = self.cmd_tx.send(Command::SetTxFilter(tlo, thi));
                }
            }
        }
        // The DDC centres the server says (build 231): not an operator setting,
        // so taken every frame, whatever the TCI echo gate says.
        for (rx, sent_khz, held) in [
            (1, state.ddc_centre_rx1_khz, &mut self.ddc_centre_rx1_hz),
            (2, state.ddc_centre_rx2_khz, &mut self.ddc_centre_rx2_hz),
        ] {
            let hz = sdr_remote_core::protocol::ddc_centre_from_khz(sent_khz);
            if *held == 0 && hz > 0 {
                log::info!("DDC centre from the server: RX{} {} kHz", rx, sent_khz);
            }
            *held = hz;
        }
        if state.full_spectrum_sequence != self.full_spectrum_sequence && !state.full_spectrum_bins.is_empty() {
            // Adjust default zoom when span first becomes known (0 -> real value)
            let old_span = self.full_spectrum_span_hz;
            self.full_spectrum_bins = state.full_spectrum_bins;
            self.full_spectrum_center_hz = state.full_spectrum_center_hz;
            self.full_spectrum_span_hz = state.full_spectrum_span_hz;
            self.full_spectrum_sequence = state.full_spectrum_sequence;
            self.full_row_at = Some(Instant::now());
            if old_span == 0 && self.full_spectrum_span_hz > 0 && !self.rx_zoom_initialized {
                // The fallback for a session that never learns the DDC rate.
                // Same derivation, same method - see `adopt_opening_zoom_rx1`.
                self.adopt_opening_zoom_rx1(self.full_spectrum_span_hz);
            }
        }

        // Per-VRX auto-ref from the channel's OWN bins, not from RX.
        if let Some(ref_db) =
            self.vrx1_spectrum
                .update_auto_ref(self.vrx1_auto_ref && !self.auto_ref_paused, self.vrx1_freq_hz, -3_000, 3_000, self.vrx1_range_db)
        {
            self.vrx1_ref_db = ref_db;
        }
        if let Some(ref_db) =
            self.vrx2_spectrum
                .update_auto_ref(self.vrx2_auto_ref && !self.auto_ref_paused, self.vrx2_freq_hz, -3_000, 3_000, self.vrx2_range_db)
        {
            self.vrx2_ref_db = ref_db;
        }

        // Per-VRX S-meter from the channel's OWN spectrum bins. The s-meter belongs to
        // the SPECTRUM, not to the audio checkbox: it is active as soon as the spectrum is on
        // (bins flowing), even with VRX audio off. Cal-offset VRX1=4 (it was 10;
        // VRX1 measured ~5-6 dB above RX1 with noise and with a sine,
        // build 244 - for now, until the meter is computed on the server), VRX2=5
        // (not measured yet).
        self.vrx1_spectrum.update_smeter(
            self.vrx1_high_res_spectrum,
            self.vrx1_freq_hz,
            self.vrx1_filter_low_hz,
            self.vrx1_filter_high_hz,
            4.0,
        );
        self.vrx2_spectrum.update_smeter(
            self.vrx2_high_res_spectrum,
            self.vrx2_freq_hz,
            self.vrx2_filter_low_hz,
            self.vrx2_filter_high_hz,
            5.0,
        );
        // High-res VRX spectrum: when toggle on AND VRX enabled, re-send
        // the span to the server whenever the visible window changes
        // (driven by zoom). VRX Enable=OFF kills the high-res stream so
        // a disabled VRX channel costs zero bandwidth.
        // Reference width is the RX-independent DDC span: no
        // longer gated on `full_spectrum_span_hz > 0`, so zoom works even with the
        // RX spectrum off. Only send when connected.
        // Spectrum-zoom resend SEPARATE from the VRX audio checkbox (gated on high_res).
        // Compared on the value the server receives, so a zoom step that does
        // not change it sends nothing.
        let fine_view = self.server_fine_spectrum_view;
        let on_the_wire = move |hz| sdr_remote_core::protocol::vrx_span_on_the_wire(hz, fine_view);
        if self.connected && self.vrx1_high_res_spectrum {
            let span_hz = self.vrx_requested_span_hz(VrxChannel::Vrx1);
            if on_the_wire(span_hz) != on_the_wire(self.vrx1_high_res_last_span_hz) {
                self.vrx1_high_res_last_span_hz = span_hz;
                let _ = self.cmd_tx.send(Command::SetVrxHighResSpectrum(0, true, span_hz));
            }
        }
        if self.connected && self.vrx2_high_res_spectrum {
            let span_hz = self.vrx_requested_span_hz(VrxChannel::Vrx2);
            if on_the_wire(span_hz) != on_the_wire(self.vrx2_high_res_last_span_hz) {
                self.vrx2_high_res_last_span_hz = span_hz;
                let _ = self.cmd_tx.send(Command::SetVrxHighResSpectrum(1, true, span_hz));
            }
        }
        // Where each VRX window should sit. Sent whenever it moves by more
        // than a step of the wire unit, so the server cuts its window where the
        // operator is looking - without this the client can only pan inside the
        // one screen it was already sent, and barely moves.
        if self.connected {
            // The value the server receives and the drawing uses (`vrx_pan_hz`):
            // every change of it is sent, so the two never lie apart.
            let want1 = self.vrx_pan_hz(VrxChannel::Vrx1);
            let want2 = self.vrx_pan_hz(VrxChannel::Vrx2);
            let moved = want1 != self.vrx1_last_sent_pan_hz || want2 != self.vrx2_last_sent_pan_hz;
            if moved && self.vrx_pan_changed_at.is_none() {
                self.vrx_pan_changed_at = Some(Instant::now());
            }
            // Wait for the drag to settle, the way the main spectrum's zoom and
            // pan already do. Ten hertz is a fine step and a mouse crosses many
            // of them per second: sending on every one was a packet per frame
            // while dragging, per channel. The end of the gesture is what the
            // server needs, not every position along the way.
            if let Some(at) = self.vrx_pan_changed_at {
                if at.elapsed().as_millis() >= 100 {
                    self.vrx_pan_changed_at = None;
                    if want1 != self.vrx1_last_sent_pan_hz {
                        self.vrx1_last_sent_pan_hz = want1;
                        let _ = self.cmd_tx.send(Command::SetVrxSpectrumPan(0, want1));
                    }
                    if want2 != self.vrx2_last_sent_pan_hz {
                        self.vrx2_last_sent_pan_hz = want2;
                        let _ = self.cmd_tx.send(Command::SetVrxSpectrumPan(1, want2));
                    }
                }
            }
        }

        // (pending_freq already cleared above, before frequency acceptance)

        // Auto ref level from the noise floor, excluding the RX filter passband.
        // Shared with RX2 and both VRX channels via ChannelSpectrum - this used
        // to be four copies of the same loop, one per channel.
        // Paused through a transmission and just after it (build 176): it
        // keeps its last receive value and carries on from there.
        if let Some(v) = self.rx1_spectrum.update_auto_ref(
            self.auto_ref_enabled && !self.auto_ref_paused,
            self.frequency_hz,
            self.filter_low_hz,
            self.filter_high_hz,
            self.spectrum_range_db,
        ) {
            self.spectrum_ref_db = v;
        }

        // Auto ref for RX2 - same derivation, own channel. RX2 falls back to
        // RX1's filter edges when it has none of its own; that choice stays
        // here, at the call site, instead of inside the shared code.
        {
            let (lo, hi) = if self.rx2_filter_low_hz != 0 || self.rx2_filter_high_hz != 0 {
                (self.rx2_filter_low_hz, self.rx2_filter_high_hz)
            } else {
                (self.filter_low_hz, self.filter_high_hz)
            };
            if let Some(v) = self.rx2_spectrum.update_auto_ref(
                self.rx2_auto_ref_enabled && !self.auto_ref_paused,
                self.rx2_frequency_hz,
                lo,
                hi,
                self.rx2_spectrum_range_db,
            ) {
                self.rx2_spectrum_ref_db = v;
            }
        }

        // Per-band WF contrast tracking
        let new_band = freq_to_band(self.frequency_hz);
        if new_band != self.current_band {
            // Save current contrast for old band
            if let Some(ref old) = self.current_band {
                self.wf_contrast_per_band.insert(old.clone(), self.waterfall_contrast);
            }
            // Load contrast for new band (or default 1.2)
            if let Some(ref nb) = new_band {
                self.waterfall_contrast = self.wf_contrast_per_band.get(nb).copied().unwrap_or(1.2);
            }
            // The auto-ref restarts on a band change in `update_auto_ref`, for
            // every channel (build 238).
            self.current_band = new_band;
        }

        // Amplitec state
        let old_a = self.amplitec_switch_a;
        let old_b = self.amplitec_switch_b;
        let was_connected = self.amplitec_connected;
        self.amplitec_available = state.amplitec_available;
        self.amplitec_connected = state.amplitec_connected;
        self.amplitec_switch_a = state.amplitec_switch_a;
        self.amplitec_switch_b = state.amplitec_switch_b;
        self.amplitec_b_on_air = state.amplitec_b_on_air;
        self.tuner_a_none = state.tuner_a_none;
        self.tune_ptt = state.tune_ptt;
        self.tune_at = state.tune_at;
        if !state.amplitec_labels.is_empty() {
            self.amplitec_labels = state.amplitec_labels;
        }
        // Power-cap table: read-only mirror of the server config
        // (editing happens server-side in the Amplitec window).
        self.amplitec_power_max_w = state.amplitec_power_max_w;
        self.amplitec_power_tx_blocked = state.amplitec_power_tx_blocked;
        self.amplitec_power_loaded = state.amplitec_power_loaded;
        // Log changes
        let now = chrono_time();
        if state.amplitec_connected && !was_connected {
            self.amplitec_log_push(&now, "Connected");
        } else if !state.amplitec_connected && was_connected {
            self.amplitec_log_push(&now, "Disconnected");
        }
        // A switch is a move from one real position to another (build 233):
        // after a lost session the positions come back from 0, which is the
        // session and not the Amplitec.
        if (AmplitecMove { was: old_a, now: state.amplitec_switch_a }).switched() {
            let label = self.amplitec_label_a(state.amplitec_switch_a);
            self.amplitec_log_push(&now, &format!("Switch A -> {} ({})", state.amplitec_switch_a, label));
        }
        if (AmplitecMove { was: old_b, now: state.amplitec_switch_b }).switched() {
            let label = self.amplitec_label_b(state.amplitec_switch_b);
            self.amplitec_log_push(&now, &format!("Switch B -> {} ({})", state.amplitec_switch_b, label));
        }

        // Tuner state
        let old_tuner_state = self.tuner_state;
        self.tuner_available = state.tuner_available;
        self.tuner_state = state.tuner_state;
        self.tuners_live = state.tuners_live.clone();
        // No tuners (the link went, another server): a slider that was held
        // when it went does not keep its own value into the next session.
        if self.tuners_live.is_empty() {
            self.tuner_edit = None;
            self.surface_tuner_turned_at = None;
        }
        // Track tune frequency: on real tune (TUNING -> DONE_OK) or first
        // done-state after connect (tune_freq still 0). Ignores the fake
        // IDLE -> done-state transitions from the server's stale override.
        let tuner_done = state.tuner_state == 2;
        if tuner_done && (old_tuner_state == 1 || self.tuner_tune_freq == 0) {
            self.tuner_tune_freq = self.frequency_hz;
        }

        // SPE Expert state
        self.spe_band = state.spe_band;
        self.spe_ptt = state.spe_ptt;
        self.spe_power_w = state.spe_power_w;
        self.spe_held_power_w = state.spe_held_power_w;
        self.spe_swr_x10 = state.spe_swr_x10;
        self.spe_temp = state.spe_temp;
        self.spe_warning = state.spe_warning;
        self.spe_alarm = state.spe_alarm;
        self.spe_power_level = state.spe_power_level;
        self.spe_antenna = state.spe_antenna;
        self.spe_input = state.spe_input;
        self.spe_voltage_x10 = state.spe_voltage_x10;
        self.spe_current_x10 = state.spe_current_x10;
        self.spe_atu_bypassed = state.spe_atu_bypassed;
        self.spe_available = state.spe_available;

        // RF2K-S Amplifier state
        self.rf2k_voltage_x10 = state.rf2k_voltage_x10;
        self.rf2k_reflected_w = state.rf2k_reflected_w;
        self.rf2k_max_forward_w = state.rf2k_max_forward_w;
        self.rf2k_max_reflected_w = state.rf2k_max_reflected_w;
        self.rf2k_max_swr_x100 = state.rf2k_max_swr_x100;
        self.rf2k_error_text = state.rf2k_error_text.clone();
        self.rf2k_tuner_setup = state.rf2k_tuner_setup.clone();
        self.rf2k_tuner_l_nh = state.rf2k_tuner_l_nh;
        self.rf2k_tuner_c_pf = state.rf2k_tuner_c_pf;
        self.rf2k_drive_w = state.rf2k_drive_w;
        self.rf2k_modulation = state.rf2k_modulation.clone();
        self.rf2k_max_power_w = state.rf2k_max_power_w;
        self.rf2k_device_name = state.rf2k_device_name.clone();
        self.rf2k_available = state.rf2k_available;
        // Debug
        self.rf2k_debug_available = state.rf2k_debug_available;
        self.rf2k_bias_pct_x10 = state.rf2k_bias_pct_x10;
        self.rf2k_psu_source = state.rf2k_psu_source;
        self.rf2k_uptime_s = state.rf2k_uptime_s;
        self.rf2k_tx_time_s = state.rf2k_tx_time_s;
        self.rf2k_error_count = state.rf2k_error_count;
        self.rf2k_error_history = state.rf2k_error_history.clone();
        self.rf2k_storage_bank = state.rf2k_storage_bank;
        self.rf2k_hw_revision = state.rf2k_hw_revision.clone();
        self.rf2k_frq_delay = state.rf2k_frq_delay;
        self.rf2k_autotune_threshold_x10 = state.rf2k_autotune_threshold_x10;
        self.rf2k_dac_alc = state.rf2k_dac_alc;
        self.rf2k_high_power = state.rf2k_high_power;
        self.rf2k_tuner_6m = state.rf2k_tuner_6m;
        self.rf2k_band_gap_allowed = state.rf2k_band_gap_allowed;
        self.rf2k_controller_version = state.rf2k_controller_version;
        self.rf2k_drive_config = state.rf2k_drive_config;

        // UltraBeam
        self.ub_connected = state.ub_connected;
        self.ub_band = state.ub_band;
        self.ub_direction = state.ub_direction;
        self.ub_off_state = state.ub_off_state;
        self.ub_motors_moving = state.ub_motors_moving;
        self.ub_motor_completion = state.ub_motor_completion;
        self.ub_fw_major = state.ub_fw_major;
        self.ub_fw_minor = state.ub_fw_minor;
        self.ub_available = state.ub_available;
        self.ub_operation = state.ub_operation;
        self.ub_freq_min_mhz = state.ub_freq_min_mhz;
        self.ub_freq_max_mhz = state.ub_freq_max_mhz;

        // Rotor
        self.rotor_target_x10 = state.rotor_target_x10;
        self.rotor_available = state.rotor_available;
        // Yaesu
        self.yaesu_connected = state.yaesu_connected;
        self.yaesu_port_trouble = state.yaesu_port_trouble;
        self.yaesu2_port_trouble = state.yaesu2_port_trouble;
        // Optimistic display presence: while actually connected the server is the
        // authority (prunes a radio that is gone); when NOT connected we hold the
        // last-known value so it seeds the pre-connect display next session (see the
        // yaesu_present_last field + config). Persisted via save_full_config.
        if state.connected {
            self.yaesu_present_last = state.yaesu_connected;
            self.yaesu2_present_last = state.yaesu2_connected;
        }
        Self::accept_yaesu_freq(
            &mut self.yaesu_freq_a,
            &mut self.yaesu_pending_freq,
            &mut self.yaesu_pending_freq_at,
            state.yaesu_freq_a,
        );
        self.yaesu_freq_b = state.yaesu_freq_b;
        if yaesu_accepts(self.yaesu_control_changed_at, Instant::now()) {
            if state.yaesu_connected {
                log_hold_over("radio 1 mode", self.yaesu_mode, state.yaesu_mode, self.yaesu_control_changed_at);
            }
            self.yaesu_mode = state.yaesu_mode;
        }
        yaesu_peak_step(&mut self.yaesu_smeter_peak, &mut self.yaesu_smeter_peak_time, state.yaesu_smeter);
        {
            // The radio's own TX flag is read for display only.
            //
            // It used to drive the release as well, through a falling edge and
            // then a two-second filter on top of it. Both were the wrong layer:
            // `yaesu/poll.rs` says in as many words that this field is a mixture
            // of what the server optimistically set and what the radio answered,
            // and that the FT-991A's answer is unreliable. The server decides now
            // - it knows the time-out from the EX menu - and says so with
            // `Flags::SERVER_RELEASED`. A decision instead of a dirty signal, so
            // there is nothing left to filter.
            self.yaesu_tx_active = state.yaesu_tx_active;
            self.yaesu_held_by_other = state.yaesu_held_by_other;
        }
        self.yaesu_power_on = state.yaesu_power_on;
        // Dual-radio slot 1
        self.yaesu_model = state.yaesu_model;
        self.yaesu2_model = state.yaesu2_model;
        self.yaesu_configured = state.yaesu_configured;
        self.radios_known = state.radios_known;
        self.yaesu2_configured = state.yaesu2_configured;
        self.yaesu2_connected = state.yaesu2_connected;
        Self::accept_yaesu_freq(
            &mut self.yaesu2_freq_a,
            &mut self.yaesu2_pending_freq,
            &mut self.yaesu2_pending_freq_at,
            state.yaesu2_freq_a,
        );
        self.yaesu2_freq_b = state.yaesu2_freq_b;
        if yaesu_accepts(self.yaesu2_control_changed_at, Instant::now()) {
            if state.yaesu2_connected {
                log_hold_over("radio 2 mode", self.yaesu2_mode, state.yaesu2_mode, self.yaesu2_control_changed_at);
            }
            self.yaesu2_mode = state.yaesu2_mode;
        }
        yaesu_peak_step(&mut self.yaesu2_smeter_peak, &mut self.yaesu2_smeter_peak_time, state.yaesu2_smeter);
        {
            // The radio's own TX flag is read for display only.
            //
            // It used to drive the release as well, through a falling edge and
            // then a two-second filter on top of it. Both were the wrong layer:
            // `yaesu/poll.rs` says in as many words that this field is a mixture
            // of what the server optimistically set and what the radio answered,
            // and that the FT-991A's answer is unreliable. The server decides now
            // - it knows the time-out from the EX menu - and says so with
            // `Flags::SERVER_RELEASED`. A decision instead of a dirty signal, so
            // there is nothing left to filter.
            self.yaesu2_tx_active = state.yaesu2_tx_active;
            self.yaesu2_held_by_other = state.yaesu2_held_by_other;
        }
        self.yaesu2_power_on = state.yaesu2_power_on;
        self.yaesu2_hi_swr = state.yaesu2_hi_swr;
        if yaesu_accepts(self.yaesu2_control_changed_at, Instant::now()) {
            if state.yaesu2_connected {
                for (i, what) in [(6, "radio 2 AGC"), (7, "radio 2 pre-amp")] {
                    log_hold_over(what, self.yaesu2_feature_levels[i], state.yaesu2_feature_levels[i], self.yaesu2_control_changed_at);
                }
            }
            self.yaesu2_feature_levels = state.yaesu2_feature_levels;
        }
        self.yaesu2_clar_offset = state.yaesu2_feature_freqs[3] as i16; // clarifier-offset
        // yaesu2_feature_toggles is synced behind the debounce (optimistic toggles).
        self.yaesu2_memory_channel = state.yaesu2_memory_channel;
        // Slider-sync with debounce (1s after local change), like slot 0.
        let yaesu2_accept = yaesu_accepts(self.yaesu2_control_changed_at, Instant::now());
        if state.yaesu2_connected && yaesu2_accept {
            self.yaesu2_control_changed_at = None;
            self.yaesu2_squelch = state.yaesu2_squelch as u16;
            self.yaesu2_rf_gain = state.yaesu2_rf_gain as u16;
            let radio = state.yaesu2_tx_power as u16;
            if self.yaesu2_power_pending.is_some_and(|sent| yaesu_power_pending_ends(sent, self.yaesu2_power_pending_at, radio, Instant::now())) {
                self.yaesu2_power_pending = None;
            }
            if self.yaesu2_power_pending.is_none() {
                self.yaesu2_rf_power = radio;
            }
            for j in 0..4 { self.yaesu_level_sliders[1][j] = state.yaesu2_feature_levels[8 + j] as i32; }
            for j in 0..3 { self.yaesu_freq_sliders[1][j] = state.yaesu2_feature_freqs[j] as i32; }
            self.yaesu2_feature_toggles = state.yaesu2_feature_toggles;
        }
        // The block below clears the stamp; the levels further down log against it.
        let yaesu_held_since = self.yaesu_control_changed_at;
        // Sync slider values from radio - debounce 1s after local change
        let yaesu_accept = yaesu_accepts(self.yaesu_control_changed_at, Instant::now());
        if state.yaesu_connected && yaesu_accept {
            self.yaesu_control_changed_at = None;
            self.yaesu_squelch = state.yaesu_squelch as u16;
            self.yaesu_rf_gain = state.yaesu_rf_gain as u16;
            // Power: only accept the readback once the radio confirms OUR last-sent
            // value (or after a timeout, `yaesu_power_pending_ends`) - otherwise the slow
            // 991A-PC readback bounces the slider back and forth.
            let radio = state.yaesu_tx_power as u16;
            if self.yaesu_power_pending.is_some_and(|sent| yaesu_power_pending_ends(sent, self.yaesu_power_pending_at, radio, Instant::now())) {
                self.yaesu_power_pending = None;
            }
            if self.yaesu_power_pending.is_none() {
                self.yaesu_rf_power = radio;
            }
            for j in 0..4 { self.yaesu_level_sliders[0][j] = state.yaesu_feature_levels[8 + j] as i32; }
            for j in 0..3 { self.yaesu_freq_sliders[0][j] = state.yaesu_feature_freqs[j] as i32; }
            self.yaesu_feature_toggles = state.yaesu_feature_toggles;
        }
        // Max-power follows the band directly (not debounced; is not a slider value).
        self.yaesu_tx_power_max = state.yaesu_tx_power_max as u16;
        self.yaesu2_tx_power_max = state.yaesu2_tx_power_max as u16;
        self.yaesu_loading = [state.yaesu_loading, state.yaesu2_loading];
        self.yaesu_split_active = state.yaesu_split;
        self.yaesu_scan_active = state.yaesu_scan;
        self.yaesu_hi_swr = state.yaesu_hi_swr;
        self.pa_drive_warning = state.pa_drive_warning;
        if yaesu_accepts(self.yaesu_control_changed_at, Instant::now()) {
            if state.yaesu_connected {
                for (i, what) in [(6, "radio 1 AGC"), (7, "radio 1 pre-amp")] {
                    log_hold_over(what, self.yaesu_feature_levels[i], state.yaesu_feature_levels[i], yaesu_held_since);
                }
            }
            self.yaesu_feature_levels = state.yaesu_feature_levels;
        }
        self.yaesu_clar_offset = state.yaesu_feature_freqs[3] as i16; // clarifier-offset
        // yaesu_feature_toggles is synced behind the debounce (optimistic toggles).
        self.yaesu_in_memory_mode = state.yaesu_vfo_select == 1 || state.yaesu_vfo_select == 2; // 1=Memory, 2=MemTune (not 3=VFO B)
        // Find the current memory channel in our loaded list
        if self.yaesu_in_memory_mode && state.yaesu_memory_channel > 0 {
            self.yaesu_current_mem_ch = self.yaesu_mem_channels.iter()
                .position(|ch| ch.channel_number == state.yaesu_memory_channel);
        }
        // The table's own marker, per radio. Kept as a channel number: the two lists
        // are different lengths, so one shared row index marked a different channel in
        // each table and moved one radio's marker when the other was tuned.
        self.yaesu_mem_active_live = self.yaesu_in_memory_mode;
        if self.yaesu_in_memory_mode && state.yaesu_memory_channel > 0 {
            self.yaesu_mem_active_ch = Some(state.yaesu_memory_channel);
        }
        let slot1_in_memory = state.yaesu2_vfo_select == 1 || state.yaesu2_vfo_select == 2;
        self.yaesu2_mem_active_live = slot1_in_memory;
        if slot1_in_memory && state.yaesu2_memory_channel > 0 {
            self.yaesu2_mem_active_ch = Some(state.yaesu2_memory_channel);
        }
        // Incoming EX settings, both slots. Which parser runs follows the MODEL
        // in that slot and not the slot number - see the `menu_*` fields.
        let blob0 = state.yaesu_menu_data.clone();
        self.absorb_menu_blob(0, blob0.as_deref());

        // Incoming Yaesu memory list.
        //
        // An open edit wins. The list is pushed now - on connect, on change, and
        // through the slow safety net - so it arrives while the operator is typing a
        // tone into the table. Applying it then throws that away, and the value that
        // gets written to the radio a moment later is the old one. The hash is
        // deliberately NOT updated, so the next push after the edit is saved or
        // written does land. A push must not overwrite unsaved work in the
        // client.
        if let Some(ref text) = state.yaesu_memory_data {
            // Held back while there are UNSAVED EDITS, and only then.
            //
            // It used to be held back while the table was merely open as well,
            // on the reasoning that a list reordering itself under your hands is
            // unwelcome. The cost of that turned out to be worse: somebody
            // watching the table is usually watching it because they want to see
            // what the server now holds, and the update never arrived at all
            // while they looked. An FTX-1 tone restored on the server sat there
            // for minutes while the client showed the old list, with the log
            // saying "held back: the table is open" over and over (2026-08-12).
            // Unsaved work is worth protecting; a view of reality is not worth
            // withholding. Never held back when there is nothing to show yet -
            // the first list must always arrive - and never for an answer the
            // operator asked for, which IS the action they just took.
            let busy = !self.yaesu_mem_expect_push
                && !self.yaesu_mem_channels.is_empty()
                && self.yaesu_mem_dirty;
            if busy && self.yaesu_mem_blob_hash != Some(blob_hash(text)) {
                if !self.yaesu_mem_push_deferred {
                    self.yaesu_mem_push_deferred = true;
                    log::info!(
                        "Yaesu memory list from the server held back: the table has unsaved edits"
                    );
                }
            } else if self.yaesu_mem_blob_hash != Some(blob_hash(text)) {
                self.yaesu_mem_push_deferred = false;
                self.yaesu_mem_expect_push = false;
                // Memory channel data. Compared on CONTENT, not on a one-shot latch:
                // the server pushes this list (once per subscriber, then whenever it
                // changes), so a second push has to be accepted while an unchanged
                // repeat must not re-parse over local edits every frame.
                self.yaesu_mem_blob_hash = Some(blob_hash(text));
                self.yaesu_mem_radio_received = true;
                match crate::ui::yaesu_memory::parse_tab_string(text) {
                    Ok(mut radio_channels) => {
                        let existing = std::mem::take(&mut self.yaesu_mem_channels);
                        for rch in &mut radio_channels {
                            if rch.name.is_empty() || rch.name.starts_with("CH ") {
                                if let Some(match_ch) = existing.iter().find(|e| e.rx_freq_hz == rch.rx_freq_hz) {
                                    rch.name = match_ch.name.clone();
                                }
                            }
                        }
                        log::info!("Received {} memory channels from radio", radio_channels.len());
                        self.yaesu_mem_channels = radio_channels;
                        // NOT dirty: this list came from the radio, there is nothing
                        // unsaved about it. Marking it dirty lit the Save button
                        // unprompted and, worse, made "are there open edits?"
                        // permanently true - which is what this flag now guards.
                        self.yaesu_mem_dirty = false;
                    }
                    Err(e) => log::warn!("Parse memory data from radio: {}", e),
                }
            }
        } else {
            self.yaesu_mem_radio_received = false;
            // The hash deliberately stays. The engine holds a blob for half a
            // second and then drops it, so this branch runs between every push -
            // and clearing the hash here made the NEXT identical push look new.
            // The result was the same list parsed again every twenty seconds and
            // eight identical lines in the log each time, which is three quarters
            // of a quiet session and three quarters of what a problem report
            // carries. A changed blob still differs from this hash and is still
            // accepted; nothing is lost by remembering (2026-08-16).
        }
        let blob1 = state.yaesu2_menu_data.clone();
        self.absorb_menu_blob(1, blob1.as_deref());

        // Slot-1 (FTX-1) memory dump -> yaesu2_mem_channels. Same rule as
        // slot 0: unsaved edits win over an incoming push, and nothing else does.
        // This is the radio the rule mattered most for: its tones live in the
        // server's list, so a client that refuses updates while the table is
        // open is a client that cannot show what it just asked to be stored.
        if let Some(ref text) = state.yaesu2_memory_data {
            let busy2 = !self.yaesu2_mem_expect_push
                && !self.yaesu2_mem_channels.is_empty()
                && self.yaesu2_mem_dirty;
            if busy2 && self.yaesu2_mem_blob_hash != Some(blob_hash(text)) {
                if !self.yaesu2_mem_push_deferred {
                    self.yaesu2_mem_push_deferred = true;
                    log::info!(
                        "[radio1] memory list from the server held back: the table has unsaved edits"
                    );
                }
            } else if self.yaesu2_mem_blob_hash != Some(blob_hash(text)) {
                self.yaesu2_mem_push_deferred = false;
                self.yaesu2_mem_expect_push = false;
                // Content-compared, exactly like slot 0.
                self.yaesu2_mem_blob_hash = Some(blob_hash(text));
                self.yaesu2_mem_radio_received = true;
                match crate::ui::yaesu_memory::parse_tab_string(text) {
                    Ok(mut radio_channels) => {
                        let existing = std::mem::take(&mut self.yaesu2_mem_channels);
                        if radio_channels.is_empty() {
                            // A failed / empty radio read must NEVER wipe a good list
                            // (the FTX-1 sometimes answers nothing on the first read,
                            // then the full list on a retry). Keep what we had.
                            log::info!("[radio1] memory read returned 0 channels: keeping existing {}", existing.len());
                            self.yaesu2_mem_channels = existing;
                        } else {
                            for rch in &mut radio_channels {
                                if rch.name.is_empty() || rch.name.starts_with("CH ") {
                                    if let Some(match_ch) = existing.iter().find(|e| e.rx_freq_hz == rch.rx_freq_hz) {
                                        rch.name = match_ch.name.clone();
                                    }
                                }
                            }
                            log::info!("[radio1] received {} memory channels", radio_channels.len());
                            self.yaesu2_mem_channels = radio_channels;
                            self.yaesu2_mem_dirty = false;
                        }
                    }
                    Err(e) => log::warn!("[radio1] parse memory data: {}", e),
                }
            }
        } else {
            self.yaesu2_mem_radio_received = false;
            // The hash deliberately stays. The engine holds a blob for half a
            // second and then drops it, so this branch runs between every push -
            // and clearing the hash here made the NEXT identical push look new.
            // The result was the same list parsed again every twenty seconds and
            // eight identical lines in the log each time, which is three quarters
            // of a quiet session and three quarters of what a problem report
            // carries. A changed blob still differs from this hash and is still
            // accepted; nothing is lost by remembering (2026-08-16).
        }
        self.dx_spots = state.dx_spots.clone();

        // RX2 / VFO-B
        // Against a server with no cluster this already arrives as false: the
        // engine takes the subscription off the moment the ack says so, and the
        // just-connected re-send carries that value to the server. This used to be
        // a rule of its own here, which meant the phone - which does not run this
        // file - never got it.
        self.dx_spots_enabled = state.dx_spots_enabled;
        // RX1/RX2 audio enable: optimistic client value, server-authoritative with a
        // grace window (see reconcile_audio_enable). Same path for both so they behave
        // identically - RX1 was client-only, RX2 was server-clobbered (the ~1 s lag).
        Self::reconcile_audio_enable(&mut self.rx1_enabled, &mut self.rx1_enabled_pending, state.rx1_enabled);
        Self::reconcile_audio_enable(&mut self.rx2_enabled, &mut self.rx2_enabled_pending, state.rx2_enabled);
        self.vfo_sync = state.vfo_sync;
        self.diversity_enabled = state.diversity_enabled;
        if state.diversity_phase != 0 {
            let decoded = (state.diversity_phase as i32 - 18000) as f32 / 100.0;
            self.diversity_phase = decoded;
        }
        if state.diversity_gain_rx1 != 0 {
            self.diversity_gain_rx1 = state.diversity_gain_rx1 as f32 / 1000.0;
        }
        if state.diversity_gain_rx2 != 0 {
            self.diversity_gain_rx2 = state.diversity_gain_rx2 as f32 / 1000.0;
        }
        if state.diversity_gain_multi != 0 {
            self.diversity_gain_multi = state.diversity_gain_multi as f32 / 100.0;
        }
        self.mon_on = state.mon_on;
        // New TCI controls: client-authoritative (no server broadcast).
        // State is only updated when Thetis pushes TCI notifications via
        // ControlPacket from server, which the engine writes into RadioState.
        // Until then, keep client-local values.
        // Clear RX2 pending freq by RX1's rule (`pending_freq_ends`).
        if let Some(pf) = self.rx2_pending_freq {
            if pending_freq_ends(pf, self.rx2_pending_freq_at, state.frequency_rx2_hz, Instant::now()) {
                self.rx2_pending_freq = None;
                self.rx2_pending_freq_at = None;
                self.rx2_force_full_tuning = false;
            }
        }
        // Accept server frequency only when no pending change
        if self.rx2_pending_freq.is_none() {
            self.rx2_frequency_hz = state.frequency_rx2_hz;
        }
        // RX2's mode on the window RX1's took above (the controls block may have cleared the stamp since).
        if mode_accept {
            log_hold_over("RX2 mode", self.rx2_mode, state.mode_rx2, mode_held_since);
        }
        if mode_accept && state.mode_rx2 != self.rx2_mode {
            self.rx2_filter_changed_at = None; // accept new filter values on mode change
            self.rx2_mode = state.mode_rx2;
        }
        self.rx2_smeter = state.smeter_rx2;
        // Cleared while the SDR transmits, as RX1's and as the panels clear RX2's.
        sdr_remote_logic::state::smeter_peak_hold(&mut self.rx2_smeter_peak, &mut self.rx2_smeter_peak_time, state.smeter_rx2, state.smeter_tx || state.other_tx);
        // Sync RX2 Vol from Thetis ZZLB (same as RX1 Vol syncs from ZZLA)
        if state.rx2_af_gain != self.rx2_af_gain_display {
            log::info!("UI: RX2 AF gain {} -> {}, slider {:.0}% -> {:.0}%",
                self.rx2_af_gain_display, state.rx2_af_gain,
                self.rx2_volume * 100.0, state.rx2_af_gain as f32);
            self.rx2_volume = state.rx2_af_gain as f32 / 100.0;
        }
        self.rx2_af_gain_display = state.rx2_af_gain;
        // Same hold as RX1 above.
        if (state.filter_rx2_low_hz != 0 || state.filter_rx2_high_hz != 0)
            && sdr_remote_logic::filter_width::accept_server_filter(self.rx2_filter_changed_at, std::time::Instant::now())
        {
            self.rx2_filter_changed_at = None;
            self.rx2_filter_low_hz = state.filter_rx2_low_hz;
            self.rx2_filter_high_hz = state.filter_rx2_high_hz;
        }
        self.rx2_anf_on = state.rx2_anf_on;
        // RX2 spectrum (view)
        if state.rx2_spectrum_sequence != self.rx2_last_spectrum_seq && !state.rx2_spectrum_bins.is_empty() {
            self.rx2_spectrum_bins = state.rx2_spectrum_bins;
            self.rx2_spectrum_center_hz = state.rx2_spectrum_center_hz;
            self.rx2_spectrum_span_hz = state.rx2_spectrum_span_hz;
            self.rx2_last_spectrum_seq = state.rx2_spectrum_sequence;
        }
        // RX2 full DDC spectrum (for waterfall)
        if state.rx2_full_spectrum_sequence != self.rx2_full_spectrum_sequence && !state.rx2_full_spectrum_bins.is_empty() {
            let old_span = self.rx2_full_spectrum_span_hz;
            self.rx2_full_spectrum_bins = state.rx2_full_spectrum_bins;
            self.rx2_full_spectrum_center_hz = state.rx2_full_spectrum_center_hz;
            self.rx2_full_spectrum_span_hz = state.rx2_full_spectrum_span_hz;
            self.rx2_full_spectrum_sequence = state.rx2_full_spectrum_sequence;
            self.rx2_full_row_at = Some(Instant::now());
            if old_span == 0 && self.rx2_full_spectrum_span_hz > 0 && !self.rx2_zoom_initialized {
                self.adopt_opening_zoom_rx2(self.rx2_full_spectrum_span_hz);
            }
        }
        // (rx2_pending_freq already cleared above, before frequency acceptance)
    }
}

impl SdrRemoteApp {
    /// Take in one slot's EX blob, parsed in the shape its radio speaks.
    ///
    /// Two shapes: the FT-991A numbers its menu (`012:value`), the FTX-1
    /// addresses it (`010316:value`). The parser follows the MODEL in the slot,
    /// which is what the server has always done when reading the radio
    /// (`poll.rs` dispatches on `RadioModel`) and what this side did not: slot 0
    /// always used the numbered parser and slot 1 always the addressed one.
    ///
    /// What that cost, measured: an FTX-1 in slot 1 had its six-digit addresses
    /// pushed through `parse::<u16>()`, where 298 of its 440 settings happen to
    /// fit and **142 silently vanish** - and the survivors were then drawn in the
    /// 991A's numbered grid, matching no definition, so every name read "?". A
    /// 991A in slot 2 fared worse: that parser keeps only six-character keys, so
    /// `1:` .. `153:` left nothing at all and the menu came out empty
    /// (2026-08-20).
    pub(super) fn absorb_menu_blob(&mut self, slot: u8, blob: Option<&str>) {
        let s = slot as usize;
        let Some(text) = blob else {
            // The hash deliberately stays. The engine holds a blob for half a
            // second and then drops it, so this branch runs between every push -
            // and clearing the hash here made the NEXT identical push look new.
            // The result was the same list parsed again every twenty seconds and
            // eight identical lines in the log each time. A changed blob still
            // differs from this hash and is still accepted; nothing is lost by
            // remembering (2026-08-16).
            return;
        };
        let body = text.strip_prefix("MENU:").unwrap_or(text);
        let model = if slot == 0 { self.yaesu_model } else { self.yaesu2_model };
        // The model is part of "have I seen this". A blob can arrive before the
        // radio has named itself; without this the wrong-shaped parse would be
        // cached and the hash would answer "already seen" for the rest of the
        // session.
        if self.menu_blob_hash[s] == Some(blob_hash(body)) && self.menu_parsed_as[s] == model {
            return;
        }
        self.menu_blob_hash[s] = Some(blob_hash(body));
        self.menu_parsed_as[s] = model;
        // Edit buffers belong to the values that were on screen; fresh values
        // means fresh buffers, whichever shape they are in.
        self.menu_edits[s].clear();
        if model == 1 {
            self.menu_items[s].clear();
            self.menu_entries[s] = parse_addressed_menu(body);
            log::info!(
                "[radio{}] received {} EX menu values",
                slot,
                self.menu_entries[s].len()
            );
        } else {
            self.menu_entries[s].clear();
            self.menu_items[s] = parse_numbered_menu(body);
            log::info!(
                "[radio{}] received {} menu items",
                slot,
                self.menu_items[s].len()
            );
        }
    }
}

/// The FTX-1 shape: `010316:value`, one per line, six-digit key.
fn parse_addressed_menu(body: &str) -> Vec<(String, String)> {
    body.lines()
        .filter_map(|l| l.split_once(':'))
        .map(|(a, v)| (a.trim().to_string(), v.trim().to_string()))
        .filter(|(a, _)| a.len() == 6 && a.chars().all(|c| c.is_ascii_digit()))
        .collect()
}

/// The FT-991A shape: `012:value`, one per line, key is a menu number.
fn parse_numbered_menu(body: &str) -> Vec<yaesu_menu::MenuItem> {
    body.lines()
        .filter_map(|l| l.split_once(':'))
        .filter_map(|(n, v)| {
            n.trim()
                .parse::<u16>()
                .ok()
                .map(|number| yaesu_menu::MenuItem { number, raw_value: v.to_string() })
        })
        .collect()
}

/// The TX filter fields and the server's pair, one frame. The fields take the
/// pair whenever it differs from the last one taken (a profile switch in the
/// radio software, a second session), but not within a second of an edit
/// here, so an echo cannot pull a field back. An edit forgets the last pair
/// taken, so a value the radio software refuses springs back after that
/// second.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TxFilterSeed {
    /// The pair the fields last took (None: none since the session or the edit).
    seeded: Option<(i32, i32)>,
    /// The server's pair, None while it reports no TX filter (also after a
    /// lost session: `forget_session` clears the support).
    server: Option<(i32, i32)>,
    /// Within a second of an edit here.
    editing: bool,
}

impl TxFilterSeed {
    /// The pair the fields take this frame, if any.
    fn take(self) -> Option<(i32, i32)> {
        match self.server {
            Some(pair) if self.seeded != Some(pair) && !self.editing => Some(pair),
            _ => None,
        }
    }

    /// What `tx_filter_seeded` holds after this frame.
    fn seeded_after(self) -> Option<(i32, i32)> {
        match self.server {
            None => None,
            Some(_) => self.take().or(self.seeded),
        }
    }
}

#[cfg(test)]
mod yaesu_peak_tests {
    use std::time::{Duration, Instant};

    /// A Yaesu window's peak holds for the panels' hold time and no longer, and a higher reading
    /// takes it at once. Twice, on the same peak.
    #[test]
    fn a_yaesu_peak_holds_as_the_panels_hold_theirs() {
        let hold = Duration::from_secs_f32(sdr_remote_logic::state::SMETER_PEAK_HOLD_S);
        let (mut peak, mut since) = (0u16, Instant::now());
        for pass in 0..2 {
            super::yaesu_peak_step(&mut peak, &mut since, 120);
            assert_eq!(peak, 120, "pass {pass}: a higher reading at once");
            super::yaesu_peak_step(&mut peak, &mut since, 50);
            assert_eq!(peak, 120, "pass {pass}: held");
            since = Instant::now() - hold + Duration::from_millis(200);
            super::yaesu_peak_step(&mut peak, &mut since, 50);
            assert_eq!(peak, 120, "pass {pass}: still within the hold time");
            since = Instant::now() - hold - Duration::from_millis(200);
            super::yaesu_peak_step(&mut peak, &mut since, 50);
            assert_eq!(peak, 50, "pass {pass}: let go after it");
        }
    }
}

#[cfg(test)]
mod tx_filter_seed_tests {
    use super::TxFilterSeed;

    /// The fields follow the server's pair: the first push, every change
    /// after it, and again after a lost session; never within a second of an
    /// edit here.
    #[test]
    fn the_fields_take_the_servers_pair_when_it_changes() {
        let s = |seeded, server, editing| TxFilterSeed { seeded, server, editing };
        assert_eq!(s(None, Some((50, 3000)), false).take(), Some((50, 3000)), "the first push");
        assert_eq!(s(Some((50, 3000)), Some((50, 3000)), false).take(), None, "unchanged");
        assert_eq!(s(Some((50, 3000)), Some((100, 2800)), false).take(), Some((100, 2800)),
            "a profile switch in the radio software (2026-11-24: the fields kept 0 and 0)");
        assert_eq!(s(Some((50, 3000)), Some((100, 2800)), true).take(), None, "within a second of an edit");
        assert_eq!(s(None, Some((50, 3000)), true).take(), None, "an edit, the echo not yet back");
        assert_eq!(s(None, Some((50, 3000)), false).take(), Some((50, 3000)),
            "after the edit's second: the server's pair, also when it refused the edit");
        assert_eq!(s(Some((50, 3000)), None, false).take(), None, "no TX filter: nothing taken");
        assert_eq!(s(Some((50, 3000)), None, false).seeded_after(), None,
            "a lost session forgets the pair, so the next session's first push is taken");
        assert_eq!(s(Some((50, 3000)), Some((100, 2800)), true).seeded_after(), Some((50, 3000)));
        assert_eq!(s(Some((50, 3000)), Some((100, 2800)), false).seeded_after(), Some((100, 2800)));

        let src = include_str!("sync_state.rs");
        let src = &src[..src.find("struct TxFilterSeed {").unwrap()];
        assert_eq!(src.matches("self.tx_filter_seeded = seed.seeded_after();").count(), 1);
        assert_eq!(src.matches("if let Some((low, high)) = seed.take() {").count(), 1);
        assert_eq!(src.matches("self.tx_filter_seeded =").count(), 1, "one writer here");
        assert_eq!(src.matches("seeded: self.tx_filter_seeded,\n            server: state.tx_filter_supported.then_some((state.tx_filter_low_hz, state.tx_filter_high_hz)),\n            editing: self.tx_filter_edited_at.is_some_and(|t| t.elapsed().as_millis() < 1000),").count(), 1, "built from the session, the server's pair and the edit window");
        let screen = include_str!("thetis_screen.rs");
        assert_eq!(screen.matches("self.tx_filter_edited_at = Some(Instant::now());\n                    self.tx_filter_seeded = None;").count(), 1,
            "an edit forgets the pair taken");
    }
}

/// One Amplitec position change as the client sees it (build 233).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct AmplitecMove {
    /// The position before (0: not known - a new session).
    was: u8,
    now: u8,
}

impl AmplitecMove {
    fn switched(self) -> bool {
        self.was > 0 && self.now > 0 && self.now != self.was
    }
}

#[cfg(test)]
mod amplitec_move_tests {
    use super::AmplitecMove;

    /// A network switch is no Amplitec switch:
    /// the positions go to 0 with a lost session and come back from 0.
    #[test]
    fn a_position_coming_back_after_a_session_is_no_switch() {
        let m = |was, now| AmplitecMove { was, now }.switched();
        assert!(m(1, 2), "a real switch");
        assert!(!m(2, 2), "no change");
        assert!(!m(0, 2), "back after a session");
        assert!(!m(2, 0), "gone with the session");
        let src = include_str!("sync_state.rs");
        let src = &src[..src.find("mod amplitec_move_tests").unwrap()];
        assert_eq!(src.matches("if (AmplitecMove { was: old_a, now: state.amplitec_switch_a }).switched() {").count(), 1);
        assert_eq!(src.matches("if (AmplitecMove { was: old_b, now: state.amplitec_switch_b }).switched() {").count(), 1);
    }
}

#[cfg(test)]
mod agc_gain_back_tests {
    /// The AGC gain the server reports reaches the sliders with its sign, as
    /// the engine read it: the last step of its way back (the server's push is
    /// pinned in its `tci.rs`, the engine's read in `buffer_view.rs`).
    #[test]
    fn the_screen_takes_the_agc_gain_as_the_engine_read_it() {
        let src = &sdr_remote_core::source_text::production_code(include_str!("sync_state.rs"));
        // Both gains in the list of the TCI window, which this block takes as it comes.
        for f in ["agc_gain", "rx2_agc_gain"] {
            assert!(sdr_remote_logic::tci_window::WINDOWED.contains(&f), "{f}");
        }
        assert_eq!(src.matches("            sdr_remote_logic::tci_window_take!(self, state);\n").count(), 1);
        // The floor the server allows comes with it, outside the window, and
        // every control spans the one range.
        assert_eq!(src.matches("        self.server_signed_agc_gain = state.server_signed_agc_gain;\n").count(), 1);
        assert_eq!(src.matches("let tci_accept = sdr_remote_logic::tci_window::accepts(self.tci_control_changed_at, Instant::now());").count(), 1);
        assert_eq!(sdr_remote_logic::panel_step::TCI_ACCEPT_AFTER, std::time::Duration::from_millis(1000));
        assert_eq!(src.matches("let mode_accept = mode_accepts(self.tci_control_changed_at, Instant::now());").count(), 1);
        // RX1's and RX2's frequency hold end by the one rule of the holds (`pending_freq_ends`, its
        // edges tested there), the phone's too.
        let code = &sdr_remote_core::source_text::production_code(include_str!("sync_state.rs"));
        assert_eq!(code.matches("if pending_freq_ends(pf, self.pending_freq_at, state.frequency_hz, Instant::now()) {").count(), 1, "RX1");
        assert_eq!(code.matches("if pending_freq_ends(pf, self.rx2_pending_freq_at, state.frequency_rx2_hz, Instant::now()) {").count(), 1, "RX2");
        assert!(!code.contains("age_ms >= 200"), "no copy of the rule");
        assert_eq!(sdr_remote_logic::held_fields::MODE_ACCEPT_AFTER, std::time::Duration::from_millis(500));
        assert!(sdr_remote_logic::held_fields::MODE_ACCEPT_AFTER <= sdr_remote_logic::panel_step::TCI_ACCEPT_AFTER, "only the controls block clears the stamp");
        let screen = &sdr_remote_core::source_text::production_code(include_str!("thetis_screen.rs"));
        // MIDI: the screen and the executor it calls (build 28; in sdr-remote-logic since build 49).
        let midi = &(sdr_remote_core::source_text::production_code(include_str!("midi_screen.rs"))
            + &sdr_remote_core::source_text::production_code(include_str!("../../../sdr-remote-logic/src/radio_function.rs"))
            + &sdr_remote_core::source_text::production_code(include_str!("../../../sdr-remote-logic/src/radio_state.rs")));
        assert_eq!(screen.matches("let range = sdr_remote_core::agc_gain_range(self.server_signed_agc_gain);").count(), 1, "one slider for both receivers");
        // The slider's field and control on one line, and the send stamped: a
        // receiver's slider cannot set the other one, nor lose its window.
        assert_eq!(
            screen.matches("let (field, id) = if rx2 { (&mut self.rx2_agc_gain, CId::Rx2AgcGain) } else { (&mut self.agc_gain, CId::AgcGain) };").count(),
            1
        );
        assert_eq!(screen.matches("CId::AgcGain").count() + screen.matches("CId::Rx2AgcGain").count(), 2, "nowhere else");
        assert_eq!(screen.matches("            self.tci_control_changed_at = Some(Instant::now());\n").count(), 1, "the slider's stamp");
        // The wheel and the body in one piece: the wheel's step of 2 dB, a
        // turn of the wheel sends like a drag, and the value goes out with its
        // sign (`i16` to `u16`; from the `f32` a negative gain would go as 0).
        assert_eq!(
            screen.matches(
                "        let scrolled = super::helpers::slider_wheel(ui, &resp, &mut gain, range, 2.0);
        if resp.changed() || scrolled {
            *field = gain as i16;
            let _ = self.cmd_tx.send(Command::SetControl(id, *field as u16));
            self.tci_control_changed_at = Some(Instant::now());
        }"
            ).count(),
            1,
            "the slider's wheel and body"
        );
        let rx1 = screen.find("self.agc_gain_slider(ui, false);").expect("RX1 draws the slider");
        let rx2 = screen.find("self.agc_gain_slider(ui, true);").expect("RX2 draws the slider");
        assert!(rx1 < rx2, "RX1's group comes first");
        assert_eq!(screen.matches("self.agc_gain_slider(ui, ").count(), 2);
        assert_eq!(midi.matches("let range = sdr_remote_core::agc_gain_range(self.server_signed_agc_gain());").count(), 1, "the MIDI knob");
        for (name, text) in [("thetis_screen.rs", screen), ("midi_screen.rs + logic radio_function.rs + radio_state.rs", midi)] {
            assert_eq!(text.matches("agc_gain_floor").count(), 0, "{name}: no range of its own");
            assert_eq!(text.matches("AGC_GAIN_DB").count(), 0, "{name}: no range of its own");
        }
    }
}

#[cfg(test)]
mod ex_menu_shape_tests {
    use super::{parse_addressed_menu, parse_numbered_menu};

    const FTX1: &str = "010316:1
070101:0
010317:25
123456:7";
    const FT991A: &str = "1:0
12:250
153:1";

    /// Each parser reads its own radio whole.
    #[test]
    fn each_shape_is_read_by_its_own_parser() {
        assert_eq!(parse_addressed_menu(FTX1).len(), 4);
        assert_eq!(parse_numbered_menu(FT991A).len(), 3);
    }

    /// The defect, pinned. An FTX-1 blob through the 991A parser does not fail -
    /// it QUIETLY loses whatever does not fit a u16 and mislabels the rest.
    /// "070101" and "123456" are past 65535 and vanish; the other two survive as
    /// nonsense menu numbers that match no definition, which is why every name
    /// on screen read "?" (2026-08-20).
    #[test]
    fn the_wrong_parser_loses_settings_without_saying_so() {
        let wrong = parse_numbered_menu(FTX1);
        assert_eq!(wrong.len(), 2, "silently dropped, not refused");
        assert!(wrong.iter().all(|i| i.number > 153), "and the survivors are not menu numbers");
    }

    /// The other way round is worse: nothing survives at all, so the operator
    /// gets an empty menu rather than a wrong one.
    #[test]
    fn the_other_way_round_leaves_nothing() {
        assert!(parse_addressed_menu(FT991A).is_empty());
    }
}
