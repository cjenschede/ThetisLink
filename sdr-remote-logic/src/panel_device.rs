// SPDX-License-Identifier: GPL-2.0-or-later
//! The control surfaces' modules once a front-end has found and opened them (the MasterHub, the
//! Streonor S6 Mini and the N4 Pro): put them in software mode, read them, hand every input to the
//! front-end at once, and put on them what the panels are to show (pictures on the screens, LED
//! colours), with up to which output that is on each module (`ShownMark`). How a module is found and
//! opened is the front-end's (hidapi on the desktop); what goes over the link is the same
//! everywhere, through `PanelLink`.
//!
//! Each open module gets a thread that reads it and writes to it. A module thread that loses its
//! module says so and ends, and the module is opened again when it comes back. What the bytes mean
//! is in `sdr_remote_surface::masterhub` and `sdr_remote_surface::streonor`; this file only moves
//! them. A Streonor panel is handled as one module, opened on its vendor collection, and kept awake
//! with its heartbeat.
//!
//! Reading comes first: a module thread writes at most one picture per pass and then reads
//! again, and stops writing for the pass at the first write that fails. A PTT key on a
//! module with screens is read between pictures, not after all of them.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use log::{info, warn};
use sdr_remote_surface::masterhub::{self, Module};
use sdr_remote_surface::render::{self as surface_render, ScreenContent};
use sdr_remote_surface::{n4pro, streonor};

use crate::panel_frame::PanelEvent as SurfaceEvent;
use crate::panel_output::{PanelOutput as SurfaceOutput, STREONOR_BRIGHTNESS};

/// The link to one open module, as its front-end opened it: reports in and out, and the feature
/// reports of a MasterHub module. Every error is said as text.
pub trait PanelLink: Send + 'static {
    /// One input report into `buf`, waiting at most `ms` milliseconds; 0 when none came.
    fn read_timeout(&self, buf: &mut [u8], ms: i32) -> Result<usize, String>;
    /// One output report; the bytes written.
    fn write(&self, report: &[u8]) -> Result<usize, String>;
    fn send_feature_report(&self, report: &[u8]) -> Result<(), String>;
    /// A feature report into `buf`, its first byte the report number; the bytes read.
    fn get_feature_report(&self, buf: &mut [u8]) -> Result<usize, String>;
}

/// The bytes of the font for the screens: the monospace face egui ships (Hack). The desktop's
/// test `the_screens_have_egui_s_font` holds them to the face egui draws with.
pub const SCREEN_FONT: &[u8] = epaint_default_fonts::HACK_REGULAR;

/// The font for the screens (`SCREEN_FONT`), the same on every front-end.
pub fn screen_font() -> Option<ab_glyph::FontVec> {
    ab_glyph::FontVec::try_from_vec(SCREEN_FONT.to_vec()).ok()
}

/// What wakes the front-end the moment an input or a module's coming or going arrives.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// Open modules by serial: the flag that stops the module thread, the path it was opened
/// on, where the UI's output for it goes (each with its number, `PanelDevices::send`), and up
/// to which number what it was sent is on the module (`ShownMark`).
struct Open {
    gone: Arc<AtomicBool>,
    path: String,
    out: mpsc::Sender<(u64, SurfaceOutput)>,
    shown: Arc<AtomicU64>,
}

type OpenModules = Arc<Mutex<HashMap<String, Open>>>;

/// Up to which number each open module but `but` has what it was sent on it.
fn marks_but(open: &OpenModules, but: &str) -> Vec<(String, u64)> {
    let Ok(o) = open.lock() else { return Vec::new() };
    o.iter().filter(|(s, _)| *s != but).map(|(s, m)| (s.clone(), m.shown.load(Ordering::SeqCst))).collect()
}

/// The open modules of a front-end and what goes to them: one per front-end, cloned into its search.
#[derive(Clone)]
pub struct PanelDevices {
    tx: mpsc::Sender<SurfaceEvent>,
    wake: Wake,
    stop: Arc<AtomicBool>,
    open: OpenModules,
    /// The number of the last output sent to any module: they count up over all modules, also
    /// over one that goes and comes again.
    issued: Arc<AtomicU64>,
    /// Test modules that have everything on them the moment it is sent (`open_written_for_test`).
    #[cfg(any(test, feature = "testing"))]
    written_at_once: Arc<Mutex<HashSet<String>>>,
}

/// Software mode is tried this often before a module is given up on until it is put back.
const SOFTWARE_MODE_TRIES: u32 = 5;
/// A module thread wakes this often to write what the UI sent and to see whether it stops.
/// An input report wakes it at once; this is only the latest an output waits.
const READ_TIMEOUT_MS: i32 = 30;
/// The least time between two pictures on one screen: a meter that changes every frame
/// does not fill the USB link (a dial picture is about 35 reports).
const SCREEN_EVERY: Duration = Duration::from_millis(150);
/// How often a module thread says how many pictures it sent.
const COUNT_EVERY: Duration = Duration::from_secs(60);
/// After a failed write, how long a module thread writes nothing and only reads. A module
/// that takes no output costs up to a second per write (hidapi's wait); without this pause
/// every retry would hold up the reading of its keys, the PTT among them, by that second.
const WRITE_PAUSE: Duration = Duration::from_secs(2);
/// The pause after a single write that failed at once: that held nothing up, and the screens need
/// not stand still for it. A second one in a row gets the whole pause.
const WRITE_RETRY: Duration = Duration::from_millis(200);
/// A write that took this long before it failed held up the reading.
const WRITE_SLOW: Duration = Duration::from_millis(100);

/// What of a module's output waits to be on it: a screen whose picture is not written yet, or
/// its LED colours.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum OnModule {
    Screen(u8),
    Leds,
}

/// Up to which number what a module thread took is on the module: every output up to it is
/// written, or followed by a newer one of the same screen or LEDs that is. What does not show (a
/// brightness, a vibration) is there once taken. The front-end waits on it before a press does
/// what a screen shows only once it shows it (`panel_shown`).
#[derive(Debug, Default)]
struct ShownMark {
    /// The number of the last output taken.
    taken: u64,
    /// Per screen or the LEDs that wait: the number of the first output of it not written yet.
    waiting: HashMap<OnModule, u64>,
}

impl From<u64> for ShownMark {
    /// A thread that starts: what was sent before it, up to `number`, waits on nothing of it.
    fn from(number: u64) -> Self {
        ShownMark { taken: number, waiting: HashMap::new() }
    }
}

impl ShownMark {
    /// Output `number` taken: of `what`, waiting to be written; of nothing that shows, there.
    fn took(&mut self, number: u64, what: Option<OnModule>) {
        self.taken = self.taken.max(number);
        if let Some(what) = what {
            self.waiting.entry(what).or_insert(number);
        }
    }

    /// A picture taken for `screen`: one the screen already shows (`there`) waits on nothing.
    fn took_screen(&mut self, number: u64, screen: u8, there: bool) {
        self.took(number, Some(OnModule::Screen(screen)));
        if there {
            self.there(OnModule::Screen(screen));
        }
    }

    /// The latest of `what` is written.
    fn there(&mut self, what: OnModule) {
        self.waiting.remove(&what);
    }

    /// Up to which number everything is on the module.
    fn mark(&self) -> u64 {
        self.waiting.values().min().map_or(self.taken, |first| first - 1)
    }
}

/// The screen to write now: of those whose picture changed and that may have another already
/// (`SCREEN_EVERY`), the one that waited longest.
fn due_screen(wanted: &HashMap<u8, ScreenContent>, sent: &HashMap<u8, (ScreenContent, Instant)>) -> Option<u8> {
    wanted
        .iter()
        .filter(|(s, c)| match sent.get(s) {
            Some((last, at)) => last != *c && at.elapsed() >= SCREEN_EVERY,
            None => true,
        })
        .map(|(s, _)| *s)
        .min_by_key(|s| (sent.get(s).map(|(_, at)| *at), *s))
}

/// How long a module thread waits for an input: not at all while a picture can go out, so a whole
/// layer of keys follows picture after picture, with one look at the inputs in between.
fn read_wait_ms(picture_due: bool, paused: bool) -> i32 {
    if picture_due && !paused {
        0
    } else {
        READ_TIMEOUT_MS
    }
}

/// The most pictures written right after each other since the last minute line, and how long they
/// took: how fast a whole layer shows.
#[derive(Default)]
struct Batch {
    from: Option<Instant>,
    pictures: u32,
    most: (u32, Duration),
}

impl Batch {
    /// A picture went out whose writing began at `started`; `more` can go out at once.
    fn wrote(&mut self, started: Instant, more: bool) {
        let from = *self.from.get_or_insert(started);
        self.pictures += 1;
        if self.pictures > self.most.0 {
            self.most = (self.pictures, from.elapsed());
        }
        if !more {
            (self.from, self.pictures) = (None, 0);
        }
    }

    /// A picture did not go out: what follows comes after a pause.
    fn broken(&mut self) {
        (self.from, self.pictures) = (None, 0);
    }

    fn line(&mut self) -> String {
        let (pictures, took) = std::mem::take(&mut self.most);
        format!("most at once {pictures} in {} ms", took.as_millis())
    }
}

/// What a module thread keeps of its failed writes: when it may write again, how many there were
/// since the last minute line, and that it was said (once, until a write works).
#[derive(Default)]
struct FailedWrites {
    in_a_row: u32,
    count: u32,
    paused_until: Option<Instant>,
}

impl FailedWrites {
    fn paused(&self) -> bool {
        self.paused_until.is_some_and(|t| Instant::now() < t)
    }

    /// A write failed with `why` after `took`; the line to say, for the first one in a row.
    fn failed(&mut self, why: &str, took: Duration) -> Option<String> {
        let pause = if self.in_a_row == 0 && took < WRITE_SLOW { WRITE_RETRY } else { WRITE_PAUSE };
        self.in_a_row += 1;
        self.count += 1;
        self.paused_until = Some(Instant::now() + pause);
        (self.in_a_row == 1).then(|| {
            format!(
                "a write failed after {} ms ({why}); no output for {} ms, {} s if the next fails too, reading goes on (said once until a write works)",
                took.as_millis(),
                pause.as_millis(),
                WRITE_PAUSE.as_secs()
            )
        })
    }

    fn worked(&mut self) {
        self.in_a_row = 0;
    }
}


impl PanelDevices {
    /// The devices of a front-end, and where what their threads report comes out.
    pub fn new(wake: Wake) -> (Self, mpsc::Receiver<SurfaceEvent>) {
        let (tx, rx) = mpsc::channel();
        let devices = PanelDevices {
            tx,
            wake,
            stop: Arc::default(),
            open: Arc::new(Mutex::new(HashMap::new())),
            issued: Arc::new(AtomicU64::new(0)),
            #[cfg(any(test, feature = "testing"))]
            written_at_once: Arc::default(),
        };
        (devices, rx)
    }

    /// Every module thread stops, and a search that asks `stopping`.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    pub fn stopping(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    /// Whether a module is open (its thread runs).
    pub fn is_open(&self, serial: &str) -> bool {
        self.open.lock().map(|o| o.contains_key(serial)).unwrap_or(true)
    }

    /// Whether a panel the last search found (by serial, with its paths) is not open.
    pub fn one_is_missing(&self, present: &HashMap<String, HashSet<String>>) -> bool {
        self.open.lock().is_ok_and(|o| one_is_not_open(present, &o))
    }

    /// A module that left the list a search found (by serial, with its paths) is stopped: its
    /// reader may not see a read failure (an idle read only times out), and what it holds has to
    /// be released. A module back under another path within one round was put back: the open
    /// handle is the old one.
    pub fn stop_the_ones_away(&self, present: &HashMap<String, HashSet<String>>) {
        if let Ok(o) = self.open.lock() {
            for (serial, m) in o.iter() {
                let why = match present.get(serial) {
                    None => Some("left the device list"),
                    Some(paths) if !paths.contains(&m.path) => Some("came back under another path"),
                    Some(_) => None,
                };
                if let Some(why) = why {
                    if !m.gone.swap(true, Ordering::Relaxed) {
                        info!("Surface: panel {serial} {why}");
                    }
                }
            }
        }
    }

    /// A module the front-end found and opened, on `path`: in software mode where it needs it,
    /// open, said to the front-end, and read and written by a thread of its own from now on, with
    /// `font` for its screens (none: they stay as they are).
    pub fn start(&self, serial: String, module: Module, path: String, link: impl PanelLink, font: Option<Arc<ab_glyph::FontVec>>) {
        let software_ok = software_mode(&link, module, &serial);
        let gone = Arc::new(AtomicBool::new(false));
        let (out_tx, out_rx) = mpsc::channel();
        // Nothing sent before this module was opened waits to be shown on it: read under the
        // lock `send` counts under, so nothing comes in between.
        let shown = Arc::new(AtomicU64::new(0));
        if let Ok(mut o) = self.open.lock() {
            shown.store(self.issued.load(Ordering::SeqCst), Ordering::SeqCst);
            o.insert(serial.clone(), Open { gone: Arc::clone(&gone), path, out: out_tx, shown: Arc::clone(&shown) });
        }
        let _ = self.tx.send(SurfaceEvent::Appeared { serial: serial.clone(), module, software_ok });
        (self.wake)();
        let thread = ModuleThread {
            dev: link,
            module,
            serial,
            gone,
            out_rx,
            shown,
            font,
            tx: self.tx.clone(),
            wake: Arc::clone(&self.wake),
            stop: Arc::clone(&self.stop),
            open: Arc::clone(&self.open),
        };
        let name = thread.serial.clone();
        let spawned = std::thread::Builder::new()
            .name(format!("surface-{name}"))
            .spawn(move || thread.run());
        if let Err(e) = spawned {
            warn!("Surface: could not start a reader: {e}");
            // It went with the thread that did not start: not open, so it is tried again.
            let _ = self.tx.send(SurfaceEvent::Gone { serial: name.clone() });
            if let Ok(mut o) = self.open.lock() {
                o.remove(&name);
            }
        }
    }

    /// An open module without a device: what it is sent comes out here, and nothing of it is
    /// on the module until the test says so (`set_shown_for_test`).
    #[cfg(any(test, feature = "testing"))]
    pub fn open_for_test(&self, serial: &str) -> mpsc::Receiver<(u64, SurfaceOutput)> {
        self.written_at_once.lock().unwrap().remove(serial);
        let (out, rx) = mpsc::channel();
        let mut o = self.open.lock().unwrap();
        let shown = Arc::new(AtomicU64::new(self.issued.load(Ordering::SeqCst)));
        o.insert(serial.to_string(), Open { gone: Arc::default(), path: String::new(), out, shown });
        rx
    }

    /// A test module, when it is not open, opened as one that has everything on it the moment it is
    /// sent, as if written at once; what it is sent goes nowhere.
    #[cfg(any(test, feature = "testing"))]
    pub fn open_written_for_test(&self, serial: &str) {
        if !self.is_open(serial) {
            drop(self.open_for_test(serial));
            self.written_at_once.lock().unwrap().insert(serial.to_string());
        }
    }

    /// What a test module has on it: what was sent up to `number`.
    #[cfg(any(test, feature = "testing"))]
    pub fn set_shown_for_test(&self, serial: &str, number: u64) {
        if let Some(m) = self.open.lock().unwrap().get(serial) {
            m.shown.store(number, Ordering::SeqCst);
        }
    }

    /// Sends output to a module, dropped when the module is not open; its number, which counts up
    /// over every output to every module.
    pub fn send(&self, serial: &str, output: SurfaceOutput) -> u64 {
        let Ok(o) = self.open.lock() else { return 0 };
        let number = self.issued.fetch_add(1, Ordering::SeqCst) + 1;
        if let Some(m) = o.get(serial) {
            let _ = m.out.send((number, output));
            #[cfg(any(test, feature = "testing"))]
            if self.written_at_once.lock().is_ok_and(|w| w.contains(serial)) {
                m.shown.store(number, Ordering::SeqCst);
            }
        }
        number
    }

    /// Up to which number what was sent to a module is on it, written or followed by something
    /// newer that is (`ShownMark`); for a module that is not open nothing (0): what it shows is
    /// not known.
    pub fn shown(&self, serial: &str) -> u64 {
        self.open.lock().ok().and_then(|o| o.get(serial).map(|m| m.shown.load(Ordering::SeqCst))).unwrap_or(0)
    }

    /// `shown` of every open module but `but`: what an input of `but` read now carries of the others
    /// (`SurfaceEvent::Input`).
    pub fn others(&self, but: &str) -> Vec<(String, u64)> {
        marks_but(&self.open, but)
    }
}


/// So many writes in a row a base does not take before it is looked for again.
const BASE_GIVES_UP: u32 = 3;

/// What the base's ring is to become and what it is.
#[derive(Default)]
struct RingWish {
    /// The last brightness asked for, until it is written.
    wanted: Option<u8>,
    /// Its colours run, so for another brightness only that is written and they go on where they are.
    lit: bool,
    /// A write to this base worked once.
    worked: bool,
}

/// Writes what is asked for to the ring of base `serial` until it is `stopped`, which is looked at
/// after the waiting so nothing goes to a base that left meanwhile, or until it is given up.
fn run_ring(out_rx: &mpsc::Receiver<(u64, SurfaceOutput)>, serial: &str, stopped: impl Fn() -> bool, mut write: impl FnMut(&[Vec<u8>]) -> Option<String>) {
    let mut ring = RingWish::default();
    let mut failures = FailedWrites::default();
    loop {
        if let Ok((_, o)) = out_rx.recv_timeout(Duration::from_millis(READ_TIMEOUT_MS as u64)) {
            ring.ask(o);
            out_rx.try_iter().for_each(|(_, o)| ring.ask(o));
        }
        if stopped() || write_ring(&mut ring, &mut failures, serial, &mut write) {
            return;
        }
    }
}

/// The wish written, if there is one and no pause after a failed write; whether the base is given up.
fn write_ring(ring: &mut RingWish, failures: &mut FailedWrites, serial: &str, write: &mut impl FnMut(&[Vec<u8>]) -> Option<String>) -> bool {
    let Some(percent) = ring.wanted.filter(|_| !failures.paused()) else { return false };
    let started = Instant::now();
    let Some(why) = write(&ring.reports(percent)) else {
        failures.worked();
        if ring.wrote(percent) {
            info!("Surface: MasterHub base {serial} ring at {percent} %");
        }
        return false;
    };
    if let Some(line) = failures.failed(&why, started.elapsed()) {
        info!("Surface: MasterHub base {serial} {line}");
    }
    ring.failed(failures.in_a_row)
}

impl RingWish {
    fn ask(&mut self, o: SurfaceOutput) {
        if let SurfaceOutput::Ring(percent) = o {
            self.wanted = Some(percent);
        }
    }

    fn reports(&self, percent: u8) -> Vec<Vec<u8>> {
        masterhub::ring(percent).split_off(usize::from(self.lit && percent > 0))
    }

    /// The write of `percent` worked; whether it is the first that did.
    fn wrote(&mut self, percent: u8) -> bool {
        (self.wanted, self.lit) = (None, percent > 0);
        !std::mem::replace(&mut self.worked, true)
    }

    /// A write failed: what the ring is now is not known, and the wish stays. Whether the base is
    /// given up after so many in a row: one that took something before was put back in between. One
    /// that never did is only tried again, for looking for it searches the bus.
    fn failed(&mut self, in_a_row: u32) -> bool {
        self.lit = false;
        self.worked && in_a_row >= BASE_GIVES_UP
    }
}

/// Whether a panel the last search found is not open: one that did not open, or that was open and
/// whose thread ended by itself.
fn one_is_not_open<T>(present: &HashMap<String, HashSet<String>>, open: &HashMap<String, T>) -> bool {
    present.keys().any(|serial| !open.contains_key(serial))
}

/// Software mode for the modules that need it, tried until the read-back confirms it.
/// Returns whether the module is now in software mode (true for modules without one).
fn software_mode(dev: &impl PanelLink, module: Module, serial: &str) -> bool {
    let Some(cmd) = module.software_mode() else { return true };
    let mut set = [0u8; 32];
    set[..cmd.len()].copy_from_slice(cmd);
    for attempt in 1..=SOFTWARE_MODE_TRIES {
        let sent = dev.send_feature_report(&set).is_ok();
        let mut back = [0u8; 32];
        back[0] = 0x03;
        let read = dev.get_feature_report(&mut back).map(|n| back[..n].to_vec()).unwrap_or_default();
        if sent && masterhub::software_mode_confirmed(&read) {
            info!("Surface: MasterHub {serial} software mode ok after {attempt} tries");
            return true;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    warn!("Surface: MasterHub {serial} software mode failed after {SOFTWARE_MODE_TRIES} tries; its keys stay silent until it is put back");
    false
}

/// The brightness of an N4 Pro's rings while any has a colour: how bright each is, is in its colour
/// (`n4pro::ring_colours`).
const RINGS_LIT: u8 = 100;

/// A setting a panel of the family was asked for and took.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Setting {
    Brightness(u8),
    Vibration(bool),
    RingBrightness(u8),
    Rings([[u8; 3]; n4pro::RINGS]),
}

/// The settings a panel of the family was asked for and has not taken yet, the latest of each.
#[derive(Debug, Default)]
struct Settings {
    brightness: Option<u8>,
    vibration: Option<bool>,
    ring_brightness: Option<u8>,
    rings: Option<[[u8; 3]; n4pro::RINGS]>,
    /// Whether the rings were last asked for with a colour on any of them (`take`).
    rings_lit: Option<bool>,
}

impl Settings {
    /// What a new thread of a panel sends first: on one with rings their brightness, once, at 100,
    /// for how bright each is, is in its colour (`n4pro::ring_colours`).
    fn at_start(rings: bool) -> Self {
        Settings { ring_brightness: rings.then_some(RINGS_LIT), ..Settings::default() }
    }

    /// Takes what the front-end asked of a panel of the family: a setting it has is kept as the
    /// latest of its kind (the vibration only on a panel that vibrates, the LEDs only on one with
    /// rings, as their colours); a picture is handed back for the screen it belongs to. Rings that
    /// are all black are put out with their brightness at 0, for with all four black the panel
    /// shows a glow of its own; with a colour on any, at 100 again. Only when that changes.
    fn take(&mut self, o: SurfaceOutput, vibrates: bool, rings: bool) -> Option<(u8, ScreenContent)> {
        match o {
            SurfaceOutput::Screen { screen, content } => return Some((screen, content)),
            SurfaceOutput::Brightness(percent) => self.brightness = Some(percent),
            SurfaceOutput::Vibration(on) if vibrates => self.vibration = Some(on),
            SurfaceOutput::Leds(leds) if rings => {
                let colours = n4pro::ring_colours(&leds);
                let lit = colours.iter().any(|c| *c != [0, 0, 0]);
                if self.rings_lit != Some(lit) {
                    self.rings_lit = Some(lit);
                    self.ring_brightness = Some(if lit { RINGS_LIT } else { 0 });
                }
                self.rings = Some(colours);
            }
            SurfaceOutput::Leds(_) | SurfaceOutput::Ring(_) | SurfaceOutput::Vibration(_) => {}
        }
        None
    }

    /// Writes what waits, in order, up to the first that fails, each only while `halted` says no:
    /// asked again before each, so nothing goes out once the thread is to stop. What went, and why
    /// one failed; what did not go waits for the next pass. The rings' brightness going up goes
    /// after their colours and going out before them, so black rings are never bright: the panel's
    /// own glow would show for that moment.
    fn write(&mut self, halted: impl Fn() -> bool, mut write: impl FnMut(&[Vec<u8>]) -> Option<String>) -> (Vec<Setting>, Option<String>) {
        let mut went = Vec::new();
        let ring_brightness = self.ring_brightness.map(Setting::RingBrightness);
        let rings = self.rings.map(Setting::Rings);
        let (first, second) = if self.ring_brightness.is_some_and(|p| p > 0) { (rings, ring_brightness) } else { (ring_brightness, rings) };
        let waiting = [self.brightness.map(Setting::Brightness), self.vibration.map(Setting::Vibration), first, second];
        for setting in waiting.into_iter().flatten() {
            if halted() {
                break;
            }
            let report = match setting {
                Setting::Brightness(percent) => streonor::screen_brightness(percent),
                Setting::Vibration(on) => n4pro::vibration(on),
                Setting::RingBrightness(percent) => n4pro::ring_brightness(percent),
                Setting::Rings(colours) => n4pro::rings(colours),
            };
            if let Some(why) = write(&[report]) {
                return (went, Some(why));
            }
            match setting {
                Setting::Brightness(_) => self.brightness = None,
                Setting::Vibration(_) => self.vibration = None,
                Setting::RingBrightness(_) => self.ring_brightness = None,
                Setting::Rings(_) => self.rings = None,
            }
            went.push(setting);
        }
        (went, None)
    }
}

/// Writes the reports of a picture just drawn. Whether the thread is to stop is asked once more
/// first, for a stop can come while it was drawn: then nothing goes (`None`). After that every
/// report goes in order without asking again, up to the first that fails (why it did): a picture
/// once begun goes out whole, for one broken off would leave the panel in the middle of taking it.
/// That holds inside the thread; a process that ends does not wait for it.
fn write_picture(halted: impl Fn() -> bool, reports: &[Vec<u8>], mut write: impl FnMut(&[u8]) -> Result<(), String>) -> Option<Option<String>> {
    if halted() {
        return None;
    }
    Some(reports.iter().find_map(|r| write(r).err()))
}

/// What differs between the panels of the Streonor family: what a report means (with where a
/// finger is on a strip), a screen's picture and its number, and whether it takes the vibration
/// command (`Module::vibrates`) and has knob rings.
struct Family {
    decode: fn(&mut n4pro::Touch, &[u8]) -> Option<Vec<(String, sdr_remote_surface::InputValue)>>,
    image_reports: fn(u8, &[u8]) -> Vec<Vec<u8>>,
    rings: bool,
}

/// The family functions of `module`; none for a MasterHub module.
fn family(module: Module) -> Option<Family> {
    match module {
        Module::StreonorS6 => Some(Family {
            decode: |_, report| streonor::decode(report),
            image_reports: streonor::image_reports,
            rings: false,
        }),
        Module::N4Pro => Some(Family {
            decode: n4pro::decode,
            image_reports: n4pro::image_reports,
            rings: true,
        }),
        Module::Base | Module::Keypad | Module::Fader | Module::Knob | Module::Roller | Module::Dial => None,
    }
}

/// Whether a panel of `module` takes the vibration command (`Module::vibrates`).
pub fn vibrates(module: Module) -> bool {
    module.vibrates()
}

struct ModuleThread<L: PanelLink> {
    dev: L,
    module: Module,
    serial: String,
    gone: Arc<AtomicBool>,
    out_rx: mpsc::Receiver<(u64, SurfaceOutput)>,
    /// Up to which number what the thread took is on the module (`ShownMark`).
    shown: Arc<AtomicU64>,
    font: Option<Arc<ab_glyph::FontVec>>,
    tx: mpsc::Sender<SurfaceEvent>,
    wake: Wake,
    stop: Arc<AtomicBool>,
    open: OpenModules,
}

impl<L: PanelLink> ModuleThread<L> {
    fn run(self) {
        if family(self.module).is_some() {
            return self.run_streonor();
        }
        if self.module == Module::Base {
            return self.run_base();
        }
        let mut decoder = masterhub::Decoder::new(self.module);
        let mut buf = [0u8; 512];
        let mut unknown_said = false;
        // The latest picture asked for per screen, what was last sent in full, and when; the
        // LED colours not yet written in full. What failed stays wanted and goes again.
        let mut wanted: HashMap<u8, ScreenContent> = HashMap::new();
        let mut sent: HashMap<u8, (ScreenContent, Instant)> = HashMap::new();
        let mut leds: Option<Vec<([u8; 3], u8)>> = None;
        let (mut brightness, mut brightness_said) = (None::<u8>, false);
        let mut failures = FailedWrites::default();
        let mut batch = Batch::default();
        let mut mark = ShownMark::from(self.shown.load(Ordering::SeqCst));
        let (mut pictures, mut bytes, mut counted_at) = (0u32, 0usize, Instant::now());
        let mut longest_write = Duration::ZERO;
        let mut first_said = false;
        while !self.halted() {
            match self.dev.read_timeout(&mut buf, read_wait_ms(self.font.is_some() && due_screen(&wanted, &sent).is_some(), failures.paused())) {
                Ok(0) => {}
                Ok(n) => {
                    let decoded = decoder.decode(&buf[..n]);
                    // The first known report is said once, so the field log shows what a
                    // module reports when it is opened. It is handled as any other: for keys
                    // and faders it only sets the start (see the decoder), a turn is a step.
                    if decoded.is_some() && !first_said {
                        first_said = true;
                        let head: Vec<String> = buf[..n.min(24)].iter().map(|b| format!("{b:02x}")).collect();
                        info!("Surface: MasterHub {} first report: {}", self.serial, head.join(" "));
                    }
                    match decoded {
                        Some(inputs) if !inputs.is_empty() => {
                            for (control, value) in inputs {
                                let _ = self.tx.send(SurfaceEvent::Input { serial: self.serial.clone(), control, value, shown: mark.mark(), others: self.others() });
                            }
                            (self.wake)();
                        }
                        Some(_) => {}
                        None => {
                            if !unknown_said {
                                unknown_said = true;
                                let head: Vec<String> = buf[..n.min(8)].iter().map(|b| format!("{b:02x}")).collect();
                                info!("Surface: MasterHub {} sent a report not known here (said once): {}", self.serial, head.join(" "));
                            }
                        }
                    }
                }
                Err(e) => {
                    info!("Surface: MasterHub {} gone ({e})", self.serial);
                    break;
                }
            }
            // Output: LEDs, then at most one picture - the latest for its screen, the screen
            // that waited longest first, and not faster than SCREEN_EVERY - and back to reading.
            // A failed write ends the writing for a while (`FailedWrites`): a module that takes no more
            // output must not hold up reading it. What failed is written again after the pause.
            let started = Instant::now();
            while let Ok((number, o)) = self.out_rx.try_recv() {
                match o {
                    SurfaceOutput::Leds(colours) => {
                        leds = Some(colours);
                        mark.took(number, Some(OnModule::Leds));
                    }
                    SurfaceOutput::Brightness(percent) => {
                        brightness = Some(percent);
                        mark.took(number, None);
                    }
                    SurfaceOutput::Ring(_) | SurfaceOutput::Vibration(_) => mark.took(number, None),
                    SurfaceOutput::Screen { screen, content } => {
                        mark.took_screen(number, screen, self.unchanged(&sent, screen, &content));
                        wanted.insert(screen, content);
                    }
                }
            }
            let paused = failures.paused();
            let (mut write_failed, mut wrote) = (None::<String>, false);
            if !paused && !self.halted() {
                if let Some(colours) = &leds {
                    write_failed = self.write_all(&masterhub::led_reports(self.module, colours));
                    if write_failed.is_none() {
                        leds = None;
                        wrote = true;
                        mark.there(OnModule::Leds);
                    }
                }
                if let (Some(percent), None, false) = (brightness, &write_failed, self.halted()) {
                    match self.set_brightness(percent) {
                        Ok(answer) => {
                            (brightness, wrote) = (None, true);
                            if !std::mem::replace(&mut brightness_said, true) {
                                info!("Surface: MasterHub {} screens at {percent} % asked for, it answered {answer}", self.serial);
                            }
                        }
                        Err(why) => write_failed = Some(why),
                    }
                }
            }
            if let (Some(font), false, false, false) = (self.font.as_deref(), write_failed.is_some(), paused, self.halted()) {
                if let Some(content) = due_screen(&wanted, &sent).and_then(|screen| wanted.get(&screen).cloned().map(|c| (screen, c))) {
                    let (screen, content) = content;
                    let jpeg = surface_render::screen_jpeg(font, self.module, screen, &content);
                    // Nothing when the thread was to stop while it was drawn.
                    match self.write_picture(&masterhub::image_reports(self.module, screen, &jpeg)) {
                        Some(None) => {
                            wrote = true;
                            pictures += 1;
                            bytes += jpeg.len();
                            sent.insert(screen, (content, Instant::now()));
                            mark.there(OnModule::Screen(screen));
                            batch.wrote(started, due_screen(&wanted, &sent).is_some());
                        }
                        Some(failed) => write_failed = failed,
                        None => {}
                    }
                }
            }
            self.shown.store(mark.mark(), Ordering::SeqCst);
            if let Some(why) = write_failed {
                batch.broken();
                if let Some(line) = failures.failed(&why, started.elapsed()) {
                    info!("Surface: MasterHub {} {line}", self.serial);
                }
            } else if wrote {
                failures.worked();
            }
            longest_write = longest_write.max(started.elapsed());
            if counted_at.elapsed() >= COUNT_EVERY {
                let failed_writes = std::mem::take(&mut failures.count);
                if pictures > 0 || failed_writes > 0 {
                    info!(
                        "Surface: MasterHub {} {pictures} pictures, {bytes} bytes in the last minute; longest write pass {} ms; {}; {failed_writes} failed writes",
                        self.serial,
                        longest_write.as_millis(),
                        batch.line()
                    );
                }
                (pictures, bytes, counted_at, longest_write) = (0, 0, Instant::now(), Duration::ZERO);
            }
        }
        self.ended();
    }

    /// The thread stops with its module. Gone first, then out of the open list: the other way
    /// round, the search could open the module again in between, and its Appeared would come before
    /// this Gone.
    fn ended(&self) {
        let _ = self.tx.send(SurfaceEvent::Gone { serial: self.serial.clone() });
        (self.wake)();
        if let Ok(mut o) = self.open.lock() {
            o.remove(&self.serial);
        }
    }

    /// Whether the thread is to stop: the client closes, or the module went. Asked again before
    /// every write, not once a pass, so nothing goes out after it says so.
    fn halted(&self) -> bool {
        self.stop.load(Ordering::Relaxed) || self.gone.load(Ordering::Relaxed)
    }

    /// What the other open modules have on them now, for an input read now.
    fn others(&self) -> Vec<(String, u64)> {
        marks_but(&self.open, &self.serial)
    }

    /// The base: nothing to read, only the brightness of its ring, the last one asked for. That it
    /// went shows in the device list (`look_for_modules`); one that takes nothing
    /// any more is given up (`RingWish::failed`) and looked for again.
    fn run_base(self) {
        run_ring(&self.out_rx, &self.serial, || self.halted(), |reports| self.write_all(reports));
        self.ended();
    }

    /// Sets the brightness of the module's screens, as a feature report (`masterhub::screen_brightness`
    /// says why never otherwise), and reads the answer, without which the module does nothing: the
    /// first bytes of it, or why it could not be sent.
    fn set_brightness(&self, percent: u8) -> Result<String, String> {
        let Some(body) = masterhub::screen_brightness(self.module, percent) else { return Ok("none".to_string()) };
        let mut set = [0u8; 32];
        set[..body.len()].copy_from_slice(&body);
        self.dev.send_feature_report(&set).map_err(|e| e.to_string())?;
        let mut back = [0u8; 32];
        back[0] = 0x03;
        let n = self.dev.get_feature_report(&mut back).map_err(|e| e.to_string())?;
        Ok(format!("{:02x?} of {n} bytes", &back[..n.min(4)]))
    }

    /// Whether a picture for `screen` leaves the screen as it is: it shows that one already.
    /// Without a font nothing is drawn, so no picture is ever on the module (the front-end says so
    /// once), and a press whose meaning changed waits for good (`panel_shown::press_unseen`).
    fn unchanged(&self, sent: &HashMap<u8, (ScreenContent, Instant)>, screen: u8, content: &ScreenContent) -> bool {
        self.font.is_some() && sent.get(&screen).is_some_and(|(c, _)| c == content)
    }

    /// Writes one report whole: fewer bytes than the report fails, as an error does. A link may say
    /// more, as hidapi on Windows does for a report it fills up to the module's report length.
    fn write_whole(&self, report: &[u8]) -> Result<(), String> {
        match self.dev.write(report)? {
            n if n < report.len() => Err(format!("{n} of {} bytes written", report.len())),
            _ => Ok(()),
        }
    }

    /// Writes the reports in order up to the first that fails; why it did.
    fn write_all(&self, reports: &[Vec<u8>]) -> Option<String> {
        reports.iter().find_map(|r| self.write_whole(r).err())
    }

    /// Writes a picture once it is drawn (`write_picture`).
    fn write_picture(&self, reports: &[Vec<u8>]) -> Option<Option<String>> {
        write_picture(|| self.halted(), reports, |r| self.write_whole(r))
    }

    /// A Streonor S6 Mini or an N4 Pro: started with their own commands, kept awake with a
    /// heartbeat, read as the MasterHub modules are (reading first, at most one picture per pass,
    /// a pause after a failed write), their screen keys drawn at their size and turned for them.
    fn run_streonor(self) {
        let name = self.module.name();
        let vibrates = self.module.vibrates();
        let Some(Family { decode, image_reports, rings }) = family(self.module) else {
            warn!("Surface: {name} {} is not a panel of this family", self.serial);
            return self.ended();
        };
        let mut settings = Settings::at_start(rings);
        let mut touch = n4pro::Touch::default();
        let (mut zone_said, mut swipe_said, mut rings_said) = (false, false, false);
        for r in streonor::start(STREONOR_BRIGHTNESS) {
            if self.halted() {
                break;
            }
            if let Err(e) = self.dev.write(&r) {
                info!("Surface: {name} {} start command failed ({e})", self.serial);
            }
        }
        let mut alive_at = Instant::now();
        let mut buf = [0u8; 1024];
        let mut unknown_said = false;
        let mut first_said = false;
        let mut wanted: HashMap<u8, ScreenContent> = HashMap::new();
        let mut sent: HashMap<u8, (ScreenContent, Instant)> = HashMap::new();
        let mut brightness_said = false;
        let mut failures = FailedWrites::default();
        let mut batch = Batch::default();
        let mut mark = ShownMark::from(self.shown.load(Ordering::SeqCst));
        let (mut pictures, mut bytes, mut counted_at) = (0u32, 0usize, Instant::now());
        // The longest the inputs waited between two reads in the last minute: how late a key let
        // go can be seen while pictures go out.
        let (mut read_at, mut longest_unread) = (Instant::now(), Duration::ZERO);
        while !self.halted() {
            longest_unread = longest_unread.max(read_at.elapsed());
            let read = self.dev.read_timeout(&mut buf, read_wait_ms(self.font.is_some() && due_screen(&wanted, &sent).is_some(), failures.paused()));
            read_at = Instant::now();
            match read {
                Ok(0) => {}
                Ok(n) => match decode(&mut touch, &buf[..n]) {
                    Some(inputs) => {
                        if !first_said {
                            first_said = true;
                            let head: Vec<String> = buf[..n.min(16)].iter().map(|b| format!("{b:02x}")).collect();
                            info!("Surface: {name} {} first report: {}", self.serial, head.join(" "));
                        }
                        for (control, value) in inputs {
                            // The strip's first tap and first swipe, once each: which zone and which way.
                            let said = match control.as_str() {
                                "swipe" => Some(&mut swipe_said),
                                c if c.starts_with("strip") => Some(&mut zone_said),
                                _ => None,
                            };
                            if said.is_some_and(|said| !std::mem::replace(said, true)) {
                                info!("Surface: {name} {} strip: {control} {value:?} (said once)", self.serial);
                            }
                            let _ = self.tx.send(SurfaceEvent::Input { serial: self.serial.clone(), control, value, shown: mark.mark(), others: self.others() });
                        }
                        (self.wake)();
                    }
                    None => {
                        if !unknown_said {
                            unknown_said = true;
                            let head: Vec<String> = buf[..n.min(16)].iter().map(|b| format!("{b:02x}")).collect();
                            info!("Surface: {name} {} sent a report not known here (said once): {}", self.serial, head.join(" "));
                        }
                    }
                },
                Err(e) => {
                    info!("Surface: {name} {} gone ({e})", self.serial);
                    break;
                }
            }
            let started = Instant::now();
            while let Ok((number, o)) = self.out_rx.try_recv() {
                let leds = matches!(o, SurfaceOutput::Leds(_)) && rings;
                match settings.take(o, vibrates, rings) {
                    Some((screen, content)) => {
                        mark.took_screen(number, screen, self.unchanged(&sent, screen, &content));
                        wanted.insert(screen, content);
                    }
                    None => mark.took(number, leds.then_some(OnModule::Leds)),
                }
            }
            let paused = failures.paused();
            let (mut write_failed, mut wrote) = (None::<String>, false);
            // The heartbeat, also while pictures wait and after a failed write: without it the
            // panel falls back to its own picture and reports nothing, so a key held then would
            // never be let go. A heartbeat that does not go is taken as the panel gone: what it
            // holds is released, and the search opens and starts it again.
            if !self.halted() && alive_at.elapsed() >= streonor::HEARTBEAT_EVERY {
                if let Err(e) = self.dev.write(&streonor::heartbeat()) {
                    info!("Surface: {name} {} heartbeat failed, taken as gone ({e})", self.serial);
                    break;
                }
                alive_at = Instant::now();
            }
            if !paused {
                let (went, failed) = settings.write(|| self.halted(), |reports| self.write_all(reports));
                write_failed = failed;
                wrote = !went.is_empty();
                // The rings are as they were made once their colours and their brightness are
                // both written.
                if settings.rings.is_none() && settings.ring_brightness.is_none() {
                    mark.there(OnModule::Leds);
                }
                for setting in went {
                    match setting {
                        Setting::Brightness(percent) if !std::mem::replace(&mut brightness_said, true) => {
                            info!("Surface: {name} {} screens at {percent} % asked for", self.serial);
                        }
                        Setting::Brightness(_) => {}
                        Setting::Vibration(on) => info!("Surface: {name} {} vibration set to {}", self.serial, if on { "on" } else { "off" }),
                        Setting::Rings(colours) if !std::mem::replace(&mut rings_said, true) => {
                            info!("Surface: {name} {} rings set: {colours:?} (said once)", self.serial);
                        }
                        Setting::Rings(_) => {}
                        Setting::RingBrightness(percent) => info!("Surface: {name} {} rings at {percent} %", self.serial),
                    }
                }
            }
            if let (Some(font), false, false, false) = (self.font.as_deref(), write_failed.is_some(), paused, self.halted()) {
                if let Some((screen, content)) = due_screen(&wanted, &sent).and_then(|screen| wanted.get(&screen).cloned().map(|c| (screen, c))) {
                    let jpeg = surface_render::screen_jpeg(font, self.module, screen, &content);
                    // Nothing when the thread was to stop while it was drawn.
                    match self.write_picture(&image_reports(screen, &jpeg)) {
                        Some(None) => {
                            wrote = true;
                            pictures += 1;
                            bytes += jpeg.len();
                            sent.insert(screen, (content, Instant::now()));
                            mark.there(OnModule::Screen(screen));
                            batch.wrote(started, due_screen(&wanted, &sent).is_some());
                        }
                        Some(failed) => write_failed = failed,
                        None => {}
                    }
                }
            }
            self.shown.store(mark.mark(), Ordering::SeqCst);
            if let Some(why) = write_failed {
                batch.broken();
                if let Some(line) = failures.failed(&why, started.elapsed()) {
                    info!("Surface: {name} {} {line}", self.serial);
                }
            } else if wrote {
                failures.worked();
            }
            if counted_at.elapsed() >= COUNT_EVERY {
                let failed_writes = std::mem::take(&mut failures.count);
                if pictures > 0 || failed_writes > 0 {
                    info!(
                        "Surface: {name} {} {pictures} pictures, {bytes} bytes in the last minute; {}; {failed_writes} failed writes; inputs unread at most {} ms",
                        self.serial,
                        batch.line(),
                        longest_unread.as_millis()
                    );
                }
                (pictures, bytes, counted_at, longest_unread) = (0, 0, Instant::now(), Duration::ZERO);
            }
        }
        self.ended();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a module shows goes up to the output before the first one not written: a picture that
    /// waits holds everything after it, also what does not show; a newer one of the same screen
    /// written lets both go; one that the screen already shows waits on nothing; LEDs the same.
    /// Twice, on from where the first left.
    #[test]
    fn the_shown_mark_stops_before_the_first_output_not_written() {
        let mut m = ShownMark::from(5);
        assert_eq!(m.mark(), 5, "nothing taken yet");
        for base in [5, 20] {
            m.took(base + 1, Some(OnModule::Screen(1)));
            m.took(base + 2, None);
            assert_eq!(m.mark(), base, "a picture waits, a brightness behind it too");
            m.took(base + 3, Some(OnModule::Screen(1)));
            assert_eq!(m.mark(), base, "a newer one of the same screen waits from the first");
            m.there(OnModule::Screen(1));
            assert_eq!(m.mark(), base + 3, "written, both go");
            m.took_screen(base + 4, 2, true);
            assert_eq!(m.mark(), base + 4, "already on the screen");
            m.took(base + 5, Some(OnModule::Leds));
            m.took(base + 6, Some(OnModule::Screen(3)));
            assert_eq!(m.mark(), base + 4, "the LEDs first");
            m.there(OnModule::Leds);
            assert_eq!(m.mark(), base + 5, "then the picture");
            m.there(OnModule::Screen(3));
            assert_eq!(m.mark(), base + 6, "all of it");
            m.took(base + 15, None);
            assert_eq!(m.mark(), base + 15, "on to the last taken");
        }
    }

    /// Each panel of the family reads its own reports, draws its own pictures at its size and sends
    /// them to its own numbers; only the N4 Pro takes the vibration, and a MasterHub module is none
    /// of the family.
    #[test]
    fn each_panel_of_the_family_has_its_own_functions() {
        let s6 = family(Module::StreonorS6).unwrap();
        let n4 = family(Module::N4Pro).unwrap();
        // The N4 Pro's left knob turned right: only its own decoder reads that.
        let mut knob = vec![0u8; 512];
        knob[..11].copy_from_slice(b"ACK\0\0OK\0\0\xa1\x00");
        let turn = vec![("knob0".to_string(), sdr_remote_surface::InputValue::Relative(1))];
        let touch = &mut n4pro::Touch::default();
        assert_eq!((n4.decode)(touch, &knob), Some(turn.clone()));
        assert_ne!((s6.decode)(touch, &knob), Some(turn));
        assert_eq!((s6.decode)(touch, &knob), sdr_remote_surface::streonor::decode(&knob));
        let jpeg = vec![0xab; 10];
        assert_eq!((n4.image_reports)(0, &jpeg)[0][13], 11, "the N4 Pro's top left");
        assert_eq!((s6.image_reports)(0, &jpeg)[0][13], 1, "the S6's first");
        let font = screen_font().expect("the monospace font");
        let size = |jpeg: Vec<u8>| image::load_from_memory(&jpeg).map(|i| (i.width(), i.height())).unwrap();
        let content = ScreenContent::blank();
        let jpeg_of = |module, screen| surface_render::screen_jpeg(&font, module, screen, &content);
        assert_eq!(size(jpeg_of(Module::N4Pro, 0)), (112, 112));
        assert_eq!(size(jpeg_of(Module::N4Pro, 10)), (176, 112), "a zone of the strip");
        assert_eq!(size(jpeg_of(Module::StreonorS6, 0)), (64, 64));
        assert_eq!((size(jpeg_of(Module::Keypad, 0)), size(jpeg_of(Module::Dial, 0))), ((72, 72), (240, 240)));
        assert!(Module::ALL.iter().all(|m| m.vibrates() == (*m == Module::N4Pro)), "only the N4 Pro vibrates");
        assert!(n4.rings && !s6.rings);
        for m in [Module::Base, Module::Keypad, Module::Fader, Module::Knob, Module::Roller, Module::Dial] {
            assert!(family(m).is_none(), "{m:?}");
        }
    }

    /// Nothing goes out once the thread is to stop: every write of the two output loops and the
    /// start of a panel ask `halted()` themselves, not a value read earlier in the pass.
    #[test]
    fn every_write_asks_whether_to_stop_first() {
        let src = sdr_remote_core::source_text::production_code(include_str!("panel_device.rs"));
        assert!(!src.contains("let stopping"), "no stop read once for a whole pass");
        for gate in [
            "if !paused && !self.halted() {",
            "if let (Some(percent), None, false) = (brightness, &write_failed, self.halted()) {",
            "if !self.halted() && alive_at.elapsed() >= streonor::HEARTBEAT_EVERY {",
            "let (went, failed) = settings.write(|| self.halted(), |reports| self.write_all(reports));",
            "            if self.halted() {\n                break;\n            }\n            if let Err(e) = self.dev.write(&r) {",
        ] {
            assert_eq!(src.matches(gate).count(), 1, "{gate}");
        }
        assert_eq!(src.matches("(self.font.as_deref(), write_failed.is_some(), paused, self.halted())").count(), 2, "both loops' pictures");
        assert_eq!(src.matches("self.dev.write(").count(), 3, "write_whole (for write_all and write_picture), the start and the heartbeat");
        assert_eq!(src.matches("self.write_whole(").count(), 2, "write_all and write_picture");
        assert_eq!(src.matches("self.write_all(").count(), 3, "leds, ring, the settings");
        assert_eq!(src.matches("self.write_picture(").count(), 2, "both loops' pictures");
    }

    /// A picture just drawn: a stop that came while it was drawn sends nothing of it; one that comes
    /// once its first report went lets the rest go whole; a write that fails ends it there. Twice.
    #[test]
    fn a_picture_goes_whole_or_not_at_all() {
        let reports: Vec<Vec<u8>> = (1..=3u8).map(|n| vec![n]).collect();
        for _ in 0..2 {
            let mut went = Vec::new();
            assert_eq!(write_picture(|| true, &reports, |r| {
                went.push(r[0]);
                Ok(())
            }), None);
            assert!(went.is_empty(), "stopped while drawn: nothing");
            let stop = std::cell::Cell::new(false);
            assert_eq!(write_picture(|| stop.get(), &reports, |r| {
                went.push(r[0]);
                stop.set(true);
                Ok(())
            }), Some(None));
            assert_eq!(went, [1, 2, 3], "stopped after its first report: the rest goes");
            went.clear();
            assert_eq!(write_picture(|| false, &reports, |r| {
                went.push(r[0]);
                if r[0] == 2 { Err("gone".to_string()) } else { Ok(()) }
            }), Some(Some("gone".to_string())));
            assert_eq!(went, [1, 2], "up to the one that failed");
        }
    }

    /// The settings go in order, each only while the thread is not to stop: a stop that comes while
    /// the brightness is written keeps the vibration back. A failed write keeps it and what comes
    /// after it for the next pass. Twice.
    #[test]
    fn a_setting_waits_when_the_thread_is_to_stop() {
        for _ in 0..2 {
            let stop = std::cell::Cell::new(false);
            let mut sent = Vec::new();
            let mut s = Settings { brightness: Some(40), vibration: Some(true), ..Settings::default() };
            let (went, failed) = s.write(|| stop.get(), |r| {
                sent.push(r[0][6..9].to_vec());
                stop.set(true);
                None
            });
            assert_eq!((went, failed), (vec![Setting::Brightness(40)], None));
            assert_eq!(sent, vec![b"LIG".to_vec()], "the vibration stayed back");
            assert_eq!((s.brightness, s.vibration), (None, Some(true)));
            stop.set(false);
            let (went, _) = s.write(|| stop.get(), |_| None);
            assert_eq!(went, vec![Setting::Vibration(true)]);

            // What is asked: kept only where the panel has it, the latest of each.
            let leds = vec![([200, 100, 0], 50), ([10, 20, 30], 100)];
            let mut s = Settings::default();
            assert_eq!(s.take(SurfaceOutput::Leds(leds.clone()), true, false), None);
            assert_eq!(s.take(SurfaceOutput::Vibration(true), false, true), None);
            assert_eq!((s.rings, s.vibration), (None, None), "a panel without rings or vibration");
            s.take(SurfaceOutput::Leds(vec![([1, 1, 1], 100)]), false, true);
            s.take(SurfaceOutput::Leds(leds.clone()), false, true);
            s.take(SurfaceOutput::Vibration(false), true, false);
            s.take(SurfaceOutput::Brightness(70), false, false);
            assert_eq!((s.rings, s.vibration, s.brightness), (Some(n4pro::ring_colours(&leds)), Some(false), Some(70)));
            assert_eq!(s.rings.unwrap()[0], [100, 50, 0], "dimmed by its brightness");
            let picture = ScreenContent::blank();
            assert_eq!(s.take(SurfaceOutput::Screen { screen: 12, content: picture.clone() }, true, true), Some((12, picture)));

            // All four in order: screens, vibration, then the rings: lit, their colours before their
            // brightness; going out, their brightness first.
            let colours = [[1, 2, 3], [4, 5, 6], [7, 8, 9], [10, 11, 12]];
            let black = [[0u8; 3]; n4pro::RINGS];
            for (level, ring_colours, order) in [(100, colours, ["LIG\0\0", "QUCMD", "SETLB", "LBLIG"]), (0, black, ["LIG\0\0", "QUCMD", "LBLIG", "SETLB"])] {
                let mut s = Settings { brightness: Some(40), vibration: Some(false), ring_brightness: Some(level), rings: Some(ring_colours), ..Settings::default() };
                let mut heads = Vec::new();
                let (went, _) = s.write(|| false, |r| {
                    heads.push(String::from_utf8_lossy(&r[0][6..11]).to_string());
                    None
                });
                assert_eq!(&went[..2], [Setting::Brightness(40), Setting::Vibration(false)]);
                assert_eq!(went.len(), 4);
                assert_eq!(heads, order, "at {level}");
                assert!(s.write(|| false, |_| panic!("all went")).0.is_empty());
            }

            let mut s = Settings { brightness: Some(40), vibration: Some(false), ..Settings::default() };
            let (went, failed) = s.write(|| false, |_| Some("gone".to_string()));
            assert_eq!((went, failed.as_deref()), (vec![], Some("gone")));
            assert_eq!((s.brightness, s.vibration), (Some(40), Some(false)), "both wait");
            let mut nothing = Settings { brightness: Some(40), vibration: Some(true), ..Settings::default() };
            assert_eq!(nothing.write(|| true, |_| panic!("nothing goes out")), (vec![], None));

            // A new thread: the rings' brightness at 100 on a panel with rings, nothing on another.
            assert_eq!(Settings::at_start(true).write(|| false, |_| None).0, vec![Setting::RingBrightness(100)]);
            assert!(Settings::at_start(false).write(|| false, |_| panic!("nothing")).0.is_empty());
            assert!(vibrates(Module::N4Pro) && !vibrates(Module::StreonorS6) && !vibrates(Module::Knob));

            // A stop that comes while the first of the rings' two is written keeps the second back.
            let mut s = Settings { ring_brightness: Some(0), rings: Some(black), ..Settings::default() };
            let (went, _) = s.write(|| stop.get(), |r| {
                stop.set(&r[0][6..11] == b"LBLIG");
                None
            });
            assert_eq!((went, s.rings), (vec![Setting::RingBrightness(0)], Some(black)), "going out: the colours wait");
            stop.set(false);
            let mut s = Settings { ring_brightness: Some(100), rings: Some(colours), ..Settings::default() };
            let (went, _) = s.write(|| stop.get(), |r| {
                stop.set(&r[0][6..11] == b"SETLB");
                None
            });
            assert_eq!((went, s.ring_brightness), (vec![Setting::Rings(colours)], Some(100)), "lit: the brightness waits");
            stop.set(false);

            // The rings' brightness follows whether any ring has a colour, asked only when that
            // changes: out with all four black (no LED at all is black too), at 100 with one lit.
            // Twice each way.
            let mut s = Settings::at_start(true);
            for pass in 0..2 {
                for (leds, level) in [(vec![([0, 0, 0], 100); 4], 0), (vec![([0, 0, 0], 100), ([0, 200, 0], 60)], 100), (vec![], 0), (vec![([9, 0, 0], 100)], 100)] {
                    s.take(SurfaceOutput::Leds(leds.clone()), false, true);
                    assert_eq!(s.ring_brightness, Some(level), "pass {pass}: {leds:?}");
                    s.write(|| false, |_| None);
                    s.take(SurfaceOutput::Leds(leds.clone()), false, true);
                    assert_eq!(s.ring_brightness, None, "pass {pass}: the same again asks nothing: {leds:?}");
                    s.write(|| false, |_| None);
                }
            }
            // A dimmed colour that is black after dimming counts as black.
            let mut s = Settings::default();
            s.take(SurfaceOutput::Leds(vec![([200, 200, 200], 0)]), false, true);
            assert_eq!(s.ring_brightness, Some(0));

            // A second write that fails keeps it and what comes after it, and the next pass sends them.
            let mut s = Settings { brightness: Some(40), vibration: Some(true), ring_brightness: None, rings: Some(colours), ..Settings::default() };
            let mut writes = 0;
            let (went, failed) = s.write(|| false, |_| {
                writes += 1;
                (writes == 2).then(|| "busy".to_string())
            });
            assert_eq!((went, failed.as_deref()), (vec![Setting::Brightness(40)], Some("busy")));
            assert_eq!((s.brightness, s.vibration, s.rings), (None, Some(true), Some(colours)), "the failed one and the rings wait");
            let (went, failed) = s.write(|| false, |_| None);
            assert_eq!((went, failed), (vec![Setting::Vibration(true), Setting::Rings(colours)], None));

            // The first of the two for the rings fails: the next pass sends both again in the same
            // order, the colours before the brightness going up, the brightness first going out.
            for (level, ring_colours, order) in [
                (100, colours, vec![Setting::Rings(colours), Setting::RingBrightness(100)]),
                (0, black, vec![Setting::RingBrightness(0), Setting::Rings(black)]),
            ] {
                let mut s = Settings { ring_brightness: Some(level), rings: Some(ring_colours), ..Settings::default() };
                let (went, failed) = s.write(|| false, |_| Some("busy".to_string()));
                assert_eq!((went.len(), failed.as_deref()), (0, Some("busy")), "at {level}");
                assert_eq!(s.write(|| false, |_| None).0, order, "at {level}, again in order");
                // The first goes, the second fails: only the second again.
                let mut s = Settings { ring_brightness: Some(level), rings: Some(ring_colours), ..Settings::default() };
                let mut writes = 0;
                let (went, failed) = s.write(|| false, |_| {
                    writes += 1;
                    (writes == 2).then(|| "busy".to_string())
                });
                assert_eq!((went, failed.as_deref()), (order[..1].to_vec(), Some("busy")), "at {level}, the first went");
                assert_eq!(s.write(|| false, |_| None).0, order[1..].to_vec(), "at {level}, only the second again");
            }
        }
    }

    /// A whole layer of keys goes out picture after picture with no wait in between, the one that
    /// waited longest first, and none a second time while it stands; the thread waits again once
    /// all are out or a write failed. Twice.
    #[test]
    fn a_layer_goes_out_without_waiting_in_between() {
        let picture = |v: &str| ScreenContent { value: v.to_string(), ..ScreenContent::blank() };
        let (mut wanted, mut sent) = (HashMap::new(), HashMap::new());
        let mut batch = Batch::default();
        for pass in 0..2 {
            for s in 0..15u8 {
                wanted.insert(s, picture(&format!("{pass} {s}")));
                if let Some((_, at)) = sent.get_mut(&s) {
                    *at = Instant::now().checked_sub(SCREEN_EVERY + Duration::from_secs(60 - s as u64)).unwrap();
                }
            }
            let mut order = Vec::new();
            while let Some(s) = due_screen(&wanted, &sent) {
                assert_eq!((read_wait_ms(true, false), read_wait_ms(true, true)), (0, READ_TIMEOUT_MS));
                sent.insert(s, (wanted[&s].clone(), Instant::now()));
                order.push(s);
                batch.wrote(Instant::now(), due_screen(&wanted, &sent).is_some());
            }
            assert_eq!(order, (0..15).collect::<Vec<u8>>());
            assert_eq!(read_wait_ms(false, false), READ_TIMEOUT_MS);
            assert!(batch.line().starts_with("most at once 15 in "));
            wanted.insert(3, picture("again"));
            assert_eq!(due_screen(&wanted, &sent), None, "not twice within SCREEN_EVERY");
            batch.wrote(Instant::now(), true);
            batch.broken();
            batch.wrote(Instant::now(), false);
            assert!(batch.line().starts_with("most at once 1 in "), "a failed write ends it");
        }
    }

    /// The brightness of a panel's screens goes out as a feature report and no other way: the same
    /// bytes as an output report start a firmware update.
    #[test]
    fn the_brightness_goes_out_as_a_feature_report() {
        let src = include_str!("panel_device.rs").replace("\r\n", "\n");
        let src = &src[..src.find("\nmod tests {").unwrap()];
        assert_eq!(src.matches("masterhub::screen_brightness(self").count(), 1);
        let f = &src[src.find("    fn set_brightness(").unwrap()..];
        let f = &f[..f.find("\n    }\n").unwrap()];
        assert!(f.contains("masterhub::screen_brightness(self") && f.contains("self.dev.send_feature_report(&set)") && f.contains("self.dev.get_feature_report(&mut back)"));
        assert!(!f.contains("write"), "{f}");
    }

    /// The base's ring gets the last brightness asked for, its colours once until it went out or a
    /// write failed, and a base is given up only when it took something before. Twice.
    #[test]
    fn the_ring_gets_the_last_wish() {
        let mut ring = RingWish::default();
        assert!((1..100).all(|n| !ring.failed(n)), "it never took anything");
        for pass in 0..2 {
            for (percent, colours) in [(60, true), (30, false), (0, true), (0, true), (100, true)] {
                ring.ask(SurfaceOutput::Ring(7));
                ring.ask(SurfaceOutput::Ring(percent));
                ring.ask(SurfaceOutput::Brightness(8));
                assert_eq!(ring.wanted, Some(percent));
                let all = masterhub::ring(percent);
                assert_eq!(ring.reports(percent), all[usize::from(!colours)..], "{percent}");
                assert_eq!(ring.wrote(percent), pass == 0 && percent == 60, "said once");
                assert_eq!(ring.wanted, None);
            }
            ring.ask(SurfaceOutput::Ring(50));
            assert_eq!([1, 2, 3, 4].map(|n| ring.failed(n)), [false, false, true, true]);
            assert_eq!((ring.wanted, ring.reports(50)), (Some(50), masterhub::ring(50)), "from the start again");
        }
    }

    /// The thread of the base writes the last of what is waiting, nothing to a base that left while it
    /// waited, and ends once one that took something does not any more: three in a row, a write that
    /// works counts anew, and a pause after a failed one writes nothing. Twice.
    #[test]
    fn the_base_is_written_until_it_is_gone() {
        use std::cell::RefCell;
        let (tx, rx) = mpsc::channel();
        for _ in 0..2 {
            let written: RefCell<Vec<Vec<Vec<u8>>>> = RefCell::default();
            let write = |r: &[Vec<u8>]| {
                written.borrow_mut().push(r.to_vec());
                None
            };
            let ask = |n| tx.send((0, SurfaceOutput::Ring(n))).unwrap();
            ask(20);
            run_ring(&rx, "B1", || true, write);
            assert!(written.borrow().is_empty(), "it left while the wish waited");
            ask(20);
            ask(60);
            run_ring(&rx, "B1", || !written.borrow().is_empty(), write);
            assert_eq!(*written.borrow(), [masterhub::ring(60)]);
            // One that took something and then nothing more ends the loop by itself.
            ask(30);
            let mut tries = 0;
            run_ring(&rx, "B1", || false, |_| {
                tries += 1;
                assert!(tries <= 10, "it goes on for a base that is away");
                if tries == 1 {
                    ask(70);
                }
                (tries > 1).then(|| "away".to_string())
            });
            assert_eq!(tries, 1 + BASE_GIVES_UP);

            let (mut ring, mut failures) = (RingWish::default(), FailedWrites::default());
            let mut given_up = Vec::new();
            for works in [true, false, false, true, false, false, false] {
                ring.ask(SurfaceOutput::Ring(40));
                let mut n = 0;
                let mut write = |_: &[Vec<u8>]| {
                    n += 1;
                    (!works).then(|| "away".to_string())
                };
                given_up.push(write_ring(&mut ring, &mut failures, "B1", &mut write));
                assert!(!write_ring(&mut ring, &mut failures, "B1", &mut write), "written, or a pause");
                assert_eq!(n, 1);
                assert_eq!(ring.wanted, (!works).then_some(40), "a wish stays until it is written");
                failures.paused_until = None;
            }
            assert_eq!(given_up, [false, false, false, false, false, false, true]);
        }
    }

    /// A panel that was found is looked for again while it is not open, whether it never opened or
    /// its thread ended; one that left the list is not. Twice.
    #[test]
    fn a_panel_that_is_not_open_is_missing() {
        let mut present: HashMap<String, HashSet<String>> = HashMap::new();
        let mut open: HashMap<String, ()> = HashMap::new();
        for _ in 0..2 {
            assert!(!one_is_not_open(&present, &open));
            present.entry("P1".into()).or_default();
            present.entry("K1".into()).or_default();
            open.insert("P1".into(), ());
            assert!(one_is_not_open(&present, &open), "K1 did not open");
            open.insert("K1".into(), ());
            assert!(!one_is_not_open(&present, &open));
            open.remove("P1");
            assert!(one_is_not_open(&present, &open), "the thread of P1 ended");
            present.remove("P1");
            assert!(!one_is_not_open(&present, &open), "it left the list");
            present.clear();
            open.clear();
        }
    }

    /// One write that failed at once holds the screens up shortly, a second in a row or a slow one
    /// for the whole pause; it is said once until a write works, and counted every time. Twice.
    #[test]
    fn a_failed_write_pauses_as_long_as_it_must() {
        let mut f = FailedWrites::default();
        let pause = |f: &FailedWrites| f.paused_until.unwrap().saturating_duration_since(Instant::now());
        let fast = Duration::from_millis(3);
        for pass in 1..=2u32 {
            let line = f.failed("why", fast).expect("said");
            assert!(line.contains("after 3 ms (why); no output for 200 ms"), "{line}");
            assert!(f.paused() && pause(&f) <= WRITE_RETRY);
            assert!(f.failed("why", fast).is_none(), "said once");
            assert!(pause(&f) > Duration::from_secs(1), "the second in a row");
            f.worked();
            assert!(f.failed("why", Duration::from_millis(1005)).expect("said again").contains("no output for 2000 ms"), "a slow one");
            assert!(pause(&f) > Duration::from_secs(1));
            f.worked();
            assert_eq!(f.count, 3 * pass);
        }
    }

    /// A link that writes into a list, and refuses what `fail` says.
    #[derive(Clone, Default)]
    struct Fake(Arc<Mutex<FakeState>>);

    #[derive(Default)]
    struct FakeState {
        written: Vec<Vec<u8>>,
        fail: Option<Box<dyn Fn(&[u8]) -> bool + Send>>,
        /// A report this takes one byte short once, and says so (`Ok` with fewer bytes).
        short: Option<Box<dyn Fn(&[u8]) -> bool + Send>>,
        /// Input reports for the thread to read, in turn.
        to_read: std::collections::VecDeque<Vec<u8>>,
    }

    impl Fake {
        fn fail(&self, when: impl Fn(&[u8]) -> bool + Send + 'static) {
            self.0.lock().unwrap().fail = Some(Box::new(when));
        }

        fn works(&self) {
            self.0.lock().unwrap().fail = None;
        }

        fn short_once(&self, when: impl Fn(&[u8]) -> bool + Send + 'static) {
            self.0.lock().unwrap().short = Some(Box::new(when));
        }

        /// What was written so far no longer counts for `wrote`.
        fn forget(&self) {
            self.0.lock().unwrap().written.clear();
        }

        fn wrote(&self, report: &[u8]) -> bool {
            self.0.lock().unwrap().written.iter().any(|r| r == report)
        }

        fn report(&self, report: Vec<u8>) {
            self.0.lock().unwrap().to_read.push_back(report);
        }
    }

    impl PanelLink for Fake {
        fn read_timeout(&self, buf: &mut [u8], ms: i32) -> Result<usize, String> {
            if let Some(r) = self.0.lock().unwrap().to_read.pop_front() {
                buf[..r.len()].copy_from_slice(&r);
                return Ok(r.len());
            }
            std::thread::sleep(Duration::from_millis(ms.clamp(0, 5) as u64));
            Ok(0)
        }
        fn write(&self, report: &[u8]) -> Result<usize, String> {
            let mut s = self.0.lock().unwrap();
            if s.fail.as_ref().is_some_and(|f| f(report)) {
                return Err("refused".to_string());
            }
            if s.short.as_ref().is_some_and(|f| f(report)) {
                s.short = None;
                return Ok(report.len() - 1);
            }
            s.written.push(report.to_vec());
            Ok(report.len())
        }
        fn send_feature_report(&self, _report: &[u8]) -> Result<(), String> {
            Ok(())
        }
        fn get_feature_report(&self, buf: &mut [u8]) -> Result<usize, String> {
            buf[..2].copy_from_slice(&[0x03, 0x01]);
            Ok(2)
        }
    }

    /// Whether `ok` holds within `secs` seconds.
    fn within(secs: u64, ok: impl Fn() -> bool) -> bool {
        let until = Instant::now() + Duration::from_secs(secs);
        while Instant::now() < until {
            if ok() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        ok()
    }

    /// A screen's picture as the reports its module takes.
    fn picture(module: Module, font: &ab_glyph::FontVec, content: &ScreenContent) -> Vec<Vec<u8>> {
        match family(module) {
            Some(f) => (f.image_reports)(0, &surface_render::screen_jpeg(font, module, 0, content)),
            None => masterhub::image_reports(module, 0, &surface_render::screen_jpeg(font, module, 0, content)),
        }
    }

    /// What a module has on it is what its thread wrote, in the thread's own loop: a picture whose
    /// writes all fail is not on it, nor one of which only the first report went; once written it
    /// is; a picture the screen shows already is on it at once, also while writes fail. A report the
    /// link took short counts as one that failed: the picture is on it once it went again whole. On
    /// an N4 Pro its rings are on it once their colours and their brightness are both written, not
    /// after the colours alone, nor after colours taken short. Twice on one thread, what went counted
    /// per pass.
    fn the_mark_follows_what_the_loop_wrote(module: Module) {
        let fake = Fake::default();
        let (devices, _events) = PanelDevices::new(Arc::new(|| {}));
        let font = screen_font().expect("the font");
        devices.start("M1".into(), module, String::new(), fake.clone(), Some(Arc::new(screen_font().unwrap())));
        let content = |text: String| ScreenContent { value: text, ..ScreenContent::blank() };
        let shown = || devices.shown("M1");
        for pass in 0..2 {
            fake.forget();
            fake.fail(|_| true);
            let n = devices.send("M1", SurfaceOutput::Screen { screen: 0, content: content(format!("a{pass}")) });
            std::thread::sleep(Duration::from_millis(300));
            assert!(shown() < n, "{module:?} pass {pass}: nothing written");
            fake.works();
            assert!(within(5, || shown() >= n), "{module:?} pass {pass}: written");
            fake.fail(|_| true);
            let same = devices.send("M1", SurfaceOutput::Screen { screen: 0, content: content(format!("a{pass}")) });
            assert!(within(1, || shown() >= same), "{module:?} pass {pass}: the same picture is on it at once");
            fake.works();
            // Half a picture: its second report refused.
            let half = content(format!("half{pass}"));
            let reports = picture(module, &font, &half);
            assert!(reports.len() >= 2, "{module:?}: a picture of more than one report");
            let second = reports[1].clone();
            fake.fail(move |r| r == second.as_slice());
            let n = devices.send("M1", SurfaceOutput::Screen { screen: 0, content: half });
            assert!(within(2, || fake.wrote(&reports[0])), "{module:?} pass {pass}: its first report went");
            std::thread::sleep(Duration::from_millis(300));
            assert!(shown() < n, "{module:?} pass {pass}: half a picture is not on it");
            fake.works();
            assert!(within(5, || shown() >= n), "{module:?} pass {pass}: whole, it is");
            // Its second report taken short: not on it until that went again whole.
            let short = content(format!("short{pass}"));
            let reports = picture(module, &font, &short);
            let second = reports[1].clone();
            let (probe, written_second) = (second.clone(), second.clone());
            fake.short_once(move |r| r == probe.as_slice());
            fake.forget();
            let n = devices.send("M1", SurfaceOutput::Screen { screen: 0, content: short });
            assert!(within(5, || shown() >= n), "{module:?} pass {pass}: taken short once, then whole");
            assert!(fake.wrote(&written_second), "{module:?} pass {pass}: the short one went again whole");
            fake.forget();
            if module == Module::N4Pro {
                let lit = vec![([200, 0, 0], 100); 4];
                let lit_rings = n4pro::rings(n4pro::ring_colours(&lit));
                let bright = n4pro::ring_brightness(RINGS_LIT);
                fake.fail(move |r| r == bright.as_slice());
                let n = devices.send("M1", SurfaceOutput::Leds(lit));
                assert!(within(2, || fake.wrote(&lit_rings)), "{module:?} pass {pass}: the colours went");
                std::thread::sleep(Duration::from_millis(300));
                assert!(shown() < n, "{module:?} pass {pass}: not their brightness, so not the rings");
                fake.works();
                assert!(within(5, || shown() >= n), "{module:?} pass {pass}: both, the rings are on it");
                // Colours taken short: not on it, and they go again.
                let dim = vec![([0, 0, 200], 100); 4];
                let dim_rings = n4pro::rings(n4pro::ring_colours(&dim));
                let probe = dim_rings.clone();
                fake.short_once(move |r| r == probe.as_slice());
                fake.forget();
                let n = devices.send("M1", SurfaceOutput::Leds(dim));
                assert!(within(5, || shown() >= n), "{module:?} pass {pass}: taken short once, then whole");
                assert!(fake.wrote(&dim_rings), "{module:?} pass {pass}: the colours went again whole");
                // Dark again, so the next pass lights them anew.
                let n = devices.send("M1", SurfaceOutput::Leds(vec![([0, 0, 0], 100); 4]));
                assert!(within(5, || shown() >= n), "{module:?} pass {pass}: dark");
            }
        }
        devices.stop();
    }

    #[test]
    fn the_mark_follows_what_the_n4_pro_loop_wrote() {
        the_mark_follows_what_the_loop_wrote(Module::N4Pro);
    }

    #[test]
    fn the_mark_follows_what_the_s6_loop_wrote() {
        the_mark_follows_what_the_loop_wrote(Module::StreonorS6);
    }

    #[test]
    fn the_mark_follows_what_the_keypad_loop_wrote() {
        the_mark_follows_what_the_loop_wrote(Module::Keypad);
    }

    /// An input carries up to which output the module had what it was sent on it when the input was
    /// read, in both loops: before a picture is written, not that picture; after, that one. And the
    /// other open module's mark as it was then, not as it is when the input is handled. Twice.
    #[test]
    fn an_input_carries_the_mark_of_its_reading() {
        for module in [Module::N4Pro, Module::Keypad] {
            let fake = Fake::default();
            let (devices, events) = PanelDevices::new(Arc::new(|| {}));
            devices.start("M1".into(), module, String::new(), fake.clone(), Some(Arc::new(screen_font().unwrap())));
            let key = |down: bool| -> Vec<u8> {
                let mut r = vec![0u8; 64];
                if module == Module::N4Pro {
                    r[..11].copy_from_slice(&[b'A', b'C', b'K', 0, 0, b'O', b'K', 0, 0, 1, down as u8]);
                } else {
                    r[..7].copy_from_slice(&[0x01, 0x34, 0x05, 0x00, 0x00, 0x00, down as u8]);
                }
                r
            };
            let _other = devices.open_for_test("M2");
            let read = || loop {
                match events.recv_timeout(Duration::from_secs(5)).expect("an event") {
                    SurfaceEvent::Input { shown, others, .. } => return (shown, others),
                    _ => continue,
                }
            };
            if module == Module::Keypad {
                // Its first report only sets where the keys are.
                fake.report(key(false));
            }
            for pass in 0..2 {
                fake.fail(|_| true);
                let n = devices.send("M1", SurfaceOutput::Screen { screen: 0, content: ScreenContent { value: format!("c{pass}"), ..ScreenContent::blank() } });
                std::thread::sleep(Duration::from_millis(100));
                devices.set_shown_for_test("M2", 10 + pass);
                fake.report(key(true));
                let (shown, others) = read();
                assert!(shown < n, "{module:?} pass {pass}: read before the picture is on it");
                assert_eq!(others, vec![("M2".to_string(), 10 + pass)], "{module:?} pass {pass}: the other as it was then");
                devices.set_shown_for_test("M2", 20 + pass);
                fake.works();
                assert!(within(5, || devices.shown("M1") >= n), "{module:?} pass {pass}: written");
                fake.report(key(false));
                let (shown, others) = read();
                assert!(shown >= n, "{module:?} pass {pass}: read after it");
                assert_eq!(others, vec![("M2".to_string(), 20 + pass)], "{module:?} pass {pass}: and the other as it was then");
            }
            devices.stop();
        }
    }

    /// Without a font no picture is drawn, so none is ever on the module, and what comes after it
    /// waits too: a press whose meaning changed waits for good. A module that is not open has
    /// nothing on it. Twice.
    #[test]
    fn without_a_font_no_picture_is_on_the_module() {
        let fake = Fake::default();
        let (devices, _events) = PanelDevices::new(Arc::new(|| {}));
        devices.start("M1".into(), Module::N4Pro, String::new(), fake.clone(), None);
        for pass in 0..2 {
            let n = devices.send("M1", SurfaceOutput::Screen { screen: 0, content: ScreenContent { value: format!("b{pass}"), ..ScreenContent::blank() } });
            let after = devices.send("M1", SurfaceOutput::Brightness(50));
            std::thread::sleep(Duration::from_millis(300));
            assert!(devices.shown("M1") < n, "pass {pass}: no picture on it");
            assert!(devices.shown("M1") < after, "pass {pass}: nor what came after it");
            assert_eq!(devices.shown("not open"), 0, "pass {pass}: nothing on a module not open");
        }
        devices.stop();
    }
}
