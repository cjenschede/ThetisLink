// SPDX-License-Identifier: GPL-2.0-or-later
//! What a panel reads that a front-end takes from the server as it comes in, with no rule of its
//! own: no window in which a change made here wins, no comparison with what was there. One list
//! for every front-end, so the desktop and the app follow the server in the same way.
//!
//! A field with a rule of its own (a control the server's value does not overrule for a moment
//! after a change made here, a field another line of the desktop compares with the old value,
//! a field that is converted on the way) is not in this list.

use crate::state::RadioState;

/// The fields a front-end copies from [`RadioState`] as they are; the names are the same on both
/// sides and in [`crate::with_radio_host_fields`] and [`crate::with_radio_view_fields`].
#[macro_export]
macro_rules! with_server_followed_fields {
    ($m:ident) => {
        $m! {
        (agc_enabled): bool,
        (drive_level): u8,
        (nr_level): u8,
        (other_tx): bool,
        (radio_is_hpsdr_rs): bool,
        (rf2k_active): bool,
        (rf2k_antenna_number): u8,
        (rf2k_antenna_type): u8,
        (rf2k_band): u8,
        (rf2k_connected): bool,
        (rf2k_current_x10): u16,
        (rf2k_error_state): u8,
        (rf2k_forward_w): u16,
        (rf2k_frequency_khz): u16,
        (rf2k_held_power_w): u16,
        (rf2k_operate): bool,
        (rf2k_swr_x100): u16,
        (rf2k_temperature_x10): u16,
        (rf2k_tuner_mode): u8,
        (rotor_angle_x10): u16,
        (rotor_connected): bool,
        (rotor_rotating): bool,
        (rx2_nr_level): u8,
        (smeter): f32,
        (smeter_tx): bool,
        (spe_active): bool,
        (spe_connected): bool,
        (spe_state): u8,
        (thetis_swr_x100): u16,
        (tuner_can_tune): bool,
        (tuner_connected): bool,
        (ub_elements_mm): [u16; 6],
        (ub_frequency_khz): u16,
        (yaesu2_po): u8,
        (yaesu2_scan): bool,
        (yaesu2_smeter): u16,
        (yaesu2_split): bool,
        (yaesu2_tuner_state): u8,
        (yaesu2_vfo_select): u8,
        (yaesu_po): u8,
        (yaesu_smeter): u16,
        (yaesu_tuner_state): u8
        }
    };
}

macro_rules! followed {
    ($(($f:ident): $t:ty),* $(,)?) => {
        /// The fields of [`with_server_followed_fields`], for a front-end that has no fields of its
        /// own for them (the app).
        #[derive(Clone, Debug, Default, PartialEq)]
        pub struct ServerFollowed {
            $(pub $f: $t,)*
        }

        impl ServerFollowed {
            /// Take every field from the server's state as it is.
            pub fn follow(&mut self, s: &RadioState) {
                $(self.$f = s.$f.clone();)*
            }
        }

        /// The names of the list, for the guards of a front-end.
        pub const FOLLOWED: &[&str] = &[$(stringify!($f)),*];
    };
}

crate::with_server_followed_fields!(followed);

#[cfg(test)]
mod tests {
    use super::*;

    use crate::test_rounds::{Other, ROUNDS};

    /// Every field of the list is taken, each from its own field of the state: round after round in
    /// one copy, every bool through both states and apart from every other bool, so two fields
    /// that are swapped, or a bool that stays where it was, fail here.
    #[test]
    fn every_followed_field_is_taken_from_its_own_field() {
        assert!(FOLLOWED.len() < 1 << (ROUNDS / 2), "more rounds for this many fields");
        macro_rules! check {
            ($(($f:ident): $t:ty),* $(,)?) => {
                let mut ours = ServerFollowed::default();
                for round in 0..ROUNDS {
                    let mut s = RadioState::default();
                    let mut idx = 0u16;
                    $( idx += 1; s.$f = <$t as Other>::other(round, idx); )*
                    ours.follow(&s);
                    let mut idx = 0u16;
                    $( idx += 1; assert_eq!(ours.$f, <$t as Other>::other(round, idx), "{} round {round}", stringify!($f)); )*
                }
            };
        }
        crate::with_server_followed_fields!(check);
        assert_eq!(FOLLOWED.len(), 42);
    }

    /// The values above tell every two bools apart, and take every bool from true to false.
    #[test]
    fn the_rounds_tell_every_bool_apart() {
        let n = FOLLOWED.len() as u16;
        for a in 1..=n {
            let seq = |i: u16| (0..ROUNDS).map(|r| <bool as Other>::other(r, i)).collect::<Vec<_>>();
            let sa = seq(a);
            assert!(sa.windows(2).any(|w| w[0] && !w[1]), "place {a} never goes from true to false");
            for b in a + 1..=n {
                assert_ne!(sa, seq(b), "places {a} and {b}");
            }
        }
    }

    /// The list holds no field with a rule of its own on the desktop: those are followed by the
    /// desktop's own lines (a window after a change made here, a comparison with the old value, a
    /// conversion), and the app is to take them over from one place when they move.
    #[test]
    fn no_field_with_a_rule_of_its_own_is_in_the_list() {
        for f in [
            "connected", "power_on", "anf_on", "rx2_anf_on", "tuner_state", "ub_connected",
            "ub_direction", "vfo_sync", "yaesu_connected", "yaesu2_connected", "amplitec_connected",
            "amplitec_switch_a", "amplitec_switch_b", "server_signed_agc_gain", "yaesu_tx_power_max",
            "yaesu2_tx_power_max", "agc_mode", "mode", "frequency_hz",
        ] {
            assert!(!FOLLOWED.contains(&f), "{f} has a rule of its own on the desktop");
        }
    }
}
