// SPDX-License-Identifier: GPL-2.0-or-later

/// Sentinel for "no S-meter sample yet"; well below S0 (-127 dBm) so the
/// widget clamps the needle to the bottom of the arc without ever looking
/// like a real reading.
pub const SMETER_NO_DATA_DBM: f32 = -200.0;

/// A spectrum's range when nobody has set one, on every spectrum screen of
/// both clients, and whether its reference follows the noise floor (build
/// 171, 2026-10-11: auto reference on, range 70 dB).
/// The phone's own copies in `MainScreen.kt` are held to these by a test.
pub const SPECTRUM_RANGE_DEFAULT_DB: f32 = 70.0;
pub const SPECTRUM_AUTO_REF_DEFAULT: bool = true;

/// How long after transmitting a spectrum waits before its automatic
/// reference measures again - long enough for the frames of the change-over
/// to have passed (build 171; since build 176 the engine's `AutoRefHold`, for
/// both clients).
pub const AUTO_REF_AFTER_TX_MS: u64 = 500;

/// How long the meter's peak needle holds a reading.
pub const SMETER_PEAK_HOLD_S: f32 = 2.0;

/// One step of the Thetis meter's peak needle: the new peak, and whether its
/// hold time starts again. It follows only a signal (dBm). While the meter
/// carries watts (`in_tx`: `smeter_tx` or `other_tx`) the needle is cleared:
/// a held 50 W was drawn as +50 dBm and stood at the end of the scale for two
/// seconds after every release. The phone's
/// `SmeterBar` has the same rule in Kotlin, with the same hold time - two
/// languages, so two places; a test of the app reads its hold time against
/// `SMETER_PEAK_HOLD_S`.
pub fn smeter_peak_step(peak: f32, held_s: f32, value: f32, in_tx: bool) -> (f32, bool) {
    if in_tx {
        (SMETER_NO_DATA_DBM, true)
    } else if value >= peak || held_s > SMETER_PEAK_HOLD_S {
        (value, true)
    } else {
        (peak, false)
    }
}

/// `smeter_peak_step` on a needle kept as its peak and the moment its hold began: the form the
/// desktop's meters of RX1, RX2 and the VRX channels step in, once per reading.
pub fn smeter_peak_hold(peak: &mut f32, since: &mut std::time::Instant, value: f32, in_tx: bool) {
    let (stepped, restart) = smeter_peak_step(*peak, since.elapsed().as_secs_f32(), value, in_tx);
    *peak = stepped;
    if restart {
        *since = std::time::Instant::now();
    }
}

/// A DX cluster spot for client-side display.
#[derive(Clone, Debug)]
pub struct DxSpotInfo {
    pub callsign: String,
    pub frequency_hz: u64,
    pub mode: String,
    pub spotter: String,
    pub comment: String,
    pub age_seconds: u16,
    /// Total spot lifetime in seconds (from server config)
    pub expiry_seconds: u16,
    /// When this spot was last received (for client-side expiry)
    pub received: std::time::Instant,
}

/// RGBA color for a DX spot mode string.
pub fn mode_color_rgba(mode: &str, alpha: u8) -> [u8; 4] {
    match mode {
        "CW" => [255, 255, 0, alpha],       // yellow
        "SSB" => [0, 255, 0, alpha],        // green
        "FT8" | "FT4" | "DIGI" => [0, 255, 255, alpha], // cyan
        _ => [255, 255, 255, alpha],        // white
    }
}

/// High-level connect-status that the engine reports to the UI.
///
/// Distinguishes intermediate states (no error) from terminal errors. The UI
/// renders different controls per variant: `AwaitingTotp` shows the 2FA input,
/// `Failed(err)` shows the error message via the i18n helper.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConnectStatus {
    /// Not currently attempting connect (initial / idle / after disconnect).
    Disconnected,
    /// Connection attempt in progress (sent first heartbeat, awaiting auth challenge or response).
    Connecting,
    /// Server has sent `AUTH_TOTP_REQUIRED`; client is awaiting user TOTP code.
    /// This is NOT an error: it is an expected step in the 2FA flow.
    AwaitingTotp,
    /// Fully connected and authenticated; receiving heartbeat acks and state pushes.
    Connected,
    /// Connect attempt failed. See `ConnectError` for the specific cause.
    Failed(ConnectError),
}

/// Specific reason a connect attempt failed.
///
/// All variants are `Clone` so the enum can live inside `RadioState`
/// (which is broadcast via `tokio::sync::watch` and must be clone-able).
/// `std::io::Error` is NOT stored directly because it is not `Clone`;
/// instead we keep the `io::ErrorKind` (which is `Copy`) plus a stringified
/// `Display` of the original error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConnectError {
    /// DNS resolution failed for the server hostname.
    DnsResolutionFailed {
        host: String,
        io_kind: std::io::ErrorKind,
        message: String,
    },
    /// No UDP response on the ThetisLink server port within the timeout window.
    /// Causes: server not running, firewall blocking UDP, wrong IP/port.
    NoUdpResponse {
        addr: String,
        timeout_secs: u32,
    },
    /// The remote endpoint replied but the bytes are not a valid ThetisLink
    /// protocol frame (something else listens on the port, or the handshake
    /// is mangled).
    MalformedResponse {
        addr: String,
        detail: String,
    },
    /// Server rejected the password before the TOTP step. Distinguished from
    /// `WrongTotp` by which phase the auth-state-machine was in when the
    /// reject arrived.
    WrongPassword,
    /// Server rejected the TOTP code after a successful password step.
    WrongTotp,
    /// The server's proof that it knows the password did not verify: this is
    /// not the server the password belongs to, or something sits in between.
    /// The client does not connect.
    ServerUnverified,
    /// The server accepted us without any proof that it knows the password: a
    /// server from before the mutual check. The client does not connect to one;
    /// the cure is to update the server.
    ServerProvesNothing,
    /// Server protocol VERSION does not match client VERSION. The UI
    /// chooses the wording (client-too-old vs server-too-old) based on
    /// whether `server_version > client_version` or vice versa.
    ProtocolVersionMismatch {
        server_version: u8,
        client_version: u8,
    },
    /// Client is connected and authenticated, but the server itself cannot
    /// reach Thetis (the TCI WebSocket to Thetis is down). Primarily driven
    /// by an explicit server-side hint in the state-push; audio absence
    /// alone is NOT used because it would false-positive on a quiet band.
    TciUnreachable {
        server_addr: String,
        server_reported_detail: Option<String>,
        /// Server-side process-state hint: is Thetis.exe currently running on
        /// the server PC? `None` for old servers that don't advertise this
        /// (THETIS_RUNNING bit gated by REPORTS_STATE_FLAGS capability).
        /// `Some(true)` → "Thetis runs but TCI is down, check TCI settings".
        /// `Some(false)` → "Thetis is not running, press Start on Thetis tab".
        thetis_process_running: Option<bool>,
    },
    /// Any other failure (unhandled I/O error, etc.). Carries a Display
    /// message for the log; UI shows a generic "connection failed" plus
    /// the detail in small text.
    Other {
        message: String,
    },
}

impl ConnectStatus {
    /// True only when the server explicitly reports that Thetis.exe is not
    /// running on the server PC. An old server that advertises no process
    /// state (`None`) reads as false - "we don't know" must never be treated
    /// as "not running", because clients act on this by launching Thetis.
    ///
    /// Shared by the desktop client and the Android bridge so both platforms
    /// gate their Thetis-autostart on exactly the same condition.
    pub fn thetis_reported_not_running(&self) -> bool {
        matches!(
            self,
            ConnectStatus::Failed(ConnectError::TciUnreachable {
                thetis_process_running: Some(false),
                ..
            })
        )
    }
}

/// Read-only radio state, broadcast from engine to UI via tokio::sync::watch.
#[derive(Clone, Debug)]
pub struct RadioState {
    // Connection
    pub connected: bool,
    /// The transport this engine runs on - chosen at its start, for its life
    /// (UDP, the relay, or QUIC). On the connect screens, so a switch that was
    /// set but not yet applied (it needs a restart) cannot pass for the route
    /// in use (it happened in the field).
    pub route: crate::measure::Route,
    /// The last refusal from the server, and what is still standing because
    /// of it. Two loose booleans before; see `ptt_denial` for why one of them
    /// could be wiped by an unrelated transmitter and why the other could not
    /// be seen at all by an interface that samples.
    pub ptt_denial: crate::ptt_denial::PttDenial,
    pub audio_error: bool,
    /// The chosen microphone that was not found, by its name: no other one is
    /// opened, and the desktop refuses to transmit until it is back (build 188).
    pub mic_missing: Option<String>,
    /// High-level connect-status with optional error detail. Replaces the
    /// older `auth_rejected` / `totp_required` booleans (which are kept
    /// for backwards-compatibility during migration but should not be
    /// used in new UI code).
    pub connect_status: ConnectStatus,

    // Stats
    pub rtt_ms: u16,
    pub jitter_ms: f32,
    pub buffer_depth: u32,
    pub rx_packets: u64,
    pub yaesu_audio_packets: u64,
    pub yaesu_jitter_ms: f32,
    pub yaesu_buffer_depth: u32,
    pub yaesu2_audio_packets: u64,
    pub yaesu2_jitter_ms: f32,
    pub yaesu2_buffer_depth: u32,
    pub vrx1_audio_packets: u64,
    pub vrx1_jitter_ms: f32,
    pub vrx1_buffer_depth: u32,
    pub vrx2_audio_packets: u64,
    pub vrx2_jitter_ms: f32,
    pub vrx2_buffer_depth: u32,
    pub loss_percent: u8,
    /// Incoming UDP bandwidth over the last ~500 ms window (Kbit/s).
    /// Counts all bytes received on the socket; no breakdown per stream-type.
    pub down_kbps: u32,
    /// Outgoing UDP bandwidth over the last ~500 ms window (Kbit/s).
    /// Counts all bytes sent (audio TX + control + heartbeat).
    pub up_kbps: u32,
    /// Per-`PacketType` byte-counter: kbps over the last ~5 s window,
    /// sorted by decreasing value. Filled by the engine, read
    /// by the Server-tab UI as expand-detail under Down. Empty vec =
    /// no data available yet.
    pub bw_breakdown: Vec<(u8, u32)>,

    // Audio levels
    pub capture_level: f32,
    pub playback_level: f32,
    pub playback_level_bin_r: f32,
    pub playback_level_rx2: f32,
    pub playback_level_yaesu: f32,
    pub playback_level_yaesu2: f32,
    pub playback_level_vrx1: f32,
    pub playback_level_vrx2: f32,
    pub yaesu_mic_level: f32,
    /// The microphone as each radio gets it; 0 for one this client does not transmit on.
    pub yaesu_mic_levels: [f32; 2],
    /// The microphone reached full scale before any processing, in the last
    /// 1.5 s of transmitting: it clips before ThetisLink (the level set in the
    /// operating system is too high). Thetis and both Yaesu radios.
    pub mic_input_clip: bool,

    // Radio
    pub frequency_hz: u64,
    pub mode: u8,
    /// RX1 S-meter: dBm during RX, watts during TX (disambiguated by
    /// `other_tx` plus client-local PTT). `SMETER_NO_DATA_DBM` (-200.0) when
    /// no sample has arrived yet, which the widget clamps to S0.
    pub smeter: f32,
    /// RX1 S-meter Sig source (peak-hold WDSP RXA_S_PK), dBm. Only populated
    /// when the client has subscribed via SmeterSources bit 0; otherwise
    /// stays at the no-data sentinel.
    pub smeter_sig: f32,
    /// RX1 S-meter MaxBin source (single highest FFT bin), dBm. SmeterSources bit 2.
    pub smeter_peakbin: f32,

    // Thetis controls
    pub power_on: bool,
    pub tx_profile: u8,
    pub nr_level: u8,
    pub anf_on: bool,
    pub drive_level: u8,
    pub rx_af_gain: u8,
    /// Whether `rx_af_gain` is what the server said, or still the default of
    /// a link that has not said it: 0 % is a volume, not "not yet". No RX1
    /// volume goes out before it is true, and a screen follows the value only
    /// once it is.
    pub rx_volume_synced: bool,
    pub agc_enabled: bool,
    /// Which build the server runs, judged against this client's.
    ///
    /// Lives here rather than in a front end so both screens can read the same
    /// answer: a rule written in `client/src/ui/` is a rule Android does not
    /// have. It carries no instruction - nothing refuses to work over it.
    pub server_build: sdr_remote_core::protocol::PeerBuild,
    /// The server takes the fine spectrum view
    /// (`Capabilities::FINE_SPECTRUM_VIEW`, build 76): the engine sends the fine
    /// pan and VRX width only then, and the screens draw with the pan as this
    /// server receives it. False until its first ack says so.
    pub server_fine_spectrum_view: bool,
    /// The server reads the AGC gain as signed dB
    /// (`Capabilities::SIGNED_AGC_GAIN`, build 5): only then does the client
    /// go below 0 dB (`sdr_remote_core::agc_gain_floor`). False until its
    /// first ack says so.
    pub server_signed_agc_gain: bool,
    /// The server sends the live buffer view (`Capabilities::BUFFER_VIEW`,
    /// build 5). False until its first ack says so: without it the view says
    /// "no data", which is not the same as an empty buffer.
    pub server_buffer_view: bool,
    /// The last interval of the transmitting chain's buffers 2 and 3 (the
    /// packet names its chain), and a count that moves with every packet so a
    /// screen sampling the state can tell a new one from the same one.
    pub buffer_view: Option<sdr_remote_core::protocol::BufferViewPacket>,
    pub buffer_view_seq: u32,
    /// The receive buffer on the server of the radio software's stream, the
    /// stream the receive lines are of: its highest fill of the last interval
    /// in ms (build 17), and a count that moves with every packet. `None`
    /// until a server sends one (an older one never does).
    pub rx_buffer_view_ms: Option<u16>,
    pub rx_buffer_view_seq: u32,
    /// Buffer 1: what waits in the microphone's ring and the frame accumulator,
    /// in ms (`None`: the backend cannot say).
    pub capture_backlog_ms: Option<u32>,
    /// The playback ring the receive audio waits in, in ms.
    pub playback_ring_ms: u32,
    /// The measurement file being written, when measurement mode is on
    /// (`crate::measure`). Not a session matter: measuring goes
    /// on across sessions, so `forget_session` leaves it alone.
    pub measurement_file: Option<String>,
    /// "Relay only" as last switched (build 137, `Command::SetRelayOnly`). Not
    /// a session matter: it holds for the engine's life.
    pub relay_only: bool,
    /// "Force TCP" as last switched (build 146, `Command::SetForceTcp`). The
    /// same kind of switch as `relay_only`, for the engine's life.
    pub force_tcp: bool,
    /// The way the traffic takes now (build 139, the connection names):
    /// `None` while there is no session. Set by the engine from the route layer
    /// (with a relay) or from the server's address (without one).
    pub path: Option<sdr_remote_core::path::PathKind>,
    /// The relay sees no UDP from this client: signed in over wss, but no
    /// `udp-seen` within `udp_blocked::UDP_SEEN_WAIT` (build 137). Shown as a
    /// station notice.
    pub udp_blocked: bool,
    pub other_tx: bool,
    /// The server closed transmitting until it is restarted: a task there that
    /// keeps a transmitter from hanging stopped (`Flags::SERVER_CLOSED`). A held
    /// key has already let go; both screens say why and what cures it. Cleared
    /// in `forget_session` - a restarted server is open again.
    ///
    /// `pub(crate)`, like `engine_dead`: only the `station_notice` block makes a
    /// screen rule of them (the engine reads one back before setting it). A
    /// screen cannot build its own rule on them - that is a compile error, not a
    /// count (build 59 had four such rules).
    pub(crate) server_tx_closed: bool,
    /// The server says: the Amplitec position is receive-only and Thetis cannot
    /// refuse transmitting by itself (`ServerStateFlags::RX_ONLY_UNGUARDED`,
    /// build 215). `pub(crate)` for the same reason as `server_tx_closed`: only
    /// `station_notice` makes a screen rule of it. Cleared in `forget_session`.
    pub(crate) rx_only_unguarded: bool,
    /// The engine thread stopped (`engine_stopped`): nothing this client sends
    /// reaches a server any more, and only restarting the app helps. NOT
    /// cleared by `forget_session` - a dead thread does not come back.
    pub(crate) engine_dead: bool,
    /// The server says a transmitter is on: the PTT flag on the S-meter
    /// packets, ten times a second. True for a microphone transmission and,
    /// since the server keys MOX for a CW run, for CW too. It also goes up
    /// for a Yaesu the server keyed (the flag is one bit for the station),
    /// which is why nothing reads it without a second condition of its own.
    pub server_tx: bool,
    /// The radio software is on the air, whoever keyed it (`Flags::RADIO_ON_AIR`):
    /// our PTT, a local over on it, or a TUNE. What the loss figure needs;
    /// always false from a server older than build 14.
    pub radio_on_air: bool,
    /// The Thetis meter carries watts now (`ptt_button::meter_shows_tx`);
    /// what every meter that draws `smeter` chooses its scale on (build 169).
    pub smeter_tx: bool,
    /// The power of a Tune of the radio software on that meter.
    pub tune_meter: crate::tune_meter::TuneMeter,
    /// Our own Thetis transmission is still going on as far as the screens
    /// know (`MeterWindow::open`): what the spectrum's transmit settings and
    /// the mode buttons wait for (build 172).
    pub tx_window_open: bool,
    /// The spectra's automatic reference pauses now (`AutoRefHold`): a
    /// transmission is on, or just ended (build 176).
    pub auto_ref_paused: bool,
    pub recording: bool,
    pub playing: bool,
    /// The recordings the last Start made, as (source name, file path).
    ///
    /// A list and not one path. Recording two sources at once wrote two files
    /// correctly and then offered a Play button bound to whichever was created
    /// last, so an operator recording both radios could only ever hear the
    /// second one and reasonably concluded the first had not been recorded
    /// (2026-08-13). The file was there the whole time; there was no way to
    /// ask for it.
    pub last_recorded: Vec<(String, String)>,
    pub thetis_swr_x100: u16,
    pub filter_low_hz: i32,
    pub filter_high_hz: i32,
    /// True unless a modern server explicitly reports that Thetis/TCI is disabled.
    pub thetis_configured: bool,
    /// The server has a radio configured in this slot - powered on or not. From
    /// the `YaesuPresence` packet, which every client gets. Cleared with the link,
    /// so a server without that radio does not inherit it from the previous one.
    pub yaesu_configured: bool,
    pub yaesu2_configured: bool,
    /// The server's operator has set the radios' USB receive levels by the
    /// installation guide: the receive correction is then the small one
    /// (`yaesu_rx_correction` in the engine). From the `YaesuPresence` packet;
    /// an old server says nothing and reads as not tuned. Cleared with the link,
    /// like `yaesu_configured`: it is a fact about that server.
    pub yaesu_rx_levels_tuned: bool,
    /// The server applies each radio's receive gain itself (build 18): the
    /// client adds no correction of its own. From the same packet; an old
    /// server reads as not. Cleared with the link: a fact about that server.
    pub yaesu_rx_gain_on_server: bool,
    /// The server's list of radios is known for this session: set by the
    /// presence packet, cleared with the link. Until then a transmit choice is
    /// not redirected to another radio (`ble_ptt::effective_target`).
    pub radios_known: bool,
    /// True unless a modern server explicitly reports the radio has a single
    /// receiver (SINGLE_RECEIVER flag). Default true = normal 2-RX radio, so
    /// old servers and the default config keep RX2/VRX2 visible.
    pub rx2_present: bool,
    /// The server's radio software is hpsdr-rs, not Thetis
    /// (`ServerStateFlags::RADIO_IS_HPSDR_RS`): what hpsdr-rs does not take is
    /// greyed out (the name comes from the field below). Cleared in
    /// `forget_session`, so a next server with Thetis shows Thetis again.
    pub radio_is_hpsdr_rs: bool,
    /// The radio software the screens name (build 19): the last one seen while
    /// the server's TCI link was up, in this session. Not the live flag above,
    /// which the server clears when the link goes: then every screen said
    /// "Thetis" exactly when someone looked because something was not
    /// connected. Cleared in `forget_session`, like the flag. Also what the
    /// autostart line and the long hold of Power ask `radio_software::takes`
    /// with, so their grey agrees with the name.
    pub radio_name_is_hpsdr_rs: bool,
    pub thetis_starting: bool,
    /// The server raised the alarm: the drive went up while a PA may be
    /// amplifying out of reach. Stays on until the server can reach it again.
    pub pa_drive_warning: bool,
    /// The beep that goes with it, and only while the drive is actually up:
    /// putting it back stops the sound and leaves the notice on screen.
    pub pa_drive_alarm: bool,
    pub mon_on: bool,
    pub tx_profile_names: Vec<String>,

    // DX-cluster spot stream: toggle for metered-link data-saving
    pub dx_spots_enabled: bool,
    /// Whether the server has a DX cluster at all (callsign set and switched
    /// on). `true` until a server says otherwise, which is also what an older
    /// server that cannot say means. A client with this `false` hides the spot
    /// toggle rather than offering a subscription that can never deliver.
    pub dx_cluster_available: bool,
    /// Goes up by one on every successful authentication.
    ///
    /// A COUNTER and not a flag, because the thing it replaces was a flank:
    /// "connected went false" only exists at an instant, it reaches the UI
    /// through a watch channel that keeps just the latest value, and the UI
    /// reads that once a frame. A short interruption therefore never happened
    /// as far as the UI was concerned - and the work that hangs off it, the
    /// VRX and Yaesu re-subscriptions, was simply skipped. A number that
    /// differs from the one you last acted on cannot be missed however slowly
    /// you look (2026-08-16).
    pub session_generation: u64,
    /// When the session of `session_generation` began. A change made here since then belongs to
    /// it, also when a front-end sees the new number only after it sent that change
    /// (`held_fields::kept_in_new_session`).
    pub session_started_at: Option<std::time::Instant>,
    /// What the SERVER says this client is subscribed to, from the heartbeat.
    ///
    /// Not a wish and not a command: the other side's answer, put here so both
    /// the engine and the UI can hold it against their own. `None` against a
    /// server that predates the field - which is not the same as "nothing".
    pub server_subs: Option<sdr_remote_core::protocol::SubscriptionMask>,
    /// Whether the server still sends the full-DDC spectrum row next to the
    /// extracted view. Off = the RX waterfall is built from the view alone,
    /// like VRX, at roughly half the spectrum bandwidth per receiver.
    pub full_spectrum_enabled: bool,

    /// RX1 audio subscription (default ON). False = client wants no RX1 audio
    /// (e.g. VRX-only use, saving bandwidth).
    pub rx1_enabled: bool,

    // RX2 / VFO-B
    pub rx2_enabled: bool,
    /// RX2 spectrum subscription, SEPARATE from `rx2_enabled` (audio).
    pub rx2_spectrum_enabled: bool,
    pub vfo_sync: bool,
    pub frequency_rx2_hz: u64,
    pub mode_rx2: u8,
    /// RX2 S-meter, dBm (RX-only: RX2 never transmits).
    pub smeter_rx2: f32,
    /// RX2 Sig source (SmeterSources bit 4), dBm.
    pub smeter_rx2_sig: f32,
    /// RX2 MaxBin source (SmeterSources bit 6), dBm.
    pub smeter_rx2_peakbin: f32,
    pub rx2_af_gain: u8,
    pub rx2_nr_level: u8,
    pub rx2_anf_on: bool,
    pub rx2_agc_mode: u8,
    pub rx2_agc_gain: i16,
    pub rx2_sql_enable: bool,
    pub rx2_sql_level: u8,
    pub rx2_nb_level: u8, // 0=off, 1=NB1, 2=NB2
    pub rx2_binaural: bool,
    pub rx2_apf_enable: bool,
    pub rx2_vfo_lock: bool,
    pub filter_rx2_low_hz: i32,
    pub filter_rx2_high_hz: i32,

    // RX2 Spectrum
    pub rx2_spectrum_bins: Vec<u16>,
    pub rx2_spectrum_center_hz: u32,
    pub rx2_spectrum_span_hz: u32,
    pub rx2_spectrum_ref_level: i8,
    pub rx2_spectrum_db_per_unit: u8,
    pub rx2_spectrum_sequence: u16,
    pub rx2_full_spectrum_bins: Vec<u16>,
    pub rx2_full_spectrum_center_hz: u32,
    pub rx2_full_spectrum_span_hz: u32,
    pub rx2_full_spectrum_sequence: u16,

    // Spectrum (extracted view for spectrum line)
    pub spectrum_bins: Vec<u16>,
    pub spectrum_center_hz: u32,
    pub spectrum_span_hz: u32,
    pub spectrum_ref_level: i8,
    pub spectrum_db_per_unit: u8,
    pub spectrum_sequence: u16,

    // Full DDC spectrum (for waterfall history; covers entire DDC bandwidth)
    pub full_spectrum_bins: Vec<u16>,
    pub full_spectrum_center_hz: u32,
    pub full_spectrum_span_hz: u32,
    pub full_spectrum_sequence: u16,

    // High-res VRX extracted spectrum (server-side per-VRX window).
    // Populated only when client enables it via SetVrxHighResSpectrum.
    // Empty bins → fall back to full_spectrum on the client side.
    pub vrx1_extracted_bins: Vec<u16>,
    pub vrx1_extracted_center_hz: u32,
    pub vrx1_extracted_span_hz: u32,
    pub vrx1_extracted_sequence: u16,
    pub vrx2_extracted_bins: Vec<u16>,
    pub vrx2_extracted_center_hz: u32,
    pub vrx2_extracted_span_hz: u32,
    pub vrx2_extracted_sequence: u16,

    // SAM auto-tune follow frequency. Latest carrier
    // frequency the server is following while auto-tune is on; 0 = no update.
    // The UI applies it to the VRX VFO display when it changes.
    pub vrx1_autotune_freq_hz: u64,
    pub vrx2_autotune_freq_hz: u64,

    // TX modulation filter band. Pushed by the
    // server when Thetis reports it; `tx_filter_supported` gates the client UI.
    pub tx_filter_low_hz: i32,
    pub tx_filter_high_hz: i32,
    pub tx_filter_supported: bool,

    // External equipment: Amplitec 6/2 antenna switch
    pub amplitec_available: bool,  // true once any Amplitec device-status packet is received
    pub amplitec_connected: bool,
    pub amplitec_switch_a: u8,  // 0=unknown, 1-6
    pub amplitec_switch_b: u8,
    /// The Yaesu on port B transmits, as the server says: port B does not switch.
    pub amplitec_b_on_air: bool,
    pub amplitec_labels: String,  // comma-separated: "a1,a2,...,a6,b1,...,b6" (empty = not received)
    /// Amplitec power-cap table per Amplitec-A position (index 0 = A-1).
    /// 0 = no cap. Server pushes on connect and on change.
    pub amplitec_power_max_w: [u16; 6],
    /// TX-block per position. `true` = RX-only.
    pub amplitec_power_tx_blocked: [bool; 6],
    /// True once the server has pushed an AmplitecPowerTable packet.
    /// Used by the client UI to defer initializing
    /// the edit-state until we have the real values.
    pub amplitec_power_loaded: bool,

    // JC-4s antenna tuner
    pub tuner_available: bool,    // true once any tuner device-status packet is received
    pub tuner_connected: bool,  // Hardware connected
    /// Every tuner's live yellow wire and five settings (`tuner_settings`),
    /// from the server's tuner packet; empty from an older server.
    pub tuners_live: Vec<sdr_remote_core::tuner_settings::TunerLive>,
    pub tuner_state: u8,        // 0=Idle, 1=Tuning, 2=DoneOk, 3=Timeout, 4=Aborted
    pub tuner_can_tune: bool,   // Amplitec switch A on JC-4s position
    /// Port A's antenna has no StockCorner and no tune of B's is shown: the Tune key is grey
    /// (`TunerShows::a_no_tuner`; false from a server of before build 173).
    pub tuner_a_none: bool,
    /// The transmitter whose PTT shows "Tune" (0 Thetis, 1 Yaesu 1, 2 Yaesu 2): from the PTT that
    /// decided a tune until it is over (`TunerShows::tune_ptt`).
    pub tune_ptt: Option<u8>,
    /// Where the Tune key goes (`TunerShows::tune_at`, `tune_key_at`); none from a server of before
    /// build 195.
    pub tune_at: Option<sdr_remote_core::protocol::TuneAt>,

    // SPE Expert 1.3K-FA power amplifier
    pub spe_connected: bool,
    pub spe_state: u8,        // 0=Off, 1=Standby, 2=Operate
    pub spe_band: u8,         // band code
    pub spe_ptt: bool,
    pub spe_power_w: u16,
    /// That power as the screens say it.
    pub spe_held_power_w: u16,
    pub spe_swr_x10: u16,
    pub spe_temp: u8,
    pub spe_warning: u8,
    pub spe_alarm: u8,
    pub spe_power_level: u8,  // 0=L, 1=M, 2=H
    pub spe_antenna: u8,
    pub spe_input: u8,
    pub spe_voltage_x10: u16,
    pub spe_current_x10: u16,
    pub spe_atu_bypassed: bool,
    pub spe_available: bool,    // true once any SPE status packet received
    pub spe_active: bool,       // true if SPE is the active PA for drive control

    // RF2K-S power amplifier
    pub rf2k_connected: bool,
    pub rf2k_operate: bool,
    pub rf2k_band: u8,
    pub rf2k_frequency_khz: u16,
    pub rf2k_temperature_x10: u16,
    pub rf2k_voltage_x10: u16,
    pub rf2k_current_x10: u16,
    pub rf2k_forward_w: u16,
    /// That power as the screens say it.
    pub rf2k_held_power_w: u16,
    pub rf2k_reflected_w: u16,
    pub rf2k_swr_x100: u16,
    pub rf2k_max_forward_w: u16,
    pub rf2k_max_reflected_w: u16,
    pub rf2k_max_swr_x100: u16,
    pub rf2k_error_state: u8,
    pub rf2k_error_text: String,
    pub rf2k_antenna_type: u8,
    pub rf2k_antenna_number: u8,
    pub rf2k_tuner_mode: u8,
    pub rf2k_tuner_setup: String,
    pub rf2k_tuner_l_nh: u16,
    pub rf2k_tuner_c_pf: u16,
    pub rf2k_tuner_freq_khz: u16,
    pub rf2k_segment_size_khz: u16,
    pub rf2k_drive_w: u16,
    pub rf2k_modulation: String,
    pub rf2k_max_power_w: u16,
    pub rf2k_device_name: String,
    pub rf2k_available: bool,
    pub rf2k_active: bool,      // true if RF2K is the active PA for drive control
    // RF2K-S debug
    pub rf2k_debug_available: bool,
    pub rf2k_bias_pct_x10: u16,
    pub rf2k_psu_source: u8,
    pub rf2k_uptime_s: u32,
    pub rf2k_tx_time_s: u32,
    pub rf2k_error_count: u16,
    pub rf2k_error_history: Vec<(String, String)>,
    pub rf2k_storage_bank: u16,
    pub rf2k_hw_revision: String,
    pub rf2k_frq_delay: u16,
    pub rf2k_autotune_threshold_x10: u16,
    pub rf2k_dac_alc: u16,
    pub rf2k_high_power: bool,
    pub rf2k_tuner_6m: bool,
    pub rf2k_band_gap_allowed: bool,
    pub rf2k_controller_version: u16,
    /// SSB, AM, CONT (`sdr_remote_core::rf2k_drive`).
    pub rf2k_drive_config: sdr_remote_core::rf2k_drive::DriveTable,

    // UltraBeam RCU-06
    pub ub_connected: bool,
    pub ub_frequency_khz: u16,
    pub ub_band: u8,
    pub ub_direction: u8,
    pub ub_off_state: bool,
    pub ub_motors_moving: u8,
    pub ub_motor_completion: u16,
    pub ub_fw_major: u8,
    pub ub_fw_minor: u8,
    pub ub_available: bool,
    pub ub_elements_mm: [u16; 6],
    pub ub_operation: u8,
    pub ub_freq_min_mhz: u16,
    pub ub_freq_max_mhz: u16,
    // DX Cluster spots
    pub dx_spots: Vec<DxSpotInfo>,

    // EA7HG Visual Rotor
    pub rotor_connected: bool,
    pub rotor_angle_x10: u16,
    pub rotor_rotating: bool,
    pub rotor_target_x10: u16,
    pub rotor_available: bool,

    // Yaesu FT-991A
    pub yaesu_connected: bool,
    pub yaesu_freq_a: u64,
    pub yaesu_freq_b: u64,
    pub yaesu_mode: u8,
    pub yaesu_smeter: u16,
    /// Radio 1's PO meter while ThetisLink keys it (0-255 of its scale, 0 = none).
    pub yaesu_po: u8,
    pub yaesu_tx_active: bool,
    pub yaesu_power_on: bool,
    pub yaesu_af_gain: u8,
    pub yaesu_tx_power: u8,
    /// Max TX power (watts) for the current band.
    /// 0 = old server/unknown -> client falls back to 100 for the slider range.
    pub yaesu_tx_power_max: u8,
    /// What the server is still reading from this radio (`YAESU_LOADING_*`).
    pub yaesu_loading: u8,
    /// Whether the state of RX2 and of each Yaesu came in this session: the server sends them only
    /// to who asks, and until then the fields hold the last session's or their start values.
    pub rx2_heard: bool,
    pub yaesu_heard: bool,
    pub yaesu2_heard: bool,
    /// Whether the server said both edges of RX1's filter in this session. Until then they are the
    /// last session's, to show but not to set anything from.
    pub rx1_filter_heard: bool,
    pub yaesu_squelch: u8,
    pub yaesu_rf_gain: u8,
    pub yaesu_mic_gain: u8,
    pub yaesu_split: bool,
    pub yaesu_scan: bool,
    /// Internal ATU state: 0=off, 1=on, 2=tuning-in-progress.
    pub yaesu_tuner_state: u8,
    /// Radio reports a high SWR while transmitting. Self-clearing: the radio
    /// drops the flag as soon as the match is good again.
    pub yaesu_hi_swr: bool,
    /// Yaesu DSP/function toggles bitfield: bit N =
    /// `YaesuCtrl` N on/off. Fed by YaesuFeaturePacket. Phase A1: RfAtt(0), BreakIn(1).
    pub yaesu_feature_toggles: u32,
    /// Yaesu multi-state/level values, indexed by `YaesuCtrl`: Agc(6), PreAmp(7).
    pub yaesu_feature_levels: [u8; 16],
    /// Frequency values: [0]=Contour, [1]=APF, [2]=Notch.
    pub yaesu_feature_freqs: [u16; 4],
    pub yaesu_vfo_select: u8,  // 0=VFO, 1=Memory, 2=MemTune
    pub yaesu_memory_channel: u16,
    pub yaesu_memory_data: Option<String>,
    /// EX/menu values, SEPARATE from the memory list above. They used to share one
    /// field, distinguished by a "MENU:" prefix. That worked only as long as the
    /// two never arrived close together - since both are pushed on connect they do,
    /// and the second silently replaced the first before the UI ever saw it.
    pub yaesu_menu_data: Option<String>,
    /// The server's own problem-report attachment, once every numbered part has
    /// arrived. `None` while nothing has been asked for, or while a transfer is
    /// still running.
    pub server_report: Option<String>,
    /// How a transfer ended when it did not end with a report: the parts that
    /// arrived and the parts expected. Shown to the operator rather than
    /// swallowed - a report missing its middle must not be attachable.
    pub server_report_failed: Option<(u16, u16)>,
    // Dual-radio slot 1: mirror of the slot-0
    // Yaesu fields above. `*_model` = wire-code from RadioInfo (0=991A,
    // 1=FTX1) for panel naming. yaesu2_connected becomes true once a
    // YaesuState2 packet arrives → the UI then shows the 2nd panel.
    pub yaesu_model: u8,
    pub yaesu2_model: u8,
    /// Why an absent radio is absent, when the server can name it - the
    /// `PORT_TROUBLE_*` wire codes from the presence push. 0 when the radio is
    /// there or the server has nothing to say. The UI turns a non-zero code
    /// into words next to the radio selector; the most common one is "the COM
    /// port is held by another control program".
    pub yaesu_port_trouble: u8,
    pub yaesu2_port_trouble: u8,
    pub yaesu2_connected: bool,
    pub yaesu2_freq_a: u64,
    pub yaesu2_freq_b: u64,
    pub yaesu2_mode: u8,
    pub yaesu2_smeter: u16,
    /// Radio 2's PO meter, as `yaesu_po`.
    pub yaesu2_po: u8,
    pub yaesu2_tx_active: bool,
    /// Slot 0 is held by a different client - from the server's ownership
    /// table, not from the radio. See `held_by_other` in the protocol.
    pub yaesu_held_by_other: bool,
    /// Slot 1, same.
    pub yaesu2_held_by_other: bool,
    pub yaesu2_power_on: bool,
    pub yaesu2_af_gain: u8,
    pub yaesu2_tx_power: u8,
    pub yaesu2_tx_power_max: u8,
    pub yaesu2_loading: u8,
    pub yaesu2_squelch: u8,
    pub yaesu2_rf_gain: u8,
    pub yaesu2_mic_gain: u8,
    pub yaesu2_split: bool,
    pub yaesu2_scan: bool,
    pub yaesu2_tuner_state: u8,
    pub yaesu2_hi_swr: bool,
    pub yaesu2_feature_toggles: u32,
    pub yaesu2_feature_levels: [u8; 16],
    pub yaesu2_feature_freqs: [u16; 4],
    pub yaesu2_vfo_select: u8,
    pub yaesu2_memory_channel: u16,
    pub yaesu2_memory_data: Option<String>, // tab-separated memory-dump radio 2
    pub yaesu2_menu_data: Option<String>,   // EX/menu values radio 2, own field (see slot 0)
    // New TCI controls (v2.10.3.13)
    pub agc_mode: u8,       // 0=off, 1=long, 2=slow, 3=med, 4=fast, 5=custom
    pub agc_gain: i16,      // dB, `AGC_GAIN_DB`
    pub rit_enable: bool,
    pub rit_offset: i16,    // Hz
    pub xit_enable: bool,
    pub xit_offset: i16,    // Hz
    pub sql_enable: bool,
    pub sql_level: u8,      // 0-160
    pub nb_enable: bool,
    pub nb_level: u8,  // 0=off, 1=NB1, 2=NB2
    pub agc_auto_rx1: bool,
    pub agc_auto_rx2: bool,
    pub cw_keyer_speed: u8, // WPM
    pub vfo_lock: bool,
    pub binaural: bool,
    pub apf_enable: bool,
    pub mute: bool,
    pub rx_mute: bool,
    pub nf_enable: bool,
    pub rx2_nf_enable: bool,
    pub rx_balance: i8,
    pub tune_drive: u8,     // 0-100
    /// Thetis is tuning, as the server says (2.13.3 build 1): the TUNE button
    /// shows this and not its own last press.
    pub thetis_tune: bool,
    /// This server has said whether Thetis tunes (2.13.3 build 3). A server
    /// from before 2.13.3 never does; the button then keeps its own press,
    /// or it would fall back to "off" and every press would send "on".
    pub thetis_tune_known: bool,
    pub mon_volume: i8,     // dB, typically -40..0

    pub auth_rejected: bool,
    pub totp_required: bool,
    pub diversity_enabled: bool,
    pub diversity_ref: u8,
    pub diversity_source: u8,
    pub diversity_gain_rx1: u16,
    pub diversity_gain_rx2: u16,
    pub diversity_gain_multi: u16, // multi × 100 (range 100..1000 = 1.00..10.00)
    pub diversity_phase: u16, // encoded: phase*100 + 18000

    pub ddc_sample_rate_rx1: u16, // kHz (e.g. 192, 384, 1536)
    pub ddc_sample_rate_rx2: u16, // kHz
    /// The DDC centre the server says, whole kHz (`DdcCentreRx1/2`, build 231);
    /// 0 until it has.
    pub ddc_centre_rx1_khz: u16,
    pub ddc_centre_rx2_khz: u16,
    pub diversity_autonull_result: u16, // 0=not done, >0 = improvement*10+32000
}

impl Default for RadioState {
    fn default() -> Self {
        Self {
            connected: false,
            route: crate::measure::Route::default(),
            ptt_denial: crate::ptt_denial::PttDenial::default(),
            audio_error: false,
            mic_missing: None,
            connect_status: ConnectStatus::Disconnected,
            rtt_ms: 0,
            jitter_ms: 0.0,
            buffer_depth: 0,
            rx_packets: 0,
            yaesu_audio_packets: 0,
            yaesu_jitter_ms: 0.0,
            yaesu_buffer_depth: 0,
            yaesu2_audio_packets: 0,
            yaesu2_jitter_ms: 0.0,
            yaesu2_buffer_depth: 0,
            vrx1_audio_packets: 0,
            vrx1_jitter_ms: 0.0,
            vrx1_buffer_depth: 0,
            vrx2_audio_packets: 0,
            vrx2_jitter_ms: 0.0,
            vrx2_buffer_depth: 0,
            loss_percent: 0,
            down_kbps: 0,
            up_kbps: 0,
            bw_breakdown: Vec::new(),
            capture_level: 0.0,
            playback_level: 0.0,
            playback_level_bin_r: 0.0,
            playback_level_rx2: 0.0,
            playback_level_yaesu: 0.0,
            playback_level_yaesu2: 0.0,
            playback_level_vrx1: 0.0,
            playback_level_vrx2: 0.0,
            yaesu_mic_level: 0.0,
            yaesu_mic_levels: [0.0; 2],
            mic_input_clip: false,
            frequency_hz: 0,
            mode: 0,
            smeter: SMETER_NO_DATA_DBM,
            smeter_sig: SMETER_NO_DATA_DBM,
            smeter_peakbin: SMETER_NO_DATA_DBM,
            power_on: false,
            tx_profile: 0,
            nr_level: 0,
            anf_on: false,
            drive_level: 0,
            rx_af_gain: 0,
            rx_volume_synced: false,
            agc_enabled: false,
            server_build: sdr_remote_core::protocol::PeerBuild::Unknown,
            server_fine_spectrum_view: false,
            server_signed_agc_gain: false,
            server_buffer_view: false,
            buffer_view: None,
            buffer_view_seq: 0,
            rx_buffer_view_ms: None,
            rx_buffer_view_seq: 0,
            capture_backlog_ms: None,
            playback_ring_ms: 0,
            measurement_file: None,
            relay_only: false,
            force_tcp: false,
            path: None,
            udp_blocked: false,
            other_tx: false,
            server_tx_closed: false,
            rx_only_unguarded: false,
            engine_dead: false,
            server_tx: false,
            radio_on_air: false,
            smeter_tx: false,
            tune_meter: Default::default(),
            tx_window_open: false,
            auto_ref_paused: false,
            recording: false,
            playing: false,
            last_recorded: Vec::new(),
            thetis_swr_x100: 100,
            filter_low_hz: 0,
            filter_high_hz: 0,
            thetis_configured: true,
            yaesu_configured: false,
            yaesu2_configured: false,
            yaesu_rx_levels_tuned: false,
            yaesu_rx_gain_on_server: false,
            radios_known: false,
            rx2_present: true,
            radio_is_hpsdr_rs: false,
            radio_name_is_hpsdr_rs: false,
            thetis_starting: false,
            pa_drive_warning: false,
            pa_drive_alarm: false,
            mon_on: false,
            tx_profile_names: Vec::new(),
            dx_spots_enabled: true,
            dx_cluster_available: true,
            session_generation: 0,
            session_started_at: None,
            server_subs: None,
            full_spectrum_enabled: true,
            rx1_enabled: true,
            rx2_enabled: false,
            rx2_spectrum_enabled: false,
            vfo_sync: false,
            frequency_rx2_hz: 0,
            mode_rx2: 0,
            smeter_rx2: SMETER_NO_DATA_DBM,
            smeter_rx2_sig: SMETER_NO_DATA_DBM,
            smeter_rx2_peakbin: SMETER_NO_DATA_DBM,
            rx2_af_gain: 0,
            rx2_nr_level: 0,
            rx2_anf_on: false,
            rx2_agc_mode: 3,
            rx2_agc_gain: 80,
            rx2_sql_enable: false,
            rx2_sql_level: 0,
            rx2_nb_level: 0,
            rx2_binaural: false,
            rx2_apf_enable: false,
            rx2_vfo_lock: false,
            filter_rx2_low_hz: 0,
            filter_rx2_high_hz: 0,
            rx2_spectrum_bins: Vec::new(),
            rx2_spectrum_center_hz: 0,
            rx2_spectrum_span_hz: 0,
            rx2_spectrum_ref_level: 0,
            rx2_spectrum_db_per_unit: 1,
            rx2_spectrum_sequence: 0,
            rx2_full_spectrum_bins: Vec::new(),
            rx2_full_spectrum_center_hz: 0,
            rx2_full_spectrum_span_hz: 0,
            rx2_full_spectrum_sequence: 0,
            spectrum_bins: Vec::new(),
            spectrum_center_hz: 0,
            spectrum_span_hz: 0,
            spectrum_ref_level: 0,
            spectrum_db_per_unit: 1,
            spectrum_sequence: 0,
            full_spectrum_bins: Vec::new(),
            full_spectrum_center_hz: 0,
            full_spectrum_span_hz: 0,
            full_spectrum_sequence: 0,
            vrx1_extracted_bins: Vec::new(),
            vrx1_extracted_center_hz: 0,
            vrx1_extracted_span_hz: 0,
            vrx1_extracted_sequence: 0,
            vrx2_extracted_bins: Vec::new(),
            vrx2_extracted_center_hz: 0,
            vrx2_extracted_span_hz: 0,
            vrx2_extracted_sequence: 0,
            vrx1_autotune_freq_hz: 0,
            vrx2_autotune_freq_hz: 0,
            tx_filter_low_hz: 0,
            tx_filter_high_hz: 0,
            tx_filter_supported: false,
            amplitec_available: false,
            amplitec_connected: false,
            amplitec_switch_a: 0,
            amplitec_switch_b: 0,
            amplitec_b_on_air: false,
            amplitec_labels: String::new(),
            amplitec_power_max_w: [0; 6],
            amplitec_power_tx_blocked: [false; 6],
            amplitec_power_loaded: false,
            tuner_available: false,
            tuner_connected: false,
            tuners_live: Vec::new(),
            tuner_state: 0,
            tuner_can_tune: false,
            tuner_a_none: false,
            tune_ptt: None,
            tune_at: None,
            spe_connected: false,
            spe_state: 0,
            spe_band: 0,
            spe_ptt: false,
            spe_power_w: 0,
            spe_held_power_w: 0,
            spe_swr_x10: 10,
            spe_temp: 0,
            spe_warning: b'N',
            spe_alarm: b'N',
            spe_power_level: 0,
            spe_antenna: 0,
            spe_input: 0,
            spe_voltage_x10: 0,
            spe_current_x10: 0,
            spe_atu_bypassed: false,
            spe_available: false,
            spe_active: false,
            rf2k_connected: false,
            rf2k_operate: false,
            rf2k_band: 0,
            rf2k_frequency_khz: 0,
            rf2k_temperature_x10: 0,
            rf2k_voltage_x10: 0,
            rf2k_current_x10: 0,
            rf2k_forward_w: 0,
            rf2k_held_power_w: 0,
            rf2k_reflected_w: 0,
            rf2k_swr_x100: 100,
            rf2k_max_forward_w: 0,
            rf2k_max_reflected_w: 0,
            rf2k_max_swr_x100: 100,
            rf2k_error_state: 0,
            rf2k_error_text: String::new(),
            rf2k_antenna_type: 0,
            rf2k_antenna_number: 1,
            rf2k_tuner_mode: 0,
            rf2k_tuner_setup: String::new(),
            rf2k_tuner_l_nh: 0,
            rf2k_tuner_c_pf: 0,
            rf2k_tuner_freq_khz: 0,
            rf2k_segment_size_khz: 0,
            rf2k_drive_w: 0,
            rf2k_modulation: String::new(),
            rf2k_max_power_w: 0,
            rf2k_device_name: String::new(),
            rf2k_available: false,
            rf2k_active: false,
            rf2k_debug_available: false,
            rf2k_bias_pct_x10: 0,
            rf2k_psu_source: 0,
            rf2k_uptime_s: 0,
            rf2k_tx_time_s: 0,
            rf2k_error_count: 0,
            rf2k_error_history: Vec::new(),
            rf2k_storage_bank: 0,
            rf2k_hw_revision: String::new(),
            rf2k_frq_delay: 0,
            rf2k_autotune_threshold_x10: 0,
            rf2k_dac_alc: 0,
            rf2k_high_power: false,
            rf2k_tuner_6m: false,
            rf2k_band_gap_allowed: false,
            rf2k_controller_version: 0,
            rf2k_drive_config: [[0; 11]; 3],
            ub_connected: false,
            ub_frequency_khz: 0,
            ub_band: 0,
            ub_direction: 0,
            ub_off_state: true,
            ub_motors_moving: 0,
            ub_motor_completion: 0,
            ub_fw_major: 0,
            ub_fw_minor: 0,
            ub_available: false,
            ub_elements_mm: [0; 6],
            ub_operation: 0,
            ub_freq_min_mhz: 0,
            ub_freq_max_mhz: 0,
            dx_spots: Vec::new(),
            rotor_connected: false,
            rotor_angle_x10: 0,
            rotor_rotating: false,
            rotor_target_x10: 0,
            rotor_available: false,
            yaesu_connected: false,
            yaesu_freq_a: 0,
            yaesu_freq_b: 0,
            yaesu_mode: 1,
            yaesu_smeter: 0,
            yaesu_po: 0,
            yaesu_tx_active: false,
            yaesu_power_on: false,
            yaesu_tx_power_max: 0,
            yaesu2_tx_power_max: 0,
            yaesu_loading: 0,
            rx2_heard: false,
            yaesu_heard: false,
            yaesu2_heard: false,
            rx1_filter_heard: false,
            yaesu2_loading: 0,
            yaesu_af_gain: 0,
            yaesu_tx_power: 0,
            yaesu_squelch: 0,
            yaesu_rf_gain: 0,
            yaesu_mic_gain: 0,
            yaesu_split: false,
            yaesu_scan: false,
            yaesu_tuner_state: 0,
            yaesu_hi_swr: false,
            yaesu_feature_toggles: 0,
            yaesu_feature_levels: [0u8; 16],
            yaesu_feature_freqs: [0u16; 4],
            yaesu_vfo_select: 0,
            yaesu_memory_channel: 0,
            yaesu_memory_data: None,
            yaesu_menu_data: None,
            server_report: None,
            server_report_failed: None,
            yaesu_model: 0,
            yaesu2_model: 1,
            yaesu_port_trouble: 0,
            yaesu2_port_trouble: 0,
            yaesu2_connected: false,
            yaesu2_freq_a: 0,
            yaesu2_freq_b: 0,
            yaesu2_mode: 1,
            yaesu2_smeter: 0,
            yaesu2_po: 0,
            yaesu2_tx_active: false,
            yaesu_held_by_other: false,
            yaesu2_held_by_other: false,
            yaesu2_power_on: false,
            yaesu2_af_gain: 0,
            yaesu2_tx_power: 0,
            yaesu2_squelch: 0,
            yaesu2_rf_gain: 0,
            yaesu2_mic_gain: 0,
            yaesu2_split: false,
            yaesu2_scan: false,
            yaesu2_tuner_state: 0,
            yaesu2_hi_swr: false,
            yaesu2_feature_toggles: 0,
            yaesu2_feature_levels: [0u8; 16],
            yaesu2_feature_freqs: [0u16; 4],
            yaesu2_vfo_select: 0,
            yaesu2_memory_channel: 0,
            yaesu2_memory_data: None,
            yaesu2_menu_data: None,
            agc_mode: 3, // med
            agc_gain: 80,
            rit_enable: false,
            rit_offset: 0,
            xit_enable: false,
            xit_offset: 0,
            sql_enable: false,
            sql_level: 0,
            nb_enable: false,
            nb_level: 0,
            agc_auto_rx1: false,
            agc_auto_rx2: false,
            cw_keyer_speed: 20,
            vfo_lock: false,
            binaural: false,
            apf_enable: false,
            mute: false,
            rx_mute: false,
            nf_enable: false,
            rx2_nf_enable: false,
            rx_balance: 0,
            tune_drive: 0,
            thetis_tune: false,
            thetis_tune_known: false,
            mon_volume: -40,
            auth_rejected: false,
            totp_required: false,
            diversity_enabled: false,
            diversity_ref: 1,
            diversity_source: 0,
            diversity_gain_rx1: 1500,
            diversity_gain_rx2: 1500,
            diversity_gain_multi: 100, // 1.00x default; updated on connect from Thetis caps
            diversity_phase: 18000,
            ddc_sample_rate_rx1: 0,
            ddc_sample_rate_rx2: 0,
            ddc_centre_rx1_khz: 0,
            ddc_centre_rx2_khz: 0,
            diversity_autonull_result: 0,
        }
    }
}

/// The S-meter source the operator chose (0 Sig, 1 Avg, 2 MaxBin) as the
/// per-receiver bitmap the server takes: one bit per receiver and source, the
/// same choice for RX1 (bits 0-2) and RX2 (bits 4-6). One table for the choice
/// and for the resend after a new session.
///
/// Every mask holds an RX1 bit, and that is load-bearing: only the three RX1
/// S-meter packets carry the flags (`take_smeter_flags`), so a mask without one
/// would leave `server_tx` and `radio_on_air` standing for the session.
pub fn smeter_source_mask(source: u8) -> u16 {
    match source {
        0 => 0x11, // Sig: bit 0 (RX1) + bit 4 (RX2)
        1 => 0x22, // Avg: bit 1 + bit 5 (default)
        2 => 0x44, // MaxBin: bit 2 + bit 6
        _ => 0x22,
    }
}

/// What of RX2 was taken over in this session. Its frequency and its mode come in packets of their
/// own, and only with both is there something to go on from (`RadioState::rx2_heard`). Its other
/// values come again many times a second, so one that is lost is there right after.
#[derive(Default)]
pub(crate) struct Rx2Said {
    pub frequency: bool,
    pub mode: bool,
}

impl Rx2Said {
    pub(crate) fn all(&self) -> bool {
        self.frequency && self.mode
    }
}

impl RadioState {
    /// Whether this server takes `id`: everything, except the fine spectrum
    /// view from a server that has not said it takes it. The engine's one
    /// gate and the replay ask here, so the two cannot disagree.
    pub fn server_takes(&self, id: sdr_remote_core::protocol::ControlId) -> bool {
        self.server_fine_spectrum_view || !sdr_remote_core::protocol::needs_fine_spectrum_view(id)
    }

    /// The flags of an S-meter packet, from whichever of the three kinds it is
    /// (`Smeter`, `SmeterSig`, `SmeterMaxBin`). One place, read by all three:
    /// a client subscribed to another source than the average gets no
    /// `Smeter` packet after an over, and a flag read only there stayed on.
    pub fn take_smeter_flags(&mut self, flags: sdr_remote_core::protocol::Flags) {
        self.other_tx = flags.held_by_other();
        self.server_tx = flags.ptt();
        self.radio_on_air = flags.radio_on_air();
    }

    /// An S-meter packet, of whichever kind: the meter, and its flags. Returns the reading.
    pub fn take_smeter(&mut self, packet: &sdr_remote_core::protocol::SmeterPacket) -> f32 {
        let mut reading = packet.level as f32 / 10.0;
        // With the server's PTT the packet carries watts.
        if !packet.flags.ptt() {
            reading = self.tune_meter.signal(0, reading);
        }
        self.smeter = self.tune_meter.reading(reading);
        self.take_smeter_flags(packet.flags);
        reading
    }

    /// An S-meter packet of RX2, of whichever kind. Returns the reading.
    pub fn take_smeter_rx2(&mut self, packet: &sdr_remote_core::protocol::SmeterPacket) -> f32 {
        let reading = packet.level as f32 / 10.0;
        // A reading from during a transmission does not stand in for one after it. Its own packet
        // says so since 2.14.4-dev build 88; the one of RX1, sent before it, also for an older server
        // and when this one came first.
        let tx = packet.flags.ptt() || self.server_tx;
        self.smeter_rx2 = if tx { reading } else { self.tune_meter.signal(1, reading) };
        self.smeter_rx2
    }

    /// One tick of the Thetis meter: what it shows and whether it is watts. The SWR belongs to the
    /// watts and goes with them, so the next transmission does not start with that of the last.
    pub fn step_meter(&mut self, own_tx: bool, now: std::time::Instant) {
        self.smeter_tx = self.tune_meter.step(own_tx, &mut self.smeter, now);
        if !self.smeter_tx {
            self.thetis_swr_x100 = 100;
        }
    }

    /// One tick of the amplifiers' power on the screens; one that is not there has none. `held` is the
    /// engine's, for the SPE and the RF2K-S: the state goes out every tick and carries the numbers only.
    pub fn hold_amplifier_power(&mut self, held: &mut [crate::held_power::HeldPower; 2], now: std::time::Instant) {
        let [spe, rf2k] = held;
        self.spe_held_power_w = spe.take(if self.spe_connected { self.spe_power_w } else { 0 }, now);
        self.rf2k_held_power_w = rf2k.take(if self.rf2k_connected { self.rf2k_forward_w } else { 0 }, now);
    }

    /// One tick of the microphone levels: that of a transmitter this client does not key is 0. Between
    /// two frames of one that it does key, the last measured stands.
    pub fn quiet_microphones(&mut self, thetis: bool, radios: [bool; 2]) {
        if !thetis {
            self.capture_level = 0.0;
        }
        for (level, on) in self.yaesu_mic_levels.iter_mut().zip(radios) {
            if !on {
                *level = 0.0;
            }
        }
        if radios == [false; 2] {
            self.yaesu_mic_level = 0.0;
        }
    }

    /// A frame of the radios was measured: the microphone's and the roger beep's level, each on the
    /// radios it goes to. The one meter for both radios is the microphone's while anyone hears it.
    pub fn take_radio_microphone(&mut self, to: crate::roger::RadiosOfFrame, voice: f32, beep: f32) {
        self.yaesu_mic_level = if to.voice.contains(&true) { voice } else { beep };
        self.yaesu_mic_levels = [0, 1].map(|slot| match (to.voice[slot], to.beep[slot]) {
            (true, _) => voice,
            (false, true) => beep,
            (false, false) => 0.0,
        });
    }

    /// Whether the radio software is on the air as far as the loss figure
    /// goes: our own PTT (`server_tx`, all an older server says) or anything
    /// else it reports (`radio_on_air`: a local over, a TUNE).
    pub fn radio_transmits(&self) -> bool {
        self.server_tx || self.radio_on_air
    }

    /// What a lost session must not leave behind.
    ///
    /// **The rule is not "everything a server told us".** That selects 304 of
    /// this struct's 313 fields, and blanking the frequency and the mode would
    /// only make the screen flicker for nothing. The rule is narrower, and it
    /// is the one worth writing down:
    ///
    /// > it came from the server, it is not refreshed within a second or two of
    /// > reconnecting, **and standing there stale it makes the screen lie or a
    /// > control unusable.**
    ///
    /// That last clause is what these have in common. Two of them were defects:
    ///
    /// - `yaesu_loading` left the PTT button reading LOADING **and locked**
    ///   over a connection that is gone (build 151);
    /// - `yaesu_held_by_other` left it orange, saying another station holds
    ///   this radio, **and disabled** - `popouts.rs` hands it straight to
    ///   `add_enabled` (build 161, the same shape one round later).
    ///
    /// Not in here, deliberately: `yaesu_model` / `yaesu2_model`, which the
    /// server also sets. They are a `u8` with no "unknown" value - 0 means
    /// FT-991A - so clearing them would state something false rather than
    /// nothing. What reads them is gated on `radios_known` and
    /// `yaesu_configured`, which this does clear.
    ///
    /// It lives next to the fields it clears, and not in the engine, for one
    /// reason: on 2026-09-20 two of the eight fields this cycle added
    /// (`yaesu_loading`, `yaesu2_loading`, build 136) were not in the engine's
    /// list, and nothing said so - the ratchet counts the *call sites* of
    /// `session_lost!()`, never the fields. A radio that was still loading when
    /// the link died left the button locked on "loading" over a connection that
    /// is gone, with `ptt_face` putting Loading above Refused. Whoever adds a
    /// field the server owns, adds it here, one screen below its declaration.
    ///
    /// The engine's `session_lost!()` calls this and then clears what is not a
    /// field of this struct: the transmit flags (locals of its loop) and the
    /// recent CW edges.
    pub fn forget_session(&mut self) -> SessionForgotten {
        // Every receiver's spectrum: a front-end takes the first of a new session whatever its
        // number, so one left here would come in as the new session's, published with its number
        // before any spectrum of it came.
        self.forget_spectra();
        // The RX1 volume is the next session's to say; until it does, no
        // screen follows it and the engine sends none.
        self.rx_volume_synced = false;
        self.ptt_denial.clear();
        self.server_tx = false;
        self.radio_on_air = false;
        self.smeter_tx = false;
        self.tune_meter.forget(&mut self.smeter);
        // The audio levels too: a bar that starts over in a new session would otherwise take
        // the last level of the old one as its first peak.
        (self.capture_level, self.playback_level) = (0.0, 0.0);
        // The power itself too: a status without its watts would start the next one on it.
        (self.spe_held_power_w, self.spe_power_w) = (0, 0);
        (self.rf2k_held_power_w, self.rf2k_forward_w) = (0, 0);
        self.tx_window_open = false;
        self.auto_ref_paused = false;
        self.yaesu_tx_active = false;
        self.yaesu2_tx_active = false;
        self.pa_drive_warning = false;
        self.pa_drive_alarm = false;
        self.yaesu_configured = false;
        self.yaesu2_configured = false;
        self.yaesu_rx_levels_tuned = false;
        self.yaesu_rx_gain_on_server = false;
        self.radios_known = false;
        self.yaesu_loading = 0;
        self.rx2_heard = false;
        self.yaesu_heard = false;
        self.yaesu2_heard = false;
        self.rx1_filter_heard = false;
        self.yaesu2_loading = 0;
        self.yaesu_held_by_other = false;
        self.yaesu2_held_by_other = false;
        self.other_tx = false;
        self.server_tx_closed = false;
        // Whether that server's Thetis tunes (2.13.3 build 1): the next server
        // says it again, and until then the button does not claim a carrier.
        self.thetis_tune = false;
        self.thetis_tune_known = false;
        // What the last server said about its antenna position (build 215).
        self.rx_only_unguarded = false;
        // Where the last server's DDCs stood (build 231): the next server, or
        // the same one after a restart, says it again.
        self.ddc_centre_rx1_khz = 0;
        self.ddc_centre_rx2_khz = 0;
        // The code step belongs to the session that is gone: without this a
        // Disconnect mid-typing left the flag standing, and the next Connect
        // sent no heartbeats for five seconds (measured).
        self.totp_required = false;
        // The way of a session is gone with it: the engine's tick
        // would clear it 20 ms later, but a dead engine has no tick, and two
        // screens kept naming the last way for good.
        self.path = None;
        // The next server may not be the one that just went away, and until it
        // has said so we know nothing about it. Re-learned on its first ack.
        self.server_build = sdr_remote_core::protocol::PeerBuild::Unknown;
        self.server_fine_spectrum_view = false;
        self.server_signed_agc_gain = false;
        // The buffers of the last server are not this one's.
        self.server_buffer_view = false;
        self.buffer_view = None;
        self.rx_buffer_view_ms = None;
        // Two more things the server says about itself, with an inverted
        // default (absent = it has one): a server that said "single receiver"
        // or "no cluster" left a false behind that only a server reporting
        // state flags could undo - a next one that does not never enters that
        // branch, and RX2 or the spots stayed hidden for the rest of the run.
        // Back to the default, like `radios_known` above.
        self.rx2_present = true;
        self.dx_cluster_available = true;
        // The TX profiles are the last radio software's: a place in its list
        // is another profile in the next one's (build 19).
        self.tx_profile_names.clear();
        self.tx_profile = 0;
        // Which radio software the next server has is its own to say.
        self.radio_is_hpsdr_rs = false;
        self.radio_name_is_hpsdr_rs = false;
        // The mirror of those two: what the server HAS. Each of these latches
        // on the first status packet of its device and nothing ever cleared
        // it, so after a station with a rotor the rotor panel stood against a
        // station without one - absence sends no packet. Back to
        // absent; the next station's first status packet sets it again. The
        // price is a blink of those panels after every session loss, the
        // same blink `radios_known` has.
        self.amplitec_available = false;
        self.tuner_available = false;
        self.spe_available = false;
        self.rf2k_available = false;
        self.ub_available = false;
        self.rotor_available = false;
        self.tx_filter_supported = false;
        // And their brothers: whether the device answers. Written only from
        // the server's equipment status, so they too stood for a station that
        // is gone - and the phone hangs the Amplitec and tuner panels on
        // these two, not on `*_available`, which its bridge does not carry
        // (measured). `yaesu_connected` stays out, and NOT because its
        // readers are gated on something else - readers on the phone take it
        // directly (the Yaesu tab, the ATU button, the subscription). The reason
        // is the desktop: it reads the radio's memories on the rising edge of
        // that flag, so clearing it per session would read them again after
        // every reconnect. The price: those readers
        // hold the old station's radio until the new presence arrives - at
        // once for a new session, the server clears its tick-list on the
        // connect generation.
        self.amplitec_connected = false;
        // The phone also shows the Amplitec panel on a known switch position
        // (`amplitecConnected || amplitecSwitchA > 0`); 0 is "unknown".
        self.amplitec_switch_a = 0;
        self.amplitec_switch_b = 0;
        self.amplitec_b_on_air = false;
        self.tuner_connected = false;
        self.tuners_live.clear();
        // The last server's tune is not this one's: no "Tune" on a PTT key, no grey key.
        self.tuner_a_none = false;
        self.tune_ptt = None;
        self.tune_at = None;
        self.spe_connected = false;
        self.rf2k_connected = false;
        self.ub_connected = false;
        self.rotor_connected = false;
        // A power reading of the old session's transmission.
        self.yaesu_po = 0;
        self.yaesu2_po = 0;
        SessionForgotten(())
    }

    /// The engine thread is gone: the screen shows what a lost session shows,
    /// and no connection. Nothing wrote the state after a panic in that thread,
    /// so it froze on the last one - connected, and transmitting if it was, on
    /// both clients. `EngineStopReporter` calls this.
    /// Kept BELOW `forget_session`, whose doc block is the field list's own
    /// instructions and must stay attached to it.
    pub fn engine_stopped(&mut self) {
        let forgotten = self.forget_session();
        self.link_down(forgotten);
        self.connect_status = ConnectStatus::Disconnected;
        self.engine_dead = true;
    }

    /// Forgets the spectrum of every receiver, when a link goes or a new session begins: a
    /// front-end takes the first spectrum of a new session whatever its number, so an old one left
    /// here would come in as new.
    pub fn forget_spectra(&mut self) {
        self.spectrum_bins.clear();
        self.full_spectrum_bins.clear();
        self.spectrum_sequence = 0;
        self.full_spectrum_sequence = 0;
        self.rx2_spectrum_bins.clear();
        self.rx2_full_spectrum_bins.clear();
        self.rx2_spectrum_sequence = 0;
        self.rx2_full_spectrum_sequence = 0;
        self.vrx1_extracted_bins.clear();
        self.vrx1_extracted_sequence = 0;
        self.vrx2_extracted_bins.clear();
        self.vrx2_extracted_sequence = 0;
    }

    /// The link is down: the one place that takes `connected` away, and it
    /// can only be called by someone who has forgotten the session first.
    /// Four rounds in a row a link-down path could lose its `forget_session`
    /// with every test green; now that is a compile error.
    /// What this holds is that the call HAPPENED, not when - both live in the
    /// same block, so the order is the caller's.
    pub fn link_down(&mut self, _forgotten: SessionForgotten) {
        self.connected = false;
    }
}

/// Proof that `RadioState::forget_session` ran. Only that function makes one;
/// `RadioState::link_down` takes it, and a session that ends because a new one
/// begins hands it to `replaced_by_a_new_session` - a named way to let it go,
/// which fitness counts, so a third place that drops it is a decision.
#[must_use = "a forgotten session is either a link that went down (link_down) or a new session (replaced_by_a_new_session)"]
pub struct SessionForgotten(());

impl SessionForgotten {
    /// The session ended because another one begins (a Connect that replaces
    /// a live session, an authentication): the link itself did not go down.
    pub fn replaced_by_a_new_session(self) {}
}

#[cfg(test)]
mod forget_session_tests {
    use super::RadioState;

    /// The DDC centres belong to the server that said them (build 231): a
    /// lost session forgets them, and the engine takes each from its own
    /// control.
    #[test]
    fn a_lost_session_forgets_the_ddc_centres() {
        let mut s = RadioState::default();
        s.ddc_centre_rx1_khz = 7138;
        s.ddc_centre_rx2_khz = 14282;
        let _ = s.forget_session();
        assert_eq!((s.ddc_centre_rx1_khz, s.ddc_centre_rx2_khz), (0, 0));
        let engine = include_str!("engine.rs");
        assert_eq!(engine.matches("ControlId::DdcCentreRx1 => state.ddc_centre_rx1_khz = ctrl.value,").count(), 1);
        assert_eq!(engine.matches("ControlId::DdcCentreRx2 => state.ddc_centre_rx2_khz = ctrl.value,").count(), 1);
        // And the client takes each into its own field.
        let sync = include_str!("../../sdr-remote-client/src/ui/sync_state.rs");
        assert_eq!(sync.matches("(1, state.ddc_centre_rx1_khz, &mut self.ddc_centre_rx1_hz),").count(), 1);
        assert_eq!(sync.matches("(2, state.ddc_centre_rx2_khz, &mut self.ddc_centre_rx2_hz),").count(), 1);
    }

    /// What was heard of RX2 and each Yaesu is the session's, and a lost session forgets all three.
    /// Of a Yaesu it is set by its own packet and by nothing else; of RX2 by its frequency and mode
    /// together (`a_new_session_takes_what_the_server_says` in the tests of the engine).
    #[test]
    fn a_lost_session_has_heard_no_receiver_or_radio() {
        let mut s = RadioState::default();
        assert!(!s.rx2_heard && !s.yaesu_heard && !s.yaesu2_heard);
        (s.rx2_heard, s.yaesu_heard, s.yaesu2_heard) = (true, true, true);
        let _ = s.forget_session();
        assert!(!s.rx2_heard && !s.yaesu_heard && !s.yaesu2_heard);
        let engine = include_str!("engine.rs").replace("\r\n", "\n");
        for (packet, flag) in [("YaesuState(ys)", "yaesu_heard |= ys.freq_a > 0;"), ("YaesuState2(ys)", "yaesu2_heard |= ys.freq_a > 0;")] {
            let set = format!("state.{flag}");
            assert_eq!(engine.matches(&set).count(), 1, "{flag}");
            let arm = &engine[engine.find(&format!("Ok(Packet::{packet}) => {{")).unwrap()..];
            let end = arm[1..].find("Ok(Packet::").map_or(arm.len(), |e| e + 1);
            assert!(arm[..end].contains(&set), "{flag} by {packet}");
        }
    }

    /// The audio levels are the session's: a lost session starts them over, so that a bar that
    /// starts over in the next one does not take the last level of this one as its first peak.
    /// Twice, as a second lost session after a first.
    #[test]
    fn a_lost_session_starts_the_levels_over() {
        let mut s = RadioState::default();
        for pass in 0..2 {
            (s.capture_level, s.playback_level) = (0.8, 0.6);
            let _ = s.forget_session();
            assert_eq!((s.capture_level, s.playback_level), (0.0, 0.0), "pass {pass}");
        }
    }

    /// Every tuner's live state from the tuner packet, a setting sent as its
    /// command, and nothing of the last server's tuners left at a link-down.
    #[test]
    fn the_tuners_come_from_the_tuner_packet_and_go_with_the_session() {
        let engine = include_str!("engine.rs");
        assert!(engine.contains(".map(sdr_remote_core::tuner_settings::decode_tuners)"));
        assert!(engine.contains("data: sdr_remote_core::tuner_settings::encode_set(slot, setting, value),"));
        assert!(engine.contains("command_id: CMD_TUNE_SET,"));
        let mut s = RadioState::default();
        s.tuners_live = sdr_remote_core::tuner_settings::decode_tuners("0;tun_a;1;3.30;2.25;0.5;400;0;4.5;2.00;2.50;0");
        assert_eq!(s.tuners_live.len(), 1);
        let _ = s.forget_session();
        assert!(s.tuners_live.is_empty(), "the last server's tuners");
    }

    /// A dead engine thread leaves the screen as a lost session does, and not
    /// connected: nothing wrote the state after a panic, so it froze on the last
    /// one - connected, and transmitting if it was.
    #[test]
    fn a_stopped_engine_leaves_no_session_and_no_connection() {
        let mut s = RadioState::default();
        s.connected = true;
        s.connect_status = super::ConnectStatus::Connected;
        s.server_tx = true;
        s.radio_on_air = true;
        s.smeter_tx = true;
        s.tx_window_open = true;
        s.other_tx = true;
        s.path = Some(sdr_remote_core::path::PathKind::DirectViaRelay);
        assert!(!s.engine_dead);
        s.engine_stopped();
        assert!(s.engine_dead, "the screens could not tell the engine is gone");
        assert!(!s.connected, "a dead engine still showed a connection");
        assert_eq!(s.connect_status, super::ConnectStatus::Disconnected);
        assert!(!s.server_tx && !s.other_tx, "a dead engine still showed a transmitter");
        assert!(!s.smeter_tx, "a dead engine still drew watts");
        assert!(!s.radio_on_air, "a dead engine still had the radio on the air");
        assert!(!s.tx_window_open, "a dead engine still held the mode buttons");
        assert_eq!(s.path, None, "a dead engine still named a way");
    }

    /// Every field a server owns is back to what a client without a server
    /// says. The list is written out on purpose: a hand-written list is
    /// exactly as complete as the list, so it has to be readable next to the
    /// declarations - and this test is what makes a forgotten one visible.
    #[test]
    fn a_lost_session_leaves_nothing_the_server_said() {
        let mut s = RadioState::default();
        s.server_tx = true;
        s.yaesu_tx_active = true;
        s.yaesu2_tx_active = true;
        s.pa_drive_warning = true;
        s.pa_drive_alarm = true;
        s.yaesu_configured = true;
        s.yaesu2_configured = true;
        s.yaesu_rx_levels_tuned = true;
        s.yaesu_rx_gain_on_server = true;
        s.radios_known = true;
        s.yaesu_loading = sdr_remote_core::protocol::YAESU_LOADING_MEMORIES;
        s.yaesu2_loading = sdr_remote_core::protocol::YAESU_LOADING_TONES;
        s.yaesu_held_by_other = true;
        s.yaesu2_held_by_other = true;
        s.other_tx = true;
        s.server_tx_closed = true;
        s.thetis_tune = true;
        s.thetis_tune_known = true;
        s.rx_only_unguarded = true;
        s.radio_is_hpsdr_rs = true;
        s.radio_name_is_hpsdr_rs = true;
        s.server_signed_agc_gain = true;
        s.server_buffer_view = true;
        s.buffer_view = Some(sdr_remote_core::protocol::BufferViewPacket {
            target: sdr_remote_core::protocol::BufferViewTarget::Thetis, target_frames: 3, depth_frames: 4,
            lead_ms: Some(5), in_pause: 1, by_fallback: 0, thrown: 0 });
        s.totp_required = true;
        s.server_build = sdr_remote_core::protocol::PeerBuild::Different("2.11.0".into());
        s.rx2_present = false;
        s.dx_cluster_available = false;
        s.amplitec_available = true;
        s.tuner_available = true;
        s.spe_available = true;
        s.rf2k_available = true;
        s.ub_available = true;
        s.rotor_available = true;
        s.tx_filter_supported = true;
        s.amplitec_connected = true;
        s.amplitec_switch_a = 3;
        s.amplitec_switch_b = 2;
        s.amplitec_b_on_air = true;
        s.tuner_connected = true;
        s.tuner_a_none = true;
        s.tune_ptt = Some(0);
        s.tune_at = Some(sdr_remote_core::protocol::TuneAt { sdr: false, yaesu: Some(2) });
        s.spe_connected = true;
        s.rf2k_connected = true;
        s.ub_connected = true;
        s.rotor_connected = true;
        s.path = Some(sdr_remote_core::path::PathKind::RelayCoupling);
        s.tx_profile_names = vec!["rode usb".into(), "nieuw1".into()];
        s.tx_profile = 3;
        s.ptt_denial.apply_refusal([true, false, false], sdr_remote_core::protocol::DeniedTarget::Thetis, false);

        let now = std::time::Instant::now();
        s.smeter = -73.0;
        s.tune_meter.power(50.0, now);
        s.smeter_tx = s.tune_meter.step(false, &mut s.smeter, now);
        assert!(s.smeter_tx && s.smeter == 50.0);

        s.forget_session().replaced_by_a_new_session();

        assert_eq!((s.smeter_tx, s.smeter, s.tune_meter.watts()), (false, -73.0, None), "the watts of a Tune of the last server");
        assert!(!s.tune_meter.step(false, &mut s.smeter, now), "nor at the next tick");
        assert!(
            s.rx2_present && s.dx_cluster_available,
            "what the last server lacked is not what the next one lacks: RX2 and the spots stayed hidden"
        );
        // One line per field, so a field that leaks says which one.
        for (name, still_set) in [
            ("amplitec_available", s.amplitec_available),
            ("tuner_available", s.tuner_available),
            ("spe_available", s.spe_available),
            ("rf2k_available", s.rf2k_available),
            ("ub_available", s.ub_available),
            ("rotor_available", s.rotor_available),
            ("tx_filter_supported", s.tx_filter_supported),
            ("amplitec_connected", s.amplitec_connected),
            ("amplitec_switch_a", s.amplitec_switch_a != 0),
            ("amplitec_switch_b", s.amplitec_switch_b != 0),
            ("amplitec_b_on_air", s.amplitec_b_on_air),
            ("tuner_connected", s.tuner_connected),
            ("tuner_a_none", s.tuner_a_none),
            ("tune_ptt", s.tune_ptt.is_some()),
            ("tune_at", s.tune_at.is_some()),
            ("spe_connected", s.spe_connected),
            ("rf2k_connected", s.rf2k_connected),
            ("ub_connected", s.ub_connected),
            ("rotor_connected", s.rotor_connected),
            ("path", s.path.is_some()),
            // A place in the last radio software's list is another profile in
            // the next one's (build 19).
            ("tx_profile_names", !s.tx_profile_names.is_empty()),
            ("tx_profile", s.tx_profile != 0),
        ] {
            assert!(
                !still_set,
                "{name} outlived the session: a panel stayed up for a device of a station that is gone"
            );
        }

        assert!(!s.server_tx_closed, "a restarted server is open again: the screen would keep saying it is closed");
        assert!(!s.thetis_tune, "the TUNE button claimed a carrier of a server that is gone");
        assert!(!s.thetis_tune_known, "the next server may be one that never says whether Thetis tunes");
        assert!(!s.rx_only_unguarded, "the next server may guard its RX-only positions");
        assert!(!s.radio_is_hpsdr_rs, "the next server may have Thetis: the tab would keep saying hpsdr");
        assert!(!s.radio_name_is_hpsdr_rs, "the next server may have Thetis: the screens would keep saying hpsdr");
        assert!(!s.server_signed_agc_gain, "the next server may be an older one that reads -10 dB as 120");
        assert!(!s.server_buffer_view, "the next server may not send the buffer view: the screen would wait for it");
        assert_eq!(s.buffer_view, None, "the last server's buffers would stand as this one's");
        assert_eq!(s.rx_buffer_view_ms, None, "the last server's receive buffer would stand as this one's");
        assert!(!s.totp_required, "a code step does not outlive its session: the next connect would send no heartbeats");
        assert!(!s.server_tx);
        assert!(!s.yaesu_tx_active && !s.yaesu2_tx_active);
        assert!(!s.pa_drive_warning && !s.pa_drive_alarm);
        assert!(!s.yaesu_configured && !s.yaesu2_configured);
        assert!(!s.yaesu_rx_levels_tuned, "the next server may not have tuned its radios: they would play far too quietly");
        assert!(!s.yaesu_rx_gain_on_server, "the next server may be an older one that applies no gain: its radios would play without any");
        assert!(!s.radios_known);
        assert_eq!(
            (s.yaesu_loading, s.yaesu2_loading),
            (0, 0),
            "a radio that was loading when the link died is not loading now - \
             the button would stay locked on it over a connection that is gone"
        );
        assert!(
            !s.yaesu_held_by_other && !s.yaesu2_held_by_other && !s.other_tx,
            "another station cannot still be holding a radio we no longer hear;              popouts.rs passes this straight to add_enabled, so it leaves the              button orange AND dead"
        );
        // Named on its own line because leaving it out once went unnoticed:
        // the test listed every other field and not this one, and nothing else
        // counts the fields.
        assert!(!s.ptt_denial.active(), "and a refusal by a server that is gone is not a refusal");
        assert_eq!(
            s.server_build,
            sdr_remote_core::protocol::PeerBuild::Unknown,
            "the next server need not be the one that just left, so what the              old one called itself says nothing about it"
        );
    }
}

#[cfg(test)]
mod recording_list_tests {
    use super::RadioState;

    /// Two sources recorded at once must both be reachable afterwards. When
    /// this was one path instead of a list, the second source overwrote the
    /// first and the Play button could only ever offer the last one - which an
    /// operator recording both radios read as "the first one did not record".
    #[test]
    fn every_started_recording_stays_reachable() {
        let mut s = RadioState::default();
        s.last_recorded.push(("Radio 1".to_string(), "/tmp/Yaesu1_x.wav".to_string()));
        s.last_recorded.push(("Radio 2".to_string(), "/tmp/Yaesu2_x.wav".to_string()));

        assert_eq!(s.last_recorded.len(), 2);
        let names: Vec<&str> = s.last_recorded.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["Radio 1", "Radio 2"]);
        assert!(s.last_recorded.iter().all(|(_, p)| !p.is_empty()));
    }

    /// The peak needle follows a signal only, starts over when the meter
    /// carries watts, and lets go after its hold (build 170).
    #[test]
    fn the_peak_needle_never_holds_watts() {
        assert_eq!(super::smeter_peak_step(-90.0, 0.5, -80.0, false), (-80.0, true), "a higher signal");
        assert_eq!(super::smeter_peak_step(-80.0, 0.5, -90.0, false), (-80.0, false), "held");
        assert_eq!(super::smeter_peak_step(-80.0, super::SMETER_PEAK_HOLD_S + 0.1, -90.0, false), (-90.0, true), "let go");
        assert_eq!(super::smeter_peak_step(-80.0, 0.5, 50.0, true), (super::SMETER_NO_DATA_DBM, true), "watts: cleared, not held");
        // Back from transmitting: the first signal is the peak again.
        assert_eq!(super::smeter_peak_step(super::SMETER_NO_DATA_DBM, 0.1, -95.0, false), (-95.0, true));
        assert_eq!(super::SMETER_PEAK_HOLD_S, 2.0);
    }

    /// The needle kept with its moment steps as `smeter_peak_step` says, its moment set again on
    /// every restart and left on a hold; twice over the same needle.
    #[test]
    fn a_kept_needle_steps_as_the_step_says() {
        use std::time::{Duration, Instant};
        let (mut peak, mut since) = (super::SMETER_NO_DATA_DBM, Instant::now());
        for pass in 0..2 {
            super::smeter_peak_hold(&mut peak, &mut since, -80.0, false);
            assert_eq!(peak, -80.0, "pass {pass}: a higher signal");
            let held_at = Instant::now() - Duration::from_millis(500);
            since = held_at;
            super::smeter_peak_hold(&mut peak, &mut since, -90.0, false);
            assert_eq!((peak, since), (-80.0, held_at), "pass {pass}: held, its moment kept");
            since = Instant::now() - Duration::from_secs_f32(super::SMETER_PEAK_HOLD_S + 0.1);
            super::smeter_peak_hold(&mut peak, &mut since, -90.0, false);
            assert_eq!(peak, -90.0, "pass {pass}: let go after the hold");
            assert!(since.elapsed() < Duration::from_millis(200), "pass {pass}: and held again from now");
            super::smeter_peak_hold(&mut peak, &mut since, 50.0, true);
            assert_eq!(peak, super::SMETER_NO_DATA_DBM, "pass {pass}: watts: cleared");
        }
    }
}

#[cfg(test)]
mod rx_volume_follow_tests {
    /// A volume of 0 % is followed like any other once the server has said it,
    /// on both screens; before that the slider keeps its own. The motor holds
    /// its own volume back on the same flag.
    #[test]
    fn both_screens_follow_a_known_volume_zero_included() {
        let engine = include_str!("engine.rs");
        assert_eq!(engine.matches("state.rx_volume_synced = true;").count(), 1, "set by the server's value only");
        assert!(!engine.contains("state.rx_volume_synced = false;"), "cleared in one place, with the session");
        let state = include_str!("state.rs");
        let forget = &state[state.find("pub fn forget_session").unwrap()..];
        assert!(forget[..forget.find("
    }").unwrap()].contains("self.rx_volume_synced = false;"), "there");
        assert_eq!(engine.matches("if state.rx_volume_synced && af_gain != last_sent_volume {").count(), 1);
        assert!(!engine.contains("let mut rx_volume_synced"), "one flag, the shared one");
        let desktop = include_str!("../../sdr-remote-client/src/ui/sync_state.rs");
        assert_eq!(desktop.matches("        if state.rx_volume_synced {\n            self.rx_volume = state.rx_af_gain as f32 / 100.0;").count(), 1);
        assert!(!desktop.contains("state.rx_af_gain > 0"), "a 0 is not \"not yet\"");
        let bridge = include_str!("../../sdr-remote-android/src/bridge.rs");
        assert_eq!(bridge.matches("rx_volume_synced: s.rx_volume_synced,").count(), 1);
        let phone = include_str!("../../sdr-remote-android/android/app/src/main/java/com/sdrremote/ui/screens/MainScreen.kt");
        assert_eq!(phone.matches("if (state.rxVolumeSynced && !yaesuActive) serverRxAfGain / 100f else null").count(), 1);
        assert!(!phone.contains("serverRxAfGain > 0"), "nor on the phone");
        assert_eq!(phone.matches("LaunchedEffect(serverRxAfGain, state.rxVolumeSynced) {").count(), 1,
            "a first value of 0 equals the start, so the flag is what makes it follow");
        let vm = include_str!("../../sdr-remote-android/android/app/src/main/java/com/sdrremote/viewmodel/SdrViewModel.kt");
        assert_eq!(vm.matches("rxVolumeSynced = s.rxVolumeSynced,").count(), 1);
        let label = include_str!("../../sdr-remote-android/android/app/src/main/java/com/sdrremote/ui/components/StatsPanel.kt");
        assert_eq!(label.matches("(sliderToValue(pos.value) * 100).roundToInt()").count(), 1, "the phone rounds as the motor does");
    }
}

#[cfg(test)]
mod meter_tests {
    /// The number of an amplifier holds its highest, the power itself goes on; none of one that is
    /// not there, nor of the session before. Twice.
    #[test]
    fn an_amplifier_keeps_its_peak_in_sight() {
        use std::time::{Duration, Instant};
        let start = Instant::now();
        let mut s = super::RadioState::default();
        let mut h: [crate::held_power::HeldPower; 2] = Default::default();
        for pass in 0..2u64 {
            let at = |ms: u64| start + Duration::from_millis(pass * 20_000 + ms);
            let held = |s: &super::RadioState| (s.rf2k_held_power_w, s.spe_held_power_w);
            (s.rf2k_connected, s.spe_connected) = (true, false);
            (s.rf2k_forward_w, s.spe_power_w) = (800, 600);
            s.hold_amplifier_power(&mut h, at(0));
            assert_eq!(held(&s), (800, 0), "pass {pass}");
            s.spe_connected = true;
            s.hold_amplifier_power(&mut h, at(10));
            (s.rf2k_forward_w, s.spe_power_w) = (20, 0);
            s.hold_amplifier_power(&mut h, at(2_900));
            assert_eq!((held(&s), s.rf2k_forward_w), ((800, 600), 20), "pass {pass}");
            s.hold_amplifier_power(&mut h, at(3_100));
            assert_eq!(held(&s), (20, 0), "pass {pass}");
            (s.rf2k_forward_w, s.spe_power_w) = (900, 700);
            s.hold_amplifier_power(&mut h, at(3_200));
            assert_eq!(held(&s), (900, 700), "pass {pass}");
            s.forget_session().replaced_by_a_new_session();
            assert_eq!(held(&s), (0, 0), "pass {pass}: the session gone");
            h = Default::default();
            (s.rf2k_connected, s.spe_connected) = (true, true);
            s.hold_amplifier_power(&mut h, at(3_300));
            assert_eq!(held(&s), (0, 0), "pass {pass}: there again, and no power said yet");
        }
    }

    /// From one transmitter straight to another: each has its own microphone level, 0 until a frame
    /// of its own was measured. Twice.
    #[test]
    fn a_microphone_level_is_of_the_transmitter_that_is_on() {
        use crate::roger::RadiosOfFrame;
        let heard = |s: &mut super::RadioState, level: f32, voice| s.take_radio_microphone(RadiosOfFrame { voice, beep: [false; 2] }, level, 0.0);
        let mut s = super::RadioState::default();
        for pass in 0..2 {
            s.quiet_microphones(false, [true, false]);
            heard(&mut s, 0.9, [true, false]);
            s.quiet_microphones(false, [true, false]);
            assert_eq!((s.yaesu_mic_levels, s.yaesu_mic_level), ([0.9, 0.0], 0.9), "pass {pass}: it stands between frames");
            s.quiet_microphones(false, [false, true]);
            assert_eq!(s.yaesu_mic_levels, [0.0; 2], "pass {pass}: the other, no frame yet");
            heard(&mut s, 0.1, [false, true]);
            assert_eq!(s.yaesu_mic_levels, [0.0, 0.1], "pass {pass}");
            heard(&mut s, 0.2, [true, true]);
            assert_eq!(s.yaesu_mic_levels, [0.2; 2], "pass {pass}: both, one chain");
            s.take_radio_microphone(RadiosOfFrame { voice: [false, true], beep: [true, false] }, 0.6, 0.25);
            assert_eq!((s.yaesu_mic_levels, s.yaesu_mic_level), ([0.25, 0.6], 0.6), "pass {pass}: a beep and a voice");
            s.take_radio_microphone(RadiosOfFrame { voice: [false; 2], beep: [false, true] }, 0.6, 0.25);
            assert_eq!((s.yaesu_mic_levels, s.yaesu_mic_level), ([0.0, 0.25], 0.25), "pass {pass}: the beep alone");
            s.capture_level = 0.7;
            s.quiet_microphones(true, [false; 2]);
            assert_eq!((s.capture_level, s.yaesu_mic_levels, s.yaesu_mic_level), (0.7, [0.0; 2], 0.0), "pass {pass}");
            s.quiet_microphones(false, [true, false]);
            assert_eq!(s.capture_level, 0.0, "pass {pass}: the SDR stopped, a radio goes on");
        }
    }

    /// The meters and so the dial after an over: the power, one reading, none, and the next. Nothing
    /// between the first reading and the next, on either receiver; the watts are no reading. Twice.
    #[test]
    fn the_s_meter_does_not_go_back_after_the_first_reading() {
        use sdr_remote_core::protocol::{Flags, SmeterPacket};
        let start = std::time::Instant::now();
        let at = |ms: u64| start + std::time::Duration::from_millis(ms);
        let rx = |level| SmeterPacket { level, flags: Flags::NONE };
        let mut s = crate::state::RadioState::default();
        for pass in 0..2u64 {
            let t = pass * 10_000;
            s.take_smeter(&SmeterPacket { level: 455, flags: Flags::PTT });
            s.take_smeter_rx2(&rx(-900));
            s.step_meter(true, at(t));
            assert_eq!(s.smeter, 45.5, "pass {pass}: watts");
            // Of RX2 from during the over, after its last tick in watts.
            assert_eq!(s.take_smeter_rx2(&rx(-620)), -62.0, "pass {pass}: shown meanwhile");
            s.step_meter(false, at(t + 10));
            s.take_smeter(&SmeterPacket { level: 455, flags: Flags::PTT });
            (s.take_smeter(&rx(-2000)), s.take_smeter_rx2(&rx(-2000)));
            assert_eq!((s.smeter, s.smeter_rx2), (-200.0, -200.0), "pass {pass}: not the watts as a signal, the last ones late");
            for (level, shows) in [(-730, -73.0), (-2000, -73.0), (-2000, -73.0), (-810, -81.0)] {
                assert_eq!((s.take_smeter(&rx(level)), s.take_smeter_rx2(&rx(level))), (shows, shows), "pass {pass}: {level}");
                s.step_meter(false, at(t + 100));
                assert_eq!((s.smeter, s.smeter_rx2), (shows, shows), "pass {pass}: {level}");
            }
            s.step_meter(false, at(t + 2_000));
            (s.take_smeter(&rx(-2000)), s.take_smeter_rx2(&rx(-2000)));
            assert_eq!((s.smeter, s.smeter_rx2), (-200.0, -200.0), "pass {pass}: the radio software gone, later");
        }
    }

    /// A reading of RX2 that says it is from a transmission is not kept, also when the packet of RX1
    /// that says so was lost, or came after it, or came before it saying the over had ended. A server
    /// that does not flag RX2 is read through RX1 as before. Twice.
    #[test]
    fn a_reading_of_rx2_from_a_transmission_is_not_kept_without_rx1() {
        use sdr_remote_core::protocol::{Flags, SmeterPacket};
        let start = std::time::Instant::now();
        let at = |ms: u64| start + std::time::Duration::from_millis(ms);
        let pkt = |level, ptt: bool| SmeterPacket { level, flags: if ptt { Flags::PTT } else { Flags::NONE } };
        let mut s = crate::state::RadioState::default();
        for pass in 0..2u64 {
            let t = pass * 10_000;
            // After an over: RX1 says it ended, then a late packet of RX2 from during it.
            s.take_smeter(&pkt(455, true));
            s.step_meter(true, at(t));
            s.take_smeter(&pkt(-2000, false));
            s.step_meter(false, at(t + 10));
            assert_eq!(s.take_smeter_rx2(&pkt(-620, true)), -62.0, "pass {pass}: shown when it comes");
            s.take_smeter_rx2(&pkt(-2000, false));
            assert_eq!(s.smeter_rx2, -200.0, "pass {pass}: the late one from the over is not kept");
            // A reading after it is kept, and the next empty one shows it.
            s.take_smeter_rx2(&pkt(-730, false));
            assert_eq!(s.take_smeter_rx2(&pkt(-2000, false)), -73.0, "pass {pass}: the one after the over");
            // An older server: no flag on RX2, RX1 tells.
            s.take_smeter(&pkt(455, true));
            s.step_meter(true, at(t + 100));
            s.take_smeter_rx2(&pkt(-500, false));
            s.take_smeter(&pkt(-2000, false));
            s.step_meter(false, at(t + 200));
            assert_eq!(s.take_smeter_rx2(&pkt(-2000, false)), -200.0, "pass {pass}: an older server, through RX1: not the -50 of the over");
            s.step_meter(false, at(t + 5_000));
            s.take_smeter_rx2(&pkt(-2000, false));
        }
    }

    /// The SWR stays with the watts it belongs to: it goes when the meter is an S-meter again, after
    /// our own over and after a Tune. Twice.
    #[test]
    fn the_swr_goes_with_the_watts() {
        let mut s = crate::state::RadioState::default();
        let now = std::time::Instant::now();
        for pass in 0..2 {
            s.step_meter(true, now);
            s.thetis_swr_x100 = 250;
            s.step_meter(true, now);
            assert_eq!((s.smeter_tx, s.thetis_swr_x100), (true, 250), "pass {pass}: during the over");
            s.step_meter(false, now);
            assert_eq!((s.smeter_tx, s.thetis_swr_x100), (false, 100), "pass {pass}: over");
            s.tune_meter.power(50.0, now);
            s.thetis_swr_x100 = 180;
            s.step_meter(false, now);
            assert_eq!((s.smeter_tx, s.thetis_swr_x100, s.smeter), (true, 180, 50.0), "pass {pass}: of a Tune");
            s.tune_meter.tunes(false, now);
            s.step_meter(false, now);
            assert_eq!((s.smeter_tx, s.thetis_swr_x100), (false, 100), "pass {pass}: its end");
            s.tune_meter = Default::default();
        }
    }
}

#[cfg(test)]
mod forget_spectra_tests {
    use super::RadioState;

    /// Every receiver's spectrum forgotten, its number back to 0; twice. And the engine forgets them
    /// only this way: with the session (`forget_session`, on every way one is lost or replaced, and
    /// before a new one is numbered), and at the first heartbeat. A list of its own on one path is
    /// how RX2's and the VRXs' came to be left over.
    #[test]
    fn every_receivers_spectrum_is_forgotten_in_one_place() {
        let mut s = RadioState::default();
        // The forgetting itself, a session forgotten (lost, or replaced before a new one is
        // numbered), and the engine that stopped.
        let ways: [(&str, fn(&mut RadioState)); 3] = [
            ("forget_spectra", |s| s.forget_spectra()),
            ("forget_session", |s| {
                let _ = s.forget_session();
            }),
            ("engine_stopped", |s| s.engine_stopped()),
        ];
        for pass in 0..2 {
            for (way, forget) in ways {
                (s.spectrum_bins, s.spectrum_sequence, s.full_spectrum_bins, s.full_spectrum_sequence) = (vec![1], 1, vec![1], 1);
                (s.rx2_spectrum_bins, s.rx2_spectrum_sequence, s.rx2_full_spectrum_bins, s.rx2_full_spectrum_sequence) = (vec![1], 1, vec![1], 1);
                (s.vrx1_extracted_bins, s.vrx1_extracted_sequence, s.vrx2_extracted_bins, s.vrx2_extracted_sequence) = (vec![1], 1, vec![1], 1);
                forget(&mut s);
                let empty = [&s.spectrum_bins, &s.full_spectrum_bins, &s.rx2_spectrum_bins, &s.rx2_full_spectrum_bins, &s.vrx1_extracted_bins, &s.vrx2_extracted_bins];
                assert!(empty.iter().all(|b| b.is_empty()), "pass {pass}, {way}");
                let numbers = [s.spectrum_sequence, s.full_spectrum_sequence, s.rx2_spectrum_sequence, s.rx2_full_spectrum_sequence, s.vrx1_extracted_sequence, s.vrx2_extracted_sequence];
                assert_eq!(numbers, [0; 6], "pass {pass}, {way}");
            }
        }
        // Every way a session is lost or replaced goes through `forget_session` (`session_lost!`);
        // the first heartbeat of a session forgets once more, and nothing else in the engine.
        let engine = include_str!("engine.rs");
        assert_eq!(engine.matches("state.forget_spectra();").count(), 1, "the heartbeat's");
        for own in ["state.spectrum_bins.clear()", "state.rx2_spectrum_bins.clear()", "state.vrx1_extracted_bins.clear()", "state.vrx2_extracted_bins.clear()"] {
            assert_eq!(engine.matches(own).count(), 0, "{own}");
        }
    }
}
