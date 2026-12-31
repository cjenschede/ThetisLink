// SPDX-License-Identifier: GPL-2.0-or-later
//! The pictures on a control surface's screens (`sdr_remote_surface::render`), with the font the
//! desktop gives them: egui's Hack.

pub use sdr_remote_surface::render::*;

use ab_glyph::FontVec;

/// The font for the screens (`panel_device::screen_font`, the same on every front-end).
pub fn screen_font() -> Option<FontVec> {
    sdr_remote_logic::panel_device::screen_font()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The screens' font (`panel_device::SCREEN_FONT`, its own copy of the crate) is the face egui
    /// draws with: one face on the screens and in the window, also after an update of one of them.
    #[test]
    fn the_screens_have_egui_s_font() {
        let defs = egui::FontDefinitions::default();
        let hack = defs.font_data.get("Hack").expect("egui's Hack");
        assert!(hack.font.as_ref() == sdr_remote_logic::panel_device::SCREEN_FONT, "another face than egui's");
    }

    /// A screen upright (`screen_upright`) is the picture that goes to its module before that is
    /// turned: half a turn on an N4 Pro, a quarter clockwise on an S6, none on a MasterHub; for a
    /// key, a zone of the strip, the strip's meter and a meter on a key. A key's bar is at its
    /// bottom upright, so the drawing shows it as it stands. Twice.
    #[test]
    fn a_screen_upright_is_its_picture_before_the_turn() {
        use sdr_remote_surface::masterhub::Module;
        use sdr_remote_surface::n4pro::STRIP_SCREEN;
        let font = screen_font().expect("the client's monospace font");
        let barred = ScreenContent { title: "AB".into(), bar: Some(1.0), ..ScreenContent::blank() };
        let meter = BarMeter { title: "RX1".into(), text: "S9".into(), text_colour: [255, 255, 255], share: 0.4, peak: None, fill: BarFill::GreenRed { red_from: 0.5 }, marks: Vec::new() };
        let view = MeterView { title: "RX1".into(), kind: ViewKind::Meter(meter), band: None, palette: Default::default(), fill: 0.0, note: None, grid: None };
        let metered = ScreenContent { meter: Some(view.clone()), ..ScreenContent::blank() };
        let strip = ScreenContent { strip: Some(Strip::View { view, beside: 0 }), ..ScreenContent::blank() };
        let turn = |module: Module, w: u32, rgb: Vec<u8>| match module {
            Module::N4Pro => sdr_remote_surface::n4pro::rotate_half(&rgb),
            Module::StreonorS6 => sdr_remote_surface::streonor::rotate_clockwise(&rgb, w as usize),
            _ => rgb,
        };
        for pass in 0..2 {
            for module in Module::ALL {
                let mut cases = vec![(0u8, &barred, true), (0, &metered, false)];
                if module == Module::N4Pro {
                    cases.extend([(10u8, &barred, true), (STRIP_SCREEN, &strip, false)]);
                }
                for (screen, c, bar) in cases {
                    let what = format!("pass {pass} {module:?} screen {screen}");
                    let (w, h, upright) = screen_upright(&font, module, screen, c).expect(&what);
                    let sent = image::load_from_memory(&screen_jpeg(&font, module, screen, c)).expect(&what).to_rgb8();
                    assert_eq!(sent.dimensions(), (w, h), "{what}");
                    let turned = turn(module, w, upright.clone());
                    let off = turned.iter().zip(sent.as_raw()).map(|(a, b)| u64::from(a.abs_diff(*b))).sum::<u64>() / turned.len() as u64;
                    assert!(off <= 4, "{what}: {off} from the picture sent");
                    if bar {
                        let rows: Vec<u32> = (0..h)
                            .filter(|y| (0..w).any(|x| {
                                let i = ((y * w + x) * 3) as usize;
                                upright[i] < 130 && upright[i + 1] > 180 && upright[i + 2] < 150
                            }))
                            .collect();
                        assert!(!rows.is_empty() && rows.iter().all(|y| *y > h / 2), "{what}: the bar at the bottom, {rows:?}");
                    }
                }
            }
        }
        assert!(screen_upright(&font, Module::N4Pro, STRIP_SCREEN, &ScreenContent::blank()).is_none(), "a strip with no meter");
    }

    /// The modules take a baseline JFIF: `FF E0` (APP0) right after the start marker
    /// (measured with pictures made elsewhere; the keypad's own check is on these bytes).
    #[test]
    fn a_screen_picture_is_a_jfif_jpeg_of_the_right_size() {
        let font = screen_font().expect("the client's monospace font");
        let c = ScreenContent { title: "VFO A Volume".into(), value: "42%".into(), colour: [30, 70, 140], bar: Some(0.42), bar_red_from: Some(0.47), frame: Some([255, 140, 0]), icon: None, icon_off: false, overlay: None, value_first: false, strip: None, meter: None };
        for jpeg in [key_jpeg(&font, &c), dial_jpeg(&font, &c)] {
            assert_eq!(&jpeg[..4], &[0xFF, 0xD8, 0xFF, 0xE0], "SOI then APP0");
            assert_eq!(&jpeg[6..10], b"JFIF");
            assert!(jpeg.len() < 20_000, "{}", jpeg.len());
        }
        let decoded = image::load_from_memory(&key_jpeg(&font, &c)).expect("decodes");
        assert_eq!((decoded.width(), decoded.height()), (72, 72));
        let decoded = image::load_from_memory(&dial_jpeg(&font, &c)).expect("decodes");
        assert_eq!((decoded.width(), decoded.height()), (240, 240));
        let s6 = s6_key_jpeg(&font, &c);
        assert_eq!(&s6[6..10], b"JFIF");
        let decoded = image::load_from_memory(&s6).expect("decodes");
        assert_eq!((decoded.width(), decoded.height()), (64, 64));
    }

    /// The text is on the screens: in the band where the title and where the value stand there are
    /// pixels of the text's colour (only text is near white; the border is orange, the bar dark,
    /// green or red). A screen whose text is not drawn, or drawn elsewhere, fails here; the
    /// thresholds are about half of what this content gives (measured).
    #[test]
    fn a_screen_picture_shows_its_text() {
        let font = screen_font().expect("the client's monospace font");
        let c = ScreenContent { title: "VFO A Volume".into(), value: "42%".into(), colour: [30, 70, 140], bar: Some(0.42), bar_red_from: Some(0.47), frame: Some([255, 140, 0]), icon: None, icon_off: false, overlay: None, value_first: false, strip: None, meter: None };
        let white = |p: &image::Rgb<u8>| p.0.iter().all(|&v| v >= 200);
        // The title of the dial is in the key's colour, on black.
        let accent = |p: &image::Rgb<u8>| p.0.iter().zip(c.colour).all(|(&v, w)| v.abs_diff(w) <= 40) && p.0[2] >= 100;
        let count = |jpeg: &[u8], xs: std::ops::Range<u32>, ys: std::ops::Range<u32>, is: &dyn Fn(&image::Rgb<u8>) -> bool| {
            let img = image::load_from_memory(jpeg).expect("decodes").to_rgb8();
            ys.flat_map(|y| xs.clone().map(move |x| (x, y))).filter(|&(x, y)| is(img.get_pixel(x, y))).count()
        };
        let key = key_jpeg(&font, &c);
        assert!(count(&key, 0..72, 0..36, &white) >= 130, "the title on a key: {}", count(&key, 0..72, 0..36, &white));
        assert!(count(&key, 0..72, 36..60, &white) >= 60, "the value on a key: {}", count(&key, 0..72, 36..60, &white));
        let dial = dial_jpeg(&font, &c);
        assert!(count(&dial, 0..240, 50..100, &accent) >= 150, "the title on the dial: {}", count(&dial, 0..240, 50..100, &accent));
        assert!(count(&dial, 0..240, 100..145, &white) >= 250, "the value on the dial: {}", count(&dial, 0..240, 100..145, &white));
        // The S6 key is turned clockwise: the title is on the right, the value left of it.
        let s6 = s6_key_jpeg(&font, &c);
        assert!(count(&s6, 32..64, 0..64, &white) >= 150, "the title on an S6 key: {}", count(&s6, 32..64, 0..64, &white));
        assert!(count(&s6, 12..32, 0..64, &white) >= 50, "the value on an S6 key: {}", count(&s6, 12..32, 0..64, &white));
        // The N4 Pro key is turned half round: the title at the bottom, the value above it.
        let n4 = n4pro_screen_jpeg(&font, 0, &c);
        assert_eq!(&n4[6..10], b"JFIF");
        let decoded = image::load_from_memory(&n4).expect("decodes");
        assert_eq!((decoded.width(), decoded.height()), (112, 112));
        assert!(count(&n4, 0..112, 56..112, &white) >= 300, "the title on an N4 Pro key: {}", count(&n4, 0..112, 56..112, &white));
        assert!(count(&n4, 0..112, 19..56, &white) >= 140, "the value on an N4 Pro key: {}", count(&n4, 0..112, 19..56, &white));
        assert!(count(&n4, 0..112, 0..19, &white) < 20, "nothing where the title stands unturned: {}", count(&n4, 0..112, 0..19, &white));
        // Half a turn, not a flip from top to bottom: the bar of 42 %, which fills from the left,
        // fills from the right.
        let green = |p: &image::Rgb<u8>| p.0[1] >= 120 && p.0[0] < 100 && p.0[2] < 100;
        let (left, right) = (count(&n4, 0..40, 0..112, &green), count(&n4, 72..112, 0..112, &green));
        assert!(right >= 40 && left < 5, "the bar on the right: left {left} right {right}");
        // A zone of its strip: 176 wide, the key's picture in the middle, turned the same.
        let zone = n4pro_screen_jpeg(&font, 10, &c);
        let decoded = image::load_from_memory(&zone).expect("decodes");
        assert_eq!((decoded.width(), decoded.height()), (176, 112));
        assert!(count(&zone, 32..144, 56..112, &white) >= 300, "the title on a zone: {}", count(&zone, 32..144, 56..112, &white));
        assert!(count(&zone, 0..176, 0..19, &white) < 20, "nothing where the title stands unturned");
        let (left, right) = (count(&zone, 0..72, 0..112, &green), count(&zone, 104..176, 0..112, &green));
        assert!(right >= 40 && left < 5, "the bar on the right of a zone: left {left} right {right}");
        assert!(count(&zone, 0..32, 0..112, &white) == 0 && count(&zone, 144..176, 0..112, &white) == 0, "no text in the margins");
        // Both margins in the key's colour, and the border round the whole zone.
        let img = decoded.to_rgb8();
        let near = |x: u32, y: u32, want: [u8; 3]| img.get_pixel(x, y).0.iter().zip(want).all(|(&v, w)| v.abs_diff(w) <= 40);
        for x in [16, 160] {
            assert!(near(x, 56, c.colour), "the margin at x {x}: {:?}", img.get_pixel(x, 56));
        }
        for (x, y) in [(1, 56), (174, 56), (88, 1), (88, 110)] {
            assert!(near(x, y, [255, 140, 0]), "the border at {x},{y}: {:?}", img.get_pixel(x, y));
        }
    }

    /// A carousel on a key chosen for it or on the dial: the size of that screen (a MasterHub key,
    /// an S6 key, the dial, an N4 Pro's key), the number that is on large and white in the middle when it is one of
    /// those shown, and its layer's name under the numbers. On a key with room for one, only that
    /// one, so its number is in the middle whichever it is.
    #[test]
    fn a_carousel_is_drawn_on_a_key_and_the_dial() {
        use sdr_remote_surface::masterhub::Module;
        let font = screen_font().expect("the client's monospace font");
        let layers: Vec<String> = ["Base", "A", "B", "C", "D", "E"].map(String::from).to_vec();
        let white = |p: &[u8]| p.iter().all(|&v| v >= 200);
        for (module, (w, h)) in [(Module::Keypad, (72, 72)), (Module::Knob, (72, 72)), (Module::StreonorS6, (64, 64)), (Module::Dial, (240, 240)), (Module::N4Pro, (112, 112))] {
            for active in [Some(0), Some(3), Some(5), None] {
                let c = ScreenContent { colour: [70, 30, 110], strip: Some(Strip::Carousel { layers: layers.clone(), active }), ..ScreenContent::blank() };
                let (cw, ch, rgb) = screen_upright(&font, module, 0, &c).expect("a picture");
                assert_eq!((cw, ch), (w, h), "{module:?} {active:?}");
                if let Ok(dir) = std::env::var("THETISLINK_PICTURES") {
                    let img = image::RgbImage::from_raw(cw, ch, rgb.clone()).unwrap();
                    img.save(format!("{dir}/carousel-{module:?}-{active:?}.png")).unwrap();
                }
                let lit = |y0: u32, y1: u32| (y0..y1).flat_map(|y| (0..cw).map(move |x| (x, y))).filter(|&(x, y)| white(&rgb[((y * cw + x) * 3) as usize..][..3])).count();
                // The name under the numbers: below 62 % of the height; the numbers above 55 %.
                let name = lit(ch * 62 / 100, ch);
                assert_eq!(name > 0, active.is_some(), "{module:?} {active:?}: the name, {name}");
                let numbers = lit(ch / 5, ch * 55 / 100);
                assert_eq!(numbers > 0, active.is_some(), "{module:?} {active:?}: the number that is on, {numbers}");
            }
            // Which stops and which numbers: the first four of six are drawn as four of four, and
            // the last four of six (3 to 6) not as four of four (1 to 4), the same layer on.
            let drawn = |names: &[&str], active: usize| {
                let layers = names.iter().map(|n| n.to_string()).collect();
                let c = ScreenContent { colour: [70, 30, 110], strip: Some(Strip::Carousel { layers, active: Some(active) }), ..ScreenContent::blank() };
                screen_upright(&font, module, 0, &c).expect("a picture").2
            };
            let six = ["Base", "A", "B", "C", "D", "E"];
            assert!(drawn(&six, 1) == drawn(&six[..4], 1), "{module:?}: four of six, from the first");
            assert!(drawn(&six, 5) != drawn(&six[2..], 3), "{module:?}: the last four of six by their own numbers");
        }
    }

    /// A carousel on a zone: its layers numbered in a row with the one that is on large and white,
    /// the others grey, and that layer's name under them; turned half round like every zone. With
    /// none of them on, no number stands out and there is no name.
    #[test]
    fn a_carousel_zone_shows_which_layer_is_on() {
        let font = screen_font().expect("the client's monospace font");
        let layers: Vec<String> = ["Audio", "Tuner", "VFO", "Yaesu"].map(String::from).to_vec();
        let picture = |active: Option<usize>| {
            let c = ScreenContent { colour: [70, 30, 110], strip: Some(Strip::Carousel { layers: layers.clone(), active }), ..ScreenContent::blank() };
            let jpeg = n4pro_screen_jpeg(&font, 10, &c);
            if let Ok(dir) = std::env::var("THETISLINK_PICTURES") {
                std::fs::write(format!("{dir}/carousel-{active:?}.jpg"), &jpeg).unwrap();
            }
            image::load_from_memory(&jpeg).expect("decodes").to_rgb8()
        };
        let white = |p: &image::Rgb<u8>| p.0.iter().all(|&v| v >= 200);
        let count = |img: &image::RgbImage, xs: std::ops::Range<u32>, ys: std::ops::Range<u32>| {
            xs.flat_map(|x| ys.clone().map(move |y| (x, y))).filter(|&(x, y)| white(img.get_pixel(x, y))).count()
        };
        // Unturned the second of four slots is x 44..88 and the numbers stand above the middle;
        // half a turn puts them at x 88..132, below the middle, and the name at the top.
        let img = picture(Some(1));
        assert_eq!((img.width(), img.height()), (176, 112));
        assert!(count(&img, 88..132, 50..100) >= 150, "the number that is on: {}", count(&img, 88..132, 50..100));
        for xs in [0..88, 132..176] {
            assert_eq!(count(&img, xs.clone(), 50..100), 0, "the others are not white: {xs:?}");
        }
        assert!(count(&img, 0..176, 0..40) >= 100, "its name: {}", count(&img, 0..176, 0..40));
        let none = picture(None);
        assert_eq!(count(&none, 0..176, 0..112), 0, "none on: nothing white");
        let grey = |p: &image::Rgb<u8>| p.0.iter().all(|&v| (130..200).contains(&v));
        assert!(none.pixels().filter(|p| grey(p)).count() >= 100, "but the numbers are there");
    }

    /// The strip's meter as one picture behind the zones, 800x148 and turned half round: the bar
    /// green to S9 and red above it, the held peak yellow, the marks above and under the bar; beside
    /// a carousel's zone on the right, nothing of it there. A zone cleared and a strip without a
    /// meter are an empty picture (the panel clears them).
    #[test]
    fn the_strip_meter_is_one_picture_beside_the_carousel() {
        use sdr_remote_surface::n4pro::STRIP_SCREEN;
        let font = screen_font().expect("the client's monospace font");
        let marks = vec![
            Mark { share: 108.0 / 228.0, label: "9".into(), below: false, colour: [160, 160, 160] },
            Mark { share: 148.0 / 228.0, label: "+20".into(), below: true, colour: [200, 100, 100] },
        ];
        let meter = BarMeter { title: "RX1".into(), text: "S9+20dB".into(), text_colour: [255, 255, 255], share: 0.65, peak: Some(0.8), fill: BarFill::GreenRed { red_from: 108.0 / 228.0 }, marks };
        let picture = |beside| {
            let view = MeterView { title: "RX1".into(), kind: ViewKind::Meter(meter.clone()), band: None, palette: Default::default(), fill: 0.0, note: None, grid: None };
            let c = ScreenContent { strip: Some(Strip::View { view, beside }), ..ScreenContent::blank() };
            let jpeg = n4pro_screen_jpeg(&font, STRIP_SCREEN, &c);
            if let Ok(dir) = std::env::var("THETISLINK_PICTURES") {
                std::fs::write(format!("{dir}/strip-{beside:?}.jpg"), &jpeg).unwrap();
            }
            let img = image::load_from_memory(&jpeg).expect("decodes").to_rgb8();
            // Turned back, so that x runs left to right as on the panel.
            image::imageops::rotate180(&img)
        };
        let green = |p: &image::Rgb<u8>| p.0[1] >= 120 && p.0[0] < 100 && p.0[2] < 100;
        let red = |p: &image::Rgb<u8>| p.0[0] >= 150 && p.0[1] < 90 && p.0[2] < 90;
        let yellow = |p: &image::Rgb<u8>| p.0[0] >= 200 && p.0[1] >= 200 && p.0[2] < 90;
        let lit = |p: &image::Rgb<u8>| p.0.iter().any(|&v| v >= 60);
        let count = |img: &image::RgbImage, xs: std::ops::Range<u32>, is: &dyn Fn(&image::Rgb<u8>) -> bool| {
            img.enumerate_pixels().filter(|(x, _, p)| xs.contains(x) && is(p)).count()
        };
        for pass in 0..2 {
            let whole = picture(0);
            assert_eq!(whole.dimensions(), (800, 148), "pass {pass}");
            assert!(count(&whole, 0..370, &green) >= 5000 && count(&whole, 0..370, &red) == 0, "pass {pass}: green to S9, on the left");
            assert!(count(&whole, 390..520, &red) >= 3000, "pass {pass}: red above S9");
            assert!(count(&whole, 600..640, &yellow) >= 100, "pass {pass}: the held peak");
            assert!(count(&whole, 560..800, &red) == 0 || count(&whole, 560..800, &red) < count(&whole, 390..520, &red), "pass {pass}");
            // Beside a carousel on the right zone (13): nothing of the meter over that zone.
            let beside = picture(1 << 3);
            let (zone_from, _) = (sdr_remote_surface::n4pro::ZONE_LEFT + 3 * sdr_remote_surface::n4pro::ZONE_PITCH, ());
            assert_eq!(count(&beside, zone_from + 4..800, &lit), 0, "pass {pass}: the carousel's zone left free");
            assert!(count(&beside, 0..zone_from, &green) >= 4000, "pass {pass}: the meter to its left");
            assert_eq!(strip_meter_span(1), (sdr_remote_surface::n4pro::ZONE_LEFT + sdr_remote_surface::n4pro::ZONE_WIDTH, 800), "a carousel on the left: to its right");
            // More zones of their own (a layer key, the way back): the widest room between them.
            assert_eq!(strip_meter_span(0b0010), (388, 800), "zone 1 its own: the room to its right");
            assert_eq!(strip_meter_span(0b1001), (188, 612), "zones 0 and 3: between them");
            assert_eq!(strip_meter_span(0b0110), (0, 212), "zones 1 and 2: the first of two equal rooms");
        }
        // The power while transmitting: one colour to its share, nothing green or yellow.
        let tx = BarMeter { title: "TX".into(), text: "TX  50W".into(), text_colour: [255, 255, 255], share: 0.5, peak: None, fill: BarFill::One([220, 30, 30]), marks: Vec::new() };
        let view = MeterView { title: "RX1".into(), kind: ViewKind::Meter(tx), band: None, palette: Default::default(), fill: 0.0, note: None, grid: None };
        let jpeg = n4pro_screen_jpeg(&font, STRIP_SCREEN, &ScreenContent { strip: Some(Strip::View { view, beside: 0 }), ..ScreenContent::blank() });
        let img = image::imageops::rotate180(&image::load_from_memory(&jpeg).expect("decodes").to_rgb8());
        assert!(count(&img, 40..360, &red) >= 5000, "the power in its colour to half way");
        assert_eq!(count(&img, 450..800, &red) + count(&img, 0..800, &green) + count(&img, 0..800, &yellow), 0, "and nothing else");
        let blank = ScreenContent::blank();
        assert!(n4pro_screen_jpeg(&font, STRIP_SCREEN, &blank).is_empty(), "no meter: the strip taken away");
        let clear = ScreenContent { strip: Some(Strip::Clear), ..ScreenContent::blank() };
        assert!(n4pro_screen_jpeg(&font, 11, &clear).is_empty(), "a zone cleared");
    }

    /// The strip with a receiver's spectrum over its whole height: filled under its line in the
    /// colours it is given, low where the levels are low, up to the top where they are high, also
    /// under the name; the name small in the top right corner on a dark ground; the waterfall's
    /// rows together as high as the strip, newest on top; a note in the middle when there is
    /// nothing. Twice.
    #[test]
    fn the_strip_shows_the_spectrum_and_its_waterfall() {
        use sdr_remote_surface::n4pro::STRIP_SCREEN;
        use sdr_remote_surface::screen::WATERFALL_ROWS;
        use std::sync::Arc;
        let font = screen_font().expect("the client's monospace font");
        // A palette that tells levels apart: blue at the bottom, yellow at the top.
        let palette: Arc<Vec<[u8; 3]>> = Arc::new((0..=255u8).map(|i| if i < 128 { [0, 0, 200] } else { [230, 230, 0] }).collect());
        let low_then_high: Vec<u8> = (0..800).map(|x| if x < 400 { 20 } else { 255 }).collect();
        let picture = |kind: ViewKind, note: Option<&str>, name: &str| {
            let view = MeterView { title: "RX2".into(), kind, band: None, palette: palette.clone(), fill: 0.5, note: note.map(str::to_string), grid: None };
            let c = ScreenContent { strip: Some(Strip::View { view, beside: 0 }), ..ScreenContent::blank() };
            let jpeg = n4pro_screen_jpeg(&font, STRIP_SCREEN, &c);
            if let Ok(dir) = std::env::var("THETISLINK_PICTURES") {
                std::fs::write(format!("{dir}/strip-{name}.jpg"), &jpeg).unwrap();
            }
            image::imageops::rotate180(&image::load_from_memory(&jpeg).expect("decodes").to_rgb8())
        };
        // The fill is half as bright as its line.
        let yellow = |p: &image::Rgb<u8>| p.0[0] >= 90 && p.0[1] >= 90 && p.0[2] < 60;
        let blue = |p: &image::Rgb<u8>| p.0[2] >= 80 && p.0[0] < 50 && p.0[1] < 50;
        let count = |img: &image::RgbImage, xs: std::ops::Range<u32>, ys: std::ops::Range<u32>, is: &dyn Fn(&image::Rgb<u8>) -> bool| {
            img.enumerate_pixels().filter(|(x, y, p)| xs.contains(x) && ys.contains(y) && is(p)).count()
        };
        for pass in 0..2 {
            let line = picture(ViewKind::Spectrum(low_then_high.clone()), None, "spectrum");
            assert_eq!(line.dimensions(), (800, 148));
            assert!(count(&line, 450..700, 0..6, &yellow) >= 1000, "pass {pass}: high on the right, up to the very top");
            assert!(count(&line, 760..800, 40..148, &yellow) >= 3000, "pass {pass}: to the right edge, under the name");
            assert_eq!(count(&line, 0..380, 0..130, &yellow) + count(&line, 0..380, 0..130, &blue), 0, "pass {pass}: low on the left");
            assert!(count(&line, 0..380, 136..148, &blue) >= 1000, "pass {pass}: but there, down to the bottom");
            // The name: lit text on a darkened ground on the left, a little down from the top; not in
            // the right corner, where a key's stands.
            let lit = |p: &image::Rgb<u8>| p.0.iter().all(|&v| v >= 150);
            let dark = |p: &image::Rgb<u8>| p.0.iter().all(|&v| v < 130);
            assert!(count(&line, 8..70, 12..40, &lit) >= 20, "pass {pass}: the name on the left");
            assert_eq!(count(&line, 0..80, 0..10, &lit), 0, "pass {pass}: a little down from the top");
            assert!(count(&line, 8..70, 12..40, &dark) >= 400, "pass {pass}: on a dark ground");
            assert_eq!(count(&line, 700..800, 0..30, &lit), 0, "pass {pass}: not top right");
            // The waterfall: the newest rows (high) on top, the older (low) to the bottom.
            let rows = Arc::new([vec![vec![Some(255u8); 800]; 10], vec![vec![Some(20u8); 800]; WATERFALL_ROWS - 10]].concat());
            let fall = picture(ViewKind::Waterfall(rows), None, "waterfall");
            assert!(count(&fall, 0..700, 0..28, &yellow) >= 15000, "pass {pass}: the newest on top");
            assert!(count(&fall, 0..800, 34..148, &blue) >= 80000, "pass {pass}: the older down to the bottom");
            // Rows that did not come yet stay dark.
            let few = Arc::new([vec![vec![Some(20u8); 800]; 5], vec![Vec::new(); WATERFALL_ROWS - 5]].concat());
            let few = picture(ViewKind::Waterfall(few), None, "waterfall-few");
            assert!(count(&few, 0..800, 0..14, &blue) >= 8000 && count(&few, 0..800, 20..148, &blue) == 0, "pass {pass}: only the rows that came");
            // Where a row has nothing (taken on another window) it stays dark too.
            let half: Vec<Option<u8>> = (0..800).map(|c| (c < 400).then_some(20)).collect();
            let half = picture(ViewKind::Waterfall(Arc::new(vec![half; WATERFALL_ROWS])), None, "waterfall-half");
            assert!(count(&half, 0..380, 0..148, &blue) >= 50000 && count(&half, 420..800, 0..148, &blue) == 0, "pass {pass}: nothing where the rows have nothing");
            let empty = picture(ViewKind::Spectrum(Vec::new()), Some("No spectrum"), "no-spectrum");
            assert!(count(&empty, 250..550, 60..100, &lit) >= 200, "pass {pass}: the note in the middle");
            assert_eq!(count(&empty, 0..800, 0..148, &yellow), 0, "pass {pass}: no old line");
        }
    }

    /// A key and the dial with a receiver's meter show it, at their size, in place of what the
    /// rest of their content says; an N4 Pro's zone does not (the strip behind it does).
    #[test]
    fn a_meter_shows_on_a_key_and_on_the_dial() {
        use sdr_remote_surface::n4pro::KEY_PIXELS;
        use std::sync::Arc;
        let font = screen_font().expect("the client's monospace font");
        let palette: Arc<Vec<[u8; 3]>> = Arc::new((0..=255u8).map(|i| if i < 128 { [0, 0, 200] } else { [230, 230, 0] }).collect());
        let view = MeterView { title: "VRX1".into(), kind: ViewKind::Spectrum(vec![255; 800]), band: None, palette, fill: 0.5, note: None, grid: None };
        let c = ScreenContent { title: "VRX1 Meter".into(), colour: [200, 0, 0], meter: Some(view), ..ScreenContent::blank() };
        let yellow = |p: &image::Rgb<u8>| p.0[0] >= 90 && p.0[1] >= 90 && p.0[2] < 60;
        let red = |p: &image::Rgb<u8>| p.0[0] >= 150 && p.0[1] < 60 && p.0[2] < 60;
        for pass in 0..2 {
            for (what, jpeg, size) in [
                ("MasterHub key", key_jpeg(&font, &c), 72),
                ("S6 key", s6_key_jpeg(&font, &c), sdr_remote_surface::streonor::KEY_PIXELS),
                ("N4 Pro key", n4pro_screen_jpeg(&font, 0, &c), KEY_PIXELS),
                ("dial", dial_jpeg(&font, &c), 240),
            ] {
                let img = image::load_from_memory(&jpeg).expect("decodes").to_rgb8();
                assert_eq!(img.dimensions(), (size, size), "pass {pass}: {what}");
                let (y, r) = (img.pixels().filter(|p| yellow(p)).count(), img.pixels().filter(|p| red(p)).count());
                assert!(y as u32 >= size * size / 2 && r == 0, "pass {pass}: {what}: the spectrum ({y}), not the key's colour ({r})");
            }
            let zone = n4pro_screen_jpeg(&font, 10, &c);
            let img = image::load_from_memory(&zone).expect("decodes").to_rgb8();
            assert_eq!(img.pixels().filter(|p| yellow(p)).count(), 0, "pass {pass}: a zone shows its own content");
        }
    }

    /// The red of a level's bar stands out on a key that is red itself: there is a dark edge around
    /// it, also at its full end.
    #[test]
    fn the_red_of_a_bar_shows_on_a_red_key() {
        let font = screen_font().expect("the client's monospace font");
        let c = ScreenContent { title: "RX1 Mic".into(), value: "0 dB".into(), colour: [190, 30, 30], bar: Some(1.0), bar_red_from: Some(0.8), ..ScreenContent::blank() };
        let img = image::load_from_memory(&key_jpeg(&font, &c)).expect("decodes").to_rgb8();
        // Straight through the red part, from above the bar to under it: dark, red, dark.
        let dark = |y: u32| img.get_pixel(10, y).0[0] < 110;
        let edges = (1..72).filter(|&y| dark(y) != dark(y - 1)).count();
        let turned = (1..72).filter(|&y| (img.get_pixel(61, y).0[0] < 110) != (img.get_pixel(61, y - 1).0[0] < 110)).count();
        assert_eq!(edges.max(turned), 4, "two dark lines: {edges} {turned}");
    }

    /// The bar of a level is green and then red on every kind of screen: a key with a picture and the
    /// dial too, not only a plain key.
    #[test]
    fn a_level_is_green_and_red_on_every_screen() {
        let font = screen_font().expect("the client's monospace font");
        let icon = std::sync::Arc::new(Icon::from_png(&png(40, 40, [240, 240, 240], false), 11).expect("reads"));
        let plain = ScreenContent { title: "RX1 Level".into(), value: "0 dB".into(), colour: [30, 70, 140], bar: Some(1.0), bar_red_from: Some(0.8), ..ScreenContent::blank() };
        let pictured = ScreenContent { icon: Some(icon), ..plain.clone() };
        for (what, jpeg) in [("key", key_jpeg(&font, &plain)), ("key with a picture", key_jpeg(&font, &pictured)), ("S6 key with a picture", s6_key_jpeg(&font, &pictured)), ("dial", dial_jpeg(&font, &plain))] {
            let img = image::load_from_memory(&jpeg).expect("decodes").to_rgb8();
            let count = |is: fn(&[u8; 3]) -> bool| img.pixels().filter(|p| is(&p.0)).count();
            let red = count(|p| p[0] > 170 && p[1] < 90 && p[2] < 90);
            let green = count(|p| p[1] > 130 && p[0] < 90 && p[2] < 90);
            assert!(red > 20 && green > 2 * red, "{what}: green {green}, red {red}");
        }
    }

    /// The bar's edge stays inside the border of a key, on the fullest key of both sizes too: the
    /// border is there all round, as wide as without a bar.
    #[test]
    fn the_edge_of_a_bar_leaves_the_border_whole() {
        let font = screen_font().expect("the client's monospace font");
        let orange = |p: &image::Rgb<u8>| p.0[0] > 180 && (90..190).contains(&p.0[1]) && p.0[2] < 90;
        let with = ScreenContent { title: "Radio 1 Level".into(), value: "-1 dB".into(), colour: [30, 70, 140], bar: Some(1.0), bar_red_from: Some(0.8), frame: Some([255, 140, 0]), ..ScreenContent::blank() };
        let without = ScreenContent { bar: None, ..with.clone() };
        for draw in [key_jpeg, s6_key_jpeg] {
            let count = |c: &ScreenContent| image::load_from_memory(&draw(&font, c)).expect("decodes").to_rgb8().pixels().filter(|p| orange(p)).count();
            let (bar, none) = (count(&with), count(&without));
            assert!(none > 800 && bar.abs_diff(none) < 40, "{bar} of {none}");
        }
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

    /// Every title a key can have stays off the frame, with a picture and without, on a key of 72
    /// and of 64 pixels; a title of two lines is readable and clear of the picture.
    #[test]
    fn a_title_stays_inside_the_frame() {
        use sdr_remote_surface::RadioFunction;
        use std::sync::Arc;
        let font = screen_font().expect("the client's monospace font");
        let white = |p: &image::Rgb<u8>| p.0.iter().all(|&v| v >= 200);
        let icon = Arc::new(Icon::from_png(&png(56, 56, [220, 20, 20], false), 7).expect("reads"));
        let wide = "W".repeat(32);
        let mut titles: Vec<&str> = RadioFunction::ALL.iter().flat_map(|f| [f.label(), f.short_label()]).collect();
        let named: Vec<String> = titles.iter().filter_map(|t| t.strip_prefix("Radio1 ")).map(|rest| format!("FT991A {rest}")).collect();
        titles.extend(named.iter().map(String::as_str));
        titles.extend([wide.as_str(), "menu", "Extra lange naam van een laag met veel woorden"]);
        for title in titles {
            for with in [true, false] {
                for (value, bar) in [("", None), ("14074 kHz", None), ("42%", Some(0.4))] {
                    let c = ScreenContent {
                        title: title.to_string(),
                        value: value.to_string(),
                        colour: [30, 70, 140],
                        bar,
                        bar_red_from: None,
                        frame: Some([255, 140, 0]),
                        icon: with.then(|| icon.clone()),
                        icon_off: false,
                        overlay: None,
                        value_first: false,
                        strip: None,
                        meter: None,
                    };
                    for (jpeg, size, edge) in [(key_jpeg(&font, &c), 72u32, 4u32), (s6_key_jpeg(&font, &c), 64, 4)] {
                        let img = image::load_from_memory(&jpeg).expect("decodes").to_rgb8();
                        let on_frame = img
                            .enumerate_pixels()
                            .filter(|(x, y, p)| (*x < edge || *y < edge || *x >= size - edge || *y >= size - edge) && white(p))
                            .count();
                        assert_eq!(on_frame, 0, "{title:?} {value:?} with a picture: {with}, {size}");
                        if with {
                            // No text over the picture's middle.
                            let mid = size / 2;
                            let over = (mid - 2..mid + 2).flat_map(|x| (mid - 1..mid + 4).map(move |y| (x, y))).filter(|&(x, y)| white(img.get_pixel(x, y))).count();
                            assert_eq!(over, 0, "{title:?} over the picture, {size}");
                        }
                    }
                }
            }
        }
    }

    /// A title that does not fit at the smallest size shows that its middle is left out; that of a key
    /// whose value comes first stays on one line, the picture right below it.
    #[test]
    fn a_title_that_is_cut_off_says_so() {
        use std::sync::Arc;
        let font = screen_font().expect("the client's monospace font");
        let icon = Arc::new(Icon::from_png(&png(56, 56, [220, 20, 20], false), 7).expect("reads"));
        let key = |title: String, value_first: bool| {
            let c = ScreenContent { title, value: "USB".into(), colour: [30, 70, 140], bar: None, bar_red_from: None, frame: None, icon: Some(icon.clone()), icon_off: false, overlay: None, value_first, strip: None, meter: None };
            key_jpeg(&font, &c)
        };
        let cut = key("W".repeat(32), false);
        assert_eq!(cut, key("W".repeat(40), false), "cut at the same place");
        // Not the picture of a name that fits: `whole` is the longest that does.
        let whole = (1..32).take_while(|&n| key("W".repeat(n), false) != cut).count();
        assert!(whole >= 10 && key(format!("{}\u{2026}{}", "W".repeat(whole / 2), "W".repeat((whole - 1) / 2)), false) == cut, "it says it is cut: {whole}");
        let first = image::load_from_memory(&key("RX2 Spectrum Zoom".into(), true)).expect("decodes").to_rgb8();
        let red = (19..24).flat_map(|y| (30..42).map(move |x| (x, y))).filter(|&(x, y)| first.get_pixel(x, y).0[0] >= 180 && first.get_pixel(x, y).0[1] <= 60).count();
        assert!(red >= 50, "the picture from below one line: {red}");
    }

    /// Two long antenna names that differ only at their end, or only at their start, are different
    /// pictures on every screen; and no label of a function is cut on any of them, with or without
    /// a picture, also not with the type of a radio in it.
    #[test]
    fn long_names_stay_apart_and_labels_whole() {
        use sdr_remote_surface::RadioFunction;
        use std::sync::Arc;
        let font = screen_font().expect("the client's monospace font");
        let icon = Arc::new(Icon::from_png(&png(56, 56, [220, 20, 20], false), 7).expect("reads"));
        let draw = |title: &str, value: &str, with: bool| {
            let c = ScreenContent { title: title.into(), value: value.into(), colour: [30, 70, 140], bar: None, bar_red_from: None, frame: None, icon: with.then(|| icon.clone()), icon_off: false, overlay: None, value_first: false, strip: None, meter: None };
            [key_jpeg(&font, &c), s6_key_jpeg(&font, &c), dial_jpeg(&font, &c)]
        };
        let long = "Beam Long Path on the second tower 15";
        for with in [false, true] {
            for (one, two) in [(format!("{long}A"), format!("{long}B")), (format!("1{long}"), format!("2{long}"))] {
                for (screen, (a, b)) in draw("A1", &one, with).iter().zip(&draw("A1", &two, with)).enumerate() {
                    assert_ne!(a, b, "screen {screen}, picture {with}: {one:?} and {two:?}");
                }
            }
        }
        let labels = RadioFunction::ALL.iter().flat_map(|f| [f.label(), f.short_label()]);
        let named = |l: &str| l.strip_prefix("Radio1 ").map(|rest| format!("FT991A {rest}"));
        for label in labels.flat_map(|l| [Some(l.to_string()), named(l)]).flatten() {
            assert!(sdr_remote_surface::render::title_is_whole(&font, &label), "{label:?} is cut");
        }
        // The smaller key is the one that cuts first: a title that just fits on 72 pixels does not
        // on 64, and then it is not whole.
        use sdr_remote_surface::render::{title_is_whole, title_is_whole_on};
        let tight = (1..60).map(|n| "W".repeat(n)).find(|t| title_is_whole_on(&font, t, 72) && !title_is_whole_on(&font, t, 64)).expect("a title whole on 72 pixels and cut on 64");
        assert!(!title_is_whole(&font, &tight), "{tight:?}");
    }

    /// On a key the icon stands in the middle, between the title and the value, and a transparent
    /// part of it leaves the key's colour; on the S6 key too (turned), and on the dial above the
    /// title.
    #[test]
    fn a_screen_shows_its_icon_between_title_and_value() {
        use std::sync::Arc;
        let font = screen_font().expect("the client's monospace font");
        let red = [220u8, 20, 20];
        let blue = [30u8, 70, 140];
        let near = |c: [u8; 3]| move |p: &image::Rgb<u8>| p.0.iter().zip(c).all(|(&v, w)| v.abs_diff(w) <= 40);
        let white = |p: &image::Rgb<u8>| p.0.iter().all(|&v| v >= 200);
        let count = |jpeg: &[u8], xs: std::ops::Range<u32>, ys: std::ops::Range<u32>, is: &dyn Fn(&image::Rgb<u8>) -> bool| {
            let img = image::load_from_memory(jpeg).expect("decodes").to_rgb8();
            ys.flat_map(|y| xs.clone().map(move |x| (x, y))).filter(|&(x, y)| is(img.get_pixel(x, y))).count()
        };
        let icon = Arc::new(Icon::from_png(&png(40, 40, red, true), 7).expect("reads"));
        let mut c = ScreenContent { title: "Mode".into(), value: "USB".into(), colour: blue, bar: None, bar_red_from: None, frame: None, icon: Some(icon), icon_off: false, overlay: None, value_first: false, strip: None, meter: None };
        let key = key_jpeg(&font, &c);
        // The right half of the icon's box red, the left (transparent) half the key's blue.
        assert!(count(&key, 38..60, 20..48, &near(red)) >= 200, "the icon: {}", count(&key, 38..60, 20..48, &near(red)));
        assert!(count(&key, 12..30, 20..48, &near(blue)) >= 200, "its clear half: {}", count(&key, 12..30, 20..48, &near(blue)));
        assert_eq!(count(&key, 0..72, 0..16, &near(red)), 0, "not over the title");
        assert_eq!(count(&key, 0..72, 54..72, &near(red)), 0, "not over the value");
        assert!(count(&key, 0..72, 0..17, &white) >= 20, "the title: {}", count(&key, 0..72, 0..17, &white));
        assert!(count(&key, 0..72, 53..72, &white) >= 20, "the value: {}", count(&key, 0..72, 53..72, &white));
        // The S6 key is turned clockwise: the top of the key is its right side.
        let s6 = s6_key_jpeg(&font, &c);
        assert!(count(&s6, 0..64, 0..64, &near(red)) >= 150, "the icon on an S6 key: {}", count(&s6, 0..64, 0..64, &near(red)));
        assert_eq!(count(&s6, 50..64, 0..64, &near(red)), 0, "not over its title");
        // On the dial above the title.
        c.icon = Some(Arc::new(Icon::from_png(&png(40, 40, red, false), 8).expect("reads")));
        let dial = dial_jpeg(&font, &c);
        assert!(count(&dial, 98..142, 14..58, &near(red)) >= 1000, "the icon on the dial: {}", count(&dial, 98..142, 14..58, &near(red)));
        assert_eq!(count(&dial, 0..240, 62..240, &near(red)), 0, "above the title");
        // Half see-through: the key's colour shows through it, half and half.
        let half = image::RgbaImage::from_pixel(40, 40, image::Rgba([red[0], red[1], red[2], 128]));
        let mut bytes = std::io::Cursor::new(Vec::new());
        half.write_to(&mut bytes, image::ImageFormat::Png).expect("encodes");
        let mixed = [125u8, 45, 80];
        let c_half = ScreenContent { icon: Some(Arc::new(Icon::from_png(&bytes.into_inner(), 9).expect("reads"))), ..c.clone() };
        let key = key_jpeg(&font, &c_half);
        assert!(count(&key, 24..48, 24..44, &near(mixed)) >= 300, "mixed: {}", count(&key, 24..48, 24..44, &near(mixed)));
        // A short title is larger than a long one, and stays clear of the frame and the icon.
        let rows = |title: &str| {
            let key = key_jpeg(&font, &ScreenContent { title: title.into(), icon: None, overlay: c.icon.clone(), ..c.clone() });
            let lit: Vec<u32> = (0..72).filter(|&y| y < 20 && count(&key, 0..72, y..y + 1, &white) > 0).collect();
            (lit[0], lit[lit.len() - 1])
        };
        let (short, long) = (rows("Sync"), rows("UltrabeamSync"));
        assert!(short.1 - short.0 >= long.1 - long.0 + 3, "{short:?} {long:?}");
        // One that would be small on one line is on two, the picture below them.
        let two = key_jpeg(&font, &ScreenContent { title: "RX2 Spectrum Zoom".into(), ..c.clone() });
        assert!(count(&two, 0..72, 4..14, &white) >= 40 && count(&two, 0..72, 15..26, &white) >= 20, "two lines");
        assert_eq!(count(&two, 0..72, 0..26, &near(red)), 0, "the picture below them");
        assert!(count(&two, 0..72, 28..51, &near(red)) >= 300, "{}", count(&two, 0..72, 28..51, &near(red)));
        let capitals = rows("A1");
        assert!(capitals.1 - capitals.0 >= 8, "a large title: {capitals:?}");
        assert!(capitals.0 >= 2 && short.0 >= 2 && short.1 < 18, "{short:?}");
        // A value that comes first is larger, and the picture over it smaller.
        let first = ScreenContent { title: "Mode".into(), value: "USB".into(), value_first: true, ..c.clone() };
        let second = ScreenContent { value_first: false, ..first.clone() };
        let of = |c: &ScreenContent| {
            let key = key_jpeg(&font, c);
            (count(&key, 0..72, 43..70, &white), count(&key, 0..72, 16..70, &near(red)))
        };
        let (large, small) = (of(&first), of(&second));
        assert!(large.0 * 2 >= small.0 * 3 && large.1 * 4 <= small.1 * 3 && large.1 >= 200, "{large:?} {small:?}");
        // Off: the picture grey, no red left; an overlay half see-through over it, and over a key
        // without a picture. On a key and on the dial.
        let off = ScreenContent { icon_off: true, ..c.clone() };
        let grey = [41u8, 41, 41];
        let light = Arc::new(Icon::from_png(&png(40, 40, [255, 255, 255], false), 10).expect("reads"));
        let over = ScreenContent { overlay: Some(light), ..off.clone() };
        let covered = [202u8, 202, 202];
        let bare = ScreenContent { icon: None, icon_off: false, ..over.clone() };
        let on_blue = [199u8, 209, 226];
        let tight = |c: [u8; 3]| move |p: &image::Rgb<u8>| p.0.iter().zip(c).all(|(&v, w)| v.abs_diff(w) <= 12);
        for (picture, xs, ys) in [(key_jpeg as fn(&_, &_) -> Vec<u8>, 24..48, 24..44), (dial_jpeg as fn(&_, &_) -> Vec<u8>, 104..136, 20..52)] {
            assert_eq!(count(&picture(&font, &off), xs.clone(), ys.clone(), &near(red)), 0, "no colour left");
            assert!(count(&picture(&font, &off), xs.clone(), ys.clone(), &tight(grey)) >= 400, "grey");
            assert!(count(&picture(&font, &over), xs, ys, &tight(covered)) >= 400, "the overlay over it");
        }
        assert!(count(&key_jpeg(&font, &bare), 24..48, 24..44, &tight(on_blue)) >= 400, "the overlay alone");
        // Without it, nothing of it.
        let plain = ScreenContent { icon: None, ..c };
        assert_eq!(count(&key_jpeg(&font, &plain), 0..72, 0..72, &near(red)), 0);
    }
    /// A meter has its own picture on every screen that can show one, at that screen's size and
    /// turned as its panel wants it: the S reading, the spectrum with its passband, the waterfall
    /// newest on top, and both; the picture over the whole screen, the name small in its top right
    /// corner. Twice.
    #[test]
    fn a_meter_view_fits_every_screen() {
        use sdr_remote_surface::render::{meter_view_jpeg, MeterView, ViewKind, ViewScreen};
        use std::sync::Arc;
        let font = screen_font().expect("the client's monospace font");
        // Blue for low levels, yellow for high: what is drawn where can be told apart.
        let palette: Arc<Vec<[u8; 3]>> = Arc::new((0..=255u8).map(|i| if i < 128 { [0, 0, 200] } else { [230, 230, 0] }).collect());
        let low_then_high: Vec<u8> = (0..800).map(|x| if x < 400 { 20 } else { 255 }).collect();
        let rows = Arc::new([vec![vec![Some(255u8); 800]; 3], vec![vec![Some(20u8); 800]; 300]].concat());
        let meter = BarMeter { title: "RX1".into(), text: "S9+20".into(), text_colour: [255, 255, 255], share: 0.6, peak: Some(0.7), fill: BarFill::GreenRed { red_from: 0.47 }, marks: Vec::new() };
        let screens = [ViewScreen::Strip { beside: 0 }, ViewScreen::Dial, ViewScreen::N4Key, ViewScreen::MasterHubKey, ViewScreen::S6Key];
        for pass in 0..2 {
            for screen in screens {
                let (w, h) = screen.size();
                for (name, kind) in [
                    ("smeter", ViewKind::Meter(meter.clone())),
                    ("analog", ViewKind::Analog(meter.clone())),
                    ("spectrum", ViewKind::Spectrum(low_then_high.clone())),
                    ("waterfall", ViewKind::Waterfall(rows.clone())),
                    ("both", ViewKind::Both(low_then_high.clone(), rows.clone())),
                ] {
                    let v = MeterView { title: "RX1".into(), kind, band: Some((0.2, 0.3)), palette: palette.clone(), fill: 0.15, note: None, grid: None };
                    let jpeg = meter_view_jpeg(&font, screen, &v, 1, 85, Some("7"));
                    let img = image::load_from_memory(&jpeg).expect("decodes").to_rgb8();
                    assert_eq!(img.dimensions(), (w, h), "pass {pass}: {screen:?} {name}");
                    // Upright again, as on the panel.
                    let up = match screen {
                        ViewScreen::Strip { .. } | ViewScreen::N4Key => image::imageops::rotate180(&img),
                        ViewScreen::S6Key => image::imageops::rotate270(&img),
                        ViewScreen::Dial | ViewScreen::MasterHubKey => img,
                    };
                    if let Ok(dir) = std::env::var("THETISLINK_PICTURES") {
                        up.save(format!("{dir}/view-{}-{name}.png", format!("{screen:?}").replace([' ', '{', '}', ':'], ""))).unwrap();
                    }
                    let yellow = |p: &image::Rgb<u8>| p.0[0] >= 150 && p.0[1] >= 150 && p.0[2] < 80;
                    let count = |xs: std::ops::Range<u32>, ys: std::ops::Range<u32>| up.enumerate_pixels().filter(|(x, y, p)| xs.contains(x) && ys.contains(y) && yellow(p)).count();
                    match name {
                        // High on the right half of the picture, up to the top and to its right edge;
                        // nothing high on the left.
                        "spectrum" => {
                            assert!(count(w / 2..w * 6 / 10, 0..h / 10) > 0, "pass {pass}: {screen:?} the line at the top");
                            let tinted = up.enumerate_pixels().filter(|(x, y, p)| *x >= w * 9 / 10 && (h / 2..h * 9 / 10).contains(y) && i32::from(p.0[0]) >= i32::from(p.0[2]) + 15).count();
                            assert!(tinted > 0, "pass {pass}: {screen:?} the fill to the right edge");
                            assert_eq!(count(1..w / 4, 0..h * 8 / 10), 0, "pass {pass}: {screen:?} low on the left");
                        }
                        // The newest rows (high) on top, the older (low) under them.
                        "waterfall" => {
                            assert!(count(w / 10..w / 2, 0..3) > 0, "pass {pass}: {screen:?} newest on top");
                            assert_eq!(count(w / 10..w / 2, h / 2..h), 0, "pass {pass}: {screen:?} older below");
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    /// A spectrum's grid on every screen: its frequency and dB lines behind the spectrum, its
    /// frequency lines over a waterfall and no dB lines there; its values where the screen has room
    /// (the strip, the dial, the N4 Pro's key) and none on the small keys; dB values only with a
    /// spectrum, and on the N4 Pro's key none. Twice.
    #[test]
    fn a_grid_shows_as_each_screen_has_room() {
        use sdr_remote_surface::render::{meter_view_jpeg, MeterView, ViewKind, ViewScreen};
        use sdr_remote_surface::screen::Grid;
        use std::sync::Arc;
        let font = screen_font().expect("the client's monospace font");
        // Everything dark and the same: what the grid adds stands out.
        let palette: Arc<Vec<[u8; 3]>> = Arc::new(vec![[0, 0, 60]; 256]);
        let grid = Grid { start_hz: 14_176_000.0, span_hz: 48_000.0, ref_db: -40.0, range_db: 100.0 };
        let screens = [ViewScreen::Strip { beside: 0 }, ViewScreen::Dial, ViewScreen::N4Key, ViewScreen::MasterHubKey, ViewScreen::S6Key];
        // Lit: a value's text, not a grid line (60, 60, 85) nor the dark picture.
        let bright = |img: &image::RgbImage| img.pixels().filter(|p| p.0.iter().all(|&c| c >= 100)).count() as i64;
        for pass in 0..2 {
            for screen in screens {
                let (w, h) = screen.size();
                let picture = |kind: ViewKind, grid: Option<Grid>| {
                    let v = MeterView { title: "RX1".into(), kind, band: None, palette: palette.clone(), fill: 0.0, note: None, grid };
                    let img = image::load_from_memory(&meter_view_jpeg(&font, screen, &v, 1, 92, None)).expect("decodes").to_rgb8();
                    match screen {
                        ViewScreen::Strip { .. } | ViewScreen::N4Key => image::imageops::rotate180(&img),
                        ViewScreen::S6Key => image::imageops::rotate270(&img),
                        ViewScreen::Dial | ViewScreen::MasterHubKey => img,
                    }
                };
                let spectrum = || ViewKind::Spectrum(vec![0; 800]);
                let waterfall = || ViewKind::Waterfall(Arc::new(vec![vec![Some(0u8); 800]; 300]));
                let differs = |a: &image::RgbImage, b: &image::RgbImage, xs: std::ops::Range<u32>, ys: std::ops::Range<u32>| {
                    a.enumerate_pixels()
                        .filter(|(x, y, p)| xs.contains(x) && ys.contains(y) && p.0.iter().zip(b.get_pixel(*x, *y).0).map(|(&c, d)| (i32::from(c) - i32::from(d)).abs()).sum::<i32>() > 15)
                        .count() as u32
                };
                let (spec, spec_bare) = (picture(spectrum(), Some(grid)), picture(spectrum(), None));
                let (fall, fall_bare) = (picture(waterfall(), Some(grid)), picture(waterfall(), None));
                let what = format!("pass {pass}: {screen:?}");
                // The 14.200 line down the middle; the -100 dB line across at 60 % only on the spectrum.
                let middle = w / 2 - 1..w / 2 + 2;
                assert!(differs(&spec, &spec_bare, middle.clone(), h / 4..h * 3 / 4) >= h / 3, "{what}: a frequency line behind the spectrum");
                assert!(differs(&fall, &fall_bare, middle, h / 4..h * 3 / 4) >= h / 3, "{what}: a frequency line over the waterfall");
                let row = h * 6 / 10 - 1..h * 6 / 10 + 2;
                assert!(differs(&spec, &spec_bare, w / 4..w * 3 / 4, row.clone()) >= w / 4, "{what}: a dB line on the spectrum");
                assert!(differs(&fall, &fall_bare, w / 4..w * 3 / 4, row) <= 30, "{what}: no dB line on the waterfall");
                // Over the waterfall half see-through: between its own colour (0, 0, 60) and the
                // line's (60, 60, 85).
                let red = (h / 4..h / 2).map(|y| (w / 2 - 1..w / 2 + 2).map(|x| fall.get_pixel(x, y).0[0]).max().unwrap()).max().unwrap();
                assert!((18..=45).contains(&red), "{what}: half see-through ({red})");
                // Both: frequency lines in both halves, a dB line only in the spectrum's.
                let both = || ViewKind::Both(vec![0; 800], Arc::new(vec![vec![Some(0u8); 800]; 300]));
                let (two, two_bare) = (picture(both(), Some(grid)), picture(both(), None));
                let middle = w / 2 - 1..w / 2 + 2;
                assert!(differs(&two, &two_bare, middle.clone(), h / 8..h * 3 / 8) >= h / 6, "{what}: both, a line behind the spectrum");
                assert!(differs(&two, &two_bare, middle, h * 5 / 8..h * 7 / 8) >= h / 6, "{what}: both, a line over the waterfall");
                // 60 % down each part, the spectrum's height as the screen has it.
                let top = spectrum_height(screen, h as i32) as u32;
                let top_row = top * 6 / 10 - 1..top * 6 / 10 + 2;
                let bottom_row = top + (h - top) * 6 / 10 - 1..top + (h - top) * 6 / 10 + 2;
                assert!(differs(&two, &two_bare, w / 4..w * 3 / 4, top_row) >= w / 4, "{what}: both, a dB line on the spectrum");
                assert!(differs(&two, &two_bare, w / 4..w * 3 / 4, bottom_row) <= 30, "{what}: both, none on the waterfall");
                // The values: none on the small keys; on the others the frequencies, the dB levels only
                // with a spectrum and not on the N4 Pro's key.
                let (spec_text, fall_text) = (bright(&spec) - bright(&spec_bare), bright(&fall) - bright(&fall_bare));
                match screen {
                    ViewScreen::MasterHubKey | ViewScreen::S6Key => assert!(spec_text.abs() <= 3 && fall_text.abs() <= 3, "{what}: no values ({spec_text} {fall_text})"),
                    ViewScreen::N4Key => {
                        assert!(fall_text >= 20, "{what}: the middle frequency ({fall_text})");
                        assert!((spec_text - fall_text).abs() <= 10, "{what}: no dB values ({spec_text} {fall_text})");
                    }
                    ViewScreen::Strip { .. } | ViewScreen::Dial => {
                        assert!(fall_text >= 60, "{what}: the frequencies ({fall_text})");
                        assert!(spec_text >= fall_text + 20, "{what}: and the dB levels ({spec_text} {fall_text})");
                    }
                }
            }
        }
    }

    /// Which of a grid's values each screen shows, before any picture: the strip every frequency
    /// that is not at an edge and the dB levels that fit, the dial three frequencies and two
    /// levels inside its circle, the N4 Pro's key its middle frequency only, the small keys none;
    /// no dB level without a spectrum; none touching another or the name, also with a long name or
    /// beside other zones. Twice.
    #[test]
    fn a_grid_s_values_are_chosen_per_screen() {
        use sdr_remote_surface::render::{view_grid_labels, view_name_box, GridLabel, MeterView, ViewKind, ViewScreen};
        use sdr_remote_surface::screen::Grid;
        use std::sync::Arc;
        let font = screen_font().expect("the client's monospace font");
        let grid = Grid { start_hz: 14_176_000.0, span_hz: 48_000.0, ref_db: -40.0, range_db: 100.0 };
        let view = |kind: ViewKind, title: &str| MeterView { title: title.into(), kind, band: None, palette: Arc::new(vec![[0, 0, 0]; 256]), fill: 0.0, note: None, grid: Some(grid) };
        let spectrum = || ViewKind::Spectrum(vec![0; 800]);
        let waterfall = || ViewKind::Waterfall(Arc::new(vec![vec![Some(0u8); 800]; 3]));
        let both = || ViewKind::Both(vec![0; 800], Arc::new(vec![vec![Some(0u8); 800]; 3]));
        let texts = |ls: &[GridLabel], db: bool| ls.iter().filter(|l| l.db == db).map(|l| l.text.clone()).collect::<Vec<_>>();
        // None overlaps another or the name, and each lies on its screen (the dial: in its circle).
        let clear = |screen: ViewScreen, title: &str, ls: &[GridLabel], what: &str| {
            let (w, h) = screen.size();
            let (nx, ny, nw, nh) = view_name_box(&font, screen, title);
            let (nx, ny, nx1, ny1) = (nx as f32, ny as f32, (nx + nw) as f32, (ny + nh) as f32);
            for (i, a) in ls.iter().enumerate() {
                assert!(a.x1 <= nx || a.x0 >= nx1 || a.y1 <= ny || a.y0 >= ny1, "{what}: {} over the name", a.text);
                assert!(a.x0 >= 0.0 && a.x1 <= w as f32 && a.y0 >= 0.0 && a.y1 <= h as f32, "{what}: {} on the screen", a.text);
                if screen == ViewScreen::Dial {
                    let r = w as f32 / 2.0;
                    for (px, py) in [(a.x0, a.y0), (a.x1, a.y0), (a.x0, a.y1), (a.x1, a.y1)] {
                        assert!((px - r).powi(2) + (py - r).powi(2) <= r * r, "{what}: {} in the circle", a.text);
                    }
                }
                for b in &ls[i + 1..] {
                    assert!(a.x1 <= b.x0 || b.x1 <= a.x0 || a.y1 <= b.y0 || b.y1 <= a.y0, "{what}: {} and {} touch", a.text, b.text);
                }
            }
        };
        let every: Vec<String> = (0..9).map(|n| format!("{:.3}", 14.180 + 0.005 * f64::from(n))).collect();
        for pass in 0..2 {
            for title in ["RX1", "A long receiver name"] {
                let what = |s: &str| format!("pass {pass}, {title}: {s}");
                let strip = ViewScreen::Strip { beside: 0 };
                let on_strip = view_grid_labels(&font, strip, &view(spectrum(), title));
                assert_eq!(texts(&on_strip, false), every, "{}", what("the strip, every frequency"));
                assert!(!texts(&on_strip, true).is_empty(), "{}", what("the strip's dB levels"));
                clear(strip, title, &on_strip, &what("the strip"));
                assert!(texts(&view_grid_labels(&font, strip, &view(waterfall(), title)), true).is_empty(), "{}", what("no dB without a spectrum"));
                // Beside other zones: fewer frequencies, still none touching.
                let narrow = ViewScreen::Strip { beside: 0b1001 };
                let on_narrow = view_grid_labels(&font, narrow, &view(spectrum(), title));
                assert!(!on_narrow.is_empty() && texts(&on_narrow, false).len() < every.len(), "{}", what("a narrow strip"));
                clear(narrow, title, &on_narrow, &what("a narrow strip"));
                let dial = view_grid_labels(&font, ViewScreen::Dial, &view(spectrum(), title));
                assert_eq!(texts(&dial, false), ["14.185", "14.200", "14.215"], "{}", what("the dial"));
                // Two levels; a long name takes the room of one.
                let dbs = texts(&dial, true).len();
                assert!(if title == "RX1" { dbs == 2 } else { (1..=2).contains(&dbs) }, "{}", what(&format!("the dial's dB levels: {dbs}")));
                clear(ViewScreen::Dial, title, &dial, &what("the dial"));
                // Both: dB levels in the spectrum's half only.
                let dial_both = view_grid_labels(&font, ViewScreen::Dial, &view(both(), title));
                assert!(dial_both.iter().filter(|l| l.db).all(|l| l.y1 <= 120.0), "{}", what("the dial's dB in the spectrum's half"));
                clear(ViewScreen::Dial, title, &dial_both, &what("the dial, both"));
                for kind in [spectrum(), both(), waterfall()] {
                    let key = view_grid_labels(&font, ViewScreen::N4Key, &view(kind, title));
                    assert_eq!(texts(&key, false).len() + texts(&key, true).len(), key.len());
                    assert_eq!((texts(&key, false), texts(&key, true)), (vec!["14.200".to_string()], Vec::<String>::new()), "{}", what("the N4 Pro's key: its middle"));
                    clear(ViewScreen::N4Key, title, &key, &what("the N4 Pro's key"));
                }
                for small in [ViewScreen::MasterHubKey, ViewScreen::S6Key] {
                    for kind in [spectrum(), both(), waterfall()] {
                        assert!(view_grid_labels(&font, small, &view(kind, title)).is_empty(), "{}", what("a small key, none"));
                    }
                }
            }
            // The middle of the N4 Pro's key is the middle of the window, not a line's.
            let off = MeterView { grid: Some(Grid { start_hz: 14_177_000.0, ..grid }), ..view(spectrum(), "RX1") };
            assert_eq!(texts(&view_grid_labels(&font, ViewScreen::N4Key, &off), false), ["14.201"], "pass {pass}");
            // The rules over grids of other spans, steps and levels: in the dial's circle, at most
            // three frequencies and two levels there, dB levels only where there is a spectrum and
            // in its half when both are shown, some on a strip with both.
            for other in [
                Grid { start_hz: 14_104_000.0, span_hz: 192_000.0, ref_db: -30.0, range_db: 70.0 },
                Grid { start_hz: 7_098_500.0, span_hz: 3_000.0, ref_db: -50.0, range_db: 120.0 },
                Grid { start_hz: 14_179_600.0, span_hz: 48_000.0, ref_db: -40.0, range_db: 100.0 },
                Grid { start_hz: 28_000_000.0, span_hz: 1_536_000.0, ref_db: -20.0, range_db: 140.0 },
                grid,
            ] {
                for title in ["RX1", "A long receiver name"] {
                    let what = |s: &str| format!("pass {pass}, {title}, {} Hz over {}: {s}", other.start_hz, other.span_hz);
                    let on = |screen: ViewScreen, kind: ViewKind| view_grid_labels(&font, screen, &MeterView { grid: Some(other), ..view(kind, title) });
                    for screen in [ViewScreen::Strip { beside: 0 }, ViewScreen::Strip { beside: 0b1001 }, ViewScreen::Dial] {
                        let half = screen.size().1 as f32 / 2.0;
                        for (name, kind) in [("spectrum", spectrum()), ("both", both()), ("waterfall", waterfall())] {
                            let ls = on(screen, kind);
                            clear(screen, title, &ls, &what(name));
                            if name == "waterfall" {
                                assert!(texts(&ls, true).is_empty(), "{}", what("no dB without a spectrum"));
                            }
                            if name == "both" {
                                assert!(ls.iter().filter(|l| l.db).all(|l| l.y1 <= half), "{}", what("dB in the spectrum's half"));
                            }
                            if screen == ViewScreen::Dial {
                                assert!(texts(&ls, false).len() <= 3 && texts(&ls, true).len() <= 2, "{}", what(&format!("the dial's values {name}")));
                            }
                        }
                    }
                    if title == "RX1" {
                        assert!(!texts(&on(ViewScreen::Strip { beside: 0 }, both()), true).is_empty(), "{}", what("the strip with both, its dB levels"));
                    }
                }
            }
        }
    }

    /// The curved scale on a key and on the dial: green up to S9 and red above it, the needle to the
    /// left at a low reading and to the right at a high one, and in the power's colour with nothing
    /// green while sending; on a strip it is the bar, the same picture as the bar's. Twice.
    #[test]
    fn the_curved_meter_follows_its_reading() {
        use sdr_remote_surface::render::{meter_view_jpeg, MeterView, ViewKind, ViewScreen};
        let font = screen_font().expect("the client's monospace font");
        let picture = |screen: ViewScreen, kind: ViewKind| {
            let v = MeterView { title: "RX1".into(), kind, band: None, palette: Default::default(), fill: 0.0, note: None, grid: None };
            let img = image::load_from_memory(&meter_view_jpeg(&font, screen, &v, 1, 85, None)).expect("decodes").to_rgb8();
            match screen {
                ViewScreen::Strip { .. } | ViewScreen::N4Key => image::imageops::rotate180(&img),
                ViewScreen::S6Key => image::imageops::rotate270(&img),
                ViewScreen::Dial | ViewScreen::MasterHubKey => img,
            }
        };
        let at = |share: f32, fill: BarFill| BarMeter { title: "RX1".into(), text: String::new(), text_colour: [255, 255, 255], share, peak: None, fill, marks: Vec::new() };
        let rx = || BarFill::GreenRed { red_from: 108.0 / 228.0 };
        let white = |p: &image::Rgb<u8>| p.0.iter().all(|&v| v >= 170);
        let green = |p: &image::Rgb<u8>| p.0[1] >= 90 && p.0[0] < 70 && p.0[2] < 70;
        let red = |p: &image::Rgb<u8>| p.0[0] >= 120 && p.0[1] < 80 && p.0[2] < 80;
        let count = |img: &image::RgbImage, xs: std::ops::Range<f32>, ys: std::ops::Range<f32>, is: &dyn Fn(&image::Rgb<u8>) -> bool| {
            let (w, h) = (img.width() as f32, img.height() as f32);
            img.enumerate_pixels().filter(|(x, y, p)| xs.contains(&(*x as f32 / w)) && ys.contains(&(*y as f32 / h)) && is(p)).count()
        };
        for pass in 0..2 {
            for screen in [ViewScreen::Dial, ViewScreen::N4Key, ViewScreen::MasterHubKey, ViewScreen::S6Key] {
                let low = picture(screen, ViewKind::Analog(at(0.15, rx())));
                let high = picture(screen, ViewKind::Analog(at(0.9, rx())));
                let (left, right) = (0.0..0.42, 0.58..1.0);
                let band = 0.3..0.8;
                assert!(count(&low, left.clone(), band.clone(), &white) > 0 && count(&low, right.clone(), band.clone(), &white) == 0, "pass {pass}: {screen:?} low: the needle left");
                assert!(count(&high, right.clone(), band.clone(), &white) > 0 && count(&high, left.clone(), band.clone(), &white) == 0, "pass {pass}: {screen:?} high: the needle right");
                assert!(count(&low, 0.0..0.5, 0.0..1.0, &green) > 0 && count(&low, 0.6..1.0, 0.0..1.0, &red) > 0, "pass {pass}: {screen:?} green, then red");
                assert_eq!(count(&low, 0.6..1.0, 0.0..1.0, &green), 0, "pass {pass}: {screen:?} no green above S9");
                let tx = picture(screen, ViewKind::Analog(at(0.5, BarFill::One([220, 30, 30]))));
                assert_eq!(count(&tx, 0.0..1.0, 0.0..1.0, &green), 0, "pass {pass}: {screen:?} sending: nothing green");
                assert!(count(&tx, 0.0..1.0, 0.0..1.0, &red) > 0, "pass {pass}: {screen:?} sending: the power's colour");
            }
            let strip = ViewScreen::Strip { beside: 0 };
            assert!(
                picture(strip, ViewKind::Analog(at(0.6, rx()))) == picture(strip, ViewKind::Meter(at(0.6, rx()))),
                "pass {pass}: on the strip the curved scale is the bar"
            );
        }
    }

    /// What the curved scale carries besides its needle, each seen where it belongs (by its
    /// distance from the pivot and its angle on the scale, as the picture draws them): the marks
    /// on the arc, their labels outside it, the held peak in yellow at its own place on the scale,
    /// the reading under the pivot (two readings, two pictures), and another client's power with
    /// the scale in its own orange from one end to the other. On the dial and the keys of the N4
    /// Pro and the MasterHub; twice.
    #[test]
    fn the_curved_meter_shows_its_marks_peak_and_reading() {
        use sdr_remote_surface::render::{meter_view_jpeg, MeterView, ViewKind, ViewScreen};
        let font = screen_font().expect("the client's monospace font");
        let picture = |screen: ViewScreen, m: BarMeter| {
            let v = MeterView { title: "RX1".into(), kind: ViewKind::Analog(m), band: None, palette: Default::default(), fill: 0.0, note: None, grid: None };
            let img = image::load_from_memory(&meter_view_jpeg(&font, screen, &v, 1, 85, None)).expect("decodes").to_rgb8();
            match screen {
                ViewScreen::Strip { .. } | ViewScreen::N4Key => image::imageops::rotate180(&img),
                ViewScreen::S6Key => image::imageops::rotate270(&img),
                ViewScreen::Dial | ViewScreen::MasterHubKey => img,
            }
        };
        let marks = |label: bool| -> Vec<Mark> {
            sdr_remote_core::s_meter::scale::ticks()
                .iter()
                .map(|t| Mark { share: t.share, label: if label { t.label.to_string() } else { String::new() }, below: t.over_s9, colour: if t.over_s9 { [255, 90, 90] } else { [230, 230, 230] } })
                .collect()
        };
        let meter = |text: &str, peak: Option<f32>, marks: Vec<Mark>, fill: BarFill| BarMeter { title: "RX1".into(), text: text.into(), text_colour: [255, 255, 255], share: 0.2, peak, fill, marks };
        let rx = || BarFill::GreenRed { red_from: 108.0 / 228.0 };
        // As the picture draws it: the pivot, the radius, and the scale from -145 to -35 degrees.
        let geometry = |screen: ViewScreen, img: &image::RgbImage| {
            let k = img.width() as f32 / 240.0;
            let (cy, r) = if screen == ViewScreen::Dial { (188.0, 104.0) } else { (200.0, 132.0) };
            (120.0 * k, cy * k, r * k, k)
        };
        // A pixel's distance from the pivot (in k) and its place on the scale (0 to 1).
        let polar = |g: (f32, f32, f32, f32), x: u32, y: u32| {
            let (cx, cy, _, k) = g;
            let (dx, dy) = (x as f32 - cx, y as f32 - cy);
            ((dx * dx + dy * dy).sqrt() / k, (dy.atan2(dx).to_degrees() + 145.0) / 110.0)
        };
        let differ = |a: &image::RgbImage, b: &image::RgbImage| -> Vec<(u32, u32)> {
            a.enumerate_pixels().filter(|(x, y, p)| p.0.iter().zip(b.get_pixel(*x, *y).0).any(|(u, v)| u.abs_diff(v) > 60)).map(|(x, y, _)| (x, y)).collect()
        };
        let yellow = |p: &image::Rgb<u8>| p.0[0] >= 120 && p.0[1] >= 120 && p.0[2] < 70;
        let orange = |p: &image::Rgb<u8>| p.0[0] >= 160 && (70..=160).contains(&p.0[1]) && p.0[2] < 60;
        let red = |p: &image::Rgb<u8>| p.0[0] >= 120 && p.0[1] < 70 && p.0[2] < 70;
        let green = |p: &image::Rgb<u8>| p.0[1] >= 90 && p.0[0] < 70 && p.0[2] < 70;
        for pass in 0..2 {
            for screen in [ViewScreen::Dial, ViewScreen::N4Key, ViewScreen::MasterHubKey] {
                let bare = picture(screen, meter("", None, Vec::new(), rx()));
                let g = geometry(screen, &bare);
                let r = g.2 / g.3;
                // The marks are on the arc, from 10 inside it to 2 outside.
                let ticked = picture(screen, meter("", None, marks(false), rx()));
                let ticks = differ(&bare, &ticked);
                assert!(ticks.len() > 20, "pass {pass}: {screen:?} the marks");
                assert!(ticks.iter().all(|&(x, y)| (r - 14.0..r + 6.0).contains(&polar(g, x, y).0)), "pass {pass}: {screen:?} the marks on the arc");
                // Each at its own place: none away from a mark, the first and the last there.
                let shares: Vec<f32> = sdr_remote_core::s_meter::scale::ticks().iter().map(|t| t.share).collect();
                // Within 0.03 of the scale, or 4 pixels along the arc on a small screen (the JPEG).
                let tolerance = 0.03f32.max(4.0 / g.2 / 110f32.to_radians());
                let near = |at: f32, share: f32| (at - share).abs() < tolerance;
                assert!(ticks.iter().all(|&(x, y)| shares.iter().any(|s| near(polar(g, x, y).1, *s))), "pass {pass}: {screen:?} no mark away from its place");
                // Every mark there, each in a window of its own: none reaches a neighbour's place.
                let own = shares.windows(2).map(|w| w[1] - w[0]).fold(f32::MAX, f32::min) * 0.45;
                for share in &shares {
                    let there = ticks.iter().filter(|&&(x, y)| (polar(g, x, y).1 - share).abs() < own).count();
                    assert!(there >= 2, "pass {pass}: {screen:?} the mark at {share} ({there})");
                }
                // Their labels outside it.
                let labelled = picture(screen, meter("", None, marks(true), rx()));
                let labels = differ(&ticked, &labelled);
                assert!(labels.len() > 20, "pass {pass}: {screen:?} the labels");
                let outside = labels.iter().filter(|&&(x, y)| polar(g, x, y).0 > r + 2.0).count();
                assert!(outside * 10 >= labels.len() * 9, "pass {pass}: {screen:?} the labels outside the arc ({outside} of {})", labels.len());
                // Each label of its own: drawn alone it lies outside the arc and centres on its own
                // mark, nearer to it than halfway to a neighbouring mark. One is left out only where
                // it would touch the one drawn before it: drawn alone the two meet, and beside that
                // one it is not drawn; else without it the picture changes.
                let ticks_all = sdr_remote_core::s_meter::scale::ticks();
                let only = |keep: &[usize]| {
                    let mut m = marks(true);
                    m.iter_mut().enumerate().filter(|(n, _)| !keep.contains(n)).for_each(|(_, x)| x.label.clear());
                    picture(screen, meter("", None, m, rx()))
                };
                let alone: Vec<Vec<(u32, u32)>> = (0..ticks_all.len()).map(|i| if ticks_all[i].label.is_empty() { Vec::new() } else { differ(&ticked, &only(&[i])) }).collect();
                let mut before: Option<usize> = None;
                let (mut shown, mut left_out) = (0, 0);
                for (i, tick) in ticks_all.iter().enumerate().filter(|(_, t)| !t.label.is_empty()) {
                    let own = &alone[i];
                    let outside = own.iter().filter(|&&(x, y)| polar(g, x, y).0 > r + 2.0).count();
                    assert!(outside >= 3 && outside * 10 >= own.len() * 9, "pass {pass}: {screen:?} the label {} outside the arc ({outside} of {})", tick.label, own.len());
                    let centre = own.iter().map(|&(x, y)| polar(g, x, y).1).sum::<f32>() / own.len() as f32;
                    let half = [i.checked_sub(1), Some(i + 1).filter(|n| *n < ticks_all.len())]
                        .into_iter()
                        .flatten()
                        .map(|n| (ticks_all[n].share - tick.share).abs() / 2.0)
                        .fold(f32::MAX, f32::min);
                    assert!((centre - tick.share).abs() < half, "pass {pass}: {screen:?} the label {} centres at {centre}, its mark at {}", tick.label, tick.share);
                    let mut without = marks(true);
                    without[i].label.clear();
                    let drawn = !differ(&labelled, &picture(screen, meter("", None, without, rx()))).is_empty();
                    // Whether it must be left out follows from the labels alone: its ink over that of
                    // the one drawn before it, it must; clear of it by more than the painter's room
                    // (a pixel each side of a label's advance, which its glyphs do not fill), it must
                    // not. Between the two either is right.
                    let span = |px: &[(u32, u32)]| px.iter().fold((u32::MAX, 0u32), |(lo, hi), &(x, _)| (lo.min(x), hi.max(x)));
                    let room = (5.0 * g.3).ceil() as u32;
                    if let Some(j) = before {
                        let ((lo_i, _), (_, hi_j)) = (span(own), span(&alone[j]));
                        if lo_i <= hi_j {
                            assert!(!drawn, "pass {pass}: {screen:?} the label {} drawn over {}", tick.label, ticks_all[j].label);
                        } else if lo_i > hi_j + room {
                            assert!(drawn, "pass {pass}: {screen:?} the label {} left out, clear of {} ({lo_i} after {hi_j})", tick.label, ticks_all[j].label);
                        }
                        if !drawn {
                            assert!(differ(&only(&[j]), &only(&[j, i])).is_empty(), "pass {pass}: {screen:?} the label {} drawn beside {}", tick.label, ticks_all[j].label);
                        }
                    } else {
                        assert!(drawn, "pass {pass}: {screen:?} the first label {} left out", tick.label);
                    }
                    if drawn {
                        before = Some(i);
                        shown += 1;
                    } else {
                        left_out += 1;
                    }
                }
                // Both cases are there on every screen: a label left out, and labels side by side.
                assert!(left_out >= 1 && shown >= 2, "pass {pass}: {screen:?} {left_out} left out, {shown} shown");
                // The peak at its own place: its yellow lies along its angle.
                for peak in [0.4f32, 0.9] {
                    let held = picture(screen, meter("", Some(peak), Vec::new(), rx()));
                    let at: Vec<f32> = held.enumerate_pixels().filter(|(_, _, p)| yellow(p)).map(|(x, y, _)| polar(g, x, y).1).collect();
                    assert!(at.len() > 5, "pass {pass}: {screen:?} the peak at {peak}");
                    let mean = at.iter().sum::<f32>() / at.len() as f32;
                    assert!((mean - peak).abs() < 0.06, "pass {pass}: {screen:?} the peak at {peak} drawn at {mean}");
                }
                assert!(!bare.pixels().any(yellow), "pass {pass}: {screen:?} no peak, no yellow");
                // The reading under the pivot, and two readings differ there.
                let under = |a: &image::RgbImage, b: &image::RgbImage| differ(a, b).into_iter().filter(|&(_, y)| y as f32 > g.1 + 8.0 * g.3).count();
                let (s3, s9) = (picture(screen, meter("S3", None, Vec::new(), rx())), picture(screen, meter("S9+20", None, Vec::new(), rx())));
                assert!(under(&bare, &s3) > 20 && under(&s3, &s9) > 20, "pass {pass}: {screen:?} the reading under the pivot");
                // Each its own: the longer text is the wider.
                let wide = |a: &image::RgbImage| {
                    let xs: Vec<u32> = differ(&bare, a).into_iter().map(|(x, _)| x).collect();
                    xs.iter().max().unwrap_or(&0) - xs.iter().min().unwrap_or(&0)
                };
                assert!(wide(&s9) > wide(&s3) * 3 / 2, "pass {pass}: {screen:?} S9+20 wider than S3 ({} {})", wide(&s9), wide(&s3));
                assert_eq!(differ(&bare, &s3).len(), under(&bare, &s3), "pass {pass}: {screen:?} and nowhere else");
                // Another client's power: the arc orange on both ends, not red or green.
                let other = picture(screen, meter("", None, Vec::new(), BarFill::One([204, 119, 0])));
                let on_arc = |is: &dyn Fn(&image::Rgb<u8>) -> bool, shares: std::ops::Range<f32>| {
                    other.enumerate_pixels().filter(|(x, y, p)| is(p) && (r - 8.0..r).contains(&polar(g, *x, *y).0) && shares.contains(&polar(g, *x, *y).1)).count()
                };
                for tenth in 0..10 {
                    let from = tenth as f32 / 10.0;
                    assert!(on_arc(&orange, from..from + 0.1) > 3, "pass {pass}: {screen:?} orange at {from}");
                }
                assert_eq!((on_arc(&red, 0.3..1.0), on_arc(&green, 0.0..1.0)), (0, 0), "pass {pass}: {screen:?} the arc neither red nor green");
            }
        }
    }

    /// Where more rows than pixel lines meet on one line, the newest shows there, also where it has
    /// nothing: an older row does not show through. 303 rows, only the second newest with anything,
    /// on every screen: it shares the top line with the newest, which has nothing there, and reaches
    /// no line of its own, so nothing shows at all. Twice.
    #[test]
    fn an_older_row_never_shows_through_a_newer() {
        use sdr_remote_surface::render::{meter_view_jpeg, MeterView, ViewKind, ViewScreen};
        use std::sync::Arc;
        let font = screen_font().expect("the client's monospace font");
        let palette: Arc<Vec<[u8; 3]>> = Arc::new(vec![[230, 230, 0]; 256]);
        let mut rows = vec![vec![None; 800]; 303];
        rows[1] = vec![Some(255u8); 800];
        let rows = Arc::new(rows);
        let screens = [ViewScreen::Strip { beside: 0 }, ViewScreen::Dial, ViewScreen::N4Key, ViewScreen::MasterHubKey, ViewScreen::S6Key];
        for pass in 0..2 {
            for screen in screens {
                for kind in [ViewKind::Waterfall(rows.clone()), ViewKind::Both(Vec::new(), rows.clone())] {
                    let v = MeterView { title: String::new(), kind, band: None, palette: palette.clone(), fill: 0.0, note: None, grid: None };
                    let img = image::load_from_memory(&meter_view_jpeg(&font, screen, &v, 1, 85, None)).expect("decodes").to_rgb8();
                    let yellow = img.pixels().filter(|p| p.0[0] >= 150 && p.0[1] >= 150 && p.0[2] < 80).count();
                    assert_eq!(yellow, 0, "pass {pass}: {screen:?}");
                }
            }
        }
    }
}
