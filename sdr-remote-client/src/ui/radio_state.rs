// SPDX-License-Identifier: GPL-2.0-or-later
//! The desktop app as the front-end the state of the radio functions is read from
//! (`sdr_remote_logic::radio_state`): its fields and what only it knows. What a function shows, where
//! it stands and whether it can be used comes from there.

use super::*;
use sdr_remote_core::tuner_settings::TunerLive;
pub(super) use sdr_remote_logic::radio_state::*;
use sdr_remote_surface::RadioFunction;

macro_rules! desktop_getters {
    ($(($get:ident $(, $set:ident)?): $t:ty),* $(,)?) => {
        $(
            fn $get(&self) -> $t {
                self.$get
            }
        )*
    };
}

impl RadioView for SdrRemoteApp {
    sdr_remote_logic::with_radio_host_fields!(desktop_getters);
    sdr_remote_logic::with_radio_view_fields!(desktop_getters);

    fn tuners_live(&self) -> &[TunerLive] {
        &self.tuners_live
    }
    fn tuner_choice(&self) -> Option<&(u8, String)> {
        self.tuner_choice.as_ref()
    }
    fn rf2k_tuner_setup(&self) -> &str {
        &self.rf2k_tuner_setup
    }
    fn amplitec_labels(&self) -> &str {
        &self.amplitec_labels
    }
    fn window_open(&self, f: RadioFunction) -> Option<bool> {
        SdrRemoteApp::window_open(self, f)
    }
    fn window_usable(&self, f: RadioFunction) -> Option<bool> {
        SdrRemoteApp::window_usable(self, f)
    }
    fn record_usable(&self) -> bool {
        SdrRemoteApp::record_usable(self)
    }
    fn play_usable(&self) -> bool {
        SdrRemoteApp::play_usable(self)
    }
    fn source_level(&self, f: RadioFunction) -> Option<f32> {
        SdrRemoteApp::source_level(self, f)
    }
    fn mic_level(&self, target: u8) -> f32 {
        self.heard_levels().mic_level(target)
    }
    fn panel_levels(&self) -> &sdr_remote_logic::panel_levels::PanelLevels {
        &self.surface_levels
    }
    fn view_span_hz(&self, rx2: bool) -> f64 {
        self.visible_span_hz(rx2).1
    }
    fn vrx_view_span_hz(&self, vrx: u8) -> f64 {
        self.vrx_requested_span_hz(VrxChannel::of(vrx)) as f64
    }
    fn normal_text(&self) -> String {
        rust_i18n::t!("dev_normal").to_string()
    }
}

/// The name of an UltraBeam direction, in the language of the screen.
pub(super) fn ub_direction_name(dir: u8) -> String {
    ub_direction_label(dir, rust_i18n::t!("dev_normal").to_string())
}
