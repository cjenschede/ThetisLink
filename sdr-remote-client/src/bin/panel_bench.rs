// SPDX-License-Identifier: GPL-2.0-or-later
//! A bench for one screen of a control panel: it sends a moving meter (S reading, spectrum,
//! waterfall, or both) to that one screen at a chosen rate and says, every second, how fast it
//! went: pictures sent, the time to draw and to write one, its size, failed writes, and the
//! longest the panel's inputs waited unread. A press on the panel goes to the next view. Every
//! picture carries its number in the top left corner, so the panel shows whether each arrives.
//!
//! The data is made up here (a noise floor with a few signals that drift); the drawing and the
//! reports are the client's (`sdr_remote_surface`). Not for users: a tool to measure a screen with.
//! The client must not run meanwhile, for both would write to the same panel.
//!
//! ```text
//! panel-bench --panel n4pro|s6|keypad|dial [--screen strip|keyN] [--view smeter|analog|spectrum|waterfall|both]
//!             [--fps 10] [--seconds 30] [--scale 1] [--quality 85] [--serial S] [--log FILE]
//! ```

use std::collections::VecDeque;
use std::io::Write as _;
use std::sync::Arc;
use std::time::{Duration, Instant};

use sdr_remote_core::s_meter::scale;
use sdr_remote_surface::masterhub::{self, Module};
use sdr_remote_surface::render::{meter_view_jpeg, BarFill, BarMeter, Mark, MeterView, ViewKind, ViewScreen};
use sdr_remote_surface::{n4pro, streonor, InputValue};

/// The views in the order a press goes through them.
const VIEWS: [&str; 5] = ["smeter", "analog", "spectrum", "waterfall", "both"];

/// The columns of the made-up spectrum, as many as the strip is wide.
const COLUMNS: usize = 800;

struct Args {
    panel: String,
    screen: String,
    view: usize,
    fps: f32,
    seconds: u64,
    scale: u32,
    quality: u8,
    serial: Option<String>,
    log: Option<String>,
}

fn args() -> Result<Args, String> {
    let mut a = Args { panel: String::new(), screen: String::new(), view: 1, fps: 10.0, seconds: 30, scale: 1, quality: 85, serial: None, log: None };
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        let mut value = || it.next().ok_or(format!("{flag} wants a value"));
        match flag.as_str() {
            "--panel" => a.panel = value()?,
            "--screen" => a.screen = value()?,
            "--view" => {
                let v = value()?;
                a.view = VIEWS.iter().position(|x| *x == v).ok_or(format!("--view is one of {VIEWS:?}"))?;
            }
            "--fps" => a.fps = value()?.parse().map_err(|_| "--fps is a number")?,
            "--seconds" => a.seconds = value()?.parse().map_err(|_| "--seconds is a number")?,
            "--scale" => a.scale = value()?.parse().map_err(|_| "--scale is 1 or more")?,
            "--quality" => a.quality = value()?.parse().map_err(|_| "--quality is 1..=100")?,
            "--serial" => a.serial = Some(value()?),
            "--log" => a.log = Some(value()?),
            other => return Err(format!("not known: {other}")),
        }
    }
    if a.panel.is_empty() {
        return Err("--panel n4pro|s6|keypad|dial is needed".into());
    }
    if !(0.1..=60.0).contains(&a.fps) {
        return Err("--fps is 0.1..=60".into());
    }
    Ok(a)
}

/// The panel's kind and the screen on it: what it is drawn as, and its number in the reports.
fn target(a: &Args) -> Result<(Module, ViewScreen, u8), String> {
    let key = |max: u8| -> Result<u8, String> {
        let n = a.screen.strip_prefix("key").and_then(|n| n.parse::<u8>().ok()).ok_or("--screen keyN")?;
        if n < max { Ok(n) } else { Err(format!("this panel has key0..key{}", max - 1)) }
    };
    match a.panel.as_str() {
        "n4pro" if a.screen == "strip" || a.screen.is_empty() => Ok((Module::N4Pro, ViewScreen::Strip { beside: 0 }, n4pro::STRIP_SCREEN)),
        "n4pro" => Ok((Module::N4Pro, ViewScreen::N4Key, key(n4pro::SCREEN_KEYS)?)),
        "s6" => Ok((Module::StreonorS6, ViewScreen::S6Key, key(streonor::SCREEN_KEYS)?)),
        "keypad" => Ok((Module::Keypad, ViewScreen::MasterHubKey, key(15)?)),
        "dial" => Ok((Module::Dial, ViewScreen::Dial, 0)),
        other => Err(format!("--panel is n4pro, s6, keypad or dial, not {other}")),
    }
}

/// Whether the client runs: then this one does not start (Windows only; elsewhere not asked).
fn client_runs() -> bool {
    if !cfg!(windows) {
        return false;
    }
    std::process::Command::new("tasklist")
        .args(["/FI", "IMAGENAME eq ThetisLink-Client*", "/NH"])
        .output()
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("ThetisLink-Client"))
}

/// Opens the panel of `module` (the one with `serial` when given), as the client finds it.
fn open(api: &hidapi::HidApi, module: Module, serial: Option<&str>) -> Result<(hidapi::HidDevice, String), String> {
    for info in api.device_list() {
        let is = match module {
            Module::StreonorS6 => info.vendor_id() == streonor::VENDOR_ID && info.product_id() == streonor::S6_MINI,
            Module::N4Pro => info.vendor_id() == n4pro::VENDOR_ID && info.product_id() == n4pro::N4_PRO,
            _ => info.vendor_id() == masterhub::VENDOR_ID && Module::from_product_id(info.product_id()) == Some(module),
        };
        // The Streonor family: only its vendor collection, as the client.
        let collection = !matches!(module, Module::StreonorS6 | Module::N4Pro)
            || info.usage_page() == streonor::VENDOR_USAGE_PAGE
            || (info.usage_page() == 0 && info.interface_number() == 0);
        let own = info.serial_number().unwrap_or_default().to_string();
        if is && collection && serial.is_none_or(|s| s == own) {
            return info.open_device(api).map(|d| (d, own)).map_err(|e| format!("could not open {}: {e}", module.name()));
        }
    }
    Err(format!("no {} found", module.name()))
}

/// What a panel needs before it shows pictures and reports keys: the client's own start (software
/// mode for a MasterHub keypad or dial, the start commands for the Streonor family). Kept the same
/// as `panel_device.rs` on purpose, for this is to measure what the client does.
fn start(dev: &hidapi::HidDevice, module: Module) -> Result<(), String> {
    if let Some(cmd) = module.software_mode() {
        let mut set = [0u8; 32];
        set[..cmd.len()].copy_from_slice(cmd);
        for _ in 0..5 {
            let sent = dev.send_feature_report(&set).is_ok();
            let mut back = [0u8; 32];
            back[0] = 0x03;
            let read = dev.get_feature_report(&mut back).map(|n| back[..n].to_vec()).unwrap_or_default();
            if sent && masterhub::software_mode_confirmed(&read) {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        return Err("software mode not confirmed".into());
    }
    if matches!(module, Module::StreonorS6 | Module::N4Pro) {
        for r in streonor::start(sdr_remote_logic::panel_output::STREONOR_BRIGHTNESS) {
            dev.write(&r).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// The reports of one picture for this screen.
fn reports(module: Module, screen: u8, jpeg: &[u8]) -> Vec<Vec<u8>> {
    match module {
        Module::StreonorS6 => streonor::image_reports(screen, jpeg),
        Module::N4Pro => n4pro::image_reports(screen, jpeg),
        _ => masterhub::image_reports(module, screen, jpeg),
    }
}

/// The inputs in a report, as the client reads them.
fn decode(module: Module, mh: &mut Option<masterhub::Decoder>, touch: &mut n4pro::Touch, report: &[u8]) -> Vec<(String, InputValue)> {
    match module {
        Module::StreonorS6 => streonor::decode(report),
        Module::N4Pro => n4pro::decode(touch, report),
        _ => mh.get_or_insert_with(|| masterhub::Decoder::new(module)).decode(report),
    }
    .unwrap_or_default()
}

/// A made-up spectrum at time `t` (seconds): a noise floor and four signals, one drifting slowly
/// through the passband in the middle, one coming and going. Levels 0..=255, `COLUMNS` of them.
fn spectrum(t: f32, seed: &mut u32) -> Vec<u8> {
    let mut noise = || {
        *seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (*seed >> 16) as f32 / 65_536.0
    };
    let signals = [
        (400.0 + (t * 0.7).sin() * 30.0, 170.0, 5.0),
        (150.0, 120.0, 3.0),
        (610.0, if (t as u32) % 4 < 2 { 200.0 } else { 0.0 }, 3.0),
        (690.0, 90.0, 12.0),
    ];
    (0..COLUMNS)
        .map(|x| {
            let x = x as f32;
            let v = signals.iter().fold(45.0 + 25.0 * noise(), |v, (c, h, w)| v + h * (-((x - c) * (x - c)) / (2.0 * w * w)).exp());
            v.min(255.0) as u8
        })
        .collect()
}

/// A made-up S reading at time `t`: between S3 and S9+30, with a held peak.
fn s_meter(t: f32, peak: &mut (f32, Instant)) -> BarMeter {
    let dbm = -100.0 + 50.0 * (0.5 + 0.5 * (t * 0.9).sin()) + 8.0 * (t * 5.3).sin();
    if dbm >= peak.0 || peak.1.elapsed() > Duration::from_secs(2) {
        *peak = (dbm, Instant::now());
    }
    let marks = scale::ticks()
        .iter()
        .map(|t| Mark { share: t.share, label: t.label.to_string(), below: t.over_s9, colour: if t.over_s9 { [255, 90, 90] } else { [230, 230, 230] } })
        .collect();
    BarMeter {
        title: "RX1".into(),
        text: sdr_remote_core::s_meter::text(dbm),
        text_colour: [255, 255, 255],
        share: scale::share_of_dbm(dbm),
        peak: Some(scale::share_of_dbm(peak.0)),
        fill: BarFill::GreenRed { red_from: scale::S9_SHARE },
        marks,
    }
}

/// Prints a line and writes it to the log, when there is one.
fn say(log: &mut Option<std::fs::File>, line: &str) {
    println!("{line}");
    if let Some(f) = log {
        let _ = writeln!(f, "{line}");
    }
}

/// The statistics of one second.
#[derive(Default)]
struct Second {
    sent: u32,
    failed: u32,
    bytes: usize,
    draw: Vec<Duration>,
    write: Vec<Duration>,
    unread: Duration,
    inputs: u32,
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

fn avg_max(v: &[Duration]) -> (f64, f64) {
    if v.is_empty() {
        return (0.0, 0.0);
    }
    (v.iter().map(|d| ms(*d)).sum::<f64>() / v.len() as f64, v.iter().map(|d| ms(*d)).fold(0.0, f64::max))
}

fn main() {
    let a = match args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("panel-bench: {e}");
            std::process::exit(2);
        }
    };
    let (module, screen, number) = match target(&a) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("panel-bench: {e}");
            std::process::exit(2);
        }
    };
    if client_runs() {
        eprintln!("panel-bench: ThetisLink-Client runs; close it first, both would write to the panel");
        std::process::exit(2);
    }
    let mut log = a.log.as_ref().and_then(|p| std::fs::File::create(p).ok());
    let Some(font) = sdr_remote_logic::panel_device::screen_font() else {
        eprintln!("panel-bench: no font");
        std::process::exit(1);
    };
    let api = match hidapi::HidApi::new() {
        Ok(api) => api,
        Err(e) => {
            eprintln!("panel-bench: HID not available: {e}");
            std::process::exit(1);
        }
    };
    let (dev, serial) = match open(&api, module, a.serial.as_deref()) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("panel-bench: {e}");
            std::process::exit(1);
        }
    };
    if let Err(e) = start(&dev, module) {
        say(&mut log, &format!("start: {e}; going on"));
    }
    let (w, h) = screen.size();
    say(
        &mut log,
        &format!(
            "panel-bench: {} {serial}, screen {} ({w}x{h}), {} at {} pictures/s for {} s, scale {}, quality {}",
            module.name(),
            if a.screen.is_empty() { "strip" } else { &a.screen },
            VIEWS[a.view],
            a.fps,
            a.seconds,
            a.scale,
            a.quality
        ),
    );
    let palette: Arc<Vec<[u8; 3]>> = Arc::new((0..=255u8).map(|i| sdr_remote_core::spectrum_colour::level_colour(f32::from(i) / 255.0).into()).collect());
    let every = Duration::from_secs_f32(1.0 / a.fps);
    let began = Instant::now();
    let (mut view, mut number_sent, mut seed) = (a.view, 0u64, 12_345u32);
    let mut rows: VecDeque<Vec<u8>> = VecDeque::new();
    let mut peak = (-200.0, Instant::now());
    let (mut mh, mut touch) = (None, n4pro::Touch::default());
    let mut buf = [0u8; 1024];
    let (mut second, mut second_at, mut alive_at, mut read_at) = (Second::default(), Instant::now(), Instant::now(), Instant::now());
    let mut next = Instant::now();
    let mut total = Second::default();
    while began.elapsed() < Duration::from_secs(a.seconds) {
        // Read until the next picture is due: inputs are read as in the client, between pictures.
        loop {
            let wait = next.saturating_duration_since(Instant::now());
            second.unread = second.unread.max(read_at.elapsed());
            let got = dev.read_timeout(&mut buf, wait.as_millis().min(30) as i32);
            read_at = Instant::now();
            match got {
                Ok(n) if n > 0 => {
                    for (control, value) in decode(module, &mut mh, &mut touch, &buf[..n]) {
                        second.inputs += 1;
                        let at = began.elapsed().as_secs_f32();
                        say(&mut log, &format!("{at:7.2} s input {control} {value:?}"));
                        if matches!(value, InputValue::Press(true)) || control.starts_with("strip") {
                            view = (view + 1) % VIEWS.len();
                            say(&mut log, &format!("{at:7.2} s view {}", VIEWS[view]));
                        }
                    }
                }
                Ok(_) => {}
                Err(e) => {
                    say(&mut log, &format!("panel gone: {e}"));
                    return;
                }
            }
            if Instant::now() >= next {
                break;
            }
        }
        next += every;
        if Instant::now() > next {
            // Behind: the next one goes as soon as this one is out, not a burst to catch up.
            next = Instant::now();
        }
        if matches!(module, Module::StreonorS6 | Module::N4Pro) && alive_at.elapsed() >= streonor::HEARTBEAT_EVERY {
            if let Err(e) = dev.write(&streonor::heartbeat()) {
                say(&mut log, &format!("heartbeat failed: {e}"));
            }
            alive_at = Instant::now();
        }
        let t = began.elapsed().as_secs_f32();
        let line = spectrum(t, &mut seed);
        rows.push_front(line.clone());
        rows.truncate(h as usize);
        let kind = match VIEWS[view] {
            "smeter" => ViewKind::Meter(s_meter(t, &mut peak)),
            "analog" => ViewKind::Analog(s_meter(t, &mut peak)),
            "spectrum" => ViewKind::Spectrum(line),
            "waterfall" => ViewKind::Waterfall(Arc::new(rows.iter().map(|r| r.iter().copied().map(Some).collect()).collect())),
            _ => ViewKind::Both(line, Arc::new(rows.iter().take(h as usize / 2).map(|r| r.iter().copied().map(Some).collect()).collect())),
        };
        let v = MeterView { title: "RX1".into(), kind, band: Some((0.47, 0.53)), palette: palette.clone(), fill: 0.15, note: None, grid: None };
        number_sent += 1;
        let drawn = Instant::now();
        let jpeg = meter_view_jpeg(&font, screen, &v, a.scale, a.quality, Some(&number_sent.to_string()));
        second.draw.push(drawn.elapsed());
        let written = Instant::now();
        let failed = reports(module, number, &jpeg).iter().find_map(|r| dev.write(r).err());
        second.write.push(written.elapsed());
        match failed {
            None => {
                second.sent += 1;
                second.bytes += jpeg.len();
            }
            Some(e) => {
                second.failed += 1;
                say(&mut log, &format!("{t:7.2} s picture {number_sent} failed: {e}"));
            }
        }
        if second_at.elapsed() >= Duration::from_secs(1) {
            let ((da, dm), (wa, wm)) = (avg_max(&second.draw), avg_max(&second.write));
            say(
                &mut log,
                &format!(
                    "{:5.0} s {:9} {:2} sent ({:4.1}/s), draw {da:5.1}/{dm:5.1} ms, write {wa:6.1}/{wm:6.1} ms, {:5.1} kB each, {} failed, inputs unread at most {:.0} ms, {} inputs",
                    began.elapsed().as_secs_f32(),
                    VIEWS[view],
                    second.sent,
                    second.sent as f32 / second_at.elapsed().as_secs_f32(),
                    if second.sent > 0 { second.bytes as f32 / second.sent as f32 / 1024.0 } else { 0.0 },
                    second.failed,
                    ms(second.unread),
                    second.inputs
                ),
            );
            total.sent += second.sent;
            total.failed += second.failed;
            total.bytes += second.bytes;
            total.draw.extend(second.draw.drain(..));
            total.write.extend(second.write.drain(..));
            total.unread = total.unread.max(second.unread);
            total.inputs += second.inputs;
            (second, second_at) = (Second::default(), Instant::now());
        }
    }
    let ((da, dm), (wa, wm)) = (avg_max(&total.draw), avg_max(&total.write));
    say(
        &mut log,
        &format!(
            "total: {} sent in {:.0} s ({:.1}/s), draw {da:.1}/{dm:.1} ms, write {wa:.1}/{wm:.1} ms (average/longest), {:.1} kB each, {} failed, inputs unread at most {:.0} ms, {} inputs",
            total.sent,
            began.elapsed().as_secs_f32(),
            total.sent as f32 / began.elapsed().as_secs_f32(),
            if total.sent > 0 { total.bytes as f32 / total.sent as f32 / 1024.0 } else { 0.0 },
            total.failed,
            ms(total.unread),
            total.inputs
        ),
    );
    // The strip is taken away again, as the client does when it shows nothing there; a key keeps
    // the last picture until the client draws it again.
    if screen == (ViewScreen::Strip { beside: 0 }) {
        for r in n4pro::image_reports(n4pro::STRIP_SCREEN, &[]) {
            let _ = dev.write(&r);
        }
    }
}
