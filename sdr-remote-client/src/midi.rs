// SPDX-License-Identifier: GPL-2.0-or-later

use std::sync::mpsc;
use std::sync::{Arc, Mutex};

use log::{info, warn};
use sdr_remote_surface::RadioFunction;
use midir::{MidiInput, MidiInputConnection, MidiInputPort, MidiOutput, MidiOutputConnection};

// ── Control type ──────────────────────────────────────────────────────

/// How the MIDI control behaves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlType {
    /// Momentary or toggle button (Note On/Off or CC as button)
    Button,
    /// Absolute value slider/knob (CC 0-127)
    Slider,
    /// Relative encoder (CC: 64=center, <64=left, >64=right)
    Encoder,
}

impl ControlType {
    /// The MIDI control a function's kind is learned on.
    pub fn from_kind(kind: sdr_remote_surface::ControlKind) -> Self {
        match kind {
            sdr_remote_surface::ControlKind::Button => Self::Button,
            sdr_remote_surface::ControlKind::Absolute => Self::Slider,
            sdr_remote_surface::ControlKind::Relative => Self::Encoder,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Button => "Button",
            Self::Slider => "Slider",
            Self::Encoder => "Encoder",
        }
    }

    pub fn config_key(&self) -> &'static str {
        match self {
            Self::Button => "button",
            Self::Slider => "slider",
            Self::Encoder => "encoder",
        }
    }

    pub fn from_config_key(key: &str) -> Option<Self> {
        match key {
            "button" => Some(Self::Button),
            "slider" => Some(Self::Slider),
            "encoder" => Some(Self::Encoder),
            _ => None,
        }
    }
}

// ── Mapping ───────────────────────────────────────────────────────────

/// One MIDI -> action mapping.
#[derive(Debug, Clone)]
pub struct MidiMapping {
    /// true = Note On/Off message, false = CC message
    pub is_note: bool,
    /// MIDI channel (0-15), or 255 for "any channel"
    pub channel: u8,
    /// CC number or Note number (0-127)
    pub number: u8,
    /// How to interpret the control value
    pub control_type: ControlType,
    /// What action to trigger
    pub action: RadioFunction,
}

impl MidiMapping {
    /// Serialize to config string: "cc:1:7:slider:master_volume" or "note:1:60:button:ptt"
    pub fn to_config(&self) -> String {
        let msg_type = if self.is_note { "note" } else { "cc" };
        format!(
            "{}:{}:{}:{}:{}",
            msg_type,
            self.channel,
            self.number,
            self.control_type.config_key(),
            self.action.config_key(),
        )
    }

    /// Parse from config string.
    pub fn from_config(s: &str) -> Option<Self> {
        let parts: Vec<&str> = s.split(':').collect();
        if parts.len() != 5 {
            return None;
        }
        let is_note = match parts[0] {
            "note" => true,
            "cc" => false,
            _ => return None,
        };
        let channel: u8 = parts[1].parse().ok()?;
        let number: u8 = parts[2].parse().ok()?;
        let control_type = ControlType::from_config_key(parts[3])?;
        let action = RadioFunction::from_config_key(parts[4])?;
        Some(Self { is_note, channel, number, control_type, action })
    }

    /// Human-readable description for UI display.
    pub fn source_label(&self) -> String {
        let msg = if self.is_note { "Note" } else { "CC" };
        format!("{} ch{} #{}", msg, self.channel + 1, self.number)
    }
}

// ── MIDI event (sent from callback to UI) ─────────────────────────────

/// Parsed MIDI event delivered to the UI thread.
#[derive(Debug, Clone)]
pub enum MidiEvent {
    /// Button/note pressed: action + velocity (>0 = pressed, 0 = released)
    Button(RadioFunction, u8),
    /// Slider/knob absolute: action + value (0-127)
    Slider(RadioFunction, u8),
    /// Encoder relative: action + delta (negative = left, positive = right)
    Encoder(RadioFunction, i8),
    /// Learn mode: raw event info for mapping (is_note, channel, number, value)
    Learn(bool, u8, u8, u8),
}

// ── MIDI manager ──────────────────────────────────────────────────────

/// Manages MIDI input/output: device enumeration, connection, event dispatch, LED feedback.
pub struct MidiManager {
    /// Active input connection (keeps callback alive; dropped on disconnect)
    connection: Option<MidiInputConnection<()>>,
    /// Active output connection for LED feedback
    out_connection: Option<MidiOutputConnection>,
    /// Name of the connected port
    connected_port_name: String,
    /// Receiver for events from the MIDI callback
    pub event_rx: mpsc::Receiver<MidiEvent>,
    /// Sender cloned into the callback
    event_tx: mpsc::Sender<MidiEvent>,
    /// Current mappings (shared with callback via Arc<Mutex>)
    mappings: Arc<Mutex<Vec<MidiMapping>>>,
    /// Learn mode: when true, next MIDI message sends Learn event instead of mapped action
    learn_mode: Arc<Mutex<bool>>,
}

impl MidiManager {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            connection: None,
            out_connection: None,
            connected_port_name: String::new(),
            event_rx: rx,
            event_tx: tx,
            mappings: Arc::new(Mutex::new(Vec::new())),
            learn_mode: Arc::new(Mutex::new(false)),
        }
    }

    /// List available MIDI input port names.
    pub fn list_ports() -> Vec<String> {
        let midi_in = match MidiInput::new("ThetisLink-probe") {
            Ok(m) => m,
            Err(e) => {
                warn!("MIDI init failed: {}", e);
                return Vec::new();
            }
        };
        let ports = midi_in.ports();
        ports
            .iter()
            .filter_map(|p| midi_in.port_name(p).ok())
            .collect()
    }

    /// Connect to the MIDI port with the given name.
    pub fn connect(&mut self, port_name: &str) -> bool {
        // Drop previous connection
        self.disconnect();

        let midi_in = match MidiInput::new("ThetisLink") {
            Ok(m) => m,
            Err(e) => {
                warn!("MIDI init failed: {}", e);
                return false;
            }
        };

        let port = self.find_port(&midi_in, port_name);
        let port = match port {
            Some(p) => p,
            None => {
                warn!("MIDI port '{}' not found", port_name);
                return false;
            }
        };

        let tx = self.event_tx.clone();
        let mappings = self.mappings.clone();
        let learn = self.learn_mode.clone();

        match midi_in.connect(
            &port,
            "thetislink-in",
            move |_timestamp, message, _| {
                Self::handle_message(message, &tx, &mappings, &learn);
            },
            (),
        ) {
            Ok(conn) => {
                info!("MIDI connected: {}", port_name);
                self.connection = Some(conn);
                self.connected_port_name = port_name.to_string();

                // Also try to connect MIDI output for LED feedback
                self.connect_output(port_name);

                true
            }
            Err(e) => {
                warn!("MIDI connect failed: {}", e);
                false
            }
        }
    }

    /// Disconnect the current MIDI port.
    pub fn disconnect(&mut self) {
        if let Some(conn) = self.out_connection.take() {
            conn.close();
        }
        if let Some(conn) = self.connection.take() {
            conn.close();
            info!("MIDI disconnected");
        }
        self.connected_port_name.clear();
    }

    /// Whether a MIDI device is currently connected.
    pub fn is_connected(&self) -> bool {
        self.connection.is_some()
    }

    /// Name of the connected port.
    #[allow(dead_code)] // future UI helper for MIDI status display
    pub fn connected_port_name(&self) -> &str {
        &self.connected_port_name
    }

    /// Set learn mode on/off.
    pub fn set_learn_mode(&self, enabled: bool) {
        if let Ok(mut lm) = self.learn_mode.lock() {
            *lm = enabled;
        }
    }

    /// Check if learn mode is active.
    #[allow(dead_code)] // future UI helper for MIDI learn-state display
    pub fn is_learn_mode(&self) -> bool {
        self.learn_mode.lock().map_or(false, |lm| *lm)
    }

    /// Replace all mappings.
    pub fn set_mappings(&self, new_mappings: Vec<MidiMapping>) {
        if let Ok(mut m) = self.mappings.lock() {
            *m = new_mappings;
        }
    }

    /// Get a clone of the current mappings.
    pub fn get_mappings(&self) -> Vec<MidiMapping> {
        self.mappings.lock().map_or_else(|_| Vec::new(), |m| m.clone())
    }

    /// Add a single mapping.
    pub fn add_mapping(&self, mapping: MidiMapping) {
        if let Ok(mut m) = self.mappings.lock() {
            // Remove existing mapping for same source (same is_note + channel + number)
            m.retain(|existing| {
                !(existing.is_note == mapping.is_note
                    && existing.channel == mapping.channel
                    && existing.number == mapping.number)
            });
            m.push(mapping);
        }
    }

    /// Remove mapping at index.
    pub fn remove_mapping(&self, index: usize) {
        if let Ok(mut m) = self.mappings.lock() {
            if index < m.len() {
                m.remove(index);
            }
        }
    }

    /// Send LED on/off for a specific action. Finds the mapping and sends
    /// Note On (velocity 127) or Note Off (velocity 0) to the output port.
    /// For CC-mapped buttons, sends CC value 127 or 0.
    pub fn send_led(&mut self, action: RadioFunction, on: bool) {
        let conn = match self.out_connection.as_mut() {
            Some(c) => c,
            None => return,
        };
        let mappings = match self.mappings.lock() {
            Ok(m) => m.clone(),
            Err(_) => return,
        };
        for mapping in &mappings {
            if mapping.action != action || mapping.control_type != ControlType::Button {
                continue;
            }
            let velocity = if on { 127u8 } else { 0u8 };
            let msg = if mapping.is_note {
                // Note On with velocity 0 = LED off, velocity 127 = LED on
                [0x90 | (mapping.channel & 0x0F), mapping.number, velocity]
            } else {
                // CC value 127 = on, 0 = off
                [0xB0 | (mapping.channel & 0x0F), mapping.number, velocity]
            };
            let _ = conn.send(&msg);
            return;
        }
    }

    // ── Private ───────────────────────────────────────────────────────

    /// Try to connect MIDI output to a port matching the input name.
    fn connect_output(&mut self, input_name: &str) {
        let midi_out = match MidiOutput::new("ThetisLink-out") {
            Ok(m) => m,
            Err(e) => {
                warn!("MIDI output init failed: {}", e);
                return;
            }
        };
        let ports = midi_out.ports();
        // Try exact match first, then substring match
        let port = ports.iter().find(|p| {
            midi_out.port_name(p).map_or(false, |n| n == input_name)
        }).or_else(|| {
            // Many controllers have slightly different in/out names,
            // try matching by common prefix (first 10 chars or device name)
            let prefix = if input_name.len() > 10 { &input_name[..10] } else { input_name };
            ports.iter().find(|p| {
                midi_out.port_name(p).map_or(false, |n| n.starts_with(prefix))
            })
        });
        match port {
            Some(p) => {
                let port_name = midi_out.port_name(p).unwrap_or_default();
                match midi_out.connect(p, "thetislink-out") {
                    Ok(conn) => {
                        info!("MIDI output connected: {}", port_name);
                        self.out_connection = Some(conn);
                    }
                    Err(e) => {
                        warn!("MIDI output connect failed: {}", e);
                    }
                }
            }
            None => {
                info!("No matching MIDI output port found for LED feedback");
            }
        }
    }

    fn find_port(&self, midi_in: &MidiInput, name: &str) -> Option<MidiInputPort> {
        let ports = midi_in.ports();
        for port in &ports {
            if let Ok(pname) = midi_in.port_name(port) {
                if pname == name {
                    return Some(port.clone());
                }
            }
        }
        None
    }

    /// Parse raw MIDI bytes and dispatch events.
    fn handle_message(
        msg: &[u8],
        tx: &mpsc::Sender<MidiEvent>,
        mappings: &Arc<Mutex<Vec<MidiMapping>>>,
        learn: &Arc<Mutex<bool>>,
    ) {
        if msg.is_empty() {
            return;
        }

        let status = msg[0];
        let msg_type = status & 0xF0;
        let channel = status & 0x0F;

        let (is_note, number, value) = match msg_type {
            0x90 if msg.len() >= 3 => {
                // Note On (velocity 0 = Note Off)
                (true, msg[1], msg[2])
            }
            0x80 if msg.len() >= 3 => {
                // Note Off
                (true, msg[1], 0u8)
            }
            0xB0 if msg.len() >= 3 => {
                // Control Change
                (false, msg[1], msg[2])
            }
            _ => return, // Ignore other message types
        };

        // Learn mode: send raw event info
        // A note released is never the control being learned: it belongs to the press
        // before, which may have been a PTT key held while "Learn" was clicked. It goes on
        // to its mapping like any release.
        // A CC going to 0 on a number already mapped as a button is that button's release too
        // (controllers send keys as CC 127/0).
        let released_button = value == 0
            && (is_note
                || mappings.lock().map_or(false, |m| {
                    m.iter().any(|x| {
                        !x.is_note
                            && x.number == number
                            && (x.channel == 255 || x.channel == channel)
                            && x.control_type == ControlType::Button
                    })
                }));
        if learn.lock().map_or(false, |lm| *lm) && !released_button {
            let _ = tx.send(MidiEvent::Learn(is_note, channel, number, value));
            return;
        }

        // Find matching mapping
        let mappings = match mappings.lock() {
            Ok(m) => m,
            Err(_) => return,
        };

        for mapping in mappings.iter() {
            if mapping.is_note != is_note {
                continue;
            }
            if mapping.channel != 255 && mapping.channel != channel {
                continue;
            }
            if mapping.number != number {
                continue;
            }

            let event = match mapping.control_type {
                ControlType::Button => MidiEvent::Button(mapping.action, value),
                ControlType::Slider => MidiEvent::Slider(mapping.action, value),
                ControlType::Encoder => {
                    // Two's complement relative encoding:
                    // 0x01-0x3F = positive (clockwise), 0x41-0x7F = negative (counter-clockwise)
                    // 0x7F = -1, 0x7E = -2, etc.
                    let delta = if value <= 0x3F {
                        value as i8 // 1..63 = positive
                    } else {
                        (value as i16 - 128) as i8 // 65..127 -> -63..-1
                    };
                    if delta != 0 {
                        MidiEvent::Encoder(mapping.action, delta)
                    } else {
                        return;
                    }
                }
            };
            let _ = tx.send(event);
            return; // First match wins
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ControlType;
    use sdr_remote_surface::ControlKind;

    #[test]
    fn a_kind_is_learned_on_its_own_control() {
        assert_eq!(ControlType::from_kind(ControlKind::Button), ControlType::Button);
        assert_eq!(ControlType::from_kind(ControlKind::Absolute), ControlType::Slider);
        assert_eq!(ControlType::from_kind(ControlKind::Relative), ControlType::Encoder);
    }
}
