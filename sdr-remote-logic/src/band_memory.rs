// SPDX-License-Identifier: GPL-2.0-or-later
//! The memory per band of RX1 and RX2: what a band button or a band key keeps of the band it leaves
//! (frequency, mode, filter, NR) and gives back on the band it goes to. One place for the desktop's
//! buttons, its band keys and the phone's band keys; each front-end keeps the memories itself
//! (`RadioHost::band_memory`), the desktop in its settings file and the phone in a file of its own,
//! both as the lines of [`line`].

use std::collections::HashMap;
use std::time::Instant;

use sdr_remote_core::protocol::ControlId;

use crate::commands::Command;
use crate::filter_width::edges_fit_mode;
use crate::radio_function::RadioHost;
use crate::radio_names::band_label;

/// The bands of the band buttons and keys, each with the frequency it opens on when nothing is
/// remembered.
pub const BANDS: &[(&str, u64)] = &[
    ("160m", 1_900_000),
    ("80m", 3_700_000),
    // 5.354 MHz: inside the WRC-15 allocation (5351.5-5366.5) and on its
    // all-modes part, matching the phone-segment spot every other band uses.
    // The old 5.351 sat 500 Hz below the band.
    ("60m", 5_354_000),
    ("40m", 7_100_000),
    ("30m", 10_120_000),
    ("20m", 14_200_000),
    ("17m", 18_100_000),
    ("15m", 21_200_000),
    ("12m", 24_930_000),
    ("10m", 28_500_000),
    ("6m", 50_200_000),
];

/// What a band keeps: the last frequency, mode, filter edges (0..0: none) and NR on it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BandMemory {
    pub frequency_hz: u64,
    pub mode: u8,
    pub filter_low_hz: i32,
    pub filter_high_hz: i32,
    pub nr_level: u8,
}

/// The memories, by band name.
pub type BandMemories = HashMap<String, BandMemory>;

/// The band `direction` (+1 up, -1 down) from the one `freq_hz` is on, round; outside every band,
/// the first.
pub fn band_after(freq_hz: u64, direction: i32) -> (&'static str, u64) {
    let current = band_label(freq_hz);
    let at = match BANDS.iter().position(|&(name, _)| name == current) {
        Some(i) => (i as i32 + direction).rem_euclid(BANDS.len() as i32) as usize,
        None => 0,
    };
    BANDS[at]
}

/// The prefix of a memory's line.
const LINE_PREFIX: &str = "band_mem_";

/// A memory as a line of a settings file: `band_mem_40m=7073000:1:-100:2800:2`.
pub fn line(band: &str, m: &BandMemory) -> String {
    format!("{LINE_PREFIX}{band}={}:{}:{}:{}:{}", m.frequency_hz, m.mode, m.filter_low_hz, m.filter_high_hz, m.nr_level)
}

/// A line of [`line`]: `None` for another line. A line with the prefix that cannot be read is
/// `Some(None)`, so a reader knows it was one of these.
pub fn read_line(line: &str) -> Option<Option<(String, BandMemory)>> {
    let rest = line.strip_prefix(LINE_PREFIX)?;
    let Some((band, value)) = rest.split_once('=') else { return Some(None) };
    let parts: Vec<&str> = value.trim().split(':').collect();
    if parts.len() < 5 {
        return Some(None);
    }
    let read = || -> Option<BandMemory> {
        Some(BandMemory {
            frequency_hz: parts[0].parse().ok()?,
            mode: parts[1].parse().ok()?,
            filter_low_hz: parts[2].parse().ok()?,
            filter_high_hz: parts[3].parse().ok()?,
            nr_level: parts[4].parse().ok()?,
        })
    };
    Some(read().map(|m| (band.to_string(), m)))
}

/// Every memory as lines, in the order of [`BANDS`] (then any other name, sorted), so a file written
/// twice from the same memories is the same file.
pub fn text(memories: &BandMemories) -> String {
    let mut names: Vec<&String> = memories.keys().collect();
    names.sort_by_key(|n| (BANDS.iter().position(|(b, _)| b == n).unwrap_or(BANDS.len()), n.as_str()));
    names.iter().map(|n| line(n, &memories[*n]) + "\n").collect()
}

/// The memories of a text of [`text`]; other lines and unreadable ones are left out.
pub fn read_text(text: &str) -> BandMemories {
    text.lines().filter_map(read_line).flatten().collect()
}

/// Keeps what RX1 or RX2 (`rx2`) is on now as the memory of its band: nothing outside a band or
/// before a frequency is known, and only edges that fit the mode (0..0 keeps none).
pub fn save_current<H: RadioHost + ?Sized>(h: &mut H, rx2: bool) {
    let (freq, mode, flo, fhi, nr) = if rx2 {
        (h.rx2_frequency_hz(), h.rx2_mode(), h.rx2_filter_low_hz(), h.rx2_filter_high_hz(), h.rx2_nr_level())
    } else {
        (h.frequency_hz(), h.mode(), h.filter_low_hz(), h.filter_high_hz(), h.nr_level())
    };
    if freq == 0 {
        return;
    }
    let band = band_label(freq);
    if band.is_empty() {
        return;
    }
    // Only edges that fit the mode (build 243); 0..0 restores none.
    let (flo, fhi) = if (flo, fhi) == (0, 0) || edges_fit_mode(mode, flo, fhi) {
        (flo, fhi)
    } else {
        log::info!("Band memory {}: filter {} .. {} Hz does not fit mode {}: not kept", band, flo, fhi, mode);
        (0, 0)
    };
    h.keep_band_memory(band, BandMemory { frequency_hz: freq, mode, filter_low_hz: flo, filter_high_hz: fhi, nr_level: nr });
}

/// Gives RX1 or RX2 (`rx2`) back what band `band` keeps, or `default_freq` when it keeps nothing:
/// the mode first (not RX1's while transmitting: the server drops it then), then the frequency,
/// the filter if it fits the mode the radio keeps, and the NR.
pub fn restore<H: RadioHost + ?Sized>(h: &mut H, rx2: bool, band: &str, default_freq: u64) {
    let Some(mem) = h.band_memory(band) else {
        h.send(if rx2 { Command::SetFrequencyRx2(default_freq) } else { Command::SetFrequency(default_freq) });
        if rx2 {
            h.set_pending_freq_b(default_freq);
        } else {
            h.set_pending_freq_a(default_freq);
        }
        return;
    };
    let (cur_mode, cur_nr) = if rx2 { (h.rx2_mode(), h.rx2_nr_level()) } else { (h.mode(), h.nr_level()) };
    // Skip a VFO-A (TX) mode change during own TX: the server drops it (Thetis-bug workaround) and
    // Thetis won't echo, so an optimistic update would leave the indication stuck out of sync. RX2
    // is RX-only. As every mode chosen here: taken at once and held against the server's echoes;
    // the filter below is set after it, so its own hold stands.
    let block_mode = !rx2 && h.thetis_mode_locked();
    if mem.mode != cur_mode && !block_mode {
        h.select_sdr_mode(rx2, mem.mode);
    }
    h.send(if rx2 { Command::SetFrequencyRx2(mem.frequency_hz) } else { Command::SetFrequency(mem.frequency_hz) });
    if rx2 {
        h.set_pending_freq_b(mem.frequency_hz);
    } else {
        h.set_pending_freq_a(mem.frequency_hz);
    }
    // Only edges that fit the mode (build 243): Thetis takes what it is sent, and an LSB with a
    // USB filter came back on every return to the band. Otherwise Thetis keeps its own filter for
    // the mode. The mode Thetis keeps: the remembered one, unless its change was skipped above.
    let kept_mode = if mem.mode != cur_mode && block_mode { cur_mode } else { mem.mode };
    let fits = edges_fit_mode(kept_mode, mem.filter_low_hz, mem.filter_high_hz);
    if (mem.filter_low_hz != 0 || mem.filter_high_hz != 0) && !fits {
        log::info!("Band memory {}: filter {} .. {} Hz does not fit mode {}: not restored", band, mem.filter_low_hz, mem.filter_high_hz, kept_mode);
    }
    if fits {
        let (low, high) = if rx2 { (ControlId::Rx2FilterLow, ControlId::Rx2FilterHigh) } else { (ControlId::FilterLow, ControlId::FilterHigh) };
        h.send(Command::SetControl(low, mem.filter_low_hz as i16 as u16));
        h.send(Command::SetControl(high, mem.filter_high_hz as i16 as u16));
        // Held as a filter set here: without it the next server state overwrites the restored
        // filter before Thetis has echoed it back.
        if rx2 {
            h.set_rx2_filter_low_hz(mem.filter_low_hz);
            h.set_rx2_filter_high_hz(mem.filter_high_hz);
            h.set_rx2_filter_changed_at(Some(Instant::now()));
        } else {
            h.set_filter_low_hz(mem.filter_low_hz);
            h.set_filter_high_hz(mem.filter_high_hz);
            h.set_filter_changed_at(Some(Instant::now()));
        }
    }
    if mem.nr_level != cur_nr {
        h.send(Command::SetControl(if rx2 { ControlId::Rx2NoiseReduction } else { ControlId::NoiseReduction }, u16::from(mem.nr_level)));
        if rx2 {
            h.set_rx2_nr_level(mem.nr_level);
        } else {
            h.set_nr_level(mem.nr_level);
        }
    }
}

/// A band chosen for RX1 or RX2 (`rx2`), by a band button or a band key: the band it leaves kept,
/// the band chosen given back, and then kept by the front-end (`RadioHost::band_switched`), once
/// per switch, also from outside every band.
pub fn switch_to<H: RadioHost + ?Sized>(h: &mut H, rx2: bool, band: &str, default_freq: u64) {
    save_current(h, rx2);
    restore(h, rx2, band, default_freq);
    h.band_switched();
}

/// A band key: RX1 or RX2 (`rx2`) one band `direction` on from where it is. Nothing while its
/// frequency is not known yet (0): a step from there would go to the first band.
pub fn step<H: RadioHost + ?Sized>(h: &mut H, rx2: bool, direction: i32) {
    let freq = if rx2 { h.rx2_frequency_hz() } else { h.frequency_hz() };
    if freq == 0 {
        log::info!("Band key {}: no frequency known yet, not stepped", if rx2 { "RX2" } else { "RX1" });
        return;
    }
    let (band, default_freq) = band_after(freq, direction);
    switch_to(h, rx2, band, default_freq);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each band opens inside itself by the one band table (`band_plan`), so the band a key goes
    /// to is the band it shows, and a key steps on from there.
    #[test]
    fn each_band_opens_inside_itself() {
        for &(band, hz) in BANDS {
            assert_eq!(sdr_remote_core::band_plan::band_of(hz), Some(band), "{band}");
        }
        let edges: Vec<&str> = sdr_remote_core::band_plan::BAND_EDGES.iter().map(|e| e.0).collect();
        let bands: Vec<&str> = BANDS.iter().map(|b| b.0).collect();
        assert_eq!(bands, edges, "the keys go by every band of the table, in its order");
    }

    /// A line written is read back the same, also a negative edge; a line of another kind is not
    /// one, and one of this kind that cannot be read says so.
    #[test]
    fn a_line_is_read_back_as_it_was_written() {
        for m in [
            BandMemory { frequency_hz: 7_073_000, mode: 1, filter_low_hz: -100, filter_high_hz: 2_800, nr_level: 2 },
            BandMemory { frequency_hz: 14_200_000, mode: 0, filter_low_hz: -2_900, filter_high_hz: -100, nr_level: 0 },
        ] {
            let l = line("40m", &m);
            assert_eq!(read_line(&l), Some(Some(("40m".to_string(), m))), "{l}");
        }
        assert_eq!(line("40m", &BandMemory { frequency_hz: 7_073_000, mode: 1, filter_low_hz: -100, filter_high_hz: 2_800, nr_level: 2 }), "band_mem_40m=7073000:1:-100:2800:2");
        assert_eq!(read_line("mem1=7100000"), None);
        assert_eq!(read_line("band_mem_40m=7073000:1:x:2800:2"), Some(None));
        assert_eq!(read_line("band_mem_40m=7073000:1"), Some(None));
    }

    /// A text is the lines in the order of the bands, the same however the memories were made, and
    /// is read back to the same memories.
    #[test]
    fn a_text_is_the_same_for_the_same_memories() {
        let mut a = BandMemories::new();
        let mut b = BandMemories::new();
        let m = |hz| BandMemory { frequency_hz: hz, mode: 1, filter_low_hz: 100, filter_high_hz: 2_800, nr_level: 0 };
        for (band, hz) in [("20m", 14_200_000), ("160m", 1_900_000), ("6m", 50_200_000)] {
            a.insert(band.into(), m(hz));
        }
        for (band, hz) in [("6m", 50_200_000), ("20m", 14_200_000), ("160m", 1_900_000)] {
            b.insert(band.into(), m(hz));
        }
        assert_eq!(text(&a), text(&b));
        assert!(text(&a).starts_with("band_mem_160m="), "{}", text(&a));
        assert_eq!(read_text(&text(&a)), a);
        assert_eq!(read_text("other=1\nband_mem_40m=bad\n"), BandMemories::new());
    }

    /// Up and down go round the bands, and a frequency outside them goes to the first.
    #[test]
    fn a_band_step_goes_round() {
        assert_eq!(band_after(7_100_000, 1).0, "30m");
        assert_eq!(band_after(7_100_000, -1).0, "60m");
        assert_eq!(band_after(50_200_000, 1).0, "160m");
        assert_eq!(band_after(1_900_000, -1).0, "6m");
        assert_eq!(band_after(4_500_000, 1).0, "160m");
        for (band, hz) in BANDS {
            assert_eq!(band_label(*hz), *band, "each band's own frequency is on it");
        }
    }
}
