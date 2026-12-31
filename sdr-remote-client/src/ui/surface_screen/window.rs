// SPDX-License-Identifier: GPL-2.0-or-later
//! The drawing of the panels, in a window of its own: the modules of the shown panel with their
//! controls where they stand on it (`panel_layout`), each screen with what it shows now, and the
//! functions to drag onto them. A drop goes the way learning goes (`surface_drop`). A module of the
//! MasterHub's base lies where it lies on it, turned as it is (`panel_base`); any other module of a
//! panel of more than one is dragged to where it stands, and kept there as its `spot` line.

use std::cell::OnceCell;
use std::collections::HashMap;
use std::time::{Duration, Instant};

use ab_glyph::FontVec;
use egui::{Color32, Id, Rect, Sense, Stroke, Vec2};
use sdr_remote_logic::panel_layout::{self, Place};
use sdr_remote_logic::panel_look::{device_of, PanelView};
use sdr_remote_surface::base_place::{self, BaseSpot};
use sdr_remote_surface::mapping::{Slot, SurfaceConfig, SPOT_MOST};
use sdr_remote_surface::masterhub::Module;
use sdr_remote_surface::render::{screen_upright, ScreenContent};
use sdr_remote_surface::{ControlKind, RadioFunction};

use super::super::popouts::PopoutKind;
use super::super::SdrRemoteApp;

/// A key in the drawing, in points.
const KEY: f32 = 64.0;
/// One place of a module's `spot`: a quarter of a key.
const SPOT: f32 = KEY / 4.0;
/// The strip above a module, with its name, to drag it by.
const HANDLE: f32 = 16.0;
/// Between two modules that have no place of their own yet, in places of a `spot`.
const GAP: u8 = 2;
/// A cell of the MasterHub's base: four of them are as wide as the keypad's five keys.
const CELL: f32 = KEY * 1.25;
/// A function's icon in the list, and the margin of its chip, in points.
const ICON: f32 = 16.0;
const CHIP_MARGIN: f32 = 2.0;
/// The widest the list of functions gets, in points.
const FUNCTIONS_MOST: f32 = 420.0;
/// How dark a control is laid over while the carousel wizard asks for a click it does not answer.
const WIZARD_DIM: u8 = 150;
/// A screen with a meter changes all the time: it is drawn again at most this often.
const METER_EVERY: Duration = Duration::from_millis(250);
/// The largest file let go on the drawing that is read as a picture: a photo fits, and its size
/// on a side is bounded again when it is decoded (`ICON_SOURCE_MAX`).
pub(in crate::ui) const PICTURE_FILE_MAX: u64 = 32 * 1024 * 1024;

/// A picture let go on the drawing, made an icon file already, waiting for the click on the
/// control it is for; `replace` is the name of that control's picture (`picture_name_of`) while
/// the question whether it may be replaced stands.
pub(in crate::ui) struct DroppedPicture {
    pub(in crate::ui) name: String,
    pub(in crate::ui) png: Vec<u8>,
    pub(in crate::ui) replace: Option<String>,
}

/// Whether Windows keeps `name` for a device, so that no file can be called `<name>.png`. The
/// names of the file's lines are letters, digits, `_` and `-` only, so this is all that is left.
fn is_a_device_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    ["con", "prn", "aux", "nul"].contains(&name.as_str())
        || (name.len() == 4 && (name.starts_with("com") || name.starts_with("lpt")) && name.as_bytes()[3].is_ascii_digit())
}

/// What the drawing keeps between frames: each screen's picture with what it was drawn of and
/// when, each icon's picture, the module being dragged and how far, and the screens' font.
#[derive(Default)]
pub struct Drawing {
    pictures: HashMap<(String, u8), (ScreenContent, Instant, egui::TextureHandle)>,
    icons: HashMap<u64, egui::TextureHandle>,
    moving: Option<(String, Vec2)>,
    font: OnceCell<Option<FontVec>>,
    /// The group of functions shown to drag from (`PICKER`).
    group: usize,
    /// Where the modules' bodies were drawn this frame: a function let go outside them is taken off.
    bodies: Vec<Rect>,
    /// The inverse being typed for a key or press clicked in the drawing.
    pub(in crate::ui) inverse: Option<super::InverseEdit>,
    /// A picture let go on the drawing, until it is put on a control or let be.
    pub(in crate::ui) picture: Option<DroppedPicture>,
    /// What became of the last picture let go: put, or why not.
    pub(in crate::ui) picture_note: String,
    /// Whether the drawing was drawn since the panel events were last taken: a layer key being
    /// learned and a screen being chosen are shown here too, and stay while it is.
    pub(in crate::ui) shown: bool,
}

/// A function being dragged off a control of the drawing (the control as on the module).
#[derive(Debug, Clone, PartialEq)]
pub(in crate::ui) struct TakenOff {
    pub serial: String,
    pub control: String,
}

/// A stop of an order on a module being dragged to another place in it: a layer of its carousel
/// or a place of its swipe list (`row`).
#[derive(Debug, Clone, PartialEq)]
pub(in crate::ui) struct OrderStop {
    pub row: &'static str,
    pub serial: String,
    pub at: usize,
}

/// Where each of `modules` stands in the drawing, in places of a `spot`: at its own `spot` line,
/// else to the right of all that stand, side by side in the order they come.
pub(in crate::ui) fn spots(config: &SurfaceConfig, modules: &[(String, Module)]) -> Vec<(String, Module, (u16, u16))> {
    spots_beside(config, modules, &[])
}

/// The same, with `kept` drawn elsewhere (on the base): a `spot` line of theirs keeps its place, so
/// none of `modules` is put there; without one they take no place.
pub(in crate::ui) fn spots_beside(config: &SurfaceConfig, modules: &[(String, Module)], kept: &[(String, Module)]) -> Vec<(String, Module, (u16, u16))> {
    let wide = |m: Module| (panel_layout::size(m).0 * 4.0).ceil() as u16;
    let mut right = modules
        .iter()
        .chain(kept)
        .filter_map(|(s, m)| config.spot(s).map(|(x, _)| u16::from(x) + wide(*m) + u16::from(GAP)))
        .max()
        .unwrap_or(0);
    modules
        .iter()
        .map(|(serial, module)| {
            let at = config.spot(serial).unwrap_or_else(|| {
                let x = right;
                right += wide(*module) + u16::from(GAP);
                (x, 0)
            });
            (serial.clone(), *module, at)
        })
        .collect()
}

/// The place a module dragged `by` from `at` lands on, the nearest, inside the drawing.
pub(in crate::ui) fn spot_after(at: (u16, u16), by: Vec2) -> (u16, u16) {
    let one = |from: u16, d: f32| (f32::from(from) + d / SPOT).round().clamp(0.0, f32::from(SPOT_MOST)) as u16;
    (one(at.0, by.x), one(at.1, by.y))
}

/// `moved` put at `to` in a drawing where the modules stand `at`: every other module without a
/// `spot` line first gets one where it stands now, so a module put somewhere moves no other.
pub(in crate::ui) fn put_at(config: &mut SurfaceConfig, at: &[(String, Module, (u16, u16))], moved: &str, to: (u16, u16)) {
    for (serial, _, (x, y)) in at {
        if serial != moved && config.spot(serial).is_none() {
            config.set_spot(serial, *x, *y);
        }
    }
    config.set_spot(moved, to.0, to.1);
}

/// Whether a control is drawn with its own fill and what it does: not a zone of a strip with
/// no picture of its own over the strip's wide picture, which shows through it as on the panel.
pub(in crate::ui) fn drawn_filled(control: &str, wide_behind: bool, own_picture: bool) -> bool {
    !(wide_behind && control.starts_with("strip") && !own_picture)
}

/// Chips of `widths` in rows of at most `room`, `gap` between two, in their order; one wider than
/// the room has a row of its own.
pub(in crate::ui) fn chip_rows(widths: &[f32], room: f32, gap: f32) -> Vec<Vec<usize>> {
    let mut rows: Vec<Vec<usize>> = Vec::new();
    let mut used = 0.0;
    for (i, w) in widths.iter().enumerate() {
        match rows.last_mut() {
            Some(row) if used + gap + w <= room => {
                row.push(i);
                used += gap + w;
            }
            _ => {
                rows.push(vec![i]);
                used = *w;
            }
        }
    }
    rows
}

/// Whether a function dragged off a control and let go at `pointer` is taken off: let go in the
/// window and outside every module's body. On a module, on its own control or another, it stays.
pub(in crate::ui) fn taken_off(pointer: Option<egui::Pos2>, bodies: &[Rect]) -> bool {
    pointer.is_some_and(|at| !bodies.iter().any(|b| b.contains(at)))
}

/// `list` with the stop at `from` put at `to`, the others keeping their order. None for a place
/// that is not in it.
pub(in crate::ui) fn moved_to(list: &[String], from: usize, to: usize) -> Option<Vec<String>> {
    if from >= list.len() || to >= list.len() {
        return None;
    }
    let mut out = list.to_vec();
    let stop = out.remove(from);
    out.insert(to, stop);
    Some(out)
}

/// What was done in a row of stops (`order_row`).
#[derive(Debug, Default, PartialEq)]
pub(in crate::ui) struct RowDone {
    /// A stop let go on another's place, as (from, to).
    pub moved: Option<(usize, usize)>,
    /// A function let go on the row's "+".
    pub added: Option<RadioFunction>,
    /// A stop let go outside the row: taken out.
    pub removed: Option<usize>,
}

/// The width a row of chips has in a scrolled part of the window: what is left, less a scroll bar,
/// which floats over what it scrolls and so takes no room of its own.
fn room_for_chips(ui: &egui::Ui) -> f32 {
    ui.available_width() - ui.spacing().scroll.bar_width
}

/// Whether a stop dragged and let go at `pointer` goes out of its row: let go in the window and
/// outside the row.
pub(in crate::ui) fn out_of_row(pointer: Option<egui::Pos2>, row: Rect) -> bool {
    pointer.is_some_and(|at| !row.contains(at))
}

/// A row of stops in their order (`row` on module `serial`), each to drag onto another's place,
/// and with `plus` a "+" at the end to let a function go on. Each stop as its caller names it,
/// number and all: a carousel's stop by its place in the list, a swipe list's by its place number. The stops go on the next line where
/// the window ends (`chip_rows`). Shown without dragging while a drop could not go (`can`).
fn order_row(ui: &mut egui::Ui, can: bool, row: &'static str, serial: &str, label: &str, hover: &str, stops: &[String], plus: Option<&str>) -> RowDone {
    let mut done = RowDone::default();
    let top = ui.label(label).on_hover_text(hover).rect;
    let mut area = top;
    let names: Vec<String> = stops.iter().cloned().chain(plus.map(|_| "+".to_string())).collect();
    let font = egui::TextStyle::Body.resolve(ui.style());
    let gap = ui.spacing().item_spacing.x;
    let widths: Vec<f32> = names.iter().map(|n| ui.fonts(|f| f.layout_no_wrap(n.clone(), font.clone(), Color32::WHITE).size().x) + 2.0 * CHIP_MARGIN + 4.0).collect();
    for line in chip_rows(&widths, room_for_chips(ui), gap) {
        ui.horizontal(|ui| {
            for i in line {
                let chip = |ui: &mut egui::Ui| {
                    sdr_remote_theme::group(ui).inner_margin(CHIP_MARGIN).show(ui, |ui| {
                        ui.add_enabled(can, egui::Label::new(names[i].as_str()).selectable(false));
                    });
                };
                if i == stops.len() {
                    // The "+": a function dropped on it, as in the function list.
                    let r = ui.scope(chip).response;
                    area = area.union(r.rect);
                    let r = match plus {
                        Some(hover) => r.on_hover_text(hover),
                        None => r,
                    };
                    if can && r.dnd_hover_payload::<RadioFunction>().is_some() {
                        ui.painter().rect_stroke(r.rect, 3.0, Stroke::new(2.0, Color32::from_rgb(90, 220, 110)));
                    }
                    if let Some(f) = r.dnd_release_payload::<RadioFunction>().filter(|_| can) {
                        done.added = Some(*f);
                    }
                    continue;
                }
                if !can {
                    chip(ui);
                    continue;
                }
                let this = |s: &OrderStop| s.row == row && s.serial == serial;
                let r = ui.dnd_drag_source(Id::new((row, serial, i)), OrderStop { row, serial: serial.to_string(), at: i }, chip).response;
                area = area.union(r.rect);
                if r.dnd_hover_payload::<OrderStop>().is_some_and(|s| this(&s) && s.at != i) {
                    ui.painter().rect_stroke(r.rect, 3.0, Stroke::new(2.0, Color32::from_rgb(90, 220, 110)));
                }
                if let Some(from) = r.dnd_release_payload::<OrderStop>().filter(|s| this(s)) {
                    done.moved = Some((from.at, i));
                }
            }
        });
    }
    // A stop of this row let go anywhere but on a stop (which took it above): out of the row when
    // outside it.
    let this = |s: &OrderStop| s.row == row && s.serial == serial;
    if can && ui.input(|i| i.pointer.any_released()) {
        if let Some(stop) = egui::DragAndDrop::payload::<OrderStop>(ui.ctx()).filter(|s| this(s)) {
            egui::DragAndDrop::clear_payload(ui.ctx());
            if out_of_row(ui.input(|i| i.pointer.latest_pos()), area) {
                done.removed = Some(stop.at);
            }
        }
    }
    done
}

/// Whether the module being dragged is still one drawn: not after a change of panel, its module
/// gone or none left.
pub(in crate::ui) fn moving_kept(moving: Option<&str>, drawn: &[(String, Module, (u16, u16))]) -> bool {
    moving.is_some_and(|m| drawn.iter().any(|d| d.0 == m))
}

/// The box of control `p` of a module that lies `turn` quarters clockwise on the base, in cells from
/// the top left of the module as it lies: its upright drawing (`panel_layout`) put in the module's
/// cells, then turned. None for a module that does not sit on the base.
pub(in crate::ui) fn turned_box(module: Module, p: &Place, turn: u8) -> Option<Rect> {
    let (w, h) = base_place::footprint(module)?;
    let (w, h) = (f32::from(w), f32::from(h));
    let (dw, dh) = panel_layout::size(module);
    let corner = |x: f32, y: f32| {
        let (x, y) = base_place::turned_point(x / dw * w, y / dh * h, w, h, turn);
        egui::pos2(x, y)
    };
    Some(Rect::from_two_pos(corner(p.x, p.y), corner(p.x + p.w, p.y + p.h)))
}

/// How a control is drawn: a knob or a dial round, a roller as its drum, the rest square.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::ui) enum Shape {
    Round,
    Roller,
    Square,
}

pub(in crate::ui) fn control_shape(p: &Place) -> Shape {
    match p.kind {
        ControlKind::Relative if p.control.starts_with("roller") => Shape::Roller,
        ControlKind::Relative if p.control != "swipe" => Shape::Round,
        _ => Shape::Square,
    }
}

/// A roller's drum in its box `r`: nearly as long, thinner across, in its middle; standing when
/// the box stands (a module lying turned).
pub(in crate::ui) fn roller_drum(r: Rect) -> Rect {
    let along = r.width() >= r.height();
    let (long, short) = if along { (r.width(), r.height()) } else { (r.height(), r.width()) };
    let (long, short) = (long - 4.0, short * 0.7);
    Rect::from_center_size(r.center(), if along { Vec2::new(long, short) } else { Vec2::new(short, long) })
}

/// How wide the outline of a turning control is in the colour of the screen it shows on.
pub(in crate::ui) const COUPLED_OUTLINE: f32 = 2.0;

/// The colour of a roller's ribs: white, mixed in gamma (`compose_colour`), so faint on the drum.
pub(in crate::ui) const RIB_RGBA: [u8; 4] = [255, 255, 255, 78];

/// The ribs of a roller's drum: lines along it, between its round ends.
pub(in crate::ui) fn roller_ribs(drum: Rect) -> Vec<[egui::Pos2; 2]> {
    const RIBS: usize = 5;
    let along = drum.width() >= drum.height();
    let short = drum.width().min(drum.height());
    let end = short / 2.0;
    (1..=RIBS)
        .map(|i| {
            let across = short * i as f32 / (RIBS + 1) as f32;
            if along {
                [egui::pos2(drum.left() + end, drum.top() + across), egui::pos2(drum.right() - end, drum.top() + across)]
            } else {
                [egui::pos2(drum.left() + across, drum.top() + end), egui::pos2(drum.left() + across, drum.bottom() - end)]
            }
        })
        .collect()
}

/// Where a control lies in the drawn `body` of a module on the base `footprint` cells big, by its
/// `cells` (`turned_box`): scaled to the body, so it stays inside it.
pub(in crate::ui) fn placed_control(body: Rect, footprint: (u8, u8), cells: Rect) -> Rect {
    let scale = body.size() / Vec2::new(f32::from(footprint.0), f32::from(footprint.1));
    Rect::from_min_size(body.min + cells.min.to_vec2() * scale, cells.size() * scale).shrink(2.0)
}

/// Where a corner of a picture (0 or 1 across and down) is found in the picture that lies `turn`
/// quarters clockwise: the same turn back.
pub(in crate::ui) fn picture_corner(x: f32, y: f32, turn: u8) -> egui::Pos2 {
    let (u, v) = base_place::turned_point(x, y, 1.0, 1.0, (4 - turn % 4) % 4);
    egui::pos2(u, v)
}

/// A picture in `r`, turned `turn` quarters clockwise, as a screen of a module lying so shows it.
fn turned_image(painter: &egui::Painter, texture: egui::TextureId, r: Rect, turn: u8) {
    let mut mesh = egui::Mesh::with_texture(texture);
    for (pos, (x, y)) in [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()].into_iter().zip([(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]) {
        mesh.vertices.push(egui::epaint::Vertex { pos, uv: picture_corner(x, y, turn), color: Color32::WHITE });
    }
    mesh.indices.extend([0, 1, 2, 0, 2, 3]);
    painter.add(egui::Shape::mesh(mesh));
}

/// `size` as large as fits in `r`, in its middle.
fn fitted(r: Rect, size: Vec2) -> Rect {
    let k = (r.width() / size.x.max(1.0)).min(r.height() / size.y.max(1.0));
    Rect::from_center_size(r.center(), size * k)
}

impl SdrRemoteApp {
    /// The drawing of the panels in its window; its close button closes it.
    pub(in crate::ui) fn render_surface_window(&mut self, ctx: &egui::Context) {
        self.show_popout(ctx, PopoutKind::Panels, |app, ctx| app.render_surface_drawing(ctx), |app| app.close_surface_window());
    }

    /// Closes the window, by its close button or by the button on the tab: a module being dragged
    /// stays where it was, a text being typed for an inverse and a picture waiting are not put on,
    /// and what lives in the drawing only goes (`surface_window_gone`). Opened again, it
    /// takes its saved place and size and comes to the front, as the other windows do.
    pub(in crate::ui) fn close_surface_window(&mut self) {
        self.surface_window_open = false;
        self.surface_window_init_applied = false;
        self.surface_window.moving = None;
        self.surface_window.inverse = None;
        self.surface_window.picture = None;
        self.surface_window.picture_note.clear();
        self.surface_window_gone("the window closed");
    }

    /// The first file let go on the window, read and made an icon file to wait for a click on its
    /// control, in place of one waiting already. A file that is no PNG or JPEG, too large or not
    /// to be read is refused with the reason, and a picture waiting already keeps waiting.
    pub(in crate::ui) fn surface_take_dropped(&mut self, files: &[egui::DroppedFile]) {
        use sdr_remote_surface::render::PictureRefused;
        let Some(path) = files.iter().find_map(|f| f.path.clone()) else { return };
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let read = std::fs::File::open(&path).map_err(|e| e.to_string()).and_then(|file| {
            use std::io::Read;
            let mut bytes = Vec::new();
            file.take(PICTURE_FILE_MAX + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
            Ok(bytes)
        });
        // A file larger than any picture it takes is refused in words of its own, in MiB.
        if read.as_ref().is_ok_and(|bytes| bytes.len() as u64 > PICTURE_FILE_MAX) {
            log::info!("Surface icons: {name} let go on the drawing, not used (larger than {PICTURE_FILE_MAX} bytes)");
            self.surface_window.picture_note = rust_i18n::t!("screen_window_picture_file_too_large", name = name, most = PICTURE_FILE_MAX >> 20).to_string();
            return;
        }
        let made = read.map_err(PictureRefused::Unreadable).and_then(|bytes| sdr_remote_surface::render::icon_file_of(&bytes));
        match made {
            Ok(png) => {
                log::info!("Surface icons: {name} let go on the drawing, waiting for its control");
                self.surface_window.picture_note.clear();
                self.surface_window.picture = Some(DroppedPicture { name, png, replace: None });
            }
            Err(why) => {
                log::info!("Surface icons: {name} let go on the drawing, not used ({why})");
                self.surface_window.picture_note = match why {
                    PictureRefused::NotAPicture => rust_i18n::t!("screen_window_picture_not_a_picture", name = name).to_string(),
                    PictureRefused::TooLarge { w, h, most } => rust_i18n::t!("screen_window_picture_too_large", name = name, w = w, h = h, most = most).to_string(),
                    PictureRefused::Unreadable(why) => rust_i18n::t!("screen_window_picture_refused", name = name, why = why).to_string(),
                };
            }
        }
    }

    /// A click on a control while a picture waits: it becomes the picture the control shows of
    /// its own, `icons/<name>.png` with the name the panel looks it up by (`picture_name_of`: its
    /// own text, a layer key's layer, a group key's group, a function). A control that shows no
    /// picture of its own, one whose picture is drawn on no screen (`picture_is_shown`), or whose
    /// name Windows keeps for a device, is refused and the picture keeps waiting; a picture there already asks first, and only the answer replaces it.
    fn surface_put_picture_on(&mut self, serial: &str, control: &str) {
        let place = self.surface_place_of(serial, control);
        let layer = self.surface_shown_layer();
        let is_switch = |f| sdr_remote_logic::radio_state::RadioView::is_switch(self, f);
        let named = sdr_remote_logic::panel_look::picture_name_of(&self.surface_config, device_of(&self.surface_modules, serial), serial, &place, layer.as_deref(), &is_switch);
        let Some(name) = named else {
            self.surface_window.picture_note = rust_i18n::t!("screen_window_picture_no_function").to_string();
            return;
        };
        let device = device_of(&self.surface_modules, serial);
        let shown = self.module_of(serial).is_some_and(|kind| {
            sdr_remote_logic::panel_look::picture_is_shown(&self.surface_config, device, kind, serial, &place, layer.as_deref(), &self.surface_groups_on, &is_switch)
        });
        if !shown {
            self.surface_window.picture_note = rust_i18n::t!("screen_window_picture_no_screen").to_string();
            return;
        }
        let file = format!("{name}.png");
        if is_a_device_name(&name) {
            self.surface_window.picture_note = rust_i18n::t!("screen_window_picture_bad_name", file = file).to_string();
            return;
        }
        let has = self.surface_icon_dir.as_ref().is_some_and(|d| d.join(&file).exists()) || self.surface_icons.get_named(&name).is_some();
        // Only its button replaces one: a click never does, also not a second one.
        if has {
            if let Some(p) = self.surface_window.picture.as_mut() {
                p.replace = Some(name);
            }
            self.surface_window.picture_note.clear();
            return;
        }
        self.surface_write_picture(&name);
    }

    /// The waiting picture written as `icons/<name>.png`: first under another name, then put in
    /// its place, so the folder's reader never reads half a file. Whether or not it could be, the
    /// picture no longer waits.
    pub(in crate::ui) fn surface_write_picture(&mut self, name: &str) {
        let Some(picture) = self.surface_window.picture.take() else { return };
        let file = format!("{name}.png");
        let written = match &self.surface_icon_dir {
            None => Err("no folder for the pictures".to_string()),
            Some(dir) => {
                let (to, part) = (dir.join(&file), dir.join(format!("{file}{}", sdr_remote_logic::panel_icons::PART_SUFFIX)));
                std::fs::create_dir_all(dir).and_then(|_| std::fs::write(&part, &picture.png)).and_then(|_| std::fs::rename(&part, &to)).map_err(|e| e.to_string())
            }
        };
        self.surface_window.picture_note = match written {
            Ok(()) => {
                log::info!("Surface icons: {} put as {file} ({} bytes)", picture.name, picture.png.len());
                rust_i18n::t!("screen_window_picture_saved", file = file).to_string()
            }
            Err(why) => {
                log::warn!("Surface icons: {} not put as {file} ({why})", picture.name);
                rust_i18n::t!("screen_window_picture_not_saved", why = why).to_string()
            }
        };
    }

    /// The line of a picture waiting for its control, or of the question whether it may replace
    /// one, and what became of the last; Esc lets it be.
    fn render_dropped_picture(&mut self, ui: &mut egui::Ui) {
        let mut answer = None;
        if let Some(p) = &self.surface_window.picture {
            ui.horizontal_wrapped(|ui| {
                match &p.replace {
                    Some(there) => {
                        ui.label(super::look::note(rust_i18n::t!("screen_window_picture_exists", name = p.name, file = format!("{there}.png"))));
                        if ui.button(rust_i18n::t!("screen_window_picture_replace").to_string()).clicked() {
                            answer = Some(Some(there.clone()));
                        }
                    }
                    None => {
                        ui.label(super::look::note(rust_i18n::t!("screen_window_picture_pick", name = p.name)));
                    }
                }
                if ui.button(rust_i18n::t!("screen_cancel").to_string()).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    answer = Some(None);
                }
            });
        }
        match answer {
            Some(Some(name)) => self.surface_write_picture(&name),
            Some(None) => {
                self.surface_window.picture = None;
                self.surface_window.picture_note.clear();
            }
            None => {}
        }
        if !self.surface_window.picture_note.is_empty() {
            ui.label(super::look::note(&self.surface_window.picture_note));
        }
    }

    pub(in crate::ui) fn render_surface_drawing(&mut self, ctx: &egui::Context) {
        self.surface_window.shown = true;
        // Minimised, the window is drawn on but not seen, and what is not seen takes no press of the
        // panel: what waits for a press stops, and both wizards stop with nothing changed (the
        // carousel wizard's own question with it), so a press does what the panel shows. Only when
        // something waits is a PTT let go: one held on the panel with the window minimised stays. A
        // question about a change stays; it takes no press.
        if ctx.input(|i| i.viewport().minimized == Some(true)) {
            if self.surface_waits_for_a_press() {
                self.surface_stop_waiting("the panel window minimised, learning stopped");
            }
            self.surface_carousel_wizard_cancel("the panel window minimised");
            self.surface_group_wizard_cancel("the panel window minimised");
        }
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        self.surface_take_dropped(&dropped);
        // The list never takes more than its range: the drawing keeps the rest of the window.
        egui::SidePanel::right("panels_functions").resizable(true).default_width(300.0).width_range(220.0..=FUNCTIONS_MOST).show_separator_line(false).show(ctx, |ui| {
            ui.label(super::look::heading(rust_i18n::t!("screen_window_functions")));
            self.render_function_sources(ui);
        });
        egui::CentralPanel::default().show(ctx, |ui| {
            self.render_surface_panel_tabs(ui);
            let shown_panel = self.surface_shown_panel.clone();
            let layers = self.surface_config.layers_of(&|m| self.surface_panel(m) == shown_panel);
            let on = self.surface_shown_layer();
            let mut switch_to = None;
            ui.horizontal_wrapped(|ui| {
                switch_to = Self::surface_layer_buttons(ui, on.as_ref(), &layers);
                self.render_new_layer(ui, &on);
            });
            if let Some(next) = switch_to {
                self.surface_set_layer(&shown_panel, next, "");
            }
            // A layer key being learned, a layer being set up, the layer that is on, and the carousel.
            self.render_layer_key_learning(ui);
            self.render_layer_setup(ui, &shown_panel, &self.surface_shown_layer());
            if self.surface_carousel_wizard.is_some() {
                self.render_carousel_wizard(ui, &layers);
            } else if self.surface_group_wizard.is_some() {
                self.render_groups(ui, &shown_panel);
            } else if self.surface_setup_layer().is_none() && self.surface_learning_layer_key.is_none() && self.surface_learning_back.is_none() {
                self.render_wizard_buttons(ui, &shown_panel);
                self.render_carousel_setup(ui, &shown_panel, &layers);
                // At the base a swap key between two new pages; the groups of the layer that is on.
                if on.is_none() {
                    self.render_swap_row(ui);
                }
                self.render_groups(ui, &shown_panel);
            }
            self.render_cut_ask(ui);
            // Learning on the panel itself.
            self.render_learn_on_the_panel(ui);
            if self.surface_picking_display.is_some() {
                ui.horizontal(|ui| {
                    ui.label(super::look::note(rust_i18n::t!("screen_window_pick_screen")));
                    if ui.button(rust_i18n::t!("screen_cancel").to_string()).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        self.surface_cancel_picking_display();
                    }
                });
            }
            self.render_window_inverse(ui);
            self.render_dropped_picture(ui);
            if !self.surface_learn_note.is_empty() {
                ui.label(super::look::note(&self.surface_learn_note));
            }
            // The assignments of the layer that is on, as the list of them goes: its way back first. Its
            // buttons wait while a wizard or a learning runs: a click there would
            // change the file under it or start a learning that its answer goes elsewhere.
            super::super::helpers::fold_by_id(ui, Id::new("panel_window_mappings"), false, rust_i18n::t!("screen_window_mappings").to_string(), |ui| {
                let most = ui.ctx().screen_rect().height() / 2.0;
                let block = [self.surface_shown_layer()];
                let free = !self.surface_window_busy();
                egui::ScrollArea::vertical().id_salt("panel_window_mappings").max_height(most).show(ui, |ui| {
                    ui.add_enabled_ui(free, |ui| self.render_mapping_blocks(ui, &shown_panel, &block));
                });
            });
            // The settings of this panel's modules, and those for every panel; closed
            // at first, so the drawing keeps its room, and open at most half the window high, with
            // a scroll bar of its own. The fold draws its two lines.
            super::super::helpers::fold_by_id(ui, Id::new("panel_window_settings"), false, rust_i18n::t!("screen_window_settings").to_string(), |ui| {
                let most = ui.ctx().screen_rect().height() / 2.0;
                egui::ScrollArea::vertical().id_salt("panel_window_settings").max_height(most).show(ui, |ui| self.render_surface_settings(ui, &shown_panel));
            });
            egui::ScrollArea::both().show(ui, |ui| self.render_panel_modules(ui, &shown_panel));
        });
        self.render_taken_off(ctx);
    }

    /// A click on `control` of module `serial` in the drawing. While a screen is being chosen it is
    /// that screen, at the place it is at, as a touch on the panel is (`surface_pick_display`); a
    /// click on the control being shown stops it. Else a click on a turning control with a
    /// function of its own starts choosing its screen (`surface_start_picking_display`).
    pub(in crate::ui) fn surface_window_click(&mut self, serial: &str, control: &str) {
        // A picture let go on the drawing: the control it is for.
        if self.surface_window.picture.is_some() {
            self.surface_put_picture_on(serial, control);
            return;
        }
        // The wizard's question, when it takes a click.
        if self.surface_carousel_wizard_click(serial, control) {
            return;
        }
        if self.surface_group_wizard_click(serial, control) {
            return;
        }
        // A key chosen for a carousel: where it shows, or what switches it.
        if self.surface_picking_carousel.is_some() {
            self.surface_carousel_picked(serial, control);
            return;
        }
        // A layer's key being learned: the control as the panel gives it, as its press.
        if self.surface_learning_layer_key.is_some() {
            if !self.surface_refuse_a_key_on_the_list(serial, control) {
                self.surface_learn_layer_key(serial, control, sdr_remote_surface::InputValue::Press(true));
            }
            return;
        }
        // A layer's way back being learned: the same.
        if self.surface_learning_back.is_some() {
            if !self.surface_refuse_a_key_on_the_list(serial, control) {
                self.surface_learn_back_key(serial, control, sdr_remote_surface::InputValue::Press(true));
            }
            return;
        }
        let place = self.surface_place_of(serial, control);
        // A layer being set up: a screen to choose, chosen once more, as its press on the panel.
        if let Some(layer) = self.surface_setup_layer_of(&self.surface_panel(serial)) {
            let screen = self.module_of(serial).and_then(|m| super::screen_of(m, &place));
            if let Some(unit) = screen.map(|s| (serial.to_string(), s)).filter(|u| self.surface_setup_candidates(&layer, &self.surface_panel(serial)).contains(u)) {
                sdr_remote_logic::panel_input::PanelHost::panel_choose(self, unit.0, unit.1);
            }
            return;
        }
        if let Some((_, module, shown)) = self.surface_picking_display.clone() {
            if module == serial && shown == place {
                self.surface_cancel_picking_display();
            } else {
                self.surface_pick_display(serial, &place, sdr_remote_surface::InputValue::Press(true));
            }
            return;
        }
        if !self.surface_can_drop() {
            return;
        }
        let Some(i) = self.surface_own_mapping(serial, control) else { return };
        if sdr_remote_surface::mapping::turns(&place) {
            self.surface_start_picking_display(i);
        } else if self.surface_config.mappings[i].function.ptt_target().is_none() {
            // A key or a press: its inverse, as the list's column has it.
            self.surface_window.inverse = Some(super::InverseEdit::of(&self.surface_config.mappings[i]));
        }
    }

    /// The inverse of a key or press clicked in the drawing, to type: OK puts it on, Empty takes it
    /// off, Esc or Cancel leaves it (`surface_set_inverse`). Gone with its mapping.
    fn render_window_inverse(&mut self, ui: &mut egui::Ui) {
        let Some(mut edit) = self.take_window_inverse() else { return };
        let mut done = None;
        ui.horizontal(|ui| {
            ui.label(rust_i18n::t!("screen_window_inverse", control = format!("{} {}", self.module_shown(&edit.module), super::control_shown(&edit.control))).to_string())
                .on_hover_text(rust_i18n::t!("screen_inverse_hover").to_string());
            let resp = ui.add(egui::TextEdit::singleline(&mut edit.text).desired_width(90.0));
            edit.text.retain(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
            let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if ui.button("OK").clicked() || enter {
                done = Some(true);
            }
            if ui.button(rust_i18n::t!("screen_window_inverse_empty").to_string()).clicked() {
                edit.text.clear();
                done = Some(true);
            }
            if ui.button(rust_i18n::t!("screen_cancel").to_string()).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                done = Some(false);
            }
        });
        match done {
            Some(true) => self.surface_set_inverse(edit),
            Some(false) => {}
            None => self.surface_window.inverse = Some(edit),
        }
    }

    /// A function being dragged off a control: its name follows the pointer, and let go outside
    /// every module it is taken off (`surface_take_off`).
    fn render_taken_off(&mut self, ctx: &egui::Context) {
        let Some(taken) = egui::DragAndDrop::payload::<TakenOff>(ctx) else { return };
        let pointer = ctx.input(|i| i.pointer.latest_pos());
        if ctx.input(|i| i.pointer.any_released()) {
            egui::DragAndDrop::clear_payload(ctx);
            if taken_off(pointer, &self.surface_window.bodies) {
                self.surface_take_off(&taken.serial, &taken.control);
            }
            return;
        }
        if let Some(at) = pointer {
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, Id::new("panel_taken_off")));
            let text = rust_i18n::t!("screen_window_take_off").to_string();
            painter.text(at + Vec2::new(14.0, 4.0), egui::Align2::LEFT_TOP, text, egui::FontId::proportional(13.0), Color32::from_rgb(230, 190, 90));
        }
    }

    /// The groups of functions as in the list, one chosen; its functions wrapped in the room
    /// there is, each to drag onto a control. While a drop cannot go, they show without a handle.
    fn render_function_sources(&mut self, ui: &mut egui::Ui) {
        let names = self.radio_names();
        let can = self.surface_can_drop();
        if !can {
            ui.label(super::look::explain(rust_i18n::t!("screen_drop_busy")));
        }
        let picker = super::super::midi_screen::PICKER;
        ui.horizontal_wrapped(|ui| {
            for (i, (title, _)) in picker.iter().enumerate() {
                if ui.selectable_label(self.surface_window.group == i, names.group_title(title)).clicked() {
                    self.surface_window.group = i;
                }
            }
        });
        super::super::helpers::rule(ui);
        let Some((_, functions)) = picker.get(self.surface_window.group).or(picker.first()) else { return };
        // A chip is a frame round its icon and name, which a wrapping layout does not move to the
        // next line: the rows are laid out here, from each chip's width.
        let chips: Vec<(RadioFunction, String, Option<egui::TextureId>)> = functions.iter().map(|f| (*f, names.label(f.label()), self.icon(*f).map(|icon| self.icon_texture(ui.ctx(), &icon)))).collect();
        let font = egui::TextStyle::Body.resolve(ui.style());
        let gap = ui.spacing().item_spacing.x;
        let widths: Vec<f32> = chips
            .iter()
            .map(|(_, name, icon)| {
                let text = ui.fonts(|fonts| fonts.layout_no_wrap(name.clone(), font.clone(), Color32::WHITE).size().x);
                text + if icon.is_some() { ICON + gap } else { 0.0 } + 2.0 * CHIP_MARGIN + 4.0
            })
            .collect();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            // Room for the scroll bar, which comes only once the list is longer than the window.
            for row in chip_rows(&widths, room_for_chips(ui), gap) {
                ui.horizontal(|ui| {
                    for i in row {
                        let (f, name, icon) = &chips[i];
                        let chip = |ui: &mut egui::Ui| {
                            sdr_remote_theme::group(ui).inner_margin(CHIP_MARGIN).show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    if let Some(t) = icon {
                                        ui.image((*t, Vec2::splat(ICON)));
                                    }
                                    ui.add_enabled(can, egui::Label::new(name.as_str()).selectable(false));
                                });
                            });
                        };
                        if can {
                            ui.dnd_drag_source(Id::new(("panel_function", f.config_key())), *f, chip);
                        } else {
                            chip(ui);
                        }
                    }
                });
            }
        });
    }

    /// The modules of `panel` that are here with their controls: those of the MasterHub's base whose
    /// place is known where they lie on it, turned as they lie (`panel_base`), the others where they
    /// stand (`spots`), to be dragged.
    fn render_panel_modules(&mut self, ui: &mut egui::Ui, panel: &str) {
        let modules: Vec<(String, Module)> = self
            .surface_modules_of(panel)
            .into_iter()
            .filter(|m| !panel_layout::places(m.1).is_empty())
            .map(|m| (m.0, m.1))
            .collect();
        if modules.is_empty() {
            self.surface_window.moving = None;
            ui.label(rust_i18n::t!("screen_window_none").to_string());
            return;
        }
        // A module of the base whose place is known lies there, turned as it is; the others stand
        // at their `spot`, to the right of the base when it is drawn.
        let placed: Vec<(String, Module, BaseSpot)> = modules
            .iter()
            .filter_map(|(s, m)| self.surface_memory.base_spots.get(s).and_then(|r| r.ok()).map(|(_, spot)| (s.clone(), *m, spot)))
            .collect();
        let loose: Vec<(String, Module)> = modules.iter().filter(|(s, _)| !placed.iter().any(|p| &p.0 == s)).cloned().collect();
        let (columns, rows) = base_place::base_size();
        let base = if placed.is_empty() { Vec2::ZERO } else { Vec2::new(f32::from(columns) * CELL, HANDLE + f32::from(rows) * CELL) };
        let offset = if placed.is_empty() { Vec2::ZERO } else { Vec2::new(base.x + f32::from(GAP) * SPOT, 0.0) };
        // Moving a module saves the file, which drops a question waiting for its answer.
        let movable = loose.len() + usize::from(!placed.is_empty()) > 1 && self.surface_cut_ask.is_none();
        // A module on the base keeps the place of its `spot` line beside it.
        let kept: Vec<(String, Module)> = placed.iter().map(|(s, m, _)| (s.clone(), *m)).collect();
        let at = spots_beside(&self.surface_config, &loose, &kept);
        // A drag of a module not drawn now (another panel, the module gone) moves nothing.
        if !moving_kept(self.surface_window.moving.as_ref().map(|m| m.0.as_str()), &at) {
            self.surface_window.moving = None;
        }
        let mut extent = base;
        for (_, m, (x, y)) in &at {
            let (w, h) = panel_layout::size(*m);
            extent = extent.max(offset + Vec2::new(f32::from(*x) * SPOT + w * KEY, f32::from(*y) * SPOT + HANDLE + h * KEY));
        }
        let (whole, _) = ui.allocate_exact_size(extent + Vec2::splat(KEY), Sense::hover());
        self.surface_window.bodies.clear();
        let painter = ui.painter_at(whole);
        let layer = self.surface_shown_layer();
        let pairs = self.panel_couplings(panel, layer.as_deref());
        let mut drops: Vec<(String, String, RadioFunction)> = Vec::new();
        let mut moved: Option<(String, (u16, u16))> = None;
        if !placed.is_empty() {
            let handle = Rect::from_min_size(whole.min, Vec2::new(base.x, HANDLE));
            painter.rect_filled(handle, 3.0, Color32::from_gray(55));
            painter.text(handle.left_center() + Vec2::new(4.0, 0.0), egui::Align2::LEFT_CENTER, "MasterHub", egui::FontId::proportional(11.0), Color32::from_gray(200));
            let plate = Rect::from_min_size(whole.min + Vec2::new(0.0, HANDLE), base - Vec2::new(0.0, HANDLE));
            painter.rect_filled(plate, 6.0, Color32::from_gray(20));
            for c in 1..columns {
                let x = plate.left() + f32::from(c) * CELL;
                painter.line_segment([egui::pos2(x, plate.top()), egui::pos2(x, plate.bottom())], Stroke::new(1.0, Color32::from_gray(34)));
            }
            for row in 1..rows {
                let y = plate.top() + f32::from(row) * CELL;
                painter.line_segment([egui::pos2(plate.left(), y), egui::pos2(plate.right(), y)], Stroke::new(1.0, Color32::from_gray(34)));
            }
            for (serial, module, spot) in &placed {
                let Some((w, h)) = base_place::footprint_turned(*module, spot.turn) else { continue };
                let body = Rect::from_min_size(plate.min + Vec2::new(f32::from(spot.column), f32::from(spot.row)) * CELL, Vec2::new(f32::from(w), f32::from(h)) * CELL).shrink(3.0);
                self.surface_window.bodies.push(body.intersect(ui.clip_rect()));
                painter.rect_filled(body, 6.0, Color32::from_gray(28));
                for p in &panel_layout::places(*module) {
                    let Some(cells) = turned_box(*module, p, spot.turn) else { continue };
                    let r = placed_control(body, (w, h), cells);
                    if let Some(drop) = self.draw_control(ui, &painter, serial, *module, p, r, layer.as_deref(), false, spot.turn, &pairs) {
                        drops.push(drop);
                    }
                }
            }
        }
        for (serial, module, spot) in &at {
            let mut top_left = whole.min + offset + Vec2::new(f32::from(spot.0), f32::from(spot.1)) * SPOT;
            if let Some((s, by)) = &self.surface_window.moving {
                if s == serial {
                    top_left += *by;
                }
            }
            let (w, h) = panel_layout::size(*module);
            let handle = Rect::from_min_size(top_left, Vec2::new(w * KEY, HANDLE));
            painter.rect_filled(handle, 3.0, Color32::from_gray(55));
            painter.text(handle.left_center() + Vec2::new(4.0, 0.0), egui::Align2::LEFT_CENTER, self.module_shown(serial), egui::FontId::proportional(11.0), Color32::from_gray(200));
            let held = |d: &Drawing| d.moving.as_ref().is_some_and(|m| &m.0 == serial);
            if !movable && held(&self.surface_window) {
                self.surface_window.moving = None;
            }
            if movable {
                let r = ui.interact(handle, Id::new(("panel_module", serial)), Sense::drag()).on_hover_text(rust_i18n::t!("screen_window_move_hover").to_string());
                // A drag that ended unseen (the window lost the pointer) moves nothing.
                if !r.dragged() && !r.drag_stopped() && held(&self.surface_window) {
                    self.surface_window.moving = None;
                }
                if r.dragged() {
                    let by = self.surface_window.moving.take().filter(|m| &m.0 == serial).map_or(Vec2::ZERO, |m| m.1) + r.drag_delta();
                    self.surface_window.moving = Some((serial.clone(), by));
                }
                if r.drag_stopped() {
                    if let Some((_, by)) = self.surface_window.moving.take().filter(|m| &m.0 == serial) {
                        moved = Some((serial.clone(), spot_after(*spot, by)));
                    }
                }
            }
            let body = Rect::from_min_size(top_left + Vec2::new(0.0, HANDLE), Vec2::new(w * KEY, h * KEY));
            // Only the part in sight: a module scrolled under the function list is not let go on.
            self.surface_window.bodies.push(body.union(handle).intersect(ui.clip_rect()));
            painter.rect_filled(body, 6.0, Color32::from_gray(28));
            let places = panel_layout::places(*module);
            // An N4 Pro's strip: its meter behind the zones, as on the panel.
            let mut wide_behind = false;
            if *module == Module::N4Pro {
                let zones = places.iter().filter(|p| p.control.starts_with("strip")).map(|p| self.place_rect(body, p)).reduce(|a, b| a.union(b));
                if let (Some(zones), Some((t, size))) = (zones, self.surface_picture(ui.ctx(), serial, *module, sdr_remote_surface::n4pro::STRIP_SCREEN)) {
                    painter.image(t, fitted(zones, size), Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
                    wide_behind = true;
                }
            }
            for p in &places {
                let r = self.place_rect(body, p);
                if let Some(drop) = self.draw_control(ui, &painter, serial, *module, p, r, layer.as_deref(), wide_behind, 0, &pairs) {
                    drops.push(drop);
                }
            }
        }
        if let Some((serial, (x, y))) = moved {
            log::info!("Surface: {serial} put at {x},{y} in the drawing of its panel, the others kept where they stand");
            put_at(&mut self.surface_config, &at, &serial, (x, y));
            self.save_surface_config();
        }
        for (serial, control, f) in drops {
            self.surface_drop(&serial, &control, f);
        }
        for (serial, module) in &modules {
            if *module == Module::N4Pro {
                self.render_carousel_order(ui, serial);
            }
        }
    }

    /// The couplings drawn on `panel` in `layer`: a turning control and the screen it shows on share
    /// a colour, as on the panel, counted among that panel's own only.
    pub(in crate::ui) fn panel_couplings(&self, panel: &str, layer: Option<&str>) -> Vec<(sdr_remote_logic::panel_leds::Link, [u8; 3])> {
        let here = self.surface_modules_of(panel);
        sdr_remote_logic::panel_leds::couplings(self, &here, &sdr_remote_logic::panel_leds::panel_links(self, &here, layer), layer)
    }

    /// The stops of an N4 Pro's carousel in their order, and the places of its swipe list in the
    /// layer that is on, each to drag onto another's place: through the same way as the section's
    /// arrows (`surface_carousel_move`), and `surface_move_place`. With both, an empty line
    /// between them, so they read as two.
    pub(in crate::ui) fn render_carousel_order(&mut self, ui: &mut egui::Ui, serial: &str) {
        let can = self.surface_can_drop();
        let carousel = self.surface_config.carousel_of(serial).map(|c| c.layers.clone());
        let drew_carousel = carousel.is_some();
        if let Some(stops) = carousel {
            let label = rust_i18n::t!("screen_window_carousel_order", serial = self.module_shown(serial)).to_string();
            let hover = rust_i18n::t!("screen_window_carousel_order_hover").to_string();
            let stops = super::carousel_stop_chips(&stops);
            let done = order_row(ui, can, "carousel", serial, &label, &hover, &stops, None);
            if let Some((from, to)) = done.moved {
                self.surface_carousel_move(serial, from, to);
            }
            if let Some(at) = done.removed {
                self.surface_carousel_drop(serial, at);
            }
        }
        let layer = self.surface_layer_of(serial);
        // A layer without a list yet shows only its "+", while a knob is free for a list.
        if !self.surface_config.has_a_free_knob(serial, layer.as_deref()) {
            return;
        }
        if drew_carousel {
            ui.add_space(ui.text_style_height(&egui::TextStyle::Body));
        }
        {
            let stops = self.surface_place_chips(serial, layer.as_deref());
            let label = rust_i18n::t!("screen_window_place_order", layer = layer.as_deref().unwrap_or("base")).to_string();
            let hover = rust_i18n::t!("screen_window_place_order_hover").to_string();
            let plus = rust_i18n::t!("screen_window_place_add_hover").to_string();
            let done = order_row(ui, can, "places", serial, &label, &hover, &stops, Some(&plus));
            if let Some((from, to)) = done.moved {
                self.surface_move_place(serial, from, to);
            }
            if let Some(f) = done.added {
                self.surface_add_place(serial, f);
            }
            if let Some(at) = done.removed {
                self.surface_remove_place(serial, at);
            }
        }
    }

    fn place_rect(&self, body: Rect, p: &Place) -> Rect {
        Rect::from_min_size(body.min + Vec2::new(p.x, p.y) * KEY, Vec2::new(p.w, p.h) * KEY).shrink(2.0)
    }

    /// One control in the drawing: its screen's picture (turned as its module lies, `turn`), else
    /// what it does in the layer that is on (with the function's icon), at the place it is at
    /// (`surface_place_of`); a zone over the
    /// strip's wide picture without one of its own shows that through (`drawn_filled`). Marked
    /// green or red while a function that fits it or not is held over it, else in the colour it shares
    /// with the screen it shows on (`pairs`). The drop on it, when one was let go there.
    #[allow(clippy::too_many_arguments)]
    fn draw_control(&mut self, ui: &mut egui::Ui, painter: &egui::Painter, serial: &str, module: Module, p: &Place, r: Rect, layer: Option<&str>, wide_behind: bool, turn: u8, pairs: &[(sdr_remote_logic::panel_leds::Link, [u8; 3])]) -> Option<(String, String, RadioFunction)> {
        // A function of the control's own in this layer can be dragged off it; a click on a turning
        // one chooses the screen it shows on, and while one is chosen a click is the screen.
        let own = self.surface_can_drop() && self.surface_own_mapping(serial, &p.control).is_some();
        let picking = self.surface_window.picture.is_some()
            || self.surface_picking_carousel.is_some()
            || self.surface_carousel_wizard.is_some()
            || self.surface_group_wizard.is_some()
            || self.surface_picking_display.is_some()
            || self.surface_learning_layer_key.is_some()
            || self.surface_learning_back.is_some()
            || self.surface_setup_layer_of(&self.surface_panel(serial)).is_some();
        let sense = if own { Sense::click_and_drag() } else if picking { Sense::click() } else { Sense::hover() };
        let resp = ui.interact(r, Id::new(("panel_control", serial, &p.control)), sense);
        if own {
            resp.dnd_set_drag_payload(TakenOff { serial: serial.to_string(), control: p.control.clone() });
        }
        if resp.clicked() {
            self.surface_window_click(serial, &p.control);
        }
        let shape = control_shape(p);
        let picture = p.screen.and_then(|s| self.surface_picture(ui.ctx(), serial, module, s));
        let filled = drawn_filled(&p.control, wide_behind, picture.is_some());
        if filled {
            let fill = Color32::from_gray(48);
            match shape {
                Shape::Round => {
                    painter.circle_filled(r.center(), r.width().min(r.height()) / 2.0, fill);
                }
                Shape::Roller => {
                    let drum = roller_drum(r);
                    painter.rect_filled(drum, drum.width().min(drum.height()) / 2.0, fill);
                    // Its ribs, faint under what is written on it.
                    for rib in roller_ribs(drum) {
                        painter.line_segment(rib, Stroke::new(1.0, crate::ui::spectrum::compose_colour(RIB_RGBA)));
                    }
                }
                Shape::Square => {
                    painter.rect_filled(r, 3.0, fill);
                }
            }
        }
        let place = self.surface_place_of(serial, &p.control);
        let slot = self.surface_config.slot(device_of(&self.surface_modules, serial), serial, &place, layer);
        let names = self.radio_names();
        let text = match &slot {
            Some(Slot::Function(f)) => names.label(f.label()),
            Some(Slot::LayerKey(l)) => format!("> {l}"),
            Some(Slot::Swap(a, b)) => format!("{a} / {b}"),
            Some(Slot::Group(g)) => g.clone(),
            Some(Slot::CarouselTurn) | Some(Slot::CarouselSwitch) => rust_i18n::t!("screen_window_carousel").to_string(),
            None => String::new(),
        };
        // What is shown lies on the drum of a roller, the box of the others; the box stays what is
        // pointed at and dropped on.
        let inner = if shape == Shape::Roller { roller_drum(r) } else { r };
        if let Some((t, size)) = picture {
            // Turned as the module lies, so it is seen as on the module.
            let size = if turn % 2 == 1 { Vec2::new(size.y, size.x) } else { size };
            turned_image(painter, t, fitted(inner, size), turn);
        } else if filled {
            let icon = match &slot {
                Some(Slot::Function(f)) => self.icon(*f).map(|icon| self.icon_texture(ui.ctx(), &icon)),
                _ => None,
            };
            let galley = painter.layout(text.clone(), egui::FontId::proportional(10.0), Color32::from_gray(220), inner.width() - 6.0);
            let y = if let Some(t) = icon {
                let side = (inner.height() * 0.45).min(inner.width() * 0.6);
                // At the top of a key; the picture and its text together in the middle of a drum.
                let top = if shape == Shape::Roller { inner.center().y - (side + 2.0 + galley.size().y) / 2.0 } else { inner.top() + 4.0 };
                painter.image(t, Rect::from_center_size(egui::pos2(inner.center().x, top + side / 2.0), Vec2::splat(side)), Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
                top + side + 2.0
            } else {
                inner.center().y - galley.size().y / 2.0
            };
            painter.galley(egui::pos2(inner.center().x - galley.size().x / 2.0, y), galley, Color32::from_gray(220));
        }
        let stroke = match resp.dnd_hover_payload::<RadioFunction>() {
            Some(f) if f.accepts(p.kind) => Stroke::new(2.0, Color32::from_rgb(90, 220, 110)),
            Some(_) => Stroke::new(2.0, Color32::from_rgb(220, 70, 70)),
            None => match sdr_remote_logic::panel_leds::control_colour(pairs, serial, &place) {
                Some([r, g, b]) => Stroke::new(COUPLED_OUTLINE, Color32::from_rgb(r, g, b)),
                None => Stroke::new(1.0, Color32::from_gray(90)),
            },
        };
        match shape {
            Shape::Round => {
                painter.circle_stroke(r.center(), r.width().min(r.height()) / 2.0, stroke);
            }
            Shape::Roller => {
                let drum = roller_drum(r);
                painter.rect_stroke(drum, drum.width().min(drum.height()) / 2.0, stroke);
            }
            Shape::Square => {
                painter.rect_stroke(r, 3.0, stroke);
            }
        }
        // While the wizard asks for a click: what answers it lit, the rest dimmed.
        match self.surface_carousel_wizard_takes(serial, &p.control) {
            Some(true) => {
                painter.rect_stroke(r.expand(1.0), 3.0, Stroke::new(2.0, Color32::YELLOW));
            }
            Some(false) => {
                painter.rect_filled(r, 3.0, Color32::from_black_alpha(WIZARD_DIM));
            }
            None => {}
        }
        let dropped = resp.dnd_release_payload::<RadioFunction>().map(|f| (serial.to_string(), p.control.clone(), *f));
        let what = if text.is_empty() { String::new() } else { format!(": {text}") };
        let at = if place == p.control { String::new() } else { format!(" ({})", super::control_shown(&place)) };
        let mut off = if own { format!("\n{}", rust_i18n::t!("screen_window_take_off_hover")) } else { String::new() };
        if own && !sdr_remote_surface::mapping::turns(&place) {
            if let Some(m) = self.surface_own_mapping(serial, &p.control).map(|i| &self.surface_config.mappings[i]).filter(|m| m.function.ptt_target().is_none()) {
                let text = m.inverse.clone().unwrap_or_else(|| "-".to_string());
                off += &format!("\n{}", rust_i18n::t!("screen_window_inverse_hover", text = text));
            }
        }
        if own && sdr_remote_surface::mapping::turns(&place) {
            let shown = self.surface_config.display_in(serial, &place, layer).map(|d| super::control_shown(&d.screen)).unwrap_or_else(|| "-".to_string());
            off += &format!("\n{}", rust_i18n::t!("screen_window_show_on_hover", screen = shown));
        }
        resp.on_hover_text(format!("{} {}{at}{what}{off}", self.module_shown(serial), super::control_shown(&p.control)));
        dropped
    }

    /// The picture of a module's screen as the panel shows it, upright: drawn again when what it
    /// shows changed, a meter at most every `METER_EVERY`. None when it shows nothing.
    fn surface_picture(&mut self, ctx: &egui::Context, serial: &str, module: Module, screen: u8) -> Option<(egui::TextureId, Vec2)> {
        let key = (serial.to_string(), screen);
        let Some(content) = self.surface_memory.sent.screens.get(&key) else {
            self.surface_window.pictures.remove(&key);
            return None;
        };
        let now = Instant::now();
        let changing = content.meter.is_some() || matches!(content.strip, Some(sdr_remote_surface::render::Strip::View { .. }));
        let current = self.surface_window.pictures.get(&key).is_some_and(|(drawn, at, _)| drawn == content || (changing && now.duration_since(*at) < METER_EVERY));
        if !current {
            let content = content.clone();
            let font = self.surface_window.font.get_or_init(crate::surface_render::screen_font).as_ref()?;
            match screen_upright(font, module, screen, &content) {
                Some((w, h, rgb)) => {
                    let image = egui::ColorImage::from_rgb([w as usize, h as usize], &rgb);
                    match self.surface_window.pictures.get_mut(&key) {
                        Some(kept) => {
                            kept.2.set(image, egui::TextureOptions::LINEAR);
                            (kept.0, kept.1) = (content, now);
                        }
                        None => {
                            let texture = ctx.load_texture(format!("panel_{serial}_{screen}"), image, egui::TextureOptions::LINEAR);
                            self.surface_window.pictures.insert(key.clone(), (content, now, texture));
                        }
                    }
                }
                None => {
                    self.surface_window.pictures.remove(&key);
                    return None;
                }
            }
        }
        self.surface_window.pictures.get(&key).map(|(_, _, t)| (t.id(), t.size_vec2()))
    }

    fn icon_texture(&mut self, ctx: &egui::Context, icon: &sdr_remote_surface::screen::Icon) -> egui::TextureId {
        self.surface_window
            .icons
            .entry(icon.id)
            .or_insert_with(|| ctx.load_texture(format!("panel_icon_{}", icon.id), egui::ColorImage::from_rgba_unmultiplied([icon.w as usize, icon.h as usize], &icon.rgba), egui::TextureOptions::LINEAR))
            .id()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A module without a `spot` line stands to the right of all that have one, the next beside
    /// it with a gap; one with a line stands there; a drag lands on the nearest place, never
    /// outside the drawing. Twice.
    #[test]
    fn a_module_stands_at_its_place_or_beside_the_others() {
        let modules = vec![("K1".to_string(), Module::Keypad), ("F1".to_string(), Module::Fader), ("D1".to_string(), Module::Dial)];
        let places = |at: Vec<(String, Module, (u16, u16))>| at.into_iter().map(|m| m.2).collect::<Vec<_>>();
        for pass in 0..2 {
            let mut c = SurfaceConfig::default();
            assert_eq!(places(spots(&c, &modules)), [(0, 0), (22, 0), (44, 0)], "pass {pass}: side by side");
            c.set_spot("F1", 4, 30);
            assert_eq!(places(spots(&c, &modules)), [(26, 0), (4, 30), (48, 0)], "pass {pass}: beside the one placed");
            assert_eq!(spot_after((4, 30), Vec2::new(SPOT * 2.4, -SPOT * 0.6)), (6, 29), "pass {pass}");
            assert_eq!(spot_after((1, 1), Vec2::new(-SPOT * 5.0, SPOT * 100_000.0)), (0, SPOT_MOST), "pass {pass}: inside");
            // At the edge, the ones without a line still stand apart.
            c.set_spot("K1", 199, 0);
            c.set_spot("F1", 199, 30);
            let at = places(spots(&c, &[modules[0].clone(), ("D1".to_string(), Module::Dial), ("D2".to_string(), Module::Dial)]));
            assert_eq!(at[0], (199, 0), "pass {pass}");
            assert!(at[1] != at[2] && at[1].0 > 199 && at[2].0 > at[1].0, "pass {pass}: {at:?}");
        }
    }

    /// A module put somewhere moves no other: those without a line get one where they stood,
    /// first time and again. Twice.
    #[test]
    fn a_module_put_somewhere_moves_no_other() {
        let modules = vec![("K1".to_string(), Module::Keypad), ("F1".to_string(), Module::Fader), ("D1".to_string(), Module::Dial)];
        for pass in 0..2 {
            let mut c = SurfaceConfig::default();
            let before = spots(&c, &modules);
            put_at(&mut c, &before, "D1", (0, 14));
            let after = spots(&c, &modules);
            assert_eq!(after.iter().map(|m| m.2).collect::<Vec<_>>(), [(0, 0), (22, 0), (0, 14)], "pass {pass}: the dial under the keypad");
            put_at(&mut c, &after, "K1", (3, 0));
            assert_eq!(spots(&c, &modules).iter().map(|m| m.2).collect::<Vec<_>>(), [(3, 0), (22, 0), (0, 14)], "pass {pass}: again");
            assert_eq!(c.spot("F1"), Some((22, 0)), "pass {pass}");
            // Far to the right: two modules that came later keep their places, apart, when another
            // is put somewhere.
            let mut c = SurfaceConfig::default();
            c.set_spot("K1", 190, 0);
            let more = vec![modules[0].clone(), ("F1".to_string(), Module::Fader), ("D1".to_string(), Module::Dial), ("D2".to_string(), Module::Dial)];
            c.set_spot("F1", 0, 30);
            let before = spots(&c, &more);
            assert_eq!(before.iter().map(|m| m.2).collect::<Vec<_>>(), [(190, 0), (0, 30), (212, 0), (222, 0)], "pass {pass}: at the edge");
            put_at(&mut c, &before, "F1", (4, 30));
            assert_eq!(spots(&c, &more).iter().map(|m| m.2).collect::<Vec<_>>(), [(190, 0), (4, 30), (212, 0), (222, 0)], "pass {pass}: kept, apart");
            // As the drawing puts them: only the loose ones beside the base, and one on the base
            // gets no line.
            let mut c = SurfaceConfig::default();
            let kept = vec![("K1".to_string(), Module::Knob)];
            let loose = vec![("F1".to_string(), Module::Fader), ("D1".to_string(), Module::Dial)];
            let at = spots_beside(&c, &loose, &kept);
            put_at(&mut c, &at, "F1", (9, 9));
            assert_eq!((c.spot("K1"), c.spot("D1"), c.spot("F1")), (None, Some(at[1].2), Some((9, 9))), "pass {pass}: beside the base");
            // And again on what that left: the one put there before stays, the base's still has none.
            let at = spots_beside(&c, &loose, &kept);
            put_at(&mut c, &at, "D1", (1, 1));
            assert_eq!((c.spot("K1"), c.spot("D1"), c.spot("F1")), (None, Some((1, 1)), Some((9, 9))), "pass {pass}: again");
        }
    }

    /// A function let go outside every module is taken off; on a module, or outside the window,
    /// it stays.
    #[test]
    fn a_function_let_go_off_the_panel_is_taken_off() {
        let bodies = [Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::new(100.0, 50.0)), Rect::from_min_size(egui::pos2(150.0, 0.0), Vec2::new(50.0, 50.0))];
        assert!(taken_off(Some(egui::pos2(120.0, 20.0)), &bodies), "between two modules");
        assert!(taken_off(Some(egui::pos2(10.0, 300.0)), &bodies), "under them");
        assert!(!taken_off(Some(egui::pos2(10.0, 10.0)), &bodies), "on a module");
        assert!(!taken_off(Some(egui::pos2(160.0, 40.0)), &bodies), "on another");
        assert!(!taken_off(None, &bodies), "outside the window");
    }

    /// A stop of a carousel put at another place: the others keep their order; a place not in the
    /// list moves nothing.
    #[test]
    fn a_carousel_stop_goes_to_its_place() {
        let list: Vec<String> = ["A", "B", "C", "D"].iter().map(|s| s.to_string()).collect();
        let names = |l: Option<Vec<String>>| l.map(|l| l.join(""));
        assert_eq!(names(moved_to(&list, 0, 2)).as_deref(), Some("BCAD"));
        assert_eq!(names(moved_to(&list, 3, 0)).as_deref(), Some("DABC"));
        assert_eq!(names(moved_to(&list, 1, 1)).as_deref(), Some("ABCD"));
        assert_eq!(moved_to(&list, 4, 0), None);
        assert_eq!(moved_to(&list, 0, 4), None);
    }

    /// A stop let go outside its row goes out; on the row, or outside the window, it stays.
    #[test]
    fn a_stop_let_go_off_its_row_goes_out() {
        let row = Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::new(200.0, 40.0));
        assert!(out_of_row(Some(egui::pos2(100.0, 80.0)), row), "under it");
        assert!(!out_of_row(Some(egui::pos2(100.0, 20.0)), row), "on it");
        assert!(!out_of_row(None, row), "outside the window");
    }

    /// A drag of a module is kept while its module is drawn: not after a change of panel, its module
    /// gone, or with none.
    #[test]
    fn a_drag_goes_with_its_module() {
        let at = vec![("K1".to_string(), Module::Keypad, (0, 0)), ("D1".to_string(), Module::Dial, (22, 0))];
        assert!(moving_kept(Some("D1"), &at));
        assert!(!moving_kept(Some("N4"), &at), "another tab's");
        assert!(!moving_kept(Some("D1"), &at[..1]), "its module gone");
        assert!(!moving_kept(Some("D1"), &[]), "none");
        assert!(!moving_kept(None, &at));
    }

    /// Chips go on in a row while they fit, the next row after; one too wide stands alone.
    #[test]
    fn the_functions_wrap_into_rows() {
        assert_eq!(chip_rows(&[100.0, 100.0, 100.0, 50.0], 250.0, 8.0), [vec![0, 1], vec![2, 3]]);
        assert_eq!(chip_rows(&[100.0, 300.0, 40.0], 250.0, 8.0), [vec![0], vec![1], vec![2]]);
        assert_eq!(chip_rows(&[60.0; 7], 200.0, 6.0), [vec![0, 1, 2], vec![3, 4, 5], vec![6]]);
        assert!(chip_rows(&[], 200.0, 6.0).is_empty());
        assert_eq!(chip_rows(&[97.0, 97.0, 10.0], 200.0, 6.0), [vec![0, 1], vec![2]], "one that just fits stays");
    }

    /// A zone of the strip without a picture of its own shows the wide picture behind it; with
    /// one, or without a wide picture, and any other control, has its fill.
    #[test]
    fn a_clear_zone_shows_the_strip_behind_it() {
        assert!(!drawn_filled("strip2", true, false));
        assert!(drawn_filled("strip2", true, true));
        assert!(drawn_filled("strip2", false, false));
        assert!(drawn_filled("key3", true, false));
        assert!(drawn_filled("knob0", true, false));
    }

    /// Closing the panel window lets go of what it held and has it placed again when it opens, the
    /// same each time: twice through, without a frame in between.
    #[test]
    fn closing_the_panel_window_lets_go_and_places_it_again() {
        let file = crate::ui::radio_function_record::settings_file();
        let (mut app, _rx) = crate::ui::radio_function_record::app(&file);
        app.surface_config = sdr_remote_surface::mapping::SurfaceConfig::parse("in:A:masterhub:P1:key1:rx1_audio\n").0;
        for pass in 0..2 {
            app.surface_window_open = true;
            app.surface_window_init_applied = true;
            app.surface_window.inverse = Some(crate::ui::surface_screen::InverseEdit::of(&app.surface_config.mappings[0]));
            app.surface_window.moving = Some(Default::default());
            app.close_surface_window();
            assert!(!app.surface_window_open, "pass {pass}: closed");
            assert!(!app.surface_window_init_applied, "pass {pass}: placed again when opened");
            assert!(app.surface_window.inverse.is_none() && app.surface_window.moving.is_none(), "pass {pass}: what it held let go");
        }
    }

    /// Every window takes its saved place and size again when it opens after it was not drawn: each
    /// kind's flag is let go in a frame it is not drawn (`update.rs`), whatever way it went. A new
    /// kind without that line fails here.
    #[test]
    fn every_window_is_placed_again_after_a_frame_it_was_not_drawn() {
        let popouts = sdr_remote_core::source_text::production_code(include_str!("../popouts.rs"));
        let set = &popouts[popouts.find("fn set_popout_init(").unwrap()..];
        let set = &set[..set.find("\n    }\n").unwrap()];
        let flags: Vec<&str> = set.lines().filter_map(|l| l.trim().strip_prefix("PopoutKind::")).filter_map(|l| l.split("=> self.").nth(1)).filter_map(|l| l.strip_suffix(" = v,")).collect();
        assert_eq!(flags.len(), 9, "{flags:?}");
        assert_eq!(set.lines().filter(|l| l.trim().starts_with("PopoutKind::")).count(), 9, "every arm read: {flags:?}");
        assert_eq!(flags.iter().collect::<std::collections::BTreeSet<_>>().len(), 9, "one flag each: {flags:?}");
        let update = sdr_remote_core::source_text::production_code(include_str!("../update.rs"));
        let mut conds = Vec::new();
        for flag in flags {
            let line = update.lines().find(|l| l.trim_end().ends_with(&format!("{{ self.{flag} = false; }}")));
            assert!(line.is_some_and(|l| l.trim_start().starts_with("if !")), "{flag}");
            conds.extend(line.and_then(|l| l.split('{').next()).map(str::trim));
        }
        assert_eq!(conds.iter().collect::<std::collections::BTreeSet<_>>().len(), 9, "one condition each: {conds:?}");
    }

    /// A control of a module on the base lies in the module's cells as it lies: upright in them
    /// turned 0, and after a quarter clockwise what was at the top left is at the top right. Every
    /// control of every kind stays inside its module and together they fill it, each turn; drawn,
    /// each stays inside the module's body.
    #[test]
    fn a_turned_module_turns_its_controls() {
        let key0 = panel_layout::places(Module::Keypad).into_iter().find(|p| p.control == "key0").unwrap();
        let upright = turned_box(Module::Keypad, &key0, 0).unwrap();
        assert!(upright.min.x.abs() < 1e-4 && upright.min.y.abs() < 1e-4, "{upright:?}");
        let turned = turned_box(Module::Keypad, &key0, 1).unwrap();
        assert!((turned.max.x - 3.0).abs() < 1e-4 && turned.min.y.abs() < 1e-4, "{turned:?}: the top right of a module 3 across");
        for module in [Module::Knob, Module::Dial, Module::Fader, Module::Keypad, Module::Roller] {
            for turn in 0..4 {
                let (w, h) = base_place::footprint_turned(module, turn).unwrap();
                let mut all = Rect::NOTHING;
                for p in panel_layout::places(module) {
                    let b = turned_box(module, &p, turn).unwrap();
                    assert!(b.min.x >= -1e-4 && b.min.y >= -1e-4 && b.max.x <= f32::from(w) + 1e-4 && b.max.y <= f32::from(h) + 1e-4, "{module:?} {turn} {}: {b:?}", p.control);
                    all = all.union(b);
                }
                let whole = Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::new(f32::from(w), f32::from(h)));
                assert!((all.min - whole.min).length() < 1e-4 && (all.max - whole.max).length() < 1e-4, "{module:?} turn {turn}: {all:?} is not {w} by {h}");
                // Drawn: in its body, which is its cells a little in.
                let body = Rect::from_min_size(egui::pos2(10.0, 20.0), whole.size() * CELL).shrink(3.0);
                for p in panel_layout::places(module) {
                    let r = placed_control(body, (w, h), turned_box(module, &p, turn).unwrap());
                    assert!(body.contains_rect(r), "{module:?} turn {turn} {}: {r:?} outside {body:?}", p.control);
                }
            }
        }
        assert!(turned_box(Module::N4Pro, &key0, 0).is_none(), "not on the base");
    }

    /// A click on the button showing `text` in the line of a waiting picture, drawn: drawn once
    /// to find it, then the press and the release, as a hand does.
    fn click_in_picture_line(app: &mut SdrRemoteApp, text: &str) {
        let ctx = egui::Context::default();
        let screen = Some(Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1200.0, 400.0)));
        let mut at = None;
        for events in [Vec::new(), Vec::new(), vec!["press"], vec!["release"]] {
            let events = events
                .into_iter()
                .filter_map(|e| at.map(|pos| (e, pos)))
                .flat_map(|(e, pos)| [egui::Event::PointerMoved(pos), egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: e == "press", modifiers: Default::default() }])
                .collect();
            let out = ctx.run(egui::RawInput { screen_rect: screen, events, ..Default::default() }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| app.render_dropped_picture(ui));
            });
            let found = out.shapes.iter().find_map(|c| match &c.shape {
                egui::Shape::Text(t) if t.galley.text() == text => Some(t.visual_bounding_rect().center()),
                _ => None,
            });
            // Drawn until the click takes the line away.
            at = at.or(found);
            assert!(at.is_some(), "{text} drawn");
        }
    }

    /// The line of a waiting picture drawn once, with `events`: the texts drawn.
    fn picture_line_texts(app: &mut SdrRemoteApp, events: Vec<egui::Event>) -> Vec<String> {
        let ctx = egui::Context::default();
        let out = ctx.run(egui::RawInput { events, ..Default::default() }, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| app.render_dropped_picture(ui));
        });
        out.shapes.iter().filter_map(|c| match &c.shape {
            egui::Shape::Text(t) => Some(t.galley.text().to_string()),
            _ => None,
        }).collect()
    }

    /// A picture let go on the drawing waits for the click on its control and becomes the picture
    /// that control shows of its own, made an icon, under the name the panel looks it up by: a
    /// function's key, a layer key's layer, a group key's group, and a key's own text before its
    /// function; in the layer the window is in. A control that shows none refuses it and it keeps
    /// waiting, and so does a name Windows keeps for a device. A picture there already asks: a click
    /// does not replace it, the drawn button Replace does, the drawn Cancel and Esc let it be; a file
    /// let go while it asks leaves the question if it is refused and takes its place if it is a
    /// picture. A file that is no picture, too large, or larger than a file is taken (each in words
    /// of its own, drawn under the waiting one) is refused and leaves a waiting one waiting; a
    /// picture let go replaces it and the note. Closing the window lets a waiting one be. Twice,
    /// without starting again. And the window takes what is let go on it and draws its line.
    #[test]
    fn a_picture_let_go_is_put_on_the_control_clicked() {
        let file = crate::ui::radio_function_record::settings_file();
        let (mut app, _sent) = crate::ui::radio_function_record::app(&file);
        let dir = std::env::temp_dir().join(format!("tl-picture-drop-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (icons, sources) = (dir.join("icons"), dir.join("from"));
        std::fs::create_dir_all(&sources).unwrap();
        image::RgbaImage::from_pixel(200, 100, image::Rgba([200, 0, 0, 255])).save_with_format(sources.join("wide.png"), image::ImageFormat::Png).unwrap();
        image::RgbImage::from_pixel(8, 8, image::Rgb([0, 0, 200])).save_with_format(sources.join("small.jpg"), image::ImageFormat::Jpeg).unwrap();
        std::fs::write(sources.join("notes.txt"), "not a picture").unwrap();
        let most = sdr_remote_surface::render::ICON_SOURCE_MAX;
        image::GrayImage::new(most + 1, 1).save_with_format(sources.join("huge.png"), image::ImageFormat::Png).unwrap();
        std::fs::File::create(sources.join("big.png")).unwrap().set_len(PICTURE_FILE_MAX + 1).unwrap();
        app.surface_icon_dir = Some(icons.clone());
        app.surface_icons = crate::ui::surface_icons::IconShelf::reading_now(icons.clone());
        let (config, unread) = SurfaceConfig::parse(
            "masterhub:P1:key0:ptt\nlayerkey:P1:key2:RX1-extra\nmasterhub:P1:key3:rx1_audio\ninverse:P1:key3:Mute\n\
             group:Contest:P1:key4\nmasterhub:P1:key5:tuner_tune\nin:L2:masterhub:P1:key5:rf2k_operate\n\
             layerkey:P1:key7:menu\nin:menu:layerkey:P1:key8:menu/RX1\nin:menu/RX1:layerkey:P1:key6:menu/RX1/Extra\n\
             group:Com1:P1:key9\n",
        );
        assert!(unread.is_empty(), "{unread:?}");
        app.surface_config = config;
        app.surface_modules = vec![("P1".into(), Module::Keypad, true)];
        let drop = |app: &mut SdrRemoteApp, name: &str| app.surface_take_dropped(&[egui::DroppedFile { path: Some(sources.join(name)), ..Default::default() }]);
        let size = |name: &str| image::open(icons.join(format!("{name}.png"))).map(|i| (i.width(), i.height())).ok();
        let waiting = |app: &SdrRemoteApp| app.surface_window.picture.as_ref().map(|p| p.name.clone());
        let (replace, cancel) = (rust_i18n::t!("screen_window_picture_replace").to_string(), rust_i18n::t!("screen_cancel").to_string());
        let wide = Some((sdr_remote_surface::render::ICON_MAX, sdr_remote_surface::render::ICON_MAX / 2));
        for pass in 0..2 {
            let _ = std::fs::remove_dir_all(&icons);
            app.surface_icons.refresh();
            app.surface_layers.remove(&app.surface_shown_panel.clone());
            // Refused, and a waiting picture keeps waiting; a picture replaces it.
            drop(&mut app, "notes.txt");
            assert!(waiting(&app).is_none() && app.surface_window.picture_note.contains("notes.txt"), "pass {pass}: no picture");
            drop(&mut app, "small.jpg");
            drop(&mut app, "notes.txt");
            assert_eq!(waiting(&app).as_deref(), Some("small.jpg"), "pass {pass}: a file refused leaves it waiting");
            let note = app.surface_window.picture_note.clone();
            assert!(picture_line_texts(&mut app, Vec::new()).contains(&note), "pass {pass}: the note drawn under it");
            drop(&mut app, "huge.png");
            let too_large = rust_i18n::t!("screen_window_picture_too_large", name = "huge.png", w = most + 1, h = 1, most = most).to_string();
            assert_eq!((waiting(&app).as_deref(), app.surface_window.picture_note.as_str()), (Some("small.jpg"), too_large.as_str()), "pass {pass}: too large, in its own words");
            drop(&mut app, "big.png");
            let big = rust_i18n::t!("screen_window_picture_file_too_large", name = "big.png", most = PICTURE_FILE_MAX >> 20).to_string();
            assert_eq!((waiting(&app).as_deref(), app.surface_window.picture_note.as_str()), (Some("small.jpg"), big.as_str()), "pass {pass}: a file too large, in its own words");
            drop(&mut app, "wide.png");
            assert!(waiting(&app).as_deref() == Some("wide.png") && app.surface_window.picture_note.is_empty(), "pass {pass}: a picture replaces it and the note");
            // No line: no picture of its own.
            app.surface_window_click("P1", "key1");
            assert!(waiting(&app).is_some(), "pass {pass}: still waits after a control without a line");
            assert_eq!(app.surface_window.picture_note, rust_i18n::t!("screen_window_picture_no_function").to_string(), "pass {pass}");
            // A name Windows keeps for a device.
            app.surface_window_click("P1", "key9");
            assert!(waiting(&app).is_some() && app.surface_window.picture_note == rust_i18n::t!("screen_window_picture_bad_name", file = "com1.png").to_string(), "pass {pass}: {}", app.surface_window.picture_note);
            assert!(!icons.join("com1.png.part").exists(), "pass {pass}: nothing written for it");
            // Each kind under the panel's name for it; a layer below another by its last name.
            for (control, name) in [("key0", "ptt"), ("key2", "rx1-extra"), ("key3", "mute"), ("key4", "contest")] {
                if waiting(&app).is_none() {
                    drop(&mut app, "wide.png");
                }
                app.surface_window_click("P1", control);
                assert_eq!(size(name), wide, "pass {pass}: {control} as {name}.png");
                assert!(waiting(&app).is_none(), "pass {pass}: {control}, no longer waits");
            }
            assert_eq!(size(RadioFunction::Rx1Audio.config_key()), None, "pass {pass}: the own text before the function");
            // In the layer the window is in.
            app.surface_layers.insert(app.surface_shown_panel.clone(), "L2".to_string());
            drop(&mut app, "wide.png");
            app.surface_window_click("P1", "key5");
            assert_eq!((size("rf2k_operate"), size("tuner_tune")), (wide, None), "pass {pass}: the layer's function");
            // A layer under another by its last name, as its key shows it.
            app.surface_layers.insert(app.surface_shown_panel.clone(), "menu/RX1".to_string());
            drop(&mut app, "wide.png");
            app.surface_window_click("P1", "key6");
            assert_eq!(size("extra"), wide, "pass {pass}: menu/RX1/Extra as extra.png");
            app.surface_layers.remove(&app.surface_shown_panel.clone());
            assert!(!std::fs::read_dir(&icons).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().ends_with(sdr_remote_logic::panel_icons::PART_SUFFIX)), "pass {pass}: no part left");
            // There already: asks; a file refused while it asks leaves the question, a picture takes
            // its place; Esc lets it be.
            app.surface_icons.refresh();
            let asks = |app: &SdrRemoteApp| app.surface_window.picture.as_ref().and_then(|p| p.replace.clone());
            drop(&mut app, "small.jpg");
            app.surface_window_click("P1", "key0");
            drop(&mut app, "notes.txt");
            assert_eq!((asks(&app).as_deref(), waiting(&app).as_deref()), (Some("ptt"), Some("small.jpg")), "pass {pass}: refused while it asks");
            drop(&mut app, "wide.png");
            assert_eq!((asks(&app), waiting(&app).as_deref()), (None, Some("wide.png")), "pass {pass}: a picture while it asks");
            app.surface_window_click("P1", "key0");
            assert_eq!(asks(&app).as_deref(), Some("ptt"), "pass {pass}: asks again");
            let esc = egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() };
            picture_line_texts(&mut app, vec![esc]);
            assert!(waiting(&app).is_none() && size("ptt") == wide, "pass {pass}: Esc lets it be");
            // A click does not replace it, Cancel lets it be, Replace does.
            for answer in [&cancel, &replace] {
                drop(&mut app, "small.jpg");
                for click in 0..2 {
                    app.surface_window_click("P1", "key0");
                    assert_eq!(app.surface_window.picture.as_ref().and_then(|p| p.replace.clone()).as_deref(), Some("ptt"), "pass {pass}, click {click}: asks");
                    assert_eq!(size("ptt"), wide, "pass {pass}, click {click}: a click does not replace it");
                }
                click_in_picture_line(&mut app, answer);
                assert!(waiting(&app).is_none(), "pass {pass}: {answer}, no longer waits");
            }
            assert_eq!(size("ptt"), Some((8, 8)), "pass {pass}: Replace replaced it, Cancel did not");
            // The window closed lets a waiting one be.
            drop(&mut app, "wide.png");
            app.close_surface_window();
            assert!(waiting(&app).is_none() && app.surface_window.picture_note.is_empty(), "pass {pass}: the window closed lets it be");
            app.surface_window_click("P1", "key0");
            assert_eq!(size("ptt"), Some((8, 8)), "pass {pass}: a click after that puts nothing");
        }
        let _ = std::fs::remove_dir_all(&dir);
        // The window, which no test draws whole: what is let go on it is taken, the line is drawn,
        // and every control is clickable while a picture waits.
        let window = sdr_remote_core::source_text::production_code(include_str!("window.rs"));
        assert_eq!(window.matches("self.surface_take_dropped(&dropped);").count(), 1, "what is let go on the drawing");
        assert_eq!(window.matches("self.render_dropped_picture(ui);").count(), 1, "its line, with Replace and Cancel");
        assert_eq!(window.matches("let picking = self.surface_window.picture.is_some()\n            || self.surface_picking_carousel.is_some()").count(), 1, "every control clickable while one waits");
    }

    /// The modules of the base drawn where they lie, as the base lies: each body at its spot and as
    /// big as its cells turned, a little in, inside the base and none over another. Two measured
    /// layouts, one with a module lying turned; two frames each, the same. Every control drawn
    /// inside its module's body. A module not on the base stands right beside it, after the place a
    /// module on the base has in the file, and the others on the base take no place there. A
    /// roller drawn as its drum, lying or standing as its module lies, with its five ribs and what
    /// it does (picture and text) in the middle of it. A turning control that shows on a screen
    /// outlined in the colour of that screen's border, the others grey.
    #[test]
    fn the_modules_of_the_base_are_drawn_where_they_lie() {
        let file = crate::ui::radio_function_record::settings_file();
        let (mut app, _sent) = crate::ui::radio_function_record::app(&file);
        let dir = std::env::temp_dir().join(format!("tl-roller-drawn-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let img = image::RgbaImage::from_pixel(8, 8, image::Rgba([200, 0, 0, 255]));
        img.save_with_format(dir.join(format!("{}.png", sdr_remote_surface::RadioFunction::VfoAVolume.config_key())), image::ImageFormat::Png).unwrap();
        app.surface_icons = crate::ui::surface_icons::IconShelf::reading_now(dir.clone());
        app.surface_icons.refresh();
        let (config, unread) = sdr_remote_surface::mapping::SurfaceConfig::parse(
            "masterhub:R1:roller0:vfo_a_volume\nmasterhub:K1:knob0:vfo_a_volume\ndisplay:K1:knob0:P1:key1\nmasterhub:R1:roller1:vfo_b_volume\ndisplay:R1:roller1:P1:key2\n\
             masterhub:K2:knob0:vfo_b_volume\ndisplay:K2:knob0:P1:key3\n",
        );
        assert!(unread.is_empty(), "{unread:?}");
        app.surface_config = config;
        // The ports inside the base of contacts 5, 7, 14, 16, 17 and 27 (as measured on the base).
        let layouts: [[(&str, Module, &[u8]); 4]; 2] = [
            // As they hung from the phone: knob on 5, dial on 7, roller on 14, keypad on 16.
            [("P1", Module::Keypad, &[2, 2]), ("K1", Module::Knob, &[1, 4, 3]), ("D1", Module::Dial, &[1, 3, 4]), ("R1", Module::Roller, &[1, 1, 4])],
            // blind1: dial on 5, knob on 7, roller on 17, keypad on 27.
            [("P1", Module::Keypad, &[1, 2, 2]), ("K1", Module::Knob, &[1, 3, 4]), ("D1", Module::Dial, &[1, 4, 3]), ("R1", Module::Roller, &[2, 3])],
        ];
        let (columns, rows) = base_place::base_size();
        let mut turned = false;
        app.surface_config.set_spot("K1", 0, 0);
        for layout in layouts {
            // F1 and K2 have no ports: not on the base. After those on the base in the list, which
            // take no place beside it; K2 is a coupled knob drawn loose.
            let base = ("B1".to_string(), Module::Base, true);
            let fader = ("F1".to_string(), Module::Fader, true);
            let loose_knob = ("K2".to_string(), Module::Knob, true);
            app.surface_modules = std::iter::once(base).chain(layout.iter().map(|(s, m, _)| (s.to_string(), *m, true))).chain([fader, loose_knob]).collect();
            let ports = Ok(std::iter::once(("B1".to_string(), vec![1, 1, 1, 4, 4])).chain(layout.iter().map(|(s, _, inside)| (s.to_string(), [1, 1].iter().chain(inside.iter()).copied().collect()))).collect());
            app.surface_memory.base_spots = sdr_remote_logic::panel_base::spots_of(&app.surface_modules, &ports);
            let panel = app.surface_panel("P1");
            let ctx = egui::Context::default();
            let mut frames = Vec::new();
            let mut shapes = Vec::new();
            for _ in 0..2 {
                let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::new(2000.0, 2000.0))), ..Default::default() };
                let out = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| app.render_panel_modules(ui, &panel));
                });
                frames.push(app.surface_window.bodies.clone());
                shapes = out.shapes.into_iter().map(|c| c.shape).collect::<Vec<_>>();
            }
            assert_eq!(frames[0], frames[1], "two frames the same");
            // The border of a screen, as the panel draws it.
            let layer = app.surface_shown_layer();
            let here = app.surface_modules.clone();
            let pairs = sdr_remote_logic::panel_leds::couplings(&app, &here, &sdr_remote_logic::panel_leds::panel_links(&app, &here, layer.as_deref()), layer.as_deref());
            let border = |screen: &str| sdr_remote_logic::panel_leds::screen_colour(&pairs, "P1", screen).map(|[r, g, b]| Color32::from_rgb(r, g, b)).unwrap_or_else(|| panic!("{screen} has a border"));
            assert!(border("key1") != border("key2") && border("key2") != border("key3") && border("key1") != border("key3"), "three colours");
            // The width written as a number: it is a choice, not reckoned from anything.
            let outline = |s: &str, control: &str| match (s, control) {
                ("K1", "knob0") => Stroke::new(2.0, border("key1")),
                ("R1", "roller1") => Stroke::new(2.0, border("key2")),
                ("K2", "knob0") => Stroke::new(2.0, border("key3")),
                _ => Stroke::new(1.0, Color32::from_gray(90)),
            };
            let rings_at = |r: Rect| -> Vec<Stroke> {
                shapes.iter().filter_map(|x| match x {
                    egui::Shape::Circle(c) if c.center == r.center() && c.stroke.width > 0.0 => Some(c.stroke),
                    _ => None,
                }).collect()
            };
            let bodies = &frames[0];
            assert_eq!(bodies.len(), 6, "{bodies:?}");
            let spot = |s: &str| app.surface_memory.base_spots[s].unwrap().1;
            // The fader and the loose knob, drawn after those on the base; the base's top left from
            // the keypad's body.
            let (fader, loose, bodies) = (bodies[4], bodies[5], &bodies[..4]);
            let r = ctx.read_response(Id::new(("panel_control", "K2", "knob0"))).expect("K2 knob0 drawn").rect;
            assert!(loose.contains_rect(r), "the loose knob's knob in its body: {r:?} {loose:?}");
            assert_eq!(rings_at(r), [outline("K2", "knob0")], "the loose knob: its outline");
            let first = spot("P1");
            let plate = bodies[0].min - Vec2::splat(3.0) - Vec2::new(f32::from(first.column), f32::from(first.row)) * CELL;
            let beside = plate.x + f32::from(columns) * CELL + f32::from(GAP) * SPOT;
            let after_the_knob = ((panel_layout::size(Module::Knob).0 * 4.0).ceil() + f32::from(GAP)) * SPOT;
            assert!((fader.min.x - (beside + after_the_knob)).abs() < 1e-3, "the fader right after the knob's place in the file: {fader:?}, beside the base at {beside}");
            for (i, (s, module, _)) in layout.iter().enumerate() {
                let at = spot(s);
                let (w, h) = base_place::footprint_turned(*module, at.turn).unwrap();
                turned |= at.turn % 2 == 1;
                let cells = Rect::from_min_size(plate + Vec2::new(f32::from(at.column), f32::from(at.row)) * CELL, Vec2::new(f32::from(w), f32::from(h)) * CELL);
                assert_eq!(bodies[i], cells.shrink(3.0), "{s}: {at:?}");
                for p in panel_layout::places(*module) {
                    let id = Id::new(("panel_control", *s, &p.control));
                    let r = ctx.read_response(id).unwrap_or_else(|| panic!("{s} {} not drawn", p.control)).rect;
                    assert!(bodies[i].contains_rect(r), "{s} {} drawn at {r:?}, outside {:?}", p.control, bodies[i]);
                    let what = format!("{s} {} turn {}", p.control, at.turn);
                    if p.control.starts_with("roller") {
                        // roller0's function has a picture, roller1's none.
                        let shows = if p.control == "roller0" { (1, 1) } else { (0, 1) };
                        roller_drawn(&shapes, r, shows, outline(s, &p.control), &what);
                    }
                    if matches!(p.kind, ControlKind::Relative) && !p.control.starts_with("roller") {
                        assert_eq!(rings_at(r), [outline(s, &p.control)], "{what}: its outline");
                    }
                }
                assert!(at.column + w <= columns && at.row + h <= rows, "{s} on the base");
                for (j, other) in bodies.iter().enumerate() {
                    assert!(i == j || !bodies[i].intersects(*other), "{s} over another");
                }
            }
        }
        assert!(turned, "a module lying a quarter turned");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// In what was drawn, a roller in its box `r`: its drum, a pill, filled and outlined with
    /// `outline`, its five ribs in the colour of ribs, and what it does (`shows`: how many pictures
    /// and texts) on the drum, in its middle.
    fn roller_drawn(shapes: &[egui::Shape], r: Rect, shows: (usize, usize), outline: Stroke, what: &str) {
        let drum = roller_drum(r);
        let pill = egui::Rounding::same(drum.width().min(drum.height()) / 2.0);
        let rects: Vec<Stroke> = shapes.iter().filter_map(|s| match s {
            egui::Shape::Rect(x) if x.rect == drum && x.rounding == pill => Some(x.stroke),
            _ => None,
        }).collect();
        assert_eq!(rects.len(), 2, "{what}: the drum, a pill, filled and outlined");
        assert!(rects.contains(&outline), "{what}: outlined {outline:?}: {rects:?}");
        let rib = egui::epaint::ColorMode::Solid(crate::ui::spectrum::compose_colour(RIB_RGBA));
        let want = roller_ribs(drum);
        let ribs = shapes.iter().filter(|s| matches!(s, egui::Shape::LineSegment { points, stroke } if stroke.color == rib && want.contains(points))).count();
        assert_eq!(ribs, 5, "{what}: its ribs");
        for line in &want {
            assert!(shapes.iter().any(|s| matches!(s, egui::Shape::LineSegment { points, stroke } if stroke.color == rib && points == line)), "{what}: rib {line:?}");
        }
        let inside = |s: &egui::Shape| r.contains_rect(s.visual_bounding_rect());
        let on_drum = |s: &egui::Shape| drum.contains_rect(s.visual_bounding_rect());
        let pictures: Vec<_> = shapes.iter().filter(|s| matches!(s, egui::Shape::Mesh(m) if m.texture_id != egui::TextureId::default()) && inside(s)).collect();
        let texts: Vec<_> = shapes.iter().filter(|s| matches!(s, egui::Shape::Text(t) if !t.galley.text().is_empty()) && inside(s)).collect();
        assert_eq!((pictures.len(), texts.len()), shows, "{what}: what it does");
        assert!(pictures.iter().chain(&texts).all(|s| on_drum(s)), "{what}: on the drum {drum:?}: {:?}", pictures.iter().chain(&texts).map(|s| s.visual_bounding_rect()).collect::<Vec<_>>());
        if let Some(block) = pictures.iter().chain(&texts).map(|s| s.visual_bounding_rect()).reduce(|a, b| a.union(b)) {
            assert!((block.center() - drum.center()).length() < 1.0, "{what}: in the middle of {drum:?}: {block:?}");
        }
    }

    /// A roller's drum as reckoned: nearly as long as its box, thinner across, standing when the box
    /// stands, with its five ribs along it, evenly across it, none on its edge. A knob and a dial
    /// round, a key and a swipe square. (That it is drawn so: `roller_drawn`.)
    #[test]
    fn a_rollers_drum_and_ribs_are_reckoned() {
        let shape = |m: Module, c: &str| control_shape(&panel_layout::places(m).into_iter().find(|p| p.control == c).unwrap());
        assert_eq!(shape(Module::Roller, "roller0"), Shape::Roller);
        assert_eq!(shape(Module::Roller, "roller1"), Shape::Roller);
        assert_eq!(shape(Module::Knob, "knob0"), Shape::Round);
        assert_eq!(shape(Module::Dial, "dial"), Shape::Round);
        assert_eq!(shape(Module::Keypad, "key0"), Shape::Square);
        assert_eq!(shape(Module::N4Pro, "swipe"), Shape::Square);
        for (w, h) in [(200.0, 80.0), (80.0, 200.0)] {
            let r = Rect::from_min_size(egui::pos2(10.0, 20.0), Vec2::new(w, h));
            let drum = roller_drum(r);
            assert!(r.contains_rect(drum) && (drum.center() - r.center()).length() < 1e-3, "{drum:?} in {r:?}");
            let (long, short) = if w > h { (drum.width(), drum.height()) } else { (drum.height(), drum.width()) };
            assert!((long - 196.0).abs() < 1e-3 && (short - 56.0).abs() < 1e-3, "{w}x{h}: {drum:?}");
            let ribs = roller_ribs(drum);
            // Five, evenly across the drum, none on its edge.
            let across: Vec<f32> = ribs.iter().map(|[a, _]| if w > h { a.y - drum.top() } else { a.x - drum.left() }).collect();
            assert_eq!(across.len(), 5);
            for (i, d) in across.iter().enumerate() {
                assert!((d - short * (i + 1) as f32 / 6.0).abs() < 1e-3, "{w}x{h}: rib {i} at {d}");
            }
            for [a, b] in ribs {
                assert!(drum.contains(a) && drum.contains(b), "{a:?} {b:?} in {drum:?}");
                assert!(if w > h { a.y == b.y } else { a.x == b.x }, "along the drum");
                assert!(((b - a).length() - (long - short)).abs() < 1e-3, "between its round ends: {a:?} {b:?}");
            }
        }
    }

    /// A picture turned a quarter clockwise shows its bottom left at the top left, and turned
    /// none as it is.
    #[test]
    fn a_turned_picture_goes_clockwise() {
        assert_eq!(picture_corner(0.0, 0.0, 0), egui::pos2(0.0, 0.0));
        assert_eq!(picture_corner(0.0, 0.0, 1), egui::pos2(0.0, 1.0));
        assert_eq!(picture_corner(1.0, 0.0, 1), egui::pos2(0.0, 0.0));
        assert_eq!(picture_corner(0.0, 0.0, 2), egui::pos2(1.0, 1.0));
        assert_eq!(picture_corner(0.0, 0.0, 3), egui::pos2(1.0, 0.0));
    }

    /// Two panels, each with a coupling: what is drawn on one is its own coupling only, in the
    /// colour it would have alone, so another panel's coupling neither shows nor shifts it; the
    /// drawing reckons them so, of its own modules.
    #[test]
    fn a_panel_draws_its_own_couplings_only() {
        let file = crate::ui::radio_function_record::settings_file();
        let (mut app, _sent) = crate::ui::radio_function_record::app(&file);
        let (config, unread) = sdr_remote_surface::mapping::SurfaceConfig::parse(
            "masterhub:K1:knob0:drive\ndisplay:K1:knob0:P1:key1\nn4pro:N4:knob2:ultrabeam_step\ndisplay:N4:knob2:N4:strip2\n",
        );
        assert!(unread.is_empty(), "{unread:?}");
        app.surface_config = config;
        app.surface_modules = vec![("P1".to_string(), Module::Keypad, true), ("K1".to_string(), Module::Knob, true), ("N4".to_string(), Module::N4Pro, true)];
        let (hub, n4) = (app.surface_panel("K1"), app.surface_panel("N4"));
        assert_ne!(hub, n4);
        for pass in 0..2 {
            let on_hub = app.panel_couplings(&hub, None);
            let on_n4 = app.panel_couplings(&n4, None);
            let links = |c: &[(sdr_remote_logic::panel_leds::Link, [u8; 3])]| c.iter().map(|(l, _)| format!("{}:{}:{}:{}", l.0, l.1, l.2, l.3)).collect::<Vec<_>>();
            assert_eq!(links(&on_hub), ["K1:knob0:P1:key1"], "pass {pass}");
            assert_eq!(links(&on_n4), ["N4:knob2:N4:strip2"], "pass {pass}");
            assert_eq!(on_hub[0].1, on_n4[0].1, "pass {pass}: each the first colour of its own panel");
        }
        // And the drawing takes the couplings and the modules of its own panel.
        let window = sdr_remote_core::source_text::production_code(include_str!("window.rs"));
        assert_eq!(window.matches("let pairs = self.panel_couplings(panel, layer.as_deref());").count(), 1, "the couplings of its own panel");
        assert_eq!(window.matches("surface_modules_of(panel)").count(), 2, "the modules of its own panel, drawn and coupled");
    }

    /// The layer carousel of a panel's drawing is that of its own modules that can have one: on the
    /// MasterHub the knob module's and the dial's, each by its name, not the keypad's; one on the
    /// N4. Drawn twice, the same.
    #[test]
    fn a_panel_sets_up_the_carousels_of_its_own_modules() {
        let file = crate::ui::radio_function_record::settings_file();
        let (mut app, _sent) = crate::ui::radio_function_record::app(&file);
        app.surface_modules = vec![
            ("K1".to_string(), Module::Knob, true),
            ("D1".to_string(), Module::Dial, true),
            ("P1".to_string(), Module::Keypad, true),
            ("N4".to_string(), Module::N4Pro, true),
        ];
        let (hub, n4) = (app.surface_panel("K1"), app.surface_panel("N4"));
        let title = rust_i18n::t!("screen_carousel").to_string();
        let ctx = egui::Context::default();
        for (panel, want) in [(hub, vec![format!("{title} {}", app.module_shown("K1")), format!("{title} {}", app.module_shown("D1"))]), (n4, vec![title.clone()])] {
            for frame in 0..2 {
                let out = ctx.run(egui::RawInput::default(), |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| app.render_carousel_setup(ui, &panel, &[]));
                });
                let shown: Vec<String> = out.shapes.iter().filter_map(|c| match &c.shape {
                    egui::Shape::Text(t) if t.galley.text().starts_with(&title) => Some(t.galley.text().to_string()),
                    _ => None,
                }).collect();
                assert_eq!(shown, want, "{panel}, frame {frame}");
            }
        }
    }

    /// A key clicked in the drawing while one is chosen for a carousel: the screen it shows on, or
    /// the key that switches it, and the choice is over; a key of another panel or one without a
    /// screen leaves it open with a note. Twice, without anything in between. The window closed
    /// while a key is being chosen ends the choice: a click after it is opened again chooses nothing.
    #[test]
    fn a_key_clicked_in_the_drawing_becomes_the_carousel_s_screen_or_switch() {
        let file = crate::ui::radio_function_record::settings_file();
        let (mut app, _sent) = crate::ui::radio_function_record::app(&file);
        app.surface_modules = vec![("K1".to_string(), Module::Knob, true), ("P1".to_string(), Module::Keypad, true), ("N4".to_string(), Module::N4Pro, true)];
        assert!(app.surface_config.set_carousel("masterhub", "K1", "knob0", &["A".to_string(), "B".to_string()]));
        for pass in 0..2 {
            for (pick, key, want) in [(super::super::CarouselPick::Show, "key1", "show"), (super::super::CarouselPick::Switch, "key2", "switch")] {
                app.surface_picking_carousel = Some(("K1".to_string(), pick));
                app.surface_window_click("N4", "key0");
                assert!(app.surface_picking_carousel.is_some() && !app.surface_learn_note.is_empty(), "pass {pass}: another panel's key");
                app.surface_window_click("K1", "knob1");
                assert!(app.surface_picking_carousel.is_some(), "pass {pass}: a knob");
                app.surface_window_click("P1", key);
                assert!(app.surface_picking_carousel.is_none() && app.surface_learn_note.is_empty(), "pass {pass} {want}");
            }
            let c = app.surface_config.carousel_of("K1").unwrap();
            assert_eq!(c.display, Some(("P1".to_string(), "key1".to_string())), "pass {pass}");
            assert_eq!(c.switch, Some(("P1".to_string(), "key2".to_string())), "pass {pass}");
        }
        app.surface_config.set_in(None, "masterhub", "P1", "key3", sdr_remote_surface::RadioFunction::BandUp);
        for pass in 0..2 {
            for pick in [super::super::CarouselPick::Show, super::super::CarouselPick::Switch] {
                app.surface_window_open = true;
                app.surface_picking_carousel = Some(("K1".to_string(), pick));
                app.close_surface_window();
                assert!(app.surface_picking_carousel.is_none(), "pass {pass} {pick:?}: closed");
                app.surface_window_open = true;
                let before = app.surface_config.clone();
                app.surface_window_click("P1", "key3");
                assert_eq!(app.surface_config, before, "pass {pass} {pick:?}: the click after it chose nothing");
            }
        }
    }

    /// The names Windows keeps for a device, in any case, and no other.
    #[test]
    fn a_device_name_is_known() {
        for kept in ["con", "CON", "prn", "aux", "nul", "com1", "COM9", "lpt3"] {
            assert!(is_a_device_name(kept), "{kept}");
        }
        for free in ["ptt", "contest", "com", "comx", "com10", "console", "nul-2", "lpt"] {
            assert!(!is_a_device_name(free), "{free}");
        }
    }

    /// The Layer carousel and the Swipe carousel of an N4 Pro stand with an empty line between
    /// them: from the lowest of the first row (its buttons too) to the second's head, at least a
    /// line of text high. Drawn twice, the same.
    #[test]
    fn the_two_carousels_have_a_line_between_them() {
        let file = crate::ui::radio_function_record::settings_file();
        let (mut app, _sent) = crate::ui::radio_function_record::app(&file);
        let (config, unread) = SurfaceConfig::parse("in:A:n4pro:N4:key0:ptt\nin:B:n4pro:N4:key0:ptt\ncarousel:n4pro:N4:knob0:off:A,B\n");
        assert!(unread.is_empty(), "{unread:?}");
        app.surface_config = config;
        app.surface_modules = vec![("N4".to_string(), Module::N4Pro, true)];
        let (layers, swipe) = (rust_i18n::t!("screen_window_carousel_order", serial = app.module_shown("N4")).to_string(), rust_i18n::t!("screen_window_place_order", layer = "base").to_string());
        let ctx = egui::Context::default();
        let mut gaps = Vec::new();
        for _ in 0..2 {
            let out = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| app.render_carousel_order(ui, "N4"));
            });
            let at = |text: &str| out.shapes.iter().find_map(|c| match &c.shape {
                egui::Shape::Text(t) if t.galley.text() == text => Some(t.visual_bounding_rect()),
                _ => None,
            }).unwrap_or_else(|| panic!("{text} drawn"));
            let (first, second) = (at(&layers), at(&swipe));
            // The lowest thing drawn above the second's head: the first's row with its buttons.
            let above = out.shapes.iter().map(|c| c.shape.visual_bounding_rect()).filter(|r| r.is_positive() && r.bottom() <= second.top()).map(|r| r.bottom()).fold(first.bottom(), f32::max);
            gaps.push((second.top() - above, first.height()));
        }
        assert_eq!(gaps[0], gaps[1], "two frames the same");
        let (gap, line) = gaps[0];
        assert!(gap >= line, "an empty line between the first row and the second: {gap} against a line of {line}");
    }

    /// The settings in the drawing of a panel are those of its own modules, with the PTT mode for
    /// every panel and the step of a knob. Drawn twice, the same.
    #[test]
    fn the_settings_of_a_panel_are_those_of_its_modules() {
        let file = crate::ui::radio_function_record::settings_file();
        let (mut app, _sent) = crate::ui::radio_function_record::app(&file);
        app.surface_modules = vec![("B1".to_string(), Module::Base, true), ("K1".to_string(), Module::Knob, true), ("N4".to_string(), Module::N4Pro, true)];
        let (hub, n4) = (app.surface_panel("K1"), app.surface_panel("N4"));
        let serials = ["B1", "K1", "N4"];
        let ctx = egui::Context::default();
        for (panel, want) in [(hub.as_str(), vec!["B1", "K1"]), (n4.as_str(), vec!["N4"])] {
            let mut frames = Vec::new();
            for _ in 0..2 {
                let out = ctx.run(egui::RawInput::default(), |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| app.render_surface_settings(ui, panel));
                });
                let texts: Vec<String> = out.shapes.into_iter().filter_map(|c| match c.shape {
                    egui::Shape::Text(t) => Some(t.galley.text().to_string()),
                    _ => None,
                }).collect();
                frames.push(texts);
            }
            assert_eq!(frames[0], frames[1], "{panel:?}: two frames the same");
            let shown: Vec<&str> = serials.iter().copied().filter(|s| frames[0].iter().any(|t| *t == app.module_shown(s))).collect();
            assert_eq!(shown, want, "{panel:?}");
            assert!(frames[0].iter().any(|t| t == "PTT:"), "{panel:?}: the PTT mode, for every panel");
            let step = rust_i18n::t!("screen_encoder_step").to_string();
            assert!(frames[0].iter().any(|t| *t == step), "{panel:?}: the knob step in the drawing");
        }
    }

    /// What the user sees of a panel names no serial and no control as the file has it: a module
    /// by its kind, with a letter only beside another of its kind (in the order of their serials,
    /// whatever order they came in), and a control by its kind and its number from 1. On the tab,
    /// in the drawing of each panel, in the settings and in the carousel's row. Twice, the same.
    #[test]
    fn the_screen_names_no_serial_and_no_control_as_the_file_has_it() {
        let file = crate::ui::radio_function_record::settings_file();
        let (mut app, _sent) = crate::ui::radio_function_record::app(&file);
        app.surface_modules = vec![("QX02".to_string(), Module::N4Pro, true), ("QX01".to_string(), Module::N4Pro, true), ("K1".to_string(), Module::Knob, true), ("P1".to_string(), Module::Keypad, true)];
        let n4 = sdr_remote_surface::n4pro::DEVICE;
        let hub = sdr_remote_surface::masterhub::DEVICE;
        assert!(app.surface_config.set_in(None, n4, "QX01", "key0", RadioFunction::BandUp));
        assert!(app.surface_config.set_in(None, n4, "QX02", "knob1", RadioFunction::VfoAVolume));
        assert!(app.surface_config.set_in(None, hub, "K1", "knob2", RadioFunction::VfoAVolume));
        assert!(app.surface_config.set_in(None, hub, "P1", "key3", RadioFunction::BandDown));
        assert!(app.surface_config.set_carousel(hub, "K1", "knob0", &["A".to_string(), "B".to_string()]));
        // Shown on a key and switched by another: the setup's rows and the wizard name both.
        assert!(app.surface_config.set_carousel_display("K1", Some(("P1".to_string(), "key5".to_string()))));
        assert!(app.surface_config.set_carousel_switch("K1", Some(("P1".to_string(), "key7".to_string()))));
        let name = |s: &str| format!("Stream Dock N4 Pro {s}");
        assert_eq!((app.module_shown("QX01"), app.module_shown("QX02")), (name("A"), name("B")), "in the order of their serials");
        assert_eq!((app.module_shown("K1"), app.module_shown("P1")), ("MasterHub 3 knobs".to_string(), "MasterHub 15 keys".to_string()), "one of its kind: no letter");
        // Not plugged in, only in the file: a panel of its own by the device of its lines, counted
        // with those of its kind that are here; a MasterHub module by its serial, as nothing else
        // tells it. Asked twice, the same.
        let mut away = app.surface_config.clone();
        assert!(away.set_in(None, n4, "QX00", "key1", RadioFunction::BandUp));
        assert!(away.set_in(None, hub, "K9", "knob1", RadioFunction::VfoAVolume));
        // One more away that has only a carousel in the file: known by it all the same.
        assert!(away.set_carousel(n4, "QX03", "knob0", &["A".to_string(), "B".to_string()]));
        let kept = std::mem::replace(&mut app.surface_config, away);
        for _ in 0..2 {
            assert_eq!(
                [app.module_shown("QX00"), app.module_shown("QX01"), app.module_shown("QX02"), app.module_shown("QX03")],
                [name("A"), name("B"), name("C"), name("D")],
                "an N4 Pro away counts with the two here, by a line or by a carousel"
            );
            assert_eq!(app.module_shown("K9"), "K9", "a MasterHub module away by its serial");
        }
        app.surface_config = kept;
        let panels = [app.surface_panel("QX01"), app.surface_panel("QX02"), app.surface_panel("K1")];
        // The last input, as the settings show it.
        sdr_remote_logic::panel_frame::PanelFrameHost::panel_input_seen(&mut app, "QX02", "knobpress3", sdr_remote_surface::InputValue::Press(true));
        let ctx = egui::Context::default();
        let mut frames = Vec::new();
        for _ in 0..2 {
            let mut texts = Vec::new();
            for panel in &panels {
                app.surface_shown_panel = panel.clone();
                // The wizard on K1's panel, at the question of its screen with one chosen.
                if *panel == app.surface_panel("K1") {
                    app.surface_carousel_wizard_start(Some("K1".into()), false);
                    let w = app.surface_carousel_wizard.as_mut().expect("runs");
                    w.step = super::super::wizard::WizardStep::Show;
                    w.display = Some(("P1".into(), "key5".into()));
                }
                let out = ctx.run(egui::RawInput::default(), |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            app.render_mapping_blocks(ui, panel, &[None, Some("A".into()), Some("B".into())]);
                            app.render_panel_modules(ui, panel);
                            app.render_surface_settings(ui, panel);
                            app.render_carousel_order(ui, "K1");
                            app.render_carousel_setup(ui, panel, &[]);
                            app.render_carousel_wizard(ui, &[]);
                        });
                    });
                });
                app.surface_carousel_wizard = None;
                texts.extend(out.shapes.into_iter().filter_map(|c| match c.shape {
                    egui::Shape::Text(t) => Some(t.galley.text().to_string()),
                    _ => None,
                }));
            }
            frames.push(texts);
        }
        assert_eq!(frames[0], frames[1], "two frames the same");
        let texts = &frames[0];
        // The list and the drawing are there: its rows name the controls as the user counts them.
        for shown in [name("A"), name("B"), "MasterHub 3 knobs".to_string(), super::super::control_shown("key0"), super::super::control_shown("knob2"), super::super::control_shown("key3"), format!("{} {}", name("B"), super::super::control_shown("knobpress3")), format!("MasterHub 15 keys {}", super::super::control_shown("key5")), format!("MasterHub 15 keys {}", super::super::control_shown("key7"))] {
            assert!(texts.iter().any(|t| t.contains(&shown)), "{shown} on screen: {texts:?}");
        }
        let chosen = format!("{} (MasterHub 15 keys {})", rust_i18n::t!("screen_carousel_choose_key"), super::super::control_shown("key5"));
        assert!(texts.contains(&chosen), "the wizard's choice of its screen: {chosen}");
        let raw = |word: &str| {
            let kind = word.trim_end_matches(|c: char| c.is_ascii_digit());
            ["QX01", "QX02", "K1", "P1", "dialpress"].contains(&word) || (kind.len() < word.len() && ["key", "knob", "knobpress", "strip", "fader", "roller", "button"].contains(&kind))
        };
        for t in texts {
            assert!(!t.split(|c: char| !c.is_ascii_alphanumeric()).any(raw), "{t:?} names a serial or a control as the file has it");
        }
        // What is not drawn until it is pointed at: the hover text of a control. Its one form.
        let window = sdr_remote_core::source_text::production_code(include_str!("window.rs"));
        assert_eq!(window.matches("resp.on_hover_text(format!(\"{} {}{at}{what}{off}\", self.module_shown(serial), super::control_shown(&p.control)));").count(), 1, "the hover text names them as the user does");
        assert_eq!(window.matches("on_hover_text(format!(").count(), 1, "and no other hover text names them");
    }

    /// The settings are one block, called in the drawing for its panel (the MIDI tab no longer
    /// draws them, since build 175); what they set is set nowhere else in the screens of the panels.
    #[test]
    fn the_settings_are_one_block_on_the_tab_and_in_the_drawing() {
        let tab = sdr_remote_core::source_text::production_code(include_str!("../surface_screen.rs"));
        let window = sdr_remote_core::source_text::production_code(include_str!("window.rs"));
        assert_eq!(tab.matches("self.render_surface_settings(ui, ").count(), 0, "not on the tab");
        assert_eq!(window.matches(".show(ui, |ui| self.render_surface_settings(ui, &shown_panel));").count(), 1, "in the drawing, in a scroll bar of its own");
        // Under its own fold, shut at first, and the call inside it.
        let fold = "fold_by_id(ui, Id::new(\"panel_window_settings\"), false,";
        assert_eq!(window.matches(fold).count(), 1, "shut, under its own fold");
        let inside = &window[window.find(fold).unwrap()..];
        assert!(inside[..inside.find("\n            });\n").unwrap()].contains("self.render_surface_settings(ui, &shown_panel)"), "the block inside the fold");
        assert_eq!(tab.matches("render_surface_settings(").count() + window.matches("render_surface_settings(").count(), 2, "one call and the block");
        let block = &tab[tab.find("fn render_surface_settings(").unwrap()..];
        let block = &block[..block.find("\n    }\n").unwrap()];
        for what in ["set_screen_brightness(", "base_ring = Some(", "ptt_toggle = ", "render_rf2k_antennas(ui)", "set_vibration(serial", "set_brightness(layer", "monospace(&self.surface_last_event)"] {
            let n = block.matches(what).count();
            assert!(n > 0, "{what} in the block");
            assert_eq!(tab.matches(what).count() + window.matches(what).count(), n, "{what} only in the block");
        }
    }

    /// The panel window minimised while it learns or chooses a carousel's key: that stops; a wizard
    /// running stops too, with nothing changed. Shown, each goes on; minimised with nothing waiting,
    /// nothing is let go (a PTT held on the panel stays), and a question about a change stays. Twice.
    #[test]
    fn the_panel_window_minimised_stops_what_waits_for_a_press() {
        let file = crate::ui::radio_function_record::settings_file();
        let (mut app, _sent) = crate::ui::radio_function_record::app(&file);
        app.surface_modules = vec![("P1".to_string(), Module::Keypad, true)];
        let ctx = egui::Context::default();
        let mut draw = |app: &mut SdrRemoteApp, minimised: bool| {
            let mut input = egui::RawInput::default();
            input.viewports.insert(egui::ViewportId::ROOT, egui::ViewportInfo { minimized: Some(minimised), ..Default::default() });
            let _ = ctx.run(input, |ctx| app.render_surface_drawing(ctx));
        };
        for pass in 0..2 {
            for what in ["learning", "a layer key", "a way back", "a screen", "a carousel's key"] {
                match what {
                    "learning" => app.surface_learning = true,
                    "a layer key" => app.surface_learning_layer_key = Some(super::super::LearningKey::Layer("X".into())),
                    "a way back" => app.surface_learning_back = Some("X".into()),
                    "a screen" => app.surface_picking_display = Some((None, "P1".into(), "key0".into())),
                    _ => app.surface_picking_carousel = Some(("P1".to_string(), super::super::CarouselPick::Show)),
                }
                draw(&mut app, false);
                assert!(app.surface_waits_for_a_press(), "pass {pass}: {what} goes on, shown");
                draw(&mut app, true);
                assert!(!app.surface_waits_for_a_press(), "pass {pass}: {what} stopped, minimised");
            }
            app.surface_shown_panel = app.surface_panel("P1");
            let before = app.surface_config.clone();
            for wizard in ["the carousel wizard", "the group wizard", "the carousel wizard on its own question"] {
                match wizard {
                    "the group wizard" => app.surface_group_wizard_start(None, false),
                    _ => app.surface_carousel_wizard_start(None, false),
                }
                let own_question = wizard.ends_with("own question");
                if own_question {
                    app.surface_cut_ask = Some(super::super::CutAsk { cut: super::super::WindowCut::RemoveLayer("menu".into()), panel: app.surface_shown_panel.clone(), before: before.clone(), stranded: Vec::new(), removed: Vec::new(), by_wizard: true });
                }
                let runs = |app: &SdrRemoteApp| app.surface_carousel_wizard.is_some() || app.surface_group_wizard.is_some();
                assert!(runs(&app), "pass {pass}: {wizard} started");
                draw(&mut app, false);
                assert!(runs(&app), "pass {pass}: {wizard} goes on, shown");
                app.ub_chosen = Some((14_100, std::time::Instant::now()));
                draw(&mut app, true);
                assert!(!runs(&app), "pass {pass}: {wizard} stopped, minimised");
                assert!(app.ub_chosen.is_some(), "pass {pass}: {wizard} stopped, nothing let go");
                assert_eq!(app.surface_cut_ask.is_some(), false, "pass {pass}: {wizard}: no question left (its own goes with it)");
                assert_eq!(app.surface_config, before, "pass {pass}: {wizard} stopped, nothing written");
                app.ub_chosen = None;
            }
            app.surface_cut_ask = Some(super::super::CutAsk { cut: super::super::WindowCut::RemoveLayer("menu".into()), panel: app.surface_shown_panel.clone(), before: before.clone(), stranded: Vec::new(), removed: Vec::new(), by_wizard: false });
            app.ub_chosen = Some((14_100, std::time::Instant::now()));
            draw(&mut app, true);
            assert!(app.ub_chosen.is_some(), "pass {pass}: nothing waited, nothing let go");
            assert!(app.surface_cut_ask.is_some(), "pass {pass}: the question stays");
            assert_eq!(app.surface_config, before, "pass {pass}: the file as it was");
            app.surface_cut_ask = None;
            app.ub_chosen = None;
        }
    }
}
