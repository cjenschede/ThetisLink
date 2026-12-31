// SPDX-License-Identifier: GPL-2.0-or-later
//! Where the StockCorner's Tune key goes on a screen: by the SDR when A's antenna has one, by the
//! Yaesu on Amplitec port B when B's has one (a press there waits for that radio's PTT). The one
//! answer the desktop and the phone draw by; the server says which (`TunerShows::tune_at`).

use sdr_remote_core::protocol::TuneAt;

/// The screens the Tune key shows on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TuneKeyAt {
    pub sdr: bool,
    pub yaesu1: bool,
    pub yaesu2: bool,
}

impl TuneKeyAt {
    /// By the Yaesu of `slot` (0 or 1).
    pub fn yaesu(&self, slot: usize) -> bool {
        match slot {
            0 => self.yaesu1,
            1 => self.yaesu2,
            _ => false,
        }
    }
}

/// Nowhere while the tuner cannot tune or is not connected. A server of before build 195 does not
/// say where (`at` none): then by the SDR, as it always was.
pub fn tune_key_at(can_tune: bool, connected: bool, at: Option<TuneAt>) -> TuneKeyAt {
    if !(can_tune && connected) {
        return TuneKeyAt::default();
    }
    match at {
        None => TuneKeyAt { sdr: true, ..Default::default() },
        Some(at) => TuneKeyAt { sdr: at.sdr, yaesu1: at.yaesu == Some(1), yaesu2: at.yaesu == Some(2) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tune_key_goes_where_a_stockcorner_is() {
        let at = |sdr, yaesu| Some(TuneAt { sdr, yaesu });
        let k = |sdr, yaesu1, yaesu2| TuneKeyAt { sdr, yaesu1, yaesu2 };
        assert_eq!(tune_key_at(true, true, at(true, None)), k(true, false, false), "A's only");
        assert_eq!(tune_key_at(true, true, at(false, Some(2))), k(false, false, true), "B's only, Yaesu 2 on B");
        assert_eq!(tune_key_at(true, true, at(false, Some(1))), k(false, true, false), "B's only, Yaesu 1 on B");
        assert_eq!(tune_key_at(true, true, at(true, Some(1))), k(true, true, false), "both");
        assert_eq!(tune_key_at(true, true, None), k(true, false, false), "a server of before: by the SDR");
        for at in [at(true, Some(2)), None] {
            assert_eq!(tune_key_at(false, true, at), k(false, false, false), "it cannot tune: nowhere");
            assert_eq!(tune_key_at(true, false, at), k(false, false, false), "not connected: nowhere");
        }
        let both = k(false, true, true);
        assert_eq!((both.yaesu(0), both.yaesu(1), both.yaesu(2)), (true, true, false));
    }
}
