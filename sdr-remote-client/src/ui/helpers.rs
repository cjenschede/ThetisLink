// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;

/// The TX gain slider of Thetis and both Yaesu radios: in dB, from -24 to +30,
/// with one more position at the bottom that is off (a gain of zero). Takes and
/// gives the factor; returns (changed, done), done being the moment to save.
pub(crate) fn tx_gain_slider(ui: &mut egui::Ui, factor: &mut f32) -> (bool, bool) {
    use sdr_remote_logic::commands::{tx_gain_db, tx_gain_factor, TX_GAIN_DB_MAX, TX_GAIN_DB_MIN, TX_GAIN_OFF_DB};
    // Whole dB going in: egui rounds a stepped slider's value every frame and
    // reports that as a change, and on six positions the dB of a factor is a
    // float step off its whole number - a command to the engine every frame.
    let mut db = tx_gain_db(*factor).round();
    let off = rust_i18n::t!("dev_gain_off").to_string();
    let slider = egui::Slider::new(&mut db, TX_GAIN_OFF_DB..=TX_GAIN_DB_MAX)
        .step_by(1.0)
        .custom_formatter(move |v, _| if (v as f32) < TX_GAIN_DB_MIN { off.clone() } else { format!("{:+.0} dB", v) });
    let resp = ui.add_sized([140.0, 16.0], slider)
        .on_hover_text(rust_i18n::t!("dev_gain_hover").to_string());
    let scrolled = slider_wheel(ui, &resp, &mut db, TX_GAIN_OFF_DB..=TX_GAIN_DB_MAX, 1.0);
    let changed = resp.changed() || scrolled;
    if changed {
        *factor = tx_gain_factor(db);
    }
    (changed, resp.drag_stopped() || scrolled)
}

/// The slider of RIT and of XIT, in whole steps from 0; true when the operator moved it. Not a
/// stepped slider of egui: that one counts from the left end (-9999) and puts the value on its
/// step each time it is drawn, so 0 Hz became 1 Hz and an offset of the radio itself was changed.
pub(crate) fn rit_slider(ui: &mut egui::Ui, offset_hz: &mut i16) -> bool {
    use sdr_remote_logic::radio_function::{RIT_MAX_HZ, RIT_STEP_HZ};
    let range = -RIT_MAX_HZ..=RIT_MAX_HZ;
    let mut hz = *offset_hz;
    let slider = egui::Slider::new(&mut hz, range.clone()).clamping(egui::SliderClamping::Edits).suffix(" Hz").custom_formatter(|v, _| format!("{:+.0}", v));
    let resp = ui.add_sized([120.0, 16.0], slider);
    if resp.changed() {
        let steps = (hz as f32 / RIT_STEP_HZ as f32).round() as i16;
        *offset_hz = (steps * RIT_STEP_HZ).clamp(-RIT_MAX_HZ, RIT_MAX_HZ);
        return true;
    }
    slider_wheel(ui, &resp, offset_hz, range, RIT_STEP_HZ as f64)
}

/// The mic gain slider of a Yaesu radio: the same dB slider, on the factor that
/// reaches the chain, while the stored value stays a quarter of it (see
/// `YAESU_MIC_GAIN_SCALE`). One place for that scale on the desktop.
pub(crate) fn yaesu_mic_gain_slider(ui: &mut egui::Ui, stored: &mut f32) -> (bool, bool) {
    let scale = sdr_remote_logic::commands::YAESU_MIC_GAIN_SCALE;
    let mut factor = *stored * scale;
    let (changed, done) = tx_gain_slider(ui, &mut factor);
    if changed {
        *stored = factor / scale;
    }
    (changed, done)
}

/// Whether the space bar or the mouse button, which a PTT reads again every frame, is down in this
/// window or in one of `windows`, wherever the pointer is.
pub(crate) fn ptt_source_held(ctx: &egui::Context, windows: &[egui::ViewportId]) -> bool {
    let down = |i: &egui::InputState| i.key_down(egui::Key::Space) || i.pointer.primary_down();
    ctx.input(down) || windows.iter().any(|w| ctx.input_for(*w, down))
}

/// Whether the primary button is held down on the clickable part of this
/// button, for a button that acts while held (PTT, the long press of Power).
/// The clickable part, not the drawn rect: in a scrolled tab that rect slides
/// under the tab row, and a press there is not a press of this button. No
/// pointer is no press. Every held button on the desktop asks here.
///
/// A greyed-out button that is held still counts as held, on purpose: a held
/// control keeps asking to transmit, is refused while the transmitter is not
/// free and transmits when it is (see `PttIntent::want_tx`, which says why).
/// Reading grey as "let go" also ended the wait for a fresh press, and a Yaesu
/// that lost its USB during an over then keyed again every three seconds.
pub(crate) fn primary_down_on(ui: &egui::Ui, response: &egui::Response) -> bool {
    ui.input(|i| {
        i.pointer.primary_down()
            && i.pointer.interact_pos().map_or(false, |pos| response.interact_rect.contains(pos))
    })
}

/// Mouse-wheel support for a slider. Call this right AFTER `ui.add(slider)`
/// with the slider's Response and the same value/range: while the pointer is
/// over the slider, one wheel notch moves the value by `step` (clamped to
/// `range`). Returns true if the wheel changed the value, so the caller can
/// OR it with `resp.changed()` before sending its command. Kept as a post-hoc
/// helper (not a slider builder) so it composes with any slider config
/// (log scale, formatters, width) without lifetime churn.
pub(crate) fn slider_wheel<N: egui::emath::Numeric>(
    ui: &egui::Ui,
    resp: &egui::Response,
    value: &mut N,
    range: std::ops::RangeInclusive<N>,
    step: f64,
) -> bool {
    wheel_to(ui, resp, value, range, by_step(step))
}

/// The same for a logarithmic slider: one notch multiplies the value by
/// `ratio`, the other way divides it, so a notch up and a notch down come back
/// where they started (a step of a tenth of the value came back at 99%).
pub(crate) fn slider_wheel_ratio<N: egui::emath::Numeric>(
    ui: &egui::Ui,
    resp: &egui::Response,
    value: &mut N,
    range: std::ops::RangeInclusive<N>,
    ratio: f64,
) -> bool {
    wheel_to(ui, resp, value, range, by_ratio(ratio))
}

fn wheel_to<N: egui::emath::Numeric>(
    ui: &egui::Ui,
    resp: &egui::Response,
    value: &mut N,
    range: std::ops::RangeInclusive<N>,
    next: impl Fn(f64, f64) -> f64,
) -> bool {
    // Never scroll a disabled slider (display-only readouts stay put).
    if !resp.enabled() || !resp.hovered() {
        return false;
    }
    let scroll = ui.input(|i| i.raw_scroll_delta.y);
    if scroll == 0.0 {
        return false;
    }
    let dir = if scroll > 0.0 { 1.0 } else { -1.0 };
    match wheel_notch(value.to_f64(), dir, range.start().to_f64(), range.end().to_f64(), next) {
        Some(nv) => {
            *value = N::from_f64(nv);
            true
        }
        None => false,
    }
}

fn by_step(step: f64) -> impl Fn(f64, f64) -> f64 {
    move |cur, dir| cur + dir * step
}

fn by_ratio(ratio: f64) -> impl Fn(f64, f64) -> f64 {
    move |cur, dir| if dir > 0.0 { cur * ratio } else { cur / ratio }
}

/// One notch from `cur` (`dir` is +1 or -1), clamped to `lo..=hi`; `None` when
/// it does not move, at an edge, so nothing is sent or saved.
fn wheel_notch(cur: f64, dir: f64, lo: f64, hi: f64, next: impl Fn(f64, f64) -> f64) -> Option<f64> {
    let nv = next(cur, dir).clamp(lo, hi);
    ((nv - cur).abs() > f64::EPSILON).then_some(nv)
}

impl SdrRemoteApp {
    /// The name of the radio software behind the server, as every screen of
    /// the desktop says it: "hpsdr" or "Thetis" (one source,
    /// `sdr_remote_core::radio_software::name`).
    pub(super) fn radio_software_name(&self) -> &'static str {
        sdr_remote_core::radio_software::name(self.radio_name_is_hpsdr_rs)
    }
}

/// A group of settings behind an arrow - so what belongs together is seen to
/// belong together on a tab that keeps growing.
///
/// Every arrow is between two lines (`sdr_remote_theme::fold`, 2026-11-27):
/// the one above is drawn unless a line is directly above it already (a
/// `rule`, or the line under the group before), the one below is under the
/// last thing that belongs to the group.
///
/// The set of open groups goes in by value and comes back with a click
/// applied and saved (`FoldsOpen::toggle`), so the body can borrow whatever
/// it needs: `self.folds_open = settings_group(ui, self.folds_open, ...)`.
pub(super) fn settings_group(
    ui: &mut egui::Ui,
    groups: super::config::FoldsOpen,
    group: super::config::Fold,
    title: impl Into<egui::WidgetText>,
    body: impl FnOnce(&mut egui::Ui),
) -> super::config::FoldsOpen {
    settings_group_with(ui, groups, group, title, |_| (), body).0
}

/// The same arrow for a fold whose name is only known at run time - the
/// menu groups of a Yaesu, named by the radio (build 199). These cannot be a
/// `Fold`, so they are remembered in egui's memory for the run; `default_open`
/// is taken the first time the fold is drawn, not at the first click, so a
/// filter typed later does not open a group already seen. The body is
/// indented.
pub(super) fn fold_by_id(
    ui: &mut egui::Ui,
    id: egui::Id,
    default_open: bool,
    title: impl Into<egui::WidgetText>,
    body: impl FnOnce(&mut egui::Ui),
) {
    let open = ui.data_mut(|d| *d.get_temp_mut_or(id, default_open));
    if sdr_remote_theme::fold(ui, open, title, |ui| { ui.indent(id, body); }) {
        ui.data_mut(|d| d.insert_temp(id, !open));
    }
}

/// `settings_group` with something on the right of the header row, such as
/// the relay group's "Wizard" and "Recenter windows" (build 198). What it
/// returns comes back next to the groups, so it reports a click rather than
/// borrowing what the body does.
pub(super) fn settings_group_with<R>(
    ui: &mut egui::Ui,
    mut groups: super::config::FoldsOpen,
    group: super::config::Fold,
    title: impl Into<egui::WidgetText>,
    header_right: impl FnOnce(&mut egui::Ui) -> R,
    body: impl FnOnce(&mut egui::Ui),
) -> (super::config::FoldsOpen, R) {
    let (clicked, right) = sdr_remote_theme::fold_with(ui, groups.is_open(group), title, header_right, body);
    if clicked {
        groups.toggle(group);
    }
    (groups, right)
}

// The one line, shared with the server and the chat (see the theme crate).
pub(super) use sdr_remote_theme::rule;

// The names of bands, modes and frequencies: one place, with what the panels show.
pub(crate) use sdr_remote_logic::radio_names::{band_label, format_frequency, vrx_mode_label, vrx_mode_number, AGC_MODE_LABELS};

// The ground of a window that is not the main one, shared with the chat (see
// the theme crate).
pub(super) use sdr_remote_theme::paint_window_ground;

/// The band a frequency is on, for the waterfall contrast per band (`band_plan`, one table).
pub(crate) fn freq_to_band(hz: u64) -> Option<String> {
    sdr_remote_core::band_plan::band_of(hz).map(String::from)
}

/// The filter width row for one receiver: label, minus, width, plus. Returns the
/// edges to send when a button was pressed.
///
/// The rule - which width comes next, where the edges go, what the label says -
/// lives in `sdr_remote_logic::filter_width` and is shared with Android. Until
/// build 47 this row was written out three times here (Radio tab, RX1 popout,
/// RX2).
pub(crate) fn filter_width_buttons(ui: &mut egui::Ui, mode: u8, low: i32, high: i32) -> Option<(i32, i32)> {
    use sdr_remote_logic::filter_width::{step, width_label, Step};
    let narrower = step(mode, low, high, Step::Narrower);
    let wider = step(mode, low, high, Step::Wider);
    let mut pressed = None;

    ui.label(rust_i18n::t!("main_filter_label").to_string());
    let minus_btn = egui::Button::new(RichText::new(" - ").size(14.0));
    if ui.add_enabled(narrower.is_some(), minus_btn)
        .on_hover_text(rust_i18n::t!("main_hover_narrow_filter").to_string())
        .clicked()
    {
        pressed = narrower;
    }

    // No NFM/WFM suffix in FM. It used to guess the deviation from the width with
    // "6 kHz or less is NFM", a threshold written for the VRX's own 5/10 kHz
    // widths. Thetis reports 2 x (deviation + FM high cut): 11 kHz for NFM and
    // 16 kHz for WFM at the default 3 kHz high cut, so it always said WFM. Thetis
    // itself shows just the width.
    ui.label(RichText::new(width_label(mode, low, high)).strong().size(14.0));

    let plus_btn = egui::Button::new(RichText::new(" + ").size(14.0));
    if ui.add_enabled(wider.is_some(), plus_btn)
        .on_hover_text(rust_i18n::t!("main_hover_widen_filter").to_string())
        .clicked()
    {
        pressed = wider;
    }
    pressed
}

// ── VRX-specific mode helpers ──────────────────────────────────────────
// VRX mode numbering (different from Thetis to keep backward-compat with
// older client config files): 0=USB, 1=LSB, 2=AM, 3=SAM, 4=FM.
// Display order matches VFO A+B (LSB first), with mode value sorted accordingly.
pub(crate) const VRX_MODES: &[(u8, &str)] = &[
    (1, "LSB"), (0, "USB"), (2, "AM"), (3, "SAM"), (4, "FM"),
];

/// The VRX mode `delta` steps on from `mode` in the order of its buttons (`VRX_MODES`), back when
/// negative, round (`step_in`), with its filter: the one `delta` single steps from `(lo, hi)` would
/// leave, each through `vrx_mode_default_filter`. A jump of four from USB to LSB passes AM and
/// starts SSB at 3 kHz again, as four clicks do.
pub(crate) fn vrx_step_mode(mode: u8, delta: i32, (lo, hi): (i32, i32)) -> (u8, (i32, i32)) {
    let modes: Vec<u8> = VRX_MODES.iter().map(|&(m, _)| m).collect();
    let (mut mode, mut filter) = (mode, (lo, hi));
    for _ in 0..delta.unsigned_abs() {
        let next = sdr_remote_logic::radio_function::step_in(&modes, mode, delta.signum());
        filter = vrx_mode_default_filter(mode, next, filter);
        mode = next;
    }
    (mode, filter)
}

/// The (filter_low_hz, filter_high_hz) a VRX gets with a mode, from the one it has. Between USB
/// and LSB the width stays, between AM and SAM the filter as it is, also one that was shifted
/// (build 243: from SAM at +/-5 kHz, LSB became 10 kHz wide); from AM/SAM/FM, SSB starts at
/// 3 kHz, and AM/SAM/FM start at their own defaults (their natural bandwidths differ from SSB).
pub(crate) fn vrx_mode_default_filter(old_mode: u8, new_mode: u8, (lo, hi): (i32, i32)) -> (i32, i32) {
    let ssb = |m: u8| m == 0 || m == 1;
    let am = |m: u8| m == 2 || m == 3;
    let current_bw = (hi - lo).abs();
    if current_bw > 0 && am(old_mode) && am(new_mode) {
        return on_vrx_raster((lo, hi));
    }
    let bw = if current_bw > 0 && ssb(old_mode) && ssb(new_mode) { current_bw } else { 3000 };
    on_vrx_raster(match new_mode {
        0 => (0, bw),                // USB
        1 => (-bw, 0),               // LSB
        2 | 3 => (-3000, 3000),      // AM/SAM: symmetric, 6 kHz to start with
        4 => (-4000, 4000),          // FM: ±4 kHz (max channelizer can pass)
        _ => (0, bw),
    })
}

/// Both edges on the server's VRX raster, so the passband drawn is the one
/// heard (a 2400 Hz preset was drawn at 2400 and heard at 2375).
fn on_vrx_raster((lo, hi): (i32, i32)) -> (i32, i32) {
    (super::spectrum::snap_vrx_filter_hz(lo as f64), super::spectrum::snap_vrx_filter_hz(hi as f64))
}

/// Filter presets to show in VRX BW dropdown (mode-dependent).
pub(crate) fn vrx_filter_presets(mode: u8) -> &'static [i32] {
    use sdr_remote_logic::filter_width::{AM_STEPS, SSB_STEPS};
    match mode {
        2 | 3 => AM_STEPS,        // AM / SAM
        4 => VRX_FM_PRESETS,      // FM
        _ => SSB_STEPS,           // USB / LSB
    }
}

/// VRX FM widths: NFM (2500 Hz deviation) / WFM (5000 Hz). The VRX channelizer is
/// TL's own, so unlike the main receivers these edges are honoured.
const VRX_FM_PRESETS: &[i32] = &[5000, 10000];

/// Convert a "total bandwidth" preset to (filter_low_hz, filter_high_hz)
/// for a given VRX mode. SSB modes use one side; AM-family + FM are
/// symmetric around carrier.
pub(crate) fn vrx_filter_from_preset(mode: u8, preset_bw: i32) -> (i32, i32) {
    on_vrx_raster(match mode {
        0 => (0, preset_bw),                          // USB
        1 => (-preset_bw, 0),                         // LSB
        2 | 3 | 4 => (-preset_bw / 2, preset_bw / 2), // AM/SAM/FM symmetric
        _ => (0, preset_bw),
    })
}

/// The preset whose edges, on the raster, give this width: what the BW row
/// shows as chosen. A width of its own (a dragged edge) shows none.
pub(crate) fn vrx_preset_of_width(mode: u8, width_hz: i32) -> i32 {
    vrx_filter_presets(mode)
        .iter()
        .copied()
        .find(|&p| {
            let (lo, hi) = vrx_filter_from_preset(mode, p);
            hi - lo == width_hz
        })
        .unwrap_or(width_hz)
}

/// The preset of the BW row one step from the width a VRX has, or `None` at the end of the row. Between
/// two presets (a dragged edge) it is the next one that way.
pub(crate) fn vrx_next_preset(mode: u8, width_hz: i32, dir: sdr_remote_logic::filter_width::Step) -> Option<i32> {
    use sdr_remote_logic::filter_width::Step;
    let now = vrx_preset_of_width(mode, width_hz);
    let presets = vrx_filter_presets(mode).iter().copied();
    match dir {
        Step::Wider => presets.filter(|&p| p > now).min(),
        Step::Narrower => presets.filter(|&p| p < now).max(),
    }
}

pub(crate) fn format_bandwidth(hz: i32, cw: bool) -> String {
    sdr_remote_logic::filter_width::format_width_hz(hz, cw)
}

/// Get current time as HH:MM:SS string
pub(crate) fn chrono_time() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let secs = now % 60;
    let mins = (now / 60) % 60;
    let hours = (now / 3600) % 24;
    // Crude local time approximation (UTC); good enough for a log timestamp
    format!("{:02}:{:02}:{:02}", hours, mins, secs)
}

/// Render VFO frequency with per-digit tuning: scroll wheel (desktop) and tap
/// (touch/mouse) - tap on the top of a digit = up, bottom = down.
/// Returns Some(step) if tuning occurred (positive = up, negative = down).
pub(crate) fn render_freq_scroll(ui: &mut egui::Ui, hz: u64) -> Option<i64> {
    let formatted = format_frequency(hz);
    let num_digits = formatted.chars().filter(|c| c.is_ascii_digit()).count();

    let mut scroll_step: Option<i64> = None;
    let pointer_pos = ui.input(|i| i.pointer.hover_pos());
    // Check if scroll was already consumed this frame (by another VFO's digit scroll)
    let already_consumed: bool = ui.ctx().memory(|mem|
        mem.data.get_temp(egui::Id::new("freq_scroll_consumed")).unwrap_or(false));
    let scroll_y = if already_consumed {
        0.0
    } else {
        let raw = ui.input(|i| i.raw_scroll_delta.y);
        if raw > 0.0 { 1.0 } else if raw < 0.0 { -1.0 } else { 0.0 }
    };

    // Render all chars, tracking digit index (0 = leftmost/highest digit)
    let mut digit_idx = 0;
    let mut pointer_over_digit = false;
    for ch in formatted.chars() {
        let is_digit = ch.is_ascii_digit();
        let label = ui.add(
            egui::Label::new(RichText::new(ch.to_string()).size(18.0).strong().family(egui::FontFamily::Monospace))
                .sense(if is_digit { egui::Sense::click() } else { egui::Sense::hover() }),
        );
        if is_digit {
            // digit_idx 0 = highest digit, num_digits-1 = ones
            let power = (num_digits - 1 - digit_idx) as u32;
            let step = 10i64.pow(power);
            // Hover-cue (desktop): highlight only the half where the mouse is
            // (top = up, bottom = down). This gives directional feedback -
            // it nudges the user toward what a click there will do.
            if label.hovered() {
                if let Some(p) = pointer_pos {
                    let rect = label.rect;
                    let mid = rect.center().y;
                    let half = if p.y < mid {
                        egui::Rect::from_min_max(rect.min, egui::pos2(rect.max.x, mid))
                    } else {
                        egui::Rect::from_min_max(egui::pos2(rect.min.x, mid), rect.max)
                    };
                    ui.painter().rect_filled(half, 2.0,
                        Color32::from_rgba_unmultiplied(80, 160, 255, 60));
                }
            }
            // Tap-tuning (touch + mouse): top half = up, bottom half = down.
            if label.clicked() {
                let up = label.interact_pointer_pos()
                    .map_or(true, |p| p.y < label.rect.center().y);
                scroll_step = Some(if up { step } else { -step });
            }
            // The wheel on a digit: asked of egui, as the hover cue above is, and
            // not of the drawn rect. In a scrolled tab that rect slides under the
            // tab row (or under the PTT bar of a Yaesu window), and a wheel there
            // stepped a digit nobody could see.
            if label.hovered() {
                pointer_over_digit = true;
                if scroll_y != 0.0 {
                    scroll_step = Some(if scroll_y > 0.0 { step } else { -step });
                }
            }
            digit_idx += 1;
        }
    }
    // " Hz" suffix
    ui.add(
        egui::Label::new(RichText::new(" Hz").size(18.0).strong())
            .sense(egui::Sense::hover()),
    );
    // Mark scroll as consumed so other VFO and spectrum don't also fire
    if scroll_step.is_some() {
        ui.ctx().memory_mut(|mem| mem.data.insert_temp(egui::Id::new("freq_scroll_consumed"), true));
    }
    // When the mouse is hovering exactly over a digit, zero out the scroll
    // input so a parent ScrollArea (Yaesu-tab, popout, etc.) does not
    // scroll along while the user is tuning the digit.
    if pointer_over_digit {
        ui.ctx().input_mut(|i| {
            i.raw_scroll_delta = egui::Vec2::ZERO;
            i.smooth_scroll_delta = egui::Vec2::ZERO;
        });
    }
    scroll_step
}

/// Touch-friendly frequency stepper: large −/+ buttons with an adjustable
/// step-size picker (10 Hz ... 1 MHz). `step_hz` is the chosen step (the caller
/// keeps it). Returns Some(delta_hz) if ◄◄/►► was pressed.
pub(crate) fn render_freq_stepper(ui: &mut egui::Ui, step_hz: &mut i64) -> Option<i64> {
    const STEPS: [(&str, i64); 6] = [
        ("10", 10), ("100", 100), ("1k", 1_000),
        ("10k", 10_000), ("100k", 100_000), ("1M", 1_000_000),
    ];
    if *step_hz <= 0 { *step_hz = 1_000; }
    let mut delta = None;
    ui.horizontal(|ui| {
        if ui.add(egui::Button::new(RichText::new("−").size(15.0))
            .min_size(egui::vec2(42.0, 24.0)))
            .on_hover_text(rust_i18n::t!("hover_freq_down").to_string()).clicked()
        {
            delta = Some(-*step_hz);
        }
        for (lbl, s) in STEPS {
            let sel = *step_hz == s;
            let b = if sel {
                egui::Button::new(RichText::new(lbl).size(11.0).color(Color32::WHITE))
                    .fill(Color32::from_rgb(0, 90, 200)).min_size(egui::vec2(34.0, 22.0))
            } else {
                egui::Button::new(RichText::new(lbl).size(11.0)).min_size(egui::vec2(34.0, 22.0))
            };
            if ui.add(b).clicked() { *step_hz = s; }
        }
        if ui.add(egui::Button::new(RichText::new("+").size(15.0))
            .min_size(egui::vec2(42.0, 24.0)))
            .on_hover_text(rust_i18n::t!("hover_freq_up").to_string()).clicked()
        {
            delta = Some(*step_hz);
        }
    });
    delta
}

/// Compute default spectrum zoom for a given DDC span.
/// Targets ~48 kHz visible view width (matching 32x for 1536 kHz DDC).
pub(crate) fn default_zoom_for_span(span_hz: u32) -> f32 {
    (span_hz as f32 / 48000.0).clamp(1.0, 1024.0)
}

/// A horizontal audio-level bar with a peak-hold marker: a thin white tick that holds the
/// recent maximum for `PEAK_HOLD` before it snaps down. Its state lives in egui's temporary
/// memory under `id_salt`, one per bar ("rx1", "vrx2"), and `session`, the link's session
/// generation: no field per bar, and a new session starts every bar over, as the phone's do.
pub(crate) fn level_bar(ui: &mut egui::Ui, level: f32, id_salt: &str, session: u64) {
    const HOLD_SECS: f64 = super::audio_levels::PEAK_HOLD.as_millis() as f64 / 1000.0;
    let desired_size = Vec2::new(200.0, 16.0);
    let (rect, _response) = ui.allocate_exact_size(desired_size, egui::Sense::hover());

    let level_clamped = level.clamp(0.0, 1.0);

    // Peak-hold state (transient, per bar): (held_peak, held_since_seconds).
    let id = egui::Id::new(("level_peak", id_salt, session));
    let now = ui.input(|i| i.time);
    let (mut peak, mut peak_t) =
        ui.data(|d| d.get_temp::<(f32, f64)>(id)).unwrap_or((level_clamped, now));
    if level_clamped >= peak {
        peak = level_clamped;
        peak_t = now;
    } else if now - peak_t > HOLD_SECS {
        peak = level_clamped; // hold elapsed -> drop to current
        peak_t = now;
    } else {
        // still holding -> make sure we repaint when the hold is due to expire,
        // so the tick snaps down on time even if audio went silent (no updates).
        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(
            (HOLD_SECS - (now - peak_t)).max(0.0),
        ));
    }
    ui.data_mut(|d| d.insert_temp(id, (peak, peak_t)));

    if ui.is_rect_visible(rect) {
        let painter = ui.painter();

        painter.rect_filled(rect, 2.0, Color32::from_rgb(30, 30, 30));

        let fill_width = rect.width() * level_clamped;
        let fill_rect = egui::Rect::from_min_size(rect.min, Vec2::new(fill_width, rect.height()));

        let color = if level_clamped < 0.5 {
            Color32::GREEN
        } else if level_clamped < super::audio_levels::LEVEL_RED {
            Color32::from_rgb(255, 170, 40)
        } else {
            Color32::RED
        };

        painter.rect_filled(fill_rect, 2.0, color);

        // dB text shows the PEAK-HOLD value (the held maximum), not the flickering
        // instantaneous level - easier to read off the actual peak.
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            super::audio_levels::level_text(peak),
            egui::FontId::proportional(10.0),
            Color32::WHITE,
        );

        // Peak-hold marker: thin white vertical tick at the held peak.
        if peak > 0.01 {
            let peak_x = rect.left() + rect.width() * peak;
            painter.line_segment(
                [egui::pos2(peak_x, rect.top()), egui::pos2(peak_x, rect.bottom())],
                egui::Stroke::new(1.5, Color32::WHITE),
            );
        }
    }
}

/// Draw an S-meter bar with S-unit markings
pub(crate) fn spe_band_name(band: u8) -> &'static str {
    match band {
        0 => "160m", 1 => "80m", 2 => "60m", 3 => "40m", 4 => "30m",
        5 => "20m", 6 => "17m", 7 => "15m", 8 => "12m", 9 => "10m",
        10 => "6m", 11 => "4m", _ => "?",
    }
}

pub(crate) use sdr_remote_logic::radio_names::rf2k_band_name;

/// The "Fill" field at the end of the Ref/Range row of every spectrum panel,
/// a small space right of Range: the opacity of the fill under the curve,
/// 0-100. One value for all panels, so changing it in one changes them all.
/// Returns true when it changed (time to save).
pub(crate) fn spectrum_fill_field(ui: &mut egui::Ui, percent: &mut u8) -> bool {
    ui.add_space(8.0);
    ui.label(rust_i18n::t!("main_fill_label").to_string());
    let resp = ui.add(egui::DragValue::new(percent).range(0..=100).suffix("%"))
        .on_hover_text(rust_i18n::t!("main_hover_fill").to_string());
    let scrolled = slider_wheel(ui, &resp, percent, 0..=100, 5.0);
    resp.changed() || scrolled
}

#[cfg(test)]
mod level_bar_tests {
    /// A level bar holds its peak within a session and starts over in a new one, as the phone's
    /// do: its peak is kept under the session's key. The audio levels of the server screen give
    /// it the session they are in. Twice, a second new session after a first.
    #[test]
    fn a_level_bar_starts_over_in_a_new_session() {
        let ctx = egui::Context::default();
        let draw = |level: f32, session: u64| {
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| super::level_bar(ui, level, "rx1", session));
            });
        };
        let peak = |session: u64| ctx.data(|d| d.get_temp::<(f32, f64)>(egui::Id::new(("level_peak", "rx1", session)))).map(|p| p.0);
        for session in [1u64, 2, 3] {
            draw(0.9, session);
            draw(0.1, session);
            assert_eq!(peak(session), Some(0.9), "session {session}: held");
            draw(0.2, session + 10);
            assert_eq!(peak(session + 10), Some(0.2), "session {session}: a new one starts at its own first level");
        }
        let screen = include_str!("server_screen.rs");
        assert_eq!(screen.matches("level_bar(ui, mic_level, \"mic\", self.session_generation_seen);").count(), 1, "the mic bar knows the session");
        assert_eq!(screen.matches("let session = self.session_generation_seen;").count(), 1, "and the receivers' bars");
        assert_eq!(screen.matches("level_bar(ui, level, id, session);").count(), 1);
        assert_eq!(screen.matches("level_bar(").count(), 2, "no bar without it");
    }
}

#[cfg(test)]
mod mode_filter_tests {
    use super::{vrx_filter_from_preset, vrx_filter_presets, vrx_mode_default_filter, vrx_next_preset, vrx_preset_of_width, vrx_step_mode};

    /// A turn of several clicks in one report leaves the VRX where as many single clicks do, filter
    /// and all: from USB at 2.4 kHz (2375 on the raster) four on passes AM and lands on LSB at
    /// 3 kHz, one back keeps 2.4.
    #[test]
    fn a_vrx_jump_is_its_steps_one_by_one() {
        let usb = (0, 2375);
        for delta in [-7, -4, -1, 1, 2, 4, 9] {
            let mut one = (0u8, usb);
            for _ in 0..i32::abs(delta) {
                one = vrx_step_mode(one.0, delta.signum(), one.1);
            }
            assert_eq!(vrx_step_mode(0, delta, usb), one, "{delta}");
        }
        assert_eq!(vrx_step_mode(0, 4, usb), (1, (-3000, 0)), "USB, AM, SAM, FM, LSB");
        assert_eq!(vrx_step_mode(0, -1, usb), (1, (-2375, 0)), "USB to LSB keeps the width");
        assert_eq!(vrx_step_mode(0, 0, usb), (0, usb), "nothing");
    }

    /// Every VRX filter the client sends lies on the server's raster of
    /// 62.5 Hz (`vrx-rs`'s `AUDIO_BIN_HZ`): a preset, a mode's default and a
    /// dragged edge alike, so the passband drawn is the one heard (until build 81:
    /// 2400 drawn, 2375 heard). The BW row still shows the preset as chosen.
    #[test]
    fn every_vrx_filter_lies_on_the_server_raster() {
        let vrx_rs = include_str!("../../../vrx-rs/src/config.rs");
        assert!(vrx_rs.contains(&format!("pub const AUDIO_BIN_HZ: f32 = {};", super::super::spectrum::VRX_FILTER_STEP_HZ)), "one raster, client and server");
        // On the raster: a whole number of steps (a half hertz is lost to the i32).
        let on = |hz: i32| super::super::spectrum::snap_vrx_filter_hz(hz as f64) == hz;
        for mode in 0..=4u8 {
            for &p in vrx_filter_presets(mode) {
                let (lo, hi) = vrx_filter_from_preset(mode, p);
                assert!(on(lo) && on(hi), "mode {mode} preset {p}: {lo}..{hi}");
                assert_eq!(vrx_preset_of_width(mode, hi - lo), p, "mode {mode}: shown as chosen");
            }
            for old in 0..=4u8 {
                let (lo, hi) = vrx_mode_default_filter(old, mode, (0, 2_400));
                assert!(on(lo) && on(hi), "{old} to {mode}: {lo}..{hi}");
            }
        }
        assert_eq!(vrx_filter_from_preset(0, 2_400), (0, 2_375));
        assert_eq!(vrx_preset_of_width(0, 1_234), 1_234, "a width of its own shows none");
        // A step goes to the next of the row, from a preset and from between two, and no further.
        use sdr_remote_logic::filter_width::Step::{Narrower, Wider};
        for mode in 0..=4u8 {
            let row = vrx_filter_presets(mode);
            let width = |p: i32| { let (lo, hi) = vrx_filter_from_preset(mode, p); hi - lo };
            for (i, &p) in row.iter().enumerate() {
                assert_eq!(vrx_next_preset(mode, width(p), Wider), row.get(i + 1).copied(), "mode {mode} from {p}");
                assert_eq!(vrx_next_preset(mode, width(p), Narrower), i.checked_sub(1).map(|i| row[i]), "mode {mode} from {p}");
            }
            assert_eq!((vrx_next_preset(mode, 1, Wider), vrx_next_preset(mode, 99_999, Narrower)), (row.first().copied(), row.last().copied()));
        }
        assert_eq!((vrx_next_preset(0, 2_500, Wider), vrx_next_preset(0, 2_500, Narrower)), (Some(2_700), Some(2_400)));
        // A filter saved before the raster lands on it when it is loaded.
        let load = include_str!("app_state.rs");
        for key in ["vrx1_filter_low_hz", "vrx1_filter_high_hz", "vrx2_filter_low_hz", "vrx2_filter_high_hz"] {
            let at = format!("{key}: crate::ui::spectrum::snap_vrx_filter_hz(config.{key}.unwrap_or_else(|| {{");
            assert_eq!(load.matches(&at).count(), 1, "{key}");
        }
    }

    /// The VRX keeps its width only from SSB to SSB and between AM and SAM, and a band memory keeps and
    /// restores only edges that fit its mode (build 243; seen 2026-10-17: SAM
    /// at +/-5 kHz to LSB gave a 10 kHz LSB, and 60 m and 160 m came back as LSB
    /// with a USB and an AM filter).
    #[test]
    fn a_mode_change_takes_no_width_from_another_kind_of_mode() {
        // VRX modes: 0 USB, 1 LSB, 2 AM, 3 SAM, 4 FM.
        assert_eq!(vrx_mode_default_filter(3, 1, (-5000, 5000)), (-3000, 0), "SAM to LSB");
        assert_eq!(vrx_mode_default_filter(2, 0, (-3000, 3000)), (0, 3000), "AM to USB");
        assert_eq!(vrx_mode_default_filter(4, 1, (-4000, 4000)), (-3000, 0), "FM to LSB");
        assert_eq!(vrx_mode_default_filter(0, 1, (0, 2_375)), (-2375, 0), "USB to LSB keeps 2.4 kHz (2375 on the raster)");
        assert_eq!(vrx_mode_default_filter(1, 0, (-2_687, 0)), (0, 2687), "and back");
        assert_eq!(vrx_mode_default_filter(1, 3, (-2_700, 0)), (-3000, 3000), "LSB to SAM: its own default");
        assert_eq!(vrx_mode_default_filter(4, 2, (-4000, 4000)), (-3000, 3000), "FM to AM: its own default");
        assert_eq!(vrx_mode_default_filter(2, 4, (-5000, 5000)), (-4000, 4000), "AM to FM: its own");
        // A filter with one edge moved stays as it is between AM and SAM, also per step of a turn.
        assert_eq!(vrx_mode_default_filter(2, 3, (-3000, 3062)), (-3000, 3062));
        assert_eq!((vrx_step_mode(2, 1, (-3000, 3062)), vrx_step_mode(3, -1, (-2000, 4000))), ((3, (-3000, 3062)), (2, (-2000, 4000))));
        assert_eq!(vrx_mode_default_filter(2, 3, (0, 0)), (-3000, 3000), "no filter yet");
        for &width in vrx_filter_presets(2) {
            let mut filter = vrx_filter_from_preset(2, width);
            for (old, new) in [(2, 3), (3, 2), (2, 3), (3, 3)] {
                let to = vrx_mode_default_filter(old, new, filter);
                assert_eq!(to, filter, "AM and SAM, {width} Hz wide");
                filter = to;
            }
        }

        let src = include_str!("../../../sdr-remote-logic/src/band_memory.rs");
        let body = &src[..src.find("#[cfg(test)]").unwrap_or(src.len())];
        let save = &body[body.find("pub fn save_current").unwrap()..body.find("pub fn restore").unwrap()];
        let restore = &body[body.find("pub fn restore").unwrap()..body.find("pub fn step").unwrap()];
        let fit = "edges_fit_mode(";
        assert_eq!(save.matches(fit).count(), 1, "kept only if it fits");
        assert!(save.contains(": not kept\""), "the log line for a filter not kept");
        assert_eq!(restore.matches(fit).count(), 1, "restored only if it fits");
        assert!(restore.contains("let kept_mode = if mem.mode != cur_mode && block_mode { cur_mode } else { mem.mode };"),
            "the mode Thetis keeps");
        assert!(restore.contains("edges_fit_mode(kept_mode,"), "checked against it");
        let vrx = include_str!("vrx.rs");
        assert_eq!(vrx.matches("vrx_mode_default_filter(mode, mode_val, filter)").count(), 1, "old mode, new mode");
        let here = &include_str!("helpers.rs")[..include_str!("helpers.rs").find("#[cfg(test)]").unwrap()];
        assert_eq!(here.matches("vrx_mode_default_filter(mode, next,").count(), 1, "and per step of a jump");
        assert!(restore.contains(": not restored\""), "the log line for a filter not restored");
        let send = restore.find("h.send(Command::SetControl(low,").unwrap();
        assert!(restore[..send].contains("if fits {"), "the filter is sent only when it fits");
    }
}

#[cfg(test)]
mod filter_edge_tests {
    /// Every client path that makes RX filter edges keeps them on the mode's own
    /// side of the carrier (build 245): the drag of RX1 and RX2 through
    /// `filter_width::drag_edge`, MIDI wider and narrower through
    /// `filter_width::step`, like the width buttons.
    #[test]
    fn every_filter_edge_path_uses_the_shared_rule() {
        let cut = |s: &'static str| &s[..s.find("#[cfg(test)]").unwrap_or(s.len())];
        let rx = cut(include_str!("rx_controls.rs"));
        for (vfo, needle) in [
            ("RX1 low", "drag_edge(self.mode, self.filter_low_hz, self.filter_high_hz, true, hz)"),
            ("RX1 high", "drag_edge(self.mode, self.filter_low_hz, self.filter_high_hz, false, hz)"),
            ("RX2 low", "drag_edge(self.rx2_mode, self.rx2_filter_low_hz, self.rx2_filter_high_hz, true, hz)"),
            ("RX2 high", "drag_edge(self.rx2_mode, self.rx2_filter_low_hz, self.rx2_filter_high_hz, false, hz)"),
        ] {
            assert_eq!(rx.matches(needle).count(), 1, "{vfo}");
        }
        assert!(!rx.contains("hz.abs()"), "no mirror of its own");
        // MIDI: the screen, the executor it calls (build 28; in sdr-remote-logic since build 49) and
        // the executor's state (build 32).
        let midi = &(cut(include_str!("midi_screen.rs")).to_owned()
            + cut(include_str!("../../../sdr-remote-logic/src/radio_function.rs"))
            + cut(include_str!("../../../sdr-remote-logic/src/radio_state.rs")));
        assert!(midi.contains("step(h.mode(), h.filter_low_hz(), h.filter_high_hz(), dir)"), "MIDI steps like the buttons");
        for own in ["filter_low_hz - 50", "filter_high_hz + 50", "filter_low_hz() - 50", "filter_high_hz() + 50"] {
            assert!(!midi.contains(own), "no +/-50 of its own: {own}");
        }
    }
}

#[cfg(test)]
mod opening_zoom_tests {
    use super::default_zoom_for_span;

    /// The width the receivers actually run at here. Both RX1 and RX2 have to
    /// land on the same figure - RX2 sat on the opening 32x for want of this.
    #[test]
    fn the_field_rate_opens_at_eight_times() {
        assert_eq!(default_zoom_for_span(384_000), 8.0);
    }

    /// The figure the doc comment is written around.
    #[test]
    fn the_widest_ddc_opens_at_thirty_two_times() {
        assert_eq!(default_zoom_for_span(1_536_000), 32.0);
    }

    #[test]
    fn a_narrower_receiver_opens_further_out() {
        assert_eq!(default_zoom_for_span(192_000), 4.0);
        assert_eq!(default_zoom_for_span(96_000), 2.0);
    }

    /// Every width lands on the same visible span, which is the whole point.
    #[test]
    fn the_visible_width_comes_out_the_same_either_way() {
        for span_hz in [96_000u32, 192_000, 384_000, 768_000, 1_536_000] {
            let visible = span_hz as f32 / default_zoom_for_span(span_hz);
            assert!((visible - 48_000.0).abs() < 1.0, "{span_hz} Hz gave {visible} Hz");
        }
    }

    /// No rate yet. The callers guard on this, but zoom below 1x is not a view.
    #[test]
    fn without_a_width_there_is_no_zooming_out_past_one() {
        assert_eq!(default_zoom_for_span(0), 1.0);
        assert_eq!(default_zoom_for_span(48_000), 1.0);
        assert_eq!(default_zoom_for_span(24_000), 1.0);
    }

    #[test]
    fn an_absurd_width_stops_at_the_ceiling() {
        assert_eq!(default_zoom_for_span(u32::MAX), 1024.0);
    }
}

#[cfg(test)]
mod popout_tests {
    /// Every pop-out paints its ground before its panels (build 203): the one
    /// lifecycle all of them go through calls it right before the content.
    /// Counted over every source file of the client, so a window opened
    /// somewhere else is seen too.
    #[test]
    fn every_popout_paints_its_ground_first() {
        fn walk(dir: &std::path::Path, files: &mut Vec<std::path::PathBuf>) {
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
        walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);
        assert!(files.len() >= 40, "only {} source files found", files.len());
        // A file of tests only may open one: it opens it to see what egui makes of it.
        let opens: usize = files
            .iter()
            .filter(|f| !f.file_name().is_some_and(|n| n.to_string_lossy().ends_with("_tests.rs")))
            .map(|f| std::fs::read_to_string(f).unwrap().matches(concat!("show_viewport", "_immediate(")).count())
            .sum();
        assert_eq!(opens, 1, "a second way to open a window");
        let popouts = include_str!("popouts.rs");
        assert_eq!(
            popouts.matches("super::helpers::paint_window_ground(ctx);
                content(self, ctx);").count(),
            1
        );
    }
}

#[cfg(test)]
mod held_button_tests {
    /// Every button that acts while held asks `primary_down_on`, so none reads
    /// the drawn rect (which in a scrolled tab slides under the tab row) or
    /// takes "no pointer" for a place. Counted over every source file of the
    /// client and the server, so a held button added elsewhere is seen too.
    #[test]
    fn every_held_button_asks_the_clickable_part() {
        fn walk(dir: &std::path::Path, files: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    walk(&path, files);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    files.push(path);
                }
            }
        }
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut files = Vec::new();
        walk(&root.join("src"), &mut files);
        let client_files = files.len();
        walk(&root.join("../sdr-remote-server/src"), &mut files);
        assert!(client_files >= 40 && files.len() > client_files + 10, "only {} source files found", files.len());
        // The other crates that draw with egui: a shared widget belongs in the
        // theme, and the chat button is drawn by the chat crate for both programs.
        for other in ["../sdr-remote-theme/src", "../sdr-remote-layout/src", "../sdr-remote-chat/src"] {
            let before = files.len();
            walk(&root.join(other), &mut files);
            assert!(files.len() > before, "no source files in {other}");
        }
        // Built from parts, so this test's own lines do not hold them.
        let count = |needle: &str| -> usize {
            files.iter().map(|f| std::fs::read_to_string(f).unwrap().matches(needle).count()).sum()
        };
        // `primary_down_on`, and `ptt_source_held`, which asks for no button: what is down when
        // the wizard closes, wherever the pointer is.
        assert_eq!(count(concat!("pointer.primary", "_down()")), 2, "a held button that reads the pointer itself");
        assert_eq!(count(concat!("unwrap_or(", "Pos2::ZERO)")), 0, "no pointer taken for a place");
        assert_eq!(count(concat!("unwrap_or(egui::", "Pos2::ZERO)")), 0, "no pointer taken for a place");
        assert_eq!(count(concat!("helpers::primary_down_on(", "ui, &response)")), 4,
            "Power, the Thetis PTT and the PTT of both Yaesu radios");
        let helpers = include_str!("helpers.rs").replace('\r', "");
        assert!(helpers.contains(concat!("    ui.input(|i| {\n        i.pointer.primary", "_down()\n            && i.pointer.interact_pos().map_or(false, |pos| response.interact_rect.contains(pos))")),
            "the clickable part, and no pointer is no press");
        // A held button that is greyed out still counts as held (see
        // `PttIntent::want_tx`): asking whether it is enabled ended the wait for a
        // fresh press, and a Yaesu that lost its USB mid-over keyed again every 3 s.
        assert_eq!(count(concat!("response.", "enabled()")), 0, "a held button that lets go when it turns grey");
        // The wheel on a frequency digit decides on what egui says is under the
        // pointer, not on the drawn rect of the digit.
        assert_eq!(count(concat!("label.rect", ".contains(")), 0, "a digit wheel that reads the drawn rect");
    }
}

#[cfg(test)]
mod wheel_tests {
    use super::{by_ratio, by_step, wheel_notch};

    /// A notch up and a notch down come back where they started, also twenty
    /// times over, and an edge does not move.
    #[test]
    fn a_notch_up_and_down_comes_back_and_an_edge_stays() {
        let mut v = 0.175;
        for _ in 0..20 {
            v = wheel_notch(v, 1.0, 0.1, 50.0, by_ratio(1.1)).unwrap();
            v = wheel_notch(v, -1.0, 0.1, 50.0, by_ratio(1.1)).unwrap();
        }
        assert!((v - 0.175).abs() < 1e-12, "{v}");
        assert_eq!(wheel_notch(0.1, -1.0, 0.1, 50.0, by_ratio(1.1)), None);
        assert_eq!(wheel_notch(50.0, 1.0, 0.1, 50.0, by_ratio(1.1)), None);
        assert_eq!(wheel_notch(49.0, 1.0, 0.1, 50.0, by_ratio(1.1)), Some(50.0));
        assert_eq!(wheel_notch(0.0, 1.0, -12.0, 12.0, by_step(0.5)), Some(0.5));
        assert_eq!(wheel_notch(0.5, -1.0, -12.0, 12.0, by_step(0.5)), Some(0.0));
        assert_eq!(wheel_notch(-12.0, -1.0, -12.0, 12.0, by_step(0.5)), None);
    }
}

#[cfg(test)]
mod gain_slider_tests {
    /// The desktop takes the gain scale from the core, like the phone: the
    /// Thetis slider and both Yaesu sliders through the dB helpers, the Yaesu
    /// mic gain stored as a quarter of the factor, the MIDI knob over the same
    /// range. Without this, storing the factor itself would send every profile
    /// out 12 dB louder and nothing would notice.
    #[test]
    fn the_desktop_gain_sliders_use_the_core_scale() {
        let cut = |s: &'static str| &s[..s.find("#[cfg(test)]").unwrap_or(s.len())];
        let helpers = cut(include_str!("helpers.rs"));
        assert!(helpers.contains("let mut db = tx_gain_db(*factor).round();"));
        assert!(helpers.contains("*factor = tx_gain_factor(db);"));
        assert!(helpers.contains("let mut factor = *stored * scale;"));
        assert!(helpers.contains("*stored = factor / scale;"));
        let uses = helpers.lines().filter(|l| l.contains("YAESU_MIC_GAIN_SCALE") && !l.trim_start().starts_with("//")).count();
        assert_eq!(uses, 1, "the scale in one place");
        let thetis = cut(include_str!("thetis_screen.rs"));
        assert!(thetis.contains("super::helpers::tx_gain_slider(ui, &mut self.tx_gain);"));
        let yaesu = cut(include_str!("yaesu_panel.rs"));
        for radio in ["yaesu_mic_gain", "yaesu2_mic_gain"] {
            assert_eq!(yaesu.matches(&format!("super::helpers::yaesu_mic_gain_slider(ui, &mut self.{radio});")).count(), 1, "{radio}");
        }
        assert!(!yaesu.contains("YAESU_MIC_GAIN_SCALE"), "no scale of its own");
        // MIDI: the screen, the executor it calls (build 28; in sdr-remote-logic since build 49) and
        // the executor's state (build 32).
        let midi = &(cut(include_str!("midi_screen.rs")).to_owned()
            + cut(include_str!("../../../sdr-remote-logic/src/radio_function.rs"))
            + cut(include_str!("../../../sdr-remote-logic/src/radio_state.rs")));
        assert!(midi.contains("h.set_tx_gain(crate::commands::tx_gain_from_fraction(frac));"));
    }

    /// Every place that reads a stored gain clamps it with the core's range:
    /// the conf (Thetis and both Yaesu radios) and the engine's commands. A call
    /// site put back on the old range would take the new values away.
    #[test]
    fn every_stored_gain_is_clamped_with_the_core_range() {
        let cut = |s: &'static str| &s[..s.find("#[cfg(test)]").unwrap_or(s.len())];
        let config = cut(include_str!("config.rs"));
        assert!(config.contains("config.tx_gain = sdr_remote_logic::commands::clamp_tx_gain(v);"));
        for radio in ["yaesu_mic_gain", "yaesu2_mic_gain"] {
            assert!(config.contains(&format!("config.{radio} = sdr_remote_logic::commands::clamp_yaesu_mic_gain(v);")), "{radio}");
        }
        let engine = include_str!("../../../sdr-remote-logic/src/engine.rs");
        let engine = &engine[..engine.find("#[cfg(test)]\nmod tests {").unwrap()];
        assert!(engine.contains("tx_gain = crate::commands::clamp_tx_gain(v);"));
        for radio in ["yaesu_local_mic_gain", "yaesu2_local_mic_gain"] {
            assert!(engine.contains(&format!("{radio} = crate::commands::clamp_yaesu_mic_gain(v);")), "{radio}");
        }
        assert!(!config.contains("clamp(0.02, 0.4)") && !engine.contains("clamp(0.02, 0.4)"), "the old range");
        assert!(!config.contains("clamp(0.0, 3.0)") && !engine.contains("clamp(0.0, 3.0)"), "the old range");
    }
}

#[cfg(test)]
mod tx_gain_hover_tests {
    /// The tooltip on every TX gain slider and the manual's transmit chain
    /// give one procedure: 0 dB first, then the Windows level, the mic bar
    /// around -10 dB while transmitting. Two places that must say the same.
    #[test]
    fn the_tooltip_and_the_manual_give_one_level_procedure() {
        let yml = include_str!("../../locales/app.yml");
        let hover = &yml[yml.find("dev_gain_hover:").unwrap()..];
        let hover = &hover[..hover.find("dev_mem_tone_write_hint:").unwrap()];
        for lang in ["en:", "nl:", "de:", "fr:"] {
            let line = hover.lines().find(|l| l.trim_start().starts_with(lang)).unwrap_or_else(|| panic!("{lang}"));
            for needed in ["0 dB", "-10 dB", "Windows", "CLIP"] {
                assert!(line.contains(needed), "{lang} {needed}");
            }
            assert!(!line.contains("-12 dB"), "{lang}: the old target");
        }
        let nl = include_str!("../../../User-Manual.md");
        let en = include_str!("../../../User-Manual-EN.md");
        assert!(nl.contains("TX-gain op **0 dB**") && nl.contains("pieken rond **-10 dB**"));
        assert!(en.contains("TX gain to **0 dB**") && en.contains("peaks around **-10 dB**"));
    }
}
