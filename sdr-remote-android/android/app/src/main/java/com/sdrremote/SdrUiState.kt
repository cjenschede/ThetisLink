// SPDX-License-Identifier: GPL-2.0-or-later

package com.sdrremote

data class DxSpotInfo(
    val callsign: String,
    val frequencyHz: Long,
    val mode: String,
    val spotter: String,
    val comment: String,
    val ageSeconds: Int,
    val expirySeconds: Int,
)

data class SdrUiState(
    val initError: String? = null,
    val connected: Boolean = false,
    // The transport the engine runs on, as the screen shows it ("QUIC" or
    // "QUIC via relay", Route::label); empty until the first state.
    val route: String = "",
    // Goes up on every new session on this link; the ViewModel lets go of a held
    // PTT on that edge.
    val sessionGeneration: ULong = 0u,
    val pttDenied: Boolean = false,
    // What blocks the station and what helps, one line each - decided and
    // worded in Rust (sdr_remote_logic::station_notice); the screens draw them.
    val stationNotices: List<String> = emptyList(),
    // Whether Connect may be offered (station_notice::can_offer_connect).
    val canConnect: Boolean = true,
    val audioError: Boolean = false,
    val authRejected: Boolean = false,
    val totpRequired: Boolean = false,
    // Pre-rendered connect-status text from Rust i18n.rs
    val connectStatusHeadline: String = "",
    val connectStatusAction: String = "",
    val connectStatusIsError: Boolean = false,
    val connectStatusIsAwaitingTotp: Boolean = false,
    /** The server is not running this app's build. Tells only; refuses nothing. */
    val serverBuildDiffers: Boolean = false,
    /** What the server calls itself; empty when it agrees or was too old to say. */
    val serverBuild: String = "",
    /** The measurement file being written; null when measuring is off. */
    val measurementFile: String? = null,
    val relayOnly: Boolean = false,
    val forceTcp: Boolean = false,
    val viaRelay: Boolean = false,
    // The connection name (build 139), from Rust; empty while there is no session.
    // The letters in two parts: plain, and the red R of a gone relay session.
    val pathShortPlain: String = "",
    val pathShortRed: String = "",
    val pathName: String = "",
    val pathHint: String = "",
    val pathCoupling: Boolean = false,
    val rttMs: Int = 0,
    val jitterMs: Float = 0f,
    val bufferDepth: Int = 0,
    val rxPackets: Long = 0,
    /// Everything of the two Yaesu radios, in a class of its own: together with the rest the
    /// constructor Kotlin generates for the defaults passed 255 argument slots, the limit of
    /// the JVM and of dex, and the app was refused at start (see the guard in the Rust tests).
    val yaesu: YaesuUiState = YaesuUiState(),
    val vrx1AudioPackets: Long = 0,
    val vrx1JitterMs: Float = 0f,
    val vrx1BufferDepth: Int = 0,
    val vrx2AudioPackets: Long = 0,
    val vrx2JitterMs: Float = 0f,
    val vrx2BufferDepth: Int = 0,
    val lossPercent: Int = 0,
    val downKbps: Int = 0,
    val upKbps: Int = 0,
    val dxSpotsEnabled: Boolean = true,
    /// Whether the server has a DX cluster at all. True until it says
    /// otherwise, which is also what an older server implies.
    val dxClusterAvailable: Boolean = true,
    val captureLevel: Float = 0f,
    val micInputClip: Boolean = false,
    val playbackLevel: Float = 0f,
    val frequencyHz: Long = 0,
    val frequencyRx2Hz: Long = 0,
    val mode: Int = 0,
    val smeter: Float = -200f,
    val powerOn: Boolean = false,
    val txProfile: Int = 0,
    val nrLevel: Int = 0,
    // What the NR button says and where a press goes, from the engine: the
    // steps of the radio software.
    val nrText: String = "NR",
    val nrNext: Int = 1,
    val anfOn: Boolean = false,
    val nbLevel: Int = 0,
    val diversityEnabled: Boolean = false,
    val diversityPhase: Float = 0f,
    val diversityGainRx1: Float = 1f,
    val diversityGainRx2: Float = 1f,
    val diversityRef: Int = 0,
    val diversitySource: Int = 0,
    val diversityAutonullResult: Int = 0,
    val driveLevel: Int = 0,
    val rxAfGain: Int = 0,
    val rxVolumeSynced: Boolean = false,
    val agcEnabled: Boolean = false,
    val otherTx: Boolean = false,
    val radioTransmits: Boolean = false,
    /** The Thetis meter carries watts now (the engine's `smeter_tx`): the meter's scale, not the PTT (build 169). */
    val meterTx: Boolean = false,
    /** The spectrum's automatic reference pauses now (the engine's `auto_ref_paused`, build 176). */
    val autoRefPaused: Boolean = false,
    val transmitting: Boolean = false,
    /** `transmitting` with the radio software as its target, not a Yaesu. */
    val thetisTransmitting: Boolean = false,
    val filterLowHz: Int = 0,
    val filterHighHz: Int = 0,
    val thetisConfigured: Boolean = true,
    val thetisStarting: Boolean = false,
    /** What the radio software behind the server takes (the bridge's
     *  `radio_takes_*`, from one source with the desktop); false greys it out. */
    val radioTakesPower: Boolean = true,
    val radioTakesShutdown: Boolean = true,
    val radioTakesThetisAutostart: Boolean = true,
    val radioTakesDiversity: Boolean = true,
    /** The radio software's name ("hpsdr" or "Thetis"), from the bridge: one
     *  source with the desktop. */
    val radioSoftwareName: String = "Thetis",
    /// The Thetis TUNE button, from the bridge's machine (2.13.3 build 4):
    /// what it shows, the PA going to standby first, and whether it can be pressed.
    val thetisTuneShown: Boolean = false,
    val thetisTuneWaiting: Boolean = false,
    val thetisTuneCanPress: Boolean = false,
    /// Server explicitly reports Thetis is not running on the server PC.
    /// Drives the Thetis-autostart option on the Radio screen.
    val thetisNotRunning: Boolean = false,
    val txProfileNames: List<String> = emptyList(),
    // Spectrum (extracted view)
    val spectrumBins: List<UByte> = emptyList(),
    val spectrumCenterHz: Long = 0,
    val spectrumSpanHz: Long = 0,
    val spectrumRefLevel: Int = 0,
    val spectrumDbPerUnit: Int = 1,
    val spectrumSequence: Int = 0,
    // Full DDC spectrum (for waterfall)
    val fullSpectrumBins: List<UByte> = emptyList(),
    val fullSpectrumCenterHz: Long = 0,
    val fullSpectrumSpanHz: Long = 0,
    val fullSpectrumSequence: Int = 0,
    // External equipment
    val amplitecConnected: Boolean = false,
    val amplitecSwitchA: Int = 0,
    val amplitecSwitchB: Int = 0,
    val amplitecBOnAir: Boolean = false,
    /** Whose PTT shows "Tune": 0 Thetis, 1 Yaesu 1, 2 Yaesu 2, null none. */
    val tunePtt: Int? = null,
    /** Where the StockCorner's Tune key goes (`tune_key_at` in the shared logic). */
    val tuneKeySdr: Boolean = false,
    val tuneKeyYaesu1: Boolean = false,
    val tuneKeyYaesu2: Boolean = false,
    val amplitecLabels: String = "",
    // Tuner
    val tunerConnected: Boolean = false,
    val tunerState: Int = 0,
    val tunerCanTune: Boolean = false,
    // Every tuner's live yellow wire and five settings (the server's tuner packet).
    val tunersLive: List<uniffi.sdr_remote.BridgeTunerLive> = emptyList(),
    // SPE Expert
    val speConnected: Boolean = false,
    val speState: Int = 0,
    val speBand: Int = 0,
    val spePtt: Boolean = false,
    val spePowerW: Int = 0,
    val speHeldPowerW: Int = 0,
    val speSwrX10: Int = 0,
    val speTemp: Int = 0,
    val speWarning: Int = 0,
    val speAlarm: Int = 0,
    val spePowerLevel: Int = 0,
    val speAntenna: Int = 0,
    val speInput: Int = 0,
    val speVoltageX10: Int = 0,
    val speCurrentX10: Int = 0,
    val speAtuBypassed: Boolean = false,
    val speAvailable: Boolean = false,
    val speActive: Boolean = false,
    // RF2K-S Amplifier
    val rf2kConnected: Boolean = false,
    val rf2kOperate: Boolean = false,
    val rf2kBand: Int = 0,
    val rf2kFrequencyKhz: Int = 0,
    val rf2kTemperatureX10: Int = 0,
    val rf2kVoltageX10: Int = 0,
    val rf2kCurrentX10: Int = 0,
    val rf2kForwardW: Int = 0,
    val rf2kHeldPowerW: Int = 0,
    val rf2kReflectedW: Int = 0,
    val rf2kSwrX100: Int = 100,
    val rf2kMaxForwardW: Int = 0,
    val rf2kMaxReflectedW: Int = 0,
    val rf2kMaxSwrX100: Int = 100,
    val rf2kErrorState: Int = 0,
    val rf2kErrorText: String = "",
    val rf2kAntennaType: Int = 0,
    val rf2kAntennaNumber: Int = 1,
    val rf2kTunerMode: Int = 0,
    val rf2kTunerSetup: String = "",
    val rf2kTunerLNh: Int = 0,
    val rf2kTunerCPf: Int = 0,
    val rf2kDriveW: Int = 0,
    val rf2kModulation: String = "",
    val rf2kMaxPowerW: Int = 0,
    val rf2kDeviceName: String = "",
    val rf2kAvailable: Boolean = false,
    val rf2kActive: Boolean = false,
    val playbackLevelYaesu: Float = 0f,
    // The server reports: drive power went up while a PA is unreachable.
    val paDriveWarning: Boolean = false,
    val playbackLevelYaesu2: Float = 0f,
    /** Yaesu radio chosen in the UI: 0 = radio 1, 1 = radio 2 (Android works one at a time). */
    val selectedRadio: Int = 0,
    // UltraBeam RCU-06
    val ubConnected: Boolean = false,
    val ubFrequencyKhz: Int = 0,
    val ubBand: Int = 0,
    val ubDirection: Int = 0,
    val ubOffState: Boolean = true,
    val ubMotorsMoving: Int = 0,
    val ubMotorCompletion: Int = 0,
    val ubFwMajor: Int = 0,
    val ubFwMinor: Int = 0,
    val ubAvailable: Boolean = false,
    val ubElementsMm: List<Int> = listOf(0, 0, 0, 0, 0, 0),
    // Rotor
    val rotorConnected: Boolean = false,
    val rotorAngleX10: Int = 0,
    val rotorRotating: Boolean = false,
    val rotorTargetX10: Int = 0,
    val rotorAvailable: Boolean = false,
    // DX Cluster spots
    val dxSpots: List<DxSpotInfo> = emptyList(),
)

/// The two Yaesu radios as the screen shows them; a part of [SdrUiState].
data class YaesuUiState(
    val yaesuAudioPackets: Long = 0,
    val yaesuJitterMs: Float = 0f,
    val yaesuBufferDepth: Int = 0,
    val yaesu2AudioPackets: Long = 0,
    val yaesu2JitterMs: Float = 0f,
    val yaesu2BufferDepth: Int = 0,
    /// How each Yaesu slot is named: "Yaesu 1: FTX1" once the server has said
    /// what it is, plain "Yaesu 1" until then. Composed by the shared rule on
    /// the Rust side, so this screen never invents a model name.
    val yaesuLabel: String = "Yaesu 1",
    val yaesu2Label: String = "Yaesu 2",
    /// TX level of the Yaesu chain. The Thetis capture level is a different
    /// meter and reads silence while a Yaesu is keyed.
    val yaesuMicLevel: Float = 0f,
    // Yaesu FT-991A
    val yaesuConnected: Boolean = false,
    val yaesuFreqA: Long = 0,
    val yaesuFreqB: Long = 0,
    val yaesuMode: Int = 0,
    val yaesuSmeter: Int = 0,
    val yaesuTxActive: Boolean = false,
    /** This radio is held by another client - from the server's ownership table. */
    val yaesuHeldByOther: Boolean = false,
    val yaesu2HeldByOther: Boolean = false,
    val yaesuPowerOn: Boolean = false,
    val yaesuAfGain: Int = 0,
    val yaesuTxPower: Int = 0,
    val yaesuSquelch: Int = 0,
    val yaesuRfGain: Int = 0,
    val yaesuMicGain: Int = 0,
    val yaesuVfoSelect: Int = 0,
    val yaesuMemoryChannel: Int = 0,
    val yaesuSplit: Boolean = false,
    val yaesuScan: Boolean = false,
    val yaesuMemoryData: String = "",
    /// EX/menu values, separate from the memory list. They used to share one
    /// field with a "MENU:" prefix to tell them apart; since the server pushes
    /// both on connect they arrive together and one hid the other.
    val yaesuMenuData: String = "",
    val yaesu2MenuData: String = "",
    val yaesuModel: Int = 0, // 0=991A, 1=FTX-1
    val yaesuTunerState: Int = 0, // internal ATU: 0=off, 1=on, 2=tuning
    val yaesuHiSwr: Boolean = false, // the radio reports high SWR during TX (clears itself)
    val yaesuTxPowerMax: Int = 0, // max TX power on the current band (EX max-power; 0=unknown)
    // DSP/function feature state, radio 1 (typed control channel)
    val yaesuFeatureToggles: UInt = 0u,
    val yaesuFeatureLevels: List<Int> = emptyList(),
    val yaesuFeatureFreqs: List<Int> = emptyList(),
    // Radio 2 (yaesu2): Android shows one radio at a time; selectedRadio picks which.
    val yaesu2Connected: Boolean = false,
    val yaesu2Model: Int = 1,
    val yaesu2TunerState: Int = 0,
    val yaesu2HiSwr: Boolean = false,
    val yaesu2FreqA: Long = 0,
    val yaesu2FreqB: Long = 0,
    val yaesu2Mode: Int = 0,
    val yaesu2Smeter: Int = 0,
    val yaesu2TxActive: Boolean = false,
    val yaesu2PowerOn: Boolean = false,
    val yaesu2AfGain: Int = 0,
    val yaesu2TxPower: Int = 0,
    val yaesu2TxPowerMax: Int = 0, // max TX power on the current band (EX max-power; 0=unknown)
    val yaesu2Squelch: Int = 0,
    val yaesu2RfGain: Int = 0,
    val yaesu2MicGain: Int = 0,
    val yaesu2VfoSelect: Int = 0,
    val yaesu2MemoryChannel: Int = 0,
    val yaesu2Split: Boolean = false,
    val yaesu2Scan: Boolean = false,
    val yaesu2MemoryData: String = "",
    val yaesu2FeatureToggles: UInt = 0u,
    val yaesu2FeatureLevels: List<Int> = emptyList(),
    val yaesu2FeatureFreqs: List<Int> = emptyList(),
)
