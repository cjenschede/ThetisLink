// SPDX-License-Identifier: GPL-2.0-or-later

//! An Amplitec antenna as client and server show it: which port has it, and its button. One
//! rule and one button for both; the app has the same rule in Kotlin
//! (`ExternalDevicesScreen.kt`), a second language and so a copy on purpose.

use egui::Color32;
pub use sdr_remote_surface::antenna::{antenna_state, AntennaState};

/// Two-line antenna button:
///   - top line: `Ant<N>` (position id, small/muted)
///   - bottom line: optional alias (larger, prominent)
///
/// Operator choice: the alias text gets the visual primacy because that
/// is the functional name; the position number only serves as an
/// identifier in a row of 6 buttons.
///
/// Button fill: blue for `Active`, muted grey for `Blocked`,
/// default for `Inactive`. On hover: lighter fill for visual
/// feedback. The `max_width` cap
/// ensures a row of 6 buttons scales with the window width:
/// never larger than natural, but smaller is allowed.
pub fn antenna_button(
    ui: &mut egui::Ui,
    enabled: bool,
    pos: u8,
    alias: &str,
    state: AntennaState,
    max_width: f32,
) -> egui::Response {
    use egui::{vec2, Align2, FontId, Sense, Stroke};

    let pos_text = format!("Ant{}", pos);
    let alias_text = alias.trim();

    // Font resolution: top line (position id) is the small
    // identifier, bottom line (alias) is the prominently readable
    // functional name. Operator choice: alias text thus gets the
    // visual primacy.
    let style = ui.style().clone();
    let pos_font: FontId = egui::TextStyle::Small.resolve(&style);
    let alias_font: FontId = egui::TextStyle::Button.resolve(&style);

    // Layout galleys to compute the button size
    let pos_galley = ui.painter().layout_no_wrap(
        pos_text.clone(),
        pos_font.clone(),
        Color32::PLACEHOLDER,
    );
    let alias_galley = ui.painter().layout_no_wrap(
        alias_text.to_string(),
        alias_font.clone(),
        Color32::PLACEHOLDER,
    );

    let pad_x = 10.0_f32;
    let pad_y = 4.0_f32;
    let gap = 1.0_f32;
    // Natural width based on the wider text line. Gets clamped
    // by `max_width` so that 6 buttons in a row scale with
    // the window width - never larger than natural, but smaller is allowed.
    let natural_w = pos_galley.size().x.max(alias_galley.size().x) + pad_x * 2.0;
    let width = natural_w.min(max_width).max(24.0);
    let height = pos_galley.size().y + alias_galley.size().y + pad_y * 2.0 + gap;

    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), sense);

    // Fill color per state, with hover bump
    let visuals = ui.visuals();
    let (mut fill, stroke_color) = match state {
        AntennaState::Active => (Color32::from_rgb(100, 160, 230), visuals.widgets.active.fg_stroke.color),
        AntennaState::Blocked => (
            Color32::from_rgb(180, 180, 180),
            visuals.widgets.inactive.fg_stroke.color,
        ),
        AntennaState::Inactive => (
            visuals.widgets.inactive.bg_fill,
            visuals.widgets.inactive.fg_stroke.color,
        ),
    };
    if enabled && response.hovered() {
        // Hover bump: lighten slightly relative to base fill.
        fill = fill.linear_multiply(1.15);
    }

    let painter = ui.painter();
    painter.rect_filled(rect, 4.0, fill);
    painter.rect_stroke(rect, 4.0, Stroke::new(1.0, stroke_color));

    // Text color per line: position number always high-contrast,
    // alias slightly more muted. For Active (blue background) white so
    // the text stays readable.
    let (pos_color, alias_color) = match state {
        AntennaState::Active => (Color32::WHITE, Color32::from_rgb(220, 230, 245)),
        AntennaState::Blocked => (Color32::from_rgb(120, 120, 120), Color32::from_rgb(160, 160, 160)),
        AntennaState::Inactive => (Color32::from_rgb(20, 20, 30), Color32::from_rgb(90, 90, 100)),
    };

    // Render top line and bottom line centered
    let center_x = rect.center().x;
    let top_y = rect.top() + pad_y + pos_galley.size().y * 0.5;
    let bottom_y = rect.bottom() - pad_y - alias_galley.size().y * 0.5;
    painter.text(
        egui::pos2(center_x, top_y),
        Align2::CENTER_CENTER,
        &pos_text,
        pos_font,
        pos_color,
    );
    if !alias_text.is_empty() {
        painter.text(
            egui::pos2(center_x, bottom_y),
            Align2::CENTER_CENTER,
            alias_text,
            alias_font,
            alias_color,
        );
    }

    response
}

#[cfg(test)]
mod tests {
    use super::{antenna_state, AntennaState::*};

    /// An antenna is the port's own, the other port's or free; with both on one it is the
    /// port's own, and a position not known blocks nothing.
    #[test]
    fn an_antenna_is_own_blocked_or_free() {
        let a: Vec<_> = (1..=6).map(|p| antenna_state(p, 2, 5)).collect();
        assert_eq!(a, [Inactive, Active, Inactive, Inactive, Blocked, Inactive]);
        let b: Vec<_> = (1..=6).map(|p| antenna_state(p, 5, 2)).collect();
        assert_eq!(b, [Inactive, Blocked, Inactive, Inactive, Active, Inactive], "the other port, mirrored");
        assert_eq!(antenna_state(3, 3, 3), Active, "both on one");
        assert_eq!(antenna_state(3, 0, 0), Inactive, "nothing known");
        assert_eq!(antenna_state(0, 1, 0), Inactive, "not a position");
    }
}
