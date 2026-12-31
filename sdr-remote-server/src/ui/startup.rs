// SPDX-License-Identifier: GPL-2.0-or-later
//! Server start-up: `ServerApp::start_server` - spins up the network/engine
//! thread, opens the configured hardware (radios, amplifiers, tuner, rotor) and
//! switches the GUI into Running mode. Extracted verbatim from `ui/mod.rs` - pure
//! relocation, no behaviour change. `use super::*;` reaches the shared ServerApp
//! fields, config, Mode and the hardware types; `pub(super)` keeps it callable
//! from the Start button in the update loop.

use super::*;

/// How long the start button waits for the stopped server before it is free anyway.
pub(super) const STOPPING_WAIT: std::time::Duration = std::time::Duration::from_secs(10);

// The waits of the ways out of the window, in one place; a test holds them to each other. Each way
// ends in the process's end, which cuts off what the server's end has not done: putting the radios
// back (`yaesu::PUT_BACK_WAIT`), with PC KEYING among it, must fit in what they wait.

/// How long the restart waits for the server's thread, on the drawing thread.
pub(super) const RESTART_SERVER_WAIT: std::time::Duration = std::time::Duration::from_millis(2500);

/// How long the restart then waits for the radios' threads. With the two others under the ~5 s
/// after which Windows calls the window not responding. The new process waits for this one to exit
/// (`single_instance::PATIENCE`), and what a radio's thread still holds then goes with the process.
pub(super) const RESTART_RADIO_WAIT: std::time::Duration = std::time::Duration::from_millis(1500);

/// The restart's last wait, for the OS to let go of the USB-HID and audio handles before the new
/// process lists them. Empirically 500-800 ms is enough on Windows.
pub(super) const RESTART_OS_RELEASE: std::time::Duration = std::time::Duration::from_millis(600);

/// How long closing the window waits for the server's thread.
pub(super) const CLOSE_SERVER_WAIT: std::time::Duration = std::time::Duration::from_millis(4000);

/// Waits while `going()` counts something, at most `wait`; what it counts at the end.
pub(super) fn wait_while(going: impl Fn() -> usize, wait: std::time::Duration) -> usize {
    let until = std::time::Instant::now() + wait;
    while going() > 0 && std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    going()
}

/// What is left of the server that was stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum OldServer {
    /// Nothing going: start.
    Gone,
    /// Still going, within `STOPPING_WAIT`: the start waits, and says so.
    Stopping,
    /// Still going after it (or nothing says since when): the start is free, and says what it may cost.
    Late,
}

/// `server_going`: the old server's thread still runs; `radios`: how many radios' threads run;
/// `since`: when it was stopped.
pub(super) fn old_server(server_going: bool, radios: usize, since: Option<std::time::Instant>, now: std::time::Instant) -> OldServer {
    match since {
        _ if !server_going && radios == 0 => OldServer::Gone,
        Some(at) if now.saturating_duration_since(at) < STOPPING_WAIT => OldServer::Stopping,
        _ => OldServer::Late,
    }
}

impl ServerApp {
    /// Stop the server and wait until its thread has finished - at most
    /// `wait`. The end of the server is where the PTT is released and each
    /// Yaesu is put back (`run_server_async`); a fixed sleep before
    /// `process::exit` used to cut that short, or rather hid that it never
    /// ran.
    pub(super) fn stop_server_and_wait(&mut self, wait: std::time::Duration) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(true);
        }
        let Some(handle) = self.server_thread.take() else { return };
        if wait_while(|| usize::from(!handle.is_finished()), wait) > 0 {
            log::warn!("the server did not finish within {} ms; exiting anyway", wait.as_millis());
        }
    }

    /// The server the Settings button stopped, as the start button sees it: its thread or a radio's
    /// thread still going (they hold the ports and the sound cards the new one opens).
    pub(super) fn old_server(&mut self) -> OldServer {
        let server_going = self.server_thread.as_ref().is_some_and(|h| !h.is_finished());
        let old = old_server(server_going, crate::yaesu::radio_threads_running(), self.stopping_since, std::time::Instant::now());
        if old == OldServer::Late && !self.stopping_given_free {
            self.stopping_given_free = true;
            log::warn!(
                "the stopped server is still going after {} s (its thread, or {} radio thread(s)); the start is free again, and a radio may miss its port or sound card at first",
                STOPPING_WAIT.as_secs(),
                crate::yaesu::radio_threads_running()
            );
        }
        old
    }

    /// Before a restart: waits until no radio's thread runs any more, at most `wait`.
    pub(super) fn wait_for_the_radios(&self, wait: std::time::Duration) {
        let left = wait_while(crate::yaesu::radio_threads_running, wait);
        if left > 0 {
            log::warn!("{left} radio thread(s) still going after {:.1} s; restarting anyway, and a radio may miss its port, its sound card or being put back", wait.as_secs_f32());
        }
    }

    pub(super) fn start_server(&mut self) {
        // Clear log buffer for fresh start
        self.log_buffer.lock().unwrap().clear();

        // No server without a password, whichever way it is started: the
        // button asks for one, but the autostart comes here directly, and a
        // conf with autostart on and no password started a server that admits
        // anyone (build 128). The same rule as everywhere (`start_credentials`),
        // 2FA included (build 129). The settings screen stays, with its red line.
        let (password, totp_secret) = match crate::config::start_credentials(
            Some(&self.password),
            self.totp_enabled,
            Some(&self.totp_secret),
        ) {
            Ok(credentials) => credentials,
            Err(why) => {
                log::error!("Not started: {why}; set it in the settings screen");
                return;
            }
        };

        let thetis = self.thetis_path.trim().to_string();
        let yaesu_port_str = self.yaesu_port.trim().to_string();
        let amp_port = self.amplitec_port.trim().to_string();
        let spe_port_str = self.spe_port.trim().to_string();
        let rf2k_addr_str = self.rf2k_addr.trim().to_string();
        let ub_port = self.ultrabeam_port.trim().to_string();
        let rotor_addr_str = self.rotor_addr.trim().to_string();
        let mut config = ServerConfig {
            spectrum_enabled: true,
            thetis_path: if thetis.is_empty() { None } else { Some(thetis) },
            yaesu_port: if yaesu_port_str.is_empty() { None } else { Some(yaesu_port_str.clone()) },
            yaesu_enabled: self.yaesu_enabled,
            yaesu_ssb_switch_on_ptt: self.ssb_switch_on_ptt[0],
            yaesu2_ssb_switch_on_ptt: self.ssb_switch_on_ptt[1],
            yaesu_memory_write_ack: self.memory_write_ack[0],
            yaesu2_memory_write_ack: self.memory_write_ack[1],
            // What the settings screen detected, so the next launch offers the
            // right controls without probing the port again.
            // Carried through rather than rebuilt: Save & Start assembles a
            // fresh config from the screen, and anything not named here is
            // silently replaced by its default. This one is not on the screen.
            chat_answers_seen: crate::config::load().chat_answers_seen,
            yaesu_model_last: self.probe_model[0],
            yaesu2_model_last: self.probe_model[1],
            yaesu_audio_channel: self.audio_channel[0],
            yaesu2_audio_channel: self.audio_channel[1],
            // Not on the settings screen any more (build 18): each radio's
            // receive gain is set on the server screen, and this box only
            // still chooses the defaults. Carried through from disk.
            yaesu_rx_levels_tuned: crate::config::load().yaesu_rx_levels_tuned,
            yaesu_rx_gain_db: crate::config::load().yaesu_rx_gain_db,
            yaesu2_rx_gain_db: crate::config::load().yaesu2_rx_gain_db,
            // From disk, like yaesu2_baud seven lines below - NOT a literal.
            // Save & Start rebuilds this whole config from the screen and then
            // writes it (config::save below), and the baud of slot 0 is not on
            // the screen: a hardcoded 38400 here did not just ignore what the
            // operator had set, it overwrote it on disk. After that the session
            // and the model probe both read 38400 back and looked consistent,
            // which is why build 151 repaired the probe and still changed
            // nothing. Same comment as the one above chat_answers_seen: what is
            // not on the screen has to be carried through by hand.
            yaesu_baud: crate::config::load().yaesu_baud,
            yaesu_audio_device: if self.yaesu_audio_device.is_empty() { None } else { Some(self.yaesu_audio_device.clone()) },
            yaesu_audio_output_device: if self.yaesu_audio_output_device.is_empty() { None } else { Some(self.yaesu_audio_output_device.clone()) },
            // Dual-radio slot 1 (radio 2) - now from the settings UI. Baud + audio-channel
            // stay from disk (baud autodetect via detect_model; channel = FTX-1 L/R).
            yaesu2_port: if self.yaesu2_port.is_empty() { None } else { Some(self.yaesu2_port.clone()) },
            yaesu2_enabled: self.yaesu2_enabled,
            yaesu2_baud: crate::config::load().yaesu2_baud,
            yaesu2_audio_device: if self.yaesu2_audio_device.is_empty() { None } else { Some(self.yaesu2_audio_device.clone()) },
            yaesu2_audio_output_device: if self.yaesu2_audio_output_device.is_empty() { None } else { Some(self.yaesu2_audio_output_device.clone()) },
            amplitec_port: if amp_port.is_empty() { None } else { Some(amp_port.clone()) },
            amplitec_enabled: self.amplitec_enabled,
            amplitec_labels: self.amplitec_labels.clone(),
            amplitec_max_w: self.amplitec_max_w,
            amplitec_tx_blocked: self.amplitec_tx_blocked,
            amplitec_b_radio: self.amplitec_b_radio,
            amplitec_tune_watts: self.amplitec_tune_watts,
            show_amplitec_window: self.show_amplitec_window,
            show_tuner_window: self.show_tuner_window,
            spe_port: if spe_port_str.is_empty() { None } else { Some(spe_port_str.clone()) },
            spe_enabled: self.spe_enabled,
            show_spe_window: self.show_spe_window,
            rf2k_addr: if rf2k_addr_str.is_empty() { None } else { Some(rf2k_addr_str.clone()) },
            rf2k_enabled: self.rf2k_enabled,
            show_rf2k_window: self.show_rf2k_window,
            show_chat_window: self.show_chat_window,
            chat_window_pos: self.chat_window_pos,
            chat_window_size: self.chat_window_size,
            ultrabeam_port: if ub_port.is_empty() { None } else { Some(ub_port.clone()) },
            // Derived below from the ports chosen here.
            port_ids: Vec::new(),
            ultrabeam_enabled: self.ultrabeam_enabled,
            show_ultrabeam_window: self.show_ultrabeam_window,
            rotor_addr: if rotor_addr_str.is_empty() { None } else { Some(rotor_addr_str.clone()) },
            rotor_enabled: self.rotor_enabled,
            show_rotor_window: self.show_rotor_window,
            rotor_backend: self.rotor_backend.clone(),
            pstrotator_host: self.pstrotator_host.clone(),
            pstrotator_port: self.pstrotator_port,
            pstrotator_feedback_port: self.pstrotator_feedback_port,
            pstrotator_has_elevation: self.pstrotator_has_elevation,
            pstrotator_listen_enabled: self.pstrotator_listen_enabled,
            pstrotator_listen_port: self.pstrotator_listen_port,
            tuner_window_pos: self.tuner_window_pos,
            amplitec_window_pos: self.amplitec_window_pos,
            spe_window_pos: self.spe_window_pos,
            rf2k_window_pos: self.rf2k_window_pos,
            ultrabeam_window_pos: self.ultrabeam_window_pos,
            rotor_window_pos: self.rotor_window_pos,
            main_window_pos: self.main_window_pos,
            layout_grids: sdr_remote_layout::layout_grids_to_config(&self.layout_grid_per_monitor),
            layout_memories: self.layout_memories.iter().map(|m| m.to_config_string()).collect(),
            ui_zoom: self.ui_zoom,
            main_window_size: self.main_window_size,
            tuner_window_size: self.tuner_window_size,
            amplitec_window_size: self.amplitec_window_size,
            spe_window_size: self.spe_window_size,
            rf2k_window_size: self.rf2k_window_size,
            ultrabeam_window_size: self.ultrabeam_window_size,
            rotor_window_size: self.rotor_window_size,
            theme: self.theme_variant.as_str().to_string(),
            theme_custom: self.theme_custom.to_config_string(),
            language: self.ui_language.clone(),
            autostart: self.autostart,
            developer_mode: self.developer_mode,
            tx_measurement: self.tx_measurement,
            active_pa: self.active_pa.load(Ordering::Relaxed),
            // Same reason as the two snapshot fields below: the settings screen
            // has no field for these, so read them back instead of overwriting
            // them with a default on every restart.
            pa_default_drive: crate::config::load().pa_default_drive,
            pa_single_operate: crate::config::load().pa_single_operate,
            rf2k_last_seen_operate: crate::config::load().rf2k_last_seen_operate,
            // Preserve the persisted per-PA pre-Operate snapshot values; the
            // RF2K observer is the only writer (see rf2k.rs save_saved_drive
            // call). Reading them from `load()` here keeps `start_server()`
            // from clobbering the snapshot back to None on every restart.
            rf2k_saved_drive: crate::config::load().rf2k_saved_drive,
            spe_saved_drive: crate::config::load().spe_saved_drive,
            ultrabeam_show_menu: self.ultrabeam_show_menu,
            mcp2221_section_expanded: crate::config::load().mcp2221_section_expanded,
            // Preserve the multi-tuner schema across UI saves - until the
            // settings UI exposes tuner1/tuner2 the values just round-trip
            // through whatever was last loaded from disk.
            tuners: crate::config::load().tuners,
            rotors: crate::config::load().rotors,
            tci_addr: if self.tci_addr.trim().is_empty() { None } else { Some(self.tci_addr.trim().to_string()) },
            rx2_present: self.rx2_present,
            dxcluster_server: self.dxcluster_server.clone(),
            dxcluster_callsign: self.dxcluster_callsign.clone(),
            dxcluster_enabled: self.dxcluster_enabled,
            dxcluster_expiry_min: self.dxcluster_expiry_min,
            password: Some(password),
            // The key is kept whether 2FA is on or not: one generated and
            // scanned before the box was ticked was otherwise gone after a
            // save, and the screen made a new one at the next start.
            // The server only uses it with 2FA on (`start_credentials`).
            totp_secret: totp_secret.or_else(|| Some(self.totp_secret.clone()).filter(|k| !k.is_empty())),
            totp_enabled: self.totp_enabled,
            friendly_name: if self.friendly_name.trim().is_empty() {
                None
            } else {
                Some(self.friendly_name.trim().to_string())
            },
            relay_enabled: self.relay_enabled,
            relay_url: self.relay_url.trim().to_string(),
            relay_station: self.relay_station.trim().to_string(),
            relay_token: self.relay_token.clone(),
            allow_direct: self.allow_direct,
        };
        // What device each chosen COM port is, from the ports there are now
        // and from the one list of the conf's COM ports; derived here, so it
        // cannot fall back to a default like a field that is not on the screen.
        config.port_ids = crate::usb_identity::ids_for(&config, &crate::config::load().port_ids);
        crate::config::save(&config);

        // Long enough for what it actually starts. `detect_model` may walk seven
        // baud rates, three attempts each, before it gives up - about six
        // seconds on a port that exists but stays silent, which is precisely the
        // case of a radio that is switched off. At five seconds that work was
        // still running when this gave up, and the radio it eventually built was
        // thrown away: no FT-991A for the whole session, while its orphaned
        // thread went on writing `[radio0/991A]` lines into the log (2026-08-12).
        // This is a guard against a driver that hangs, not a deadline for a
        // radio to answer, so it should sit well past the slow-but-normal case.
        let com_timeout = Duration::from_secs(20);

        // Create Yaesu FT-991A serial connection
        if !yaesu_port_str.is_empty() && self.yaesu_enabled {
            let port = yaesu_port_str;
            let baud = config.yaesu_baud;
            let port_log = port.clone();
            let audio_dev = self.yaesu_audio_device.clone();
            let audio_dev_opt = if audio_dev.is_empty() { None } else { Some(audio_dev) };
            let audio_out = self.yaesu_audio_output_device.clone();
            let audio_out_opt = if audio_out.is_empty() { None } else { Some(audio_out) };
            // Slot-0 model per-port autodetect (dual-radio): this way every
            // combination works incl. an FTX-1 as the primary radio. Detect + open
            // run in the timeout thread (does not block the UI thread).
            // If detect fails (radio off) -> 991A assumed; the serial thread
            // adopts the radio's real dialect once it answers `ID;` (bring-up).
            let ssb_on_ptt = config.yaesu_ssb_switch_on_ptt;
            let mem_write_ack = config.yaesu_memory_write_ack;
            let ftx1_channel = config.yaesu_audio_channel;
            // What was in this slot last time, so a swap that left the audio
            // behind can be said out loud (see audio_device_warning).
            let model_last0 = config.yaesu_model_last;
            match with_timeout(com_timeout, move || {
                // Same as slot 1: name which of the two this is.
                let (model, det_baud) = match crate::yaesu::detect_model(&port, baud) {
                    Some((m, b)) => {
                        log::info!("[radio0] slot 0: {} detected on {} @ {} baud", m.label(), port, b);
                        (m, b)
                    }
                    None => {
                        log::warn!(
                            "[radio0] slot 0: nothing answered on {}; ASSUMING an FT-991A dialect",
                            port
                        );
                        (crate::yaesu::RadioModel::Ft991a, baud)
                    }
                };
                if let Some(what) = crate::yaesu::audio_device_warning(
                    0,
                    model,
                    model_last0.map(crate::yaesu::RadioModel::from_code),
                    audio_dev_opt.as_deref(),
                ) {
                    log::warn!("{}", what);
                }
                crate::yaesu::YaesuRadio::new_with_model(&port, det_baud, audio_dev_opt.as_deref(), audio_out_opt.as_deref(), model, 0, ftx1_channel, ssb_on_ptt, mem_write_ack)
            }) {
                Ok(radio) => {
                    // YaesuRadio is fail-soft: the underlying serial open
                    // may have failed at probe-time. The actual connect/
                    // not-detected log line is emitted inside YaesuRadio::new()
                    // itself so we don't shadow it with a misleading
                    // "connected" message here.
                    log::debug!("Yaesu FT-991A instance created for {}", port_log);
                    self.yaesu = Some(Arc::new(radio));
                }
                Err(e) => {
                    // Loud, and specific about what it costs: this slot is gone
                    // for the session, and a client will show no radio there
                    // however well the port behaves afterwards.
                    log::warn!(
                        "Yaesu slot 0 on {} was not created: {}; this radio will not appear until the server is restarted",
                        port_log, e
                    );
                }
            }
        }

        // Create AmplitecSwitch early so UI can access it too. The
        // worker thread retries by itself when the device is offline, so we
        // create the instance even if the board is unreachable now - otherwise
        // the Amplitec window did not appear on an offline start and
        // also did not come back by itself after a power-cycle (the
        // old thread broke on the first read failure).
        let amplitec = if !amp_port.is_empty() && self.amplitec_enabled {
            log::info!("Amplitec 6/2 starting on {} (thread retries until reachable)", amp_port);
            Some(Arc::new(AmplitecSwitch::new(&amp_port)))
        } else {
            None
        };

        self.amplitec = amplitec.clone();
        self.amplitec_labels = config.amplitec_labels.clone();

        // Create shared CAT channel for tuner + macros
        let (cat_tx, cat_rx) = tokio::sync::mpsc::channel::<String>(16);
        self.macro_cat_tx = Some(cat_tx.clone());

        // Create SPE Expert early (before tuner, so tuner can reference it for safe tune)
        // The SPE and the UltraBeam open their port in their own thread and
        // keep reopening it (`serial_link`), like the Amplitec above: the
        // window is there even when the device is off at start.
        let spe_arc = if !spe_port_str.is_empty() && self.spe_enabled {
            log::info!("SPE Expert starting on {} (connects in the background)", spe_port_str);
            let arc_dev = Arc::new(SpeExpert::new(&spe_port_str));
            self.spe = Some(arc_dev.clone());
            Some(arc_dev)
        } else {
            None
        };

        // Create RF2K-S if configured (before tuner, so tuner can reference it for safe tune)
        let rf2k_arc: Option<Arc<Rf2k>> = if !rf2k_addr_str.is_empty() && self.rf2k_enabled {
            log::info!("RF2K-S connecting to {}", rf2k_addr_str);
            let rf = Arc::new(Rf2k::new(&rf2k_addr_str, Some(cat_tx.clone()), Some(self.drive_level.clone())));
            self.rf2k = Some(rf.clone());
            Some(rf)
        } else {
            None
        };

        // Build StockCorner tuner collection (post-MCP2221A refactor). Each
        // enabled `config.tuners` slot tries to open its MCP2221A board; we
        // don't fail server-start when a board is unplugged (the tuner thread
        // will retry on the next Tune press). The primary (first enabled)
        // tuner is kept in `self.tuner` for the legacy single-tuner UI / macro
        // paths; the full collection is passed downstream for per-position
        // routing in network.rs.
        let tuners_arc = {
            let tuner_configs = config.tuners.clone();
            let spe_ref = spe_arc.clone();
            let rf2k_ref = rf2k_arc.clone();
            let collection = crate::tuner::Tuners::new(&tuner_configs, cat_tx, spe_ref, rf2k_ref);
            let arc_collection = Arc::new(collection);
            self.tuner = arc_collection.primary();
            if !arc_collection.is_empty() {
                log::info!("Tuners online: {} instance(s)", arc_collection.instances().len());
            }
            Some(arc_collection)
        };
        // Create UltraBeam if configured
        if !ub_port.is_empty() && self.ultrabeam_enabled {
            log::info!("UltraBeam RCU-06 starting on {} (connects in the background)", ub_port);
            self.ultrabeam = Some(Arc::new(UltraBeam::new(&ub_port)));
        }

        // Create Rotor if configured - backend choice: EA7HG, PstRotator
        // or Adafruit MCP2221A.
        // The RotorInstance for mcp2221_yaesu is temporarily held in
        // `pending_yaesu_rotor` so that we can publish it in rotor_slot
        // after creating status_panel_state (further down in this fn).
        let mut pending_yaesu_rotor: Option<
            Arc<crate::mcp2221_yaesu_rotor::RotorInstance>,
        > = None;
        if self.rotor_enabled {
            match self.rotor_backend.as_str() {
                "pstrotator" => {
                    let host = self.pstrotator_host.trim().to_string();
                    if host.is_empty() {
                        log::warn!(
                            "PstRotator backend selected but host is empty; rotor disabled"
                        );
                    } else {
                        log::info!(
                            "Rotor (PstRotator) -> {}:{} (feedback :{}, ele={})",
                            host,
                            self.pstrotator_port,
                            self.pstrotator_feedback_port,
                            self.pstrotator_has_elevation,
                        );
                        let (tx, status) =
                            crate::pstrotator::spawn(crate::pstrotator::PstRotatorConfig {
                                host,
                                port: self.pstrotator_port,
                                feedback_port: self.pstrotator_feedback_port,
                                has_elevation: self.pstrotator_has_elevation,
                            });
                        self.rotor =
                            Some(Arc::new(crate::rotor::Rotor::from_handles(tx, status)));
                    }
                }
                "mcp2221_yaesu" => {
                    let rotors_cfg = crate::config::load().rotors;
                    if let Some(rot_cfg) = rotors_cfg.first() {
                        if rot_cfg.enabled && rot_cfg.mcp_serial.starts_with("rot_") {
                            let label = if rot_cfg.name.is_empty() {
                                rot_cfg.mcp_serial.clone()
                            } else {
                                rot_cfg.name.clone()
                            };
                            let calibration =
                                crate::mcp2221_yaesu_rotor::RotorCalibration {
                                    v_at_0deg: rot_cfg.v_at_0deg,
                                    v_at_max_deg: rot_cfg.v_at_max_deg,
                                    max_deg: rot_cfg.max_deg,
                                    ramp_pct_per_sec: rot_cfg.ramp_pct_per_sec,
                                    shortest_route_in_overlap: rot_cfg.shortest_route_in_overlap,
                                };
                            let inst = crate::mcp2221_yaesu_rotor::RotorInstance::new(
                                0,
                                &rot_cfg.mcp_serial,
                                &label,
                                calibration,
                            );
                            let facade = inst.make_rotor_facade();
                            self.rotor =
                                Some(Arc::new(facade));
                            pending_yaesu_rotor = Some(inst);
                            log::info!(
                                "Rotor (Adafruit MCP2221A) serial=\"{}\" label=\"{}\" cal {:.3}V->{:.3}V @ {}°",
                                rot_cfg.mcp_serial,
                                label,
                                rot_cfg.v_at_0deg,
                                rot_cfg.v_at_max_deg,
                                rot_cfg.max_deg,
                            );
                        } else {
                            log::warn!(
                                "mcp2221_yaesu backend selected but config.rotors[0] is empty or disabled: use the wizard to claim a rot_<name> board"
                            );
                        }
                    } else {
                        log::warn!(
                            "mcp2221_yaesu backend selected but no rotor in config.rotors"
                        );
                    }
                }
                _ => {
                    // EA7HG default (legacy "ea7hg" or empty)
                    if !rotor_addr_str.is_empty() {
                        log::info!("Rotor (EA7HG) connecting to {}", rotor_addr_str);
                        self.rotor =
                            Some(Arc::new(crate::rotor::Rotor::new(&rotor_addr_str)));
                    }
                }
            }
        }

        // The PstRotator UDP listener (v2.1.1+) is spawned server-side in
        // main.rs::run_server_async with the pre-built rotor_inst - that is
        // where it belongs; here in ui/mod.rs a second spawn would cause an
        // "address already in use" bind conflict on the port.

        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        self.shutdown_tx = Some(shutdown_tx);

        // Let previous server thread finish in background
        self.server_thread.take();

        let drive_level_shared = self.drive_level.clone();
        let active_pa_shared = self.active_pa.clone();
        let vfo_freq_shared = self.vfo_freq_shared.clone();
        let vfo_b_freq_shared = self.vfo_b_freq_shared.clone();
        let ultrabeam_for_net = self.ultrabeam.clone();
        let rotor_for_net = self.rotor.clone();
        let yaesu_for_net = self.yaesu.clone();
        // Build the Status-panel state bundle and keep a clone for the UI.
        let status_panel_state = crate::audio_stats::StatusPanelShared::new();
        self.status_panel_state = Some(status_panel_state.clone());
        // Publish any Adafruit-rotor instance in the status-panel
        // slot so the rotor panel (live ADC + Park buttons + DAC slider)
        // appears alongside the standard rotor window.
        if let Some(inst) = pending_yaesu_rotor.take() {
            let _ = status_panel_state.rotor_slot.set(inst);
        }
        let handle = std::thread::spawn(move || {
            let rt = tokio::runtime::Runtime::new().expect("create tokio runtime");
            rt.block_on(async {
                if let Err(e) = crate::run_server_async(config, shutdown_rx, amplitec, tuners_arc, spe_arc, rf2k_arc, ultrabeam_for_net, rotor_for_net, Some(cat_rx), Some(drive_level_shared), Some(active_pa_shared), Some(vfo_freq_shared), Some(vfo_b_freq_shared), yaesu_for_net, Some(status_panel_state)).await {
                    log::error!("Server error: {}", e);
                }
            });
        });
        self.server_thread = Some(handle);

        self.mode = Mode::Running;
    }

}

#[cfg(test)]
mod old_server_tests {
    use super::{old_server, wait_while, OldServer, CLOSE_SERVER_WAIT, RESTART_OS_RELEASE, RESTART_RADIO_WAIT, RESTART_SERVER_WAIT, STOPPING_WAIT};
    use std::time::{Duration, Instant};

    /// The start waits while the stopped server still goes, at most `STOPPING_WAIT`, and not when it is
    /// gone; the Settings button says since when, and the start button asks it. Twice.
    #[test]
    fn the_start_waits_for_the_stopped_server() {
        let now = Instant::now();
        for pass in 0..2 {
            let since = now - Duration::from_millis(100 * pass);
            assert_eq!(old_server(false, 0, Some(since), now), OldServer::Gone, "pass {pass}: gone, start");
            assert_eq!(old_server(false, 0, None, now), OldServer::Gone, "pass {pass}: nothing stopped, start");
            for (server, radios, what) in [(true, 0, "its thread"), (false, 1, "a radio's thread"), (true, 2, "both")] {
                assert_eq!(old_server(server, radios, Some(since), now), OldServer::Stopping, "pass {pass}: {what} still going, the start waits");
                assert_eq!(old_server(server, radios, Some(now - STOPPING_WAIT), now), OldServer::Late, "pass {pass}: {what}, and not longer than the wait");
                assert_eq!(old_server(server, radios, None, now), OldServer::Late, "pass {pass}: {what}, and nothing says since when: free");
            }
        }
        use sdr_remote_core::source_text::{production_code, without_line_comments};
        let ui = without_line_comments(&production_code(include_str!("update.rs")));
        assert_eq!(ui.matches("self.stopping_since = Some(std::time::Instant::now());\n                        self.stopping_given_free = false;").count(), 1, "the Settings button says since when, and warns again");
        assert_eq!(ui.matches("let old = self.old_server();").count(), 1, "the start button asks");
        assert_eq!(ui.matches("let may_start = refusal.is_none() && old != super::startup::OldServer::Stopping;").count(), 1, "and waits");
        assert_eq!(ui.matches("ui.add_enabled(may_start, egui::Button::new(rust_i18n::t!(\"srv_save_start\")").count(), 1, "and the button is the one that waits");
        assert_eq!(ui.matches("self.start_server()").count(), 2, "the start button, and the autostart (no server stopped before it)");
        let start = without_line_comments(&production_code(include_str!("startup.rs")));
        assert_eq!(start.matches("let server_going = self.server_thread.as_ref().is_some_and(|h| !h.is_finished());").count(), 1, "the server's thread counts");
        assert_eq!(start.matches("old_server(server_going, crate::yaesu::radio_threads_running(), self.stopping_since,").count(), 1, "and the radios' threads");
        // The restart waits for the radios too, and the probe by itself does not open a port they hold.
        assert_eq!(ui.matches("self.wait_for_the_radios(super::startup::RESTART_RADIO_WAIT);").count(), 1, "the restart waits for the radios");
        assert_eq!(start.matches("let left = wait_while(crate::yaesu::radio_threads_running, wait);").count(), 1, "by their count");
        let restart = &ui[ui.find("if auto_restart_requested() {").expect("the restart")..];
        assert!(restart.find("self.wait_for_the_radios(").unwrap() < restart.find("spawn_replacement_and_exit();").unwrap(), "before the new process");
        assert_eq!(ui.matches("&& self.old_server() != super::startup::OldServer::Stopping {\n            self.start_model_probe(slot);").count(), 1, "the probe waits for the stopped server");
    }

    /// The waits of the ways out: the restart's under the ~5 s after which Windows calls the window not
    /// responding, and both long enough for the radios to be put back, with a second to spare for the
    /// rest of the server's end. Each way uses its own.
    #[test]
    fn the_ways_out_wait_for_the_radios_to_be_put_back() {
        let spare = Duration::from_secs(1);
        let put_back = crate::yaesu::PUT_BACK_WAIT;
        assert!(RESTART_SERVER_WAIT + RESTART_RADIO_WAIT + RESTART_OS_RELEASE < Duration::from_secs(5), "the restart's window stays responding");
        assert!(RESTART_SERVER_WAIT + RESTART_RADIO_WAIT >= put_back + spare, "the restart waits for the radios to be put back");
        assert!(CLOSE_SERVER_WAIT >= put_back + spare, "closing the window waits for it too");
        assert!(CLOSE_SERVER_WAIT < crate::single_instance::PATIENCE, "and a start right after it waits longer");
        let latest = crate::exit_signal::EXIT_AT_THE_LATEST;
        assert!(latest >= CLOSE_SERVER_WAIT + Duration::from_secs(5), "a stop from outside gives the window its wait first");
        assert!(latest < Duration::from_secs(90), "and ends before systemd ends the unit itself");
        use sdr_remote_core::source_text::{production_code, without_line_comments};
        let ui = without_line_comments(&production_code(include_str!("update.rs")));
        let restart = &ui[ui.find("if auto_restart_requested() {").expect("the restart")..];
        let restart = &restart[..restart.find("spawn_replacement_and_exit();").expect("its end")];
        for (name, what) in [("RESTART_SERVER_WAIT", "the server"), ("RESTART_RADIO_WAIT", "the radios"), ("RESTART_OS_RELEASE", "the OS")] {
            assert_eq!(restart.matches(&format!("(super::startup::{name})")).count(), 1, "the restart waits for {what} by its own");
        }
        assert!(!restart.contains("from_millis(") && !restart.contains("from_secs("), "and by no other number");
        // The radios are waited for after the hardware is dropped: before, their threads still run.
        let radios = restart.find("self.wait_for_the_radios(").expect("the wait for the radios");
        assert!(restart.rfind("= None;").is_some_and(|last| last < radios), "the radios waited for after every drop");
        // Both radios hang on the status panel's state (main.rs puts both in it); that drop lets go of them.
        assert!(restart.contains("self.status_panel_state = None;"), "the drop that lets go of both radios");
        assert!(restart.contains("self.yaesu = None;"), "and of the first's own field");
        let close = without_line_comments(&production_code(include_str!("mod.rs")));
        let close = &close[close.find("impl Drop for ServerApp").expect("closing the window")..];
        assert_eq!(close.matches("self.stop_server_and_wait(startup::CLOSE_SERVER_WAIT);").count(), 1, "closing the window by its own");
        assert_eq!(ui.matches("stop_server_and_wait(").count() + close.matches("stop_server_and_wait(").count(), 2, "and there are two ways");
        let start = without_line_comments(&production_code(include_str!("startup.rs")));
        assert_eq!(start.matches("if wait_while(|| usize::from(!handle.is_finished()), wait) > 0 {").count(), 1, "the server's thread waited for by the tested wait");
    }

    /// The wait for the radios: none going, at once; one that stays, until the limit and it says so;
    /// one that ends, until then. Twice.
    #[test]
    fn the_restart_waits_while_a_radio_goes() {
        use std::cell::Cell;
        let wait = Duration::from_millis(200);
        for pass in 0..2 {
            let at = Instant::now();
            assert_eq!(wait_while(|| 0, wait), 0, "pass {pass}: none going");
            assert!(at.elapsed() < Duration::from_millis(100), "pass {pass}: at once");
            let at = Instant::now();
            assert_eq!(wait_while(|| 1, wait), 1, "pass {pass}: one that stays, still there");
            assert!(at.elapsed() >= wait && at.elapsed() < wait * 4, "pass {pass}: until the limit");
            let asked = Cell::new(0);
            let at = Instant::now();
            assert_eq!(wait_while(|| { asked.set(asked.get() + 1); usize::from(asked.get() < 4) }, Duration::from_secs(5)), 0, "pass {pass}: one that ends");
            assert!(at.elapsed() < Duration::from_secs(1), "pass {pass}: until it ended");
        }
    }
}
