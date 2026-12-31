// SPDX-License-Identifier: GPL-2.0-or-later

use egui::{Color32, RichText};

use crate::tuner;

/// The tuner window's row. Tune and Abort press the Tune key (`crate::amplitec_b::TuneKey`), as a
/// client does; until the server is up there is none and they are off.
pub(super) fn render_tuner_panel(
    ui: &mut egui::Ui,
    tune_key: Option<&crate::amplitec_b::TuneKey>,
    status: &tuner::TunerStatus,
    show_log: &mut bool,
) {
    let amber = Color32::from_rgb(255, 170, 40);

    // Single compact row: title + status + buttons + Log checkbox
    ui.horizontal(|ui| {
        ui.label(RichText::new("JC-4s Tuner").strong());

        // Connection indicator
        if status.connected {
            ui.colored_label(Color32::GREEN, "[ON]");
        } else {
            ui.colored_label(Color32::RED, "[OFF]");
        }

        sdr_remote_theme::rule(ui);

        // Tune button
        // The key's own word on whether a tune waits or runs, on any StockCorner: a Yaesu on B tunes
        // B's, not the one shown here.
        let busy = tune_key.is_some_and(|key| key.busy());
        let can_start = tune_key.is_some()
            && !busy
            && status.connected
            && (status.state == tuner::TUNER_IDLE
                || status.state == tuner::TUNER_DONE_OK);
        let (tune_color, tune_text): (Color32, String) = match status.state {
            tuner::TUNER_TUNING => (Color32::from_rgb(60, 120, 220), rust_i18n::t!("srv_tune_ing").to_string()),
            tuner::TUNER_DONE_OK if !status.stale => (Color32::from_rgb(50, 180, 50), rust_i18n::t!("srv_tune_ok").to_string()),
            tuner::TUNER_DONE_OK => (Color32::from_rgb(80, 80, 80), rust_i18n::t!("srv_tune").to_string()), // stale: VFO moved
            tuner::TUNER_TIMEOUT => (amber, rust_i18n::t!("srv_tune_x").to_string()),
            tuner::TUNER_ABORTED => (amber, rust_i18n::t!("srv_tune_x").to_string()),
            _ => (Color32::from_rgb(80, 80, 80), rust_i18n::t!("srv_tune").to_string()),
        };
        let btn = egui::Button::new(RichText::new(tune_text).color(Color32::WHITE).strong())
            .fill(tune_color);
        if ui.add_enabled(can_start, btn).clicked() {
            // Safe tune (PA standby/operate) is handled inside the tuner thread
            if let Some(key) = tune_key {
                key.press();
            }
        }

        // Abort button
        let abort_enabled = busy;
        if ui.add_enabled(abort_enabled, egui::Button::new(rust_i18n::t!("srv_abort").to_string())).clicked() {
            if let Some(key) = tune_key {
                key.abort();
            }
        }

        // Status text
        match status.state {
            tuner::TUNER_TUNING => {
                ui.colored_label(Color32::from_rgb(60, 120, 220), rust_i18n::t!("srv_tuning").to_string());
            }
            tuner::TUNER_DONE_OK => {
                ui.colored_label(Color32::GREEN, rust_i18n::t!("srv_done").to_string());
            }
            tuner::TUNER_TIMEOUT => {
                ui.colored_label(Color32::from_rgb(255, 80, 80), rust_i18n::t!("srv_timeout").to_string());
            }
            tuner::TUNER_ABORTED => {
                ui.colored_label(amber, rust_i18n::t!("srv_aborted").to_string());
            }
            _ => {}
        }

        // Log checkbox at right
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.checkbox(show_log, rust_i18n::t!("srv_log_cb").to_string());
        });
    });
}

pub(super) fn render_tuner_log(ui: &mut egui::Ui, log_entries: &[(String, String)], show_log: bool) {
    if show_log {
        sdr_remote_theme::rule(ui);
        egui::ScrollArea::vertical()
            .id_salt("tuner_log")
            .stick_to_bottom(true)
            .max_height(100.0)
            .show(ui, |ui| {
                for (time, msg) in log_entries.iter().rev() {
                    ui.label(
                        RichText::new(format!("{}  {}", time, msg))
                            .monospace()
                            .size(10.0)
                            .color(Color32::from_rgb(180, 180, 180)),
                    );
                }
            });
    }
}
