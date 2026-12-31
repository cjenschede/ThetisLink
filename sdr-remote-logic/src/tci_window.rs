// SPDX-License-Identifier: GPL-2.0-or-later
//! The TCI controls a front-end does not take from the server for [`TCI_ACCEPT_AFTER`] after it
//! sent one of them itself, so that the echo of an older value cannot undo the change. One list
//! for every front-end, with the control that changes each field on the same line: the desktop
//! takes the fields into its own, the app keeps them in [`TciWindowed`].
//!
//! The window is one for all of them, as on the desktop: a change of any control in the list
//! holds every field of it. Only taking the server's values ends it.

use std::time::Instant;

use sdr_remote_core::protocol::ControlId;

use crate::panel_step::TCI_ACCEPT_AFTER;
use crate::state::RadioState;

/// The fields a front-end takes from [`RadioState`] only outside the window, each with the
/// control that sets it (two fields can share one) and, where the screen shows it otherwise, the
/// conversion. The names are the same in [`RadioState`] and on the desktop.
#[macro_export]
macro_rules! with_tci_window_fields {
    ($m:ident) => {
        $crate::with_tci_window_fields! { @list [$m] }
    };
    // For a macro of this crate, named through `$crate` so a front-end need not import it.
    (@crate $m:ident; $($pre:tt)*) => {
        $crate::with_tci_window_fields! { @list [$crate::$m] $($pre)* }
    };
    (@list [$($m:tt)+] $($pre:tt)*) => {
        $($m)+! {
        $($pre)*
        (agc_mode, AgcMode): u8,
        (agc_gain, AgcGain): i16,
        (agc_auto_rx1, AgcAutoRx1): bool,
        (agc_auto_rx2, AgcAutoRx2): bool,
        (rit_enable, RitEnable): bool,
        (rit_offset, RitOffset): i16,
        (xit_enable, XitEnable): bool,
        (xit_offset, XitOffset): i16,
        (sql_enable, SqlEnable): bool,
        (sql_level, SqlLevel): u8,
        (nb_enable, NoiseBlanker): bool,
        (nb_level, NoiseBlanker): u8,
        (cw_keyer_speed, CwKeyerSpeed): u8,
        (vfo_lock, VfoLock): bool,
        (binaural, Binaural): bool,
        (apf_enable, ApfEnable): bool,
        (rx2_agc_mode, Rx2AgcMode): u8,
        (rx2_agc_gain, Rx2AgcGain): i16,
        (rx2_sql_enable, Rx2SqlEnable): bool,
        (rx2_sql_level, Rx2SqlLevel): u8,
        (rx2_nb_level, Rx2NoiseBlanker): u8,
        (rx2_binaural, Rx2Binaural): bool,
        (rx2_apf_enable, Rx2ApfEnable): bool,
        (rx2_vfo_lock, Rx2VfoLock): bool,
        (mute, Mute): bool,
        (rx_mute, RxMute): bool,
        (nf_enable, ManualNotchFilter): bool,
        (rx2_nf_enable, Rx2ManualNotchFilter): bool,
        (rx_balance, RxBalance): i8 => $crate::tci_window::balance_on_screen,
        (tune_drive, TuneDrive): u8,
        (mon_volume, MonitorVolume): i8
        }
    };
}

/// The value of a field of the list as the screen holds it: as it comes, or converted.
#[macro_export]
macro_rules! tci_window_value {
    ($v:expr) => {
        $v
    };
    ($v:expr, $conv:path) => {
        $conv($v)
    };
}

/// Take every field of the list from `$src` into `$dst`, each through its conversion: the one
/// copy for every front-end (the desktop's own fields, the app's [`TciWindowed`]).
#[macro_export]
macro_rules! tci_window_take {
    ($dst:expr, $src:expr) => {
        $crate::with_tci_window_fields! { @crate __tci_window_take_fields; [$dst] [$src] }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __tci_window_take_fields {
    ([$dst:expr] [$src:expr] $(($f:ident, $id:ident): $t:ty $(=> $conv:path)?),* $(,)?) => {
        $($dst.$f = $crate::tci_window_value!($src.$f.clone() $(, $conv)?);)*
    };
}

/// The balance as the slider holds it: Thetis has +40 left, the slider -40 left.
pub fn balance_on_screen(server: i8) -> i8 {
    server.saturating_neg()
}

/// Whether the server's values of the list are taken now: no change made here, or the last one
/// is `TCI_ACCEPT_AFTER` old.
pub fn accepts(changed_at: Option<Instant>, now: Instant) -> bool {
    changed_at.map_or(true, |t| now.saturating_duration_since(t) > TCI_ACCEPT_AFTER)
}

macro_rules! windowed {
    ($(($f:ident, $id:ident): $t:ty $(=> $conv:path)?),* $(,)?) => {
        /// The fields of [`with_tci_window_fields`], for a front-end that has no fields of its own
        /// for them (the app), with the moment it last sent one of their controls.
        #[derive(Clone, Debug, Default, PartialEq)]
        pub struct TciWindowed {
            $(pub $f: $t,)*
            /// When a control of the list was last sent from here; `None` once the server's
            /// values are taken again.
            pub changed_at: Option<Instant>,
        }

        impl TciWindowed {
            /// A control was sent from here at `now`: if it is one of the list, the window opens.
            pub fn sent(&mut self, id: ControlId, now: Instant) {
                if holds(id) {
                    self.changed_at = Some(now);
                }
            }

            /// Take every field from the server's state, unless the window is open. True when
            /// they were taken.
            pub fn follow(&mut self, s: &RadioState, now: Instant) -> bool {
                if !accepts(self.changed_at, now) {
                    return false;
                }
                self.changed_at = None;
                $crate::tci_window_take!(self, s);
                true
            }
        }

        /// Whether a control is one of the list: sending it opens the window.
        pub fn holds(id: ControlId) -> bool {
            [$(ControlId::$id),*].contains(&id)
        }

        /// The names of the list, for the guards of a front-end.
        pub const WINDOWED: &[&str] = &[$(stringify!($f)),*];
    };
}

crate::with_tci_window_fields!(windowed);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_rounds::{Other, ROUNDS};
    use std::time::Duration;

    /// Every field of the list is taken, each from its own field of the state and through its
    /// own conversion: round after round in one copy, every bool through both states.
    #[test]
    fn every_field_is_taken_from_its_own_field() {
        assert!(WINDOWED.len() < 1 << (ROUNDS / 2), "more rounds for this many fields");
        macro_rules! check {
            ($(($f:ident, $id:ident): $t:ty $(=> $conv:path)?),* $(,)?) => {
                let mut ours = TciWindowed::default();
                let now = Instant::now();
                for round in 0..ROUNDS {
                    let mut s = RadioState::default();
                    let mut idx = 0u16;
                    $( idx += 1; s.$f = <$t as Other>::other(round, idx); )*
                    assert!(ours.follow(&s, now));
                    let mut idx = 0u16;
                    $(
                        idx += 1;
                        let want = $crate::tci_window_value!(<$t as Other>::other(round, idx) $(, $conv)?);
                        assert_eq!(ours.$f, want, "{} round {round}", stringify!($f));
                    )*
                }
            };
        }
        crate::with_tci_window_fields!(check);
        assert_eq!(WINDOWED.len(), 31);
    }

    /// Within the window nothing is taken, and the window is the same for every field of the
    /// list; at its edge it is still shut, just past it the server's values come in and the
    /// window is over.
    #[test]
    fn the_window_holds_every_field_until_it_is_over() {
        let t0 = Instant::now();
        let mut ours = TciWindowed::default();
        let mut s = RadioState::default();
        s.agc_gain = 70;
        s.mute = true;
        assert!(ours.follow(&s, t0), "no change made here: taken");
        assert_eq!((ours.agc_gain, ours.mute), (70, true));

        ours.sent(ControlId::SqlLevel, t0);
        s.agc_gain = 20;
        s.mute = false;
        assert!(!ours.follow(&s, t0 + Duration::from_millis(10)), "just after the change");
        assert!(!ours.follow(&s, t0 + TCI_ACCEPT_AFTER), "at the edge");
        assert_eq!((ours.agc_gain, ours.mute), (70, true), "nothing taken within the window");
        assert!(ours.follow(&s, t0 + TCI_ACCEPT_AFTER + Duration::from_millis(1)), "just past it");
        assert_eq!((ours.agc_gain, ours.mute, ours.changed_at), (20, false, None));
    }

    /// Every field is held within the window, not only the one whose control was sent: the
    /// state changes every field, and each keeps the value taken before.
    #[test]
    fn the_window_holds_every_field_of_the_list() {
        let t0 = Instant::now();
        macro_rules! check {
            ($(($f:ident, $id:ident): $t:ty $(=> $conv:path)?),* $(,)?) => {
                let mut ours = TciWindowed::default();
                let (mut before, mut after) = (RadioState::default(), RadioState::default());
                let mut idx = 0u16;
                $( idx += 1; before.$f = <$t as Other>::other(0, idx); after.$f = <$t as Other>::other(1, idx); )*
                assert!(ours.follow(&before, t0));
                let taken = ours.clone();
                ours.sent(ControlId::MonitorVolume, t0);
                assert!(!ours.follow(&after, t0 + TCI_ACCEPT_AFTER));
                $( assert_eq!(ours.$f, taken.$f, "{} held", stringify!($f)); )*
                assert!(ours.follow(&after, t0 + TCI_ACCEPT_AFTER + Duration::from_millis(1)));
                let mut idx = 0u16;
                $(
                    idx += 1;
                    let want = $crate::tci_window_value!(<$t as Other>::other(1, idx) $(, $conv)?);
                    assert_eq!(ours.$f, want, "{} taken after", stringify!($f));
                    assert_ne!(ours.$f, taken.$f, "{} differs between the two states", stringify!($f));
                )*
            };
        }
        crate::with_tci_window_fields!(check);
    }

    /// A second change within the window starts it again, as each change does on the desktop: a
    /// slider dragged for longer than the window does not jump back to the echo.
    #[test]
    fn a_second_change_starts_the_window_again() {
        let t0 = Instant::now();
        let mut ours = TciWindowed::default();
        let mut s = RadioState::default();
        s.sql_level = 10;
        assert!(ours.follow(&s, t0));
        ours.sent(ControlId::SqlLevel, t0);
        ours.sent(ControlId::AgcGain, t0 + Duration::from_millis(900));
        s.sql_level = 99;
        assert!(!ours.follow(&s, t0 + Duration::from_millis(1001)), "the second change still holds");
        assert!(!ours.follow(&s, t0 + Duration::from_millis(1900)), "its edge");
        assert_eq!(ours.sql_level, 10);
        assert!(ours.follow(&s, t0 + Duration::from_millis(1901)));
        assert_eq!(ours.sql_level, 99);
    }

    /// A control outside the list opens no window; every control of the list does.
    #[test]
    fn only_the_controls_of_the_list_open_the_window() {
        let now = Instant::now();
        let mut ours = TciWindowed::default();
        for id in [ControlId::Rx1AfGain, ControlId::FilterLow, ControlId::VfoSync, ControlId::MonitorOn] {
            ours.sent(id, now);
            assert_eq!(ours.changed_at, None, "{id:?}");
        }
        macro_rules! ids {
            ($(($f:ident, $id:ident): $t:ty $(=> $conv:path)?),* $(,)?) => {
                $(
                    let mut one = TciWindowed::default();
                    one.sent(ControlId::$id, now);
                    assert_eq!(one.changed_at, Some(now), "{}", stringify!($f));
                )*
            };
        }
        crate::with_tci_window_fields!(ids);
    }

    /// A second session: a window opened in the first ends on time, and every field then comes
    /// from the new session's state.
    #[test]
    fn a_window_from_the_session_before_ends_on_time() {
        let t0 = Instant::now();
        let mut ours = TciWindowed::default();
        let mut first = RadioState::default();
        first.rit_offset = 100;
        first.connected = true;
        assert!(ours.follow(&first, t0));
        ours.sent(ControlId::RitOffset, t0);
        let mut second = RadioState::default();
        second.rit_offset = -50;
        second.rx_balance = 20;
        second.connected = true;
        assert!(!ours.follow(&second, t0 + Duration::from_millis(500)));
        assert!(ours.follow(&second, t0 + Duration::from_millis(1001)));
        assert_eq!((ours.rit_offset, ours.rx_balance), (-50, -20));
    }

    /// Each field's control is the one whose value the engine writes into that field: the arm of
    /// that control in the engine's reading of the server's controls sets it, and no other arm.
    #[test]
    fn each_control_is_the_one_that_sets_its_field() {
        let src = sdr_remote_core::source_text::production_code(include_str!("engine.rs"));
        let open = "match ctrl.control_id {";
        assert_eq!(src.matches(open).count(), 1, "one reading of the server's controls");
        // Without comments: an assignment written in one does not count.
        let engine = sdr_remote_core::source_text::without_line_comments(&src[src.find(open).unwrap()..]);
        let engine = &engine;
        let arm = |id: &str| -> String {
            let key = format!("ControlId::{id} =>");
            assert_eq!(engine.matches(&key).count(), 1, "one arm for {id}");
            let at = engine.find(&key).unwrap() + key.len();
            let end = engine[at..].find("ControlId::").map_or(engine.len(), |e| at + e);
            engine[at..end].to_string()
        };
        macro_rules! ids {
            ($(($f:ident, $id:ident): $t:ty $(=> $conv:path)?),* $(,)?) => {
                $(
                    // The field takes the control's value, not a constant.
                    let set = format!("state.{} = ctrl.value", stringify!($f));
                    assert!(arm(stringify!($id)).contains(&set), "{} is not set by {}", stringify!($f), stringify!($id));
                    let any = format!("state.{} =", stringify!($f));
                    assert_eq!(engine.matches(&any).count(), 1, "{} is set by one arm", stringify!($f));
                )*
            };
        }
        crate::with_tci_window_fields!(ids);
    }

    /// A field is followed one way: as it comes (`panel_follow`) or held after a change, not both.
    #[test]
    fn no_field_is_in_both_lists() {
        for f in WINDOWED {
            assert!(!crate::panel_follow::FOLLOWED.contains(f), "{f}");
        }
    }

    /// The balance is turned for the slider, and the end of its range does not overflow.
    #[test]
    fn the_balance_is_turned_for_the_slider() {
        assert_eq!(balance_on_screen(40), -40);
        assert_eq!(balance_on_screen(-40), 40);
        assert_eq!(balance_on_screen(i8::MIN), i8::MAX);
    }
}
