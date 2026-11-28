// SPDX-License-Identifier: GPL-2.0-or-later

//! Which radio software is behind the server's TCI link, and which of the
//! radio tab's controls it takes. One place for both clients: the desktop's
//! radio tab and the phone's Radio tab ask here, so the two cannot drift
//! apart. The server says it with `ServerStateFlags::RADIO_IS_HPSDR_RS`
//! (`RadioState::radio_is_hpsdr_rs`); absent is Thetis.

/// A control on the radio tab whose command not every radio software takes.
/// Controls that both take are not listed: they need no question.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RadioControl {
    /// Power on/off and the long press that shuts the program down
    /// (`START;`/`STOP;`, launching `Thetis.exe`, `shutdown_ex;`).
    Power,
    /// Starting Thetis when the client starts (it presses Power).
    ThetisAutostart,
    /// `rx_apf_enable`, RX1 and RX2.
    Apf,
    /// `agc_auto_ex`, RX1 and RX2.
    AutoAgc,
    /// Diversity and its null search (`diversity_*_ex`, `ZZDE`).
    Diversity,
    /// `vfo_sync_ex`. The engine also keeps the button's state only when the
    /// radio software takes it: hpsdr-rs never reports it on.
    VfoSync,
}

impl RadioControl {
    pub const ALL: [RadioControl; 6] = [
        RadioControl::Power,
        RadioControl::ThetisAutostart,
        RadioControl::Apf,
        RadioControl::AutoAgc,
        RadioControl::Diversity,
        RadioControl::VfoSync,
    ];
}

/// Whether the radio software takes this control. Thetis takes them all.
/// For hpsdr-rs read in its TCI server (1d9619c, 2026-11-24): none of these
/// is handled; APF and auto AGC are only reported as off at connect. The
/// match has no catch-all, so a new control must be decided here.
pub fn takes(radio_is_hpsdr_rs: bool, control: RadioControl) -> bool {
    if !radio_is_hpsdr_rs {
        return true;
    }
    match control {
        RadioControl::Power => false,
        RadioControl::ThetisAutostart => false,
        RadioControl::Apf => false,
        RadioControl::AutoAgc => false,
        RadioControl::Diversity => false,
        RadioControl::VfoSync => false,
    }
}

/// The name of the radio tab.
pub fn tab_name(radio_is_hpsdr_rs: bool) -> &'static str {
    sdr_remote_core::radio_software::name(radio_is_hpsdr_rs)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `ALL` holds every variant once: the match below has no catch-all, so
    /// a new variant does not compile until it has a place here and in `ALL`.
    #[test]
    fn all_holds_every_control_once() {
        let place = |c: RadioControl| match c {
            RadioControl::Power => 0,
            RadioControl::ThetisAutostart => 1,
            RadioControl::Apf => 2,
            RadioControl::AutoAgc => 3,
            RadioControl::Diversity => 4,
            RadioControl::VfoSync => 5,
        };
        for (i, c) in RadioControl::ALL.iter().enumerate() {
            assert_eq!(place(*c), i, "{c:?}");
        }
    }

    #[test]
    fn thetis_takes_every_control_and_names_the_tab() {
        for c in RadioControl::ALL {
            assert!(takes(false, c), "{c:?}");
        }
        assert_eq!(tab_name(false), "Thetis");
    }

    /// The engine reads the server's flag in one place, and every front end
    /// that has the control asks this module rather than keeping a rule of its
    /// own. Where each control lives is a match without a catch-all, so a new
    /// control does not compile until both clients are decided for it.
    #[test]
    fn the_flag_is_read_once_and_both_clients_ask_here() {
        let engine = include_str!("engine.rs");
        assert_eq!(engine.matches(
            "state.radio_is_hpsdr_rs = ack.state_flags.has(\n                                    sdr_remote_core::protocol::ServerStateFlags::RADIO_IS_HPSDR_RS,\n                                );"
        ).count(), 1, "the engine reads the hpsdr-rs flag, and only it");
        assert_eq!(engine.matches("state.radio_is_hpsdr_rs =").count(), 1);
        let thetis_screen = include_str!("../../sdr-remote-client/src/ui/thetis_screen.rs");
        let diversity_screen = include_str!("../../sdr-remote-client/src/ui/diversity_screen.rs");
        let rx_controls = include_str!("../../sdr-remote-client/src/ui/rx_controls.rs");
        let bridge = include_str!("../../sdr-remote-android/src/bridge.rs");
        // (desktop file, phone file); None: that client has no such control.
        let asked_in = |c: RadioControl| -> (&str, Option<&str>) {
            match c {
                RadioControl::Power => (thetis_screen, Some(bridge)),
                RadioControl::ThetisAutostart => (thetis_screen, Some(bridge)),
                RadioControl::Apf => (thetis_screen, None),
                RadioControl::AutoAgc => (thetis_screen, None),
                RadioControl::Diversity => (diversity_screen, Some(bridge)),
                RadioControl::VfoSync => (rx_controls, None),
            }
        };
        for c in RadioControl::ALL {
            let name = format!("RadioControl::{c:?}");
            let (desktop, phone) = asked_in(c);
            assert!(desktop.contains(&name), "desktop: {name}");
            if let Some(phone) = phone {
                assert!(phone.contains(&name), "phone: {name}");
            }
        }
        assert!(engine.contains("RadioControl::VfoSync"), "the engine keeps the VFO sync state only when taken");
        // The wiring, not only the names: each gate asks with the flag, and
        // what it decides is what greys or keeps.
        assert_eq!(engine.matches("if crate::radio_software::takes(state.radio_is_hpsdr_rs,\n                                crate::radio_software::RadioControl::VfoSync) {\n                            state.vfo_sync = enabled;").count(), 1, "the engine's VFO sync gate");
        assert_eq!(rx_controls.matches("let sync_taken = sdr_remote_logic::radio_software::takes(\n                self.radio_is_hpsdr_rs, sdr_remote_logic::radio_software::RadioControl::VfoSync);\n            let sync_resp = ui.add_enabled(self.connected && sync_taken, sync_btn)").count(), 1, "the VFO Sync button");
        assert_eq!(diversity_screen.matches("let taken = takes(self.radio_is_hpsdr_rs, RadioControl::Diversity);").count(), 1);
        assert_eq!(diversity_screen.matches("ui.add_enabled_ui(taken, |ui| self.render_diversity_controls(ui));").count(), 1);
        assert_eq!(diversity_screen.matches("self.diversity_auto_active = false;\n        }\n        ui.add_enabled_ui(taken,").count(), 1,
            "the null search stops when diversity is not taken");
    }

    /// A press that began before the flag came (the first heartbeat after
    /// connecting) sends nothing once the button is grey, and a diversity left
    /// on by an earlier program opens no null search. egui and Compose have no
    /// harness here, so these pin that and where; the field shows the rest.
    #[test]
    fn a_control_that_turns_grey_mid_press_sends_nothing() {
        let desktop = include_str!("../../sdr-remote-client/src/ui/thetis_screen.rs");
        let cancel = desktop.find("if !takes(hpsdr, RadioControl::Power) {\n            self.power_press_start = None;\n        }")
            .expect("the desktop drops a running press");
        let hold = desktop.find("let hold_progress = self.power_press_start").expect("the hold");
        assert!(cancel < hold, "before the hold and the release read the press");
        let phone = include_str!("../../sdr-remote-android/android/app/src/main/java/com/sdrremote/ui/components/RadioControls.kt");
        assert!(phone.contains("LaunchedEffect(holdingPower, radioTakesPower) {\n                if (!radioTakesPower) {\n                    holdingPower = false"));
        assert!(phone.contains("if (currentTakesPower && !wasShutdown && holdMs < 1500"));
        assert!(phone.contains("AnimatedVisibility(visible = diversityEnabled && radioTakesDiversity)"));
    }

    #[test]
    fn hpsdr_rs_greys_out_what_it_does_not_take() {
        for c in RadioControl::ALL {
            assert!(!takes(true, c), "{c:?}: hpsdr-rs 1d9619c does not handle it");
        }
        assert_eq!(tab_name(true), "hpsdr");
    }
}
