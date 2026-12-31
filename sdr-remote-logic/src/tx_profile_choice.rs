// SPDX-License-Identifier: GPL-2.0-or-later
//! Which TX profile goes with a microphone (2.14.4-dev build 19).
//!
//! Thetis and hpsdr-rs each keep their own TX profiles, with their own names
//! and their own order. A microphone therefore holds several profile names,
//! at most one per radio software; at the PTT the name that is in the list
//! of the radio software of THIS connection is the one chosen, and its place
//! in that list is what goes to the server. A list from another connection
//! (another radio software, or the same one before a restart) is never used:
//! a place in it means another profile here.
//!
//! The desktop keeps the names in its config (`mic_profile=mic|name|name`),
//! the app in its preferences (one string, the names joined by `|`): the same
//! form, so both read and write it through [`parse_names`] and [`join_names`]
//! (the app has its own copy of the few lines it needs; a test below holds it
//! to this one).

/// What a microphone's names give against the list of this connection.
#[derive(Debug, PartialEq, Eq, Clone)]
pub enum MicProfile {
    /// The place of the profile in the list of this connection.
    Found(u8),
    /// The microphone has names, none of them in this radio software's list.
    Missing(Vec<String>),
    /// The microphone has no names.
    NoMapping,
    /// The radio software has not sent a list in this connection: nothing is
    /// chosen and nothing is said (stock Thetis sends none).
    NoList,
}

/// The names stored for a microphone: `a|b` -> `["a", "b"]`, empty parts left
/// out. An old one-name value reads as one name.
pub fn parse_names(stored: &str) -> Vec<String> {
    stored.split('|').map(str::trim).filter(|n| !n.is_empty()).map(str::to_string).collect()
}

/// The names as they are stored.
pub fn join_names(names: &[String]) -> String {
    names.join("|")
}

/// Which profile goes with a microphone's `names` against `list`, the
/// profile names the radio software sent in this connection (in its order).
pub fn profile_for(names: &[String], list: &[String]) -> MicProfile {
    if names.is_empty() {
        return MicProfile::NoMapping;
    }
    if list.is_empty() {
        return MicProfile::NoList;
    }
    match list.iter().position(|p| names.contains(p)) {
        Some(i) => MicProfile::Found(i as u8),
        None => MicProfile::Missing(names.to_vec()),
    }
}

/// The name the operator chose for a microphone with this radio software
/// (`None` = none): the names in `list` are replaced, the names of other
/// radio software stay.
pub fn choose(names: &mut Vec<String>, list: &[String], chosen: Option<&str>) {
    names.retain(|n| !list.contains(n));
    if let Some(c) = chosen {
        names.push(c.to_string());
    }
}

/// The profile of this radio software's list a microphone's names give: the
/// one the PTT chooses (the list's order, as `profile_for`), so the screen
/// shows what goes out also when two radio software share a name.
pub fn current<'a>(names: &[String], list: &'a [String]) -> Option<&'a String> {
    match profile_for(names, list) {
        MicProfile::Found(i) => list.get(i as usize),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &[&str]) -> Vec<String> {
        s.iter().map(|x| x.to_string()).collect()
    }

    /// The field: Thetis has "Rode remote", hpsdr-rs "rode usb", in another
    /// order. One microphone with both names finds the right one in either.
    #[test]
    fn a_microphone_finds_its_name_in_each_radio_software() {
        let rode = v(&["Rode remote", "rode usb"]);
        let thetis = v(&["Default", "Rode remote", "Jabra"]);
        let hpsdr = v(&["nieuw1", "veel laag", "Jabra headset remote", "rode usb"]);
        assert_eq!(profile_for(&rode, &thetis), MicProfile::Found(1));
        assert_eq!(profile_for(&rode, &hpsdr), MicProfile::Found(3));
        assert_eq!(profile_for(&v(&["Rode remote"]), &hpsdr), MicProfile::Missing(v(&["Rode remote"])));
        assert_eq!(profile_for(&[], &hpsdr), MicProfile::NoMapping);
        assert_eq!(profile_for(&rode, &[]), MicProfile::NoList, "no list in this connection: nothing chosen, nothing said");
    }

    /// Choosing with one radio software replaces only its own name.
    #[test]
    fn choosing_keeps_the_other_radio_softwares_name() {
        let thetis = v(&["Default", "Rode remote"]);
        let hpsdr = v(&["nieuw1", "rode usb"]);
        let mut names = v(&["Rode remote"]);
        choose(&mut names, &hpsdr, Some("rode usb"));
        assert_eq!(names, v(&["Rode remote", "rode usb"]));
        choose(&mut names, &hpsdr, Some("nieuw1"));
        assert_eq!(names, v(&["Rode remote", "nieuw1"]), "the hpsdr-rs name replaced");
        choose(&mut names, &thetis, None);
        assert_eq!(names, v(&["nieuw1"]), "none for Thetis: only Thetis's name goes");
        assert_eq!(current(&names, &hpsdr).map(String::as_str), Some("nieuw1"));
        assert_eq!(current(&names, &thetis), None);
    }

    /// A name both radio software have ("Default"): what the screen shows is
    /// what the PTT sends, in the order of this radio software's list.
    #[test]
    fn a_shared_name_is_shown_as_it_is_sent() {
        let thetis = v(&["Default", "Rode remote"]);
        let hpsdr = v(&["Default", "rode usb"]);
        let mut names = Vec::new();
        choose(&mut names, &hpsdr, Some("rode usb"));
        choose(&mut names, &thetis, Some("Default"));
        assert_eq!(names, v(&["rode usb", "Default"]));
        let sent = match profile_for(&names, &hpsdr) {
            MicProfile::Found(i) => hpsdr[i as usize].clone(),
            other => panic!("{other:?}"),
        };
        assert_eq!(current(&names, &hpsdr), Some(&sent), "the screen and the PTT give one answer");
        assert_eq!(sent, "Default", "the list's order");
    }

    /// The desktop's wiring: the list of this connection and nothing else,
    /// also when it becomes empty; the PTT sends the number `Found` gives, at
    /// every PTT, as the app does. The engine takes an empty list too.
    #[test]
    fn the_desktop_holds_the_list_of_this_connection() {
        let sync = include_str!("../../sdr-remote-client/src/ui/sync_state.rs");
        assert_eq!(
            sync.matches("        if state.tx_profile_names != self.server_tx_profile_names {
            self.server_tx_profile_names = state.tx_profile_names.clone();
            self.tx_profiles = self.server_tx_profile_names.iter().enumerate().map(|(i, n)| (i as u8, n.clone())).collect();
        }").count(),
            1,
            "an empty list taken over as any other, and no list but the server's"
        );
        let update = include_str!("../../sdr-remote-client/src/ui/update.rs");
        assert_eq!(update.matches("sdr_remote_logic::tx_profile_choice::profile_for(names, &self.server_tx_profile_names)").count(), 1);
        assert_eq!(
            update.matches("MicProfile::Found(idx) => {
                    self.tx_profile_missing_said = None;
                    let _ = self.cmd_tx.send(Command::SetControl(sdr_remote_core::protocol::ControlId::TxProfile, idx as u16));
                    self.tx_profile = idx;").count(),
            1,
            "the number found, sent at every PTT with a profile"
        );
        assert_eq!(update.matches("MicProfile::Found(idx) if").count(), 0, "no arm that skips the send");
        let engine = include_str!("engine.rs");
        assert_eq!(
            engine.matches("Ok(Packet::TxProfiles(tp)) => {
                            // An empty list too: the radio software of this
                            // connection has none (any more).
                            state.tx_profile_names = tp.names;
                            state.tx_profile = tp.active;
                        }").count(),
            1,
            "the engine takes an empty list"
        );
        assert_eq!(engine.matches("Ok(Packet::TxProfiles(tp)) if").count(), 0, "no arm that skips it");
        assert_eq!(engine.matches("Packet::TxProfiles(").count(), 1, "one arm, whatever its pattern");
        let vm = include_str!("../../sdr-remote-android/android/app/src/main/java/com/sdrremote/ui/components/SettingsDialog.kt");
        assert_eq!(vm.matches("val selectedProfile = txProfileNames.firstOrNull { it in names } ?: \"\"").count(), 1, "the app shows it in the list's order too");
        let radio = include_str!("../../sdr-remote-android/android/app/src/main/java/com/sdrremote/ui/components/RadioControls.kt");
        assert_eq!(
            radio.matches("val effectiveProfiles = serverTxProfileNames.mapIndexed { i, name -> i to name }").count(),
            1,
            "the app's manual choice only from the server's list"
        );
        assert_eq!(radio.matches("txProfiles").count(), 0, "no hand-written list");
        assert_eq!(radio.matches("val effectiveProfiles = serverTxProfileNames.mapIndexed { i, name -> i to name }
").count(), 1, "nothing after it");
        assert_eq!(radio.matches("onControl(CONTROL_TX_PROFILE, idx)
").count(), 1, "the place chosen is the place sent");
        assert_eq!(radio.matches("ifEmpty").count(), 0, "no list put in when the server sent none");
        assert_eq!(radio.matches("effectiveProfiles.forEach { (idx, name) ->").count(), 1, "the place as the list gives it");
        assert_eq!(radio.matches("CONTROL_TX_PROFILE").count(), 2, "its definition and the one send");
        // The desktop's manual choice: the places of the server's list, sent as chosen.
        let thetis = include_str!("../../sdr-remote-client/src/ui/thetis_screen.rs");
        assert_eq!(
            thetis.matches("for (idx, name) in &self.tx_profiles {
                            if ui.selectable_label(*idx == self.tx_profile, name).clicked() {
                                let _ = self.cmd_tx.send(Command::SetControl(ControlId::TxProfile, *idx as u16));").count(),
            1
        );
        assert_eq!(thetis.matches("ControlId::TxProfile").count(), 1, "and no other send");
        // The app's settings send no profile.
        let settings = include_str!("../../sdr-remote-android/android/app/src/main/java/com/sdrremote/ui/components/SettingsDialog.kt");
        assert_eq!(settings.matches("onTxProfileChange").count(), 0);
        let main = include_str!("../../sdr-remote-android/android/app/src/main/java/com/sdrremote/ui/screens/MainScreen.kt");
        assert_eq!(main.matches("setControl(0x03").count(), 0);
    }

    /// Stored as `a|b`; an old one-name value is one name.
    #[test]
    fn names_are_stored_joined() {
        assert_eq!(parse_names("Rode remote|rode usb"), v(&["Rode remote", "rode usb"]));
        assert_eq!(parse_names("rode usb"), v(&["rode usb"]));
        assert_eq!(parse_names(""), Vec::<String>::new());
        assert_eq!(join_names(&v(&["a", "b"])), "a|b");
    }

    /// The app keeps its own copy of the choice at the PTT, in Kotlin: held to
    /// this one by its lines (the app has no Kotlin test setup).
    #[test]
    fn the_app_chooses_the_same_way() {
        let vm = include_str!("../../sdr-remote-android/android/app/src/main/java/com/sdrremote/viewmodel/SdrViewModel.kt");
        assert_eq!(vm.matches("val names = stored.split('|').map { it.trim() }.filter { it.isNotEmpty() }").count(), 1, "parse_names");
        assert_eq!(vm.matches("val idx = profiles.indexOfFirst { it in names }").count(), 1, "profile_for: the first of the list that is one of the names");
        assert_eq!(vm.matches("if (names.isNotEmpty() && profiles.isNotEmpty() && idx < 0)").count(), 1, "Missing only against a list of this connection");
    }
}
