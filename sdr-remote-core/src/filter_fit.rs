// SPDX-License-Identifier: GPL-2.0-or-later
//! Whether filter edges fit a Thetis DSP mode. The client keeps a band memory
//! only with edges that fit (build 243), and the server sends Thetis only edges
//! that fit the mode it has or was just asked for (build 244).

/// Whether filter edges fit a Thetis DSP mode: the lower sideband modes (LSB,
/// CW-L, DIGL) below the carrier, the upper ones (USB, CW-U, DIGU) above it,
/// AM, SAM, DSB and DRM around it. FM and SPEC take any edges (Thetis derives
/// the FM filter itself). A band memory keeps and restores only edges that fit
/// (build 243): LSB with -3000..3000 or 25..3025 had been kept and was sent back
/// on every return to the band, and Thetis took it as it came.
pub fn edges_fit_mode(mode: u8, low: i32, high: i32) -> bool {
    if high <= low {
        return false;
    }
    match mode {
        0 | 3 | 9 => high <= 0,
        1 | 4 | 7 => low >= 0,
        2 | 6 | 10 | 11 => low < 0 && high > 0,
        _ => true,
    }
}

/// Filter edges as a TX passband: two positive edges, Hz from the carrier,
/// low first, whatever the mode. The one place this rule lives: the server
/// reads the radio software's `tx_filter_band_ex` with it (hpsdr-rs signs it
/// as `rx_filter_band`: -3000,-50 in LSB), and the client turns the RX filter
/// into a TX band with it for "follow RX bandwidth". One-sided edges become
/// their magnitudes, sorted; edges around the carrier (AM, SAM, DSB, FM)
/// become 0 to the wider side. Total: any pair gives a sorted pair of
/// non-negative edges, `i32::MIN` included.
pub fn tx_band_from_edges(low: i32, high: i32) -> (i32, i32) {
    let (a, b) = (low.saturating_abs(), high.saturating_abs());
    if low < 0 && high > 0 {
        (0, a.max(b))
    } else {
        (a.min(b), a.max(b))
    }
}

#[cfg(test)]
mod tx_band_tests {
    use super::tx_band_from_edges as band;

    /// The forms the radio software sends (hpsdr-rs 1d9619c's TCI log, Thetis)
    /// and the RX filters of every mode.
    #[test]
    fn edges_become_a_positive_band_in_every_mode() {
        assert_eq!(band(100, 2900), (100, 2900), "Thetis, and USB");
        assert_eq!(band(-3000, -50), (50, 3000), "LSB");
        assert_eq!(band(-3150, -1), (1, 3150), "LSB with the low edge at 1 Hz");
        assert_eq!(band(-2800, 3000), (0, 3000), "AM: the wider side");
        assert_eq!(band(-3200, 2700), (0, 3200), "AM, wider below");
        assert_eq!(band(0, 0), (0, 0), "hpsdr-rs at connect, before a mode");
        assert_eq!(band(0, 3000), (0, 3000));
        assert_eq!(band(-8000, -8000), (8000, 8000), "equal edges");
    }

    /// The forms no radio sends (reversed, one edge across the carrier, MIN):
    /// still a sorted pair of non-negative edges, and no overflow.
    #[test]
    fn any_pair_gives_a_sorted_pair_of_non_negative_edges() {
        assert_eq!(band(3000, 100), (100, 3000), "reversed");
        assert_eq!(band(100, 0), (0, 100));
        assert_eq!(band(100, -100), (100, 100));
        assert_eq!(band(0, -3000), (0, 3000));
        assert_eq!(band(-50, -3000), (50, 3000), "reversed below the carrier");
        assert_eq!(band(0, i32::MIN), (0, i32::MAX), "no overflow");
        assert_eq!(band(i32::MIN, i32::MAX), (0, i32::MAX));
    }
}

#[cfg(test)]
mod fit_tests {
    use super::edges_fit_mode;

    /// The two band memories from a drive on 2026-10-17 do not fit, the
    /// ordinary filters of every mode do (build 243).
    #[test]
    fn edges_fit_their_mode() {
        assert!(!edges_fit_mode(0, -3000, 3000), "LSB with an AM filter (160 m)");
        assert!(!edges_fit_mode(0, 25, 3025), "LSB with a USB filter (60 m)");
        for (mode, lo, hi) in [(0, -3100, -100), (9, -3000, -300), (3, -750, -250), (1, 25, 3025), (7, 300, 3000),
                               (4, 250, 750), (6, -5000, 5000), (10, -6000, 6000), (2, -3000, 3000), (11, -5000, 5000),
                               (5, -8000, 8000), (8, -1000, 4000)] {
            assert!(edges_fit_mode(mode, lo, hi), "mode {mode}: {lo}..{hi}");
        }
        assert!(!edges_fit_mode(1, -3100, -100), "USB with an LSB filter");
        assert!(!edges_fit_mode(10, 25, 3025), "SAM with a USB filter");
        assert!(!edges_fit_mode(6, -3100, -100), "AM with an LSB filter");
        assert!(!edges_fit_mode(1, 3000, 100), "no width");
    }
}
