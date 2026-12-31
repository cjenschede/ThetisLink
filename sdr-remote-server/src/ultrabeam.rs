// SPDX-License-Identifier: GPL-2.0-or-later

use std::io::{Read, Write};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use log::{debug, info, warn};

// Protocol constants
const STX: u8 = 0xF5;
const ETX: u8 = 0xFA;
const DLE: u8 = 0xF6;

// Commands
const CMD_STATUS: u8 = 1;
const CMD_RETRACT: u8 = 2;
const CMD_SET_FREQ: u8 = 3;
const CMD_READ_ELEMENTS: u8 = 9;
const CMD_MOTOR_PROGRESS: u8 = 10;
const CMD_MODIFY_ELEMENT: u8 = 12;

// Response codes
const UB_OK: u8 = 0;

pub struct UltraBeam {
    cmd_tx: mpsc::Sender<UltraBeamCmd>,
    status: Arc<Mutex<UltraBeamStatus>>,
}

#[derive(Clone, Debug)]
pub struct UltraBeamStatus {
    pub connected: bool,
    pub fw_major: u8,
    pub fw_minor: u8,
    pub operation: u8,       // 0=normal, 2=user_adj, 3=setup
    pub frequency_khz: u16,
    pub band: u8,            // 0-10
    pub direction: u8,       // 0=normal, 1=180, 2=bidir
    /// The whole direction byte as the controller sent it, for the log line when it changes.
    pub direction_byte: u8,
    pub off_state: bool,
    pub motors_moving: u8,   // bitfield
    pub freq_min_mhz: u8,
    pub freq_max_mhz: u8,
    pub elements_mm: [u16; 6],
    pub motor_distance_mm: u16,
    pub motor_completion: u16, // 0-60
}

impl Default for UltraBeamStatus {
    fn default() -> Self {
        Self {
            connected: false,
            fw_major: 0,
            fw_minor: 0,
            operation: 0,
            frequency_khz: 0,
            band: 0,
            direction: 0,
            direction_byte: 0,
            off_state: true,
            motors_moving: 0,
            freq_min_mhz: 0,
            freq_max_mhz: 0,
            elements_mm: [0; 6],
            motor_distance_mm: 0,
            motor_completion: 0,
        }
    }
}

pub enum UltraBeamCmd {
    Retract,
    SetFrequency { khz: u16, direction: u8 },
    ReadElements,
    ModifyElement { index: u8, length_mm: u16 },
}

pub fn band_name(band: u8) -> &'static str {
    match band {
        0 => "6m",
        1 => "10m",
        2 => "12m",
        3 => "15m",
        4 => "17m",
        5 => "20m",
        6 => "30m",
        7 => "40m",
        8 => "60m",
        9 => "80m",
        10 => "160m",
        _ => "?",
    }
}

/// Build labels CSV for network broadcast.
/// Format (v1, 11 fields): fw_major,fw_minor,operation,frequency_khz,band,direction,off_state,motors_moving,motor_distance_mm,motor_completion,elements(;-sep)
/// Format (v2, 13 fields): + freq_min_mhz, freq_max_mhz (appended; older clients ignore trailing fields)
pub fn status_labels_string(s: &UltraBeamStatus) -> String {
    let elems: Vec<String> = s.elements_mm.iter().map(|e| e.to_string()).collect();
    format!(
        "{},{},{},{},{},{},{},{},{},{},{},{},{}",
        s.fw_major, s.fw_minor, s.operation, s.frequency_khz, s.band,
        s.direction, s.off_state as u8, s.motors_moving,
        s.motor_distance_mm, s.motor_completion,
        elems.join(";"),
        s.freq_min_mhz, s.freq_max_mhz,
    )
}

// --- Protocol layer ---

/// DLE-escape a single byte: if it's STX, ETX, or DLE, prefix with DLE.
fn quote_byte(byte: u8) -> Vec<u8> {
    if byte == STX || byte == ETX || byte == DLE {
        vec![DLE, byte]
    } else {
        vec![byte]
    }
}

/// Compute UltraBeam checksum over a slice of bytes.
/// Init 0x55, for each byte: chk = (chk ^ byte).wrapping_add(1)
fn compute_checksum(data: &[u8]) -> u8 {
    let mut chk: u8 = 0x55;
    for &b in data {
        chk = (chk ^ b).wrapping_add(1);
    }
    chk
}

/// Build a complete packet: STX + quoted(SEQ, COM, DAT..., CHK) + ETX
fn build_packet(seq: u8, com: u8, data: &[u8]) -> Vec<u8> {
    // Collect raw payload for checksum: SEQ + COM + DATA
    let mut raw = Vec::with_capacity(2 + data.len());
    raw.push(seq);
    raw.push(com);
    raw.extend_from_slice(data);
    let chk = compute_checksum(&raw);

    let mut pkt = Vec::with_capacity(4 + raw.len() * 2);
    pkt.push(STX);
    for &b in &raw {
        pkt.extend(quote_byte(b));
    }
    pkt.extend(quote_byte(chk));
    pkt.push(ETX);
    pkt
}

/// Read a complete packet from the serial port.
/// Returns (seq, com, data_bytes) or error.
/// Uses a state machine: wait for STX, collect DLE-unquoted bytes until ETX,
/// verify checksum.
fn read_packet(port: &mut Box<dyn serialport::SerialPort>) -> Result<(u8, u8, Vec<u8>), String> {
    let mut buf = [0u8; 1];
    let mut payload: Vec<u8> = Vec::with_capacity(128);
    let mut in_packet = false;
    let mut dle_pending = false;

    // Read with timeout - we have ~2s port timeout set
    loop {
        match port.read(&mut buf) {
            Ok(0) => return Err("EOF".to_string()),
            Ok(_) => {
                let b = buf[0];
                if !in_packet {
                    if b == STX {
                        in_packet = true;
                        payload.clear();
                        dle_pending = false;
                    }
                    continue;
                }
                // Inside packet
                if dle_pending {
                    // DLE-quoted byte - take as literal data
                    payload.push(b);
                    dle_pending = false;
                } else if b == DLE {
                    dle_pending = true;
                } else if b == ETX {
                    // End of packet - verify checksum
                    // Payload contains: SEQ, COM, DAT..., CHK
                    if payload.len() < 3 {
                        return Err("Packet too short".to_string());
                    }
                    // Verify: computing checksum over all bytes including CHK should yield 1.
                    // Note: ~every 84-148s the RCU-06 sends an unsolicited broadcast frame
                    // (3 bursts) with a deviating checksum-init that makes verify=0x81. These
                    // are reported by read_packet as "Checksum mismatch (got 129)"
                    // and the poll-loop recovers after ~30s. No functional impact -
                    // motor position is tracked by the RCU-06 itself.
                    let verify = compute_checksum(&payload);
                    if verify != 1 {
                        return Err(format!("Checksum mismatch (got {})", verify));
                    }
                    let seq = payload[0];
                    let com = payload[1];
                    let data = payload[2..payload.len() - 1].to_vec(); // exclude CHK
                    return Ok((seq, com, data));
                } else if b == STX {
                    // Restart packet
                    payload.clear();
                    dle_pending = false;
                } else {
                    payload.push(b);
                }
            }
            Err(ref e) if e.kind() == std::io::ErrorKind::TimedOut => {
                return Err("Timeout".to_string());
            }
            Err(e) => return Err(format!("Read error: {}", e)),
        }
    }
}

/// Send a packet and read the response.
fn send_and_receive(
    port: &mut Box<dyn serialport::SerialPort>,
    seq: u8,
    com: u8,
    data: &[u8],
) -> Result<(u8, u8, Vec<u8>), String> {
    let pkt = build_packet(seq, com, data);
    port.write_all(&pkt).map_err(|e| format!("Write error: {}", e))?;
    port.flush().map_err(|e| format!("Flush error: {}", e))?;
    read_packet(port)
}

/// Parse a CMD_STATUS response (12+ bytes).
fn parse_status(data: &[u8]) -> Result<UltraBeamStatus, String> {
    if data.len() < 12 {
        return Err(format!("Status response too short: {} bytes", data.len()));
    }
    let mut s = UltraBeamStatus::default();
    s.connected = true;
    // RCU-06 USB description v1.1, command 1: byte 1 the minor, byte 2 the major firmware
    // revision; byte 7 the direction in its lower 4 bits (the upper ones are not ours).
    s.fw_minor = data[0];
    s.fw_major = data[1];
    s.direction_byte = data[6];
    s.operation = data[2];
    s.frequency_khz = u16::from_le_bytes([data[3], data[4]]);
    s.band = data[5];
    s.direction = data[6] & 0x0f;
    // byte 7 bit 0 = "any motor moving" / busy. Field name stays `off_state`
    // (even though that is misleading) to avoid breaking the current API; the UI uses
    // bit 0 of `motors_moving` for per-motor display.
    let flags = data[7];
    s.off_state = (flags & 0x01) != 0;
    // byte 8 is a controller-state byte (no motion info); currently not
    // used by the UI. byte 9 is the per-motor moving bitfield:
    // bit 0 = motor 1, bit 1 = motor 2.
    s.motors_moving = data[9];
    s.freq_max_mhz = data[10];
    // data[11..] = trailing bytes, not interpreted
    Ok(s)
}

impl UltraBeam {
    /// Start the serial thread. It opens the port itself and keeps reopening
    /// it while the server runs, so a device that is off at start or whose
    /// USB cable is pulled and put back comes back by itself
    /// (`serial_link`). Watch `status().connected` for whether it answers.
    pub fn new(port_name: &str) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel::<UltraBeamCmd>();
        let status = Arc::new(Mutex::new(UltraBeamStatus::default()));

        let status_for_thread = status.clone();
        let port_name_owned = port_name.to_string();

        std::thread::Builder::new()
            .name("ultrabeam-serial".to_string())
            .spawn(move || {
                let spec = crate::serial_link::PortSpec {
                    baud: 19200,
                    timeout: Duration::from_millis(2000),
                    flow_control: serialport::FlowControl::None,
                };
                crate::serial_link::run(
                    "UltraBeam",
                    &port_name_owned,
                    spec,
                    &cmd_rx,
                    || status_for_thread.lock().unwrap().connected = false,
                    |port, link| ultrabeam_session(port, &cmd_rx, &status_for_thread, link),
                );
            })
            .expect("Failed to spawn UltraBeam thread");

        Self { cmd_tx, status }
    }

    pub fn send_command(&self, cmd: UltraBeamCmd) {
        let _ = self.cmd_tx.send(cmd);
    }

    pub fn status(&self) -> UltraBeamStatus {
        self.status.lock().unwrap().clone()
    }
}

/// The element lengths at connect-time, so the Menu panel can render Element
/// Lengths at once when the operator opens the UltraBeam window with
/// `ultrabeam_show_menu = true` from config. Without this `elements_mm` stays
/// zeroed until the operator toggles Menu off and on (which sends a
/// ReadElements as side-effect).
fn read_initial_elements(
    port: &mut Box<dyn serialport::SerialPort>,
    seq: u8,
    status: &Arc<Mutex<UltraBeamStatus>>,
) {
    match send_and_receive(port, seq, CMD_READ_ELEMENTS, &[]) {
        Ok((_s, _c, data)) => {
            if data.len() >= 12 {
                let mut elements = [0u16; 6];
                for i in 0..6 {
                    elements[i] = u16::from_le_bytes([data[i * 2], data[i * 2 + 1]]);
                }
                status.lock().unwrap().elements_mm = elements;
                debug!("UltraBeam initial elements: {:?}", elements);
            } else {
                warn!("UltraBeam initial elements: short response ({} bytes)", data.len());
            }
        }
        Err(e) => warn!("UltraBeam initial elements read failed: {}", e),
    }
}

/// Polls in a row without an answer after which the port is opened again. A
/// poll that times out takes about 2.5 s, so this is about 15 s of silence.
/// Only a time-out counts: a frame with a bad checksum is an answer, and the
/// RCU-06 sends a few of those on its own every 84 to 148 s.
const POLLS_WITHOUT_ANSWER_TO_REOPEN: u32 = 6;

/// Whether an error from `send_and_receive` is silence: nothing came back.
/// Anything else that is not a lost port (a bad checksum, a short packet) is
/// a device that answered.
fn is_silence(e: &str) -> bool {
    e == "Timeout"
}

/// Whether an error from `send_and_receive` means the port itself is gone
/// (the cable pulled) rather than a device that did not answer in time.
fn is_lost_port(e: &str) -> bool {
    ["Write error", "Flush error", "Read error", "EOF"].iter().any(|p| e.starts_with(p))
}

/// One session on an open port: the initial reads, then commands and polls
/// until the port is lost, the device stays silent, or the server stops.
fn ultrabeam_session(
    mut port: Box<dyn serialport::SerialPort>,
    cmd_rx: &mpsc::Receiver<UltraBeamCmd>,
    status: &Arc<Mutex<UltraBeamStatus>>,
    link: &mut crate::serial_link::Link,
) -> crate::serial_link::SessionEnd {
    use crate::serial_link::SessionEnd;

    std::thread::sleep(Duration::from_millis(200));
    let _ = port.clear(serialport::ClearBuffer::Input);

    let mut seq: u8 = 0;
    let mut silent_polls: u32 = 0;
    let mut answered = false;

    // Initial status query
    match send_and_receive(&mut port, seq, CMD_STATUS, &[]) {
        Ok((_rseq, _rcom, data)) => {
            match parse_status(&data) {
                Ok(parsed) => {
                    let mut s = status.lock().unwrap();
                    *s = parsed;
                    s.connected = true;
                    info!("UltraBeam connected, FW {}.{}", s.fw_major, s.fw_minor);
                    answered = true;
                    link.up();
                }
                Err(e) => debug!("UltraBeam initial parse failed: {}", e),
            }
        }
        Err(e) => {
            if is_lost_port(&e) {
                return SessionEnd::Reconnect(e);
            }
            debug!("UltraBeam initial query failed: {}", e);
            if is_silence(&e) {
                silent_polls += 1;
            }
        }
    }
    seq = seq.wrapping_add(1);

    // The element lengths, once per session, as soon as the RCU-06 answers:
    // here when the first status read did, otherwise at the first poll that
    // does (a RCU-06 switched on during the session).
    if answered {
        read_initial_elements(&mut port, seq, status);
        seq = seq.wrapping_add(1);
    }

    // A command that fails while the RCU-06 has not answered in this session
    // (off on its USB) is expected: log it quietly, not once per command.
    macro_rules! cmd_failed {
        ($($arg:tt)*) => {
            if answered { warn!($($arg)*) } else { debug!($($arg)*) }
        };
    }

    loop {
        // Check for user commands (non-blocking with 500ms timeout for polling)
        match cmd_rx.recv_timeout(Duration::from_millis(500)) {
            Ok(cmd) => {
                match cmd {
                    UltraBeamCmd::Retract => {
                        info!("UltraBeam: Retract");
                        match send_and_receive(&mut port, seq, CMD_RETRACT, &[]) {
                            Ok((_s, _c, data)) => {
                                if data.first() == Some(&UB_OK) {
                                    debug!("UltraBeam retract OK");
                                } else {
                                    warn!("UltraBeam retract response: {:?}", data);
                                }
                            }
                            Err(e) => cmd_failed!("UltraBeam retract failed: {}", e),
                        }
                        seq = seq.wrapping_add(1);
                    }
                    UltraBeamCmd::SetFrequency { mut khz, mut direction } => {
                        // Drain queue: skip intermediate SetFrequency, only send the last one
                        let mut skipped = 0u32;
                        while let Ok(next) = cmd_rx.try_recv() {
                            match next {
                                UltraBeamCmd::SetFrequency { khz: k, direction: d } => {
                                    khz = k;
                                    direction = d;
                                    skipped += 1;
                                }
                                _other => {
                                    // Non-freq command lost - acceptable trade-off vs queue explosion.
                                    // Retract/ReadElements/ModifyElement are rare during rapid stepping.
                                }
                            }
                        }
                        if skipped > 0 {
                            debug!("UltraBeam: skipped {} queued SetFrequency, sending {} kHz", skipped, khz);
                        }
                        let freq_lo = (khz & 0xFF) as u8;
                        let freq_hi = ((khz >> 8) & 0xFF) as u8;
                        let data = [freq_lo, freq_hi, direction];
                        debug!("UltraBeam: SetFrequency {} kHz, dir={}", khz, direction);
                        match send_and_receive(&mut port, seq, CMD_SET_FREQ, &data) {
                            Ok((_s, _c, resp)) => {
                                if resp.first() == Some(&UB_OK) {
                                    debug!("UltraBeam set freq OK");
                                } else {
                                    warn!("UltraBeam set freq response: {:?}", resp);
                                }
                            }
                            Err(e) => cmd_failed!("UltraBeam set freq failed: {}", e),
                        }
                        seq = seq.wrapping_add(1);
                    }
                    UltraBeamCmd::ReadElements => {
                        match send_and_receive(&mut port, seq, CMD_READ_ELEMENTS, &[]) {
                            Ok((_s, _c, data)) => {
                                if data.len() >= 12 {
                                    let mut elements = [0u16; 6];
                                    for i in 0..6 {
                                        elements[i] = u16::from_le_bytes([data[i * 2], data[i * 2 + 1]]);
                                    }
                                    let mut s = status.lock().unwrap();
                                    s.elements_mm = elements;
                                    debug!("UltraBeam elements: {:?}", elements);
                                } else {
                                    warn!("UltraBeam read elements: short response ({} bytes)", data.len());
                                }
                            }
                            Err(e) => cmd_failed!("UltraBeam read elements failed: {}", e),
                        }
                        seq = seq.wrapping_add(1);
                    }
                    UltraBeamCmd::ModifyElement { index, length_mm } => {
                        let len_lo = (length_mm & 0xFF) as u8;
                        let len_hi = ((length_mm >> 8) & 0xFF) as u8;
                        let data = [index, 0, len_lo, len_hi];
                        info!("UltraBeam: ModifyElement {} -> {} mm", index, length_mm);
                        match send_and_receive(&mut port, seq, CMD_MODIFY_ELEMENT, &data) {
                            Ok((_s, _c, resp)) => {
                                if resp.first() == Some(&UB_OK) {
                                    debug!("UltraBeam modify element OK");
                                } else {
                                    warn!("UltraBeam modify element response: {:?}", resp);
                                }
                            }
                            Err(e) => cmd_failed!("UltraBeam modify element failed: {}", e),
                        }
                        seq = seq.wrapping_add(1);
                    }
                }
                // After any command, give the RCU time to process before polling status
                std::thread::sleep(Duration::from_millis(100));
                let _ = port.clear(serialport::ClearBuffer::Input);
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                // Regular poll cycle - query status
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                info!("UltraBeam command channel closed, exiting");
                return SessionEnd::Shutdown;
            }
        }

        // Poll status
        let mut read_elements_now = false;
        match send_and_receive(&mut port, seq, CMD_STATUS, &[]) {
            Ok((_rseq, _rcom, data)) => {
                match parse_status(&data) {
                    Ok(parsed) => {
                        let mut s = status.lock().unwrap();
                        // Preserve elements_mm and motor_progress across status polls -
                        // these are filled by separate CMD_READ_ELEMENTS / CMD_MOTOR_PROGRESS
                        // commands and must not be reset to 0 by every status
                        // poll.
                        let preserved_elements = s.elements_mm;
                        let preserved_motor_dist = s.motor_distance_mm;
                        let preserved_motor_compl = s.motor_completion;
                        if parsed.direction_byte != s.direction_byte {
                            info!("UltraBeam: direction byte {:#04x} (direction {})", parsed.direction_byte, parsed.direction);
                        }
                        *s = parsed;
                        s.elements_mm = preserved_elements;
                        s.motor_distance_mm = preserved_motor_dist;
                        s.motor_completion = preserved_motor_compl;
                        s.connected = true;
                        drop(s);
                        silent_polls = 0;
                        link.up();
                        if !answered {
                            answered = true;
                            read_elements_now = true;
                        }
                    }
                    Err(e) => {
                        // A frame came back: the device is there.
                        debug!("UltraBeam status parse error: {}", e);
                        silent_polls = 0;
                    }
                }
            }
            Err(e) => {
                debug!("UltraBeam status query failed: {}", e);
                if is_lost_port(&e) {
                    return SessionEnd::Reconnect(e);
                }
                if is_silence(&e) {
                    silent_polls += 1;
                    if silent_polls >= POLLS_WITHOUT_ANSWER_TO_REOPEN {
                        return SessionEnd::Reconnect(format!("no answer to {} polls", silent_polls));
                    }
                } else {
                    // A bad checksum or a short packet is still an answer.
                    silent_polls = 0;
                }
            }
        }
        seq = seq.wrapping_add(1);
        if read_elements_now {
            read_initial_elements(&mut port, seq, status);
            seq = seq.wrapping_add(1);
        }

        // Per-motor moving bitfield (motors_moving) contains bit 0 = motor 1, bit 1 =
        // motor 2. Both zero = nobody moving; no progress poll needed.
        {
            let moving = status.lock().unwrap().motors_moving;
            if moving != 0 {
                match send_and_receive(&mut port, seq, CMD_MOTOR_PROGRESS, &[]) {
                    Ok((_s, _c, data)) => {
                        if data.len() >= 4 {
                            let dist = u16::from_le_bytes([data[0], data[1]]);
                            let compl = u16::from_le_bytes([data[2], data[3]]);
                            let mut s = status.lock().unwrap();
                            s.motor_distance_mm = dist;
                            s.motor_completion = compl;
                        }
                    }
                    Err(e) => {
                        debug!("UltraBeam motor_progress query failed: {}", e);
                    }
                }
                seq = seq.wrapping_add(1);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_serial::FakeSerial;

    /// A packet this code builds is a packet this code can read back, and that
    /// holds for a payload full of the three bytes that have to be escaped.
    ///
    /// This is the test the file was missing most: quoting, the checksum and
    /// the reader's state machine only mean anything together, and each of the
    /// three could be wrong in a way the other two hide. 0xF5/0xFA/0xF6 in the
    /// data are exactly the bytes that end a packet early if the quoting is
    /// dropped on either side.
    #[test]
    fn a_packet_survives_being_written_and_read_back() {
        let data = [0x01, STX, 0x02, ETX, DLE, 0x03];
        let fake = FakeSerial::new();
        fake.log().to_read = build_packet(0x2a, CMD_STATUS, &data);
        let mut port = fake.boxed();

        let (seq, com, got) = read_packet(&mut port).expect("a packet we built ourselves");

        assert_eq!(seq, 0x2a);
        assert_eq!(com, CMD_STATUS);
        assert_eq!(got, data, "the escaped bytes come back as themselves");
    }

    /// The three special bytes are escaped and nothing else is.
    #[test]
    fn only_the_three_framing_bytes_are_escaped() {
        for b in [STX, ETX, DLE] {
            assert_eq!(quote_byte(b), vec![DLE, b], "{b:#04x} has to be quoted");
        }
        for b in [0x00, 0x01, 0x55, 0xF4, 0xF7, 0xF9, 0xFB, 0xFF] {
            assert_eq!(quote_byte(b), vec![b], "{b:#04x} must be left alone");
        }
    }

    /// The checksum is defined so that running it over the payload INCLUDING
    /// the checksum byte yields 1. The reader leans on that; if the rule ever
    /// changes on one side only, this is what says so.
    #[test]
    fn the_checksum_closes_on_one() {
        let raw = [0x2a, CMD_STATUS, 0xAA, 0xBB];
        let chk = compute_checksum(&raw);
        let mut with_chk = raw.to_vec();
        with_chk.push(chk);
        assert_eq!(compute_checksum(&with_chk), 1);
        assert_eq!(compute_checksum(&[]), 0x55, "and it starts at 0x55");
    }

    /// One flipped byte in the body is caught.
    #[test]
    fn a_corrupted_packet_is_refused() {
        let mut pkt = build_packet(1, CMD_STATUS, &[0x10, 0x20, 0x30]);
        let i = pkt.len() - 3; // inside the body, clear of STX/CHK/ETX
        pkt[i] ^= 0xFF;
        let fake = FakeSerial::new();
        fake.log().to_read = pkt;
        let mut port = fake.boxed();

        let err = read_packet(&mut port).unwrap_err();
        assert!(err.starts_with("Checksum mismatch"), "got: {err}");
    }

    /// A second STX before the end throws away what came before it. That is
    /// what makes the reader recover from a half packet instead of carrying
    /// its bytes into the next one.
    #[test]
    fn a_new_start_byte_discards_the_half_packet() {
        let mut stream = vec![STX, 0x99, 0x99]; // a packet that never finished
        stream.extend(build_packet(7, CMD_STATUS, &[0x42]));
        let fake = FakeSerial::new();
        fake.log().to_read = stream;
        let mut port = fake.boxed();

        let (seq, _, data) = read_packet(&mut port).expect("the second packet");
        assert_eq!((seq, data), (7, vec![0x42]));
    }

    /// A port with nothing to say is a timeout, not an error and not a packet.
    /// The poll loop tells those apart.
    #[test]
    fn silence_is_a_timeout() {
        let fake = FakeSerial::new();
        let mut port = fake.boxed();
        assert_eq!(read_packet(&mut port).unwrap_err(), "Timeout");
    }

    /// Sending writes the framed packet before it reads, and reads the answer.
    ///
    /// Two things this test had to be beaten into being able to catch, both
    /// found by mutating the code under it rather than by reading it:
    ///
    /// 1. The expected bytes are written out, not expressed as
    ///    `build_packet(..)`. Comparing what was written against the function
    ///    that wrote it passes whatever that function does. Same hole
    ///    `the_hold_is_one_second` in `filter_width.rs` exists to close.
    /// 2. The payload is `STX` on purpose. With an ordinary byte the frame
    ///    contains nothing that needs escaping, so the literal expectation
    ///    still survived `quote_byte` being mutated to escape nothing.
    ///
    /// Checksum by hand over SEQ, COM, DAT: 0x55, (^3)+1 = 0x57, (^1)+1 = 0x57,
    /// (^0xF5)+1 = 0xA3. The 0xF5 in the data is sent as DLE 0xF5; the checksum
    /// 0xA3 is not special and travels bare.
    #[test]
    fn send_and_receive_writes_the_frame_then_reads() {
        let fake = FakeSerial::new();
        fake.log().to_read = build_packet(3, CMD_STATUS, &[0x01]);
        let mut port = fake.boxed();

        let (seq, com, data) = send_and_receive(&mut port, 3, CMD_STATUS, &[STX]).expect("answered");

        assert_eq!(
            fake.log().written,
            vec![STX, 0x03, 0x01, DLE, STX, 0xA3, ETX],
            "the bytes on the wire, spelled out"
        );
        assert_eq!((seq, com, data), (3, CMD_STATUS, vec![0x01]));
    }

    /// Which byte of the status means what. Written out with a distinct value
    /// per position, so a field reading its neighbour cannot pass.
    ///
    /// Note byte 8: it is skipped. `motors_moving` is byte 9, and the comment
    /// above the code says byte 8 carries no motion information. If that ever
    /// turns out to be wrong, this test is where the off-by-one would have been
    /// caught.
    ///
    /// The first version of this said "distinct value per position" and was not.
    /// It carried 0x02 at both 0 and 9, 0x03 at both 2 and 4, and 0x01 at both 6
    /// and 7, so three of the swaps it claims to catch went straight through -
    /// `direction` reading byte 7, `motors_moving` reading byte 0 and
    /// `operation` reading byte 4 all survived mutation testing. The
    /// comment was the promise; the array was the test.
    #[test]
    fn every_status_byte_lands_in_its_own_field() {
        //              0     1     2     3     4     5     6     7     8     9    10    11
        let data = [0x11, 0x22, 0x33, 0xE8, 0x03, 0x55, 0x66, 0x77, 0xEE, 0x99, 0xAA, 0x00];
        let s = parse_status(&data).expect("twelve bytes is enough");

        assert!(s.connected, "a parsed status is a connected one");
        assert_eq!((s.fw_minor, s.fw_major), (0x11, 0x22), "byte 1 minor, byte 2 major");
        assert_eq!(s.operation, 0x33);
        assert_eq!(s.frequency_khz, 0x03E8, "little-endian over bytes 3 and 4");
        assert_eq!(s.band, 0x55);
        assert_eq!(s.direction, 0x06, "the lower 4 bits of byte 7");
        assert_eq!(s.direction_byte, 0x66);
        assert!(s.off_state, "bit 0 of byte 7 (0x77)");
        assert_eq!(s.motors_moving, 0x99, "byte 9, not byte 8 (0xEE)");
        assert_eq!(s.freq_max_mhz, 0xAA);
    }

    /// Eleven bytes is refused, twelve is accepted. The boundary itself, since
    /// every field above is read by index and a short slice would panic.
    #[test]
    fn a_status_shorter_than_twelve_bytes_is_refused() {
        assert!(parse_status(&[0u8; 11]).is_err());
        assert!(parse_status(&[0u8; 12]).is_ok());
        assert!(parse_status(&[0u8; 20]).is_ok(), "and trailing bytes are ignored");
    }

    /// `off_state` is false when bit 0 is clear, whatever the other bits do.
    #[test]
    fn the_busy_flag_reads_bit_zero_only() {
        let mut data = [0u8; 12];
        data[7] = 0xFE; // every bit but the lowest
        assert!(!parse_status(&data).unwrap().off_state);
        data[7] = 0x01;
        assert!(parse_status(&data).unwrap().off_state);
    }

    /// A pulled cable shows as a write, flush or read error and ends the
    /// session at once; a device that is slow or busy shows as a timeout or a
    /// bad packet and is counted instead.
    #[test]
    fn only_a_lost_port_ends_the_session_at_once() {
        assert!(is_lost_port("Write error: device removed"));
        assert!(is_lost_port("Flush error: device removed"));
        assert!(is_lost_port("Read error: device removed"));
        assert!(is_lost_port("EOF"));
        assert!(!is_lost_port("Timeout"));
        assert!(!is_lost_port("Checksum mismatch (got 3)"));
        assert!(!is_lost_port("Packet too short"));
    }

    /// A port that takes no writes is a lost port: the poll says so and does
    /// not count it as one more silent poll.
    #[test]
    fn a_dead_port_is_reported_as_lost() {
        let mut port = FakeSerial::failing_writes_from(0).boxed();
        let err = send_and_receive(&mut port, 0, CMD_STATUS, &[]).unwrap_err();
        assert!(is_lost_port(&err), "{err}");
    }

    /// Run the real session on `port` (with a command sender kept alive) and
    /// give how it ended, or `None` after 10 s.
    fn session_end(port: FakeSerial) -> Option<crate::serial_link::SessionEnd> {
        crate::serial_link::session_end_within_10s(move || {
            let (_tx, rx) = mpsc::channel::<UltraBeamCmd>();
            let status = Arc::new(Mutex::new(UltraBeamStatus::default()));
            let mut link = crate::serial_link::Link::for_test();
            ultrabeam_session(port.boxed(), &rx, &status, &mut link)
        })
    }

    /// A port that takes no writes ends the real session with a reconnect,
    /// in the first status read and in the poll loop: a cable pulled while
    /// everything runs arrives in the loop.
    #[test]
    fn a_dead_port_ends_the_session_with_a_reconnect() {
        for (first_failing_write, where_) in [(0, "first status read"), (1, "poll loop")] {
            let end = session_end(FakeSerial::failing_writes_from(first_failing_write));
            assert!(
                matches!(end, Some(crate::serial_link::SessionEnd::Reconnect(ref why)) if is_lost_port(why)),
                "a dead port in the {where_} did not end the session as a lost port"
            );
        }
    }

    /// A RCU-06 that is off on its USB: six silent polls end the session, and
    /// no element read is sent (it would only fail and warn).
    #[test]
    fn a_silent_port_ends_after_six_polls_without_an_element_read() {
        let port = FakeSerial::new();
        let log = port.clone();
        let end = session_end(port);
        match end {
            Some(crate::serial_link::SessionEnd::Reconnect(why)) => assert_eq!(why, "no answer to 6 polls"),
            _ => panic!("a silent port did not end the session after six polls"),
        }
        let written = log.log().written.clone();
        let elements = build_packet(1, CMD_READ_ELEMENTS, &[]);
        assert!(!written.windows(elements.len()).any(|w| w == elements.as_slice()), "an element read was sent");
    }

    /// Only a time-out is silence. A bad checksum or a short packet is a
    /// RCU-06 that answered, and does not count towards reopening the port.
    #[test]
    fn only_a_timeout_is_silence() {
        assert!(is_silence("Timeout"));
        assert!(!is_silence("Checksum mismatch (got 129)"));
        assert!(!is_silence("Packet too short"));
    }
}
