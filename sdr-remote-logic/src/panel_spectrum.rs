// SPDX-License-Identifier: GPL-2.0-or-later
//! A receiver's meter on a screen of a control panel, for every front-end: which screens show one
//! (`RadioFunction::Rx1Meter` and its siblings on a key, a zone of a strip or the dial's press), what
//! a press on it goes to, whether a receiver's spectrum has to come for them, and what each shows:
//! the S reading with its held peak, the spectrum with the desktop's fill and passband, the
//! waterfall whose rows follow a retune, or both. The front-end says what it has
//! (`PanelView::spectrum_of`) and asks for a spectrum while `panel_wants_spectrum` holds; drawing is
//! `sdr-remote-surface`'s.

use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use sdr_remote_surface::mapping::{screen_of_control, View};
use sdr_remote_surface::masterhub::Module;
use sdr_remote_surface::screen::{Grid, MeterView, ScreenContent, Strip, ViewKind, WATERFALL_ROWS};
use sdr_remote_surface::{n4pro, Receiver};

use crate::panel_input::PanelHost;
use crate::panel_look::{device_of, PanelView};

/// A receiver's last spectrum as a front-end has it, with how its window on the desktop shows it,
/// so a panel looks as that window.
#[derive(Debug, Clone, Copy)]
pub struct SpectrumNow<'a> {
    /// Changes with every new spectrum.
    pub sequence: u16,
    /// Packed levels (`sdr_remote_core::unpack_spectrum_db`) from the left of the view to its right.
    pub bins: &'a [u16],
    /// The frequencies the bins cover: their middle and their width, in Hz.
    pub center_hz: f64,
    pub span_hz: f64,
    /// The receiver's frequency and its filter's edges relative to it, in Hz: the passband.
    pub marker_hz: f64,
    pub filter_hz: (i32, i32),
    pub ref_db: f32,
    pub range_db: f32,
    pub contrast: f32,
    /// The opacity of the fill under the line, 0..=1 (the desktop's fill percentage).
    pub fill: f32,
    /// How long ago it came.
    pub age: Duration,
    /// The full-band row of the receiver's DDC, while it is of now (`full_row::RowLive`): what the
    /// waterfall shows where a row's own view does not reach, as the desktop's does. `None` with
    /// the full-band row switched off.
    pub backdrop: Option<Backdrop<'a>>,
}

/// A receiver's full-band row: packed levels over the whole DDC, and the frequencies they cover.
#[derive(Debug, Clone, Copy)]
pub struct Backdrop<'a> {
    pub bins: &'a [u16],
    pub center_hz: f64,
    pub span_hz: f64,
}

/// A screen says there is no spectrum once none came for this long: through a transmission without
/// one, a server that stopped sending, or a lost link.
pub const SPECTRUM_STALE: Duration = Duration::from_millis(1500);

/// What the screen says then.
pub const NO_SPECTRUM: &str = "No spectrum";

/// The columns a spectrum is kept in: one per pixel of the widest screen, the strip.
pub const COLUMNS: usize = n4pro::STRIP_WIDTH as usize;

/// The columns a full-band row is kept in: a few per pixel of the strip, so that a part of it the
/// width of a zoomed view still has some.
pub const BACKDROP_COLUMNS: usize = 4 * COLUMNS;

/// One spectrum as kept: the strongest packed bin of each column, and the frequencies it covers;
/// and the full-band row that came with it, the same, when there was one.
#[derive(Debug, Clone, PartialEq)]
struct Row {
    packed: Vec<u16>,
    center_hz: f64,
    span_hz: f64,
    backdrop: Option<Box<Row>>,
}

impl Row {
    /// A spectrum as kept, with its full-band row when it has one.
    fn of(now: &SpectrumNow) -> Self {
        let backdrop = now.backdrop.filter(|b| !b.bins.is_empty() && b.span_hz > 0.0).map(|b| {
            Box::new(Row { packed: columns_of(b.bins, BACKDROP_COLUMNS.min(b.bins.len())), center_hz: b.center_hz, span_hz: b.span_hz, backdrop: None })
        });
        Row { packed: columns(now.bins), center_hz: now.center_hz, span_hz: now.span_hz, backdrop }
    }
}

/// How many spectra make one row of a panel's waterfall: the newest of them is the row. Two, so the
/// waterfall on a panel goes down at half the pace of the spectra and shows twice the time.
pub const SPECTRA_PER_ROW: u32 = 2;

/// What the panels keep of one receiver's spectra (`PanelMemory::spectra`), and the levels made of
/// them last, so a frame with nothing new makes nothing again.
#[derive(Debug, Default, Clone)]
pub struct ReceiverSpectrum {
    /// The spectrum the newest row is of.
    sequence: Option<u16>,
    /// The spectra taken so far, to give a row to one in `SPECTRA_PER_ROW`.
    taken: u32,
    /// The spectra, newest first, at most `WATERFALL_ROWS`.
    rows: Vec<Row>,
    /// Whether the last spectrum taken came with a full-band row: said in the log when it changes.
    under: Option<bool>,
    /// The scale and the rows the levels below were made with, and those levels.
    made: Option<(f32, f32, f32, usize, Option<u16>)>,
    line: Vec<u8>,
    fall: Arc<Vec<Vec<Option<u8>>>>,
}

impl ReceiverSpectrum {
    /// A spectrum as a screen sees it, once: the first of each `SPECTRA_PER_ROW` a new row (the
    /// oldest beyond `WATERFALL_ROWS` gone), the others in its place, so the line of the spectrum
    /// shows every spectrum and the waterfall goes down at a part of its pace.
    fn take(&mut self, sequence: u16, row: Row) {
        if self.sequence == Some(sequence) {
            return;
        }
        self.sequence = Some(sequence);
        // `rows` is emptied only with `taken` (`Default`), so the second half cannot hold now; it
        // is there for whoever empties one without the other, so `rows[0]` always is.
        let new_row = self.taken % SPECTRA_PER_ROW == 0 || self.rows.is_empty();
        self.taken = self.taken.wrapping_add(1);
        if new_row {
            self.rows.insert(0, row);
            self.rows.truncate(WATERFALL_ROWS);
        } else {
            self.rows[0] = row;
        }
    }

    /// The line of the newest spectrum and the waterfall's rows on its window, in levels of the scale
    /// of now: made again when a spectrum came or the scale changed.
    fn levels(&mut self, ref_db: f32, range_db: f32, contrast: f32) -> (Vec<u8>, Arc<Vec<Vec<Option<u8>>>>) {
        let key = (ref_db, range_db, contrast, self.rows.len(), self.sequence);
        if self.made != Some(key) {
            self.made = Some(key);
            let level = |packed: u16, waterfall: bool| level_of(packed, ref_db, range_db, contrast, waterfall);
            match self.rows.first() {
                None => {
                    self.line = Vec::new();
                    self.fall = Arc::new(vec![Vec::new(); WATERFALL_ROWS]);
                }
                Some(newest) => {
                    self.line = newest.packed.iter().map(|p| level(*p, false)).collect();
                    let mut fall: Vec<Vec<Option<u8>>> =
                        self.rows.iter().map(|row| on_window(row, newest).into_iter().map(|p| p.map(|p| level(p, true))).collect()).collect();
                    fall.resize(WATERFALL_ROWS, Vec::new());
                    self.fall = Arc::new(fall);
                }
            }
        }
        (self.line.clone(), self.fall.clone())
    }

    /// The window of the newest spectrum: middle and width in Hz.
    fn window(&self) -> Option<(f64, f64)> {
        self.rows.first().map(|r| (r.center_hz, r.span_hz))
    }
}

/// The strongest packed bin of each of `COLUMNS` columns over the bins.
fn columns(bins: &[u16]) -> Vec<u16> {
    columns_of(bins, COLUMNS)
}

/// The strongest packed bin of each of `count` columns over the bins.
fn columns_of(bins: &[u16], count: usize) -> Vec<u16> {
    let n = bins.len();
    (0..count)
        .map(|c| {
            // `c` is below the column count, so `from` is below `n`, and the range holds a bin.
            let from = c * n / count;
            let to = ((c + 1) * n / count).clamp(from + 1, n);
            // The packing rises with the level, so the strongest packed bin is the strongest.
            bins[from..to].iter().copied().max().unwrap_or(0)
        })
        .collect()
}

/// A row on the window of `to`: each column the strongest of the row's columns it covers, and
/// where the row's own view does not reach, the strongest of its full-band row (`backdrop`) there;
/// `None` where neither has anything, as the desktop puts an older waterfall row on the window of
/// now and leaves the rest unpainted.
fn on_window(row: &Row, to: &Row) -> Vec<Option<u16>> {
    let own = spread(row, to);
    // A row whose own view covers the whole window (the newest, and every row while nothing is
    // tuned) needs nothing under it.
    match &row.backdrop {
        Some(backdrop) if own.iter().any(Option::is_none) => own.into_iter().zip(spread(backdrop, to)).map(|(own, under)| own.or(under)).collect(),
        _ => own,
    }
}

/// The columns of `row` alone on the window of `to`: `None` where it does not reach.
fn spread(row: &Row, to: &Row) -> Vec<Option<u16>> {
    if row.center_hz == to.center_hz && row.span_hz == to.span_hz && row.packed.len() == COLUMNS {
        return row.packed.iter().copied().map(Some).collect();
    }
    let n = row.packed.len();
    if n == 0 || row.span_hz <= 0.0 {
        return vec![None; COLUMNS];
    }
    let (start, step) = (to.center_hz - to.span_hz / 2.0, to.span_hz / COLUMNS as f64);
    let (row_start, row_step) = (row.center_hz - row.span_hz / 2.0, row.span_hz / n as f64);
    (0..COLUMNS)
        .map(|c| {
            let (lo, hi) = (start + c as f64 * step, start + (c + 1) as f64 * step);
            let b0 = ((lo - row_start) / row_step).floor();
            let b1 = ((hi - row_start) / row_step).ceil().max(b0 + 1.0);
            if b1 <= 0.0 || b0 >= n as f64 {
                return None;
            }
            let (b0, b1) = (b0.max(0.0) as usize, (b1 as usize).min(n));
            row.packed[b0..b1].iter().copied().max()
        })
        .collect()
}

/// A packed level on the desktop's scale, 0 at its bottom to 255 at its top; the waterfall's with
/// the desktop's contrast as well.
pub fn level_of(packed: u16, ref_db: f32, range_db: f32, contrast: f32, waterfall: bool) -> u8 {
    let db = sdr_remote_core::unpack_spectrum_db(packed);
    let level = 1.0 - ((ref_db - db) / range_db.max(1.0)).clamp(0.0, 1.0);
    let level = if waterfall { level.powf(1.0 / contrast.max(0.1)) } else { level };
    (level.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// The colour of every level, as the desktop's panels colour them.
static PALETTE: LazyLock<Arc<Vec<[u8; 3]>>> = LazyLock::new(|| {
    Arc::new(
        (0..=255u8)
            .map(|i| {
                let (r, g, b) = sdr_remote_core::spectrum_colour::level_colour(f32::from(i) / 255.0);
                [r, g, b]
            })
            .collect(),
    )
});

/// The receiver's meters on one front-end's panels, as kept from frame to frame.
#[derive(Debug, Default)]
pub struct Spectra([ReceiverSpectrum; 6]);

impl Spectra {
    fn of(&mut self, rx: Receiver) -> &mut ReceiverSpectrum {
        &mut self.0[index(rx)]
    }
}

fn index(rx: Receiver) -> usize {
    match rx {
        Receiver::Rx1 => 0,
        Receiver::Rx2 => 1,
        Receiver::Vrx1 => 2,
        Receiver::Vrx2 => 3,
        Receiver::Radio1 => 4,
        Receiver::Radio2 => 5,
    }
}

/// The function a receiver's S reading is read through (`RadioView::channel_dbm`), for those that
/// have one on a panel: a Yaesu's as its frequency's screen shows it.
pub fn reading_of(rx: Receiver) -> Option<sdr_remote_surface::RadioFunction> {
    use sdr_remote_surface::RadioFunction;
    match rx {
        Receiver::Rx1 => Some(RadioFunction::VfoATune),
        Receiver::Rx2 => Some(RadioFunction::VfoBTune),
        Receiver::Radio1 => Some(RadioFunction::Radio1Tune),
        Receiver::Radio2 => Some(RadioFunction::Radio2Tune),
        Receiver::Vrx1 | Receiver::Vrx2 => None,
    }
}

/// The receivers whose S reading a meter holds a peak of, in the order of `Peaks`.
const HELD: [Receiver; 4] = [Receiver::Rx1, Receiver::Rx2, Receiver::Radio1, Receiver::Radio2];

/// The peaks of the S readings the meters hold (`HELD`: RX1's, RX2's and the two Yaesus'), each
/// with since when.
#[derive(Debug, Default, Clone, Copy)]
pub struct Peaks([Option<(f32, Instant)>; 4]);

impl Peaks {
    /// The peak of `rx` in dBm; `None` before its first reading and for a receiver without one.
    pub fn of(&self, rx: Receiver) -> Option<f32> {
        HELD.iter().position(|r| *r == rx).and_then(|i| self.0[i]).map(|p| p.0)
    }

    /// Holds a peak for a test, as a reading would have.
    pub fn set(&mut self, rx: Receiver, dbm: f32) {
        if let Some(i) = HELD.iter().position(|r| *r == rx) {
            self.0[i] = Some((dbm, Instant::now()));
        }
    }
}

/// Steps the peaks of the S readings (`HELD`), as the desktop's bars hold them
/// (`smeter_peak_step`): once a frame (`panel_output::update`), whatever is drawn, so a transmission
/// seen while no meter was in sight still ends them; a peak is left as it is while there is no
/// reading. A transmission of the SDR ends the SDR's, before the reading that is then gone is asked
/// for; a Yaesu's reading is the radio's own, held as its window holds it.
pub fn step_peaks(h: &mut impl PanelHost) {
    let sdr_tx = h.smeter_tx() || h.other_tx();
    for (i, rx) in HELD.into_iter().enumerate() {
        let Some(f) = reading_of(rx) else { continue };
        let in_tx = sdr_tx && matches!(rx, Receiver::Rx1 | Receiver::Rx2);
        let dbm = if in_tx {
            crate::state::SMETER_NO_DATA_DBM
        } else {
            let Some(dbm) = h.channel_dbm(f) else { continue };
            dbm
        };
        let (peak, since) = h.panel_memory().peaks.0[i].unwrap_or((crate::state::SMETER_NO_DATA_DBM, Instant::now()));
        let (peak, restart) = crate::state::smeter_peak_step(peak, since.elapsed().as_secs_f32(), dbm, in_tx);
        let since = if restart { Instant::now() } else { since };
        h.panel_memory_mut().peaks.0[i] = Some((peak, since));
    }
}

/// What a control's meter shows in `active` (`None` the base): the view last chosen there with a
/// press, else the first of that receiver's, as its screen shows it (`View::shown`).
pub fn view_at(h: &impl PanelView, rx: Receiver, module: &str, control: &str, active: Option<&str>) -> View {
    h.panel_config().view_of(module, control, active).unwrap_or(View::SMeter).shown(rx.has_smeter(), rx.has_spectrum(), View::small_screen(control))
}

/// Whether a group's member works now on a screen: its group is on and the knob that turns it is
/// here. One whose knob is gone turns nothing, so it takes no screen from a meter.
fn member_works_on(h: &impl PanelView, module: &str, screen: &str, active: Option<&str>) -> bool {
    let device = device_of(h.panel_modules(), module);
    h.panel_config()
        .member_on_screen(device, module, screen, active, h.panel_groups_on())
        .is_some_and(|m| h.panel_modules().iter().any(|(serial, _, _)| *serial == m.knob_module))
}

/// The receiver whose meter a control carries in `active`; none while a group's member that works
/// now shows on its screen, which takes its press.
pub fn meter_on(h: &impl PanelView, module: &str, control: &str, active: Option<&str>) -> Option<Receiver> {
    let cfg = h.panel_config();
    let device = device_of(h.panel_modules(), module);
    let screen = screen_of_control(control).unwrap_or(control);
    if member_works_on(h, module, screen, active) {
        return None;
    }
    cfg.function_of(device, module, control, active).and_then(|f| f.meter())
}

/// The zones of an N4 Pro's strip that stay zones of their own over its meter in `active`, each
/// shown and taking its own tap: the one above a carousel that is on, and one that stays in sight
/// (a layer key, the way back, a group key). The one answer for the picture, its taps and where
/// the meter goes.
pub fn strip_zones_of_their_own(h: &impl PanelView, module: &str, active: Option<&str>) -> Vec<String> {
    let cfg = h.panel_config();
    (0..n4pro::STRIP_ZONES)
        .map(|z| format!("strip{z}"))
        .filter(|z| cfg.carousel_shown_on(module, z).is_some() || cfg.stays_in_sight(n4pro::DEVICE, module, z, active))
        .collect()
}

/// The zones of their own (`strip_zones_of_their_own`) as the picture's bits: bit `z`, zone `z`.
pub fn strip_beside(own: &[String]) -> u8 {
    own.iter().filter_map(|z| z.strip_prefix("strip")?.parse::<u8>().ok()).fold(0, |bits, z| bits | (1 << z))
}

/// The zone of an N4 Pro's strip whose meter the strip shows in `active`, with its receiver: the
/// first zone that carries one whose receiver is there, but for the zones of their own
/// (`strip_zones_of_their_own`). The strip shows that meter over its width, beside those; a meter
/// whose receiver is not there leaves the zones their own, its own saying so, as on a key.
pub fn strip_meter(h: &impl PanelView, module: &str, active: Option<&str>) -> Option<(String, Receiver)> {
    // A layer with a swipe list shows its places on the zones.
    if h.panel_config().swipe_list(module, active).is_some() {
        return None;
    }
    let own = strip_zones_of_their_own(h, module, active);
    let zones: Vec<String> = (0..n4pro::STRIP_ZONES).map(|z| format!("strip{z}")).filter(|z| !own.contains(z)).collect();
    // A group's member that works now on one of its zones shows there, so the strip is not one
    // picture while it does.
    if zones.iter().any(|z| member_works_on(h, module, z, active)) {
        return None;
    }
    zones.into_iter().find_map(|z| meter_on(h, module, &z, active).filter(|rx| h.available(rx.meter_function())).map(|rx| (z, rx)))
}

/// Whether a receiver's meter is drawn on a screen in `active`: a key's or the dial's own, or the
/// strip's over a zone; not on a screen showing a carousel that is on. A zone of the strip shows a meter
/// only as the strip's, never one of its own, and a dial showing a note shows none. Nothing that
/// moves shows over it, and only a meter drawn takes a press.
pub fn meter_shown_on(h: &impl PanelHost, module: &str, screen: &str, active: Option<&str>) -> bool {
    if screen == "dial" && h.panel_dial_note(module).is_some() {
        return false;
    }
    // A screen showing a carousel that is on shows nothing else.
    if h.panel_config().carousel_shown_on(module, screen).is_some() {
        return false;
    }
    if screen.starts_with("strip") {
        return strip_meter(h, module, active).is_some();
    }
    let Some(control) = sdr_remote_surface::mapping::meter_control_of_screen(screen) else { return false };
    meter_on(h, module, control, active).is_some_and(|rx| h.available(rx.meter_function()))
}

/// The screens of the modules here that show a receiver's meter in their panel's layer, each with
/// its module, the control that carries the meter, and the receiver: the keys, the meter of a strip
/// (the zone it is on), and a dial's press. None on a panel whose layer is being set up, which
/// shows no meter.
pub fn meter_screens(h: &impl PanelHost) -> Vec<(String, String, Receiver)> {
    let mut out = Vec::new();
    for (serial, module, _) in h.panel_modules() {
        let panel = h.surface_panel(serial);
        if h.panel_setup_layer(&panel).is_some() {
            continue;
        }
        let layer = h.surface_layer_of_panel(&panel);
        let layer = layer.as_deref();
        let controls: Vec<String> = match module {
            // A dial showing a note shows no meter.
            Module::Dial if h.panel_dial_note(serial).is_some() => Vec::new(),
            m => crate::panel_output::every_screen(*m)
                .into_iter()
                .filter(|(_, s)| !s.starts_with("strip"))
                .filter_map(|(_, s)| sdr_remote_surface::mapping::meter_control_of_screen(&s).map(str::to_string))
                .collect(),
        };
        for control in controls {
            if let Some(rx) = meter_on(h, serial, &control, layer) {
                out.push((serial.clone(), control, rx));
            }
        }
        if *module == Module::N4Pro {
            if let Some((zone, rx)) = strip_meter(h, serial, layer) {
                out.push((serial.clone(), zone, rx));
            }
        }
    }
    out
}

/// Whether a screen here shows the spectrum, waterfall or both of `rx` now: then its spectrum has to
/// come, as it does for an open window. Not while the receiver is not there (no second receiver, a
/// VRX that is off): its screen then says so.
pub fn panel_wants_spectrum(h: &impl PanelHost, rx: Receiver) -> bool {
    h.available(rx.meter_function()) && meter_screens(h).into_iter().any(|(serial, control, r)| {
        r == rx && {
            let layer = h.surface_layer_of_panel(&h.surface_panel(&serial));
            view_at(h, rx, &serial, &control, layer.as_deref()).wants_spectrum()
        }
    })
}

/// A press on a meter's screen: the view after the one it shows, kept for that screen in that layer.
pub fn next_view(h: &mut impl PanelHost, rx: Receiver, module: &str, control: &str, active: Option<&str>) {
    let next = view_at(h, rx, module, control, active).next(rx.has_smeter(), rx.has_spectrum(), View::small_screen(control));
    log::info!("Surface: {module} {control} shows {} of {}", next.tag(), rx.name());
    h.panel_set_view(module, control, active, next);
}

/// What a screen with `rx`'s meter shows now in `view`. A new spectrum is taken once, by whichever
/// screen comes first; with none for `SPECTRUM_STALE` the screen says so, a waterfall keeping its
/// last rows. A receiver whose spectrum the front-end does not have for its panels (a VRX whose
/// own spectrum is off) is not available.
pub fn meter_view(h: &mut impl PanelHost, rx: Receiver, view: View) -> MeterView {
    let title = h.radio_named(rx.name());
    let palette = PALETTE.clone();
    // The S reading, as a bar or on a curved scale; else which of the spectrum's pictures.
    type Plot = fn(Vec<u8>, Arc<Vec<Vec<Option<u8>>>>) -> ViewKind;
    let plot: Plot = match view {
        View::SMeter | View::Analog => {
            let peak = h.panel_memory().peaks.of(rx);
            let meter = h.bar_meter(rx, peak);
            let kind = if view == View::Analog { ViewKind::Analog(meter) } else { ViewKind::Meter(meter) };
            return MeterView { title, kind, band: None, palette, fill: 0.0, note: None, grid: None };
        }
        View::Spectrum => |line, _| ViewKind::Spectrum(line),
        View::Waterfall => |_, fall| ViewKind::Waterfall(fall),
        View::Both => |line, fall| ViewKind::Both(line, fall),
    };
    // What is new is copied out first: the front-end's spectrum and the panels' memory are both its.
    let now = h.spectrum_of(rx).map(|now| {
        let fresh = now.age < SPECTRUM_STALE && !now.bins.is_empty();
        let new = fresh.then(|| Row::of(&now));
        (fresh, new.map(|row| (now.sequence, row)), (now.marker_hz, now.filter_hz), (now.ref_db, now.range_db, now.contrast), now.fill)
    });
    let Some((fresh, new, (marker, filter), (ref_db, range_db, contrast), fill)) = now else {
        let note = h.not_available_text();
        return MeterView { title, kind: ViewKind::Spectrum(Vec::new()), band: None, palette, fill: 0.0, note: Some(note), grid: None };
    };
    let kept = h.panel_memory_mut().spectra.of(rx);
    if let Some((sequence, row)) = new {
        let under = row.backdrop.is_some();
        if kept.under.replace(under) != Some(under) {
            log::info!("Surface: {} waterfall {} the full-band row under it", rx.name(), if under { "with" } else { "without" });
        }
        kept.take(sequence, row);
    }
    let (line, fall) = kept.levels(ref_db, range_db, contrast);
    let line = if fresh { line } else { Vec::new() };
    let band = kept.window().filter(|_| marker > 0.0 && filter != (0, 0)).map(|(center, span)| {
        let start = center - span / 2.0;
        let at = |edge: i32| ((marker + f64::from(edge) - start) / span) as f32;
        (at(filter.0), at(filter.1))
    });
    // The grid on the frequencies the rows cover and the scale they are drawn on.
    let grid = kept.window().map(|(center, span)| Grid { start_hz: center - span / 2.0, span_hz: span, ref_db, range_db });
    let kind = plot(line, fall);
    MeterView { title, kind, band, palette, fill, note: (!fresh).then(|| NO_SPECTRUM.to_string()), grid }
}

/// A key's or the dial's screen with `rx`'s meter in `view`.
pub fn meter_content(h: &mut impl PanelHost, rx: Receiver, view: View) -> ScreenContent {
    let meter = meter_view(h, rx, view);
    ScreenContent { meter: Some(meter), ..ScreenContent::blank() }
}

/// An N4 Pro's strip with `rx`'s meter in `view`, beside the zones of their own (`strip_beside`).
pub fn strip_content(h: &mut impl PanelHost, rx: Receiver, view: View, beside: u8) -> ScreenContent {
    let view = meter_view(h, rx, view);
    ScreenContent { strip: Some(Strip::View { view, beside }), ..ScreenContent::blank() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packed(db: f32) -> u16 {
        ((db - sdr_remote_core::SPECTRUM_PACK_FLOOR_DB) / sdr_remote_core::SPECTRUM_PACK_RANGE_DB * sdr_remote_core::SPECTRUM_PACK_MAX).round() as u16
    }

    fn now(bins: &[u16], sequence: u16, center_hz: f64, span_hz: f64) -> SpectrumNow<'_> {
        SpectrumNow {
            sequence,
            bins,
            center_hz,
            span_hz,
            marker_hz: 0.0,
            filter_hz: (0, 0),
            ref_db: -40.0,
            range_db: 100.0,
            contrast: 2.0,
            fill: 0.15,
            age: Duration::ZERO,
            backdrop: None,
        }
    }

    /// `now` as a row of its own: taken as many times as make one row, the last as itself.
    fn take(kept: &mut ReceiverSpectrum, now: &SpectrumNow) {
        for i in 0..SPECTRA_PER_ROW as u16 {
            let sequence = now.sequence.wrapping_mul(SPECTRA_PER_ROW as u16).wrapping_add(i);
            kept.take(sequence, Row::of(now));
        }
    }

    /// The waterfall takes a row for each `SPECTRA_PER_ROW` spectra, the newest of them, while the
    /// line shows each spectrum; the same spectrum twice is taken once. Twice.
    #[test]
    fn the_waterfall_goes_at_half_the_pace() {
        assert_eq!(SPECTRA_PER_ROW, 2);
        for pass in 0..2 {
            let mut kept = ReceiverSpectrum::default();
            let at = |db: f32| vec![packed(db); COLUMNS];
            // Each spectrum, its line and the rows filled as a screen sees them after it: the line
            // follows every one (made again for each, the rows the same or not), the rows go up
            // at every other one.
            for (seq, db, shows, rows) in
                [(1u16, -140.0, -140.0, 1), (2, -120.0, -120.0, 1), (2, -60.0, -120.0, 1), (3, -100.0, -100.0, 2), (4, -40.0, -40.0, 2), (5, -80.0, -80.0, 3)]
            {
                kept.take(seq, Row { packed: columns(&at(db)), center_hz: 10_000_000.0, span_hz: 100_000.0, backdrop: None });
                let (line, fall) = kept.levels(-40.0, 100.0, 1.0);
                assert_eq!(line[0], level_of(packed(shows), -40.0, 100.0, 1.0, false), "pass {pass} seq {seq}: the line is the newest");
                assert_eq!(fall.iter().filter(|r| !r.is_empty()).count(), rows, "pass {pass} seq {seq}: the rows filled");
            }
            let (line, fall) = kept.levels(-40.0, 100.0, 1.0);
            let level = |db: f32| Some(level_of(packed(db), -40.0, 100.0, 1.0, true));
            assert_eq!(line[0], level_of(packed(-80.0), -40.0, 100.0, 1.0, false), "pass {pass}: the line is the newest");
            assert_eq!([fall[0][0], fall[1][0], fall[2][0]], [level(-80.0), level(-40.0), level(-120.0)], "pass {pass}: a row per two, the newest of each");
            assert!(fall[3].is_empty(), "pass {pass}: five spectra, three rows");
        }
    }

    /// A column takes the strongest of its bins, wherever it lies in it; the scale runs from the
    /// reference down over the range; the waterfall's contrast lifts what is weak, as the desktop's.
    #[test]
    fn a_column_is_its_strongest_bin_on_the_desktop_scale() {
        // Four bins per column, one of them strong, at a different place in each column.
        let mut bins = vec![packed(-140.0); COLUMNS * 4];
        for c in 0..COLUMNS {
            bins[c * 4 + c % 4] = packed(-90.0);
        }
        let cols = columns(&bins);
        assert!(cols.iter().all(|p| *p == packed(-90.0)));
        let line: Vec<u8> = cols.iter().map(|p| level_of(*p, -40.0, 100.0, 2.0, false)).collect();
        assert!(line.iter().all(|l| *l == 128), "half way down the scale: {:?}", &line[..8]);
        let fall: Vec<u8> = cols.iter().map(|p| level_of(*p, -40.0, 100.0, 2.0, true)).collect();
        assert!(fall.iter().all(|l| *l == (0.5f32.powf(0.5) * 255.0).round() as u8), "{:?}", &fall[..8]);
        // Fewer bins than columns: each bin over the columns it covers.
        let few = columns(&[packed(-140.0), packed(-40.0)]);
        assert_eq!((few[0], few[COLUMNS / 2 - 1], few[COLUMNS / 2], few[COLUMNS - 1]), (packed(-140.0), packed(-140.0), packed(-40.0), packed(-40.0)));
    }

    /// An older row goes onto the window of the newest, as the desktop's waterfall: after a retune by
    /// a quarter of the width its signal is a quarter further left, and what it did not cover is
    /// nothing, not the bottom of the scale (on a wide scale that has a colour); a zoom in to half the width spreads it over twice the columns. A new
    /// scale makes the levels again without a new spectrum. Twice.
    #[test]
    fn the_rows_follow_a_retune_and_the_scale() {
        for _ in 0..2 {
            let mut kept = ReceiverSpectrum::default();
            // A signal in the middle eighth.
            let mut bins = vec![packed(-140.0); COLUMNS];
            bins[COLUMNS * 7 / 16..COLUMNS * 9 / 16].fill(packed(-40.0));
            take(&mut kept, &now(&bins, 1, 10_000_000.0, 100_000.0));
            let quiet = vec![packed(-140.0); COLUMNS];
            // Tuned up by a quarter of the width.
            take(&mut kept, &now(&quiet, 2, 10_025_000.0, 100_000.0));
            let (_, fall) = kept.levels(-40.0, 100.0, 1.0);
            assert_eq!(fall.len(), WATERFALL_ROWS);
            let old = &fall[1];
            let lit: Vec<usize> = (0..COLUMNS).filter(|c| old[*c] == Some(255)).collect();
            assert_eq!((lit.first().copied(), lit.last().copied()), (Some(COLUMNS * 3 / 16), Some(COLUMNS * 5 / 16 - 1)), "a quarter to the left");
            assert_eq!((old[COLUMNS - 1], old[COLUMNS * 3 / 4], old[COLUMNS * 3 / 4 - 1], old[0]), (None, None, Some(0), Some(0)), "nothing where it did not reach");
            // On a scale down to -200 dB its quiet has a colour, and where it did not reach still has none.
            let (_, wide) = kept.levels(-40.0, 160.0, 1.0);
            let quiet_level = level_of(packed(-140.0), -40.0, 160.0, 1.0, true);
            assert!(quiet_level > 0);
            assert_eq!((wide[1][0], wide[1][COLUMNS - 1]), (Some(quiet_level), None), "the quiet, and nothing");
            assert!(fall[2].is_empty(), "no third row yet");
            // Zoomed in to half the width round the old middle.
            take(&mut kept, &now(&quiet, 3, 10_000_000.0, 50_000.0));
            let (_, fall) = kept.levels(-40.0, 100.0, 1.0);
            let lit: Vec<usize> = (0..COLUMNS).filter(|c| fall[2][*c] == Some(255)).collect();
            assert_eq!((lit.first().copied(), lit.last().copied()), (Some(COLUMNS * 3 / 8), Some(COLUMNS * 5 / 8 - 1)), "twice as wide");
            // A lower reference: the same row is made again, now below the top.
            let (_, lower) = kept.levels(-20.0, 100.0, 1.0);
            assert_eq!(lower[2][COLUMNS / 2], Some(204), "-40 dB on a scale from -20 over 100");
            // The same spectrum once more adds nothing.
            let last = kept.sequence.unwrap();
            kept.take(last, Row { packed: columns(&quiet), center_hz: 10_000_000.0, span_hz: 50_000.0, backdrop: None });
            assert_eq!(kept.rows.len(), 3);
        }
    }

    /// With the full-band row, an older row has something where its own view did not reach, as the
    /// desktop's waterfall: after a retune by a quarter of the width the quarter it did not cover
    /// shows the full-band row of then, while where its view reached its view wins, even over a
    /// louder full-band row. A full-band row without bins or width is none. Twice.
    #[test]
    fn the_full_band_row_fills_what_a_row_did_not_cover() {
        for _ in 0..2 {
            let mut kept = ReceiverSpectrum::default();
            // The full-band row: four times as wide round the same middle, loud everywhere.
            let wide = vec![packed(-40.0); 2 * BACKDROP_COLUMNS];
            let quiet = vec![packed(-140.0); COLUMNS];
            let mut first = now(&quiet, 1, 10_000_000.0, 100_000.0);
            first.backdrop = Some(Backdrop { bins: &wide, center_hz: 10_000_000.0, span_hz: 400_000.0 });
            take(&mut kept, &first);
            assert_eq!(kept.rows[0].backdrop.as_ref().map(|b| b.packed.len()), Some(BACKDROP_COLUMNS), "kept in its own columns");
            // Tuned up by a quarter of the width, with no full-band row now.
            take(&mut kept, &now(&quiet, 2, 10_025_000.0, 100_000.0));
            let (_, fall) = kept.levels(-40.0, 100.0, 1.0);
            let old = &fall[1];
            let quiet_level = level_of(packed(-140.0), -40.0, 100.0, 1.0, true);
            assert_eq!((old[0], old[COLUMNS * 3 / 4 - 1]), (Some(quiet_level), Some(quiet_level)), "its own view where it reached");
            assert_eq!((old[COLUMNS * 3 / 4], old[COLUMNS - 1]), (Some(255), Some(255)), "the full-band row where it did not");
            assert!(fall[0].iter().all(|c| *c == Some(quiet_level)), "the newest is its own view");
            // A full-band row with the middle and width of the window: its columns, four to one,
            // over the window, not its first quarter over all of it.
            let mut bins = vec![packed(-90.0); BACKDROP_COLUMNS];
            bins[..BACKDROP_COLUMNS / 4].fill(packed(-40.0));
            let to = Row { packed: vec![packed(-140.0); COLUMNS], center_hz: 10_025_000.0, span_hz: 100_000.0, backdrop: None };
            let under = Row { packed: bins, center_hz: 10_025_000.0, span_hz: 100_000.0, backdrop: None };
            let row = Row { packed: vec![packed(-140.0); COLUMNS], center_hz: 10_000_000.0, span_hz: 100_000.0, backdrop: Some(Box::new(under)) };
            let on = on_window(&row, &to);
            assert_eq!(on.len(), COLUMNS);
            assert_eq!((on[COLUMNS * 3 / 4], on[COLUMNS - 1]), (Some(packed(-90.0)), Some(packed(-90.0))), "the window's own columns of it");
            // A full-band row with nothing in it is none.
            let mut kept = ReceiverSpectrum::default();
            for backdrop in [Backdrop { bins: &[], center_hz: 10_000_000.0, span_hz: 400_000.0 }, Backdrop { bins: &wide, center_hz: 10_000_000.0, span_hz: 0.0 }] {
                let mut with = now(&quiet, 3, 10_000_000.0, 100_000.0);
                with.backdrop = Some(backdrop);
                assert_eq!(Row::of(&with).backdrop, None);
            }
            take(&mut kept, &now(&quiet, 4, 10_000_000.0, 100_000.0));
            take(&mut kept, &now(&quiet, 5, 10_025_000.0, 100_000.0));
            let (_, fall) = kept.levels(-40.0, 100.0, 1.0);
            assert_eq!(fall[1][COLUMNS - 1], None, "without one, nothing where it did not reach");
        }
    }

    /// A row with nothing to put on another window, empty or without a width, has nothing in any
    /// column, not the bottom of the scale.
    #[test]
    fn a_row_without_bins_or_width_is_nothing_on_another_window() {
        let to = Row { packed: vec![1; COLUMNS], center_hz: 10_000_000.0, span_hz: 100_000.0, backdrop: None };
        for row in [
            Row { packed: Vec::new(), center_hz: 9_990_000.0, span_hz: 100_000.0, backdrop: None },
            Row { packed: vec![packed(-40.0); COLUMNS], center_hz: 9_990_000.0, span_hz: 0.0, backdrop: None },
        ] {
            let on = on_window(&row, &to);
            assert_eq!((on.len(), on.iter().all(Option::is_none)), (COLUMNS, true));
        }
    }

    /// The views of a receiver in their order: on a key or the dial the curved scale after the bar,
    /// on a strip not; a VRX without its S reading has neither. From every view, twice round.
    #[test]
    fn a_press_goes_round_the_views() {
        use View::*;
        let round = |from: View, smeter: bool, spectrum: bool, small: bool| {
            let mut v = from.shown(smeter, spectrum, small);
            let mut seen = vec![v];
            for _ in 0..9 {
                v = v.next(smeter, spectrum, small);
                seen.push(v);
            }
            seen
        };
        let small = [SMeter, Analog, Spectrum, Waterfall, Both];
        let strip = [SMeter, Spectrum, Waterfall, Both];
        let none = [Spectrum, Waterfall, Both];
        // A Yaesu: its S reading only.
        let yaesu = [SMeter, Analog];
        let yaesu_strip = [SMeter];
        let cases = [
            (true, true, true, &small[..]),
            (true, true, false, &strip[..]),
            (false, true, true, &none[..]),
            (false, true, false, &none[..]),
            (true, false, true, &yaesu[..]),
            (true, false, false, &yaesu_strip[..]),
        ];
        for (smeter, spectrum, is_small, order) in cases {
            for from in View::ALL {
                let seen = round(from, smeter, spectrum, is_small);
                let start = order.iter().position(|v| *v == seen[0]).expect("a view it shows");
                let want: Vec<View> = (0..10).map(|i| order[(start + i) % order.len()]).collect();
                assert_eq!(seen, want, "from {from:?}, S reading {smeter}, spectrum {spectrum}, small {is_small}");
            }
        }
        // What a screen shows of a view chosen elsewhere: the curved scale on a strip is the bar.
        assert_eq!(Analog.shown(true, true, false), SMeter);
        assert_eq!(Analog.shown(false, true, true), Spectrum);
        assert_eq!(Analog.shown(true, true, true), Analog);
        assert_eq!(Waterfall.shown(true, false, true), SMeter, "a Yaesu has no waterfall");
        for rx in Receiver::ALL {
            assert_eq!((rx.has_smeter() || rx.has_spectrum(), rx.has_spectrum()), (true, !matches!(rx, Receiver::Radio1 | Receiver::Radio2)), "{rx:?}");
        }
        assert!(View::small_screen("key3") && View::small_screen("dialpress") && !View::small_screen("strip2"));
    }
}
