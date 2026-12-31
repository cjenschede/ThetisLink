// SPDX-License-Identifier: GPL-2.0-or-later
//! How text reads on the panels' tab, in their drawing and in its wizard: the one place for their
//! kinds of text, so that a heading, a question, an emphasis, an explanation and a note look the
//! same wherever one is. The rest of the client keeps to its own sizes.
//!
//! `strong` gives no heavier font in egui: it gives the theme's strong text colour, and a colour of
//! the text's own goes before it.

use egui::{Color32, RichText};

/// The size of a heading: above the body's, below the VFO's.
const HEADING_SIZE: f32 = 15.0;

/// A heading: what a part of the window is, or the wizard's title and step.
pub(in crate::ui) fn heading(text: impl Into<String>) -> RichText {
    RichText::new(text).strong().size(HEADING_SIZE)
}

/// What the wizard asks: bold, so that it is read before the choices under it.
pub(in crate::ui) fn question(text: impl Into<String>) -> RichText {
    RichText::new(text).strong()
}

/// What stands out in a line: what was chosen, or where it goes. In blue: on a dark theme the blue
/// of what is chosen elsewhere in the client, on a light one a darker blue, so that it reads on
/// both (at least 4.5:1 against the panel on the three fixed themes; an own palette is not checked).
pub(in crate::ui) fn emphasis(ui: &egui::Ui, text: impl Into<String>) -> RichText {
    let blue = if ui.visuals().dark_mode { crate::ui::theme::TL_SELECTED_FILL } else { EMPHASIS_BLUE_ON_LIGHT };
    RichText::new(text).color(blue)
}

/// The blue of an emphasis on a light theme: 4.79:1 against the light panel (grey 230).
const EMPHASIS_BLUE_ON_LIGHT: Color32 = Color32::from_rgb(20, 100, 180);

/// An explanation beside a choice: slanted and muted, read when wanted.
pub(in crate::ui) fn explain(text: impl Into<String>) -> RichText {
    RichText::new(text).italics().weak()
}

/// A note that asks for something or says why something did not happen: yellow.
pub(in crate::ui) fn note(text: impl Into<String>) -> RichText {
    RichText::new(text).color(Color32::YELLOW)
}

#[cfg(test)]
mod tests {
    /// The window and its wizard take their kinds of text from here: no colour, no slanted or muted
    /// text of their own, and the wizard's title, question and headings in their kinds. The tab,
    /// whose parts the window draws too, has no yellow and no slanted text of its own.
    #[test]
    fn the_window_s_kinds_of_text_come_from_one_place() {
        let window = sdr_remote_core::source_text::production_code(include_str!("window.rs"));
        let wizard = sdr_remote_core::source_text::production_code(include_str!("wizard.rs"));
        for (name, src) in [("window", &window), ("wizard", &wizard)] {
            for own in ["colored_label(", ".color(", ".italics()", ".weak()", ".strong()"] {
                assert!(!src.contains(own), "{name}: {own} of its own");
            }
        }
        let tab = sdr_remote_core::source_text::production_code(include_str!("../surface_screen.rs"));
        for own in ["YELLOW", ".color(", ".italics()"] {
            assert!(!tab.contains(own), "the tab: {own} of its own");
        }
        // The one colour of the tab's own: the red of a panel without its software mode.
        assert_eq!(tab.matches("colored_label(").count(), 1, "the tab: a colour of its own under another spelling");
        assert_eq!(tab.matches("ui.colored_label(Color32::RED, rust_i18n::t!(\"screen_surface_no_software_mode\").to_string());").count(), 1, "and that one is the red");
        assert_eq!(tab.matches("ui.label(look::note(").count(), 5, "the tab's notes");
        assert_eq!(wizard.matches("ui.label(super::look::heading(heading));").count(), 1, "the heading of the list of functions");
        assert_eq!(wizard.matches("ui.label(super::look::heading(format!(\"{} ({}/{})\", rust_i18n::t!(title)").count(), 1, "the wizard's title");
        assert_eq!(wizard.matches("ui.label(super::look::question(rust_i18n::t!(question)));").count(), 1, "its question");
        assert_eq!(wizard.matches("ui.label(super::look::note(note));").count(), 1, "its note");
        assert_eq!(window.matches("ui.label(super::look::note(&self.surface_learn_note));").count(), 1, "the window's note");
        assert_eq!(window.matches("super::look::heading(rust_i18n::t!(\"screen_window_functions\"))").count(), 1, "the list's heading");
        assert_eq!(wizard.matches("super::look::emphasis(").count(), 2, "what the wizard chose and where it goes");
        assert_eq!(wizard.matches("ui.label(super::look::emphasis(ui, format!(\"-> {}\", names.label(p.f.label()))));").count(), 1, "where a function goes");
        assert_eq!(wizard.matches("ui.label(super::look::emphasis(ui, rust_i18n::t!(\"screen_wizard_on_strip\")));").count(), 1, "on the strip");
    }

    /// What each kind of text looks like, here and only here: so that a note that is not yellow, a
    /// heading of the body's size or an emphasis that is not blue is seen.
    #[test]
    fn each_kind_of_text_has_its_look() {
        let look = sdr_remote_core::source_text::production_code(include_str!("look.rs"));
        let look = look.split_whitespace().collect::<Vec<_>>().join(" ");
        for (kind, body) in [
            ("heading", "fn heading(text: impl Into<String>) -> RichText { RichText::new(text).strong().size(HEADING_SIZE) }"),
            ("question", "fn question(text: impl Into<String>) -> RichText { RichText::new(text).strong() }"),
            ("emphasis", "fn emphasis(ui: &egui::Ui, text: impl Into<String>) -> RichText { let blue = if ui.visuals().dark_mode { crate::ui::theme::TL_SELECTED_FILL } else { EMPHASIS_BLUE_ON_LIGHT }; RichText::new(text).color(blue) }"),
            ("explain", "fn explain(text: impl Into<String>) -> RichText { RichText::new(text).italics().weak() }"),
            ("note", "fn note(text: impl Into<String>) -> RichText { RichText::new(text).color(Color32::YELLOW) }"),
        ] {
            assert_eq!(look.matches(body).count(), 1, "{kind}: {body}");
        }
        assert_eq!(look.matches("const HEADING_SIZE: f32 = 15.0;").count(), 1, "a heading above the body's size");
        assert_eq!(look.matches("const EMPHASIS_BLUE_ON_LIGHT: Color32 = Color32::from_rgb(20, 100, 180);").count(), 1, "an emphasis that reads on a light theme");
        assert_eq!(look.matches(" fn ").count(), 5, "five kinds and no other");
    }
}
