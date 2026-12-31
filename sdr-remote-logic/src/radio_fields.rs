// SPDX-License-Identifier: GPL-2.0-or-later
//! Every field a panel reads ([`RadioView`]) in one place, for a front-end that has no fields of
//! its own for them (the app). [`RadioFields::take`] fills them at each poll, each from where the
//! app has it: the server's state, what the app holds by its own rules (`held_fields`), what only
//! the app's screens know (`PhoneLocal`), and what the panels remember themselves. What the app
//! does not have at all stays at its start value, and the functions that read it are not there
//! (`front_end_lacks`), so a panel never shows a value that only looks right.

use std::time::Instant;

use sdr_remote_core::tuner_settings::TunerLive;
use sdr_remote_surface::RadioFunction;

use crate::commands::Command;
use crate::held_fields::PanelHeld;
use sdr_remote_core::protocol::ControlId;
use crate::panel_levels::PanelLevels;
use crate::radio_state::RadioView;
use crate::state::RadioState;

/// What only the app knows of what a panel reads: the last value its screens sent, taken where it
/// goes out (the bridge's setters), so no screen has to give it twice.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PhoneLocal {
    pub spectrum_pan: f32,
    /// RX1's spectrum zoom; 0 while the app has not told its view yet (`PhoneView`).
    pub spectrum_zoom: f32,
    /// The rest of RX1's spectrum view, which the app keeps itself and tells at each change.
    pub view: PhoneView,
    /// What the app's screen shows: its tabs are the phone's windows.
    pub screen: PhoneShows,
    /// How often the app told each value of RX1's view (`told_view`), by `SpectrumValue`: a value
    /// a panel sets carries the count it saw, so the app can tell a value of its own sent after it.
    pub view_told: [u32; SpectrumValue::COUNT],
    pub tx_gain: f32,
    pub vfo_a_volume: f32,
    pub vfo_b_volume: f32,
    pub yaesu_volume: [f32; 2],
    /// Each radio's audio asked for: the app asks for the chosen radio's while its Yaesu window is
    /// open or it is listened to.
    pub yaesu_enabled: [bool; 2],
    /// Whether the app listens to a Yaesu (its Yaesu switch), not to the SDR.
    pub yaesu_listening: bool,
    /// The PTT the app sent last: the SDR's, and each radio's.
    pub ptt: bool,
    pub yaesu_ptt: [bool; 2],
    /// RX1's spectrum: whether the app's screen asks for it, whether a panel's screen shows it, and
    /// what was asked of the engine last (`spectrum_wanted`); the engine starts without it.
    pub spectrum_app: bool,
    pub spectrum_panel: bool,
    pub spectrum_asked: bool,
}

impl PhoneLocal {
    /// What a command sent from the app says of these values: one place for its screens and its
    /// panels, so neither has to give a value twice.
    pub fn command_sent(&mut self, command: &Command) {
        match *command {
            Command::SetVfoAVolume(v) => self.vfo_a_volume = v,
            Command::SetVfoBVolume(v) => self.vfo_b_volume = v,
            Command::SetTxGain(g) => self.tx_gain = g,
            Command::SetSpectrumPan(p) => self.spectrum_pan = p,
            Command::SetSpectrumZoom(z) => self.spectrum_zoom = z,
            Command::SetYaesuVolume(v) => self.yaesu_volume[0] = v,
            Command::SetYaesu2Volume(v) => self.yaesu_volume[1] = v,
            Command::SetControl(ControlId::YaesuEnable, v) => self.yaesu_enabled[0] = v != 0,
            Command::SetControl(ControlId::Yaesu2Enable, v) => self.yaesu_enabled[1] = v != 0,
            Command::SetYaesuIsListeningRadio(on) => self.yaesu_listening = on,
            Command::SetPtt(on) => self.ptt = on,
            Command::SetYaesuPtt(on) => self.yaesu_ptt[0] = on,
            Command::SetYaesu2Ptt(on) => self.yaesu_ptt[1] = on,
            Command::EnableSpectrum(on) => self.spectrum_asked = on,
            _ => {}
        }
    }

    /// Whether RX1's spectrum has to come: for the app's screen or for a panel's. The one wish both
    /// send (`Command::EnableSpectrum`), so neither turns off what the other still shows.
    pub fn spectrum_wanted(&self) -> bool {
        self.spectrum_app || self.spectrum_panel
    }
}

/// A value of RX1's spectrum view, as the app tells it and a panel sets it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpectrumValue {
    Zoom,
    Pan,
    Ref,
    Range,
    Contrast,
}

impl SpectrumValue {
    pub const COUNT: usize = 5;
}

/// RX1's spectrum view beside its zoom and pan, as the app's screen shows it: the screen's sliders
/// and the panels' keys set the same values.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PhoneView {
    pub ref_db: f32,
    pub range_db: f32,
    pub contrast: f32,
    /// The reference follows the noise; a reference set by hand turns it off.
    pub auto_ref: bool,
    pub allow_zoom_below_2x: bool,
}

/// What the app told of RX1's spectrum view (the bridge's `set_phone_view`): each value it changed
/// itself; `None` leaves the one there. `ref_by_auto`: the app's automatic reference is on as it
/// tells this; a reference it set so is not taken once a panel turned the automatic one off, for
/// the app had not heard that yet (it turns it on again with `auto_ref`).
#[allow(clippy::too_many_arguments)]
pub fn told_view(
    local: &mut PhoneLocal,
    zoom: Option<f32>,
    pan: Option<f32>,
    ref_db: Option<f32>,
    range_db: Option<f32>,
    contrast: Option<f32>,
    auto_ref: Option<bool>,
    allow_zoom_below_2x: Option<bool>,
    ref_by_auto: bool,
) {
    let v = &mut local.view;
    for (to, told) in [(&mut v.auto_ref, auto_ref), (&mut v.allow_zoom_below_2x, allow_zoom_below_2x)] {
        if let Some(x) = told {
            *to = x;
        }
    }
    // Each value told counts, also one not taken: the app counts what it tells, not what is kept.
    // An automatic reference does not: it is never newer than a panel's, which ends it.
    let by_hand = ref_db.filter(|_| !ref_by_auto);
    for (what, told) in [(SpectrumValue::Zoom, zoom), (SpectrumValue::Pan, pan), (SpectrumValue::Ref, by_hand), (SpectrumValue::Range, range_db), (SpectrumValue::Contrast, contrast)] {
        if told.is_some() {
            local.view_told[what as usize] = local.view_told[what as usize].wrapping_add(1);
        }
    }
    let v = &mut local.view;
    let ref_db = ref_db.filter(|_| v.auto_ref || !ref_by_auto);
    for (to, told) in [(&mut local.spectrum_zoom, zoom), (&mut local.spectrum_pan, pan), (&mut v.ref_db, ref_db), (&mut v.range_db, range_db), (&mut v.contrast, contrast)] {
        if let Some(x) = told.filter(|x| x.is_finite()) {
            *to = x;
        }
    }
}

/// The app's tab up now: the radio's (RX1's window), the devices', the Yaesu device tab (a
/// radio's window, of the radio it shows), or the chat.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PhoneScreen {
    #[default]
    Radio,
    Devices,
    Yaesu,
    Chat,
}

/// The app's screen and the Yaesu radio it shows (0 or 1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PhoneShows {
    pub screen: PhoneScreen,
    pub radio: u8,
}

/// The screen and radio a window key opens on the phone; `None` for a window the app does not
/// have (`phone_lacks`).
pub fn phone_window(f: RadioFunction) -> Option<PhoneShows> {
    match f {
        RadioFunction::Rx1Window => Some(PhoneShows { screen: PhoneScreen::Radio, radio: 0 }),
        RadioFunction::Radio1Window => Some(PhoneShows { screen: PhoneScreen::Yaesu, radio: 0 }),
        RadioFunction::Radio2Window => Some(PhoneShows { screen: PhoneScreen::Yaesu, radio: 1 }),
        _ => None,
    }
}

macro_rules! radio_fields {
    ($(($get:ident $(, $set:ident)?): $t:ty),* $(,)?) => {
        /// Every field of [`RadioView`], as one front-end keeps them.
        #[derive(Clone, Debug, Default)]
        pub struct RadioFields {
            $(pub $get: $t,)*
            pub tuners_live: Vec<TunerLive>,
            pub tuner_choice: Option<(u8, String)>,
            pub rf2k_tuner_setup: String,
            pub amplitec_labels: String,
            pub levels: PanelLevels,
            /// The width each spectrum shows (RX1, RX2), 0 while it is not known.
            pub span_hz: [f64; 2],
            /// The levels of the audio the engine plays and records, and whether RX1 is binaural
            /// (the TCI window's, as the desktop's).
            pub heard: HeardLevels,
            pub binaural: bool,
            /// What the app's screen shows (`PhoneLocal::screen`).
            pub shows: PhoneShows,
        }

        impl RadioView for RadioFields {
            $(
                fn $get(&self) -> $t {
                    self.$get
                }
            )*
            fn tuners_live(&self) -> &[TunerLive] {
                &self.tuners_live
            }
            fn tuner_choice(&self) -> Option<&(u8, String)> {
                self.tuner_choice.as_ref()
            }
            fn rf2k_tuner_setup(&self) -> &str {
                &self.rf2k_tuner_setup
            }
            fn amplitec_labels(&self) -> &str {
                &self.amplitec_labels
            }
            // The app's tabs are its windows: RX1's is the radio tab, a radio's the Yaesu tab
            // showing that radio.
            fn window_open(&self, f: RadioFunction) -> Option<bool> {
                let w = phone_window(f)?;
                Some(self.shows.screen == w.screen && (w.screen != PhoneScreen::Yaesu || self.shows.radio == w.radio))
            }
            fn window_usable(&self, f: RadioFunction) -> Option<bool> {
                Some(match f {
                    RadioFunction::Rx1Window => true,
                    RadioFunction::Radio1Window => self.yaesu_connected,
                    RadioFunction::Radio2Window => self.yaesu2_connected,
                    _ => return None,
                })
            }
            fn record_usable(&self) -> bool {
                false
            }
            fn play_usable(&self) -> bool {
                false
            }
            fn source_level(&self, f: RadioFunction) -> Option<f32> {
                self.heard.source_level(f, self.binaural, self.yaesu_ptt_last_sent)
            }
            fn mic_level(&self, target: u8) -> f32 {
                self.heard.mic_level(target)
            }
            fn panel_levels(&self) -> &PanelLevels {
                &self.levels
            }
            fn view_span_hz(&self, rx2: bool) -> f64 {
                self.span_hz[usize::from(rx2)]
            }
            fn vrx_view_span_hz(&self, _vrx: u8) -> f64 {
                0.0
            }
            fn normal_text(&self) -> String {
                "Normal".to_string()
            }
            fn front_end_lacks(&self, f: RadioFunction) -> bool {
                phone_lacks(f)
            }
        }
    };
}

crate::with_all_radio_fields!(radio_fields);

/// The levels of the audio the engine plays and records, one place for what the level functions
/// read of them on the desktop and on the phone: the microphone (a Yaesu's while this client keys
/// one, the engine's `yaesu_mic_level`), RX1 (both ears when binaural), RX2, the VRXs and each
/// Yaesu, and each transmitter's microphone. Whether binaural is on is the TCI window's, so it is
/// given.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HeardLevels {
    pub capture: f32,
    pub rx1: f32,
    pub rx1_right: f32,
    pub rx2: f32,
    pub vrx: [f32; 2],
    pub yaesu: [f32; 2],
    /// The microphone of the Yaesu this client keys, as the engine takes it.
    pub yaesu_mic_now: f32,
    pub yaesu_mic: [f32; 2],
}

impl HeardLevels {
    pub fn of(s: &RadioState) -> Self {
        Self {
            capture: s.capture_level,
            rx1: s.playback_level,
            rx1_right: s.playback_level_bin_r,
            rx2: s.playback_level_rx2,
            vrx: [s.playback_level_vrx1, s.playback_level_vrx2],
            yaesu: [s.playback_level_yaesu, s.playback_level_yaesu2],
            yaesu_mic_now: s.yaesu_mic_level,
            yaesu_mic: s.yaesu_mic_levels,
        }
    }

    /// The microphone's level now: a Yaesu's while this client keys one (`yaesu_ptt`), else the
    /// client's own.
    pub fn microphone(&self, yaesu_ptt: [bool; 2]) -> f32 {
        if yaesu_ptt.contains(&true) {
            self.yaesu_mic_now
        } else {
            self.capture
        }
    }

    /// The level of a level function's source, on or not; `None` for another function.
    pub fn source_level(&self, f: RadioFunction, binaural: bool, yaesu_ptt: [bool; 2]) -> Option<f32> {
        use RadioFunction::*;
        Some(match f {
            MicLevel => self.microphone(yaesu_ptt),
            Rx1Level if binaural => self.rx1.max(self.rx1_right),
            Rx1Level => self.rx1,
            Rx2Level => self.rx2,
            Vrx1Level => self.vrx[0],
            Vrx2Level => self.vrx[1],
            Radio1Level => self.yaesu[0],
            Radio2Level => self.yaesu[1],
            _ => return None,
        })
    }

    /// The microphone of transmitter `target` (0 the SDR, 1 and 2 a Yaesu), as `RadioView::mic_level`.
    pub fn mic_level(&self, target: u8) -> f32 {
        match target {
            0 => self.capture,
            slot => self.yaesu_mic[usize::from(slot == 2)],
        }
    }
}

/// The functions the app has nothing for: the VRX receivers, the spectrum of RX2 and the windows;
/// what only the app's screens hold and do not send (the reference level, range and contrast of the
/// spectrum, and its width, which the zoom shows, and so its pan, whose reach the zoom sets); RX1's
/// audio switch and RX2's, which the app's screens keep as their own; and the desktop's own
/// recorder. The band keys (`band_memory`) and the Yaesu audio keys (the app's Yaesu switch) the
/// phone has.
pub fn phone_lacks(f: RadioFunction) -> bool {
    use RadioFunction::*;
    let key = f.config_key();
    key.starts_with("vrx")
        || (key.ends_with("_window") && phone_window(f).is_none())
        || matches!(
            f,
            Rx2SpectrumZoom
                | Rx2SpectrumPan
                | Rx2RefLevel
                | Rx2SpectrumRange
                | Rx2WaterfallContrast
                | Rx1Audio
                | Rx2Toggle
                | Record
                | PlayRecording
        )
}

impl RadioFields {
    /// What a panel set of the fields the app holds by their own rules, back into those holds, so
    /// the next [`Self::take`] shows it for as long as its hold is open: the other direction of the
    /// part of `take` that reads `held`, field for field (its test holds the two to each other).
    /// Only a field that differs from `taken`, the fields as this frame took them: a screen's
    /// command that came while the frame ran (it holds no lock then) is not written over. Of a
    /// Yaesu's word of switches only the bits that differ, of its row of levels only the places.
    pub fn keep(&self, taken: &RadioFields, held: &mut PanelHeld) {
        macro_rules! back {
            ($($to:expr => $field:ident),* $(,)?) => {
                $(
                    if self.$field != taken.$field {
                        $to = self.$field;
                    }
                )*
            };
        }
        let [y1, y2] = &mut held.yaesu;
        back! {
            held.tci.agc_gain => agc_gain,
            held.tci.agc_mode => agc_mode,
            held.tci.apf_enable => apf_enable,
            held.tci.cw_keyer_speed => cw_keyer_speed,
            held.tci.mon_volume => mon_volume,
            held.tci.mute => mute,
            held.tci.nb_enable => nb_enable,
            held.tci.rit_enable => rit_enable,
            held.tci.rit_offset => rit_offset,
            held.tci.rx2_agc_gain => rx2_agc_gain,
            held.tci.rx2_agc_mode => rx2_agc_mode,
            held.tci.rx2_apf_enable => rx2_apf_enable,
            held.tci.rx2_nb_level => rx2_nb_level,
            held.tci.rx2_sql_enable => rx2_sql_enable,
            held.tci.rx2_sql_level => rx2_sql_level,
            held.tci.rx2_vfo_lock => rx2_vfo_lock,
            held.tci.rx_balance => rx_balance,
            held.tci.rx_mute => rx_mute,
            held.tci.sql_enable => sql_enable,
            held.tci.sql_level => sql_level,
            held.tci.tune_drive => tune_drive,
            held.tci.vfo_lock => vfo_lock,
            held.tci.xit_enable => xit_enable,
            held.tci.xit_offset => xit_offset,
            held.tci.binaural => binaural,
            held.tci.changed_at => tci_control_changed_at,
            held.frequency_hz => frequency_hz,
            held.mode => mode,
            held.filter_low_hz => filter_low_hz,
            held.filter_high_hz => filter_high_hz,
            held.filter_changed_at => filter_changed_at,
            held.rx2_frequency_hz => rx2_frequency_hz,
            held.rx2_filter_low_hz => rx2_filter_low_hz,
            held.rx2_filter_high_hz => rx2_filter_high_hz,
            held.rx2_filter_changed_at => rx2_filter_changed_at,
            y1.mode => yaesu_mode,
            y1.rf_gain => yaesu_rf_gain,
            y1.squelch => yaesu_squelch,
            y1.rf_power => yaesu_rf_power,
            y1.changed_at => yaesu_control_changed_at,
            y2.mode => yaesu2_mode,
            y2.rf_gain => yaesu2_rf_gain,
            y2.squelch => yaesu2_squelch,
            y2.rf_power => yaesu2_rf_power,
            y2.changed_at => yaesu2_control_changed_at,
            held.yaesu_freq_hz[0] => yaesu_freq_a,
            held.yaesu_freq_hz[1] => yaesu2_freq_a,
        }
        keep_bits(self.yaesu_feature_toggles, taken.yaesu_feature_toggles, &mut y1.feature_toggles);
        keep_bits(self.yaesu2_feature_toggles, taken.yaesu2_feature_toggles, &mut y2.feature_toggles);
        keep_places(&self.yaesu_feature_levels, &taken.yaesu_feature_levels, &mut y1.feature_levels);
        keep_places(&self.yaesu2_feature_levels, &taken.yaesu2_feature_levels, &mut y2.feature_levels);
    }

    /// Every field from where the app has it, at a poll. Written out field by field and without
    /// `..`: a field added to the lists does not compile until its source is chosen here.
    pub fn take(&mut self, s: &RadioState, held: &PanelHeld, local: &PhoneLocal) {
        let tci = &held.tci;
        let [y1, y2] = &held.yaesu;
        let old = std::mem::take(self);
        *self = RadioFields {
            // The server's state as it comes: set below from the one list (`panel_follow`).
            agc_enabled: Default::default(),
            drive_level: Default::default(),
            nr_level: Default::default(),
            other_tx: Default::default(),
            radio_is_hpsdr_rs: Default::default(),
            rf2k_active: Default::default(),
            rf2k_antenna_number: Default::default(),
            rf2k_antenna_type: Default::default(),
            rf2k_band: Default::default(),
            rf2k_connected: Default::default(),
            rf2k_current_x10: Default::default(),
            rf2k_error_state: Default::default(),
            rf2k_forward_w: Default::default(),
            rf2k_frequency_khz: Default::default(),
            rf2k_held_power_w: Default::default(),
            rf2k_operate: Default::default(),
            rf2k_swr_x100: Default::default(),
            rf2k_temperature_x10: Default::default(),
            rf2k_tuner_mode: Default::default(),
            rotor_angle_x10: Default::default(),
            rotor_connected: Default::default(),
            rotor_rotating: Default::default(),
            rx2_nr_level: Default::default(),
            smeter: Default::default(),
            smeter_tx: Default::default(),
            spe_active: Default::default(),
            spe_connected: Default::default(),
            spe_state: Default::default(),
            thetis_swr_x100: Default::default(),
            tuner_can_tune: Default::default(),
            tuner_connected: Default::default(),
            ub_elements_mm: Default::default(),
            ub_frequency_khz: Default::default(),
            yaesu2_po: Default::default(),
            yaesu2_scan: Default::default(),
            yaesu2_smeter: Default::default(),
            yaesu2_split: Default::default(),
            yaesu2_tuner_state: Default::default(),
            yaesu2_vfo_select: Default::default(),
            yaesu_po: Default::default(),
            yaesu_smeter: Default::default(),
            yaesu_tuner_state: Default::default(),
            // The TCI window (`tci_window`), as the app holds it.
            agc_gain: tci.agc_gain,
            agc_mode: tci.agc_mode,
            apf_enable: tci.apf_enable,
            cw_keyer_speed: tci.cw_keyer_speed,
            mon_volume: tci.mon_volume,
            mute: tci.mute,
            nb_enable: tci.nb_enable,
            rit_enable: tci.rit_enable,
            rit_offset: tci.rit_offset,
            rx2_agc_gain: tci.rx2_agc_gain,
            rx2_agc_mode: tci.rx2_agc_mode,
            rx2_apf_enable: tci.rx2_apf_enable,
            rx2_nb_level: tci.rx2_nb_level,
            rx2_sql_enable: tci.rx2_sql_enable,
            rx2_sql_level: tci.rx2_sql_level,
            rx2_vfo_lock: tci.rx2_vfo_lock,
            rx_balance: tci.rx_balance,
            rx_mute: tci.rx_mute,
            sql_enable: tci.sql_enable,
            sql_level: tci.sql_level,
            tune_drive: tci.tune_drive,
            vfo_lock: tci.vfo_lock,
            xit_enable: tci.xit_enable,
            xit_offset: tci.xit_offset,
            tci_control_changed_at: tci.changed_at,
            // What the app holds by the desktop's rules (`held_fields`).
            frequency_hz: held.frequency_hz,
            mode: held.mode,
            filter_low_hz: held.filter_low_hz,
            filter_high_hz: held.filter_high_hz,
            filter_changed_at: held.filter_changed_at,
            yaesu_mode: y1.mode,
            yaesu_feature_levels: y1.feature_levels,
            yaesu_feature_toggles: y1.feature_toggles,
            yaesu_rf_gain: y1.rf_gain,
            yaesu_squelch: y1.squelch,
            yaesu_control_changed_at: y1.changed_at,
            yaesu2_mode: y2.mode,
            yaesu2_feature_levels: y2.feature_levels,
            yaesu2_feature_toggles: y2.feature_toggles,
            yaesu2_rf_gain: y2.rf_gain,
            yaesu2_squelch: y2.squelch,
            yaesu2_control_changed_at: y2.changed_at,
            yaesu_freq_a: held.yaesu_freq_hz[0],
            yaesu2_freq_a: held.yaesu_freq_hz[1],
            // The server's state, with the same name.
            anf_on: s.anf_on,
            connected: s.connected,
            power_on: s.power_on,
            rx2_anf_on: s.rx2_anf_on,
            tuner_state: s.tuner_state,
            ub_connected: s.ub_connected,
            ub_direction: s.ub_direction,
            vfo_sync: s.vfo_sync,
            yaesu_connected: s.yaesu_connected,
            yaesu2_connected: s.yaesu2_connected,
            amplitec_connected: s.amplitec_connected,
            amplitec_switch_a: s.amplitec_switch_a,
            amplitec_switch_b: s.amplitec_switch_b,
            amplitec_b_on_air: s.amplitec_b_on_air,
            tune_ptt: s.tune_ptt,
            tuner_a_none: s.tuner_a_none,
            playing: s.playing,
            recording: s.recording,
            rx1_enabled: s.rx1_enabled,
            rx2_enabled: s.rx2_enabled,
            rx2_present: s.rx2_present,
            server_signed_agc_gain: s.server_signed_agc_gain,
            thetis_configured: s.thetis_configured,
            // The server's state under another name, or made from it as the desktop does.
            yaesu_tx_power_max: u16::from(s.yaesu_tx_power_max),
            yaesu2_tx_power_max: u16::from(s.yaesu2_tx_power_max),
            rx2_frequency_hz: held.rx2_frequency_hz,
            rx2_mode: s.mode_rx2,
            rx2_filter_low_hz: held.rx2_filter_low_hz,
            rx2_filter_high_hz: held.rx2_filter_high_hz,
            rx2_filter_changed_at: held.rx2_filter_changed_at,
            rx2_smeter: s.smeter_rx2,
            radio_transmits: s.radio_transmits(),
            tune_watts: s.tune_meter.watts(),
            smeter_after_tx: s.tune_meter.after_watts(),
            state_heard: [s.rx2_heard, s.yaesu_heard, s.yaesu2_heard],
            rx_volume: if s.rx_volume_synced { f32::from(s.rx_af_gain) / 100.0 } else { old.rx_volume },
            yaesu_rf_power: y1.rf_power,
            yaesu2_rf_power: y2.rf_power,
            yaesu_scan_active: s.yaesu_scan,
            yaesu_split_active: s.yaesu_split,
            yaesu_in_memory_mode: s.yaesu_vfo_select == 1 || s.yaesu_vfo_select == 2,
            yaesu_radio_mic_gain: u16::from(s.yaesu_mic_gain),
            yaesu2_radio_mic_gain: u16::from(s.yaesu2_mic_gain),
            // What the app sent last.
            spectrum_pan: local.spectrum_pan,
            spectrum_zoom: local.spectrum_zoom,
            spectrum_ref_db: local.view.ref_db,
            spectrum_range_db: local.view.range_db,
            waterfall_contrast: local.view.contrast,
            allow_zoom_below_2x: local.view.allow_zoom_below_2x,
            tx_gain: local.tx_gain,
            vfo_a_volume: local.vfo_a_volume,
            vfo_b_volume: local.vfo_b_volume,
            yaesu_volume: local.yaesu_volume[0],
            yaesu2_volume: local.yaesu_volume[1],
            // Listened to, as on the desktop: the app listens to a Yaesu, and asks for this one's
            // audio (it asks for the chosen radio's only).
            yaesu_enabled: local.yaesu_listening && local.yaesu_enabled[0],
            yaesu2_enabled: local.yaesu_listening && local.yaesu_enabled[1],
            // What the panels remember themselves: kept from poll to poll. The tuning step is the
            // panels' own; the app's screen has its own.
            freq_step_index: old.freq_step_index,
            // What the app does not have (`phone_lacks`).
            // The PTT the app sent last.
            ptt: local.ptt,
            yaesu_ptt_last_sent: local.yaesu_ptt,
            // What the panels remember themselves: kept from poll to poll.
            midi_encoder_hz: old.midi_encoder_hz,
            midi_last_dir_a: old.midi_last_dir_a,
            midi_last_dir_b: old.midi_last_dir_b,
            surface_rotor_target: old.surface_rotor_target,
            surface_tune_asked_at: old.surface_tune_asked_at,
            ub_chosen: old.ub_chosen,
            surface_amplitec_in_use: old.surface_amplitec_in_use,
            surface_tuner_turned_at: old.surface_tuner_turned_at,
            surface_ub_element: old.surface_ub_element,
            tuner_edit: old.tuner_edit,
            // Held in `PanelHeld` (`YaesuHeld::power_pending`), not here.
            yaesu_power_pending: None,
            yaesu_power_pending_at: None,
            yaesu2_power_pending: None,
            yaesu2_power_pending_at: None,
            rx2_spectrum_pan: 0.0,
            rx2_spectrum_range_db: 0.0,
            rx2_spectrum_ref_db: 0.0,
            rx2_spectrum_zoom: 0.0,
            rx2_waterfall_contrast: 0.0,
            vrx1_volume: 0.0,
            vrx2_volume: 0.0,
            vrx1_enabled: false,
            vrx1_filter_high_hz: 0,
            vrx1_filter_low_hz: 0,
            vrx1_freq_hz: 0,
            vrx1_mode: 0,
            vrx1_range_db: 0.0,
            vrx1_ref_db: 0.0,
            vrx1_spectrum_zoom: 0.0,
            vrx2_enabled: false,
            vrx2_filter_high_hz: 0,
            vrx2_filter_low_hz: 0,
            vrx2_freq_hz: 0,
            vrx2_mode: 0,
            vrx2_range_db: 0.0,
            vrx2_ref_db: 0.0,
            vrx2_spectrum_zoom: 0.0,
            // Besides the fields.
            tuners_live: s.tuners_live.clone(),
            tuner_choice: old.tuner_choice,
            rf2k_tuner_setup: s.rf2k_tuner_setup.clone(),
            amplitec_labels: s.amplitec_labels.clone(),
            levels: old.levels,
            span_hz: old.span_hz,
            heard: HeardLevels::of(s),
            binaural: held.tci.binaural,
            shows: local.screen,
        };
        macro_rules! follow {
            ($(($f:ident): $t:ty),* $(,)?) => {
                $(self.$f = s.$f.clone();)*
            };
        }
        crate::with_server_followed_fields!(follow);
    }
}

/// The bits of `now` that differ from `taken` into `held`; its other bits stay (`RadioFields::keep`).
fn keep_bits(now: u32, taken: u32, held: &mut u32) {
    let changed = now ^ taken;
    *held = (*held & !changed) | (now & changed);
}

/// The places of `now` that differ from `taken` into `held`; its other places stay (`RadioFields::keep`).
fn keep_places<const N: usize>(now: &[u8; N], taken: &[u8; N], held: &mut [u8; N]) {
    for ((n, t), h) in now.iter().zip(taken).zip(held.iter_mut()) {
        if n != t {
            *h = *n;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the app sent and the server has not said yet is what a panel reads, from each hold:
    /// the frequency, the mode, a TCI control, the filter and each Yaesu's; the server's values once
    /// the hold is over. The RX volume is the last the server said, also in a poll without one; the
    /// panels' own tuning step stays; the app's PTT is never one of the panels'. Twice.
    #[test]
    fn a_panel_reads_what_the_app_holds() {
        use sdr_remote_core::protocol::ControlId;
        let t0 = std::time::Instant::now();
        let ms = std::time::Duration::from_millis;
        let mut held = PanelHeld::default();
        let mut fields = RadioFields::default();
        let mut s = RadioState::default();
        (s.connected, s.yaesu_connected, s.yaesu2_connected) = (true, true, true);
        for round in 1..=2u64 {
            let t = t0 + ms(60_000 * round);
            (s.frequency_hz, s.mode, s.agc_gain, s.yaesu_rf_gain, s.yaesu2_rf_gain) = (3_600_000, 0, 40, 10, 20);
            held.follow(&s, t);
            held.frequency_sent(7_100_000 + round, t);
            held.mode_sent(1, t);
            held.tci.agc_gain = 70 + round as i16;
            held.control_sent(ControlId::AgcGain, t);
            (held.yaesu[0].rf_gain, held.yaesu[1].rf_gain) = (11, 21);
            held.control_sent(ControlId::YaesuRfGain, t);
            held.control_sent(ControlId::Yaesu2RfGain, t);
            // The filter's hold, with edges the server does not have.
            (s.filter_low_hz, s.filter_high_hz) = (100, 2_900);
            (held.filter_low_hz, held.filter_high_hz) = (300 + round as i32, 2_400 + round as i32);
            held.control_sent(ControlId::FilterHigh, t);
            // The server's RX volume, then a poll that has none: the last one stays.
            (s.rx_af_gain, s.rx_volume_synced) = (37, true);
            // What the panels remember themselves is kept from poll to poll.
            fields.freq_step_index = 3;
            held.follow(&s, t + ms(10));
            fields.take(&s, &held, &PhoneLocal::default());
            assert_eq!(
                (fields.frequency_hz(), fields.mode(), fields.agc_gain(), fields.yaesu_rf_gain(), fields.yaesu2_rf_gain()),
                (7_100_000 + round, 1, 70 + round as i16, 11, 21),
                "round {round}: what was sent"
            );
            assert_eq!((fields.filter_low_hz, fields.filter_high_hz), (300 + round as i32, 2_400 + round as i32), "round {round}: the filter sent");
            assert_eq!((fields.rx_volume, fields.freq_step_index, fields.ptt), (0.37, 3, false), "round {round}: volume, step, no PTT of the app's");
            s.rx_volume_synced = false;
            s.rx_af_gain = 0;
            held.follow(&s, t + ms(30_000));
            fields.take(&s, &held, &PhoneLocal::default());
            assert_eq!(
                (fields.frequency_hz(), fields.mode(), fields.agc_gain(), fields.yaesu_rf_gain(), fields.yaesu2_rf_gain()),
                (3_600_000, 0, 40, 10, 20),
                "round {round}: the server's after the hold"
            );
            assert_eq!((fields.filter_low_hz, fields.filter_high_hz), (100, 2_900), "round {round}: the server's filter after the hold");
            assert_eq!((fields.rx_volume, fields.freq_step_index), (0.37, 3), "round {round}: the last volume the server said, and the step kept");
        }
    }

    /// The functions the app has nothing for, counted by kind: the VRX receivers, the windows it has
    /// no tab for and nine by name. None is there on the phone, however connected it is; every other function is
    /// left to the shared rules.
    #[test]
    fn what_the_app_lacks_is_not_there_and_the_rest_is() {
        let lacking: Vec<_> = RadioFunction::ALL.iter().copied().filter(|f| phone_lacks(*f)).collect();
        let vrx = lacking.iter().filter(|f| f.config_key().starts_with("vrx")).count();
        let windows = lacking.iter().filter(|f| f.config_key().ends_with("_window")).count();
        let by_name = lacking.iter().filter(|f| !f.config_key().starts_with("vrx") && !f.config_key().ends_with("_window")).count();
        assert_eq!((lacking.len(), vrx, windows, by_name), (46, 36, 3, 9), "{lacking:?}");
        // The nine by name, so one cannot stand in for another with the count the same; and
        // functions near them that the app does have.
        use RadioFunction::*;
        let named: Vec<_> = lacking.iter().copied().filter(|f| !f.config_key().starts_with("vrx") && !f.config_key().ends_with("_window")).collect();
        let mut expected = vec![
            Rx2SpectrumZoom, Rx2SpectrumPan, Rx2RefLevel, Rx2SpectrumRange, Rx2WaterfallContrast, Rx1Audio, Rx2Toggle, Record,
            PlayRecording,
        ];
        let order = |f: &RadioFunction| f.config_key();
        let mut named = named;
        named.sort_by_key(order);
        expected.sort_by_key(order);
        assert_eq!(named, expected);
        for has in [Drive, VfoAVolume, VfoATune, Ptt, YaesuPtt, Radio2Ptt, TuneToggle, Radio1BandUp, MicLevel, BandUp, BandDown, Rx2BandUp, Rx2BandDown, Radio1Audio, Radio2Audio, SpectrumZoom, SpectrumPan, RefLevel, SpectrumRange, WaterfallContrast, Rx1Window, Radio1Window, Radio2Window] {
            assert!(!phone_lacks(has), "{has:?}");
        }
        let mut fields = RadioFields::default();
        (fields.connected, fields.thetis_configured, fields.rx2_present, fields.rx2_enabled) = (true, true, true, true);
        (fields.vrx1_enabled, fields.vrx2_enabled, fields.yaesu_connected, fields.yaesu2_connected) = (true, true, true, true);
        for f in RadioFunction::ALL.iter().copied() {
            assert_eq!(fields.front_end_lacks(f), phone_lacks(f), "{f:?}");
            if phone_lacks(f) {
                assert!(!fields.available(f), "{f:?}");
            }
        }
    }

    /// Every command that carries a value the panels read sets it where it goes out, for a screen
    /// and a panel alike; the PTT the app sent is what a PTT key shows. Twice on one object.
    #[test]
    fn a_sent_command_sets_what_the_panels_read() {
        let mut local = PhoneLocal::default();
        let mut fields = RadioFields::default();
        let s = RadioState::default();
        let held = PanelHeld::default();
        for round in 0..2u8 {
            let on = round == 0;
            let v = 0.25 + f32::from(round);
            for c in [
                Command::SetVfoAVolume(v),
                Command::SetVfoBVolume(v + 1.0),
                Command::SetTxGain(v + 2.0),
                Command::SetSpectrumPan(v + 3.0),
                Command::SetSpectrumZoom(v + 6.0),
                Command::SetYaesuVolume(v + 4.0),
                Command::SetYaesu2Volume(v + 5.0),
                Command::SetControl(ControlId::YaesuEnable, u16::from(on)),
                Command::SetControl(ControlId::Yaesu2Enable, u16::from(!on)),
                Command::SetYaesuIsListeningRadio(true),
                Command::SetPtt(on),
                Command::SetYaesuPtt(!on),
                Command::SetYaesu2Ptt(on),
            ] {
                local.command_sent(&c);
            }
            fields.take(&s, &held, &local);
            assert_eq!((fields.vfo_a_volume, fields.vfo_b_volume, fields.tx_gain, fields.spectrum_pan), (v, v + 1.0, v + 2.0, v + 3.0), "round {round}");
            assert_eq!((fields.yaesu_volume, fields.yaesu2_volume, fields.yaesu_enabled, fields.yaesu2_enabled), (v + 4.0, v + 5.0, on, !on), "round {round}");
            assert_eq!((fields.ptt(), fields.yaesu_ptt_last_sent()), (on, [!on, on]), "round {round}");
            assert_eq!(fields.is_on(RadioFunction::Ptt), Some(on), "round {round}: the key shows the PTT sent");
            assert_eq!(fields.spectrum_zoom, v + 6.0, "round {round}: the zoom sent");
            // A radio's audio asked for is listened to only while the app listens to a Yaesu.
            local.command_sent(&Command::SetYaesuIsListeningRadio(false));
            fields.take(&s, &held, &local);
            assert_eq!((fields.yaesu_enabled, fields.yaesu2_enabled), (false, false), "round {round}: the app listens to the SDR");
        }
    }

    /// `keep` writes back only what the panel changed in its frame: a screen's command that came
    /// in between keeps its value, and the panel's own goes in. Twice, with other fields.
    #[test]
    fn keep_writes_back_only_what_the_panel_changed() {
        let s = RadioState::default();
        let local = PhoneLocal::default();
        for round in 0..2u64 {
            let mut held = PanelHeld::default();
            (held.frequency_hz, held.mode, held.yaesu[0].feature_toggles) = (7_100_000 + round, 1, 0);
            let mut f = RadioFields::default();
            f.take(&s, &held, &local);
            let taken = f.clone();
            // A screen's commands while the frame runs.
            held.mode = 3;
            held.tci.rit_offset = 50;
            // The panel's own.
            f.frequency_hz += 100;
            f.yaesu_feature_toggles = 1 << 3;
            f.keep(&taken, &mut held);
            assert_eq!((held.frequency_hz, held.yaesu[0].feature_toggles), (7_100_100 + round, 1 << 3), "round {round}: the panel's");
            assert_eq!((held.mode, held.tci.rit_offset), (3, 50), "round {round}: the screen's");
        }
    }

    /// Of a word of switches and a row of levels, `keep` writes back only the bits and the places the
    /// panel changed: a switch or a level the screen set in the same frame, of the same radio, stays.
    /// Both radios, twice.
    #[test]
    fn keep_writes_back_only_the_bits_and_levels_the_panel_changed() {
        let s = RadioState::default();
        let local = PhoneLocal::default();
        for round in 0..2usize {
            for slot in 0..2 {
                let at = format!("round {round}, radio {}", slot + 1);
                let mut held = PanelHeld::default();
                // In the second round the panel's switch is on before and its level higher.
                held.yaesu[slot].feature_toggles = if round == 0 { 1 << 5 } else { 1 << 5 | 1 << 3 };
                held.yaesu[slot].feature_levels[9] = 4;
                let mut f = RadioFields::default();
                f.take(&s, &held, &local);
                let taken = f.clone();
                // The screen's, while the frame runs: switch 0 on, switch 5 off, level 6.
                held.yaesu[slot].feature_toggles = (held.yaesu[slot].feature_toggles | 1) & !(1 << 5);
                held.yaesu[slot].feature_levels[6] = 30 + round as u8;
                // The panel's own: switch 3 on and level 9 up, then off and down.
                let (toggles, levels) =
                    if slot == 0 { (&mut f.yaesu_feature_toggles, &mut f.yaesu_feature_levels) } else { (&mut f.yaesu2_feature_toggles, &mut f.yaesu2_feature_levels) };
                let (switch, level) = if round == 0 { (1 << 3, 7) } else { (0, 2) };
                *toggles ^= 1 << 3;
                levels[9] = level;
                f.keep(&taken, &mut held);
                assert_eq!(held.yaesu[slot].feature_toggles, 1 | switch, "{at}: the panel's switch and the screen's two");
                assert_eq!((held.yaesu[slot].feature_levels[6], held.yaesu[slot].feature_levels[9]), (30 + round as u8, level), "{at}: the levels");
                assert_eq!(held.yaesu[1 - slot].feature_toggles, 0, "{at}: the other radio");
            }
        }
    }

    /// `keep` is `take`'s part from the holds the other way round, field for field: holds with a
    /// value of their own in every field, taken, kept into empty holds and taken again, give the
    /// same fields. A field `keep` leaves out comes back empty. Over rounds, so a field kept from
    /// another field shows.
    #[test]
    fn keep_gives_back_what_take_reads_from_the_holds() {
        use crate::test_rounds::Other;
        let s = RadioState::default();
        let local = PhoneLocal::default();
        let t = Instant::now();
        for round in 0..4u16 {
            let mut held = PanelHeld::default();
            macro_rules! fill {
                ($(($f:ident, $id:ident): $t:ty $(=> $conv:path)?),* $(,)?) => {
                    let mut idx = 0u16;
                    $( idx += 1; held.tci.$f = <$t as Other>::other(round, idx); )*
                };
            }
            crate::with_tci_window_fields!(fill);
            held.tci.changed_at = Some(t + std::time::Duration::from_millis(u64::from(round) + 1));
            held.frequency_hz = 7_000_000 + u64::from(round);
            held.mode = 3 + round as u8;
            (held.filter_low_hz, held.filter_high_hz) = (100 + i32::from(round), 2_000 + i32::from(round));
            held.filter_changed_at = Some(t + std::time::Duration::from_millis(u64::from(round) + 2));
            (held.rx2_filter_low_hz, held.rx2_filter_high_hz) = (150 + i32::from(round), 2_500 + i32::from(round));
            held.rx2_frequency_hz = 3_700_000 + u64::from(round);
            held.rx2_filter_changed_at = Some(t + std::time::Duration::from_millis(u64::from(round) + 3));
            held.yaesu_freq_hz = [14_200_000 + u64::from(round), 7_100_000 + u64::from(round)];
            for (i, y) in held.yaesu.iter_mut().enumerate() {
                let n = round as u8 * 10 + i as u8 * 5 + 1;
                y.mode = n;
                y.feature_levels = [n + 1; 16];
                y.feature_toggles = u32::from(n) << 4 | 1;
                y.rf_gain = u16::from(n) + 2;
                y.squelch = u16::from(n) + 3;
                y.rf_power = u16::from(n) + 4;
                y.changed_at = Some(t + std::time::Duration::from_millis(u64::from(n)));
            }
            let mut first = RadioFields::default();
            first.take(&s, &held, &local);
            // Read from the holds, not the server (which says none of these): a field both sides of
            // the round trip read from the same wrong place shows here.
            assert_eq!(
                (first.rx2_filter_low_hz, first.rx2_filter_high_hz, first.rx2_filter_changed_at, first.yaesu_rf_power, first.yaesu2_rf_power, first.rx2_frequency_hz),
                (held.rx2_filter_low_hz, held.rx2_filter_high_hz, held.rx2_filter_changed_at, held.yaesu[0].rf_power, held.yaesu[1].rf_power, held.rx2_frequency_hz),
                "round {round}: from the holds"
            );
            assert_eq!((first.filter_low_hz, first.filter_high_hz, first.binaural), (held.filter_low_hz, held.filter_high_hz, held.tci.binaural), "round {round}");
            let mut back = PanelHeld::default();
            first.keep(&RadioFields::default(), &mut back);
            let mut second = RadioFields::default();
            second.take(&s, &back, &local);
            assert_eq!(format!("{second:?}"), format!("{first:?}"), "round {round}");
        }
    }
}
