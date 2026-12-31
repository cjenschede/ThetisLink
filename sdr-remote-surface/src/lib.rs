// SPDX-License-Identifier: GPL-2.0-or-later

//! What a control surface can do: the list of radio functions shared by every kind of
//! control (MIDI today, HID control surfaces next). No UI and no I/O here.

pub mod base_place;
pub mod antenna;
pub mod mapping;
#[cfg(feature = "render")]
pub mod render;
pub mod masterhub;
pub mod n4pro;
pub mod screen;
pub mod streonor;

// ── Radio functions ──────────────────────────────────────────────────────

/// Declares the enum and `ALL` from one list, so a function cannot exist outside `ALL`
/// (the mapping picker shows `ALL`). The order is the order of the picker.
macro_rules! radio_functions {
    ($($name:ident,)*) => {
        /// All radio functions that a control (MIDI, a control surface) can be mapped to.
        ///
        /// The config keys are stored in the client config; changing one breaks a saved mapping.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum RadioFunction {
            $($name,)*
        }

        impl RadioFunction {
            /// All available functions, in the order of the mapping picker.
            pub const ALL: &'static [RadioFunction] = &[$(RadioFunction::$name,)*];
        }
    };
}

/// The modes a key can set, as the radios number them (Thetis and the Yaesu alike), with
/// their names: one list for the mode keys and the Yaesu panel's buttons.
pub const MODES: [(u8, &str); 8] =
    [(0, "LSB"), (1, "USB"), (3, "CW-L"), (4, "CW-U"), (5, "FM"), (6, "AM"), (7, "DIG-U"), (9, "DIG-L")];
/// AM and the synchronous AM its key goes on to, as the SDR numbers them.
const AM: u8 = 6;
const SAM: u8 = 10;

radio_functions! {
    Ptt,
    VfoATune,
    VfoBTune,
    Vrx1Tune,
    Vrx2Tune,
    Radio1Tune,
    Radio2Tune,
    MasterVolume,
    VfoAVolume,
    VfoBVolume,
    Vrx1Volume,
    Vrx2Volume,
    YaesuVolume,
    Radio2Volume,
    TxGain,
    Drive,
    ModeCycle,
    BandUp,
    BandDown,
    Rx2BandUp,
    Rx2BandDown,
    Radio1BandUp,
    Radio1BandDown,
    Radio2BandUp,
    Radio2BandDown,
    NrToggle,
    AnfToggle,
    Rx2Toggle,
    VfoSwap,
    PowerToggle,
    MicAgcToggle,
    FreqStepUp,
    FreqStepDown,
    SpectrumZoom,
    SpectrumPan,
    RefLevel,
    WaterfallContrast,
    Rx2SpectrumZoom,
    Rx2SpectrumPan,
    Rx2RefLevel,
    Rx2WaterfallContrast,
    FilterWiden,
    FilterNarrow,
    NrLevel,
    AgcMode,
    AgcGain,
    NbToggle,
    ApfToggle,
    VfoLock,
    RitToggle,
    RitOffset,
    XitToggle,
    XitOffset,
    SqlToggle,
    SqlLevel,
    CwSpeed,
    TuneToggle,
    TuneDrive,
    MuteAll,
    Rx1Mute,
    MonVolume,
    RxBalance,
    YaesuRfGain,
    YaesuMicGain,
    YaesuPtt,
    Radio2Ptt,
    YaesuSquelch,
    YaesuRfPower,
    Radio2RfGain,
    Radio2Squelch,
    Radio2RfPower,
    TunerTune,
    TunerAbort,
    SpeTune,
    Rf2kTune,
    AmplitecA1,
    AmplitecA2,
    AmplitecA3,
    AmplitecA4,
    AmplitecA5,
    AmplitecA6,
    AmplitecAStep,
    AmplitecB1,
    AmplitecB2,
    AmplitecB3,
    AmplitecB4,
    AmplitecB5,
    AmplitecB6,
    AmplitecBStep,
    RotorTarget,
    RotorGo,
    RotorStop,
    Radio1ModeCycle,
    Radio1AtuTune,
    Radio1Atu,
    Radio1AEqualsB,
    Radio1Split,
    Radio1VfoAB,
    Radio2ModeCycle,
    Radio2AtuTune,
    Radio2Atu,
    Radio2AEqualsB,
    Radio2Split,
    Radio2VfoAB,
    Radio2MicGain,
    ModeLsb,
    ModeUsb,
    ModeCwL,
    ModeCwU,
    ModeFm,
    ModeAm,
    ModeDigU,
    ModeDigL,
    Radio1ModeLsb,
    Radio1ModeUsb,
    Radio1ModeCwL,
    Radio1ModeCwU,
    Radio1ModeFm,
    Radio1ModeAm,
    Radio1ModeDigU,
    Radio1ModeDigL,
    Radio2ModeLsb,
    Radio2ModeUsb,
    Radio2ModeCwL,
    Radio2ModeCwU,
    Radio2ModeFm,
    Radio2ModeAm,
    Radio2ModeDigU,
    Radio2ModeDigL,
    Rx1Audio,
    Vrx1Audio,
    Vrx2Audio,
    Radio1Audio,
    Radio2Audio,
    VfoSync,
    Radio1Att,
    Radio1BkIn,
    Radio1Nar,
    Radio1Dnf,
    Radio1Agc,
    Radio1Ipo,
    Radio1Rit,
    Radio1Xit,
    Radio1ClarClear,
    Radio1MemUp,
    Radio1MemDown,
    Radio1Scan,
    Radio1VfoMem,
    Radio2Att,
    Radio2BkIn,
    Radio2Nar,
    Radio2Dnf,
    Radio2Agc,
    Radio2Ipo,
    Radio2Rit,
    Radio2Xit,
    Radio2ClarClear,
    Radio2MemUp,
    Radio2MemDown,
    Radio2Scan,
    Radio2VfoMem,
    SpePowerToggle,
    SpeOperate,
    SpeDriveUp,
    SpeDriveDown,
    Rf2kOperate,
    Rf2kDriveUp,
    Rf2kDriveDown,
    UltrabeamSync,
    Ultrabeam180,
    SpectrumRange,
    Rx2SpectrumRange,
    Rx2ModeLsb,
    Rx2ModeUsb,
    Rx2ModeCwL,
    Rx2ModeCwU,
    Rx2ModeFm,
    Rx2ModeAm,
    Rx2ModeDigU,
    Rx2ModeDigL,
    Rx2NrToggle,
    Rx2NbToggle,
    Rx2AnfToggle,
    Rx2ApfToggle,
    Rx2AgcMode,
    Rx2AgcGain,
    Rx2FilterWiden,
    Rx2FilterNarrow,
    Rx2SqlToggle,
    Rx2SqlLevel,
    Rx2VfoLock,
    Rx2ShowFrequency,
    Vrx1ShowFrequency,
    Vrx2ShowFrequency,
    Rx2ModeCycle,
    Rx2NrLevel,
    Rx1ShowFrequency,
    Vrx1ModeCycle,
    Vrx2ModeCycle,
    Rf2kShowFrequency,
    Rf2kSwr,
    Rf2kTemperature,
    Rf2kCurrent,
    Rf2kPower,
    Rf2kAnt1,
    Rf2kAnt2,
    Rf2kAnt3,
    Rf2kAnt4,
    Rf2kAntExt,
    Rf2kAntToggle,
    Rf2kTunerBypass,
    Rf2kTunerReset,
    Rf2kTunerStore,
    UltrabeamStep,
    UltrabeamBand,
    UltrabeamGo,
    UltrabeamBand40m,
    UltrabeamBand30m,
    UltrabeamBand20m,
    UltrabeamBand17m,
    UltrabeamBand15m,
    UltrabeamBand12m,
    UltrabeamBand10m,
    UltrabeamBand6m,
    UltrabeamElements,
    TunerYellow,
    TunerThreshold,
    TunerTunedBelow,
    TunerHysteresis,
    TunerMinPress,
    TunerMinTune,
    Rx1Window,
    Rx2Window,
    Vrx1Window,
    Vrx2Window,
    Radio1Window,
    Radio2Window,
    MicLevel,
    Rx1Level,
    Rx2Level,
    Vrx1Level,
    Vrx2Level,
    Radio1Level,
    Radio2Level,
    Record,
    PlayRecording,
    TunerSelect,
    Vrx1CopyVfo,
    Vrx1SpectrumZoom,
    Vrx1SpectrumRange,
    Vrx1RefLevel,
    Vrx1FilterWiden,
    Vrx1FilterNarrow,
    Vrx2CopyVfo,
    Vrx2SpectrumZoom,
    Vrx2SpectrumRange,
    Vrx2RefLevel,
    Vrx2FilterWiden,
    Vrx2FilterNarrow,
    Vrx1ModeLsb,
    Vrx1ModeUsb,
    Vrx1ModeAm,
    Vrx1ModeFm,
    Vrx2ModeLsb,
    Vrx2ModeUsb,
    Vrx2ModeAm,
    Vrx2ModeFm,
    Rx1Meter,
    Rx2Meter,
    Vrx1Meter,
    Vrx2Meter,
    Rf2kErrorReset,
    Radio1Meter,
    Radio2Meter,
}

impl RadioFunction {
    /// The label for a key with a picture: without the make of the device, which the picture shows, so
    /// what is left can be larger. Only of devices whose labels say enough without it.
    pub fn short_label(&self) -> &'static str {
        let label = self.label();
        ["Ultrabeam ", "RF2K-S ", "RF2K ", "SPE ", "Amplitec "].iter().find_map(|make| label.strip_prefix(make)).unwrap_or(label)
    }

    /// For a key that sets one mode: its label in two, what it sets and the name of the mode it
    /// stands for while the radio is in `now` ("Mode", "USB").
    pub fn mode_label(&self, now: u8) -> Option<(&'static str, &'static str)> {
        let (_, mode) = self.mode()?;
        let name = MODES.iter().find(|m| m.0 == mode)?.1;
        Some((self.label().strip_suffix(name)?.trim_end(), if self.mode_in(now) == Some(SAM) { "SAM" } else { name }))
    }

    /// For a key that sets one mode: the mode it stands for while its radio is in `now`. The AM key
    /// of an SDR receiver also stands for SAM; a Yaesu has none.
    fn mode_in(&self, now: u8) -> Option<u8> {
        self.mode().map(|(radio, mode)| if mode == AM && now == SAM && !matches!(radio, 1 | 2) { SAM } else { mode })
    }

    /// Whether the key of one mode is the mode its radio is in, `now`.
    pub fn is_mode(&self, now: u8) -> Option<bool> {
        self.mode_in(now).map(|mode| mode == now)
    }

    /// The mode a press on the key of one mode sets while its radio is in `now`: its own, and the
    /// AM key of an SDR receiver in AM goes on to SAM (and from there back to AM).
    pub fn mode_set_from(&self, now: u8) -> Option<u8> {
        self.mode().map(|(radio, mode)| if mode == AM && now == AM && !matches!(radio, 1 | 2) { SAM } else { mode })
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Ptt => "SDR PTT",
            Self::VfoATune => "RX1 Frequency",
            Self::VfoBTune => "RX2 Frequency",
            Self::Vrx1Tune => "VRX1 Frequency",
            Self::Vrx2Tune => "VRX2 Frequency",
            Self::Radio1Tune => "Radio1 Frequency",
            Self::Radio2Tune => "Radio2 Frequency",
            Self::MasterVolume => "RX1 Master Volume",
            Self::VfoAVolume => "RX1 Volume",
            Self::VfoBVolume => "RX2 Volume",
            Self::Vrx1Volume => "VRX1 Volume",
            Self::Vrx2Volume => "VRX2 Volume",
            Self::TxGain => "TX Gain",
            Self::Drive => "Drive",
            Self::ModeCycle => "Mode Cycle",
            Self::BandUp => "RX1 Band Up",
            Self::BandDown => "RX1 Band Down",
            Self::Rx2BandUp => "RX2 Band Up",
            Self::Rx2BandDown => "RX2 Band Down",
            Self::Radio1BandUp => "Radio1 Band Up",
            Self::Radio1BandDown => "Radio1 Band Down",
            Self::Radio2BandUp => "Radio2 Band Up",
            Self::Radio2BandDown => "Radio2 Band Down",
            Self::NrToggle => "NR Toggle",
            Self::Rx2NrToggle => "RX2 NR Toggle",
            Self::AnfToggle => "ANF Toggle",
            Self::Rx2AnfToggle => "RX2 ANF Toggle",
            Self::Rx2Toggle => "RX2 Audio",
            Self::VfoSwap => "A ⇔ B Swap",
            Self::PowerToggle => "Power Toggle",
            Self::MicAgcToggle => "Mic AGC Toggle",
            Self::FreqStepUp => "Freq Step Up",
            Self::FreqStepDown => "Freq Step Down",
            Self::SpectrumZoom => "Spectrum Zoom",
            Self::SpectrumPan => "Spectrum Pan",
            Self::RefLevel => "Ref Level",
            Self::WaterfallContrast => "Waterfall Contrast",
            Self::Rx2SpectrumZoom => "RX2 Spectrum Zoom",
            Self::Rx2SpectrumPan => "RX2 Spectrum Pan",
            Self::Rx2RefLevel => "RX2 Ref Level",
            Self::Rx2WaterfallContrast => "RX2 Waterfall Contrast",
            Self::FilterWiden => "Filter Widen",
            Self::Rx2FilterWiden => "RX2 Filter Widen",
            Self::FilterNarrow => "Filter Narrow",
            Self::Rx2FilterNarrow => "RX2 Filter Narrow",
            Self::NrLevel => "NR Level",
            Self::AgcMode => "AGC Mode",
            Self::Rx2AgcMode => "RX2 AGC Mode",
            Self::AgcGain => "AGC Gain",
            Self::Rx2AgcGain => "RX2 AGC Gain",
            Self::NbToggle => "NB Toggle",
            Self::Rx2NbToggle => "RX2 NB Toggle",
            Self::ApfToggle => "APF Toggle",
            Self::Rx2ApfToggle => "RX2 APF Toggle",
            Self::VfoLock => "VFO Lock",
            Self::Rx2VfoLock => "RX2 VFO Lock",
            Self::Rx2ShowFrequency => "RX2 Show Frequency",
            Self::Vrx1ShowFrequency => "VRX1 Show Frequency",
            Self::Vrx2ShowFrequency => "VRX2 Show Frequency",
            Self::Rx2ModeCycle => "RX2 Mode Cycle",
            Self::Rx2NrLevel => "RX2 NR Level",
            Self::Rx1ShowFrequency => "RX1 Show Frequency",
            Self::Vrx1ModeCycle => "VRX1 Mode Cycle",
            Self::Vrx2ModeCycle => "VRX2 Mode Cycle",
            Self::RitToggle => "RIT Toggle",
            Self::RitOffset => "RIT Offset",
            Self::XitToggle => "XIT Toggle",
            Self::XitOffset => "XIT Offset",
            Self::SqlToggle => "SQL Toggle",
            Self::Rx2SqlToggle => "RX2 SQL Toggle",
            Self::SqlLevel => "SQL Level",
            Self::Rx2SqlLevel => "RX2 SQL Level",
            Self::CwSpeed => "CW Speed",
            Self::TuneToggle => "Tune Toggle",
            Self::TuneDrive => "Tune Drive",
            Self::MuteAll => "Mute All",
            Self::Rx1Mute => "RX1 Mute",
            Self::MonVolume => "Monitor Volume",
            Self::RxBalance => "RX Balance",
            Self::YaesuVolume => "Radio1 Volume",
            Self::Radio2Volume => "Radio2 Volume",
            Self::YaesuRfGain => "Radio1 RF Gain",
            Self::YaesuMicGain => "Radio1 Mic Gain",
            Self::YaesuPtt => "Radio1 PTT",
            Self::Radio2Ptt => "Radio2 PTT",
            Self::YaesuSquelch => "Radio1 Squelch",
            Self::YaesuRfPower => "Radio1 Power",
            Self::Radio2RfGain => "Radio2 RF Gain",
            Self::Radio2Squelch => "Radio2 Squelch",
            Self::Radio2RfPower => "Radio2 Power",
            Self::TunerTune => "Tuner Tune",
            Self::TunerAbort => "Tuner Abort",
            Self::SpeTune => "SPE Tune",
            Self::Rf2kTune => "RF2K Tune",
            Self::AmplitecA1 => "Amplitec A1",
            Self::AmplitecA2 => "Amplitec A2",
            Self::AmplitecA3 => "Amplitec A3",
            Self::AmplitecA4 => "Amplitec A4",
            Self::AmplitecA5 => "Amplitec A5",
            Self::AmplitecA6 => "Amplitec A6",
            Self::AmplitecAStep => "Amplitec A",
            Self::AmplitecB1 => "Amplitec B1",
            Self::AmplitecB2 => "Amplitec B2",
            Self::AmplitecB3 => "Amplitec B3",
            Self::AmplitecB4 => "Amplitec B4",
            Self::AmplitecB5 => "Amplitec B5",
            Self::AmplitecB6 => "Amplitec B6",
            Self::AmplitecBStep => "Amplitec B",
            Self::RotorTarget => "Rotor Heading",
            Self::RotorGo => "Rotor Go",
            Self::RotorStop => "Rotor Stop",
            Self::Radio1ModeCycle => "Radio1 Mode",
            Self::Radio1AtuTune => "Radio1 ATU Tune",
            Self::Radio1Atu => "Radio1 ATU",
            Self::Radio1AEqualsB => "Radio1 A=B",
            Self::Radio1Split => "Radio1 Split",
            Self::Radio1VfoAB => "Radio1 A/B",
            Self::Radio2ModeCycle => "Radio2 Mode",
            Self::Radio2AtuTune => "Radio2 ATU Tune",
            Self::Radio2Atu => "Radio2 ATU",
            Self::Radio2AEqualsB => "Radio2 A=B",
            Self::Radio2Split => "Radio2 Split",
            Self::Radio2VfoAB => "Radio2 A/B",
            Self::Radio2MicGain => "Radio2 Mic Gain",
            Self::ModeLsb => "Mode LSB",
            Self::Rx2ModeLsb => "RX2 Mode LSB",
            Self::ModeUsb => "Mode USB",
            Self::Rx2ModeUsb => "RX2 Mode USB",
            Self::ModeCwL => "Mode CW-L",
            Self::Rx2ModeCwL => "RX2 Mode CW-L",
            Self::ModeCwU => "Mode CW-U",
            Self::Rx2ModeCwU => "RX2 Mode CW-U",
            Self::ModeFm => "Mode FM",
            Self::Rx2ModeFm => "RX2 Mode FM",
            Self::ModeAm => "Mode AM",
            Self::Rx2ModeAm => "RX2 Mode AM",
            Self::ModeDigU => "Mode DIG-U",
            Self::Rx2ModeDigU => "RX2 Mode DIG-U",
            Self::ModeDigL => "Mode DIG-L",
            Self::Rx2ModeDigL => "RX2 Mode DIG-L",
            Self::Radio1ModeLsb => "Radio1 Mode LSB",
            Self::Radio1ModeUsb => "Radio1 Mode USB",
            Self::Radio1ModeCwL => "Radio1 Mode CW-L",
            Self::Radio1ModeCwU => "Radio1 Mode CW-U",
            Self::Radio1ModeFm => "Radio1 Mode FM",
            Self::Radio1ModeAm => "Radio1 Mode AM",
            Self::Radio1ModeDigU => "Radio1 Mode DIG-U",
            Self::Radio1ModeDigL => "Radio1 Mode DIG-L",
            Self::Radio2ModeLsb => "Radio2 Mode LSB",
            Self::Radio2ModeUsb => "Radio2 Mode USB",
            Self::Radio2ModeCwL => "Radio2 Mode CW-L",
            Self::Radio2ModeCwU => "Radio2 Mode CW-U",
            Self::Radio2ModeFm => "Radio2 Mode FM",
            Self::Radio2ModeAm => "Radio2 Mode AM",
            Self::Radio2ModeDigU => "Radio2 Mode DIG-U",
            Self::Radio2ModeDigL => "Radio2 Mode DIG-L",
            Self::Rx1Audio => "RX1 Audio",
            Self::Vrx1Audio => "VRX1 Audio",
            Self::Vrx2Audio => "VRX2 Audio",
            Self::Radio1Audio => "Radio1 Audio",
            Self::Radio2Audio => "Radio2 Audio",
            Self::VfoSync => "VFO Sync",
            Self::Radio1Att => "Radio1 ATT",
            Self::Radio1BkIn => "Radio1 BK-IN",
            Self::Radio1Nar => "Radio1 NAR",
            Self::Radio1Dnf => "Radio1 DNF",
            Self::Radio1Agc => "Radio1 AGC",
            Self::Radio1Ipo => "Radio1 IPO/AMP",
            Self::Radio1Rit => "Radio1 RIT",
            Self::Radio1Xit => "Radio1 XIT",
            Self::Radio1ClarClear => "Radio1 Clar Clear",
            Self::Radio1MemUp => "Radio1 Mem+",
            Self::Radio1MemDown => "Radio1 Mem-",
            Self::Radio1Scan => "Radio1 Scan",
            Self::Radio1VfoMem => "Radio1 V/M",
            Self::Radio2Att => "Radio2 ATT",
            Self::Radio2BkIn => "Radio2 BK-IN",
            Self::Radio2Nar => "Radio2 NAR",
            Self::Radio2Dnf => "Radio2 DNF",
            Self::Radio2Agc => "Radio2 AGC",
            Self::Radio2Ipo => "Radio2 IPO/AMP",
            Self::Radio2Rit => "Radio2 RIT",
            Self::Radio2Xit => "Radio2 XIT",
            Self::Radio2ClarClear => "Radio2 Clar Clear",
            Self::Radio2MemUp => "Radio2 Mem+",
            Self::Radio2MemDown => "Radio2 Mem-",
            Self::Radio2Scan => "Radio2 Scan",
            Self::Radio2VfoMem => "Radio2 V/M",
            Self::SpePowerToggle => "SPE Power",
            Self::SpeOperate => "SPE Operate",
            Self::SpeDriveUp => "SPE Drive+",
            Self::SpeDriveDown => "SPE Drive-",
            Self::Rf2kOperate => "RF2K-S Operate",
            Self::Rf2kDriveUp => "RF2K-S Drive+",
            Self::Rf2kDriveDown => "RF2K-S Drive-",
            Self::UltrabeamSync => "Ultrabeam Sync",
            Self::Ultrabeam180 => "Ultrabeam Direction",
            Self::SpectrumRange => "Spectrum Range",
            Self::Rx2SpectrumRange => "RX2 Spectrum Range",
            Self::Rf2kShowFrequency => "RF2K-S Frequency",
            Self::Rf2kSwr => "RF2K-S SWR",
            Self::Rf2kTemperature => "RF2K-S Temp",
            Self::Rf2kCurrent => "RF2K-S Current",
            Self::Rf2kPower => "RF2K-S Power",
            Self::Rf2kAnt1 => "RF2K-S Ant 1",
            Self::Rf2kAnt2 => "RF2K-S Ant 2",
            Self::Rf2kAnt3 => "RF2K-S Ant 3",
            Self::Rf2kAnt4 => "RF2K-S Ant 4",
            Self::Rf2kAntExt => "RF2K-S Ant Ext",
            Self::Rf2kAntToggle => "RF2K-S Ant Toggle",
            Self::Rf2kTunerBypass => "RF2K-S Tuner Bypass",
            Self::Rf2kTunerReset => "RF2K-S Tuner Reset",
            Self::Rf2kTunerStore => "RF2K-S Tuner Store",
            Self::Rf2kErrorReset => "RF2K-S Reset",
            Self::UltrabeamStep => "Ultrabeam Frequency",
            Self::UltrabeamBand => "Ultrabeam Band",
            Self::UltrabeamGo => "Ultrabeam Go",
            Self::UltrabeamBand40m => "Ultrabeam 40m",
            Self::UltrabeamBand30m => "Ultrabeam 30m",
            Self::UltrabeamBand20m => "Ultrabeam 20m",
            Self::UltrabeamBand17m => "Ultrabeam 17m",
            Self::UltrabeamBand15m => "Ultrabeam 15m",
            Self::UltrabeamBand12m => "Ultrabeam 12m",
            Self::UltrabeamBand10m => "Ultrabeam 10m",
            Self::UltrabeamBand6m => "Ultrabeam 6m",
            Self::UltrabeamElements => "Ultrabeam Elements",
            Self::TunerYellow => "Tuner Yellow Wire",
            Self::TunerThreshold => "Tuner Threshold",
            Self::TunerTunedBelow => "Tuner Tuned Below",
            Self::TunerHysteresis => "Tuner Hysteresis",
            Self::TunerMinPress => "Tuner Min Press",
            Self::TunerMinTune => "Tuner Min Tune",
            Self::Rx1Window => "RX1 Window",
            Self::Rx2Window => "RX2 Window",
            Self::Vrx1Window => "VRX1 Window",
            Self::Vrx2Window => "VRX2 Window",
            Self::Radio1Window => "Radio1 Window",
            Self::Radio2Window => "Radio2 Window",
            Self::MicLevel => "Mic Level",
            Self::Rx1Level => "RX1 Level",
            Self::Rx2Level => "RX2 Level",
            Self::Vrx1Level => "VRX1 Level",
            Self::Vrx2Level => "VRX2 Level",
            Self::Radio1Level => "Radio1 Level",
            Self::Radio2Level => "Radio2 Level",
            Self::Record => "Record",
            Self::PlayRecording => "Play",
            Self::TunerSelect => "Tuner Select",
            Self::Vrx1CopyVfo => "VRX1 Copy VFO",
            Self::Vrx1SpectrumZoom => "VRX1 Spectrum Zoom",
            Self::Vrx1SpectrumRange => "VRX1 Spectrum Range",
            Self::Vrx1RefLevel => "VRX1 Ref Level",
            Self::Vrx1FilterWiden => "VRX1 Filter Widen",
            Self::Vrx1FilterNarrow => "VRX1 Filter Narrow",
            Self::Vrx2CopyVfo => "VRX2 Copy VFO",
            Self::Vrx2SpectrumZoom => "VRX2 Spectrum Zoom",
            Self::Vrx2SpectrumRange => "VRX2 Spectrum Range",
            Self::Vrx2RefLevel => "VRX2 Ref Level",
            Self::Vrx2FilterWiden => "VRX2 Filter Widen",
            Self::Vrx2FilterNarrow => "VRX2 Filter Narrow",
            Self::Vrx1ModeLsb => "VRX1 Mode LSB",
            Self::Vrx1ModeUsb => "VRX1 Mode USB",
            Self::Vrx1ModeAm => "VRX1 Mode AM",
            Self::Vrx1ModeFm => "VRX1 Mode FM",
            Self::Vrx2ModeLsb => "VRX2 Mode LSB",
            Self::Vrx2ModeUsb => "VRX2 Mode USB",
            Self::Vrx2ModeAm => "VRX2 Mode AM",
            Self::Vrx2ModeFm => "VRX2 Mode FM",
            Self::Rx1Meter => "RX1 Meter",
            Self::Rx2Meter => "RX2 Meter",
            Self::Vrx1Meter => "VRX1 Meter",
            Self::Vrx2Meter => "VRX2 Meter",
            Self::Radio1Meter => "Radio1 Meter",
            Self::Radio2Meter => "Radio2 Meter",
        }
    }

    pub fn config_key(&self) -> &'static str {
        match self {
            Self::Ptt => "ptt",
            Self::VfoATune => "vfo_a_tune",
            Self::VfoBTune => "vfo_b_tune",
            Self::Vrx1Tune => "vrx1_frequency",
            Self::Vrx2Tune => "vrx2_frequency",
            Self::Radio1Tune => "radio1_frequency",
            Self::Radio2Tune => "radio2_frequency",
            Self::MasterVolume => "master_volume",
            Self::VfoAVolume => "vfo_a_volume",
            Self::VfoBVolume => "vfo_b_volume",
            Self::Vrx1Volume => "vrx1_volume",
            Self::Vrx2Volume => "vrx2_volume",
            Self::TxGain => "tx_gain",
            Self::Drive => "drive",
            Self::ModeCycle => "mode_cycle",
            Self::BandUp => "band_up",
            Self::BandDown => "band_down",
            Self::Rx2BandUp => "rx2_band_up",
            Self::Rx2BandDown => "rx2_band_down",
            Self::Radio1BandUp => "radio1_band_up",
            Self::Radio1BandDown => "radio1_band_down",
            Self::Radio2BandUp => "radio2_band_up",
            Self::Radio2BandDown => "radio2_band_down",
            Self::NrToggle => "nr_toggle",
            Self::Rx2NrToggle => "rx2_nr_toggle",
            Self::AnfToggle => "anf_toggle",
            Self::Rx2AnfToggle => "rx2_anf_toggle",
            Self::Rx2Toggle => "rx2_toggle",
            Self::VfoSwap => "vfo_swap",
            Self::PowerToggle => "power_toggle",
            Self::MicAgcToggle => "mic_agc_toggle",
            Self::FreqStepUp => "freq_step_up",
            Self::FreqStepDown => "freq_step_down",
            Self::SpectrumZoom => "spectrum_zoom",
            Self::SpectrumPan => "spectrum_pan",
            Self::RefLevel => "ref_level",
            Self::WaterfallContrast => "waterfall_contrast",
            Self::Rx2SpectrumZoom => "rx2_spectrum_zoom",
            Self::Rx2SpectrumPan => "rx2_spectrum_pan",
            Self::Rx2RefLevel => "rx2_ref_level",
            Self::Rx2WaterfallContrast => "rx2_waterfall_contrast",
            Self::FilterWiden => "filter_widen",
            Self::Rx2FilterWiden => "rx2_filter_widen",
            Self::FilterNarrow => "filter_narrow",
            Self::Rx2FilterNarrow => "rx2_filter_narrow",
            Self::NrLevel => "nr_level",
            Self::AgcMode => "agc_mode",
            Self::Rx2AgcMode => "rx2_agc_mode",
            Self::AgcGain => "agc_gain",
            Self::Rx2AgcGain => "rx2_agc_gain",
            Self::NbToggle => "nb_toggle",
            Self::Rx2NbToggle => "rx2_nb_toggle",
            Self::ApfToggle => "apf_toggle",
            Self::Rx2ApfToggle => "rx2_apf_toggle",
            Self::VfoLock => "vfo_lock",
            Self::Rx2VfoLock => "rx2_vfo_lock",
            Self::Rx2ShowFrequency => "rx2_show_frequency",
            Self::Vrx1ShowFrequency => "vrx1_show_frequency",
            Self::Vrx2ShowFrequency => "vrx2_show_frequency",
            Self::Rx2ModeCycle => "rx2_mode_cycle",
            Self::Rx2NrLevel => "rx2_nr_level",
            Self::Rx1ShowFrequency => "rx1_show_frequency",
            Self::Vrx1ModeCycle => "vrx1_mode_cycle",
            Self::Vrx2ModeCycle => "vrx2_mode_cycle",
            Self::RitToggle => "rit_toggle",
            Self::RitOffset => "rit_offset",
            Self::XitToggle => "xit_toggle",
            Self::XitOffset => "xit_offset",
            Self::SqlToggle => "sql_toggle",
            Self::Rx2SqlToggle => "rx2_sql_toggle",
            Self::SqlLevel => "sql_level",
            Self::Rx2SqlLevel => "rx2_sql_level",
            Self::CwSpeed => "cw_speed",
            Self::TuneToggle => "tune_toggle",
            Self::TuneDrive => "tune_drive",
            Self::MuteAll => "mute_all",
            Self::Rx1Mute => "rx1_mute",
            Self::MonVolume => "mon_volume",
            Self::RxBalance => "rx_balance",
            Self::YaesuVolume => "yaesu_volume",
            Self::Radio2Volume => "radio2_volume",
            Self::YaesuRfGain => "yaesu_rf_gain",
            Self::YaesuMicGain => "yaesu_mic_gain",
            Self::YaesuPtt => "yaesu_ptt",
            Self::Radio2Ptt => "radio2_ptt",
            Self::YaesuSquelch => "radio1_squelch",
            Self::YaesuRfPower => "radio1_rf_power",
            Self::Radio2RfGain => "radio2_rf_gain",
            Self::Radio2Squelch => "radio2_squelch",
            Self::Radio2RfPower => "radio2_rf_power",
            Self::TunerTune => "tuner_tune",
            Self::TunerAbort => "tuner_abort",
            Self::SpeTune => "spe_tune",
            Self::Rf2kTune => "rf2k_tune",
            Self::AmplitecA1 => "amplitec_a1",
            Self::AmplitecA2 => "amplitec_a2",
            Self::AmplitecA3 => "amplitec_a3",
            Self::AmplitecA4 => "amplitec_a4",
            Self::AmplitecA5 => "amplitec_a5",
            Self::AmplitecA6 => "amplitec_a6",
            Self::AmplitecAStep => "amplitec_a_step",
            Self::AmplitecB1 => "amplitec_b1",
            Self::AmplitecB2 => "amplitec_b2",
            Self::AmplitecB3 => "amplitec_b3",
            Self::AmplitecB4 => "amplitec_b4",
            Self::AmplitecB5 => "amplitec_b5",
            Self::AmplitecB6 => "amplitec_b6",
            Self::AmplitecBStep => "amplitec_b_step",
            Self::RotorTarget => "rotor_target",
            Self::RotorGo => "rotor_go",
            Self::RotorStop => "rotor_stop",
            Self::Radio1ModeCycle => "radio1_mode_cycle",
            Self::Radio1AtuTune => "radio1_atu_tune",
            Self::Radio1Atu => "radio1_atu",
            Self::Radio1AEqualsB => "radio1_a_equals_b",
            Self::Radio1Split => "radio1_split",
            Self::Radio1VfoAB => "radio1_vfo_ab",
            Self::Radio2ModeCycle => "radio2_mode_cycle",
            Self::Radio2AtuTune => "radio2_atu_tune",
            Self::Radio2Atu => "radio2_atu",
            Self::Radio2AEqualsB => "radio2_a_equals_b",
            Self::Radio2Split => "radio2_split",
            Self::Radio2VfoAB => "radio2_vfo_ab",
            Self::Radio2MicGain => "radio2_mic_gain",
            Self::ModeLsb => "mode_lsb",
            Self::Rx2ModeLsb => "rx2_mode_lsb",
            Self::ModeUsb => "mode_usb",
            Self::Rx2ModeUsb => "rx2_mode_usb",
            Self::ModeCwL => "mode_cw_l",
            Self::Rx2ModeCwL => "rx2_mode_cw_l",
            Self::ModeCwU => "mode_cw_u",
            Self::Rx2ModeCwU => "rx2_mode_cw_u",
            Self::ModeFm => "mode_fm",
            Self::Rx2ModeFm => "rx2_mode_fm",
            Self::ModeAm => "mode_am",
            Self::Rx2ModeAm => "rx2_mode_am",
            Self::ModeDigU => "mode_dig_u",
            Self::Rx2ModeDigU => "rx2_mode_dig_u",
            Self::ModeDigL => "mode_dig_l",
            Self::Rx2ModeDigL => "rx2_mode_dig_l",
            Self::Radio1ModeLsb => "radio1_mode_lsb",
            Self::Radio1ModeUsb => "radio1_mode_usb",
            Self::Radio1ModeCwL => "radio1_mode_cw_l",
            Self::Radio1ModeCwU => "radio1_mode_cw_u",
            Self::Radio1ModeFm => "radio1_mode_fm",
            Self::Radio1ModeAm => "radio1_mode_am",
            Self::Radio1ModeDigU => "radio1_mode_dig_u",
            Self::Radio1ModeDigL => "radio1_mode_dig_l",
            Self::Radio2ModeLsb => "radio2_mode_lsb",
            Self::Radio2ModeUsb => "radio2_mode_usb",
            Self::Radio2ModeCwL => "radio2_mode_cw_l",
            Self::Radio2ModeCwU => "radio2_mode_cw_u",
            Self::Radio2ModeFm => "radio2_mode_fm",
            Self::Radio2ModeAm => "radio2_mode_am",
            Self::Radio2ModeDigU => "radio2_mode_dig_u",
            Self::Radio2ModeDigL => "radio2_mode_dig_l",
            Self::Rx1Audio => "rx1_audio",
            Self::Vrx1Audio => "vrx1_audio",
            Self::Vrx2Audio => "vrx2_audio",
            Self::Radio1Audio => "radio1_audio",
            Self::Radio2Audio => "radio2_audio",
            Self::VfoSync => "vfo_sync",
            Self::Radio1Att => "radio1_att",
            Self::Radio1BkIn => "radio1_bk_in",
            Self::Radio1Nar => "radio1_nar",
            Self::Radio1Dnf => "radio1_dnf",
            Self::Radio1Agc => "radio1_agc",
            Self::Radio1Ipo => "radio1_ipo",
            Self::Radio1Rit => "radio1_rit",
            Self::Radio1Xit => "radio1_xit",
            Self::Radio1ClarClear => "radio1_clar_clear",
            Self::Radio1MemUp => "radio1_mem_up",
            Self::Radio1MemDown => "radio1_mem_down",
            Self::Radio1Scan => "radio1_scan",
            Self::Radio1VfoMem => "radio1_vfo_mem",
            Self::Radio2Att => "radio2_att",
            Self::Radio2BkIn => "radio2_bk_in",
            Self::Radio2Nar => "radio2_nar",
            Self::Radio2Dnf => "radio2_dnf",
            Self::Radio2Agc => "radio2_agc",
            Self::Radio2Ipo => "radio2_ipo",
            Self::Radio2Rit => "radio2_rit",
            Self::Radio2Xit => "radio2_xit",
            Self::Radio2ClarClear => "radio2_clar_clear",
            Self::Radio2MemUp => "radio2_mem_up",
            Self::Radio2MemDown => "radio2_mem_down",
            Self::Radio2Scan => "radio2_scan",
            Self::Radio2VfoMem => "radio2_vfo_mem",
            Self::SpePowerToggle => "spe_power_toggle",
            Self::SpeOperate => "spe_operate",
            Self::SpeDriveUp => "spe_drive_up",
            Self::SpeDriveDown => "spe_drive_down",
            Self::Rf2kOperate => "rf2k_operate",
            Self::Rf2kDriveUp => "rf2k_drive_up",
            Self::Rf2kDriveDown => "rf2k_drive_down",
            Self::UltrabeamSync => "ultrabeam_sync",
            Self::Ultrabeam180 => "ultrabeam_180",
            Self::SpectrumRange => "spectrum_range",
            Self::Rx2SpectrumRange => "rx2_spectrum_range",
            Self::Rf2kShowFrequency => "rf2k_show_frequency",
            Self::Rf2kSwr => "rf2k_swr",
            Self::Rf2kTemperature => "rf2k_temperature",
            Self::Rf2kCurrent => "rf2k_current",
            Self::Rf2kPower => "rf2k_power",
            Self::Rf2kAnt1 => "rf2k_ant_1",
            Self::Rf2kAnt2 => "rf2k_ant_2",
            Self::Rf2kAnt3 => "rf2k_ant_3",
            Self::Rf2kAnt4 => "rf2k_ant_4",
            Self::Rf2kAntExt => "rf2k_ant_ext",
            Self::Rf2kAntToggle => "rf2k_ant_toggle",
            Self::Rf2kTunerBypass => "rf2k_tuner_bypass",
            Self::Rf2kTunerReset => "rf2k_tuner_reset",
            Self::Rf2kTunerStore => "rf2k_tuner_store",
            Self::Rf2kErrorReset => "rf2k_error_reset",
            Self::UltrabeamStep => "ultrabeam_step",
            Self::UltrabeamBand => "ultrabeam_band",
            Self::UltrabeamGo => "ultrabeam_go",
            Self::UltrabeamBand40m => "ultrabeam_40m",
            Self::UltrabeamBand30m => "ultrabeam_30m",
            Self::UltrabeamBand20m => "ultrabeam_20m",
            Self::UltrabeamBand17m => "ultrabeam_17m",
            Self::UltrabeamBand15m => "ultrabeam_15m",
            Self::UltrabeamBand12m => "ultrabeam_12m",
            Self::UltrabeamBand10m => "ultrabeam_10m",
            Self::UltrabeamBand6m => "ultrabeam_6m",
            Self::UltrabeamElements => "ultrabeam_elements",
            Self::TunerYellow => "tuner_yellow",
            Self::TunerThreshold => "tuner_threshold",
            Self::TunerTunedBelow => "tuner_tuned_below",
            Self::TunerHysteresis => "tuner_hysteresis",
            Self::TunerMinPress => "tuner_min_press",
            Self::TunerMinTune => "tuner_min_tune",
            Self::Rx1Window => "rx1_window",
            Self::Rx2Window => "rx2_window",
            Self::Vrx1Window => "vrx1_window",
            Self::Vrx2Window => "vrx2_window",
            Self::Radio1Window => "radio1_window",
            Self::Radio2Window => "radio2_window",
            Self::MicLevel => "mic_level",
            Self::Rx1Level => "rx1_level",
            Self::Rx2Level => "rx2_level",
            Self::Vrx1Level => "vrx1_level",
            Self::Vrx2Level => "vrx2_level",
            Self::Radio1Level => "radio1_level",
            Self::Radio2Level => "radio2_level",
            Self::Record => "record",
            Self::PlayRecording => "play_recording",
            Self::TunerSelect => "tuner_select",
            Self::Vrx1CopyVfo => "vrx1_copy_vfo",
            Self::Vrx1SpectrumZoom => "vrx1_spectrum_zoom",
            Self::Vrx1SpectrumRange => "vrx1_spectrum_range",
            Self::Vrx1RefLevel => "vrx1_ref_level",
            Self::Vrx1FilterWiden => "vrx1_filter_widen",
            Self::Vrx1FilterNarrow => "vrx1_filter_narrow",
            Self::Vrx2CopyVfo => "vrx2_copy_vfo",
            Self::Vrx2SpectrumZoom => "vrx2_spectrum_zoom",
            Self::Vrx2SpectrumRange => "vrx2_spectrum_range",
            Self::Vrx2RefLevel => "vrx2_ref_level",
            Self::Vrx2FilterWiden => "vrx2_filter_widen",
            Self::Vrx2FilterNarrow => "vrx2_filter_narrow",
            Self::Vrx1ModeLsb => "vrx1_mode_lsb",
            Self::Vrx1ModeUsb => "vrx1_mode_usb",
            Self::Vrx1ModeAm => "vrx1_mode_am",
            Self::Vrx1ModeFm => "vrx1_mode_fm",
            Self::Vrx2ModeLsb => "vrx2_mode_lsb",
            Self::Vrx2ModeUsb => "vrx2_mode_usb",
            Self::Vrx2ModeAm => "vrx2_mode_am",
            Self::Vrx2ModeFm => "vrx2_mode_fm",
            Self::Rx1Meter => "rx1_meter",
            Self::Rx2Meter => "rx2_meter",
            Self::Vrx1Meter => "vrx1_meter",
            Self::Vrx2Meter => "vrx2_meter",
            Self::Radio1Meter => "radio1_meter",
            Self::Radio2Meter => "radio2_meter",
        }
    }

    pub fn from_config_key(key: &str) -> Option<Self> {
        match key {
            "ptt" => Some(Self::Ptt),
            "vfo_a_tune" | "rx1_frequency" => Some(Self::VfoATune),
            "vfo_b_tune" | "rx2_frequency" => Some(Self::VfoBTune),
            "vrx1_frequency" => Some(Self::Vrx1Tune),
            "vrx2_frequency" => Some(Self::Vrx2Tune),
            "radio1_frequency" => Some(Self::Radio1Tune),
            "radio2_frequency" => Some(Self::Radio2Tune),
            "master_volume" => Some(Self::MasterVolume),
            "vfo_a_volume" | "rx1_volume" => Some(Self::VfoAVolume),
            "vfo_b_volume" | "rx2_volume" => Some(Self::VfoBVolume),
            "vrx1_volume" => Some(Self::Vrx1Volume),
            "vrx2_volume" => Some(Self::Vrx2Volume),
            "tx_gain" => Some(Self::TxGain),
            "drive" => Some(Self::Drive),
            "mode_cycle" => Some(Self::ModeCycle),
            "band_up" | "rx1_band_up" => Some(Self::BandUp),
            "band_down" | "rx1_band_down" => Some(Self::BandDown),
            "rx2_band_up" => Some(Self::Rx2BandUp),
            "rx2_band_down" => Some(Self::Rx2BandDown),
            "radio1_band_up" => Some(Self::Radio1BandUp),
            "radio1_band_down" => Some(Self::Radio1BandDown),
            "radio2_band_up" => Some(Self::Radio2BandUp),
            "radio2_band_down" => Some(Self::Radio2BandDown),
            "nr_toggle" => Some(Self::NrToggle),
            "rx2_nr_toggle" => Some(Self::Rx2NrToggle),
            "anf_toggle" => Some(Self::AnfToggle),
            "rx2_anf_toggle" => Some(Self::Rx2AnfToggle),
            "rx2_toggle" => Some(Self::Rx2Toggle),
            "vfo_swap" => Some(Self::VfoSwap),
            "power_toggle" => Some(Self::PowerToggle),
            "mic_agc_toggle" => Some(Self::MicAgcToggle),
            "freq_step_up" => Some(Self::FreqStepUp),
            "freq_step_down" => Some(Self::FreqStepDown),
            "spectrum_zoom" => Some(Self::SpectrumZoom),
            "spectrum_pan" => Some(Self::SpectrumPan),
            "ref_level" => Some(Self::RefLevel),
            "waterfall_contrast" => Some(Self::WaterfallContrast),
            "rx2_spectrum_zoom" => Some(Self::Rx2SpectrumZoom),
            "rx2_spectrum_pan" => Some(Self::Rx2SpectrumPan),
            "rx2_ref_level" => Some(Self::Rx2RefLevel),
            "rx2_waterfall_contrast" => Some(Self::Rx2WaterfallContrast),
            "filter_widen" => Some(Self::FilterWiden),
            "rx2_filter_widen" => Some(Self::Rx2FilterWiden),
            "filter_narrow" => Some(Self::FilterNarrow),
            "rx2_filter_narrow" => Some(Self::Rx2FilterNarrow),
            "nr_level" => Some(Self::NrLevel),
            "agc_mode" => Some(Self::AgcMode),
            "rx2_agc_mode" => Some(Self::Rx2AgcMode),
            "agc_gain" => Some(Self::AgcGain),
            "rx2_agc_gain" => Some(Self::Rx2AgcGain),
            "nb_toggle" => Some(Self::NbToggle),
            "rx2_nb_toggle" => Some(Self::Rx2NbToggle),
            "apf_toggle" => Some(Self::ApfToggle),
            "rx2_apf_toggle" => Some(Self::Rx2ApfToggle),
            "vfo_lock" => Some(Self::VfoLock),
            "rx2_vfo_lock" => Some(Self::Rx2VfoLock),
            "rx2_show_frequency" => Some(Self::Rx2ShowFrequency),
            "vrx1_show_frequency" => Some(Self::Vrx1ShowFrequency),
            "vrx2_show_frequency" => Some(Self::Vrx2ShowFrequency),
            "rx2_mode_cycle" => Some(Self::Rx2ModeCycle),
            "rx2_nr_level" => Some(Self::Rx2NrLevel),
            "rx1_show_frequency" => Some(Self::Rx1ShowFrequency),
            "vrx1_mode_cycle" => Some(Self::Vrx1ModeCycle),
            "vrx2_mode_cycle" => Some(Self::Vrx2ModeCycle),
            "rit_toggle" => Some(Self::RitToggle),
            "rit_offset" => Some(Self::RitOffset),
            "xit_toggle" => Some(Self::XitToggle),
            "xit_offset" => Some(Self::XitOffset),
            "sql_toggle" => Some(Self::SqlToggle),
            "rx2_sql_toggle" => Some(Self::Rx2SqlToggle),
            "sql_level" => Some(Self::SqlLevel),
            "rx2_sql_level" => Some(Self::Rx2SqlLevel),
            "cw_speed" => Some(Self::CwSpeed),
            "tune_toggle" => Some(Self::TuneToggle),
            "tune_drive" => Some(Self::TuneDrive),
            "mute_all" => Some(Self::MuteAll),
            "rx1_mute" => Some(Self::Rx1Mute),
            "mon_volume" => Some(Self::MonVolume),
            "rx_balance" => Some(Self::RxBalance),
            "yaesu_volume" | "radio1_volume" => Some(Self::YaesuVolume),
            "radio2_volume" => Some(Self::Radio2Volume),
            "yaesu_rf_gain" => Some(Self::YaesuRfGain),
            "yaesu_mic_gain" => Some(Self::YaesuMicGain),
            "yaesu_ptt" | "radio1_ptt" => Some(Self::YaesuPtt),
            "radio2_ptt" => Some(Self::Radio2Ptt),
            "radio1_squelch" => Some(Self::YaesuSquelch),
            "radio1_rf_power" => Some(Self::YaesuRfPower),
            "radio2_rf_gain" => Some(Self::Radio2RfGain),
            "radio2_squelch" => Some(Self::Radio2Squelch),
            "radio2_rf_power" => Some(Self::Radio2RfPower),
            "tuner_tune" => Some(Self::TunerTune),
            "tuner_abort" => Some(Self::TunerAbort),
            "spe_tune" => Some(Self::SpeTune),
            "rf2k_tune" => Some(Self::Rf2kTune),
            "amplitec_a1" => Some(Self::AmplitecA1),
            "amplitec_a2" => Some(Self::AmplitecA2),
            "amplitec_a3" => Some(Self::AmplitecA3),
            "amplitec_a4" => Some(Self::AmplitecA4),
            "amplitec_a5" => Some(Self::AmplitecA5),
            "amplitec_a6" => Some(Self::AmplitecA6),
            "amplitec_a_step" => Some(Self::AmplitecAStep),
            "amplitec_b1" => Some(Self::AmplitecB1),
            "amplitec_b2" => Some(Self::AmplitecB2),
            "amplitec_b3" => Some(Self::AmplitecB3),
            "amplitec_b4" => Some(Self::AmplitecB4),
            "amplitec_b5" => Some(Self::AmplitecB5),
            "amplitec_b6" => Some(Self::AmplitecB6),
            "amplitec_b_step" => Some(Self::AmplitecBStep),
            "rotor_target" => Some(Self::RotorTarget),
            "rotor_go" => Some(Self::RotorGo),
            "rotor_stop" => Some(Self::RotorStop),
            "radio1_mode_cycle" => Some(Self::Radio1ModeCycle),
            "radio1_atu_tune" => Some(Self::Radio1AtuTune),
            "radio1_atu" => Some(Self::Radio1Atu),
            "radio1_a_equals_b" => Some(Self::Radio1AEqualsB),
            "radio1_split" => Some(Self::Radio1Split),
            "radio1_vfo_ab" => Some(Self::Radio1VfoAB),
            "radio2_mode_cycle" => Some(Self::Radio2ModeCycle),
            "radio2_atu_tune" => Some(Self::Radio2AtuTune),
            "radio2_atu" => Some(Self::Radio2Atu),
            "radio2_a_equals_b" => Some(Self::Radio2AEqualsB),
            "radio2_split" => Some(Self::Radio2Split),
            "radio2_vfo_ab" => Some(Self::Radio2VfoAB),
            "radio2_mic_gain" => Some(Self::Radio2MicGain),
            "mode_lsb" => Some(Self::ModeLsb),
            "rx2_mode_lsb" => Some(Self::Rx2ModeLsb),
            "mode_usb" => Some(Self::ModeUsb),
            "rx2_mode_usb" => Some(Self::Rx2ModeUsb),
            "mode_cw_l" => Some(Self::ModeCwL),
            "rx2_mode_cw_l" => Some(Self::Rx2ModeCwL),
            "mode_cw_u" => Some(Self::ModeCwU),
            "rx2_mode_cw_u" => Some(Self::Rx2ModeCwU),
            "mode_fm" => Some(Self::ModeFm),
            "rx2_mode_fm" => Some(Self::Rx2ModeFm),
            "mode_am" => Some(Self::ModeAm),
            "rx2_mode_am" => Some(Self::Rx2ModeAm),
            "mode_dig_u" => Some(Self::ModeDigU),
            "rx2_mode_dig_u" => Some(Self::Rx2ModeDigU),
            "mode_dig_l" => Some(Self::ModeDigL),
            "rx2_mode_dig_l" => Some(Self::Rx2ModeDigL),
            "radio1_mode_lsb" => Some(Self::Radio1ModeLsb),
            "radio1_mode_usb" => Some(Self::Radio1ModeUsb),
            "radio1_mode_cw_l" => Some(Self::Radio1ModeCwL),
            "radio1_mode_cw_u" => Some(Self::Radio1ModeCwU),
            "radio1_mode_fm" => Some(Self::Radio1ModeFm),
            "radio1_mode_am" => Some(Self::Radio1ModeAm),
            "radio1_mode_dig_u" => Some(Self::Radio1ModeDigU),
            "radio1_mode_dig_l" => Some(Self::Radio1ModeDigL),
            "radio2_mode_lsb" => Some(Self::Radio2ModeLsb),
            "radio2_mode_usb" => Some(Self::Radio2ModeUsb),
            "radio2_mode_cw_l" => Some(Self::Radio2ModeCwL),
            "radio2_mode_cw_u" => Some(Self::Radio2ModeCwU),
            "radio2_mode_fm" => Some(Self::Radio2ModeFm),
            "radio2_mode_am" => Some(Self::Radio2ModeAm),
            "radio2_mode_dig_u" => Some(Self::Radio2ModeDigU),
            "radio2_mode_dig_l" => Some(Self::Radio2ModeDigL),
            "rx1_audio" => Some(Self::Rx1Audio),
            "vrx1_audio" => Some(Self::Vrx1Audio),
            "vrx2_audio" => Some(Self::Vrx2Audio),
            "radio1_audio" => Some(Self::Radio1Audio),
            "radio2_audio" => Some(Self::Radio2Audio),
            "vfo_sync" => Some(Self::VfoSync),
            "radio1_att" => Some(Self::Radio1Att),
            "radio1_bk_in" => Some(Self::Radio1BkIn),
            "radio1_nar" => Some(Self::Radio1Nar),
            "radio1_dnf" => Some(Self::Radio1Dnf),
            "radio1_agc" => Some(Self::Radio1Agc),
            "radio1_ipo" => Some(Self::Radio1Ipo),
            "radio1_rit" => Some(Self::Radio1Rit),
            "radio1_xit" => Some(Self::Radio1Xit),
            "radio1_clar_clear" => Some(Self::Radio1ClarClear),
            "radio1_mem_up" => Some(Self::Radio1MemUp),
            "radio1_mem_down" => Some(Self::Radio1MemDown),
            "radio1_scan" => Some(Self::Radio1Scan),
            "radio1_vfo_mem" => Some(Self::Radio1VfoMem),
            "radio2_att" => Some(Self::Radio2Att),
            "radio2_bk_in" => Some(Self::Radio2BkIn),
            "radio2_nar" => Some(Self::Radio2Nar),
            "radio2_dnf" => Some(Self::Radio2Dnf),
            "radio2_agc" => Some(Self::Radio2Agc),
            "radio2_ipo" => Some(Self::Radio2Ipo),
            "radio2_rit" => Some(Self::Radio2Rit),
            "radio2_xit" => Some(Self::Radio2Xit),
            "radio2_clar_clear" => Some(Self::Radio2ClarClear),
            "radio2_mem_up" => Some(Self::Radio2MemUp),
            "radio2_mem_down" => Some(Self::Radio2MemDown),
            "radio2_scan" => Some(Self::Radio2Scan),
            "radio2_vfo_mem" => Some(Self::Radio2VfoMem),
            "spe_power_toggle" => Some(Self::SpePowerToggle),
            "spe_operate" => Some(Self::SpeOperate),
            "spe_drive_up" => Some(Self::SpeDriveUp),
            "spe_drive_down" => Some(Self::SpeDriveDown),
            "rf2k_operate" => Some(Self::Rf2kOperate),
            "rf2k_drive_up" => Some(Self::Rf2kDriveUp),
            "rf2k_drive_down" => Some(Self::Rf2kDriveDown),
            "ultrabeam_sync" => Some(Self::UltrabeamSync),
            "ultrabeam_180" => Some(Self::Ultrabeam180),
            "spectrum_range" => Some(Self::SpectrumRange),
            "rx2_spectrum_range" => Some(Self::Rx2SpectrumRange),
            "rf2k_show_frequency" => Some(Self::Rf2kShowFrequency),
            "rf2k_swr" => Some(Self::Rf2kSwr),
            "rf2k_temperature" => Some(Self::Rf2kTemperature),
            "rf2k_current" => Some(Self::Rf2kCurrent),
            "rf2k_power" => Some(Self::Rf2kPower),
            "rf2k_ant_1" => Some(Self::Rf2kAnt1),
            "rf2k_ant_2" => Some(Self::Rf2kAnt2),
            "rf2k_ant_3" => Some(Self::Rf2kAnt3),
            "rf2k_ant_4" => Some(Self::Rf2kAnt4),
            "rf2k_ant_ext" => Some(Self::Rf2kAntExt),
            "rf2k_ant_toggle" => Some(Self::Rf2kAntToggle),
            "rf2k_tuner_bypass" => Some(Self::Rf2kTunerBypass),
            "rf2k_tuner_reset" => Some(Self::Rf2kTunerReset),
            "rf2k_tuner_store" => Some(Self::Rf2kTunerStore),
            "rf2k_error_reset" => Some(Self::Rf2kErrorReset),
            "ultrabeam_step" => Some(Self::UltrabeamStep),
            "ultrabeam_band" => Some(Self::UltrabeamBand),
            "ultrabeam_go" => Some(Self::UltrabeamGo),
            "ultrabeam_40m" => Some(Self::UltrabeamBand40m),
            "ultrabeam_30m" => Some(Self::UltrabeamBand30m),
            "ultrabeam_20m" => Some(Self::UltrabeamBand20m),
            "ultrabeam_17m" => Some(Self::UltrabeamBand17m),
            "ultrabeam_15m" => Some(Self::UltrabeamBand15m),
            "ultrabeam_12m" => Some(Self::UltrabeamBand12m),
            "ultrabeam_10m" => Some(Self::UltrabeamBand10m),
            "ultrabeam_6m" => Some(Self::UltrabeamBand6m),
            "ultrabeam_elements" => Some(Self::UltrabeamElements),
            "tuner_yellow" => Some(Self::TunerYellow),
            "tuner_threshold" => Some(Self::TunerThreshold),
            "tuner_tuned_below" => Some(Self::TunerTunedBelow),
            "tuner_hysteresis" => Some(Self::TunerHysteresis),
            "tuner_min_press" => Some(Self::TunerMinPress),
            "tuner_min_tune" => Some(Self::TunerMinTune),
            "rx1_window" => Some(Self::Rx1Window),
            "rx2_window" => Some(Self::Rx2Window),
            "vrx1_window" => Some(Self::Vrx1Window),
            "vrx2_window" => Some(Self::Vrx2Window),
            "radio1_window" => Some(Self::Radio1Window),
            "radio2_window" => Some(Self::Radio2Window),
            "mic_level" => Some(Self::MicLevel),
            "rx1_level" => Some(Self::Rx1Level),
            "rx2_level" => Some(Self::Rx2Level),
            "vrx1_level" => Some(Self::Vrx1Level),
            "vrx2_level" => Some(Self::Vrx2Level),
            "radio1_level" => Some(Self::Radio1Level),
            "radio2_level" => Some(Self::Radio2Level),
            "record" => Some(Self::Record),
            "play_recording" => Some(Self::PlayRecording),
            "tuner_select" => Some(Self::TunerSelect),
            "vrx1_copy_vfo" => Some(Self::Vrx1CopyVfo),
            "vrx1_spectrum_zoom" => Some(Self::Vrx1SpectrumZoom),
            "vrx1_spectrum_range" => Some(Self::Vrx1SpectrumRange),
            "vrx1_ref_level" => Some(Self::Vrx1RefLevel),
            "vrx1_filter_widen" => Some(Self::Vrx1FilterWiden),
            "vrx1_filter_narrow" => Some(Self::Vrx1FilterNarrow),
            "vrx2_copy_vfo" => Some(Self::Vrx2CopyVfo),
            "vrx2_spectrum_zoom" => Some(Self::Vrx2SpectrumZoom),
            "vrx2_spectrum_range" => Some(Self::Vrx2SpectrumRange),
            "vrx2_ref_level" => Some(Self::Vrx2RefLevel),
            "vrx2_filter_widen" => Some(Self::Vrx2FilterWiden),
            "vrx2_filter_narrow" => Some(Self::Vrx2FilterNarrow),
            "vrx1_mode_lsb" => Some(Self::Vrx1ModeLsb),
            "vrx1_mode_usb" => Some(Self::Vrx1ModeUsb),
            "vrx1_mode_am" => Some(Self::Vrx1ModeAm),
            "vrx1_mode_fm" => Some(Self::Vrx1ModeFm),
            "vrx2_mode_lsb" => Some(Self::Vrx2ModeLsb),
            "vrx2_mode_usb" => Some(Self::Vrx2ModeUsb),
            "vrx2_mode_am" => Some(Self::Vrx2ModeAm),
            "vrx2_mode_fm" => Some(Self::Vrx2ModeFm),
            "rx1_meter" => Some(Self::Rx1Meter),
            "rx2_meter" => Some(Self::Rx2Meter),
            "vrx1_meter" => Some(Self::Vrx1Meter),
            "vrx2_meter" => Some(Self::Vrx2Meter),
            "radio1_meter" => Some(Self::Radio1Meter),
            "radio2_meter" => Some(Self::Radio2Meter),
            _ => None,
        }
    }
}

/// What a function on a control keys until it is let go or pressed again
/// (`RadioFunction::transmits`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transmits {
    /// A PTT, of any transmitter.
    Ptt,
    /// The TUNE of Thetis.
    Tune,
}

/// What kind of control a function expects: a button, a position, or steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ControlKind {
    /// Pressed and released.
    Button,
    /// A position from bottom to top (a slider, a fader, an absolute knob).
    Absolute,
    /// Steps either way (an encoder, a roller).
    Relative,
}

impl RadioFunction {
    /// The kind of control this function is learned on by default. No catch-all arm: a new
    /// function has to say what it is.
    pub fn default_control(&self) -> ControlKind {
        match self {
            Self::Ptt => ControlKind::Button,
            Self::VfoATune => ControlKind::Relative,
            Self::VfoBTune => ControlKind::Relative,
            Self::Vrx1Tune => ControlKind::Relative,
            Self::Vrx2Tune => ControlKind::Relative,
            Self::Radio1Tune => ControlKind::Relative,
            Self::Radio2Tune => ControlKind::Relative,
            Self::MasterVolume => ControlKind::Absolute,
            Self::VfoAVolume => ControlKind::Absolute,
            Self::VfoBVolume => ControlKind::Absolute,
            Self::Vrx1Volume => ControlKind::Absolute,
            Self::Vrx2Volume => ControlKind::Absolute,
            Self::YaesuVolume => ControlKind::Absolute,
            Self::Radio2Volume => ControlKind::Absolute,
            Self::TxGain => ControlKind::Absolute,
            Self::Drive => ControlKind::Absolute,
            Self::ModeCycle => ControlKind::Button,
            Self::BandUp => ControlKind::Button,
            Self::BandDown => ControlKind::Button,
            Self::Rx2BandUp => ControlKind::Button,
            Self::Rx2BandDown => ControlKind::Button,
            Self::Radio1BandUp => ControlKind::Button,
            Self::Radio1BandDown => ControlKind::Button,
            Self::Radio2BandUp => ControlKind::Button,
            Self::Radio2BandDown => ControlKind::Button,
            Self::NrToggle => ControlKind::Button,
            Self::Rx2NrToggle => ControlKind::Button,
            Self::AnfToggle => ControlKind::Button,
            Self::Rx2AnfToggle => ControlKind::Button,
            Self::Rx2Toggle => ControlKind::Button,
            Self::VfoSwap => ControlKind::Button,
            Self::PowerToggle => ControlKind::Button,
            Self::MicAgcToggle => ControlKind::Button,
            Self::FreqStepUp => ControlKind::Button,
            Self::FreqStepDown => ControlKind::Button,
            Self::SpectrumZoom => ControlKind::Absolute,
            Self::SpectrumPan => ControlKind::Absolute,
            Self::RefLevel => ControlKind::Absolute,
            Self::WaterfallContrast => ControlKind::Absolute,
            Self::Rx2SpectrumZoom => ControlKind::Absolute,
            Self::Rx2SpectrumPan => ControlKind::Absolute,
            Self::Rx2RefLevel => ControlKind::Absolute,
            Self::Rx2WaterfallContrast => ControlKind::Absolute,
            Self::FilterWiden => ControlKind::Button,
            Self::Rx2FilterWiden => ControlKind::Button,
            Self::FilterNarrow => ControlKind::Button,
            Self::Rx2FilterNarrow => ControlKind::Button,
            Self::NrLevel => ControlKind::Relative,
            Self::AgcMode => ControlKind::Button,
            Self::Rx2AgcMode => ControlKind::Button,
            Self::AgcGain => ControlKind::Absolute,
            Self::Rx2AgcGain => ControlKind::Absolute,
            Self::NbToggle => ControlKind::Button,
            Self::Rx2NbToggle => ControlKind::Button,
            Self::ApfToggle => ControlKind::Button,
            Self::Rx2ApfToggle => ControlKind::Button,
            Self::VfoLock => ControlKind::Button,
            Self::Rx2VfoLock => ControlKind::Button,
            // A key that shows a frequency and does nothing on a press.
            Self::Rx2ShowFrequency => ControlKind::Button,
            Self::Vrx1ShowFrequency => ControlKind::Button,
            Self::Vrx2ShowFrequency => ControlKind::Button,
            Self::Rx2ModeCycle => ControlKind::Button,
            Self::Rx2NrLevel => ControlKind::Relative,
            Self::Rx1ShowFrequency => ControlKind::Button,
            Self::Vrx1ModeCycle => ControlKind::Button,
            Self::Vrx2ModeCycle => ControlKind::Button,
            Self::RitToggle => ControlKind::Button,
            Self::RitOffset => ControlKind::Absolute,
            Self::XitToggle => ControlKind::Button,
            Self::XitOffset => ControlKind::Absolute,
            Self::SqlToggle => ControlKind::Button,
            Self::Rx2SqlToggle => ControlKind::Button,
            Self::SqlLevel => ControlKind::Absolute,
            Self::Rx2SqlLevel => ControlKind::Absolute,
            Self::CwSpeed => ControlKind::Absolute,
            Self::TuneToggle => ControlKind::Button,
            Self::TuneDrive => ControlKind::Absolute,
            Self::MuteAll => ControlKind::Button,
            Self::Rx1Mute => ControlKind::Button,
            Self::MonVolume => ControlKind::Absolute,
            Self::RxBalance => ControlKind::Absolute,
            Self::YaesuRfGain => ControlKind::Absolute,
            Self::YaesuMicGain => ControlKind::Absolute,
            Self::YaesuPtt => ControlKind::Button,
            Self::Radio2Ptt => ControlKind::Button,
            Self::YaesuSquelch => ControlKind::Absolute,
            Self::YaesuRfPower => ControlKind::Absolute,
            Self::Radio2RfGain => ControlKind::Absolute,
            Self::Radio2Squelch => ControlKind::Absolute,
            Self::Radio2RfPower => ControlKind::Absolute,
            Self::TunerTune => ControlKind::Button,
            Self::TunerAbort => ControlKind::Button,
            Self::SpeTune => ControlKind::Button,
            Self::Rf2kTune => ControlKind::Button,
            Self::AmplitecA1 => ControlKind::Button,
            Self::AmplitecA2 => ControlKind::Button,
            Self::AmplitecA3 => ControlKind::Button,
            Self::AmplitecA4 => ControlKind::Button,
            Self::AmplitecA5 => ControlKind::Button,
            Self::AmplitecA6 => ControlKind::Button,
            Self::AmplitecAStep => ControlKind::Relative,
            Self::AmplitecB1 => ControlKind::Button,
            Self::AmplitecB2 => ControlKind::Button,
            Self::AmplitecB3 => ControlKind::Button,
            Self::AmplitecB4 => ControlKind::Button,
            Self::AmplitecB5 => ControlKind::Button,
            Self::AmplitecB6 => ControlKind::Button,
            Self::AmplitecBStep => ControlKind::Relative,
            Self::RotorTarget => ControlKind::Relative,
            Self::RotorGo => ControlKind::Button,
            Self::RotorStop => ControlKind::Button,
            Self::Radio1ModeCycle => ControlKind::Button,
            Self::Radio1AtuTune => ControlKind::Button,
            Self::Radio1Atu => ControlKind::Button,
            Self::Radio1AEqualsB => ControlKind::Button,
            Self::Radio1Split => ControlKind::Button,
            Self::Radio1VfoAB => ControlKind::Button,
            Self::Radio2ModeCycle => ControlKind::Button,
            Self::Radio2AtuTune => ControlKind::Button,
            Self::Radio2Atu => ControlKind::Button,
            Self::Radio2AEqualsB => ControlKind::Button,
            Self::Radio2Split => ControlKind::Button,
            Self::Radio2VfoAB => ControlKind::Button,
            Self::Radio2MicGain => ControlKind::Absolute,
            Self::ModeLsb => ControlKind::Button,
            Self::Rx2ModeLsb => ControlKind::Button,
            Self::ModeUsb => ControlKind::Button,
            Self::Rx2ModeUsb => ControlKind::Button,
            Self::ModeCwL => ControlKind::Button,
            Self::Rx2ModeCwL => ControlKind::Button,
            Self::ModeCwU => ControlKind::Button,
            Self::Rx2ModeCwU => ControlKind::Button,
            Self::ModeFm => ControlKind::Button,
            Self::Rx2ModeFm => ControlKind::Button,
            Self::ModeAm => ControlKind::Button,
            Self::Rx2ModeAm => ControlKind::Button,
            Self::ModeDigU => ControlKind::Button,
            Self::Rx2ModeDigU => ControlKind::Button,
            Self::ModeDigL => ControlKind::Button,
            Self::Rx2ModeDigL => ControlKind::Button,
            Self::Radio1ModeLsb => ControlKind::Button,
            Self::Radio1ModeUsb => ControlKind::Button,
            Self::Radio1ModeCwL => ControlKind::Button,
            Self::Radio1ModeCwU => ControlKind::Button,
            Self::Radio1ModeFm => ControlKind::Button,
            Self::Radio1ModeAm => ControlKind::Button,
            Self::Radio1ModeDigU => ControlKind::Button,
            Self::Radio1ModeDigL => ControlKind::Button,
            Self::Radio2ModeLsb => ControlKind::Button,
            Self::Radio2ModeUsb => ControlKind::Button,
            Self::Radio2ModeCwL => ControlKind::Button,
            Self::Radio2ModeCwU => ControlKind::Button,
            Self::Radio2ModeFm => ControlKind::Button,
            Self::Radio2ModeAm => ControlKind::Button,
            Self::Radio2ModeDigU => ControlKind::Button,
            Self::Radio2ModeDigL => ControlKind::Button,
            Self::Rx1Audio => ControlKind::Button,
            Self::Vrx1Audio => ControlKind::Button,
            Self::Vrx2Audio => ControlKind::Button,
            Self::Radio1Audio => ControlKind::Button,
            Self::Radio2Audio => ControlKind::Button,
            Self::VfoSync => ControlKind::Button,
            Self::Radio1Att => ControlKind::Button,
            Self::Radio1BkIn => ControlKind::Button,
            Self::Radio1Nar => ControlKind::Button,
            Self::Radio1Dnf => ControlKind::Button,
            Self::Radio1Agc => ControlKind::Button,
            Self::Radio1Ipo => ControlKind::Button,
            Self::Radio1Rit => ControlKind::Button,
            Self::Radio1Xit => ControlKind::Button,
            Self::Radio1ClarClear => ControlKind::Button,
            Self::Radio1MemUp => ControlKind::Button,
            Self::Radio1MemDown => ControlKind::Button,
            Self::Radio1Scan => ControlKind::Button,
            Self::Radio1VfoMem => ControlKind::Button,
            Self::Radio2Att => ControlKind::Button,
            Self::Radio2BkIn => ControlKind::Button,
            Self::Radio2Nar => ControlKind::Button,
            Self::Radio2Dnf => ControlKind::Button,
            Self::Radio2Agc => ControlKind::Button,
            Self::Radio2Ipo => ControlKind::Button,
            Self::Radio2Rit => ControlKind::Button,
            Self::Radio2Xit => ControlKind::Button,
            Self::Radio2ClarClear => ControlKind::Button,
            Self::Radio2MemUp => ControlKind::Button,
            Self::Radio2MemDown => ControlKind::Button,
            Self::Radio2Scan => ControlKind::Button,
            Self::Radio2VfoMem => ControlKind::Button,
            Self::SpePowerToggle => ControlKind::Button,
            Self::SpeOperate => ControlKind::Button,
            Self::SpeDriveUp => ControlKind::Button,
            Self::SpeDriveDown => ControlKind::Button,
            Self::Rf2kOperate => ControlKind::Button,
            Self::Rf2kDriveUp => ControlKind::Button,
            Self::Rf2kDriveDown => ControlKind::Button,
            Self::UltrabeamSync => ControlKind::Button,
            Self::Ultrabeam180 => ControlKind::Button,
            Self::SpectrumRange => ControlKind::Absolute,
            Self::Rx2SpectrumRange => ControlKind::Absolute,
            Self::Rf2kShowFrequency => ControlKind::Button,
            Self::Rf2kSwr => ControlKind::Button,
            Self::Rf2kTemperature => ControlKind::Button,
            Self::Rf2kCurrent => ControlKind::Button,
            Self::Rf2kPower => ControlKind::Button,
            Self::Rf2kAnt1 => ControlKind::Button,
            Self::Rf2kAnt2 => ControlKind::Button,
            Self::Rf2kAnt3 => ControlKind::Button,
            Self::Rf2kAnt4 => ControlKind::Button,
            Self::Rf2kAntExt => ControlKind::Button,
            Self::Rf2kAntToggle => ControlKind::Button,
            Self::Rf2kTunerBypass => ControlKind::Button,
            Self::Rf2kTunerReset => ControlKind::Button,
            Self::Rf2kTunerStore => ControlKind::Button,
            Self::Rf2kErrorReset => ControlKind::Button,
            Self::UltrabeamStep => ControlKind::Relative,
            Self::UltrabeamBand => ControlKind::Relative,
            Self::UltrabeamGo => ControlKind::Button,
            Self::UltrabeamBand40m => ControlKind::Button,
            Self::UltrabeamBand30m => ControlKind::Button,
            Self::UltrabeamBand20m => ControlKind::Button,
            Self::UltrabeamBand17m => ControlKind::Button,
            Self::UltrabeamBand15m => ControlKind::Button,
            Self::UltrabeamBand12m => ControlKind::Button,
            Self::UltrabeamBand10m => ControlKind::Button,
            Self::UltrabeamBand6m => ControlKind::Button,
            Self::UltrabeamElements => ControlKind::Button,
            Self::TunerYellow => ControlKind::Button,
            Self::TunerThreshold => ControlKind::Relative,
            Self::TunerTunedBelow => ControlKind::Relative,
            Self::TunerHysteresis => ControlKind::Relative,
            Self::TunerMinPress => ControlKind::Relative,
            Self::TunerMinTune => ControlKind::Relative,
            Self::Rx1Window => ControlKind::Button,
            Self::Rx2Window => ControlKind::Button,
            Self::Vrx1Window => ControlKind::Button,
            Self::Vrx2Window => ControlKind::Button,
            Self::Radio1Window => ControlKind::Button,
            Self::Radio2Window => ControlKind::Button,
            Self::MicLevel => ControlKind::Button,
            Self::Rx1Level => ControlKind::Button,
            Self::Rx2Level => ControlKind::Button,
            Self::Vrx1Level => ControlKind::Button,
            Self::Vrx2Level => ControlKind::Button,
            Self::Radio1Level => ControlKind::Button,
            Self::Radio2Level => ControlKind::Button,
            Self::Record => ControlKind::Button,
            Self::PlayRecording => ControlKind::Button,
            Self::TunerSelect => ControlKind::Button,
            Self::Vrx1CopyVfo => ControlKind::Button,
            Self::Vrx1SpectrumZoom => ControlKind::Absolute,
            Self::Vrx1SpectrumRange => ControlKind::Absolute,
            Self::Vrx1RefLevel => ControlKind::Absolute,
            Self::Vrx1FilterWiden => ControlKind::Button,
            Self::Vrx1FilterNarrow => ControlKind::Button,
            Self::Vrx2CopyVfo => ControlKind::Button,
            Self::Vrx2SpectrumZoom => ControlKind::Absolute,
            Self::Vrx2SpectrumRange => ControlKind::Absolute,
            Self::Vrx2RefLevel => ControlKind::Absolute,
            Self::Vrx2FilterWiden => ControlKind::Button,
            Self::Vrx2FilterNarrow => ControlKind::Button,
            Self::Vrx1ModeLsb => ControlKind::Button,
            Self::Vrx1ModeUsb => ControlKind::Button,
            Self::Vrx1ModeAm => ControlKind::Button,
            Self::Vrx1ModeFm => ControlKind::Button,
            Self::Vrx2ModeLsb => ControlKind::Button,
            Self::Vrx2ModeUsb => ControlKind::Button,
            Self::Vrx2ModeAm => ControlKind::Button,
            Self::Vrx2ModeFm => ControlKind::Button,
            Self::Rx1Meter | Self::Rx2Meter | Self::Vrx1Meter | Self::Vrx2Meter | Self::Radio1Meter | Self::Radio2Meter => ControlKind::Button,
        }
    }
}

/// What a control sends: a press or a release, a position 0..1, or steps (+ = clockwise,
/// away, up).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum InputValue {
    Press(bool),
    Absolute(f32),
    Relative(i8),
}

impl InputValue {
    /// The kind of control this came from, to match against
    /// [`RadioFunction::default_control`] when learning.
    pub fn kind(&self) -> ControlKind {
        match self {
            InputValue::Press(_) => ControlKind::Button,
            InputValue::Absolute(_) => ControlKind::Absolute,
            InputValue::Relative(_) => ControlKind::Relative,
        }
    }
}

/// Can a control of one kind carry a function of another? Each kind its own, and one
/// crossing: a turning control (steps) on a position function, where each step moves the
/// position by a fixed share. A fader on a stepping function, or a key on either, has no
/// meaning.
pub fn fits(control: ControlKind, function: ControlKind) -> bool {
    control == function || (control == ControlKind::Relative && function == ControlKind::Absolute)
}

impl RadioFunction {
    /// Whether a control of this kind can carry this function: `fits` on its own kind, a press
    /// on `NrLevel` (steps through its levels) and on an Amplitec step (one position further,
    /// round), each with an arm in the client's `run_press`.
    pub fn accepts(&self, control: ControlKind) -> bool {
        fits(control, self.default_control())
            || (control == ControlKind::Button && matches!(self, RadioFunction::NrLevel | RadioFunction::Rx2NrLevel | RadioFunction::AmplitecAStep | RadioFunction::AmplitecBStep))
            || (control == ControlKind::Relative && (self.step_pair().is_some() || self.cycles()))
    }

    /// For a button function that steps something up or down: the pair (up, down). A turning
    /// control on either presses the up one a click clockwise, the down one a click back.
    pub fn step_pair(&self) -> Option<(RadioFunction, RadioFunction)> {
        use RadioFunction::*;
        let pair = |up, down| Some((up, down));
        match self {
            BandUp | BandDown => pair(BandUp, BandDown),
            Rx2BandUp | Rx2BandDown => pair(Rx2BandUp, Rx2BandDown),
            Radio1BandUp | Radio1BandDown => pair(Radio1BandUp, Radio1BandDown),
            Radio2BandUp | Radio2BandDown => pair(Radio2BandUp, Radio2BandDown),
            FreqStepUp | FreqStepDown => pair(FreqStepUp, FreqStepDown),
            FilterWiden | FilterNarrow => pair(FilterWiden, FilterNarrow),
            Rx2FilterWiden | Rx2FilterNarrow => pair(Rx2FilterWiden, Rx2FilterNarrow),
            Vrx1FilterWiden | Vrx1FilterNarrow => pair(Vrx1FilterWiden, Vrx1FilterNarrow),
            Vrx2FilterWiden | Vrx2FilterNarrow => pair(Vrx2FilterWiden, Vrx2FilterNarrow),
            Radio1MemUp | Radio1MemDown => pair(Radio1MemUp, Radio1MemDown),
            Radio2MemUp | Radio2MemDown => pair(Radio2MemUp, Radio2MemDown),
            SpeDriveUp | SpeDriveDown => pair(SpeDriveUp, SpeDriveDown),
            Rf2kDriveUp | Rf2kDriveDown => pair(Rf2kDriveUp, Rf2kDriveDown),
            _ => None,
        }
    }

    /// A button function that goes round a list (a mode): a key one on, a turning control as
    /// many as its clicks, either way (`step_cycle` in the logic).
    pub fn cycles(&self) -> bool {
        use RadioFunction::*;
        matches!(self, ModeCycle | Rx2ModeCycle | Vrx1ModeCycle | Vrx2ModeCycle | AgcMode | Rx2AgcMode | Radio1ModeCycle | Radio2ModeCycle | Radio1Agc | Radio1Ipo | Radio2Agc | Radio2Ipo | TunerSelect)
    }

    /// For a key of one Ultrabeam band: that band's name, as in the list of the band buttons.
    pub fn ultrabeam_band(&self) -> Option<&'static str> {
        use RadioFunction::*;
        match self {
            UltrabeamBand40m => Some("40m"),
            UltrabeamBand30m => Some("30m"),
            UltrabeamBand20m => Some("20m"),
            UltrabeamBand17m => Some("17m"),
            UltrabeamBand15m => Some("15m"),
            UltrabeamBand12m => Some("12m"),
            UltrabeamBand10m => Some("10m"),
            UltrabeamBand6m => Some("6m"),
            _ => None,
        }
    }

    /// For a key of one RF2K-S antenna: its number, 1 to 4 and 5 for the external one.
    pub fn rf2k_antenna(&self) -> Option<u8> {
        use RadioFunction::*;
        match self {
            Rf2kAnt1 => Some(1),
            Rf2kAnt2 => Some(2),
            Rf2kAnt3 => Some(3),
            Rf2kAnt4 => Some(4),
            Rf2kAntExt => Some(5),
            _ => None,
        }
    }

    /// Whether turning this chooses an Ultrabeam frequency, which runs no motor until it is
    /// confirmed.
    pub fn chooses_ultrabeam(&self) -> bool {
        matches!(self, RadioFunction::UltrabeamStep | RadioFunction::UltrabeamBand)
    }

    /// The equipment a function works on, so whether it can be used now (with no catch-all arm,
    /// so a new function has to be placed).
    pub fn equipment(&self) -> Equipment {
        use RadioFunction::*;
        match self {
            MasterVolume | FreqStepUp | FreqStepDown => Equipment::Local,
            Ptt | VfoATune | VfoAVolume | TxGain | Drive | ModeCycle | BandUp | BandDown | NrToggle | AnfToggle | VfoSwap | PowerToggle
            | MicAgcToggle | SpectrumZoom | SpectrumPan | RefLevel | WaterfallContrast | SpectrumRange | FilterWiden | FilterNarrow
            | NrLevel | Rx1ShowFrequency | AgcMode | AgcGain | NbToggle | ApfToggle | VfoLock | RitToggle | RitOffset | XitToggle | XitOffset | SqlToggle
            | SqlLevel | CwSpeed | TuneToggle | TuneDrive | MuteAll | Rx1Mute | MonVolume | RxBalance | Rx1Audio | VfoSync | ModeLsb | ModeUsb | ModeCwL | ModeCwU | ModeFm | ModeAm | ModeDigU | ModeDigL => Equipment::Sdr,
            VfoBTune | VfoBVolume | Rx2BandUp | Rx2BandDown | Rx2Toggle | Rx2SpectrumZoom | Rx2SpectrumPan | Rx2RefLevel
            | Rx2WaterfallContrast | Rx2SpectrumRange | Rx2ModeLsb | Rx2ModeUsb | Rx2ModeCwL | Rx2ModeCwU | Rx2ModeFm | Rx2ModeAm
            | Rx2ModeDigU | Rx2ModeDigL | Rx2NrToggle | Rx2NbToggle | Rx2AnfToggle | Rx2ApfToggle | Rx2AgcMode | Rx2AgcGain | Rx2FilterWiden
            | Rx2FilterNarrow | Rx2SqlToggle | Rx2SqlLevel | Rx2VfoLock | Rx2ShowFrequency | Rx2ModeCycle | Rx2NrLevel => Equipment::Rx2,
            Vrx1Tune | Vrx1Volume | Vrx1Audio | Vrx1ShowFrequency | Vrx1ModeCycle | Vrx1ModeLsb | Vrx1ModeUsb | Vrx1ModeAm | Vrx1ModeFm => Equipment::Vrx1,
            Vrx2Tune | Vrx2Volume | Vrx2Audio | Vrx2ShowFrequency | Vrx2ModeCycle | Vrx2ModeLsb | Vrx2ModeUsb | Vrx2ModeAm | Vrx2ModeFm => Equipment::Vrx2,
            Radio1Tune | YaesuVolume | Radio1BandUp | Radio1BandDown | YaesuRfGain | YaesuMicGain | YaesuPtt | YaesuSquelch | YaesuRfPower
            | Radio1ModeCycle | Radio1AtuTune | Radio1Atu | Radio1AEqualsB | Radio1Split | Radio1VfoAB | Radio1Audio | Radio1ModeLsb | Radio1ModeUsb | Radio1ModeCwL | Radio1ModeCwU | Radio1ModeFm | Radio1ModeAm | Radio1ModeDigU | Radio1ModeDigL
            | Radio1Att | Radio1BkIn | Radio1Nar | Radio1Dnf | Radio1Agc | Radio1Ipo | Radio1Rit | Radio1Xit | Radio1ClarClear | Radio1MemUp | Radio1MemDown | Radio1Scan | Radio1VfoMem => Equipment::Radio1,
            Radio2Tune | Radio2Volume | Radio2BandUp | Radio2BandDown | Radio2RfGain | Radio2MicGain | Radio2Ptt | Radio2Squelch
            | Radio2RfPower | Radio2ModeCycle | Radio2AtuTune | Radio2Atu | Radio2AEqualsB | Radio2Split | Radio2VfoAB | Radio2Audio
            | Radio2ModeLsb | Radio2ModeUsb | Radio2ModeCwL | Radio2ModeCwU | Radio2ModeFm | Radio2ModeAm | Radio2ModeDigU | Radio2ModeDigL | Radio2Att | Radio2BkIn | Radio2Nar | Radio2Dnf | Radio2Agc | Radio2Ipo | Radio2Rit | Radio2Xit | Radio2ClarClear | Radio2MemUp | Radio2MemDown | Radio2Scan | Radio2VfoMem => Equipment::Radio2,
            AmplitecA1 | AmplitecA2 | AmplitecA3 | AmplitecA4 | AmplitecA5 | AmplitecA6 | AmplitecAStep | AmplitecB1 | AmplitecB2
            | AmplitecB3 | AmplitecB4 | AmplitecB5 | AmplitecB6 | AmplitecBStep => Equipment::Amplitec,
            TunerTune | TunerAbort | TunerYellow | TunerThreshold | TunerTunedBelow | TunerHysteresis | TunerMinPress | TunerMinTune
            | TunerSelect => Equipment::Tuner,
            Rx1Window | Rx1Level | Rx1Meter => Equipment::Sdr,
            Rx2Window | Rx2Level | Rx2Meter => Equipment::Rx2,
            Vrx1Window | Vrx1Level | Vrx1Meter | Vrx1CopyVfo | Vrx1SpectrumZoom | Vrx1SpectrumRange | Vrx1RefLevel | Vrx1FilterWiden | Vrx1FilterNarrow => Equipment::Vrx1,
            Vrx2Window | Vrx2Level | Vrx2Meter | Vrx2CopyVfo | Vrx2SpectrumZoom | Vrx2SpectrumRange | Vrx2RefLevel | Vrx2FilterWiden | Vrx2FilterNarrow => Equipment::Vrx2,
            Radio1Window | Radio1Level | Radio1Meter => Equipment::Radio1,
            Radio2Window | Radio2Level | Radio2Meter => Equipment::Radio2,
            MicLevel | Record | PlayRecording => Equipment::Local,
            SpeTune | SpePowerToggle | SpeOperate | SpeDriveUp | SpeDriveDown => Equipment::Spe,
            Rf2kTune | Rf2kOperate | Rf2kDriveUp | Rf2kDriveDown | Rf2kShowFrequency | Rf2kSwr | Rf2kTemperature | Rf2kCurrent | Rf2kPower
            | Rf2kAnt1 | Rf2kAnt2 | Rf2kAnt3 | Rf2kAnt4 | Rf2kAntExt | Rf2kAntToggle | Rf2kTunerBypass | Rf2kTunerReset | Rf2kTunerStore | Rf2kErrorReset => Equipment::Rf2k,
            UltrabeamSync | Ultrabeam180 | UltrabeamStep | UltrabeamBand | UltrabeamGo | UltrabeamBand40m | UltrabeamBand30m | UltrabeamBand20m
            | UltrabeamBand17m | UltrabeamBand15m | UltrabeamBand12m | UltrabeamBand10m | UltrabeamBand6m | UltrabeamElements => Equipment::Ultrabeam,
            RotorTarget | RotorGo | RotorStop => Equipment::Rotor,
        }
    }

    /// Of which receiver or radio this function shows, or goes on from, a state the server sends
    /// only to a client that asks for it. `None` for what every client gets, and for what is the
    /// client's own of such a receiver or radio: its window, sound, level, volume and view.
    pub fn state_of(&self) -> Option<StateOf> {
        use RadioFunction::*;
        match self {
            Rx2Window | Rx2Toggle | Rx2Level | VfoBVolume | Rx2SpectrumZoom | Rx2SpectrumPan | Rx2RefLevel | Rx2WaterfallContrast
            | Rx2SpectrumRange | Radio1Window | Radio1Audio | Radio1Level | YaesuVolume | Radio2Window | Radio2Audio | Radio2Level
            | Radio2Volume => None,
            // What the client shows of a receiver: nothing to wait for.
            Rx2Meter => None,
            // To the frequency of its receiver.
            Vrx2CopyVfo => Some(StateOf::Rx2),
            f => match f.equipment() {
                Equipment::Rx2 => Some(StateOf::Rx2),
                Equipment::Radio1 => Some(StateOf::Radio1),
                Equipment::Radio2 => Some(StateOf::Radio2),
                _ => None,
            },
        }
    }

    /// Whether a press or a click of this does the same whatever the state of its receiver or radio
    /// (`state_of`): a PTT, a key that sets one mode from any (`mode_set_from`: not the AM key of RX2),
    /// and what a Yaesu does itself. Anything else of them starts from that state.
    pub fn acts_without_state(&self) -> bool {
        use RadioFunction::*;
        self.state_of().is_none()
            || self.ptt_target().is_some()
            || self.mode().is_some_and(|(_, own)| MODES.iter().all(|&(now, _)| self.mode_set_from(now) == Some(own)))
            || matches!(
                self,
                Radio1BandUp | Radio1BandDown | Radio1MemUp | Radio1MemDown | Radio1AEqualsB | Radio1VfoAB | Radio1VfoMem | Radio1ClarClear
                    | Radio2BandUp | Radio2BandDown | Radio2MemUp | Radio2MemDown | Radio2AEqualsB | Radio2VfoAB | Radio2VfoMem | Radio2ClarClear
            )
    }

    /// What a function keys until it is let go or pressed again (`Transmits`): a PTT, or the
    /// TUNE of Thetis, a latch that stays on until its next press. The other functions that
    /// transmit end by themselves (an antenna tuner's or a PA's tune, a radio's ATU) or do not
    /// transmit.
    pub fn transmits(&self) -> Option<Transmits> {
        if self.ptt_target().is_some() {
            Some(Transmits::Ptt)
        } else if *self == Self::TuneToggle {
            Some(Transmits::Tune)
        } else {
            None
        }
    }

    /// The transmitter a PTT function keys (0 Thetis, 1 and 2 the Yaesu slots, as
    /// `PttTarget`), or `None`. A PTT is a latch of its own control and not a plain press:
    /// letting go of the control, or the control going away, has to release it.
    pub fn ptt_target(&self) -> Option<u8> {
        match self {
            Self::Ptt => Some(0),
            Self::VfoATune => None,
            Self::VfoBTune => None,
            Self::Vrx1Tune => None,
            Self::Vrx2Tune => None,
            Self::Radio1Tune => None,
            Self::Radio2Tune => None,
            Self::MasterVolume => None,
            Self::VfoAVolume => None,
            Self::VfoBVolume => None,
            Self::Vrx1Volume => None,
            Self::Vrx2Volume => None,
            Self::YaesuVolume => None,
            Self::Radio2Volume => None,
            Self::TxGain => None,
            Self::Drive => None,
            Self::ModeCycle => None,
            Self::BandUp => None,
            Self::BandDown => None,
            Self::Rx2BandUp => None,
            Self::Rx2BandDown => None,
            Self::Radio1BandUp => None,
            Self::Radio1BandDown => None,
            Self::Radio2BandUp => None,
            Self::Radio2BandDown => None,
            Self::NrToggle => None,
            Self::Rx2NrToggle => None,
            Self::AnfToggle => None,
            Self::Rx2AnfToggle => None,
            Self::Rx2Toggle => None,
            Self::VfoSwap => None,
            Self::PowerToggle => None,
            Self::MicAgcToggle => None,
            Self::FreqStepUp => None,
            Self::FreqStepDown => None,
            Self::SpectrumZoom => None,
            Self::SpectrumPan => None,
            Self::RefLevel => None,
            Self::WaterfallContrast => None,
            Self::Rx2SpectrumZoom => None,
            Self::Rx2SpectrumPan => None,
            Self::Rx2RefLevel => None,
            Self::Rx2WaterfallContrast => None,
            Self::FilterWiden => None,
            Self::Rx2FilterWiden => None,
            Self::FilterNarrow => None,
            Self::Rx2FilterNarrow => None,
            Self::NrLevel => None,
            Self::AgcMode => None,
            Self::Rx2AgcMode => None,
            Self::AgcGain => None,
            Self::Rx2AgcGain => None,
            Self::NbToggle => None,
            Self::Rx2NbToggle => None,
            Self::ApfToggle => None,
            Self::Rx2ApfToggle => None,
            Self::VfoLock => None,
            Self::Rx2VfoLock => None,
            Self::Rx2ShowFrequency => None,
            Self::Vrx1ShowFrequency => None,
            Self::Vrx2ShowFrequency => None,
            Self::Rx2ModeCycle => None,
            Self::Rx2NrLevel => None,
            Self::Rx1ShowFrequency => None,
            Self::Vrx1ModeCycle => None,
            Self::Vrx2ModeCycle => None,
            Self::RitToggle => None,
            Self::RitOffset => None,
            Self::XitToggle => None,
            Self::XitOffset => None,
            Self::SqlToggle => None,
            Self::Rx2SqlToggle => None,
            Self::SqlLevel => None,
            Self::Rx2SqlLevel => None,
            Self::CwSpeed => None,
            Self::TuneToggle => None,
            Self::TuneDrive => None,
            Self::MuteAll => None,
            Self::Rx1Mute => None,
            Self::MonVolume => None,
            Self::RxBalance => None,
            Self::YaesuRfGain => None,
            Self::YaesuMicGain => None,
            Self::YaesuPtt => Some(1),
            Self::Radio2Ptt => Some(2),
            Self::YaesuSquelch => None,
            Self::YaesuRfPower => None,
            Self::Radio2RfGain => None,
            Self::Radio2Squelch => None,
            Self::Radio2RfPower => None,
            Self::TunerTune => None,
            Self::TunerAbort => None,
            Self::SpeTune => None,
            Self::Rf2kTune => None,
            Self::AmplitecA1 => None,
            Self::AmplitecA2 => None,
            Self::AmplitecA3 => None,
            Self::AmplitecA4 => None,
            Self::AmplitecA5 => None,
            Self::AmplitecA6 => None,
            Self::AmplitecAStep => None,
            Self::AmplitecB1 => None,
            Self::AmplitecB2 => None,
            Self::AmplitecB3 => None,
            Self::AmplitecB4 => None,
            Self::AmplitecB5 => None,
            Self::AmplitecB6 => None,
            Self::AmplitecBStep => None,
            Self::RotorTarget => None,
            Self::RotorGo => None,
            Self::RotorStop => None,
            Self::Radio1ModeCycle => None,
            Self::Radio1AtuTune => None,
            Self::Radio1Atu => None,
            Self::Radio1AEqualsB => None,
            Self::Radio1Split => None,
            Self::Radio1VfoAB => None,
            Self::Radio2ModeCycle => None,
            Self::Radio2AtuTune => None,
            Self::Radio2Atu => None,
            Self::Radio2AEqualsB => None,
            Self::Radio2Split => None,
            Self::Radio2VfoAB => None,
            Self::Radio2MicGain => None,
            Self::ModeLsb => None,
            Self::Rx2ModeLsb => None,
            Self::ModeUsb => None,
            Self::Rx2ModeUsb => None,
            Self::ModeCwL => None,
            Self::Rx2ModeCwL => None,
            Self::ModeCwU => None,
            Self::Rx2ModeCwU => None,
            Self::ModeFm => None,
            Self::Rx2ModeFm => None,
            Self::ModeAm => None,
            Self::Rx2ModeAm => None,
            Self::ModeDigU => None,
            Self::Rx2ModeDigU => None,
            Self::ModeDigL => None,
            Self::Rx2ModeDigL => None,
            Self::Radio1ModeLsb => None,
            Self::Radio1ModeUsb => None,
            Self::Radio1ModeCwL => None,
            Self::Radio1ModeCwU => None,
            Self::Radio1ModeFm => None,
            Self::Radio1ModeAm => None,
            Self::Radio1ModeDigU => None,
            Self::Radio1ModeDigL => None,
            Self::Radio2ModeLsb => None,
            Self::Radio2ModeUsb => None,
            Self::Radio2ModeCwL => None,
            Self::Radio2ModeCwU => None,
            Self::Radio2ModeFm => None,
            Self::Radio2ModeAm => None,
            Self::Radio2ModeDigU => None,
            Self::Radio2ModeDigL => None,
            Self::Rx1Audio => None,
            Self::Vrx1Audio => None,
            Self::Vrx2Audio => None,
            Self::Radio1Audio => None,
            Self::Radio2Audio => None,
            Self::VfoSync => None,
            Self::Radio1Att => None,
            Self::Radio1BkIn => None,
            Self::Radio1Nar => None,
            Self::Radio1Dnf => None,
            Self::Radio1Agc => None,
            Self::Radio1Ipo => None,
            Self::Radio1Rit => None,
            Self::Radio1Xit => None,
            Self::Radio1ClarClear => None,
            Self::Radio1MemUp => None,
            Self::Radio1MemDown => None,
            Self::Radio1Scan => None,
            Self::Radio1VfoMem => None,
            Self::Radio2Att => None,
            Self::Radio2BkIn => None,
            Self::Radio2Nar => None,
            Self::Radio2Dnf => None,
            Self::Radio2Agc => None,
            Self::Radio2Ipo => None,
            Self::Radio2Rit => None,
            Self::Radio2Xit => None,
            Self::Radio2ClarClear => None,
            Self::Radio2MemUp => None,
            Self::Radio2MemDown => None,
            Self::Radio2Scan => None,
            Self::Radio2VfoMem => None,
            Self::SpePowerToggle => None,
            Self::SpeOperate => None,
            Self::SpeDriveUp => None,
            Self::SpeDriveDown => None,
            Self::Rf2kOperate => None,
            Self::Rf2kDriveUp => None,
            Self::Rf2kDriveDown => None,
            Self::UltrabeamSync => None,
            Self::Ultrabeam180 => None,
            Self::SpectrumRange => None,
            Self::Rx2SpectrumRange => None,
            Self::Rf2kShowFrequency => None,
            Self::Rf2kSwr => None,
            Self::Rf2kTemperature => None,
            Self::Rf2kCurrent => None,
            Self::Rf2kPower => None,
            Self::Rf2kAnt1 => None,
            Self::Rf2kAnt2 => None,
            Self::Rf2kAnt3 => None,
            Self::Rf2kAnt4 => None,
            Self::Rf2kAntExt => None,
            Self::Rf2kAntToggle => None,
            Self::Rf2kTunerBypass => None,
            Self::Rf2kTunerReset => None,
            Self::Rf2kTunerStore => None,
            Self::Rf2kErrorReset => None,
            Self::UltrabeamStep => None,
            Self::UltrabeamBand => None,
            Self::UltrabeamGo => None,
            Self::UltrabeamBand40m => None,
            Self::UltrabeamBand30m => None,
            Self::UltrabeamBand20m => None,
            Self::UltrabeamBand17m => None,
            Self::UltrabeamBand15m => None,
            Self::UltrabeamBand12m => None,
            Self::UltrabeamBand10m => None,
            Self::UltrabeamBand6m => None,
            Self::UltrabeamElements => None,
            Self::TunerYellow => None,
            Self::TunerThreshold => None,
            Self::TunerTunedBelow => None,
            Self::TunerHysteresis => None,
            Self::TunerMinPress => None,
            Self::TunerMinTune => None,
            Self::Rx1Window => None,
            Self::Rx2Window => None,
            Self::Vrx1Window => None,
            Self::Vrx2Window => None,
            Self::Radio1Window => None,
            Self::Radio2Window => None,
            Self::MicLevel => None,
            Self::Rx1Level => None,
            Self::Rx2Level => None,
            Self::Vrx1Level => None,
            Self::Vrx2Level => None,
            Self::Radio1Level => None,
            Self::Radio2Level => None,
            Self::Record => None,
            Self::PlayRecording => None,
            Self::TunerSelect => None,
            Self::Vrx1CopyVfo => None,
            Self::Vrx1SpectrumZoom => None,
            Self::Vrx1SpectrumRange => None,
            Self::Vrx1RefLevel => None,
            Self::Vrx1FilterWiden => None,
            Self::Vrx1FilterNarrow => None,
            Self::Vrx2CopyVfo => None,
            Self::Vrx2SpectrumZoom => None,
            Self::Vrx2SpectrumRange => None,
            Self::Vrx2RefLevel => None,
            Self::Vrx2FilterWiden => None,
            Self::Vrx2FilterNarrow => None,
            Self::Vrx1ModeLsb => None,
            Self::Vrx1ModeUsb => None,
            Self::Vrx1ModeAm => None,
            Self::Vrx1ModeFm => None,
            Self::Vrx2ModeLsb => None,
            Self::Vrx2ModeUsb => None,
            Self::Vrx2ModeAm => None,
            Self::Vrx2ModeFm => None,
            Self::Rx1Meter | Self::Rx2Meter | Self::Vrx1Meter | Self::Vrx2Meter | Self::Radio1Meter | Self::Radio2Meter => None,
        }
    }

    /// For a key that sets one mode: the radio (0 the SDR, 1 and 2 the Yaesu slots, 3 the SDR's RX2,
    /// 4 and 5 VRX1 and VRX2) and the mode number, as in [`MODES`]; the numbers of a VRX's own are
    /// the client's (`vrx_mode_number`).
    pub fn mode(&self) -> Option<(u8, u8)> {
        use RadioFunction::*;
        match self {
            ModeLsb => Some((0, 0)),
            Rx2ModeLsb => Some((3, 0)),
            ModeUsb => Some((0, 1)),
            Rx2ModeUsb => Some((3, 1)),
            ModeCwL => Some((0, 3)),
            Rx2ModeCwL => Some((3, 3)),
            ModeCwU => Some((0, 4)),
            Rx2ModeCwU => Some((3, 4)),
            ModeFm => Some((0, 5)),
            Rx2ModeFm => Some((3, 5)),
            ModeAm => Some((0, 6)),
            Rx2ModeAm => Some((3, 6)),
            ModeDigU => Some((0, 7)),
            Rx2ModeDigU => Some((3, 7)),
            ModeDigL => Some((0, 9)),
            Rx2ModeDigL => Some((3, 9)),
            Radio1ModeLsb => Some((1, 0)),
            Radio1ModeUsb => Some((1, 1)),
            Radio1ModeCwL => Some((1, 3)),
            Radio1ModeCwU => Some((1, 4)),
            Radio1ModeFm => Some((1, 5)),
            Radio1ModeAm => Some((1, 6)),
            Radio1ModeDigU => Some((1, 7)),
            Radio1ModeDigL => Some((1, 9)),
            Radio2ModeLsb => Some((2, 0)),
            Radio2ModeUsb => Some((2, 1)),
            Radio2ModeCwL => Some((2, 3)),
            Radio2ModeCwU => Some((2, 4)),
            Radio2ModeFm => Some((2, 5)),
            Radio2ModeAm => Some((2, 6)),
            Radio2ModeDigU => Some((2, 7)),
            Radio2ModeDigL => Some((2, 9)),
            Vrx1ModeLsb => Some((4, 0)),
            Vrx1ModeUsb => Some((4, 1)),
            Vrx1ModeAm => Some((4, 6)),
            Vrx1ModeFm => Some((4, 5)),
            Vrx2ModeLsb => Some((5, 0)),
            Vrx2ModeUsb => Some((5, 1)),
            Vrx2ModeAm => Some((5, 6)),
            Vrx2ModeFm => Some((5, 5)),
            _ => None,
        }
    }
}

/// What a function works on: the client itself, a receiver of the SDR, a Yaesu slot or a
/// device on the server. A function of equipment that is not there cannot be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Equipment {
    /// The client itself (its volume and tuning step): always there.
    Local,
    /// The SDR: RX1, transmitting and the RX1 spectrum.
    Sdr,
    /// The SDR's second receiver and its spectrum.
    Rx2,
    Vrx1,
    Vrx2,
    /// The Yaesu in slot 1.
    Radio1,
    /// The Yaesu in slot 2.
    Radio2,
    Amplitec,
    /// The JC-Xs antenna tuner.
    Tuner,
    Spe,
    Rf2k,
    Ultrabeam,
    Rotor,
}

/// What has a state the server sends only to a client that asks for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateOf {
    Rx2,
    /// The Yaesu in slot 1.
    Radio1,
    /// The Yaesu in slot 2.
    Radio2,
}

impl StateOf {
    pub const ALL: [StateOf; 3] = [StateOf::Rx2, StateOf::Radio1, StateOf::Radio2];
}

/// A receiver whose meter a screen of a panel shows (`RadioFunction::Rx1Meter` and its five
/// siblings): its S reading, its spectrum, its waterfall, or both of those. The two Yaesu slots
/// (`Radio1`, `Radio2`) have an S reading only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Receiver {
    Rx1,
    Rx2,
    Vrx1,
    Vrx2,
    Radio1,
    Radio2,
}

impl Receiver {
    pub const ALL: [Receiver; 6] = [Receiver::Rx1, Receiver::Rx2, Receiver::Vrx1, Receiver::Vrx2, Receiver::Radio1, Receiver::Radio2];

    /// Its name on a screen.
    pub fn name(self) -> &'static str {
        match self {
            Receiver::Rx1 => "RX1",
            Receiver::Rx2 => "RX2",
            Receiver::Vrx1 => "VRX1",
            Receiver::Vrx2 => "VRX2",
            Receiver::Radio1 => "Radio1",
            Receiver::Radio2 => "Radio2",
        }
    }

    /// Whether a panel shows its S reading: a VRX has none of its own there, and its meter goes from
    /// the spectrum on (decision of the owner, 2026-12-17).
    pub fn has_smeter(self) -> bool {
        match self {
            Receiver::Rx1 | Receiver::Rx2 | Receiver::Radio1 | Receiver::Radio2 => true,
            Receiver::Vrx1 | Receiver::Vrx2 => false,
        }
    }

    /// Whether a panel shows its spectrum and waterfall: a Yaesu sends none, so its meter is its
    /// S reading, as a bar or on a curved scale, as the Yaesu's own window shows it.
    pub fn has_spectrum(self) -> bool {
        match self {
            Receiver::Rx1 | Receiver::Rx2 | Receiver::Vrx1 | Receiver::Vrx2 => true,
            Receiver::Radio1 | Receiver::Radio2 => false,
        }
    }

    /// The function that puts its meter on a screen.
    pub fn meter_function(self) -> RadioFunction {
        match self {
            Receiver::Rx1 => RadioFunction::Rx1Meter,
            Receiver::Rx2 => RadioFunction::Rx2Meter,
            Receiver::Vrx1 => RadioFunction::Vrx1Meter,
            Receiver::Vrx2 => RadioFunction::Vrx2Meter,
            Receiver::Radio1 => RadioFunction::Radio1Meter,
            Receiver::Radio2 => RadioFunction::Radio2Meter,
        }
    }
}

impl RadioFunction {
    /// The receiver whose meter this function puts on its screen; `None` for every other function.
    pub fn meter(&self) -> Option<Receiver> {
        Receiver::ALL.into_iter().find(|r| r.meter_function() == *self)
    }
}

#[cfg(test)]
mod tests {
    use super::RadioFunction;
    use super::RadioFunction::*;

    /// The name of each function and the transmitter of a PTT point at its equipment, so two
    /// functions of equally large kinds cannot swap unseen; the rest is the SDR's or the client's.
    #[test]
    fn each_function_is_of_the_equipment_its_name_says() {
        use super::Equipment::*;
        let by_name: [(&str, super::Equipment); 13] = [
            ("Radio1", Radio1),
            ("Yaesu", Radio1),
            ("Radio2", Radio2),
            ("Rx2", Rx2),
            ("VfoB", Rx2),
            ("Vrx1", Vrx1),
            ("Vrx2", Vrx2),
            ("Amplitec", Amplitec),
            ("Tuner", Tuner),
            ("Spe", Spe),
            ("Rf2k", Rf2k),
            ("Ultrabeam", Ultrabeam),
            ("Rotor", Rotor),
        ];
        for &f in RadioFunction::ALL {
            let name = format!("{f:?}");
            let want = match f.ptt_target() {
                Some(0) => Sdr,
                Some(1) => Radio1,
                Some(2) => Radio2,
                // A whole word of the name: "Spe" is not the start of "Spectrum".
                _ => match by_name.iter().find(|(p, _)| name.strip_prefix(p).is_some_and(|rest| !rest.starts_with(|c: char| c.is_ascii_lowercase()))) {
                    Some((_, e)) => *e,
                    None if matches!(f, MasterVolume | FreqStepUp | FreqStepDown | MicLevel | Record | PlayRecording) => Local,
                    None => Sdr,
                },
            };
            assert_eq!(f.equipment(), want, "{f:?}");
        }
    }

    /// Every function of RX2 and of a Yaesu needs the state of it, but the client's own; nothing
    /// else does, except the key that takes RX2's frequency to VRX2.
    #[test]
    fn what_needs_a_state_that_has_to_be_asked_for() {
        use super::{Equipment, StateOf};
        let own = |of: Equipment| -> Vec<RadioFunction> { RadioFunction::ALL.iter().copied().filter(|f| f.equipment() == of && f.state_of().is_none()).collect() };
        let sorted = |mut v: Vec<RadioFunction>| {
            v.sort_by_key(|f| f.config_key());
            v
        };
        assert_eq!(sorted(own(Equipment::Rx2)), sorted(vec![Rx2Window, Rx2Toggle, Rx2Level, VfoBVolume, Rx2SpectrumZoom, Rx2SpectrumPan, Rx2RefLevel, Rx2WaterfallContrast, Rx2SpectrumRange, Rx2Meter]));
        assert_eq!(sorted(own(Equipment::Radio1)), sorted(vec![Radio1Window, Radio1Audio, Radio1Level, YaesuVolume]));
        assert_eq!(sorted(own(Equipment::Radio2)), sorted(vec![Radio2Window, Radio2Audio, Radio2Level, Radio2Volume]));
        for &f in RadioFunction::ALL {
            let of = match f.equipment() {
                Equipment::Rx2 => Some(StateOf::Rx2),
                Equipment::Radio1 => Some(StateOf::Radio1),
                Equipment::Radio2 => Some(StateOf::Radio2),
                _ => None,
            };
            let want = if f == Vrx2CopyVfo { Some(StateOf::Rx2) } else { of };
            assert!(f.state_of() == want || (f.state_of().is_none() && of.is_some()), "{f:?}");
        }
        // The place in the list is the number the client keeps each under.
        for (i, of) in StateOf::ALL.into_iter().enumerate() {
            assert_eq!(of as usize, i);
        }
    }

    /// What of a receiver or radio works before it said anything: these and no others. The twins of
    /// the two radios are alike.
    #[test]
    fn what_works_without_a_state() {
        let names = |of: super::StateOf| -> Vec<&str> { RadioFunction::ALL.iter().filter(|f| f.state_of() == Some(of) && f.acts_without_state()).map(|f| f.config_key()).collect() };
        let sorted = |mut v: Vec<&'static str>| {
            v.sort();
            v
        };
        assert_eq!(sorted(names(super::StateOf::Rx2)), sorted([Rx2ModeLsb, Rx2ModeUsb, Rx2ModeCwL, Rx2ModeCwU, Rx2ModeFm, Rx2ModeDigU, Rx2ModeDigL].map(|f| f.config_key()).to_vec()));
        let one = [YaesuPtt, Radio1BandUp, Radio1BandDown, Radio1MemUp, Radio1MemDown, Radio1AEqualsB, Radio1VfoAB, Radio1VfoMem, Radio1ClarClear, Radio1ModeLsb, Radio1ModeUsb,
            Radio1ModeCwL, Radio1ModeCwU, Radio1ModeFm, Radio1ModeAm, Radio1ModeDigU, Radio1ModeDigL];
        let two = [Radio2Ptt, Radio2BandUp, Radio2BandDown, Radio2MemUp, Radio2MemDown, Radio2AEqualsB, Radio2VfoAB, Radio2VfoMem, Radio2ClarClear, Radio2ModeLsb, Radio2ModeUsb,
            Radio2ModeCwL, Radio2ModeCwU, Radio2ModeFm, Radio2ModeAm, Radio2ModeDigU, Radio2ModeDigL];
        assert_eq!(sorted(names(super::StateOf::Radio1)), sorted(one.map(|f| f.config_key()).to_vec()));
        assert_eq!(sorted(names(super::StateOf::Radio2)), sorted(two.map(|f| f.config_key()).to_vec()));
        assert!(RadioFunction::ALL.iter().all(|f| f.state_of().is_some() || f.acts_without_state()));
    }

    #[test]
    fn each_equipment_has_its_count_of_functions() {
        use super::Equipment::*;
        let count = |e: super::Equipment| RadioFunction::ALL.iter().filter(|f| f.equipment() == e).count();
        let counts: Vec<usize> = [Sdr, Rx2, Vrx1, Vrx2, Radio1, Radio2, Amplitec, Tuner, Spe, Rf2k, Ultrabeam, Rotor, Local].into_iter().map(count).collect();
        assert_eq!(counts, [53, 35, 18, 18, 40, 40, 14, 9, 5, 19, 14, 3, 6]);
        assert_eq!(RadioFunction::ALL.len(), 274);
        // Each Yaesu function of a slot has its twin in the other slot.
        for f in RadioFunction::ALL.iter().filter(|f| f.equipment() == Radio2) {
            assert!(f.label().starts_with("Radio2 ") || matches!(f, Radio2Tune | Radio2Volume | Radio2Ptt), "{f:?}");
        }
    }

    /// The keys a saved mapping is stored under, in the order of `ALL`. A changed key
    /// silently drops that mapping from an existing config, so this list only grows; a new
    /// function (which the macro puts in `ALL`) has to be added here too.
    const STORED_KEYS: &[&str] = &[
        "ptt",
        "vfo_a_tune",
        "vfo_b_tune",
        "vrx1_frequency",
        "vrx2_frequency",
        "radio1_frequency",
        "radio2_frequency",
        "master_volume",
        "vfo_a_volume",
        "vfo_b_volume",
        "vrx1_volume",
        "vrx2_volume",
        "yaesu_volume",
        "radio2_volume",
        "tx_gain",
        "drive",
        "mode_cycle",
        "band_up",
        "band_down",
        "rx2_band_up",
        "rx2_band_down",
        "radio1_band_up",
        "radio1_band_down",
        "radio2_band_up",
        "radio2_band_down",
        "nr_toggle",
        "anf_toggle",
        "rx2_toggle",
        "vfo_swap",
        "power_toggle",
        "mic_agc_toggle",
        "freq_step_up",
        "freq_step_down",
        "spectrum_zoom",
        "spectrum_pan",
        "ref_level",
        "waterfall_contrast",
        "rx2_spectrum_zoom",
        "rx2_spectrum_pan",
        "rx2_ref_level",
        "rx2_waterfall_contrast",
        "filter_widen",
        "filter_narrow",
        "nr_level",
        "agc_mode",
        "agc_gain",
        "nb_toggle",
        "apf_toggle",
        "vfo_lock",
        "rit_toggle",
        "rit_offset",
        "xit_toggle",
        "xit_offset",
        "sql_toggle",
        "sql_level",
        "cw_speed",
        "tune_toggle",
        "tune_drive",
        "mute_all",
        "rx1_mute",
        "mon_volume",
        "rx_balance",
        "yaesu_rf_gain",
        "yaesu_mic_gain",
        "yaesu_ptt",
        "radio2_ptt",
        "radio1_squelch",
        "radio1_rf_power",
        "radio2_rf_gain",
        "radio2_squelch",
        "radio2_rf_power",
        "tuner_tune",
        "tuner_abort",
        "spe_tune",
        "rf2k_tune",
        "amplitec_a1",
        "amplitec_a2",
        "amplitec_a3",
        "amplitec_a4",
        "amplitec_a5",
        "amplitec_a6",
        "amplitec_a_step",
        "amplitec_b1",
        "amplitec_b2",
        "amplitec_b3",
        "amplitec_b4",
        "amplitec_b5",
        "amplitec_b6",
        "amplitec_b_step",
        "rotor_target",
        "rotor_go",
        "rotor_stop",
        "radio1_mode_cycle",
        "radio1_atu_tune",
        "radio1_atu",
        "radio1_a_equals_b",
        "radio1_split",
        "radio1_vfo_ab",
        "radio2_mode_cycle",
        "radio2_atu_tune",
        "radio2_atu",
        "radio2_a_equals_b",
        "radio2_split",
        "radio2_vfo_ab",
        "radio2_mic_gain",
        "mode_lsb",
        "mode_usb",
        "mode_cw_l",
        "mode_cw_u",
        "mode_fm",
        "mode_am",
        "mode_dig_u",
        "mode_dig_l",
        "radio1_mode_lsb",
        "radio1_mode_usb",
        "radio1_mode_cw_l",
        "radio1_mode_cw_u",
        "radio1_mode_fm",
        "radio1_mode_am",
        "radio1_mode_dig_u",
        "radio1_mode_dig_l",
        "radio2_mode_lsb",
        "radio2_mode_usb",
        "radio2_mode_cw_l",
        "radio2_mode_cw_u",
        "radio2_mode_fm",
        "radio2_mode_am",
        "radio2_mode_dig_u",
        "radio2_mode_dig_l",
        "rx1_audio",
        "vrx1_audio",
        "vrx2_audio",
        "radio1_audio",
        "radio2_audio",
        "vfo_sync",
        "radio1_att",
        "radio1_bk_in",
        "radio1_nar",
        "radio1_dnf",
        "radio1_agc",
        "radio1_ipo",
        "radio1_rit",
        "radio1_xit",
        "radio1_clar_clear",
        "radio1_mem_up",
        "radio1_mem_down",
        "radio1_scan",
        "radio1_vfo_mem",
        "radio2_att",
        "radio2_bk_in",
        "radio2_nar",
        "radio2_dnf",
        "radio2_agc",
        "radio2_ipo",
        "radio2_rit",
        "radio2_xit",
        "radio2_clar_clear",
        "radio2_mem_up",
        "radio2_mem_down",
        "radio2_scan",
        "radio2_vfo_mem",
        "spe_power_toggle",
        "spe_operate",
        "spe_drive_up",
        "spe_drive_down",
        "rf2k_operate",
        "rf2k_drive_up",
        "rf2k_drive_down",
        "ultrabeam_sync",
        "ultrabeam_180",
        "spectrum_range",
        "rx2_spectrum_range",
        "rx2_mode_lsb",
        "rx2_mode_usb",
        "rx2_mode_cw_l",
        "rx2_mode_cw_u",
        "rx2_mode_fm",
        "rx2_mode_am",
        "rx2_mode_dig_u",
        "rx2_mode_dig_l",
        "rx2_nr_toggle",
        "rx2_nb_toggle",
        "rx2_anf_toggle",
        "rx2_apf_toggle",
        "rx2_agc_mode",
        "rx2_agc_gain",
        "rx2_filter_widen",
        "rx2_filter_narrow",
        "rx2_sql_toggle",
        "rx2_sql_level",
        "rx2_vfo_lock",
        "rx2_show_frequency",
        "vrx1_show_frequency",
        "vrx2_show_frequency",
        "rx2_mode_cycle",
        "rx2_nr_level",
        "rx1_show_frequency",
        "vrx1_mode_cycle",
        "vrx2_mode_cycle",
        "rf2k_show_frequency",
        "rf2k_swr",
        "rf2k_temperature",
        "rf2k_current",
        "rf2k_power",
        "rf2k_ant_1",
        "rf2k_ant_2",
        "rf2k_ant_3",
        "rf2k_ant_4",
        "rf2k_ant_ext",
        "rf2k_ant_toggle",
        "rf2k_tuner_bypass",
        "rf2k_tuner_reset",
        "rf2k_tuner_store",
        "ultrabeam_step",
        "ultrabeam_band",
        "ultrabeam_go",
        "ultrabeam_40m",
        "ultrabeam_30m",
        "ultrabeam_20m",
        "ultrabeam_17m",
        "ultrabeam_15m",
        "ultrabeam_12m",
        "ultrabeam_10m",
        "ultrabeam_6m",
        "ultrabeam_elements",
        "tuner_yellow",
        "tuner_threshold",
        "tuner_tuned_below",
        "tuner_hysteresis",
        "tuner_min_press",
        "tuner_min_tune",
        "rx1_window",
        "rx2_window",
        "vrx1_window",
        "vrx2_window",
        "radio1_window",
        "radio2_window",
        "mic_level",
        "rx1_level",
        "rx2_level",
        "vrx1_level",
        "vrx2_level",
        "radio1_level",
        "radio2_level",
        "record",
        "play_recording",
        "tuner_select",
        "vrx1_copy_vfo",
        "vrx1_spectrum_zoom",
        "vrx1_spectrum_range",
        "vrx1_ref_level",
        "vrx1_filter_widen",
        "vrx1_filter_narrow",
        "vrx2_copy_vfo",
        "vrx2_spectrum_zoom",
        "vrx2_spectrum_range",
        "vrx2_ref_level",
        "vrx2_filter_widen",
        "vrx2_filter_narrow",
        "vrx1_mode_lsb",
        "vrx1_mode_usb",
        "vrx1_mode_am",
        "vrx1_mode_fm",
        "vrx2_mode_lsb",
        "vrx2_mode_usb",
        "vrx2_mode_am",
        "vrx2_mode_fm",
        "rx1_meter",
        "rx2_meter",
        "vrx1_meter",
        "vrx2_meter",
        "rf2k_error_reset",
        "radio1_meter",
        "radio2_meter",
    ];

    #[test]
    fn the_stored_keys_do_not_change() {
        let keys: Vec<&str> = RadioFunction::ALL.iter().map(|f| f.config_key()).collect();
        assert_eq!(keys, STORED_KEYS);
    }

    #[test]
    fn every_key_reads_back_as_its_function() {
        for f in RadioFunction::ALL {
            let key = f.config_key();
            // A key is stored inside a line split on ':' (MidiMapping::to_config); a key that
            // is empty or holds another character would not load back.
            assert!(!key.is_empty() && key.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'), "{f:?}: {key:?}");
            assert_eq!(RadioFunction::from_config_key(key), Some(*f), "{f:?}");
        }
    }

    #[test]
    fn the_old_names_still_load() {
        for (old, f) in [
            ("rx1_frequency", VfoATune),
            ("rx2_frequency", VfoBTune),
            ("rx1_volume", VfoAVolume),
            ("rx2_volume", VfoBVolume),
            ("rx1_band_up", BandUp),
            ("rx1_band_down", BandDown),
            ("radio1_volume", YaesuVolume),
            ("radio1_ptt", YaesuPtt),
        ] {
            assert_eq!(RadioFunction::from_config_key(old), Some(f), "{old}");
        }
    }
    /// The learned default as it was in the MIDI screen (build 27): 7 functions on steps,
    /// 27 on a position, the rest on a button; since build 33 also the Yaesu, tuner,
    /// Amplitec and rotor functions (3 on steps, 5 on a position); since build 34 the Yaesu
    /// buttons (on a button) and the radio 2 mic gain (on a position); since build 38 the
    /// spectrum range of both receivers (on a position); since build 44 the RX2 functions (AGC gain
    /// and squelch level on a position); since build 51 the RX2 NR level (on steps, as RX1's).
    #[test]
    fn the_default_control_is_what_midi_learned() {
        use super::ControlKind;
        let relative = [VfoATune, VfoBTune, Vrx1Tune, Vrx2Tune, Radio1Tune, Radio2Tune, NrLevel, AmplitecAStep, AmplitecBStep, RotorTarget, Rx2NrLevel, UltrabeamStep, UltrabeamBand, TunerThreshold, TunerTunedBelow, TunerHysteresis, TunerMinPress, TunerMinTune];
        let absolute = [MasterVolume, VfoAVolume, VfoBVolume, Vrx1Volume, Vrx2Volume, YaesuVolume, Radio2Volume, TxGain, Drive, SpectrumZoom, SpectrumPan, RefLevel, WaterfallContrast, Rx2SpectrumZoom, Rx2SpectrumPan, Rx2RefLevel, Rx2WaterfallContrast, SpectrumRange, Rx2SpectrumRange, AgcGain, RitOffset, XitOffset, SqlLevel, CwSpeed, TuneDrive, MonVolume, RxBalance, YaesuRfGain, YaesuMicGain, YaesuSquelch, YaesuRfPower, Radio2RfGain, Radio2Squelch, Radio2RfPower, Radio2MicGain, Rx2AgcGain, Rx2SqlLevel,
            Vrx1SpectrumZoom, Vrx1SpectrumRange, Vrx1RefLevel, Vrx2SpectrumZoom, Vrx2SpectrumRange, Vrx2RefLevel];
        for f in RadioFunction::ALL {
            let want = if relative.contains(f) {
                ControlKind::Relative
            } else if absolute.contains(f) {
                ControlKind::Absolute
            } else {
                ControlKind::Button
            };
            assert_eq!(f.default_control(), want, "{f:?}");
        }
        assert_eq!((relative.len(), absolute.len()), (18, 43));
    }

    #[test]
    fn three_functions_key_a_transmitter() {
        let keyed: Vec<(RadioFunction, u8)> =
            RadioFunction::ALL.iter().filter_map(|f| f.ptt_target().map(|t| (*f, t))).collect();
        assert_eq!(keyed, [(Ptt, 0), (YaesuPtt, 1), (Radio2Ptt, 2)]);
    }

    #[test]
    fn a_turning_control_also_fits_a_position() {
        use super::{fits, ControlKind::*};
        for (c, f, want) in [
            (Button, Button, true),
            (Button, Absolute, false),
            (Button, Relative, false),
            (Absolute, Button, false),
            (Absolute, Absolute, true),
            (Absolute, Relative, false),
            (Relative, Button, false),
            (Relative, Absolute, true),
            (Relative, Relative, true),
        ] {
            assert_eq!(fits(c, f), want, "{c:?} on {f:?}");
        }
    }

    /// A turning control takes the up/down pairs and the lists besides its own kinds; never a
    /// switch, and never a PTT.
    #[test]
    fn a_turning_control_also_takes_a_pair_or_a_list() {
        use super::ControlKind::*;
        let turned: Vec<RadioFunction> = RadioFunction::ALL
            .iter()
            .copied()
            .filter(|f| f.accepts(Relative) && f.default_control() == Button)
            .collect();
        assert_eq!(
            turned,
            [
                ModeCycle, BandUp, BandDown, Rx2BandUp, Rx2BandDown, Radio1BandUp, Radio1BandDown, Radio2BandUp,
                Radio2BandDown, FreqStepUp, FreqStepDown, FilterWiden, FilterNarrow, AgcMode, Radio1ModeCycle,
                Radio2ModeCycle, Radio1Agc, Radio1Ipo, Radio1MemUp, Radio1MemDown, Radio2Agc, Radio2Ipo, Radio2MemUp,
                Radio2MemDown, SpeDriveUp, SpeDriveDown, Rf2kDriveUp, Rf2kDriveDown, Rx2AgcMode, Rx2FilterWiden, Rx2FilterNarrow,
                Rx2ModeCycle, Vrx1ModeCycle, Vrx2ModeCycle, TunerSelect, Vrx1FilterWiden, Vrx1FilterNarrow, Vrx2FilterWiden, Vrx2FilterNarrow,
            ]
        );
        for f in RadioFunction::ALL {
            if let Some((up, down)) = f.step_pair() {
                assert!(*f == up || *f == down, "{f:?} is in its own pair");
                assert_eq!(up.step_pair(), down.step_pair(), "{f:?}: one pair both ways");
                assert_ne!(up, down);
            }
            assert!(!(f.ptt_target().is_some() && f.accepts(Relative)), "{f:?}");
        }
    }

    /// Each radio has a key for each mode of the one list, a VRX for the ones it has, and nothing
    /// else sets one mode.
    #[test]
    fn each_radio_has_a_key_per_mode() {
        for radio in 0u8..6 {
            let mut modes: Vec<u8> = RadioFunction::ALL.iter().filter_map(|f| f.mode()).filter(|m| m.0 == radio).map(|m| m.1).collect();
            modes.sort();
            let mut want: Vec<u8> = super::MODES.iter().map(|m| m.0).filter(|m| radio < 4 || [0, 1, 5, 6].contains(m)).collect();
            want.sort();
            assert_eq!(modes, want, "radio {radio}");
        }
        for f in RadioFunction::ALL.iter().filter(|f| f.mode().is_some()) {
            let name = super::MODES.iter().find(|m| Some(m.0) == f.mode().map(|x| x.1)).map(|m| m.1).unwrap_or_default();
            assert!(f.label().ends_with(name), "{f:?}");
            assert_eq!(f.mode_label(0).map(|(what, n)| format!("{what} {n}")).as_deref(), Some(f.label()), "{f:?}: in two");
            let radio = ["Mode ", "Radio1 ", "Radio2 ", "RX2 Mode ", "VRX1 Mode ", "VRX2 Mode "].iter().position(|p| f.label().starts_with(p));
            assert_eq!(radio, f.mode().map(|m| m.0 as usize), "{f:?}: the radio its name says");
        }
    }

    /// The AM key of each SDR receiver goes AM, SAM and back, from another mode to AM, and is lit and
    /// named for the one that is on; a Yaesu's stays AM, and no other key does this.
    #[test]
    fn the_am_key_also_stands_for_sam() {
        for f in RadioFunction::ALL.iter().filter(|f| f.mode().is_some()) {
            let (radio, own) = f.mode().unwrap();
            let both = matches!(f, ModeAm | Rx2ModeAm | Vrx1ModeAm | Vrx2ModeAm);
            for _ in 0..2 {
                assert_eq!(f.mode_set_from(6), Some(if both { 10 } else { own }), "{f:?} in AM");
                assert_eq!(f.mode_set_from(10), Some(own), "{f:?} in SAM");
                assert_eq!(f.mode_set_from(5), Some(own), "{f:?} in FM");
            }
            assert_eq!(f.is_mode(own), Some(true), "{f:?}");
            assert_eq!(f.is_mode(10), Some(both), "{f:?} in SAM");
            assert_eq!(f.is_mode(8), Some(false), "{f:?} in a mode without a key");
            assert_eq!(f.mode_label(10).map(|l| l.1 == "SAM"), Some(both), "{f:?}");
            assert_ne!(f.mode_label(6).map(|l| l.1), Some("SAM"), "{f:?} of radio {radio}");
        }
        assert_eq!((Ptt.mode_set_from(6), Ptt.is_mode(6), Ptt.mode_label(6)), (None, None, None));
    }

    /// The short labels are the whole labels without the make, for these devices and no other.
    #[test]
    fn a_short_label_leaves_out_the_make() {
        let short: Vec<&str> = RadioFunction::ALL.iter().filter(|f| f.short_label() != f.label()).map(|f| f.short_label()).collect();
        let mut sorted = short.clone();
        sorted.sort();
        assert_eq!(
            sorted,
            ["10m", "12m", "15m", "17m", "20m", "30m", "40m", "6m", "A", "A1", "A2", "A3", "A4", "A5", "A6", "Ant 1", "Ant 2", "Ant 3", "Ant 4", "Ant Ext", "Ant Toggle", "B", "B1", "B2", "B3", "B4", "B5", "B6", "Band", "Current", "Direction", "Drive+", "Drive+", "Drive-", "Drive-", "Elements", "Frequency", "Frequency", "Go", "Operate", "Operate", "Power", "Power", "Reset", "SWR", "Sync", "Temp", "Tune", "Tune", "Tuner Bypass", "Tuner Reset", "Tuner Store"]
        );
        for f in RadioFunction::ALL {
            assert!(f.label().ends_with(f.short_label()) && !f.short_label().is_empty(), "{f:?}");
        }
        assert_eq!(RotorGo.short_label(), "Rotor Go");
        assert_eq!(SpeOperate.short_label(), "Operate");
    }

    #[test]
    fn the_nr_level_also_takes_a_key() {
        use super::ControlKind::*;
        assert!(NrLevel.accepts(Button) && NrLevel.accepts(Relative) && !NrLevel.accepts(Absolute));
        assert!(VfoAVolume.accepts(Relative) && VfoAVolume.accepts(Absolute) && !VfoAVolume.accepts(Button));
        let pressed: Vec<RadioFunction> = RadioFunction::ALL
            .iter()
            .copied()
            .filter(|f| f.accepts(Button) && f.default_control() != Button)
            .collect();
        assert_eq!(pressed, [NrLevel, AmplitecAStep, AmplitecBStep, Rx2NrLevel], "the functions with a press besides their own kind");
    }
}
