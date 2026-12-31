// SPDX-License-Identifier: GPL-2.0-or-later
//! How the screens and the panels name a frequency, a band, a mode and a radio's settings: one
//! place for every front-end and for what a panel key shows (`radio_state`).

/// The band a frequency is on, "" outside every band (`band_plan`, one table for every place).
pub fn band_label(hz: u64) -> &'static str {
    sdr_remote_core::band_plan::band_of(hz).unwrap_or("")
}

/// Format frequency with dots as thousands separators (e.g. 14.205.350)
pub fn format_frequency(hz: u64) -> String {
    let s = hz.to_string();
    let mut result = String::new();
    for (i, c) in s.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            result.push('.');
        }
        result.push(c);
    }
    result.chars().rev().collect()
}

/// The AGC modes by number, as Thetis numbers them: the RX1/RX2 boxes and a surface key.
pub const AGC_MODE_LABELS: [&str; 6] = ["Off", "Long", "Slow", "Med", "Fast", "Custom"];

/// Full mode-set (popouts). (mode_val, label) - mode_val comes from the
/// TCI-protocol: 0=LSB, 1=USB, 3=CW-L, 4=CW-U, 5=FM, 6=AM, 7=DIGU, 9=DIGL,
/// 10=SAM (synchronous AM, AM-variant).
pub const MODES_EXTENDED: &[(u8, &str)] = &[
    (0, "LSB"), (1, "USB"), (3, "CW-L"), (4, "CW-U"),
    (6, "AM"), (10, "SAM"), (5, "FM"), (7, "DIGU"), (9, "DIGL"),
];

/// Each VRX mode with the number the SDR has for it (`sdr_remote_surface::MODES`, SAM 10), which the
/// mode keys go by.
const VRX_AS_SDR: [(u8, u8); 5] = [(1, 0), (0, 1), (2, 6), (3, 10), (4, 5)];

/// A VRX mode by the SDR's number.
pub fn vrx_mode_as_sdr(mode: u8) -> u8 {
    VRX_AS_SDR.iter().find(|m| m.0 == mode).map_or(u8::MAX, |m| m.1)
}

/// The VRX mode for a mode by the SDR's number; `None` for one a VRX does not have.
pub fn vrx_mode_number(sdr: u8) -> Option<u8> {
    VRX_AS_SDR.iter().find(|m| m.1 == sdr).map(|m| m.0)
}

/// The name of a VRX mode, as on its buttons.
pub fn vrx_mode_label(mode: u8) -> &'static str {
    match mode {
        0 => "USB", 1 => "LSB", 2 => "AM", 3 => "SAM", 4 => "FM",
        _ => "?",
    }
}

/// The name of a Yaesu AGC setting, as on its button.
pub fn yaesu_agc_name(agc: u8) -> &'static str {
    match agc { 1 => "FAST", 2 => "MID", 3 => "SLOW", _ => "AUTO" }
}

/// The name of a pre-amp setting, as on its button.
pub fn yaesu_ipo_name(ipo: u8) -> &'static str {
    match ipo { 0 => "IPO", 1 => "AMP1", _ => "AMP2" }
}

/// Whether a Yaesu's own ATU can work: HF and 6 m (below 54 MHz), not in FM or C4FM. For its
/// Tune and ATU buttons and the panel keys that do the same.
pub fn yaesu_atu_available(freq_hz: u64, mode: u8) -> bool {
    freq_hz >= 1 && freq_hz < 54_000_000 && !matches!(mode, 5 | 12)
}

/// The name of a Yaesu mode as on its buttons; `None` for one that is not a button.
pub fn yaesu_mode_name(mode: u8) -> Option<String> {
    sdr_remote_surface::MODES.iter().find(|(m, _)| *m == mode).map(|(_, n)| n.to_string())
}

/// The RF2K's band index is the server's (`parse_band`: 0 = 160 m up to
/// 10 = 6 m). Until build 204 this list ran the other way round - the
/// UltraBeam's order - and showed 15 m for 40 m.
pub fn rf2k_band_name(band: u8) -> &'static str {
    sdr_remote_core::rf2k_drive::BAND_NAMES.get(band as usize).copied().unwrap_or("?")
}

/// What a band key shows: the band, also the VHF and UHF bands a Yaesu steps to, else the
/// frequency (a band key of a Yaesu also stops on general coverage and air). The HF bands come
/// from `band_label`; the bands above 6 m are only named here.
pub fn band_or_frequency(hz: u64) -> String {
    let hf = band_label(hz);
    let named = match hz {
        _ if !hf.is_empty() => hf,
        70_000_000..=70_499_999 => "4m",
        144_000_000..=147_999_999 => "2m",
        430_000_000..=439_999_999 => "70cm",
        _ => "",
    };
    if named.is_empty() && hz > 0 { format_frequency(hz) } else { named.to_string() }
}

/// The radios' types, per slot, for the labels that name a slot: one rule for the panel keys, the
/// tables and the pickers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RadioNames([Option<&'static str>; 2]);

impl RadioNames {
    /// The types of the two slots, `None` for one not known. Two radios of one type are not told
    /// apart by it, so both keep their number.
    pub fn of(names: [Option<&'static str>; 2]) -> Self {
        Self(if names[0] == names[1] { [None, None] } else { names })
    }

    /// The names of the two slots from what the server says of them: a type once the server has
    /// named its radios (`known`) and the slot is set up, else none.
    pub fn of_radios(known: bool, configured: [bool; 2], models: [u8; 2]) -> Self {
        let name = |slot: usize| (known && configured[slot]).then(|| sdr_remote_core::protocol::radio_type_name(models[slot])).flatten();
        Self::of([name(0), name(1)])
    }

    /// A function's label: "FT991A PTT" for "Radio1 PTT", else as it is.
    pub fn label(&self, label: &str) -> String {
        for (word, name) in ["Radio1 ", "Radio2 "].into_iter().zip(self.0) {
            if let (Some(rest), Some(name)) = (label.strip_prefix(word), name) {
                return format!("{name} {rest}");
            }
        }
        label.to_string()
    }

    /// A group of the picker: "Yaesu 1: FT991A" for "Yaesu 1".
    fn group_name(&self, title: &str) -> Option<&'static str> {
        ["Yaesu 1", "Yaesu 2"].iter().position(|t| *t == title).and_then(|i| self.0[i])
    }

    pub fn group_title(&self, title: &str) -> String {
        self.group_name(title).map_or(title.to_string(), |name| format!("{title}: {name}"))
    }
}
