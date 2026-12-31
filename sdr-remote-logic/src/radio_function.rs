// SPDX-License-Identifier: GPL-2.0-or-later
//! What a radio function does, in one place for every front-end and every control that carries
//! one (MIDI, the control surfaces). A press, a position (0..1) or a number of steps comes in;
//! the function's commands go out. The front-end is a [`RadioHost`]: it holds the state the
//! functions read and write, sends the commands, and does what only it can (its audio switches,
//! its spectrum view, its PTT). Moved unchanged from the desktop app's `run_press`,
//! `run_absolute` and `run_relative`; what each function does is recorded in the client
//! (`radio_function_record.txt`).

use crate::commands::Command;
use crate::radio_names::yaesu_atu_available;
use crate::radio_state::{amplitec_move, amplitec_position, amplitec_round, amplitec_step, tuner_click, ub_next_direction, yaesu_switch_bit, AmplitecMove, RadioView, TunerEdit, TUNER_TURN_REST};
use sdr_remote_core::protocol::ControlId;
use sdr_remote_core::tuner_settings::TunerSetting;
use sdr_remote_core::ultrabeam;
use sdr_remote_surface::RadioFunction;
use std::ops::RangeInclusive;
use std::time::Instant;

/// The tuning steps a panel's or MIDI's step key goes through, in Hz: the same on every front-end.
pub const FREQ_STEPS: &[u64] = &[10, 100, 500, 1_000, 10_000];

/// The tuning step of a click of a tuning knob until the front-end's setting says another, in Hz
/// (`midi_encoder_hz`): the default of the desktop and of the phone.
pub const ENCODER_STEP_HZ: u64 = 100;

/// The tuning steps of a click of a tuning knob the operator chooses from, in Hz: the same list on
/// the desktop and on the phone.
pub const ENCODER_STEPS: [u64; 5] = [1, 10, 100, 500, 1_000];

/// How a step of `ENCODER_STEPS` is written on a button: "1 kHz" from a thousand, else in Hz.
pub fn encoder_step_label(hz: u64) -> String {
    if hz >= 1_000 && hz % 1_000 == 0 {
        format!("{} kHz", hz / 1_000)
    } else {
        format!("{hz} Hz")
    }
}

/// The fields of a front-end the radio functions read and write, a getter and a setter each:
/// one list for the trait here and for each front-end's implementation, which passes its own
/// macro (`with_radio_host_fields!(its_macro)`). A field missing on a front-end does not compile.
#[macro_export]
macro_rules! with_radio_host_fields {
    ($m:ident) => {
        $crate::with_radio_host_fields! { @list [$m] }
    };
    // With what comes before the list (`with_all_radio_fields`).
    (@list [$($m:tt)+] $($pre:tt)*) => {
        $($m)+! {
        $($pre)*
        (agc_enabled, set_agc_enabled): bool,
        (agc_gain, set_agc_gain): i16,
        (agc_mode, set_agc_mode): u8,
        (allow_zoom_below_2x, set_allow_zoom_below_2x): bool,
        (anf_on, set_anf_on): bool,
        (apf_enable, set_apf_enable): bool,
        (connected, set_connected): bool,
        (cw_keyer_speed, set_cw_keyer_speed): u8,
        (drive_level, set_drive_level): u8,
        (filter_changed_at, set_filter_changed_at): Option<Instant>,
        (filter_high_hz, set_filter_high_hz): i32,
        (filter_low_hz, set_filter_low_hz): i32,
        (freq_step_index, set_freq_step_index): usize,
        (frequency_hz, set_frequency_hz): u64,
        (midi_encoder_hz, set_midi_encoder_hz): u64,
        (midi_last_dir_a, set_midi_last_dir_a): i8,
        (midi_last_dir_b, set_midi_last_dir_b): i8,
        (mode, set_mode): u8,
        (mon_volume, set_mon_volume): i8,
        (mute, set_mute): bool,
        (nb_enable, set_nb_enable): bool,
        (nr_level, set_nr_level): u8,
        (power_on, set_power_on): bool,
        (radio_is_hpsdr_rs, set_radio_is_hpsdr_rs): bool,
        (rf2k_active, set_rf2k_active): bool,
        (rf2k_connected, set_rf2k_connected): bool,
        (rf2k_error_state, set_rf2k_error_state): u8,
        (rf2k_operate, set_rf2k_operate): bool,
        (rit_enable, set_rit_enable): bool,
        (rit_offset, set_rit_offset): i16,
        (rotor_connected, set_rotor_connected): bool,
        (rx2_agc_gain, set_rx2_agc_gain): i16,
        (rx2_agc_mode, set_rx2_agc_mode): u8,
        (rx2_anf_on, set_rx2_anf_on): bool,
        (rx2_apf_enable, set_rx2_apf_enable): bool,
        (rx2_filter_changed_at, set_rx2_filter_changed_at): Option<Instant>,
        (rx2_filter_high_hz, set_rx2_filter_high_hz): i32,
        (rx2_filter_low_hz, set_rx2_filter_low_hz): i32,
        (rx2_frequency_hz, set_rx2_frequency_hz): u64,
        (rx2_mode, set_rx2_mode): u8,
        (rx2_nb_level, set_rx2_nb_level): u8,
        (rx2_nr_level, set_rx2_nr_level): u8,
        (rx2_spectrum_pan, set_rx2_spectrum_pan): f32,
        (rx2_spectrum_range_db, set_rx2_spectrum_range_db): f32,
        (rx2_spectrum_ref_db, set_rx2_spectrum_ref_db): f32,
        (rx2_spectrum_zoom, set_rx2_spectrum_zoom): f32,
        (rx2_sql_enable, set_rx2_sql_enable): bool,
        (rx2_sql_level, set_rx2_sql_level): u8,
        (rx2_vfo_lock, set_rx2_vfo_lock): bool,
        (rx2_waterfall_contrast, set_rx2_waterfall_contrast): f32,
        (rx_balance, set_rx_balance): i8,
        (rx_mute, set_rx_mute): bool,
        (rx_volume, set_rx_volume): f32,
        (spe_active, set_spe_active): bool,
        (spe_connected, set_spe_connected): bool,
        (spe_state, set_spe_state): u8,
        (spectrum_pan, set_spectrum_pan): f32,
        (spectrum_range_db, set_spectrum_range_db): f32,
        (spectrum_ref_db, set_spectrum_ref_db): f32,
        (spectrum_zoom, set_spectrum_zoom): f32,
        (sql_enable, set_sql_enable): bool,
        (sql_level, set_sql_level): u8,
        (surface_rotor_target, set_surface_rotor_target): Option<(u16, Instant)>,
        (surface_tune_asked_at, set_surface_tune_asked_at): Option<Instant>,
        (tci_control_changed_at, set_tci_control_changed_at): Option<Instant>,
        (tune_drive, set_tune_drive): u8,
        (tuner_can_tune, set_tuner_can_tune): bool,
        (tuner_connected, set_tuner_connected): bool,
        (ub_chosen, set_ub_chosen): Option<(u16, Instant)>,
        (tuner_state, set_tuner_state): u8,
        (tx_gain, set_tx_gain): f32,
        (ub_connected, set_ub_connected): bool,
        (ub_direction, set_ub_direction): u8,
        (ub_frequency_khz, set_ub_frequency_khz): u16,
        (vfo_a_volume, set_vfo_a_volume): f32,
        (vfo_b_volume, set_vfo_b_volume): f32,
        (vfo_lock, set_vfo_lock): bool,
        (vfo_sync, set_vfo_sync): bool,
        (vrx1_volume, set_vrx1_volume): f32,
        (vrx2_volume, set_vrx2_volume): f32,
        (waterfall_contrast, set_waterfall_contrast): f32,
        (xit_enable, set_xit_enable): bool,
        (xit_offset, set_xit_offset): i16,
        (yaesu2_connected, set_yaesu2_connected): bool,
        (yaesu2_control_changed_at, set_yaesu2_control_changed_at): Option<Instant>,
        (yaesu2_freq_a, set_yaesu2_freq_a): u64,
        (yaesu2_mode, set_yaesu2_mode): u8,
        (yaesu2_power_pending, set_yaesu2_power_pending): Option<u16>,
        (yaesu2_power_pending_at, set_yaesu2_power_pending_at): Option<Instant>,
        (yaesu2_radio_mic_gain, set_yaesu2_radio_mic_gain): u16,
        (yaesu2_rf_gain, set_yaesu2_rf_gain): u16,
        (yaesu2_rf_power, set_yaesu2_rf_power): u16,
        (yaesu2_scan, set_yaesu2_scan): bool,
        (yaesu2_split, set_yaesu2_split): bool,
        (yaesu2_squelch, set_yaesu2_squelch): u16,
        (yaesu2_tuner_state, set_yaesu2_tuner_state): u8,
        (yaesu2_volume, set_yaesu2_volume): f32,
        (yaesu_connected, set_yaesu_connected): bool,
        (yaesu_control_changed_at, set_yaesu_control_changed_at): Option<Instant>,
        (yaesu_freq_a, set_yaesu_freq_a): u64,
        (yaesu_mode, set_yaesu_mode): u8,
        (yaesu_power_pending, set_yaesu_power_pending): Option<u16>,
        (yaesu_power_pending_at, set_yaesu_power_pending_at): Option<Instant>,
        (yaesu_radio_mic_gain, set_yaesu_radio_mic_gain): u16,
        (yaesu_rf_gain, set_yaesu_rf_gain): u16,
        (yaesu_rf_power, set_yaesu_rf_power): u16,
        (yaesu_scan_active, set_yaesu_scan_active): bool,
        (yaesu_split_active, set_yaesu_split_active): bool,
        (yaesu_squelch, set_yaesu_squelch): u16,
        (yaesu_tuner_state, set_yaesu_tuner_state): u8,
        (yaesu_volume, set_yaesu_volume): f32,
        }
    };
}

/// Both lists, [`with_radio_host_fields`] and then [`crate::with_radio_view_fields`], to one macro:
/// for a front-end that keeps every field in one place (`radio_fields`).
#[macro_export]
macro_rules! with_all_radio_fields {
    ($m:ident) => {
        $crate::with_radio_host_fields! { @list [$crate::with_radio_view_fields] @list [$m] }
    };
}

macro_rules! host_fields {
    ($(($get:ident, $set:ident): $t:ty),* $(,)?) => {
        /// A front-end the radio functions run on: what it knows is its [`RadioView`], here is what
        /// sets a field, sends, and what only the front-end can do.
        pub trait RadioHost: RadioView {
            $( fn $set(&mut self, value: $t); )*
            fn set_tuner_choice(&mut self, value: Option<(u8, String)>);
            fn set_surface_amplitec_in_use(&mut self, value: [Option<(u8, u8)>; 2]);
            fn set_surface_tuner_turned_at(&mut self, value: Option<Instant>);
            fn set_surface_ub_element(&mut self, value: u8);
            fn set_tuner_edit(&mut self, value: Option<TunerEdit>);

            /// Sends a command to the engine.
            fn send(&mut self, command: Command);
            /// The MIDI PTT of transmitter `target` (0 the SDR, 1 radio 1, 2 radio 2), down or up:
            /// held, or a toggle, as the front-end's MIDI setting says. Its own PTT block.
            fn midi_ptt(&mut self, target: u8, pressed: bool);
            /// The frequency steps of the step keys, smallest first.
            fn freq_steps(&self) -> &'static [u64];
            /// What band `band` keeps (`band_memory`), and keeping it.
            fn band_memory(&self, band: &str) -> Option<crate::band_memory::BandMemory>;
            fn keep_band_memory(&mut self, band: &str, memory: crate::band_memory::BandMemory);
            /// A band switch is done: what the bands keep is saved now (`band_memory::switch_to`).
            fn band_switched(&mut self);
            fn toggle_rx1_audio(&mut self);
            fn toggle_rx2_audio(&mut self);
            /// VRX `vrx` (1 or 2).
            fn toggle_vrx_audio(&mut self, vrx: u8);
            /// VRX `vrx` (1 or 2) `delta` modes on in the order of its mode buttons (back when
            /// negative), round; nothing while it cannot be set.
            fn vrx_step_mode(&mut self, vrx: u8, delta: i32);
            /// The mode of VRX `vrx` (1 or 2) set as its mode buttons do; numbered as the SDR's
            /// (`sdr_remote_surface::MODES`, SAM 10).
            fn vrx_select_mode(&mut self, vrx: u8, mode: u8);
            /// VRX `vrx` (1 or 2) to the frequency of its receiver, as its Copy VFO button.
            fn vrx_copy_vfo(&mut self, vrx: u8);
            /// VRX `vrx` (1 or 2) one width of its BW row on; nothing at the end of the row.
            fn vrx_step_filter(&mut self, vrx: u8, dir: crate::filter_width::Step);
            /// The spectrum of VRX `vrx` (1 or 2) as its rows have it, and each of them set, inside
            /// the rows' limits.
            fn vrx_view(&self, vrx: u8) -> VrxView;
            fn vrx_set_zoom(&mut self, vrx: u8, zoom: f32);
            fn vrx_set_ref(&mut self, vrx: u8, ref_db: f32);
            fn vrx_set_range(&mut self, vrx: u8, range_db: f32);
            fn toggle_yaesu_audio(&mut self, slot: u8);
            fn toggle_thetis_tune(&mut self);
            fn thetis_mode_locked(&self) -> bool;
            fn ub_track_vfo(&self) -> (u64, &'static str);
            /// The two antennas the RF2K-S toggle key goes between.
            fn rf2k_antenna_pair(&self) -> (u8, u8);
            /// Opens the window of `f` (`Rx1Window` and so on), or closes it.
            fn toggle_window(&mut self, f: RadioFunction);
            /// Starts a recording of the ticked sources, or ends it.
            fn toggle_recording(&mut self);
            /// Plays the last recording, or ends that.
            fn toggle_playback(&mut self);
            fn yaesu_switch(&mut self, slot: u8, bit: u8);
            /// RX1's or RX2's (`rx2`) mode `mode`, as its mode buttons do it: sent, taken here at once,
            /// and the server's mode not taken for a while, so a next step goes on from this one.
            fn select_sdr_mode(&mut self, rx2: bool, mode: u8);
            /// RX1's or RX2's (`rx2`) AGC, as its screen does it (taken here, held).
            fn select_sdr_agc(&mut self, rx2: bool, agc: u8);
            /// Radio `slot`'s mode, taken here at once and held against the poll.
            fn select_yaesu_mode(&mut self, slot: u8, mode: u8);
            /// Radio `slot`'s control `index` (6 the AGC, 7 the pre-amp) to `value`, taken here at once
            /// and held against the poll.
            fn select_yaesu_level(&mut self, slot: u8, index: u8, value: u8);
            fn zoom_range(&self, allow_zoom_below_2x: bool) -> RangeInclusive<f32>;
            fn pan_limit(&self, zoom: f32) -> f32;
            fn ref_db_range(&self) -> RangeInclusive<f32>;
            fn range_db_range(&self) -> RangeInclusive<f32>;
            fn wf_contrast_range(&self) -> RangeInclusive<f32>;
            fn midi_set_zoom(&mut self, rx2: bool, zoom: f32);
            fn midi_set_pan(&mut self, rx2: bool, pan: f32);
            fn midi_set_ref(&mut self, rx2: bool, ref_db: f32);
            fn midi_set_range(&mut self, rx2: bool, range_db: f32);
            fn midi_set_contrast(&mut self, rx2: bool, contrast: f32);
            fn midi_vrx_tune(&mut self, vrx: u8, delta: i8, step_hz: u64);
            fn set_pending_freq_a(&mut self, freq: u64);
            fn set_pending_freq_b(&mut self, freq: u64);
            fn set_pending_yaesu_freq(&mut self, slot: u8, freq: u64);

            /// Shows the next of the Ultrabeam's elements.
            fn ub_next_element(&mut self) {
                if let Some(now) = self.ub_element_shown() {
                    let n = self.ub_elements_mm().len();
                    if let Some(next) = (1..=n).map(|i| (now + i) % n).find(|&i| self.ub_elements_mm()[i] > 0) {
                        self.set_surface_ub_element(next as u8);
                    }
                }
            }

            /// The next tuner that is there, `delta` on in the list and round. Kept with its name: on another
            /// server the same place in the list is another tuner. A value being turned stays with its own.
            /// It moves no antenna, and what tunes stays what it was.
            fn tuner_select(&mut self, delta: i32) {
                let there: Vec<u8> = self.tuners_live().iter().filter(|t| t.connected).map(|t| t.slot).collect();
                if !self.connected() || there.is_empty() || delta == 0 {
                    return;
                }
                let from = self.tuner_chosen().map_or(u8::MAX, |t| t.slot);
                let to = step_in(&there, from, delta);
                self.set_tuner_choice(self.tuners_live().iter().find(|t| t.slot == to).map(|t| (t.slot, t.label.clone())));
            }

            /// A turn on a tuner setting: `tuner_click` a click from the value shown. It goes to the server once
            /// the turning stops (`tuner_turned_send`): the server writes every change to its file.
            fn tuner_turn(&mut self, setting: TunerSetting, clicks: i8) {
                let (Some(slot), Some(from)) = (self.tuner_on_panel().map(|t| t.slot), self.tuner_value_shown(setting)) else { return };
                // A value of another setting, or of a tuner that went meanwhile, is sent before this one.
                if self.tuner_edit().is_some_and(|e| (e.slot, e.setting) != (slot, setting)) {
                    self.tuner_turned_send(true);
                }
                let value = setting.clamp(((from + tuner_click(setting) * clicks as f32) * 100.0).round() / 100.0);
                self.set_tuner_edit(Some(TunerEdit { slot, setting, value, released: None }));
                self.set_surface_tuner_turned_at(Some(Instant::now()));
            }

            /// A slider on the tuner tab at `value`, still held or let go of. One value is being set at a
            /// time: what a control turned and is not sent yet goes first.
            fn tuner_slid(&mut self, slot: u8, setting: TunerSetting, value: f32, held: bool) {
                self.tuner_turned_send(true);
                if held {
                    self.set_tuner_edit(Some(TunerEdit { slot, setting, value, released: None }));
                } else {
                    self.set_tuner(slot, setting, value);
                }
            }

            /// Sends the value a control turned a tuner setting to, once it rested a moment, or at once
            /// with `now`.
            fn tuner_turned_send(&mut self, now: bool) {
                if self.surface_tuner_turned_at().is_some_and(|t| now || t.elapsed() >= TUNER_TURN_REST) {
                    self.set_surface_tuner_turned_at(None);
                    if let Some(e) = self.tuner_edit() {
                        self.set_tuner(e.slot, e.setting, e.value);
                    }
                }
            }

            /// Sends a tuner setting, and shows it until the server's value has come back.
            fn set_tuner(&mut self, slot: u8, setting: TunerSetting, value: f32) {
                self.set_tuner_edit(Some(TunerEdit { slot, setting, value, released: Some(Instant::now()) }));
                self.send(Command::TunerSetting { slot, setting, value });
            }

            /// A step came to `to`: switch to it, or, when the other port has it, send nothing and let
            /// the key say it is in use.
            fn amplitec_step_to(&mut self, a: bool, to: u8) {
                let other = if a { self.amplitec_switch_b() } else { self.amplitec_switch_a() };
                match amplitec_move(to, other) {
                    AmplitecMove::Switch(to) => {
                        self.hold_amplitec_step(a, None);
                        self.send(if a { Command::SetAmplitecSwitchA(to) } else { Command::SetAmplitecSwitchB(to) });
                    }
                    AmplitecMove::InUse(to) => {
                        let own = if a { self.amplitec_switch_a() } else { self.amplitec_switch_b() };
                        self.hold_amplitec_step(a, Some((to, own)));
                    }
                }
            }

            /// Keeps that the step key of port A (`a`) or B stays on a position in use, with where its own
            /// port was, or lets go of it.
            fn hold_amplitec_step(&mut self, a: bool, held: Option<(u8, u8)>) {
                let mut both = self.surface_amplitec_in_use();
                both[usize::from(!a)] = held;
                self.set_surface_amplitec_in_use(both);
            }
        }
    };
}

with_radio_host_fields!(host_fields);

/// Whether `f` would go on from a value the server did not say yet: the last session's or a start
/// value, so the radio would jump, or a switch go the wrong way.
fn nothing_to_go_on_from(h: &impl RadioHost, f: RadioFunction) -> bool {
    !f.acts_without_state() && !h.heard(f)
}

/// A button: `pressed` true on the way down, false on the way up.
pub fn run_press(h: &mut impl RadioHost, action: RadioFunction, pressed: bool) {
    let freq_steps = h.freq_steps();
    match action {
        RadioFunction::Ptt => {
            h.midi_ptt(0, pressed);
        }
        // A key that steps or switches from where it is, or takes a frequency along.
        f if pressed && nothing_to_go_on_from(h, f) => {}
        // A key that goes round a list: one step on (`step_cycle`, as a turning control).
        f if pressed && f.cycles() => step_cycle(h, f, 1, false),
        RadioFunction::BandUp if pressed => {
            crate::band_memory::step(h, false, 1);
        }
        RadioFunction::BandDown if pressed => {
            crate::band_memory::step(h, false, -1);
        }
        RadioFunction::Rx2BandUp if pressed => {
            crate::band_memory::step(h, true, 1);
        }
        RadioFunction::Rx2BandDown if pressed => {
            crate::band_memory::step(h, true, -1);
        }
        RadioFunction::Radio1BandUp if pressed => {
            h.send(Command::SetControl(ControlId::YaesuButton, 5));
        }
        RadioFunction::Radio1BandDown if pressed => {
            h.send(Command::SetControl(ControlId::YaesuButton, 6));
        }
        RadioFunction::Radio2BandUp if pressed => {
            h.send(Command::SetControl(ControlId::Yaesu2Button, 5));
        }
        RadioFunction::Radio2BandDown if pressed => {
            h.send(Command::SetControl(ControlId::Yaesu2Button, 6));
        }
        RadioFunction::AnfToggle if pressed => {
            h.send(Command::SetControl(ControlId::AutoNotchFilter, if h.anf_on() { 0 } else { 1 }));
        }
        // The RX2 switches, as the RX1 ones above and the buttons of the RX2 window.
        RadioFunction::Rx2NbToggle if pressed => {
            let new_nb: u8 = if h.rx2_nb_level() > 0 { 0 } else { 1 };
            h.send(Command::SetControl(ControlId::Rx2NoiseBlanker, new_nb as u16));
            h.set_rx2_nb_level(new_nb);
        }
        RadioFunction::Rx2AnfToggle if pressed => {
            h.send(Command::SetControl(ControlId::Rx2AutoNotchFilter, if h.rx2_anf_on() { 0 } else { 1 }));
        }
        RadioFunction::Rx2ApfToggle if pressed => {
            h.send(Command::SetControl(ControlId::Rx2ApfEnable, if h.rx2_apf_enable() { 0 } else { 1 }));
        }
        RadioFunction::Rx2SqlToggle if pressed => {
            h.send(Command::SetControl(ControlId::Rx2SqlEnable, if h.rx2_sql_enable() { 0 } else { 1 }));
        }
        RadioFunction::Rx2VfoLock if pressed => {
            h.send(Command::SetControl(ControlId::Rx2VfoLock, if h.rx2_vfo_lock() { 0 } else { 1 }));
        }
        RadioFunction::Rx2FilterWiden | RadioFunction::Rx2FilterNarrow if pressed => {
            use crate::filter_width::{step, Step};
            let dir = if matches!(action, RadioFunction::Rx2FilterWiden) { Step::Wider } else { Step::Narrower };
            let (low, high) = h.rx2_filter_edges();
            if let Some((new_low, new_high)) = step(h.rx2_mode(), low, high, dir) {
                h.send(Command::SetControl(ControlId::Rx2FilterLow, new_low as i16 as u16));
                h.send(Command::SetControl(ControlId::Rx2FilterHigh, new_high as i16 as u16));
                h.set_rx2_filter_low_hz(new_low);
                h.set_rx2_filter_high_hz(new_high);
                h.set_rx2_filter_changed_at(Some(Instant::now()));
            }
        }
        RadioFunction::Vrx1CopyVfo | RadioFunction::Vrx2CopyVfo if pressed => h.vrx_copy_vfo(vrx_of(action)),
        RadioFunction::Vrx1FilterWiden | RadioFunction::Vrx2FilterWiden if pressed => h.vrx_step_filter(vrx_of(action), crate::filter_width::Step::Wider),
        RadioFunction::Vrx1FilterNarrow | RadioFunction::Vrx2FilterNarrow if pressed => h.vrx_step_filter(vrx_of(action), crate::filter_width::Step::Narrower),
        // The six audio switches, as their buttons (`vrx.rs`).
        RadioFunction::Rx2Toggle if pressed => h.toggle_rx2_audio(),
        RadioFunction::Rx1Audio if pressed => h.toggle_rx1_audio(),
        RadioFunction::Vrx1Audio if pressed => h.toggle_vrx_audio(1),
        RadioFunction::Vrx2Audio if pressed => h.toggle_vrx_audio(2),
        RadioFunction::Radio1Audio if pressed => h.toggle_yaesu_audio(0),
        RadioFunction::Radio2Audio if pressed => h.toggle_yaesu_audio(1),
        // As the VFO Sync button: connected, and not with a radio software that keeps it.
        RadioFunction::VfoSync
            if pressed
                && h.connected()
                && crate::radio_software::takes(
                    h.radio_is_hpsdr_rs(),
                    crate::radio_software::RadioControl::VfoSync,
                ) =>
        {
            h.set_vfo_sync(!h.vfo_sync());
            h.send(Command::SetVfoSync(h.vfo_sync()));
        }
        RadioFunction::VfoSwap if pressed => {
            h.send(Command::SetControl(ControlId::VfoSwap, 2));
        }
        RadioFunction::PowerToggle if pressed => {
            let val = if h.power_on() { 0 } else { 1 };
            h.send(Command::SetControl(ControlId::PowerOnOff, val));
        }
        RadioFunction::MicAgcToggle if pressed => {
            let new_val = !h.agc_enabled();
            h.send(Command::SetAgcEnabled(new_val));
            h.set_agc_enabled(new_val);
        }
        RadioFunction::FreqStepUp if pressed => {
            if h.freq_step_index() < freq_steps.len() - 1 {
                h.set_freq_step_index(h.freq_step_index() + 1);
            }
        }
        RadioFunction::FreqStepDown if pressed => {
            if h.freq_step_index() > 0 {
                h.set_freq_step_index(h.freq_step_index() - 1);
            }
        }
        // The width buttons' rule (`filter_width::step`, build 245):
        // one step to the next width, on the mode's own side of
        // the carrier. It was +/-50 Hz on both edges, and in USB
        // the low edge crossed the carrier after two presses,
        // a pair the server has refused since build 244.
        RadioFunction::FilterWiden | RadioFunction::FilterNarrow if pressed => {
            use crate::filter_width::{step, Step};
            let dir = if matches!(action, RadioFunction::FilterWiden) { Step::Wider } else { Step::Narrower };
            if let Some((new_low, new_high)) = step(h.mode(), h.filter_low_hz(), h.filter_high_hz(), dir) {
                h.send(Command::SetControl(ControlId::FilterLow, new_low as i16 as u16));
                h.send(Command::SetControl(ControlId::FilterHigh, new_high as i16 as u16));
            }
        }
        // A press of NR, the toggle or the level, goes to the next step round to off, as the
        // desktop's and the app's NR button: every step of the radio software, not only on and off.
        RadioFunction::NrToggle | RadioFunction::NrLevel if pressed => {
            let next = crate::nr_steps::next(h.nr_level(), h.radio_is_hpsdr_rs());
            h.send(Command::SetControl(ControlId::NoiseReduction, next as u16));
            h.set_nr_level(next);
        }
        // RX2 the same way, with its own control (the same encoding).
        RadioFunction::Rx2NrToggle | RadioFunction::Rx2NrLevel if pressed => {
            let next = crate::nr_steps::next(h.rx2_nr_level(), h.radio_is_hpsdr_rs());
            h.send(Command::SetControl(ControlId::Rx2NoiseReduction, next as u16));
            h.set_rx2_nr_level(next);
        }
        // NB on and off, each receiver showing its new state at once as NR does.
        RadioFunction::NbToggle if pressed => {
            let on = !h.nb_enable();
            h.send(Command::SetControl(ControlId::NoiseBlanker, u16::from(on)));
            h.set_nb_enable(on);
        }
        RadioFunction::ApfToggle if pressed => {
            h.send(Command::SetControl(ControlId::ApfEnable, if h.apf_enable() { 0 } else { 1 }));
        }
        RadioFunction::VfoLock if pressed => {
            h.send(Command::SetControl(ControlId::VfoLock, if h.vfo_lock() { 0 } else { 1 }));
        }
        RadioFunction::RitToggle if pressed => {
            h.set_rit_enable(!h.rit_enable());
            h.send(Command::SetControl(ControlId::RitEnable, h.rit_enable() as u16));
        }
        RadioFunction::XitToggle if pressed => {
            h.set_xit_enable(!h.xit_enable());
            h.send(Command::SetControl(ControlId::XitEnable, h.xit_enable() as u16));
        }
        RadioFunction::SqlToggle if pressed => {
            h.send(Command::SetControl(ControlId::SqlEnable, if h.sql_enable() { 0 } else { 1 }));
        }
        RadioFunction::TuneToggle if pressed => {
            // The same press as the button (2.13.3 build 3), PA
            // standby and restore included. Until build 1 it
            // always sent "on"; build 1 made it a toggle that
            // skipped the PA.
            h.toggle_thetis_tune();
        }
        RadioFunction::MuteAll if pressed => {
            h.set_mute(!h.mute());
            h.send(Command::SetControl(ControlId::Mute, h.mute() as u16));
        }
        RadioFunction::Rx1Mute if pressed => {
            h.set_rx_mute(!h.rx_mute());
            h.send(Command::SetControl(ControlId::RxMute, h.rx_mute() as u16));
        }
        // A latch, exactly like RadioFunction::Ptt above. It toggled
        // from `yaesu_tx_active` - the RADIO's state - so with
        // another client transmitting a press meant "switch that
        // off", and after our own press the toggle was inverted
        // for as long as the readback took. The LED is set by
        // drive_yaesu_ptt(), from what actually goes out.
        RadioFunction::YaesuPtt => {
            h.midi_ptt(1, pressed);
        }
        RadioFunction::Radio2Ptt => {
            h.midi_ptt(2, pressed);
        }
        // The tuner as the Tune button in the top bar: abort while it tunes, else tune,
        // also after a failed tune.
        RadioFunction::TunerTune if pressed => {
            if h.tuner_connected() && h.tuner_can_tune() {
                if h.tuner_tuning() {
                    h.send(Command::TunerAbort);
                    h.set_surface_tune_asked_at(None);
                } else {
                    h.send(Command::TunerTune);
                    h.set_surface_tune_asked_at(Some(Instant::now()));
                }
            }
        }
        // The others as their buttons on the devices tab: only when the button there
        // would be enabled.
        RadioFunction::TunerAbort if pressed => {
            if h.tuner_state() == 1 {
                h.send(Command::TunerAbort);
            }
        }
        RadioFunction::SpeTune if pressed => {
            if h.spe_connected() && h.spe_state() == 2 {
                h.send(Command::SpeTune);
            }
        }
        RadioFunction::Rf2kTune if pressed => {
            if h.rf2k_connected() && h.rf2k_operate() {
                h.send(Command::Rf2kTune);
            }
        }
        // The same request as a click on the antenna on the devices tab, and as there only
        // while it may switch: the server decides (an RX-only position only after its block).
        RadioFunction::AmplitecA1
        | RadioFunction::AmplitecA2
        | RadioFunction::AmplitecA3
        | RadioFunction::AmplitecA4
        | RadioFunction::AmplitecA5
        | RadioFunction::AmplitecA6
            if pressed && h.amplitec_port_usable(false) =>
        {
            h.send(Command::SetAmplitecSwitchA(amplitec_position(action)));
        }
        RadioFunction::AmplitecB1
        | RadioFunction::AmplitecB2
        | RadioFunction::AmplitecB3
        | RadioFunction::AmplitecB4
        | RadioFunction::AmplitecB5
        | RadioFunction::AmplitecB6
            if pressed && h.amplitec_port_usable(true) =>
        {
            h.send(Command::SetAmplitecSwitchB(amplitec_position(action)));
        }
        // The rotor: go to the heading chosen with a turning control (or where it points),
        // or stop, as the compass and the stop button on the devices tab, which work only
        // while it is connected.
        RadioFunction::RotorGo if pressed && h.rotor_connected() => {
            h.send(Command::RotorGoTo(h.rotor_heading_x10()));
            h.set_surface_rotor_target(None);
        }
        RadioFunction::RotorStop if pressed && h.rotor_connected() => {
            h.send(Command::RotorStop);
            h.set_surface_rotor_target(None);
        }
        // The Yaesu buttons, as on its panel: the ATU's Tune and on/off under the same conditions
        // as their buttons, A=B, Split and A/B (its mode, AGC and pre-amp go round in `step_cycle`).
        RadioFunction::Radio1AtuTune if pressed => {
            if h.yaesu_connected() && yaesu_atu_available(h.yaesu_freq_a(), h.yaesu_mode()) {
                h.send(Command::SetControl(ControlId::YaesuButton, 3));
            }
        }
        RadioFunction::Radio2AtuTune if pressed => {
            if h.yaesu2_connected() && yaesu_atu_available(h.yaesu2_freq_a(), h.yaesu2_mode()) {
                h.send(Command::SetControl(ControlId::Yaesu2Button, 3));
            }
        }
        RadioFunction::Radio1Atu if pressed => {
            if yaesu_atu_available(h.yaesu_freq_a(), h.yaesu_mode()) {
                let off = h.yaesu_tuner_state() == 1;
                h.send(Command::SetControl(ControlId::YaesuButton, if off { 4 } else { 15 }));
            }
        }
        RadioFunction::Radio2Atu if pressed => {
            if yaesu_atu_available(h.yaesu2_freq_a(), h.yaesu2_mode()) {
                let off = h.yaesu2_tuner_state() == 1;
                h.send(Command::SetControl(ControlId::Yaesu2Button, if off { 4 } else { 15 }));
            }
        }
        RadioFunction::Radio1AEqualsB if pressed => {
            h.send(Command::SetControl(ControlId::YaesuButton, 0));
        }
        RadioFunction::Radio2AEqualsB if pressed => {
            h.send(Command::SetControl(ControlId::Yaesu2Button, 0));
        }
        RadioFunction::Radio1Split if pressed => {
            h.set_yaesu_split_active(!h.yaesu_split_active());
            h.send(Command::SetControl(ControlId::YaesuButton, if h.yaesu_split_active() { 7 } else { 8 }));
        }
        RadioFunction::Radio2Split if pressed => {
            h.set_yaesu2_split(!h.yaesu2_split());
            h.send(Command::SetControl(ControlId::Yaesu2Button, if h.yaesu2_split() { 7 } else { 8 }));
        }
        RadioFunction::Radio1VfoAB if pressed => {
            h.send(Command::SetControl(ControlId::YaesuSelectVfo, 2));
        }
        RadioFunction::Radio2VfoAB if pressed => {
            h.send(Command::SetControl(ControlId::Yaesu2SelectVfo, 2));
        }
        // The Yaesu buttons, as on its panel (`yaesu_panel.rs`), while it is connected.
        f if pressed && yaesu_switch_bit(f).is_some() => {
            let slot = yaesu_slot(f);
            if let Some(bit) = yaesu_switch_bit(f).filter(|b| h.yaesu_connected_slot(slot) && h.yaesu_switch_usable(slot, *b)) {
                h.yaesu_switch(slot, bit);
            }
        }
        RadioFunction::Radio1ClarClear | RadioFunction::Radio2ClarClear if pressed => {
            let slot = yaesu_slot(action);
            if h.yaesu_connected_slot(slot) {
                h.send(Command::SetYaesuControl(slot, 23, 0));
            }
        }
        RadioFunction::Radio1MemUp if pressed && h.yaesu_connected() => {
            h.send(Command::SetControl(ControlId::YaesuButton, 9));
        }
        RadioFunction::Radio1MemDown if pressed && h.yaesu_connected() => {
            h.send(Command::SetControl(ControlId::YaesuButton, 10));
        }
        RadioFunction::Radio2MemUp if pressed && h.yaesu2_connected() => {
            h.send(Command::SetControl(ControlId::Yaesu2Button, 9));
        }
        RadioFunction::Radio2MemDown if pressed && h.yaesu2_connected() => {
            h.send(Command::SetControl(ControlId::Yaesu2Button, 10));
        }
        RadioFunction::Radio1Scan if pressed && h.yaesu_connected() => {
            h.set_yaesu_scan_active(!h.yaesu_scan_active());
            h.send(Command::SetControl(ControlId::YaesuButton, if h.yaesu_scan_active() { 1 } else { 2 }));
        }
        RadioFunction::Radio2Scan if pressed && h.yaesu2_connected() => {
            h.set_yaesu2_scan(!h.yaesu2_scan());
            h.send(Command::SetControl(ControlId::Yaesu2Button, if h.yaesu2_scan() { 1 } else { 2 }));
        }
        RadioFunction::Radio1VfoMem if pressed && h.yaesu_connected() => {
            h.send(Command::SetControl(ControlId::YaesuSelectVfo, 3));
        }
        RadioFunction::Radio2VfoMem if pressed && h.yaesu2_connected() => {
            h.send(Command::SetControl(ControlId::Yaesu2SelectVfo, 3));
        }
        // The PAs, as on the devices tab.
        RadioFunction::SpePowerToggle if pressed => {
            h.send(if !h.spe_connected() || h.spe_state() == 0 { Command::SpePowerOn } else { Command::SpeOff });
        }
        RadioFunction::SpeOperate if pressed && h.spe_connected() => {
            h.send(Command::SpeOperate);
        }
        RadioFunction::SpeDriveUp | RadioFunction::SpeDriveDown
            if pressed && h.spe_connected() && h.spe_state() == 2 && h.spe_active() =>
        {
            h.send(if action == RadioFunction::SpeDriveUp { Command::SpeDriveUp } else { Command::SpeDriveDown });
        }
        RadioFunction::Rf2kOperate if pressed && h.rf2k_connected() => {
            h.send(Command::Rf2kOperate(!h.rf2k_operate()));
        }
        // Only while it has a fault: then to standby, as the red button on the devices tab.
        RadioFunction::Rf2kErrorReset if pressed && h.rf2k_connected() && h.rf2k_error_state() != 0 => {
            h.send(Command::Rf2kErrorReset);
        }
        RadioFunction::Rf2kDriveUp | RadioFunction::Rf2kDriveDown
            if pressed && h.rf2k_connected() && h.rf2k_operate() && h.rf2k_active() =>
        {
            h.send(if action == RadioFunction::Rf2kDriveUp { Command::Rf2kDriveUp } else { Command::Rf2kDriveDown });
        }
        // The Ultrabeam, as on the devices tab: to the frequency of the VFO it follows, and
        // between normal and 180 degrees.
        RadioFunction::UltrabeamSync if pressed && h.ub_connected() => {
            let (track_hz, _) = h.ub_track_vfo();
            let khz = track_hz / 1000;
            if khz <= u16::MAX as u64 && ultrabeam::RANGE_KHZ.contains(&(khz as u16)) {
                h.set_ub_chosen(None);
                h.send(Command::UbSetFrequency(khz as u16, h.ub_direction()));
            }
        }
        // The direction, round normal, 180 degrees and both ways.
        RadioFunction::Ultrabeam180 if pressed && h.ub_connected() => {
            let dir = ub_next_direction(h.ub_direction());
            h.set_ub_chosen(None);
            h.send(Command::UbSetFrequency(h.ub_frequency_khz(), dir));
        }
        // The chosen frequency: only now the motors run. Without a choice that stands nothing.
        RadioFunction::UltrabeamGo if pressed && h.ub_connected() => {
            if let Some(khz) = h.ub_choice() {
                log::info!("Ultrabeam: {khz} kHz confirmed on a control");
                h.send(Command::UbSetFrequency(khz, h.ub_direction()));
            }
            h.set_ub_chosen(None);
        }
        f if pressed && f.ultrabeam_band().is_some() && h.ub_connected() => {
            if let Some((_, khz)) = ultrabeam::BANDS.iter().find(|(name, _)| Some(*name) == f.ultrabeam_band()) {
                h.set_ub_chosen(None);
                h.send(Command::UbSetFrequency(*khz, h.ub_direction()));
            }
        }
        // The lengths are only read when asked for.
        RadioFunction::UltrabeamElements if pressed && h.ub_connected() => {
            h.ub_next_element();
            h.send(Command::UbReadElements);
        }
        f if pressed && f.rf2k_antenna().is_some() && h.rf2k_antenna_usable() => {
            if let Some(c) = f.rf2k_antenna().and_then(rf2k_antenna_command) {
                h.send(c);
            }
        }
        // From the first of the two to the second, from anything else to the first.
        RadioFunction::Rf2kAntToggle if pressed && h.rf2k_antenna_usable() => {
            let (first, second) = h.rf2k_antenna_pair();
            if let Some(c) = rf2k_antenna_command(if h.rf2k_antenna() == first { second } else { first }) {
                h.send(c);
            }
        }
        RadioFunction::Rx1Window
        | RadioFunction::Rx2Window
        | RadioFunction::Vrx1Window
        | RadioFunction::Vrx2Window
        | RadioFunction::Radio1Window
        | RadioFunction::Radio2Window
            if pressed =>
        {
            h.toggle_window(action)
        }
        RadioFunction::Record if pressed => h.toggle_recording(),
        RadioFunction::PlayRecording if pressed => h.toggle_playback(),
        RadioFunction::Rf2kTunerBypass | RadioFunction::Rf2kTunerReset | RadioFunction::Rf2kTunerStore
            if pressed && h.rf2k_tuner_key_usable(action) =>
        {
            let bypass = !h.rf2k_bypassed();
            h.send(match action {
                RadioFunction::Rf2kTunerBypass => Command::Rf2kTunerBypass(bypass),
                RadioFunction::Rf2kTunerReset => Command::Rf2kTunerReset,
                _ => Command::Rf2kTunerStore,
            });
        }
        // One mode, as the mode buttons of the radio and the way a cycling function sets it: the
        // SDR's only while connected and not transmitting (the server drops a mode change then);
        // a Yaesu's while it is connected. Which mode hangs on the one it is in (`mode_set_from`).
        f if pressed && f.mode().is_some() => {
            let radio = f.mode().map_or(0, |m| m.0);
            let now = match radio {
                1 => h.yaesu_mode(),
                2 => h.yaesu2_mode(),
                3 => h.rx2_mode(),
                4 | 5 => h.mode_of_radio(radio),
                _ => h.mode(),
            };
            let Some(mode) = f.mode_set_from(now) else { return };
            match radio {
                1 if h.yaesu_connected() => h.select_yaesu_mode(0, mode),
                2 if h.yaesu2_connected() => h.select_yaesu_mode(1, mode),
                4 | 5 => h.vrx_select_mode(radio - 3, mode),
                0 | 3 if h.connected() && !h.thetis_mode_locked() => h.select_sdr_mode(radio == 3, mode),
                _ => {}
            }
        }
        // An Amplitec port one position further on a press, round all six; the other port's
        // position is said to be in use, and the next press goes on from it.
        RadioFunction::AmplitecAStep | RadioFunction::AmplitecBStep if pressed && h.amplitec_port_usable(action == RadioFunction::AmplitecBStep) => {
            let a = action == RadioFunction::AmplitecAStep;
            let from = h.amplitec_step_from(a);
            if let Some(to) = amplitec_round(from) {
                h.amplitec_step_to(a, to);
            }
        }
        _ => {}
    }
}

/// A position, `frac` 0..1 from bottom to top.
pub fn run_absolute(h: &mut impl RadioHost, action: RadioFunction, frac: f32) {
    // RIT and XIT count in the 128 steps of a MIDI slider (20 Hz each, 64 = 0).
    let value = steps_of_128(frac);
    match action {
        RadioFunction::MasterVolume => {
            h.set_rx_volume(frac);
            h.send(Command::SetRxVolume(frac));
        }
        RadioFunction::VfoAVolume => {
            // Log scale to match UI slider (0.001..=1.0 logarithmic)
            h.set_vfo_a_volume(midi_log_volume(frac));
            h.send(Command::SetVfoAVolume(h.vfo_a_volume()));
        }
        RadioFunction::VfoBVolume => {
            h.set_vfo_b_volume(midi_log_volume(frac));
            h.send(Command::SetVfoBVolume(h.vfo_b_volume()));
        }
        RadioFunction::TxGain => {
            // Over the slider's dB range; all the way down is off.
            h.set_tx_gain(crate::commands::tx_gain_from_fraction(frac));
            h.send(Command::SetTxGain(h.tx_gain()));
        }
        RadioFunction::Drive => {
            let drive = h.linear(action, frac).round() as u8;
            h.set_drive_level(drive);
            h.send(Command::SetControl(ControlId::DriveLevel, drive as u16));
        }
        RadioFunction::SpectrumZoom | RadioFunction::Rx2SpectrumZoom => {
            // Slider: bottom = the lowest zoom the rows allow, top = the
            // highest (logarithmic).
            let zooms = h.zoom_range(h.allow_zoom_below_2x());
            let zoom = zooms.start() * (zooms.end() / zooms.start()).powf(frac);
            h.midi_set_zoom(matches!(action, RadioFunction::Rx2SpectrumZoom), zoom);
        }
        RadioFunction::SpectrumPan | RadioFunction::Rx2SpectrumPan => {
            // Slider: 0 = full left, 64 = centre, 127 = full right, of
            // what the zoom allows.
            let rx2 = matches!(action, RadioFunction::Rx2SpectrumPan);
            let zoom = if rx2 { h.rx2_spectrum_zoom() } else { h.spectrum_zoom() };
            h.midi_set_pan(rx2, (frac * 2.0 - 1.0) * h.pan_limit(zoom));
        }
        RadioFunction::RefLevel | RadioFunction::Rx2RefLevel => {
            // Slider: over the rows' range.
            let r = h.ref_db_range();
            h.midi_set_ref(matches!(action, RadioFunction::Rx2RefLevel), r.start() + frac * (r.end() - r.start()));
        }
        RadioFunction::SpectrumRange | RadioFunction::Rx2SpectrumRange => {
            // Slider: over the rows' range.
            let r = h.range_db_range();
            h.midi_set_range(matches!(action, RadioFunction::Rx2SpectrumRange), r.start() + frac * (r.end() - r.start()));
        }
        RadioFunction::Vrx1SpectrumZoom | RadioFunction::Vrx2SpectrumZoom => {
            // As RX1's: logarithmic over what the rows allow.
            let zooms = h.zoom_range(h.allow_zoom_below_2x());
            h.vrx_set_zoom(vrx_of(action), zooms.start() * (zooms.end() / zooms.start()).powf(frac));
        }
        RadioFunction::Vrx1RefLevel | RadioFunction::Vrx2RefLevel => {
            let r = h.ref_db_range();
            h.vrx_set_ref(vrx_of(action), r.start() + frac * (r.end() - r.start()));
        }
        RadioFunction::Vrx1SpectrumRange | RadioFunction::Vrx2SpectrumRange => {
            let r = h.range_db_range();
            h.vrx_set_range(vrx_of(action), r.start() + frac * (r.end() - r.start()));
        }
        RadioFunction::WaterfallContrast | RadioFunction::Rx2WaterfallContrast => {
            // Slider: over the rows' range.
            let c = h.wf_contrast_range();
            h.midi_set_contrast(matches!(action, RadioFunction::Rx2WaterfallContrast), c.start() + frac * (c.end() - c.start()));
        }
        RadioFunction::AgcGain => {
            // The whole `agc_gain_range`, dB as i16 on the wire
            // (until build 5 cast straight to u16, so the bottom
            // seventh of the knob all landed on 0).
            let gain = h.linear(action, frac).round() as i16;
            h.set_agc_gain(gain);
            let gain = gain as u16;
            h.send(Command::SetControl(ControlId::AgcGain, gain));
        }
        RadioFunction::SqlLevel => {
            let level = h.linear(action, frac).round() as u16;
            h.set_sql_level(level as u8);
            h.send(Command::SetControl(ControlId::SqlLevel, level));
        }
        RadioFunction::Rx2SqlLevel => {
            let level = h.linear(action, frac).round() as u16;
            h.set_rx2_sql_level(level as u8);
            h.send(Command::SetControl(ControlId::Rx2SqlLevel, level));
        }
        RadioFunction::Rx2AgcGain => {
            let gain = h.linear(action, frac).round() as i16;
            h.set_rx2_agc_gain(gain);
            h.send(Command::SetControl(ControlId::Rx2AgcGain, gain as u16));
        }
        RadioFunction::CwSpeed => {
            let wpm = h.linear(action, frac).round() as u16;
            h.set_cw_keyer_speed(wpm as u8);
            h.send(Command::SetControl(ControlId::CwKeyerSpeed, wpm));
        }
        RadioFunction::TuneDrive => {
            let drive = h.linear(action, frac).round() as u16;
            h.set_tune_drive(drive as u8);
            h.send(Command::SetControl(ControlId::TuneDrive, drive));
        }
        RadioFunction::MonVolume => {
            // Slider: 0=-40dB, 127=0dB
            let db = h.linear(action, frac).round() as i16;
            h.set_mon_volume(db as i8);
            h.send(Command::SetControl(ControlId::MonitorVolume, db as u16));
        }
        RadioFunction::RxBalance => {
            // Slider: 0=-40, 64=0, 127=+40
            // The direction of the screen slider (`thetis_screen.rs`): the field holds it, and
            // TCI takes it negated (+40 is left audio in Thetis).
            let bal = h.linear(action, frac).round() as i16;
            h.set_rx_balance(bal as i8);
            h.send(Command::SetControl(ControlId::RxBalance, rx_balance_wire(bal)));
        }
        RadioFunction::RitOffset => {
            // Slider: 0-127 -> ±1270 Hz in 20 Hz steps (center=0)
            let hz = ((value as i16 - 64) * 20).clamp(-RIT_MAX_HZ, RIT_MAX_HZ);
            h.set_rit_offset(hz);
            h.send(Command::SetControl(ControlId::RitOffset, hz as u16));
        }
        RadioFunction::XitOffset => {
            let hz = ((value as i16 - 64) * 20).clamp(-RIT_MAX_HZ, RIT_MAX_HZ);
            h.set_xit_offset(hz);
            h.send(Command::SetControl(ControlId::XitOffset, hz as u16));
        }
        RadioFunction::YaesuVolume => {
            h.set_yaesu_volume(midi_log_volume(frac));
            h.send(Command::SetYaesuVolume(h.yaesu_volume()));
        }
        RadioFunction::Radio2Volume => {
            h.set_yaesu2_volume(midi_log_volume(frac));
            h.send(Command::SetYaesu2Volume(h.yaesu2_volume()));
        }
        RadioFunction::Vrx1Volume => {
            h.set_vrx1_volume(midi_log_volume(frac));
            h.send(Command::SetVrxVolume(h.vrx1_volume()));
        }
        RadioFunction::Vrx2Volume => {
            h.set_vrx2_volume(midi_log_volume(frac));
            h.send(Command::SetVrx2Volume(h.vrx2_volume()));
        }
        RadioFunction::YaesuRfGain => {
            h.set_yaesu_rf_gain(h.linear(action, frac).round() as u16);
            h.send(Command::SetControl(ControlId::YaesuRfGain, h.yaesu_rf_gain()));
            h.set_yaesu_control_changed_at(Some(Instant::now()));
        }
        RadioFunction::YaesuMicGain => {
            h.set_yaesu_radio_mic_gain(h.linear(action, frac).round() as u16);
            h.send(Command::SetControl(ControlId::YaesuRadioMicGain, h.yaesu_radio_mic_gain()));
        }
        RadioFunction::Radio2MicGain => {
            h.set_yaesu2_radio_mic_gain(h.linear(action, frac).round() as u16);
            h.send(Command::SetControl(ControlId::Yaesu2RadioMicGain, h.yaesu2_radio_mic_gain()));
        }
        RadioFunction::YaesuSquelch => {
            h.set_yaesu_squelch(h.linear(action, frac).round() as u16);
            h.send(Command::SetControl(ControlId::YaesuSquelch, h.yaesu_squelch()));
            h.set_yaesu_control_changed_at(Some(Instant::now()));
        }
        RadioFunction::Radio2Squelch => {
            h.set_yaesu2_squelch(h.linear(action, frac).round() as u16);
            h.send(Command::SetControl(ControlId::Yaesu2Squelch, h.yaesu2_squelch()));
            h.set_yaesu2_control_changed_at(Some(Instant::now()));
        }
        RadioFunction::Radio2RfGain => {
            h.set_yaesu2_rf_gain(h.linear(action, frac).round() as u16);
            h.send(Command::SetControl(ControlId::Yaesu2RfGain, h.yaesu2_rf_gain()));
            h.set_yaesu2_control_changed_at(Some(Instant::now()));
        }
        // As the power slider: the readback held off, and the value marked pending.
        RadioFunction::YaesuRfPower => {
            h.set_yaesu_rf_power(h.linear(action, frac).round() as u16);
            h.send(Command::SetControl(ControlId::YaesuRfPower, h.yaesu_rf_power()));
            h.set_yaesu_control_changed_at(Some(Instant::now()));
            h.set_yaesu_power_pending(Some(h.yaesu_rf_power()));
            h.set_yaesu_power_pending_at(Some(Instant::now()));
        }
        RadioFunction::Radio2RfPower => {
            h.set_yaesu2_rf_power(h.linear(action, frac).round() as u16);
            h.send(Command::SetControl(ControlId::Yaesu2RfPower, h.yaesu2_rf_power()));
            h.set_yaesu2_control_changed_at(Some(Instant::now()));
            h.set_yaesu2_power_pending(Some(h.yaesu2_rf_power()));
            h.set_yaesu2_power_pending_at(Some(Instant::now()));
        }
        _ => {}
    }
}

/// The log curve of the volume sliders (0.001..=1.0, logarithmic), for a position 0..1.
/// One function for every volume a control sets.
pub fn midi_log_volume(frac: f32) -> f32 {
    (0.001_f32 * (1000.0_f32).powf(frac)).max(0.001)
}

/// A number of steps, positive clockwise. Returns whether the function has a step of its
/// own; a position function without one is moved by the caller through `position`.
pub fn run_relative(h: &mut impl RadioHost, action: RadioFunction, delta: i8) -> bool {
    if nothing_to_go_on_from(h, action) {
        return true;
    }
    // A list: as many steps as clicks, either way, in one command.
    if action.cycles() {
        if delta != 0 {
            step_cycle(h, action, delta as i32, true);
        }
        return true;
    }
    // A button function of a pair on a turning control: a press per click, of the up or the
    // down one.
    let press = action.step_pair().map(|(up, down)| if delta > 0 { up } else { down });
    if let Some(f) = press {
        for _ in 0..delta.unsigned_abs() {
            run_press(h, f, true);
            run_press(h, f, false);
        }
        return true;
    }
    let step = h.midi_encoder_hz();
    match action {
        RadioFunction::VfoATune => {
            // Clamp to +/-1 on direction change (encoder backlash compensation)
            let dir = if delta > 0 { 1i8 } else { -1 };
            let clamped = if dir != h.midi_last_dir_a() && h.midi_last_dir_a() != 0 {
                dir
            } else {
                delta
            };
            h.set_midi_last_dir_a(dir);
            let new_freq = (h.frequency_hz() as i64 + clamped as i64 * step as i64).max(0) as u64;
            h.send(Command::SetFrequency(new_freq));
            h.set_pending_freq_a(new_freq);
        }
        RadioFunction::VfoBTune => {
            let dir = if delta > 0 { 1i8 } else { -1 };
            let clamped = if dir != h.midi_last_dir_b() && h.midi_last_dir_b() != 0 {
                dir
            } else {
                delta
            };
            h.set_midi_last_dir_b(dir);
            let new_freq = (h.rx2_frequency_hz() as i64 + clamped as i64 * step as i64).max(0) as u64;
            h.send(Command::SetFrequencyRx2(new_freq));
            h.set_pending_freq_b(new_freq);
        }
        RadioFunction::Vrx1Tune => {
            h.midi_vrx_tune(0, delta, step);
        }
        RadioFunction::Vrx2Tune => {
            h.midi_vrx_tune(1, delta, step);
        }
        RadioFunction::Radio1Tune => {
            let new_freq = (h.yaesu_freq_a() as i64 + delta as i64 * step as i64).max(0) as u64;
            h.send(Command::SetYaesuFreq(new_freq));
            h.set_pending_yaesu_freq(0, new_freq);
        }
        RadioFunction::Radio2Tune => {
            let new_freq = (h.yaesu2_freq_a() as i64 + delta as i64 * step as i64).max(0) as u64;
            h.send(Command::SetYaesu2Freq(new_freq));
            h.set_pending_yaesu_freq(1, new_freq);
        }
        RadioFunction::SpectrumZoom | RadioFunction::Rx2SpectrumZoom => {
            let rx2 = matches!(action, RadioFunction::Rx2SpectrumZoom);
            let zoom = if rx2 { h.rx2_spectrum_zoom() } else { h.spectrum_zoom() };
            h.midi_set_zoom(rx2, zoom * 1.1_f32.powi(delta as i32));
        }
        RadioFunction::SpectrumPan | RadioFunction::Rx2SpectrumPan => {
            // A tenth of what the zoom allows per notch, as the rows' wheel.
            let rx2 = matches!(action, RadioFunction::Rx2SpectrumPan);
            let (zoom, pan) = if rx2 { (h.rx2_spectrum_zoom(), h.rx2_spectrum_pan()) } else { (h.spectrum_zoom(), h.spectrum_pan()) };
            h.midi_set_pan(rx2, pan + 0.1 * h.pan_limit(zoom) * delta as f32);
        }
        RadioFunction::RefLevel | RadioFunction::Rx2RefLevel => {
            let rx2 = matches!(action, RadioFunction::Rx2RefLevel);
            let ref_db = if rx2 { h.rx2_spectrum_ref_db() } else { h.spectrum_ref_db() };
            h.midi_set_ref(rx2, view_db_turned(ref_db, delta));
        }
        RadioFunction::SpectrumRange | RadioFunction::Rx2SpectrumRange => {
            let rx2 = matches!(action, RadioFunction::Rx2SpectrumRange);
            let range = if rx2 { h.rx2_spectrum_range_db() } else { h.spectrum_range_db() };
            h.midi_set_range(rx2, view_db_turned(range, delta));
        }
        RadioFunction::Vrx1SpectrumZoom | RadioFunction::Vrx2SpectrumZoom => {
            let vrx = vrx_of(action);
            h.vrx_set_zoom(vrx, h.vrx_view(vrx).zoom * 1.1_f32.powi(delta as i32));
        }
        RadioFunction::Vrx1RefLevel | RadioFunction::Vrx2RefLevel => {
            let vrx = vrx_of(action);
            h.vrx_set_ref(vrx, view_db_turned(h.vrx_view(vrx).ref_db, delta));
        }
        RadioFunction::Vrx1SpectrumRange | RadioFunction::Vrx2SpectrumRange => {
            let vrx = vrx_of(action);
            h.vrx_set_range(vrx, view_db_turned(h.vrx_view(vrx).range_db, delta));
        }
        RadioFunction::WaterfallContrast | RadioFunction::Rx2WaterfallContrast => {
            let rx2 = matches!(action, RadioFunction::Rx2WaterfallContrast);
            let c = if rx2 { h.rx2_waterfall_contrast() } else { h.waterfall_contrast() };
            h.midi_set_contrast(rx2, c * 1.1_f32.powi(delta as i32));
        }
        RadioFunction::NrLevel => {
            if let Some(new_level) = crate::nr_steps::turned(h.nr_level(), delta > 0, h.radio_is_hpsdr_rs()) {
                h.send(Command::SetControl(ControlId::NoiseReduction, new_level as u16));
            }
        }
        RadioFunction::Rx2NrLevel => {
            if let Some(new_level) = crate::nr_steps::turned(h.rx2_nr_level(), delta > 0, h.radio_is_hpsdr_rs()) {
                h.send(Command::SetControl(ControlId::Rx2NoiseReduction, new_level as u16));
            }
        }
        RadioFunction::RitOffset => {
            let new_hz = rit_stepped(h.rit_offset(), delta);
            h.set_rit_offset(new_hz);
            h.send(Command::SetControl(ControlId::RitOffset, new_hz as u16));
        }
        RadioFunction::XitOffset => {
            let new_hz = rit_stepped(h.xit_offset(), delta);
            h.set_xit_offset(new_hz);
            h.send(Command::SetControl(ControlId::XitOffset, new_hz as u16));
        }
        // One position up or down from the one it is in; one the other port is on is held as in
        // use and not sent (`amplitec_step_to`); none while its port may not switch, as its buttons.
        RadioFunction::AmplitecAStep | RadioFunction::AmplitecBStep => {
            let a = matches!(action, RadioFunction::AmplitecAStep);
            let from = h.amplitec_step_from(a);
            if let Some(to) = amplitec_step(from, delta).filter(|_| h.amplitec_port_usable(!a)) {
                h.amplitec_step_to(a, to);
            }
        }
        // Choosing a heading, 5 degrees a step; RotorGo sends it.
        RadioFunction::RotorTarget => {
            if h.rotor_connected() {
                let heading = (h.rotor_heading_x10() as i32 + delta as i32 * 50).rem_euclid(3600) as u16;
                h.set_surface_rotor_target(Some((heading, Instant::now())));
            }
        }
        // Choosing an Ultrabeam frequency, 25 kHz or a band a step, from the one chosen or where
        // it is; no motor runs until `UltrabeamGo`.
        RadioFunction::UltrabeamStep | RadioFunction::UltrabeamBand => {
            let from = h.ub_choice().unwrap_or(h.ub_frequency_khz());
            let to = match action {
                RadioFunction::UltrabeamBand => ultrabeam::band_step(from, delta as i32),
                _ if from == 0 || delta == 0 => None,
                _ => Some((from as i32 + delta as i32 * 25).clamp(*ultrabeam::RANGE_KHZ.start() as i32, *ultrabeam::RANGE_KHZ.end() as i32) as u16),
            };
            if let Some(khz) = to.filter(|_| h.ub_connected()) {
                h.set_ub_chosen(Some((khz, Instant::now())));
            }
        }
        f if tuner_setting(f).is_some() => {
            if let Some(setting) = tuner_setting(f) {
                h.tuner_turn(setting, delta);
            }
        }
        _ => return false,
    }
    true
}


/// The spectrum of a VRX as its rows have it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VrxView {
    pub zoom: f32,
    pub ref_db: f32,
    pub range_db: f32,
}

/// One step of a reference level or a spectrum range, in dB: the slider, its wheel and a knob.
/// The slider rounds to it each time it is drawn, so a knob with a smaller step never gets away.
pub const VIEW_DB_STEP: f32 = 5.0;

/// A reference level or a spectrum range after `delta` clicks of a knob, always on a step.
fn view_db_turned(now: f32, delta: i8) -> f32 {
    ((now / VIEW_DB_STEP).round() + delta as f32) * VIEW_DB_STEP
}

/// The farthest RIT and XIT go, either way, Hz.
pub const RIT_MAX_HZ: i16 = 9999;

/// One step of RIT and XIT, Hz: the buttons, the wheel and a knob.
pub const RIT_STEP_HZ: i16 = 10;

/// RIT or XIT after `steps` steps, inside its limits.
pub fn rit_stepped(now: i16, steps: i8) -> i16 {
    now.saturating_add(steps as i16 * RIT_STEP_HZ).clamp(-RIT_MAX_HZ, RIT_MAX_HZ)
}

/// The VRX (1 or 2) a function of a VRX works on.
fn vrx_of(f: RadioFunction) -> u8 {
    if f.equipment() == sdr_remote_surface::Equipment::Vrx2 { 2 } else { 1 }
}

/// The setting of the antenna tuner that a function turns.
pub const fn tuner_setting(f: RadioFunction) -> Option<TunerSetting> {
    match f {
        RadioFunction::TunerThreshold => Some(TunerSetting::Threshold),
        RadioFunction::TunerHysteresis => Some(TunerSetting::Hysteresis),
        RadioFunction::TunerMinPress => Some(TunerSetting::MinPress),
        RadioFunction::TunerMinTune => Some(TunerSetting::MinTune),
        RadioFunction::TunerTunedBelow => Some(TunerSetting::TunedBelow),
        _ => None,
    }
}

/// The command that puts the RF2K-S on an antenna (1 to 4, 5 the external one).
pub fn rf2k_antenna_command(antenna: u8) -> Option<Command> {
    match antenna {
        1 => Some(Command::Rf2kAnt1),
        2 => Some(Command::Rf2kAnt2),
        3 => Some(Command::Rf2kAnt3),
        4 => Some(Command::Rf2kAnt4),
        5 => Some(Command::Rf2kAntExt),
        _ => None,
    }
}

/// The SDR's modes a mode cycle key goes round: LSB USB CWL CWU DIGU DIGL AM SAM FM. One list
/// for RX1 and RX2; the modes of the desktop's mode buttons, in an order of its own.
pub const SDR_MODE_CYCLE: [u8; 9] = [0, 1, 3, 4, 7, 9, 6, 10, 5];
/// The SDR's AGC: Off, Long, Slow, Med, Fast. One list for RX1 and RX2.
pub const SDR_AGC_CYCLE: [u8; 5] = [0, 1, 2, 3, 4];
/// A Yaesu's AGC as its button goes round: FAST, MID, SLOW, AUTO (OFF, 0, left out on purpose).
pub const YAESU_AGC_CYCLE: [u8; 4] = [1, 2, 3, 4];
/// A Yaesu's pre-amp: IPO, AMP1, AMP2.
pub const YAESU_IPO_CYCLE: [u8; 3] = [0, 1, 2];

/// `delta` steps on from `current` in `list` (back when negative), round. A value not in the list
/// starts before the first going on and after the last going back: one step is the first, or the
/// last.
pub fn step_in(list: &[u8], current: u8, delta: i32) -> u8 {
    let n = list.len() as i32;
    let at = match list.iter().position(|&m| m == current) {
        Some(i) => i as i32,
        None if delta > 0 => -1,
        None => n,
    };
    list[(at + delta).rem_euclid(n) as usize]
}


/// A function that goes round a list (`RadioFunction::cycles`), `delta` steps either way: a key
/// one on (`knob` false), a turning control as many as its clicks. From the value the front-end
/// holds, which a step sets at once and keeps against the radio's reports for a while (as the
/// screen's buttons do), so a fast turn steps on from its own last step. A key on an SDR mode not in
/// the list does nothing; a turning control goes to the first or the last.
pub fn step_cycle(h: &mut impl RadioHost, f: RadioFunction, delta: i32, knob: bool) {
    use RadioFunction::*;
    match f {
        ModeCycle | Rx2ModeCycle => {
            let rx2 = f == Rx2ModeCycle;
            let from = if rx2 { h.rx2_mode() } else { h.mode() };
            if !knob && !SDR_MODE_CYCLE.contains(&from) {
                return;
            }
            h.select_sdr_mode(rx2, step_in(&SDR_MODE_CYCLE, from, delta));
        }
        AgcMode | Rx2AgcMode => {
            let rx2 = f == Rx2AgcMode;
            let from = if rx2 { h.rx2_agc_mode() } else { h.agc_mode() };
            h.select_sdr_agc(rx2, step_in(&SDR_AGC_CYCLE, from, delta));
        }
        Vrx1ModeCycle => h.vrx_step_mode(1, delta),
        Vrx2ModeCycle => h.vrx_step_mode(2, delta),
        TunerSelect => h.tuner_select(delta),
        Radio1ModeCycle | Radio2ModeCycle => {
            let slot = yaesu_slot(f);
            let modes: Vec<u8> = sdr_remote_surface::MODES.iter().map(|&(m, _)| m).collect();
            let from = if slot == 1 { h.yaesu2_mode() } else { h.yaesu_mode() };
            h.select_yaesu_mode(slot, step_in(&modes, from, delta));
        }
        Radio1Agc | Radio2Agc | Radio1Ipo | Radio2Ipo => {
            let slot = yaesu_slot(f);
            let agc = matches!(f, Radio1Agc | Radio2Agc);
            let index = if agc { 6 } else { 7 };
            if !h.yaesu_connected_slot(slot) || (!agc && !h.yaesu_switch_usable(slot, 7)) {
                return;
            }
            let from = h.yaesu_switches(slot).1[index];
            let to = step_in(if agc { &YAESU_AGC_CYCLE } else { &YAESU_IPO_CYCLE }, from, delta);
            h.select_yaesu_level(slot, index as u8, to);
        }
        _ => {}
    }
}

/// The RX balance as TCI takes it: negated, for +40 is left audio in Thetis and the field and
/// the screen slider run the other way. One place for the slider and a control.
pub fn rx_balance_wire(balance: i16) -> u16 {
    (-balance) as u16
}

/// The Yaesu slot of a Yaesu key: 1 for radio 2, else 0.
pub fn yaesu_slot(f: RadioFunction) -> u8 {
    if f.label().starts_with("Radio2 ") { 1 } else { 0 }
}

/// The key of a Yaesu slot's AGC (`agc`) or pre-amp button, so the button on its screen steps as
/// the key does (`step_cycle`).
pub fn yaesu_cycle_key(slot: u8, agc: bool) -> RadioFunction {
    use RadioFunction::*;
    match (slot, agc) {
        (1, true) => Radio2Agc,
        (1, false) => Radio2Ipo,
        (_, true) => Radio1Agc,
        (_, false) => Radio1Ipo,
    }
}


/// A MIDI slider's 0..127 as the 0..1 the executor takes. With `steps_of_128` the one place
/// that knows a MIDI slider has 128 steps.
pub fn fraction_of_128(value: u8) -> f32 {
    value as f32 / 127.0
}

/// 0..1 back to the 0..127 a MIDI slider sends; exact for every MIDI value.
pub fn steps_of_128(frac: f32) -> u8 {
    (frac.clamp(0.0, 1.0) * 127.0).round() as u8
}

#[cfg(test)]
mod tests {
    use super::{fraction_of_128, rit_stepped, rx_balance_wire, step_in, steps_of_128, yaesu_cycle_key, yaesu_slot, RIT_MAX_HZ, SDR_MODE_CYCLE};

    /// The knob steps are written as the desktop always wrote them, and the default is one of them.
    #[test]
    fn the_knob_steps_and_their_words() {
        let words: Vec<String> = super::ENCODER_STEPS.iter().map(|&hz| super::encoder_step_label(hz)).collect();
        assert_eq!(words, ["1 Hz", "10 Hz", "100 Hz", "500 Hz", "1 kHz"]);
        assert!(super::ENCODER_STEPS.contains(&super::ENCODER_STEP_HZ));
        assert_eq!(super::encoder_step_label(1_500), "1500 Hz");
    }

    /// A list stepped either way goes round both ways, by as many steps as asked; a value not in
    /// it starts at the first going on and at the last going back.
    #[test]
    fn a_list_is_stepped_either_way() {
        let l = [0, 1, 3, 4, 7, 9, 6, 5];
        assert_eq!(step_in(&l, 1, 1), 3);
        assert_eq!(step_in(&l, 1, -1), 0);
        assert_eq!(step_in(&l, 0, -1), 5, "LSB back is FM, the last");
        assert_eq!(step_in(&l, 5, 1), 0, "FM on is LSB");
        assert_eq!(step_in(&l, 7, -3), 1);
        assert_eq!(step_in(&l, 7, 8), 7, "once round");
        assert_eq!(step_in(&l, 7, -11), 1, "round and three back");
        assert_eq!(step_in(&l, 2, 1), 0, "DSB on: the first");
        assert_eq!(step_in(&l, 2, -1), 5, "DSB back: the last");
        assert_eq!(step_in(&l, 2, 2), 1);
    }

    /// A Yaesu screen's AGC and pre-amp buttons are the keys of their own slot.
    #[test]
    fn a_yaesu_screen_button_is_the_key_of_its_slot() {
        for slot in [0u8, 1] {
            for agc in [true, false] {
                let f = yaesu_cycle_key(slot, agc);
                assert_eq!(yaesu_slot(f), slot, "{f:?}");
                assert_eq!(f.label().ends_with("AGC"), agc, "{f:?}: {}", f.label());
                assert!(f.cycles(), "{f:?}");
            }
        }
    }

    /// RIT and XIT go by their step from where they stand, and stop at their limits, both ways.
    #[test]
    fn rit_stops_at_its_limits() {
        assert_eq!([rit_stepped(0, 1), rit_stepped(37, 1), rit_stepped(0, -3)], [10, 47, -30]);
        assert_eq!([rit_stepped(RIT_MAX_HZ - 4, 1), rit_stepped(RIT_MAX_HZ, 127)], [RIT_MAX_HZ; 2]);
        assert_eq!([rit_stepped(4 - RIT_MAX_HZ, -1), rit_stepped(-RIT_MAX_HZ, -128)], [-RIT_MAX_HZ; 2]);
    }

    /// The mode cycle goes round: after FM (the last) LSB (the first) again, and a mode outside
    /// the list is not in it.
    #[test]
    fn the_mode_cycle_goes_round() {
        assert_eq!(step_in(&SDR_MODE_CYCLE, 0, 1), 1);
        assert_eq!(step_in(&SDR_MODE_CYCLE, 5, 1), 0, "FM, the last, to LSB");
        assert_eq!([6, 10].map(|m| step_in(&SDR_MODE_CYCLE, m, 1)), [10, 5], "AM, SAM, FM");
        assert_eq!([5, 10].map(|m| step_in(&SDR_MODE_CYCLE, m, -1)), [10, 6], "and back");
        assert!(!SDR_MODE_CYCLE.contains(&2), "DSB is not in it");
    }

    /// Left on the screen is +40 on the wire, the centre stays, and right is -40.
    #[test]
    fn the_balance_goes_to_tci_negated() {
        assert_eq!(rx_balance_wire(-40), 40);
        assert_eq!(rx_balance_wire(0), 0);
        assert_eq!(rx_balance_wire(40), (-40i16) as u16);
    }

    /// The mode key goes round the panel's buttons, and from another mode to the first.
    #[test]
    fn the_yaesu_mode_key_goes_round_the_buttons() {
        let modes: Vec<u8> = sdr_remote_surface::MODES.iter().map(|&(m, _)| m).collect();
        for (i, m) in modes.iter().enumerate() {
            assert_eq!(step_in(&modes, *m, 1), modes[(i + 1) % modes.len()]);
        }
        assert_eq!(step_in(&modes, 12, 1), modes[0], "C4FM is no button");
    }

    #[test]
    fn a_midi_slider_value_comes_back_unchanged() {
        for v in 0u8..=127 {
            assert_eq!(steps_of_128(fraction_of_128(v)), v);
        }
        // The ends are the ends, and halfway rounds to the nearer step (a fraction that
        // does not come from a MIDI value, as a control surface's will not).
        assert_eq!((fraction_of_128(0), fraction_of_128(127)), (0.0, 1.0));
        assert_eq!(steps_of_128(0.5), 64);
        // Rounding, not rounding up: 0.3 x 127 = 38.1.
        assert_eq!(steps_of_128(0.3), 38);
    }
}
