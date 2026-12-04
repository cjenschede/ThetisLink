// SPDX-License-Identifier: GPL-2.0-or-later

//! Which radio software is behind the server's TCI link, and which of the
//! radio tab's controls it takes. One place for both clients: the desktop's
//! radio tab and the phone's Radio tab ask here, so the two cannot drift
//! apart. The server says it with `ServerStateFlags::RADIO_IS_HPSDR_RS`
//! (`RadioState::radio_is_hpsdr_rs`); absent is Thetis.

/// A control on the radio tab whose command not every radio software takes,
/// or did not in an earlier version (`Power`: hpsdr-rs takes it since after
/// 0.16.0). Controls that every one takes are not listed: they need no
/// question.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RadioControl {
    /// Power on/off with a short press (`START;`/`STOP;`, or launching
    /// `Thetis.exe` when no radio software is connected).
    Power,
    /// The long press on Power that shuts the program down (`shutdown_ex;`).
    /// Both clients ask with the software the screens name, and once, when
    /// the press starts.
    Shutdown,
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
    pub const ALL: [RadioControl; 7] = [
        RadioControl::Power,
        RadioControl::Shutdown,
        RadioControl::ThetisAutostart,
        RadioControl::Apf,
        RadioControl::AutoAgc,
        RadioControl::Diversity,
        RadioControl::VfoSync,
    ];
}

/// Whether the radio software takes this control. Thetis takes them all.
/// For hpsdr-rs read in its TCI server (a163a2b, 2026-11-29): it takes
/// `start;`/`stop;` and reports `start;` or `stop;` at connect; `shutdown_ex`
/// and the rest are not handled, and APF and auto AGC are only reported as
/// off at connect. The match has no catch-all, so a new control must be
/// decided here.
pub fn takes(radio_is_hpsdr_rs: bool, control: RadioControl) -> bool {
    if !radio_is_hpsdr_rs {
        return true;
    }
    match control {
        RadioControl::Power => true,
        RadioControl::Shutdown => false,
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
            RadioControl::Shutdown => 1,
            RadioControl::ThetisAutostart => 2,
            RadioControl::Apf => 3,
            RadioControl::AutoAgc => 4,
            RadioControl::Diversity => 5,
            RadioControl::VfoSync => 6,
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
                RadioControl::Shutdown => (thetis_screen, Some(bridge)),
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
    /// connecting) sends nothing once the button is grey, a hold shuts down
    /// only as decided when the press began (a flag that falls mid-press
    /// changes nothing), a press the desktop screen did not see throughout
    /// sends nothing, and a diversity left on by an earlier program opens no
    /// null search. On the desktop a press also starts only in the frame the
    /// button goes down on it, so one that ended while the button stayed down
    /// sends nothing on release; only the clickable part of the button counts
    /// (not the rect under the tab row of the scrolled tab); a long hold sends
    /// the shutdown once and shows it; and a held button asks for the next
    /// frame. egui and Compose have no harness here, so these pin that and
    /// where; the field shows the rest.
    #[test]
    fn a_control_that_turns_grey_mid_press_sends_nothing() {
        let desktop = include_str!("../../sdr-remote-client/src/ui/thetis_screen.rs");
        let cancel = desktop.find("if let Some(press) = self.power_press {\n            if !takes(hpsdr, RadioControl::Power) || press.drawn.elapsed() > POWER_PRESS_GAP {\n                self.power_press = None;")
            .expect("the desktop drops a running press");
        let hold = desktop.find("let hold_progress = self.power_press\n").expect("the hold");
        assert!(cancel < hold, "before the hold and the release read the press");
        assert!(desktop.contains("let hold_progress = self.power_press\n            .filter(|press| press.shutdown_taken)"),
            "the hold reads what the press decided");
        assert_eq!(desktop.matches("shutdown_taken: takes(self.radio_name_is_hpsdr_rs, RadioControl::Shutdown),").count(), 1,
            "decided once, at the start, with the software the screen names");
        assert_eq!(desktop.matches("Some(press) => press.drawn = now,").count(), 1, "every frame that draws the held button");
        assert_eq!(desktop.matches("press.drawn = now").count(), 1, "and nowhere else, so a press can still end");
        assert!(desktop.find("Some(press) => press.drawn = now,").unwrap() > cancel, "after the check that ends it");
        assert!(desktop.contains("const POWER_PRESS_GAP: std::time::Duration = std::time::Duration::from_millis(500);"));
        // A press that ended while the button stayed down does not start again
        // by itself, so its release sends nothing; one press is one decision.
        assert!(desktop.contains("let went_down = ui.input(|i| i.pointer.primary_pressed());"), "the frame the button goes down");
        assert_eq!(desktop.matches("None if went_down => {").count(), 1);
        assert_eq!(desktop.matches("shutdown_sent: false,").count(), 1, "a new press has sent nothing");
        assert!(desktop.contains("} else if let Some(press) = self.power_press.take() {\n                if !press.shutdown_sent && !self.thetis_starting {"),
            "the release reads its own press");
        // Only a pointer on the clickable part of a button that is taken (the
        // helper itself is pinned in the client, with every held button).
        assert!(desktop.contains("let pointer_held_on_btn = power_taken && super::helpers::primary_down_on(ui, &response);"),
            "the clickable part of a button that is taken");
        // The long hold sends the shutdown once, and shows it.
        assert!(desktop.contains("if !press.shutdown_sent {\n                press.shutdown_sent = true;\n                let _ = self.cmd_tx.send(Command::SetControl(ControlId::PowerOnOff, 2));"),
            "once per press, not every frame after 2 s");
        assert!(desktop.contains("let (power_color, power_label) = if shutting_down {\n            (Color32::from_rgb(200, 0, 0), rust_i18n::t!(\"screen_shutdown\").to_string())"),
            "the button says it shut down");
        // A held button asks for the next frame, so a still mouse keeps the
        // press seen within POWER_PRESS_GAP.
        assert!(desktop.contains("                    None => {}\n                }\n                ui.ctx().request_repaint();\n            } else if let Some(press) = self.power_press.take() {"),
            "the held branch repaints");
        let phone = include_str!("../../sdr-remote-android/android/app/src/main/java/com/sdrremote/ui/components/RadioControls.kt");
        assert!(phone.contains("LaunchedEffect(holdingPower, radioTakesPower) {\n                if (!radioTakesPower) {\n                    holdingPower = false"));
        assert!(phone.contains("holdTakesShutdown = currentTakesShutdown\n                        holdingPower = true"),
            "the phone decides when the press starts");
        assert!(phone.contains("} else if (holdingPower && holdTakesShutdown) {"), "a hold sends no shutdown where it is not taken");
        assert!(phone.contains("val holdShown = holdingPower && holdTakesShutdown"));
        assert!(phone.contains("if (currentTakesPower && !wasShutdown && (holdMs < 1500 || !holdTakesShutdown)"));
        let bridge = include_str!("../../sdr-remote-android/src/bridge.rs");
        assert!(bridge.contains("radio_takes_shutdown: sdr_remote_logic::radio_software::takes(\n                s.radio_name_is_hpsdr_rs,"),
            "the phone asks with the software the screen names");
        let view_model = include_str!("../../sdr-remote-android/android/app/src/main/java/com/sdrremote/viewmodel/SdrViewModel.kt");
        assert!(view_model.contains("radioTakesShutdown = s.radioTakesShutdown"), "the field reaches the screen");
        assert!(phone.contains("AnimatedVisibility(visible = diversityEnabled && radioTakesDiversity)"));
    }

    #[test]
    fn hpsdr_rs_takes_power_and_greys_out_the_rest() {
        for c in RadioControl::ALL {
            let expected = match c {
                RadioControl::Power => true,
                RadioControl::Shutdown
                | RadioControl::ThetisAutostart
                | RadioControl::Apf
                | RadioControl::AutoAgc
                | RadioControl::Diversity
                | RadioControl::VfoSync => false,
            };
            assert_eq!(takes(true, c), expected, "{c:?}: as read in hpsdr-rs a163a2b");
        }
        assert_eq!(tab_name(true), "hpsdr");
    }
}
