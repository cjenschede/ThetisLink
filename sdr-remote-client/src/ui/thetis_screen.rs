// SPDX-License-Identifier: GPL-2.0-or-later
//! `SdrRemoteApp::render_thetis_screen`: the main "Thetis" tab - power toggle, the
//! RX1/RX2 area and the primary radio controls that live on that screen. Extracted
//! verbatim from `ui/screens.rs` - pure relocation, no behaviour change. `pub(super)`
//! keeps it callable from the parent module tree.

use super::*;

/// One press of the Power button, from the button going down on it until it
/// ends. Everything that belongs to one press is here.
#[derive(Clone, Copy)]
pub(super) struct PowerPress {
    start: Instant,
    /// Whether its long hold shuts the program down, decided when the press
    /// starts: a flag that changes mid-press neither starts nor stops it.
    shutdown_taken: bool,
    /// Its long hold sent the shutdown; its release then sends nothing.
    shutdown_sent: bool,
    /// The last frame that drew the button while it was held. A press the
    /// screen did not see throughout (another tab, the link gone, a frame that
    /// hung) ends without sending.
    drawn: Instant,
}

/// Longer than this between two frames that drew the held button, and the
/// press was not seen throughout. While held, every frame asks for the next.
const POWER_PRESS_GAP: std::time::Duration = std::time::Duration::from_millis(500);

impl SdrRemoteApp {
    /// Tell the engine the "Start Thetis automatically" option when it
    /// changes. The engine decides and launches, once per client run, on the
    /// server's first report after connecting (sdr_remote_logic::thetis_autostart),
    /// the same rule as the phone's.
    pub(super) fn sync_thetis_autostart(&mut self) {
        if self.thetis_autostart_sent != Some(self.thetis_autostart) {
            let _ = self.cmd_tx.send(Command::SetThetisAutostart(self.thetis_autostart));
            self.thetis_autostart_sent = Some(self.thetis_autostart);
        }
    }

    /// One press of the TUNE button, or of the MIDI key. The machine
    /// (`sdr_remote_logic::tune_button`) does the PA bypass and its waits.
    pub(super) fn toggle_thetis_tune(&mut self) {
        use sdr_remote_logic::tune_button::{Pa, Server};
        let state = self.state_rx.borrow().clone();
        let acts = self.thetis_tune_button.press(Instant::now(), Server::of(&state), Pa::of(&state));
        self.run_thetis_tune_actions(acts);
    }

    /// The button follows the server, and the waits of the PA run out. Every
    /// frame, from `sync_state`, so they also run off the Thetis screen.
    pub(super) fn tick_thetis_tune(&mut self, state: &sdr_remote_logic::state::RadioState) {
        use sdr_remote_logic::tune_button::{Pa, Server};
        let acts = self.thetis_tune_button.tick(Instant::now(), Server::of(state), Pa::of(state));
        self.run_thetis_tune_actions(acts);
    }

    fn run_thetis_tune_actions(&self, acts: Vec<sdr_remote_logic::tune_button::Action>) {
        use sdr_remote_logic::tune_button::Action;
        for a in acts {
            let _ = self.cmd_tx.send(match a {
                Action::Tune(on) => Command::ThetisTune(on),
                Action::Rf2kOperate(on) => Command::Rf2kOperate(on),
                Action::SpeToggle => Command::SpeOperate,
            });
        }
    }

    /// The AGC gain slider of one receiver. Its field and its control come from
    /// `rx2` on one line, so a slider cannot show one receiver and set the other;
    /// the send stamps `tci_control_changed_at` like `tci_set!`, so the screen
    /// keeps its own value until the server's echo.
    fn agc_gain_slider(&mut self, ui: &mut egui::Ui, rx2: bool) {
        use sdr_remote_core::protocol::ControlId as CId;
        let range = sdr_remote_core::agc_gain_range(self.server_signed_agc_gain);
        let (field, id) = if rx2 { (&mut self.rx2_agc_gain, CId::Rx2AgcGain) } else { (&mut self.agc_gain, CId::AgcGain) };
        let mut gain = *field as f32;
        let slider = egui::Slider::new(&mut gain, range.clone()).custom_formatter(|v, _| format!("{:.0}", v));
        let resp = ui.add_sized([120.0, 16.0], slider);
        let scrolled = super::helpers::slider_wheel(ui, &resp, &mut gain, range, 2.0);
        if resp.changed() || scrolled {
            *field = gain as i16;
            let _ = self.cmd_tx.send(Command::SetControl(id, *field as u16));
            self.tci_control_changed_at = Some(Instant::now());
        }
    }

    pub(super) fn render_thetis_screen(&mut self, ui: &mut egui::Ui) {
        // What the radio software behind the server takes (one source for
        // both clients); the rest is greyed out with a word why.
        use sdr_remote_logic::radio_software::{takes, RadioControl};
        let hpsdr = self.radio_is_hpsdr_rs;
        let not_taken = rust_i18n::t!("screen_not_in_hpsdr").to_string();
        // A press ends here, and neither its release nor its long hold may
        // still send, when it began before the button went grey (the flag
        // comes with the first heartbeat after connecting; today both programs
        // take Power, the gate stays for one that does not), or when the
        // screen was not drawn throughout it: a hold left frozen on another
        // tab must not shut down or switch when the screen comes back.
        if let Some(press) = self.power_press {
            if !takes(hpsdr, RadioControl::Power) || press.drawn.elapsed() > POWER_PRESS_GAP {
                self.power_press = None;
            }
        }

        // Power toggle: click = on/off, long press (2 s) = shutdown (`shutdown_ex`).
        // Where the press began with software that does not take the shutdown,
        // a hold shows nothing and its release is a plain press.
        const SHUTDOWN_HOLD_SECS: f32 = 2.0;
        let hold_progress = self.power_press
            .filter(|press| press.shutdown_taken)
            .map(|press| press.start.elapsed().as_secs_f32() / SHUTDOWN_HOLD_SECS)
            .unwrap_or(0.0);
        let shutting_down = hold_progress >= 1.0;

        if let Some(press) = self.power_press.as_mut().filter(|_| shutting_down) {
            if !press.shutdown_sent {
                press.shutdown_sent = true;
                let _ = self.cmd_tx.send(Command::SetControl(ControlId::PowerOnOff, 2));
            }
        }

        let (power_color, power_label) = if shutting_down {
            (Color32::from_rgb(200, 0, 0), rust_i18n::t!("screen_shutdown").to_string())
        } else if hold_progress > 0.0 {
            let r = if self.power_on { (0.0 + 200.0 * hold_progress) as u8 } else { 150 };
            let g = if self.power_on { (150.0 * (1.0 - hold_progress)) as u8 } else { 0 };
            (Color32::from_rgb(r, g, 0), rust_i18n::t!("screen_hold").to_string())
        } else if self.thetis_starting {
            (Color32::from_rgb(180, 130, 0), rust_i18n::t!("screen_starting").to_string())
        } else if self.power_on {
            (Color32::from_rgb(0, 150, 0), rust_i18n::t!("screen_power_on").to_string())
        } else {
            (Color32::from_rgb(150, 0, 0), rust_i18n::t!("screen_power_off").to_string())
        };

        ui.horizontal(|ui| {
            let btn = egui::Button::new(
                RichText::new(power_label).color(Color32::WHITE),
            ).fill(power_color).min_size(egui::vec2(90.0, 0.0));
            let power_taken = takes(hpsdr, RadioControl::Power);
            let response = ui.add_enabled(power_taken, btn).on_disabled_hover_text(&not_taken);

            let pointer_held_on_btn = power_taken && super::helpers::primary_down_on(ui, &response);
            let went_down = ui.input(|i| i.pointer.primary_pressed());

            if pointer_held_on_btn {
                let now = Instant::now();
                match &mut self.power_press {
                    Some(press) => press.drawn = now,
                    // A press starts only in the frame the button goes down on
                    // it. One that ended while the button stayed down (slid
                    // off, or not seen throughout) does not start again by
                    // itself: back on the button and released, it sends nothing.
                    None if went_down => {
                        // The software the screen names, which stays while
                        // the link is gone: no shutdown offered to an hpsdr-rs
                        // station whose link dropped.
                        self.power_press = Some(PowerPress {
                            start: now,
                            shutdown_taken: takes(self.radio_name_is_hpsdr_rs, RadioControl::Shutdown),
                            shutdown_sent: false,
                            drawn: now,
                        });
                    }
                    None => {}
                }
                ui.ctx().request_repaint();
            } else if let Some(press) = self.power_press.take() {
                if !press.shutdown_sent && !self.thetis_starting {
                    let new_val = !self.power_on;
                    let _ = self.cmd_tx.send(Command::SetControl(ControlId::PowerOnOff, new_val as u16));
                }
            }

            // Automates exactly what the button above does, once per client run.
            // Named after the software; greyed out where it does not take it.
            let autostart_label = rust_i18n::t!("screen_thetis_autostart", radio = self.radio_software_name()).to_string();
            if ui.add_enabled(
                    // The flag of its text, so text and grey agree.
                    takes(self.radio_name_is_hpsdr_rs, RadioControl::ThetisAutostart),
                    egui::Checkbox::new(&mut self.thetis_autostart, autostart_label),
                )
                .on_hover_text(rust_i18n::t!("screen_thetis_autostart_hover").to_string())
                .on_disabled_hover_text(&not_taken)
                .changed()
            {
                crate::ui::config::save_thetis_autostart(self.thetis_autostart);
            }
        });

        super::helpers::rule(ui);

        // TX Profile dropdown
        if !self.tx_profiles.is_empty() {
            ui.horizontal(|ui| {
                ui.label(rust_i18n::t!("screen_tx_profile").to_string());
                let current_name = self.tx_profiles.iter()
                    .find(|(idx, _)| *idx == self.tx_profile)
                    .map(|(_, name)| name.as_str())
                    .unwrap_or("?");
                egui::ComboBox::from_id_salt("tx_profile_select")
                    .selected_text(RichText::new(current_name).strong())
                    .width(180.0)
                    .show_ui(ui, |ui| {
                        for (idx, name) in &self.tx_profiles {
                            if ui.selectable_label(*idx == self.tx_profile, name).clicked() {
                                let _ = self.cmd_tx.send(Command::SetControl(ControlId::TxProfile, *idx as u16));
                                self.tx_profile = *idx;
                            }
                        }
                    });
            });
        }

        // TX modulation bandwidth (main-radio TX).
        // "Volg RX" mirrors the RX filter 1:1; otherwise set low/high directly.
        super::helpers::rule(ui);
        ui.label(RichText::new(rust_i18n::t!("screen_tx_modulation_bandwidth").to_string()).strong());
        if !self.tx_filter_supported {
            ui.label(RichText::new(rust_i18n::t!("screen_tx_filter_unavailable").to_string()).weak());
        } else {
            if ui.checkbox(&mut self.tx_filter_follow_rx, rust_i18n::t!("screen_follow_rx_bandwidth").to_string()).changed() {
                self.last_tx_follow_sent = None; // force resend when following
                if !self.tx_filter_follow_rx {
                    // Switched to independent -> apply the current manual band now.
                    let _ = self.cmd_tx.send(Command::SetTxFilter(self.tx_filter_low_hz, self.tx_filter_high_hz));
                }
            }
            ui.horizontal(|ui| {
                let editable = !self.tx_filter_follow_rx;
                ui.label(rust_i18n::t!("screen_low").to_string());
                let lo = ui.add_enabled(editable,
                    egui::DragValue::new(&mut self.tx_filter_low_hz).range(0..=8000).suffix(" Hz").speed(10));
                ui.label(rust_i18n::t!("screen_high").to_string());
                let hi = ui.add_enabled(editable,
                    egui::DragValue::new(&mut self.tx_filter_high_hz).range(0..=8000).suffix(" Hz").speed(10));
                if editable && (lo.changed() || hi.changed()) {
                    self.tx_filter_edited_at = Some(Instant::now());
                    self.tx_filter_seeded = None;
                    let _ = self.cmd_tx.send(Command::SetTxFilter(self.tx_filter_low_hz, self.tx_filter_high_hz));
                }
            });
            if self.tx_filter_follow_rx {
                // Show the actual (positive) audio passband that follows RX,
                // clamped to the TX limit: TX audio is 16 kS/s, so modulation
                // tops out at 8 kHz. A wider RX filter cannot be followed.
                let (tlo, thi) = sdr_remote_core::filter_fit::tx_band_from_edges(self.filter_low_hz, self.filter_high_hz);
                let chi = thi.min(8000);
                if thi > 8000 {
                    ui.label(RichText::new(
                        rust_i18n::t!("screen_tx_follows_rx_clamped", lo = tlo, hi = chi).to_string()).weak());
                } else {
                    ui.label(RichText::new(
                        rust_i18n::t!("screen_tx_follows_rx", lo = tlo, hi = chi).to_string()).weak());
                }
            }
        }

        // Thetis TUNE button (with PA bypass + delays): `toggle_thetis_tune`,
        // and its waits in `tick_thetis_tune`.
        ui.horizontal(|ui| {
            let waiting = self.thetis_tune_button.waiting();
            let tuning = self.thetis_tune_button.shown();
            let (tune_color, tune_text) = if tuning {
                (Color32::from_rgb(220, 60, 60), "TUNE ON")
            } else if waiting {
                (Color32::from_rgb(180, 130, 0), "PA STBY...")
            } else {
                (Color32::from_rgb(80, 80, 80), "TUNE")
            };
            let tune_btn = egui::Button::new(
                RichText::new(tune_text).color(Color32::WHITE),
            ).fill(tune_color).min_size(egui::vec2(80.0, 0.0));
            let can_press = {
                let state = self.state_rx.borrow();
                self.thetis_tune_button.can_press(sdr_remote_logic::tune_button::Server::of(&state))
            };
            if ui.add_enabled(can_press, tune_btn).clicked() {
                self.toggle_thetis_tune();
            }

            if tuning {
                ui.label(RichText::new("Carrier ON").color(Color32::from_rgb(255, 100, 100)));
            }
        });

        super::helpers::rule(ui);

        // RX1 Volume slider
        ui.horizontal(|ui| {
            ui.label("RX1 Vol: ");
            let slider = egui::Slider::new(&mut self.rx_volume, 0.0..=1.0)
                .custom_formatter(|v, _| format!("{:.0}%", v * 100.0));
            let resp = ui.add(slider);
            let scrolled = super::helpers::slider_wheel(ui, &resp, &mut self.rx_volume, 0.0..=1.0, 0.02);
            if resp.changed() || scrolled {
                let _ = self.cmd_tx.send(Command::SetRxVolume(self.rx_volume));
                self.save_full_config();
            }
        });

        // RX2 Volume slider
        ui.horizontal(|ui| {
            ui.label("RX2 Vol: ");
            let slider = egui::Slider::new(&mut self.rx2_volume, 0.0..=1.0)
                .custom_formatter(|v, _| format!("{:.0}%", v * 100.0));
            let resp = ui.add(slider);
            let scrolled = super::helpers::slider_wheel(ui, &resp, &mut self.rx2_volume, 0.0..=1.0, 0.02);
            if resp.changed() || scrolled {
                let _ = self.cmd_tx.send(Command::SetRx2Volume(self.rx2_volume));
                self.save_full_config();
            }
        });

        // TX Gain slider
        ui.horizontal(|ui| {
            ui.label("TX Gain: ");
            let (changed, done) = super::helpers::tx_gain_slider(ui, &mut self.tx_gain);
            if changed {
                let _ = self.cmd_tx.send(Command::SetTxGain(self.tx_gain));
            }
            if done {
                self.save_full_config();
            }
        });

        // S-meter source selector - mirrors Thetis Multimeter Sig/Avg/MaxBin
        // choice. Applies to both RX1 and RX2 (one shared display mode).
        ui.horizontal(|ui| {
            ui.label("S-meter:");
            for (val, label, tooltip) in [
                (0u8, "Sig", "WDSP RXA_S_PK: peak-hold with 100ms decay (fast bouncing)"),
                (1u8, "Avg", "WDSP RXA_S_AV: symmetric RMS-avg over linear power (recommended)"),
                (2u8, "MaxBin", "Single highest FFT bin in passband"),
            ] {
                if ui.selectable_label(self.smeter_source == val, label).on_hover_text(tooltip).clicked() {
                    self.smeter_source = val;
                    let _ = self.cmd_tx.send(Command::SetSmeterSource(val));
                    crate::ui::config::save_smeter_source(val);
                }
            }
        });

        super::helpers::rule(ui);

        // --- Thetis PTT mode ---
        ui.horizontal(|ui| {
            ui.label(format!("{} PTT:", self.radio_software_name()));
            if ui.selectable_label(!self.ptt_toggle_mode, rust_i18n::t!("screen_push_to_talk").to_string()).clicked() {
                self.ptt_toggle_mode = false;
                self.save_ptt_config();
            }
            if ui.selectable_label(self.ptt_toggle_mode, rust_i18n::t!("screen_toggle").to_string()).clicked() {
                self.ptt_toggle_mode = true;
                self.save_ptt_config();
            }
        });

        self.render_websdr_controls(ui, CatSyncTarget::Thetis, self.frequency_hz, self.mode);

        // No line here: the RX1 frame below is the boundary, and a line 6 px
        // above its edge drew two.

        // --- TCI controls ---
        use sdr_remote_core::protocol::ControlId as CId;
        macro_rules! tci_set {
            ($self:ident, $id:expr, $val:expr) => {{
                let _ = $self.cmd_tx.send(Command::SetControl($id, $val));
                $self.tci_control_changed_at = Some(Instant::now());
            }};
        }

        // ===== RX1 =====
        sdr_remote_theme::group(ui).show(ui, |ui| {
            ui.label(RichText::new("RX1").strong());

            // Row 1: AGC mode + NB + BIN + APF + Lock
            ui.horizontal(|ui| {
                ui.label("AGC:");
                let agc_labels = ["Off", "Long", "Slow", "Med", "Fast", "Custom"];
                let cur = agc_labels.get(self.agc_mode as usize).unwrap_or(&"?");
                egui::ComboBox::from_id_salt("agc_mode_rx1")
                    .selected_text(*cur)
                    .width(70.0)
                    .show_ui(ui, |ui| {
                        for (i, label) in agc_labels.iter().enumerate() {
                            if ui.selectable_label(self.agc_mode == i as u8, *label).clicked() {
                                self.agc_mode = i as u8;
                                tci_set!(self, CId::AgcMode, i as u16);
                            }
                        }
                    });

                let mut apf = self.apf_enable;
                if ui.add_enabled(takes(hpsdr, RadioControl::Apf), egui::Checkbox::new(&mut apf, "APF"))
                    .on_disabled_hover_text(&not_taken)
                    .changed()
                {
                    self.apf_enable = apf;
                    tci_set!(self, CId::ApfEnable, apf as u16);
                }

                ui.label(rust_i18n::t!("screen_audio_label").to_string());
                egui::ComboBox::from_id_salt("audio_mode_rx1")
                    .width(60.0)
                    .selected_text(match self.audio_mode { 1 => "BIN", 2 => "Split", _ => "Mono" })
                    .show_ui(ui, |ui| {
                        for (val, label) in [(0u16, "Mono"), (1, "BIN"), (2, "Split")] {
                            if ui.selectable_label(self.audio_mode == val, label).clicked() {
                                self.audio_mode = val;
                                let _ = self.cmd_tx.send(Command::SetControl(ControlId::AudioMode, val));
                                // Auto-toggle Thetis BIN mode
                                // Note: engine also toggles BIN off during TX and back on after
                                // (Thetis BIN has a side-effect on TX audio quality)
                                let bin_on = val == 1;
                                if bin_on != self.binaural {
                                    self.binaural = bin_on;
                                    tci_set!(self, CId::Binaural, bin_on as u16);
                                }
                                if !bin_on && self.rx_balance != 0 {
                                    self.rx_balance = 0;
                                    tci_set!(self, CId::RxBalance, 0);
                                }
                            }
                        }
                    });

                if self.binaural {
                    super::helpers::rule(ui);
                    ui.label("Bal:");
                    let mut bal = self.rx_balance as f32;
                    let bal_slider = egui::Slider::new(&mut bal, -40.0..=40.0)
                        .custom_formatter(|v, _| {
                            if v < -1.0 { format!("L{:.0}", -v) }
                            else if v > 1.0 { format!("R{:.0}", v) }
                            else { "C".to_string() }
                        });
                    let resp = ui.add_sized([80.0, 16.0], bal_slider);
                    let scrolled = super::helpers::slider_wheel(ui, &resp, &mut bal, -40.0..=40.0, 1.0);
                    if resp.changed() || scrolled {
                        // Negate: slider visual left (-) -> TCI +40 (which is left audio in Thetis)
                        self.rx_balance = bal as i8;
                        let tci_val = (-self.rx_balance) as i16 as u16;
                        let _ = self.cmd_tx.send(Command::SetControl(CId::RxBalance, tci_val));
                        // Don't use tci_set! macro to avoid overwriting with server echo
                    }
                }
            });

            // AGC gain slider + Auto AGC
            if self.agc_mode != 0 {
                ui.horizontal(|ui| {
                    let mut auto_agc = self.agc_auto_rx1;
                    if ui.add_enabled(
                            takes(hpsdr, RadioControl::AutoAgc),
                            egui::Checkbox::new(&mut auto_agc, rust_i18n::t!("screen_auto").to_string()),
                        )
                        .on_disabled_hover_text(&not_taken)
                        .changed()
                    {
                        self.agc_auto_rx1 = auto_agc;
                        let _ = self.cmd_tx.send(Command::SetControl(CId::AgcAutoRx1, auto_agc as u16));
                    }
                    ui.label(rust_i18n::t!("screen_gain").to_string());
                    self.agc_gain_slider(ui, false);
                });
            }

            // Row 2: RIT + XIT (with ±10 Hz fine tune buttons)
            ui.horizontal(|ui| {
                let mut rit = self.rit_enable;
                if ui.checkbox(&mut rit, "RIT").changed() {
                    self.rit_enable = rit;
                    tci_set!(self, CId::RitEnable, rit as u16);
                }
                if ui.small_button("-10").clicked() {
                    self.rit_offset = (self.rit_offset - 10).max(-9999);
                    tci_set!(self, CId::RitOffset, self.rit_offset as u16);
                }
                let mut rit_hz = self.rit_offset as f32;
                let rit_slider = egui::Slider::new(&mut rit_hz, -9999.0..=9999.0)
                    .step_by(10.0)
                    .suffix(" Hz")
                    .custom_formatter(|v, _| format!("{:+.0}", v));
                let resp = ui.add_sized([120.0, 16.0], rit_slider);
                let scrolled = super::helpers::slider_wheel(ui, &resp, &mut rit_hz, -9999.0..=9999.0, 10.0);
                if resp.changed() || scrolled {
                    self.rit_offset = rit_hz as i16;
                    tci_set!(self, CId::RitOffset, self.rit_offset as u16);
                }
                if ui.small_button("+10").clicked() {
                    self.rit_offset = (self.rit_offset + 10).min(9999);
                    tci_set!(self, CId::RitOffset, self.rit_offset as u16);
                }
                if ui.small_button("0").clicked() {
                    self.rit_offset = 0;
                    tci_set!(self, CId::RitOffset, 0);
                }

                super::helpers::rule(ui);

                let mut xit = self.xit_enable;
                if ui.checkbox(&mut xit, "XIT").changed() {
                    self.xit_enable = xit;
                    tci_set!(self, CId::XitEnable, xit as u16);
                }
                if ui.small_button("-10").clicked() {
                    self.xit_offset = (self.xit_offset - 10).max(-9999);
                    tci_set!(self, CId::XitOffset, self.xit_offset as u16);
                }
                let mut xit_hz = self.xit_offset as f32;
                let xit_slider = egui::Slider::new(&mut xit_hz, -9999.0..=9999.0)
                    .step_by(10.0)
                    .suffix(" Hz")
                    .custom_formatter(|v, _| format!("{:+.0}", v));
                let resp = ui.add_sized([120.0, 16.0], xit_slider);
                let scrolled = super::helpers::slider_wheel(ui, &resp, &mut xit_hz, -9999.0..=9999.0, 10.0);
                if resp.changed() || scrolled {
                    self.xit_offset = xit_hz as i16;
                    tci_set!(self, CId::XitOffset, self.xit_offset as u16);
                }
                if ui.small_button("+10").clicked() {
                    self.xit_offset = (self.xit_offset + 10).min(9999);
                    tci_set!(self, CId::XitOffset, self.xit_offset as u16);
                }
                if ui.small_button("0").clicked() {
                    self.xit_offset = 0;
                    tci_set!(self, CId::XitOffset, 0);
                }
            });

            // Row 3: Squelch + CW speed
            ui.horizontal(|ui| {
                let mut sql = self.sql_enable;
                if ui.checkbox(&mut sql, "SQL").changed() {
                    self.sql_enable = sql;
                    tci_set!(self, CId::SqlEnable, sql as u16);
                }
                let mut sql_val = self.sql_level as f32;
                let sql_top = sdr_remote_core::SQL_LEVEL_MAX as f32;
                let sql_slider = egui::Slider::new(&mut sql_val, 0.0..=sql_top)
                    .custom_formatter(|v, _| format!("{:.0}", v));
                let resp = ui.add_sized([100.0, 16.0], sql_slider);
                let scrolled = super::helpers::slider_wheel(ui, &resp, &mut sql_val, 0.0..=sql_top, 2.0);
                if resp.changed() || scrolled {
                    self.sql_level = sql_val as u8;
                    tci_set!(self, CId::SqlLevel, self.sql_level as u16);
                }

                super::helpers::rule(ui);

                ui.label("CW:");
                let mut cw_spd = self.cw_keyer_speed as f32;
                let cw_slider = egui::Slider::new(&mut cw_spd, 1.0..=60.0)
                    .suffix(" WPM")
                    .custom_formatter(|v, _| format!("{:.0}", v));
                let resp = ui.add_sized([120.0, 16.0], cw_slider);
                let scrolled = super::helpers::slider_wheel(ui, &resp, &mut cw_spd, 1.0..=60.0, 1.0);
                if resp.changed() || scrolled {
                    self.cw_keyer_speed = cw_spd as u8;
                    tci_set!(self, CId::CwKeyerSpeed, self.cw_keyer_speed as u16);
                }
            });

            // Row 4: Tune drive + Mon volume
            ui.horizontal(|ui| {
                ui.label("Tune drv:");
                let mut td = self.tune_drive as f32;
                let td_slider = egui::Slider::new(&mut td, 0.0..=100.0)
                    .suffix("%")
                    .custom_formatter(|v, _| format!("{:.0}", v));
                let resp = ui.add_sized([100.0, 16.0], td_slider);
                let scrolled = super::helpers::slider_wheel(ui, &resp, &mut td, 0.0..=100.0, 2.0);
                if resp.changed() || scrolled {
                    self.tune_drive = td as u8;
                    tci_set!(self, CId::TuneDrive, self.tune_drive as u16);
                }

                super::helpers::rule(ui);

                ui.label("Mon:");
                let mut mv = self.mon_volume as f32;
                let mv_slider = egui::Slider::new(&mut mv, -40.0..=0.0)
                    .suffix(" dB")
                    .custom_formatter(|v, _| format!("{:.0}", v));
                let resp = ui.add_sized([100.0, 16.0], mv_slider);
                let scrolled = super::helpers::slider_wheel(ui, &resp, &mut mv, -40.0..=0.0, 1.0);
                if resp.changed() || scrolled {
                    self.mon_volume = mv as i8;
                    tci_set!(self, CId::MonitorVolume, self.mon_volume as i16 as u16);
                }
            });

            // Row 5: DDC sample rate
            if self.ddc_sample_rate_rx1 > 0 {
                ui.horizontal(|ui| {
                    ui.label("DDC:");
                    let ddc_rates: &[u16] = &[48, 96, 192, 384, 768, 1536];
                    let cur_khz = self.ddc_sample_rate_rx1;
                    let cur_label = format!("{}kHz", cur_khz);
                    egui::ComboBox::from_id_salt("ddc_rate_rx1")
                        .selected_text(&cur_label)
                        .width(90.0)
                        .show_ui(ui, |ui| {
                            for &rate in ddc_rates {
                                let label = format!("{}kHz", rate);
                                if ui.selectable_label(cur_khz == rate, &label).clicked() {
                                    self.ddc_sample_rate_rx1 = rate;
                                    let _ = self.cmd_tx.send(Command::SetControl(CId::DdcSampleRateRx1, rate));
                                }
                            }
                        });
                });
            }
        });

        // ===== RX2 =====
        sdr_remote_theme::group(ui).show(ui, |ui| {
            ui.label(RichText::new("RX2").strong());

            // Row 1: AGC mode + NB + BIN + APF
            ui.horizontal(|ui| {
                ui.label("AGC:");
                let agc_labels = ["Off", "Long", "Slow", "Med", "Fast", "Custom"];
                let cur = agc_labels.get(self.rx2_agc_mode as usize).unwrap_or(&"?");
                egui::ComboBox::from_id_salt("agc_mode_rx2")
                    .selected_text(*cur)
                    .width(70.0)
                    .show_ui(ui, |ui| {
                        for (i, label) in agc_labels.iter().enumerate() {
                            if ui.selectable_label(self.rx2_agc_mode == i as u8, *label).clicked() {
                                self.rx2_agc_mode = i as u8;
                                tci_set!(self, CId::Rx2AgcMode, i as u16);
                            }
                        }
                    });

                let mut apf = self.rx2_apf_enable;
                if ui.add_enabled(takes(hpsdr, RadioControl::Apf), egui::Checkbox::new(&mut apf, "APF"))
                    .on_disabled_hover_text(&not_taken)
                    .changed()
                {
                    self.rx2_apf_enable = apf;
                    tci_set!(self, CId::Rx2ApfEnable, apf as u16);
                }
            });

            // AGC gain slider + Auto AGC
            if self.rx2_agc_mode != 0 {
                ui.horizontal(|ui| {
                    let mut auto_agc = self.agc_auto_rx2;
                    if ui.add_enabled(
                            takes(hpsdr, RadioControl::AutoAgc),
                            egui::Checkbox::new(&mut auto_agc, rust_i18n::t!("screen_auto").to_string()),
                        )
                        .on_disabled_hover_text(&not_taken)
                        .changed()
                    {
                        self.agc_auto_rx2 = auto_agc;
                        let _ = self.cmd_tx.send(Command::SetControl(CId::AgcAutoRx2, auto_agc as u16));
                    }
                    ui.label(rust_i18n::t!("screen_gain").to_string());
                    self.agc_gain_slider(ui, true);
                });
            }

            // Row 2: Squelch
            ui.horizontal(|ui| {
                let mut sql = self.rx2_sql_enable;
                if ui.checkbox(&mut sql, "SQL").changed() {
                    self.rx2_sql_enable = sql;
                    tci_set!(self, CId::Rx2SqlEnable, sql as u16);
                }
                let mut sql_val = self.rx2_sql_level as f32;
                let sql_top = sdr_remote_core::SQL_LEVEL_MAX as f32;
                let sql_slider = egui::Slider::new(&mut sql_val, 0.0..=sql_top)
                    .custom_formatter(|v, _| format!("{:.0}", v));
                let resp = ui.add_sized([100.0, 16.0], sql_slider);
                let scrolled = super::helpers::slider_wheel(ui, &resp, &mut sql_val, 0.0..=sql_top, 2.0);
                if resp.changed() || scrolled {
                    self.rx2_sql_level = sql_val as u8;
                    tci_set!(self, CId::Rx2SqlLevel, self.rx2_sql_level as u16);
                }
            });

            // DDC sample rate
            if self.ddc_sample_rate_rx2 > 0 {
                ui.horizontal(|ui| {
                    ui.label("DDC:");
                    let ddc_rates: &[u16] = &[48, 96, 192, 384, 768, 1536];
                    let cur_khz = self.ddc_sample_rate_rx2;
                    let cur_label = format!("{}kHz", cur_khz);
                    egui::ComboBox::from_id_salt("ddc_rate_rx2")
                        .selected_text(&cur_label)
                        .width(90.0)
                        .show_ui(ui, |ui| {
                            for &rate in ddc_rates {
                                let label = format!("{}kHz", rate);
                                if ui.selectable_label(cur_khz == rate, &label).clicked() {
                                    self.ddc_sample_rate_rx2 = rate;
                                    let _ = self.cmd_tx.send(Command::SetControl(CId::DdcSampleRateRx2, rate));
                                }
                            }
                        });
                });
            }
        });

    }
}
