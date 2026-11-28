// SPDX-License-Identifier: GPL-2.0-or-later
//! The name of the radio software behind the server, as the screens say it
//! (build 18): "hpsdr" when the server's TCI link is to hpsdr-rs, "Thetis"
//! otherwise. One source for the server, the desktop and the phone, so a
//! station with hpsdr-rs does not read "Thetis off" on one screen and "hpsdr"
//! on the next. What only Thetis does (its TX filter, its multimeter) keeps
//! the name Thetis; starting it automatically names the software and stays
//! greyed out where it does not take it.

/// The name a screen shows for the radio software.
pub fn name(is_hpsdr_rs: bool) -> &'static str {
    if is_hpsdr_rs { "hpsdr" } else { "Thetis" }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_name_follows_the_software() {
        assert_eq!((super::name(false), super::name(true)), ("Thetis", "hpsdr"));
    }
}
