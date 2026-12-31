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

/// Why the last tune failed, while the tuner shows that it did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TuneFailure {
    /// Its MCP2221A board is not there.
    NoBoard,
    /// The yellow wire was low before the press: the tuner is off or busy.
    NotReady,
    /// The yellow wire never went under the threshold after the press.
    NoAnswer,
    /// It started and did not finish in time.
    TooLong,
    /// It finished, with the yellow wire above "tuned below".
    NotTuned,
}

impl TuneFailure {
    pub const ALL: [TuneFailure; 5] =
        [TuneFailure::NoBoard, TuneFailure::NotReady, TuneFailure::NoAnswer, TuneFailure::TooLong, TuneFailure::NotTuned];

    /// Its number on the wire.
    pub const fn id(self) -> u8 {
        match self {
            TuneFailure::NoBoard => 1,
            TuneFailure::NotReady => 2,
            TuneFailure::NoAnswer => 3,
            TuneFailure::TooLong => 4,
            TuneFailure::NotTuned => 5,
        }
    }

    pub fn from_id(id: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.id() == id)
    }

    /// Short enough for a panel key.
    pub const fn text(self) -> &'static str {
        match self {
            TuneFailure::NoBoard => "no board",
            TuneFailure::NotReady => "not ready",
            TuneFailure::NoAnswer => "no answer",
            TuneFailure::TooLong => "too long",
            TuneFailure::NotTuned => "not tuned",
        }
    }
}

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
    /// The antenna of the Amplitec it is on (1 to 6); `None` when its conf names none, or from a
    /// server that does not send it.
    pub position: Option<u8>,
    /// Why its last tune failed, as long as it shows that; `None` from a server that does not
    /// send it.
    pub failure: Option<TuneFailure>,
    /// The state of the packet it comes in is this one's. With none that has it, the server does
    /// not say.
    pub in_use: bool,
}

impl TunerLive {
    /// Its name without what the server puts around it: "Tuner1 (tun_JC-4s loop)" is "JC-4s loop".
    pub fn name(&self) -> String {
        let inside = self.label.split_once('(').and_then(|(_, rest)| rest.strip_suffix(')')).unwrap_or(&self.label);
        inside.strip_prefix(TUNER_SERIAL_PREFIX).unwrap_or(inside).split_whitespace().collect::<Vec<_>>().join(" ")
    }

    pub fn value(&self, s: TunerSetting) -> f32 {
        self.values[TunerSetting::ALL.iter().position(|x| *x == s).expect("in ALL")]
    }
}

/// What the MCP2221A serial of a tuner's board begins with.
pub const TUNER_SERIAL_PREFIX: &str = "tun_";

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
            f.push(t.position.map(|p| p.to_string()).unwrap_or_default());
            f.push(t.failure.map(|x| x.id().to_string()).unwrap_or_default());
            f.push(if t.in_use { "1" } else { "" }.to_string());
            f.join(&FIELD_SEP.to_string())
        })
        .collect::<Vec<_>>()
        .join(&TUNER_SEP.to_string())
}

/// Read back what `encode_tuners` wrote; a tuner that does not read is left
/// out, an empty text is no tuners. The thirteenth, the antenna, the fourteenth, why a tune failed,
/// and the fifteenth, whether it is the one in use, may be missing (an older server), and what comes
/// after it is left unread, so a newer server that adds a field does not empty an older client.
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
                position: f.get(12).and_then(|p| p.parse().ok()),
                failure: f.get(13).and_then(|p| p.parse().ok()).and_then(TuneFailure::from_id),
                in_use: f.get(14) == Some(&"1"),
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
            position: Some(slot + 2),
            failure: None,
            in_use: slot == 1,
        }
    }

    /// Every reason goes there and back with its own text; a server that sends none, and a number
    /// of a newer one, is no reason.
    #[test]
    fn the_reason_of_a_failed_tune_goes_there_and_back() {
        for why in TuneFailure::ALL {
            let one = vec![TunerLive { failure: Some(why), ..tuner(0, "a") }];
            assert_eq!(decode_tuners(&encode_tuners(&one)), one);
            assert!(TuneFailure::ALL.iter().all(|o| *o == why || o.text() != why.text()), "{why:?}");
        }
        let ids: Vec<u8> = TuneFailure::ALL.iter().map(|f| f.id()).collect();
        assert_eq!(ids, [1, 2, 3, 4, 5], "the numbers on the wire stay");
        for text in ["0;x;1;;2.25;0.5;400;0;4.5;2;2.5;0;3", "0;x;1;;2.25;0.5;400;0;4.5;2;2.5;0;3;", "0;x;1;;2.25;0.5;400;0;4.5;2;2.5;0;3;99"] {
            assert_eq!(decode_tuners(text).iter().map(|t| (t.position, t.failure, t.in_use)).collect::<Vec<_>>(), [(Some(3), None, false)], "{text}");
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
        two[1].position = None;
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
        let older = "0;x;1;;2.25;0.5;400;0;4.5;2;2.5;0";
        assert_eq!(decode_tuners(older).iter().map(|t| t.position).collect::<Vec<_>>(), [None], "an older server does not say where it is");
        assert!(decode_tuners("0;x;1;;a;0.5;400;0;4.5;2;2.5;0").is_empty(), "a value that is no number");
        assert_eq!(two[0].value(TunerSetting::MinPress), 400.0);
        for (label, name) in [("Tuner1 (tun_JC-4s loop)", "JC-4s loop"), ("Tuner2 (tun_JC-3s  2x30m (dipool))", "JC-3s 2x30m (dipool)"), ("Tuner1 (JC-4s)", "JC-4s"), ("tun_a", "a"), ("", "")] {
            assert_eq!(tuner(0, label).name(), name);
        }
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
