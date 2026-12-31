// SPDX-License-Identifier: GPL-2.0-or-later
//! Construction / initial state-wiring for `SdrRemoteApp`: the `new()`
//! constructor that loads config, spins up the relay monitor, seeds device
//! lists and MIDI, and builds the initial struct literal. Extracted verbatim
//! from `ui/mod.rs` - pure relocation, no behaviour change.
//!
//! The `SdrRemoteApp` struct definition itself stays in `ui/mod.rs`: its ~880
//! private fields are read across the whole `ui` module tree, so moving the
//! definition here would force `pub(super)` on every field. A child module
//! (this one) can still build the parent's private struct literal, which is
//! why `new()` relocates cleanly without touching field visibility.

use super::*;

impl SdrRemoteApp {
    pub fn new(
        state_rx: watch::Receiver<RadioState>,
        cmd_tx: mpsc::UnboundedSender<Command>,
        log_buffer: LogBuffer,
        // If the relay is used as transport the monitor runs in
        // main.rs; then we only show its status (no second relay connection).
        external_relay_status: Option<sdr_remote_relay::RelayStatusHandle>,
        sidetone: std::sync::Arc<sdr_remote_logic::sidetone::Sidetone>,
        tx_tap: std::sync::Arc<sdr_remote_logic::tx_tap::TxTap>,
    ) -> Self {
        let config = load_config();
        sidetone.apply(config.cw_sidetone);
        // The paddle reader sends its edges to the engine itself; it needs its
        // own handle before the struct takes the original.
        let paddle_cmd_tx = cmd_tx.clone();

        // Asking the system for its audio devices takes a second, so it goes on its own thread and
        // the lists fill when it answers; the tests that build an app by the hundred do not ask.
        let device_lists = sdr_remote_core::background_fetch::BackgroundFetch::default();
        if !cfg!(test) {
            device_lists.ask(crate::audio::list_devices);
        }
        let relay_initial = sdr_remote_relay::RelayConfig {
            enabled: config.relay_enabled,
            url: config.relay_url.clone(),
            station: config.relay_station.clone(),
            token: config.relay_token.clone(),
            role: sdr_remote_relay::RelayRole::Client,
            instance: config.relay_instance_id.clone(),
            name: config.relay_device_name.clone(),
            udp_port: sdr_remote_relay::relay_udp_port_resolve(true),
            // The status-only monitor signs in in the QUIC form (build 137),
            // the only form a station of build 133 and later understands; it
            // carries no data, so nobody takes its grants.
            quic: true,
        };
        let (relay_monitor, relay_status, relay_external) = if let Some(ext) = external_relay_status {
            // Relay transport: monitor runs in main.rs. Show only status; no
            // own monitor (there may be only one relay connection per client).
            (None, Some(ext), true)
        } else if relay_initial.enabled {
            let m = sdr_remote_relay::RelayMonitor::start_threaded_quic(relay_initial, tokio::sync::watch::channel(None).0, None);
            let s = m.status_handle();
            (Some(m), Some(s), false)
        } else {
            (None, None, false)
        };

        // Send initial device selections to engine
        if !config.input_device.is_empty() {
            let _ = cmd_tx.send(Command::SetInputDevice(config.input_device.clone()));
        }
        if !config.output_device.is_empty() {
            let _ = cmd_tx.send(Command::SetOutputDevice(config.output_device.clone()));
        }
        let _ = cmd_tx.send(Command::SetRxVolume(config.rx_volume));
        let _ = cmd_tx.send(Command::SetTxGain(config.tx_gain));
        let _ = cmd_tx.send(Command::SetVfoAVolume(config.vfo_a_volume));
        let _ = cmd_tx.send(Command::SetPlayVolume(config.play_volume));
        // Sent once at start too, not only when the panel is touched: a
        // saved setting that takes effect only after you fiddle with it is
        // not a saved setting.
        let _ = cmd_tx.send(Command::SetRogerBeep(config.roger));
        let _ = cmd_tx.send(Command::SetVfoBVolume(config.vfo_b_volume));
        let _ = cmd_tx.send(Command::SetLocalVolume(config.local_volume));
        let _ = cmd_tx.send(Command::SetRx2Volume(config.rx2_volume));
        let _ = cmd_tx.send(Command::SetThetisWidebandAudio(config.thetis_wideband_audio));
        let _ = cmd_tx.send(Command::SetFullSpectrumEnabled(config.full_spectrum_enabled));
        // Restore the EQ from the active profile (radio 1). The mic gain is the
        // one the slider shows and connecting sends: a profile is copied into
        // it when chosen, and it may have been moved since.
        if let Some(p) = config.yaesu_eq_profiles.iter().find(|p| p.name == config.yaesu_eq_active) {
            let _ = cmd_tx.send(Command::SetYaesuEqEnabled(p.enabled));
            for (i, b) in p.active_bands().iter().enumerate() { let _ = cmd_tx.send(Command::SetYaesuEqBandParams(i as u8, *b)); }
            log::info!("Yaesu EQ profile {:?} at start: {}", p.name, if p.advanced { "advanced" } else { "standard" });
        } else if !config.yaesu_eq_active.is_empty() {
            log::warn!("Yaesu EQ profile {:?} at start: not in the settings file, the EQ starts flat", config.yaesu_eq_active);
        }
        let _ = cmd_tx.send(Command::SetYaesuTxGain(config.yaesu_mic_gain));
        // Same for radio 2 (FTX-1).
        if let Some(p) = config.yaesu2_eq_profiles.iter().find(|p| p.name == config.yaesu2_eq_active) {
            let _ = cmd_tx.send(Command::SetYaesu2EqEnabled(p.enabled));
            for (i, b) in p.active_bands().iter().enumerate() { let _ = cmd_tx.send(Command::SetYaesu2EqBandParams(i as u8, *b)); }
            log::info!("Yaesu2 EQ profile {:?} at start: {}", p.name, if p.advanced { "advanced" } else { "standard" });
        } else if !config.yaesu2_eq_active.is_empty() {
            log::warn!("Yaesu2 EQ profile {:?} at start: not in the settings file, the EQ starts flat", config.yaesu2_eq_active);
        }
        let _ = cmd_tx.send(Command::SetYaesu2TxGain(config.yaesu2_mic_gain));
        let _ = cmd_tx.send(Command::SetAgcEnabled(config.agc_enabled));
        // RX1 audio default ON on the server; only send if the client wants it OFF.
        if !config.rx1_enabled {
            let _ = cmd_tx.send(Command::SetRx1Enabled(false));
        }
        if config.rx2_enabled {
            let _ = cmd_tx.send(Command::SetRx2Enabled(true));
        }
        if config.spectrum_max_bins != sdr_remote_core::DEFAULT_SPECTRUM_BINS as u16 {
            let _ = cmd_tx.send(Command::SetSpectrumMaxBins(config.spectrum_max_bins));
            let _ = cmd_tx.send(Command::SetControl(ControlId::Rx2SpectrumMaxBins, config.spectrum_max_bins));
        }
        if config.spectrum_fft_size_k != 0 {
            let _ = cmd_tx.send(Command::SetSpectrumFftSize(config.spectrum_fft_size_k));
        }
        if config.rx2_spectrum_fft_size_k != 0 {
            let _ = cmd_tx.send(Command::SetControl(ControlId::Rx2SpectrumFftSize, config.rx2_spectrum_fft_size_k));
        }

        let active_eq = config.yaesu_eq_profiles.iter().find(|p| p.name == config.yaesu_eq_active);
        let active_eq2 = config.yaesu2_eq_profiles.iter().find(|p| p.name == config.yaesu2_eq_active);
        let (surface_config, surface_file_unread) = Self::load_surface_config();
        let surface_saved = surface_config.clone();
        let mut app = Self {
            state_rx,
            cmd_tx,
            ui_event_sink: std::sync::Arc::new(controls::TracingSink),
            server_input: config.server.clone(),
            password_input: config.password.clone(),
            totp_input: String::new(),
            thetis_latches: Default::default(),
            ptt_toggle_mode: config.ptt_toggle,
            yaesu_ptt_toggle_mode: config.yaesu_ptt_toggle,
            yaesu_latches: [sdr_remote_logic::ptt_intent::Latches::default(); 2],
            yaesu_ptt_last_sent: [false; 2],
            multi_tx: config.multi_tx,
            ptt_blocked_by_own: false,
            yaesu_blocked_by_own: [false; 2],
            thetis_want: false,
            thetis_ptt_allowed: false,
            ptt_blocked_at: None,
            yaesu_blocked_at: [None; 2],
            yaesu_refused_at: [None; 2],
            spike_protection: config.spike_protection,
            playback_mute_sent: false,
            mic_gate_delay_thetis_ms: config.mic_gate_delay_thetis_ms,
            mic_gate_delay_yaesu_ms: config.mic_gate_delay_yaesu_ms,
            recording: false,
            record_asked: None,
            play_asked: None,
            playing: false,
            rec_rx1: true,
            rec_rx2: false,
            rec_yaesu: false,
            rec_yaesu2: false,
            rec_vrx1: false,
            rec_vrx2: false,
            last_recorded: Vec::new(),
            play_ticked: Vec::new(),
            midi_ptt_toggle_mode: config.midi_ptt_toggle,
            smeter_source: config.smeter_source,
            thetis_autostart: config.thetis_autostart,
            thetis_autostart_sent: None,
            allow_zoom_below_2x: config.allow_zoom_below_2x,
            ui_language: config.language.clone(),
            reboot_confirm: false,
            diversity_enabled: false,
            diversity_state_read: false,
            diversity_ref: 1,       // RX1 as default reference
            diversity_source: 0,    // RX1+RX2
            audio_mode: 0,          // Mono
            diversity_gain_rx1: 1.5,
            diversity_gain_rx2: 1.5,
            diversity_gain_multi: 5.0,
            diversity_phase_lock: false,
            diversity_gain_lock: false,
            diversity_auto_active: false,
            diversity_auto_step: 0,
            diversity_auto_round: 0,
            diversity_auto_best_phase: 0.0,
            diversity_auto_best_gain: 1.0,
            diversity_auto_best_smeter: 999.0,
            diversity_auto_last_set: Instant::now(),
            diversity_auto_start_smeter: 0.0,
            diversity_auto_overall_best: 999.0,
            diversity_auto_result: 0,
            diversity_auto_improvement_db: 0.0,
            diversity_auto_slow: true,
            diversity_auto_smart: true,
            diversity_auto_ultra: false,
            diversity_auto_eq_gain_db: 0.0,
            diversity_sa_param: 0,
            diversity_sa_step: 90.0,
            diversity_sa_sub: 0,
            diversity_sa_center_smeter: 0.0,
            diversity_sa_plus_smeter: 0.0,
            diversity_sa_minus_smeter: 0.0,
            diversity_sa_iteration: 0,
            diversity_phase: 0.0,
            ddc_sample_rate_rx1: 0,
            ddc_sample_rate_rx2: 0,
            freq_step_index: 3, // default 1 kHz
            memories: config.memories,
            save_mode: false,
            freq_editing: false,
            freq_edit_text: String::new(),
            server_tx_profile_names: Vec::new(),
            tx_profiles: Vec::new(),
            input_devices: Vec::new(),
            output_devices: Vec::new(),
            device_lists,
            selected_input: config.input_device,
            mic_profile_map: config.mic_profile_map.clone(),
            selected_output: config.output_device,
            rx_volume: config.rx_volume,
            play_volume: config.play_volume,
            vfo_a_volume: config.vfo_a_volume,
            vfo_b_volume: config.vfo_b_volume,
            local_volume: config.local_volume,
            ui_zoom: config.ui_zoom,
            ui_zoom_pending: true,
            master_volume_dirty: false,
            tx_gain: config.tx_gain,
            connected: false,
            ptt: false,
            ptt_denied: false,
            ptt_denial_seq: 0,
            usb_lost_last_true: [None, None],
            server_build: sdr_remote_core::protocol::PeerBuild::Unknown,
            server_fine_spectrum_view: false,
            measurement_file: None,
            developer_mode: config.developer_mode,
            dev_code: String::new(),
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
            down_kbps: 0,
            up_kbps: 0,
            bw_breakdown: Vec::new(),
            loss_percent: 0,
            capture_level: 0.0,
            playback_level: 0.0,
            playback_level_bin_r: 0.0,
            playback_level_rx2: 0.0,
            playback_level_yaesu: 0.0,
            playback_level_yaesu2: 0.0,
            yaesu_mic_level: 0.0,
            yaesu_mic_levels: [0.0; 2],
            mic_input_clip: false,
            frequency_hz: 0,
            mode: 0,
            smeter: sdr_remote_logic::state::SMETER_NO_DATA_DBM,
            smeter_peak: sdr_remote_logic::state::SMETER_NO_DATA_DBM,
            smeter_peak_time: Instant::now(),
            power_on: false,
            power_press: None,
            thetis_tune_button: Default::default(),
            ptt_kept_off: Default::default(),
            tx_profile: 0,
            nr_level: 0,
            anf_on: false,
            drive_level: 0,
            audio_error: false,
            mic_missing: None,
            tx_profile_missing_said: None,
            agc_enabled: config.agc_enabled,
            other_tx: false,
            server_tx: false,
            radio_transmits: false,
            smeter_tx: false,
            tune_watts: None,
            smeter_after_tx: false,
            tx_window_open: false,
            auto_ref_paused: false,
            thetis_swr_x100: 100,
            filter_low_hz: 0,
            filter_high_hz: 0,
            filter_changed_at: None,
            tx_filter_follow_rx: config.tx_filter_follow_rx,
            tx_filter_low_hz: 0,
            tx_filter_high_hz: 0,
            tx_filter_supported: false,
            tx_filter_seeded: None,
            tx_filter_edited_at: None,
            last_tx_follow_sent: None,
            tx_follow_last_send_at: None,
            // Seeded from what the server said last time, not assumed. See the
            // fields in config.rs for why an assumption was wrong here.
            thetis_configured: config.thetis_configured_last,
            rx2_present: config.rx2_present_last,
            // Not seeded from disk: the toggle it guards already sits behind
            // `thetis_configured`, so a bare install never shows it either way.
            dx_cluster_available: true,
            radio_is_hpsdr_rs: false,
            radio_name_is_hpsdr_rs: false,
            server_signed_agc_gain: false,
            live_buffers: Default::default(),
            thetis_starting: false,
            spectrum_enabled: config.spectrum_enabled,
            rx1_spectrum_asked: false,
            rx2_spectrum_asked: false,
            spectrum_bins_at: None,
            spectrum_bins: Vec::new(),
            spectrum_center_hz: 0,
            spectrum_span_hz: 0,
            spectrum_ref_level: 0,
            spectrum_db_per_unit: 1,
            last_spectrum_seq: 0,
            full_spectrum_bins: Vec::new(),
            full_spectrum_center_hz: 0,
            full_spectrum_span_hz: 0,
            full_spectrum_sequence: 0,
            full_row_at: None,
            spectrum_ref_db: config.spectrum_ref_db,
            spectrum_range_db: config.spectrum_range_db,
            spectrum_zoom: 32.0,
            // Not read back from anywhere: a new session starts centred. The
            // pan survives a reconnect, but an offset carried over from days
            // ago reads as a fault rather than as a setting - it is used far
            // less often than the zoom, so nobody remembers setting it.
            spectrum_pan: 0.0,
            last_sent_zoom: 32.0,
            last_sent_pan: 0.0,
            zoom_pan_changed_at: None,
            pending_freq: None,
            pending_freq_at: None,
            rx2_pending_freq: None,
            rx2_pending_freq_at: None,
            yaesu_pending_freq: None,
            yaesu_pending_freq_at: None,
            yaesu2_pending_freq: None,
            yaesu2_pending_freq_at: None,
            rx1_force_full_tuning: false,
            rx2_force_full_tuning: false,
            waterfall: WaterfallRingBuffer::new(200),
            waterfall_contrast: config.waterfall_contrast,
            auto_ref_enabled: config.auto_ref_enabled,
            wf_contrast_per_band: config.wf_contrast_per_band,
            band_mem: config.band_mem,
            current_band: None,
            spectrum_max_bins: config.spectrum_max_bins,
            spectrum_fft_size_k: config.spectrum_fft_size_k,
            rx2_spectrum_fft_size_k: config.rx2_spectrum_fft_size_k,
            spectrum_total_h: config.spectrum_total_h,
            spectrum_popout: config.spectrum_popout,
            window_w: config.window_w,
            window_h: config.window_h,
            main_geom_dirty: false,
            log_buffer,
            show_log: false,
            show_about: false,
            vrx1_popout: false,
            vrx2_popout: false,
            show_layout_arranger: false,
            layout_grid_per_monitor: arranger::layout_grids_from_config(&config.layout_grids),
            layout_pending: Vec::new(),
            layout_memories: {
                let mut v: Vec<LayoutMemory> = config.layout_memories.iter()
                    .map(|s| LayoutMemory::from_config_string(s)).collect();
                v.resize_with(LAYOUT_MEM_SLOTS, LayoutMemory::default);
                v
            },
            layout_active_item: None,
            layout_drag_anchor: None,
            layout_target_monitor: 0,
            vrx1_enabled: config.vrx1_enabled.unwrap_or(false),
            vrx1_freq_hz: config.vrx1_freq_hz.unwrap_or(0),
            vrx1_mode: config.vrx1_mode.unwrap_or(0),
            vrx1_volume: config.vrx1_volume.unwrap_or(1.0),
            vrx2_enabled: config.vrx2_enabled.unwrap_or(false),
            vrx2_freq_hz: config.vrx2_freq_hz.unwrap_or(0),
            vrx2_mode: config.vrx2_mode.unwrap_or(0),
            vrx2_volume: config.vrx2_volume.unwrap_or(1.0),
            vrx1_auto_tune: false,
            vrx2_auto_tune: false,
            vrx_rate_mode: 2, // default Auto
            vrx_rate_mode2: 2, // default Auto (VRX2, per-client per-VRX rate)
            last_vrx1_autotune_hz: 0,
            last_vrx2_autotune_hz: 0,
            vrx_popout_pos: config.vrx_popout_pos.map(|(x, y)| egui::pos2(x, y)),
            vrx_popout_size: config.vrx_popout_size.map(|(w, h)| egui::vec2(w, h)),
            vrx_popout_init_applied: false,
            vrx2_popout_pos: config.vrx2_popout_pos.map(|(x, y)| egui::pos2(x, y)),
            vrx2_popout_size: config.vrx2_popout_size.map(|(w, h)| egui::vec2(w, h)),
            vrx2_popout_init_applied: false,
            playback_level_vrx1: 0.0,
            playback_level_vrx2: 0.0,
            vrx1_freq_by_bucket: std::collections::HashMap::new(),
            vrx2_freq_by_bucket: std::collections::HashMap::new(),
            last_vrx1_ddc_center_hz: 0,
            last_vrx2_ddc_center_hz: 0,
            last_vrx1_reach_hz: (0, 0),
            last_vrx2_reach_hz: (0, 0),
            last_vrx1_measured: false,
            last_vrx2_measured: false,
            vrx1_fallback_since: None,
            vrx2_fallback_since: None,
            vrx1_spectrum_zoom: 32.0,
            vrx2_spectrum_zoom: 32.0,
            vrx1_ref_db: config.vrx1_ref_db.unwrap_or(-20.0),
            vrx1_range_db: config.vrx1_range_db.unwrap_or(sdr_remote_logic::state::SPECTRUM_RANGE_DEFAULT_DB),
            vrx1_wf_contrast: config.vrx1_wf_contrast.unwrap_or(1.0),
            vrx1_pan: 0.0,
            vrx1_auto_ref: config.vrx1_auto_ref.unwrap_or(sdr_remote_logic::state::SPECTRUM_AUTO_REF_DEFAULT),
            // If user has persisted a zoom we trust it; otherwise let
            // first DDC-span arrival pick default_zoom_for_span.
            vrx1_zoom_initialized: false,
            // A filter saved before the raster was kept to lands on it here.
            vrx1_filter_low_hz: crate::ui::spectrum::snap_vrx_filter_hz(config.vrx1_filter_low_hz.unwrap_or_else(|| {
                if config.vrx1_mode.unwrap_or(0) == 1 { -3000 } else { 0 }
            }) as f64),
            vrx1_filter_high_hz: crate::ui::spectrum::snap_vrx_filter_hz(config.vrx1_filter_high_hz.unwrap_or_else(|| {
                if config.vrx1_mode.unwrap_or(0) == 1 { 0 } else { 3000 }
            }) as f64),
            vrx1_high_res_spectrum: config.vrx1_high_res_spectrum.unwrap_or(false),
            vrx1_high_res_last_span_hz: 0,
            vrx1_last_sent_pan_hz: 0,
            vrx2_last_sent_pan_hz: 0,
            vrx_pan_changed_at: None,
            rx1_spectrum: ChannelSpectrum::new(ChannelId::Rx1),
            rx2_spectrum: ChannelSpectrum::new(ChannelId::Rx2),
            vrx1_spectrum: ChannelSpectrum::new(ChannelId::Vrx1),
            vrx2_ref_db: config.vrx2_ref_db.unwrap_or(-20.0),
            vrx2_range_db: config.vrx2_range_db.unwrap_or(sdr_remote_logic::state::SPECTRUM_RANGE_DEFAULT_DB),
            vrx2_wf_contrast: config.vrx2_wf_contrast.unwrap_or(1.0),
            vrx2_pan: 0.0,
            vrx2_auto_ref: config.vrx2_auto_ref.unwrap_or(sdr_remote_logic::state::SPECTRUM_AUTO_REF_DEFAULT),
            vrx2_zoom_initialized: false,
            vrx2_filter_low_hz: crate::ui::spectrum::snap_vrx_filter_hz(config.vrx2_filter_low_hz.unwrap_or_else(|| {
                if config.vrx2_mode.unwrap_or(0) == 1 { -3000 } else { 0 }
            }) as f64),
            vrx2_filter_high_hz: crate::ui::spectrum::snap_vrx_filter_hz(config.vrx2_filter_high_hz.unwrap_or_else(|| {
                if config.vrx2_mode.unwrap_or(0) == 1 { 0 } else { 3000 }
            }) as f64),
            vrx2_high_res_spectrum: config.vrx2_high_res_spectrum.unwrap_or(false),
            vrx2_high_res_last_span_hz: 0,
            vrx2_spectrum: ChannelSpectrum::new(ChannelId::Vrx2),
            vrx1_waterfall_texture: super::spectrum::WaterfallImage::default(),
            vrx2_waterfall_texture: super::spectrum::WaterfallImage::default(),
            vrx_state_sync_pending: true,
            rx_zoom_initialized: false,
            rx2_zoom_initialized: false,
            subs_differ_seen: 0,
            session_generation_seen: 0,
            rx1_logged_freq_hz: 0,
            rx1_logged_at: None,
            rx2_logged_at: None,
            rx2_logged_freq_hz: 0,
            view_mismatch_at: None,
            view_sent_at: None,
            // Every session begins disconnected, and Server is where connecting
            // happens - so that is where the client opens, first run or
            // thousandth. Radio opened onto controls that do nothing until a
            // server answers, and on a fresh install the tab was not even
            // shown, which dropped the operator onto an empty Devices list.
            active_tab: Tab::Server,
            last_connect_status: sdr_remote_logic::state::ConnectStatus::Disconnected,
            // Kick off the mDNS browse on app start. Daemon-init failure
            // is caught inside `BrowseHandle::start` and surfaces as an empty
            // dropdown - manual IP entry stays available.
            // Not in the tests that build an app by the hundred: each would ask the network.
            mdns_browse: if cfg!(test) { None } else { Some(crate::mdns::BrowseHandle::start()) },
            relay_enabled: config.relay_enabled,
            relay_url: config.relay_url.clone(),
            relay_station: config.relay_station.clone(),
            relay_token: config.relay_token.clone(),
            relay_instance_id: config.relay_instance_id.clone(),
            relay_device_name: config.relay_device_name.clone(),
            relay_monitor,
            relay_status,
            relay_external,
            // Arm the first-run wizard if the user has never had a
            // successful connect (counter==0). Seeds with whatever
            // server/password the config already has - wizard still walks
            // through the steps but the fields are pre-populated.
            wizard_state: if crate::ui::config::is_first_run() {
                Some(wizard::WizardState::new(
                    config.server.clone(),
                    config.password.clone(),
                ))
            } else {
                None
            },
            device_tab: config.device_tab,
            amplitec_available: false,
            amplitec_connected: false,
            amplitec_switch_a: 0,
            amplitec_switch_b: 0,
            amplitec_b_on_air: false,
            tuner_a_none: false,
            tune_ptt: None,
            tune_at: None,
            amplitec_labels: String::new(),
            amplitec_log: VecDeque::new(),
            amplitec_power_max_w: [0; 6],
            amplitec_power_tx_blocked: [false; 6],
            amplitec_power_loaded: false,
            websdr_favorite_editing: None,
            tuner_available: false,
            tuner_connected: false,
            tuner_state: 0,
            tuner_can_tune: false,
            tuner_tune_freq: 0,
            tuners_live: Vec::new(),
            tuner_choice: None,
            tuner_edit: None,
            spe_connected: false,
            spe_state: 0,
            spe_band: 0,
            spe_ptt: false,
            spe_power_w: 0,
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
            spe_held_power_w: 0,
            rf2k_connected: false,
            rf2k_operate: false,
            rf2k_band: 0,
            rf2k_frequency_khz: 0,
            rf2k_temperature_x10: 0,
            rf2k_voltage_x10: 0,
            rf2k_current_x10: 0,
            rf2k_forward_w: 0,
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
            rf2k_drive_w: 0,
            rf2k_modulation: String::new(),
            rf2k_max_power_w: 0,
            rf2k_device_name: String::new(),
            rf2k_available: false,
            rf2k_active: false,
            rf2k_held_power_w: 0,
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
            rf2k_confirm_high_power: false,
            rf2k_confirm_zero_fram: false,
            rf2k_drive_edit: Default::default(),
            rf2k_confirm_fw_close: false,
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
            ub_confirm_retract: false,
            ub_auto_track: false,
            ub_last_auto_khz: 0,
            rotor_connected: false,
            rotor_angle_x10: 0,
            rotor_rotating: false,
            rotor_target_x10: 0,
            rotor_available: false,
            yaesu_connected: false,
            yaesu_port_trouble: 0,
            yaesu2_port_trouble: 0,
            yaesu_freq_a: 0,
            yaesu_freq_b: 0,
            yaesu_mode: 1,
            yaesu_smeter: 0,
            yaesu_po: 0,
            yaesu_smeter_peak: 0,
            yaesu_smeter_peak_time: Instant::now(),
            yaesu_tx_active: false,
            yaesu_held_by_other: false,
            yaesu2_held_by_other: false,
            led_sent: [false; 3],
            yaesu_power_on: false,
            yaesu_volume: config.yaesu_volume,
            // Unknown until the server names them. These used to open as 0
            // (991A) and 1 (FTX-1) - guesses that showed up as model names on a
            // station with no radio, and that let model-specific controls
            // through before anything had confirmed the model.
            yaesu_model: sdr_remote_core::protocol::RADIO_MODEL_UNKNOWN,
            yaesu2_model: sdr_remote_core::protocol::RADIO_MODEL_UNKNOWN,
            yaesu2_connected: false,
            // Optimistic presence: show a Yaesu that was present last session at once
            // (pre-connect); the server prunes it on connect if it is (no longer) there.
            yaesu_present_last: config.yaesu_present_last,
            yaesu2_present_last: config.yaesu2_present_last,
            yaesu2_freq_a: 0,
            yaesu2_freq_b: 0,
            yaesu2_mode: 1,
            yaesu2_smeter: 0,
            yaesu2_po: 0,
            yaesu2_smeter_peak: 0,
            yaesu2_smeter_peak_time: Instant::now(),
            yaesu2_tx_active: false,
            yaesu2_power_on: false,
            yaesu2_split: false,
            yaesu2_scan: false,
            yaesu2_vfo_select: 0,
            yaesu2_memory_channel: 0,
            yaesu2_tuner_state: 0,
            yaesu2_hi_swr: false,
            yaesu2_feature_toggles: 0,
            yaesu2_feature_levels: [0u8; 16],
            yaesu2_squelch: 0,
            yaesu2_rf_gain: 0,
            yaesu2_rf_power: 0,
            // Standalone persistent mic-gain (last slider value), separate from
            // the EQ profile so the value is always remembered.
            yaesu2_mic_gain: config.yaesu2_mic_gain,
            yaesu2_eq_enabled: active_eq2.map(|p| p.enabled).unwrap_or(false),
            yaesu2_eq_advanced: active_eq2.map(|p| p.advanced).unwrap_or(false),
            yaesu2_eq_gains: active_eq2.map(|p| p.gains).unwrap_or([0.0; 5]),
            yaesu2_eq_bands: active_eq2.map(|p| p.bands).unwrap_or_else(sdr_remote_logic::eq::default_bands),
            yaesu2_eq_profiles: config.yaesu2_eq_profiles.clone(),
            yaesu2_eq_active_profile: config.yaesu2_eq_active.clone(),
            yaesu2_eq_new_name: String::new(),
            yaesu2_control_changed_at: None,
            yaesu2_volume: config.yaesu2_volume,
            yaesu2_enabled: config.yaesu2_enabled,
            yaesu2_ptt_toggle_mode: config.yaesu2_ptt_toggle,
            yaesu2_enable_sent: false,
            yaesu2_autoread_at: None,
            yaesu2_hf_swap_at: None,
            yaesu2_popout: config.yaesu2_popout,
            yaesu2_popout_pos: config.yaesu2_popout_pos.map(|(x, y)| egui::pos2(x, y)),
            yaesu2_popout_size: config.yaesu2_popout_size.map(|(w, h)| egui::vec2(w, h)),
            yaesu2_popout_init_applied: false,
            yaesu_popout: config.yaesu_popout,
            yaesu_popout_pos: config.yaesu_popout_pos.map(|(x, y)| egui::pos2(x, y)),
            yaesu_popout_size: config.yaesu_popout_size.map(|(w, h)| egui::vec2(w, h)),
            spectrum_popout_pos: config.spectrum_popout_pos.map(|(x, y)| egui::pos2(x, y)),
            spectrum_popout_size: config.spectrum_popout_size.map(|(w, h)| egui::vec2(w, h)),
            rx2_popout_pos: config.rx2_popout_pos.map(|(x, y)| egui::pos2(x, y)),
            rx2_popout_size: config.rx2_popout_size.map(|(w, h)| egui::vec2(w, h)),
            popout_joined_pos: config.popout_joined_pos.map(|(x, y)| egui::pos2(x, y)),
            popout_joined_size: config.popout_joined_size.map(|(w, h)| egui::vec2(w, h)),
            spectrum_popout_init_applied: false,
            rx2_popout_init_applied: false,
            popout_joined_init_applied: false,
            yaesu_popout_init_applied: false,
            yaesu_popout_first_frame: true,
            yaesu_enable_sent: false,
            state_asked: [None; 3],
            state_heard: [false; 3],
            // Standalone persistent mic-gain (last slider value), separate from
            // the EQ profile so the value is always remembered.
            yaesu_mic_gain: config.yaesu_mic_gain,
            yaesu_compressor: config.yaesu_compressor,
            yaesu2_compressor: config.yaesu2_compressor,
            yaesu_comp_attack_ms: config.yaesu_comp_attack_ms,
            yaesu_comp_release_ms: config.yaesu_comp_release_ms,
            yaesu2_comp_attack_ms: config.yaesu2_comp_attack_ms,
            yaesu2_comp_release_ms: config.yaesu2_comp_release_ms,
            yaesu_tx_agc: config.yaesu_tx_agc,
            roger: config.roger,
            yaesu2_tx_agc: config.yaesu2_tx_agc,
            tx_tap,
            tx_analyzer: Default::default(),
            tx_spectrum: Default::default(),
            // Load active EQ profile from config
            yaesu_eq_enabled: active_eq.map(|p| p.enabled).unwrap_or(false),
            yaesu_eq_advanced: active_eq.map(|p| p.advanced).unwrap_or(false),
            yaesu_eq_gains: active_eq.map(|p| p.gains).unwrap_or([0.0; 5]),
            yaesu_eq_bands: active_eq.map(|p| p.bands).unwrap_or_else(sdr_remote_logic::eq::default_bands),
            yaesu_eq_profiles: config.yaesu_eq_profiles.clone(),
            yaesu_eq_active_profile: config.yaesu_eq_active.clone(),
            yaesu_eq_new_name: String::new(),
            yaesu_squelch: 0,
            yaesu_rf_gain: 255,
            yaesu_radio_mic_gain: 50,
            yaesu2_radio_mic_gain: 50,
            yaesu_rf_power: 50,
            yaesu_tx_power_max: 100,
            yaesu2_tx_power_max: 100,
            yaesu_loading: [0; 2],
            yaesu_power_pending: None,
            yaesu_power_pending_at: None,
            yaesu2_power_pending: None,
            yaesu2_power_pending_at: None,
            yaesu_scan_active: false,
            yaesu_split_active: false,
            yaesu_tuner_state: 0,
            yaesu_hi_swr: false,
            pa_drive_warning: false,
            yaesu_feature_toggles: 0,
            yaesu_feature_levels: [0u8; 16],
            yaesu_level_sliders: [[0i32; 4]; 2],
            yaesu_freq_sliders: [[0i32; 3]; 2],
            yaesu_clar_offset: 0,
            yaesu2_clar_offset: 0,
            tune_step_hz: 1_000,
            yaesu_in_memory_mode: false,
            yaesu_current_mem_ch: None,
            chat_popout_pos: None,
            chat_popout_size: None,
            chat_popout_init_applied: false,
            chat_open: config.chat_open,
            chat: {
                // What was folded away last session comes back folded away.
                let mut panel = sdr_remote_chat::ChatPanel::default();
                panel.restore_seen(&super::config::load_chat_answers_seen());
                panel
            },
            yaesu_mem_active_ch: None,
            yaesu2_mem_active_ch: None,
            yaesu_mem_active_live: false,
            yaesu2_mem_active_live: false,
            yaesu_enabled: config.yaesu_enabled,
            // Starts EMPTY, like slot 1. It used to load the saved file here, which
            // meant slot 0 always showed a list and slot 1 never did - and a list from
            // disk is indistinguishable on screen from one read out of the radio. That
            // masked a fault where the pushed list never arrived (build 20), and it is
            // why the 991A appeared to have tones at startup while the FTX-1 did not:
            // those came from the file. The server pushes the real list within a second
            // of connecting; "Load file" still loads one on request.
            yaesu_mem_channels: Vec::new(),
            yaesu_mem_file: config.yaesu_mem_file.clone(),
            yaesu_mem_selected: None,
            yaesu_mem_filter: String::new(),
            yaesu_mem_dirty: false,
            yaesu_mem_push_deferred: false,
            yaesu_mem_expect_push: false,
            yaesu2_mem_expect_push: false,
            yaesu2_mem_push_deferred: false,
            yaesu_mem_radio_received: false,
            yaesu_mem_blob_hash: None,
            yaesu2_mem_channels: Vec::new(),
            yaesu2_mem_file: "ftx1_memories.tab".to_string(),
            yaesu2_mem_selected: None,
            yaesu2_mem_filter: String::new(),
            yaesu2_mem_dirty: false,
            yaesu2_mem_radio_received: false,
            yaesu2_mem_blob_hash: None,
            yaesu_mem_active_slot: 0,
            menu_items: [Vec::new(), Vec::new()],
            menu_entries: [Vec::new(), Vec::new()],
            menu_blob_hash: [None; 2],
            menu_parsed_as: [sdr_remote_core::protocol::RADIO_MODEL_UNKNOWN; 2],
            menu_edits: [
                std::collections::HashMap::new(),
                std::collections::HashMap::new(),
            ],
            menu_filter: [String::new(), String::new()],
            rotor_goto_input: String::new(),
            dx_spots: Vec::new(),
            smooth_display_center_hz: 0.0,
            rx2_smooth_display_center_hz: 0.0,
            smooth_vfo_hz: 0.0,
            rx2_smooth_vfo_hz: 0.0,
            smooth_alpha: 1.0,
            last_frame_time: Instant::now(),
            dx_spots_enabled: true,
            rx1_enabled: config.rx1_enabled,
            rx2_enabled: config.rx2_enabled,
            // Show the persisted enable state at once (optimistic); the first server
            // sync must confirm it within the grace window before the server takes
            // over. RX2 is server-default-off, so without this it flipped off then on.
            rx1_enabled_pending: Some((Instant::now(), config.rx1_enabled)),
            rx2_enabled_pending: Some((Instant::now(), config.rx2_enabled)),
            rx2_spectrum_enabled: config.rx2_spectrum_enabled,
            thetis_wideband_audio: config.thetis_wideband_audio,
            full_spectrum_enabled: config.full_spectrum_enabled,
            // RX2 spectrum only shows in the pop-out; so restore the window if
            // the RX2 spectrum subscription was on (otherwise subscribe-without-view).
            // Derived each frame from want (rx2_spectrum_enabled) && can_rx2 (model B);
            // this is only the frame-0 value before the first derivation runs.
            rx2_popout: false,
            popout_joined: config.popout_joined,
            meter_analog: config.meter_analog,
            folds_open: config.folds_open,
            yaesu_memories_h: config.yaesu_memories_h,
            yaesu2_memories_h: config.yaesu2_memories_h,
            main_window_pos: config.main_window_pos.map(|(x, y)| egui::pos2(x, y)),
            theme_variant: theme::ThemeVariant::from_str(&config.theme),
            theme_custom: theme::Palette::from_config_string(&config.theme_custom)
                .unwrap_or_else(theme::Palette::slate),
            theme_custom_dirty: false,
            popout_rx1_smeter_rect: egui::Rect::NOTHING,
            popout_rx2_smeter_rect: egui::Rect::NOTHING,
            rx2_volume: config.rx2_volume,
            rx2_af_gain_display: 0,
            rx2_frequency_hz: 0,
            rx2_mode: 0,
            rx2_smeter: sdr_remote_logic::state::SMETER_NO_DATA_DBM,
            rx2_smeter_peak: sdr_remote_logic::state::SMETER_NO_DATA_DBM,
            rx2_smeter_peak_time: Instant::now(),
            rx2_filter_low_hz: 0,
            rx2_filter_high_hz: 0,
            rx2_filter_changed_at: None,
            rx2_nr_level: 0,
            rx2_anf_on: false,
            rx2_freq_step_index: 3, // default 1 kHz
            rx2_freq_editing: false,
            rx2_freq_edit_text: String::new(),
            rx2_spectrum_bins: Vec::new(),
            rx2_spectrum_center_hz: 0,
            rx2_spectrum_span_hz: 0,
            rx2_last_spectrum_seq: 0,
            rx2_full_spectrum_bins: Vec::new(),
            rx2_full_spectrum_center_hz: 0,
            ddc_centre_rx1_hz: 0,
            ddc_centre_rx2_hz: 0,
            rx2_full_spectrum_span_hz: 0,
            rx2_full_spectrum_sequence: 0,
            rx2_full_row_at: None,
            rx2_spectrum_zoom: 32.0,
            rx2_spectrum_pan: 0.0,
            rx2_last_sent_zoom: 0.0,
            rx2_last_sent_pan: 0.0,
            rx2_zoom_pan_changed_at: None,
            rx2_waterfall: WaterfallRingBuffer::new(200),
            rx2_spectrum_ref_db: config.rx2_spectrum_ref_db,
            rx2_spectrum_range_db: config.rx2_spectrum_range_db,
            rx2_auto_ref_enabled: config.rx2_auto_ref_enabled,
            rx2_waterfall_contrast: config.rx2_waterfall_contrast,
            spectrum_fill_percent: config.spectrum_fill_percent,
            vfo_sync: false,
            mon_on: false,
            agc_mode: 3,
            agc_gain: 80,
            agc_auto_rx1: false,
            agc_auto_rx2: false,
            rit_enable: false,
            rit_offset: 0,
            xit_enable: false,
            xit_offset: 0,
            sql_enable: false,
            sql_level: 0,
            nb_enable: false,
            nb_level: 0,
            cw_keyer_speed: 20,
            vfo_lock: false,
            binaural: false,
            apf_enable: false,
            rx2_agc_mode: 3,
            rx2_agc_gain: 80,
            rx2_sql_enable: false,
            rx2_sql_level: 0,
            rx2_nb_level: 0,
            rx2_binaural: false,
            rx2_apf_enable: false,
            rx2_vfo_lock: false,
            mute: false,
            rx_mute: false,
            nf_enable: false,
            rx2_nf_enable: false,
            rx_balance: 0,
            tune_drive: 0,
            mon_volume: -40,
            tci_control_changed_at: None,
            yaesu_control_changed_at: None,
            midi: crate::midi::MidiManager::new(),
            ble: crate::ble::BleManager::new(),
            ble_state: sdr_remote_logic::ble_ptt::BlePttState::new(),
            ble_found: Vec::new(),
            ble_note: String::new(),
            ble_enabled: config.ble_ptt_enabled,
            ble_address: config.ble_ptt_address,
            ble_name: config.ble_ptt_name.clone(),
            ble_target: config.ble_ptt_target,
            ble_toggle: config.ble_ptt_toggle,
            paddle: crate::paddle::PaddleManager::new(config.cw_keyer, sidetone.clone(), paddle_cmd_tx),
            keyer_settings: config.cw_keyer,
            cw_target: config.cw_target,
            cw_target_sent: None,
            cw_hang_ms: config.cw_hang_ms,
            cw_hang_sent: None,
            paddle_enabled: config.cw_paddle_enabled,
            sidetone,
            sidetone_settings: config.cw_sidetone,
            sidetone_onsets_seen: 0,
            paddle_rate: String::new(),
            paddle_edges: 0,
            paddle_last_edge_ms: None,
            paddle_key_down: false,
            paddle_last_edge_at: None,
            yaesu_configured: false,
            radios_known: false,
            yaesu2_configured: false,
            midi_ports: Vec::new(),
            midi_selected_port: config.midi_device.clone(),
            midi_learn_for: None,
            midi_learn_action: sdr_remote_surface::RadioFunction::Ptt,
            midi_last_event: String::new(),
            midi_encoder_hz: config.midi_encoder_hz,
            midi_last_dir_a: 0,
            midi_last_dir_b: 0,
            surface: crate::surface::SurfaceManager::new(),
            surface_config,
            surface_file_unread,
            surface_icons: super::surface_icons::beside_the_client(),
            surface_icon_dir: super::surface_icons::folder(),
            surface_modules: Vec::new(),
            surface_learning: false,
            surface_learn_new_place: false,
            surface_learn_action: sdr_remote_surface::RadioFunction::Ptt,
            surface_last_event: String::new(),
            surface_learn_note: String::new(),
            surface_window_open: false,
            surface_window_pos: None,
            surface_window_size: None,
            surface_window_init_applied: false,
            surface_window: Default::default(),
            surface_picking_display: None,
            surface_inverse_edit: None,
            surface_memory: Default::default(),
            surface_rotor_target: None,
            ub_chosen: None,
            surface_ub_element: 0,
            surface_remove_ask: None,
            surface_cut_ask: None,
            surface_saved,
            surface_cut_allowed: None,
            surface_levels: Default::default(),
            surface_tuner_turned_at: None,
            surface_amplitec_in_use: [None, None],
            surface_layers: std::collections::HashMap::new(),
            surface_shown_panel: sdr_remote_surface::masterhub::DEVICE.to_string(),
            surface_new_layer: String::new(),
            surface_new_swap: (String::new(), String::new()),
            surface_rename_layer: String::new(),
            surface_learning_layer_key: None,
            surface_started: std::collections::HashSet::new(),
            surface_setup_choice: std::collections::HashMap::new(),
            surface_groups_on: Default::default(),
            surface_carousel_knob: Default::default(),
            surface_picking_carousel: None,
            surface_carousel_wizard: None,
            surface_adding_turn: None,
            popouts_drawn: Vec::new(),
            popout_moves: Vec::new(),
            surface_group_wizard: None,
            surface_group_removing: None,
            surface_learning_back: None,
            surface_dial_clicks: Vec::new(),
            surface_dial_learn: None,
            surface_dial_note: None,
            surface_blink_from: std::time::Instant::now(),
            surface_tune_asked_at: None,
            midi_section_shown: false,
            catsync: {
                let mut cs = crate::catsync::CatSync::new();
                cs.enabled = config.catsync_enabled;
                if !config.catsync_url.is_empty() {
                    cs.websdr_url = config.catsync_url.clone();
                }
                cs.favorites = config.catsync_favorites;
                cs
            },
            catsync_target: CatSyncTarget::Thetis,
            websdr_urls: {
                // Per-target URLs. Thetis uses the legacy `catsync_url` (or the
                // built-in default); each Yaesu falls back to that base when it
                // has no URL of its own yet (migration from the old shared URL).
                let base = if config.catsync_url.is_empty() {
                    crate::catsync::DEFAULT_WEBSDR_URL.to_string()
                } else {
                    config.catsync_url.clone()
                };
                let y1 = if config.catsync_url_y1.is_empty() { base.clone() } else { config.catsync_url_y1.clone() };
                let y2 = if config.catsync_url_y2.is_empty() { base.clone() } else { config.catsync_url_y2.clone() };
                [base, y1, y2]
            },
        };

        // Load MIDI mappings from config
        let midi_mappings: Vec<crate::midi::MidiMapping> = config.midi_mappings.iter()
            .filter_map(|s| crate::midi::MidiMapping::from_config(s))
            .collect();
        app.midi.set_mappings(midi_mappings);

        // The Bluetooth button comes back on its own, like on the phone: a
        // remembered button is connected at start without being asked.
        if app.ble_enabled && app.ble_address != 0 && crate::ble::BleManager::available() {
            app.ble_connect_remembered();
        }

        // The paddle reader starts with the client when it was on; it looks
        // for the board on its own until it is there.
        if app.paddle_enabled {
            app.paddle.start();
            log::info!("CW paddle: switched on at start");
        }

        // Auto-connect MIDI if device was saved
        if !config.midi_device.is_empty() {
            app.midi_ports = crate::midi::MidiManager::list_ports();
            if app.midi_ports.contains(&config.midi_device) {
                app.midi.connect(&config.midi_device);
            }
        }

        app
    }
}
