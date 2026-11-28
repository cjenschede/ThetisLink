// SPDX-License-Identifier: GPL-2.0-or-later
//! The five settings of a StockCorner tuner on its MCP2221A bridge, and the
//! live state of each tuner as the server sends it to the clients.
//!
//! One source for what a setting is (its number on the wire, its range, its
//! step and unit): the server's bridge clamps to it, the server screen and the
//! clients draw their sliders from it, and the wire carries its number.
//!
//! On the wire the state rides in the `labels` text of the tuner's
//! `EquipmentStatus` packet, which an older client leaves unread; setting one
//! goes as an `EquipmentCommand` `CMD_TUNE_SET` with `encode_set`.

/// A tuner setting that the operator adjusts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TunerSetting {
    /// Switch level on the yellow wire (V).
    Threshold,
    /// Width of the dead band around the threshold (V).
    Hysteresis,
    /// The start button stays pressed at least this long (ms).
    MinPress,
    /// A return to idle counts as the end of the tune only after this (ms).
    MinTune,
    /// The yellow wire must settle under this after a tune (V); 0 = no check.
    TunedBelow,
}

impl TunerSetting {
    /// All five, in the order the screens show them.
    pub const ALL: [TunerSetting; 5] =
        [TunerSetting::Threshold, TunerSetting::Hysteresis, TunerSetting::MinPress, TunerSetting::MinTune, TunerSetting::TunedBelow];

    /// Its number on the wire.
    pub const fn id(self) -> u8 {
        match self {
            TunerSetting::Threshold => 1,
            TunerSetting::Hysteresis => 2,
            TunerSetting::MinPress => 3,
            TunerSetting::MinTune => 4,
            TunerSetting::TunedBelow => 5,
        }
    }

    pub fn from_id(id: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.id() == id)
    }

    /// The lowest and highest value it may have. The threshold stays under
    /// what a JC-Control's idle level can reach (about 5 V), the hysteresis
    /// keeps the active/idle window open, and the "tuned below" level stays
    /// under the reachable 6.6 V.
    pub const fn range(self) -> (f32, f32) {
        match self {
            TunerSetting::Threshold => (0.5, 4.5),
            TunerSetting::Hysteresis => (0.1, 2.0),
            TunerSetting::MinPress => (0.0, MIN_PRESS_MAX_MS as f32),
            TunerSetting::MinTune => (0.0, MIN_TUNE_MAX_MS as f32),
            TunerSetting::TunedBelow => (0.0, TUNED_BELOW_MAX_V),
        }
    }

    /// The step of its slider.
    pub const fn step(self) -> f32 {
        match self {
            TunerSetting::Threshold | TunerSetting::Hysteresis => 0.01,
            TunerSetting::MinPress => 10.0,
            TunerSetting::MinTune => 100.0,
            TunerSetting::TunedBelow => 0.05,
        }
    }

    /// Volts or milliseconds.
    pub const fn in_ms(self) -> bool {
        matches!(self, TunerSetting::MinPress | TunerSetting::MinTune)
    }

    /// `v` inside its range (and a whole number of ms for the two in ms).
    pub fn clamp(self, v: f32) -> f32 {
        let (lo, hi) = self.range();
        let v = if v.is_finite() { v.clamp(lo, hi) } else { lo };
        if self.in_ms() { v.round() } else { v }
    }
}

/// Upper bound for the minimum press (ms). The button is never released
/// before the tuner's acknowledgement; 0 releases it on the acknowledgement.
pub const MIN_PRESS_MAX_MS: u32 = 2000;
/// Upper bound for the minimum tune time (ms).
pub const MIN_TUNE_MAX_MS: u32 = 10000;
/// Upper bound for the "tuned below" level (V), under the reachable 6.6 V.
pub const TUNED_BELOW_MAX_V: f32 = 6.0;

/// One tuner as the clients see it.
#[derive(Clone, Debug, PartialEq)]
pub struct TunerLive {
    /// The slot in the server's conf (0-based); what `encode_set` names.
    pub slot: u8,
    /// Its name (the MCP2221A serial, e.g. "tun_JC-4s loop").
    pub label: String,
    pub connected: bool,
    /// The yellow wire now (V), when a sample was read.
    pub yellow_v: Option<f32>,
    /// The five settings, in `TunerSetting::ALL` order.
    pub values: [f32; 5],
    /// The edges the bridge compares each sample to (V), and whether they
    /// were clamped (the slider combination would never trigger).
    pub active_edge_v: f32,
    pub idle_edge_v: f32,
    pub edges_clamped: bool,
}

impl TunerLive {
    pub fn value(&self, s: TunerSetting) -> f32 {
        self.values[TunerSetting::ALL.iter().position(|x| *x == s).expect("in ALL")]
    }
}

/// Between tuners in the labels text, and between the fields of one.
const TUNER_SEP: char = '|';
const FIELD_SEP: char = ';';

/// The labels text of the tuner packet: every tuner, its fields separated.
/// A label is written without the two separators.
pub fn encode_tuners(tuners: &[TunerLive]) -> String {
    tuners
        .iter()
        .map(|t| {
            let label: String = t.label.chars().map(|c| if c == TUNER_SEP || c == FIELD_SEP { ' ' } else { c }).collect();
            let yellow = t.yellow_v.map(|v| format!("{v:.2}")).unwrap_or_default();
            let mut f = vec![
                t.slot.to_string(),
                label,
                (t.connected as u8).to_string(),
                yellow,
            ];
            f.extend(t.values.iter().map(|v| format!("{v}")));
            f.push(format!("{:.2}", t.active_edge_v));
            f.push(format!("{:.2}", t.idle_edge_v));
            f.push((t.edges_clamped as u8).to_string());
            f.join(&FIELD_SEP.to_string())
        })
        .collect::<Vec<_>>()
        .join(&TUNER_SEP.to_string())
}

/// Read back what `encode_tuners` wrote; a tuner that does not read is left
/// out, an empty text is no tuners. Fields after the twelfth are left
/// unread, so a newer server that adds one does not empty an older client.
pub fn decode_tuners(text: &str) -> Vec<TunerLive> {
    text.split(TUNER_SEP)
        .filter(|s| !s.is_empty())
        .filter_map(|one| {
            let f: Vec<&str> = one.split(FIELD_SEP).collect();
            if f.len() < 12 {
                return None;
            }
            let num = |s: &str| s.parse::<f32>().ok().filter(|v| v.is_finite());
            let mut values = [0.0f32; 5];
            for (i, v) in values.iter_mut().enumerate() {
                *v = num(f[4 + i])?;
            }
            Some(TunerLive {
                slot: f[0].parse().ok()?,
                label: f[1].to_string(),
                connected: f[2] == "1",
                yellow_v: if f[3].is_empty() { None } else { Some(num(f[3])?) },
                values,
                active_edge_v: num(f[9])?,
                idle_edge_v: num(f[10])?,
                edges_clamped: f[11] == "1",
            })
        })
        .collect()
}

/// The data of a `CMD_TUNE_SET`: slot, setting, value (f32, big-endian).
pub fn encode_set(slot: u8, setting: TunerSetting, value: f32) -> Vec<u8> {
    let mut d = vec![slot, setting.id()];
    d.extend_from_slice(&value.to_be_bytes());
    d
}

/// Read a `CMD_TUNE_SET`; the value comes back clamped to its range.
pub fn decode_set(data: &[u8]) -> Option<(u8, TunerSetting, f32)> {
    let [slot, id, a, b, c, d] = <[u8; 6]>::try_from(data).ok()?;
    let setting = TunerSetting::from_id(id)?;
    Some((slot, setting, setting.clamp(f32::from_be_bytes([a, b, c, d]))))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tuner(slot: u8, label: &str) -> TunerLive {
        TunerLive {
            slot,
            label: label.to_string(),
            connected: true,
            yellow_v: Some(3.31),
            values: [2.25, 0.5, 400.0, 0.0, 4.5],
            active_edge_v: 2.0,
            idle_edge_v: 2.5,
            edges_clamped: false,
        }
    }

    /// What the server sends reads back as it was, for every tuner; a label
    /// with a separator in it does not break the text; and nothing else reads
    /// as a tuner.
    #[test]
    fn the_tuners_go_there_and_back() {
        let mut two = vec![tuner(0, "tun_JC-4s loop"), tuner(1, "tun_JC-3s  2x30m dipool")];
        two[1].yellow_v = None;
        two[1].connected = false;
        two[1].edges_clamped = true;
        assert_eq!(decode_tuners(&encode_tuners(&two)), two);
        let odd = vec![tuner(2, "a|b;c")];
        let back = decode_tuners(&encode_tuners(&odd));
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].label, "a b c");
        assert!(decode_tuners("").is_empty());
        assert!(decode_tuners("0;x;1").is_empty(), "too few fields");
        let newer = encode_tuners(&two[..1]) + ";a field of a newer server";
        assert_eq!(decode_tuners(&newer), two[..1].to_vec(), "a field more is left unread");
        assert!(decode_tuners("0;x;1;;a;0.5;400;0;4.5;2;2.5;0").is_empty(), "a value that is no number");
        assert_eq!(two[0].value(TunerSetting::MinPress), 400.0);
    }

    /// A setting goes as its number and value, and comes back inside its
    /// range; an unknown number or a short command is nothing.
    #[test]
    fn a_setting_goes_there_and_back_and_inside_its_range() {
        for s in TunerSetting::ALL {
            assert_eq!(TunerSetting::from_id(s.id()), Some(s));
            let (lo, hi) = s.range();
            assert!(lo < hi && s.step() > 0.0);
            assert_eq!(decode_set(&encode_set(3, s, lo)), Some((3, s, lo)));
            assert_eq!(decode_set(&encode_set(3, s, hi + 100.0)), Some((3, s, hi)), "clamped");
            assert_eq!(decode_set(&encode_set(3, s, f32::NAN)), Some((3, s, lo)), "no NaN reaches the bridge");
        }
        assert_eq!(decode_set(&encode_set(0, TunerSetting::MinPress, 401.4)), Some((0, TunerSetting::MinPress, 401.0)));
        assert_eq!(decode_set(&[0, 9, 0, 0, 0, 0]), None);
        assert_eq!(decode_set(&[0, 1, 0]), None);
        let ids: Vec<u8> = TunerSetting::ALL.iter().map(|s| s.id()).collect();
        assert_eq!(ids, vec![1, 2, 3, 4, 5], "the numbers on the wire stay");
        assert_eq!(TunerSetting::Threshold.range(), (0.5, 4.5));
        assert_eq!(TunerSetting::Hysteresis.range(), (0.1, 2.0));
    }
}
