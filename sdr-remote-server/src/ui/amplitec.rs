// SPDX-License-Identifier: GPL-2.0-or-later

use egui::{Color32, RichText};

use crate::amplitec::AmplitecSwitch;
use sdr_remote_theme::antenna::{antenna_button, antenna_state, AntennaState};


/// Pending rename state for the Amplitec panel: (position 1..=6,
/// edit buffer). `None` means: no dialog open. The dialog is
/// rendered by `render_amplitec_panel` at the end when the
/// state is Some - the context menu on an antenna button sets the state via
/// `open_rename_dialog`.
fn rename_state() -> &'static std::sync::Mutex<Option<(u8, String)>> {
    use std::sync::{Mutex, OnceLock};
    static STATE: OnceLock<Mutex<Option<(u8, String)>>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(None))
}

fn open_rename_dialog(pos: u8, current: &str) {
    *rename_state().lock().unwrap() = Some((pos, current.to_string()));
}

/// Render the rename modal when the state is Some. The operator can enter a new
/// label or cancel. On OK, `config.amplitec_labels` is updated
/// via `modify_config` - an auto-restart is not needed
/// because labels are injected live in every render call.
fn render_rename_dialog(ctx: &egui::Context) {
    let state = rename_state();
    let mut current = state.lock().unwrap().clone();
    let Some((pos, ref mut buffer)) = current else { return };
    let mut close = false;
    let mut save = false;
    egui::Window::new(format!("Hernoem antenne-positie {}", pos))
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.label(rust_i18n::t!("srv_new_name").to_string());
            let resp = ui.add(
                egui::TextEdit::singleline(buffer)
                    .desired_width(220.0)
                    .hint_text(rust_i18n::t!("srv_new_name_hint").to_string()),
            );
            // Enter in the text field also commits
            if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                save = true;
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.button("OK").clicked() {
                    save = true;
                }
                if ui.button(rust_i18n::t!("srv_cancel").to_string()).clicked() {
                    close = true;
                }
            });
        });
    if save {
        let new_label = buffer.trim().to_string();
        if !new_label.is_empty() {
            crate::config::modify_config(|c| {
                if let Some(idx) = (pos as usize).checked_sub(1) {
                    if idx < c.amplitec_labels.len() {
                        c.amplitec_labels[idx] = new_label.clone();
                    }
                }
            });
            log::info!("Amplitec label pos {} renamed to \"{}\"", pos, new_label);
        }
        close = true;
    }
    if close {
        *state.lock().unwrap() = None;
    } else {
        // Update buffer state after user typing
        *state.lock().unwrap() = current;
    }
}

/// Renders the Amplitec panel. Returns `true` when the user has changed the
/// power-limit table (`max_w`/`tx_blocked`), the radio on port B (`b_radio`) or the power a
/// Yaesu there tunes with (`tune_watts`), so the caller persists it in the server conf
/// (modify_config) + the network loop picks it up.
pub(super) fn render_amplitec_panel(
    ui: &mut egui::Ui,
    amplitec: &AmplitecSwitch,
    status: &crate::amplitec::AmplitecStatus,
    labels: &[String; 6],
    max_w: &mut [Option<u16>; 6],
    tx_blocked: &mut [bool; 6],
    b_radio: &mut u8,
    tune_watts: &mut u8,
    log_entries: &[(String, String)],
    show_log: &mut bool,
    rx_only_unguarded: bool,
) -> bool {
    let mut power_changed = false;
    // Header
    ui.horizontal(|ui| {
        ui.heading("Amplitec 6/2 Antenna Switch");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if status.connected {
                ui.colored_label(Color32::GREEN, rust_i18n::t!("srv_online").to_string());
            } else {
                ui.colored_label(Color32::RED, rust_i18n::t!("srv_offline").to_string());
            }
            ui.checkbox(show_log, rust_i18n::t!("srv_log_cb").to_string());
        });
    });
    sdr_remote_theme::rule(ui);

    // An RX-only position Thetis cannot guard by itself (build 217): whoever
    // keys from the radio PC - footswitch, MOX in Thetis - looks here, not at a
    // client. Same words as the clients.
    if rx_only_unguarded {
        ui.colored_label(Color32::RED, sdr_remote_core::rx_only_notice::text(&rust_i18n::locale()));
    }

    // As the clients' buttons: nothing is switched while something transmits; port B not while
    // the Yaesu on it does either.
    let may_switch = status.connected && !amplitec.air().noted();
    let may_switch_b = status.connected && !amplitec.air().noted_for_b();

    // Port A (TX+RX)
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(rust_i18n::t!("srv_port_a_txrx").to_string()).strong());
        if status.switch_a > 0 {
            let label = &labels[(status.switch_a - 1).min(5) as usize];
            ui.label(format!("  {} {}", rust_i18n::t!("srv_current"), label));
        }
    });
    ui.horizontal(|ui| {
        let available = ui.available_width();
        let spacing = ui.spacing().item_spacing.x;
        let max_btn_w = ((available - 5.0 * spacing) / 6.0).max(24.0);
        for pos in 1..=6u8 {
            let state = antenna_state(pos, status.switch_a, status.switch_b);
            let is_blocked = state == AntennaState::Blocked;
            let label = &labels[(pos - 1) as usize];
            let resp = antenna_button(ui, may_switch, pos, label, state, max_btn_w);
            if resp.clicked() {
                // Through the same request as a client's: an RX-only position
                // waits for the block (`AmplitecSwitch::request_switch_a`).
                amplitec.ask_from_screen(pos);
            }
            let resp = if is_blocked {
                resp.on_hover_text(rust_i18n::t!("srv_ant_busy_b", pos = pos, label = label).to_string())
            } else {
                resp
            };
            resp.context_menu(|ui| {
                if ui.button(rust_i18n::t!("srv_rename").to_string()).clicked() {
                    open_rename_dialog(pos, label);
                    ui.close_menu();
                }
            });
        }
    });

    ui.add_space(8.0);

    // Port B: RX2 of the SDR, or a Yaesu that transmits on it (`crate::amplitec_b`).
    ui.horizontal(|ui| {
        let title = match crate::amplitec_b::yaesu_slot_on_b(*b_radio) {
            None => rust_i18n::t!("srv_port_b_rx").to_string(),
            Some(slot) => rust_i18n::t!("srv_port_b_yaesu", n = slot + 1).to_string(),
        };
        ui.label(RichText::new(title).strong());
        if status.switch_b > 0 {
            let label = &labels[(status.switch_b - 1).min(5) as usize];
            ui.label(format!("  {} {}", rust_i18n::t!("srv_current"), label));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let name = |r: u8| match crate::amplitec_b::yaesu_slot_on_b(r) {
                None => rust_i18n::t!("srv_b_radio_rx2").to_string(),
                Some(slot) => rust_i18n::t!("srv_b_radio_yaesu", n = slot + 1).to_string(),
            };
            // Not while something transmits: the radio on B decides what may transmit on it.
            ui.add_enabled_ui(!amplitec.air().noted_for_b(), |ui| {
                egui::ComboBox::from_id_salt("srv_amplitec_b_radio")
                    .selected_text(name(*b_radio))
                    .show_ui(ui, |ui| {
                        for r in 0..=2u8 {
                            if ui.selectable_value(b_radio, r, name(r)).changed() {
                                power_changed = true;
                            }
                        }
                    });
            });
            ui.label(rust_i18n::t!("srv_b_radio").to_string());
            // A Yaesu on B tunes its StockCorner in FM with this power (`crate::yaesu::tune_carrier`).
            if crate::amplitec_b::yaesu_slot_on_b(*b_radio).is_some() {
                let watts = ui.add(egui::DragValue::new(tune_watts).range(5..=100).suffix(" W"));
                if watts.changed() {
                    power_changed = true;
                }
                watts.on_hover_text(rust_i18n::t!("srv_tune_watts_tip").to_string());
                ui.label(rust_i18n::t!("srv_tune_watts").to_string());
            }
        });
    });
    ui.horizontal(|ui| {
        let available = ui.available_width();
        let spacing = ui.spacing().item_spacing.x;
        let max_btn_w = ((available - 5.0 * spacing) / 6.0).max(24.0);
        for pos in 1..=6u8 {
            let state = antenna_state(pos, status.switch_b, status.switch_a);
            let is_blocked = state == AntennaState::Blocked;
            let label = &labels[(pos - 1) as usize];
            let resp = antenna_button(ui, may_switch_b, pos, label, state, max_btn_w);
            if resp.clicked() {
                amplitec.request_switch_b(pos, amplitec.air().noted_for_b(), "server screen");
            }
            let resp = if is_blocked {
                resp.on_hover_text(rust_i18n::t!("srv_ant_busy_a", pos = pos, label = label).to_string())
            } else {
                resp
            };
            resp.context_menu(|ui| {
                if ui.button(rust_i18n::t!("srv_rename").to_string()).clicked() {
                    open_rename_dialog(pos, label);
                    ui.close_menu();
                }
            });
        }
    });

    // Power-limit table (below Port B, just like in the client - but here
    // EDITABLE, because the config belongs to the Amplitec hardware on the server).
    ui.add_space(6.0);
    let id = ui.make_persistent_id("srv_amplitec_power_cap");
    let open = ui.ctx().data_mut(|d| *d.get_temp_mut_or(id, false));
    if sdr_remote_theme::fold(ui, open, RichText::new(rust_i18n::t!("srv_power_cap_table").to_string()).strong(), |ui| {
        egui::Grid::new("srv_amplitec_power_grid")
            .striped(true)
            .min_col_width(40.0)
            .show(ui, |ui| {
                ui.label(RichText::new("Pos").strong());
                ui.label(RichText::new(rust_i18n::t!("srv_label").to_string()).strong());
                ui.label(RichText::new(rust_i18n::t!("srv_max_w").to_string()).strong());
                ui.label(RichText::new(rust_i18n::t!("srv_rx_only").to_string()).strong());
                ui.end_row();
                for i in 0..6 {
                    let pos = (i as u8) + 1;
                    ui.label(format!("A-{}", pos));
                    ui.label(&labels[i]);
                    // 0 W = no cap (None). Directly persistent on change.
                    let mut val = max_w[i].unwrap_or(0) as i32;
                    if ui.add(egui::DragValue::new(&mut val).range(0..=3000).suffix(" W").speed(1.0)).changed() {
                        max_w[i] = if val <= 0 { None } else { Some(val.clamp(0, 3000) as u16) };
                        power_changed = true;
                    }
                    if ui.checkbox(&mut tx_blocked[i], "").changed() {
                        power_changed = true;
                    }
                    ui.end_row();
                }
            });
        ui.label(
            RichText::new(rust_i18n::t!("srv_no_cap").to_string())
                .size(10.0)
                .color(Color32::from_rgb(160, 160, 160)),
        );
    }) {
        ui.ctx().data_mut(|d| d.insert_temp(id, !open));
    }

    // Rename dialog (modal) - appears above the panel as long as
    // `rename_state()` is Some. Open via right-click on an
    // antenna button -> "Hernoem...".
    render_rename_dialog(ui.ctx());

    // Log (collapsible, toggled via header checkbox)
    if *show_log {
        // No space above the line: under the power-cap table's fold it would
        // be a second line just under that one's.
        sdr_remote_theme::rule(ui);
        egui::ScrollArea::vertical()
            .stick_to_bottom(true)
            .max_height(150.0)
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

    power_changed
}
