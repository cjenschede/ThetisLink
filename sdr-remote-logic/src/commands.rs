// SPDX-License-Identifier: GPL-2.0-or-later

use sdr_remote_core::protocol::ControlId;

/// Yaesu TX compressor time constants (ms). The defaults give the same
/// behaviour as the former fixed coefficients.
pub const COMP_ATTACK_DEFAULT_MS: f32 = 0.175;
pub const COMP_RELEASE_DEFAULT_MS: f32 = 3.1;
pub const COMP_ATTACK_RANGE_MS: std::ops::RangeInclusive<f32> = 0.1..=50.0;
pub const COMP_RELEASE_RANGE_MS: std::ops::RangeInclusive<f32> = 1.0..=1000.0;

/// The TX gain at the front of the chain (Thetis and both Yaesu radios), in dB:
/// the range of the slider. Below its bottom the slider has one more position,
/// off, which is a gain of zero (as `tx_gain = 0` always was).
pub const TX_GAIN_DB_MIN: f32 = -24.0;
pub const TX_GAIN_DB_MAX: f32 = 30.0;
/// Where the slider shows off: one step under the range.
pub const TX_GAIN_OFF_DB: f32 = TX_GAIN_DB_MIN - 1.0;

/// The factor for a slider position in dB; off below the range.
pub fn tx_gain_factor(db: f32) -> f32 {
    if !(db >= TX_GAIN_DB_MIN) { return 0.0; }
    10f32.powf(db.min(TX_GAIN_DB_MAX) / 20.0)
}

/// The slider position in dB for a factor; off for zero.
pub fn tx_gain_db(factor: f32) -> f32 {
    if !(factor > 0.0) { return TX_GAIN_OFF_DB; }
    (20.0 * factor.log10()).clamp(TX_GAIN_DB_MIN, TX_GAIN_DB_MAX)
}

/// A factor as the engine and the settings take it: zero (off), or within the
/// range. A NaN is off.
pub fn clamp_tx_gain(factor: f32) -> f32 {
    if !(factor > 0.0) { return 0.0; }
    factor.clamp(tx_gain_factor(TX_GAIN_DB_MIN), tx_gain_factor(TX_GAIN_DB_MAX))
}

/// The factor for a knob turned to `frac` (0 to 1): over the slider's dB range,
/// and all the way down is off. The desktop's MIDI knob and the phone's.
pub fn tx_gain_from_fraction(frac: f32) -> f32 {
    if !(frac > 0.0) { return 0.0; }
    tx_gain_factor(TX_GAIN_DB_MIN + frac.min(1.0) * (TX_GAIN_DB_MAX - TX_GAIN_DB_MIN))
}

/// The way back from `tx_gain_from_fraction`: the knob position 0..1 of a factor (off is 0).
pub fn fraction_of_tx_gain(factor: f32) -> f32 {
    if !(factor > 0.0) { return 0.0; }
    ((tx_gain_db(factor) - TX_GAIN_DB_MIN) / (TX_GAIN_DB_MAX - TX_GAIN_DB_MIN)).clamp(0.0, 1.0)
}

/// A Yaesu radio keeps its mic gain stored as a quarter of the factor: it was
/// boosted four times at the end of the chain, and the stored number keeps that
/// meaning so a profile sounds as loud as before and an older version reads it.
pub const YAESU_MIC_GAIN_SCALE: f32 = 4.0;

/// The stored Yaesu mic gain (a quarter of the factor), clamped like the factor.
pub fn clamp_yaesu_mic_gain(stored: f32) -> f32 {
    clamp_tx_gain(stored * YAESU_MIC_GAIN_SCALE) / YAESU_MIC_GAIN_SCALE
}

#[cfg(test)]
mod tx_gain_tests {
    use super::*;

    /// A knob position goes to a factor and back.
    #[test]
    fn a_gain_knob_position_comes_back_from_its_factor() {
        for i in 1..=20 {
            let frac = i as f32 / 20.0;
            assert!((fraction_of_tx_gain(tx_gain_from_fraction(frac)) - frac).abs() < 1e-4, "{frac}");
        }
        assert_eq!(fraction_of_tx_gain(0.0), 0.0);
    }

    /// dB and factor go back and forth; the bottom is off; the old ranges fit.
    #[test]
    fn the_gain_slider_reads_both_ways_and_has_off_at_the_bottom() {
        for db in [-24.0, -6.0, 0.0, 4.0, 30.0] {
            assert!((tx_gain_db(tx_gain_factor(db)) - db).abs() < 1e-4, "{db}");
        }
        assert_eq!(tx_gain_factor(TX_GAIN_OFF_DB), 0.0);
        assert_eq!(tx_gain_db(0.0), TX_GAIN_OFF_DB);
        assert_eq!(clamp_tx_gain(f32::NAN), 0.0);
        // Thetis 0..3 and the Yaesu 0.02..0.4 (x4) of before all keep their value.
        for t in [0.0, 0.5, 3.0] { assert_eq!(clamp_tx_gain(t), t); }
        for g in [0.02, 0.2, 0.4] { assert!((clamp_yaesu_mic_gain(g) - g).abs() < 1e-6, "{g}"); }
        assert!((tx_gain_db(0.02 * YAESU_MIC_GAIN_SCALE) - -21.94).abs() < 0.01, "the old bottom is inside");
        assert_eq!(tx_gain_from_fraction(0.0), 0.0, "a knob all the way down is off");
        assert!((tx_gain_db(tx_gain_from_fraction(1.0)) - TX_GAIN_DB_MAX).abs() < 1e-4);
    }
}

/// Commands sent from UI to engine via mpsc channel.
/// Replaces SharedState write operations.
#[cfg_attr(feature = "testing", derive(Debug))]
pub enum Command {
    /// Ask the connected server for its own problem-report attachment, cleaned
    /// on its side. Answered in numbered parts; the result lands in
    /// `state.server_report`, or `state.server_report_failed` if parts went
    /// missing.
    RequestServerReport,
    Connect(String, Option<String>), // (addr, password)
    SendTotpCode(String),            // 6-digit TOTP code
    Disconnect,
    SetPtt(bool),
    SetMicGateDelayMs(u32),
    SetPlaybackMute(bool),
    SetRxVolume(f32),
    SetLocalVolume(f32),
    SetVfoAVolume(f32),      // local RX1 playback volume (client-only, independent of Thetis ZZLA)
    SetVfoBVolume(f32),      // local RX2 playback volume (client-only, independent of Thetis ZZLB)
    SetTxGain(f32),
    SetPlayVolume(f32),  // WAV-playback ('Play') level, client-only
    SetFrequency(u64),
    SetMode(u8),
    SetControl(ControlId, u16),
    /// Measurement mode: `Some(dir)` starts writing a raw
    /// measurement file in `dir` (a new file each time), `None` stops it.
    SetMeasurement(Option<String>),
    /// "Relay only" (build 137, the measurement screen): while on, a connection
    /// through the relay offers no direct path and leaves one it is on. Not kept
    /// across a restart. Does nothing without a relay.
    SetRelayOnly(bool),
    /// "Force TCP" (build 146, the measurement screen): while on, a connection
    /// through the relay sends everything over the relay's TCP line, as on a
    /// network that lets no UDP through - to measure what that route costs. Not
    /// kept across a restart. Does nothing without a relay.
    SetForceTcp(bool),
    /// A reading of the phone's network or position for the measurement file
    /// (build 181). Written only while a measurement runs.
    MeasureNetwork(crate::measure::NetSample),
    SetAgcEnabled(bool),
    SetInputDevice(String),
    SetOutputDevice(String),
    EnableSpectrum(bool),
    SetSpectrumFps(u8),
    SetSpectrumZoom(f32),
    SetSpectrumPan(f32),
    SetSpectrumMaxBins(u16),
    SetSpectrumFftSize(u16),  // FFT size in K (0=auto, 32 up to MAX_FFT_SIZE_K)
    SetAmplitecSwitchA(u8),  // 1-6
    SetAmplitecSwitchB(u8),  // 1-6
    TunerTune,
    TunerAbort,
    /// One setting of one tuner (`tuner_settings`), sent on the release of its
    /// slider; the server applies and keeps it.
    TunerSetting { slot: u8, setting: sdr_remote_core::tuner_settings::TunerSetting, value: f32 },
    SpeOperate,
    SpeTune,
    SpeAntenna,
    SpeInput,
    SpePower,
    SpeBandUp,
    SpeBandDown,
    SpeOff,
    SpePowerOn,
    SpeDriveDown,
    SpeDriveUp,
    Rf2kOperate(bool),
    Rf2kTune,
    Rf2kAnt1,
    Rf2kAnt2,
    Rf2kAnt3,
    Rf2kAnt4,
    Rf2kAntExt,
    Rf2kErrorReset,
    Rf2kClose,
    Rf2kDriveUp,
    Rf2kDriveDown,
    Rf2kTunerMode(u8),     // 0=MANUAL, 1=AUTO
    Rf2kTunerBypass(bool),
    Rf2kTunerReset,
    Rf2kTunerStore,
    Rf2kTunerLUp,
    Rf2kTunerLDown,
    Rf2kTunerCUp,
    Rf2kTunerCDown,
    Rf2kTunerK,
    // RF2K-S debug
    Rf2kSetHighPower(bool),
    Rf2kSetTuner6m(bool),
    Rf2kSetBandGap(bool),
    Rf2kFrqDelayUp,
    Rf2kFrqDelayDown,
    Rf2kAutotuneThresholdUp,
    Rf2kAutotuneThresholdDown,
    Rf2kDacAlcUp,
    Rf2kDacAlcDown,
    Rf2kZeroFRAM,
    Rf2kSetDriveConfig(sdr_remote_core::rf2k_drive::DriveChange),
    // Yaesu FT-991A
    SetYaesuVolume(f32),
    /// May a client modulate more than one transmitter at a time?
    ///
    /// Off by default. On, the same microphone fans out to every keyed Yaesu -
    /// between Thetis and a Yaesu that always happened, because those are separate
    /// encoding paths.
    SetMultiTx(bool),
    SetYaesuPtt(bool),
    SetYaesuFreq(u64),
    SetYaesuMode(u8),
    /// Slot-0 EX write: (key, value). The key is a STRING because its shape is
    /// the radio's, not the slot's - a menu number on an FT-991A, a six-digit
    /// address on an FTX-1. It travels as text either way; typing it as `u16`
    /// here is what made an FTX-1 in slot 1 unwritable (2026-08-20).
    SetYaesuMenu(String, String),
    // Dual-radio slot 1: mirror of the slot-0
    // Yaesu commands, routed to radio 1 (Yaesu2*-controls / FrequencyYaesu2).
    SetYaesu2Enable(bool),
    SetYaesu2Volume(f32),
    SetYaesu2Ptt(bool),
    SetYaesu2Freq(u64),
    SetYaesu2Mode(u8),
    SetYaesu2TxGain(f32),
    SetYaesu2EqBand(u8, f32),
    SetYaesu2EqBandParams(u8, crate::eq::EqBand),
    SetYaesu2EqEnabled(bool),
    /// FTX-1 EX-menu set: (address "p1p2p3", value). Travels as
    /// YaesuMemoryData2 with a "SETMENU:" prefix to the server.
    SetYaesu2Menu(String, String),
    // VRX1 (Virtual RX on RX1 IQ + VFO-A)
    SetVrxEnabled(bool),
    SetVrxMode(u8),    // 0=USB, 1=LSB
    SetVrxFrequency(u64),
    SetVrxVolume(f32), // local mix gain, 0.0..=2.0
    /// (vrx_id 0|1, filter_low_hz, filter_high_hz). Server quantises to
    /// 62.5 Hz audio bins; client should pre-snap so visual = audio.
    SetVrxFilter(u8, i32, i32),
    /// (vrx_id 0|1, enabled, span_hz). When enabled, server emits
    /// SpectrumVrx1/SpectrumVrx2 packets containing a high-resolution
    /// extracted view centered on the VRX freq with the given span.
    /// span_hz=0 with enabled=true defaults to 24 kHz server-side.
    SetVrxHighResSpectrum(u8, bool, u32),
    /// Where the VRX spectrum window sits relative to the listening
    /// frequency, in Hz. The server cuts its window there instead of always
    /// centring, which is what lets VRX pan the way the main spectrum does.
    SetVrxSpectrumPan(u8, i32),
    // VRX2 (Virtual RX on RX2 IQ + VFO-B)
    SetVrx2Enabled(bool),
    SetVrx2Mode(u8),
    SetVrx2Frequency(u64),
    SetVrx2Volume(f32),
    // VRX wide / synchronous-AM UX
    /// VRX1 audio-rate mode: 0=NB, 1=WB, 2=Auto.
    SetVrxRateMode(u8),
    /// VRX2 audio-rate mode: 0=NB, 1=WB, 2=Auto; per-client per-VRX (VrxAudioRate2).
    SetVrxRateMode2(u8),
    /// (vrx_id 0|1, on): SAM auto-tune-to-carrier per VRX.
    SetVrxAutoTune(u8, bool),
    /// TX modulation filter band (low_hz, high_hz).
    /// Main-radio TX, not VRX. Server applies via tx_filter_band_ex.
    SetTxFilter(i32, i32),
    /// Typed Yaesu DSP/function control:
    /// (slot 0=radio1/1=radio2, control=YaesuCtrl as u8, value=toggle 0/1 or level).
    SetYaesuControl(u8, u8, u16),
    WriteYaesuMemories(String), // tab-separated text to write to radio
    WriteYaesu2Memories(String), // same for radio 2
    SetYaesuTxGain(f32),
    // Yaesu EQ: (channel, gain_db) - only the gain, from the phone's five sliders
    SetYaesuEqBand(u8, f32),
    // Yaesu EQ: (channel 0-19, kind, frequency, Q and gain)
    SetYaesuEqBandParams(u8, crate::eq::EqBand),
    SetYaesuEqEnabled(bool),
    // Client-side Yaesu TX chain per radio (just like the EQ): compressor-amount 0-100
    // and its own AGC toggle (separate from the Thetis AGC). Radio processing does not work over USB.
    SetYaesuCompressor(u8),
    SetYaesuTxAgc(bool),
    SetYaesu2Compressor(u8),
    SetYaesu2TxAgc(bool),
    // Compressor attack and release time constants in ms, per radio
    SetYaesuCompTiming(f32, f32),
    SetYaesu2CompTiming(f32, f32),
    // Thetis TUNE (ZZTU) with PA bypass
    ThetisTune(bool),
    // TX Monitor
    SetMonitor(bool),
    // DX-cluster spot stream opt-out (data-saving for metered links)
    SetDxSpotsEnabled(bool),
    /// Ask the server to stop/resume the extra full-DDC spectrum row.
    SetFullSpectrumEnabled(bool),
    /// Thetis-audio wideband opt-in (16 kHz Opus instead of 8 kHz default).
    /// Sends `ControlId::ThetisWidebandAudio` to the server and switches
    /// the local decoder/resampler path on receipt of WB-tagged audio
    /// packets.
    SetThetisWidebandAudio(bool),
    // RX1 audio subscription (default on; false = no RX1 audio, save bandwidth)
    SetRx1Enabled(bool),
    /// The operator is hearing a Yaesu rather than Thetis (Android only - the
    /// desktop shows everything at once and has no such switch). After a grace
    /// period the engine unsubscribes the Thetis audio and spectrum, because on
    /// a phone that is a stream you pay for and cannot hear. See
    /// `crate::thetis_streams`.
    SetYaesuIsListeningRadio(bool),
    // RX2 / VFO-B
    SetRx2Enabled(bool),
    /// The live buffer view is on screen (build 5): the next heartbeats ask the
    /// server for it (`Capabilities::BUFFER_VIEW`). Sent again while it stays
    /// drawn; when it stops, the ask lapses by itself (`BUFFER_VIEW_ASK_FOR`).
    WantBufferView,
    SetVfoSync(bool),
    SetFrequencyRx2(u64),
    SetModeRx2(u8),
    SetRx2Volume(f32),       // local RX2 playback volume
    EnableRx2Spectrum(bool),
    SetRx2SpectrumZoom(f32),
    SetRx2SpectrumPan(f32),
    // UltraBeam RCU-06
    UbRetract,
    UbSetFrequency(u16, u8),  // khz, direction
    UbReadElements,
    UbModifyElement(u8, u16),  // index (0-5), length_mm
    // Rotor
    RotorGoTo(u16),    // angle_x10
    RotorStop,
    RotorCw,
    RotorCcw,
    // CW keying
    /// One key edge from the paddle reader, as the keyer made it: down or
    /// up, how long the state it ends lasted, and whether it starts a run.
    /// The engine numbers it and sends it with the edges before it.
    CwEdge { down: bool, prev_len_ms: u16, run_start: bool },
    /// Which transmitter the key goes to: 0 Thetis, 1 Yaesu slot 0, 2 slot 1.
    SetCwTarget(u8),
    /// The "Start Thetis automatically" option (thetis_autostart). The engine
    /// decides and sends the power-on itself - one rule for both front ends.
    SetThetisAutostart(bool),
    /// How long the server holds the transmitter after the last key-up, ms.
    SetCwHang(u16),
    // Audio recording
    StartRecording { rx1: bool, rx2: bool, yaesu: bool, yaesu2: bool, vrx1: bool, vrx2: bool, path: String },
    StopRecording,
    /// Play the ticked recordings, together.
    ///
    /// Comparing two takes one after the other means holding the first in your
    /// head while the second plays, and memory for audio quality is about two
    /// seconds long. Together there is nothing to hold. Exactly two go left and
    /// right, which makes them trivial to tell apart; one plays to both ears
    /// and more than two are mixed.
    PlayRecording { paths: Vec<String> },
    /// The roger beep: one set of settings, a tick per channel.
    SetRogerBeep(crate::roger::RogerBeep),
    StopPlayback,
    // Server management
    ServerReboot,
    ServerShutdown,
    // S-meter source selection (matches Thetis Multimeter Sig/Avg/MaxBin choice).
    // Value: 0=Sig, 1=Avg, 2=MaxBin. Applies to both RX1 and RX2.
    SetSmeterSource(u8),
}

/// A request for the server's log clears what an earlier report fetched, with
/// or without a server: after a Disconnect there is no address, and the old
/// log would otherwise pass as this report's.
#[cfg(test)]
mod server_report_tests {
    #[test]
    fn asking_for_the_server_s_log_clears_the_old_one_even_without_a_server() {
        let engine = sdr_remote_core::source_text::production_code(include_str!("engine.rs"));
        let arm = &engine[engine.find("Command::RequestServerReport => {").expect("the arm")..];
        let addr = arm.find("if let Some(ref addr) = server_addr").expect("the address gate");
        for what in [
            "state.server_report = None;",
            "state.server_report_failed = None;",
            "server_report.forget();",
        ] {
            let at = arm.find(what).unwrap_or(usize::MAX);
            assert!(at < addr, "{what} before, not inside, the address gate");
        }
        // And another server drops what the last one sent, before it is taken.
        let connect = &engine[engine.find("Command::Connect(addr, pw) => {").expect("the connect arm")..];
        let other = connect.find("server_report_from.as_deref().is_some_and(|from| from != addr)").expect("another server");
        let taken = connect.find("server_addr = Some(addr);").expect("the address taken");
        assert!(other < taken, "dropped before the new address is taken");
        // And what it drops: all four, between the test and the new address.
        let block = &connect[other..taken];
        for what in [
            "state.server_report = None;",
            "state.server_report_failed = None;",
            "server_report.forget();",
            "server_report_from = None;",
        ] {
            assert!(block.contains(what), "another server drops {what}");
        }
        // The parts come in, and the wait ends, in the one place that knows how.
        for what in ["server_report.ask(Instant::now());", "server_report.take(part, parts, bytes, Instant::now())", "server_report.overdue(Instant::now())"] {
            assert_eq!(engine.matches(what).count(), 1, "{what}");
        }
        // The order to write a list only after the list was sent.
        for (list, order) in [("PacketType::YaesuMemoryData, &tab_text", "ControlId::YaesuWriteMemories, 0"), ("PacketType::YaesuMemoryData2, &tab_text", "ControlId::Yaesu2WriteMemories, 0")] {
            let from = engine.find(list).expect(list);
            let arm = &engine[from..];
            let sent = arm.find("send_tx!(&packet").expect("sent");
            let ordered = arm.find(order).expect(order);
            let refused = arm.find("None => warn!").expect("refused");
            assert!(sent < ordered && ordered < refused, "{order} inside the arm that sent the list");
            assert_eq!(engine.matches(order).count(), 1, "{order}");
        }
    }
}
