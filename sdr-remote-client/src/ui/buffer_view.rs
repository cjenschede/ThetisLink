// SPDX-License-Identifier: GPL-2.0-or-later
//! The live buffer view on the server screen (2.14.2-dev build 5): the buffers
//! of the transmit chain and the receive chain over the last 30 seconds.
//!
//! What the buffers are and how the history is kept is in
//! `sdr-remote-logic/src/buffer_view.rs` (`LiveBuffers`), shared with the
//! phone; this file only draws it.

use std::time::Instant;

use eframe::egui::{self, Color32, Pos2, Stroke};
use sdr_remote_logic::buffer_view::{Point, SPAN, STEP};

pub(crate) use sdr_remote_logic::buffer_view::LiveBuffers;

/// The desktop's drawing of the shared history.
pub(crate) trait DrawBuffers {
    /// Draw the view. Asks for the server's buffers while it is drawn.
    fn draw(&mut self, ui: &mut egui::Ui, cmd_tx: &tokio::sync::mpsc::UnboundedSender<sdr_remote_logic::commands::Command>);
}

impl DrawBuffers for LiveBuffers {
    fn draw(&mut self, ui: &mut egui::Ui, cmd_tx: &tokio::sync::mpsc::UnboundedSender<sdr_remote_logic::commands::Command>) {
        let now = Instant::now();
        if self.ask_due(now) {
            let _ = cmd_tx.send(sdr_remote_logic::commands::Command::WantBufferView);
        }
        ui.ctx().request_repaint_after(STEP);
        if self.server_does_not_send() {
            ui.label(egui::RichText::new(rust_i18n::t!("screen_buffers_no_server").to_string()).weak().size(11.0));
        }
        let colours = Colours::for_ui(ui);
        let width = ui.available_width().max(120.0);
        let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 120.0), egui::Sense::hover());
        let painter = ui.painter_at(rect);
        painter.rect_stroke(rect, 2.0, Stroke::new(1.0, colours.frame));
        let top = self.top_ms();
        let x_of = |at: Instant| rect.right() - (now.saturating_duration_since(at).as_secs_f32() / SPAN.as_secs_f32()) * rect.width();
        let y_of = |ms: f32| rect.bottom() - (ms / top).clamp(0.0, 1.0) * rect.height();
        for (series, colour, dotted) in [
            (Series::RxRing, colours.rx_ring, false),
            (Series::RxJitter, colours.rx_jitter, false),
            (Series::RxServer, colours.rx_server, false),
            (Series::B2Target, colours.b2, true),
            (Series::B1, colours.b1, false),
            (Series::B2, colours.b2, false),
            (Series::B3, colours.b3, false),
        ] {
            let mut run: Vec<Pos2> = Vec::new();
            for p in self.points() {
                match (p.at, series.of(p)) {
                    (Some(at), Some(ms)) => run.push(Pos2::new(x_of(at), y_of(ms))),
                    _ => draw_run(&painter, &mut run, colour, dotted),
                }
            }
            draw_run(&painter, &mut run, colour, dotted);
        }
        for p in self.points().filter(|p| p.caught_up) {
            if let Some(at) = p.at {
                let x = x_of(at);
                painter.line_segment([Pos2::new(x, rect.bottom() - 6.0), Pos2::new(x, rect.bottom())], Stroke::new(1.5, colours.b2));
            }
        }
        painter.text(rect.left_top() + egui::vec2(4.0, 2.0), egui::Align2::LEFT_TOP, format!("{top:.0} ms"),
                     egui::FontId::proportional(10.0), colours.frame);
        // Two rows: the receive chain on top, the transmit chain under it,
        // each in the order the audio goes through it.
        let last = self.last();
        values_row(ui, &[
            (rust_i18n::t!("screen_buffer_rx_server").to_string(), colours.rx_server, last.rx_server),
            (rust_i18n::t!("screen_buffer_rx_jitter").to_string(), colours.rx_jitter, Some(last.rx_jitter)),
            (rust_i18n::t!("screen_buffer_rx_ring").to_string(), colours.rx_ring, Some(last.rx_ring)),
        ]);
        values_row(ui, &[
            (rust_i18n::t!("screen_buffer_1").to_string(), colours.b1, last.b1),
            (rust_i18n::t!("screen_buffer_2").to_string(), colours.b2, last.b2),
            (rust_i18n::t!("screen_buffer_3").to_string(), colours.b3, last.b3),
        ]);
    }
}

/// One row of the values under the drawing, each in its line's colour.
fn values_row(ui: &mut egui::Ui, values: &[(String, Color32, Option<f32>)]) {
    ui.horizontal_wrapped(|ui| {
        for (label, colour, value) in values {
            let text = match value {
                Some(ms) => format!("{label} {ms:.0} ms"),
                None => format!("{label} -"),
            };
            ui.label(egui::RichText::new(text).color(*colour).size(11.0));
        }
    });
}

#[derive(Clone, Copy)]
enum Series { B1, B2, B2Target, B3, RxServer, RxJitter, RxRing }

impl Series {
    fn of(self, p: &Point) -> Option<f32> {
        match self {
            Series::B1 => p.b1,
            Series::B2 => p.b2,
            Series::B2Target => p.b2_target,
            Series::B3 => p.b3,
            Series::RxServer => p.rx_server,
            Series::RxJitter => Some(p.rx_jitter),
            Series::RxRing => Some(p.rx_ring),
        }
    }
}

fn draw_run(painter: &egui::Painter, run: &mut Vec<Pos2>, colour: Color32, dotted: bool) {
    if run.len() >= 2 {
        if dotted {
            painter.extend(egui::Shape::dashed_line(run, Stroke::new(1.0, colour), 3.0, 3.0));
        } else {
            painter.add(egui::Shape::line(std::mem::take(run), Stroke::new(1.5, colour)));
        }
    }
    run.clear();
}

/// The view's colours, readable on both themes. The phone draws the dark ones
/// too (`BufferViewPanel.kt`, a copy); change them in both.
struct Colours { frame: Color32, b1: Color32, b2: Color32, b3: Color32, rx_server: Color32, rx_jitter: Color32, rx_ring: Color32 }

impl Colours {
    fn for_ui(ui: &egui::Ui) -> Self {
        let dark = ui.visuals().dark_mode;
        Colours {
            frame: ui.visuals().weak_text_color(),
            b1: if dark { Color32::from_rgb(120, 200, 255) } else { Color32::from_rgb(20, 110, 190) },
            b2: if dark { Color32::from_rgb(255, 190, 80) } else { Color32::from_rgb(190, 110, 0) },
            b3: if dark { Color32::from_rgb(230, 110, 230) } else { Color32::from_rgb(150, 40, 150) },
            rx_server: if dark { Color32::from_rgb(90, 210, 210) } else { Color32::from_rgb(0, 125, 135) },
            rx_jitter: if dark { Color32::from_rgb(120, 220, 120) } else { Color32::from_rgb(30, 140, 30) },
            rx_ring: if dark { Color32::from_rgb(170, 170, 170) } else { Color32::from_rgb(110, 110, 110) },
        }
    }
}

#[cfg(test)]
mod tests {
    /// The history and its arithmetic are tested where they live
    /// (`sdr-remote-logic/src/buffer_view.rs`); here the desktop's wiring: the
    /// drawing says it when the server does not send, it asks, and only the
    /// drawing does (one caller of draw), and the history is fed every frame.
    #[test]
    fn the_desktop_draws_the_shared_history_and_asks_while_drawn() {
        let src = &sdr_remote_core::source_text::production_code(include_str!("buffer_view.rs"));
        assert_eq!(src.matches("if self.server_does_not_send() {").count(), 1);
        assert_eq!(src.matches("if self.ask_due(now) {\n            let _ = cmd_tx.send(sdr_remote_logic::commands::Command::WantBufferView);").count(), 1);
        let screen = include_str!("server_screen.rs");
        assert_eq!(screen.matches("Fold::BufferView,
            rust_i18n::t!(\"screen_buffers_live\").to_string(),
            |ui| self.live_buffers.draw(ui, &self.cmd_tx),").count(), 1, "drawn inside its fold");
        let sync = include_str!("sync_state.rs");
        assert_eq!(sync.matches("self.live_buffers.feed(&state, Instant::now());").count(), 1);
    }
}
