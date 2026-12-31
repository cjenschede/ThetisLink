// SPDX-License-Identifier: GPL-2.0-or-later
//! Values for the tests of a list of fields copied from the server's state: every field gets a
//! value unlike its value in the round before and unlike the other fields of its type in the same
//! round, so a copy from the wrong field, or one that is not made, shows.

/// The value of the field at place `idx` (from 1) in `round`: unlike its value in the round
/// before and unlike the other fields of its type in the same round. A bool can only be told
/// apart over rounds: rounds go in pairs, and a bool takes bit `round / 2` of its place in the
/// first of a pair and the opposite in the second. So every bool goes from true to false in
/// some pair, and every two bools differ in some round.
pub(crate) trait Other {
    fn other(round: u16, idx: u16) -> Self;
}
impl Other for bool {
    fn other(round: u16, idx: u16) -> Self {
        let bit = (idx >> (round / 2)) & 1 == 1;
        if round % 2 == 0 { bit } else { !bit }
    }
}
impl Other for u8 {
    fn other(round: u16, idx: u16) -> Self {
        ((round * 100 + idx) % 250 + 1) as u8
    }
}
impl Other for u16 {
    fn other(round: u16, idx: u16) -> Self {
        round * 100 + idx + 1000
    }
}
impl Other for f32 {
    fn other(round: u16, idx: u16) -> Self {
        f32::from(round * 100 + idx) + 0.5
    }
}
impl Other for [u16; 6] {
    fn other(round: u16, idx: u16) -> Self {
        let n = round * 100 + idx;
        [n, n + 1, n + 2, n + 3, n + 4, n + 5]
    }
}
impl Other for i8 {
    fn other(round: u16, idx: u16) -> Self {
        (((round * 100 + idx) % 200) as i16 - 100) as i8
    }
}
impl Other for i16 {
    fn other(round: u16, idx: u16) -> Self {
        (round * 100 + idx) as i16 - 1000
    }
}

/// Two rounds for every bit of the largest place.
pub(crate) const ROUNDS: u16 = 12;
