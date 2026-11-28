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
