// SPDX-License-Identifier: GPL-2.0-or-later
//! The tune with a Yaesu's own carrier (`crate::amplitec_b`), on the radio's side: for the tune the
//! radio goes to FM and to the tune power, and afterwards back to the mode, the power and the
//! memory channel it had. What it had is kept in `YaesuState::tune_carrier_saved`, which outlives
//! the poll loop when that restarts, and only once: a second set during a tune keeps the first
//! original. It is let go once its put-back is on the wire; a put-back that a reconnect drops is
//! asked again after it. Nothing is set when the original is not known yet (no power read from the radio), for
//! then it could not be put back.
//!
//! The carrier itself is DATA-FM's: the PTT that keys the radio takes FM to DATA-FM (auto-DATA,
//! `YaesuCmd::SetPtt`) and its PTT-off back to FM, before the put-back.
//!
//! CAT, from the radios' CAT manuals: `MD0P2;` with P2 `4` for FM, on both
//! (FT-991A CAT OM 1711-D p. 12, FTX-1 CAT OM 2508-C p. 20); `PC` with three digits on the 991A
//! (005-100, p. 15), and with the head first on the FTX-1 (1: field head 005-010, 2: SPA-1
//! 005-100, p. 22); `MC` with three digits on the 991A and `MC0` with five on the FTX-1.

use super::RadioModel;

/// The tune power when nothing else is set.
pub const DEFAULT_TUNE_WATTS: u8 = 12;

/// The FM mode character of `MD`, on both models.
const FM: char = '4';

/// What the radio had before the tune.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TuneCarrierSaved {
    pub mode_char: char,
    pub watts: u8,
    /// The memory channel it was on, 0 for the VFO: a mode change leaves memory mode.
    pub memory_channel: u16,
}

/// What the radio is at now, as far as the set and the restore need it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RadioNow {
    pub mode_char: char,
    pub watts: u8,
    /// `PC`'s head: 0 for the 991A, 1 or 2 for the FTX-1.
    pub power_head: u8,
    pub in_memory: bool,
    pub memory_channel: u16,
    /// The most this band and head take (`YaesuState::tx_power_max`).
    pub max_watts: u8,
}

/// `watts` clamped to 5 and to the band's most (a most below 5 is not known: 100).
pub fn clamped(watts: u8, max_watts: u8) -> u8 {
    let max = if max_watts >= 5 { max_watts } else { 100 };
    watts.clamp(5, max)
}

/// `PC` for `watts`, `clamped`.
pub fn power_cat(head: u8, watts: u8, max_watts: u8) -> String {
    let v = clamped(watts, max_watts);
    if head == 0 { format!("PC{:03};", v) } else { format!("PC{}{:03};", head, v) }
}

/// The set for the tune: what to keep, and what to send. `None` when the original is not known
/// (no power read yet). With an original already kept it is kept, and the set is sent again.
pub fn set(now: RadioNow, already: Option<TuneCarrierSaved>, watts: u8) -> Option<(TuneCarrierSaved, String)> {
    let saved = match already {
        Some(saved) => saved,
        None if now.watts >= 5 => TuneCarrierSaved {
            mode_char: now.mode_char,
            watts: now.watts,
            memory_channel: if now.in_memory { now.memory_channel } else { 0 },
        },
        None => return None,
    };
    Some((saved, format!("MD0{};{}", FM, power_cat(now.power_head, watts, now.max_watts))))
}

/// The restore: the mode, the power and the memory channel the radio had.
pub fn restore(saved: TuneCarrierSaved, now: RadioNow, model: RadioModel) -> String {
    let mut cat = format!("MD0{};{}", saved.mode_char, power_cat(now.power_head, saved.watts, now.max_watts));
    if saved.memory_channel > 0 {
        cat.push_str(&match model {
            RadioModel::Ftx1 => format!("MC0{:05};", saved.memory_channel),
            _ => format!("MC{:03};", saved.memory_channel),
        });
    }
    cat
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now(mode_char: char, watts: u8, head: u8) -> RadioNow {
        RadioNow { mode_char, watts, power_head: head, in_memory: false, memory_channel: 0, max_watts: if head == 1 { 10 } else { 100 } }
    }

    /// FM and the tune power, the original kept; back as it was. On both models, and on the FTX-1
    /// field head the power stays within its 10 W.
    #[test]
    fn the_tune_sets_fm_and_its_power_and_puts_them_back() {
        let (saved, cat) = set(now('2', 50, 0), None, 12).unwrap();
        assert_eq!(cat, "MD04;PC012;");
        assert_eq!(saved, TuneCarrierSaved { mode_char: '2', watts: 50, memory_channel: 0 });
        assert_eq!(restore(saved, now('4', 12, 0), RadioModel::Ft991a), "MD02;PC050;");
        let (saved, cat) = set(now('1', 10, 1), None, 12).unwrap();
        assert_eq!(cat, "MD04;PC1010;", "the field head's most");
        assert_eq!(restore(saved, now('4', 10, 1), RadioModel::Ftx1), "MD01;PC1010;");
        assert_eq!(set(now('2', 80, 2), None, 12).unwrap().1, "MD04;PC2012;");
        assert_eq!(set(now('2', 80, 0), None, 2).unwrap().1, "MD04;PC005;", "not below 5 W");
    }

    /// A second set keeps the first original: the restore goes to what the radio had before the
    /// first. Twice.
    #[test]
    fn a_second_set_keeps_the_first_original() {
        let (first, _) = set(now('3', 40, 0), None, 12).unwrap();
        let mut kept = first;
        for pass in 0..2 {
            let (again, cat) = set(now('4', 12, 0), Some(kept), 12).unwrap();
            assert_eq!(again, first, "pass {pass}");
            assert_eq!(cat, "MD04;PC012;", "pass {pass}: sent again");
            kept = again;
        }
        assert_eq!(restore(kept, now('A', 12, 0), RadioModel::Ft991a), "MD03;PC040;");
    }

    /// Without a power read from the radio nothing is set: it could not be put back.
    #[test]
    fn nothing_is_set_before_the_original_is_known() {
        assert_eq!(set(now('2', 0, 0), None, 12), None);
    }

    /// The serial thread sets and puts back through this block only, keeps the original in the
    /// state that outlives it, makes the next PTT see FM, and puts it back at exit too. `PC` has
    /// one form for the operator's power and the tune's.
    #[test]
    fn the_serial_thread_uses_this_block() {
        let poll = sdr_remote_core::source_text::production_code(include_str!("poll.rs"));
        for (pat, n) in [
            ("match crate::yaesu::tune_carrier::set(now, s.tune_carrier_saved, watts) {", 1),
            ("s.tune_carrier_saved = Some(saved);", 1),
            ("s.mode_char = '4';", 1),
            ("match s.tune_carrier_saved {\n                            Some(saved) => {\n                                let cat = crate::yaesu::tune_carrier::restore(", 1),
            ("let puts_back_the_tune = matches!(cmd, YaesuCmd::TuneCarrierRestore);", 1),
            ("tune_put_back |= matches!(cmd, YaesuCmd::TuneCarrierRestore);", 1),
            ("match port.write_all(cat.as_bytes()) {\n                        Ok(()) => info!(\"{} tune carrier: mode and power put back at exit ({})\", prefix, cat),", 1),
            ("s.tune_carrier_saved.take().map(|saved| crate::yaesu::tune_carrier::restore(saved, s.tune_carrier_now(), model))", 1),
            ("crate::yaesu::tune_carrier::restore(", 2),
            ("crate::yaesu::tune_carrier::power_cat(head, v, maxp)", 1),
            ("format!(\"PC", 0),
        ] {
            assert_eq!(poll.matches(pat).count(), n, "{pat}");
        }
        // The original goes only once the put-back is written; a put-back the reconnect drops is
        // asked again after the check that the radio is still wanted.
        let write = poll.find("if let Err(e) = port.write_all(cmd_str.as_bytes()) {").unwrap();
        let gone = poll.find("if puts_back_the_tune {\n                    status.lock().unwrap().tune_carrier_saved = None;").unwrap();
        assert!(write < gone && gone - write < 800, "after the write");
        let check = poll.find("info!(\"{} command channel closed, stopping reconnect\", prefix);").unwrap();
        let again = poll.find("let _ = self_tx.send(YaesuCmd::TuneCarrierRestore);").unwrap();
        assert!(check < again && again - check < 500, "after the check, before the reconnect");
        assert_eq!(poll.matches("            if tune_put_back {\n                info!(\"{} tune carrier: its put-back asked again for after the reconnect\", prefix);\n                let _ = self_tx.send(YaesuCmd::TuneCarrierRestore);").count(), 1, "when the drain dropped one");
        // A put-back whose write failed is asked again too: the reconnect keeps it.
        let failed = poll.find("warn!(\"{} send '{}' failed: {}\", prefix, cmd_str, e);").unwrap();
        assert!(poll[failed..failed + 300].contains("if puts_back_the_tune {\n                        let _ = self_tx.send(YaesuCmd::TuneCarrierRestore);"), "after a failed write");
        assert_eq!(poll.matches("self_tx.send(YaesuCmd::TuneCarrierRestore)").count(), 2);
    }

    /// From a memory channel the restore goes back to it, in each model's own form.
    #[test]
    fn a_memory_channel_is_put_back() {
        let at = RadioNow { in_memory: true, memory_channel: 7, ..now('4', 25, 0) };
        let (saved, _) = set(at, None, 12).unwrap();
        assert_eq!(restore(saved, now('4', 12, 0), RadioModel::Ft991a), "MD04;PC025;MC007;");
        assert_eq!(restore(saved, now('4', 12, 2), RadioModel::Ftx1), "MD04;PC2025;MC000007;");
    }
}
