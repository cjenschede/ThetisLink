// SPDX-License-Identifier: GPL-2.0-or-later
//! The server-GUI eframe main loop: `eframe::App::update` for `ServerApp` - the
//! per-frame driver (settings vs running mode, panels, device/hardware controls,
//! meters, the arranger). Extracted verbatim from `ui/mod.rs` - pure relocation,
//! no behaviour change. `use super::*;` pulls in the parent module's types,
//! imports and the `ServerApp` inherent methods this loop calls.

use super::*;

/// The "Hardware Support" rows of the about window: device and interface.
/// `Credits.md` has the same table; `the_about_hardware_table_is_that_of_credits`
/// holds the two equal, so a row changed in one place fails until the other
/// follows.
const HARDWARE_SUPPORT: &[(&str, &str)] = &[
    ("Any radio Thetis drives: Apache Labs ANAN, Hermes-Lite 2, Red Pitaya", "TCI (via Thetis)"),
    ("Yaesu FT-991A", "Serial CAT + USB Audio"),
    ("Yaesu FTX-1", "Serial CAT + USB Audio"),
    ("RF2K-S Power Amplifier", "HTTP API"),
    ("SPE Expert 1.3K-FA", "Serial"),
    ("StockCorner JC-4s / JC-3s Antenna Tuner (up to 6)", "MCP2221A USB-HID"),
    ("UltraBeam RCU-06", "Serial"),
    ("Amplitec 6/2 Antenna Switch", "Serial"),
    ("EA7HG Visual Rotor", "UDP"),
    ("Yaesu G-1000DXC Rotor", "MCP2221A USB-HID"),
    ("PstRotator (any supported rotor)", "XML over UDP"),
    ("Morse paddle / straight key", "MCP2221A USB-HID (desktop)"),
    ("YPC21 / PTT-Z01 transmit button", "BLE GATT (desktop + Android)"),
    ("ZL-01 shutter button", "Bluetooth, as an external touch device (Android)"),
];

impl eframe::App for ServerApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Shared theme with the client. "Classic" is byte-for-byte the original
        // light-gray scheme of this window, so the default changes nothing.
        sdr_remote_theme::apply_visuals(ctx, self.theme_variant, &self.theme_custom);

        // Finish a recall that had to wait for a device to appear.
        self.apply_pending_layout(ctx);

        // The audio device lists the thread brought in (`audio_lists`); while it still asks, look
        // again in a quarter of a second.
        if let Some((inputs, outputs)) = self.audio_lists.take() {
            self.audio_inputs = inputs;
            self.audio_outputs = outputs;
        }
        if let Some(ports) = self.serial_port_list.take() {
            self.serial_ports = ports;
        }
        if self.audio_lists.asking() || self.serial_port_list.asking() {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }

        // UI scale. Two directions, on purpose:
        //  - our setting -> egui, so a stored choice applies on startup and on change;
        //  - egui -> our setting, so egui's own Ctrl+/Ctrl-/Ctrl+0 is picked up and
        //    persisted instead of being silently reset on the next launch.
        // Applies to the device windows too: they share this context.
        let egui_zoom = ctx.zoom_factor();
        if (egui_zoom - self.ui_zoom).abs() > 0.001 {
            if self.ui_zoom_pending {
                ctx.set_zoom_factor(self.ui_zoom);
                self.ui_zoom_pending = false;
            } else {
                self.ui_zoom = egui_zoom.clamp(0.5, 2.0);
                // Beyond the range egui's own keys go on (to 5.0): hand the clamped scale back, or
                // the two stay apart and this writes the conf every frame.
                if self.ui_zoom != egui_zoom {
                    ctx.set_zoom_factor(self.ui_zoom);
                }
                self.save_window_positions();
            }
        }

        // A stop from outside (`exit_signal`): close the window, which stops the server and waits
        // for it (`Drop for ServerApp`), as when the operator closes it.
        if crate::exit_signal::STOP.take_close() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }

        // Auto-start on first frame if configured
        if self.pending_autostart && !crate::exit_signal::STOP.asked() {
            self.pending_autostart = false;
            self.start_server();
        }

        // Refresh in-memory mirror of the label config - it is updated by the
        // Amplitec rename dialog (context menu) via `modify_config`,
        // and this path ensures the UI shows the new name in the same frame
        // without a server restart.
        {
            let live_labels = crate::config::load_for_the_screen().amplitec_labels;
            if live_labels != self.amplitec_labels {
                self.amplitec_labels = live_labels;
            }
        }

        // Auto-restart handling: a UI button (tuner config, slot delete,
        // serial rename) has signaled via `request_auto_restart()` that
        // the server must restart. Do that here in the event loop so that:
        //   1. Drop handlers run correctly on the stopped hardware Arcs
        //      (release audio cpal streams + Thetis TCI WebSocket).
        //   2. A short sleep gives the OS time to release those handles
        //      before the new child tries to enumerate.
        // Previously restart_server called process::exit(0) directly after spawn,
        // which skipped Drop - audio on the new instance then often
        // did not work until the operator manually shut down and restarted the server.
        if auto_restart_requested() {
            self.save_window_positions();
            self.stop_server_and_wait(super::startup::RESTART_SERVER_WAIT);
            // Drop all hardware Arcs -> cpal streams, serial ports and
            // TCI connection are closed via their own Drop impls.
            self.yaesu = None;
            self.amplitec = None;
            self.tuner = None;
            self.spe = None;
            self.rf2k = None;
            self.ultrabeam = None;
            self.rotor = None;
            self.status_panel_state = None;
            // The radios' threads let go of their ports and sound cards a pass of their loop
            // later; the new process lists the cards at once (`radio_threads_running`).
            self.wait_for_the_radios(super::startup::RESTART_RADIO_WAIT);
            // Give the OS time to release USB-HID + audio-device handles
            // before the new child enumeration starts. Empirically: 500-800
            // ms is enough on Windows; 600 ms is a safe middle ground
            // between "audio still claimed" and "operator notices the pause".
            std::thread::sleep(super::startup::RESTART_OS_RELEASE);
            spawn_replacement_and_exit();
        }
        // Track main window size and position
        if let Some(rect) = ctx.input(|i| i.viewport().inner_rect) {
            self.main_window_size = Some([rect.width(), rect.height()]);
        }
        if let Some(rect) = ctx.input(|i| i.viewport().outer_rect) {
            self.main_window_pos = Some([rect.left(), rect.top()]);
        }
        egui::CentralPanel::default().show(ctx, |ui| {
            match self.mode {
                Mode::Settings => {
                    // ScrollArea so the Settings panel stays usable
                    // at smaller window heights too - the Save & Start
                    // button sits all the way at the bottom and must always be
                    // reachable without dragging the whole window larger.
                    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    ui.heading(format!("ThetisLink Server v{}", sdr_remote_core::VERSION));
                    ui.add_space(10.0);

                    // Theme choice: same variants as the client. Immediately visible,
                    // because apply_visuals runs every frame from self.theme_variant.
                    ui.horizontal(|ui| {
                        ui.label(rust_i18n::t!("srv_theme").to_string());
                        egui::ComboBox::from_id_salt("server_theme")
                            .selected_text(self.theme_variant.label())
                            .width(140.0)
                            .show_ui(ui, |ui| {
                                for v in sdr_remote_theme::ThemeVariant::ALL {
                                    if ui.selectable_label(self.theme_variant == v, v.label()).clicked() {
                                        self.theme_variant = v;
                                    }
                                }
                            });
                        if self.theme_variant == sdr_remote_theme::ThemeVariant::Custom {
                            let mut edit = |label: &str, c: &mut egui::Color32| {
                                sdr_remote_theme::colour_button(ui, c).on_hover_text(label);
                            };
                            edit("Achtergrond", &mut self.theme_custom.background);
                            edit("Widgets", &mut self.theme_custom.widget);
                            edit("Tekst", &mut self.theme_custom.text);
                            edit("Accent (sliders)", &mut self.theme_custom.accent);
                        }
                    });

                    // UI language: base EN + choice NL/DE/FR. Applied immediately
                    // (set_locale) and saved (language= in the server conf).
                    // Phased migration: not-yet-migrated texts stay NL.
                    ui.horizontal(|ui| {
                        ui.label(rust_i18n::t!("language").to_string());
                        let langs = [("en", "English"), ("nl", "Nederlands"), ("de", "Deutsch"), ("fr", "Francais")];
                        let cur_name = langs.iter().find(|(c, _)| *c == self.ui_language).map(|(_, n)| *n).unwrap_or("Nederlands");
                        let mut picked: Option<&str> = None;
                        egui::ComboBox::from_id_salt("server_language")
                            .selected_text(cur_name)
                            .width(140.0)
                            .show_ui(ui, |ui| {
                                for (code, name) in langs {
                                    if ui.selectable_label(self.ui_language == code, name).clicked() {
                                        picked = Some(code);
                                    }
                                }
                            });
                        if let Some(code) = picked {
                            self.ui_language = code.to_string();
                            rust_i18n::set_locale(code);
                            self.save_window_positions();
                        }
                    });

                    ui.add_space(8.0);

                    ui.label(rust_i18n::t!("srv_tci_addr").to_string());
                    ui.text_edit_singleline(&mut self.tci_addr);

                    ui.add_space(8.0);

                    ui.label(rust_i18n::t!("srv_thetis_path").to_string());
                    ui.text_edit_singleline(&mut self.thetis_path);

                    ui.add_space(8.0);

                    ui.checkbox(&mut self.rx2_present, rust_i18n::t!("srv_rx2_present").to_string())
                        .on_hover_text(rust_i18n::t!("srv_rx2_present_hover").to_string());

                    ui.add_space(8.0);

                    ui.horizontal(|ui| {
                        ui.checkbox(&mut self.yaesu_enabled, rust_i18n::t!("srv_yaesu_radio1").to_string());
                        ui.label("CAT:");
                        // The choice is taken out of the combo first: asking the
                        // port which radio it has needs `&mut self`, and the list
                        // is borrowed while it is open.
                        let mut picked_port: Option<String> = None;
                        egui::ComboBox::from_id_salt("yaesu_port")
                            .selected_text(if self.yaesu_port.is_empty() { rust_i18n::t!("srv_none").to_string() } else { crate::serial_ports::label(&self.yaesu_port).to_string() })
                            .width(crate::serial_ports::combo_width(120.0))
                            .show_ui(ui, |ui| {
                                if ui.selectable_label(self.yaesu_port.is_empty(), rust_i18n::t!("srv_none").to_string()).clicked() {
                                    picked_port = Some(String::new());
                                }
                                for port in &self.serial_ports {
                                    if ui.selectable_label(crate::serial_ports::same(port, &self.yaesu_port), crate::serial_ports::label(port)).clicked() {
                                        picked_port = Some(port.clone());
                                    }
                                }
                            });
                        if let Some(p) = picked_port {
                            if p != self.yaesu_port {
                                self.yaesu_port = p;
                                // A different port is a different radio until it
                                // says otherwise.
                                self.probe_model[0] = None;
                                self.probe_attempted[0] = false;
                                self.start_model_probe(0);
                            }
                        }
                        ui.label(rust_i18n::t!("srv_audio_in").to_string());
                        let list = egui::ComboBox::from_id_salt("yaesu_audio")
                            .selected_text(if self.yaesu_audio_device.is_empty() { rust_i18n::t!("srv_none").to_string() } else { self.yaesu_audio_device.clone() })
                            .width(200.0)
                            .show_ui(ui, |ui| {
                                if ui.selectable_label(self.yaesu_audio_device.is_empty(), rust_i18n::t!("srv_none").to_string()).clicked() {
                                    self.yaesu_audio_device.clear();
                                }
                                for name in self.audio_inputs.clone() {
                                    if ui.selectable_label(name == self.yaesu_audio_device, &name).clicked() {
                                        self.yaesu_audio_device = name;
                                    }
                                }
                            });
                        if list.response.clicked() {
                            self.audio_lists.ask(crate::yaesu::available_audio_lists);
                        }
                    });
                    // TX/output device: separately selectable so the transmit audio always
                    // goes to the right codec. Empty = same as
                    // the input; choose this when the capture/render endpoints have different names.
                    ui.horizontal(|ui| {
                        ui.label(rust_i18n::t!("srv_audio_out_tx").to_string());
                        let list = egui::ComboBox::from_id_salt("yaesu_audio_out")
                            .selected_text(if self.yaesu_audio_output_device.is_empty() { rust_i18n::t!("srv_same_as_input").to_string() } else { self.yaesu_audio_output_device.clone() })
                            .width(200.0)
                            .show_ui(ui, |ui| {
                                if ui.selectable_label(self.yaesu_audio_output_device.is_empty(), rust_i18n::t!("srv_same_as_input").to_string()).clicked() {
                                    self.yaesu_audio_output_device.clear();
                                }
                                for name in self.audio_outputs.clone() {
                                    if ui.selectable_label(name == self.yaesu_audio_output_device, &name).clicked() {
                                        self.yaesu_audio_output_device = name;
                                    }
                                }
                            });
                        if list.response.clicked() {
                            self.audio_lists.ask(crate::yaesu::available_audio_lists);
                        }
                    });

                    ui.add_space(4.0);

                    self.render_radio_model_settings(ui, 0);

                    ui.add_space(8.0);

                    // Dual-radio slot 1 (radio 2) - same setup as radio 1.
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut self.yaesu2_enabled, rust_i18n::t!("srv_yaesu_radio2").to_string());
                        ui.label("CAT:");
                        // The choice is taken out of the combo first: asking the
                        // port which radio it has needs `&mut self`, and the list
                        // is borrowed while it is open.
                        let mut picked_port: Option<String> = None;
                        egui::ComboBox::from_id_salt("yaesu2_port")
                            .selected_text(if self.yaesu2_port.is_empty() { rust_i18n::t!("srv_none").to_string() } else { crate::serial_ports::label(&self.yaesu2_port).to_string() })
                            .width(crate::serial_ports::combo_width(120.0))
                            .show_ui(ui, |ui| {
                                if ui.selectable_label(self.yaesu2_port.is_empty(), rust_i18n::t!("srv_none").to_string()).clicked() {
                                    picked_port = Some(String::new());
                                }
                                for port in &self.serial_ports {
                                    if ui.selectable_label(crate::serial_ports::same(port, &self.yaesu2_port), crate::serial_ports::label(port)).clicked() {
                                        picked_port = Some(port.clone());
                                    }
                                }
                            });
                        if let Some(p) = picked_port {
                            if p != self.yaesu2_port {
                                self.yaesu2_port = p;
                                // A different port is a different radio until it
                                // says otherwise.
                                self.probe_model[1] = None;
                                self.probe_attempted[1] = false;
                                self.start_model_probe(1);
                            }
                        }
                        ui.label(rust_i18n::t!("srv_audio_in").to_string());
                        let list = egui::ComboBox::from_id_salt("yaesu2_audio")
                            .selected_text(if self.yaesu2_audio_device.is_empty() { rust_i18n::t!("srv_none").to_string() } else { self.yaesu2_audio_device.clone() })
                            .width(200.0)
                            .show_ui(ui, |ui| {
                                if ui.selectable_label(self.yaesu2_audio_device.is_empty(), rust_i18n::t!("srv_none").to_string()).clicked() {
                                    self.yaesu2_audio_device.clear();
                                }
                                for name in self.audio_inputs.clone() {
                                    if ui.selectable_label(name == self.yaesu2_audio_device, &name).clicked() {
                                        self.yaesu2_audio_device = name;
                                    }
                                }
                            });
                        if list.response.clicked() {
                            self.audio_lists.ask(crate::yaesu::available_audio_lists);
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label(rust_i18n::t!("srv_audio_out_tx").to_string());
                        let list = egui::ComboBox::from_id_salt("yaesu2_audio_out")
                            .selected_text(if self.yaesu2_audio_output_device.is_empty() { rust_i18n::t!("srv_same_as_input").to_string() } else { self.yaesu2_audio_output_device.clone() })
                            .width(200.0)
                            .show_ui(ui, |ui| {
                                if ui.selectable_label(self.yaesu2_audio_output_device.is_empty(), rust_i18n::t!("srv_same_as_input").to_string()).clicked() {
                                    self.yaesu2_audio_output_device.clear();
                                }
                                for name in self.audio_outputs.clone() {
                                    if ui.selectable_label(name == self.yaesu2_audio_output_device, &name).clicked() {
                                        self.yaesu2_audio_output_device = name;
                                    }
                                }
                            });
                        if list.response.clicked() {
                            self.audio_lists.ask(crate::yaesu::available_audio_lists);
                        }
                    });
                    self.render_radio_model_settings(ui, 1);
                    ui.label(egui::RichText::new(rust_i18n::t!("srv_radio2_note").to_string()).size(10.0).color(Color32::GRAY));

                    ui.add_space(8.0);

                    ui.horizontal(|ui| {
                        ui.checkbox(&mut self.amplitec_enabled, "Amplitec 6/2");
                        egui::ComboBox::from_id_salt("amplitec_port")
                            .selected_text(if self.amplitec_port.is_empty() { rust_i18n::t!("srv_none").to_string() } else { crate::serial_ports::label(&self.amplitec_port).to_string() })
                            .width(crate::serial_ports::combo_width(200.0))
                            .show_ui(ui, |ui| {
                                if ui.selectable_label(self.amplitec_port.is_empty(), rust_i18n::t!("srv_none").to_string()).clicked() {
                                    self.amplitec_port.clear();
                                }
                                for port in &self.serial_ports {
                                    if ui.selectable_label(crate::serial_ports::same(port, &self.amplitec_port), crate::serial_ports::label(port)).clicked() {
                                        self.amplitec_port = port.clone();
                                    }
                                }
                            });
                    });

                    if !self.amplitec_port.is_empty() {
                        ui.checkbox(&mut self.show_amplitec_window, rust_i18n::t!("srv_open_at_start").to_string());
                    }

                    ui.add_space(8.0);

                    // JC-4s / JC-3s tuners - no more COM port. Each tuner
                    // is driven via an Adafruit MCP2221A USB-HID
                    // breakout and assigned per slot in the server status
                    // panel under "MCP2221A tuner bridges". Here only
                    // the open-window-at-start checkbox for the primary tuner's
                    // Tuner popout panel remains.
                    ui.label(
                        egui::RichText::new("JC-4s / JC-3s tuners")
                            .strong(),
                    );
                    ui.label(
                        egui::RichText::new(rust_i18n::t!("srv_tuner_mcp_note").to_string())
                        .small()
                        .weak(),
                    );
                    ui.checkbox(&mut self.show_tuner_window, rust_i18n::t!("srv_open_at_start").to_string());

                    ui.add_space(8.0);

                    ui.horizontal(|ui| {
                        ui.checkbox(&mut self.spe_enabled, "SPE Expert");
                        egui::ComboBox::from_id_salt("spe_port")
                            .selected_text(if self.spe_port.is_empty() { rust_i18n::t!("srv_none").to_string() } else { crate::serial_ports::label(&self.spe_port).to_string() })
                            .width(crate::serial_ports::combo_width(200.0))
                            .show_ui(ui, |ui| {
                                if ui.selectable_label(self.spe_port.is_empty(), rust_i18n::t!("srv_none").to_string()).clicked() {
                                    self.spe_port.clear();
                                }
                                for port in &self.serial_ports {
                                    if ui.selectable_label(crate::serial_ports::same(port, &self.spe_port), crate::serial_ports::label(port)).clicked() {
                                        self.spe_port = port.clone();
                                    }
                                }
                            });
                    });

                    if !self.spe_port.is_empty() {
                        ui.checkbox(&mut self.show_spe_window, rust_i18n::t!("srv_open_at_start").to_string());
                    }

                    ui.add_space(8.0);

                    ui.horizontal(|ui| {
                        ui.checkbox(&mut self.rf2k_enabled, "RF2K-S");
                        ui.label(rust_i18n::t!("srv_addr_label").to_string());
                        ui.text_edit_singleline(&mut self.rf2k_addr);
                    });
                    if !self.rf2k_addr.is_empty() {
                        ui.checkbox(&mut self.show_rf2k_window, rust_i18n::t!("srv_open_at_start").to_string());
                    }

                    ui.add_space(8.0);

                    // DX Cluster (spot stream). Login = the operator's own callsign
                    // (no password). No hardcoded default - enter your call here; the
                    // cluster stays offline until it is set.
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut self.dxcluster_enabled, "DX Cluster");
                        ui.label(rust_i18n::t!("srv_call").to_string());
                        ui.text_edit_singleline(&mut self.dxcluster_callsign);
                    });
                    if self.dxcluster_enabled && self.dxcluster_callsign.trim().is_empty() {
                        ui.label(RichText::new(rust_i18n::t!("srv_dxcluster_need_call").to_string())
                            .color(Color32::from_rgb(220, 160, 0)).size(11.0));
                    }

                    ui.add_space(8.0);

                    ui.horizontal(|ui| {
                        ui.checkbox(&mut self.ultrabeam_enabled, "UltraBeam RCU-06");
                        egui::ComboBox::from_id_salt("ultrabeam_port")
                            .selected_text(if self.ultrabeam_port.is_empty() { rust_i18n::t!("srv_none").to_string() } else { crate::serial_ports::label(&self.ultrabeam_port).to_string() })
                            .width(crate::serial_ports::combo_width(200.0))
                            .show_ui(ui, |ui| {
                                if ui.selectable_label(self.ultrabeam_port.is_empty(), rust_i18n::t!("srv_none").to_string()).clicked() {
                                    self.ultrabeam_port.clear();
                                }
                                for port in &self.serial_ports {
                                    if ui.selectable_label(crate::serial_ports::same(port, &self.ultrabeam_port), crate::serial_ports::label(port)).clicked() {
                                        self.ultrabeam_port = port.clone();
                                    }
                                }
                            });
                    });

                    if !self.ultrabeam_port.is_empty() {
                        ui.checkbox(&mut self.show_ultrabeam_window, rust_i18n::t!("srv_open_at_start").to_string());
                    }

                    ui.add_space(8.0);

                    ui.horizontal(|ui| {
                        ui.checkbox(&mut self.rotor_enabled, "Rotor");
                        ui.label(rust_i18n::t!("srv_backend").to_string());
                        // Snapshot for change detection; on change persist
                        // to disk immediately (otherwise the choice is
                        // lost when the operator doesn't restart the server via Start
                        // after the dropdown change).
                        let backend_before = self.rotor_backend.clone();
                        egui::ComboBox::from_id_salt("rotor_backend_combo")
                            .selected_text(match self.rotor_backend.as_str() {
                                "pstrotator" => "PstRotator (XML/UDP)",
                                "mcp2221_yaesu" => "Adafruit MCP2221A -> Yaesu G-1000DXC",
                                _ => "EA7HG Visual Rotor",
                            })
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut self.rotor_backend,
                                    "ea7hg".to_string(),
                                    "EA7HG Visual Rotor",
                                );
                                ui.selectable_value(
                                    &mut self.rotor_backend,
                                    "pstrotator".to_string(),
                                    "PstRotator (XML/UDP)",
                                );
                                ui.selectable_value(
                                    &mut self.rotor_backend,
                                    "mcp2221_yaesu".to_string(),
                                    "Adafruit MCP2221A -> Yaesu G-1000DXC",
                                );
                            });
                        if backend_before != self.rotor_backend {
                            let new_backend = self.rotor_backend.clone();
                            log::info!("Rotor backend switched: {} -> {}", backend_before, new_backend);
                            crate::config::modify_config(|c| {
                                c.rotor_backend = new_backend.clone();
                            });
                        }
                    });
                    match self.rotor_backend.as_str() {
                        "pstrotator" => {
                            ui.horizontal(|ui| {
                                ui.label(rust_i18n::t!("srv_pstrotator_host").to_string());
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.pstrotator_host)
                                        .desired_width(180.0)
                                        .hint_text(rust_i18n::t!("srv_host_example").to_string()),
                                );
                                ui.label(rust_i18n::t!("srv_port").to_string());
                                ui.add(
                                    egui::DragValue::new(&mut self.pstrotator_port)
                                        .range(1u16..=65535)
                                        .speed(1.0),
                                );
                            });
                            ui.horizontal(|ui| {
                                ui.label(rust_i18n::t!("srv_feedback_port").to_string());
                                ui.add(
                                    egui::DragValue::new(&mut self.pstrotator_feedback_port)
                                        .range(1u16..=65535)
                                        .speed(1.0),
                                );
                                ui.checkbox(
                                    &mut self.pstrotator_has_elevation,
                                    rust_i18n::t!("srv_has_elevation").to_string(),
                                );
                            });
                            ui.label(
                                egui::RichText::new(rust_i18n::t!("srv_pstrotator_hint").to_string())
                                .size(10.0)
                                .color(egui::Color32::from_rgb(160, 160, 160)),
                            );
                        }
                        _ => {
                            ui.horizontal(|ui| {
                                ui.label(rust_i18n::t!("srv_ea7hg_addr").to_string());
                                ui.text_edit_singleline(&mut self.rotor_addr);
                            });
                        }
                    }
                    if self.rotor_enabled {
                        ui.checkbox(&mut self.show_rotor_window, rust_i18n::t!("srv_open_at_start").to_string());
                    }

                    // PstRotator listener - parallel input source on top of
                    // the active rotor backend. Independent of the
                    // backend choice; works e.g. to let Log4OM -> PstRotator
                    // control the Adafruit rotor.
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.checkbox(
                            &mut self.pstrotator_listen_enabled,
                            rust_i18n::t!("srv_pstrotator_listener").to_string(),
                        )
                        .on_hover_text(rust_i18n::t!("srv_pstrotator_listener_hover").to_string());
                        ui.label(rust_i18n::t!("srv_port").to_string());
                        ui.add(
                            egui::DragValue::new(&mut self.pstrotator_listen_port)
                                .range(1u16..=65535)
                                .speed(1.0),
                        );
                    });
                    if self.pstrotator_listen_enabled && self.rotor_backend == "pstrotator" {
                        ui.label(
                            egui::RichText::new(rust_i18n::t!("srv_pstrotator_loop_warn").to_string())
                            .size(10.0)
                            .color(egui::Color32::from_rgb(220, 160, 40)),
                        );
                    }

                    ui.add_space(16.0);

                    ui.add_space(8.0);
                    ui.heading("Relay");
                    ui.checkbox(&mut self.relay_enabled, rust_i18n::t!("srv_relay_enable").to_string());
                    ui.horizontal(|ui| {
                        ui.label(rust_i18n::t!("srv_relay_url").to_string());
                        ui.add(
                            egui::TextEdit::singleline(&mut self.relay_url)
                                .desired_width(260.0)
                                // wss://, not ws:// - the relay sits behind TLS
                                // on 443, and the first real user copied this
                                // hint verbatim and could not connect.
                                .hint_text("wss://relay.example.com"),
                        );
                    });
                    ui.horizontal(|ui| {
                        ui.label(rust_i18n::t!("srv_station_name").to_string());
                        ui.add(
                            egui::TextEdit::singleline(&mut self.relay_station)
                                .desired_width(180.0)
                                .hint_text("my-station"),
                        );
                    });
                    ui.horizontal(|ui| {
                        ui.label(rust_i18n::t!("srv_relay_token").to_string());
                        ui.add(
                            egui::TextEdit::singleline(&mut self.relay_token)
                                .desired_width(180.0)
                                .password(true),
                        );
                    });
                    // Allow direct connections (build 135). Grey without a relay
                    // that is set up: off would then lock everyone out, so it
                    // does nothing - the one rule is `config::direct_connections`.
                    let relay_set_up = sdr_remote_relay::is_configured(
                        self.relay_enabled, &self.relay_url, &self.relay_station, &self.relay_token);
                    ui.add_enabled_ui(relay_set_up, |ui| {
                        // Two texts, one per state: egui shows `on_hover_text` only on
                        // an enabled widget, so the grey one needs its own call
                        // (the reason it is grey never showed).
                        ui.checkbox(&mut self.allow_direct, rust_i18n::t!("srv_allow_direct").to_string())
                            .on_hover_text(rust_i18n::t!("srv_allow_direct_hover").to_string())
                            .on_disabled_hover_text(rust_i18n::t!("srv_allow_direct_no_relay_hover").to_string());
                    });
                    ui.label(
                        egui::RichText::new(rust_i18n::t!("srv_relay_desc").to_string())
                        .size(10.0)
                        .color(egui::Color32::from_rgb(160, 160, 160)),
                    );

                    ui.add_space(8.0);
                    ui.heading(rust_i18n::t!("srv_security").to_string());
                    ui.horizontal(|ui| {
                        ui.label(rust_i18n::t!("srv_password").to_string());
                        ui.add(egui::TextEdit::singleline(&mut self.password)
                            .desired_width(150.0).password(true)
                            .hint_text(rust_i18n::t!("srv_required_hint").to_string()));
                    });
                    // Said here rather than only in the log: a locked config file
                    // means everything on this screen is thrown away at Save &
                    // Start, and that was invisible.
                    if !crate::config::may_write() {
                        ui.colored_label(
                            egui::Color32::RED,
                            rust_i18n::t!("srv_config_unwritable").to_string(),
                        );
                    }
                    // Why the button is off, from the rule's own answer - not a
                    // second reading of the rule.
                    let refusal = crate::config::start_credentials(
                        Some(&self.password),
                        self.totp_enabled,
                        Some(&self.totp_secret),
                    )
                    .err();
                    match &refusal {
                        Some(crate::config::StartRefusal::NoPassword) => {
                            ui.colored_label(egui::Color32::RED, rust_i18n::t!("srv_password_required").to_string());
                        }
                        Some(crate::config::StartRefusal::WeakPassword(msg)) => {
                            ui.colored_label(egui::Color32::from_rgb(255, 165, 0), *msg);
                        }
                        // Said in the 2FA block below. Every kind is named, no
                        // catch-all: a new kind does not compile until this
                        // screen says it.
                        Some(crate::config::StartRefusal::TotpKeyMissing)
                        | Some(crate::config::StartRefusal::TotpKeyInvalid)
                        | None => {}
                    }

                    ui.add_space(4.0);
                    ui.checkbox(&mut self.totp_enabled, "2FA (TOTP)");
                    if self.totp_enabled {
                        ui.horizontal(|ui| {
                            ui.label(rust_i18n::t!("srv_secret").to_string());
                            ui.add(egui::TextEdit::singleline(&mut self.totp_secret)
                                .desired_width(220.0).font(egui::TextStyle::Monospace));
                        });
                        if ui.small_button(rust_i18n::t!("srv_generate_secret").to_string()).clicked() {
                            self.totp_secret = sdr_remote_core::auth::generate_totp_secret();
                        }
                        // QR code for authenticator app
                        let uri = sdr_remote_core::auth::totp_uri(&self.totp_secret);
                        if let Ok(qr) = qrcode::QrCode::new(uri.as_bytes()) {
                            let modules: Vec<Vec<bool>> = qr.to_colors().chunks(qr.width()).map(|row| {
                                row.iter().map(|c| *c == qrcode::Color::Dark).collect()
                            }).collect();
                            let size = modules.len();
                            let scale = 3.0_f32;
                            let total = size as f32 * scale;
                            let (rect, _) = ui.allocate_exact_size(
                                egui::vec2(total, total),
                                egui::Sense::hover(),
                            );
                            let painter = ui.painter_at(rect);
                            painter.rect_filled(rect, 0.0, egui::Color32::WHITE);
                            for (y, row) in modules.iter().enumerate() {
                                for (x, &dark) in row.iter().enumerate() {
                                    if dark {
                                        let min = rect.min + egui::vec2(x as f32 * scale, y as f32 * scale);
                                        painter.rect_filled(
                                            egui::Rect::from_min_size(min, egui::vec2(scale, scale)),
                                            0.0,
                                            egui::Color32::BLACK,
                                        );
                                    }
                                }
                            }
                        }
                        ui.label(egui::RichText::new(rust_i18n::t!("srv_scan_qr").to_string()).small().weak());
                        match &refusal {
                            Some(crate::config::StartRefusal::TotpKeyMissing) => {
                                ui.colored_label(egui::Color32::RED, rust_i18n::t!("srv_totp_key_required").to_string());
                            }
                            Some(crate::config::StartRefusal::TotpKeyInvalid) => {
                                ui.colored_label(egui::Color32::RED, rust_i18n::t!("srv_totp_key_invalid").to_string());
                            }
                            // Said above, with the password.
                            Some(crate::config::StartRefusal::NoPassword)
                            | Some(crate::config::StartRefusal::WeakPassword(_))
                            | None => {}
                        }
                    }

                    ui.add_space(8.0);
                    ui.checkbox(&mut self.autostart, rust_i18n::t!("srv_autostart").to_string());
                    // The developer mode (build 294): a code opens it, a button
                    // closes it. Its tools only while it is on.
                    self.render_developer_mode(ui);

                    ui.add_space(8.0);

                    // The server the Settings button stopped still holds the ports and the sound cards for a
                    // moment: the start waits for it, at most `STOPPING_WAIT`.
                    let old = self.old_server();
                    match old {
                        super::startup::OldServer::Gone => {}
                        super::startup::OldServer::Stopping => {
                            ui.label(egui::RichText::new(rust_i18n::t!("srv_stopping").to_string()).color(egui::Color32::GRAY));
                            ctx.request_repaint_after(Duration::from_millis(100));
                        }
                        super::startup::OldServer::Late => {
                            ui.colored_label(egui::Color32::from_rgb(255, 165, 0), rust_i18n::t!("srv_stopping_late").to_string());
                            ctx.request_repaint_after(Duration::from_millis(500));
                        }
                    }
                    // The same answer the lines above came from.
                    let may_start = refusal.is_none() && old != super::startup::OldServer::Stopping;
                    if ui.add_enabled(may_start, egui::Button::new(rust_i18n::t!("srv_save_start").to_string())).clicked() {
                        self.start_server();
                    }
                    }); // <- end ScrollArea wrap for Mode::Settings
                }
                Mode::Running => {
                    ui.horizontal(|ui| {
                        ui.heading(format!("ThetisLink Server v{}", sdr_remote_core::VERSION));
                        super::developer_mode::dev_badge(ui);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button(rust_i18n::t!("srv_about").to_string()).clicked() {
                                self.show_about = !self.show_about;
                            }
                            self.render_chat_button(ui);
                        });
                    });
                    // The server thread ended while this screen says Running - a
                    // panic, or an error out of run_server_async. Stopping takes the
                    // handle away (stop_server_and_wait), so a finished one here was
                    // not asked for. Say so, and what helps.
                    if self.server_thread.as_ref().map_or(false, |h| h.is_finished()) {
                        ui.colored_label(egui::Color32::RED, rust_i18n::t!("srv_server_stopped").to_string());
                    }
                    // UI scale, next to the arrange button: the two belong together -
                    // a smaller scale is what makes a finer grid worth having.
                    ui.horizontal(|ui| {
                        ui.label(rust_i18n::t!("srv_ui_scale").to_string());
                        if let Some(v) = sdr_remote_layout::ui_scale_picker(ui, "srv_ui_zoom", self.ui_zoom) {
                            self.ui_zoom = v;
                            self.ui_zoom_pending = true;
                            self.save_window_positions();
                        }
                        ui.label(egui::RichText::new(rust_i18n::t!("srv_ui_scale_hint").to_string())
                            .size(11.0).color(egui::Color32::GRAY));
                    });
                    // Status / Logs tabs + "Schik" button (arrange windows).
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut self.status_view, StatusView::Status, rust_i18n::t!("srv_status").to_string());
                        ui.selectable_value(&mut self.status_view, StatusView::Logs, rust_i18n::t!("srv_logs").to_string());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let mut s = self.show_layout_arranger;
                            if ui.toggle_value(&mut s, rust_i18n::t!("srv_arrange").to_string())
                                .on_hover_text(rust_i18n::t!("srv_arrange_hover").to_string())
                                .changed()
                            {
                                self.show_layout_arranger = s;
                                if s { self.layout_target_monitor = self.detect_monitor_index(ctx); }
                            }
                        });
                    });
                    sdr_remote_theme::rule(ui);

                    // Reserve space at the bottom for what sits below the list - one
                    // `rule` and the Settings button since the Exit button went
                    // (2026-09-19) - so a long status/scan list doesn't push it out
                    // of view. Still sized for two buttons and two lines of 6 px:
                    // more than one `rule` (13.5 px) and one button need, and left as it was rather than tuned unseen. Previously
                    // there was a fixed 30px here - too little for two buttons, so
                    // after an Adafruit scan the Settings button became unreachable
                    // (the panel itself doesn't scroll, only the ScrollArea).
                    let btn_h = ui.spacing().interact_size.y;
                    let gap = ui.spacing().item_spacing.y;
                    let bottom_reserve = 2.0 * (btn_h + gap) + 2.0 * (6.0 + gap) + 8.0;
                    let available = (ui.available_height() - bottom_reserve).max(60.0);
                    match self.status_view {
                        StatusView::Status => {
                            egui::ScrollArea::vertical()
                                .max_height(available)
                                .show(ui, |ui| {
                                    if let Some(ref shared) = self.status_panel_state {
                                        status_panel::render_status_panel(
                                            ui,
                                            shared,
                                            &self.status_bind_addr,
                                            self.amplitec.is_some(),
                                            self.tuner.is_some(),
                                            self.spe.is_some(),
                                            self.rf2k.is_some(),
                                        );
                                    } else {
                                        ui.colored_label(
                                            Color32::from_rgb(160, 160, 160),
                                            "Status panel not ready (server starting...)",
                                        );
                                    }
                                });
                        }
                        StatusView::Logs => {
                            let logs = self.log_buffer.lock().unwrap();
                            egui::ScrollArea::vertical()
                                .stick_to_bottom(true)
                                .max_height(available)
                                .show(ui, |ui| {
                                    for (level, msg) in logs.iter() {
                                        let color = match *level {
                                            Level::Error => egui::Color32::from_rgb(255, 80, 80),
                                            Level::Warn => egui::Color32::from_rgb(255, 170, 40),
                                            _ => ui.visuals().text_color(),
                                        };
                                        let prefix = match *level {
                                            Level::Error => "[ERROR]",
                                            Level::Warn => " [WARN]",
                                            Level::Info => " [INFO]",
                                            Level::Debug => "[DEBUG]",
                                            Level::Trace => "[TRACE]",
                                        };
                                        ui.colored_label(
                                            color,
                                            egui::RichText::new(format!("{} {}", prefix, msg))
                                                .monospace(),
                                        );
                                    }
                                });
                        }
                    }

                    // No Exit button: closing the
                    // window is the way out, and it does all the button did - see
                    // `Drop for ServerApp`.
                    sdr_remote_theme::rule(ui);
                    if ui.button(rust_i18n::t!("srv_settings").to_string()).clicked() {
                        // Stop server (thread finishes in background; the start waits for it, `old_server`)
                        if let Some(tx) = self.shutdown_tx.take() {
                            let _ = tx.send(true);
                        }
                        self.stopping_since = Some(std::time::Instant::now());
                        self.stopping_given_free = false;
                        self.yaesu = None;
                        self.amplitec = None;
                        self.tuner = None;
                        self.spe = None;
                        self.rf2k = None;
                        self.ultrabeam = None;
                        self.rotor = None;
                        self.status_panel_state = None;
                        // Reset per-popout init_applied flags so the saved
                        // position+size get re-applied on the next Save &
                        // Start. Without this the viewport closes silently
                        // (no close_requested event when we leave Running
                        // mode) and the next reopen sees init_applied=true,
                        // skipping with_position/with_inner_size, leaving
                        // every popout at the OS default clump.
                        self.tuner_window_init_applied = false;
                        self.amplitec_window_init_applied = false;
                        self.spe_window_init_applied = false;
                        self.rf2k_window_init_applied = false;
                        self.ultrabeam_window_init_applied = false;
                        self.rotor_window_init_applied = false;
                        self.mode = Mode::Settings;
                    }

                    ctx.request_repaint_after(Duration::from_millis(200));
                }
            }
        });

        // Tuner secondary window
        if matches!(self.mode, Mode::Running) && self.show_tuner_window {
            // The Tune key: the window's Tune and a macro's tune step take the client's route.
            let tune_key = self.status_panel_state.as_ref().and_then(|s| s.tune_key.get().cloned());
            if let Some(ref tuner_ref) = self.tuner {
                let status = tuner_ref.status();

                // Change detection -> log
                if status.state != self.last_tuner_state {
                    let ts = chrono::Local::now().format("%H:%M:%S").to_string();
                    let msg = match status.state {
                        crate::tuner::TUNER_TUNING => "Tune started".to_string(),
                        crate::tuner::TUNER_DONE_OK => "Tune complete".to_string(),
                        crate::tuner::TUNER_TIMEOUT => "Tune failed / timeout".to_string(),
                        crate::tuner::TUNER_ABORTED => "Tune aborted".to_string(),
                        crate::tuner::TUNER_IDLE if self.last_tuner_state != 0 => "Status reset to Idle".to_string(),
                        _ => String::new(),
                    };
                    if !msg.is_empty() {
                        self.tuner_log.push_back((ts, msg));
                        if self.tuner_log.len() > 50 { self.tuner_log.pop_front(); }
                    }
                    self.last_tuner_state = status.state;
                }

                let log_entries: Vec<_> = self.tuner_log.iter().cloned().collect();
                let tuner_for_window = tuner_ref.clone();
                let macro_status = self.macro_runner.status();

                let tuner_default_h = if self.show_tuner_log { 380.0 } else { 180.0 };
                let tuner_sz = self.tuner_window_size.unwrap_or([660.0, tuner_default_h]);
                // Popout title follows the primary tuner's label (e.g.
                // "Tuner1 (JC-4s loop)") so the window doesn't lie about the
                // model when slot 0 is a JC-3s, and matches what the status
                // panel shows. Falls back to a generic label when no live
                // tuner is bound.
                let tuner_title = tuner_for_window.label().to_string();
                let mut tuner_vb = ViewportBuilder::default()
                    .with_title(if tuner_title.is_empty() {
                        "StockCorner Tuner".to_string()
                    } else {
                        tuner_title
                    });
                if !self.tuner_window_init_applied {
                    // Geometry is stored in SYSTEM points so a saved layout survives
                    // a change of UI scale; a ViewportBuilder wants EGUI points, which
                    // egui-winit scales by zoom_factor. Identical at 100%, a factor
                    // `zoom` out at anything else.
                    let z = ctx.zoom_factor().max(0.01);
                    tuner_vb = tuner_vb.with_inner_size([tuner_sz[0] / z, tuner_sz[1] / z]);
                    if let Some(pos) = self.tuner_window_pos {
                        tuner_vb = tuner_vb.with_position(egui::pos2(pos[0] / z, pos[1] / z));
                    }
                    self.tuner_window_init_applied = true;
                }
                let mut tuner_closed = false;
                ctx.show_viewport_immediate(
                    ViewportId::from_hash_of("tuner_control"),
                    tuner_vb,
                    |ctx, _class| {
                        // Track window position and size
                        // Back to SYSTEM points on the way in (see the builder above).
                        let z = ctx.zoom_factor().max(0.01);
                        if let Some(rect) = ctx.input(|i| i.viewport().outer_rect) {
                            self.tuner_window_pos = Some([rect.left() * z, rect.top() * z]);
                        }
                        if let Some(rect) = ctx.input(|i| i.viewport().inner_rect) {
                            self.tuner_window_size = Some([rect.width() * z, rect.height() * z]);
                        }
                        if ctx.input(|i| i.viewport().close_requested()) {
                            self.show_tuner_window = false;
                            self.tuner_window_init_applied = false;
                            tuner_closed = true;
                            return;
                        }
                        egui::CentralPanel::default().show(ctx, |ui| {
                            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                            render_tuner_panel(ui, tune_key.as_ref(), &status, &mut self.show_tuner_log);

                            ui.add_space(4.0);
                            sdr_remote_theme::rule(ui);

                            // Macro button grid
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(rust_i18n::t!("srv_macros_heading").to_string()).strong());
                                if macro_status.running {
                                    ui.colored_label(
                                        Color32::from_rgb(255, 170, 40),
                                        format!("> {} ({}/{})",
                                            macro_status.current_label,
                                            macro_status.step,
                                            macro_status.total_steps),
                                    );
                                    if ui.button(rust_i18n::t!("srv_abort_macro").to_string()).clicked() {
                                        self.macro_runner.abort();
                                    }
                                }
                            });
                            ui.add_space(2.0);

                            // Row 1: F1-F12
                            ui.horizontal(|ui| {
                                for i in 0..12 {
                                    render_macro_button(
                                        ui, i, &self.macro_slots, &macro_status,
                                        &self.macro_runner, &self.macro_cat_tx,
                                        &tune_key,
                                    );
                                }
                            });
                            // Row 2: ^F1-^F12
                            ui.horizontal(|ui| {
                                for i in 12..24 {
                                    render_macro_button(
                                        ui, i, &self.macro_slots, &macro_status,
                                        &self.macro_runner, &self.macro_cat_tx,
                                        &tune_key,
                                    );
                                }
                            });

                            ui.add_space(4.0);
                            if ui.button(rust_i18n::t!("srv_edit_macros").to_string()).clicked() {
                                self.show_macro_editor = true;
                                // Load current slot into editor
                                load_slot_into_editor(
                                    &self.macro_slots, self.editor_slot,
                                    &mut self.editor_label, &mut self.editor_actions,
                                );
                            }

                            ui.add_space(4.0);
                            render_tuner_log(ui, &log_entries, self.show_tuner_log);
                            }); // <- ScrollArea wrap for Tuner content
                        });
                        ctx.request_repaint_after(Duration::from_millis(200));
                    },
                );
                if tuner_closed {
                    self.save_window_positions();
                }

            }
        }

        // Macro editor window
        if self.show_macro_editor {
            ctx.show_viewport_immediate(
                ViewportId::from_hash_of("macro_editor"),
                ViewportBuilder::default()
                    .with_title("Macro Editor")
                    .with_inner_size([550.0, 500.0]),
                |ctx, _class| {
                    if ctx.input(|i| i.viewport().close_requested()) {
                        self.show_macro_editor = false;
                        return;
                    }
                    egui::CentralPanel::default().show(ctx, |ui| {
                        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                            render_macro_editor(
                                ui,
                                &mut self.macro_slots,
                                &mut self.editor_slot,
                                &mut self.editor_label,
                                &mut self.editor_actions,
                                &mut self.show_macro_editor,
                            );
                        });
                    });
                },
            );
        }

        // Amplitec secondary window
        if matches!(self.mode, Mode::Running) && self.show_amplitec_window {
            if let Some(ref amplitec) = self.amplitec {
                let status = amplitec.status();

                // Change detection -> log
                if status.switch_a != self.last_switch_a && status.switch_a > 0 {
                    let label = self.amplitec_labels[(status.switch_a - 1).min(5) as usize].clone();
                    let ts = chrono::Local::now().format("%H:%M:%S").to_string();
                    self.amplitec_log.push_back((ts, format!("Poort A -> {} ({})", status.switch_a, label)));
                    if self.amplitec_log.len() > 100 { self.amplitec_log.pop_front(); }
                    self.last_switch_a = status.switch_a;
                }
                if status.switch_b != self.last_switch_b && status.switch_b > 0 {
                    let label = self.amplitec_labels[(status.switch_b - 1).min(5) as usize].clone();
                    let ts = chrono::Local::now().format("%H:%M:%S").to_string();
                    self.amplitec_log.push_back((ts, format!("Poort B -> {} ({})", status.switch_b, label)));
                    if self.amplitec_log.len() > 100 { self.amplitec_log.pop_front(); }
                    self.last_switch_b = status.switch_b;
                }

                let labels = self.amplitec_labels.clone();
                let log_entries: Vec<_> = self.amplitec_log.iter().cloned().collect();
                let rx_only_unguarded = self
                    .status_panel_state
                    .as_ref()
                    .and_then(|s| s.rx_only_unguarded_slot.get())
                    .map(|f| f.load(std::sync::atomic::Ordering::Relaxed))
                    .unwrap_or(false);
                let amplitec_for_window = amplitec.clone();

                let amp_default_h = if self.show_amplitec_log { 330.0 } else { 175.0 };
                let amp_sz = self.amplitec_window_size.unwrap_or([420.0, amp_default_h]);
                let mut amp_vb = ViewportBuilder::default()
                    .with_title("Amplitec 6/2 Antenna Switch");
                if !self.amplitec_window_init_applied {
                    // Geometry is stored in SYSTEM points; a ViewportBuilder wants
                    // EGUI points, which egui-winit scales by zoom_factor.
                    let z = ctx.zoom_factor().max(0.01);
                    amp_vb = amp_vb.with_inner_size([amp_sz[0] / z, amp_sz[1] / z]);
                    if let Some(pos) = self.amplitec_window_pos {
                        amp_vb = amp_vb.with_position(egui::pos2(pos[0] / z, pos[1] / z));
                    }
                    self.amplitec_window_init_applied = true;
                }
                let mut amplitec_closed = false;
                ctx.show_viewport_immediate(
                    ViewportId::from_hash_of("amplitec_control"),
                    amp_vb,
                    |ctx, _class| {
                        // Back to SYSTEM points on the way in (see the builder above).
                        let z = ctx.zoom_factor().max(0.01);
                        if let Some(rect) = ctx.input(|i| i.viewport().outer_rect) {
                            self.amplitec_window_pos = Some([rect.left() * z, rect.top() * z]);
                        }
                        if let Some(rect) = ctx.input(|i| i.viewport().inner_rect) {
                            self.amplitec_window_size = Some([rect.width() * z, rect.height() * z]);
                        }
                        if ctx.input(|i| i.viewport().close_requested()) {
                            self.show_amplitec_window = false;
                            self.amplitec_window_init_applied = false;
                            amplitec_closed = true;
                            return;
                        }
                        egui::CentralPanel::default().show(ctx, |ui| {
                            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                                let power_changed = render_amplitec_panel(
                                    ui, &amplitec_for_window, &status,
                                    &labels,
                                    &mut self.amplitec_max_w, &mut self.amplitec_tx_blocked,
                                    &mut self.amplitec_b_radio,
                                    &mut self.amplitec_tune_watts,
                                    &log_entries, &mut self.show_amplitec_log,
                                    rx_only_unguarded,
                                );
                                if power_changed {
                                    // Persist to the server conf; the network loop
                                    // rereads it (config::load) and pushes the
                                    // table to the clients (read-only display).
                                    let mw = self.amplitec_max_w;
                                    let tb = self.amplitec_tx_blocked;
                                    let b_radio = self.amplitec_b_radio;
                                    let tune_watts = self.amplitec_tune_watts;
                                    crate::config::modify_config(|cfg| {
                                        cfg.amplitec_max_w = mw;
                                        cfg.amplitec_tx_blocked = tb;
                                        cfg.amplitec_b_radio = b_radio;
                                        cfg.amplitec_tune_watts = tune_watts;
                                    });
                                }
                            });
                        });
                        ctx.request_repaint_after(Duration::from_millis(500));
                    },
                );
                if amplitec_closed {
                    self.save_window_positions();
                }
            }
        }

        // SPE Expert secondary window
        if matches!(self.mode, Mode::Running) && self.show_spe_window {
            if let Some(ref spe_ref) = self.spe {
                let status = spe_ref.status();

                // Change detection -> log
                if status.state != self.last_spe_state {
                    let ts = chrono::Local::now().format("%H:%M:%S").to_string();
                    let msg = match status.state {
                        0 => "Status -> Off".to_string(),
                        1 => "Status -> Standby".to_string(),
                        2 => "Status -> Operate".to_string(),
                        _ => format!("Status -> Unknown ({})", status.state),
                    };
                    self.spe_log.push_back((ts, msg));
                    if self.spe_log.len() > 100 { self.spe_log.pop_front(); }
                    self.last_spe_state = status.state;
                }
                // Warning/alarm change detection
                if status.warning != self.last_spe_warning {
                    if status.warning != b'N' && status.warning != 0 {
                        let ts = chrono::Local::now().format("%H:%M:%S").to_string();
                        self.spe_log.push_back((ts, format!("Warning: {}", status.warning as char)));
                        if self.spe_log.len() > 100 { self.spe_log.pop_front(); }
                    }
                    self.last_spe_warning = status.warning;
                }
                if status.alarm != self.last_spe_alarm {
                    if status.alarm != b'N' && status.alarm != 0 {
                        let ts = chrono::Local::now().format("%H:%M:%S").to_string();
                        self.spe_log.push_back((ts, format!("ALARM: {}", status.alarm as char)));
                        if self.spe_log.len() > 100 { self.spe_log.pop_front(); }
                    }
                    self.last_spe_alarm = status.alarm;
                }

                let log_entries: Vec<_> = self.spe_log.iter().cloned().collect();
                let spe_for_window = spe_ref.clone();

                let spe_default_h = if self.show_spe_log { 320.0 } else { 200.0 };
                let spe_sz = self.spe_window_size.unwrap_or([460.0, spe_default_h]);
                let mut spe_vb = ViewportBuilder::default()
                    .with_title("SPE Expert 1.3K-FA")
                    .with_resizable(true);
                if !self.spe_window_init_applied {
                    // Geometry is stored in SYSTEM points so a saved layout survives
                    // a change of UI scale; a ViewportBuilder wants EGUI points, which
                    // egui-winit scales by zoom_factor. Identical at 100%, a factor
                    // `zoom` out at anything else.
                    let z = ctx.zoom_factor().max(0.01);
                    spe_vb = spe_vb.with_inner_size([spe_sz[0] / z, spe_sz[1] / z]);
                    if let Some(pos) = self.spe_window_pos {
                        spe_vb = spe_vb.with_position(egui::pos2(pos[0] / z, pos[1] / z));
                    }
                    self.spe_window_init_applied = true;
                }
                let mut spe_closed = false;
                ctx.show_viewport_immediate(
                    ViewportId::from_hash_of("spe_expert_control"),
                    spe_vb,
                    |ctx, _class| {
                        // Back to SYSTEM points on the way in (see the builder above).
                        let z = ctx.zoom_factor().max(0.01);
                        if let Some(rect) = ctx.input(|i| i.viewport().outer_rect) {
                            self.spe_window_pos = Some([rect.left() * z, rect.top() * z]);
                        }
                        if let Some(rect) = ctx.input(|i| i.viewport().inner_rect) {
                            self.spe_window_size = Some([rect.width() * z, rect.height() * z]);
                        }
                        if ctx.input(|i| i.viewport().close_requested()) {
                            self.show_spe_window = false;
                            self.spe_window_init_applied = false;
                            spe_closed = true;
                            return;
                        }
                        let drive_pct = self.drive_level.load(Ordering::Relaxed);
                        egui::CentralPanel::default().show(ctx, |ui| {
                            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                                let spe_operate_allowed = crate::pa_policy::operate_allowed(
                                    crate::pa_policy::ActiveMark {
                                        marked: self.active_pa.load(Ordering::Relaxed),
                                        spe_present: true,
                                        rf2k_present: self.rf2k.is_some(),
                                    }
                                    .effective(),
                                    crate::pa_policy::PA_SPE,
                                );
                                render_spe_panel(ui, &spe_for_window, &status, &log_entries,
                                    &mut self.show_spe_log, &mut self.spe_held_power, drive_pct,
                                    &self.active_pa, spe_operate_allowed);
                            });
                        });
                        ctx.request_repaint_after(Duration::from_millis(100));
                    },
                );
                if spe_closed {
                    self.save_window_positions();
                }
            }
        }

        // RF2K-S secondary window
        if matches!(self.mode, Mode::Running) && self.show_rf2k_window {
            if let Some(ref rf2k_ref) = self.rf2k {
                let status = rf2k_ref.status();
                let rf2k_for_window = rf2k_ref.clone();

                let rf2k_sz = self.rf2k_window_size.unwrap_or([480.0, 520.0]);
                let mut rf2k_vb = ViewportBuilder::default()
                    .with_title("RF2K-S Power Amplifier")
                    .with_resizable(true);
                if !self.rf2k_window_init_applied {
                    // Geometry is stored in SYSTEM points so a saved layout survives
                    // a change of UI scale; a ViewportBuilder wants EGUI points, which
                    // egui-winit scales by zoom_factor. Identical at 100%, a factor
                    // `zoom` out at anything else.
                    let z = ctx.zoom_factor().max(0.01);
                    rf2k_vb = rf2k_vb.with_inner_size([rf2k_sz[0] / z, rf2k_sz[1] / z]);
                    if let Some(pos) = self.rf2k_window_pos {
                        rf2k_vb = rf2k_vb.with_position(egui::pos2(pos[0] / z, pos[1] / z));
                    }
                    self.rf2k_window_init_applied = true;
                }
                let mut rf2k_closed = false;
                ctx.show_viewport_immediate(
                    ViewportId::from_hash_of("rf2k_control"),
                    rf2k_vb,
                    |ctx, _class| {
                        // Back to SYSTEM points on the way in (see the builder above).
                        let z = ctx.zoom_factor().max(0.01);
                        if let Some(rect) = ctx.input(|i| i.viewport().outer_rect) {
                            self.rf2k_window_pos = Some([rect.left() * z, rect.top() * z]);
                        }
                        if let Some(rect) = ctx.input(|i| i.viewport().inner_rect) {
                            self.rf2k_window_size = Some([rect.width() * z, rect.height() * z]);
                        }
                        if ctx.input(|i| i.viewport().close_requested()) {
                            self.show_rf2k_window = false;
                            self.rf2k_window_init_applied = false;
                            rf2k_closed = true;
                            return;
                        }
                        egui::CentralPanel::default().show(ctx, |ui| {
                            egui::ScrollArea::vertical().show(ui, |ui| {
                                let rf2k_operate_allowed = crate::pa_policy::operate_allowed(
                                    crate::pa_policy::ActiveMark {
                                        marked: self.active_pa.load(Ordering::Relaxed),
                                        spe_present: self.spe.is_some(),
                                        rf2k_present: true,
                                    }
                                    .effective(),
                                    crate::pa_policy::PA_RF2K,
                                );
                                render_rf2k_panel(ui, &rf2k_for_window, &status,
                                    &mut self.rf2k_held_power,
                                    &self.active_pa, &mut self.rf2k_confirm_fw_close, rf2k_operate_allowed,
                                    self.drive_level.load(Ordering::Relaxed));
                                render_rf2k_debug_section(ui, &rf2k_for_window, &status,
                                    &mut self.rf2k_show_debug,
                                    &mut self.rf2k_confirm_high_power,
                                    &mut self.rf2k_confirm_zero_fram);
                                render_rf2k_drive_config_section(ui, &rf2k_for_window, &status,
                                    &mut self.rf2k_show_drive_config,
                                    &mut self.rf2k_drive_edit);
                                render_rf2k_footer(ui, &status);
                            });
                        });
                        ctx.request_repaint_after(Duration::from_millis(200));
                    },
                );
                if rf2k_closed {
                    self.save_window_positions();
                }
            }
        }

        // UltraBeam RCU-06 secondary window
        if matches!(self.mode, Mode::Running) && self.show_ultrabeam_window {
            if let Some(ref ub_ref) = self.ultrabeam {
                let status = ub_ref.status();
                let ub_for_window = ub_ref.clone();

                let ub_default_h = if self.ultrabeam_show_menu { 620.0 } else { 400.0 };
                let ub_sz = self.ultrabeam_window_size.unwrap_or([440.0, ub_default_h]);
                let mut ub_vb = ViewportBuilder::default()
                    .with_title("UltraBeam RCU-06")
                    .with_resizable(true);
                if !self.ultrabeam_window_init_applied {
                    // Geometry is stored in SYSTEM points; a ViewportBuilder wants
                    // EGUI points, which egui-winit scales by zoom_factor.
                    let z = ctx.zoom_factor().max(0.01);
                    ub_vb = ub_vb.with_inner_size([ub_sz[0] / z, ub_sz[1] / z]);
                    if let Some(pos) = self.ultrabeam_window_pos {
                        ub_vb = ub_vb.with_position(egui::pos2(pos[0] / z, pos[1] / z));
                    }
                    self.ultrabeam_window_init_applied = true;
                }
                let mut ub_closed = false;
                ctx.show_viewport_immediate(
                    ViewportId::from_hash_of("ultrabeam_control"),
                    ub_vb,
                    |ctx, _class| {
                        // Back to SYSTEM points on the way in (see the builder above).
                        let z = ctx.zoom_factor().max(0.01);
                        if let Some(rect) = ctx.input(|i| i.viewport().outer_rect) {
                            self.ultrabeam_window_pos = Some([rect.left() * z, rect.top() * z]);
                        }
                        if let Some(rect) = ctx.input(|i| i.viewport().inner_rect) {
                            self.ultrabeam_window_size = Some([rect.width() * z, rect.height() * z]);
                        }
                        if ctx.input(|i| i.viewport().close_requested()) {
                            self.show_ultrabeam_window = false;
                            self.ultrabeam_window_init_applied = false;
                            ub_closed = true;
                            return;
                        }
                        egui::CentralPanel::default().show(ctx, |ui| {
                            egui::ScrollArea::vertical().show(ui, |ui| {
                                let amp_status = self.amplitec.as_ref().map(|a| a.status());
                                let prev_show_menu = self.ultrabeam_show_menu;
                                render_ultrabeam_panel(ui, &ub_for_window, &status,
                                    &mut self.ultrabeam_show_menu,
                                    &mut self.ultrabeam_confirm_retract,
                                    &mut self.ultrabeam_confirm_calibrate,
                                    &mut self.ultrabeam_auto_track,
                                    &mut self.ultrabeam_last_auto_khz,
                                    &self.vfo_freq_shared,
                                    &self.vfo_b_freq_shared,
                                    &amp_status,
                                    &self.amplitec_labels);
                                if self.ultrabeam_show_menu != prev_show_menu {
                                    crate::config::save_ultrabeam_show_menu(self.ultrabeam_show_menu);
                                }
                            });
                        });
                        ctx.request_repaint_after(Duration::from_millis(200));
                    },
                );
                if ub_closed {
                    self.save_window_positions();
                }
            }
        }

        // Rotor secondary window. Title follows the active backend so
        // the operator immediately sees which driver is working under the hood.
        if matches!(self.mode, Mode::Running) && self.show_rotor_window {
            if let Some(ref rotor_ref) = self.rotor {
                let status = rotor_ref.status();
                let rotor_for_window = rotor_ref.clone();

                let rotor_sz = self.rotor_window_size.unwrap_or([340.0, 320.0]);
                let backend_title = match self.rotor_backend.as_str() {
                    "pstrotator" => "Rotor: PstRotator",
                    "mcp2221_yaesu" => "Rotor: Adafruit MCP2221A -> Yaesu G-1000DXC",
                    _ => "Rotor: EA7HG Visual Rotor",
                };
                let mut rotor_vb = ViewportBuilder::default()
                    .with_title(backend_title)
                    .with_resizable(true);
                if !self.rotor_window_init_applied {
                    // Geometry is stored in SYSTEM points so a saved layout survives
                    // a change of UI scale; a ViewportBuilder wants EGUI points, which
                    // egui-winit scales by zoom_factor. Identical at 100%, a factor
                    // `zoom` out at anything else.
                    let z = ctx.zoom_factor().max(0.01);
                    rotor_vb = rotor_vb.with_inner_size([rotor_sz[0] / z, rotor_sz[1] / z]);
                    if let Some(pos) = self.rotor_window_pos {
                        rotor_vb = rotor_vb.with_position(egui::pos2(pos[0] / z, pos[1] / z));
                    }
                    self.rotor_window_init_applied = true;
                }
                let mut rotor_closed = false;
                ctx.show_viewport_immediate(
                    ViewportId::from_hash_of("rotor_control"),
                    rotor_vb,
                    |ctx, _class| {
                        // Back to SYSTEM points on the way in (see the builder above).
                        let z = ctx.zoom_factor().max(0.01);
                        if let Some(rect) = ctx.input(|i| i.viewport().outer_rect) {
                            self.rotor_window_pos = Some([rect.left() * z, rect.top() * z]);
                        }
                        if let Some(rect) = ctx.input(|i| i.viewport().inner_rect) {
                            self.rotor_window_size = Some([rect.width() * z, rect.height() * z]);
                        }
                        if ctx.input(|i| i.viewport().close_requested()) {
                            self.show_rotor_window = false;
                            self.rotor_window_init_applied = false;
                            rotor_closed = true;
                            return;
                        }
                        egui::CentralPanel::default().show(ctx, |ui| {
                            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                                render_rotor_panel(ui, &rotor_for_window, &status, &mut self.rotor_goto_input);
                            });
                        });
                        ctx.request_repaint_after(Duration::from_millis(200));
                    },
                );
                if rotor_closed {
                    self.save_window_positions();
                }
            }
        }

        // Chat and problem reporting. Ticked every frame - cheap and
        // idempotent - and drawn only while its window is open.
        // Answers from the model probes on the settings screen.
        self.drain_model_probes();

        self.chat_tick_and_render(ctx);

        // About window
        if self.show_about {
            egui::Window::new("About ThetisLink")
                .collapsible(false)
                .resizable(true)
                .default_size([400.0, 480.0])
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        ui.vertical_centered(|ui| {
                            ui.label(RichText::new("ThetisLink Server").size(20.0).strong());
                            ui.label(RichText::new(format!("v{}", sdr_remote_core::version_string())).size(14.0));
                            ui.add_space(4.0);
                            ui.label(rust_i18n::t!("srv_about_tagline").to_string());
                        });
                        ui.add_space(8.0);
                        sdr_remote_theme::rule(ui);
                        ui.label(RichText::new("Author").size(13.0).strong());
                        ui.label("Chiron van der Burgt, PA3GHM");
                        ui.add_space(6.0);
                        ui.label(RichText::new("Special Thanks").size(13.0).strong());
                        ui.label("Richie (ramdor): Thetis SDR development, TCI protocol extensions");
                        ui.add_space(6.0);
                        ui.label(RichText::new("Protocols & External Services").size(13.0).strong());
                        ui.label("TCI: Expert Electronics / Thetis");
                        ui.label("DX Spider: DX cluster telnet protocol");
                        ui.label("ThetisLink Relay: self-hosted WebSocket + UDP relay (internet remote)");
                        ui.label("ThetisLink Chat: optional service beside a relay (chat + problem reports)");
                        ui.add_space(6.0);
                        ui.label(RichText::new("Hardware Support").size(13.0).strong());
                        egui::Grid::new("hw_grid_srv").num_columns(2).spacing([12.0, 2.0]).show(ui, |ui| {
                            for &(dev, iface) in HARDWARE_SUPPORT {
                                ui.label(dev);
                                ui.label(RichText::new(iface).color(Color32::GRAY));
                                ui.end_row();
                            }
                        });
                        ui.add_space(6.0);
                        ui.label(RichText::new("License").size(13.0).strong());
                        ui.label("GPL-2.0-or-later (see LICENSE)");
                        ui.label("Copyright © 2025-2026 Chiron van der Burgt");
                        ui.horizontal(|ui| {
                            ui.label("Source:");
                            ui.hyperlink("https://github.com/cjenschede/ThetisLink");
                        });
                        ui.label("Based on the Thetis SDR lineage (see ATTRIBUTION.md)");
                        ui.label("Third-party licenses & SBOM: see NOTICE.md, THIRD-PARTY-LICENSES.html");
                        ui.add_space(12.0);
                        ui.vertical_centered(|ui| {
                            if ui.button(rust_i18n::t!("srv_close").to_string()).clicked() {
                                self.show_about = false;
                            }
                        });
                    });
                });
        }

        // The FTX-1 memory-write condition, at a size it can be read at. The
        // Accept button here - not the checkbox in the settings list - is what
        // grants the permission, so closing the window without it leaves the
        // box exactly as it was.
        if let Some(cond_slot) = self.show_memory_condition {
            egui::Window::new(rust_i18n::t!("srv_ftx1_mem_write_title").to_string())
                .collapsible(false)
                .resizable(true)
                .default_width(560.0)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(340.0)
                        .show(ui, |ui| {
                            ui.add(
                                egui::Label::new(
                                    rust_i18n::t!("srv_ftx1_mem_write_note").to_string(),
                                )
                                .wrap(),
                            );
                        });
                    ui.add_space(8.0);
                    sdr_remote_theme::rule(ui);
                    ui.horizontal(|ui| {
                        // Already accepted: only a way out. Offering "Accept"
                        // again would suggest the permission had lapsed.
                        if !self.memory_write_ack[cond_slot as usize]
                            && ui
                                .button(rust_i18n::t!("srv_ftx1_mem_write_accept").to_string())
                                .on_hover_text(
                                    rust_i18n::t!("srv_ftx1_mem_write_accept_hover").to_string(),
                                )
                                .clicked()
                        {
                            self.memory_write_ack[cond_slot as usize] = true;
                            self.show_memory_condition = None;
                        }
                        if ui.button(rust_i18n::t!("srv_close").to_string()).clicked() {
                            self.show_memory_condition = None;
                        }
                    });
                });
        }

        // The memory-write condition belongs to the settings screen. Without
        // this it survived Save & Start and hung over the running server,
        // asking about a slot that was by then already going (2026-08-20).
        if !matches!(self.mode, Mode::Settings) {
            self.show_memory_condition = None;
        }

        // "Vensters schikken" matrix. Only meaningful in Running mode (the popouts
        // exist only then); on returning to Settings the window closes.
        if matches!(self.mode, Mode::Running) {
            self.render_layout_arranger(ctx);
        } else {
            self.show_layout_arranger = false;
        }
    }
}

impl ServerApp {
    /// The three settings that describe ONE radio but only mean something on one
    /// model, drawn inside that radio's own block.
    ///
    /// Per slot, because two radios of the same type can be attached - the model
    /// is assigned per port, so 2x 991A and 2x FTX-1 are both real setups - and
    /// each of these is a choice about one radio. The memory permission is the
    /// clearest case: what it costs lands on the tones stored in THAT radio, so
    /// granting it for one must not grant it for the other.
    ///
    /// The label names the model, because the settings screen cannot know which
    /// radio is in the slot: the server learns that from `ID;` when it starts.
    /// At runtime the model decides whether the setting does anything at all.
    fn render_radio_model_settings(&mut self, ui: &mut egui::Ui, slot: u8) {
        let s = slot as usize;
        let port = if slot == 0 { self.yaesu_port.clone() } else { self.yaesu2_port.clone() };

        // Nothing to show until something has answered on this port. A bare
        // install has no radio and therefore no model-specific settings; the
        // moment a port is picked the probe runs and the right ones appear.
        if port.trim().is_empty() {
            self.probe_model[s] = None;
            return;
        }
        // An existing config has a port but, until this version, nothing about
        // the radio on it. Ask once, by itself, rather than making the operator
        // press a button to learn what the server works out on its own at start.
        // Once per session and per port: a radio that is off must not put this
        // into a loop.
        // Not while the server the Settings button stopped still holds the port (`old_server`).
        if self.probe_model[s].is_none() && !self.probe_busy[s] && !self.probe_attempted[s] && self.old_server() != super::startup::OldServer::Stopping {
            self.start_model_probe(slot);
        }
        if self.probe_busy[s] {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new());
                ui.label(
                    egui::RichText::new(rust_i18n::t!("srv_probe_busy").to_string())
                        .size(11.0)
                        .color(Color32::GRAY),
                );
            });
            return;
        }
        let Some(model) = self.probe_model[s] else {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(rust_i18n::t!(super::status_panel::probe_note_key(self.probe_trouble[s], "srv_probe_none")).to_string())
                        .size(11.0)
                        .color(Color32::from_rgb(220, 160, 40)),
                );
                if ui.small_button(rust_i18n::t!("srv_probe_retry").to_string()).clicked() {
                    self.start_model_probe(slot);
                }
            });
            return;
        };
        let is_ftx1 = model == 1;
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(rust_i18n::t!(
                    "srv_probe_found",
                    model = sdr_remote_core::protocol::radio_model_name(model)
                ).to_string())
                .size(11.0)
                .color(Color32::GRAY),
            );
            if ui.small_button(rust_i18n::t!("srv_probe_retry").to_string()).clicked() {
                self.start_model_probe(slot);
            }
        });
        if self.probe_silent[s] {
            ui.label(
                egui::RichText::new(rust_i18n::t!(super::status_panel::probe_note_key(self.probe_trouble[s], "srv_probe_silent")).to_string())
                    .size(11.0)
                    .color(Color32::from_rgb(220, 160, 40)),
            );
        }

        // 991A SSB/AM USB routing mode. Off (default): routing stays active while a
        // client is connected, then restores ~2 s after disconnect. On: switch only
        // during PTT. An FTX-1 keeps its internal auto source selection either way,
        // so on that radio this control has nothing to do and is not drawn.
        if !is_ftx1 {
            ui.checkbox(&mut self.ssb_switch_on_ptt[s], rust_i18n::t!("srv_991a_ptt_switch").to_string())
                .on_hover_text(rust_i18n::t!("srv_991a_ptt_switch_hover").to_string());
        }

        // Which channel of an FTX-1's stereo capture endpoint to take. L and R
        // carry its two receivers separately (heard on the radio, 2026-08-20);
        // a 991A reports one channel and never sees this.
        if is_ftx1 {
        ui.horizontal(|ui| {
            ui.label(rust_i18n::t!("srv_ftx1_audio_channel").to_string());
            let names = [
                rust_i18n::t!("srv_ftx1_channel_left").to_string(),
                rust_i18n::t!("srv_ftx1_channel_right").to_string(),
                rust_i18n::t!("srv_ftx1_channel_mix").to_string(),
            ];
            let current = self.audio_channel[s].min(2) as usize;
            egui::ComboBox::from_id_salt(("ftx1_channel", slot))
                .selected_text(names[current].clone())
                .width(150.0)
                .show_ui(ui, |ui| {
                    for (i, name) in names.iter().enumerate() {
                        if ui.selectable_label(current == i, name).clicked() {
                            self.audio_channel[s] = i as u8;
                        }
                    }
                })
                .response
                .on_hover_text(rust_i18n::t!("srv_ftx1_audio_channel_hover").to_string());
        });
        }

        // FTX-1 memory write permission. Costs the tones stored in the radio, so
        // the condition is spelled out rather than hidden in a tooltip - a hover
        // text is not where you put something irreversible. The box does not set
        // itself: ticking it opens the condition at reading size, and the Accept
        // button in that window grants it for THIS slot. Unticking is immediate.
        if !is_ftx1 {
            return;
        }
        let mut ack_shown = self.memory_write_ack[s];
        if ui
            .checkbox(&mut ack_shown, rust_i18n::t!("srv_ftx1_mem_write_ack").to_string())
            .on_hover_text(rust_i18n::t!("srv_ftx1_mem_write_ack_hover").to_string())
            .clicked()
        {
            if self.memory_write_ack[s] {
                self.memory_write_ack[s] = false;
            } else {
                self.show_memory_condition = Some(slot);
            }
        }
        ui.indent(("mem_write_note", slot), |ui| {
            if ui
                .small_button(rust_i18n::t!("srv_ftx1_mem_write_read").to_string())
                .on_hover_text(rust_i18n::t!("srv_ftx1_mem_write_read_hover").to_string())
                .clicked()
            {
                self.show_memory_condition = Some(slot);
            }
        });
    }
}

impl ServerApp {
    /// Ask the port which radio is on it, on its own thread.
    ///
    /// `detect_model` opens the port and may walk seven baud rates with three
    /// attempts each - about six seconds on a port that exists but stays silent,
    /// which is exactly a radio that is switched off. That cannot run on the UI
    /// thread, so the answer comes back over a channel and the screen shows a
    /// spinner until it does.
    ///
    /// The port is free here: the settings screen asks it by itself only once the
    /// server the Settings button stopped is gone (`old_server`). Should a probe still be finishing when Save & Start opens the
    /// same port, the radio's own reconnect loop picks it up a moment later - it
    /// already handles a port that is briefly busy.
    fn start_model_probe(&mut self, slot: u8) {
        let s = slot as usize;
        let port = if slot == 0 { self.yaesu_port.clone() } else { self.yaesu2_port.clone() };
        if port.trim().is_empty() {
            self.probe_model[s] = None;
            self.probe_port[s] = String::new();
            return;
        }
        // Both slots read the rate the operator set. Slot 0 used to be a
        // hardcoded 38400 while the session it belongs to reads
        // `config.yaesu_baud` (ui/startup.rs): on a radio set to anything else
        // the probe asked at the wrong rate and reported no model, while the
        // radio itself ran fine - and slot 1 did it right beside it.
        let cfg = crate::config::load();
        let baud = if slot == 0 { cfg.yaesu_baud } else { cfg.yaesu2_baud };
        self.probe_busy[s] = true;
        self.probe_attempted[s] = true;
        self.probe_silent[s] = false;
        self.probe_port[s] = port.clone();
        let tx = self.probe_tx.clone();
        std::thread::Builder::new()
            .name(format!("model-probe-{slot}"))
            .spawn(move || {
                let (found, trouble) = match crate::yaesu::detect_model_or_trouble(&port, baud) {
                    Ok((m, _)) => (Some(m.as_code()), sdr_remote_core::protocol::PORT_TROUBLE_NONE),
                    Err(trouble) => (None, trouble),
                };
                let _ = tx.send((slot, port, found, trouble));
            })
            .ok();
    }

    /// Take in whatever the probes have answered. Called once per frame; a result
    /// for a port that is no longer selected is dropped, so a quick change of
    /// mind cannot leave the screen describing the previous radio.
    fn drain_model_probes(&mut self) {
        while let Ok((slot, port, model, trouble)) = self.probe_rx.try_recv() {
            let s = slot as usize;
            let current = if slot == 0 { &self.yaesu_port } else { &self.yaesu2_port };
            if current.trim() != port.trim() {
                self.probe_busy[s] = false;
                continue;
            }
            self.probe_busy[s] = false;
            self.probe_trouble[s] = trouble;
            // No answer does not erase what we knew. A radio that is switched
            // off would otherwise take its own settings off the screen.
            if model.is_none() && self.probe_model[s].is_some() {
                self.probe_silent[s] = true;
                log::info!("[radio{}] settings probe: no answer on {}; keeping the model from last time", slot, port);
                continue;
            }
            // A different radio in this slot does not inherit the previous
            // one's permission. What that permission costs lands on the tones
            // stored in the radio itself, so it is given to A radio, not to a
            // slot - and a swap must not carry it over silently.
            if let (Some(was), Some(now)) = (self.probe_model[s], model) {
                if was != now && self.memory_write_ack[s] {
                    self.memory_write_ack[s] = false;
                    log::info!(
                        "[radio{}] {} replaced {}: the memory-write permission is withdrawn, it was given to the other radio",
                        slot,
                        sdr_remote_core::protocol::radio_model_name(now),
                        sdr_remote_core::protocol::radio_model_name(was)
                    );
                }
            }
            self.probe_silent[s] = model.is_none();
            self.probe_model[s] = model;
            match model {
                Some(code) => log::info!(
                    "[radio{}] settings probe: {} on {}",
                    slot,
                    sdr_remote_core::protocol::radio_model_name(code),
                    port
                ),
                // With the reason when the port did not open (build 271).
                None => match crate::yaesu::port_trouble_log_text(trouble) {
                    Some(why) => log::info!("[radio{}] settings probe: {} could not be opened; {}", slot, port, why),
                    None => log::info!("[radio{}] settings probe: nothing answered on {}", slot, port),
                },
            }
            // Remembered right away, so the next launch offers the same controls
            // without opening the port again - but only when the port actually
            // answered. Writing the empty answer too meant that opening the
            // settings screen with the radio switched off erased what was
            // remembered, and the next launch had to spend the probe again for
            // nothing (2026-08-20).
            if let Some(m) = self.probe_model[s] {
                crate::config::modify_config(move |c| {
                    if slot == 0 {
                        c.yaesu_model_last = Some(m);
                    } else {
                        c.yaesu2_model_last = Some(m);
                    }
                });
            }
        }
    }
}

#[cfg(test)]
mod hardware_table_tests {
    use super::HARDWARE_SUPPORT;

    /// The rows under "## Hardware Support" in Credits.md, without the header
    /// and the separator.
    fn credits_rows() -> Vec<(String, String)> {
        let credits = include_str!("../../../Credits.md");
        let section = credits.split("## Hardware Support").nth(1).expect("Credits.md has a Hardware Support section");
        section
            .lines()
            .skip_while(|l| !l.starts_with('|'))
            .take_while(|l| l.starts_with('|'))
            .skip(2)
            .map(|l| {
                let cells: Vec<&str> = l.trim().trim_matches('|').split('|').map(str::trim).collect();
                assert_eq!(cells.len(), 2, "a Hardware Support row has two cells: {l}");
                (cells[0].to_string(), cells[1].to_string())
            })
            .collect()
    }

    /// The about window of the server and Credits.md list the same hardware, row
    /// for row. On 2026-11-06 Credits.md said up to six tuners and the about
    /// window still said two; a change goes in both places or this fails.
    #[test]
    fn the_about_hardware_table_is_that_of_credits() {
        let about: Vec<(String, String)> =
            HARDWARE_SUPPORT.iter().map(|&(d, i)| (d.to_string(), i.to_string())).collect();
        let credits = credits_rows();
        assert!(!credits.is_empty(), "no rows read from Credits.md");
        assert_eq!(about, credits, "the about window and Credits.md differ");
    }
}
