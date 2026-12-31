// SPDX-License-Identifier: GPL-2.0-or-later
//! Which port of the Amplitec has an antenna: one rule for the client, the server and the panel
//! keys; the app has the same rule in Kotlin (`ExternalDevicesScreen.kt`), a second language and so
//! a copy on purpose.

/// How one antenna stands for one Amplitec port, and how its button looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AntennaState {
    /// This position is the actively selected one - blue fill
    /// (ThetisLink convention for toggled-on).
    Active,
    /// This position is occupied by the other port - disabled-ish look.
    Blocked,
    /// Normal clickable state.
    Inactive,
}

/// The state of antenna `pos` (1..6) for a port on `own`, with the other port on `other` (0: not
/// known): the port's own, the other port's (this port cannot take it), or free. With both ports
/// on one antenna it is this port's own.
pub fn antenna_state(pos: u8, own: u8, other: u8) -> AntennaState {
    if !(1..=6).contains(&pos) {
        AntennaState::Inactive
    } else if pos == own {
        AntennaState::Active
    } else if pos == other {
        AntennaState::Blocked
    } else {
        AntennaState::Inactive
    }
}
