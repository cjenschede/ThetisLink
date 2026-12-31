// SPDX-License-Identifier: GPL-2.0-or-later
//! The pictures on a control surface's screens: a title, a value, an optional bar and an optional
//! icon, drawn with a monospace font the front-end gives and sent as a baseline JPEG; for every
//! front-end (feature `render`). Drawn on the surface threads; a desktop drawing of a panel draws
//! one on its UI thread only when what a screen shows changed (`screen_upright`).

use ab_glyph::{Font, FontVec, PxScale, ScaleFont};

pub use crate::screen::{BarFill, BarMeter, Icon, Mark, MeterView, ScreenContent, Strip, ViewKind, ViewScreen};
use crate::screen::{Grid, GRID_LINE, GRID_TEXT};

/// The longest side an icon is kept at: more than any screen draws it at (the 72x72 key), so it
/// is only ever made smaller when drawn.
pub const ICON_MAX: u32 = 96;

/// The largest picture read for an icon, on either side, in the icons folder and let go on the
/// desktop's drawing of a panel alike: far more than any icon needs, and a bound on what decoding
/// a file can cost on the frame that reads it (about 0.2 s at this size in a release build; twice
/// the side is four times that). A larger photo is refused in words of its own.
pub const ICON_SOURCE_MAX: u32 = 4096;

/// Why a file is not made an icon.
#[derive(Debug, Clone, PartialEq)]
pub enum PictureRefused {
    /// It is no PNG (or, where one is taken, JPEG).
    NotAPicture,
    /// Wider or higher than `most`: its width and height.
    TooLarge { w: u32, h: u32, most: u32 },
    /// It could not be read: what the decoder said.
    Unreadable(String),
}

impl std::fmt::Display for PictureRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PictureRefused::NotAPicture => write!(f, "not a PNG or JPEG picture"),
            PictureRefused::TooLarge { w, h, most } => write!(f, "{w}x{h}, more than {most} on a side"),
            PictureRefused::Unreadable(why) => write!(f, "{why}"),
        }
    }
}

impl Icon {
    /// A PNG file's bytes as an icon, or why not. Larger than `ICON_SOURCE_MAX` on a side is
    /// refused before it is decoded.
    pub fn from_png(bytes: &[u8], id: u64) -> Result<Self, String> {
        let reader = image::ImageReader::with_format(std::io::Cursor::new(bytes), image::ImageFormat::Png);
        let (w, h, rgba) = icon_sized(reader, ICON_SOURCE_MAX).map_err(|e| e.to_string())?;
        Ok(Self { id, w, h, rgba })
    }
}

/// A PNG or JPEG file's bytes as the PNG of an icon file, or why not: turned as its EXIF says
/// (a phone's photo stands as it was taken) and at most `ICON_MAX` on its longest side, as
/// `Icon::from_png` would keep it anyway. Larger than `ICON_SOURCE_MAX` on a side is refused
/// before it is decoded. What a picture let go on the desktop's drawing of a panel becomes in the
/// icons folder.
pub fn icon_file_of(bytes: &[u8]) -> Result<Vec<u8>, PictureRefused> {
    use image::ImageEncoder;
    let reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().map_err(|e| PictureRefused::Unreadable(e.to_string()))?;
    if !matches!(reader.format(), Some(image::ImageFormat::Png | image::ImageFormat::Jpeg)) {
        return Err(PictureRefused::NotAPicture);
    }
    let (w, h, rgba) = icon_sized(reader, ICON_SOURCE_MAX)?;
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new(&mut out).write_image(&rgba, w, h, image::ExtendedColorType::Rgba8).map_err(|e| PictureRefused::Unreadable(e.to_string()))?;
    Ok(out)
}

/// A picture decoded as straight RGBA, made at most `ICON_MAX` on its longest side, and turned as
/// its EXIF says: its width, height and pixels. Larger than `most` on a side is refused from its
/// header, before it is decoded. Turned after it is made small, for a turn makes a second picture
/// of its size: over a whole photo that doubles the time. The one sizing for an icon read and an
/// icon file made.
fn icon_sized<R: std::io::BufRead + std::io::Seek>(reader: image::ImageReader<R>, most: u32) -> Result<(u32, u32, Vec<u8>), PictureRefused> {
    use image::ImageDecoder;
    let unreadable = |e: image::ImageError| PictureRefused::Unreadable(e.to_string());
    let mut decoder = reader.into_decoder().map_err(unreadable)?;
    let (w, h) = decoder.dimensions();
    if w.max(h) > most {
        return Err(PictureRefused::TooLarge { w, h, most });
    }
    let orientation = decoder.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let rgba = image::DynamicImage::from_decoder(decoder).map_err(unreadable)?.to_rgba8();
    let (w, h) = rgba.dimensions();
    if w == 0 || h == 0 {
        return Err(PictureRefused::Unreadable("an empty picture".to_string()));
    }
    let small = if w.max(h) <= ICON_MAX {
        rgba
    } else {
        let scale = ICON_MAX as f32 / w.max(h) as f32;
        let (dw, dh) = (((w as f32 * scale).round() as u32).clamp(1, ICON_MAX), ((h as f32 * scale).round() as u32).clamp(1, ICON_MAX));
        image::RgbaImage::from_raw(dw, dh, area_average(rgba.as_raw(), w, h, dw, dh)).expect("pixels of the size made")
    };
    let mut turned = image::DynamicImage::ImageRgba8(small);
    turned.apply_orientation(orientation);
    let out = turned.into_rgba8();
    Ok((out.width(), out.height(), out.into_raw()))
}

/// Straight RGBA `sw` by `sh` made `dw` by `dh`: each pixel the average of the source pixels it
/// covers, each weighted by how much of it is covered; the colour weighted by alpha as well (so a
/// transparent neighbour, whatever its colour, does not tint an edge) and the alpha the weighted
/// mean. Used for a smaller and a larger picture alike.
fn area_average(src: &[u8], sw: u32, sh: u32, dw: u32, dh: u32) -> Vec<u8> {
    let (sx, sy) = (sw as f32 / dw as f32, sh as f32 / dh as f32);
    // The source pixels a target pixel `t` covers on one axis, with their share of it.
    let span = |t: u32, step: f32, size: u32| {
        let (from, to) = (t as f32 * step, (t + 1) as f32 * step);
        let first = (from.floor() as u32).min(size - 1);
        let last = (to.ceil() as u32).clamp(first + 1, size);
        (first..last).map(move |p| (p, ((p + 1) as f32).min(to) - (p as f32).max(from))).filter(|&(_, w)| w > 0.0)
    };
    let mut out = Vec::with_capacity((dw * dh * 4) as usize);
    for ty in 0..dh {
        for tx in 0..dw {
            let (mut c, mut a, mut n) = ([0.0f32; 3], 0.0f32, 0.0f32);
            for (py, wy) in span(ty, sy, sh) {
                for (px, wx) in span(tx, sx, sw) {
                    let i = ((py * sw + px) * 4) as usize;
                    let w = wx * wy;
                    let pa = src[i + 3] as f32 * w;
                    for k in 0..3 {
                        c[k] += src[i + k] as f32 * pa;
                    }
                    a += pa;
                    n += w;
                }
            }
            if a > 0.0 && n > 0.0 {
                out.extend([(c[0] / a).round() as u8, (c[1] / a).round() as u8, (c[2] / a).round() as u8, (a / n).round() as u8]);
            } else {
                out.extend([0, 0, 0, 0]);
            }
        }
    }
    out
}

/// How much of an overlay shows over what is below it.
pub const OVERLAY_OPACITY: f32 = 0.75;

/// A colour as a grey of its own brightness, darkened: the look of a picture that is off.
fn greyed(c: [u8; 3]) -> [u8; 3] {
    let luma = 0.299 * c[0] as f32 + 0.587 * c[1] as f32 + 0.114 * c[2] as f32;
    let v = (luma * 0.5).round() as u8;
    [v, v, v]
}

struct Canvas {
    w: u32,
    h: u32,
    rgb: Vec<u8>,
}

impl Canvas {
    fn new(w: u32, h: u32, fill: [u8; 3]) -> Self {
        let mut rgb = Vec::with_capacity((w * h * 3) as usize);
        for _ in 0..w * h {
            rgb.extend_from_slice(&fill);
        }
        Self { w, h, rgb }
    }

    fn blend(&mut self, x: i32, y: i32, c: [u8; 3], a: f32) {
        if x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 {
            return;
        }
        let i = ((y as u32 * self.w + x as u32) * 3) as usize;
        for k in 0..3 {
            let old = self.rgb[i + k] as f32;
            self.rgb[i + k] = (old + (c[k] as f32 - old) * a.clamp(0.0, 1.0)).round() as u8;
        }
    }

    /// A straight line `width` pixels wide from one point to the other, in steps of half a pixel.
    fn line(&mut self, from: (f32, f32), to: (f32, f32), width: f32, c: [u8; 3], a: f32) {
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let steps = (dx.abs().max(dy.abs()) * 2.0).ceil().max(1.0) as i32;
        let w = width.max(1.0);
        let mut last = None;
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let (x, y) = ((from.0 + dx * t - w / 2.0).round() as i32, (from.1 + dy * t - w / 2.0).round() as i32);
            // A square drawn twice would be blended twice.
            if last == Some((x, y)) {
                continue;
            }
            last = Some((x, y));
            for yy in y..y + w.round() as i32 {
                for xx in x..x + w.round() as i32 {
                    self.blend(xx, yy, c, a);
                }
            }
        }
    }

    fn rect(&mut self, x0: i32, y0: i32, w: i32, h: i32, c: [u8; 3]) {
        for y in y0..y0 + h {
            for x in x0..x0 + w {
                self.blend(x, y, c, 1.0);
            }
        }
    }

    /// Less detail at the same size: every block of `n` by `n` pixels takes the colour of its top
    /// left pixel.
    fn coarser(&mut self, n: u32) {
        let (w, h) = (self.w as usize, self.h as usize);
        let n = n.max(1) as usize;
        let old = self.rgb.clone();
        for y in 0..h {
            for x in 0..w {
                let (sx, sy) = (x - x % n, y - y % n);
                let (i, j) = ((y * w + x) * 3, (sy * w + sx) * 3);
                self.rgb[i..i + 3].copy_from_slice(&old[j..j + 3]);
            }
        }
    }

    /// Another picture over this one, its top left at `x`, `y`.
    fn paste(&mut self, other: &Canvas, x: i32, y: i32) {
        for oy in 0..other.h as i32 {
            for ox in 0..other.w as i32 {
                let i = ((oy as u32 * other.w + ox as u32) * 3) as usize;
                self.blend(x + ox, y + oy, [other.rgb[i], other.rgb[i + 1], other.rgb[i + 2]], 1.0);
            }
        }
    }

    /// A border `width` wide around the whole picture.
    fn border(&mut self, width: i32, c: [u8; 3]) {
        let (w, h) = (self.w as i32, self.h as i32);
        self.rect(0, 0, w, width, c);
        self.rect(0, h - width, w, width, c);
        self.rect(0, 0, width, h, c);
        self.rect(w - width, 0, width, h, c);
    }

    /// A ring between the radii `inner` and `outer` around the centre.
    fn ring(&mut self, inner: f32, outer: f32, c: [u8; 3]) {
        let (cx, cy) = (self.w as f32 / 2.0, self.h as f32 / 2.0);
        for y in 0..self.h as i32 {
            for x in 0..self.w as i32 {
                let r = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
                if r >= inner && r <= outer {
                    self.blend(x, y, c, 1.0);
                }
            }
        }
    }

    /// A bar filled to `share` over a dark ground: one colour, or green up to `red_from` and red
    /// above it, as the S-meters; that one with an edge, so its red also shows on a red key.
    fn bar(&mut self, x: i32, y: i32, w: i32, h: i32, share: f32, red_from: Option<f32>) {
        let fill = |s: f32| (w as f32 * s.clamp(0.0, 1.0)).round() as i32;
        let edge = if red_from.is_some() { 2 } else { 0 };
        self.rect(x - edge, y - edge, w + 2 * edge, h + 2 * edge, [35, 35, 35]);
        match red_from {
            None => self.rect(x, y, fill(share), h, [90, 220, 110]),
            Some(split) => {
                let green = fill(share.min(split));
                self.rect(x, y, green, h, [0, 180, 0]);
                if share > split {
                    self.rect(x + green, y, fill(share) - green, h, [220, 30, 30]);
                }
            }
        }
    }

    /// `icon` as large as it fits in the box at `x`, `y` (`w` by `h`), its shape kept and centred,
    /// over what is there (`area_average`), its transparency kept; greyed out (`grey`) and its
    /// alpha times `opacity`.
    #[allow(clippy::too_many_arguments)]
    fn icon_as(&mut self, icon: &Icon, x: f32, y: f32, w: f32, h: f32, grey: bool, opacity: f32) {
        if w < 1.0 || h < 1.0 {
            return;
        }
        let scale = (w / icon.w as f32).min(h / icon.h as f32);
        let (dw, dh) = ((icon.w as f32 * scale).round().max(1.0) as i32, (icon.h as f32 * scale).round().max(1.0) as i32);
        let (x0, y0) = ((x + (w - dw as f32) / 2.0).round() as i32, (y + (h - dh as f32) / 2.0).round() as i32);
        let pixels = area_average(&icon.rgba, icon.w, icon.h, dw as u32, dh as u32);
        for ty in 0..dh {
            for tx in 0..dw {
                let i = ((ty * dw + tx) * 4) as usize;
                if pixels[i + 3] > 0 {
                    let colour = [pixels[i], pixels[i + 1], pixels[i + 2]];
                    let colour = if grey { greyed(colour) } else { colour };
                    self.blend(x0 + tx, y0 + ty, colour, pixels[i + 3] as f32 / 255.0 * opacity);
                }
            }
        }
    }

    /// A screen's pictures in the box: its icon (greyed while `icon_off`), and over it the
    /// overlay half see-through.
    fn pictures(&mut self, c: &ScreenContent, x: f32, y: f32, w: f32, h: f32) {
        if let Some(icon) = &c.icon {
            self.icon_as(icon, x, y, w, h, c.icon_off, 1.0);
        }
        if let Some(over) = &c.overlay {
            self.icon_as(over, x, y, w, h, false, OVERLAY_OPACITY);
        }
    }

    fn text_width(font: &FontVec, size: f32, text: &str) -> f32 {
        let f = font.as_scaled(PxScale::from(size));
        text.chars().map(|ch| f.h_advance(f.glyph_id(ch))).sum()
    }

    /// The size, at most `size`, at which the text fits in `max_w`; no smaller than `TEXT_MIN`.
    fn fitting(font: &FontVec, size: f32, text: &str, max_w: f32) -> f32 {
        let mut size = size;
        while size > TEXT_MIN && Self::text_width(font, size, text) + BOLD_PX > max_w {
            size -= 1.0;
        }
        size
    }

    /// The text, or when it is wider than `max_w` at this size as much of its start and its end as
    /// fits with "\u{2026}" between: two names that differ only in their last letters stay apart.
    fn cut(font: &FontVec, size: f32, text: &str, max_w: f32) -> String {
        if Self::text_width(font, size, text) + BOLD_PX <= max_w {
            return text.to_string();
        }
        let chars: Vec<char> = text.chars().collect();
        for keep in (0..chars.len()).rev() {
            let (head, tail) = (keep.div_ceil(2), keep / 2);
            let cut: String = chars[..head].iter().chain(['\u{2026}'].iter()).chain(chars[chars.len() - tail..].iter()).collect();
            if keep == 0 || Self::text_width(font, size, &cut) + BOLD_PX <= max_w {
                return cut;
            }
        }
        String::new()
    }

    /// Text centred on `cx`, its baseline at `baseline`, shrunk until it fits in `max_w` (`cut`
    /// when it is still too wide), and drawn bold: twice, one pixel apart (the font has
    /// no bold face).
    fn text_centred(&mut self, font: &FontVec, size: f32, text: &str, cx: f32, baseline: f32, max_w: f32, c: [u8; 3]) {
        self.text_centred_as(font, size, text, cx, baseline, max_w, c, true);
    }

    /// `text_centred`, bold or in one stroke.
    #[allow(clippy::too_many_arguments)]
    fn text_centred_as(&mut self, font: &FontVec, size: f32, text: &str, cx: f32, baseline: f32, max_w: f32, c: [u8; 3], bold: bool) {
        let size = Self::fitting(font, size, text, max_w);
        let text = Self::cut(font, size, text, max_w);
        let scaled = font.as_scaled(PxScale::from(size));
        let start = cx - (Self::text_width(font, size, &text) + BOLD_PX) / 2.0;
        let strokes: &[f32] = if bold { &[0.0, BOLD_PX] } else { &[0.0] };
        for &offset in strokes {
            let mut x = start + offset;
            for ch in text.chars() {
                let id = scaled.glyph_id(ch);
                let glyph = id.with_scale_and_position(PxScale::from(size), ab_glyph::point(x, baseline));
                x += scaled.h_advance(id);
                if let Some(outline) = font.outline_glyph(glyph) {
                    let b = outline.px_bounds();
                    outline.draw(|gx, gy, cov| self.blend(b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32, c, cov));
                }
            }
        }
    }

    /// The picture as a baseline JPEG at `quality` (1..=100).
    fn jpeg_at(&self, quality: u8) -> Vec<u8> {
        let mut out = Vec::new();
        let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality.clamp(1, 100));
        if encoder.encode(&self.rgb, self.w, self.h, image::ExtendedColorType::Rgb8).is_err() {
            return Vec::new();
        }
        out
    }
}

/// A title on one line when it has at most `one_line` characters, else on two, split at the
/// space that keeps the longer line shortest; every word stays. A name without a space (a layer's
/// has none) is split at a hyphen, which goes.
fn two_lines(title: &str, one_line: usize) -> Vec<String> {
    let mut words: Vec<&str> = title.split_whitespace().collect();
    let whole = words.join(" ");
    if whole.chars().count() <= one_line {
        return if whole.is_empty() { Vec::new() } else { vec![whole] };
    }
    let joint = if words.len() == 1 { "-" } else { " " };
    if words.len() == 1 {
        words = whole.split('-').filter(|w| !w.is_empty()).collect();
    }
    (1..words.len())
        .map(|i| vec![words[..i].join(joint), words[i..].join(joint)])
        .min_by_key(|lines| lines.iter().map(|l| l.chars().count()).max())
        .unwrap_or_else(|| vec![whole])
}

/// Whether a title is drawn with nothing left out on a key of 72 and of 64 pixels, with a picture
/// and without (`title_is_whole_on`).
pub fn title_is_whole(font: &FontVec, title: &str) -> bool {
    [crate::masterhub::KEY_PIXELS, crate::streonor::KEY_PIXELS].into_iter().all(|px| title_is_whole_on(font, title, px))
}

/// Whether a title is drawn with nothing left out on a key of `pixels`, with a picture and
/// without: the text of a 72-pixel key scaled to it, down to the same smallest size.
pub fn title_is_whole_on(font: &FontVec, title: &str, pixels: u32) -> bool {
    let k = pixels as f32 / crate::masterhub::KEY_PIXELS as f32;
    let whole = |line: &String, largest: f32| {
        let size = Canvas::fitting(font, largest * k, line, TEXT_WIDTH * k);
        Canvas::cut(font, size, line, TEXT_WIDTH * k) == *line
    };
    two_lines(title, 0).iter().all(|l| whole(l, ICON_TITLE_TWO_LINES)) && two_lines(title, 8).iter().all(|l| whole(l, 15.0))
}

const WHITE: [u8; 3] = [255, 255, 255];
/// How far the second stroke of bold text lies to the right.
const BOLD_PX: f32 = 1.0;
/// Text is shrunk to fit down to this size.
const TEXT_MIN: f32 = 8.0;

/// The width of the border on a key.
const KEY_BORDER: i32 = 4;
/// The widest a line of text is on a 72x72 key, inside the border on the smaller key too.
const TEXT_WIDTH: f32 = 64.0;

/// Where the parts of a 72x72 key go: the baselines of the title lines and of the value, and
/// the top of the bar; the whole block centred from top to bottom, the bar inside the border.
fn key_layout(title_lines: usize, value: bool, bar: bool) -> (Vec<f32>, f32, f32) {
    const LINE: f32 = 15.0;
    const VALUE: f32 = 19.0;
    const BAR: f32 = 8.0;
    const GAP: f32 = 4.0;
    let total = LINE * title_lines as f32 + if value { GAP + VALUE } else { 0.0 } + if bar { GAP + BAR } else { 0.0 };
    let top = ((crate::masterhub::KEY_PIXELS as f32 - total) / 2.0).max(2.0);
    let titles = (0..title_lines).map(|i| top + LINE * i as f32 + LINE * 0.8).collect();
    let after_title = top + LINE * title_lines as f32;
    let value_base = after_title + GAP + VALUE * 0.8;
    let bar_top = if value { after_title + GAP + VALUE + GAP } else { after_title + GAP };
    // On a whole pixel, upward: rounded down the page its last row would be on the border.
    (titles, value_base, bar_top.floor())
}

/// A module's screen as it goes to the module: its picture upright (`screen_canvas`), turned as
/// that panel wants it (`turned`), as a JPEG. Empty when there is nothing to show (a strip with no
/// meter).
pub fn screen_jpeg(font: &FontVec, module: crate::masterhub::Module, screen: u8, c: &ScreenContent) -> Vec<u8> {
    match screen_canvas(font, module, screen, c) {
        Some((mut cv, quality)) => {
            turned(module, &mut cv);
            cv.jpeg_at(quality)
        }
        None => Vec::new(),
    }
}

/// A module's screen upright, as it looks on the panel: width, height and its RGB, the same
/// picture `screen_jpeg` sends before it is turned. None when there is nothing to show.
pub fn screen_upright(font: &FontVec, module: crate::masterhub::Module, screen: u8, c: &ScreenContent) -> Option<(u32, u32, Vec<u8>)> {
    screen_canvas(font, module, screen, c).map(|(cv, _)| (cv.w, cv.h, cv.rgb))
}

/// The one choice of a picture per kind of module, upright, with the quality of its JPEG.
fn screen_canvas(font: &FontVec, module: crate::masterhub::Module, screen: u8, c: &ScreenContent) -> Option<(Canvas, u8)> {
    use crate::masterhub::Module;
    let view = |on: ViewScreen, v: &MeterView| Some((meter_view_canvas(font, on, v), VIEW_QUALITY));
    // A carousel on a key chosen for it or on the dial: its stops on that screen's size. A zone of
    // an N4 Pro's strip draws its own (`n4pro_canvas`).
    if let (false, Some(Strip::Carousel { layers, active })) = (module == Module::N4Pro && crate::n4pro::is_zone(screen), &c.strip) {
        let (w, h) = match module {
            Module::Dial => (crate::masterhub::DIAL_PIXELS, crate::masterhub::DIAL_PIXELS),
            Module::StreonorS6 => (crate::streonor::KEY_PIXELS, crate::streonor::KEY_PIXELS),
            Module::N4Pro => (crate::n4pro::KEY_PIXELS, crate::n4pro::KEY_PIXELS),
            _ => (crate::masterhub::KEY_PIXELS, crate::masterhub::KEY_PIXELS),
        };
        return Some((carousel_canvas(font, w, h, c.colour, layers, *active, true), KEY_QUALITY));
    }
    match (module, &c.meter) {
        (Module::N4Pro, _) => n4pro_canvas(font, screen, c),
        (Module::Dial, Some(v)) => view(ViewScreen::Dial, v),
        (Module::Dial, None) => Some((dial_canvas(font, c), KEY_QUALITY)),
        (Module::StreonorS6, Some(v)) => view(ViewScreen::S6Key, v),
        (Module::StreonorS6, None) => Some((key_canvas(font, c, crate::streonor::KEY_PIXELS), KEY_QUALITY)),
        (Module::Base | Module::Keypad | Module::Fader | Module::Knob | Module::Roller, Some(v)) => view(ViewScreen::MasterHubKey, v),
        (Module::Base | Module::Keypad | Module::Fader | Module::Knob | Module::Roller, None) => Some((key_canvas(font, c, crate::masterhub::KEY_PIXELS), KEY_QUALITY)),
    }
}

/// The one turn of a picture per kind of module, as its panel wants it: an N4 Pro's half a turn,
/// an S6's a quarter clockwise, the MasterHub's none.
fn turned(module: crate::masterhub::Module, cv: &mut Canvas) {
    use crate::masterhub::Module;
    match module {
        Module::N4Pro => cv.rgb = crate::n4pro::rotate_half(&cv.rgb),
        Module::StreonorS6 => cv.rgb = crate::streonor::rotate_clockwise(&cv.rgb, cv.w as usize),
        Module::Base | Module::Keypad | Module::Fader | Module::Knob | Module::Roller | Module::Dial => {}
    }
}

/// A 72x72 key: the colour as background, the title (two lines) and the value below it, bold
/// and as large as they fit, the whole block centred.
pub fn key_jpeg(font: &FontVec, c: &ScreenContent) -> Vec<u8> {
    screen_jpeg(font, crate::masterhub::Module::Keypad, 0, c)
}

/// A key of a Streonor S6 Mini: as a MasterHub key, at its 64x64, turned 90 degrees clockwise
/// as the panel wants it.
pub fn s6_key_jpeg(font: &FontVec, c: &ScreenContent) -> Vec<u8> {
    screen_jpeg(font, crate::masterhub::Module::StreonorS6, 0, c)
}

/// A screen of a Stream Dock N4 Pro, turned half a turn as the panel wants it: a key as a
/// MasterHub key at its 112x112, a zone of the strip the same in the middle of its 176x112, in the
/// key's colour and with its border round the whole zone.
pub fn n4pro_screen_jpeg(font: &FontVec, screen: u8, c: &ScreenContent) -> Vec<u8> {
    screen_jpeg(font, crate::masterhub::Module::N4Pro, screen, c)
}

/// `n4pro_screen_jpeg` upright, with the quality of its JPEG; None for a strip with no meter.
fn n4pro_canvas(font: &FontVec, screen: u8, c: &ScreenContent) -> Option<(Canvas, u8)> {
    let size = crate::n4pro::KEY_PIXELS;
    // The strip behind the zones: a receiver's meter, or nothing (taken away); a zone cleared shows it.
    if screen == crate::n4pro::STRIP_SCREEN || (crate::n4pro::is_zone(screen) && c.strip == Some(Strip::Clear)) {
        return match c.strip.as_ref().filter(|_| screen == crate::n4pro::STRIP_SCREEN) {
            Some(Strip::View { view, beside }) => Some((meter_view_canvas(font, ViewScreen::Strip { beside: *beside }, view), VIEW_QUALITY)),
            Some(Strip::Carousel { .. } | Strip::Clear) | None => None,
        };
    }
    if let (Some(v), false) = (&c.meter, crate::n4pro::is_zone(screen)) {
        return Some((meter_view_canvas(font, ViewScreen::N4Key, v), VIEW_QUALITY));
    }
    let cv = if let (true, Some(Strip::Carousel { layers, active })) = (crate::n4pro::is_zone(screen), &c.strip) {
        carousel_canvas(font, crate::n4pro::ZONE_WIDTH, size, c.colour, layers, *active, false)
    } else if crate::n4pro::is_zone(screen) {
        let mut zone = Canvas::new(crate::n4pro::ZONE_WIDTH, size, c.colour);
        zone.paste(&key_inside(font, c, size), ((crate::n4pro::ZONE_WIDTH - size) / 2) as i32, 0);
        if let Some(frame) = c.frame {
            zone.border((KEY_BORDER as f32 * size as f32 / crate::masterhub::KEY_PIXELS as f32).round() as i32, frame);
        }
        zone
    } else {
        key_canvas(font, c, size)
    };
    Some((cv, KEY_QUALITY))
}

/// The number of a carousel's layer that is on: large and bold.
const CAROUSEL_ON: f32 = 40.0;
/// The numbers of its other layers: smaller, in one stroke and grey.
const CAROUSEL_OTHER: f32 = 20.0;
const CAROUSEL_OTHER_COLOUR: [u8; 3] = [170, 170, 180];
/// The name of the layer that is on, under the numbers.
const CAROUSEL_NAME: f32 = 22.0;
/// How many stops a square screen shows at most: the one that is on and its neighbours.
pub const CAROUSEL_ROOM: usize = 4;

/// How many of a carousel's `count` stops a screen has room for: an N4 Pro's zone all of them
/// (`bounded` false), a key or the dial `CAROUSEL_ROOM`.
pub fn carousel_room(bounded: bool, count: usize) -> usize {
    if bounded {
        CAROUSEL_ROOM
    } else {
        count
    }
}

/// Which of a carousel's `count` stops a screen with room for `room` shows: all of them when they
/// fit, else `room` round the one that is on (or from the first when none is), held to the ends.
pub fn carousel_stops_shown(count: usize, active: Option<usize>, room: usize) -> std::ops::Range<usize> {
    let room = room.max(1);
    if count <= room {
        return 0..count;
    }
    let first = active.map_or(0, |a| a.saturating_sub(room / 2)).min(count - room);
    first..first + room
}

/// A screen with a carousel, `w` by `h`: its layers numbered from 1 in a row, the one that is on
/// large and bold, and that layer's name under them (nothing when none of them is on). An N4
/// Pro's zone (`bounded` false) shows them all, as it always did, its sizes those of its height
/// (`KEY_PIXELS`); a key or the dial at most `CAROUSEL_ROOM` round the one that is on
/// (`carousel_stops_shown`), each by its own number, in proportion to its height, and on the dial
/// inside its circle.
fn carousel_canvas(font: &FontVec, w: u32, h: u32, colour: [u8; 3], layers: &[String], active: Option<usize>, bounded: bool) -> Canvas {
    let mut cv = Canvas::new(w, h, colour);
    let (wf, hf) = (w as f32, h as f32);
    // The sizes and places: a zone's as they were, a square screen's in proportion to it, the
    // dial's row and name in from its edge, where its circle is still wide.
    let round = bounded && w == crate::masterhub::DIAL_PIXELS && h == crate::masterhub::DIAL_PIXELS;
    let zone = crate::n4pro::KEY_PIXELS as f32;
    let (on_size, other_size, name_size) = if bounded {
        (0.30 * hf, 0.18 * hf, 0.19 * hf)
    } else {
        (CAROUSEL_ON * hf / zone, CAROUSEL_OTHER * hf / zone, CAROUSEL_NAME * hf / zone)
    };
    let inset = if round { 0.15 * wf } else if bounded { 0.04 * wf } else { 0.0 };
    let (row_y, name_y) = if round { (0.50, 0.74) } else if bounded { (0.47, 0.86) } else { (0.48, 0.88) };
    let room = carousel_room(bounded, layers.len());
    let shown = carousel_stops_shown(layers.len(), active, room);
    let slot = (wf - 2.0 * inset) / shown.len().max(1) as f32;
    for (place, i) in shown.enumerate() {
        let on = active == Some(i);
        let (size, ink) = if on { (on_size, [255, 255, 255]) } else { (other_size, CAROUSEL_OTHER_COLOUR) };
        cv.text_centred_as(font, size, &(i + 1).to_string(), inset + (place as f32 + 0.5) * slot, hf * row_y, slot, ink, on);
    }
    if let Some(name) = active.and_then(|i| layers.get(i)) {
        let most = if round { 0.7 * wf } else { wf - 2.0 * inset.max(4.0) };
        cv.text_centred(font, name_size, name, wf / 2.0, hf * name_y, most, [255, 255, 255]);
    }
    cv
}

/// The labels of a strip meter's marks.
const STRIP_MARK: f32 = 24.0;
/// What it measures, at the left of its bar.
const STRIP_TITLE: f32 = 24.0;
/// Its reading, in the middle of its bar.
const STRIP_TEXT: f32 = 32.0;
/// Where the bar is on the strip and how high: low enough that the marks above and under it stay
/// clear of the strip's top and bottom edge, which the panel's frame shades from an angle (seen
/// on the panel with build 97).
const STRIP_BAR_TOP: i32 = 50;
const STRIP_BAR_HEIGHT: i32 = 44;
/// The strip's ground, round the meter.
const STRIP_GROUND: [u8; 3] = [15, 15, 20];

/// Where a strip's meter goes from and to: the whole strip, or the widest room between the zones
/// that stay zones of their own over it (bit `z` of `beside` for zone `z`), the first of equals.
pub fn strip_meter_span(beside: u8) -> (u32, u32) {
    use crate::n4pro::{STRIP_WIDTH, STRIP_ZONES, ZONE_LEFT, ZONE_PITCH, ZONE_WIDTH};
    let mut rooms = Vec::new();
    let mut from = 0;
    for z in (0..STRIP_ZONES as u32).filter(|z| beside & (1 << z) != 0) {
        let left = ZONE_LEFT + z * ZONE_PITCH;
        rooms.push((from, left));
        from = (left + ZONE_WIDTH).min(STRIP_WIDTH);
    }
    rooms.push((from, STRIP_WIDTH));
    rooms.into_iter().fold((0, 0), |best, room| if room.1.saturating_sub(room.0) > best.1 - best.0 { room } else { best })
}

/// The strip behind its zones with a bar meter as the desktop's: its marks above and under the bar,
/// what it measures at the left of the bar and its reading in the middle, a held peak as a yellow
/// line.
fn strip_meter(font: &FontVec, m: &BarMeter, beside: u8) -> Canvas {
    let (w, h) = (crate::n4pro::STRIP_WIDTH, crate::n4pro::STRIP_HEIGHT);
    let mut cv = Canvas::new(w, h, STRIP_GROUND);
    let (from, to) = strip_meter_span(beside);
    let (x, bw) = (from as i32 + 20, (to - from) as i32 - 40);
    let (y, bh) = (STRIP_BAR_TOP, STRIP_BAR_HEIGHT);
    let at = |share: f32| x + (bw as f32 * share.clamp(0.0, 1.0)).round() as i32;
    cv.rect(x, y, bw, bh, [35, 35, 35]);
    match m.fill {
        BarFill::GreenRed { red_from } => {
            let green = at(m.share.min(red_from)) - x;
            cv.rect(x, y, green, bh, [0, 180, 0]);
            if m.share > red_from {
                cv.rect(x + green, y, at(m.share) - x - green, bh, [220, 30, 30]);
            }
        }
        BarFill::One(c) => cv.rect(x, y, at(m.share) - x, bh, c),
    }
    if let Some(peak) = m.peak.filter(|p| *p > m.share) {
        cv.rect(at(peak) - 1, y, 3, bh, [255, 255, 0]);
    }
    for mark in &m.marks {
        let mx = at(mark.share);
        cv.rect(mx - 1, y - 8, 2, 8, mark.colour);
        cv.rect(mx - 1, y + bh, 2, 8, mark.colour);
        let baseline = if mark.below { (y + bh + 30) as f32 } else { (y - 14) as f32 };
        cv.text_centred(font, STRIP_MARK, &mark.label, mx as f32, baseline, 60.0, mark.colour);
    }
    let mid = (y + bh / 2) as f32 + STRIP_TEXT * 0.35;
    let title_w = Canvas::text_width(font, STRIP_TITLE, &m.title);
    cv.text_centred(font, STRIP_TITLE, &m.title, x as f32 + 10.0 + title_w / 2.0, (y + bh / 2) as f32 + STRIP_TITLE * 0.35, bw as f32 / 4.0, [255, 255, 255]);
    cv.text_centred(font, STRIP_TEXT, &m.text, (x + bw / 2) as f32, mid, bw as f32 * 0.6, m.text_colour);
    cv
}

/// The highest level of the columns of `levels` that fall in pixel `px` of `width` (of a waterfall
/// row: `None` only where none of them has one).
fn level_at<T: Copy + Ord + Default>(levels: &[T], px: usize, width: usize) -> T {
    // `px` is below `width`, so `from` is below `n`, and the range holds at least one column.
    let n = levels.len();
    let from = px * n / width;
    let to = ((px + 1) * n / width).clamp(from + 1, n);
    levels[from..to].iter().copied().max().unwrap_or_default()
}

/// The passband behind a spectrum, and the colour and opacity of its two edges: the desktop's
/// (`FILTER_BAND_RGB`, `FILTER_EDGE_RGBA` in the client's spectrum, whose colour test holds these to
/// them).
pub const VIEW_BAND: [u8; 3] = [25, 30, 55];
pub const VIEW_EDGE: [u8; 3] = [200, 200, 0];
pub const VIEW_EDGE_OPACITY: f32 = 120.0 / 255.0;

/// The JPEG quality of a meter on a screen: as a key's.
const VIEW_QUALITY: u8 = 85;
/// The quality of the JPEG of a screen with no meter.
const KEY_QUALITY: u8 = 85;

/// The receiver's name over a spectrum or waterfall, in the top right corner on a dark ground.
const VIEW_LABEL_GROUND: [u8; 3] = [0, 0, 0];
const VIEW_LABEL_GROUND_OPACITY: f32 = 0.6;

/// Where the receiver's name stands over a picture on the strip: this far from its left edge and
/// from its top.
const STRIP_LABEL_IN: i32 = 8;
const STRIP_LABEL_DOWN: i32 = 12;

/// The largest the receiver's name over a picture is, per screen; never smaller than `TEXT_MIN`.
fn view_label_size(screen: ViewScreen) -> f32 {
    match screen {
        ViewScreen::Strip { .. } => 22.0,
        ViewScreen::Dial => 16.0,
        ViewScreen::N4Key => 13.0,
        ViewScreen::MasterHubKey | ViewScreen::S6Key => TEXT_MIN,
    }
}

/// A receiver's meter on a screen of its own, as a baseline JPEG turned as the panel wants it.
/// Spectrum and waterfall take the whole screen (beside the zones of their own on the strip), with the
/// receiver's name small in their top right corner.
/// `scale` above 1 keeps one pixel in `scale` on each side and enlarges that again: less detail,
/// a smaller JPEG; `quality` is the JPEG's. `stamp`, when given, is written small in the top left
/// corner (a picture's number, to see on the panel whether every picture arrives).
pub fn meter_view_jpeg(font: &FontVec, screen: ViewScreen, v: &MeterView, scale: u32, quality: u8, stamp: Option<&str>) -> Vec<u8> {
    let mut cv = meter_view_canvas(font, screen, v);
    if let Some(stamp) = stamp {
        let size = if cv.h > 100 { 14.0 } else { TEXT_MIN };
        let w = Canvas::text_width(font, size, stamp) + 4.0;
        cv.rect(0, 0, w as i32, size as i32 + 3, [0, 0, 0]);
        cv.text_centred_as(font, size, stamp, w / 2.0, size, w, [255, 255, 255], false);
    }
    if scale > 1 {
        cv.coarser(scale);
    }
    turned(screen.module(), &mut cv);
    cv.jpeg_at(quality)
}

/// `meter_view_jpeg` before it is turned and made a JPEG.
fn meter_view_canvas(font: &FontVec, screen: ViewScreen, v: &MeterView) -> Canvas {
    let (w, h) = screen.size();
    // A strip has no room for the curved scale: there it is the bar.
    if let (ViewKind::Meter(m) | ViewKind::Analog(m), ViewScreen::Strip { beside }) = (&v.kind, screen) {
        return strip_meter(font, m, beside);
    }
    let mut cv = Canvas::new(w, h, if matches!(screen, ViewScreen::Strip { .. }) { STRIP_GROUND } else { [0, 0, 0] });
    match &v.kind {
        ViewKind::Meter(m) => {
            view_meter(&mut cv, font, m);
            return cv;
        }
        ViewKind::Analog(m) => {
            view_analog(&mut cv, font, m, screen == ViewScreen::Dial);
            return cv;
        }
        ViewKind::Spectrum(_) | ViewKind::Waterfall(_) | ViewKind::Both(..) => {}
    }
    let (x, pw, ph) = view_plot(screen);
    // The grid: behind a spectrum, as on the desktop; over a waterfall, which covers all behind
    // it, its frequency lines only and half see-through.
    let spectrum_grid = |cv: &mut Canvas, top: i32, ph: i32| {
        if let Some(g) = &v.grid {
            view_grid_lines(cv, g, true, 1.0, x, top, pw, ph);
        }
    };
    let waterfall_grid = |cv: &mut Canvas, top: i32, ph: i32| {
        if let Some(g) = &v.grid {
            view_grid_lines(cv, g, false, WATERFALL_GRID_OPACITY, x, top, pw, ph);
        }
    };
    match &v.kind {
        ViewKind::Meter(_) | ViewKind::Analog(_) => {}
        ViewKind::Spectrum(levels) => {
            spectrum_grid(&mut cv, 0, ph);
            view_spectrum(&mut cv, v, levels, x, 0, pw, ph);
        }
        ViewKind::Waterfall(rows) => {
            view_waterfall(&mut cv, v, rows, x, 0, pw, ph);
            waterfall_grid(&mut cv, 0, ph);
        }
        ViewKind::Both(levels, rows) => {
            let top = spectrum_height(screen, ph);
            spectrum_grid(&mut cv, 0, top);
            view_spectrum(&mut cv, v, levels, x, 0, pw, top);
            view_waterfall(&mut cv, v, rows, x, top, pw, ph - top);
            waterfall_grid(&mut cv, top, ph - top);
        }
    }
    // The name over the picture, on a dark ground it can be read on (`view_name_box`).
    let label = view_label_size(screen);
    let (lx, ly, label_w, label_h) = view_name_box(font, screen, &v.title);
    // The grid's values over the picture, as far as the screen has room for them, clear of the name.
    view_grid_values(&mut cv, font, &view_grid_labels(font, screen, v));
    for yy in ly..ly + label_h {
        for xx in lx..lx + label_w {
            cv.blend(xx, yy, VIEW_LABEL_GROUND, VIEW_LABEL_GROUND_OPACITY);
        }
    }
    cv.text_centred(font, label, &v.title, lx as f32 + label_w as f32 / 2.0, ly as f32 + label, label_w as f32, [220, 220, 220]);
    if let Some(note) = &v.note {
        let size = (h as f32 / 5.0).clamp(TEXT_MIN, STRIP_TEXT);
        cv.text_centred(font, size, note, (x + pw / 2) as f32, h as f32 / 2.0 + size * 0.35, pw as f32 * 0.9, [200, 200, 200]);
    }
    cv
}

/// The share of the wide strip the spectrum takes over its waterfall: a little more than half, for
/// the top edge of the strip lies under the panel's case when one sits in front of it.
const STRIP_SPECTRUM_SHARE: f32 = 0.55;

/// The height of the spectrum over its waterfall in a plot `ph` high: on the wide strip
/// `STRIP_SPECTRUM_SHARE` of it, elsewhere half.
pub fn spectrum_height(screen: ViewScreen, ph: i32) -> i32 {
    match screen {
        ViewScreen::Strip { .. } => (ph as f32 * STRIP_SPECTRUM_SHARE).round() as i32,
        ViewScreen::Dial | ViewScreen::MasterHubKey | ViewScreen::S6Key | ViewScreen::N4Key => ph / 2,
    }
}

/// How much of a frequency line shows over a waterfall.
const WATERFALL_GRID_OPACITY: f32 = 0.5;

/// A grid's lines over a plot, `opacity` of their colour: the frequencies across, the dB levels
/// down when `db`.
#[allow(clippy::too_many_arguments)]
fn view_grid_lines(cv: &mut Canvas, g: &Grid, db: bool, opacity: f32, x: i32, top: i32, pw: i32, ph: i32) {
    for (_, share) in g.freq_lines() {
        let lx = x + (share * pw as f32).round() as i32;
        for y in top..top + ph {
            cv.blend(lx, y, GRID_LINE, opacity);
        }
    }
    if db {
        for (_, share) in g.db_lines() {
            let ly = top + (share * ph as f32).round() as i32;
            for xx in x..x + pw {
                cv.blend(xx, ly, GRID_LINE, opacity);
            }
        }
    }
}

/// How many of a grid's values a screen shows, and how large: the strip all that fit, the dial a
/// few in the middle of its circle, the N4 Pro's key the middle frequency, the small keys none.
#[derive(Debug, Clone, Copy, PartialEq)]
struct GridValues {
    size: f32,
    /// At most this many frequencies, those nearest the middle; `None` all that fit.
    freqs: Option<usize>,
    /// At most this many dB levels, those nearest the middle; `None` all.
    dbs: Option<usize>,
    /// Only the frequency in the middle of the view, not the lines'.
    middle_only: bool,
    /// The dB values this far in from the left, and the frequencies this far up from the bottom.
    db_in: f32,
    freq_up: f32,
}

fn grid_values(screen: ViewScreen) -> Option<GridValues> {
    match screen {
        ViewScreen::Strip { .. } => Some(GridValues { size: 15.0, freqs: None, dbs: None, middle_only: false, db_in: 3.0, freq_up: 5.0 }),
        ViewScreen::Dial => Some(GridValues { size: 14.0, freqs: Some(3), dbs: Some(2), middle_only: false, db_in: 34.0, freq_up: 62.0 }),
        ViewScreen::N4Key => Some(GridValues { size: 12.0, freqs: Some(1), dbs: Some(0), middle_only: true, db_in: 0.0, freq_up: 4.0 }),
        ViewScreen::MasterHubKey | ViewScreen::S6Key => None,
    }
}

/// Which of `items` get their value: from the middle share (0.5) out, each whose place (`span`,
/// from and to along its axis) fits on the screen (`fits`) and keeps clear of those taken, at most
/// `n`; in the order of their share.
fn chosen<T: Copy>(items: Vec<(T, f32)>, n: Option<usize>, gap: f32, span: impl Fn(T, f32) -> (f32, f32), fits: impl Fn(T, f32) -> bool) -> Vec<(T, f32)> {
    let mut by = items;
    by.sort_by(|a, b| (a.1 - 0.5).abs().total_cmp(&(b.1 - 0.5).abs()));
    let mut taken: Vec<(T, f32)> = Vec::new();
    for (item, share) in by {
        if n.is_some_and(|n| taken.len() >= n) {
            break;
        }
        let (from, to) = span(item, share);
        let clear = taken.iter().all(|&(t, s)| {
            let (f, e) = span(t, s);
            to + gap <= f || e + gap <= from
        });
        if clear && fits(item, share) {
            taken.push((item, share));
        }
    }
    taken.sort_by(|a, b| a.1.total_cmp(&b.1));
    taken
}

/// One of a grid's values as a screen shows it: its text and the box of its dark ground.
#[derive(Debug, Clone, PartialEq)]
pub struct GridLabel {
    pub text: String,
    /// A dB level (at the left), else a frequency (along the bottom).
    pub db: bool,
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    pub size: f32,
}

/// Which of a grid's values a screen shows and where: the frequencies along the bottom, the dB
/// levels at the left of the spectrum (`db_height`, from the top), none touching another or the
/// name's box (`name`: left, top, width, height), and on the dial inside its circle. The plot is
/// `pw` wide from `x`, `ph` high.
#[allow(clippy::too_many_arguments)]
fn grid_labels(font: &FontVec, screen: ViewScreen, g: &Grid, db_height: Option<i32>, name: (i32, i32, i32, i32), x: i32, pw: i32, ph: i32) -> Vec<GridLabel> {
    let Some(at) = grid_values(screen) else { return Vec::new() };
    let (w, h) = screen.size();
    // Whether a box lies on the screen, clear of the name: on the dial within its circle.
    let shows = |x0: f32, y0: f32, x1: f32, y1: f32| {
        let (nx, ny, nw, nh) = (name.0 as f32, name.1 as f32, name.2 as f32, name.3 as f32);
        if x1 + 2.0 > nx && x0 < nx + nw + 2.0 && y1 + 2.0 > ny && y0 < ny + nh + 2.0 {
            return false;
        }
        if screen != ViewScreen::Dial {
            return x0 >= x as f32 && x1 <= (x + pw) as f32 && y0 >= 0.0 && y1 <= h as f32;
        }
        let (cx, cy, r) = (w as f32 / 2.0, h as f32 / 2.0, w as f32 / 2.0 - 2.0);
        [(x0, y0), (x1, y0), (x0, y1), (x1, y1)].iter().all(|&(px, py)| (px - cx).powi(2) + (py - cy).powi(2) <= r * r)
    };
    let width = |text: &str| Canvas::text_width(font, at.size, text) + 4.0;
    let line_h = (at.size * 1.25).ceil();
    let mut out = Vec::new();
    let baseline = ph as f32 - at.freq_up;
    let freqs = if at.middle_only {
        vec![(g.start_hz + g.span_hz / 2.0, 0.5)]
    } else {
        let edge = Grid::FREQ_VALUE_EDGE;
        g.freq_lines().into_iter().filter(|&(_, share)| (edge..=1.0 - edge).contains(&share)).collect()
    };
    let at_x = |hz: f64, share: f32| {
        let cx = x as f32 + share * pw as f32;
        let w = width(&g.freq_text(hz));
        (cx - w / 2.0, cx + w / 2.0)
    };
    let (top, bottom) = (baseline - at.size, baseline - at.size + line_h);
    for (hz, share) in chosen(freqs, at.freqs, 4.0, at_x, |hz, share| {
        let (x0, x1) = at_x(hz, share);
        shows(x0, top, x1, bottom)
    }) {
        let (x0, x1) = at_x(hz, share);
        out.push(GridLabel { text: g.freq_text(hz), db: false, x0, y0: top, x1, y1: bottom, size: at.size });
    }
    let Some(height) = db_height else { return out };
    let lowest = top - line_h * 0.3;
    let at_y = |_: f32, share: f32| {
        let top = (share * height as f32).round() + 1.0;
        (top, top + line_h)
    };
    let x0 = x as f32 + at.db_in;
    for (db, share) in chosen(g.db_lines(), at.dbs, 2.0, at_y, |db, share| {
        let (y0, y1) = at_y(db, share);
        y0 + at.size <= lowest && y1 <= height as f32 && shows(x0, y0, x0 + width(&format!("{db:.0}")), y1)
    }) {
        let text = format!("{db:.0}");
        let (y0, y1) = at_y(db, share);
        out.push(GridLabel { x1: x0 + width(&text), text, db: true, x0, y0, y1, size: at.size });
    }
    out
}

/// Where a view's picture stands on its screen: from the left, its width and height.
fn view_plot(screen: ViewScreen) -> (i32, i32, i32) {
    let (w, h) = screen.size();
    let (from, to) = match screen {
        ViewScreen::Strip { beside } => strip_meter_span(beside),
        _ => (0, w),
    };
    (from as i32, (to - from) as i32, h as i32)
}

/// The box of a view's name over its picture: left, top, width, height. In its top right corner;
/// the dial's corner lies outside its circle, so there it goes down and in to where it shows; on
/// the wide strip it stands on the left, a little down from the top.
pub fn view_name_box(font: &FontVec, screen: ViewScreen, title: &str) -> (i32, i32, i32, i32) {
    let (x, pw, _) = view_plot(screen);
    let label = view_label_size(screen);
    let label_w = (Canvas::text_width(font, label, title) + 2.0 * BOLD_PX + 4.0).ceil() as i32;
    let label_h = (label * 1.25).ceil() as i32;
    let (lx, ly) = match screen {
        ViewScreen::Dial => (x + pw - label_w - 44, 40),
        ViewScreen::Strip { .. } => (x + STRIP_LABEL_IN, STRIP_LABEL_DOWN),
        ViewScreen::MasterHubKey | ViewScreen::S6Key | ViewScreen::N4Key => (x + pw - label_w, 0),
    };
    (lx, ly, label_w, label_h)
}

/// The grid's values a view shows on its screen (`grid_labels`), and the box of its name they keep
/// clear of: none for a meter or without a grid; dB levels only where there is a spectrum.
pub fn view_grid_labels(font: &FontVec, screen: ViewScreen, v: &MeterView) -> Vec<GridLabel> {
    let Some(g) = &v.grid else { return Vec::new() };
    let (x, pw, ph) = view_plot(screen);
    let db_height = match &v.kind {
        ViewKind::Spectrum(_) => Some(ph),
        ViewKind::Both(..) => Some(spectrum_height(screen, ph)),
        ViewKind::Waterfall(_) => None,
        ViewKind::Meter(_) | ViewKind::Analog(_) => return Vec::new(),
    };
    grid_labels(font, screen, g, db_height, view_name_box(font, screen, &v.title), x, pw, ph)
}

/// A grid's values on a dark ground they can be read on.
fn view_grid_values(cv: &mut Canvas, font: &FontVec, labels: &[GridLabel]) {
    for l in labels {
        for yy in l.y0.round() as i32..l.y1.round() as i32 {
            for xx in l.x0.round() as i32..l.x1.ceil() as i32 {
                cv.blend(xx, yy, VIEW_LABEL_GROUND, VIEW_LABEL_GROUND_OPACITY);
            }
        }
        cv.text_centred(font, l.size, &l.text, (l.x0 + l.x1) / 2.0, l.y0 + l.size, l.x1 - l.x0, GRID_TEXT);
    }
}

/// The passband's edges over a plot: thin lines, half see-through, as on the desktop.
fn view_band_edges(cv: &mut Canvas, band: Option<(f32, f32)>, x: i32, top: i32, pw: i32, ph: i32) {
    let Some((lo, hi)) = band else { return };
    for edge in [lo, hi] {
        if (0.0..=1.0).contains(&edge) {
            let ex = x + (edge * pw as f32).round() as i32;
            for y in top..top + ph {
                cv.blend(ex, y, VIEW_EDGE, VIEW_EDGE_OPACITY);
            }
        }
    }
}

/// A spectrum as the desktop draws one: the passband behind it, each column filled from its top
/// to the bottom in the colour of its top at the fill's opacity, the line in that colour over it.
fn view_spectrum(cv: &mut Canvas, v: &MeterView, levels: &[u8], x: i32, top: i32, pw: i32, ph: i32) {
    if let Some((lo, hi)) = v.band {
        let (a, b) = ((lo.clamp(0.0, 1.0) * pw as f32) as i32, (hi.clamp(0.0, 1.0) * pw as f32) as i32);
        cv.rect(x + a, top, b - a, ph, VIEW_BAND);
    }
    if !levels.is_empty() && pw > 0 {
        let colour = |level: u8| v.palette.get(usize::from(level)).copied().unwrap_or([255, 255, 255]);
        let thick = (ph / 60).max(1);
        let mut last: Option<i32> = None;
        for px in 0..pw as usize {
            let level = level_at(levels, px, pw as usize);
            let c = colour(level);
            let y = top + ph - 1 - (i32::from(level) * (ph - 1) + 127) / 255;
            for yy in y..top + ph {
                cv.blend(x + px as i32, yy, c, v.fill);
            }
            let from = last.unwrap_or(y);
            cv.rect(x + px as i32, from.min(y), 1, (from - y).abs() + thick, c);
            last = Some(y);
        }
    }
    view_band_edges(cv, v.band, x, top, pw, ph);
}

/// A waterfall, newest row on top, the rows together as high as the plot: row `n` from
/// `n * ph / rows` to `(n + 1) * ph / rows`, at least one pixel. Each line of pixels shows one row,
/// the newest that reaches it, so where there are fewer pixels than rows an older row never shows
/// through; an empty row (none came yet) and a column where the row has nothing stay dark.
fn view_waterfall(cv: &mut Canvas, v: &MeterView, rows: &[Vec<Option<u8>>], x: i32, top: i32, pw: i32, ph: i32) {
    if pw > 0 && ph > 0 && !rows.is_empty() {
        let n_rows = rows.len() as i32;
        let colour = |level: u8| v.palette.get(usize::from(level)).copied().unwrap_or([255, 255, 255]);
        for y in 0..ph {
            // The newest row whose band reaches this line.
            let Some(row) = (0..n_rows).find(|n| (n + 1) * ph / n_rows > y || n * ph / n_rows >= y).map(|n| &rows[n as usize]) else {
                continue;
            };
            if row.is_empty() {
                continue;
            }
            for px in 0..pw as usize {
                if let Some(level) = level_at(row, px, pw as usize) {
                    cv.rect(x + px as i32, top + y, 1, 1, colour(level));
                }
            }
        }
    }
    view_band_edges(cv, v.band, x, top, pw, ph);
}

/// The S reading on a square or round screen: what it measures and its reading above, the bar
/// with its held peak in the middle, the marks under it, a label left out where it would touch the
/// one before.
fn view_meter(cv: &mut Canvas, font: &FontVec, m: &BarMeter) {
    // Its sizes are the dial's, in proportion on a smaller screen.
    let k = cv.w as f32 / crate::masterhub::DIAL_PIXELS as f32;
    let (bx, bw) = ((24.0 * k).round() as i32, (192.0 * k).round() as i32);
    let (by, bh) = ((130.0 * k).round() as i32, (22.0 * k).round().max(4.0) as i32);
    cv.text_centred(font, (26.0 * k).max(TEXT_MIN), &m.title, cv.w as f32 / 2.0, 70.0 * k, 170.0 * k, [255, 255, 255]);
    cv.text_centred(font, (34.0 * k).max(TEXT_MIN + 2.0), &m.text, cv.w as f32 / 2.0, 112.0 * k, 220.0 * k, m.text_colour);
    let at = |share: f32| bx + (bw as f32 * share.clamp(0.0, 1.0)).round() as i32;
    cv.rect(bx, by, bw, bh, [35, 35, 35]);
    match m.fill {
        BarFill::GreenRed { red_from } => {
            let green = at(m.share.min(red_from)) - bx;
            cv.rect(bx, by, green, bh, [0, 180, 0]);
            if m.share > red_from {
                cv.rect(bx + green, by, at(m.share) - bx - green, bh, [220, 30, 30]);
            }
        }
        BarFill::One(c) => cv.rect(bx, by, at(m.share) - bx, bh, c),
    }
    if let Some(peak) = m.peak.filter(|p| *p > m.share) {
        cv.rect(at(peak) - 1, by, 2, bh, [255, 255, 0]);
    }
    let size = (16.0 * k).max(TEXT_MIN);
    let mut free_from = i32::MIN;
    for mark in &m.marks {
        let mx = at(mark.share);
        cv.rect(mx, by + bh, 1, (6.0 * k).round().max(2.0) as i32, mark.colour);
        let half = (Canvas::text_width(font, size, &mark.label) / 2.0).ceil() as i32 + 1;
        if !mark.label.is_empty() && mx - half >= free_from {
            cv.text_centred_as(font, size, &mark.label, mx as f32, (by + bh) as f32 + size + 4.0 * k, (half * 2) as f32 + 2.0, mark.colour, false);
            free_from = mx + half;
        }
    }
}

/// The S reading on a curved scale, as the desktop's analog meter, on a square or (`round`) the
/// dial's screen: what it measures above, the scale with its marks and their labels (a label left
/// out where it would touch the one before), the held peak and the needle from a pivot under the
/// middle, the reading under it. The scale is green up to S9 and red above, or in its one colour
/// (`BarFill`), as the bar.
fn view_analog(cv: &mut Canvas, font: &FontVec, m: &BarMeter, round: bool) {
    // Its sizes are the dial's, in proportion on a smaller screen.
    let k = cv.w as f32 / crate::masterhub::DIAL_PIXELS as f32;
    // The pivot and the radius, on the dial in from its round edge.
    let (cx, cy, r) = if round { (120.0 * k, 188.0 * k, 104.0 * k) } else { (120.0 * k, 200.0 * k, 132.0 * k) };
    let (from, to) = ((-145.0f32).to_radians(), (-35.0f32).to_radians());
    let at = |share: f32, radius: f32| {
        let a = from + share.clamp(0.0, 1.0) * (to - from);
        (cx + a.cos() * radius, cy + a.sin() * radius)
    };
    let title_base = if round { 56.0 * k } else { 30.0 * k };
    cv.text_centred(font, (24.0 * k).max(TEXT_MIN), &m.title, cx, title_base, 150.0 * k, [255, 255, 255]);
    let colour_at = |share: f32| match m.fill {
        BarFill::GreenRed { red_from } if share < red_from => ANALOG_GREEN,
        BarFill::GreenRed { .. } => ANALOG_RED,
        BarFill::One(c) => c,
    };
    const SEGMENTS: i32 = 60;
    for i in 0..SEGMENTS {
        let (t0, t1) = (i as f32 / SEGMENTS as f32, (i + 1) as f32 / SEGMENTS as f32);
        cv.line(at(t0, r - 4.0 * k), at(t1, r - 4.0 * k), (5.0 * k).max(1.0), colour_at(t0), 1.0);
    }
    let size = (15.0 * k).max(TEXT_MIN);
    let mut free_from = f32::MIN;
    for mark in &m.marks {
        cv.line(at(mark.share, r - 10.0 * k), at(mark.share, r + 2.0 * k), (1.5 * k).max(1.0), mark.colour, 1.0);
        let (lx, ly) = at(mark.share, r + 15.0 * k);
        let half = Canvas::text_width(font, size, &mark.label) / 2.0 + 1.0;
        if !mark.label.is_empty() && lx - half >= free_from {
            cv.text_centred_as(font, size, &mark.label, lx, ly + size * 0.35, half * 2.0 + 2.0, mark.colour, false);
            free_from = lx + half;
        }
    }
    if let Some(peak) = m.peak.filter(|p| *p > m.share) {
        let a = from + peak.clamp(0.0, 1.0) * (to - from);
        cv.line((cx + a.cos() * 15.0 * k, cy + a.sin() * 15.0 * k), at(peak, r + 2.0 * k), (2.0 * k).max(1.0), [255, 255, 0], 0.6);
    }
    let needle = match m.fill {
        BarFill::GreenRed { .. } => [255, 255, 255],
        BarFill::One(_) => ANALOG_NEEDLE_ONE,
    };
    cv.line((cx, cy), at(m.share, r + 2.0 * k), (3.0 * k).max(1.0), needle, 1.0);
    let dot = (8.0 * k).max(2.0);
    cv.rect((cx - dot / 2.0).round() as i32, (cy - dot / 2.0).round() as i32, dot.round() as i32, dot.round() as i32, needle);
    let value_base = if round { 222.0 * k } else { 234.0 * k };
    cv.text_centred(font, (26.0 * k).max(TEXT_MIN), &m.text, cx, value_base, if round { 120.0 * k } else { 200.0 * k }, m.text_colour);
}

/// The colours of the curved scale and of its needle when the scale has one colour (sending), as
/// the desktop's analog meter.
const ANALOG_GREEN: [u8; 3] = [0, 140, 0];
const ANALOG_RED: [u8; 3] = [180, 40, 40];
const ANALOG_NEEDLE_ONE: [u8; 3] = [255, 60, 60];

/// The largest a title over an icon is on a 72x72 key; a longer one is made to fit.
const ICON_TITLE: f32 = 15.0;

/// A title over an icon that would become smaller than this on one line goes on two lines.
const ICON_TITLE_ONE_LINE: f32 = 11.0;

/// The largest a title of two lines over an icon is on a 72x72 key.
const ICON_TITLE_TWO_LINES: f32 = 12.0;

/// The largest a value that comes first (`value_first`) is on a 72x72 key with an icon.
const ICON_VALUE_FIRST: f32 = 25.0;

/// Where the parts of a 72x72 key with an icon go: the baselines of the title's lines at the top,
/// the value and the bar at the bottom, and the icon's box (top, bottom) in between, as large as
/// is left. A value that comes first with no title goes over the icon.
fn icon_key_layout(title_lines: usize, value: bool, bar: bool, value_first: bool) -> (Vec<f32>, f32, f32, f32, f32) {
    if title_lines == 0 && value && value_first && !bar {
        return (Vec::new(), 34.0, 67.0, 26.0, 61.0);
    }
    let (titles, icon_top) = if title_lines > 1 { (vec![13.0, 24.0], 28.0) } else { (vec![14.0], 18.0) };
    let bar_top = 61.0;
    let (value_base, icon_bottom) = match (value, bar) {
        (true, false) if value_first => (64.0, 42.0),
        (true, true) => (58.0, 44.0),
        (true, false) => (65.0, 51.0),
        (false, true) => (0.0, 58.0),
        (false, false) => (0.0, 66.0),
    };
    (titles, icon_top, icon_bottom, value_base, bar_top)
}

/// A square key `size` pixels wide; its border last, over the edge of a bar.
fn key_canvas(font: &FontVec, c: &ScreenContent, size: u32) -> Canvas {
    let mut cv = key_inside(font, c, size);
    if let Some(frame) = c.frame {
        cv.border((KEY_BORDER as f32 * size as f32 / crate::masterhub::KEY_PIXELS as f32).round() as i32, frame);
    }
    cv
}

/// What is on a key, laid out as the 72x72 MasterHub key and scaled.
fn key_inside(font: &FontVec, c: &ScreenContent, size: u32) -> Canvas {
    let k = size as f32 / crate::masterhub::KEY_PIXELS as f32;
    let mut cv = Canvas::new(size, size, c.colour);
    if c.icon.is_some() || c.overlay.is_some() {
        // On two lines when one would be hard to read; not where the value is what counts.
        let small = Canvas::fitting(font, ICON_TITLE, &c.title, TEXT_WIDTH) < ICON_TITLE_ONE_LINE;
        let lines = if c.title.is_empty() && c.value_first {
            Vec::new()
        } else if small && !c.value_first {
            two_lines(&c.title, 0)
        } else {
            vec![c.title.clone()]
        };
        let largest = if lines.len() > 1 { ICON_TITLE_TWO_LINES } else { ICON_TITLE };
        let (titles, top, bottom, value_base, bar_top) = icon_key_layout(lines.len(), !c.value.is_empty(), c.bar.is_some(), c.value_first);
        for (line, base) in lines.iter().zip(titles) {
            cv.text_centred(font, largest * k, line, 36.0 * k, base * k, TEXT_WIDTH * k, WHITE);
        }
        cv.pictures(c, 8.0 * k, top * k, 56.0 * k, (bottom - top) * k);
        if !c.value.is_empty() {
            let size = if c.value_first && c.bar.is_none() { ICON_VALUE_FIRST } else { 14.0 };
            cv.text_centred(font, size * k, &c.value, 36.0 * k, value_base * k, TEXT_WIDTH * k, WHITE);
        }
        if let Some(share) = c.bar {
            cv.bar((6.0 * k).round() as i32, (bar_top * k).floor() as i32, (60.0 * k).round() as i32, (5.0 * k).round() as i32, share, c.bar_red_from);
        }
        return cv;
    }
    let lines = two_lines(&c.title, 8);
    let (titles, value_base, bar_top) = key_layout(lines.len(), !c.value.is_empty(), c.bar.is_some());
    for (line, base) in lines.iter().zip(titles) {
        cv.text_centred(font, 15.0 * k, line, 36.0 * k, base * k, TEXT_WIDTH * k, WHITE);
    }
    if !c.value.is_empty() {
        cv.text_centred(font, 19.0 * k, &c.value, 36.0 * k, value_base * k, TEXT_WIDTH * k, WHITE);
    }
    if let Some(share) = c.bar {
        cv.bar((6.0 * k).round() as i32, (bar_top * k).floor() as i32, (60.0 * k).round() as i32, (8.0 * k).round() as i32, share, c.bar_red_from);
    }
    cv
}

/// The dial's round screen (`masterhub::DIAL_PIXELS` square, only the circle shows): black, the title in the accent
/// colour, the value large in the middle, the bar under it.
pub fn dial_jpeg(font: &FontVec, c: &ScreenContent) -> Vec<u8> {
    screen_jpeg(font, crate::masterhub::Module::Dial, 0, c)
}

/// `dial_jpeg` without a meter, before it is made a JPEG.
fn dial_canvas(font: &FontVec, c: &ScreenContent) -> Canvas {
    let mut cv = Canvas::new(crate::masterhub::DIAL_PIXELS, crate::masterhub::DIAL_PIXELS, [0, 0, 0]);
    if let Some(frame) = c.frame {
        cv.ring(108.0, 119.0, frame);
    }
    let accent = if c.colour == [0, 0, 0] { WHITE } else { c.colour };
    // The icon above the title, where the circle is still wide enough for it.
    cv.pictures(c, 98.0, 14.0, 44.0, 44.0);
    if !c.title.is_empty() {
        cv.text_centred(font, 26.0, &c.title, 120.0, 82.0, 170.0, accent);
    }
    if !c.value.is_empty() {
        cv.text_centred(font, 40.0, &c.value, 120.0, 135.0, 196.0, WHITE);
    }
    if let Some(share) = c.bar {
        cv.bar(45, 158, 150, 14, share, c.bar_red_from);
    }
    cv
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Which stops a screen shows: all when they fit; else as many as fit round the one that is
    /// on, held to the first and the last; from the first when none is on.
    #[test]
    fn a_screen_shows_the_stops_round_the_one_that_is_on() {
        assert_eq!(carousel_stops_shown(3, Some(1), 4), 0..3, "fits");
        assert_eq!(carousel_stops_shown(4, Some(3), 4), 0..4, "exactly fits");
        assert_eq!(carousel_stops_shown(5, Some(0), 4), 0..4, "one over, at the first");
        assert_eq!(carousel_stops_shown(5, Some(4), 4), 1..5, "one over, at the last");
        assert_eq!(carousel_stops_shown(8, Some(4), 4), 2..6, "round it");
        assert_eq!(carousel_stops_shown(8, None, 4), 0..4, "none on");
        assert_eq!(carousel_stops_shown(8, Some(7), 1), 7..8, "room for one");
        assert_eq!(carousel_stops_shown(0, None, 4), 0..0);
        assert_eq!((carousel_room(true, 9), carousel_room(false, 9)), (CAROUSEL_ROOM, 9), "a key a few, a zone all");
    }

    /// The block on a key is centred from top to bottom and stays inside it, the fullest one too,
    /// with its bar inside the border.
    #[test]
    fn a_key_is_laid_out_in_the_middle() {
        let (t, v, b) = key_layout(2, true, true);
        assert!(t[0] - 15.0 * 0.8 >= 2.0 && b + 8.0 <= (72 - KEY_BORDER) as f32, "{t:?} {v} {b}");
        assert!(v + 19.0 * 0.2 < b, "the value above the bar: {v} {b}");
        assert!(t[1] < v && v < b);
        let (t, v, _) = key_layout(1, true, false);
        let (top, bottom) = (t[0] - 12.0, v + 19.0 * 0.2);
        assert!((top - (72.0 - bottom)).abs() <= 1.0, "centred: {top} {bottom}");
    }

    /// A PNG of `w` by `h` in one colour, its left half transparent when `half_clear`.
    fn png(w: u32, h: u32, colour: [u8; 3], half_clear: bool) -> Vec<u8> {
        let img = image::RgbaImage::from_fn(w, h, |x, _| {
            let a = if half_clear && x < w / 2 { 0 } else { 255 };
            image::Rgba([colour[0], colour[1], colour[2], a])
        });
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).expect("encodes");
        out.into_inner()
    }

    /// A PNG is read as it is, made no larger than `ICON_MAX` with its shape kept; anything else
    /// is refused with a reason.
    #[test]
    fn an_icon_is_read_from_a_png() {
        let small = Icon::from_png(&png(20, 10, [200, 0, 0], false), 1).expect("reads");
        assert_eq!((small.w, small.h, small.rgba.len()), (20, 10, 20 * 10 * 4));
        assert_eq!(&small.rgba[..4], &[200, 0, 0, 255]);
        let big = Icon::from_png(&png(400, 200, [0, 200, 0], false), 2).expect("reads");
        assert_eq!((big.w, big.h), (ICON_MAX, ICON_MAX / 2), "made smaller, its shape kept");
        assert!(Icon::from_png(b"not a picture", 3).is_err());
        assert!(Icon::from_png(&jpeg_bytes(), 4).is_err(), "a JPEG is not taken for a PNG");
        assert_eq!(small, Icon { id: 1, w: 0, h: 0, rgba: Vec::new() }, "two readings differ only by their id");
    }

    fn jpeg_bytes() -> Vec<u8> {
        Canvas::new(8, 8, [10, 20, 30]).jpeg_at(KEY_QUALITY)
    }

    /// A PNG or a JPEG becomes the PNG of an icon file, read back as an icon of the same size: a
    /// small one as it is, a large one no larger than `ICON_MAX` with its shape kept. Anything else,
    /// and a picture larger than `ICON_SOURCE_MAX`, is refused with a reason.
    #[test]
    fn a_png_or_jpeg_becomes_an_icon_file() {
        let read = |file: Vec<u8>| Icon::from_png(&file, 1).expect("an icon file reads as an icon");
        let small = read(icon_file_of(&png(20, 10, [200, 0, 0], true)).expect("a PNG"));
        assert_eq!((small.w, small.h), (20, 10));
        assert_eq!((&small.rgba[..4], &small.rgba[small.rgba.len() - 4..]), (&[200u8, 0, 0, 0][..], &[200u8, 0, 0, 255][..]), "its transparency kept");
        let big = read(icon_file_of(&png(400, 200, [0, 200, 0], false)).expect("a large PNG"));
        assert_eq!((big.w, big.h), (ICON_MAX, ICON_MAX / 2), "made smaller, its shape kept");
        let jpeg = read(icon_file_of(&jpeg_bytes()).expect("a JPEG"));
        assert_eq!((jpeg.w, jpeg.h), (8, 8));
        assert!(jpeg.rgba.chunks(4).all(|p| p[3] == 255), "a JPEG has no transparency");
        // The head of a GIF, which is known by its first bytes and refused for its kind.
        let gif = b"GIF89a\x04\x00\x04\x00\x00\x00\x00;".to_vec();
        assert_eq!(icon_file_of(&gif), Err(PictureRefused::NotAPicture), "a GIF");
        assert_eq!(icon_file_of(b"not a picture"), Err(PictureRefused::NotAPicture), "text");
        // A picture as wide as the bound is taken when let go; one wider is refused for its size,
        // before it is decoded, as the icons folder refuses it.
        let most = ICON_SOURCE_MAX;
        let photo = read(icon_file_of(&png(most, 2, [1, 2, 3], false)).expect("at the bound"));
        assert_eq!((photo.w, photo.h), (ICON_MAX, 1));
        assert_eq!(icon_file_of(&png(most + 1, 1, [1, 2, 3], false)), Err(PictureRefused::TooLarge { w: most + 1, h: 1, most }), "too wide");
        assert_eq!(icon_file_of(&png(1, most + 1, [1, 2, 3], false)), Err(PictureRefused::TooLarge { w: 1, h: most + 1, most }), "too high");
        assert!(Icon::from_png(&png(most + 1, 1, [1, 2, 3], false), 9).is_err(), "the folder the same");
        // Only a header that says it is too wide, with no pixel after it: refused for its size, so
        // its size was read before anything was decoded (decoding it is a read error).
        assert_eq!(icon_file_of(&png_head(most + 1, 1)), Err(PictureRefused::TooLarge { w: most + 1, h: 1, most }), "from its header");
        assert!(matches!(icon_file_of(&png_head(4, 1)), Err(PictureRefused::Unreadable(_))), "a header that fits is decoded, and has nothing");
    }

    /// A PNG of its signature, its header chunk (`w` by `h`, 8-bit RGB), an empty data chunk and
    /// its end: no pixel data.
    fn png_head(w: u32, h: u32) -> Vec<u8> {
        fn crc32(bytes: &[u8]) -> u32 {
            let mut crc = !0u32;
            for b in bytes {
                crc ^= u32::from(*b);
                for _ in 0..8 {
                    crc = if crc & 1 == 1 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
                }
            }
            !crc
        }
        let chunk = |body: &[u8]| [&((body.len() - 4) as u32).to_be_bytes()[..], body, &crc32(body).to_be_bytes()].concat();
        let head: Vec<u8> = [&b"IHDR"[..], &w.to_be_bytes(), &h.to_be_bytes(), &[8, 2, 0, 0, 0]].concat();
        // An empty data chunk and the end, so that the header is all there is to read.
        [&b"\x89PNG\r\n\x1a\n"[..], &chunk(&head), &chunk(b"IDAT"), &chunk(b"IEND")].concat()
    }

    /// A JPEG that says in its EXIF that it stands turned (a phone's photo held upright, stored
    /// lying) becomes an icon that stands: its width and height swap, and its top left pixel is
    /// what was the bottom left.
    #[test]
    fn a_turned_photo_becomes_an_icon_that_stands() {
        use image::ImageEncoder;
        // Lying, 16 wide and 8 high: the left half red, the right half blue.
        let lying = image::RgbImage::from_fn(16, 8, |x, _| image::Rgb(if x < 8 { [220, 0, 0] } else { [0, 0, 220] }));
        // A TIFF chunk with one entry: orientation (0x0112), a short, 6 = turned a quarter clockwise.
        let exif: Vec<u8> = [&b"II*\0"[..], &8u32.to_le_bytes(), &1u16.to_le_bytes(), &0x0112u16.to_le_bytes(), &3u16.to_le_bytes(), &1u32.to_le_bytes(), &6u16.to_le_bytes(), &[0, 0], &0u32.to_le_bytes()].concat();
        let jpeg = |exif: Option<&[u8]>| {
            let mut out = Vec::new();
            let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 95);
            if let Some(exif) = exif {
                encoder.set_exif_metadata(exif.to_vec()).expect("a JPEG takes EXIF");
            }
            encoder.write_image(lying.as_raw(), 16, 8, image::ExtendedColorType::Rgb8).expect("encodes");
            out
        };
        let read = |file: Vec<u8>| Icon::from_png(&file, 1).expect("an icon file reads as an icon");
        let flat = read(icon_file_of(&jpeg(None)).expect("as it lies"));
        assert_eq!((flat.w, flat.h), (16, 8), "without EXIF as it is");
        let stands = read(icon_file_of(&jpeg(Some(&exif))).expect("turned"));
        assert_eq!((stands.w, stands.h), (8, 16), "turned, it stands");
        // A quarter clockwise: the left (red) half becomes the top.
        let (top, bottom) = (&stands.rgba[..4], &stands.rgba[stands.rgba.len() - 4..]);
        assert!(top[0] > 150 && top[2] < 80 && bottom[2] > 150 && bottom[0] < 80, "red on top, blue under it: {top:?} {bottom:?}");
        // One larger than an icon, made smaller as well as turned: 200 by 100 becomes 48 by 96.
        let wide = image::RgbImage::from_fn(200, 100, |x, _| image::Rgb(if x < 100 { [220, 0, 0] } else { [0, 0, 220] }));
        let mut out = Vec::new();
        let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 95);
        encoder.set_exif_metadata(exif.clone()).expect("a JPEG takes EXIF");
        encoder.write_image(wide.as_raw(), 200, 100, image::ExtendedColorType::Rgb8).expect("encodes");
        let small = read(icon_file_of(&out).expect("turned and made smaller"));
        assert_eq!((small.w, small.h), (ICON_MAX / 2, ICON_MAX), "made smaller and turned");
        let (top, bottom) = (&small.rgba[..4], &small.rgba[small.rgba.len() - 4..]);
        assert!(top[0] > 150 && top[2] < 80 && bottom[2] > 150 && bottom[0] < 80, "red on top here too: {top:?} {bottom:?}");
    }

    /// A transparent pixel's colour does not tint its neighbours: not when a large picture is
    /// read, and not when an icon is drawn smaller. A picture larger than `ICON_SOURCE_MAX` is
    /// refused.
    #[test]
    fn a_transparent_pixel_does_not_tint_an_icon() {
        let red = [220u8, 20, 20];
        // Left half transparent black, right half red, larger than an icon is kept at.
        let img = image::RgbaImage::from_fn(402, 300, |x, _| if x < 200 { image::Rgba([0, 0, 0, 0]) } else { image::Rgba([red[0], red[1], red[2], 255]) });
        let mut bytes = std::io::Cursor::new(Vec::new());
        img.write_to(&mut bytes, image::ImageFormat::Png).expect("encodes");
        let icon = Icon::from_png(&bytes.into_inner(), 1).expect("reads");
        assert_eq!((icon.w, icon.h), (ICON_MAX, 72));
        let mut edge = 0;
        for px in icon.rgba.chunks(4).filter(|p| p[3] > 0) {
            assert!(px[0] >= 200 && px[1] <= 40, "a visible pixel stays red: {px:?}");
            if px[3] < 255 {
                edge += 1;
            }
        }
        assert!(edge > 0, "there is an edge to look at");
        // Drawn: two pixels, transparent black and red, into one on a blue key: half red, half blue.
        let two = Icon { id: 2, w: 2, h: 1, rgba: vec![0, 0, 0, 0, red[0], red[1], red[2], 255] };
        let mut cv = Canvas::new(1, 1, [30, 70, 140]);
        cv.icon_as(&two, 0.0, 0.0, 1.0, 1.0, false, 1.0);
        let got = [cv.rgb[0], cv.rgb[1], cv.rgb[2]];
        assert!(got.iter().zip([125u8, 45, 80]).all(|(&g, w)| g.abs_diff(w) <= 3), "half and half: {got:?}");
        // Too large to read, either way; at the bound it is read.
        let png_of = |w: u32, h: u32| {
            let mut bytes = std::io::Cursor::new(Vec::new());
            image::RgbaImage::from_pixel(w, h, image::Rgba([1, 2, 3, 255])).write_to(&mut bytes, image::ImageFormat::Png).expect("encodes");
            bytes.into_inner()
        };
        assert!(Icon::from_png(&png_of(ICON_SOURCE_MAX + 1, 1), 3).is_err(), "wider than ICON_SOURCE_MAX");
        assert!(Icon::from_png(&png_of(1, ICON_SOURCE_MAX + 1), 4).is_err(), "higher than ICON_SOURCE_MAX");
        let at = Icon::from_png(&png_of(ICON_SOURCE_MAX, 1), 5).expect("at the bound");
        assert_eq!((at.w, at.h), (ICON_MAX, 1));
        let at = Icon::from_png(&png_of(1, ICON_SOURCE_MAX), 6).expect("at the bound");
        assert_eq!((at.w, at.h), (1, ICON_MAX));
    }

    /// Each source pixel counts by how much of a target pixel it covers: three pixels made four,
    /// black then white, give the second 1/3 black and 2/3 white. Along either axis, and from a
    /// single row or column.
    #[test]
    fn a_pixel_counts_by_how_much_it_covers() {
        let grey = |p: &[u8]| p[0];
        let row: Vec<u8> = [0u8, 255, 255].iter().flat_map(|&v| [v, v, v, 255]).collect();
        let wide = area_average(&row, 3, 1, 4, 1);
        assert_eq!(wide.chunks(4).map(grey).collect::<Vec<_>>(), vec![0, 170, 255, 255], "3 to 4");
        let tall = area_average(&row, 1, 3, 1, 4);
        assert_eq!(tall.chunks(4).map(grey).collect::<Vec<_>>(), vec![0, 170, 255, 255], "3 to 4 upright");
        // Smaller: four pixels made three, and one row made one pixel.
        let row4: Vec<u8> = [0u8, 0, 255, 255].iter().flat_map(|&v| [v, v, v, 255]).collect();
        assert_eq!(area_average(&row4, 4, 1, 3, 1).chunks(4).map(grey).collect::<Vec<_>>(), vec![0, 128, 255]);
        assert_eq!(grey(&area_average(&row4, 4, 1, 1, 1)), 128);
        assert_eq!(grey(&area_average(&row4, 1, 4, 1, 1)), 128);
    }

    /// For each layout of a key with an icon, the icon's box has room and lies between the title
    /// and what is below it, inside the border.
    #[test]
    fn an_icon_key_is_laid_out_without_overlap() {
        for (lines, value, bar, first) in [
            (1, false, false, false),
            (1, true, false, false),
            (1, false, true, false),
            (1, true, true, false),
            (1, true, false, true),
            (2, false, false, false),
            (2, true, false, false),
            (2, false, true, false),
            (2, true, true, false),
            (0, true, false, true),
        ] {
            let (titles, top, bottom, value_base, bar_top) = icon_key_layout(lines, value, bar, first);
            assert_eq!(titles.len(), lines);
            if lines == 0 {
                // The value over the icon, and the icon larger than with a title.
                assert!(value_base + ICON_VALUE_FIRST * 0.2 <= top && value_base - ICON_VALUE_FIRST * 0.8 >= 2.0);
                assert!(bottom - top > 30.0 && bottom <= (72 - KEY_BORDER) as f32);
                continue;
            }
            let title = titles[lines - 1];
            let least = if lines == 1 { 24.0 } else { 16.0 };
            let size = if first { ICON_VALUE_FIRST } else { 14.0 };
            assert!(title < top && bottom - top >= least, "{value} {bar}: room for the icon");
            if value {
                assert!(bottom <= value_base - size * 0.8, "{value} {bar}: above the value");
                assert!(value_base <= (72 - KEY_BORDER) as f32);
            }
            if bar {
                assert!(bottom < bar_top && bar_top + 5.0 <= (72 - KEY_BORDER) as f32, "{value} {bar}: above the bar");
            }
            if value && bar {
                assert!(value_base + 14.0 * 0.2 <= bar_top, "the value above the bar");
            }
            assert!(bottom <= (72 - KEY_BORDER) as f32);
        }
    }

    /// On the wide strip the spectrum takes a little more than half its height over the waterfall,
    /// so the line between them lies lower, clear of the case's edge; elsewhere half.
    #[test]
    fn the_spectrum_takes_a_little_more_of_the_strip() {
        let (_, h) = ViewScreen::Strip { beside: 0 }.size();
        assert_eq!((h, spectrum_height(ViewScreen::Strip { beside: 0 }, h as i32)), (148, 81));
        assert_eq!(spectrum_height(ViewScreen::Strip { beside: 0b1111 }, 148), 81);
        for screen in [ViewScreen::Dial, ViewScreen::MasterHubKey, ViewScreen::S6Key, ViewScreen::N4Key] {
            let (_, h) = screen.size();
            assert_eq!(spectrum_height(screen, h as i32), h as i32 / 2, "{screen:?}");
        }
    }

    /// The spectrum, its grid, the waterfall, its grid and the dB values all take that line from
    /// `spectrum_height`, none a half of its own (this is that they call it).
    #[test]
    fn every_part_of_both_takes_the_line_from_one_place() {
        let src = include_str!("render.rs");
        // The code, not these tests that quote it: renamed there, a search finds nothing.
        let src = &src[..src.find("\n#[cfg(test)]\nmod tests {").unwrap()];
        let both = &src[src.find("        ViewKind::Both(levels, rows) => {").unwrap()..];
        let both = &both[..both.find("\n        }\n").unwrap()];
        assert_eq!(both.matches("let top = spectrum_height(screen, ph);").count(), 1);
        for call in [
            "spectrum_grid(&mut cv, 0, top);",
            "view_spectrum(&mut cv, v, levels, x, 0, pw, top);",
            "view_waterfall(&mut cv, v, rows, x, top, pw, ph - top);",
            "waterfall_grid(&mut cv, top, ph - top);",
        ] {
            assert_eq!(both.matches(call).count(), 1, "{call}");
        }
        assert!(!both.contains("/ 2"), "no half of its own");
        let labels = &src[src.find("pub fn view_grid_labels(").unwrap()..];
        let labels = &labels[..labels.find("\n}\n").unwrap()];
        assert_eq!(labels.matches("ViewKind::Both(..) => Some(spectrum_height(screen, ph)),").count(), 1);
    }

    #[test]
    fn a_title_takes_at_most_two_lines() {
        assert_eq!(two_lines("VFO A Volume", 9), ["VFO A", "Volume"]);
        assert_eq!(two_lines("RX1 PTT", 9), ["RX1 PTT"]);
        assert_eq!(two_lines("a b c d e f g h i j k l m n o", 3).len(), 2);
        assert_eq!(two_lines("RX2 Waterfall Contrast", 8), ["RX2 Waterfall", "Contrast"]);
        assert_eq!(two_lines("Rotor", 0), ["Rotor"], "one word stays whole");
        assert_eq!(two_lines("RF2K-Antennas", 0), ["RF2K", "Antennas"], "a name without a space at its hyphen");
        assert_eq!(two_lines("SDR-RX1-Audio", 0), ["SDR-RX1", "Audio"]);
        assert_eq!(two_lines("RF2K-S Tuner", 0), ["RF2K-S", "Tuner"], "with a space there");
        assert_eq!(two_lines("CW-L", 8), ["CW-L"], "short enough for one line");
        assert_eq!((two_lines("-Rotor", 0), two_lines("---", 0)), (vec!["-Rotor".to_string()], vec!["---".to_string()]), "nothing to split");
        assert!(two_lines("", 8).is_empty() && two_lines(" ", 0).is_empty());
    }

    /// No function's title loses a word on a key, with a picture or without.
    #[test]
    fn a_title_keeps_all_its_words() {
        for f in crate::RadioFunction::ALL {
            for title in [f.label(), f.short_label()] {
                for one_line in [0, 8] {
                    let lines = two_lines(title, one_line);
                    assert_eq!(lines.join(" "), title, "{f:?}");
                    assert!(lines.len() <= 2, "{f:?}");
                }
            }
        }
    }
}
