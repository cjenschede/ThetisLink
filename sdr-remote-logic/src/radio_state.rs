// SPDX-License-Identifier: GPL-2.0-or-later
//! What a front-end knows about a radio function right now: where a position function stands
//! (0..1, the inverse of `run_absolute`), whether a switch is on, and the text a screen shows.
//! For a turning control on a position function, and for the screens of a control surface. One
//! place for every front-end: it gives its fields and what only it knows ([`RadioView`]), and what a
//! function shows follows from that. Recorded in the client (`radio_state_record.txt`).

use crate::panel_levels::{LevelShown, PanelLevels};
use crate::radio_names::*;
use crate::radio_function::tuner_setting;
use sdr_remote_core::tuner_settings::{TuneFailure, TunerLive, TunerSetting};
use sdr_remote_surface::antenna::{antenna_state, AntennaState};
use sdr_remote_surface::{Equipment, RadioFunction};
use std::time::Instant;

/// What a front-end knows besides the fields of [`crate::with_radio_host_fields`], and the functions
/// only read: one list for the trait here and for each front-end's implementation.
#[macro_export]
macro_rules! with_radio_view_fields {
    ($m:ident) => {
        $crate::with_radio_view_fields! { @list [$m] }
    };
    // With what comes before the list (`with_all_radio_fields`).
    (@list [$($m:tt)+] $($pre:tt)*) => {
        $($m)+! {
        $($pre)*
        (amplitec_b_on_air): bool,
        (amplitec_connected): bool,
        (amplitec_switch_a): u8,
        (amplitec_switch_b): u8,
        (other_tx): bool,
        (playing): bool,
        (ptt): bool,
        (radio_transmits): bool,
        (recording): bool,
        (rf2k_antenna_number): u8,
        (rf2k_antenna_type): u8,
        (rf2k_band): u8,
        (rf2k_current_x10): u16,
        (rf2k_forward_w): u16,
        (rf2k_held_power_w): u16,
        (rf2k_frequency_khz): u16,
        (rf2k_swr_x100): u16,
        (rf2k_temperature_x10): u16,
        (rf2k_tuner_mode): u8,
        (rotor_angle_x10): u16,
        (rotor_rotating): bool,
        (rx1_enabled): bool,
        (rx2_enabled): bool,
        (rx2_present): bool,
        (rx2_smeter): f32,
        (server_signed_agc_gain): bool,
        (smeter): f32,
        (smeter_after_tx): bool,
        (smeter_tx): bool,
        (thetis_swr_x100): u16,
        (tune_watts): Option<f32>,
        (tune_ptt): Option<u8>,
        (tuner_a_none): bool,
        (state_heard): [bool; 3],
        (surface_amplitec_in_use): [Option<(u8, u8)>; 2],
        (surface_tuner_turned_at): Option<Instant>,
        (surface_ub_element): u8,
        (tuner_edit): Option<$crate::radio_state::TunerEdit>,
        (thetis_configured): bool,
        (ub_elements_mm): [u16; 6],
        (vrx1_enabled): bool,
        (vrx1_filter_high_hz): i32,
        (vrx1_filter_low_hz): i32,
        (vrx1_freq_hz): u64,
        (vrx1_mode): u8,
        (vrx1_range_db): f32,
        (vrx1_ref_db): f32,
        (vrx1_spectrum_zoom): f32,
        (vrx2_enabled): bool,
        (vrx2_filter_high_hz): i32,
        (vrx2_filter_low_hz): i32,
        (vrx2_freq_hz): u64,
        (vrx2_mode): u8,
        (vrx2_range_db): f32,
        (vrx2_ref_db): f32,
        (vrx2_spectrum_zoom): f32,
        (yaesu2_enabled): bool,
        (yaesu2_feature_levels): [u8; 16],
        (yaesu2_feature_toggles): u32,
        (yaesu2_po): u8,
        (yaesu2_smeter): u16,
        (yaesu2_tx_power_max): u16,
        (yaesu2_vfo_select): u8,
        (yaesu_enabled): bool,
        (yaesu_feature_levels): [u8; 16],
        (yaesu_feature_toggles): u32,
        (yaesu_in_memory_mode): bool,
        (yaesu_po): u8,
        (yaesu_ptt_last_sent): [bool; 2],
        (yaesu_smeter): u16,
        (yaesu_tx_power_max): u16
        }
    };
}

/// The full scale of the transmit power on a meter, in watts: TL's meters and the bar on a
/// panel's dial.
pub const METER_FULL_WATTS: f32 = 100.0;
/// From this share of the bar on a level is red.
pub const LEVEL_RED: f32 = 0.8;

macro_rules! getters {
    ($(($get:ident $(, $set:ident)?): $t:ty),* $(,)?) => {
        $( fn $get(&self) -> $t; )*
    };
}

/// Which VFO the Ultrabeam follows, by the Amplitec: the VFO whose port is switched to the antenna
/// named the Ultrabeam (among port A's six names), VFO A otherwise.
pub fn ub_track_vfo(h: &impl RadioView) -> (u64, &'static str) {
    for ub_pos in 1..=6u8 {
        let Some(name) = h.amplitec_name(ub_pos, 0) else { continue };
        let lower = name.to_lowercase();
        if lower.contains("ultrabeam") || lower.contains("ultra beam") || lower.contains("ub") {
            if h.amplitec_switch_b() == ub_pos {
                return (h.rx2_frequency_hz(), "VFO B");
            }
            if h.amplitec_switch_a() == ub_pos {
                return (h.frequency_hz(), "VFO A");
            }
            // The Ultrabeam is named, but neither port is switched to it.
            break;
        }
    }
    (h.frequency_hz(), "VFO A")
}

/// A front-end as the radio functions read it: its fields, what only it knows, and from those what a
/// function shows. [`crate::radio_function::RadioHost`] adds what sets and sends.
pub trait RadioView {
    crate::with_radio_host_fields!(getters);
    crate::with_radio_view_fields!(getters);

    /// The antenna tuners of the server, each with its settings and whether its board is there.
    fn tuners_live(&self) -> &[TunerLive];
    /// The antenna tuner chosen, by its place and its name.
    fn tuner_choice(&self) -> Option<&(u8, String)>;
    /// The set-up of the RF2K-S tuner as the amplifier names it.
    fn rf2k_tuner_setup(&self) -> &str;
    /// The names of the Amplitec's antennas as the server sends them: port A's six, then B's.
    fn amplitec_labels(&self) -> &str;
    /// Whether the window of a window key is open, and whether it can be opened or closed now;
    /// `None` for another function.
    fn window_open(&self, f: RadioFunction) -> Option<bool>;
    fn window_usable(&self, f: RadioFunction) -> Option<bool>;
    /// Whether there is something ticked to record, and something recorded to play.
    fn record_usable(&self) -> bool;
    fn play_usable(&self) -> bool;
    /// The level of a level function's source now, on or not; `None` for another function.
    fn source_level(&self, f: RadioFunction) -> Option<f32>;
    /// The level of the microphone as it goes to transmitter `target` (0 the SDR, 1 radio 1, 2 radio 2).
    fn mic_level(&self, target: u8) -> f32;
    /// The levels taken in for the panels.
    fn panel_levels(&self) -> &PanelLevels;
    /// The width (Hz) the spectrum of RX1 or RX2 (`rx2`) shows, 0 while it is not known.
    fn view_span_hz(&self, rx2: bool) -> f64;
    /// The width (Hz) the spectrum of VRX `vrx` (1 or 2) shows.
    fn vrx_view_span_hz(&self, vrx: u8) -> f64;
    /// "Normal" in the language of the screen: the Ultrabeam's own direction.
    fn normal_text(&self) -> String;
    /// Whether this front-end has nothing for a function (the app has no VRX): then it is not there.
    fn front_end_lacks(&self, _f: RadioFunction) -> bool {
        false
    }

    /// The level of a level function now; `None` for another function, and for a source whose audio
    /// this client does not ask for. Not told from the level itself: concealed audio keeps that up.
    fn audio_level(&self, f: RadioFunction) -> Option<f32> {
        use RadioFunction::*;
        let on = match f {
            MicLevel => true,
            Rx1Level => self.thetis_configured() && self.rx1_enabled(),
            Rx2Level => self.thetis_configured() && self.rx2_enabled(),
            Vrx1Level => self.thetis_configured() && self.vrx1_enabled(),
            Vrx2Level => self.thetis_configured() && self.vrx2_enabled(),
            Radio1Level => self.yaesu_enabled(),
            Radio2Level => self.yaesu2_enabled(),
            _ => false,
        };
        self.source_level(f).filter(|_| on)
    }

    /// The level a panel shows for a level function and whether it is the microphone's: while this
    /// client transmits, the level of that transmitter's receiver is the microphone's, also with its
    /// audio off. Else `audio_level`.
    fn panel_level(&self, f: RadioFunction) -> Option<(f32, bool)> {
        use RadioFunction::*;
        let ptt = match f {
            Rx1Level => Some(Ptt),
            Radio1Level => Some(YaesuPtt),
            Radio2Level => Some(Radio2Ptt),
            _ => None,
        };
        match ptt.filter(|ptt| self.is_on(*ptt) == Some(true)).and_then(|ptt| ptt.ptt_target()) {
            Some(target) => Some((self.mic_level(target), true)),
            None => self.audio_level(f).map(|level| (level, false)),
        }
    }

    /// What a panel shows for a level function, bar and number from one state; `None` as `panel_level`.
    fn level_shown(&self, f: RadioFunction) -> Option<LevelShown> {
        self.panel_level(f).map(|(level, mic)| self.panel_levels().shown(f, level, mic))
    }

    /// The range a linear position function runs over, bottom to top: one place for
    /// `run_absolute` (`linear`) and for `position` (`linear_position`).
    fn linear_range(&self, f: RadioFunction) -> Option<(f32, f32)> {
        match f {
            RadioFunction::Drive => Some((0.0, 100.0)),
            RadioFunction::SqlLevel | RadioFunction::Rx2SqlLevel => Some((0.0, sdr_remote_core::SQL_LEVEL_MAX as f32)),
            RadioFunction::CwSpeed => Some((1.0, 60.0)),
            RadioFunction::TuneDrive => Some((0.0, 100.0)),
            RadioFunction::MonVolume => Some((-40.0, 0.0)),
            RadioFunction::RxBalance => Some((-40.0, 40.0)),
            RadioFunction::YaesuRfGain => Some((0.0, 255.0)),
            RadioFunction::YaesuMicGain | RadioFunction::Radio2MicGain => Some((0.0, 100.0)),
            RadioFunction::YaesuSquelch | RadioFunction::Radio2Squelch => Some((0.0, 100.0)),
            RadioFunction::Radio2RfGain => Some((0.0, 255.0)),
            // The power slider's own range: 5 W up to the band's maximum (100 when unknown).
            RadioFunction::YaesuRfPower => Some((5.0, yaesu_power_max(self.yaesu_tx_power_max()) as f32)),
            RadioFunction::Radio2RfPower => Some((5.0, yaesu_power_max(self.yaesu2_tx_power_max()) as f32)),
            RadioFunction::AgcGain | RadioFunction::Rx2AgcGain => {
                let range = sdr_remote_core::agc_gain_range(self.server_signed_agc_gain());
                Some((*range.start(), *range.end()))
            }
            _ => None,
        }
    }

    /// The value of a linear position function at `frac`.
    fn linear(&self, f: RadioFunction, frac: f32) -> f32 {
        let (lo, hi) = self.linear_range(f).unwrap_or((0.0, 1.0));
        lo + frac * (hi - lo)
    }

    fn linear_position(&self, f: RadioFunction, value: f32) -> Option<f32> {
        self.linear_range(f).map(|(lo, hi)| fraction_in(value, lo, hi))
    }

    /// Whether the server said in this session what a function shows or goes on from. It says the
    /// state of RX2 and of a Yaesu only to who asks for it, and until then the fields hold start
    /// values or those of the last session: not to be shown, nor to start a step from. True for a
    /// function that needs no such state (`RadioFunction::state_of`).
    fn heard(&self, f: RadioFunction) -> bool {
        f.state_of().map_or(true, |of| self.state_heard()[of as usize])
    }

    /// Where a position function stands now, 0..1, from the same field the screen shows -
    /// so a step goes on from what is on the screen, also after a change with the mouse or
    /// from another client. `None` for a function that is not a position (and for the
    /// position functions with a step of their own in `run_relative`). No catch-all arm.
    fn position(&self, f: RadioFunction) -> Option<f32> {
        use RadioFunction::*;
        if !self.heard(f) {
            return None;
        }
        match f {
            Ptt => None,
            VfoATune => None,
            VfoBTune => None,
            Vrx1Tune => None,
            Vrx2Tune => None,
            Radio1Tune => None,
            Radio2Tune => None,
            MasterVolume => Some(self.rx_volume().clamp(0.0, 1.0)),
            VfoAVolume => Some(log_volume_fraction(self.vfo_a_volume())),
            VfoBVolume => Some(log_volume_fraction(self.vfo_b_volume())),
            Vrx1Volume => Some(log_volume_fraction(self.vrx1_volume())),
            Vrx2Volume => Some(log_volume_fraction(self.vrx2_volume())),
            YaesuVolume => Some(log_volume_fraction(self.yaesu_volume())),
            Radio2Volume => Some(log_volume_fraction(self.yaesu2_volume())),
            TxGain => Some(crate::commands::fraction_of_tx_gain(self.tx_gain())),
            Drive => self.linear_position(f, self.drive_level() as f32),
            ModeCycle => None,
            BandUp => None,
            BandDown => None,
            Rx2BandUp => None,
            Rx2BandDown => None,
            Radio1BandUp => None,
            Radio1BandDown => None,
            Radio2BandUp => None,
            Radio2BandDown => None,
            Rf2kShowFrequency | Rf2kSwr | Rf2kTemperature | Rf2kCurrent | Rf2kPower | Rf2kAnt1 | Rf2kAnt2 | Rf2kAnt3
            | Rf2kAnt4 | Rf2kAntExt | Rf2kAntToggle | Rf2kTunerBypass | Rf2kTunerReset | Rf2kTunerStore | Rf2kErrorReset | UltrabeamStep | UltrabeamBand
            | UltrabeamGo | UltrabeamBand40m | UltrabeamBand30m | UltrabeamBand20m | UltrabeamBand17m | UltrabeamBand15m | UltrabeamBand12m | UltrabeamBand10m
            | UltrabeamBand6m | UltrabeamElements | TunerYellow | TunerThreshold | TunerTunedBelow | TunerHysteresis | TunerMinPress | TunerMinTune
            | Rx1Window | Rx2Window | Vrx1Window | Vrx2Window | Radio1Window | Radio2Window
            | MicLevel | Rx1Level | Rx2Level | Vrx1Level | Vrx2Level | Radio1Level | Radio2Level | Record | PlayRecording
            | TunerSelect | Vrx1ModeLsb | Vrx1ModeUsb | Vrx1ModeAm | Vrx1ModeFm | Vrx2ModeLsb | Vrx2ModeUsb | Vrx2ModeAm | Vrx2ModeFm
            | Vrx1CopyVfo | Vrx1SpectrumZoom | Vrx1SpectrumRange | Vrx1RefLevel | Vrx1FilterWiden | Vrx1FilterNarrow
            | Vrx2CopyVfo | Vrx2SpectrumZoom | Vrx2SpectrumRange | Vrx2RefLevel | Vrx2FilterWiden | Vrx2FilterNarrow
            | Rx1Meter | Rx2Meter | Vrx1Meter | Vrx2Meter | Radio1Meter | Radio2Meter => None,
            NrToggle => None,
            AnfToggle => None,
            Rx2Toggle => None,
            VfoSwap => None,
            PowerToggle => None,
            MicAgcToggle => None,
            FreqStepUp => None,
            FreqStepDown => None,
            SpectrumZoom => None,
            SpectrumPan => None,
            RefLevel => None,
            WaterfallContrast => None,
            Rx2SpectrumZoom => None,
            Rx2SpectrumPan => None,
            Rx2RefLevel => None,
            SpectrumRange | Rx2SpectrumRange => None,
            Rx2WaterfallContrast => None,
            FilterWiden => None,
            FilterNarrow => None,
            NrLevel => None,
            AgcMode => None,
            AgcGain => self.linear_position(f, self.agc_gain() as f32),
            NbToggle => None,
            ApfToggle => None,
            VfoLock => None,
            RitToggle => None,
            RitOffset => None,
            XitToggle => None,
            XitOffset => None,
            SqlToggle => None,
            SqlLevel => self.linear_position(f, self.sql_level() as f32),
            Rx2SqlLevel => self.linear_position(f, self.rx2_sql_level() as f32),
            Rx2AgcGain => self.linear_position(f, self.rx2_agc_gain() as f32),
            Rx2NrToggle | Rx2NbToggle | Rx2AnfToggle | Rx2ApfToggle | Rx2AgcMode | Rx2FilterWiden | Rx2FilterNarrow | Rx2SqlToggle
            | Rx2VfoLock | Rx2ModeLsb | Rx2ModeUsb | Rx2ModeCwL | Rx2ModeCwU | Rx2ModeFm | Rx2ModeAm | Rx2ModeDigU | Rx2ModeDigL => None,
            Rx2ShowFrequency | Vrx1ShowFrequency | Vrx2ShowFrequency | Rx2ModeCycle | Rx2NrLevel | Rx1ShowFrequency | Vrx1ModeCycle | Vrx2ModeCycle => None,
            CwSpeed => self.linear_position(f, self.cw_keyer_speed() as f32),
            TuneToggle => None,
            TuneDrive => self.linear_position(f, self.tune_drive() as f32),
            MuteAll => None,
            Rx1Mute => None,
            MonVolume => self.linear_position(f, self.mon_volume() as f32),
            RxBalance => self.linear_position(f, self.rx_balance() as f32),
            YaesuRfGain => self.linear_position(f, self.yaesu_rf_gain() as f32),
            YaesuMicGain => self.linear_position(f, self.yaesu_radio_mic_gain() as f32),
            YaesuPtt => None,
            Radio2Ptt => None,
            YaesuSquelch => self.linear_position(f, self.yaesu_squelch() as f32),
            YaesuRfPower => self.linear_position(f, self.yaesu_rf_power() as f32),
            Radio2RfGain => self.linear_position(f, self.yaesu2_rf_gain() as f32),
            Radio2Squelch => self.linear_position(f, self.yaesu2_squelch() as f32),
            Radio2RfPower => self.linear_position(f, self.yaesu2_rf_power() as f32),
            TunerTune => None,
            TunerAbort => None,
            SpeTune => None,
            Rf2kTune => None,
            AmplitecA1 => None,
            AmplitecA2 => None,
            AmplitecA3 => None,
            AmplitecA4 => None,
            AmplitecA5 => None,
            AmplitecA6 => None,
            AmplitecAStep => None,
            AmplitecB1 => None,
            AmplitecB2 => None,
            AmplitecB3 => None,
            AmplitecB4 => None,
            AmplitecB5 => None,
            AmplitecB6 => None,
            AmplitecBStep => None,
            RotorTarget => None,
            RotorGo => None,
            RotorStop => None,
            Radio1ModeCycle => None,
            Radio1AtuTune => None,
            Radio1Atu => None,
            Radio1AEqualsB => None,
            Radio1Split => None,
            Radio1VfoAB => None,
            Radio2ModeCycle => None,
            Radio2AtuTune => None,
            Radio2Atu => None,
            Radio2AEqualsB => None,
            Radio2Split => None,
            Radio2VfoAB => None,
            Radio2MicGain => self.linear_position(f, self.yaesu2_radio_mic_gain() as f32),
            Rx1Audio | Vrx1Audio | Vrx2Audio | Radio1Audio | Radio2Audio | VfoSync | Radio1Att | Radio1BkIn | Radio1Nar | Radio1Dnf | Radio1Agc | Radio1Ipo | Radio1Rit | Radio1Xit | Radio1ClarClear | Radio1MemUp | Radio1MemDown | Radio1Scan | Radio1VfoMem | Radio2Att | Radio2BkIn | Radio2Nar | Radio2Dnf | Radio2Agc | Radio2Ipo | Radio2Rit | Radio2Xit | Radio2ClarClear | Radio2MemUp | Radio2MemDown | Radio2Scan | Radio2VfoMem | SpePowerToggle | SpeOperate | SpeDriveUp | SpeDriveDown | Rf2kOperate | Rf2kDriveUp | Rf2kDriveDown | UltrabeamSync | Ultrabeam180 => None,
            ModeLsb | ModeUsb | ModeCwL | ModeCwU | ModeFm | ModeAm | ModeDigU | ModeDigL | Radio1ModeLsb | Radio1ModeUsb | Radio1ModeCwL | Radio1ModeCwU | Radio1ModeFm | Radio1ModeAm | Radio1ModeDigU | Radio1ModeDigL | Radio2ModeLsb | Radio2ModeUsb | Radio2ModeCwL | Radio2ModeCwU | Radio2ModeFm | Radio2ModeAm | Radio2ModeDigU | Radio2ModeDigL => None,
        }
    }

    /// Whether a piece of equipment is there: the SDR and its receivers and the Yaesu slots as
    /// TL shows their windows (`snap_is_available`), a device on the server while it is
    /// connected (as the buttons of its tab can be used). Leaves out the link to the server.
    fn equipment_present(&self, e: Equipment) -> bool {
        match e {
            Equipment::Local => true,
            Equipment::Sdr | Equipment::Vrx1 => self.thetis_configured(),
            Equipment::Rx2 | Equipment::Vrx2 => self.thetis_configured() && self.rx2_present(),
            Equipment::Radio1 => self.yaesu_connected(),
            Equipment::Radio2 => self.yaesu2_connected(),
            Equipment::Amplitec => self.amplitec_connected(),
            Equipment::Tuner => self.tuner_connected(),
            Equipment::Spe => self.spe_connected(),
            Equipment::Rf2k => self.rf2k_connected(),
            Equipment::Ultrabeam => self.ub_connected(),
            Equipment::Rotor => self.rotor_connected(),
        }
    }

    /// Whether a function can be used now: its equipment is there and, except for the client's
    /// own, the server is connected. The SPE power key also while the SPE is not connected (it
    /// switches it on), as long as the server has one. Whether the equipment's state allows
    /// it (operate, a tuner for this antenna) is not asked here.
    fn available(&self, f: RadioFunction) -> bool {
        if self.front_end_lacks(f) {
            return false;
        }
        let e = f.equipment();
        if e == Equipment::Local {
            return true;
        }
        if f == RadioFunction::SpePowerToggle {
            return self.connected() && self.spe_active();
        }
        // The client's own windows also without the server, so one can always be closed.
        if let Some(usable) = self.window_usable(f) {
            return usable;
        }
        // The settings and the yellow wire are those of the chosen tuner, which need not be the one
        // of the antenna in use (`tuner_connected`).
        if f == RadioFunction::TunerYellow || tuner_setting(f).is_some() {
            return self.connected() && self.tuner_on_panel().is_some();
        }
        if f == RadioFunction::TunerSelect {
            return self.connected() && self.tuners_live().iter().any(|t| t.connected);
        }
        self.connected() && self.equipment_present(e)
    }

    /// Whether a switch function is on; `None` for a function that is not a switch, and while the
    /// server did not say it yet. A PTT is the client's own latch.
    fn is_on(&self, f: RadioFunction) -> Option<bool> {
        (self.heard(f) || f.ptt_target().is_some()).then(|| self.is_on_now(f)).flatten()
    }

    /// Whether a function is a switch, also before its state is known.
    fn is_switch(&self, f: RadioFunction) -> bool {
        self.is_on_now(f).is_some()
    }

    /// No catch-all arm.
    fn is_on_now(&self, f: RadioFunction) -> Option<bool> {
        use RadioFunction::*;
        match f {
            Ptt => Some(self.ptt()),
            VfoATune => None,
            VfoBTune => None,
            Vrx1Tune => None,
            Vrx2Tune => None,
            Radio1Tune => None,
            Radio2Tune => None,
            MasterVolume => None,
            VfoAVolume => None,
            VfoBVolume => None,
            Vrx1Volume => None,
            Vrx2Volume => None,
            YaesuVolume => None,
            Radio2Volume => None,
            TxGain => None,
            Drive => None,
            ModeCycle => None,
            BandUp => None,
            BandDown => None,
            Rx2BandUp => None,
            Rx2BandDown => None,
            Radio1BandUp => None,
            Radio1BandDown => None,
            Radio2BandUp => None,
            Radio2BandDown => None,
            NrToggle => Some(self.nr_level() > 0),
            Rx2NrToggle => Some(self.rx2_nr_level() > 0),
            Rx2NbToggle => Some(self.rx2_nb_level() > 0),
            Rx2AnfToggle => Some(self.rx2_anf_on()),
            Rx2ApfToggle => Some(self.rx2_apf_enable()),
            Rx2SqlToggle => Some(self.rx2_sql_enable()),
            Rx2VfoLock => Some(self.rx2_vfo_lock()),
            Rx2ShowFrequency | Vrx1ShowFrequency | Vrx2ShowFrequency | Rx2ModeCycle | Rx2NrLevel | Rx1ShowFrequency | Vrx1ModeCycle | Vrx2ModeCycle => None,
            Rx2AgcMode | Rx2AgcGain | Rx2FilterWiden | Rx2FilterNarrow | Rx2SqlLevel => None,
            AnfToggle => Some(self.anf_on()),
            Rx2Toggle => Some(self.rx2_enabled()),
            VfoSwap => None,
            PowerToggle => Some(self.power_on()),
            MicAgcToggle => Some(self.agc_enabled()),
            FreqStepUp => None,
            FreqStepDown => None,
            SpectrumZoom => None,
            SpectrumPan => None,
            RefLevel => None,
            WaterfallContrast => None,
            Rx2SpectrumZoom => None,
            Rx2SpectrumPan => None,
            Rx2RefLevel => None,
            SpectrumRange | Rx2SpectrumRange => None,
            Rx2WaterfallContrast => None,
            FilterWiden => None,
            FilterNarrow => None,
            NrLevel => None,
            AgcMode => None,
            AgcGain => None,
            NbToggle => Some(self.nb_enable()),
            ApfToggle => Some(self.apf_enable()),
            VfoLock => Some(self.vfo_lock()),
            RitToggle => Some(self.rit_enable()),
            RitOffset => None,
            XitToggle => Some(self.xit_enable()),
            XitOffset => None,
            SqlToggle => Some(self.sql_enable()),
            SqlLevel => None,
            CwSpeed => None,
            TuneToggle => None,
            TuneDrive => None,
            MuteAll => Some(self.mute()),
            Rx1Mute => Some(self.rx_mute()),
            MonVolume => None,
            RxBalance => None,
            YaesuRfGain => None,
            YaesuMicGain => None,
            YaesuPtt => Some(self.yaesu_ptt_last_sent()[0]),
            Radio2Ptt => Some(self.yaesu_ptt_last_sent()[1]),
            YaesuSquelch => None,
            YaesuRfPower => None,
            Radio2RfGain => None,
            Radio2Squelch => None,
            Radio2RfPower => None,
            TunerTune => self.tuner_key_now().0,
            TunerAbort => None,
            SpeTune => None,
            Rf2kTune => None,
            AmplitecA1 | AmplitecA2 | AmplitecA3 | AmplitecA4 | AmplitecA5 | AmplitecA6 | AmplitecB1 | AmplitecB2 | AmplitecB3 | AmplitecB4
            | AmplitecB5 | AmplitecB6 => Some(
                amplitec_key_state(f, self.amplitec_switch_a(), self.amplitec_switch_b()) == Some(AntennaState::Active),
            ),
            AmplitecAStep => None,
            AmplitecBStep => None,
            RotorTarget => None,
            RotorGo => Some(self.rotor_rotating()),
            RotorStop => None,
            Radio1ModeCycle => None,
            Radio1AtuTune => Some(self.yaesu_tuner_state() == 2),
            Radio1Atu => Some(self.yaesu_tuner_state() == 1),
            Radio1AEqualsB => None,
            Radio1Split => Some(self.yaesu_split_active()),
            Radio1VfoAB => None,
            Radio2ModeCycle => None,
            Radio2AtuTune => Some(self.yaesu2_tuner_state() == 2),
            Radio2Atu => Some(self.yaesu2_tuner_state() == 1),
            Radio2AEqualsB => None,
            Radio2Split => Some(self.yaesu2_split()),
            Radio2VfoAB => None,
            Radio2MicGain => None,
            Rx1Audio => Some(self.rx1_enabled()),
            Vrx1Audio => Some(self.vrx1_enabled()),
            Vrx2Audio => Some(self.vrx2_enabled()),
            Radio1Audio => Some(self.yaesu_enabled()),
            Radio2Audio => Some(self.yaesu2_enabled()),
            VfoSync => Some(self.vfo_sync()),
            Radio1Att | Radio1BkIn | Radio1Nar | Radio1Dnf | Radio1Rit | Radio1Xit => {
                yaesu_switch_bit(f).map(|bit| self.yaesu_switches(0).0 & (1 << bit) != 0)
            }
            Radio2Att | Radio2BkIn | Radio2Nar | Radio2Dnf | Radio2Rit | Radio2Xit => {
                yaesu_switch_bit(f).map(|bit| self.yaesu_switches(1).0 & (1 << bit) != 0)
            }
            Radio1Scan => Some(self.yaesu_scan_active()),
            Radio2Scan => Some(self.yaesu2_scan()),
            Radio1VfoMem => Some(self.yaesu_in_memory_mode()),
            Radio1Agc | Radio1Ipo | Radio1ClarClear | Radio1MemUp | Radio1MemDown => None,
            // Memory and memory tune, as radio 1 (`sync_state`).
            Radio2VfoMem => Some(matches!(self.yaesu2_vfo_select(), 1 | 2)),
            Radio2Agc | Radio2Ipo | Radio2ClarClear | Radio2MemUp | Radio2MemDown => None,
            SpePowerToggle => Some(self.spe_connected() && self.spe_state() != 0),
            SpeOperate => Some(self.spe_state() == 2),
            Rf2kOperate => Some(self.rf2k_operate()),
            Rf2kErrorReset => Some(self.rf2k_error_state() != 0),
            SpeDriveUp | SpeDriveDown | Rf2kDriveUp | Rf2kDriveDown | UltrabeamSync => None,
            Ultrabeam180 => Some(matches!(self.ub_direction(), 1 | 2)),
            // Lit while the antenna is on that band, or the amplifier on that antenna.
            UltrabeamBand40m | UltrabeamBand30m | UltrabeamBand20m | UltrabeamBand17m | UltrabeamBand15m | UltrabeamBand12m | UltrabeamBand10m | UltrabeamBand6m => {
                Some(f.ultrabeam_band() == Some(band_label(self.ub_frequency_khz() as u64 * 1000)))
            }
            Rf2kAnt1 | Rf2kAnt2 | Rf2kAnt3 | Rf2kAnt4 | Rf2kAntExt => Some(f.rf2k_antenna() == Some(self.rf2k_antenna())),
            Rf2kTunerBypass => Some(self.rf2k_bypassed()),
            Rf2kShowFrequency | Rf2kSwr | Rf2kTemperature | Rf2kCurrent | Rf2kPower | Rf2kAntToggle | Rf2kTunerReset | Rf2kTunerStore
            | UltrabeamStep | UltrabeamBand | UltrabeamGo | UltrabeamElements | TunerYellow | TunerThreshold | TunerTunedBelow | TunerHysteresis | TunerMinPress | TunerMinTune => None,
            Rx1Window | Rx2Window | Vrx1Window | Vrx2Window | Radio1Window | Radio2Window => self.window_open(f),
            MicLevel | Rx1Level | Rx2Level | Vrx1Level | Vrx2Level | Radio1Level | Radio2Level => None,
            Record => Some(self.recording()),
            PlayRecording => Some(self.playing()),
            TunerSelect
            | Vrx1CopyVfo | Vrx1SpectrumZoom | Vrx1SpectrumRange | Vrx1RefLevel | Vrx1FilterWiden | Vrx1FilterNarrow
            | Vrx2CopyVfo | Vrx2SpectrumZoom | Vrx2SpectrumRange | Vrx2RefLevel | Vrx2FilterWiden | Vrx2FilterNarrow
            | Rx1Meter | Rx2Meter | Vrx1Meter | Vrx2Meter | Radio1Meter | Radio2Meter => None,
            // Lit while the radio is in that mode.
            ModeLsb | ModeUsb | ModeCwL | ModeCwU | ModeFm | ModeAm | ModeDigU | ModeDigL | Radio1ModeLsb | Radio1ModeUsb | Radio1ModeCwL | Radio1ModeCwU | Radio1ModeFm | Radio1ModeAm | Radio1ModeDigU | Radio1ModeDigL | Radio2ModeLsb | Radio2ModeUsb | Radio2ModeCwL | Radio2ModeCwU | Radio2ModeFm | Radio2ModeAm | Radio2ModeDigU | Radio2ModeDigL | Rx2ModeLsb | Rx2ModeUsb | Rx2ModeCwL | Rx2ModeCwU | Rx2ModeFm | Rx2ModeAm | Rx2ModeDigU | Rx2ModeDigL
            | Vrx1ModeLsb | Vrx1ModeUsb | Vrx1ModeAm | Vrx1ModeFm | Vrx2ModeLsb | Vrx2ModeUsb | Vrx2ModeAm | Vrx2ModeFm => f.mode().and_then(|(radio, _)| f.is_mode(self.mode_of_radio(radio))),
        }
    }

    /// The RX2 filter edges, or RX1's while RX2's are not known (0/0: Thetis may not answer
    /// ZZRL/ZZRH). One rule for the RX2 window and the panel.
    fn rx2_filter_edges(&self) -> (i32, i32) {
        if self.rx2_filter_low_hz() != 0 || self.rx2_filter_high_hz() != 0 {
            (self.rx2_filter_low_hz(), self.rx2_filter_high_hz())
        } else {
            (self.filter_low_hz(), self.filter_high_hz())
        }
    }

    /// The mode a radio is in (0 the SDR, 1 and 2 the Yaesu slots, 3 the SDR's RX2, 4 and 5 VRX1 and
    /// VRX2), as the radios number it.
    fn mode_of_radio(&self, radio: u8) -> u8 {
        match radio {
            1 => self.yaesu_mode(),
            2 => self.yaesu2_mode(),
            3 => self.rx2_mode(),
            4 => vrx_mode_as_sdr(self.vrx1_mode()),
            5 => vrx_mode_as_sdr(self.vrx2_mode()),
            _ => self.mode(),
        }
    }

    /// Whether an Amplitec antenna key names the antenna the other port is on (as the devices
    /// tab shows it: that port cannot take it).
    fn amplitec_in_use(&self, f: RadioFunction) -> bool {
        amplitec_key_state(f, self.amplitec_switch_a(), self.amplitec_switch_b()) == Some(AntennaState::Blocked)
    }

    /// The name on an Amplitec antenna key the other port has: the port and the antenna's name
    /// ("A: Ant3"), or without a name the port and position ("A3"), so the key says which it is.
    fn amplitec_in_use_text(&self, f: RadioFunction) -> String {
        let Some((port, offset)) = amplitec_port(f) else { return String::new() };
        self.amplitec_port_text(port, offset, amplitec_position(f))
    }

    /// A port and an antenna: "A: Ant3", or without a name "A3".
    fn amplitec_port_text(&self, port: char, offset: usize, pos: u8) -> String {
        match self.amplitec_name(pos, offset) {
            Some(name) => format!("{port}: {name}"),
            None => format!("{port}{pos}"),
        }
    }

    /// The position a step key of port A (`a`) or B went to that the other port has, while it
    /// holds (`amplitec_held`).
    fn amplitec_step_in_use(&self, a: bool) -> Option<u8> {
        let (own, other) = if a {
            (self.amplitec_switch_a(), self.amplitec_switch_b())
        } else {
            (self.amplitec_switch_b(), self.amplitec_switch_a())
        };
        amplitec_held(self.surface_amplitec_in_use()[usize::from(!a)], own, other)
    }

    /// The value a screen shows for a function: a frequency, a reading or a share; `--` while the
    /// server did not say it yet.
    fn value_text(&self, f: RadioFunction) -> Option<String> {
        // The value of Copy VFO is where the VRX is, which is the client's own; only the press needs RX2.
        if self.heard(f) || f == RadioFunction::Vrx2CopyVfo {
            return self.value_text_now(f);
        }
        (self.value_text_now(f).is_some() || f.default_control() == sdr_remote_surface::ControlKind::Absolute).then(|| "--".to_string())
    }

    fn value_text_now(&self, f: RadioFunction) -> Option<String> {
        use RadioFunction::*;
        let hz = |v: u64| Some(format_frequency(v));
        match f {
            // A PTT key whose carrier tunes says so (`tune_ptt`), else the frequency of its radio.
            Ptt | YaesuPtt | Radio2Ptt if self.tune_ptt().is_some() && self.tune_ptt() == ptt_index(f) => Some(TUNE_PTT_TEXT.to_string()),
            Ptt if self.frequency_hz() > 0 => hz(self.frequency_hz()),
            YaesuPtt if self.yaesu_freq_a() > 0 => hz(self.yaesu_freq_a()),
            Radio2Ptt if self.yaesu2_freq_a() > 0 => hz(self.yaesu2_freq_a()),
            VfoATune => hz(self.frequency_hz()),
            VfoBTune => hz(self.rx2_frequency_hz()),
            Vrx1Tune => hz(self.vrx1_freq_hz()),
            Vrx2Tune => hz(self.vrx2_freq_hz()),
            // A key that only shows the frequency of a receiver without a PTT of its own.
            Rx2ShowFrequency => hz(self.rx2_frequency_hz()),
            Vrx1ShowFrequency => hz(self.vrx1_freq_hz()),
            Vrx2ShowFrequency => hz(self.vrx2_freq_hz()),
            Radio1Tune => hz(self.yaesu_freq_a()),
            Radio2Tune => hz(self.yaesu2_freq_a()),
            RitOffset => Some(format!("{} Hz", self.rit_offset())),
            XitOffset => Some(format!("{} Hz", self.xit_offset())),
            Rx1ShowFrequency => hz(self.frequency_hz()),
            Vrx1ModeCycle => Some(vrx_mode_label(self.vrx1_mode()).to_string()),
            Vrx2ModeCycle => Some(vrx_mode_label(self.vrx2_mode()).to_string()),
            NrLevel | NrToggle => Some(crate::nr_steps::value_text(self.nr_level(), self.radio_is_hpsdr_rs())),
            AgcMode => AGC_MODE_LABELS.get(self.agc_mode() as usize).map(|s| s.to_string()),
            Rx2NrLevel | Rx2NrToggle => Some(crate::nr_steps::value_text(self.rx2_nr_level(), self.radio_is_hpsdr_rs())),
            Rx2AgcMode => AGC_MODE_LABELS.get(self.rx2_agc_mode() as usize).map(|s| s.to_string()),
            Rx2FilterWiden | Rx2FilterNarrow => {
                let (low, high) = self.rx2_filter_edges();
                Some(crate::filter_width::width_label(self.rx2_mode(), low, high))
            }
            ModeCycle => MODES_EXTENDED
                .iter()
                .find(|(m, _)| *m == self.mode())
                .map(|(_, name)| name.to_string()),
            Rx2ModeCycle => MODES_EXTENDED
                .iter()
                .find(|(m, _)| *m == self.rx2_mode())
                .map(|(_, name)| name.to_string()),
            BandUp | BandDown => Some(band_or_frequency(self.frequency_hz())),
            Rx2BandUp | Rx2BandDown => Some(band_or_frequency(self.rx2_frequency_hz())),
            Radio1BandUp | Radio1BandDown => Some(band_or_frequency(self.yaesu_freq_a())),
            Radio2BandUp | Radio2BandDown => Some(band_or_frequency(self.yaesu2_freq_a())),
            FilterWiden | FilterNarrow => Some(crate::filter_width::width_label(self.mode(), self.filter_low_hz(), self.filter_high_hz())),
            SpectrumZoom => Some(zoom_text(self.spectrum_zoom(), self.view_span_hz(false))),
            Rx2SpectrumZoom => Some(zoom_text(self.rx2_spectrum_zoom(), self.view_span_hz(true))),
            SpectrumPan => Some(pan_text(self.spectrum_pan(), self.spectrum_zoom())),
            Rx2SpectrumPan => Some(pan_text(self.rx2_spectrum_pan(), self.rx2_spectrum_zoom())),
            WaterfallContrast => Some(contrast_text(self.waterfall_contrast())),
            Rx2WaterfallContrast => Some(contrast_text(self.rx2_waterfall_contrast())),
            SpectrumRange => Some(format!("{:.0} dB", self.spectrum_range_db())),
            Rx2SpectrumRange => Some(format!("{:.0} dB", self.rx2_spectrum_range_db())),
            Vrx1SpectrumZoom => Some(zoom_text(self.vrx1_spectrum_zoom(), self.vrx_view_span_hz(1))),
            Vrx2SpectrumZoom => Some(zoom_text(self.vrx2_spectrum_zoom(), self.vrx_view_span_hz(2))),
            Vrx1SpectrumRange => Some(format!("{:.0} dB", self.vrx1_range_db())),
            Vrx2SpectrumRange => Some(format!("{:.0} dB", self.vrx2_range_db())),
            RefLevel => Some(format!("{:.0} dB", self.spectrum_ref_db())),
            TuneToggle => self.tune_watts().map(|w| format!("{w:.0} W")),
            Rx2RefLevel => Some(format!("{:.0} dB", self.rx2_spectrum_ref_db())),
            Vrx1RefLevel => Some(format!("{:.0} dB", self.vrx1_ref_db())),
            Vrx2RefLevel => Some(format!("{:.0} dB", self.vrx2_ref_db())),
            Vrx1FilterWiden | Vrx1FilterNarrow => Some(crate::filter_width::format_width_hz(self.vrx1_filter_high_hz() - self.vrx1_filter_low_hz(), false)),
            Vrx2FilterWiden | Vrx2FilterNarrow => Some(crate::filter_width::format_width_hz(self.vrx2_filter_high_hz() - self.vrx2_filter_low_hz(), false)),
            // What the VRX is on, so a press shows that it took the VFO.
            Vrx1CopyVfo => hz(self.vrx1_freq_hz()),
            Vrx2CopyVfo => hz(self.vrx2_freq_hz()),
            CwSpeed => Some(format!("{} wpm", self.cw_keyer_speed())),
            AmplitecA1 | AmplitecA2 | AmplitecA3 | AmplitecA4 | AmplitecA5 | AmplitecA6 => {
                Some(self.amplitec_label_a(amplitec_position(f)))
            }
            AmplitecB1 | AmplitecB2 | AmplitecB3 | AmplitecB4 | AmplitecB5 | AmplitecB6 => {
                Some(self.amplitec_label_b(amplitec_position(f)))
            }
            AmplitecAStep => Some(self.amplitec_label_a(self.amplitec_switch_a())),
            AmplitecBStep => Some(self.amplitec_label_b(self.amplitec_switch_b())),
            TunerTune => Some(self.tuner_key_now().1.to_string()),
            RotorTarget | RotorGo => Some(format!("{}\u{b0}", self.rotor_heading_x10() / 10)),
            Radio1ModeCycle => yaesu_mode_name(self.yaesu_mode()),
            Radio2ModeCycle => yaesu_mode_name(self.yaesu2_mode()),
            Radio1Agc => Some(yaesu_agc_name(self.yaesu_switches(0).1[6]).to_string()),
            Radio2Agc => Some(yaesu_agc_name(self.yaesu_switches(1).1[6]).to_string()),
            Radio1Ipo => Some(yaesu_ipo_name(self.yaesu_switches(0).1[7]).to_string()),
            Radio2Ipo => Some(yaesu_ipo_name(self.yaesu_switches(1).1[7]).to_string()),
            SpeDriveUp | SpeDriveDown | Rf2kDriveUp | Rf2kDriveDown => Some(format!("{}%", self.drive_level())),
            UltrabeamSync if self.ub_frequency_khz() > 0 => Some(format!("{} kHz", self.ub_frequency_khz())),
            Ultrabeam180 => Some(ub_direction_label(self.ub_direction(), self.normal_text())),
            // The frequency or the band being chosen, else where the antenna is.
            UltrabeamStep | UltrabeamGo if self.ub_frequency_shown() > 0 => Some(format!("{} kHz", self.ub_frequency_shown())),
            UltrabeamBand if self.ub_frequency_shown() > 0 => Some(band_or_frequency(self.ub_frequency_shown() as u64 * 1000)),
            UltrabeamElements => Some(match self.ub_element_shown() {
                Some(i) => format!("E{} {} mm", i + 1, self.ub_elements_mm()[i]),
                None => "--".to_string(),
            }),
            Rf2kShowFrequency if self.rf2k_frequency_khz() > 0 => Some(format!("{} kHz", self.rf2k_frequency_khz())),
            Rf2kSwr => Some(format!("{:.2}", self.rf2k_swr_x100() as f32 / 100.0)),
            Rf2kTemperature => Some(format!("{:.1}\u{b0}C", self.rf2k_temperature_x10() as f32 / 10.0)),
            Rf2kCurrent => Some(format!("{:.1} A", self.rf2k_current_x10() as f32 / 10.0)),
            Rf2kPower => Some(format!("{} W", self.rf2k_held_power_w())),
            Rf2kAntToggle => Some(rf2k_antenna_name(self.rf2k_antenna())),
            Rf2kTunerBypass => Some(rf2k_tuner_mode_name(self.rf2k_tuner_mode()).to_string()),
            TunerSelect => Some(self.tuner_chosen().map_or("--".to_string(), TunerLive::name)),
            TunerYellow => Some(self.tuner_on_panel().and_then(|t| t.yellow_v).map_or("--".to_string(), volts)),
            TunerThreshold | TunerTunedBelow | TunerHysteresis | TunerMinPress | TunerMinTune => tuner_setting(f).map(|setting| self.tuner_value_shown(setting).map_or("--".to_string(), |v| if setting.in_ms() { format!("{v:.0} ms") } else { volts(v) })),
            MicLevel | Rx1Level | Rx2Level | Vrx1Level | Vrx2Level | Radio1Level | Radio2Level => {
                Some(self.level_shown(f).map_or("--".to_string(), |l| level_text(l.peak)))
            }
            // Nothing ticked that can be recorded, or nothing recorded yet.
            Record if !self.record_usable() => Some("--".to_string()),
            PlayRecording if !self.play_usable() => Some("--".to_string()),
            YaesuRfPower => Some(format!("{} W", self.yaesu_rf_power())),
            Radio2RfPower => Some(format!("{} W", self.yaesu2_rf_power())),
            _ => self.position(f).map(|p| format!("{:.0}%", p * 100.0)),
        }
    }

    /// The S reading of the receiver a tuning function tunes, in dBm, for a screen when the
    /// control rests. `None` for the ANAN while it transmits (its meter then reads watts), before
    /// the first reading of this session, and for the VRX. A Yaesu's reading is shown as the radio reports it.
    fn channel_dbm(&self, f: RadioFunction) -> Option<f32> {
        use RadioFunction::*;
        if !self.heard(f) {
            return None;
        }
        let transmitting = self.smeter_tx() || self.other_tx();
        let dbm = match f {
            VfoATune if !transmitting => self.smeter(),
            VfoBTune if !transmitting => self.rx2_smeter(),
            Radio1Tune => sdr_remote_core::s_meter::yaesu_raw_to_dbm(self.yaesu_smeter()),
            Radio2Tune => sdr_remote_core::s_meter::yaesu_raw_to_dbm(self.yaesu2_smeter()),
            _ => return None,
        };
        crate::tune_meter::has_signal(dbm).then_some(dbm)
    }

    /// The tuner tunes, or a panel key just asked it to.
    fn tuner_tuning(&self) -> bool {
        self.tuner_state() == 1 || self.surface_tune_asked_at().is_some_and(|t| t.elapsed() < TUNE_ASKED_FOR)
    }

    /// What the Tune key shows now (`tuner_key`), with the reason of the tuner the state is of, as
    /// the server says beside it. Only a server of before build 83 does not: then the tuner of the
    /// antenna in use, else the first, as such a server tuned. A server of now tunes with none
    /// when A's antenna has none (`tuner_for_a_tune`), says so (`tuner_a_none`), and the key is
    /// grey then while nothing tunes.
    fn tuner_key_now(&self) -> (Option<bool>, &'static str) {
        let live = self.tuners_live();
        let on_antenna = || live.iter().find(|t| t.position == Some(self.amplitec_switch_a())).or(live.first());
        let in_use = live.iter().find(|t| t.in_use).or_else(on_antenna);
        let failure = in_use.and_then(|t| t.failure);
        tuner_key(self.tuner_connected() && self.tuner_can_tune(), self.tuner_a_none(), self.tuner_tuning(), self.tuner_state(), failure)
    }

    /// The heading a rotor control is at: the one being chosen on the panel, until it lapses,
    /// else where the rotor points.
    fn rotor_heading_x10(&self) -> u16 {
        chosen_heading(self.surface_rotor_target(), Instant::now()).unwrap_or(self.rotor_angle_x10())
    }

    /// The Ultrabeam frequency (kHz) chosen on a control and not yet confirmed, until it lapses.
    fn ub_choice(&self) -> Option<u16> {
        chosen(self.ub_chosen(), UB_CHOICE_FOR, Instant::now())
    }

    /// Whether the screens that show the choice are dark now: it blinks, the first half after each
    /// turn in sight so a turn always shows what it chose.
    fn ub_choice_dark(&self) -> bool {
        self.ub_choice().is_some() && self.ub_chosen().is_some_and(|(_, at)| at.elapsed().as_millis() / BLINK_HALF_MS % 2 == 1)
    }

    fn ub_frequency_shown(&self) -> u16 {
        self.ub_choice().unwrap_or(self.ub_frequency_khz())
    }

    /// The element whose length shows: the one last stepped to, or the first that has a length.
    fn ub_element_shown(&self) -> Option<usize> {
        let at = self.surface_ub_element() as usize;
        if self.ub_elements_mm().get(at).is_some_and(|mm| *mm > 0) {
            return Some(at);
        }
        self.ub_elements_mm().iter().position(|mm| *mm > 0)
    }

    /// The RF2K-S antenna that is on: 1 to 4, 5 the external one.
    fn rf2k_antenna(&self) -> u8 {
        if self.rf2k_antenna_type() == 1 { 5 } else { self.rf2k_antenna_number() }
    }

    /// Whether the RF2K-S tuner may be adjusted: there, not in operate, and no power going
    /// through it. One rule for the buttons of the devices tab and the panel keys.
    fn rf2k_tuner_editable(&self) -> bool {
        self.rf2k_connected() && !self.rf2k_operate() && self.rf2k_forward_w() < 30
    }

    /// Whether a tuner key can be pressed now: reset and store only with the tuner on manual.
    fn rf2k_tuner_key_usable(&self, f: RadioFunction) -> bool {
        self.rf2k_tuner_editable() && (f == RadioFunction::Rf2kTunerBypass || self.rf2k_tuner_mode() == 2)
    }

    /// Whether the RF2K-S may go to another antenna now: there, and nothing transmits that this
    /// client knows of. One rule for the buttons and the panel keys; the server has the last word
    /// (`Rf2k::request_antenna`).
    fn rf2k_antenna_usable(&self) -> bool {
        self.rf2k_connected() && !self.radio_software_transmits() && self.rf2k_forward_w() < 30
    }

    /// The same for both ports of the Amplitec (`AmplitecSwitch::request_switch_a` and `_b`).
    fn amplitec_usable(&self) -> bool {
        self.amplitec_connected() && !self.radio_software_transmits()
    }

    /// One port of the Amplitec (`b`: port B): port B also not while the Yaesu on it transmits, as
    /// the server says (`AntennaAir::free_now_for_b`). One rule for the buttons and the panel keys.
    fn amplitec_port_usable(&self, b: bool) -> bool {
        self.amplitec_usable() && !(b && self.amplitec_b_on_air())
    }

    /// Whether the radio software transmits, as far as this client knows: from here, from another
    /// client, or at the radio PC. The antenna switches stand after it; a Yaesu is not in them.
    fn radio_software_transmits(&self) -> bool {
        self.ptt() || self.other_tx() || self.radio_transmits()
    }

    fn rf2k_bypassed(&self) -> bool {
        self.rf2k_tuner_mode() == 1 || self.rf2k_tuner_setup() == "BYPASS"
    }

    /// The antenna tuner the functions show and set: the one chosen (`tuner_select`) while the server
    /// has it, also when its board is away, so a turn never goes to another than the key names. Without
    /// a choice the first that is there.
    fn tuner_chosen(&self) -> Option<&TunerLive> {
        let chosen = self.tuner_choice().and_then(|(slot, label)| self.tuners_live().iter().find(|t| t.slot == *slot && t.label == *label));
        chosen.or_else(|| self.tuners_live().iter().find(|t| t.connected))
    }

    /// That tuner while its board is there.
    fn tuner_on_panel(&self) -> Option<&TunerLive> {
        self.tuner_chosen().filter(|t| t.connected)
    }

    /// A setting of that tuner: the value being set here while it is, else the server's.
    fn tuner_value_shown(&self, setting: TunerSetting) -> Option<f32> {
        let t = self.tuner_on_panel()?;
        let edit = self.tuner_edit().filter(|e| e.slot == t.slot && e.setting == setting && e.showing(Instant::now()));
        Some(edit.map_or(t.value(setting), |e| e.value))
    }

    /// Band/mode availability of Yaesu controls (FT-991A/FTX-1), per slot:
    /// - `hf_6m`: IPO/ATT and the internal ATU only exist on HF+6m (<54 MHz); on
    ///   2m/70cm the radio has no menu option for them (tester report: button snaps
    ///   back after ~1 s). Grey out outside HF+6m.
    /// - `is_fm`: NB/DNF/Notch/Contour + ATU are not usable in FM on the 991A
    ///   (NAR/AGC/DNR do work in FM according to the 991A OM).
    /// yaesu_mode encoding: 5 = FM (see render_yaesu_popout mode_label).
    fn yaesu_band_mode(&self, slot: u8) -> (bool, bool) {
        let (freq, mode) = if slot == 0 {
            (self.yaesu_freq_a(), self.yaesu_mode())
        } else {
            (self.yaesu2_freq_a(), self.yaesu2_mode())
        };
        // freq >= 1: on connect (freq still 0) don't enable HF-only buttons before the
        // band is known (parity with Android). is_fm = FM family (5=FM, 12=C4FM).
        (freq >= 1 && freq < 54_000_000, matches!(mode, 5 | 12))
    }

    /// The switch bits of a Yaesu slot (bit N = YaesuCtrl N) and its levels.
    fn yaesu_switches(&self, slot: u8) -> (u32, [u8; 16]) {
        if slot == 0 {
            (self.yaesu_feature_toggles(), self.yaesu_feature_levels())
        } else {
            (self.yaesu2_feature_toggles(), self.yaesu2_feature_levels())
        }
    }

    /// Whether a Yaesu slot is connected.
    fn yaesu_connected_slot(&self, slot: u8) -> bool {
        if slot == 0 { self.yaesu_connected() } else { self.yaesu2_connected() }
    }

    /// Whether a Yaesu switch can be used now, as its button: ATT and IPO on HF and 6 m only,
    /// BK-IN in CW only, DNF not in FM.
    fn yaesu_switch_usable(&self, slot: u8, ctrl: u8) -> bool {
        let (hf_6m, is_fm) = self.yaesu_band_mode(slot);
        let is_cw = matches!(if slot == 0 { self.yaesu_mode() } else { self.yaesu2_mode() }, 3 | 4);
        match ctrl {
            0 | 7 => hf_6m,
            1 => is_cw,
            3 => !is_fm,
            _ => true,
        }
    }

    /// Antenna `pos` of port A by its name, else its number.
    fn amplitec_label_a(&self, pos: u8) -> String {
        self.amplitec_label(pos, 0)
    }

    /// The same for port B.
    fn amplitec_label_b(&self, pos: u8) -> String {
        self.amplitec_label(pos, 6)
    }

    fn amplitec_label(&self, pos: u8, offset: usize) -> String {
        if pos == 0 || pos > 6 { return "?".to_string(); }
        self.amplitec_name(pos, offset).unwrap_or_else(|| format!("{}", pos))
    }

    /// The name the server has for antenna `pos` of a port (`offset` 0 for A, 6 for B), if any.
    fn amplitec_name(&self, pos: u8, offset: usize) -> Option<String> {
        if pos == 0 || pos > 6 {
            return None;
        }
        let name = self.amplitec_labels().split(',').nth(offset + (pos as usize - 1))?.trim();
        (!name.is_empty()).then(|| name.to_string())
    }

    /// Where a step of port A (`a`) or B goes on from: the position just said to be in use, else
    /// where the port is.
    fn amplitec_step_from(&self, a: bool) -> u8 {
        let now = if a { self.amplitec_switch_a() } else { self.amplitec_switch_b() };
        self.amplitec_step_in_use(a).unwrap_or(now)
    }
}

/// Half a turn of what blinks on the panels: dark for this long, in sight for this long (ms).
pub const BLINK_HALF_MS: u128 = 700;

/// The Yaesu power slider's top: the band's maximum, or 100 W when it is not known.
pub fn yaesu_power_max(band_max: u16) -> u16 {
    if band_max >= 5 { band_max } else { 100 }
}

/// The tuner slider the operator moves, or let go of: drawn with its own value
/// while dragged, and for a moment after the release, until the server's value
/// (which follows the command) has come back, so the slider does not jump back.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TunerEdit {
    pub slot: u8,
    pub setting: sdr_remote_core::tuner_settings::TunerSetting,
    pub value: f32,
    pub released: Option<std::time::Instant>,
}

/// How long a released slider shows its own value.
const TUNER_EDIT_HOLD: std::time::Duration = std::time::Duration::from_secs(1);

impl TunerEdit {
    pub fn showing(&self, now: std::time::Instant) -> bool {
        self.released.is_none_or(|at| now.saturating_duration_since(at) < TUNER_EDIT_HOLD)
    }
}

/// The number of a level: dB below full scale, "-80 dB" for silence.
pub fn level_text(peak: f32) -> String {
    format!("{:.0} dB", if peak > 0.0001 { 20.0 * peak.log10() } else { -80.0 })
}

/// How long an Ultrabeam frequency chosen on a control stands without a turn or its confirmation.
const UB_CHOICE_FOR: std::time::Duration = std::time::Duration::from_secs(10);
/// A click of a turning control on a tuner setting (V, or ms).
pub fn tuner_click(setting: TunerSetting) -> f32 {
    match setting {
        TunerSetting::Threshold | TunerSetting::Hysteresis | TunerSetting::TunedBelow => 0.05,
        TunerSetting::MinPress => 10.0,
        TunerSetting::MinTune => 100.0,
    }
}
/// How long a turned tuner setting rests before it is sent.
pub const TUNER_TURN_REST: std::time::Duration = std::time::Duration::from_millis(400);

fn volts(v: f32) -> String {
    format!("{v:.2} V")
}

/// An RF2K-S antenna (1 to 4, 5 the external one) as the keys and the setting name it.
pub fn rf2k_antenna_name(antenna: u8) -> String {
    if antenna == 5 { "Ext".to_string() } else { format!("Ant {antenna}") }
}

/// The mode of the RF2K-S tuner.
pub fn rf2k_tuner_mode_name(mode: u8) -> &'static str {
    match mode {
        0 => "OFF",
        1 => "BYP",
        2 => "MAN",
        3 | 5 => "TUNING",
        4 => "AUTO",
        _ => "?",
    }
}

/// How long a rotor heading chosen on a panel stands without a turn before the key shows where
/// the rotor points again, and a `RotorGo` goes there.
const ROTOR_TARGET_FOR: std::time::Duration = std::time::Duration::from_secs(10);

/// A chosen heading while it stands.
fn chosen_heading(target: Option<(u16, Instant)>, now: Instant) -> Option<u16> {
    chosen(target, ROTOR_TARGET_FOR, now)
}

/// A value chosen at a moment, while it stands: for `time` after it.
fn chosen(value: Option<(u16, Instant)>, time: std::time::Duration, now: Instant) -> Option<u16> {
    value.filter(|(_, at)| now.saturating_duration_since(*at) < time).map(|(v, _)| v)
}

/// How far a spectrum view may be panned, as a fraction of the full span.
///
/// One rule for RX1, RX2 and both VRX windows, because a pan slider that means
/// something different per window is four sliders to learn. Two limits, and the
/// tighter one wins:
///
/// * **Never more than the window you are looking at.** The pan range is the
///   visible span itself - half a screen either way - so the slider always
///   means the same thing in screens, and more zoom is less pan in Hz. That is
///   what makes it usable at 50x, where the old range walked the view clean off
///   the display.
/// * **Never past the edge of the spectrum there is.** The view has to stay
///   inside the data, so at low zoom - where the window nearly fills the span -
///   there is barely any room to pan, and at 1x none at all. Below about 2x
///   this is the limit that binds, and the pan then cannot reach a whole
///   window's worth. That is not a defect: there is nothing beyond the edge to
///   pan to.
///
/// Replaces a flat `* 0.05` factor that had no relation to either the span or
/// the zoom: at 8x it allowed a fifth of what fits, at 32x it allowed more than
/// the window was wide.
pub fn max_pan_fraction(zoom: f32) -> f32 {
    if !(zoom > 1.01) {
        return 0.0;
    }
    let one_screen = 0.5 / zoom;
    let to_the_edge = 0.5 - 0.5 / zoom;
    one_screen.min(to_the_edge)
}

/// A pan on a panel: how far of what this zoom allows, "+40%" to the right and "0%" in the middle.
/// Not the number of the slider: that is a part of the whole band, and from 32x on it hardly moves
/// in two decimals.
pub fn pan_text(pan: f32, zoom: f32) -> String {
    let most = max_pan_fraction(zoom);
    let percent = if most > 0.0 { (pan / most * 100.0).round() as i32 } else { 0 };
    if percent == 0 { "0%".to_string() } else { format!("{percent:+}%") }
}

/// A waterfall contrast as the slider and a panel show it.
pub fn contrast_text(contrast: f32) -> String {
    format!("{contrast:.1}")
}

/// What a zoom key shows: the factor and the width the waterfall shows, as "8x 48.0 kHz"; the
/// factor alone while the width is not known (no row yet, the receiver off).
pub fn zoom_text(zoom: f32, span_hz: f64) -> String {
    if span_hz > 0.0 {
        format!("{:.0}x {:.1} kHz", zoom, span_hz / 1000.0)
    } else {
        format!("{:.0}x", zoom)
    }
}

/// The YaesuCtrl bit of a Yaesu switch key, the same on both slots.
pub fn yaesu_switch_bit(f: RadioFunction) -> Option<u8> {
    use RadioFunction::*;
    match f {
        Radio1Att | Radio2Att => Some(0),
        Radio1BkIn | Radio2BkIn => Some(1),
        Radio1Nar | Radio2Nar => Some(2),
        Radio1Dnf | Radio2Dnf => Some(3),
        Radio1Rit | Radio2Rit => Some(21),
        Radio1Xit | Radio2Xit => Some(22),
        _ => None,
    }
}

/// Whether an Amplitec antenna function is one of port A's.
fn amplitec_port_a(f: RadioFunction) -> bool {
    amplitec_port(f).is_some_and(|(port, _)| port == 'A')
}

/// Whether an Amplitec function is one of port B's: its six antennas and its step.
pub fn amplitec_port_b(f: RadioFunction) -> bool {
    f == RadioFunction::AmplitecBStep || amplitec_port(f).is_some_and(|(port, _)| port == 'B')
}

/// The port of an Amplitec antenna function and where its names start in the server's list
/// (A at 0, B at 6); `None` for any other function.
pub fn amplitec_port(f: RadioFunction) -> Option<(char, usize)> {
    use RadioFunction::*;
    match f {
        AmplitecA1 | AmplitecA2 | AmplitecA3 | AmplitecA4 | AmplitecA5 | AmplitecA6 => Some(('A', 0)),
        AmplitecB1 | AmplitecB2 | AmplitecB3 | AmplitecB4 | AmplitecB5 | AmplitecB6 => Some(('B', 6)),
        _ => None,
    }
}

/// How the antenna of an Amplitec antenna key stands for its own port, with port A on `a` and
/// B on `b` (`None` for any other function): the one place that says which port a key is.
pub fn amplitec_key_state(f: RadioFunction, a: u8, b: u8) -> Option<AntennaState> {
    let pos = amplitec_position(f);
    if pos == 0 {
        return None;
    }
    Some(if amplitec_port_a(f) { antenna_state(pos, a, b) } else { antenna_state(pos, b, a) })
}

/// The UltraBeam's directions, as the server numbers them: normal, 180 degrees, both ways. One
/// list for the buttons of the devices tab and the panel key.
pub const UB_DIRECTIONS: [u8; 3] = [0, 1, 2];

/// The name of an UltraBeam direction; an unknown one is named as normal, the word for which the
/// front-end gives in its language (`RadioView::normal_text`).
pub fn ub_direction_label(dir: u8, normal: String) -> String {
    match dir {
        1 => "180\u{00B0}".to_string(),
        2 => "BiDir".to_string(),
        _ => normal,
    }
}

/// The direction after a press on the panel key: round the three, an unknown one to normal.
pub fn ub_next_direction(dir: u8) -> u8 {
    match dir {
        0 => 1,
        1 => 2,
        _ => 0,
    }
}

/// A step key that went to the position the other port has stays on it: `held` is that position
/// and where its own port was then. It holds while the other port is still on it and its own port
/// has not moved; a step to a free position ends it (it switches).
pub fn amplitec_held(held: Option<(u8, u8)>, own: u8, other: u8) -> Option<u8> {
    held.filter(|&(pos, was)| pos == other && was == own).map(|(pos, _)| pos)
}

/// What is kept of `held` now: itself while it holds, else nothing for good, so the other port
/// coming back to that position later does not bring the key back there.
pub fn amplitec_keep(held: Option<(u8, u8)>, own: u8, other: u8) -> Option<(u8, u8)> {
    held.filter(|_| amplitec_held(held, own, other).is_some())
}

/// The next position of an Amplitec port on a press: one further, after 6 again 1, all six.
/// `None` while its position is not known.
pub fn amplitec_round(from: u8) -> Option<u8> {
    (1..=6).contains(&from).then_some(from % 6 + 1)
}

/// What a step key does with the position `to` it came to: switch to it, or, when the other
/// port is on it, send nothing and say it is in use.
#[derive(Debug, PartialEq)]
pub enum AmplitecMove {
    Switch(u8),
    InUse(u8),
}

pub fn amplitec_move(to: u8, other: u8) -> AmplitecMove {
    if to == other {
        AmplitecMove::InUse(to)
    } else {
        AmplitecMove::Switch(to)
    }
}

/// The switch position 1..6 of an Amplitec position function (0 for any other).
pub fn amplitec_position(f: RadioFunction) -> u8 {
    use RadioFunction::*;
    match f {
        AmplitecA1 | AmplitecB1 => 1,
        AmplitecA2 | AmplitecB2 => 2,
        AmplitecA3 | AmplitecB3 => 3,
        AmplitecA4 | AmplitecB4 => 4,
        AmplitecA5 | AmplitecB5 => 5,
        AmplitecA6 | AmplitecB6 => 6,
        _ => 0,
    }
}

/// One step of an Amplitec port from `from`, up for a positive `delta`: the next of the six
/// positions, the other port's too (`amplitec_move` says what then). `None` at the end (it does
/// not go round) and while `from` is not known (0).
pub fn amplitec_step(from: u8, delta: i8) -> Option<u8> {
    if from == 0 {
        return None;
    }
    let next = from as i32 + if delta > 0 { 1 } else { -1 };
    (1..=6).contains(&next).then_some(next as u8)
}

/// What a Tuner Tune key shows, as the server says it, as TL's Tune button: grey (nothing on or
/// off) without a tuner for the antenna the Amplitec has chosen (`usable` false, and it says so)
/// and while it tunes; else on and "OK" while the server holds the tune good (until the VFO moves
/// more than 25 kHz, a band change included), off after a failed tune with why (`failure`; "X"
/// from a server that does not say it, and after an abort), off when not tuned.
pub fn tuner_key(usable: bool, a_none: bool, tuning: bool, state: u8, failure: Option<TuneFailure>) -> (Option<bool>, &'static str) {
    match (usable, tuning, state) {
        (false, _, _) => (None, "no tuner"),
        (true, true, _) => (None, "tuning"),
        // Port A's antenna has no StockCorner: grey as the desktop's idle key, still pressable for
        // a Yaesu on B (`tuner_a_none`).
        (true, false, _) if a_none => (None, ""),
        (true, false, 2) => (Some(true), "OK"),
        (true, false, 3) => (Some(false), failure.map_or("X", TuneFailure::text)),
        (true, false, 4) => (Some(false), "X"),
        (true, false, _) => (Some(false), ""),
    }
}

/// What a PTT key whose carrier tunes shows: the word of the desktop's and the app's PTT button.
pub const TUNE_PTT_TEXT: &str = "Tune";

/// The index a PTT function has in `tune_ptt` (0 Thetis, 1 Yaesu 1, 2 Yaesu 2).
fn ptt_index(f: RadioFunction) -> Option<u8> {
    match f {
        RadioFunction::Ptt => Some(0),
        RadioFunction::YaesuPtt => Some(1),
        RadioFunction::Radio2Ptt => Some(2),
        _ => None,
    }
}

/// How long a tune asked for on a panel key counts as tuning before the tuner has answered;
/// past that (a tune the server did not start) the key shows the server's state again.
pub const TUNE_ASKED_FOR: std::time::Duration = std::time::Duration::from_secs(3);

/// The volume sliders' log curve backwards: the position 0..1 of a volume 0.001..1.
pub fn log_volume_fraction(volume: f32) -> f32 {
    (volume_percent(volume) / 100.0).clamp(0.0, 1.0)
}

/// A volume as the percentage every screen shows: its position on the sliders' log curve, 0.001
/// at 0 % and a gain of 1 at 100 %, going on the same way above 1 (the app's slider up to 3x ends
/// at about 116 %). Only what is shown; the volume sent stays the gain. The app has the same rule
/// in Kotlin (`volumePercent`), kept alike by hand.
pub fn volume_percent(volume: f32) -> f32 {
    ((volume.max(0.001) / 0.001).ln() / 1000.0_f32.ln() * 100.0).max(0.0)
}

/// The text beside a volume slider: `volume_percent` rounded, with a percent sign.
pub fn volume_text(volume: f64) -> String {
    format!("{:.0}%", volume_percent(volume as f32))
}

/// Where `value` stands between `lo` and `hi`, 0..1.
fn fraction_in(value: f32, lo: f32, hi: f32) -> f32 {
    if hi > lo { ((value - lo) / (hi - lo)).clamp(0.0, 1.0) } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::{volume_percent, volume_text, amplitec_held, amplitec_keep, amplitec_key_state, amplitec_move, amplitec_port, amplitec_position, amplitec_round, amplitec_step, AmplitecMove, chosen_heading, tuner_key, fraction_in, log_volume_fraction, zoom_text, ROTOR_TARGET_FOR};
    use crate::radio_names::band_or_frequency;
    use sdr_remote_core::tuner_settings::TuneFailure;
    use sdr_remote_surface::RadioFunction;
    use std::time::{Duration, Instant};

    /// A step goes over all six positions, the other port's too, and stops at the ends.
    #[test]
    fn an_amplitec_step_goes_over_all_six() {
        let up: Vec<u8> = std::iter::successors(Some(1u8), |p| amplitec_step(*p, 1)).collect();
        assert_eq!(up, [1, 2, 3, 4, 5, 6]);
        let down: Vec<u8> = std::iter::successors(Some(6u8), |p| amplitec_step(*p, -1)).collect();
        assert_eq!(down, [6, 5, 4, 3, 2, 1]);
        assert_eq!(amplitec_step(0, 1), None, "not known");
    }

    /// A volume is shown as where it stands on the slider: the ends 0 % and 100 % (a gain of 1),
    /// halfway 50 %, above 1 on the same way (3x about 116 %); what a panel screen shows of a
    /// volume is the same number.
    #[test]
    fn a_volume_shows_its_place_on_the_slider() {
        assert_eq!(volume_text(0.001), "0%");
        assert_eq!(volume_text(1.0), "100%");
        assert_eq!(volume_text(0.001_f64 * 1000_f64.sqrt()), "50%");
        assert_eq!(volume_text(3.0), "116%");
        assert_eq!(volume_text(0.0), "0%", "below the slider");
        for v in [0.001_f32, 0.01, 0.0316, 0.2, 0.5, 1.0] {
            assert!((log_volume_fraction(v) * 100.0 - volume_percent(v)).abs() < 1e-3, "{v}");
        }
    }

    /// A step key on the other port's position stays there, with no time limit, and the next
    /// step goes on from it; it ends when the other port leaves it or its own port moves.
    #[test]
    fn an_amplitec_step_stays_on_a_position_in_use() {
        // Port A on 2, B on 3: a step of A came to 3 and was held, A still on 2.
        let held = Some((3, 2));
        assert_eq!(amplitec_held(held, 2, 3), Some(3), "stays");
        assert_eq!(amplitec_held(held, 2, 3).and_then(amplitec_round), Some(4), "the next press goes on from 3");
        assert_eq!(amplitec_held(held, 2, 3).and_then(|p| amplitec_step(p, 1)), Some(4), "and the next turn");
        assert_eq!(amplitec_held(held, 2, 5), None, "the other port left it");
        assert_eq!(amplitec_held(held, 4, 3), None, "its own port moved");
        assert_eq!(amplitec_held(None, 2, 3), None);
        // Once it no longer holds it is let go (each frame), so the other port coming back to 3
        // later does not bring the key back there.
        let mut slot = held;
        for (own, other, shown) in [(2, 3, Some(3)), (2, 5, None), (2, 3, None)] {
            slot = amplitec_keep(slot, own, other);
            assert_eq!(amplitec_held(slot, own, other), shown, "own {own} other {other}");
        }
    }

    /// A band key names every band a radio steps to, the VHF and UHF bands too, and shows the
    /// frequency outside them; a zoom key its factor and width.
    #[test]
    fn a_band_key_always_shows_something() {
        assert_eq!(band_or_frequency(14_200_000), "20m");
        assert_eq!(band_or_frequency(145_500_000), "2m");
        assert_eq!(band_or_frequency(433_000_000), "70cm");
        assert_eq!(band_or_frequency(70_200_000), "4m");
        assert_eq!(band_or_frequency(118_000_000), crate::radio_names::format_frequency(118_000_000));
        assert_eq!(band_or_frequency(0), "");
        assert_eq!(zoom_text(8.0, 48_000.0), "8x 48.0 kHz");
        assert_eq!(zoom_text(8.0, 0.0), "8x", "the width not known yet");
    }

    /// An antenna key stands for its own port: A1 is green while A is on 1, red while B is; B the
    /// other way round; any other function none.
    #[test]
    fn an_antenna_key_is_of_its_own_port() {
        use sdr_remote_surface::RadioFunction::{AmplitecA1, AmplitecB1, AmplitecB3, Ptt};
        use sdr_remote_surface::antenna::AntennaState::*;
        assert_eq!(amplitec_key_state(AmplitecA1, 1, 3), Some(Active));
        assert_eq!(amplitec_key_state(AmplitecB1, 1, 3), Some(Blocked));
        assert_eq!(amplitec_key_state(AmplitecB3, 1, 3), Some(Active));
        assert_eq!(amplitec_key_state(AmplitecA1, 3, 1), Some(Blocked));
        assert_eq!(amplitec_key_state(Ptt, 1, 3), None);
    }

    /// Every function against every position of A and B (0 and 7 not known): a key of a port
    /// is its own port's antenna when that port is on it, else blocked when the other is on it.
    #[test]
    fn every_antenna_key_against_every_position() {
        use sdr_remote_surface::antenna::AntennaState::*;
        let mut keys = 0;
        for &f in RadioFunction::ALL {
            let pos = amplitec_position(f);
            for a in 0..=7u8 {
                for b in 0..=7u8 {
                    let want = amplitec_port(f).map(|(port, _)| {
                        let (own, other) = if port == 'A' { (a, b) } else { (b, a) };
                        if own == pos {
                            Active
                        } else if other == pos {
                            Blocked
                        } else {
                            Inactive
                        }
                    });
                    assert_eq!(amplitec_key_state(f, a, b), want, "{f:?} a={a} b={b}");
                }
            }
            keys += usize::from(amplitec_port(f).is_some());
        }
        assert_eq!(keys, 12);
    }

    /// The port of an antenna key and where its names start; none for the steps or another.
    #[test]
    fn an_antenna_key_has_its_port_and_names() {
        use sdr_remote_surface::RadioFunction::*;
        for f in [AmplitecA1, AmplitecA2, AmplitecA3, AmplitecA4, AmplitecA5, AmplitecA6] {
            assert_eq!(amplitec_port(f), Some(('A', 0)), "{f:?}");
        }
        for f in [AmplitecB1, AmplitecB2, AmplitecB3, AmplitecB4, AmplitecB5, AmplitecB6] {
            assert_eq!(amplitec_port(f), Some(('B', 6)), "{f:?}");
        }
        for f in [AmplitecAStep, AmplitecBStep, Ptt] {
            assert_eq!(amplitec_port(f), None, "{f:?}");
        }
    }

    /// The direction key goes round all three, twice round the same, and from anything unknown
    /// back to normal; the tab's buttons are the same three.
    #[test]
    fn the_ultrabeam_direction_goes_round() {
        let round: Vec<u8> = std::iter::successors(Some(0u8), |d| Some(super::ub_next_direction(*d))).take(7).collect();
        assert_eq!(round, [0, 1, 2, 0, 1, 2, 0]);
        assert_eq!(super::ub_next_direction(9), 0);
        assert_eq!(super::UB_DIRECTIONS, [0, 1, 2]);
        assert_eq!(super::ub_direction_label(1, "normal".into()), "180\u{00B0}");
        assert_eq!(super::ub_direction_label(2, "normal".into()), "BiDir");
        assert_eq!(super::ub_direction_label(0, "normal".into()), "normal", "the word of the front-end");
    }

    /// A press goes round all six, twice round the same; the other port's position is in use
    /// (nothing sent), any other is switched to.
    #[test]
    fn an_amplitec_press_goes_round_all_six() {
        let round: Vec<u8> = std::iter::successors(Some(1u8), |p| amplitec_round(*p)).take(13).collect();
        assert_eq!(round, [1, 2, 3, 4, 5, 6, 1, 2, 3, 4, 5, 6, 1]);
        assert_eq!(amplitec_round(0), None, "not known");
        assert_eq!(amplitec_move(4, 4), AmplitecMove::InUse(4));
        assert_eq!(amplitec_move(5, 4), AmplitecMove::Switch(5));
        assert_eq!(amplitec_move(3, 0), AmplitecMove::Switch(3), "the other not known");
    }

    /// The key says what the server says: green while the tune holds, red after a failed one
    /// and when not tuned (also when the tune went stale), grey while tuning and without a
    /// tuner for the chosen antenna.
    #[test]
    fn the_tuner_key_follows_the_server() {
        assert_eq!(tuner_key(true, false, false, 2, None), (Some(true), "OK"));
        assert_eq!(tuner_key(true, false, false, 3, None), (Some(false), "X"));
        assert_eq!(tuner_key(true, false, false, 4, Some(TuneFailure::NoAnswer)), (Some(false), "X"), "aborted");
        assert_eq!(tuner_key(true, false, false, 0, None), (Some(false), ""), "not tuned, or the tune is stale");
        assert_eq!(tuner_key(true, false, true, 2, None), (None, "tuning"));
        assert_eq!(tuner_key(false, false, false, 2, None), (None, "no tuner"), "no tuner for this antenna: grey");
        // A's antenna has none, a Yaesu on B can tune: grey, whatever the state beside it, until a
        // tune runs.
        for state in 0..=4 {
            assert_eq!(tuner_key(true, true, false, state, None), (None, ""), "state {state}");
        }
        assert_eq!(tuner_key(true, true, true, 0, None), (None, "tuning"));
        assert_eq!(tuner_key(false, true, false, 0, None), (None, "no tuner"));
        for why in TuneFailure::ALL {
            assert_eq!(tuner_key(true, false, false, 3, Some(why)), (Some(false), why.text()));
            assert_eq!(tuner_key(true, false, true, 3, Some(why)), (None, "tuning"), "asked again");
        }
    }

    /// A chosen rotor heading stands for its time and then lapses.
    #[test]
    fn a_chosen_heading_lapses() {
        let at = Instant::now();
        assert_eq!(chosen_heading(Some((900, at)), at + ROTOR_TARGET_FOR - Duration::from_millis(1)), Some(900));
        assert_eq!(chosen_heading(Some((900, at)), at + ROTOR_TARGET_FOR), None);
        assert_eq!(chosen_heading(None, at), None);
    }

    /// Each Amplitec position function is its own switch position, A and B alike; nothing else
    /// is a position.
    #[test]
    fn an_amplitec_key_is_its_own_position() {
        use RadioFunction::*;
        let a = [AmplitecA1, AmplitecA2, AmplitecA3, AmplitecA4, AmplitecA5, AmplitecA6];
        let b = [AmplitecB1, AmplitecB2, AmplitecB3, AmplitecB4, AmplitecB5, AmplitecB6];
        for (i, (fa, fb)) in a.iter().zip(b.iter()).enumerate() {
            assert_eq!((amplitec_position(*fa), amplitec_position(*fb)), (i as u8 + 1, i as u8 + 1));
        }
        for f in RadioFunction::ALL.iter().filter(|f| !a.contains(f) && !b.contains(f)) {
            assert_eq!(amplitec_position(*f), 0, "{f:?}");
        }
    }

    /// Each way back is the way there inverted: the volume curve, and a linear range.
    #[test]
    fn a_position_comes_back_from_its_value() {
        for i in 0..=50 {
            let frac = i as f32 / 50.0;
            let volume = crate::radio_function::midi_log_volume(frac);
            assert!((log_volume_fraction(volume) - frac).abs() < 1e-4, "volume at {frac}");
            let (lo, hi) = (-40.0, 40.0);
            assert!((fraction_in(lo + frac * (hi - lo), lo, hi) - frac).abs() < 1e-5, "linear at {frac}");
        }
        assert_eq!(fraction_in(99.0, 0.0, 10.0), 1.0);
        assert_eq!(log_volume_fraction(0.0), 0.0);
    }
}
