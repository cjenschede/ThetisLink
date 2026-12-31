// SPDX-License-Identifier: GPL-2.0-or-later
//! Yaesu connection runtime: the self-reconnecting supervisor thread and the
//! inner serial poll loop (send periodic CAT queries, drain responses via
//! parse_responses, apply pending commands + audio streams). Extracted verbatim
//! from `yaesu/mod.rs` - pure relocation, no behaviour/CAT/timing change.
//! `use super::*;` reaches every shared item it drives (YaesuRadio/State/Cmd,
//! the audio stream builders, cat/parse/ex_menu helpers, mode conversions);
//! `pub(super)` keeps the reconnect thread spawnable from impl YaesuRadio. The
//! inner poll loop stays private (only the reconnect thread calls it).

use super::*;

/// Self-reconnecting thread: runs the serial poll loop, reconnects on failure.
/// Make a memory list the server's own copy: the filled-channel numbers (so Mem+/Mem-
/// can skip the gaps) and the blob that both the push and the FTX-1 tone keeper read.
///
/// Called from three places that mean the same thing - a read finished, a write
/// finished, or a write was refused but the list itself is still good.
fn adopt_memory_list(
    tab_text: &str,
    status: &Arc<Mutex<YaesuState>>,
    memory_data: &Arc<Mutex<Option<String>>>,
) {
    let mut filled: Vec<u16> = tab_text
        .lines()
        .skip(1)
        .filter_map(|l| l.split('\t').next())
        .filter_map(|c| c.trim().parse::<u16>().ok())
        .filter(|&c| c >= 1)
        .collect();
    filled.sort_unstable();
    filled.dedup();
    {
        let mut st = status.lock().unwrap();
        st.filled_memory_channels = filled;
        st.last_memory_blob = Some(tab_text.to_string());
    }
    *memory_data.lock().unwrap() = Some(tab_text.to_string());
}

/// Which capture channel this radio's audio should be taken from, for the model
/// as it is CURRENTLY known.
///
/// A property of the radio type, not of the slot. Only the FTX-1 offers a stereo
/// capture endpoint - 2 channels against a 991A's 1, carrying its two receivers
/// separately - and it does so in whichever slot it sits. Before this, slot 1 was hardwired to L and only
/// slot 2 could choose - so the same radio had the setting in one slot and not
/// in the other.
///
/// Worked out at every stream (re)build and not frozen at construction: a radio
/// that is switched off when the server starts is assumed to be a 991A and
/// adopts its real model when it finally answers `ID;`. An FTX-1 that arrived
/// that way would otherwise keep the 991A's channel for the rest of the session.
pub(super) fn effective_capture_channel(
    model: RadioModel,
    status: &Arc<Mutex<YaesuState>>,
) -> u8 {
    if matches!(model, RadioModel::Ftx1) {
        status.lock().unwrap().audio_channel
    } else {
        // One channel on the endpoint; the capture code takes it as-is.
        0
    }
}

pub(super) fn yaesu_reconnect_thread(
    cmd_rx: mpsc::Receiver<YaesuCmd>,
    // The loop's own way back into the command queue. The PTT watchdog uses it to
    // release PTT through exactly the same handler an operator release goes through,
    // so the auto-DATA mode restore and the USB routing restore cannot drift apart
    // from it.
    self_tx: mpsc::Sender<YaesuCmd>,
    status: Arc<Mutex<YaesuState>>,
    memory_data: Arc<Mutex<Option<String>>>,
    menu_data: Arc<Mutex<Option<String>>>,
    port_name: String,
    baud: u32,
    audio_device: Option<String>,
    output_device: Option<String>,
    rx_audio_tx: crate::queue_report::QuietTx<(u32, Vec<f32>)>,
    capture_stream: Arc<StreamHolder>,
    output_stream: Arc<StreamHolder>,
    tx_producer: Arc<Mutex<Option<ringbuf::HeapProd<f32>>>>,
    last_audio_time: Arc<std::sync::atomic::AtomicU64>,
    mut model: RadioModel,
    // The struct's copy of the model, read by the presence push. Written here
    // when the radio's own ID; names a different model than was assumed - an
    // assumption made for a silent port must not outlive the port speaking.
    model_shared: Arc<std::sync::atomic::AtomicU8>,
    // False once the owning `YaesuRadio` has been dropped. Checked wherever this
    // loop would otherwise carry on for the life of the process - it holds a
    // sender of its own command channel, so a closed channel cannot tell it that
    // nobody is listening any more.
    alive: Arc<std::sync::atomic::AtomicBool>,
    slot: u8,
    mut prefix: String,
) {
    info!("{} serial thread started on {}", prefix, port_name);

    // Connection-state tracking, local to this thread:
    //   `ever_connected` flips to true on the first successful open and
    //   determines whether an open failure is cold-start (silent) or mid-runtime
    //   disconnect (one warn).
    //   `disconnect_logged` deduplicates the disconnect warn so we don't
    //   generate log spam every 3 s during a long outage.
    //   `first` triggers the wait/drain block only after the first iteration
    //   (so the very first open attempt does not wait 3 s).
    let mut first = true;
    let mut ever_connected = false;
    let mut disconnect_logged = false;
    // Since when the port has been away, for the radio's own time-out timer.
    // A local of the RECONNECT loop, which survives a failed open; not of the
    // poll function, which returns on the first stalled write.
    let mut down_since: Option<std::time::Instant> = None;

    loop {
        // Nobody owns this radio any more: stop, rather than keep a port open
        // and write log lines about a radio no client can see.
        if !alive.load(std::sync::atomic::Ordering::Relaxed) {
            info!("{} no longer in use, stopping", prefix);
            return;
        }
        if !first {
            if down_since.is_none() {
                down_since = Some(std::time::Instant::now());
            }
            // The radio has its own brake, and after it has run there is nothing
            // left to release - the transmission ended by itself, unheard,
            // because the audio rides on the same USB that went away.
            //
            // Nobody can be told over a dead port, so this only tells the
            // CLIENT: the lock goes back and the button lets go, instead of
            // standing on a transmission that stopped minutes ago. Bumping the
            // counter is the whole action here; there is no command to send.
            //
            // A time-out of zero means the operator switched the brake off. Then
            // the radio really can keep transmitting until someone walks over to
            // it, and pretending otherwise would be worse than saying nothing.
            {
                let mut st = status.lock().unwrap();
                let tot = st.tot_minutes;
                let waited = down_since.map(|t| t.elapsed()).unwrap_or_default();
                if super::release_on_timeout(st.ptt_commanded, tot, waited) {
                    log::error!(
                        "{} SAFETY: the port has been away for {} min, past the radio's {}-minute time-out; it has stopped by itself; letting the client go",
                        prefix,
                        waited.as_secs() / 60,
                        tot
                    );
                    st.ptt_commanded = false;
                    st.auto_release = st.auto_release.wrapping_add(1);
                }
            }
            // Drop old audio streams (only meaningful after a successful connect -
            // during cold-start retries there is nothing to drop).
            if ever_connected {
                let_go_of_audio(&capture_stream, &output_stream, &tx_producer);
            }

            std::thread::sleep(Duration::from_secs(3));

            // Drain stale commands
            // Count what is thrown away: a queue that had run up is exactly the
            // condition that made a radio keep stepping minutes after the knob
            // stopped, and it used to leave no trace at all.
            // A tune's put-back is not stale: without it the radio stays in FM at the tune
            // power. It is asked again after the reconnect.
            let mut stale = 0usize;
            let mut tune_put_back = false;
            while let Ok(cmd) = cmd_rx.try_recv() {
                tune_put_back |= matches!(cmd, YaesuCmd::TuneCarrierRestore);
                stale += 1;
            }
            if stale > 0 {
                warn!("{} dropped {} stale command(s) on reconnect", prefix, stale);
            }

            // Check if YaesuRadio was dropped (cmd channel disconnected)
            match cmd_rx.try_recv() {
                Err(mpsc::TryRecvError::Disconnected) => {
                    info!("{} command channel closed, stopping reconnect", prefix);
                    return;
                }
                _ => {}
            }
            if tune_put_back {
                info!("{} tune carrier: its put-back asked again for after the reconnect", prefix);
                let _ = self_tx.send(YaesuCmd::TuneCarrierRestore);
            }
        }
        first = false;

        // Try to open serial port
        let mut port = match serialport::new(&port_name, baud)
            .data_bits(serialport::DataBits::Eight)
            .stop_bits(serialport::StopBits::One)
            .parity(serialport::Parity::None)
            .flow_control(serialport::FlowControl::Hardware)
            .timeout(Duration::from_millis(100))
            .open()
        {
            Ok(p) => p,
            Err(e) => {
                // Name the failure while it lasts. A free, existing USB serial
                // port practically never fails to open, so the two failures
                // that do happen are worth their own words - above all
                // access-denied, which means other control software holds the
                // CAT port (the most common reason a radio "is not there").
                // Stored in the state so the presence push can carry it to the
                // client; logged only when the classification changes, because
                // this loop retries every 3 seconds for as long as it takes.
                let trouble = classify_open_error(&e);
                {
                    let mut s = status.lock().unwrap();
                    if s.port_trouble != trouble {
                        s.port_trouble = trouble;
                        if let Some(text) = port_trouble_log_text(trouble) {
                            warn!("{} {}: {}", prefix, port_name, text);
                        }
                    }
                }
                // Pre-connect (cold-start, Yaesu not yet on): silent retry,
                // no log spam per 3 s tick. One `debug!` for anyone debugging
                // with RUST_LOG=debug.
                // Post-connect (mid-runtime outage): one `warn!` on the
                // first failed-open after the disconnect, then silent until
                // reconnect or a new outage cycle.
                if ever_connected && !disconnect_logged {
                    warn!("{} disconnected, retrying in background", prefix);
                    disconnect_logged = true;
                }
                log::debug!("{} open attempt failed: {}", prefix, e);
                continue;
            }
        };
        // The port opened: whatever named trouble there was is over.
        down_since = None;
        status.lock().unwrap().port_trouble = sdr_remote_core::protocol::PORT_TROUBLE_NONE;

        // Open succeeded - log the transition and reset the dedup flag for the
        // next possible outage cycle. The connect line contains COM+baud so
        // operator-checklist item (a) is directly greppable.
        if ever_connected {
            info!("{} serial reconnected on {} @ {} baud", prefix, port_name, baud);
            // A transmitter does not stop because the cable did.
            //
            // CAT PTT is a latch, not a heartbeat: the radio holds the last
            // thing it was told, and when the port dies mid-transmission there
            // is nobody left to say RX. On 2026-09-06 an FTX-1 came off the USB
            // during its own transmission - most likely its own RF - and kept
            // transmitting. The safety watchdog in network.rs did decide to
            // release it, but that command was queued against a dead port and
            // then thrown away by the drain above, and nothing asserted a known
            // state when the port came back. The only remaining brake was the
            // radio's own time-out timer, which was set to ten minutes.
            //
            // Through the queue and with the counter, exactly like the
            // time-out release: the queue makes it a full release (the
            // auto-DATA mode restore rides along), and the counter is what
            // makes network.rs let go of the TX lock and tell the client - so
            // the button on the screen matches the radio instead of staying
            // red over a transmission that has stopped.
            //
            // Only when WE had it keyed. A radio being worked locally with its
            // own microphone is none of our business, and forcing RX there
            // would cut the operator off.
            let (keyed_by_us, auto_dfm) = {
                let st = status.lock().unwrap();
                (st.ptt_commanded, st.auto_dfm_active)
            };
            if super::release_on_reopen(keyed_by_us) {
                log::error!(
                    "{} SAFETY: the port came back while ThetisLink had this radio keyed; releasing PTT",
                    prefix
                );
                {
                    let mut st = status.lock().unwrap();
                    st.auto_release = st.auto_release.wrapping_add(1);
                }
                let _ = self_tx.send(YaesuCmd::SetPtt(false));
            } else if super::mode_back_on_reopen(keyed_by_us, auto_dfm) {
                // The time-out let a press go while the port was away: its auto-DATA mode is
                // still owed, and without this the next PTT-off of anyone writes it. The mode
                // alone: we did not key this radio, so no PTT-off goes to it.
                info!("{} auto-DATA: the port came back owing the mode of a press that ended away; its mode back", prefix);
                let _ = self_tx.send(YaesuCmd::AutoDataModeBack);
            }
        } else {
            info!("{} serial connected on {} @ {} baud", prefix, port_name, baud);
            // Counted so a later symptom can name its likely cause. See
            // `two_slot_hint`: two ports can be one radio, and then the two
            // pollers talk over each other.
            super::ACTIVE_CAT_SLOTS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            struct SlotGuard;
            impl Drop for SlotGuard {
                fn drop(&mut self) {
                    super::ACTIVE_CAT_SLOTS.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
                }
            }
            let _slot_guard = SlotGuard;
            ever_connected = true;
        }
        disconnect_logged = false;

        // Bring-up probe: once after each successful open, dump the
        // raw ID;/IF;/MD0;/FA; + one parse summary. Makes it live
        // visible whether the radio parses as 991A structure or where it deviates.
        //
        // And when the radio names a model this build knows, that names wins over
        // whatever was assumed. The 991A fallback exists for a radio that was OFF
        // during startup detection; an FTX-1 switched on later used to be driven
        // a whole session in the 991A dialect - dead Mem+/Mem-, a memory list of
        // zero channels - with nothing but a warning nobody sees. Everything
        // model-specific in this thread reads `model` per iteration, so adopting
        // here, before the per-connect reads below, corrects all of it.
        let probed = bringup_probe(&mut port, &prefix, model);
        if let Some(detected) = probed {
            if detected != model {
                model = detected;
                prefix = model.tag(slot);
                model_shared.store(model.as_code(), std::sync::atomic::Ordering::Relaxed);
                // Everything we read from the radio that just left: its PC
                // KEYING original (putting it back at exit would write it to
                // this model's address, unread), its memory and
                // menu dumps, and its transmit time-out. See
                // YaesuState::forget_previous_radio for why that list lives
                // next to the fields and not here.
                status.lock().unwrap().forget_previous_radio();
                info!("{} dialect adopted from the radio's own ID", prefix);
            }
        }

        // Is the radio awake? A set on standby keeps its CAT port alive and
        // answers `PS;` - that is the whole basis of the power button - but
        // answers nothing else. Asking it anything now returns empty strings
        // that get logged as failures and stored as zeroes ("max-TX-power EX:
        // HF=0 50M=0 ...", "snapshot partial (0/4)"), which is worse than not
        // asking: the session then starts with values nobody can trust.
        let awake = cat_query(&mut port, "PS;").contains("PS1");
        // A radio on standby did not answer `ID;` either, so the model this
        // session runs on is still an assumption. The poll loop asks again once
        // the radio is switched on (`model_check_due`).
        let model_confirmed = model_confirmed_at_connect(probed, awake);
        if !awake {
            info!(
                "{} the radio is on standby: reading nothing from it until it is switched on",
                prefix
            );
            status.lock().unwrap().power_on = false;
        }

        // 991A SSB/AM USB TX routing is session-owned: snapshot only the menus
        // TL may temporarily change, then restore those exact values later. Do
        // not force a factory/default hand-mic state at connect; users may have
        // a custom normal setup (for example a USB microphone on the radio).
        let ft991a_usb_routing_snapshot = if !matches!(model, RadioModel::Ftx1) && awake {
            Some(Ft991aUsbRoutingSnapshot::read(&mut port, &prefix))
        } else {
            // No snapshot rather than a snapshot of nothing: the restore path
            // already refuses to put back values it never read, and that is the
            // right outcome for a radio that was asleep when we looked.
            None
        };

        // 991A per-band max TX power from the EX menu:
        // EX137 HF, EX138 50M, EX139 144M, EX140 430M (watt). Determines the client
        // slider range per band. FTX-1: head-max via tx_power_max().
        if !matches!(model, RadioModel::Ftx1) && awake {
            let rd = |port: &mut Box<dyn serialport::SerialPort>, ex: u16, name: &str| {
                read_ex_menu_value(port, &prefix, ex, name)
                    .and_then(|v| v.trim().parse::<u8>().ok())
                    .unwrap_or(0)
            };
            let hf = rd(&mut port, 137, "HF TX MAX POWER");
            let m50 = rd(&mut port, 138, "50M TX MAX POWER");
            let m144 = rd(&mut port, 139, "144M TX MAX POWER");
            let m430 = rd(&mut port, 140, "430M TX MAX POWER");
            if let Ok(mut s) = status.lock() {
                s.max_pwr_hf = hf; s.max_pwr_50 = m50; s.max_pwr_144 = m144; s.max_pwr_430 = m430;
            }
            info!("{} 991A max-TX-power EX: HF={} 50M={} 144M={} 430M={} (0=not read -> default)",
                prefix, hf, m50, m144, m430);
        }

        // FTX-1 firmware versions, once per connect. RT Systems documents 1.08 as the
        // minimum for programming this radio, and an update changes what CAT does - so
        // they belong in the log rather than in an open question.
        // CAT OM page 26 as printed, page 27 of the PDF: VE FIRMWARE VERSION, read
        // `VE P1;` with P1 0 = MAIN CPU, 1 = DISPLAY CPU, 2 = SDR, 3 = DSP (4 = SPA-1
        // and 5 = FC-80 only with that option, so not asked). The answer is
        // `VE P1 P2P2P2P2;`. Not on standby: the radio answers only `PS;` then (above).
        if matches!(model, RadioModel::Ftx1) && awake {
            for (p1, part) in FTX1_FIRMWARE_PARTS {
                let cmd = format!("VE{p1};");
                let v = cat_query(&mut port, &cmd);
                let v = v.trim();
                match firmware_answer(p1, v) {
                    FirmwareAnswer::None => warn!("{} firmware version: no answer to {}", prefix, cmd),
                    FirmwareAnswer::Other => {
                        warn!("{} firmware ({}): not an answer to {}: [{}]", prefix, part, cmd, v.escape_debug())
                    }
                    FirmwareAnswer::Version => info!("{} firmware ({}): [{}]", prefix, part, v.escape_debug()),
                }
            }
        }

        // Rebuild audio streams unconditionally after each successful open.
        // On cold-start (Yaesu was off when new() ran) the USB
        // audio device only becomes available here; on mid-runtime reconnect
        // the device may have disappeared briefly.
        //
        // The Yaesu FT-991A presents the capture and output side of its
        // USB Audio CODEC as two separate cpal devices that just barely
        // do not become enumerable simultaneously. In practice capture
        // becomes available ~100-300 ms earlier than output; a back-to-back
        // build of capture first and then output then fails with
        // "device is no longer available" on the output side. That is why
        // the output build below retries a few times with a short
        // delay between attempts.
        if let Some(ref dev) = audio_device {
            // The streams of the start, or of the open before, hold the card on Linux: let go first.
            let_go_of_audio(&capture_stream, &output_stream, &tx_producer);
            // Initial delay: USB audio device may appear after serial port
            std::thread::sleep(Duration::from_secs(1));

            let capture_channel = effective_capture_channel(model, &status);
            match build_capture_stream(dev, rx_audio_tx.clone(), last_audio_time.clone(), &prefix, capture_channel) {
                Ok((stream, rate)) => {
                    capture_stream.opened(stream, rate);
                    info!("{} audio capture reconnected", prefix);
                }
                Err(e) => warn!("{} audio capture reconnect failed: {}", prefix, e),
            }
            // Output-stream retry loop: up to 5 attempts, 500 ms between each.
            // Logs only the final status (ok or the last error) -
            // intermediate attempts stay on debug to keep the server log
            // quiet.
            let mut output_ok = false;
            let mut last_err: Option<String> = None;
            let out_dev = output_device.as_deref().unwrap_or(dev.as_str());
            for attempt in 1..=5 {
                // The sound card counts its gaps for the radio's over line (build 263).
                let gaps = timing_of(&status).output_gaps();
                match build_output_stream(out_dev, tx_producer.clone(), gaps, &prefix) {
                    Ok((stream, rate)) => {
                        output_stream.opened(stream, rate);
                        if attempt == 1 {
                            info!("{} audio output reconnected", prefix);
                        } else {
                            info!("{} audio output reconnected (attempt {})", prefix, attempt);
                        }
                        output_ok = true;
                        break;
                    }
                    Err(e) => {
                        log::debug!(
                            "{} audio output attempt {}/5 failed: {}",
                            prefix, attempt, e
                        );
                        last_err = Some(e.to_string());
                        std::thread::sleep(Duration::from_millis(500));
                    }
                }
            }
            // The streams before were let go above, so none is open here when this fails.
            if !output_ok {
                warn!(
                    "{} audio output open failed after 5 attempts: {}; keeps retrying in the background every 5s until the device is free",
                    prefix, last_err.unwrap_or_else(|| "unknown".to_string())
                );
            }
        }

        {
            let mut s = status.lock().unwrap();
            s.connected = true;
        }

        // Run poll loop until disconnect (with audio watchdog)
        yaesu_poll_loop(
            port, &cmd_rx, &self_tx, &status, &memory_data, &menu_data,
            &audio_device, &output_device, &rx_audio_tx, &capture_stream, &output_stream, &tx_producer, &last_audio_time,
            model, &alive, slot, &prefix, ft991a_usb_routing_snapshot, model_confirmed,
        );

        {
            let mut s = status.lock().unwrap();
            s.connected = false;
            s.power_on = false;
            // A radio that is gone loads nothing; the next session starts over
            // (and its first `loading` line is a real one, not a stale "done").
            s.loading = 0;
        }
    }
}

/// The radio's audio streams closed, and the transmit ring with them, before any new one is opened: on
/// Linux `hw:` gives the card to one user, so a stream opened while the old one still holds it never finds
/// the card, and the radio stays silent until a restart. Every open of a running radio calls this: each
/// open of the port, the port lost, and the audio watchdog. Both on purpose, also when the output is on
/// another card than the capture: one rule for every open. The price, in the watchdog: while the capture
/// stays dead, each rebuild (every 15 s) also cuts a working output for as long as its two closes and two
/// opens take.
fn let_go_of_audio(capture_stream: &StreamHolder, output_stream: &StreamHolder, tx_producer: &Mutex<Option<ringbuf::HeapProd<f32>>>) {
    capture_stream.close();
    output_stream.close();
    *tx_producer.lock().unwrap() = None;
}

/// The radio's transmit timing (build 163, `tx_timing`).
fn timing_of(status: &Arc<Mutex<YaesuState>>) -> crate::yaesu::tx_timing::TxTiming {
    status.lock().unwrap().tx_timing.clone()
}

/// How full the transmit ring is, in items, and its capacity (build 164).
fn tx_ring_fill(tx_producer: &Arc<Mutex<Option<ringbuf::HeapProd<f32>>>>) -> (usize, usize) {
    tx_ring_fill_now(tx_producer)
}

/// The same, for the tail wait's reader.
fn tx_ring_fill_now(tx_producer: &Arc<Mutex<Option<ringbuf::HeapProd<f32>>>>) -> (usize, usize) {
    use ringbuf::traits::Observer;
    tx_producer
        .try_lock()
        .ok()
        .and_then(|g| g.as_ref().map(|p| (p.occupied_len(), p.capacity().get())))
        .unwrap_or((0, 2))
}

/// Inner serial polling loop. Returns when connection is lost or channel closes.
fn yaesu_poll_loop(
    mut port: Box<dyn serialport::SerialPort>,
    cmd_rx: &mpsc::Receiver<YaesuCmd>,
    self_tx: &mpsc::Sender<YaesuCmd>,
    status: &Arc<Mutex<YaesuState>>,
    memory_data: &Arc<Mutex<Option<String>>>,
    menu_data: &Arc<Mutex<Option<String>>>,
    audio_device: &Option<String>,
    output_device: &Option<String>,
    rx_audio_tx: &crate::queue_report::QuietTx<(u32, Vec<f32>)>,
    capture_stream: &Arc<StreamHolder>,
    output_stream: &Arc<StreamHolder>,
    tx_producer: &Arc<Mutex<Option<ringbuf::HeapProd<f32>>>>,
    last_audio_time: &Arc<std::sync::atomic::AtomicU64>,
    model: RadioModel,
    alive: &Arc<std::sync::atomic::AtomicBool>,
    // Which slot this radio sits in - the key its kept tones are filed under.
    slot: u8,
    prefix: &str,
    mut ft991a_usb_routing_snapshot: Option<Ft991aUsbRoutingSnapshot>,
    // False when the radio was on standby at connect: it answered neither
    // `ID;` nor anything else, so `model` is the startup assumption.
    mut model_confirmed: bool,
) {
    let mut read_buf = String::new();
    let mut cat_monitor_on = false;
    // A release asked for in an earlier session never reached the radio; the
    // release that follows now is a safety release and must not wait for it.
    timing_of(status).forget_release();
    // Diagnostic switch, deliberately not in the UI: it turns Auto Information
    // on at the radio and writes every CAT frame to the log, which is useful for
    // one evening of investigation and noise for everything else.
    //   set THETISLINK_CAT_MONITOR=1  before starting the server
    if std::env::var("THETISLINK_CAT_MONITOR").map(|v| v != "0").unwrap_or(false) {
        status.lock().unwrap().cat_monitor = true;
        info!("{} CAT monitor armed via THETISLINK_CAT_MONITOR", prefix);
    }
    let mut raw_buf = [0u8; 256];
    let mut last_full_poll = Instant::now()
        .checked_sub(Duration::from_secs(1))
        .unwrap_or_else(Instant::now);
    let mut last_smeter_poll = Instant::now();
    let mut last_response = Instant::now();
    let mut last_output_retry = Instant::now();
    // Whether the operator has been told, once, that this radio cannot transmit.
    // The retry itself is silent on repeat - but silence about a dead TX path is
    // worse than noise, and the log used to manage both at once: 119 repeats of
    // an intermediate fallback notice, and not one line saying what it cost.
    let mut output_failure_reported = false;
    // Warn-once guards: prevent 500 ms-poll log spam while they
    // remove the current silent defaults. `warned_modes` = unknown MD codes
    // (one warn per unique char); `warned_short_if` = deviating IF length (one warn).
    let mut warned_modes: HashSet<char> = HashSet::new();
    let mut warned_short_if = false;
    // Read the memory channels ONCE per radio connect, rather than once per
    // CLIENT connect. Walking 117 channels takes ~0.6s (991A) / ~1.4s (FTX-1) and
    // blocks every other CAT command on this single-threaded loop for that whole
    // time; doing it again for each client repeats work whose answer has not
    // changed. Clients are served from the copy this fills (`last_memory_blob`).
    // What is traded away is freshness: a channel edited on the radio's own front
    // panel is not noticed until "Read radio" is pressed.
    // FTX-1 tone keeper. The radio cannot STORE a tone per memory channel over CAT -
    // measured from both sides - but
    // it does accept one for the channel it is sitting on, and keeps it until the next
    // channel change. So re-apply it on every change: the operator's list then decides
    // what the radio actually transmits, which is what the tone is for.
    //
    // What this is not: it does not write to the memory bank, and it only holds while
    // ThetisLink is connected. Take TL away and the radio falls back to whatever is
    // stored in the channel.
    let mut tone_keeper_last: Option<u16> = None;
    // When we asked the radio to transmit. The PTT watchdog below needs it for both
    // of its checks; `None` = we are not asking for TX.
    let mut ptt_on_at: Option<Instant> = None;
    let mut auto_read_pending = true;
    // The per-channel tones are not in the bulk read (P9 is fixed "00"), so without
    // this a freshly connected client sees a list without tones. Read them once here
    // too, right after the memory list they depend on. Side effect worth knowing: the
    // radio briefly steps through the channels that have a tone mode and returns to
    // where it was - a handful of repeater channels, not the whole bank.
    let mut auto_tones_pending = true;
    // The EX/menu values follow the same rule, but LAST: an operator looks at the
    // memory list first, and the FTX-1 EX scan occupies the CAT link for seconds.
    let mut auto_menu_pending = true;
    // The FTX-1's menu, read one item at a time between other traffic
    // (memory::Ftx1MenuScan, build 141), and when it last took a step.
    let mut ftx1_menu_scan: Option<crate::yaesu::memory::Ftx1MenuScan> = None;
    let mut menu_scan_last_step = Instant::now();
    // A command that arrived during a batch of the scan, which stopped for it
    // (build 283): it goes first on the next turn. And how often that happened
    // in this scan, for its last line.
    let mut waiting_cmd: Option<YaesuCmd> = None;
    let mut scan_made_way: u32 = 0;
    // ...but not on the first iteration. The read needs to know which memory the
    // radio is on (the per-channel CTCSS tone is not in the bulk read; only the
    // current channel's tone can be fetched, via CN), and that comes from the IF
    // answer to the 500ms full poll, which has not been parsed yet at t=0. Let the
    // radio and the poll loop settle first - the same ~1.5s the FTX-1 auto-read
    // already waits for.
    let session_start = Instant::now();

    loop {
        // Same check as the reconnect loop above, for a session already running
        // when its radio is dropped.
        if !alive.load(std::sync::atomic::Ordering::Relaxed) {
            info!("{} no longer in use, closing the port", prefix);
            return;
        }
        // Read available serial data - only what is there. A read on an idle
        // line waits for the port's 100 ms time-out, and a PTT that arrived
        // meanwhile waited with it: 35-146 ms from request to TX1 on the 991A
        // against ~20 on Thetis (build 165).
        // The time-out itself stays for `cat_query` and the scans, which do
        // wait for an answer.
        if port.bytes_to_read().map_or(true, |n| n > 0) {
            match port.read(&mut raw_buf) {
                Ok(n) if n > 0 => {
                    if let Ok(s) = std::str::from_utf8(&raw_buf[..n]) {
                        read_buf.push_str(s);
                        last_response = Instant::now();
                    }
                }
                Ok(_) => {}
                Err(ref e) if e.kind() == std::io::ErrorKind::TimedOut => {}
                Err(e) => {
                    warn!("{} serial read error: {}", prefix, e);
                    return;
                }
            }
        }

        // Detect unresponsive radio (e.g. power supply removed while USB still connected).
        // Baud hint in the line: the operator sees immediately whether a silent radio
        // may be a baud mismatch between radio-menu and config.
        if last_response.elapsed().as_secs() >= 5 {
            warn!("{} no CAT response for 5s: disconnecting (check baud radio-menu vs config)", prefix);
            return;
        }

        // CAT monitor: mirror every complete frame to the log before parsing,
        // and keep Auto Information in step with the flag. With AI on the radio
        // reports what IT changes - front-panel included - which is how we can
        // see what a control on the set actually sends.
        {
            let want = status.lock().unwrap().cat_monitor;
            if want != cat_monitor_on {
                cat_monitor_on = want;
                let _ = cat_query(&mut port, if want { "AI1;" } else { "AI0;" });
                info!("{} CAT monitor {}", prefix, if want { "ON (AI1)" } else { "off (AI0)" });
            }
            if cat_monitor_on {
                let mut rest = read_buf.as_str();
                while let Some(i) = rest.find(';') {
                    info!("{} CAT-MON < {}", prefix, &rest[..=i]);
                    rest = &rest[i + 1..];
                }
            }
        }

        // Parse complete responses (terminated by ';')
        parse_responses(&mut read_buf, status, prefix, model, &mut warned_modes, &mut warned_short_if);

        // PTT watchdog: ThetisLink must not keep transmitting after the radio has
        // stopped. Nothing here polls anything extra - both signals are already in
        // hand - and nothing here runs on the PTT-on path, so keying stays as fast
        // as it was.
        //
        // Two independent reasons to let go, because they cover different failures:
        //
        //   the radio says so   the FTX-1 reports its real TX state in RI P4, which
        //                       the 200 ms poll already reads. This catches ANY cause
        //                       - the time-out timer, a fault, a hand on the set - and
        //                       is the truthful signal. The FT-991A has no reliable
        //                       equivalent (its `TX;` was measured unreliable), so it
        //                       gets nothing from this half.
        //
        //   the timer ran out   both models expose their TX time-out timer in the EX
        //                       menu, which is read once at connect. Knowing the limit,
        //                       we can stop just before the radio does instead of
        //                       finding out afterwards. This is the only half that
        //                       covers the FT-991A.
        //
        // Armed and disarmed ONLY by the SetPtt handler below (and by the release
        // here). Deliberately NOT gated on `tx_active`: that field is overwritten
        // by the radio's own `TX;` answer, and the FT-991A's `TX;` was measured
        // unreliable - one spurious "TX off" mid-transmission would silently
        // disarm the only net that radio has. Whether WE are asking for TX is
        // something we know without asking the radio.
        if let Some(since) = ptt_on_at {
            let (tot, streak) = {
                let s = status.lock().unwrap();
                (s.tot_minutes, s.radio_rx_streak)
            };
            // A run of four, not one: a single garbled or stale RI answer must
            // never cut a live transmission. At the 200 ms fast poll that is under
            // a second, and the radio has already stopped by then anyway.
            let radio_dropped = matches!(model, RadioModel::Ftx1)
                && since.elapsed() >= Duration::from_millis(1500)
                && streak >= 4;
            // Just under the limit rather than on it, so we are first and the
            // operator hears a clean end instead of a cut.
            let timer_due = tot > 0
                && since.elapsed() >= Duration::from_secs(tot as u64 * 60).saturating_sub(
                    Duration::from_millis(1500));
            if radio_dropped || timer_due {
                if radio_dropped {
                    warn!(
                        concat!(
                            "{} the radio stopped transmitting on its own (RI P4); ",
                            "releasing PTT; a time-out timer, a fault or the set's own ",
                            "PTT will do this",
                        ),
                        prefix,
                    );
                } else {
                    warn!(
                        concat!(
                            "{} the radio's {}-minute TX time-out timer is about to ",
                            "expire: releasing PTT",
                        ),
                        prefix, tot,
                    );
                }
                ptt_on_at = None;
                // Say so as well as do it.
                //
                // Unkeying the radio leaves the session holding this client as the
                // owner and the client believing it transmits - so it keeps sending
                // TX audio at a radio that is off, and its button stays red. The
                // network layer watches this counter and does both halves.
                {
                    // One lock, not two. Written as a single assignment first,
                    // which compiles and then deadlocks the polling thread the
                    // moment it fires: both guards are alive at once and this
                    // mutex is not reentrant. Nothing would have caught that
                    // before the radio froze.
                    let mut st = status.lock().unwrap();
                    st.auto_release = st.auto_release.wrapping_add(1);
                }
                // Through the queue, not inline: the release then does everything a
                // normal release does.
                let _ = self_tx.send(YaesuCmd::SetPtt(false));
            }
        }

        // Keep the FTX-1's tone in step with the list (see `tone_keeper_last`).
        //
        // Not while the connect-time reads are still coming in. The list at that
        // moment is whatever the radio just gave, and for this radio that is
        // exactly the value it cannot keep - so the keeper would write 100.0 Hz
        // onto a channel the operator had set to 77.0, moments before the kept
        // tones arrive and say so (seen at a station on 2026-08-12). Waiting
        // costs a second; writing the wrong tone costs a repeater contact.
        if matches!(model, RadioModel::Ftx1) && !auto_read_pending && !auto_tones_pending {
            let (in_memory, ch, tx) = {
                let st = status.lock().unwrap();
                (st.vfo_select == 1, st.memory_channel, st.on_the_air())
            };
            if !in_memory || ch == 0 {
                tone_keeper_last = None; // out of memory mode: apply again on return
            } else if !tx && tone_keeper_last != Some(ch) {
                let blob = status.lock().unwrap().last_memory_blob.clone();
                if let Some(b) = blob {
                    if let Some((num, is_dcs, mode)) =
                        crate::yaesu::memory::tone_wanted_for_channel(&b, ch)
                    {
                        let ct = crate::yaesu::memory::ftx1_tone_mode_to_ct_pub(mode);
                        let _ = port.write_all(format!("CT0{};", ct).as_bytes());
                        std::thread::sleep(Duration::from_millis(30));
                        let p2 = if is_dcs { 1 } else { 0 };
                        let _ = port.write_all(format!("CN0{}{:03};", p2, num).as_bytes());
                        info!("{} channel {}: tone re-applied from the list (CT0{} CN0{}{:03})",
                              prefix, ch, ct, p2, num);
                    }
                    // Only mark it done when there WAS a list to consult; otherwise
                    // retry on the next pass, once the list has arrived.
                    tone_keeper_last = Some(ch);
                }
            }
        }

        // Nothing is read from a radio that is in standby, and this is not
        // politeness - it is what makes the power button work.
        //
        // A radio on standby keeps its CAT port alive (that is how `PS1;` can
        // wake it) but answers nothing else. The connect-time reads then walk
        // 117 memory channels, 20 tones and 153 menu items into timeouts, which
        // takes over a minute, and an operator pressing "power on" in that
        // minute has their command sit in the queue behind it. Measured twice
        // at a station: click at 22:57:40, radio actually woke at 22:59:01, and
        // the log in between is nothing but "did not confirm channel N"
        // (2026-08-12). The reads keep their turn - `power_on` going true is
        // what releases them.
        let radio_is_on = status.lock().unwrap().power_on;
        // No long read begins under a transmission: it holds this thread, and
        // a PTT-off would wait behind it (tx_start_refusal is the other half).
        // The reads keep their turn and start once the radio is back on receive.
        let on_air = status.lock().unwrap().on_the_air();
        // The radio was on standby at connect and is on now: ask its model
        // BEFORE the reads below, which read in the dialect of `model`. A
        // different model ends this session; the reconnect adopts it in the one
        // place that adopts a model (the bring-up probe in the reconnect loop),
        // with everything that goes with it - the capture channel, the
        // per-connect reads, forget_previous_radio.
        if model_check_due(model_confirmed, radio_is_on, on_air) {
            model_confirmed = true;
            // The probe drains the port, and the poll's answers may still be
            // coming: let them land in the poll's buffer first, whole frames
            // and all (build 56).
            settle_line(&mut port, &mut read_buf);
            match switch_on_model(model, bringup_probe(&mut port, prefix, model)) {
                SwitchOnModel::Confirmed => {
                    info!("{} switched on: ID; confirms {:?}", prefix, model);
                }
                // bringup_probe has said why (no answer, unknown code, out of step).
                SwitchOnModel::Unknown => {}
                SwitchOnModel::Differs(detected) => {
                    warn!(
                        "{} switched on: the radio reports {:?}, not the assumed {:?}; reconnecting to adopt its dialect",
                        prefix, detected, model
                    );
                    if !matches!(model, RadioModel::Ftx1) {
                        restore_991a_usb_routing_snapshot(
                            &mut port,
                            prefix,
                            ft991a_usb_routing_snapshot.as_ref(),
                            Ft991aUsbRoutingScope::All,
                            "reconnecting to adopt the radio's model",
                        );
                    }
                    return;
                }
            }
        }
        let incoming = if let Some(cmd) = waiting_cmd.take() {
            Ok(cmd)
        } else if auto_read_pending
            && radio_is_on
            && !on_air
            && session_start.elapsed() >= Duration::from_millis(1500)
        {
            auto_read_pending = false;
            info!("{} reading the memory channels once, now the radio is up", prefix);
            Ok(YaesuCmd::ReadAllMemories)
        } else if auto_tones_pending && !auto_read_pending && radio_is_on && !on_air {
            auto_tones_pending = false;
            // Only meaningful if the memory read produced something; the tone walk
            // needs that list to know which channels have a tone mode at all.
            if status.lock().unwrap().last_memory_blob.is_some() {
                info!("{} reading the memory tones once, now the radio is up", prefix);
                Ok(YaesuCmd::ReadMemoryTones)
            } else {
                cmd_rx.try_recv()
            }
        } else if auto_menu_pending && !auto_read_pending && !auto_tones_pending && radio_is_on && !on_air {
            auto_menu_pending = false;
            info!("{} reading the EX settings once, now the radio is up", prefix);
            Ok(YaesuCmd::ReadAllMenus)
        } else {
            cmd_rx.try_recv()
        };
        // What is still to be read, and what is read now: the client says so
        // in the radio's window while the CAT port is this busy. Pending
        // reads count only while the radio is on - they wait for that, and
        // "loading" for a radio that is off would be untrue. An explicit
        // read (a client asking for the memories) counts while it runs.
        let loading = loading_bits(
            radio_is_on,
            auto_read_pending,
            auto_tones_pending,
            auto_menu_pending,
            // A read refused under a transmission does not run, so it does not
            // count (it flashed "loading" in the log).
            match &incoming {
                Ok(YaesuCmd::ReadAllMemories) if !on_air => sdr_remote_core::protocol::YAESU_LOADING_MEMORIES,
                Ok(YaesuCmd::ReadMemoryTones) if !on_air => sdr_remote_core::protocol::YAESU_LOADING_TONES,
                Ok(YaesuCmd::ReadAllMenus) if !on_air => sdr_remote_core::protocol::YAESU_LOADING_MENUS,
                _ => 0,
            // The scan counts while the radio is on, like the pending reads.
            } | if ftx1_menu_scan.is_some() && radio_is_on { sdr_remote_core::protocol::YAESU_LOADING_MENUS } else { 0 },
        );
        let was = std::mem::replace(&mut status.lock().unwrap().loading, loading);
        if was != loading {
            // What the client shows in the radio's window, for a field log.
            info!("{} loading: {:03b} (memories=1 tones=2 menus=4){}", prefix, loading, if loading == 0 { ", done" } else { "" });
        }
        match incoming {
            // A read a client asked for, under a transmission: refused, for
            // the reason above. The client's copy stays what it was.
            Ok(YaesuCmd::ReadAllMemories | YaesuCmd::ReadAllMenus) if on_air => {
                warn!("{} read refused: radio is on the air (transmitting or keyed for CW)", prefix);
            }
            Ok(YaesuCmd::ReadAllMemories) => {
                info!("{} reading all memory channels...", prefix);
                // The per-memory CTCSS tone is not in the bulk read (P9 is fixed
                // "00"); only the channel the radio is actually sitting on can be
                // read, via CN. In VFO mode CN describes the VFO, so pass None.
                let current_mem_ch = {
                    let st = status.lock().unwrap();
                    if st.vfo_select == 1 { Some(st.memory_channel) } else { None }
                };
                let mem_result = match model {
                    // FTX-1 splits freq (MR) and name (MT), 5-digit channels.
                    RadioModel::Ftx1 => read_all_memories_ftx1(&mut port, current_mem_ch),
                    _ => read_all_memories(&mut port, current_mem_ch),
                };
                match mem_result {
                    Ok(tab_text) => {
                        // Carry over the tones we already knew. The bulk read cannot
                        // fetch them (P9 is fixed "00"), so a fresh read has the tone
                        // columns empty - which silently threw away the tones every
                        // time anyone pressed "read radio", or an older client asked
                        // for a read on connect. Only for channels whose frequency is
                        // unchanged: a reprogrammed channel keeps no old tone.
                        let tab_text = {
                            let previous = status.lock().unwrap().last_memory_blob.clone();
                            match previous {
                                Some(prev) => {
                                    let old_freqs = crate::yaesu::memory::freqs_from_blob(&prev);
                                    let new_freqs = crate::yaesu::memory::freqs_from_blob(&tab_text);
                                    let keep: Vec<_> = crate::yaesu::memory::tones_from_blob(&prev)
                                        .into_iter()
                                        .filter(|(ch, _, _)| {
                                            let o = old_freqs.iter().find(|(c, _)| c == ch).map(|(_, f)| f);
                                            let n = new_freqs.iter().find(|(c, _)| c == ch).map(|(_, f)| f);
                                            o.is_some() && o == n
                                        })
                                        .collect();
                                    if keep.is_empty() {
                                        tab_text
                                    } else {
                                        info!("{} kept {} known tone(s) across the read", prefix, keep.len());
                                        // Carry-over: these ARE the list's tones going
                                        // back on, so they overwrite.
                                        crate::yaesu::memory::merge_tones_into_blob(&tab_text, &keep, false, prefix)
                                    }
                                }
                                None => tab_text,
                            }
                        };
                        let count = tab_text.lines().count() - 1;
                        info!("{} read {} memory channels", prefix, count);
                        // Persist the filled channel numbers (first column) so
                        // Mem+/Mem- can skip empties - memory_data itself is taken
                        // when sent to the client.
                        adopt_memory_list(&tab_text, &status, &memory_data);
                    }
                    // On "radio not responding" (standby/off) do NOT clobber: we
                    // return Err -> memory_data stays unchanged, so the client
                    // keeps its loaded list instead of getting an empty list.
                    Err(e) => warn!("{} memory read failed: {}", prefix, e),
                }
                last_response = Instant::now();
                last_full_poll = Instant::now();
                last_smeter_poll = Instant::now();
            }
            Ok(YaesuCmd::ReadMemoryTones) => {
                // Only worth doing for channels that actually have a tone mode,
                // so the radio steps through a handful of repeater channels
                // rather than the whole bank.
                let blob = status.lock().unwrap().last_memory_blob.clone();
                match blob {
                    Some(blob) => {
                        let entries = crate::yaesu::memory::tone_channels(&blob);
                        if entries.is_empty() {
                            info!("{} tone read: no channel has a tone mode", prefix);
                        } else if status.lock().unwrap().vfo_select == 2 {
                            // MemTune: a memory channel the operator changed by
                            // hand (the 991A on channel 3, FM, set to CW-L). The
                            // walk ends by recalling that channel, which brings
                            // back what is stored and throws the change away
                            // (field test 2026-09-19 14:53).
                            warn!("{} tone read skipped: the radio is on a memory channel changed by hand (MemTune); recalling channels would undo that", prefix);
                        } else if let Some(_walk) = crate::yaesu::ChannelWalk::begin(&status) {
                            info!("{} reading tones for {} channel(s)...", prefix, entries.len());
                            let ret = {
                                let st = status.lock().unwrap();
                                crate::yaesu::memory::MemoryWriteReturn {
                                    vfo_select: st.vfo_select,
                                    memory_channel: st.memory_channel,
                                    vfo_a_freq: st.vfo_a_freq,
                                }
                            };
                            let is_tx = || status.lock().map(|s| s.on_the_air()).unwrap_or(true);
                            let tones = crate::yaesu::memory::read_memory_tones(
                                &mut port, &entries, ret,
                                matches!(model, RadioModel::Ftx1), &is_tx,
                            );
                            // What the last session held comes first: for this
                            // radio the list is the truth, and a tone it cannot
                            // store is only in that list. The radio's own read
                            // then fills the gaps (a tone set on the front
                            // panel, which does work).
                            let kept = crate::yaesu::tone_store::load(slot, model, prefix);
                            let blob = if kept.is_empty() {
                                blob
                            } else {
                                crate::yaesu::memory::merge_tones_into_blob(
                                    &blob, &kept, false, prefix,
                                )
                            };
                            if !tones.is_empty() || !kept.is_empty() {
                                let merged = crate::yaesu::memory::merge_tones_into_blob(
                                    &blob, &tones, matches!(model, RadioModel::Ftx1), prefix,
                                );
                                status.lock().unwrap().last_memory_blob = Some(merged.clone());
                                // Hand the filled-in list to the client, same route
                                // as a normal memory read.
                                *memory_data.lock().unwrap() = Some(merged.clone());
                                info!("{} tones merged into the memory list", prefix);
                                // The set is holding whatever the tone keeper put
                                // there a moment ago, which was read off a list
                                // that did not have the kept tones in it yet - so
                                // the radio sat on 100.0 Hz while the list said
                                // 77.0 (2026-08-12). Forgetting which channel was
                                // last done makes the keeper apply this list to
                                // the channel the radio is on, now that it is the
                                // right list.
                                tone_keeper_last = None;
                                // And keep what the list now holds, so the next
                                // start begins where this one ended.
                                crate::yaesu::tone_store::save(
                                    slot,
                                    model,
                                    &crate::yaesu::memory::tones_from_blob(&merged),
                                    prefix,
                                );
                            }
                        } else {
                            warn!("{} tone read refused: radio is on the air (transmitting or keyed for CW)", prefix);
                        }
                    }
                    None => warn!("{} tone read: read the memories first", prefix),
                }
                last_response = Instant::now();
                last_full_poll = Instant::now();
                last_smeter_poll = Instant::now();
            }
            Ok(YaesuCmd::WriteAllMemories(tab_text)) => {
                info!("{} writing memory channels...", prefix);
                // Writing a CTCSS tone means recalling that channel (the tone is
                // a current-channel setting), so capture where to put the radio
                // back before anything moves.
                let ret = {
                    let st = status.lock().unwrap();
                    crate::yaesu::memory::MemoryWriteReturn {
                        vfo_select: st.vfo_select,
                        memory_channel: st.memory_channel,
                        vfo_a_freq: st.vfo_a_freq,
                    }
                };
                // A write recalls channels (for the tone) and rewrites memories,
                // which moves the transmit frequency - refuse outright while the
                // radio is transmitting rather than write half a bank.
                let Some(_walk) = crate::yaesu::ChannelWalk::begin(&status) else {
                    warn!("{} memory write refused: radio is on the air (transmitting or keyed for CW)", prefix);
                    continue;
                };
                // The FTX-1 gate. Writing this radio's bank costs every CTCSS tone
                // stored in it: `MW` resets the channel's tone to 100.0 Hz and no CAT
                // command puts it back. That is not a cost to pay by accident, so the
                // write only happens once the operator has accepted it in the server
                // GUI. The FT-991A never reaches this check.
                if matches!(model, RadioModel::Ftx1)
                    && !status.lock().unwrap().ftx1_memory_write_ack
                {
                    warn!(
                        concat!(
                            "{} memory write refused: writing the FTX-1's memory resets the ",
                            "CTCSS tone of every channel it touches to 100.0 Hz, and the radio ",
                            "has no CAT command to put it back. Accept that in the server ",
                            "settings (Yaesu > 'Allow writing FTX-1 memory channels') if you ",
                            "want to write anyway.",
                        ),
                        prefix
                    );
                    // Refusing the RADIO write is not a reason to throw the list away.
                    // On this model the list is what decides the tone anyway: the keeper
                    // applies it on every channel landing, and setting a tone that way is
                    // free - it takes effect and is never stored. So adopt the list and
                    // skip only the part that does damage.
                    //
                    // What this costs is stated where the operator can see it: without
                    // the tick, a frequency or name edited here lives in the server's
                    // list and not in the radio.
                    adopt_memory_list(&tab_text, &status, &memory_data);
                    // This list is now the only place these tones exist, so it
                    // is written down. Without this the operator's work lived
                    // until the next server restart and no further (the fault
                    // two problem reports pinned down on 2026-08-12).
                    crate::yaesu::tone_store::save(
                        slot,
                        model,
                        &crate::yaesu::memory::tones_from_blob(&tab_text),
                        prefix,
                    );
                    info!(
                        concat!(
                            "{} the list is now the server's own (its tones are applied ",
                            "per channel); the radio itself was not written",
                        ),
                        prefix
                    );
                    continue;
                }
                let is_tx = || status.lock().map(|s| s.on_the_air()).unwrap_or(true);
                let write_result = match model {
                    // FTX-1 writes freq via MW + name via MT (both 5-digit).
                    RadioModel::Ftx1 => write_all_memories_ftx1(&mut port, &tab_text, ret, &is_tx),
                    _ => write_all_memories(&mut port, &tab_text, ret, &is_tx),
                };
                match write_result {
                    Ok(count) => {
                        info!("{} wrote {} memory channels", prefix, count);
                        // The list we just wrote IS the truth now, so the server's copy
                        // has to become it. Without this the copy stayed on the values
                        // from before the write, and two things went wrong with it: the
                        // safety net pushed that stale list back over the client within
                        // the minute (the freshly written tone vanished from the table
                        // again), and a later read carried the OLD tones over the new
                        // ones - same channel, same frequency, so the carry-over could
                        // not tell them apart. Written, then overwritten by its own
                        // predecessor.
                        adopt_memory_list(&tab_text, &status, &memory_data);
                    }
                    Err(e) => warn!("{} memory write failed: {}", prefix, e),
                }
                last_response = Instant::now();
                last_full_poll = Instant::now();
                last_smeter_poll = Instant::now();
            }
            Ok(YaesuCmd::RestoreBeforeExit(ack)) => {
                // The server is stopping. The port is open and the radio is
                // answering (this arm only runs in the poll loop), so this is
                // the moment to put back what the session changed.
                if !matches!(model, RadioModel::Ftx1) {
                    if ft991a_usb_routing_snapshot.is_some() {
                        restore_991a_usb_routing_snapshot(
                            &mut port,
                            prefix,
                            ft991a_usb_routing_snapshot.as_ref(),
                            Ft991aUsbRoutingScope::All,
                            "server exit",
                        );
                    } else {
                        // Every change of the routing takes the snapshot first
                        // (apply_991a_usb_routing), so none means none was made.
                        info!("{} 991A USB routing was not changed this session: nothing to put back", prefix);
                    }
                }
                // The PC KEYING menu, if a CW run of this server set it:
                // 060 on the 991A, 020114 on the FTX-1.
                {
                    let original = status.lock().unwrap().cw_pc_keying_original.take();
                    restore_pc_keying(&mut port, prefix, model, original.as_deref());
                }
                // The mode and power of a tune with the radio's own carrier.
                let tune_back = {
                    let mut s = status.lock().unwrap();
                    s.tune_carrier_saved.take().map(|saved| crate::yaesu::tune_carrier::restore(saved, s.tune_carrier_now(), model))
                };
                if let Some(cat) = tune_back {
                    match port.write_all(cat.as_bytes()) {
                        Ok(()) => info!("{} tune carrier: mode and power put back at exit ({})", prefix, cat),
                        Err(e) => warn!("{} tune carrier: put back at exit failed: {}", prefix, e),
                    }
                }
                // This thread did its part; whether the routing came back in
                // full is the restore's own line above ("restored" or "partial").
                info!("{} settings put back before exit", prefix);
                let _ = ack.send(());
            }
            Ok(YaesuCmd::PrepareCwKeying(ack)) => {
                let result = {
                    let known = status.lock().unwrap().cw_pc_keying_original.clone();
                    prepare_pc_keying(&mut port, prefix, model, &mut read_buf, known.as_deref()).map(|original| {
                        status.lock().unwrap().cw_pc_keying_original = original;
                    })
                };
                if let Err(ref why) = result {
                    warn!("{} CW: not ready for keying; {}", prefix, why);
                }
                let _ = ack.send(result);
                last_response = Instant::now();
            }
            Ok(YaesuCmd::ReadAllMenus) if matches!(model, RadioModel::Ftx1) => {
                // FTX-1 EX is hierarchical (P1.P2.P3) and slow to scan: one item
                // at a time, in the gaps (the idle arm below), so nothing waits
                // behind it.
                if ftx1_menu_scan.is_none() {
                    info!("{} reading all menu settings in the background, one at a time...", prefix);
                    ftx1_menu_scan = Some(crate::yaesu::memory::Ftx1MenuScan::new());
                } else {
                    info!("{} menu settings are being read already", prefix);
                }
            }
            Ok(YaesuCmd::ReadAllMenus) => {
                info!("{} reading all menu settings...", prefix);
                let menu_result = read_all_menus(&mut port);
                apply_menu_result(model, prefix, &status, &menu_data, menu_result);
                last_response = Instant::now();
                last_full_poll = Instant::now();
                last_smeter_poll = Instant::now();
            }
            Ok(cmd) => {
                // An EX write of the operator while the menu scan runs: the scan
                // ends with that value (Ftx1MenuScan::note_written).
                if let (Some(scan), YaesuCmd::RawCat(raw)) = (ftx1_menu_scan.as_mut(), &cmd) {
                    if let Some((key, value)) = crate::yaesu::memory::ex_write(raw) {
                        scan.note_written(&key, &value);
                    }
                }
                // Whether this command ENDS our transmission, decided before the
                // match so it can be applied after the write instead of before.
                let ends_our_tx = matches!(cmd, YaesuCmd::SetPtt(false));
                // The original of a tune is let go once its put-back is on the wire: a write that
                // fails keeps it for the next try (the reconnect, or the exit).
                let puts_back_the_tune = matches!(cmd, YaesuCmd::TuneCarrierRestore);
                // A PTT command is timed once it is on the wire (build 163).
                let ptt_cmd = if let YaesuCmd::SetPtt(on) = cmd { Some(on) } else { None };
                // An operator's release first lets the transmit audio play out,
                // as Thetis's tail does (build 164); a safety release goes at
                // once, and the wait is bounded either way.
                // Only the ring is left: the release comes when its frame
                // played, behind the last word (build 282).
                if ptt_cmd == Some(false) && timing_of(status).asked_release() {
                    let timing = timing_of(status);
                    let tail = crate::yaesu::tx_timing::wait_for_tail_now(|| {
                        let (items, capacity) = tx_ring_fill_now(tx_producer);
                        crate::yaesu::tx_timing::queued_ms(items, capacity)
                    });
                    timing.tail_waited(tail);
                }
                let cmd_str = match cmd {
                    // Answered in its own arm above; never reaches this match.
                    YaesuCmd::RestoreBeforeExit(_) => String::new(),
                    YaesuCmd::PrepareCwKeying(_) => String::new(),
                    YaesuCmd::SetFreqA(hz) => {
                        // Memory-mode escape: the 991A/FTX-1 do not accept a direct VFO freq set
                        // in memory mode (vfo_select 1=Memory / 2=MemTune). On a freq change
                        // we copy the channel to VFO-A (MA = MEMORY CHANNEL TO VFO-A; by default
                        // the set thereby leaves memory mode), restore the CURRENT mode (so an
                        // earlier MemTune mode change is not lost - MA copies the STORED
                        // mode), and then set the new freq. This way you slide seamlessly from memory to
                        // VFO. Optimistic vfo_select=0 so fast follow-up steps do not send MA
                        // again (the IF-poll confirms afterwards). MA/MD0 work on both models.
                        let (vfo_sel, cur_mode) = {
                            let s = status.lock().unwrap();
                            (s.vfo_select, s.mode)
                        };
                        if vfo_sel != 0 {
                            {
                                let mut s = status.lock().unwrap();
                                s.vfo_select = 0;
                                // Guard: ignore the next ~15 IF-polls that still
                                // report "Memory" (in-flight/stale) until the radio has
                                // actually performed the MA escape and reports VFO back.
                                s.vfo_escape_pending = 15;
                            }
                            let mc = internal_mode_to_yaesu(cur_mode, model);
                            // `MA` only COPIES the channel into the VFO; on the FTX-1 it
                            // does not leave memory mode, so the radio kept operating from
                            // the channel and put its own frequency back a few seconds
                            // later. Measured, not guessed: the escape guard's own warning
                            // said "radio stayed Memory (P7='1')".
                            //
                            // Leaving is a separate command there - VM P1 P2P2 with P1=0
                            // MAIN and P2=00 VFO (FTX-1 CAT OM 2508-C p27), which is the
                            // parameterised VM, not the bare `VM;` that WRITES a memory.
                            // The FT-991A leaves on `MA` alone and is left as it was.
                            match model {
                                RadioModel::Ftx1 => format!("MA;VM000;MD0{};FA{:09};", mc, hz),
                                _ => format!("MA;MD0{};FA{:09};", mc, hz),
                            }
                        } else {
                            format!("FA{:09};", hz)
                        }
                    }
                    YaesuCmd::SetFreqB(hz) => format!("FB{:09};", hz),
                    YaesuCmd::SetMode(mode) => format!("MD0{};", internal_mode_to_yaesu(mode, model)),
                    YaesuCmd::SetPtt(on) => {
                        // Our own side of the conversation, and deliberately
                        // one-sided: keying is written down before the command
                        // goes out, letting go only after it has.
                        //
                        // The other way round loses exactly the case this flag
                        // exists for. Clearing it here and then failing to write
                        // `TX0;` - which is what happens when the port dies at
                        // the moment the operator lets go - leaves the radio
                        // transmitting while ThetisLink believes it is not, and
                        // then the reconnect never releases it.
                        //
                        // Erring towards "we may still be keying it" costs at
                        // worst one redundant release; erring the other way
                        // costs a transmitter nobody can stop.
                        if on {
                            status.lock().unwrap().ptt_commanded = true;
                        }
                        // Auto-DATA PTT-toggle: in the normal modes the Yaesu does not
                        // route USB-mic audio (well) as a TX modulation source - only in the
                        // DATA variants it does. That is why we switch temporarily to the DATA mode for the
                        // TX cycle, then back:
                        //   FM('4')->DATA-FM('A').
                        // PTT-off restores the original mode.
                        // SSB auto-DATA was removed on 2026-07-04 after operator testing showed
                        // that DATA-LSB/USB is unsuitable for voice TX.
                        // Split TX-toggle and mode-change with a short sleep so
                        // the Yaesu TX transition can complete before the mode change arrives.
                        //
                        // Current flow:
                        //   - Single source of truth: this is the ONLY auto-DFM
                        //     emission point (old network.rs wrapper removed ->
                        //     no more race).
                        //   - !in_memory guard - a mode change in Memory mode forces
                        //     the Yaesu to VFO; skip auto-DFM in Memory mode.
                        //
                        // Memory-restore extension:
                        //   - !in_memory guard removed; auto-DFM also works in Memory.
                        //   - At PTT-on: save memory_channel if in_memory.
                        //   - At PTT-off: after MD04, restore Memory mode via MC<nnn>;.
                        //   - Result: USB-mic TX works in Memory-FM and the operator stays
                        //     after PTT-off in Memory mode on the original channel.
                        let s_lock = status.lock().unwrap();
                        let mode_char = s_lock.mode_char;
                        let was_dfm = s_lock.auto_dfm_active;
                        let in_memory = s_lock.vfo_select == 1;
                        let mem_ch = s_lock.memory_channel;
                        drop(s_lock);

                        // Optimistically set TX state so the RX audio loop mutes immediately
                        // (the TX-poll confirms afterwards). Especially for the FTX-1, which does not
                        // mute its USB-RX in hardware during TX.
                        status.lock().unwrap().tx_active = on;
                        // Start/stop the watchdog's clock alongside the PTT itself.
                        ptt_on_at = if on { Some(Instant::now()) } else { None };
                        if on {
                            // Do not carry an old radio answer into a new transmission.
                            status.lock().unwrap().radio_rx_streak = 0;
                        }

                        // 991A SSB USB TX routing per PTT (hybrid option): switch the 991A
                        // to USB source only during TX, then restore it on PTT-off. FTX-1
                        // keeps its internal auto source selection and is intentionally skipped.
                        // FT-991A AM USB TX routing per PTT: AM has no DATA-AM mode.
                        // AM PORT SELECT stays USB; AM MIC SELECT switches hand mic (MIC)
                        // versus remote audio (REAR). In presence-based mode AM follows
                        // SetSsbRouting as well. FTX-1 does not use these 991A menus.
                        // By name under the lock.
                        let per_ptt = {
                            let st = status.lock().unwrap();
                            PerPttInput {
                                on,
                                power_on: st.power_on,
                                ssb_on_ptt: st.ssb_switch_on_ptt,
                                ftx1: matches!(model, RadioModel::Ftx1),
                                mode_char,
                            }
                        };
                        match per_ptt.routing() {
                            PerPttRouting::Apply(scope) => {
                                apply_991a_usb_routing(&mut ft991a_usb_routing_snapshot, &mut port, prefix, &mut read_buf, scope);
                                std::thread::sleep(Duration::from_millis(30)); // short settle before TX
                            }
                            PerPttRouting::Restore(scope) => {
                                restore_991a_usb_routing_snapshot(
                                    &mut port,
                                    prefix,
                                    ft991a_usb_routing_snapshot.as_ref(),
                                    scope,
                                    if scope == Ft991aUsbRoutingScope::Am { "PTT-off AM" } else { "PTT-off SSB" },
                                );
                            }
                            PerPttRouting::RadioOff => {
                                info!("{} per-PTT USB routing skipped: the radio is off (it would wait on menus that do not answer)", prefix);
                            }
                            PerPttRouting::None => {}
                        }
                        // Map the current mode to the DATA variant used for USB mic TX.
                        // FM only: FM('4')->DATA-FM('A'). SSB->DATA-LSB/USB was reverted:
                        // those DATA modes introduce carrier offset and narrow data filters,
                        // which makes them unsuitable for speech.
                        let data_target = match mode_char {
                            '4' => Some(('A', "DATA-FM")),   // FM -> DATA-FM
                            _ => None,
                        };
                        if on {
                            if let (Some((dch, dname)), false) = (data_target, was_dfm) {
                                // Defensive diagnostic aid: Memory mode with memory_channel=0
                                // means silent memory-loss at PTT-off (no MC-restore).
                                if in_memory && mem_ch == 0 {
                                    warn!("{} auto-DATA: in Memory mode but memory_channel=0; no MC-restore (state possibly not initialized)", prefix);
                                }
                                // To DATA mode first, settle 50ms, then PTT-on. In Memory mode
                                // the MD switch forces to VFO; channel saved + restored after PTT-off.
                                let pre = format!("MD0{};", dch);
                                if let Err(e) = port.write_all(pre.as_bytes()) {
                                    warn!("{} auto-DATA pre-PTT {} failed: {}", prefix, pre, e);
                                    return;
                                }
                                std::thread::sleep(Duration::from_millis(50));
                                let mut s = status.lock().unwrap();
                                s.auto_dfm_active = true;
                                s.auto_dfm_saved_mode = mode_char;
                                s.auto_dfm_saved_memory_channel =
                                    if in_memory && mem_ch > 0 { mem_ch } else { 0 };
                                info!("{} auto-DATA: {} -> {} for PTT-on (memory={}, ch={})",
                                    prefix, mode_char, dname, in_memory, s.auto_dfm_saved_memory_channel);
                                "TX1;".to_string()
                            } else {
                                "TX1;".to_string()
                            }
                        } else if was_dfm {
                            // PTT-off first (Yaesu switches TX off), settle 100ms for the
                            // TX transition, then the original mode back, possibly memory-restore.
                            if let Err(e) = port.write_all(b"TX0;") {
                                warn!("{} auto-DATA pre-MD TX0 failed: {}", prefix, e);
                                return;
                            }
                            std::thread::sleep(Duration::from_millis(100));
                            if !write_auto_dfm_mode_back(&mut port, status, model, prefix, "after PTT-off") {
                                return;
                            }
                            String::new()  // all commands already sent
                        } else {
                            "TX0;".to_string()
                        }
                    }
                    YaesuCmd::SetSsbRouting(on) => {
                        // Presence-based (opt-out): enable 991A SSB/AM USB routing while a
                        // client is present, then restore the session snapshot after ~2 s without a client.
                        // FTX-1 keeps its internal auto source selection, so this command is a no-op for it.
                        if !matches!(model, RadioModel::Ftx1) {
                            if on {
                                apply_991a_usb_routing(&mut ft991a_usb_routing_snapshot, &mut port, prefix, &mut read_buf, Ft991aUsbRoutingScope::All);
                                info!("{} 991A SSB/AM USB routing ON (client present)", prefix);
                            } else {
                                restore_991a_usb_routing_snapshot(
                                    &mut port,
                                    prefix,
                                    ft991a_usb_routing_snapshot.as_ref(),
                                    Ft991aUsbRoutingScope::All,
                                    "no client",
                                );
                            }
                        }
                        String::new()
                    }
                    YaesuCmd::SetAfGain(v) => format!("AG0{:03};", v.min(255)),
                    YaesuCmd::SetTxPower(v) => {
                        // FTX-1 requires the head prefix (PC{head}{nnn}); 991A does not (PC{nnn}).
                        // Server-side clamp on the band/head maximum (tx_power_max) so
                        // a client that ignores the maximum (e.g. older Android slider) can
                        // never drive the radio above its band limit. Floor = 5 W.
                        let (head, maxp) = {
                            let st = status.lock().unwrap();
                            (st.power_head, st.tx_power_max())
                        };
                        crate::yaesu::tune_carrier::power_cat(head, v, maxp)
                    }
                    YaesuCmd::TuneCarrierSet(watts) => {
                        let mut s = status.lock().unwrap();
                        let now = s.tune_carrier_now();
                        match crate::yaesu::tune_carrier::set(now, s.tune_carrier_saved, watts) {
                            Some((saved, cat)) => {
                                if s.tune_carrier_saved.is_none() {
                                    info!(
                                        "{} tune carrier: to FM and {} W for the tune (it had mode {}, {} W{})",
                                        prefix,
                                        crate::yaesu::tune_carrier::clamped(watts, now.max_watts),
                                        saved.mode_char,
                                        saved.watts,
                                        if saved.memory_channel > 0 { format!(", memory channel {}", saved.memory_channel) } else { String::new() }
                                    );
                                } else {
                                    info!("{} tune carrier: to FM and the tune power again, the first original kept", prefix);
                                }
                                s.tune_carrier_saved = Some(saved);
                                // As the poll will read it: the PTT after this sees FM (auto-DATA).
                                s.mode_char = '4';
                                s.mode = yaesu_mode_to_internal('4', model);
                                cat
                            }
                            None => {
                                warn!("{} tune carrier: the radio's power is not read yet: mode and power left as they are", prefix);
                                String::new()
                            }
                        }
                    }
                    YaesuCmd::TuneOverRelease => {
                        // As the time-out below: the counter tells the client, the release goes
                        // through the queue and does all a release does.
                        let mut st = status.lock().unwrap();
                        if st.ptt_commanded {
                            info!("{} tune carrier: the tune is over; PTT off, the client told", prefix);
                            st.auto_release = st.auto_release.wrapping_add(1);
                            drop(st);
                            let _ = self_tx.send(YaesuCmd::SetPtt(false));
                        }
                        String::new()
                    }
                    // The mode an auto-DATA press owes, without a PTT-off: the radio was not keyed
                    // by us when this was asked (`mode_back_on_reopen`). Nothing once the flag is gone
                    // (a radio swap in between), and nothing over a transmission: ours (its own
                    // PTT-off writes the mode) or the radio's own; then the press stays owed.
                    YaesuCmd::AutoDataModeBack => {
                        let owed = {
                            let st = status.lock().unwrap();
                            st.auto_dfm_active && !st.ptt_commanded && !st.reported_tx()
                        };
                        if owed && !write_auto_dfm_mode_back(&mut port, status, model, prefix, "mode back") {
                            return;
                        }
                        String::new()
                    }
                    YaesuCmd::TuneCarrierRestore => {
                        let mut s = status.lock().unwrap();
                        match s.tune_carrier_saved {
                            Some(saved) => {
                                let cat = crate::yaesu::tune_carrier::restore(saved, s.tune_carrier_now(), model);
                                s.mode_char = saved.mode_char;
                                s.mode = yaesu_mode_to_internal(saved.mode_char, model);
                                info!("{} tune carrier: back to mode {} and {} W after the tune", prefix, saved.mode_char, saved.watts);
                                cat
                            }
                            None => String::new(),
                        }
                    }
                    YaesuCmd::SetPower(on) => {
                        if on && status.lock().unwrap().power_on {
                            // Already on: the ritual below holds this thread for
                            // 1.5 s, and a PTT-off of a radio that transmits would
                            // wait behind it.
                            info!("{} power ON asked for a radio that is on: nothing sent", prefix);
                            String::new()
                        } else if on {
                            // Waking a set in standby has a ritual, and a bare
                            // PS1; is not it. FT-991A CAT OM (1711-D, PS): the
                            // power-ON "requires dummy data be initially sent.
                            // Then after one second and before two seconds the
                            // command is sent." Without the dummy and the pause
                            // the radio ignores the command - the operator's
                            // power button then only works after somebody
                            // switched the set on by hand once (field report,
                            // 2026-08-12). The pause blocks this serial thread
                            // alone, and the radio it talks to is off.
                            //
                            // The FTX-1 has no CAT power-ON at all: its PS Set
                            // documents only P1=0, OFF (CAT OM 2508-C). Say so
                            // instead of sending a command the set cannot obey.
                            if matches!(model, RadioModel::Ftx1) {
                                info!(
                                    "{} the FTX-1 cannot be switched ON via CAT (PS knows only OFF): use the set's own switch",
                                    prefix
                                );
                                String::new()
                            } else {
                                if let Err(e) = port.write_all(b";") {
                                    warn!("{} power-on dummy write failed: {}", prefix, e);
                                }
                                std::thread::sleep(Duration::from_millis(1500));
                                "PS1;".to_string()
                            }
                        } else {
                            "PS0;".to_string()
                        }
                    }
                    // MC = memory recall. FTX-1: MAIN/SUB prefix + 5-digit channel
                    // (`MC0{ch:05};`, P1=0=MAIN); 991A: 3-digit (`MC{ch:03};`).
                    // Without the correct form, Mem-/Mem+ do nothing on the FTX-1.
                    YaesuCmd::RecallMemory(ch) => {
                        // Optimistic: a recall puts the set in memory mode, so vfo_select=1
                        // immediately (don't wait for the IF-poll) - otherwise a fast
                        // freq change afterwards does not escape to VFO (stale-state window). The IF-poll confirms.
                        {
                            let mut s = status.lock().unwrap();
                            s.vfo_select = 1;
                            s.vfo_escape_pending = 0; // recall = we WANT memory: no more escape guard
                        }
                        match model {
                            RadioModel::Ftx1 => format!("MC0{:05};", ch),
                            _ => format!("MC{:03};", ch),
                        }
                    },
                    YaesuCmd::SelectVfo(vfo) => {
                        match vfo {
                            0 => "VS0;FT0;".to_string(),  // VFO A: select + TX on A
                            1 => "VS1;FT1;".to_string(),  // VFO B: select + TX on B
                            2 => "SV;".to_string(),        // A<>B swap
                            // V/M. This used to send a bare "VM;" as a "toggle". It is
                            // not one: both CAT manuals give it as a WRITE.
                            //   FTX-1  p26: VM  MAIN-SIDE TO MEMORY CHANNEL
                            //   991A   p18: VM  VFO-A TO MEMORY CHANNEL
                            // One click on that button therefore overwrote a memory
                            // channel with whatever the VFO happened to hold. (The
                            // FTX-1's VM0nn; WITH parameters is a different command on
                            // the same page - that one switches VFO/memory mode and is
                            // what the memory write uses.)
                            //
                            // A toggle that writes nothing: entering memory is a plain
                            // recall of the current channel, and leaving it starts with
                            // `MA;` (MEMORY CHANNEL TO VFO-A / to MAIN-side) on both
                            // radios. But `MA` only COPIES: the 991A leaves memory
                            // operation on it, the FTX-1 does not and needs `VM000;`
                            // (P1=0 MAIN, P2=00 VFO - FTX-1 CAT OM 2508-C p27) as well.
                            // Without it the button appeared to work and the radio then
                            // put the channel's own frequency back, the same defect the
                            // frequency escape above had.
                            3 => {
                                let (in_memory, ch) = {
                                    let st = status.lock().unwrap();
                                    (st.vfo_select == 1 || st.vfo_select == 2, st.memory_channel)
                                };
                                if in_memory {
                                    match model {
                                        RadioModel::Ftx1 => "MA;VM000;".to_string(),
                                        _ => "MA;".to_string(),
                                    }
                                } else {
                                    let ch = if ch >= 1 { ch } else { 1 };
                                    match model {
                                        RadioModel::Ftx1 => format!("MC0{:05};", ch),
                                        _ => format!("MC{:03};", ch),
                                    }
                                }
                            }
                            _ => String::new(),
                        }
                    }
                    YaesuCmd::RawCat(ref s) => s.clone(),
                    // Typed DSP/function control.
                    // Generic P1=0/MAIN encode: works for the 991A (accepts the leading 0)
                    // and for the FTX-1 MAIN receiver (side=0). Model-specific controls are
                    // guarded (AMC=FTX-1 only, NB/NR on/off=991A only) so a stray
                    // packet to the wrong model is a no-op instead of surprising the radio; the
                    // client already gates this in the UI. Unknown/invalid-for-model -> empty (no-op).
                    // NB: hardware verification per command via the reply-parse below.
                    YaesuCmd::SetFeature(ctrl, val) => {
                        let is_ftx1 = matches!(model, RadioModel::Ftx1);
                        match ctrl {
                            0 => format!("RA0{};", val.min(1)), // RfAtt: RA P1=0 (fixed), P2 0/1
                            1 => format!("BI{};", val.min(1)),  // BreakIn: BI 0/1
                            2 => format!("NA0{};", val.min(1)), // Narrow: NA P1=0 (MAIN), P2 0/1
                            3 => format!("BC0{};", val.min(1)), // Auto-Notch (DNF): BC P1=0 (MAIN), P2 0/1
                            6 => format!("GT0{};", val.clamp(1, 4)), // AGC: GT P1=0, P2 1=fast/2=mid/3=slow/4=auto (hardware-verified; AUTO reads back as 4/5/6 -> server normalizes to 4)
                            7 => format!("PA0{};", val.min(2)), // Pre-amp/IPO (HF): PA P1=0, P2 0-2 (IPO/AMP1/AMP2)
                            8 => format!("NL0{:03};", val.min(10)),  // Noise Blanker level: NL P1=0, P2 000-010 (0=off)
                            9 => format!("RL0{:02};", val.min(10)),  // Noise Reduction (DNR) level: RL P1=0, P2 00-10 (0=off)
                            10 => format!("PL{:03};", val.min(100)), // Speech Processor level: PL 000-100 (0=off)
                            11 if is_ftx1 => format!("AO{:03};", val.clamp(1, 100)), // AMC output level: AO 001-100 (FTX-1-only; 991A has no AO)
                            13 if !is_ftx1 => format!("NB0{};", val.min(1)), // 991A: Noise Blanker on/off (NB), separate from NL level (FTX-1 encodes off-in-level)
                            14 if !is_ftx1 => format!("NR0{};", val.min(1)), // 991A: Noise Reduction on/off (NR), separate from RL level (FTX-1 encodes off-in-level)
                            // CO P1=0, P2 (0=contour on/off,1=contour freq,2=APF on/off,3=APF freq), P3 4-digit.
                            15 => format!("CO00{:04};", val.min(1)),        // Contour on/off
                            16 => format!("CO02{:04};", val.min(1)),        // APF on/off
                            18 => format!("CO01{:04};", val.clamp(10, 3200)), // Contour freq (10-3200 Hz)
                            19 => format!("CO03{:04};", val.min(50)),       // APF freq (0000-0050)
                            // BP P1=0, P2 (0=notch on/off,1=notch freq), P3 3-digit.
                            17 => format!("BP00{:03};", val.min(1)),        // Manual notch on/off
                            20 => format!("BP01{:03};", val.clamp(1, 320)), // Manual notch freq (x10 Hz)
                            // Clarifier (hardware-spec verified). 991A: RT/XT/RC/RU/RD
                            // (relative). FTX-1: CF - RX/TX-clar together in one P3=0 message (so
                            // read the other state from the tracked state) + absolute freq (P3=1).
                            21 => match model { // RIT (RX-clarifier) on/off
                                RadioModel::Ftx1 => {
                                    let xit = (status.lock().unwrap().feature_toggles >> 22) & 1;
                                    format!("CF000{}{}000;", val.min(1), xit)
                                }
                                _ => format!("RT{};", val.min(1)),
                            },
                            22 => match model { // XIT (TX-clarifier) on/off
                                RadioModel::Ftx1 => {
                                    let rit = (status.lock().unwrap().feature_toggles >> 21) & 1;
                                    format!("CF000{}{}000;", rit, val.min(1))
                                }
                                _ => format!("XT{};", val.min(1)),
                            },
                            23 => { // Clarifier clear (offset -> 0)
                                status.lock().unwrap().feature_freqs[3] = 0;
                                match model {
                                    RadioModel::Ftx1 => "CF001+0000;".to_string(),
                                    _ => "RC;".to_string(),
                                }
                            }
                            24 => { // Clarifier step (value = i16-as-u16 signed Hz)
                                let step = val as i16;
                                match model {
                                    RadioModel::Ftx1 => {
                                        // Absolute: new offset from the tracked state, clamp ±9999.
                                        let newv = {
                                            let mut s = status.lock().unwrap();
                                            let nv = (s.feature_freqs[3] as i16)
                                                .saturating_add(step).clamp(-9999, 9999);
                                            s.feature_freqs[3] = nv as u16;
                                            nv
                                        };
                                        let sign = if newv >= 0 { '+' } else { '-' };
                                        format!("CF001{}{:04};", sign, newv.unsigned_abs())
                                    }
                                    _ => {
                                        // 991A relative: accumulate state (no readback via a separate cmd).
                                        {
                                            let mut s = status.lock().unwrap();
                                            let nv = (s.feature_freqs[3] as i16)
                                                .saturating_add(step).clamp(-9999, 9999);
                                            s.feature_freqs[3] = nv as u16;
                                        }
                                        if step >= 0 { format!("RU{:04};", step as u16) }
                                        else { format!("RD{:04};", step.unsigned_abs()) }
                                    }
                                }
                            }
                            _ => String::new(),
                        }
                    }
                    YaesuCmd::WriteMemory { channel, freq_hz, mode, ctcss, shift } => {
                        let mode_char = internal_mode_to_yaesu(mode, model);
                        // MW format mirrors MR response:
                        // MW + P1(1):bank=0 + ??(1):2 + freq(10) + clar(6):+00000
                        // + rxclar(1):0 + txclar(1):0 + mode(1) + vfo(1):2
                        // + ctcss(1) + tone#(2):00 + shift(1) + ;
                        // The channel number goes somewhere in the first bytes
                        // Try: MW + 0(bank) + channel(2) + freq(10) + rest
                        format!("MW0{:02}{:010}+00000{}0{}2{}00{};",
                            channel, freq_hz, 0, mode_char, ctcss, shift)
                    }
                    YaesuCmd::ReadAllMemories | YaesuCmd::WriteAllMemories(_)
                    | YaesuCmd::ReadMemoryTones
                    | YaesuCmd::ReadAllMenus => unreachable!(),
                    YaesuCmd::SetMenu(num, ref val) => format!("EX{:03}{};", num, val),
                };
                if let Err(e) = port.write_all(cmd_str.as_bytes()) {
                    warn!("{} send '{}' failed: {}", prefix, cmd_str, e);
                    // Kept for the reconnect, which asks it again.
                    if puts_back_the_tune {
                        let _ = self_tx.send(YaesuCmd::TuneCarrierRestore);
                    }
                    return;
                }
                // It is on the wire now, so we are no longer keying this radio.
                if ends_our_tx {
                    status.lock().unwrap().ptt_commanded = false;
                }
                if puts_back_the_tune {
                    status.lock().unwrap().tune_carrier_saved = None;
                }
                if let Some(on) = ptt_cmd {
                    let (items, capacity) = tx_ring_fill(tx_producer);
                    let timing = timing_of(status);
                    timing.written(on, crate::yaesu::tx_timing::queued_ms(items, capacity));
                }
            }
            Err(mpsc::TryRecvError::Empty) => {
                // Nothing asked for: steps of the FTX-1's menu scan, if one runs -
                // not on a radio that is off, not while a CW run keys it. Reads
                // back to back for up to MENU_SCAN_BUDGET, then MENU_SCAN_GAP of
                // rest: one read per quiet turn took the scan six minutes
                // (field test 2026-09-19). A command that arrives meanwhile stops
                // the batch at the next item and goes first (build 283): it waits
                // for the read under way only - and since build 284 for its
                // attempt under way only, not the two retries of an address that
                // does not answer (~2.2 s; TX0 1.7 s late in the field
                // 2026-10-23 13:22:02). Until 283 it waited for the
                // whole batch and the settling before it - TX1 up to 1.7 s after
                // the press (field 2026-10-23 11:41:23). So the scan also runs
                // under a microphone transmission now: a
                // PTT-off no longer waits behind a batch.
                let mut finished = None;
                if let Some(scan) = ftx1_menu_scan.as_mut() {
                    let cw_run = status.lock().unwrap().cw_keyed_at.is_some();
                    let may = MenuScanStep { radio_on: radio_is_on, cw_run, since_last_step: menu_scan_last_step.elapsed() };
                    if may.may_step() {
                        // First let the replies to this turn's polls land (they go
                        // to the polls' buffer): a batch that starts while some
                        // thirty of them are still coming finds a busy radio, and
                        // the FTX-1 then answers "?;" or nothing for addresses
                        // that exist - 299 of 405 in the first pass of build 143.
                        // No polls go out during the batch, so it reads on a
                        // quiet line, as the scan did before build 141.
                        settle_line_until(&mut port, &mut read_buf, &mut || command_waits(cmd_rx, &mut waiting_cmd));
                        let batch = Instant::now();
                        while finished.is_none()
                            && batch.elapsed() < MENU_SCAN_BUDGET
                            && !command_waits(cmd_rx, &mut waiting_cmd)
                        {
                            finished = scan.step(&mut |p1, p2, p3| {
                                crate::yaesu::memory::read_ftx1_ex_value(&mut port, &mut read_buf, p1, p2, p3, &mut || {
                                    command_waits(cmd_rx, &mut waiting_cmd)
                                })
                            });
                        }
                        if waiting_cmd.is_some() {
                            scan_made_way += 1;
                        }
                        menu_scan_last_step = Instant::now();
                    }
                }
                if let Some(result) = finished {
                    ftx1_menu_scan = None;
                    info!("FTX-1: EX menu scan made way for {} command(s)", std::mem::take(&mut scan_made_way));
                    apply_menu_result(model, prefix, &status, &menu_data, result);
                }
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                // Not the way the server stops: this thread holds a sender of its
                // own (self_tx), so the channel does not close while it runs. The
                // restore at exit is YaesuCmd::RestoreBeforeExit. Kept because it
                // costs nothing and a channel that does close should still leave
                // the radio as the operator had it.
                if !matches!(model, RadioModel::Ftx1) {
                    restore_991a_usb_routing_snapshot(
                        &mut port,
                        prefix,
                        ft991a_usb_routing_snapshot.as_ref(),
                        Ft991aUsbRoutingScope::All,
                        "command channel closed",
                    );
                    info!("{} command channel closed, stopping", prefix);
                } else {
                    info!("{} command channel closed, stopping", prefix);
                }
                return;
            }
        }

        let now = Instant::now();

        // Fast poll: S-meter every 200ms. FTX-1: also RI0; (P8 = squelch open/closed)
        // for the server-side software squelch. 991A: also RM6; (SWR meter, diagnostic)
        // + RI0; (official Hi-SWR flag P2 from the FT-991A CAT OM 1711-D; calibrated
        // trip point of the radio itself, instead of the uncalibrated RM6 threshold).
        if now.duration_since(last_smeter_poll).as_millis() >= 200 {
            last_smeter_poll = now;
            let fast: &[u8] = if matches!(model, RadioModel::Ftx1) { b"SM0;RI0;" } else { b"SM0;RM6;RI0;" };
            // The PO meter only while ThetisLink keys this radio, so the bar on a panel can
            // show the power; 0 when not, so it never stands on an old reading.
            let keyed = {
                let mut st = status.lock().unwrap();
                if let Some(peak) = super::po_transmission_ended(&mut st) {
                    info!("{} PO meter: highest {} of 255 in this transmission", prefix, peak);
                }
                st.ptt_commanded
            };
            let po_poll: &[u8] = if keyed { b"RM5;" } else { b"" };
            if let Err(e) = port.write_all(fast).and_then(|_| port.write_all(po_poll)) {
                // A write that will not drain is the port telling us it cannot
                // keep up with the rate it was opened at. One can be a busy
                // moment; the second one in a session is the rate being wrong,
                // and until now nothing said so - the existing baud hint only
                // fires when the radio has gone silent, and a radio on the
                // wrong baud is not silent (seen in the field).
                let due = {
                    let mut st = status.lock().unwrap();
                    st.cat_trouble.write_stalls = st.cat_trouble.write_stalls.saturating_add(1);
                    sdr_remote_core::cat_health::baud_hint_due(st.cat_trouble)
                };
                warn!("{} S-meter poll failed: {}", prefix, e);
                if due {
                    warn!(
                        "{} writes to the port keep stalling: this is what a wrong baud rate looks like; check baud radio-menu vs config",
                        prefix
                    );
                }
                return;
            }
        }

        // Full poll: freq, mode, TX state every 500ms
        if now.duration_since(last_full_poll).as_millis() >= 500 {
            last_full_poll = now;
            if let Err(e) = port.write_all(b"FA;FB;MD0;TX;AG0;PC;PS;IF;SQ0;RG0;MG;FT;SC;AC;RA0;BI;NA0;BC0;GT0;PA0;NL0;RL0;PL;AO;NB0;NR0;CO00;CO01;CO02;CO03;BP00;BP01;") {
                warn!("{} full poll failed: {}", prefix, e);
                return;
            }
            // Clarifier readback: 991A reads RIT/XIT separately (RT/XT), offset we track
            // ourselves (no separate read-cmd). FTX-1: CF000=RX/TX-clar on/off, CF001=offset.
            let clar_poll: &[u8] = if matches!(model, RadioModel::Ftx1) { b"CF000;CF001;" } else { b"RT;XT;" };
            if let Err(e) = port.write_all(clar_poll) {
                warn!("{} clarifier poll failed: {}", prefix, e);
                return;
            }

            // Audio watchdog: rebuild streams if no samples for 5 seconds
            let last_ms = last_audio_time.load(std::sync::atomic::Ordering::Relaxed);
            if last_ms > 0 {
                let now_ms = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or(0);
                let stale_ms = now_ms.saturating_sub(last_ms);
                // Only when no other lists or opens: this thread passes the PTT on, and waits for no one.
                // Not now is again on the next pass, the time stays as it is.
                let due = stale_ms > 5000 && audio_device.is_some();
                let free = if due { try_cards() } else { None };
                if due && free.is_none() {
                    log::debug!("{} audio watchdog: the cards are busy, again on the next pass", prefix);
                }
                if let Some(_cards) = free {
                    if let Some(ref dev) = audio_device {
                        warn!("{} audio watchdog: no samples for {:.1}s, rebuilding streams", prefix, stale_ms as f64 / 1000.0);
                        // Reset timestamp to prevent repeated rebuilds - give new stream 10s to start
                        let future_ms = now_ms + 10_000;
                        last_audio_time.store(future_ms, std::sync::atomic::Ordering::Relaxed);
                        // The old streams go first (`let_go_of_audio`). A failed output open is
                        // picked up by the output recovery below.
                        let_go_of_audio(capture_stream, output_stream, tx_producer);
                        let capture_channel = effective_capture_channel(model, &status);
                        match build_capture_stream(dev, rx_audio_tx.clone(), last_audio_time.clone(), prefix, capture_channel) {
                            Ok((stream, rate)) => {
                                capture_stream.opened(stream, rate);
                                info!("{} audio capture rebuilt by watchdog", prefix);
                            }
                            Err(e) => warn!("{} audio watchdog capture failed: {}", prefix, e),
                        }
                        let out_dev = output_device.as_deref().unwrap_or(dev.as_str());
                        // The sound card counts its gaps for the radio's over line (build 263).
                        let gaps = timing_of(status).output_gaps();
                        match build_output_stream(out_dev, tx_producer.clone(), gaps, prefix) {
                            Ok((stream, rate)) => {
                                output_stream.opened(stream, rate);
                                info!("{} audio output rebuilt by watchdog", prefix);
                            }
                            Err(e) => warn!("{} audio watchdog output failed: {}", prefix, e),
                        }
                    }
                }
            }
        }

        // Output-stream recovery: if the TX output is not open (e.g. the CODEC was
        // busy / in exclusive mode / not yet free when opening), keep retrying
        // it periodically. This way TX comes back on its own once the device is
        // free -- without a manual server restart. The capture watchdog above
        // does not cover this (it only triggers on RX silence, and RX can run fine
        // while TX fails).
        // Tried only when no other lists or opens, as the watchdog. Unlike the watchdog, not now is in
        // another 5 s: the output has no hurry the silence of the capture has.
        let free = if !output_stream.is_set() && last_output_retry.elapsed().as_secs() >= 5 {
            last_output_retry = Instant::now();
            try_cards()
        } else {
            None
        };
        if let Some(_cards) = free {
            if let Some(out_dev) = output_device.as_deref().or(audio_device.as_deref()) {
                // The sound card counts its gaps for the radio's over line (build 263).
                let gaps = timing_of(status).output_gaps();
                match build_output_stream(out_dev, tx_producer.clone(), gaps, prefix) {
                    Ok((stream, rate)) => {
                        output_stream.opened(stream, rate);
                        info!("{} audio output recovered (device free)", prefix);
                        output_failure_reported = false;
                    }
                    Err(e) => {
                        if !output_failure_reported {
                            output_failure_reported = true;
                            // Said once, and said in terms of what it costs: no
                            // transmit audio through this radio until the device
                            // turns up. A configured output that names a capture
                            // endpoint - a microphone - is the usual cause, and
                            // it can never match, so this retries forever.
                            warn!(
                                "{} NO TRANSMIT AUDIO: cannot open output device '{}' ({}). \
                                 Retrying every 5 s. Check the TX audio device in the server \
                                 settings - it must be a playback device, not a microphone.",
                                prefix, out_dev, e
                            );
                        } else {
                            log::debug!("{} audio output retry failed: {}", prefix, e);
                        }
                    }
                }
            }
        }

        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The mode an auto-DATA press saved, back on the radio (`MD0`, and `MC` when it was on a memory
/// channel), and the press forgotten: the end of every auto-DATA press, after its `TX0;` or without
/// one (`YaesuCmd::AutoDataModeBack`). False when the mode could not be written: then the press
/// stays owed.
fn write_auto_dfm_mode_back(port: &mut Box<dyn serialport::SerialPort>, status: &Arc<Mutex<YaesuState>>, model: RadioModel, prefix: &str, why: &str) -> bool {
    let (saved_mode, saved_mem) = {
        let s = status.lock().unwrap();
        (s.auto_dfm_saved_mode, s.auto_dfm_saved_memory_channel)
    };
    let restore = format!("MD0{};", saved_mode);
    if let Err(e) = port.write_all(restore.as_bytes()) {
        warn!("{} auto-DATA restore {} failed: {}", prefix, restore, e);
        return false;
    }
    if saved_mem > 0 {
        std::thread::sleep(Duration::from_millis(50));
        // Same five-digit form the rest of the FTX-1 paths use.
        // A three-digit MC is rejected there, so the operator was
        // left in VFO on the wrong frequency after an FM
        // transmission from a memory channel - silently, because
        // the write itself succeeded.
        let mc_cmd = match model {
            RadioModel::Ftx1 => format!("MC0{:05};", saved_mem),
            _ => format!("MC{:03};", saved_mem),
        };
        if let Err(e) = port.write_all(mc_cmd.as_bytes()) {
            warn!("{} auto-DATA memory-restore {} failed: {}", prefix, mc_cmd, e);
        }
    }
    let mut s = status.lock().unwrap();
    s.auto_dfm_active = false;
    s.auto_dfm_saved_memory_channel = 0;
    info!("{} auto-DATA: DATA -> {} {} (mem-restore={})", prefix, saved_mode, why, saved_mem);
    true
}

/// Let the replies still on their way land in the poll's buffer (`spill`):
/// return once nothing has arrived for MENU_SCAN_QUIET, or after
/// MENU_SCAN_SETTLE_MAX on a line that never goes quiet (AI on). Whatever reads
/// on its own after this - the FTX-1 menu scan, the ID probe at switch-on -
/// then finds a quiet line, and nothing that was in flight is lost or cut in
/// half: a frame that was half in when this started is whole when it ends.
fn settle_line(port: &mut Box<dyn serialport::SerialPort>, spill: &mut String) {
    settle_line_until(port, spill, &mut || false)
}

/// `settle_line`, ended early when `stop` says so - a command that waits does
/// not wait for the line to go quiet first (build 283).
fn settle_line_until(port: &mut Box<dyn serialport::SerialPort>, spill: &mut String, stop: &mut dyn FnMut() -> bool) {
    let settle = Instant::now();
    let mut quiet_since = Instant::now();
    while settle.elapsed() < MENU_SCAN_SETTLE_MAX && !stop() {
        if crate::yaesu::memory::spill_waiting(port, spill) {
            quiet_since = Instant::now();
        } else if quiet_since.elapsed() >= MENU_SCAN_QUIET {
            break;
        } else {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// Is a command waiting for this radio's thread? Taken off the queue into
/// `held`, where the next turn picks it up first - a channel cannot be peeked
/// (build 283). Once held, it stays the answer.
fn command_waits(rx: &mpsc::Receiver<YaesuCmd>, held: &mut Option<YaesuCmd>) -> bool {
    if held.is_none() {
        if let Ok(cmd) = rx.try_recv() {
            *held = Some(cmd);
        }
    }
    held.is_some()
}

/// Whether the model this session runs on was read from the radio, or is still
/// the startup assumption. Only a radio that is on standby leaves it open: one
/// that is awake and still names no model (unknown code, out of step) has had
/// its three tries, and asking again on every switch-on would not change that.
fn model_confirmed_at_connect(probed: Option<RadioModel>, awake: bool) -> bool {
    probed.is_some() || awake
}

/// The deferred `ID;` read: once, when a radio that was on standby is on, and
/// never under a transmission (it holds this thread for up to three tries, and
/// a PTT-off would wait behind it).
fn model_check_due(confirmed: bool, radio_on: bool, on_air: bool) -> bool {
    !confirmed && radio_on && !on_air
}

#[derive(Debug, PartialEq)]
enum SwitchOnModel {
    Confirmed,
    Unknown,
    Differs(RadioModel),
}

/// What the `ID;` read at switch-on says about the assumed model.
fn switch_on_model(assumed: RadioModel, detected: Option<RadioModel>) -> SwitchOnModel {
    match detected {
        Some(m) if m == assumed => SwitchOnModel::Confirmed,
        Some(m) => SwitchOnModel::Differs(m),
        None => SwitchOnModel::Unknown,
    }
}

#[cfg(test)]
mod switch_on_model_tests {
    use super::*;

    /// Field log 2026-10-01 08:35: a 991A on standby at server start answered
    /// neither ID; nor anything else, and its model was never asked again.
    #[test]
    fn only_a_radio_on_standby_leaves_its_model_open() {
        assert!(!model_confirmed_at_connect(None, false), "standby, no ID: ask again at switch-on");
        assert!(model_confirmed_at_connect(None, true), "awake, no known ID: it had its tries");
        assert!(model_confirmed_at_connect(Some(RadioModel::Ft991a), false));
        assert!(model_confirmed_at_connect(Some(RadioModel::Ftx1), true));
    }

    #[test]
    fn the_model_is_asked_once_the_radio_is_on_and_not_transmitting() {
        assert!(model_check_due(false, true, false));
        assert!(!model_check_due(false, false, false), "still on standby: it would not answer");
        assert!(!model_check_due(false, true, true), "on the air: a PTT-off must not wait behind it");
        assert!(!model_check_due(true, true, false), "already read: once is enough");
    }

    /// The firmware versions: asked only of a radio that is awake, the four parts of the CAT OM,
    /// and only an answer to the question itself is logged as a version.
    #[test]
    fn the_firmware_is_asked_awake_and_only_its_own_answer_counts() {
        assert_eq!(FTX1_FIRMWARE_PARTS.map(|(p1, _)| p1), [0, 1, 2, 3], "MAIN CPU, DISPLAY CPU, SDR, DSP");
        assert_eq!(firmware_answer(1, "VE10108;"), FirmwareAnswer::Version);
        assert_eq!(firmware_answer(1, ""), FirmwareAnswer::None);
        assert_eq!(firmware_answer(1, "?;"), FirmwareAnswer::Other, "refused");
        assert_eq!(firmware_answer(1, "VE1?;"), FirmwareAnswer::Other, "refused after the echo");
        assert_eq!(firmware_answer(1, "VE00108;"), FirmwareAnswer::Other, "the answer to the question before");
        assert_eq!(firmware_answer(0, "ID0670;?;"), FirmwareAnswer::Other, "the field log of build 190");
        assert_eq!(firmware_answer(0, "VE00113;"), FirmwareAnswer::Version, "the field log of build 191");
        assert_eq!(firmware_answer(0, "VE0;"), FirmwareAnswer::Other, "no digits");
        assert_eq!(firmware_answer(0, "VE0ABCD;"), FirmwareAnswer::Other, "not digits");
        assert_eq!(firmware_answer(1, "VE10"), FirmwareAnswer::Other, "cut short at the deadline");
        assert_eq!(firmware_answer(1, "VE10110"), FirmwareAnswer::Other, "cut short just before its end");
        assert_eq!(firmware_answer(1, "VE10110;VE20106;"), FirmwareAnswer::Other, "and the next one behind it");
        assert_eq!(firmware_answer(1, "VE101100;"), FirmwareAnswer::Other, "five digits");
        let me = sdr_remote_core::source_text::production_code(include_str!("poll.rs"));
        assert!(me.contains("if matches!(model, RadioModel::Ftx1) && awake {\n            for (p1, part) in FTX1_FIRMWARE_PARTS {"), "only awake");
        assert!(me.contains("let cmd = format!(\"VE{p1};\");") && me.contains("match firmware_answer(p1, v) {"), "each part asked and judged by its own P1");
    }

    #[test]
    fn a_different_model_at_switch_on_is_named() {
        assert_eq!(switch_on_model(RadioModel::Ft991a, Some(RadioModel::Ft991a)), SwitchOnModel::Confirmed);
        assert_eq!(switch_on_model(RadioModel::Ft991a, Some(RadioModel::Ftx1)), SwitchOnModel::Differs(RadioModel::Ftx1));
        assert_eq!(switch_on_model(RadioModel::Ftx1, None), SwitchOnModel::Unknown);
    }
}

#[cfg(test)]
mod let_go_of_audio_tests {
    use super::*;

    /// Letting go empties the transmit ring, also a second time. That it closes both holders a test cannot
    /// see (it cannot make a stream); the needle below pins the two closes and what closing does.
    #[test]
    fn letting_go_closes_both_streams_and_the_ring() {
        use ringbuf::traits::Split;
        let capture = StreamHolder::new(OpenRate::new(48_000));
        let output = StreamHolder::new(OpenRate::new(48_000));
        let ring = Mutex::new(None);
        for pass in 0..2 {
            let (producer, _consumer) = ringbuf::HeapRb::<f32>::new(16).split();
            *ring.lock().unwrap() = Some(producer);
            let_go_of_audio(&capture, &output, &ring);
            assert!(!capture.is_set() && !output.is_set(), "pass {pass}: both closed");
            assert!(ring.lock().unwrap().is_none(), "pass {pass}: the ring gone");
        }
    }

    /// Every open of a running radio lets go of the old streams first: each open of the port (also the
    /// first, after the streams of the start), the port lost, and the audio watchdog, which on 2026-12-28
    /// kept a 991A silent on a Pi until a restart (it opened `hw:CARD=CODEC` while its old stream held the
    /// card). Not seen: a call commented out with `/* */`.
    #[test]
    fn the_watchdog_and_the_reconnect_let_go_before_they_open() {
        let code = sdr_remote_core::source_text::production_code(include_str!("poll.rs"));
        let code = sdr_remote_core::source_text::without_line_comments(&code);
        assert_eq!(code.matches("let_go_of_audio(").count(), 4, "the function and its three callers");
        let audio = sdr_remote_core::source_text::production_code(include_str!("audio.rs"));
        assert_eq!(audio.matches("let old = self.stream.lock().unwrap().take();\n        let_go(old);").count(), 1, "and closing drops the stream");
        assert_eq!(code.matches("capture_stream.close();").count(), 1, "the capture closed there, and nowhere else");
        assert_eq!(code.matches("output_stream.close();").count(), 1, "the output closed there, and nowhere else");
        let dog = code.find("audio watchdog: no samples").expect("the watchdog");
        let build = dog + code[dog..].find("build_capture_stream(").expect("its capture build");
        assert!(code[dog..build].contains("let_go_of_audio(capture_stream, output_stream, tx_producer);"), "the watchdog lets go first");
        let gone = code.find("if ever_connected {").expect("the port lost");
        assert!(code[gone..gone + 120].contains("let_go_of_audio(&capture_stream, &output_stream, &tx_producer);"), "the port lost lets go");
        let open = code.find("if let Some(ref dev) = audio_device {").expect("each open");
        assert!(open < dog, "each open's rebuild comes before the watchdog's");
        let first = code[open..].find("build_capture_stream(").expect("its capture build");
        assert!(code[open..open + first].contains("let_go_of_audio(&capture_stream, &output_stream, &tx_producer);"), "each open lets go first");
    }
}

#[cfg(test)]
mod capture_channel_tests {
    use super::{effective_capture_channel, RadioModel, YaesuState};
    use std::sync::{Arc, Mutex};

    fn state_with(channel: u8) -> Arc<Mutex<YaesuState>> {
        let st = YaesuState::default();
        let st = Arc::new(Mutex::new(st));
        st.lock().unwrap().audio_channel = channel;
        st
    }

    /// The choice belongs to the radio type. An FTX-1 gets it in EITHER slot -
    /// slot 1 used to be hardwired to L, so the same radio had the setting in
    /// one slot and not in the other (2026-08-20).
    #[test]
    fn an_ftx1_gets_the_operators_choice() {
        for channel in [0u8, 1, 2] {
            assert_eq!(
                effective_capture_channel(RadioModel::Ftx1, &state_with(channel)),
                channel
            );
        }
    }

    /// A 991A reports a single channel, so there is nothing to choose and the
    /// setting must not reach it - not even to ask for a "mix" of one channel.
    #[test]
    fn a_991a_takes_the_only_channel_it_has() {
        for channel in [0u8, 1, 2] {
            assert_eq!(
                effective_capture_channel(RadioModel::Ft991a, &state_with(channel)),
                0
            );
        }
    }
}

/// What a finished menu read leaves behind - the same for the 991A read and
/// the FTX-1 scan in the gaps: the server's copy, the TX time-out it holds,
/// and the push to the clients.
fn apply_menu_result(
    model: RadioModel,
    prefix: &str,
    status: &Arc<Mutex<YaesuState>>,
    menu_data: &Arc<Mutex<Option<String>>>,
    result: Result<String, String>,
) {
    let data = match result {
        Ok(d) => d,
        Err(e) => {
            warn!("{} menu read failed: {}", prefix, e);
            return;
        }
    };
    info!("{} read {} menu values", prefix, data.lines().count());
    // Keep the server's own copy (so a client can be served without
    // the radio being walked again) AND publish it for the push.
    {
        let tot = crate::yaesu::memory::tot_minutes_from_menu_blob(model, &data);
        let mut s = status.lock().unwrap();
        s.last_menu_blob = Some(data.clone());
        s.tot_minutes = tot;
        super::line_ptt::refresh(&mut s, model, prefix, super::line_ptt::MenuRead::Full);
        // Both branches, because the absence is the more useful
        // half: on an FT-991A the time-out timer is the ONLY thing
        // that releases PTT for us, so tot == 0 means no net at all.
        // Logging only the presence put the asymmetry the wrong way
        // round.
        if tot > 0 {
            info!(
                concat!(
                    "{} TX time-out timer is set to {} min; ",
                    "ThetisLink releases PTT just before it fires",
                ),
                prefix, tot,
            );
        } else if matches!(model, RadioModel::Ft991a) {
            warn!(
                concat!(
                    "{} no TX time-out timer is set: EX 036 did not read back a ",
                    "usable value. This radio has no transmit ",
                    "readback, so nothing will ",
                    "release PTT if it stops on its own{}",
                ),
                prefix,
                super::two_slot_hint(),
            );
        } else {
            info!(
                concat!(
                    "{} no TX time-out timer is set; the radio's own ",
                    "transmit state is followed instead",
                ),
                prefix,
            );
        }
    }
    *menu_data.lock().unwrap() = Some(format!("MENU:{}", data));
}

/// The parts of the FTX-1 whose firmware version is asked at connect (`VE P1;`, CAT OM p27),
/// with the name the log gives them. MAIN CPU's name is the one the log had before build 191.
const FTX1_FIRMWARE_PARTS: [(u8, &str); 4] = [(0, "MAIN CPU"), (1, "DISPLAY CPU"), (2, "SDR"), (3, "DSP")];

/// What came back on `VE P1;`.
#[derive(Debug, PartialEq)]
enum FirmwareAnswer {
    None,
    /// Refused (`?;`), or a late answer to the question before (`cat_query` leaves
    /// what comes late in the buffer for the next question).
    Other,
    Version,
}

/// A version is exactly `VE`, the part, four digits and `;` (`VE P1 P2P2P2P2;`): `cat_query` stops
/// at the first `;` or at its deadline, so anything else is cut short, refused or not this answer.
fn firmware_answer(p1: u8, v: &str) -> FirmwareAnswer {
    if v.is_empty() {
        return FirmwareAnswer::None;
    }
    let version = v
        .strip_prefix(&format!("VE{p1}"))
        .and_then(|rest| rest.strip_suffix(';'))
        .is_some_and(|digits| digits.len() == 4 && digits.bytes().all(|b| b.is_ascii_digit()));
    if version {
        FirmwareAnswer::Version
    } else {
        FirmwareAnswer::Other
    }
}

/// The rest between two batches of the FTX-1's menu scan: the radio has other
/// things to answer.
const MENU_SCAN_GAP: Duration = Duration::from_millis(50);
/// How long one batch reads back to back - and so the most a command that
/// arrives meanwhile waits, plus the attempt under way - for a batch that
/// did not look; since builds 283/284 it looks between items and attempts.
const MENU_SCAN_BUDGET: Duration = Duration::from_millis(150);
/// Before a batch: how long the line must have been silent, and how long to
/// wait for that at most (a radio that never goes quiet - AI on - still gets
/// its batch).
const MENU_SCAN_QUIET: Duration = Duration::from_millis(30);
const MENU_SCAN_SETTLE_MAX: Duration = Duration::from_millis(250);

/// The `loading` bits of a radio: the connect-time reads still to come (only
/// while the radio is on) and the read running now.
/// May the menu scan take a step now? Three conditions, and each of them is
/// the whole point of one: a radio that is off answers nothing, a CW run is
/// not interleaved with reads, and the gap is what leaves room for the polls in
/// between. Until build 283 the second was "not on the air" - a batch held the
/// line a PTT-off had to travel. A batch now stops for a waiting command, so
/// the microphone's transmission no longer stops the scan.
///
/// A function because the guard it replaces was three terms in an `if` in the
/// middle of the poll loop, where no test could reach it: removing it entirely
/// left all 1135 tests green. Its twin one screen up -
/// the refusal of a client's read under a transmission - was tested; this one
/// was not.
///
/// Named fields since build 228: by position, two booleans
/// swapped let the scan run where it must not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct MenuScanStep {
    radio_on: bool,
    cw_run: bool,
    since_last_step: Duration,
}

impl MenuScanStep {
    fn may_step(self) -> bool {
        self.radio_on && !self.cw_run && self.since_last_step >= MENU_SCAN_GAP
    }
}

#[cfg(test)]
mod menu_scan_may_step_tests {
    use super::{MenuScanStep, MENU_SCAN_BUDGET, MENU_SCAN_GAP, MENU_SCAN_QUIET, MENU_SCAN_SETTLE_MAX};

    // Spelled by position below; built by name here, as the loop does (build 228).
    fn menu_scan_may_step(radio_on: bool, cw_run: bool, since_last_step: std::time::Duration) -> bool {
        MenuScanStep { radio_on, cw_run, since_last_step }.may_step()
    }

    /// The loop hands its state over by name.
    #[test]
    fn the_poll_loop_hands_the_menu_scan_over_by_name() {
        let src = include_str!("poll.rs");
        let src = &sdr_remote_core::source_text::production_code(src);
        assert_eq!(
            src.matches("MenuScanStep { radio_on: radio_is_on, cw_run, since_last_step: menu_scan_last_step.elapsed() };").count(),
            1
        );
    }

    /// The four numbers of the scan, and what they promise each other. Not
    /// their literal values - changing one of those on purpose should not need
    /// a test edited, and a test that only repeats a number back catches
    /// nothing. What this pins is the shape: break one of these and the scan
    /// still runs, but not the way its comments say it does (at one point
    /// four of the six thresholds were held by nothing at all).
    #[test]
    fn the_scans_four_waits_keep_their_promises_to_each_other() {
        assert!(
            MENU_SCAN_QUIET < MENU_SCAN_SETTLE_MAX,
            "the wait for a quiet line has to be able to end before the patience for it runs out,              or a radio with AI on never gets a batch at all"
        );
        assert!(
            MENU_SCAN_GAP < MENU_SCAN_BUDGET,
            "the rest between batches is shorter than a batch, or the scan spends more time              waiting than reading: that is the six minutes of build 141"
        );
        // A command that arrives during a batch waits for the attempt under
        // way only since build 284 (the batch and the read's retries stop for
        // it); the budget plus one attempt stays the bound for a batch that
        // does not look. One attempt, taken from the read itself: this said
        // 700 ms by hand while a read is three attempts.
        assert!(
            MENU_SCAN_BUDGET + crate::yaesu::memory::FTX1_EX_ATTEMPT_TIMEOUT + std::time::Duration::from_millis(15)
                < std::time::Duration::from_secs(1),
            "a command arriving mid-batch waits under a second, or the promise above it is not true"
        );
        assert!(
            MENU_SCAN_SETTLE_MAX < std::time::Duration::from_secs(1),
            "settling is a pause before work, not the work"
        );
    }

    /// A batch makes way for a command (build 283; field 2026-10-23: TX1 up to
    /// 1.7 s behind the scan). The command is taken off the queue once and held
    /// for the next turn, which takes it first; the settling and every read of
    /// the batch ask. Twice, and a second command stays queued behind the held
    /// one. The loop, which no test drives, by its text.
    #[test]
    fn a_batch_of_the_scan_makes_way_for_a_command() {
        use super::{command_waits, YaesuCmd};
        let (tx, rx) = std::sync::mpsc::channel::<YaesuCmd>();
        let mut held = None;
        assert!(!command_waits(&rx, &mut held), "nothing queued");
        for pass in 0..2 {
            tx.send(YaesuCmd::SetPtt(true)).unwrap();
            tx.send(YaesuCmd::SetPtt(false)).unwrap();
            assert!(command_waits(&rx, &mut held), "pass {pass}: one waits");
            assert!(command_waits(&rx, &mut held), "pass {pass}: and keeps waiting");
            assert!(matches!(held.take(), Some(YaesuCmd::SetPtt(true))), "pass {pass}: the first one, held");
            assert!(command_waits(&rx, &mut held), "pass {pass}: the second one stayed queued");
            assert!(matches!(held.take(), Some(YaesuCmd::SetPtt(false))));
            assert!(!command_waits(&rx, &mut held));
        }
        let src = include_str!("poll.rs");
        let src = &sdr_remote_core::source_text::production_code(src);
        for wired in [
            "let incoming = if let Some(cmd) = waiting_cmd.take() {
            Ok(cmd)",
            "settle_line_until(&mut port, &mut read_buf, &mut || command_waits(cmd_rx, &mut waiting_cmd));",
            "&& !command_waits(cmd_rx, &mut waiting_cmd)
                        {
                            finished = scan.step(",
            "read_ftx1_ex_value(&mut port, &mut read_buf, p1, p2, p3, &mut || {
                                    command_waits(cmd_rx, &mut waiting_cmd)
                                })",
            "info!(\"FTX-1: EX menu scan made way for {} command(s)\", std::mem::take(&mut scan_made_way));",
        ] {
            assert_eq!(src.matches(wired).count(), 1, "{wired}");
        }
    }

    /// Each condition in BOTH states, because a guard that has only ever been
    /// seen letting things through has not been seen at all.
    #[test]
    fn the_scan_steps_only_on_a_radio_that_is_on_and_not_keyed_by_cw() {
        assert!(menu_scan_may_step(true, false, MENU_SCAN_GAP), "on, no CW run, and the gap has passed");
        assert!(!menu_scan_may_step(false, false, MENU_SCAN_GAP), "a radio that is off answers nothing");
        assert!(!menu_scan_may_step(true, true, MENU_SCAN_GAP), "a CW run keys it: no reads in between");
        assert!(
            !menu_scan_may_step(true, false, MENU_SCAN_GAP - std::time::Duration::from_millis(1)),
            "one millisecond short of the gap is still too soon: the polls need the room"
        );
    }
}

fn loading_bits(radio_on: bool, memories: bool, tones: bool, menus: bool, running: u8) -> u8 {
    use sdr_remote_core::protocol::{YAESU_LOADING_MEMORIES, YAESU_LOADING_MENUS, YAESU_LOADING_TONES};
    let pending = if radio_on {
        (if memories { YAESU_LOADING_MEMORIES } else { 0 })
            | (if tones { YAESU_LOADING_TONES } else { 0 })
            | (if menus { YAESU_LOADING_MENUS } else { 0 })
    } else {
        0
    };
    pending | running
}

#[cfg(test)]
mod loading_bits_tests {
    use super::loading_bits;
    use sdr_remote_core::protocol::{YAESU_LOADING_MEMORIES as M, YAESU_LOADING_MENUS as E, YAESU_LOADING_TONES as T};

    #[test]
    fn loading_is_what_is_still_to_come_and_what_runs_now() {
        assert_eq!(loading_bits(true, true, true, true, 0), M | T | E, "just connected");
        assert_eq!(loading_bits(true, false, true, true, M), M | T | E, "the memory read runs: still loading it");
        assert_eq!(loading_bits(true, false, false, true, 0), E, "memories and tones done");
        assert_eq!(loading_bits(true, false, false, false, 0), 0, "done");
        assert_eq!(loading_bits(false, true, true, true, 0), 0, "a radio that is off loads nothing");
        assert_eq!(loading_bits(false, false, false, false, M), M, "a read that runs, runs");
    }
}

/// What the per-PTT mode does with the 991A's USB routing for this PTT edge.
#[derive(Debug, PartialEq)]
enum PerPttRouting {
    Apply(Ft991aUsbRoutingScope),
    Restore(Ft991aUsbRoutingScope),
    /// A PTT-on on a radio in standby. Taking the snapshot there waited on
    /// every menu (~1.3 s per PTT, ~2.6 s the first time) before `TX1;`, for a
    /// radio that transmits nothing anyway. The presence mode has waited for
    /// `power_on` since build 123; this is the same rule for the per-PTT mode.
    RadioOff,
    None,
}

/// What the per-PTT routing decides on. Named fields since build 224 (build
/// 223 shows why): by position, `on` and `power_on` swapped gave `RadioOff` at a
/// PTT-off with the radio on, and the 991A menus stayed on the USB route.
struct PerPttInput {
    /// PTT on (false: PTT-off).
    on: bool,
    /// The radio is on.
    power_on: bool,
    /// The per-PTT mode is chosen (not presence-based).
    ssb_on_ptt: bool,
    /// The radio is an FTX-1, which keeps its own source selection.
    ftx1: bool,
    /// The mode letter from the radio.
    mode_char: char,
}

impl PerPttInput {
    /// SSB (`1`/`2`) and AM (`5`, `D`/`d` AM-N) in the per-PTT mode, on the 991A.
    /// A PTT-off restores whatever the radio's state: the restore writes only
    /// menus whose original is known.
    fn routing(self) -> PerPttRouting {
        if !self.ssb_on_ptt || self.ftx1 {
            return PerPttRouting::None;
        }
        let scope = match self.mode_char {
            '1' | '2' => Ft991aUsbRoutingScope::Ssb,
            '5' | 'D' | 'd' => Ft991aUsbRoutingScope::Am,
            _ => return PerPttRouting::None,
        };
        if !self.on {
            PerPttRouting::Restore(scope)
        } else if self.power_on {
            PerPttRouting::Apply(scope)
        } else {
            PerPttRouting::RadioOff
        }
    }
}

#[cfg(test)]
mod per_ptt_routing_tests {
    use super::*;

    // Spelled by position below; built by name here, as the loop does (build 224).
    fn per_ptt_routing(on: bool, power_on: bool, ssb_on_ptt: bool, ftx1: bool, mode_char: char) -> PerPttRouting {
        PerPttInput { on, power_on, ssb_on_ptt, ftx1, mode_char }.routing()
    }

    /// The SetPtt arm hands its state over by name:
    /// with `on` and `power_on` swapped by position, a PTT-off with the radio
    /// on left the 991A menus on the USB route.
    #[test]
    fn the_ptt_arm_hands_its_state_over_by_name() {
        let src = include_str!("poll.rs");
        let src = &sdr_remote_core::source_text::production_code(src);
        // The status fields by name too: the
        // tuple above the struct swapped them silently.
        for line in [
            "power_on: st.power_on,",
            "ssb_on_ptt: st.ssb_switch_on_ptt,",
            "ftx1: matches!(model, RadioModel::Ftx1),",
            "match per_ptt.routing() {",
        ] {
            assert_eq!(src.matches(line).count(), 1, "{line}");
        }
    }

    #[test]
    fn the_per_ptt_mode_waits_for_the_radio_to_be_on() {
        use PerPttRouting::*;
        use Ft991aUsbRoutingScope::{Am, Ssb};
        assert_eq!(per_ptt_routing(true, true, true, false, '2'), Apply(Ssb));
        assert_eq!(per_ptt_routing(true, true, true, false, 'D'), Apply(Am));
        assert_eq!(per_ptt_routing(true, true, true, false, 'd'), Apply(Am), "AM-N as some firmware spells it");
        assert_eq!(per_ptt_routing(true, false, true, false, '1'), RadioOff, "standby: no snapshot, no wait");
        assert_eq!(per_ptt_routing(false, false, true, false, '1'), Restore(Ssb), "a PTT-off restores regardless");
        assert_eq!(per_ptt_routing(false, true, true, false, '5'), Restore(Am));
        assert_eq!(per_ptt_routing(true, true, false, false, '2'), None, "the presence mode");
        assert_eq!(per_ptt_routing(true, true, true, true, '2'), None, "the FTX-1");
        assert_eq!(per_ptt_routing(true, true, true, false, '3'), None, "CW");
        assert_eq!(per_ptt_routing(true, true, true, false, '4'), None, "FM");
    }
}

/// Switch the 991A's transmit audio to USB (the menus of `scope`) - the one
/// place that writes them, so none can skip the snapshot first. The snapshot
/// is read at connect, but only when the radio answers PS1 then; a 991A in
/// standby at connect and switched on later had its routing changed with
/// nothing to restore it to, and stayed in USB mode.
fn apply_991a_usb_routing(
    snapshot: &mut Option<Ft991aUsbRoutingSnapshot>,
    port: &mut Box<dyn serialport::SerialPort>,
    prefix: &str,
    spill: &mut String,
    scope: Ft991aUsbRoutingScope,
) {
    ensure_991a_usb_routing_snapshot(snapshot, port, prefix, spill);
    let writes = snapshot.as_ref().map(|s| s.routing_writes(scope)).unwrap_or_default();
    let wanted = match scope {
        Ft991aUsbRoutingScope::All => 4,
        _ => 2,
    };
    if writes.len() < wanted {
        warn!(
            "{} 991A USB routing: {} of {} menus left as they are; their original could not be read, so they could not be put back",
            prefix,
            wanted - writes.len(),
            wanted
        );
    }
    for w in writes {
        let _ = port.write_all(w);
    }
}

fn ensure_991a_usb_routing_snapshot(
    snapshot: &mut Option<Ft991aUsbRoutingSnapshot>,
    port: &mut Box<dyn serialport::SerialPort>,
    prefix: &str,
    spill: &mut String,
) {
    // Mid-session the poll loop may have answers still in the buffer or on
    // their way, and a query reads up to the first ';' - it would take
    // "FA...;" for the EX answer and leave that menu out. Let the line go
    // quiet before reading (what is dropped is at most one poll round, asked
    // again next round). Only here, where it reads: a PTT with the snapshot
    // complete only writes, and waits for nothing (build 167; build 166 put
    // the wait before every `TX1;` and cost the 991A 30 ms each time).
    match snapshot {
        None => {
            settle_line(port, spill);
            let mut taken = Ft991aUsbRoutingSnapshot::read(port, prefix);
            if !taken.is_complete() {
                settle_line(port, spill);
                taken.fill_missing(port, prefix);
            }
            info!(
                "{} 991A USB routing snapshot taken now, before its first change (the radio was not awake at connect){}",
                prefix,
                if taken.is_complete() { "" } else { "; INCOMPLETE, the missing menus are left alone" }
            );
            *snapshot = Some(taken);
        }
        // A menu that could not be read was never written (routing_writes),
        // so reading it now still gives the operator's value: try again every
        // time the routing is about to change, until it is known. This is
        // also the 991A that was asleep when a client arrived: nothing was
        // written then, and the menus are read once it answers.
        Some(s) if !s.is_complete() => {
            settle_line(port, spill);
            s.fill_missing(port, prefix);
            info!(
                "{} 991A USB routing snapshot: missing menus read again; {}",
                prefix,
                if s.is_complete() { "complete now" } else { "still INCOMPLETE, those menus are left alone" }
            );
        }
        Some(_) => {}
    }
}
