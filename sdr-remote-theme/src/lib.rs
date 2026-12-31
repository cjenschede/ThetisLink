// SPDX-License-Identifier: GPL-2.0-or-later

//! Shared UI theme for the ThetisLink egui applications (client, server and
//! the chat window both of them open).
//!
//! A theme sets the egui base visuals: panel and window fills, widget fills
//! and the default text colour. Everything that already reads from
//! `ui.visuals()` follows along automatically. Colours that are hardcoded per
//! call-site follow only once they are moved to the shared palette.
//!
//! This crate exists because client and server must be able to show the same
//! theme: `sdr-remote-logic` cannot host it, because that is the crate shared
//! with Android and it must not become dependent on egui.

use egui::Color32;

pub mod antenna;

/// Selectable UI theme. Classic reproduces the original light look.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ThemeVariant {
    Classic,
    Dark,
    Slate,
    Custom,
}

impl ThemeVariant {
    pub const ALL: [ThemeVariant; 4] = [
        ThemeVariant::Classic,
        ThemeVariant::Dark,
        ThemeVariant::Slate,
        ThemeVariant::Custom,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ThemeVariant::Classic => "Classic (light)",
            ThemeVariant::Dark => "Dark",
            ThemeVariant::Slate => "Slate",
            ThemeVariant::Custom => "Custom",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            ThemeVariant::Classic => "classic",
            ThemeVariant::Dark => "dark",
            ThemeVariant::Slate => "slate",
            ThemeVariant::Custom => "custom",
        }
    }

    pub fn from_str(s: &str) -> ThemeVariant {
        match s.trim().to_ascii_lowercase().as_str() {
            "dark" => ThemeVariant::Dark,
            "slate" => ThemeVariant::Slate,
            "custom" => ThemeVariant::Custom,
            _ => ThemeVariant::Classic,
        }
    }
}

/// User-editable base colours. Step-1 scope: the slots that fully drive the egui
/// base visuals (so a Custom theme applies everywhere that reads `ui.visuals()`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Palette {
    pub background: Color32,
    pub widget: Color32,
    pub text: Color32,
    /// Slider knob + rail colour. Drives `widgets.*.bg_fill`, which egui 0.29 uses for the
    /// slider handle/rail but NOT for buttons/combos (those use `weak_bg_fill`), so this
    /// tints sliders independently of the general widget colour.
    pub accent: Color32,
}

impl Palette {
    /// The "Slate" preset (blue-grey dark) - also the starting point for a fresh Custom.
    pub fn slate() -> Self {
        Self {
            background: Color32::from_rgb(28, 32, 42),
            widget: Color32::from_rgb(52, 60, 76),
            text: Color32::from_rgb(210, 216, 228),
            accent: Color32::from_rgb(86, 132, 204),
        }
    }

    /// Serialise to one conf value: `bg,widget,text,accent` (each `rrggbb`).
    pub fn to_config_string(self) -> String {
        let hex = |c: Color32| format!("{:02x}{:02x}{:02x}", c.r(), c.g(), c.b());
        format!(
            "{},{},{},{}",
            hex(self.background),
            hex(self.widget),
            hex(self.text),
            hex(self.accent)
        )
    }

    /// Parse `bg,widget,text[,accent]`; `None` on any malformed required field. A missing
    /// 4th field (older 3-colour configs) defaults accent to the widget colour.
    pub fn from_config_string(s: &str) -> Option<Self> {
        let mut it = s.split(',');
        let background = parse_hex_rgb(it.next()?)?;
        let widget = parse_hex_rgb(it.next()?)?;
        let text = parse_hex_rgb(it.next()?)?;
        let accent = it.next().and_then(parse_hex_rgb).unwrap_or(widget);
        Some(Self { background, widget, text, accent })
    }
}

fn parse_hex_rgb(s: &str) -> Option<Color32> {
    let s = s.trim();
    if s.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&s[0..2], 16).ok()?;
    let g = u8::from_str_radix(&s[2..4], 16).ok()?;
    let b = u8::from_str_radix(&s[4..6], 16).ok()?;
    Some(Color32::from_rgb(r, g, b))
}

/// Perceived-luminance test to pick the egui base (dark() vs light()) for a palette.
fn is_dark(c: Color32) -> bool {
    let l = 0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32;
    l < 128.0
}

/// Nudge every channel by `d` (clamped) - derives hovered/active widget states from the
/// single editable `widget` colour.
fn shade(c: Color32, d: i32) -> Color32 {
    let ch = |v: u8| (v as i32 + d).clamp(0, 255) as u8;
    Color32::from_rgb(ch(c.r()), ch(c.g()), ch(c.b()))
}

fn palette_visuals(p: &Palette) -> egui::Visuals {
    let mut v = if is_dark(p.background) {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    // Widget states brighten on a dark base, darken on a light one.
    let (hov, act) = if is_dark(p.background) { (16, 32) } else { (-18, -36) };
    v.panel_fill = p.background;
    v.window_fill = p.background;
    // weak_bg_fill -> buttons/combos (the general widget colour).
    v.widgets.inactive.weak_bg_fill = p.widget;
    v.widgets.hovered.weak_bg_fill = shade(p.widget, hov);
    v.widgets.active.weak_bg_fill = shade(p.widget, act);
    // bg_fill -> slider knob + rail (and other value widgets), tinted with the accent so
    // sliders can be coloured independently of buttons.
    v.widgets.inactive.bg_fill = p.accent;
    v.widgets.hovered.bg_fill = shade(p.accent, hov);
    v.widgets.active.bg_fill = shade(p.accent, act);
    v.override_text_color = Some(p.text);
    v
}

fn classic_visuals() -> egui::Visuals {
    let mut v = egui::Visuals::light();
    let grey = Color32::from_rgb(230, 230, 230);
    v.panel_fill = grey;
    v.window_fill = grey;
    v.widgets.inactive.bg_fill = Color32::from_rgb(210, 210, 215);
    v.widgets.inactive.weak_bg_fill = Color32::from_rgb(210, 210, 215);
    v.widgets.hovered.bg_fill = Color32::from_rgb(195, 195, 200);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(195, 195, 200);
    v.widgets.active.bg_fill = Color32::from_rgb(180, 180, 190);
    v.widgets.active.weak_bg_fill = Color32::from_rgb(180, 180, 190);
    v
}

fn dark_visuals() -> egui::Visuals {
    let mut v = egui::Visuals::dark();
    v.panel_fill = Color32::from_rgb(30, 32, 38);
    v.window_fill = Color32::from_rgb(26, 28, 34);
    v.widgets.inactive.bg_fill = Color32::from_rgb(48, 51, 59);
    v.widgets.inactive.weak_bg_fill = Color32::from_rgb(44, 47, 55);
    v.widgets.hovered.bg_fill = Color32::from_rgb(60, 64, 74);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(56, 60, 70);
    v.widgets.active.bg_fill = Color32::from_rgb(74, 80, 92);
    v.widgets.active.weak_bg_fill = Color32::from_rgb(70, 76, 88);
    v
}

/// Apply the egui base visuals for `variant`. Called once per frame (cheap). Classic is
/// byte-for-byte the original light scheme; Dark + Slate are curated presets; Custom is
/// built from the user's editable `custom` palette.
pub fn apply_visuals(ctx: &egui::Context, variant: ThemeVariant, custom: &Palette) {
    let v = match variant {
        ThemeVariant::Classic => classic_visuals(),
        ThemeVariant::Dark => dark_visuals(),
        ThemeVariant::Slate => palette_visuals(&Palette::slate()),
        ThemeVariant::Custom => palette_visuals(custom),
    };
    ctx.set_visuals(v);
}

/// The one line of the client, the server and the chat: above and below a
/// settings group, and in place of every `ui.separator()` (2026-10-15;
/// `every_line_is_the_rule` keeps `ui.separator()` out). egui's own separator
/// (one thin pixel in the faint border colour, a few pixels of room) was hard
/// to see and sat close to the text: this one is drawn in
/// the theme's weak text colour, so it follows all four themes, a little
/// heavier, with more room on both sides.
///
/// In a row it is the upright line egui would draw there, with egui's width,
/// so a row of buttons does not get wider - only the stroke is this one's.
/// The panels at the edges of a window do not draw egui's border line
/// (`show_separator_line(false)`); where their edge needs a line, it is this
/// one, so there is one kind of line.
///
/// A little see-through: the lines are there to find the
/// groups, and when they are too present you see lines and have to look for
/// what is between them.
pub fn rule(ui: &mut egui::Ui) {
    const ROOM: f32 = 6.0;
    let stroke = rule_stroke(ui);
    if ui.layout().main_dir().is_horizontal() {
        ui.scope(|ui| {
            ui.visuals_mut().widgets.noninteractive.bg_stroke = stroke;
            ui.add(egui::Separator::default());
        });
        return;
    }
    // A line directly under a line is one line: the line under a fold and a
    // `rule` the caller draws after it do not show as two.
    if rule_just_above(ui) {
        return;
    }
    // A window that sizes itself to its content measures it first; a line
    // that takes the full width then would set that width.
    // egui's own line takes none in that pass.
    let width = if ui.is_sizing_pass() { 0.0 } else { ui.available_width() };
    ui.add_space(ROOM);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, stroke.width), egui::Sense::hover());
    ui.painter().hline(rect.x_range(), rect.center().y, stroke);
    ui.add_space(ROOM);
    note_rule_end(ui);
}

/// Where the last `rule` in this `Ui` ended, in this pass: a fold right
/// under it takes it as its line above instead of drawing a second. The
/// cursor, not `min_rect`: in the `Ui` of a `CentralPanel` or a `SidePanel`
/// itself `min_rect` does not grow, and every line after the first was taken
/// for one directly under a line (measured).
fn note_rule_end(ui: &egui::Ui) {
    let at = (ui.ctx().cumulative_pass_nr(), ui.cursor().top());
    ui.ctx().data_mut(|d| d.insert_temp(rule_end_id(ui), at));
}

/// Nothing was placed in this `Ui` since its last `rule`, in this pass. Only
/// within one `Ui`: a line in a child `Ui` does not count for its parent.
fn rule_just_above(ui: &egui::Ui) -> bool {
    let at: Option<(u64, f32)> = ui.ctx().data(|d| d.get_temp(rule_end_id(ui)));
    at.is_some_and(|(pass, top)| pass == ui.ctx().cumulative_pass_nr() && (top - ui.cursor().top()).abs() < 0.5)
}

fn rule_end_id(ui: &egui::Ui) -> egui::Id {
    ui.id().with("tl_rule_end")
}

/// A fold: the one arrow of the client, the server and the chat, always between
/// two lines (2026-11-27). The line above is drawn unless a `rule` (or the line
/// under another fold) is directly above it, so two folds in a row share one
/// line; the line below is under the last thing that belongs to it: under the
/// arrow when closed, under the body when open. Returns whether the arrow was
/// clicked; the caller keeps the state and turns it over.
///
/// This is the only way to draw an arrow that folds something open: the arrow
/// itself is private, and `every_fold_is_between_two_lines` keeps egui's own
/// folding headers and a second arrow out of the screens.
pub fn fold(
    ui: &mut egui::Ui,
    open: bool,
    title: impl Into<egui::WidgetText>,
    body: impl FnOnce(&mut egui::Ui),
) -> bool {
    fold_with(ui, open, title, |_| (), body).0
}

/// `fold` with something on the right of the arrow's row, such as a button
/// that belongs to the group. Right-to-left keeps it at the right edge on any
/// width; what it returns comes back next to the click.
pub fn fold_with<R>(
    ui: &mut egui::Ui,
    open: bool,
    title: impl Into<egui::WidgetText>,
    header_right: impl FnOnce(&mut egui::Ui) -> R,
    body: impl FnOnce(&mut egui::Ui),
) -> (bool, R) {
    if !rule_just_above(ui) {
        rule(ui);
    }
    let (clicked, right) = ui
        .horizontal(|ui| {
            let clicked = arrow(ui, open, title).clicked();
            (clicked, ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), header_right).inner)
        })
        .inner;
    if open {
        body(ui);
    }
    rule(ui);
    (clicked, right)
}

/// The arrow and its title, drawn by hand (egui's default font has no
/// filled triangles): pointing right when closed, down when open, the title
/// always to its right. On hover both take the theme's hover colour and the
/// arrow grows a third, so it is seen to be clickable.
fn arrow(ui: &mut egui::Ui, open: bool, label: impl Into<egui::WidgetText>) -> egui::Response {
    let text: egui::WidgetText = label.into();
    let size = ui.text_style_height(&egui::TextStyle::Button);
    let spacing = ui.spacing().item_spacing.x;
    let galley = text.into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Button);
    let row = egui::vec2(size + spacing + galley.size().x, size.max(galley.size().y));
    let (rect, response) = ui.allocate_exact_size(row, egui::Sense::click());
    let color = if response.hovered() {
        ui.visuals().widgets.hovered.fg_stroke.color
    } else {
        ui.visuals().text_color()
    };
    let c = egui::pos2(rect.left() + size / 2.0, rect.center().y);
    let r = size * 0.28 * if response.hovered() { 1.35 } else { 1.0 };
    let points = if open {
        vec![
            egui::pos2(c.x - r * 0.7, c.y - r * 0.5),
            egui::pos2(c.x + r * 0.7, c.y - r * 0.5),
            egui::pos2(c.x, c.y + r),
        ]
    } else {
        vec![
            egui::pos2(c.x - r * 0.5, c.y - r * 0.7),
            egui::pos2(c.x - r * 0.5, c.y + r * 0.7),
            egui::pos2(c.x + r, c.y),
        ]
    };
    ui.painter().add(egui::Shape::convex_polygon(points, color, egui::Stroke::NONE));
    let at = egui::pos2(rect.left() + size + spacing, rect.center().y - galley.size().y / 2.0);
    ui.painter().galley(at, galley, color);
    response
}

/// The stroke of the one line: the theme's weak text colour, a little heavier
/// than egui's own and a little see-through. `rule` draws with it, and so does
/// the edge of a `group` - one kind of line.
fn rule_stroke(ui: &egui::Ui) -> egui::Stroke {
    const STROKE: f32 = 1.5;
    // 0.75 in build 201, 0.5 to try.
    const RULE_OPACITY: f32 = 0.5;
    egui::Stroke::new(STROKE, ui.visuals().weak_text_color().gamma_multiply(RULE_OPACITY))
}

/// A box around a group of controls - a tuner, a board, RX1 - with its edge
/// in the stroke of `rule`, in place of egui's own thin grey one
/// (2026-10-15). Spacing and corners are
/// egui's group's, so nothing moves. `every_line_is_the_rule` keeps
/// `Frame::group` and `ui.group` out of the screens.
pub fn group(ui: &egui::Ui) -> egui::Frame {
    egui::Frame::group(ui.style()).stroke(rule_stroke(ui))
}

/// The ground of a window that is not the main one, in the theme's panel
/// colour, under its panels. eframe wipes such a window (an immediate
/// viewport) with black, not with `App::clear_color`, and with the panels' own
/// border lines off (build 201) that showed as a thin black line in the seam
/// above a Yaesu window's PTT bar. egui's panels paint in
/// this same background layer, after this. The client's pop-outs call it before
/// their content, and the chat calls it first in `render_body`, so its window
/// from the server gets it too. A main window gets the same
/// colour from `clear_color`; that one also covers the moment of a resize.
pub fn paint_window_ground(ctx: &egui::Context) {
    let fill = ctx.style().visuals.panel_fill;
    ctx.layer_painter(egui::LayerId::background()).rect_filled(ctx.screen_rect(), 0.0, fill);
}

/// One colour of the custom theme, picked without see-through: the saved
/// settings keep red, green and blue only, so a colour with alpha came back
/// darker after a restart, and a see-through ground showed the seams as dark
/// lines. Client and server both pick with this one button.
pub fn colour_button(ui: &mut egui::Ui, colour: &mut Color32) -> egui::Response {
    let mut rgb = [colour.r(), colour.g(), colour.b()];
    let response = ui.color_edit_button_srgb(&mut rgb);
    if response.changed() {
        *colour = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
    }
    response
}

#[cfg(test)]
mod rule_tests {
    use std::path::{Path, PathBuf};

    fn sources(krate: &str) -> Vec<PathBuf> {
        fn walk(dir: &Path, files: &mut Vec<PathBuf>) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    walk(&path, files);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    files.push(path);
                }
            }
        }
        let mut files = Vec::new();
        walk(&Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(krate).join("src"), &mut files);
        files
    }

    /// Every line in the client, the server and the chat is `rule`
    /// (2026-10-15), and no
    /// panel draws egui's own border line next to it. Read from disk rather
    /// than a hand-written list of files, so a new screen is seen too; the
    /// count of files read per crate keeps the walk honest.
    #[test]
    fn every_line_is_the_rule() {
        let crates = [
            ("sdr-remote-client", 40),
            ("sdr-remote-server", 40),
            ("sdr-remote-chat", 3),
            ("sdr-remote-theme", 1),
            // Draws in the windows of the client and the server too.
            ("sdr-remote-layout", 1),
        ];
        let thin = [concat!(".separator", "()"), concat!("Separator::", "default()")];
        let allowed = concat!("ui.add(egui::Separator", "::default());");
        let panels = [concat!("TopBottomPanel", "::"), concat!("SidePanel", "::")];
        // egui's own box with its thin grey edge (build 211), on any name for
        // the `Ui` and any closure - `cols[0].group(|ui| ...)`, `ui.group(move |ui|...
        // )`.
        let boxes = [concat!("Frame::", "group("), concat!(".group", "(")];
        let box_allowed = concat!("egui::Frame::", "group(ui.style()).stroke(rule_stroke(ui))");
        let mut box_seen = 0;
        let colour = concat!("color_edit", "_button");
        let mut allowed_seen = 0;
        let mut panels_seen = 0;
        let mut colour_seen = 0;
        for (krate, at_least) in crates {
            let files = sources(krate);
            assert!(files.len() >= at_least, "{krate}: only {} source files found", files.len());
            for file in &files {
                let text = std::fs::read_to_string(file).unwrap();
                for line in text.lines() {
                    if line.trim_start().starts_with("//") {
                        continue;
                    }
                    for pattern in thin {
                        if line.contains(pattern) {
                            if krate == "sdr-remote-theme" && line.trim() == allowed {
                                allowed_seen += 1;
                                continue;
                            }
                            panic!("{}: `{}` draws egui's own thin line; use `rule`", file.display(), line.trim());
                        }
                    }
                    if boxes.iter().any(|b| line.contains(b)) {
                        if krate == "sdr-remote-theme" && line.trim() == box_allowed {
                            box_seen += 1;
                        } else {
                            panic!("{}: `{}` draws egui's own box edge; use `group`", file.display(), line.trim());
                        }
                    }
                    if line.contains(colour) {
                        // One colour button, without alpha: a
                        // second one could pick a see-through ground again.
                        assert_eq!(krate, "sdr-remote-theme", "{}: `{}` picks a colour itself; use `colour_button`", file.display(), line.trim());
                        colour_seen += 1;
                    }
                    if panels.iter().any(|p| line.contains(p)) {
                        panels_seen += 1;
                        assert!(
                            line.contains(".show_separator_line(false)"),
                            "{}: `{}` draws egui's own border line; turn it off and use `rule` where the edge needs one",
                            file.display(),
                            line.trim()
                        );
                    }
                }
            }
        }
        // The one line inside `rule` itself, and not a second copy of it
        // elsewhere in this file.
        assert_eq!(allowed_seen, 1, "egui's own line is drawn outside `rule`");
        // Five panels in the client, three in the chat: the check above ran.
        assert!(panels_seen >= 8, "only {panels_seen} panels found");
        assert_eq!(colour_seen, 1, "the colour button inside `colour_button`");
        assert_eq!(box_seen, 1, "egui's box inside `group`");
    }

    /// Every arrow that folds something open is between two lines
    /// (2026-11-27): on the desktop and the server it is `fold`, the one place
    /// that draws the arrow, and it draws the lines; in the app it is `Fold` in
    /// `Fold.kt`, which draws them there. Read from disk, so a new screen is
    /// seen too: no egui folding header, no arrow glyph and no hand-drawn
    /// triangle anywhere else, and in the app no arrow glyph outside `Fold.kt`
    /// but the two drop-down buttons, which fold nothing open.
    #[test]
    fn every_fold_is_between_two_lines() {
        // Built from parts, so this test's own lines do not hold them.
        // The triangles and chevrons a person would type as an arrow.
        let codes: Vec<u32> = (0x25B2..=0x25BF).chain([0x25C2, 0x25C3, 0x25C4, 0x25C5, 0x2303, 0x2304, 0x276E, 0x276F]).collect();
        let glyphs: Vec<char> = codes.iter().map(|&c| char::from_u32(c).unwrap()).collect();
        let escapes: Vec<String> = codes.iter().map(|c| format!("{}u{{{:X}}}", '\\', c)).collect();
        let kt_escapes: Vec<String> = codes.iter().map(|c| format!("{}u{:X}", '\\', c)).collect();
        // egui's own folding heads, under every name, and a hand-drawn triangle.
        let forbidden = [
            concat!("Collapsing", "Header"), concat!(".collap", "sing("), concat!("Collapsing", "State"),
            concat!("collapsing", "_header"), concat!("paint_default", "_icon"), concat!("convex_", "polygon("),
        ];
        // The app's icons that draw an arrow without a glyph.
        let icons = [
            concat!("Expand", "More"), concat!("Expand", "Less"), concat!("KeyboardArrow", "Down"),
            concat!("KeyboardArrow", "Up"), concat!("KeyboardArrow", "Right"), concat!("ArrowDrop", "Down"),
            concat!("ArrowDrop", "Up"), concat!("Chevron", "Right"),
        ];
        let the_arrow = concat!("ui.painter().add(egui::Shape::convex_", "polygon(points, color, egui::Stroke::NONE));");
        let mut arrow_drawn = 0;
        for krate in ["sdr-remote-client", "sdr-remote-server", "sdr-remote-chat", "sdr-remote-theme", "sdr-remote-layout"] {
            for file in sources(krate) {
                let text = std::fs::read_to_string(&file).unwrap();
                for line in text.lines() {
                    let code = line.trim_start();
                    if code.starts_with("//") {
                        continue;
                    }
                    if krate == "sdr-remote-theme" && code == the_arrow {
                        arrow_drawn += 1;
                        continue;
                    }
                    let hit = forbidden.iter().any(|f| line.contains(f))
                        || escapes.iter().any(|e| line.contains(e.as_str()))
                        || line.chars().any(|c| glyphs.contains(&c));
                    assert!(!hit, "{}: `{}` folds or draws an arrow itself; use `fold` (sdr_remote_theme), which puts it between two lines", file.display(), code);
                }
            }
        }
        assert_eq!(arrow_drawn, 1, "the arrow is drawn once, in `arrow`");
        let theme = include_str!("lib.rs");
        assert_eq!(theme.matches(concat!("let clicked = arrow", "(ui, open, title).clicked();")).count(), 1, "only `fold_with` draws the arrow");
        assert_eq!(theme.matches(concat!("    if !rule_just_above(ui) {\n        rule(ui);\n    }\n    let (clicked, right) = ui")).count(), 1, "the line above");
        assert_eq!(theme.matches(concat!("    if open {\n        body(ui);\n    }\n    rule(ui);\n    (clicked, right)")).count(), 1, "the line below");

        // The app: Kotlin, read as text from the Android tree.
        fn walk_kt(dir: &Path, out: &mut Vec<PathBuf>) {
            for e in std::fs::read_dir(dir).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk_kt(&p, out);
                } else if p.extension().is_some_and(|x| x == "kt") {
                    out.push(p);
                }
            }
        }
        let mut kt = Vec::new();
        walk_kt(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../sdr-remote-android/android/app/src/main/java/com/sdrremote"), &mut kt);
        assert!(kt.len() >= 20, "only {} Kotlin files found", kt.len());
        // The four step buttons of a band and a memory channel: a glyph, and
        // nothing folds open.
        let up = char::from_u32(0x25B2).unwrap();
        let down = char::from_u32(0x25BC).unwrap();
        let not_folds: Vec<String> = ["Band", "Mem"].iter().flat_map(|b| [format!("Text(\"{b}{up}\", fontSize = 11.sp)"), format!("Text(\"{b}{down}\", fontSize = 11.sp)")]).collect();
        let mut fold_seen = 0;
        for file in &kt {
            let text = std::fs::read_to_string(file).unwrap();
            let in_fold = file.file_name().is_some_and(|n| n == "Fold.kt");
            for line in text.lines() {
                let code = line.trim_start();
                if code.starts_with("//") || code.starts_with('*') || code.starts_with("/**") {
                    continue;
                }
                let hit = line.chars().any(|c| glyphs.contains(&c)) || kt_escapes.iter().any(|e| line.contains(e.as_str()))
                    || icons.iter().any(|i| line.contains(i));
                if !hit {
                    continue;
                }
                if in_fold {
                    fold_seen += 1;
                    continue;
                }
                assert!(not_folds.iter().any(|n| line.contains(n.as_str())), "{}: `{}` draws an arrow itself; use `Fold`, which puts it between two lines", file.display(), code);
            }
            if in_fold {
                assert_eq!(text.matches("HorizontalDivider(").count(), 2, "Fold draws the line above and the line below");
                assert_eq!(text.matches("        if (expanded) body()\n        HorizontalDivider(").count(), 1, "the line below is under the body");
            }
        }
        assert_eq!(fold_seen, 1, "Fold.kt draws the arrow, once");

        // The translations: a title with an arrow glyph comes from there, not
        // from the code. The play button's triangle is not a fold.
        let play = ["screen_play_icon"];
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        for yml in ["sdr-remote-client/locales/app.yml", "sdr-remote-server/locales/app.yml"] {
            let text = std::fs::read_to_string(root.join(yml)).unwrap();
            let mut key = String::new();
            for line in text.lines() {
                if !line.starts_with(' ') && line.ends_with(':') {
                    key = line.trim_end_matches(':').to_string();
                } else if line.chars().any(|c| glyphs.contains(&c)) {
                    assert!(play.contains(&key.as_str()), "{yml}: `{key}` has an arrow glyph; a fold is `fold`, its title plain text");
                }
            }
        }
        for dir in ["values", "values-nl", "values-de", "values-fr"] {
            let text = std::fs::read_to_string(root.join("sdr-remote-android/android/app/src/main/res").join(dir).join("strings.xml")).unwrap();
            for line in text.lines() {
                assert!(!line.chars().any(|c| glyphs.contains(&c)), "{dir}/strings.xml: `{}` has an arrow glyph; a fold is `Fold`, its title plain text", line.trim());
            }
        }
    }

    /// The lines as egui draws them: one pass without a
    /// window, the lines in the stroke of `rule` counted. A fold closed and
    /// open, two in a row, a `rule` before and after one, something between,
    /// and three `rule`s in the `Ui` of a panel itself, where `min_rect` does
    /// not grow and two lines once went missing.
    #[test]
    fn the_lines_are_drawn_as_promised() {
        use super::{fold, rule, rule_stroke};
        fn count(build: impl Fn(&mut egui::Ui)) -> usize {
            let ctx = egui::Context::default();
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 900.0))),
                ..Default::default()
            };
            let mut stroke = None;
            let out = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    stroke = Some(rule_stroke(ui));
                    build(ui);
                });
            });
            let stroke = stroke.unwrap();
            out.shapes.iter().filter(|c| matches!(&c.shape, egui::Shape::LineSegment { points, stroke: s }
                if (points[0].y - points[1].y).abs() < 0.01 && s.width == stroke.width && s.color == egui::epaint::ColorMode::Solid(stroke.color))).count()
        }
        let label = |ui: &mut egui::Ui| { ui.label("text"); };
        assert_eq!(count(|ui| { fold(ui, false, "a", |_| {}); }), 2, "a fold closed");
        assert_eq!(count(|ui| { fold(ui, true, "a", label); }), 2, "a fold open");
        assert_eq!(count(|ui| { fold(ui, false, "a", |_| {}); fold(ui, false, "b", |_| {}); }), 3, "two in a row share one");
        assert_eq!(count(|ui| { rule(ui); fold(ui, false, "a", |_| {}); }), 2, "a rule is its line above");
        assert_eq!(count(|ui| { fold(ui, false, "a", |_| {}); rule(ui); }), 2, "a rule under it draws nothing");
        assert_eq!(count(|ui| { rule(ui); label(ui); fold(ui, false, "a", |_| {}); }), 3, "something between");
        assert_eq!(count(|ui| { rule(ui); label(ui); rule(ui); label(ui); rule(ui); }), 3, "three rules in a panel's own Ui");
        assert_eq!(count(|ui| { ui.vertical(|ui| { rule(ui); label(ui); rule(ui); }); }), 2, "and in a child Ui");
    }

    /// "Thetis" on a screen means Thetis (2026-11-27): where it names the radio
    /// software of the moment, the screen says `radio_software::name` ("hpsdr"
    /// with hpsdr-rs), and the word stays only where only Thetis is meant (start
    /// it, its path, its TX filter, its multimeter, its side of the Smart mode)
    /// or in the credits. Every text of the desktop, the server and the app is
    /// read from disk: a translation (the client, the server, the chat), a fixed
    /// label in the screens' code, or a string of the app; the connection
    /// notices in `sdr-remote-logic/src/i18n.rs` are read and listed whole,
    /// with their reason. A new one with the word fails here until it is sorted
    /// into this list or made to follow the name.
    #[test]
    fn every_thetis_on_a_screen_means_thetis() {
        let word = concat!("The", "tis");
        let named = |t: &str| t.replace(concat!("The", "tisLink"), "").contains(word);
        // Only Thetis: what the screen says is about Thetis itself.
        let keys = [
            "screen_thetis_autostart", "screen_thetis_autostart_hover", "screen_tx_filter_unavailable",
            "screen_smart_thetis_side", "srv_thetis_path", "srv_tci_addr",
            // The credits and what ThetisLink is for.
            "main_about_tagline", "srv_about_tagline",
        ];
        let strings = ["settings_smeter_hint", "radio_thetis_autostart", "main_about_subtitle"];
        // Fixed texts in code, whole: the credits of the about screens.
        let lines = [
            concat!("ui.label(\"Richie (ramdor): ", "The", "tis SDR development, TCI protocol extensions\");"),
            concat!("ui.label(\"TCI: Expert Electronics / ", "The", "tis\");"),
            concat!("(\"Any radio ", "The", "tis drives\", \"TCI (via ", "The", "tis)\"),"),
            concat!("ui.label(\"Based on the ", "The", "tis SDR lineage (see ATTRIBUTION.md)\");"),
            concat!("(\"Any radio ", "The", "tis drives: Apache Labs ANAN, Hermes-Lite 2, Red Pitaya\", \"TCI (via ", "The", "tis)\"),"),
            concat!("Text(\"Richie (ramdor): ", "The", "tis SDR, TCI extensions\", fontSize = 12.sp)"),
            concat!("Text(\"TCI: Expert Electronics / ", "The", "tis\", fontSize = 11.sp)"),
            concat!("\"Any radio ", "The", "tis drives\" to \"TCI\","),
            concat!("Text(\"Based on the ", "The", "tis SDR lineage (see ATTRIBUTION.md)\", fontSize = 11.sp)"),
            // The app's name before the bridge has said one: the default of the
            // engine (no hpsdr-rs seen) is Thetis.
            concat!("val radioSoftwareName: String = \"", "The", "tis\","),
            concat!("radioSoftwareName: String = \"", "The", "tis\","),
            // A log line of the app, the call on the line above it.
            concat!("\"Startup settings -> engine: rx volume $rx, ", "The", "tis volume $local, tx gain $tx, TX AGC $agc\""),
        ];
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut wrong = Vec::new();
        // The translations: a key whose text in any language names it.
        for yml in ["sdr-remote-client/locales/app.yml", "sdr-remote-server/locales/app.yml", "sdr-remote-chat/locales/app.yml"] {
            let text = std::fs::read_to_string(root.join(yml)).unwrap();
            let mut key = String::new();
            for line in text.lines() {
                if !line.starts_with(' ') && line.ends_with(':') {
                    key = line.trim_end_matches(':').to_string();
                } else if line.starts_with("  ") && named(line) && !keys.contains(&key.as_str()) && !wrong.contains(&key) {
                    wrong.push(key.clone());
                }
            }
        }
        // The app's strings, in every language.
        for dir in ["values", "values-nl", "values-de", "values-fr"] {
            let text = std::fs::read_to_string(root.join("sdr-remote-android/android/app/src/main/res").join(dir).join("strings.xml")).unwrap();
            for line in text.lines().filter(|l| named(l)) {
                let name = line.split("name=\"").nth(1).and_then(|r| r.split('"').next()).unwrap_or(line).to_string();
                if !strings.contains(&name.as_str()) && !wrong.contains(&name) {
                    wrong.push(name);
                }
            }
        }
        // Fixed texts in the screens' code: a quoted text with the word, outside
        // comments, logs and tests.
        let mut files: Vec<PathBuf> = Vec::new();
        for krate in ["sdr-remote-client", "sdr-remote-server"] {
            files.extend(sources(krate).into_iter().filter(|f| f.components().any(|c| c.as_os_str() == "ui")));
        }
        fn walk_kt(dir: &Path, out: &mut Vec<PathBuf>) {
            for e in std::fs::read_dir(dir).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk_kt(&p, out);
                } else if p.extension().is_some_and(|x| x == "kt") && !p.to_string_lossy().contains("uniffi") {
                    out.push(p);
                }
            }
        }
        walk_kt(&root.join("sdr-remote-android/android/app/src/main/java/com/sdrremote"), &mut files);
        // The connection notices of both clients. They name Thetis whole: they
        // are written when the server's TCI link is down, so the client cannot
        // know which software it is, and most of them are about the Thetis
        // program itself (start it, Setup, Network, TCI). Read, and counted, so
        // the file is not silently left out.
        let notices = root.join("sdr-remote-logic/src/i18n.rs");
        let notices_text = std::fs::read_to_string(&notices).unwrap();
        assert!(notices_text.matches(word).count() >= 10, "the connection notices name Thetis");
        for file in &files {
            let text = std::fs::read_to_string(file).unwrap();
            let code = text.split("#[cfg(test)]").next().unwrap_or(&text);
            for line in code.lines() {
                let t = line.trim();
                if t.starts_with("//") || t.starts_with('*') || t.starts_with("/*") {
                    continue;
                }
                let quoted = t.split('"').skip(1).step_by(2).any(|q| named(q));
                let logged = ["info!(", "warn!(", "debug!(", "error!(", "Log.", "log::", "format!(\"[", "dev_info!("].iter().any(|l| t.contains(l));
                if quoted && !logged && !lines.contains(&t) {
                    wrong.push(format!("{}: {}", file.display(), t));
                }
            }
        }
        assert!(wrong.is_empty(), "these name the radio software as Thetis; use radio_software::name, or put them in this list with a reason:\n{}", wrong.join("\n"));
    }

    /// The chat paints its window's ground before anything else, so the window
    /// the server opens for it has no black seams between its panels (once
    /// the client's pop-outs painted it, the server's chat window did not).
    #[test]
    fn the_chat_paints_its_ground_first() {
        let panel = include_str!("../../sdr-remote-chat/src/panel.rs");
        let start = panel.find("pub fn render_body(").expect("render_body");
        let body = &panel[panel[start..].find('{').unwrap() + start + 1..];
        let first = body.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with("//")).unwrap();
        assert_eq!(first, "sdr_remote_theme::paint_window_ground(ctx);");
    }
}
