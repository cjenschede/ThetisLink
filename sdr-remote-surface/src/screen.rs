// SPDX-License-Identifier: GPL-2.0-or-later
//! What a screen of a control surface shows, before it is drawn: the content, and a picture in it.
//! Without the drawing (`render`, a feature), so what decides the content needs no drawing parts.

use std::sync::Arc;

/// A picture the user gave for a function, as it is: straight RGBA, made no larger than
/// `render::ICON_MAX` on its longest side. `id` tells two readings apart, so a screen compares cheaply.
#[derive(Debug)]
pub struct Icon {
    pub id: u64,
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

impl PartialEq for Icon {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

/// What one screen shows. Equal content is not sent again.
#[derive(Debug, Clone, PartialEq)]
pub struct ScreenContent {
    pub title: String,
    pub value: String,
    /// Background (keys) or accent (the round dial screen).
    pub colour: [u8; 3],
    /// A share 0..1 drawn as a bar under the value (a position, a meter).
    pub bar: Option<f32>,
    /// From this share on the bar is red and below it green, as the S-meters split at S9; `None`: one
    /// colour.
    pub bar_red_from: Option<f32>,
    /// A border (keys) or ring (the dial) in the colour this screen shares with the control
    /// it shows, whose LED has the same colour.
    pub frame: Option<[u8; 3]>,
    /// The user's picture for the function, drawn between the title and the value.
    pub icon: Option<Arc<Icon>>,
    /// The picture greyed out: the function is in its other state (an inverse that is on).
    pub icon_off: bool,
    /// A picture drawn half see-through over the first, e.g. a mute sign over the volume's.
    pub overlay: Option<Arc<Icon>>,
    /// On a key with a picture: the value is what counts, so it is large and the picture small.
    pub value_first: bool,
    /// On a zone of a strip: its part of a picture across zones, in place of the rest.
    pub strip: Option<Strip>,
    /// A receiver's meter, in place of the rest, on a key or the dial.
    pub meter: Option<MeterView>,
}

/// A picture across zones of a strip, of which a screen shows one part.
#[derive(Debug, Clone, PartialEq)]
pub enum Strip {
    /// The layers of a carousel in their order, the one that is on (if one of them is) large and
    /// in the middle, the others smaller to its sides.
    Carousel { layers: Vec<String>, active: Option<usize> },
    /// The strip behind its zones as one picture (an N4 Pro's `STRIP_SCREEN`): a receiver's meter
    /// over its width, beside the zones that stay zones of their own over it (bit `z` of `beside`
    /// for zone `z`: a carousel's, a layer key, the way back, a group key).
    View { view: MeterView, beside: u8 },
    /// A zone left empty, so that the picture behind it shows.
    Clear,
}

/// How many spectra a waterfall shows: its rows fill its height, an empty row (none yet) left dark.
pub const WATERFALL_ROWS: usize = 49;

/// A bar meter as the desktop draws one: what it measures at its left, its reading in the middle,
/// the bar filled to `share` with a held `peak`, and its marks. The front-end says what it shows;
/// this side only draws it. Shares are 0..=1 of the bar.
#[derive(Debug, Clone, PartialEq)]
pub struct BarMeter {
    pub title: String,
    pub text: String,
    pub text_colour: [u8; 3],
    pub share: f32,
    pub peak: Option<f32>,
    pub fill: BarFill,
    pub marks: Vec<Mark>,
}

/// How a bar meter is filled.
#[derive(Debug, Clone, PartialEq)]
pub enum BarFill {
    /// Green up to the share `red_from`, where S9 is, and red above it.
    GreenRed { red_from: f32 },
    /// One colour.
    One([u8; 3]),
}

/// A mark on a bar meter: a short line on both sides of the bar at `share`, and its label above the
/// bar or (`below`) under it.
#[derive(Debug, Clone, PartialEq)]
pub struct Mark {
    pub share: f32,
    pub label: String,
    pub below: bool,
    pub colour: [u8; 3],
}

/// A receiver's meter on a screen of its own: its S reading, its spectrum, its waterfall, or the
/// spectrum over the waterfall. The front-end decides the levels and the colours; this side only
/// draws them, at the screen's size.
#[derive(Debug, Clone, PartialEq)]
pub struct MeterView {
    /// The receiver, small in the top right corner of a spectrum or a waterfall (on a strip on the
    /// left), over a meter in the middle.
    pub title: String,
    pub kind: ViewKind,
    /// The receiver's passband, left and right edge as shares 0..=1 of the width.
    pub band: Option<(f32, f32)>,
    /// The colour of every level, 256 of them: line, fill and waterfall alike, as on the desktop.
    pub palette: Arc<Vec<[u8; 3]>>,
    /// How much of a column's colour its fill under the spectrum has, 0..=1 (the desktop's opacity).
    pub fill: f32,
    /// Said in the middle when there is nothing (new) to show.
    pub note: Option<String>,
    /// The frequencies and the scale of a spectrum or waterfall, for its grid; none for a meter or
    /// while nothing came.
    pub grid: Option<Grid>,
}

/// What a spectrum's grid stands on: the frequencies the plot covers, left to right, and the scale
/// from the reference at the top down over the range.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grid {
    pub start_hz: f64,
    pub span_hz: f64,
    pub ref_db: f32,
    pub range_db: f32,
}

/// The colour of a grid's lines and of its values, as the desktop's spectrum window draws them.
pub const GRID_LINE: [u8; 3] = [60, 60, 85];
pub const GRID_TEXT: [u8; 3] = [200, 200, 210];

impl Grid {
    /// About this many frequency lines over the width and dB lines over the height, as on the
    /// desktop's spectrum window.
    pub const FREQ_LINES: f64 = 7.0;
    pub const DB_LINES: f64 = 6.0;

    /// The step between two frequency lines, Hz.
    pub fn freq_step(&self) -> f64 {
        grid_step(self.span_hz, Self::FREQ_LINES)
    }

    /// The frequency lines: each frequency and where it is, a share of the width; none within 1 %
    /// of an edge (a value within 2 %, `FREQ_VALUE_EDGE`).
    pub fn freq_lines(&self) -> Vec<(f64, f32)> {
        let step = self.freq_step();
        if !(step > 0.0 && self.span_hz > 0.0) {
            return Vec::new();
        }
        let first = (self.start_hz / step).ceil() as i64;
        let last = ((self.start_hz + self.span_hz) / step).floor() as i64;
        (first..=last)
            .map(|n| n as f64 * step)
            .map(|hz| (hz, ((hz - self.start_hz) / self.span_hz) as f32))
            .filter(|&(_, share)| (0.01..=0.99).contains(&share))
            .collect()
    }

    /// How near an edge a frequency line still gets its value, a share of the width.
    pub const FREQ_VALUE_EDGE: f32 = 0.02;

    /// The dB lines: each level and where it is, a share of the height from the top; none at the
    /// very edges.
    pub fn db_lines(&self) -> Vec<(f32, f32)> {
        let step = grid_step(f64::from(self.range_db), Self::DB_LINES) as f32;
        if !(step > 0.0 && self.range_db > 0.0) {
            return Vec::new();
        }
        let floor = self.ref_db - self.range_db;
        let first = (floor / step).ceil() as i32;
        let last = (self.ref_db / step).floor() as i32;
        (first..=last)
            .map(|n| n as f32 * step)
            .map(|db| (db, (self.ref_db - db) / self.range_db))
            .filter(|&(_, share)| (0.02..=0.98).contains(&share))
            .collect()
    }

    /// A frequency as its line's value: in MHz, with the decimals its step shows.
    pub fn freq_text(&self, hz: f64) -> String {
        format!("{:.*}", mhz_decimals(self.freq_step()), hz / 1_000_000.0)
    }
}

/// "Nice" grid steps (1, 2, 5 x 10^n) for about `lines` lines over `span`: the one rule of the
/// desktop's spectrum window and the panels' screens.
pub fn grid_step(span: f64, lines: f64) -> f64 {
    let raw = span / lines;
    let pow = 10.0f64.powf(raw.log10().floor());
    let n = raw / pow;
    let nice = if n < 1.5 {
        1.0
    } else if n < 3.5 {
        2.0
    } else if n < 7.5 {
        5.0
    } else {
        10.0
    };
    nice * pow
}

/// The decimals of a frequency in MHz that show a step of `step_hz`: none for 1 MHz, one more per
/// decade below it, six (1 Hz) at most.
pub fn mhz_decimals(step_hz: f64) -> usize {
    let mut d = 0;
    let mut unit = 1_000_000.0;
    while d < 6 && step_hz < unit * 0.999 {
        unit /= 10.0;
        d += 1;
    }
    d
}

#[derive(Debug, Clone, PartialEq)]
pub enum ViewKind {
    /// The S reading as a bar meter.
    Meter(BarMeter),
    /// The same reading on a curved scale with a needle, its marks along the scale; on a key or the
    /// dial (a strip draws the bar).
    Analog(BarMeter),
    /// The last spectrum: a level 0..=255 per column.
    Spectrum(Vec<u8>),
    /// The last rows of spectra, newest first, `WATERFALL_ROWS` of them (the panels give a row to
    /// one spectrum in `SPECTRA_PER_ROW`, `panel_spectrum` in the logic); `None` where a row has
    /// nothing (it was taken on another window), drawn as nothing as on the desktop.
    Waterfall(Arc<Vec<Vec<Option<u8>>>>),
    /// The spectrum over its waterfall, the line between them where `render::spectrum_height`
    /// puts it (a little lower on the wide strip).
    Both(Vec<u8>, Arc<Vec<Vec<Option<u8>>>>),
}

/// The screen a meter is drawn on: each has its own size, shape and turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewScreen {
    /// An N4 Pro's strip, 800x148, beside the zones of their own in `beside` (bit `z`, zone `z`).
    Strip { beside: u8 },
    /// The MasterHub dial's round 240x240 screen.
    Dial,
    /// A MasterHub key, 72x72.
    MasterHubKey,
    /// A Streonor S6 Mini key, 64x64.
    S6Key,
    /// An N4 Pro key, 112x112.
    N4Key,
}

impl ViewScreen {
    /// The kind of module the screen is on (a MasterHub key: a keypad's).
    pub fn module(self) -> crate::masterhub::Module {
        use crate::masterhub::Module;
        match self {
            ViewScreen::Strip { .. } | ViewScreen::N4Key => Module::N4Pro,
            ViewScreen::Dial => Module::Dial,
            ViewScreen::MasterHubKey => Module::Keypad,
            ViewScreen::S6Key => Module::StreonorS6,
        }
    }

    /// Width and height in pixels.
    pub fn size(self) -> (u32, u32) {
        match self {
            ViewScreen::Strip { .. } => (crate::n4pro::STRIP_WIDTH, crate::n4pro::STRIP_HEIGHT),
            ViewScreen::Dial => (crate::masterhub::DIAL_PIXELS, crate::masterhub::DIAL_PIXELS),
            ViewScreen::MasterHubKey => (crate::masterhub::KEY_PIXELS, crate::masterhub::KEY_PIXELS),
            ViewScreen::S6Key => (crate::streonor::KEY_PIXELS, crate::streonor::KEY_PIXELS),
            ViewScreen::N4Key => (crate::n4pro::KEY_PIXELS, crate::n4pro::KEY_PIXELS),
        }
    }
}

impl ScreenContent {
    pub fn blank() -> Self {
        Self { title: String::new(), value: String::new(), colour: [0, 0, 0], bar: None, bar_red_from: None, frame: None, icon: None, icon_off: false, overlay: None, value_first: false, strip: None, meter: None }
    }
}

#[cfg(test)]
mod grid_tests {
    use super::*;

    /// A grid's lines stand on the desktop's steps, none at the very edges, and a frequency's value
    /// has the decimals its step shows; an empty window or scale has none and does not fall over.
    #[test]
    fn a_grid_has_the_desktop_s_lines() {
        for pass in 0..2 {
            let g = Grid { start_hz: 14_176_000.0, span_hz: 48_000.0, ref_db: -40.0, range_db: 100.0 };
            assert_eq!(g.freq_step(), 5_000.0, "pass {pass}");
            let freqs: Vec<f64> = g.freq_lines().iter().map(|l| l.0).collect();
            assert_eq!(freqs, (0..9).map(|n| 14_180_000.0 + 5_000.0 * f64::from(n)).collect::<Vec<_>>(), "pass {pass}");
            assert!((g.freq_lines()[0].1 - 4.0 / 48.0).abs() < 1e-6);
            let dbs: Vec<(f32, f32)> = g.db_lines();
            assert_eq!(dbs, vec![(-120.0, 0.8), (-100.0, 0.6), (-80.0, 0.4), (-60.0, 0.2)], "pass {pass}: -140 and -40 are the edges");
            assert_eq!(g.freq_text(14_200_000.0), "14.200");
            // A line just inside an edge goes; one well inside stays.
            let near = Grid { start_hz: 14_179_600.0, ..g };
            assert_eq!(near.freq_lines()[0].0, 14_185_000.0, "pass {pass}: 14.180 is 0.8 % in");
            assert_eq!(Grid { start_hz: 14_179_400.0, ..g }.freq_lines()[0].0, 14_180_000.0, "pass {pass}: 14.180 is 1.25 % in");
            // The desktop's rule, kept here: 1, 2, 5 x 10^n.
            assert_eq!([grid_step(48_000.0, 7.0), grid_step(100.0, 6.0), grid_step(192_000.0, 7.0), grid_step(3_000.0, 7.0)], [5_000.0, 20.0, 20_000.0, 500.0]);
            assert_eq!([mhz_decimals(1_000_000.0), mhz_decimals(5_000.0), mhz_decimals(500.0), mhz_decimals(0.1)], [0, 3, 4, 6]);
            for empty in [Grid { span_hz: 0.0, ..g }, Grid { range_db: 0.0, ..g }] {
                assert!(empty.freq_lines().is_empty() || empty.db_lines().is_empty(), "pass {pass}: {empty:?}");
            }
            assert!(Grid { span_hz: 0.0, ..g }.freq_lines().is_empty() && Grid { range_db: 0.0, ..g }.db_lines().is_empty());
        }
    }
}
