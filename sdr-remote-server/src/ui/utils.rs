// SPDX-License-Identifier: GPL-2.0-or-later

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Global request flag for server auto-restart. UI buttons that
/// trigger a restart (tuner config changes, slot delete, etc.)
/// set this to `true` via `request_auto_restart()`. The event loop
/// in `ServerApp::update()` checks the flag every frame, performs
/// graceful cleanup there (`shutdown_tx.send(true)` + dropping all
/// hardware Arcs so Drop handlers run + ~600 ms sleep so cpal
/// audio devices are released) and only then spawns + `exit(0)`.
///
/// Previously UI buttons called `process::exit(0)` directly after spawn -
/// Drop handlers were skipped, audio cpal streams + TCI connect
/// stayed open until the OS cleaned up the process. The new child got
/// "device in use" and audio often no longer worked.
static AUTO_RESTART_REQUESTED: AtomicBool = AtomicBool::new(false);

/// Request a server auto-restart. Non-blocking: only sets the
/// flag. The actual restart runs in `ServerApp::update()`
/// as soon as it detects the flag, so it can run Drop handlers
/// correctly before it calls `process::exit`.
pub(crate) fn request_auto_restart() {
    log::info!("Auto-restart requested: cleanup in event-loop");
    AUTO_RESTART_REQUESTED.store(true, Ordering::Relaxed);
}

/// True if an auto-restart is pending. The event loop does not reset
/// the flag - after cleanup `process::exit(0)` is called directly.
pub(crate) fn auto_restart_requested() -> bool {
    AUTO_RESTART_REQUESTED.load(Ordering::Relaxed)
}

/// Small "delete" button with a manually drawn cross (×).
/// Drawn geometrically via `Painter::line_segment` instead of
/// a Unicode glyph (`\u{2715}` / `\u{2716}` etc.) because egui's default
/// font does not render those characters (see memory `egui-font-tofu`).
///
/// Visually: a square at text-button height, two diagonal lines that
/// cross each other in the middle. On hover the color switches to
/// `visuals.widgets.hovered.fg_stroke.color` for visual feedback.
pub(crate) fn delete_button(ui: &mut egui::Ui) -> egui::Response {
    let size = ui.text_style_height(&egui::TextStyle::Button);
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(size, size),
        egui::Sense::click(),
    );
    let color = if response.hovered() {
        ui.visuals().widgets.hovered.fg_stroke.color
    } else {
        ui.visuals().text_color()
    };
    let stroke = egui::Stroke::new(1.5, color);
    let pad = size * 0.22;
    let painter = ui.painter();
    painter.line_segment(
        [
            egui::pos2(rect.left() + pad, rect.top() + pad),
            egui::pos2(rect.right() - pad, rect.bottom() - pad),
        ],
        stroke,
    );
    painter.line_segment(
        [
            egui::pos2(rect.right() - pad, rect.top() + pad),
            egui::pos2(rect.left() + pad, rect.bottom() - pad),
        ],
        stroke,
    );
    response
}

/// Run a blocking init function with a timeout.
/// Returns Err if the function hangs longer than the timeout.
pub(crate) fn with_timeout<T: Send + 'static>(
    timeout: Duration,
    f: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    rx.recv_timeout(timeout)
        .unwrap_or_else(|_| Err("Timeout: the COM port did not respond".to_string()))
}

#[cfg(test)]
mod amp_peak_tests {
    /// The RF2K-S and the SPE windows hold their forward power through `HeldPower`, the one rule of
    /// every screen (the desktop and the phone hold theirs there too): each its own forward power, on
    /// the clock of now, and no hold of its own.
    #[test]
    fn an_amplifier_window_holds_its_power_as_every_screen_does() {
        for (name, src, watts) in [("rf2k.rs", include_str!("rf2k.rs"), "status.forward_w"), ("spe.rs", include_str!("spe.rs"), "status.forward_power")] {
            let src = sdr_remote_core::source_text::production_code(src);
            assert_eq!(src.matches(&format!("let peak_power = held_power.take({watts}, std::time::Instant::now());")).count(), 1, "{name} takes its power here");
            assert_eq!(src.matches("held_power.take(").count(), 1, "{name}: once");
            assert_eq!(src.matches("held_power: &mut sdr_remote_core::held_power::HeldPower").count(), if name == "rf2k.rs" { 2 } else { 1 }, "{name}: kept by the app");
            for own in ["peak_time", "as_millis() > 1000", "Duration::from_secs("] {
                assert_eq!(src.matches(own).count(), 0, "{name} has no hold of its own ({own})");
            }
        }
        // Where the held power is drawn: the tick on each bar, the RF2K-S's scale and its number beside it.
        for (name, src, drawn) in [
            ("rf2k.rs", include_str!("rf2k.rs"), &["(max_fwd, fwd_divs): (f32, &[(f32, &str)]) = if peak_power > 1000 {", "} else if peak_power > 500 {", "} else if peak_power > 200 {", "let peak_frac = (peak_power as f32 / max_fwd).clamp(0.0, 1.0);", "Some(peak_frac), fwd_divs, max_fwd);", "let fwd_value = format!(\"({} W / {} W)\", status.forward_w, peak_power);"][..]),
            ("spe.rs", include_str!("spe.rs"), &["let peak_frac = (peak_power as f32 / max_w).clamp(0.0, 1.0);", "let peak_x = bar_rect.left() + bar_w * peak_frac;", "[egui::pos2(peak_x, bar_rect.top()), egui::pos2(peak_x, bar_rect.bottom())],"][..]),
        ] {
            let src = sdr_remote_core::source_text::production_code(src);
            for line in drawn {
                assert_eq!(src.matches(line).count(), 1, "{name} draws the held power: {line}");
            }
        }
        // And each window is given its own amplifier's.
        let squeeze = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
        let update = squeeze(&sdr_remote_core::source_text::production_code(include_str!("update.rs")));
        for (call, holder) in [
            ("render_spe_panel(ui, &spe_for_window, &status, &log_entries, &mut self.show_spe_log, &mut self.spe_held_power, drive_pct,", "&mut self.spe_held_power"),
            ("render_rf2k_panel(ui, &rf2k_for_window, &status, &mut self.rf2k_held_power,", "&mut self.rf2k_held_power"),
        ] {
            assert_eq!(update.matches(call).count(), 1, "{call}");
            assert_eq!(update.matches(holder).count(), 1, "{holder} goes to one window");
        }
        let app = sdr_remote_core::source_text::production_code(include_str!("mod.rs"));
        assert_eq!(app.matches("_held_power: sdr_remote_core::held_power::HeldPower,").count(), 2, "one for each amplifier");
    }
}
