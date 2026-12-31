// SPDX-License-Identifier: GPL-2.0-or-later
//! The eframe main loop: `eframe::App::update` for `SdrRemoteApp` - the per-frame
//! driver that pumps state sync, input handling, spectrum/meters and every panel/
//! popout render, then schedules the next repaint. Extracted verbatim from
//! `ui/mod.rs` - pure relocation, no behaviour change. `use super::*;` pulls in the
//! parent module's types, imports and the `SdrRemoteApp` inherent methods this loop
//! calls.

use super::*;
use sdr_remote_logic::ptt_button::PttButton;
use sdr_remote_logic::ptt_intent::desktop_frame;

impl SdrRemoteApp {
    /// Decide and send the PTT for both Yaesu slots - the only place that does.
    ///
    /// Mirrors the Thetis handler: every input is a latch, they are OR-ed, the
    /// result is compared with what we last sent, and only a change goes out.
    /// The radio's own TX state is not in this, by design - it answers "is this
    /// radio transmitting", which is just as true when another operator is doing
    /// it, and it arrives a round trip late.
    /// Put the PTT lamps where the state says they belong.
    ///
    /// Every frame, from the values themselves rather than from the moment they
    /// changed. Writing them in the "it changed" branch meant every other way
    /// out of a transmission - a refusal, a lost connection, a window closing -
    /// left the lamp on, and only a real press could put it right
    /// (build 37).
    /// How long a refusal stays on the button.
    ///
    /// Long enough to read, short enough not to get in the way once the transmitter
    /// has come free in the meantime. The button is NOT locked during that afterglow:
    /// if the operator presses again and it is possible by then, that should simply
    /// work.
    pub(super) const BLOCKED_SHOWN_MS: u128 = 1500;

    pub(super) fn recently_blocked(at: Option<Instant>) -> bool {
        at.map(|t| t.elapsed().as_millis() < Self::BLOCKED_SHOWN_MS).unwrap_or(false)
    }

    fn sync_midi_leds(&mut self) {
        use sdr_remote_surface::RadioFunction;
        let want = [self.ptt, self.yaesu_ptt_last_sent[0], self.yaesu_ptt_last_sent[1]];
        let actions = [RadioFunction::Ptt, RadioFunction::YaesuPtt, RadioFunction::Radio2Ptt];
        for i in 0..3 {
            if self.led_sent[i] != want[i] {
                self.led_sent[i] = want[i];
                self.midi.send_led(actions[i], want[i]);
            }
        }
    }

    /// Everything tied to a Thetis PTT change, in one place.
    ///
    /// It used to sit in the top-bar block, where the decision was taken. That
    /// decision has moved to the end of the frame - see drive_ptt() - and this belongs
    /// with it: the spectrum override, the TX profile for the current microphone, the
    /// spike protection and the command itself.
    fn apply_thetis_ptt(&mut self, new_ptt: bool) {
        // Nothing to do when nothing changed. Everything below is transition
        // work - the log line, the spectrum override, the TX profile, the
        // spike protection, the command - and drive_ptt calls this on every
        // frame, so without this the tail of the function ran sixty times a
        // second with the same value.
        //
        // That was not free. `SetPtt(false)` settles a refusal, and until this
        // patch it settled every transmitter's refusal, so the Yaesu answer
        // from the server was wiped about sixteen milliseconds after it
        // arrived and the screen never saw it. `SetPlaybackMute(false)` went
        // out on every frame too, one frame after the Yaesu path had asked for
        // the mute - which is spike protection that lasts a single frame.
        //
        // Same shape as the Yaesu slots in drive_ptt, which have always
        // skipped on `wil[slot] == self.yaesu_ptt_last_sent[slot]`.
        if new_ptt == self.ptt {
            return;
        }
        // Same line as the Yaesu slots below: one per transition, with what
        // caused it.
        log::info!(
            "PTT thetis -> {} (mouse={} space={} midi={} bluetooth={} surface={} wait={} want={} blocked_own={} other_tx={} multi_tx={} mic_missing={})",
            if new_ptt { "ON" } else { "OFF" },
            self.thetis_latches.mouse,
            self.thetis_latches.space,
            self.thetis_latches.midi,
            self.thetis_latches.bluetooth,
            self.thetis_latches.surface,
            self.thetis_latches.needs_new_press,
            self.thetis_want,
            self.ptt_blocked_by_own,
            self.other_tx,
            self.multi_tx,
            self.mic_missing.is_some(),
        );
        // The spectrum keeps its receive settings while transmitting; only its
        // automatic reference pauses (`RadioState::auto_ref_paused`, build 176).
        // Auto-switch TX profile for current mic before PTT on
        if new_ptt {
            let mic = if self.selected_input.is_empty() { "(Default)" } else { &self.selected_input };
            use sdr_remote_logic::tx_profile_choice::MicProfile;
            match self.mic_profile() {
                // Sent at every PTT, as the app does: the number the server
                // reports is 0 until it knows the active name, and the
                // profile may have changed under it (build 20).
                MicProfile::Found(idx) => {
                    self.tx_profile_missing_said = None;
                    let _ = self.cmd_tx.send(Command::SetControl(sdr_remote_core::protocol::ControlId::TxProfile, idx as u16));
                    self.tx_profile = idx;
                }
                // None of this microphone's names is in the radio software's
                // list: said, not silently left as it was (the screen says it too).
                MicProfile::Missing(names) => {
                    if self.tx_profile_missing_said.as_ref() != Some(&names) {
                        log::warn!(
                            "TX profile for microphone '{}': none of '{}' is among the radio software's profiles; the TX profile stays as it is",
                            mic,
                            names.join("', '")
                        );
                    }
                    self.tx_profile_missing_said = Some(names);
                }
                MicProfile::NoMapping | MicProfile::NoList => self.tx_profile_missing_said = None,
            }
        }
        if new_ptt {
            self.send_mic_gate_delay(false);
        }
        let _ = self.cmd_tx.send(Command::SetPtt(new_ptt));
        self.ptt = new_ptt;
    }

    /// The TX profile of the chosen microphone against the radio software's
    /// list in this connection (`tx_profile_choice`).
    pub(super) fn mic_profile(&self) -> sdr_remote_logic::tx_profile_choice::MicProfile {
        let mic = if self.selected_input.is_empty() { "(Default)" } else { &self.selected_input };
        let names = self.mic_profile_map.get(mic).or_else(|| self.mic_profile_map.get("(Default)")).map(Vec::as_slice).unwrap_or(&[]);
        sdr_remote_logic::tx_profile_choice::profile_for(names, &self.server_tx_profile_names)
    }

    /// Whether Thetis's mode may not be changed now: while our own
    /// transmission is going on - its tail included - or someone else's.
    /// The server drops a mode change for as long as it transmits, so a
    /// click then would show a mode the radio does not get (build 172).
    pub(crate) fn thetis_mode_locked(&self) -> bool {
        self.ptt || self.tx_window_open || self.other_tx
    }

    /// Whether a screen is there that has none of the controls (the wizard): a key of a panel or of
    /// MIDI then only lets go (`panel_ptt::only_lets_go`).
    pub(super) fn screen_without_controls(&self) -> bool {
        self.wizard_state.is_some()
    }

    /// The PTT of a frame, also of the one in which the wizard opens: that has no screen for it any
    /// more. `held` is whether the space bar or the mouse button is down, in any window.
    ///
    /// Under the wizard, and after it until those two are up (`ScreenWithoutPtt`), no PTT is on:
    /// what was on goes off and no key, button or pedal puts one on. The decision of the PTT runs as
    /// always, so the transmitter and the speaker's mute hear of it. A TUNE started here stops too,
    /// and the Morse key is up.
    pub(super) fn frame_ptt_with(&mut self, held: bool, now: Instant) {
        let screen = self.screen_without_controls();
        let was = self.ptt_kept_off.on();
        let off = self.ptt_kept_off.keeps_off(screen, held, now);
        if off != was {
            log::info!("PTT {}", if off { "off and kept off: a screen without it opened" } else { "free again: the space bar and the mouse button are up" });
        }
        self.paddle.set_off(off);
        if screen {
            self.stop_own_tune(now);
            self.end_adding_turn("a screen without controls opened");
        }
        // The TUNE button follows Thetis (2.13.3 build 1), not its own last
        // press: after a link that dropped, or with a second client, it showed
        // TUNE off over a carrier that was on. A second after a press of our
        // own, so the button does not flick back before the server heard it.
        // The rule, the PA bypass and the PA after a TUNE that ended
        // elsewhere: `sdr_remote_logic::tune_button`. After the stop above, so
        // a start that ripens in the frame a wizard opens never goes out.
        self.tick_thetis_tune(now);
        if off {
            for target in 0u8..3 {
                *self.tx_latches(target).0 = Default::default();
            }
        }
        self.drive_ptt();
    }

    /// Each Yaesu's own window, where it is drawn (`yaesu_window_drawn`).
    pub(super) fn render_yaesu_popouts(&mut self, ctx: &egui::Context) {
        // Once the window is closed (via X, win-chip or enable-off): reset
        // init_applied so on reopen it re-applies the saved position/size
        // (otherwise egui opens at the last session spot).
        // Reset init when the window is NOT shown - either closed (want off) OR the
        // radio is gone (presence off). Without the presence term the flag stayed true
        // through a disconnect (want preserved), so on reconnect apply_popout_geometry
        // skipped the saved pos/size and the window reopened at the default spot.
        if !self.yaesu_window_drawn(0) { self.yaesu_popout_init_applied = false; }
        // Yaesu popout window. Gated on optimistic PRESENCE (yaesu_present_last) + want
        // (yaesu_popout) - present_last, not yaesu_connected, so the window is optimistic
        // pre-connect like the chips/RX/VRX; the server prunes present_last on connect.
        // exactly like the main-screen chip that opens/closes it. The audio-enable flag
        // (yaesu_enabled) is the mute toggle and is SEPARATE from the window (audio off,
        // window open is valid) - it must NOT gate the window: keeping it in the gate left
        // the pop-out hanging when the radio disappeared (presence false) while audio was
        // still enabled, with no main-screen chip left to close it. Yaesu is not a spectrum
        // source (model B), so the open flag + presence gate stay here; the shared
        // show_popout helper owns only the geometry/focus/close/save lifecycle.
        // Absent is not always a reason to take the window away. While this
        // client is the one keying the radio, removing it takes away the only
        // place that could say the cable is gone - and the radio is still
        // transmitting a carrier at that moment (see usb_lost).
        if self.yaesu_window_drawn(0) {
            self.render_yaesu1_popout(ctx);
        }

        // Slot-1 (FTX-1) own popout window - separate from the 991A window, routed
        // to slot 1. Same presence-gated model as slot 0.
        if !self.yaesu_window_drawn(1) { self.yaesu2_popout_init_applied = false; }
        if self.yaesu_window_drawn(1) {
            self.render_yaesu2_popout(ctx);
        }
    }

    /// The radios' own windows whose space bar and mouse the PTT reads: those drawn this frame (a
    /// radio's window reads them itself). Under the wizard none is drawn.
    pub(super) fn ptt_windows(&self) -> Vec<egui::ViewportId> {
        use super::arranger::SnapWindow;
        [SnapWindow::Yaesu1, SnapWindow::Yaesu2]
            .into_iter()
            .filter_map(Self::snap_viewport_id)
            .filter(|id| self.popouts_drawn.contains(id))
            .collect()
    }

    /// Whether RX1's and RX2's own windows are shown: RX1's when it is a pop-out, wanted and there
    /// (`can_rx1`, so a Yaesu-only setup has no empty RX1 window), RX2's when it is wanted.
    pub(super) fn rx_popouts_shown(&self) -> (bool, bool) {
        (self.spectrum_popout && self.spectrum_enabled && self.can_rx1(), self.rx2_popout && self.rx2_spectrum_enabled)
    }

    /// Whether RX1 and RX2 are drawn in one window: both shown, and joined chosen.
    pub(super) fn rx_popouts_joined(&self) -> bool {
        let (rx1, rx2) = self.rx_popouts_shown();
        rx1 && rx2 && self.popout_joined
    }

    /// The start of a frame for the pop-outs: none is drawn yet, and a move the arranger made waits
    /// one frame more for its window, no longer.
    pub(super) fn begin_popout_frame(&mut self) {
        self.popouts_drawn.clear();
        self.popout_moves.retain_mut(|m| {
            m.3 += 1;
            m.3 < 2
        });
    }

    /// The radios' own windows, then the PTT of the frame: after them, so the mouse and space bar
    /// latches they set are this frame's and it reads the windows drawn. One decision per radio,
    /// whether those windows are open or not. Whether the space bar or the mouse button is down.
    pub(super) fn radio_windows_and_ptt(&mut self, ctx: &egui::Context) -> bool {
        self.render_yaesu_popouts(ctx);
        self.frame_ptt(ctx)
    }

    /// The PTT of a frame; whether the space bar or the mouse button is down, in the main window or
    /// a radio's window drawn.
    pub(super) fn frame_ptt(&mut self, ctx: &egui::Context) -> bool {
        let windows = self.ptt_windows();
        let held = super::helpers::ptt_source_held(ctx, &windows);
        self.frame_ptt_with(held, Instant::now());
        if self.ptt_kept_off.on() {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
        held
    }

    pub(super) fn drive_ptt(&mut self) {
        // Work out both slots first, and only then send.
        //
        // Without multi-TX only one may transmit: they share one encoding path, so the
        // second would transmit without modulation. That choice can only be made once you
        // know what both of them want - hence two passes instead of one.
        let mut wil = [false; 2];
        for slot in 0usize..2 {
            let (held, popout) = if slot == 0 {
                (self.yaesu_held_by_other, self.yaesu_popout)
            } else {
                (self.yaesu2_held_by_other, self.yaesu2_popout)
            };

            // One indexing, not two branches that can drift apart.
            //
            // There were eight assignments here in two mirrored blocks. Removing
            // one of them - the midi latch of slot 1 - left the whole workspace green.
            // That is impossible now rather than untested: the latches go in as a whole and
            // come out as a whole.
            // A missing microphone refuses the press as a transmitter held by
            // someone else does: no latch stays, nothing is sent (build 188).
            let d = desktop_frame(
                self.yaesu_latches[slot],
                popout,
                held || self.mic_missing.is_some(),
                self.yaesu_ptt_last_sent[slot],
            );
            self.yaesu_latches[slot] = d.latches;
            wil[slot] = d.want_tx;

        }

        // Thetis' frame, here and not in the top bar (build 79): out of the
        // latches as they stand NOW, after every release this frame made. The
        // main window is always open; `other_tx` is the server's ownership
        // table, and it is what makes "busy" let go of every latch - including a
        // Bluetooth button in a pocket, which used to come back on by itself when
        // the other station stopped (found on build 307).
        let d = desktop_frame(self.thetis_latches, true, self.other_tx || self.mic_missing.is_some(), self.ptt);
        self.thetis_latches = d.latches;
        self.thetis_want = d.want_tx && self.thetis_ptt_allowed;

        // ONE arbitration per frame, for all three at once, with the wants as they are
        // NOW. This is the only point where that is possible: the top bar and both
        // pop-outs have been drawn, so all three wants exist.
        //
        // There were two - one for Thetis in the top bar and one for the Yaesus here -
        // and the first looked at the Yaesu state of the previous frame. A fresh Thetis
        // want could be refused on stale data and thrown away immediately, while the
        // Yaesu blocking it let go later in that same frame.
        let arb = sdr_remote_logic::ptt_intent::arbitrate(
            [self.thetis_want, wil[0], wil[1]],
            [self.ptt, self.yaesu_ptt_last_sent[0], self.yaesu_ptt_last_sent[1]],
            [self.other_tx, self.yaesu_held_by_other, self.yaesu2_held_by_other],
            self.multi_tx,
        );
        wil = [arb.granted[1], arb.granted[2]];
        self.yaesu_blocked_by_own = [arb.blocked[1], arb.blocked[2]];

        self.ptt_blocked_by_own = arb.blocked[0];
        if arb.blocked[0] {
            self.ptt_blocked_at = Some(Instant::now());
            // A refused CLICK disappears instead of waiting - otherwise it fires later with
            // nothing being pressed (build 52).
            //
            // A held key simply comes back after this, because it is re-read every frame.
            // That is intended: for as long as the operator holds it down he is saying "I
            // want to transmit", and the moment that becomes possible it should happen. See
            // the rule at PttIntent::want_tx.
            self.thetis_latches = self.thetis_latches.released();
        }
        // See the Thetis branch above: refused is refused. Without this a press sat
        // waiting and fired at the moment the operator thought he was done.
        for slot in 0usize..2 {
            if self.yaesu_blocked_by_own[slot] {
                self.yaesu_blocked_at[slot] = Some(Instant::now());
                self.yaesu_latches[slot] = self.yaesu_latches[slot].released();
            }
        }

        // What goes off goes before what goes on: from one transmitter to another in one frame
        // the first is asked to stop before the next is asked to start (its roger beep it still
        // finishes). The mute is decided once for all three, before either.
        self.mute_playback_while(arb.granted.contains(&true));
        for on in [false, true] {
            if arb.granted[0] == on {
                self.apply_thetis_ptt(on);
            }
            for slot in 0usize..2 {
                if wil[slot] == on {
                    self.apply_yaesu_ptt(slot, on);
                }
            }
        }
    }

    /// The decided PTT of a radio, when it changed.
    fn apply_yaesu_ptt(&mut self, slot: usize, want: bool) {
        if want == self.yaesu_ptt_last_sent[slot] {
            return;
        }
        // One line per transition, never per frame. Enough to read back
        // afterwards which control caused it and what the arbitration
        // decided - behaviour was once seen that could not be
        // reproduced, and a story is not evidence (2026-09-04).
        let l = self.yaesu_latches[slot];
        log::info!(
            "PTT yaesu{} -> {} (mouse={} space={} midi={} bluetooth={} surface={} wait={} blocked_own={} held_by_other={} multi_tx={} mic_missing={})",
            slot + 1,
            if want { "ON" } else { "OFF" },
            l.mouse,
            l.space,
            l.midi,
            l.bluetooth,
            l.surface,
            l.needs_new_press,
            self.yaesu_blocked_by_own[slot],
            if slot == 0 { self.yaesu_held_by_other } else { self.yaesu2_held_by_other },
            self.multi_tx,
            self.mic_missing.is_some(),
        );
        // A slot that loses does not keep its latches: otherwise it fires as
        // soon as the other one lets go. AFTER the line above, so the log
        // says which control was down rather than what it looks like once
        // they have been cleared - it said space=false on every OFF, which
        // is true of the moment it was written and useless.
        if !want {
            self.yaesu_latches[slot] = self.yaesu_latches[slot].released();
        }
        self.yaesu_ptt_last_sent[slot] = want;
        if want {
            self.send_mic_gate_delay(true);
        }
        let _ = self.cmd_tx.send(if slot == 0 {
            Command::SetYaesuPtt(want)
        } else {
            Command::SetYaesu2Ptt(want)
        });
    }
}

impl eframe::App for SdrRemoteApp {
    /// The colour the window is wiped with before the panels paint. eframe's
    /// default is near-black. Hypothesis: with the panels' own border lines
    /// off (build 201) it showed as the thin black line in the seam above the
    /// tab row, and the theme's panel colour closes that
    /// seam. Refuted if the line is still there with this in place.
    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        visuals.panel_fill.to_normalized_gamma_f32()
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.ui_frame(ctx);
    }
}

impl SdrRemoteApp {
    /// One frame of the client: everything `update` does, so a test runs the frame as it is.
    pub(super) fn ui_frame(&mut self, ctx: &egui::Context) {
        // Bump UI frame id - stamps all UiEvents with a monotonic frame id for
        // timeline correlation.
        controls::begin_frame();
        self.begin_popout_frame();

        // The transmit spectrum's tap copies only while a spectrum was drawn
        // lately; one more frame after that window, so a shut window stops it.
        let tap_on = super::tx_spectrum::tap_wanted(&self.tx_spectrum, std::time::Instant::now());
        self.tx_tap.set_enabled(tap_on);
        if tap_on {
            ctx.request_repaint_after(super::tx_spectrum::SHOWN_WITHIN);
        }

        // Clear per-frame flags
        ctx.memory_mut(|mem| mem.data.remove::<bool>(egui::Id::new("freq_scroll_consumed")));

        // Chat. Everything it does is a channel send and a try_recv: no network
        // call, no lock held, nothing this frame can wait on. The chat is kept
        // apart from the audio and PTT path by construction rather than by care
        // - a chat service that is down cannot slow this down,
        // because nothing here ever asks it anything.
        {
            let ticket = self
                .relay_status
                .as_ref()
                .and_then(|h| h.snapshot().chat_ticket);
            // The address only counts as a relay once the relay is actually set
            // up; an address left behind in the settings with the tick off is not
            // one, and saying "this relay offers no chat" about it blames a relay
            // that was never contacted.
            let relay_url = sdr_remote_relay::chat_relay_url(
                self.relay_enabled,
                &self.relay_url,
                &self.relay_station,
                &self.relay_token,
            )
            .to_string();
            // This used to slam the window shut whenever no relay was set up,
            // because back then the button that reopens it was hidden in the
            // same case and a window nothing could reopen would have been a
            // trap. The button is now always there, so the rule became the bug:
            // clicking it set `chat_open`, and this closed it again in the same
            // frame - a button that did nothing at all (2026-08-20). Without a
            // relay the window opens and says what the chat is, which is the
            // whole reason the button stayed.
            // Read only while its window is in front, not merely open.
            let looked_at = self.chat_open
                && sdr_remote_chat::ChatPanel::window_looked_at(ctx, egui::ViewportId::from_hash_of(super::popouts::CHAT_VIEWPORT));
            self.chat.tick(&relay_url, ticket.as_deref(), self.chat_open, looked_at);
        }
        // Not drawn, each takes its saved place and size again when it opens, as the other windows
        // do: closed by its close button or by the button on the tab alike.
        if !self.chat_open { self.chat_popout_init_applied = false; }
        if self.chat_open {
            self.render_chat_popout(ctx);
        }
        if !self.surface_window_open { self.surface_window_init_applied = false; }
        if self.surface_window_open {
            self.render_surface_window(ctx);
        }
        // An answer folded away is written down straight away. Only when it
        // changed, so this costs nothing on an ordinary frame.
        if self.chat.take_answers_seen_changed() {
            super::config::save_chat_answers_seen(&self.chat.seen_ids());
        }

        // Base egui visuals per selected theme. Classic reproduces the original
        // light-grey scheme; Dark is the tuned dark scheme. Colours that read from
        // ui.visuals() follow automatically; hard-coded ones only once moved to the palette.
        theme::apply_visuals(ctx, self.theme_variant, &self.theme_custom);

        self.sync_state();
        self.process_midi_events();
        self.process_surface_events(ctx);
        self.sync_rx1_spectrum_ask();
        self.sync_rx2_spectrum_ask();
        self.process_ble_events();
        self.process_paddle_events();

        // First-run / re-launched wizard owns the viewport
        // while present. Render it edge-to-edge and short-circuit the
        // rest of update() - none of the regular UI panes are valid
        // until the wizard exits.
        if self.wizard_state.is_some() {
            self.frame_ptt(ctx);
            let lang = sdr_remote_logic::i18n::Lang::from_code(&self.ui_language);
            let outcome = egui::CentralPanel::default()
                .show(ctx, |ui| {
                    let st = self.wizard_state.as_mut().expect("checked above");
                    wizard::render_wizard(
                        ui,
                        st,
                        &self.cmd_tx,
                        &self.state_rx,
                        self.mdns_browse.as_ref(),
                        lang,
                    )
                })
                .inner;
            match outcome {
                wizard::WizardOutcome::Continue => {}
                wizard::WizardOutcome::SkipToManual => {
                    // No config write - wizard re-arms on next launch.
                    self.wizard_state = None;
                }
                wizard::WizardOutcome::Finished => {
                    // Connect succeeded; persist server+password and bump
                    // successful_connects so we don't re-arm next launch.
                    if let Some(ref st) = self.wizard_state {
                        self.server_input = st.server_input.clone();
                        self.password_input = st.password_input.clone();
                    }
                    self.save_full_config();
                    crate::ui::config::mark_successful_connect();
                    self.wizard_state = None;
                }
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(33));
            return;
        }

        // Bump the successful-connect counter the first time the
        // user reaches Connected (incl. when they skipped the wizard).
        // Idempotent - mark_successful_connect() no-ops past 0.
        if self.connected {
            crate::ui::config::mark_successful_connect();
        }

        // Opt-in: start Thetis on the server PC if it is not running (once).
        self.sync_thetis_autostart();

        // Sync frequency and mute state to the selected WebSDR target.
        let (websdr_freq_hz, websdr_mode) = self.catsync_target_freq_mode();
        self.catsync.sync_freq(websdr_freq_hz, websdr_mode);
        self.catsync.update_mute(self.catsync_target_tx_active());

        // (TX spectrum override sets ref/range directly in PTT handler)

        // Track main-window geometry for persistence. Position is gated
        // on pointer-up like popouts to avoid disk-I/O stalls during a drag
        // (which causes the OS to oscillate the window between frames).
        // Size via screen_rect (always available; i.viewport().inner_rect can
        // be None on Windows/eframe -> capture then never fired).
        // Geometry is stored in SYSTEM points, deliberately. egui reports
        // screen_rect/outer_rect in ITS points, which shrink as the UI zoom goes
        // down, while with_position/with_inner_size and the OS monitor rects are
        // in system points where that zoom does not exist. At zoom 1.0 the two
        // coincide, which is why this went unnoticed; at 70% a restored window
        // lands in the wrong place and comes back the wrong size. Multiplying by
        // the zoom converts egui points back to system points, so a saved layout
        // survives a change of UI scale.
        let z = ctx.zoom_factor().max(0.01);
        {
            let sr = ctx.screen_rect();
            let (w, h) = (sr.width() * z, sr.height() * z);
            if (w - self.window_w).abs() > 5.0 || (h - self.window_h).abs() > 5.0 {
                self.window_w = w;
                self.window_h = h;
                self.main_geom_dirty = true;
            }
        }
        if let Some(outer) = ctx.input(|i| i.viewport().outer_rect) {
            let np = egui::pos2(outer.min.x * z, outer.min.y * z);
            if self.main_window_pos.map_or(true, |p| (p.x - np.x).abs() > 5.0 || (p.y - np.y).abs() > 5.0) {
                self.main_window_pos = Some(np);
                self.main_geom_dirty = true;
            }
        }
        // Write out the final geometry once the mouse is released (not during the drag:
        // per-frame save while dragging causes I/O-stalls + window oscillation). The
        // dirty flag bridges the gap: the change falls during pointer-down, the
        // save fires on the first pointer-up frame after.
        if self.main_geom_dirty && !ctx.input(|i| i.pointer.any_down()) {
            self.save_full_config();
            self.main_geom_dirty = false;
        }

        // Finish a recall that had to wait for a window to exist.
        self.apply_pending_layout();

        // UI scale. Two directions, on purpose:
        //  - our setting -> egui, so a stored choice applies on startup and on change;
        //  - egui -> our setting, so egui's own Ctrl+/Ctrl-/Ctrl+0 is picked up and
        //    persisted instead of being silently reset on the next launch.
        // Applies to the pop-outs too: they share this context.
        let egui_zoom = ctx.zoom_factor();
        if (egui_zoom - self.ui_zoom).abs() > 0.001 {
            if self.ui_zoom_pending {
                ctx.set_zoom_factor(self.ui_zoom);
                self.ui_zoom_pending = false;
            } else {
                self.ui_zoom = egui_zoom.clamp(0.5, 2.0);
                self.save_full_config();
            }
        }

        // (removed in 2.7.0 build 3) The master volume used to be forced back to 100%
        // whenever RX1 and RX2 were not both popped out. That belonged to the morphing
        // slider: the top row then showed VFO A in every other layout, and a master left
        // at 50% would have attenuated everything while the visible slider said otherwise.
        //
        // Build 103 made that row permanently the master and removed the morphing, but
        // left this behind - so on any layout without both pop-outs the master snapped
        // back to 100% on the next repaint. Visible on a small screen, where those two
        // windows do not fit; invisible on a desktop that always has both open, which is
        // why it survived testing.

        // Push new waterfall data (always, before rendering).
        // Tuning-latch on view-data removed (experiment 2026-05-06): the
        // per-row absolute mapping in spectrum_waterfall (spectrum.rs)
        // uses each row's own center_hz + span_hz. Late detail-FFT rows
        // are therefore automatically rendered at their real freq position -
        // 1-2 rows briefly at a shifted spot during fast tuning, then self-
        // correcting. Previously view-data was discarded during the tuning
        // latch so only full-DDC (coarser) went into the row.
        // Without the full-DDC row there is nothing to lay the view on, so the
        // waterfall is fed from the extracted view alone - exactly what VRX does
        // (`ChannelSpectrum::push_row`). `push` requires a full row and would
        // otherwise stop adding lines altogether.
        if self.full_spectrum_enabled {
            self.waterfall.push(
                &self.full_spectrum_bins, self.full_spectrum_center_hz,
                self.full_spectrum_span_hz, self.full_spectrum_sequence,
                &self.spectrum_bins, self.spectrum_center_hz, self.spectrum_span_hz,
            );
        } else {
            self.waterfall.push_full_only(
                &self.spectrum_bins, self.spectrum_center_hz,
                self.spectrum_span_hz, self.last_spectrum_seq,
            );
        }

        // Push RX2 waterfall data - same principle as RX1.
        if self.full_spectrum_enabled {
            self.rx2_waterfall.push(
                &self.rx2_full_spectrum_bins, self.rx2_full_spectrum_center_hz,
                self.rx2_full_spectrum_span_hz, self.rx2_full_spectrum_sequence,
                &self.rx2_spectrum_bins, self.rx2_spectrum_center_hz, self.rx2_spectrum_span_hz,
            );
        } else {
            self.rx2_waterfall.push_full_only(
                &self.rx2_spectrum_bins, self.rx2_spectrum_center_hz,
                self.rx2_spectrum_span_hz, self.rx2_last_spectrum_seq,
            );
        }

        // Sticky top panel: PTT button + local volume (always visible)
        egui::TopBottomPanel::top("ptt_panel").show_separator_line(false).show(ctx, |ui| {
            ui.horizontal(|ui| {
                // Is the current Amplitec-A position RX-only? The client knows this
                // itself from the power-cap table (switch_a + tx_blocked), so no
                // server push needed. On such a position we block the PTT button
                // and suppress spacebar/MIDI PTT (see new_ptt below).
                let current_pos_rx_only = (1..=6u8).contains(&self.amplitec_switch_a)
                    && self.amplitec_power_tx_blocked
                        [self.amplitec_switch_a.saturating_sub(1) as usize];

                // PTT button (compact for top bar)
                // The face over the ordinary one: the same rule and the same
                // table as the two Yaesu buttons (ptt_button::ptt_face,
                // ptt_face_look).
                let face = sdr_remote_logic::ptt_button::ptt_face(sdr_remote_logic::ptt_button::PttFaceInputs {
                    unavailable: !self.thetis_configured,
                    rx_only: current_pos_rx_only,
                    // Its carrier tunes a StockCorner (`tune_ptt`, 0 is Thetis).
                    tune: self.tune_ptt == Some(0),
                    // Keying CW, and the server confirms the transmitter is on.
                    // Not while the microphone is asking: the button is locked
                    // under the CW sign, and a toggled microphone PTT has to stay
                    // releasable with a click.
                    cw_sign: self.cw_target_is_thetis()
                        && !self.ptt
                        && sdr_remote_logic::ptt_button::cw_on_air(
                            self.server_tx,
                            self.paddle_key_down,
                            self.paddle_last_edge_at.map(|t| t.elapsed().as_millis() as u64),
                            self.cw_hang_ms,
                        ),
                    mic_missing: self.mic_missing.is_some(),
                    ..Default::default()
                });
                let (ptt_color, ptt_text, ptt_locked) = if face != sdr_remote_logic::ptt_button::PttFace::Normal {
                    Self::ptt_face_look(face, ui.ctx(), (Color32::TRANSPARENT, String::new(), false))
                } else {
                    // Same rule as the two Yaesu buttons - one place, so a third
                    // window cannot quietly answer it differently.
                    match sdr_remote_logic::ptt_button::ptt_button_with_own(
                        self.other_tx,
                        self.ptt,
                        Self::recently_blocked(self.ptt_blocked_at),
                    ) {
                        PttButton::Busy => (Color32::from_rgb(200, 120, 0), rust_i18n::t!("main_tx_in_use").to_string(), true),
                        PttButton::Transmitting => (Color32::RED, "TX".to_string(), false),
                        PttButton::Idle => (Color32::from_rgb(60, 60, 60), "PTT".to_string(), false),
                        // Not locked during the afterglow: if the transmitter has come free in the
                        // meantime, a new press should work. It is only held while the refusal applies
                        // NOW.
                        PttButton::BlockedByOwnTx => {
                            ui.ctx().request_repaint_after(
                                std::time::Duration::from_millis(200),
                            );
                            (
                                Color32::from_rgb(120, 90, 0),
                                rust_i18n::t!("main_tx_own_elsewhere").to_string(),
                                self.ptt_blocked_by_own,
                            )
                        }
                    }
                };

                let button = egui::Button::new(
                    RichText::new(ptt_text).size(20.0).color(Color32::WHITE),
                )
                .fill(ptt_color)
                .min_size(Vec2::new(80.0, 36.0));

                let response = ui.push_id("ptt_button", |ui| {
                    ui.add_enabled(!ptt_locked, button)
                }).inner;
                if current_pos_rx_only {
                    response.clone().on_hover_text(
                        rust_i18n::t!("main_hover_rx_only_antenna").to_string(),
                    );
                }

                // PTT button: toggle or momentary (push-to-talk) mode. The same
                // latch type as the Yaesu slots since build 77: a
                // latching press switches the transmission, a hold control takes
                // over on its rising edge (Latches::hold), and every exit goes
                // through PttIntent instead of through a boolean somebody has to
                // remember to clear.
                let resampled = self.thetis_resampled_sources();
                if self.ptt_toggle_mode {
                    if response.clicked() {
                        self.thetis_latches = self
                            .thetis_latches
                            .latching_press(sdr_remote_logic::ptt_intent::PttSource::Mouse, resampled);
                    }
                } else {
                    let pointer_on_btn = super::helpers::primary_down_on(ui, &response);
                    self.thetis_latches = self
                        .thetis_latches
                        .hold(sdr_remote_logic::ptt_intent::PttSource::Mouse, pointer_on_btn, resampled);
                }

                let space_held = ui.input(|i| i.key_down(egui::Key::Space));
                self.thetis_latches = self
                    .thetis_latches
                    .hold(sdr_remote_logic::ptt_intent::PttSource::Space, space_held, resampled);
                // RX-only Amplitec position, or no Thetis at all: nothing may stay
                // latched, or it transmits the moment the position changes or the
                // radio appears.
                if current_pos_rx_only || !self.thetis_configured {
                    self.thetis_latches = self.thetis_latches.released();
                }
                // The frame itself falls at the end of the frame, in drive_ptt(), out
                // of the latches - like the Yaesu slots, whose latches are fed in the
                // pop-outs and decided there. Deciding here was wrong twice over: the
                // Yaesu wants of this frame do not exist yet, and the
                // Disconnect button sits lower in this same bar, so a want computed
                // here outlived the release it caused - one frame of "PTT thetis ->
                // ON" fifteen milliseconds after "link gone" (field test, 2026-09-17
                // 14:34:43). Only what this bar knows is kept: whether Thetis may be
                // keyed at all right now.
                self.thetis_ptt_allowed = !current_pos_rx_only && self.thetis_configured;

                // Tune button (visible when tuner available on the active antenna).
                // Multi-tuner note: stale-detection is handled SERVER-side now -
                // the server tracks per-tuner tune frequency and already broadcasts
                // state = IDLE when the VFO has drifted >25 kHz from the active
                // tuner's last-tune freq. Client-side stale check used to apply a
                // second filter on top, but its `tuner_tune_freq` only updated on
                // TUNING->DONE_OK transitions, so an Amplitec switch (which sees
                // IDLE->DONE_OK without TUNING) left the client comparing against
                // the wrong tuner's freq. Drop the client-side gate and trust the
                // server state directly.
                // Only for A's StockCorner: one on B's antenna goes by the Yaesu on B.
                if self.tune_key_at().sdr {
                    self.stockcorner_tune_key(ui, false);
                }

                // SPE Expert compact status (only when active PA)
                if self.spe_connected && self.spe_active {
                    super::helpers::rule(ui);
                    // Operate/Standby toggle button with status text
                    let (btn_text, btn_color) = match self.spe_state {
                        2 => ("SPE OPR", Color32::from_rgb(0, 150, 0)),
                        1 => ("SPE STBY", Color32::from_rgb(255, 170, 40)),
                        _ => ("SPE OFF", Color32::GRAY),
                    };
                    let spe_btn = egui::Button::new(RichText::new(btn_text).size(11.0).strong().color(Color32::WHITE))
                        .fill(btn_color)
                        .min_size(Vec2::new(70.0, 20.0));
                    if ui.add(spe_btn).clicked() {
                        let _ = self.cmd_tx.send(Command::SpeOperate);
                    }

                    if self.spe_ptt || self.spe_held_power_w > 0 {
                        ui.label(RichText::new(format!("{}W", self.spe_held_power_w)).size(12.0));
                    }
                    if self.spe_ptt {
                        let swr = self.spe_swr_x10 as f32 / 10.0;
                        let swr_color = if swr > 3.0 { Color32::from_rgb(255, 80, 80) }
                            else if swr > 2.0 { Color32::from_rgb(255, 170, 40) }
                            else { ui.visuals().text_color() };
                        ui.colored_label(swr_color, RichText::new(format!("{:.1}", swr)).size(12.0));
                    }
                    ui.label(RichText::new(format!("{}°C", self.spe_temp)).size(11.0).weak());

                    // Warning/alarm indicator
                    if self.spe_alarm != b'N' && self.spe_alarm != 0 {
                        ui.colored_label(Color32::from_rgb(255, 80, 80), RichText::new("ALM").size(11.0).strong());
                    } else if self.spe_warning != b'N' && self.spe_warning != 0 {
                        ui.colored_label(Color32::from_rgb(255, 170, 40), RichText::new("WRN").size(11.0).strong());
                    }
                }

                // RF2K-S compact status (only when active PA)
                if self.rf2k_connected && self.rf2k_active {
                    super::helpers::rule(ui);
                    if self.rf2k_error_state != 0 {
                        // Error: red reset button + error text
                        let err = if self.rf2k_error_text.is_empty() {
                            format!("ERR {}", self.rf2k_error_state)
                        } else {
                            self.rf2k_error_text.clone()
                        };
                        let reset_btn = egui::Button::new(RichText::new(rust_i18n::t!("main_rf2ks_reset").to_string()).size(11.0).strong().color(Color32::WHITE))
                            .fill(Color32::from_rgb(200, 40, 40))
                            .min_size(Vec2::new(80.0, 20.0));
                        if ui.add(reset_btn).clicked() {
                            let _ = self.cmd_tx.send(Command::Rf2kErrorReset);
                        }
                        ui.colored_label(Color32::from_rgb(255, 80, 80), RichText::new(err).size(11.0).strong());
                    } else {
                        // Normal: Operate/Standby toggle + telemetry
                        let (btn_text, btn_color) = if self.rf2k_operate {
                            ("RF2K-S OPR", Color32::from_rgb(0, 150, 0))
                        } else {
                            ("RF2K-S STBY", Color32::from_rgb(255, 170, 40))
                        };
                        let rf2k_btn = egui::Button::new(RichText::new(btn_text).size(11.0).strong().color(Color32::WHITE))
                            .fill(btn_color)
                            .min_size(Vec2::new(80.0, 20.0));
                        if ui.add(rf2k_btn).clicked() {
                            let _ = self.cmd_tx.send(Command::Rf2kOperate(!self.rf2k_operate));
                        }

                        if self.rf2k_held_power_w > 0 {
                            ui.label(RichText::new(format!("{}W", self.rf2k_held_power_w)).size(12.0));
                        }
                        if self.rf2k_forward_w > 0 {
                            let swr = self.rf2k_swr_x100 as f32 / 100.0;
                            if swr > 1.0 {
                                let swr_color = if swr > 3.0 { Color32::from_rgb(255, 80, 80) }
                                    else if swr > 2.0 { Color32::from_rgb(255, 170, 40) }
                                    else { ui.visuals().text_color() };
                                ui.colored_label(swr_color, RichText::new(format!("{:.1}", swr)).size(12.0));
                            }
                        }
                        let temp = self.rf2k_temperature_x10 as f32 / 10.0;
                        ui.label(RichText::new(format!("{:.0}°C", temp)).size(11.0).weak());
                    }
                }

                if self.ptt_denied {
                    ui.colored_label(Color32::from_rgb(255, 165, 0), rust_i18n::t!("main_ptt_blocked").to_string());
                }
                // What blocks the station and what helps: decided in the shared
                // block (sdr_remote_logic::station_notice), drawn here. Each its
                // own line, so nothing here hides anything else.
                {
                    let lang = sdr_remote_logic::i18n::Lang::from_code(&self.ui_language);
                    let s = self.state_rx.borrow();
                    for line in sdr_remote_logic::station_notice::station_notice_lines(&s, lang) {
                        ui.colored_label(Color32::RED, line);
                    }
                }
                // The chat, at the right end of the bar, so it is in sight on every
                // tab: the same button as on the server (ChatPanel::button).
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if self.chat.button(ui, self.chat_open) {
                        self.chat_open = !self.chat_open;
                        self.save_ptt_config();
                    }
                });
            });
            // The panel's edge, as `rule` (its own border line is off).
            super::helpers::rule(ui);
        });

        // Thetis volume/RX2 controls + Connect row (between PTT bar and tabs).
        egui::TopBottomPanel::top("vol_rx2_panel").show_separator_line(false).show(ctx, |ui| {
          ui.vertical(|ui| {
            // Row 1: VFO A-volume. The channel chips are on row 2 (RX1 left, under VFO A),
            // so this row stays narrow and the window can be made smaller.
            ui.horizontal(|ui| {
                // The master gain, and only ever that. It used to change identity
                // into the VFO A volume depending on which windows were open, so
                // dragging it to 50% meant something different per layout - with
                // one word next to it as the only clue. Every channel now carries
                // its own volume in its own place (RX1 below, the rest in their
                // channel window); this one lies over all of them.
                let channels = self.audio_channel_count();
                if channels > 0 {
                    // "Master" only says something when there is more than one
                    // channel to be master over; on a single-channel setup it is
                    // simply the volume.
                    let label = if channels > 1 {
                        rust_i18n::t!("main_master_label").to_string()
                    } else {
                        rust_i18n::t!("main_volume_label").to_string()
                    };
                    ui.label(label);
                    let slider = egui::Slider::new(&mut self.local_volume, 0.001..=1.0)
                        .logarithmic(true)
                        .custom_formatter(|v, _| super::radio_state::volume_text(v));
                    let resp = ui.add(slider)
                        .on_hover_text(rust_i18n::t!("main_hover_master_volume").to_string());
                    let scrolled = helpers::slider_wheel(ui, &resp, &mut self.local_volume, 0.001..=1.0, 0.02);
                    if resp.changed() || scrolled {
                        let _ = self.cmd_tx.send(Command::SetLocalVolume(self.local_volume));
                        // Save on release, not per frame: egui reports "changed" on every
                        // frame of a drag even when the value stands still, which wrote the
                        // config to disk dozens of times a second. Same reason the window
                        // geometry above uses a dirty flag.
                        self.master_volume_dirty = true;
                    }
                    if self.master_volume_dirty && !ui.ctx().input(|i| i.pointer.any_down()) {
                        self.save_full_config();
                        self.master_volume_dirty = false;
                    }
                }
            }); // end row 1

            // Row 2: channel chips - RX1 starts left, under VFO A. Yaesu + Connect follow.
            ui.horizontal(|ui| {
                if self.thetis_configured {
                    // Uniform capability rows (parity by construction):
                    // each RX channel = [audio-checkbox] [spectrum-toggle] via the same helper.
                    // RX1: audio = rx1_enabled, spectrum = spectrum_enabled (inline/pop-out).
                    let (rx1_audio_click, rx1_spec_click) = Self::channel_sub_chips(
                        ui, "RX1", self.rx1_enabled, self.spectrum_enabled,
                        &rust_i18n::t!("main_hover_chip_audio", name = "RX1").to_string(),
                        &rust_i18n::t!("main_hover_chip_window", name = "RX1").to_string());
                    if rx1_audio_click { self.toggle_rx1_audio(); }
                    if rx1_spec_click {
                        self.spectrum_enabled = !self.spectrum_enabled;
                        self.save_full_config();
                    }

                    super::helpers::rule(ui);

                    // RX2 + VRX2 only if the radio has a second receiver
                    // (rx2_present; server on single-receiver = gone). VRX2 hangs off
                    // RX2, so follows the same gate; VRX1 (on RX1) always stays.
                    if self.rx2_present {
                    // RX2: audio = rx2_enabled, spectrum = rx2_spectrum_enabled (pop-out).
                    let (rx2_audio_click, rx2_spec_click) = Self::channel_sub_chips(
                        ui, "RX2", self.rx2_enabled, self.rx2_spectrum_enabled,
                        &rust_i18n::t!("main_hover_chip_audio", name = "RX2").to_string(),
                        &rust_i18n::t!("main_hover_chip_window", name = "RX2").to_string());
                    if rx2_audio_click { self.toggle_rx2_audio(); }
                    if rx2_spec_click {
                        self.rx2_spectrum_enabled = !self.rx2_spectrum_enabled;
                        // Window derives from want (rx2_spectrum_enabled) && can_rx2 (model B);
                        // no imperative popout sync here.
                        if self.rx2_spectrum_enabled {
                            self.rx2_last_sent_zoom = 0.0;
                            self.rx2_last_sent_pan = 0.0;
                            self.rx2_zoom_pan_changed_at = Some(Instant::now());
                        }
                        self.save_full_config();
                    }

                    super::helpers::rule(ui);
                    } // end rx2_present gate for RX2 (VRX2 follows below)

                    // VRX1/VRX2: same uniform [audio][spec] chips as RX1/RX2,
                    // now also on the main screen; audio checkbox = channel on, spectrum =
                    // high-res. This way the VRX state is visible + controllable without
                    // opening the pop-out (previously: audio could play without a visible
                    // state on the main screen). Shared toggle methods.
                    let (vrx1_audio_click, vrx1_spec_click) =
                        Self::channel_sub_chips(
                            ui, "VRX1", self.vrx1_enabled, self.vrx1_high_res_spectrum,
                            &rust_i18n::t!("main_hover_chip_audio", name = "VRX1").to_string(),
                            &rust_i18n::t!("main_hover_chip_window", name = "VRX1").to_string());
                    if vrx1_audio_click { self.toggle_vrx_audio(VrxChannel::Vrx1); }
                    if vrx1_spec_click { self.toggle_vrx_spectrum(VrxChannel::Vrx1); }

                    super::helpers::rule(ui);

                    if self.rx2_present {
                        let (vrx2_audio_click, vrx2_spec_click) =
                            Self::channel_sub_chips(
                            ui, "VRX2", self.vrx2_enabled, self.vrx2_high_res_spectrum,
                            &rust_i18n::t!("main_hover_chip_audio", name = "VRX2").to_string(),
                            &rust_i18n::t!("main_hover_chip_window", name = "VRX2").to_string());
                        if vrx2_audio_click { self.toggle_vrx_audio(VrxChannel::Vrx2); }
                        if vrx2_spec_click { self.toggle_vrx_spectrum(VrxChannel::Vrx2); }

                        super::helpers::rule(ui);
                    }
                } else {
                    // RX2 + VRX popouts are derived (model B); no imperative force-close.
                }

                // Yaesu 1/2 on the main screen - only if that radio is present. Gated on
                // the OPTIMISTIC presence (yaesu_present_last): a radio present last session
                // shows at once pre-connect, like RX/VRX; the server prunes present_last on
                // connect if it is (no longer) there (see sync_state). [type]=audio-enable,
                // [win]=control window. This way you no longer need to go to devices->Yaesu.
                // Independent of thetis_configured: works without Thetis too. "0 or 1 Yaesu"
                // follows automatically from the presence gate.
                if self.yaesu_present_last {
                    let full = self.yaesu_slot_label(0);
                    let short = self.yaesu_short_label(0);
                    let (en_click, win_click) = Self::channel_sub_chips(
                        ui, &short, self.yaesu_enabled, self.yaesu_popout,
                        &rust_i18n::t!("main_hover_yaesu_audio", label = &full).to_string(),
                        &rust_i18n::t!("main_hover_yaesu_window", label = &full).to_string());
                    if en_click { self.toggle_yaesu_audio(0); }
                    if win_click {
                        // Window open/closed, independent of the audio.
                        self.yaesu_popout = !self.yaesu_popout;
                        self.save_full_config();
                    }
                    super::helpers::rule(ui);
                }
                if self.yaesu2_present_last {
                    let full = self.yaesu_slot_label(1);
                    let short = self.yaesu_short_label(1);
                    let (en_click, win_click) = Self::channel_sub_chips(
                        ui, &short, self.yaesu2_enabled, self.yaesu2_popout,
                        &rust_i18n::t!("main_hover_yaesu_audio", label = &full).to_string(),
                        &rust_i18n::t!("main_hover_yaesu_window", label = &full).to_string());
                    if en_click { self.toggle_yaesu_audio(1); }
                    if win_click {
                        self.yaesu2_popout = !self.yaesu2_popout;
                        self.save_ptt_config();
                    }
                    super::helpers::rule(ui);
                }

            }); // end row 2

            // Row 3 between two lines, as the Chat button on the server screen.
            super::helpers::rule(ui);

            // A missing microphone on a row of its own, right above the connection
            // details - behind them it fell off the visible screen.
            if let Some(name) = &self.mic_missing {
                ui.colored_label(Color32::from_rgb(255, 165, 0), rust_i18n::t!("main_mic_missing", name = name).to_string());
            }
            // Worked out each frame (one source): it follows a change of
            // microphone, of its names, and of the connection at once.
            if let sdr_remote_logic::tx_profile_choice::MicProfile::Missing(names) = self.mic_profile() {
                ui.colored_label(Color32::from_rgb(255, 165, 0), rust_i18n::t!("main_tx_profile_missing", name = names.join("', '")).to_string());
            }

            // Row 3: Connect/Disconnect, the status and the way the connection
            // takes, on a row of their own under the audio and window chips
            // (they ended the chip row and fell out of view).
            ui.horizontal(|ui| {
                if self.connected {
                    if ui.button(rust_i18n::t!("main_disconnect").to_string()).clicked() {
                        let _ = self.cmd_tx.send(Command::Disconnect);
                        self.connected = false;
                        // Here as well as in sync_state, and not by accident:
                        // the line above makes the transition invisible to the
                        // block that watches for it. See release_all_ptt.
                        self.release_all_ptt();
                        self.catsync.force_unmute();
                    }
                    ui.colored_label(Color32::GREEN, rust_i18n::t!("main_connected").to_string());
                    // The connection name (build 139): the way the traffic takes
                    // now, in the plain text colour; only coupling is amber, for
                    // it is a wait, and a relay session that is gone has its
                    // relay word in the red of "disconnected" (2.13.1 build 3).
                    // The hover says what it means.
                    let path = self.state_rx.borrow().path;
                    if let Some(kind) = path {
                        let lang = sdr_remote_logic::i18n::Lang::from_code(&self.ui_language);
                        let hint = sdr_remote_logic::path_name::hint(kind, lang);
                        if let Some((lead, relay)) = sdr_remote_logic::path_name::relay_gone_parts(kind, lang) {
                            ui.scope(|ui| {
                                ui.spacing_mut().item_spacing.x = 0.0;
                                ui.label(format!("\u{b7} {lead}"));
                                ui.colored_label(Color32::RED, relay);
                            })
                            .response
                            .on_hover_text(hint);
                        } else {
                            let name = sdr_remote_logic::path_name::long_name(kind, lang);
                            let text = egui::RichText::new(format!("\u{b7} {name}"));
                            let text = if kind == sdr_remote_core::path::PathKind::RelayCoupling {
                                text.color(Color32::from_rgb(200, 160, 40))
                            } else {
                                text
                            };
                            ui.label(text).on_hover_text(hint);
                        }
                    }
                } else {
                    // When we are mid-auth in
                    // AwaitingTotp, Connect must not be clickable - the user should
                    // use the Verify-button on the 2FA input. A second Connect-press
                    // would otherwise pull the engine back to "Connecting..." while
                    // the server still has an active PendingTotp session, which
                    // would never recover.
                    let in_awaiting_totp = matches!(
                        self.state_rx.borrow().connect_status,
                        sdr_remote_logic::state::ConnectStatus::AwaitingTotp
                    );
                    let in_connecting = matches!(
                        self.state_rx.borrow().connect_status,
                        sdr_remote_logic::state::ConnectStatus::Connecting
                    );
                    // Whether Connect may be offered at all is the shared
                    // block's to say (a stopped engine takes no command).
                    let can_connect = !self.password_input.is_empty()
                        && !in_awaiting_totp
                        && !in_connecting
                        && sdr_remote_logic::station_notice::can_offer_connect(&self.state_rx.borrow());
                    if ui.add_enabled(can_connect, egui::Button::new(rust_i18n::t!("main_connect").to_string())).clicked() {
                        // Reset span to 0 so first spectrum packet triggers zoom calculation.
                        // The bins go with the span. They are the twin of that
                        // latch: kept, they are a picture of the band the last
                        // session was on, and the code that decides what to draw
                        // asks whether they are empty (2026-08-15).
                        self.reset_view_for_new_session();
                        let pw = if self.password_input.is_empty() { None } else { Some(self.password_input.clone()) };
                        // In relay mode there is no server IP: send a placeholder label
                        // (the Relay transport ignores the address; the engine skips the DNS check).
                        let connect_addr = if self.relay_external {
                            format!("relay:{}", self.relay_station)
                        } else {
                            self.server_input.clone()
                        };
                        let _ = self.cmd_tx.send(Command::Connect(connect_addr, pw));
                        self.save_full_config();
                    }
                    ui.colored_label(Color32::RED, rust_i18n::t!("main_disconnected").to_string());
                }
                if self.audio_error {
                    ui.colored_label(Color32::from_rgb(255, 165, 0), rust_i18n::t!("main_audio_error").to_string());
                }

                // Auto-switch to the
                // Server tab when connect_status transitions into a state
                // that demands user attention (AwaitingTotp, Failed). Without
                // this the user can be on the Radio tab and never see the
                // 2FA prompt or error message until they manually navigate.
                {
                    use sdr_remote_logic::state::ConnectStatus;
                    let current = self.state_rx.borrow().connect_status.clone();
                    let needs_attention = matches!(
                        current,
                        ConnectStatus::AwaitingTotp | ConnectStatus::Failed(_)
                    );
                    let was_attention = matches!(
                        self.last_connect_status,
                        ConnectStatus::AwaitingTotp | ConnectStatus::Failed(_)
                    );
                    if needs_attention && !was_attention {
                        self.active_tab = Tab::Server;
                    }
                    self.last_connect_status = current;
                }
                // Show connect-status
                // error globally in the top bar so users on any tab see it,
                // not just on the Server tab. Avoids the "press Connect on
                // Radio tab -> silent failure" UX gap.
                {
                    use sdr_remote_logic::i18n::{connect_status_text, Lang};
                    use sdr_remote_logic::state::ConnectStatus;
                    let connect_status = self.state_rx.borrow().connect_status.clone();
                    let lang = Lang::from_code(&self.ui_language);
                    // Top-bar headline 16pt bold
                    // so it stands out: it was smaller than the rest of the UI.
                    match &connect_status {
                        ConnectStatus::Failed(_) => {
                            let (headline, _) = connect_status_text(&connect_status, lang, sdr_remote_logic::i18n::Platform::Desktop);
                            ui.label(egui::RichText::new(headline).size(16.0).strong().color(Color32::from_rgb(220, 40, 40)));
                        }
                        ConnectStatus::AwaitingTotp => {
                            let (headline, _) = connect_status_text(&connect_status, lang, sdr_remote_logic::i18n::Platform::Desktop);
                            ui.label(egui::RichText::new(headline).size(16.0).strong().color(Color32::from_rgb(255, 165, 0)));
                        }
                        ConnectStatus::Connecting => {
                            let (headline, _) = connect_status_text(&connect_status, lang, sdr_remote_logic::i18n::Platform::Desktop);
                            ui.label(egui::RichText::new(headline).size(16.0).strong().color(Color32::from_rgb(180, 180, 60)));
                        }
                        _ => {}
                    }
                }
            });
            super::helpers::rule(ui);
          }); // end ui.vertical (rows 1 to 3)
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            if !self.thetis_configured && matches!(self.active_tab, Tab::Radio | Tab::Thetis) {
                self.active_tab = Tab::Devices;
            }
            ui.horizontal(|ui| {
                if self.thetis_configured {
                    ui.selectable_value(&mut self.active_tab, Tab::Radio, rust_i18n::t!("main_tab_radio").to_string());
                    let name = self.radio_software_name();
                    ui.selectable_value(&mut self.active_tab, Tab::Thetis, name);
                }
                ui.selectable_value(&mut self.active_tab, Tab::Server, rust_i18n::t!("main_tab_server").to_string());
                ui.selectable_value(&mut self.active_tab, Tab::Devices, rust_i18n::t!("main_tab_devices").to_string());
                ui.selectable_value(&mut self.active_tab, Tab::Midi, "MIDI");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button(RichText::new(rust_i18n::t!("main_about").to_string()).size(11.0)).clicked() {
                        self.show_about = !self.show_about;
                    }
                    ui.toggle_value(&mut self.show_log, RichText::new(rust_i18n::t!("main_log").to_string()).size(11.0));
                    {
                        // "Arrange" button opens the drag grid to organize open windows.
                        let mut s = self.show_layout_arranger;
                        if ui.toggle_value(&mut s, RichText::new(rust_i18n::t!("main_arrange_btn").to_string()).size(11.0))
                            .on_hover_text(rust_i18n::t!("hover_arrange_windows").to_string())
                            .changed()
                        {
                            self.show_layout_arranger = s;
                            if s {
                                // Start on the monitor where the main window is;
                                // render_layout_arranger handles the per-monitor rows.
                                self.layout_target_monitor = self.detect_monitor_index(ctx);
                            }
                        }
                    }
                    // The "VRX" button that toggled both VRX windows at once used to
                    // sit here, next to Arrange. It is gone: every channel now has its
                    // own `venster` button in its own block, so a control that acts on
                    // two channels from a third place is a second way to do the same
                    // thing - and the one that says least about what it will do.
                    // VRX popouts are derived (model B): no imperative force-close.
                });
            });
            super::helpers::rule(ui);

            if self.active_tab == Tab::Devices {
                self.render_devices_screen(ui);
            } else if self.active_tab == Tab::Thetis {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    self.render_thetis_screen(ui);
                });
            } else if self.active_tab == Tab::Server {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    self.render_server_screen(ui);
                });
            } else if self.active_tab == Tab::Midi {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    self.render_midi_screen(ui);
                });
            } else {
            // Wrap the Radio tab content in a ScrollArea so the panel stays
            // usable when the user expands the Diversity panel (or sets a
            // tall spectrum_total_h) and the total content height exceeds
            // the window. Spectrum height itself is fixed at
            // `self.spectrum_total_h` (set via the H: slider / drag-handle
            // below the waterfall) - without the ScrollArea wrapper any
            // overflow would push content off-screen.
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {

            // The one warning that has to be seen wherever the operator is: a PA
            // that may be amplifying out of reach while the drive went up.
            if self.pa_drive_warning {
                ui.horizontal(|ui| {
                    ui.colored_label(
                        theme::TL_SWR_ALERT_TEXT,
                        RichText::new(rust_i18n::t!("dev_pa_drive_warning").to_string()).size(16.0).strong(),
                    )
                    .on_hover_text(rust_i18n::t!("dev_pa_drive_warning_hover").to_string());
                });
            }

            // VFO A frequency
            super::helpers::rule(ui);
            {
                // -- Inline freq display + edit + scroll (via render_frequency_display) --
                // Combines scroll-tuning + inline-edit in one helper.
                let freq_action = self.with_rx_ctx(
                    controls::RxChannel::Rx1,
                    controls::UiDensity::Basic,
                    controls::UiSurface::MainTab,
                    |ctx| {
                        controls::render_frequency_display(ui, ctx).map(|a| match a {
                            controls::FrequencyDisplayAction::Submit { hz } => {
                                let intent = controls::UiIntent::InlineFreqEdit {
                                    channel: controls::RxChannel::Rx1,
                                    hz,
                                };
                                let dispatched = ctx.dispatch(intent, Command::SetFrequency(hz));
                                (hz, dispatched)
                            }
                            controls::FrequencyDisplayAction::ScrollTune { delta_hz } => {
                                let new_freq = (ctx.rx_state.frequency_hz as i64 + delta_hz).max(0) as u64;
                                let intent = controls::UiIntent::TuneByDelta {
                                    channel: controls::RxChannel::Rx1,
                                    delta_hz,
                                };
                                let dispatched = ctx.dispatch(intent, Command::SetFrequency(new_freq));
                                (new_freq, dispatched)
                            }
                        })
                    },
                );
                if let Some((new_freq, true)) = freq_action {
                    self.set_pending_freq_a(new_freq);
                }

                // S-meter / TX power / other TX
                smeter_bar(ui, self.smeter, self.smeter_peak, self.smeter_tx, self.other_tx, self.thetis_swr_x100);

                // RX1's own volume. The core transceiver has to be complete in the
                // main window, so it can be set without
                // opening the RX1 window - and the master above stays master.
                ui.horizontal(|ui| {
                    ui.label("VFO A:");
                    let slider = egui::Slider::new(&mut self.vfo_a_volume, 0.001..=1.0)
                        .logarithmic(true)
                        .custom_formatter(|v, _| super::radio_state::volume_text(v));
                    let resp = ui.add(slider)
                        .on_hover_text(rust_i18n::t!("main_hover_set_mix_volume").to_string());
                    let scrolled = helpers::slider_wheel(ui, &resp, &mut self.vfo_a_volume, 0.001..=1.0, 0.02);
                    if resp.changed() || scrolled {
                        let _ = self.cmd_tx.send(Command::SetVfoAVolume(self.vfo_a_volume));
                        self.save_full_config();
                    }
                });

                // -- Frequency step buttons (via controls::render_freq_step_controls) --
                // ± buttons here in Tab::Radio had no connected-guard
                // (raw `ui.button(...)`).
                let step_action = self.with_rx_ctx(
                    controls::RxChannel::Rx1,
                    controls::UiDensity::Basic,
                    controls::UiSurface::MainTab,
                    |ctx| {
                        controls::render_freq_step_controls(ui, ctx).map(|step| {
                            let delta = step.delta_hz(ctx.rx_state.freq_step_index);
                            let new_freq = (ctx.rx_state.frequency_hz as i64 + delta).max(0) as u64;
                            let intent = controls::UiIntent::TuneByDelta {
                                channel: controls::RxChannel::Rx1,
                                delta_hz: delta,
                            };
                            let dispatched = ctx.dispatch(intent, Command::SetFrequency(new_freq));
                            (new_freq, dispatched)
                        })
                    },
                );
                if let Some((new_freq, true)) = step_action {
                    self.set_pending_freq_a(new_freq);
                }

                // Scroll-wheel tuning is in render_frequency_display above;
                // the Basic-density helper gates itself on !spectrum_enabled.
            }

            // RX1 spectrum display. The spectrum TOGGLE (subscription) is now in the
            // uniform capability row at the top; here only the
            // pop-out/pop-in choice (display) + the inline spectrum.
            {
                if self.spectrum_enabled {
                    ui.horizontal(|ui| {
                        let popout_label = if self.spectrum_popout { "Spectrum: Pop-in" } else { "Spectrum: Pop-out" };
                        if ui.button(popout_label).clicked() {
                            self.spectrum_popout = !self.spectrum_popout;
                            // Persist the inline/popout choice (present). Without this the
                            // toggle is lost on restart and RX1 falls back to inline even
                            // though the user last chose popout.
                            self.save_full_config();
                            // RX2 spectrum has its own toggle + pop-out.
                        }
                    });
                }

                if self.spectrum_enabled && self.can_rx1() && !self.spectrum_bins.is_empty() && !self.spectrum_popout {
                    self.render_spectrum_content(ui, ctx, 300.0, false);
                }
            }

            // Mode buttons (via controls::render_mode_selector - Basic density = 4 modes)
            // Tab::Radio mode-block previously had `ui.add(btn)` without a
            // connected-guard.
            // Until the transmission is really over - the tail and someone else's
            // included: the server drops a mode change for as long as it transmits.
            let ptt_active = self.thetis_mode_locked();
            let mode_action = self.with_rx_ctx(
                controls::RxChannel::Rx1,
                controls::UiDensity::Basic,
                controls::UiSurface::MainTab,
                |ctx| {
                    ui.add_enabled_ui(!ptt_active, |ui| controls::render_mode_selector(ui, ctx)).inner.map(|c| {
                        let intent = controls::UiIntent::SelectMode {
                            channel: controls::RxChannel::Rx1,
                            mode: c.mode,
                        };
                        let dispatched = ctx.dispatch(intent, Command::SetMode(c.mode));
                        (c, dispatched)
                    })
                },
            );
            if let Some((click, true)) = mode_action {
                self.mode_taken_here(false, click.mode);
            }

            // Filter bandwidth control
            ui.horizontal(|ui| {
                if let Some((low, high)) = filter_width_buttons(ui, self.mode, self.filter_low_hz, self.filter_high_hz) {
                    let _ = self.cmd_tx.send(Command::SetControl(ControlId::FilterLow, low as i16 as u16));
                    let _ = self.cmd_tx.send(Command::SetControl(ControlId::FilterHigh, high as i16 as u16));
                    self.filter_low_hz = low;
                    self.filter_high_hz = high;
                    self.filter_changed_at = Some(Instant::now());
                }
            });

            // Memory buttons
            ui.horizontal(|ui| {
                for i in 0..NUM_MEMORIES {
                    let label = if let Some(hz) = self.memories[i].frequency_hz {
                        let band = band_label(hz);
                        if band.is_empty() {
                            format!("M{}", i + 1)
                        } else {
                            band.to_string()
                        }
                    } else {
                        format!("M{}", i + 1)
                    };

                    // Highlight: save mode (orange), current band match (blue), default
                    let is_current_band = self.memories[i].frequency_hz
                        .map(|hz| {
                            let mem_band = band_label(hz);
                            let cur_band = band_label(self.frequency_hz);
                            !mem_band.is_empty() && mem_band == cur_band
                        })
                        .unwrap_or(false);

                    let btn = if self.save_mode {
                        egui::Button::new(RichText::new(&label))
                            .fill(Color32::from_rgb(120, 80, 30))
                    } else if is_current_band {
                        egui::Button::new(RichText::new(&label).strong())
                            .fill(Color32::from_rgb(100, 160, 230))
                    } else {
                        egui::Button::new(&label)
                    };

                    if ui.add(btn).clicked() {
                        if self.save_mode {
                            if self.frequency_hz > 0 {
                                self.memories[i] = Memory {
                                    frequency_hz: Some(self.frequency_hz),
                                    mode: Some(self.mode),
                                };
                                self.save_full_config();
                            }
                            self.save_mode = false;
                        } else {
                            self.recall_memory(i);
                        }
                    }
                }

                let save_btn = if self.save_mode {
                    egui::Button::new(RichText::new(rust_i18n::t!("main_save").to_string()).strong())
                        .fill(Color32::from_rgb(150, 60, 30))
                } else {
                    egui::Button::new(rust_i18n::t!("main_save").to_string())
                };
                if ui.add(save_btn).clicked() {
                    self.save_mode = !self.save_mode;
                }
            });


            ui.horizontal(|ui| {
                // NR cycle: the steps of the radio software
                let nr_label = sdr_remote_logic::nr_steps::button_text(self.nr_level, self.radio_is_hpsdr_rs);
                let nr_btn = if self.nr_level > 0 {
                    egui::Button::new(RichText::new(nr_label).strong())
                        .fill(Color32::from_rgb(100, 160, 230))
                } else {
                    egui::Button::new(nr_label)
                };
                if ui.add(nr_btn).on_hover_text(rust_i18n::t!("main_hover_nr").to_string()).clicked() {
                    let new_val = sdr_remote_logic::nr_steps::next(self.nr_level, self.radio_is_hpsdr_rs);
                    let _ = self.cmd_tx.send(Command::SetControl(ControlId::NoiseReduction, new_val as u16));
                    self.nr_level = new_val;
                }

                // ANF toggle
                let anf_btn = if self.anf_on {
                    egui::Button::new(RichText::new("ANF").strong())
                        .fill(Color32::from_rgb(100, 160, 230))
                } else {
                    egui::Button::new("ANF")
                };
                if ui.add(anf_btn).on_hover_text(rust_i18n::t!("main_hover_anf").to_string()).clicked() {
                    let new_val = !self.anf_on;
                    let _ = self.cmd_tx.send(Command::SetControl(ControlId::AutoNotchFilter, new_val as u16));
                    self.anf_on = new_val;
                }

                // Mic AGC toggle
                let agc_btn = if self.agc_enabled {
                    egui::Button::new(RichText::new("Mic AGC").strong())
                        .fill(Color32::from_rgb(100, 160, 230))
                } else {
                    egui::Button::new("Mic AGC")
                };
                if ui.add(agc_btn).on_hover_text(rust_i18n::t!("main_hover_mic_agc").to_string()).clicked() {
                    let new_val = !self.agc_enabled;
                    let _ = self.cmd_tx.send(Command::SetAgcEnabled(new_val));
                    self.agc_enabled = new_val;
                    self.save_full_config();
                }

                super::helpers::rule(ui);

                // Drive level slider (inline)
                ui.label(rust_i18n::t!("main_drive_label").to_string());
                let mut drive_f32 = self.drive_level as f32;
                let slider = egui::Slider::new(&mut drive_f32, 0.0..=100.0)
                    .custom_formatter(|v, _| format!("{:.0}%", v));
                let resp = ui.add(slider);
                let scrolled = helpers::slider_wheel(ui, &resp, &mut drive_f32, 0.0..=100.0, 2.0);
                if resp.changed() || scrolled {
                    let new_val = drive_f32.round() as u8;
                    if new_val != self.drive_level {
                        let _ = self.cmd_tx.send(Command::SetControl(ControlId::DriveLevel, new_val as u16));
                        self.drive_level = new_val;
                    }
                }
            });

            // Diversity: two receivers phased into one. On a radio with a single
            // receiver there is nothing to combine, so the section goes rather
            // than sit there doing nothing - the same signal that already hides
            // RX2 and VRX2 everywhere (the server's SINGLE_RECEIVER flag).
            if self.rx2_present {
                super::helpers::rule(ui);
                self.folds_open = helpers::settings_group(
                    ui,
                    self.folds_open,
                    config::Fold::Diversity,
                    RichText::new(rust_i18n::t!("main_diversity").to_string()).strong().size(14.0),
                    |ui| {
                        ui.indent("diversity_body", |ui| {
                            self.render_diversity(ui);
                        });
                    },
                );
            }

            }); // end of Radio-tab ScrollArea
            } // end of Radio tab
        });

        // Pop-out viewports: joined or separate. Both gates intentionally
        // omit a bins/connected check so the popout opens at its saved
        // geometry from the very first frame - same UX as the Yaesu popout.
        // The popout's content gates internally on bin-availability and
        // shows a "Waiting for ..." placeholder pre-connect.
        // RX2: the window is DERIVED - want (rx2_spectrum_enabled)
        // AND can_rx2 (Thetis DDC + a second receiver present). Replaces the imperative
        // toggle sync (was `rx2_popout = rx2_spectrum_enabled`) and the force-close gate.
        self.rx2_popout = self.rx2_spectrum_enabled && self.can_rx2();
        // RX1: shown(RX1) = want (spectrum_enabled) && can_rx1
        // (thetis_configured); `spectrum_popout` is the *present* choice (popout vs
        // inline), not the open flag. Gating on can_rx1 also fixes the latent
        // empty-RX1-window case in a Yaesu-only setup.
        let (show_rx1_popout, show_rx2_popout) = self.rx_popouts_shown();
        let joined_active = self.rx_popouts_joined();

        // Reset init_applied when a window is NOT shown as its own viewport -
        // either closed, OR absorbed into the joined window - so reopening it
        // (after a snap, or when leaving joined mode) re-applies the saved
        // position/size, like VRX/Yaesu. Without the `|| joined_active` guard the
        // separate RX1/RX2 windows kept init_applied=true through joined mode and
        // reopened at the default/joined position after a join -> split toggle.
        if !show_rx1_popout || joined_active { self.spectrum_popout_init_applied = false; }
        if !show_rx2_popout || joined_active { self.rx2_popout_init_applied = false; }
        // Symmetric: reset the joined flag whenever the joined window is not shown,
        // so a split -> join toggle re-applies the saved joined geometry too.
        if !joined_active { self.popout_joined_init_applied = false; }

        if joined_active {
            // Joined mode: single combined window with RX1 on top, RX2 below.
            // Shared show_popout lifecycle; reuses the RX1-solo ViewportId.
            self.render_joined_popout(ctx);
        } else {
            // Separate mode: individual windows
            if show_rx1_popout {
                self.render_rx1_popout(ctx);
            }

            if show_rx2_popout {
                self.render_rx2_popout(ctx);
            }
        }

        self.radio_windows_and_ptt(ctx);
        self.sync_midi_leds();

        // Handle spectrum interaction keys (fallback for main-window spectrum;
        // popout viewports handle their own keys inside the viewport closure)
        self.handle_rx2_spectrum_keys(ctx);
        self.handle_rx1_spectrum_keys(ctx);

        // A VRX follows a moved DDC centre (one rule for both, `ui/vrx.rs`).
        self.vrx_follow_ddc_centre(VrxChannel::Vrx1);
        self.vrx_follow_ddc_centre(VrxChannel::Vrx2);

        // Detached VRX windows: VRX1 (on RX1+VFO-A) and VRX2 (on RX2+VFO-B) each in
        // their own viewport, independently placeable. Closing (X/button/spec-chip-off)
        // resets init_applied so the saved position is re-applied on reopen.
        //
        // VRX: the window is DERIVED, not stored - want (the
        // high-res spectrum the user asked for) AND can_vrx (Thetis DDC available).
        // This single line replaces the hardcoded-false init, the imperative toggle
        // sync, and the two `!thetis_configured` force-close branches: the window
        // opens on frame 1 iff want && can, and closes when either drops.
        let vrx_can = self.can_vrx();
        self.vrx1_popout = self.vrx1_high_res_spectrum && vrx_can;
        self.vrx2_popout = self.vrx2_high_res_spectrum && vrx_can;
        if !self.vrx1_popout { self.vrx_popout_init_applied = false; }
        if !self.vrx2_popout { self.vrx2_popout_init_applied = false; }
        if self.vrx1_popout { self.render_vrx_popout(ctx, VrxChannel::Vrx1); }
        if self.vrx2_popout { self.render_vrx_popout(ctx, VrxChannel::Vrx2); }

        // "Arrange windows" drag grid (normal egui window in the main viewport).
        self.render_layout_arranger(ctx);

        // About window
        if self.show_about {
            egui::Window::new(rust_i18n::t!("main_about_title").to_string())
                .collapsible(false)
                .resizable(true)
                .default_size([420.0, 500.0])
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        ui.vertical_centered(|ui| {
                            ui.label(RichText::new("ThetisLink").size(22.0).strong());
                            ui.label(RichText::new(format!("v{}", sdr_remote_core::version_string())).size(14.0));
                            // The sign of the developer mode (build 295), where a
                            // screenshot of the version would show it.
                            if sdr_remote_core::dev_mode::is_on() {
                                ui.label(RichText::new("DEV").color(super::developer_mode::DEV_COLOUR).strong());
                            }
                            ui.add_space(4.0);
                            ui.label(rust_i18n::t!("main_about_tagline").to_string());
                        });
                        ui.add_space(8.0);
                        super::helpers::rule(ui);

                        ui.label(RichText::new(rust_i18n::t!("main_about_author").to_string()).size(13.0).strong());
                        ui.label("Chiron van der Burgt, PA3GHM");

                        ui.add_space(6.0);
                        ui.label(RichText::new(rust_i18n::t!("main_about_special_thanks").to_string()).size(13.0).strong());
                        ui.label("Richie (ramdor): Thetis SDR development, TCI protocol extensions");

                        ui.add_space(6.0);
                        ui.label(RichText::new(rust_i18n::t!("main_about_protocols").to_string()).size(13.0).strong());
                        ui.label("TCI: Expert Electronics / Thetis");
                        ui.label("DX Spider: DX cluster telnet protocol");
                        ui.label("WebSDR (PA3FWM) / KiwiSDR: CatSync targets (Windows, macOS)");
                        ui.label("ThetisLink Relay: self-hosted WebSocket + UDP relay (internet remote)");
                        ui.label("ThetisLink Chat: optional service beside a relay (chat + problem reports)");

                        ui.add_space(6.0);
                        ui.label(RichText::new(rust_i18n::t!("main_about_hardware").to_string()).size(13.0).strong());
                        egui::Grid::new("hw_grid").num_columns(2).spacing([12.0, 2.0]).show(ui, |ui| {
                            for (dev, iface) in [
                                ("Any radio Thetis drives", "TCI (via Thetis)"),
                                ("Yaesu FT-991A", "Serial CAT + USB Audio"),
                                ("Yaesu FTX-1", "Serial CAT + USB Audio"),
                                ("RF2K-S PA", "HTTP API"),
                                ("SPE Expert 1.3K-FA", "Serial"),
                                ("StockCorner JC-4s / JC-3s Tuner", "MCP2221A USB-HID"),
                                ("UltraBeam RCU-06", "Serial"),
                                ("Amplitec 6/2", "Serial"),
                                ("EA7HG Visual Rotor", "UDP"),
                                ("Yaesu G-1000DXC Rotor", "MCP2221A USB-HID"),
                                ("PstRotator (any supported rotor)", "XML over UDP"),
                                ("Morse paddle / straight key", "MCP2221A USB-HID (desktop)"),
                                ("YPC21 / PTT-Z01 PTT button", "BLE (desktop + Android)"),
                                ("ZL-01 shutter button", "Bluetooth touch device (Android)"),
                            ] {
                                ui.label(dev);
                                ui.label(RichText::new(iface).color(Color32::GRAY));
                                ui.end_row();
                            }
                        });

                        ui.add_space(6.0);
                        ui.label(RichText::new(rust_i18n::t!("main_about_libraries").to_string()).size(13.0).strong());
                        let libs = [
                            ("tokio", "Async runtime"),
                            ("eframe / egui", "Desktop GUI"),
                            ("cpal", "Audio I/O"),
                            ("audiopus", "Opus codec"),
                            ("rubato", "Resampling"),
                            ("rustfft", "FFT spectrum"),
                            ("ringbuf", "Lock-free buffers"),
                            ("tokio-tungstenite", "TCI WebSocket, relay sign-in (wss)"),
                            ("serialport", "Yaesu CAT"),
                            ("mcp2221-hal", "MCP2221A USB-HID (tuners, rotor)"),
                            ("quinn", "QUIC connection"),
                            ("rustls", "TLS 1.3 under QUIC and for wss"),
                            ("midir", "MIDI controller"),
                            ("wry", "WebView (CatSync, Windows)"),
                        ];
                        egui::Grid::new("lib_grid").num_columns(2).spacing([12.0, 1.0]).show(ui, |ui| {
                            for (lib, purpose) in libs {
                                ui.label(RichText::new(lib).size(11.0));
                                ui.label(RichText::new(purpose).size(11.0).color(Color32::GRAY));
                                ui.end_row();
                            }
                        });

                        ui.add_space(6.0);
                        ui.label(RichText::new(rust_i18n::t!("main_about_license").to_string()).size(13.0).strong());
                        ui.label("GPL-2.0-or-later (see LICENSE)");
                        ui.label("Copyright © 2025-2026 Chiron van der Burgt");
                        ui.horizontal(|ui| {
                            ui.label(rust_i18n::t!("main_source_label").to_string());
                            ui.hyperlink("https://github.com/cjenschede/ThetisLink");
                        });
                        ui.label("Based on the Thetis SDR lineage (see ATTRIBUTION.md)");
                        ui.label("Third-party licenses & SBOM: see NOTICE.md, THIRD-PARTY-LICENSES.html");

                        ui.add_space(12.0);
                        ui.vertical_centered(|ui| {
                            if ui.button(rust_i18n::t!("main_close").to_string()).clicked() {
                                self.show_about = false;
                            }
                        });
                    });
                });
        }

        // Log panel (collapsible, bottom of window)
        egui::TopBottomPanel::bottom("log_panel").show_separator_line(false).show_animated(ctx, self.show_log, |ui| {
            // The panel's edge, as `rule` (its own border line is off).
            super::helpers::rule(ui);
            ui.set_max_height(150.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(rust_i18n::t!("main_log").to_string()).strong().size(11.0));
                if ui.small_button(rust_i18n::t!("main_clear").to_string()).clicked() {
                    if let Ok(mut buf) = self.log_buffer.lock() {
                        buf.clear();
                    }
                }
            });
            super::helpers::rule(ui);
            egui::ScrollArea::vertical()
                .stick_to_bottom(true)
                .max_height(120.0)
                .show(ui, |ui| {
                    if let Ok(buf) = self.log_buffer.lock() {
                        for line in buf.iter() {
                            ui.label(RichText::new(line).monospace().size(9.0).color(Color32::from_rgb(180, 180, 180)));
                        }
                    }
                });
        });

        // Adaptive repaint rate: 30fps when active, 2fps when idle
        let needs_fast_repaint = self.connected
            || self.spectrum_popout
            || self.rx2_popout;
        let repaint_ms = if needs_fast_repaint { 33 } else { 500 };
        ctx.request_repaint_after(std::time::Duration::from_millis(repaint_ms));
    }
}
