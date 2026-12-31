// SPDX-License-Identifier: GPL-2.0-or-later
//! The control panels on the phone: the shared engine (`panel_frame`, `panel_device`) with the app
//! as its front-end. Kotlin finds a panel on USB, asks for permission and moves its bytes
//! (`PanelUsbLink`); everything else is here and in `sdr-remote-logic`, as on the desktop.
//!
//! One thread runs the frames: it takes the fields a panel reads (`RadioFields::take`), gives the
//! events of the modules to the engine, puts on the modules what they should show
//! (`panel_output::update`), gives what a panel set back to the holds (`RadioFields::keep`) and
//! sends what the panels asked for (`phone_send`). The PTT a panel key holds is in the app's own
//! `PhonePtt`, so every way out of a transmission the app has also ends it; Kotlin is told when it
//! changed (`PanelListener::ptt_changed`) and sends it, as for the screen button.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc as std_mpsc;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use sdr_remote_core::tuner_settings::TunerLive;
use sdr_remote_logic::commands::Command;
use sdr_remote_logic::i18n::Lang;
use sdr_remote_logic::panel_device::{PanelDevices, PanelLink};
use sdr_remote_logic::panel_frame::{self, PanelEvent, PanelFrameHost};
use sdr_remote_logic::panel_input::{PanelHost, PanelMemory};
use sdr_remote_logic::panel_levels::PanelLevels;
use sdr_remote_logic::panel_look::PanelView;
use sdr_remote_logic::panel_output::{self, PanelOutput};
use sdr_remote_logic::ptt_intent::PttTarget;
use sdr_remote_logic::radio_fields::{phone_lacks, phone_window, PhoneLocal, PhoneScreen, RadioFields, SpectrumValue};
use sdr_remote_logic::radio_function::{RadioHost, VrxView};
use sdr_remote_logic::radio_names::RadioNames;
use sdr_remote_logic::radio_state::{RadioView, TunerEdit};
use sdr_remote_logic::state::RadioState;
use sdr_remote_logic::tune_button::{Pa, Server, TuneButton};
use sdr_remote_surface::mapping::{GroupsOn, SurfaceConfig, View};
use sdr_remote_surface::masterhub::{self, Known, Module};
use sdr_remote_surface::screen::{Icon, ScreenContent};
use sdr_remote_surface::{InputValue, RadioFunction};
use tokio::sync::{mpsc, watch};

use crate::bridge::{phone_send, PanelHeldFields, PhonePtt};

/// A USB link to one panel, kept by the app (its `UsbDeviceConnection`): bytes only. A report's
/// first byte is its number, as with hidapi.
pub trait PanelUsbLink: Send + Sync {
    /// One input report of at most `max` bytes, waiting at most `ms` milliseconds (0: as short as
    /// can be); empty when none came.
    fn read(&self, max: u32, ms: i32) -> Result<Vec<u8>, PanelError>;
    /// One output report; the bytes it took, the report number counted.
    fn write(&self, report: Vec<u8>) -> Result<u32, PanelError>;
    fn send_feature(&self, report: Vec<u8>) -> Result<(), PanelError>;
    /// Feature report `id`, at most `max` bytes, its first byte its number.
    fn get_feature(&self, id: u8, max: u32) -> Result<Vec<u8>, PanelError>;
    /// The link is no longer used: the app lets the device go.
    fn close(&self);
}

/// What the panels tell the app.
pub trait PanelListener: Send + Sync {
    /// The PTT a panel key holds changed: send what `PhonePtt` asks now.
    fn ptt_changed(&self);
    /// The audio key of radio `slot` (0 or 1) was pressed: the app listens to that radio, or back to
    /// the SDR when it already does, deciding on what it does now (`panelYaesuAudioKey`), so two
    /// presses before it answered are on and off.
    fn yaesu_audio_key(&self, slot: u8);
    /// A panel set one value of RX1's spectrum view (`PhonePanels::view_set`): the app shows and
    /// keeps that value only, and does not tell it back; a reference also ends the automatic one.
    /// Zoom and pan have gone to the server already. `app_told`: how often the app had told this
    /// value when the panel set it (`PhoneLocal::view_told`); told more often since, the app's own
    /// is the newer one.
    fn spectrum_set(&self, what: SpectrumValue, value: f32, app_told: u32);
    /// A window key: the app shows that screen (and radio), or the screen it showed before when
    /// it shows it already, deciding on what it shows now (`panelWindowKey`).
    fn window_key(&self, screen: PhoneScreen, radio: u8);
}

#[derive(Debug)]
pub enum PanelError {
    Failed { reason: String },
}

impl std::fmt::Display for PanelError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PanelError::Failed { reason } => f.write_str(reason),
        }
    }
}

impl std::error::Error for PanelError {}

impl From<uniffi::UnexpectedUniFFICallbackError> for PanelError {
    fn from(e: uniffi::UnexpectedUniFFICallbackError) -> Self {
        PanelError::Failed { reason: e.reason }
    }
}

/// How many reads of one opened module are logged in the developer mode (`UsbLink::note_read`):
/// enough for a test of some turns and presses, few enough for a log that stays readable.
const READS_LOGGED: u32 = 400;

/// The log line of one read of a module: how many bytes came of how many asked, the first twelve,
/// and, when more than one report came, the first twelve of the second.
fn read_note(serial: &str, n: usize, asked: usize, report: usize, bytes: &[u8]) -> String {
    let hex = |from: usize| -> String {
        bytes.iter().skip(from).take(12).map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ")
    };
    let mut line = format!("Surface: {serial} read {n} bytes of {asked}: {}", hex(0));
    if n > report {
        line.push_str(&format!(" | at {report}: {}", hex(report)));
    }
    line
}

/// A panel's link as the module threads use it (`PanelLink`).
struct UsbLink {
    link: Box<dyn PanelUsbLink>,
    serial: String,
    /// One input report of the module (`Module::input_report_len`): a read asks for no more. The
    /// bytes come raw from the bus here, and a transfer ends only on a short packet or a full
    /// buffer, so a larger read takes the next reports too and only the first is decoded.
    report: usize,
    reads: std::sync::atomic::AtomicU32,
    /// Where a read's line goes: the developer log; a test hears it.
    say: fn(&str),
}

/// A read's line into the log, as a developer line.
fn say_in_the_log(line: &str) {
    sdr_remote_core::dev_info!("{line}");
}

impl UsbLink {
    fn new(link: Box<dyn PanelUsbLink>, serial: &str) -> Self {
        Self { link, serial: serial.to_string(), report: usize::MAX, reads: std::sync::atomic::AtomicU32::new(0), say: say_in_the_log }
    }

    /// The line a read is logged with, up to `READS_LOGGED` per opening and once that it stops;
    /// `None` after that. The reads are counted on.
    fn note_read(&self, n: usize, asked: usize, bytes: &[u8]) -> Option<String> {
        let count = self.reads.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if count < READS_LOGGED {
            Some(read_note(&self.serial, n, asked, self.report, bytes))
        } else if count == READS_LOGGED {
            Some(format!("Surface: {} {READS_LOGGED} reads logged, the rest not", self.serial))
        } else {
            None
        }
    }
}

impl UsbLink {
    /// One read of at most one report into `buf`, and, when `noted` (the developer mode), the line
    /// it is logged with.
    fn read_noted(&self, buf: &mut [u8], ms: i32, noted: bool) -> Result<(usize, Option<String>), String> {
        let asked = buf.len().min(self.report);
        let got = self.link.read(asked as u32, ms).map_err(|e| e.to_string())?;
        let n = got.len().min(asked);
        buf[..n].copy_from_slice(&got[..n]);
        let line = if n > 0 && noted { self.note_read(got.len(), asked, &got) } else { None };
        Ok((n, line))
    }
}

impl PanelLink for UsbLink {
    fn read_timeout(&self, buf: &mut [u8], ms: i32) -> Result<usize, String> {
        let (n, line) = self.read_noted(buf, ms, sdr_remote_core::dev_mode::is_on())?;
        if let Some(line) = line {
            (self.say)(&line);
        }
        Ok(n)
    }
    fn write(&self, report: &[u8]) -> Result<usize, String> {
        self.link.write(report.to_vec()).map(|n| n as usize).map_err(|e| e.to_string())
    }
    fn send_feature_report(&self, report: &[u8]) -> Result<(), String> {
        self.link.send_feature(report.to_vec()).map_err(|e| e.to_string())
    }
    fn get_feature_report(&self, buf: &mut [u8]) -> Result<usize, String> {
        let id = buf.first().copied().unwrap_or(0);
        let got = self.link.get_feature(id, buf.len() as u32).map_err(|e| e.to_string())?;
        let n = got.len().min(buf.len());
        buf[..n].copy_from_slice(&got[..n]);
        Ok(n)
    }
}

impl Drop for UsbLink {
    fn drop(&mut self) {
        self.link.close();
    }
}

/// Whether a USB device can be a panel, by its ids (`masterhub::known`): one ThetisLink works.
pub fn is_panel(vendor: u16, product: u16) -> bool {
    matches!(masterhub::known(vendor, product), Known::Module(_))
}

/// Whether `hz` is a tuning step of a knob the settings offer (`radio_function::ENCODER_STEPS`):
/// another is not taken.
pub(crate) fn is_knob_step(hz: u64) -> bool {
    sdr_remote_logic::radio_function::ENCODER_STEPS.contains(&hz)
}

/// What reaches the frame thread from the app.
enum Order {
    Config(SurfaceConfig),
    Language(Lang),
    /// The tuning step of a click of a knob, in Hz (`radio_function::ENCODER_STEPS`).
    EncoderStep(u64),
    /// The app's copy of the pictures for the keys (`panel_icons`).
    Icons(std::path::PathBuf),
}

/// What the frames share with the bridge: the commands' way out and the fields with a rule.
#[derive(Clone)]
pub(crate) struct PanelShared {
    pub(crate) tx: mpsc::UnboundedSender<Command>,
    pub(crate) state: watch::Receiver<RadioState>,
    pub(crate) held: Arc<PanelHeldFields>,
    pub(crate) local: Arc<Mutex<PhoneLocal>>,
    pub(crate) tune: Arc<Mutex<TuneButton>>,
    /// A screen without the controls of a PTT is up (the setup wizard): read at every press, so a
    /// press in the frame it came up in keys nothing either (`PanelSettings`).
    pub(crate) without_controls: Arc<WizardFlag>,
}

/// Whether a screen without the controls of a PTT is up (the setup wizard), and whether one came up
/// since the frames last looked: one that comes and goes between two frames still lets go of what a
/// panel key holds. Both in one value, so no frame sees the one without the other.
#[derive(Default)]
pub(crate) struct WizardFlag(AtomicU8);

impl WizardFlag {
    const SHOWN: u8 = 1;
    const CAME_UP: u8 = 2;

    pub(crate) fn set(&self, shown: bool) {
        if shown {
            self.0.fetch_or(Self::SHOWN | Self::CAME_UP, Ordering::SeqCst);
        } else {
            self.0.fetch_and(!Self::SHOWN, Ordering::SeqCst);
        }
    }

    pub(crate) fn shown(&self) -> bool {
        self.0.load(Ordering::SeqCst) & Self::SHOWN != 0
    }

    /// Whether it came up since the last time this was asked.
    fn came_up(&self) -> bool {
        self.0.fetch_and(!Self::CAME_UP, Ordering::SeqCst) & Self::CAME_UP != 0
    }
}

/// What the settings give running panels.
pub(crate) trait PanelOrders {
    fn set_config(&self, config: SurfaceConfig);
    fn set_encoder_step(&self, hz: u64);
    fn set_icon_dir(&self, dir: std::path::PathBuf);
    /// Something the frames read changed: the next frame comes at once.
    fn wake(&self);
}

/// What the app set for its panels, kept by the bridge: each setting is given to the panels at their
/// start (`start`) and to running ones when it is set, from here, so none is kept and not given.
pub(crate) struct PanelSettings {
    config: Mutex<Option<SurfaceConfig>>,
    encoder_hz: Mutex<u64>,
    without_controls: Arc<WizardFlag>,
    icon_dir: Mutex<Option<std::path::PathBuf>>,
    /// Held over a setting set and told, and over the panels' start (`set_with`, `starting`).
    gate: Mutex<()>,
}

impl Default for PanelSettings {
    fn default() -> Self {
        Self {
            config: Mutex::default(),
            encoder_hz: Mutex::new(sdr_remote_logic::radio_function::ENCODER_STEP_HZ),
            without_controls: Arc::default(),
            icon_dir: Mutex::default(),
            gate: Mutex::default(),
        }
    }
}

impl PanelSettings {
    /// A setting set and given to the panels `running` finds, as one step against their start
    /// (`starting`): either the start reads it, or the panels it started are told. `running` is
    /// asked under the gate too.
    pub(crate) fn set_with<R, P: PanelOrders>(&self, running: impl FnOnce() -> Option<Arc<P>>, set: impl FnOnce(&Self, Option<&dyn PanelOrders>) -> R) -> R {
        let _gate = self.gate.lock().unwrap_or_else(|e| e.into_inner());
        let running = running();
        set(self, running.as_deref().map(|p| p as &dyn PanelOrders))
    }

    /// The panels' start, with no setting set in between (`set_with`). It takes a lock or two for a
    /// moment and starts their thread; nothing under it waits on a device or a thread.
    pub(crate) fn starting<R>(&self, start: impl FnOnce(&Self) -> R) -> R {
        let _gate = self.gate.lock().unwrap_or_else(|e| e.into_inner());
        start(self)
    }

    /// What the frames read of the wizard themselves (`PanelShared::without_controls`).
    pub(crate) fn without_controls(&self) -> Arc<WizardFlag> {
        Arc::clone(&self.without_controls)
    }

    /// Panels that just started get every setting kept.
    pub(crate) fn start(&self, panels: &dyn PanelOrders) {
        if let Some(config) = self.config.lock().unwrap().clone() {
            panels.set_config(config);
        }
        panels.set_encoder_step(*self.encoder_hz.lock().unwrap());
        if let Some(dir) = self.icon_dir.lock().unwrap().clone() {
            panels.set_icon_dir(dir);
        }
        panels.wake();
    }

    /// Where the app keeps its copy of the pictures: `ICON_DIR` in `home`, the app's own files. The
    /// panels read it from then on, also when its content is replaced (`panel_icons`).
    pub(crate) fn set_icon_home(&self, home: &std::path::Path, running: Option<&dyn PanelOrders>) -> std::path::PathBuf {
        let dir = home.join(sdr_remote_logic::panel_icons::ICON_DIR);
        *self.icon_dir.lock().unwrap() = Some(dir.clone());
        if let Some(p) = running {
            p.set_icon_dir(dir.clone());
        }
        dir
    }

    pub(crate) fn set_config(&self, config: SurfaceConfig, running: Option<&dyn PanelOrders>) {
        *self.config.lock().unwrap() = Some(config.clone());
        if let Some(p) = running {
            p.set_config(config);
        }
    }

    pub(crate) fn encoder_step(&self) -> u64 {
        *self.encoder_hz.lock().unwrap()
    }

    /// One of `ENCODER_STEPS`; another is not taken and the step stays.
    pub(crate) fn set_encoder_step(&self, hz: u64, running: Option<&dyn PanelOrders>) -> bool {
        if !is_knob_step(hz) {
            log::warn!("Panels: a knob step of {hz} Hz is not one of the list; the step stays");
            return false;
        }
        *self.encoder_hz.lock().unwrap() = hz;
        if let Some(p) = running {
            p.set_encoder_step(hz);
        }
        log::info!("Panels: a knob click tunes {}", sdr_remote_logic::radio_function::encoder_step_label(hz));
        true
    }

    /// The wizard came or went. The frames see it at the next press and at the next frame, which
    /// comes at once.
    pub(crate) fn set_without_controls(&self, shown: bool, running: Option<&dyn PanelOrders>) {
        self.without_controls.set(shown);
        if let Some(p) = running {
            p.wake();
        }
    }
}

/// Wakes the frame thread: an input, a module that came or went, an order.
#[derive(Default)]
struct Waker {
    woken: Mutex<bool>,
    cv: Condvar,
}

impl Waker {
    fn wake(&self) {
        *self.woken.lock().unwrap() = true;
        self.cv.notify_one();
    }

    fn wait(&self, at_most: Duration) {
        let guard = self.woken.lock().unwrap();
        let (mut guard, _) = self.cv.wait_timeout_while(guard, at_most, |w| !*w).unwrap();
        *guard = false;
    }
}

/// How often a frame runs while modules are there, and while none is.
const FRAME_EVERY: Duration = Duration::from_millis(50);
const IDLE_FRAME_EVERY: Duration = Duration::from_millis(500);

/// The panels of the app, from `start` on: the modules, and the thread of the frames.
pub(crate) struct Panels {
    devices: PanelDevices,
    orders: std_mpsc::Sender<Order>,
    waker: Arc<Waker>,
    /// The paths of each panel the app found, by serial (`PanelDevices::stop_the_ones_away`).
    present: Mutex<HashMap<String, HashSet<String>>>,
    font: Option<Arc<ab_glyph::FontVec>>,
}

impl Panels {
    pub(crate) fn start(shared: PanelShared, ptt: Arc<PhonePtt>, listener: Box<dyn PanelListener>, lang: Lang) -> Self {
        let waker = Arc::new(Waker::default());
        let wake = Arc::clone(&waker);
        let (devices, events) = PanelDevices::new(Arc::new(move || wake.wake()));
        let (orders, orders_rx) = std_mpsc::channel();
        let font = sdr_remote_logic::panel_device::screen_font().map(Arc::new);
        if font.is_none() {
            log::warn!("Panels: no font for the screens; they stay as they are");
        }
        let host = PhonePanels::new(shared, devices.clone(), ptt, Some(listener), lang);
        let frames = Arc::clone(&waker);
        let spawned = std::thread::Builder::new().name("panels".into()).spawn(move || run(host, events, orders_rx, frames));
        if let Err(e) = spawned {
            log::warn!("Panels: the frames could not start: {e}");
        }
        log::info!("Panels: started");
        Panels { devices, orders, waker, present: Mutex::default(), font }
    }

    fn order(&self, order: Order) {
        let _ = self.orders.send(order);
        self.waker.wake();
    }

    pub(crate) fn set_language(&self, lang: Lang) {
        self.order(Order::Language(lang));
    }

    /// Whether a device is worth opening: a panel ThetisLink works, with a serial that can be
    /// stored, not open already (`attached` asks the same).
    pub(crate) fn wanted(&self, vendor: u16, product: u16, serial: &str) -> bool {
        if self.devices.stopping() {
            return false;
        }
        match masterhub::known(vendor, product) {
            Known::Module(m) => SurfaceConfig::storable(m.device(), serial, "x") && !self.devices.is_open(serial),
            Known::Unknown | Known::NotOurs => false,
        }
    }

    /// A device the app found and opened: started when it is a panel ThetisLink works and not
    /// open already. False: the app lets it go (the link is closed here).
    pub(crate) fn attached(&self, vendor: u16, product: u16, serial: String, path: String, link: Box<dyn PanelUsbLink>) -> bool {
        let mut link = UsbLink::new(link, &serial);
        // The panels stopped (a frame fell over): nothing is started any more.
        if self.devices.stopping() {
            return false;
        }
        let module = match masterhub::known(vendor, product) {
            Known::Module(m) => m,
            Known::Unknown => {
                log::info!("Panels: a panel {vendor:04x}:{product:04x} is not known here; left out");
                return false;
            }
            Known::NotOurs => return false,
        };
        link.report = module.input_report_len();
        if !SurfaceConfig::storable(module.device(), &serial, "x") {
            log::warn!("Panels: {} {vendor:04x}:{product:04x} has no serial that can be stored ({serial:?}); left out", module.name());
            return false;
        }
        self.present.lock().unwrap().entry(serial.clone()).or_default().insert(path.clone());
        if self.devices.is_open(&serial) {
            log::info!("Panels: {} {serial} is open already", module.name());
            return false;
        }
        log::info!("Panels: {} {vendor:04x}:{product:04x} {serial} appeared on {path}", module.name());
        self.devices.start(serial, module, path, link, self.font.clone());
        // The handshake took a while: a panel pulled out in it was not open yet to be stopped.
        self.devices.stop_the_ones_away(&self.present.lock().unwrap());
        true
    }

    /// A device the app found went (`USB_DEVICE_DETACHED`): a panel on it stops, and what it holds
    /// is let go (its `Gone`).
    pub(crate) fn detached(&self, path: &str) {
        let mut present = self.present.lock().unwrap();
        for paths in present.values_mut() {
            paths.remove(path);
        }
        present.retain(|_, p| !p.is_empty());
        self.devices.stop_the_ones_away(&present);
    }
}

impl Panels {
    /// The panels stop: their modules let go, and the frames end with what a panel key holds. Also
    /// while a handshake still holds the panels (`attached`), so the app's shutdown need not wait.
    pub(crate) fn stop(&self) {
        self.devices.stop();
        self.waker.wake();
    }
}

impl PanelOrders for Panels {
    fn set_config(&self, config: SurfaceConfig) {
        self.order(Order::Config(config));
    }
    fn set_encoder_step(&self, hz: u64) {
        self.order(Order::EncoderStep(hz));
    }
    fn set_icon_dir(&self, dir: std::path::PathBuf) {
        self.order(Order::Icons(dir));
    }
    fn wake(&self) {
        self.waker.wake();
    }
}

impl Drop for Panels {
    fn drop(&mut self) {
        self.stop();
    }
}

/// What the bridge ordered since the last frame, in its order, before the frame: the one way a
/// setting reaches the frames.
fn take_orders(host: &mut PhonePanels, orders: &std_mpsc::Receiver<Order>) {
    while let Ok(order) = orders.try_recv() {
        host.order(order);
    }
}

/// The frames, until the panels stop. A frame that falls over stops the panels, and what a panel
/// key holds goes with them: a thread that is gone can no longer let go of it.
fn run(host: PhonePanels, events: std_mpsc::Receiver<PanelEvent>, orders: std_mpsc::Receiver<Order>, waker: Arc<Waker>) {
    let ptt = Arc::clone(&host.ptt);
    let devices = host.devices.clone();
    let listener = Arc::clone(&host.listener);
    let shared = host.shared.clone();
    let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || frames(host, events, orders, waker)));
    // The PTT first: letting go waits for nothing else.
    if ran.is_err() {
        let held = ptt.surface_held();
        ptt.surface_gone();
        devices.stop();
        log::warn!("Panels: the frames stopped on a fault; the panels stop, their PTT released (thetis={} yaesu1={} yaesu2={})", held[0], held[1], held[2]);
        if let Some(l) = listener.as_deref() {
            l.ptt_changed();
        }
    }
    // However the frames ended, no panel shows RX1's spectrum any more.
    panels_spectrum_gone(&shared);
}

/// The panels are gone: their wish for RX1's spectrum goes with them, the app's stays
/// (`PhoneLocal::spectrum_wanted`).
fn panels_spectrum_gone(shared: &PanelShared) {
    let mut held = shared.held.0.lock().unwrap_or_else(|e| e.into_inner());
    let mut local = shared.local.lock().unwrap_or_else(|e| e.into_inner());
    local.spectrum_panel = false;
    if local.spectrum_wanted() != local.spectrum_asked {
        log::info!("Panels: gone, RX1's spectrum no longer asked for by them (app {})", local.spectrum_app);
        let wanted = local.spectrum_wanted();
        phone_send(&shared.tx, &mut held, &mut local, Command::EnableSpectrum(wanted));
    }
}

fn frames(mut host: PhonePanels, events: std_mpsc::Receiver<PanelEvent>, orders: std_mpsc::Receiver<Order>, waker: Arc<Waker>) {
    loop {
        if host.devices.stopping() {
            // What a panel key holds goes with the panels.
            host.release_ptt("the panels stopped");
            host.tell_ptt();
            log::info!("Panels: stopped");
            return;
        }
        take_orders(&mut host, &orders);
        let next = host.frame(&events);
        let every = if host.modules.is_empty() { IDLE_FRAME_EVERY } else { FRAME_EVERY };
        waker.wait(next.map_or(every, |n| n.min(every)));
    }
}

/// The app as the front-end of its panels: every field a panel reads (`RadioFields`), the layout,
/// the state of the panels, and the app's PTT.
pub(crate) struct PhonePanels {
    f: RadioFields,
    shared: PanelShared,
    devices: PanelDevices,
    ptt: Arc<PhonePtt>,
    listener: Arc<Option<Box<dyn PanelListener>>>,
    /// The PTT a panel key holds changed in this frame: the app is told at its end.
    ptt_changed: bool,
    state: RadioState,
    session: Option<u64>,
    names: RadioNames,
    lang: Lang,
    config: SurfaceConfig,
    groups: GroupsOn,
    layers: HashMap<String, String>,
    modules: Vec<(String, Module, bool)>,
    memory: PanelMemory,
    setup_choices: HashMap<(String, String), bool>,
    started: HashSet<String>,
    /// The pictures for the keys, from the app's copy once it said where that is.
    icons: sdr_remote_logic::panel_icons::IconShelf,
    /// What each band keeps (`band_memory`), and the file it is kept in, beside the pictures.
    bands: sdr_remote_logic::band_memory::BandMemories,
    band_file: Option<std::path::PathBuf>,
    /// How often the app had told each value of RX1's view when this frame took it into `f`
    /// (`PhoneLocal::view_told`): a step on a value told since rests on one that is gone.
    view_told_taken: [u32; SpectrumValue::COUNT],
    /// RX1's zoom and pan in `PhoneLocal` when this frame took them, as bits, and whether zoom
    /// below 2x was allowed: the app's own slider sends them at once (`command_sent`) and tells them
    /// after, so its count is not enough, and the limit bounds a zoom step as they do.
    view_zoom_pan_taken: (u32, u32, bool),
    /// The zoom and pan steps a panel took in this frame, each its command and its tell together:
    /// sent at the frame's end, told only as its own command went.
    view_steps: Vec<ViewStep>,
    /// RX1's spectrum the state carries, and when it came: a panel's screen says when none came.
    spectrum_came: Option<(u16, Instant)>,
    /// RX1's full-band row the state carries, and when it came: a panel's waterfall lays it under
    /// its rows only while it is of now (`full_row::RowLive`).
    full_row_came: Option<(u16, Instant)>,
    /// How often the band file was written (`band_switched`).
    #[cfg(test)]
    band_writes: u32,
    blink_from: Instant,
    /// What the panels asked to send in this frame, sent at its end (`phone_send`).
    queue: Vec<Command>,
    /// The longest a frame held the screens' way out (`held`), said each time it grew past
    /// `HELD_SAID_FROM`: a screen's PTT waits that long.
    held_longest: Duration,
    #[cfg(test)]
    fall_over: bool,
    /// What the app does after a frame's events and before its commands go.
    #[cfg(test)]
    after_events: Option<Box<dyn FnOnce(&mut PhoneLocal) + Send>>,
    /// What the app does inside a panel's steps, after each was found steppable: the first for the
    /// first `view_set` of the frame, the next for the next.
    #[cfg(test)]
    in_step: Vec<Box<dyn FnOnce(&mut PhoneLocal) + Send>>,
    /// What happens before each zoom or pan step's command goes, given its place in the frame and
    /// the phone's view as it is then.
    #[cfg(test)]
    before_view_send: Option<Box<dyn FnMut(usize, &PhoneLocal) + Send>>,
}

/// A zoom or pan step of a panel: the command it sends and the tell that goes with it.
#[derive(Debug, Clone, Copy)]
struct ViewStep {
    pan: bool,
    value: f32,
    /// The app's count the step rests on (`PanelListener::spectrum_set`).
    app_told: u32,
}

impl ViewStep {
    fn what(self) -> SpectrumValue {
        if self.pan {
            SpectrumValue::Pan
        } else {
            SpectrumValue::Zoom
        }
    }
    fn command(self) -> Command {
        if self.pan {
            Command::SetSpectrumPan(self.value)
        } else {
            Command::SetSpectrumZoom(self.value)
        }
    }
}

/// The opacity of the fill under a panel's spectrum line: the phone's own spectrum's
/// (`SpectrumView.kt`), so a panel looks as the app's screen.
const PHONE_SPECTRUM_FILL: f32 = 0.15;

/// The most bins of RX1's spectrum the phone asks for, as every place in the app that turns it on
/// (`setSpectrumMaxBins`): a panel draws at most 800 columns.
const PHONE_SPECTRUM_MAX_BINS: u16 = 2048;

/// The file the phone keeps its band memory in (`band_memory::text`).
const BAND_FILE: &str = "thetislink-bands.conf";

/// Where the band memory is kept: in the app's own files, where `set_icon_home` put the pictures'
/// folder (`ICON_DIR` in home).
fn band_file_beside(icon_dir: &std::path::Path) -> Option<std::path::PathBuf> {
    icon_dir.parent().map(|home| home.join(BAND_FILE))
}

/// From how long a frame's hold on the screens' way out is said in the log: low enough that the
/// field log shows the longest, which should stay under 2 ms with three panels.
const HELD_SAID_FROM: Duration = Duration::from_micros(200);

/// The limits of the app's spectrum sliders (`SpectrumControls`), which a panel keeps to as well;
/// the app's own, narrower in pan and wider in contrast than the desktop's. Its toets holds them to
/// the sliders.
pub(crate) struct PhoneViewLimits {
    pub zoom_least: f32,
    pub zoom_most: f32,
    /// The share of the half view a pan may move at a zoom: `(0.5 - 0.5 / zoom) * pan_share`.
    pub pan_share: f32,
    pub ref_db: std::ops::RangeInclusive<f32>,
    pub range_db: std::ops::RangeInclusive<f32>,
    pub contrast: std::ops::RangeInclusive<f32>,
}

pub(crate) const PHONE_VIEW: PhoneViewLimits = PhoneViewLimits {
    zoom_least: 2.0,
    zoom_most: 1024.0,
    pan_share: 0.05,
    ref_db: -90.0..=0.0,
    range_db: 20.0..=130.0,
    contrast: 0.1..=10.0,
};

impl PhonePanels {
    /// Whether a panel can set this spectrum's view: RX1's, once the app told it (a zoom of 0 is
    /// none yet), so a first turn does not step from nothing.
    fn view_known(&self, rx2: bool) -> bool {
        let known = !rx2 && self.f.spectrum_zoom > 0.0;
        if !rx2 && !known {
            log::info!("Panels: RX1's spectrum view not told by the app yet, not set");
        }
        known
    }

    /// Whether a panel can step this value of RX1's view: known, and not told by the app since this
    /// frame took it, for a step from the value before would put back one the app has left. Asked
    /// before the step sends, keeps or tells anything.
    fn view_steppable(&self, rx2: bool, what: SpectrumValue) -> bool {
        if !self.view_known(rx2) {
            return false;
        }
        let moved = self.view_moved_by_app(&self.shared.local.lock().unwrap_or_else(|e| e.into_inner()), what);
        if moved {
            log::info!("Panels: RX1's spectrum {what:?} told by the app in this frame, the panel's step not taken");
        }
        !moved
    }

    /// Whether the app changed what a step of this value rests on since this frame took it: the
    /// value itself, and for zoom and pan both, for each bounds the other (a zoom clamps the pan,
    /// the zoom sets the pan's limit). Asked before a step and again before its commands go.
    fn view_moved_by_app(&self, local: &PhoneLocal, what: SpectrumValue) -> bool {
        let rests_on: &[SpectrumValue] = match what {
            SpectrumValue::Zoom | SpectrumValue::Pan => &[SpectrumValue::Zoom, SpectrumValue::Pan],
            SpectrumValue::Ref => &[SpectrumValue::Ref],
            SpectrumValue::Range => &[SpectrumValue::Range],
            SpectrumValue::Contrast => &[SpectrumValue::Contrast],
        };
        rests_on.iter().any(|&w| local.view_told[w as usize] != self.view_told_taken[w as usize])
            || (rests_on.len() == 2 && Self::zoom_pan_of(local) != self.view_zoom_pan_taken)
    }

    /// What a zoom or pan step rests on besides the counts: both values as bits, and the limit.
    fn zoom_pan_of(local: &PhoneLocal) -> (u32, u32, bool) {
        (local.spectrum_zoom.to_bits(), local.spectrum_pan.to_bits(), local.view.allow_zoom_below_2x)
    }

    /// The values of RX1's view as a panel set them, as one step: kept where the app's screen tells
    /// them (zoom and pan by their commands, `phone_send`), so a value the app changed meanwhile
    /// stays; and told to the app to show. Asked again under the lock it writes with, so nothing
    /// the app tells between the check and the write is put back. A zoom or pan becomes an item
    /// (`view_steps`) only when taken here: its command and its tell go at the frame's end, the
    /// tell only as that command went. All of `whats` are taken or none (a zoom and the pan it
    /// clamps, `midi_set_zoom`); none taken, the frame's copy is the app's again, so a later step
    /// of this frame does not rest on a value that never went.
    fn view_set(&mut self, whats: &[SpectrumValue]) {
        let value_of = |f: &RadioFields, what: SpectrumValue| match what {
            SpectrumValue::Zoom => f.spectrum_zoom,
            SpectrumValue::Pan => f.spectrum_pan,
            SpectrumValue::Ref => f.spectrum_ref_db,
            SpectrumValue::Range => f.spectrum_range_db,
            SpectrumValue::Contrast => f.waterfall_contrast,
        };
        let taken: Vec<(SpectrumValue, f32, u32)> = {
            let mut local = self.shared.local.lock().unwrap_or_else(|e| e.into_inner());
            #[cfg(test)]
            if !self.in_step.is_empty() {
                self.in_step.remove(0)(&mut local);
            }
            if let Some(&what) = whats.iter().find(|&&what| self.view_moved_by_app(&local, what)) {
                log::info!("Panels: RX1's spectrum {what:?} told by the app during the panel's step, not taken");
                // What a refused step rests on is the app's again: zoom and pan rest on each other.
                for &what in whats {
                    match what {
                        SpectrumValue::Zoom | SpectrumValue::Pan => (self.f.spectrum_zoom, self.f.spectrum_pan) = (local.spectrum_zoom, local.spectrum_pan),
                        SpectrumValue::Ref => self.f.spectrum_ref_db = local.view.ref_db,
                        SpectrumValue::Range => self.f.spectrum_range_db = local.view.range_db,
                        SpectrumValue::Contrast => self.f.waterfall_contrast = local.view.contrast,
                    }
                }
                return;
            }
            whats
                .iter()
                .map(|&what| {
                    let value = value_of(&self.f, what);
                    match what {
                        SpectrumValue::Zoom | SpectrumValue::Pan => {}
                        SpectrumValue::Ref => (local.view.ref_db, local.view.auto_ref) = (value, false),
                        SpectrumValue::Range => local.view.range_db = value,
                        SpectrumValue::Contrast => local.view.contrast = value,
                    }
                    // The count this step rests on: one the app told after it makes it older, there too.
                    (what, value, self.view_told_taken[what as usize])
                })
                .collect()
        };
        for (what, value, app_told) in taken {
            match what {
                SpectrumValue::Zoom | SpectrumValue::Pan => self.view_steps.push(ViewStep { pan: what == SpectrumValue::Pan, value, app_told }),
                SpectrumValue::Ref | SpectrumValue::Range | SpectrumValue::Contrast => {
                    if let Some(l) = self.listener.as_deref() {
                        l.spectrum_set(what, value, app_told);
                    }
                }
            }
        }
    }

    fn new(shared: PanelShared, devices: PanelDevices, ptt: Arc<PhonePtt>, listener: Option<Box<dyn PanelListener>>, lang: Lang) -> Self {
        // The tuning step of a knob until the app gives its setting (`Order::EncoderStep`).
        let f = RadioFields { midi_encoder_hz: sdr_remote_logic::radio_function::ENCODER_STEP_HZ, ..RadioFields::default() };
        PhonePanels {
            f,
            shared,
            devices,
            ptt,
            listener: Arc::new(listener),
            ptt_changed: false,
            state: RadioState::default(),
            session: None,
            names: RadioNames::of([None, None]),
            lang,
            config: SurfaceConfig::parse("").0,
            groups: GroupsOn::default(),
            layers: HashMap::new(),
            modules: Vec::new(),
            memory: PanelMemory::default(),
            setup_choices: HashMap::new(),
            started: HashSet::new(),
            icons: sdr_remote_logic::panel_icons::IconShelf::default(),
            bands: Default::default(),
            band_file: None,
            view_told_taken: [0; SpectrumValue::COUNT],
            view_zoom_pan_taken: (0, 0, false),
            view_steps: Vec::new(),
            spectrum_came: None,
            full_row_came: None,
            #[cfg(test)]
            band_writes: 0,
            blink_from: Instant::now(),
            queue: Vec::new(),
            held_longest: Duration::ZERO,
            #[cfg(test)]
            fall_over: false,
            #[cfg(test)]
            after_events: None,
            #[cfg(test)]
            in_step: Vec::new(),
            #[cfg(test)]
            before_view_send: None,
        }
    }

    fn order(&mut self, order: Order) {
        match order {
            Order::Config(config) => {
                // What a key held means may be another now: it lets go, as on the desktop when a
                // mapping changes.
                self.config = config;
                for (serial, module, _) in self.modules.clone() {
                    self.config.know(&serial, module);
                }
                self.release_ptt("the panel file changed");
            }
            Order::Language(lang) => self.lang = lang,
            Order::EncoderStep(hz) => self.f.midi_encoder_hz = hz,
            Order::Icons(dir) => {
                log::info!("Panels: the pictures for the keys are read from {}", dir.display());
                self.band_file = band_file_beside(&dir);
                self.bands = match self.band_file.as_deref().map(std::fs::read_to_string) {
                    Some(Ok(text)) => sdr_remote_logic::band_memory::read_text(&text),
                    _ => Default::default(),
                };
                log::info!("Panels: {} bands remembered", self.bands.len());
                self.icons = sdr_remote_logic::panel_icons::IconShelf::watching(dir, sdr_remote_logic::panel_icons::LOOK_EVERY);
            }
        }
    }

    /// One frame: the fields of now, the events, what the modules should show, and what the panels
    /// set and send. Returns when the next is wanted sooner than usual.
    fn frame(&mut self, events: &std_mpsc::Receiver<PanelEvent>) -> Option<Duration> {
        let state = self.shared.state.borrow().clone();
        // The screens' way out (`held`) is held only to take the fields and to give back and send
        // what the panels did, not over the events and the modules' output: a screen's PTT waits
        // that long at most. What a screen sent in between stays (`keep` writes only what a panel
        // changed).
        let held_lock = Arc::clone(&self.shared.held);
        let mut held = held_lock.0.lock().unwrap_or_else(|e| e.into_inner());
        let held_from = Instant::now();
        #[cfg(test)]
        if self.fall_over {
            panic!("a frame falls over");
        }
        held.follow(&state, Instant::now());
        {
            let local = self.shared.local.lock().unwrap_or_else(|e| e.into_inner());
            self.f.take(&state, &held, &local);
            self.view_told_taken = local.view_told;
            self.view_zoom_pan_taken = Self::zoom_pan_of(&local);
        }
        drop(held);
        let mut took = held_from.elapsed();
        let taken = self.f.clone();
        self.names = RadioNames::of_radios(state.radios_known, [state.yaesu_configured, state.yaesu2_configured], [state.yaesu_model, state.yaesu2_model]);
        let new_session = self.session.replace(state.session_generation).is_some_and(|s| s != state.session_generation);
        let link_went = self.state.connected && !state.connected;
        // A new session's spectrum is new whatever its number: the server counts again.
        if new_session {
            self.spectrum_came = None;
            self.full_row_came = None;
        }
        if !state.spectrum_bins.is_empty() && self.spectrum_came.is_none_or(|(sequence, _)| sequence != state.spectrum_sequence) {
            self.spectrum_came = Some((state.spectrum_sequence, Instant::now()));
        }
        if !state.full_spectrum_bins.is_empty() && self.full_row_came.is_none_or(|(sequence, _)| sequence != state.full_spectrum_sequence) {
            self.full_row_came = Some((state.full_spectrum_sequence, Instant::now()));
        }
        self.state = state;
        if new_session {
            panel_frame::new_session(self);
        }
        // The link went: there is no transmitter to hold, and a key held over it holds nothing
        // when it comes back, as on the desktop (`release_all_ptt`). A server without a password
        // gives no new session to do it.
        if link_went {
            self.release_ptt("the link went");
        }
        if self.shared.without_controls.came_up() {
            self.release_ptt("a screen without controls is up");
        }
        let before = panel_frame::before_events(self);
        while let Ok(event) = events.try_recv() {
            panel_frame::event(self, event);
        }
        let after = panel_frame::after_events(self);
        let spectrum_shown = sdr_remote_logic::panel_spectrum::panel_wants_spectrum(self, sdr_remote_surface::Receiver::Rx1);
        // The levels of this frame for the level functions, as the desktop's (`surface_levels_take`).
        let mut levels = std::mem::take(&mut self.f.levels);
        levels.take(|f| self.panel_level(f), Instant::now());
        self.f.levels = levels;
        self.icons.refresh();
        panel_output::update(self);
        // What the panels set holds as a screen's would, and goes out after.
        let mut held = held_lock.0.lock().unwrap_or_else(|e| e.into_inner());
        let held_from = Instant::now();
        self.f.keep(&taken, &mut held);
        let mut local = self.shared.local.lock().unwrap_or_else(|e| e.into_inner());
        #[cfg(test)]
        if let Some(app) = self.after_events.take() {
            app(&mut local);
        }
        // RX1's spectrum comes while a panel's screen shows it, as for the app's screen.
        local.spectrum_panel = spectrum_shown;
        if local.spectrum_wanted() != local.spectrum_asked {
            log::info!("Panels: RX1's spectrum {} (app {}, panel {spectrum_shown})", if local.spectrum_wanted() { "asked for" } else { "no longer asked for" }, local.spectrum_app);
            // With the app's limit on its size, which the engine's own is far above.
            if local.spectrum_wanted() {
                self.queue.push(Command::SetSpectrumMaxBins(PHONE_SPECTRUM_MAX_BINS));
            }
            self.queue.push(Command::EnableSpectrum(local.spectrum_wanted()));
        }
        // A zoom or pan the app sent or told since the frame took it is newer than a panel's step
        // of this frame, which waited here: the app's stays in the radio too. Decided once, before
        // the panel's own zoom moves what the pan would be compared with.
        let view_moved = self.view_moved_by_app(&local, SpectrumValue::Zoom);
        // The panels' commands, then each zoom or pan step with its own command: a step is told
        // after, only as that command went.
        let steps = std::mem::take(&mut self.view_steps);
        let commands = self.queue.drain(..).map(|c| (c, None)).chain(steps.into_iter().map(|s| (s.command(), Some(s))));
        let mut view_tells = Vec::new();
        let mut _view_at = 0;
        for (command, step) in commands {
            if let Some(step) = step {
                if view_moved {
                    let what = if step.pan { "pan" } else { "zoom" };
                    log::info!("Panels: RX1's spectrum zoom or pan changed by the app in this frame, the panel's {what} not sent");
                    continue;
                }
                #[cfg(test)]
                if let Some(before) = self.before_view_send.as_mut() {
                    before(_view_at, &local);
                }
                _view_at += 1;
            }
            if phone_send(&self.shared.tx, &mut held, &mut local, command) {
                view_tells.extend(step);
            }
        }
        drop(local);
        drop(held);
        if let Some(l) = self.listener.as_deref() {
            for step in view_tells {
                l.spectrum_set(step.what(), step.value, step.app_told);
            }
        }
        took = took.max(held_from.elapsed());
        if took > self.held_longest {
            self.held_longest = took;
            if took >= HELD_SAID_FROM {
                log::info!("Panels: a frame held the screens' commands for {} us, the longest yet", took.as_micros());
            }
        }
        self.tell_ptt();
        match (before, after) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    /// Every PTT a panel key holds goes (the panels' way out, `PhonePtt::surface_gone`), and an
    /// Ultrabeam frequency being chosen with it, as on the desktop.
    fn release_ptt(&mut self, why: &str) {
        self.f.ub_chosen = None;
        self.memory.ptt.clear();
        let held = self.ptt.surface_held();
        log::info!("Panels: {why}, their PTT released (thetis={} yaesu1={} yaesu2={})", held[0], held[1], held[2]);
        let before = self.ptt.asking();
        self.ptt.surface_gone();
        self.ptt_changed |= self.ptt.asking() != before;
    }

    fn tell_ptt(&mut self) {
        if std::mem::take(&mut self.ptt_changed) {
            if let Some(l) = self.listener.as_deref() {
                l.ptt_changed();
            }
        }
    }

    /// The text of a panel's screen in the app's language: the desktop's words (`app.yml`, its
    /// test holds them to these).
    fn text(&self, key: PanelText) -> String {
        let [en, nl, de, fr] = key.words();
        self.lang.pick(en, nl, de, fr)
    }
}

/// The words a panel's screen has of its own.
#[derive(Clone, Copy)]
enum PanelText {
    NotAvailable,
    Base,
    InUse,
}

impl PanelText {
    /// In English, Dutch, German and French; the keys of the desktop's `app.yml`.
    #[cfg(test)]
    const ALL: [(PanelText, &'static str); 3] =
        [(PanelText::NotAvailable, "screen_not_available"), (PanelText::Base, "screen_layer_base"), (PanelText::InUse, "screen_amplitec_in_use")];

    fn words(self) -> [&'static str; 4] {
        match self {
            PanelText::NotAvailable => ["Not available", "Niet beschikbaar", "Nicht verfügbar", "Non disponible"],
            PanelText::Base => ["Base", "Basis", "Basis", "Base"],
            PanelText::InUse => ["In use", "Al in gebruik", "Belegt", "Déjà utilisé"],
        }
    }
}

macro_rules! view_fields {
    ($(($get:ident $(, $set:ident)?): $t:ty),* $(,)?) => {
        $( fn $get(&self) -> $t { self.f.$get } )*
    };
}

macro_rules! host_setters {
    ($(($get:ident, $set:ident): $t:ty),* $(,)?) => {
        $( fn $set(&mut self, value: $t) { self.f.$get = value; } )*
    };
}

impl RadioView for PhonePanels {
    sdr_remote_logic::with_all_radio_fields!(view_fields);

    fn tuners_live(&self) -> &[TunerLive] {
        self.f.tuners_live()
    }
    fn tuner_choice(&self) -> Option<&(u8, String)> {
        self.f.tuner_choice()
    }
    fn rf2k_tuner_setup(&self) -> &str {
        self.f.rf2k_tuner_setup()
    }
    fn amplitec_labels(&self) -> &str {
        self.f.amplitec_labels()
    }
    fn window_open(&self, f: RadioFunction) -> Option<bool> {
        self.f.window_open(f)
    }
    fn window_usable(&self, f: RadioFunction) -> Option<bool> {
        self.f.window_usable(f)
    }
    fn record_usable(&self) -> bool {
        self.f.record_usable()
    }
    fn play_usable(&self) -> bool {
        self.f.play_usable()
    }
    fn source_level(&self, f: RadioFunction) -> Option<f32> {
        self.f.source_level(f)
    }
    fn mic_level(&self, target: u8) -> f32 {
        self.f.mic_level(target)
    }
    fn panel_levels(&self) -> &PanelLevels {
        self.f.panel_levels()
    }
    fn view_span_hz(&self, rx2: bool) -> f64 {
        self.f.view_span_hz(rx2)
    }
    fn vrx_view_span_hz(&self, vrx: u8) -> f64 {
        self.f.vrx_view_span_hz(vrx)
    }
    fn normal_text(&self) -> String {
        self.f.normal_text()
    }
    fn front_end_lacks(&self, f: RadioFunction) -> bool {
        phone_lacks(f)
    }
}

impl RadioHost for PhonePanels {
    sdr_remote_logic::with_radio_host_fields!(host_setters);

    fn set_tuner_choice(&mut self, value: Option<(u8, String)>) {
        self.f.tuner_choice = value;
    }
    fn set_surface_amplitec_in_use(&mut self, value: [Option<(u8, u8)>; 2]) {
        self.f.surface_amplitec_in_use = value;
    }
    fn set_surface_tuner_turned_at(&mut self, value: Option<Instant>) {
        self.f.surface_tuner_turned_at = value;
    }
    fn set_surface_ub_element(&mut self, value: u8) {
        self.f.surface_ub_element = value;
    }
    fn set_tuner_edit(&mut self, value: Option<TunerEdit>) {
        self.f.tuner_edit = value;
    }
    fn send(&mut self, command: Command) {
        self.queue.push(command);
    }
    // A PTT of a panel goes through `panel_ptt`; this is MIDI's, which the app does not run here.
    fn midi_ptt(&mut self, _target: u8, _pressed: bool) {}
    fn freq_steps(&self) -> &'static [u64] {
        sdr_remote_logic::radio_function::FREQ_STEPS
    }
    // The band keys and the audio switches are not there on the phone (`phone_lacks`).
    fn band_memory(&self, band: &str) -> Option<sdr_remote_logic::band_memory::BandMemory> {
        self.bands.get(band).copied()
    }
    fn keep_band_memory(&mut self, band: &str, memory: sdr_remote_logic::band_memory::BandMemory) {
        self.bands.insert(band.to_string(), memory);
    }
    /// Kept in its file once per band switch, as the desktop keeps it in its settings file: written
    /// next to it and then put in its place, so a stop halfway leaves the old file whole.
    fn band_switched(&mut self) {
        if let Some(file) = &self.band_file {
            let next = file.with_extension("conf.new");
            let kept = std::fs::write(&next, sdr_remote_logic::band_memory::text(&self.bands)).and_then(|()| std::fs::rename(&next, file));
            match kept {
                Err(e) => log::warn!("Panels: the band memory could not be kept in {}: {e}", file.display()),
                #[cfg(test)]
                Ok(()) => self.band_writes += 1,
                #[cfg(not(test))]
                Ok(()) => {}
            }
        }
    }
    fn toggle_rx1_audio(&mut self) {}
    fn toggle_rx2_audio(&mut self) {}
    /// As the app's Yaesu switch: the app decides (`PanelListener::yaesu_audio_key`); the key shows
    /// it once the app has said so (`PhoneLocal::yaesu_listening`).
    fn toggle_yaesu_audio(&mut self, slot: u8) {
        log::info!("Panels: the Radio {} audio key", slot + 1);
        if let Some(l) = self.listener.as_deref() {
            l.yaesu_audio_key(slot);
        }
    }
    // No VRX on the phone (`phone_lacks`).
    fn toggle_vrx_audio(&mut self, _vrx: u8) {}
    fn vrx_step_mode(&mut self, _vrx: u8, _delta: i32) {}
    fn vrx_select_mode(&mut self, _vrx: u8, _mode: u8) {}
    fn vrx_copy_vfo(&mut self, _vrx: u8) {}
    fn vrx_step_filter(&mut self, _vrx: u8, _dir: sdr_remote_logic::filter_width::Step) {}
    fn vrx_view(&self, _vrx: u8) -> VrxView {
        VrxView { zoom: 1.0, ref_db: 0.0, range_db: 0.0 }
    }
    fn vrx_set_zoom(&mut self, _vrx: u8, _zoom: f32) {}
    fn vrx_set_ref(&mut self, _vrx: u8, _ref_db: f32) {}
    fn vrx_set_range(&mut self, _vrx: u8, _range_db: f32) {}
    fn midi_vrx_tune(&mut self, _vrx: u8, _delta: i8, _step_hz: u64) {}
    /// The same press as the app's TUNE button: the one button both share (`TuneButton`).
    fn toggle_thetis_tune(&mut self) {
        let acts = self.shared.tune.lock().unwrap().press(Instant::now(), Server::of(&self.state), Pa::of(&self.state));
        for a in acts {
            self.queue.push(a.command());
        }
    }
    /// While the phone transmits, its tail included, or someone else does: the server drops a mode
    /// change then. As the desktop's (`thetis_mode_locked` there); the phone counts a Yaesu it keys
    /// too.
    fn thetis_mode_locked(&self) -> bool {
        self.ptt.asking().is_some() || self.state.tx_window_open || self.f.other_tx
    }
    fn ub_track_vfo(&self) -> (u64, &'static str) {
        sdr_remote_logic::radio_state::ub_track_vfo(self)
    }
    fn rf2k_antenna_pair(&self) -> (u8, u8) {
        self.config.rf2k_antennas
    }
    // The windows, the recorder and the player are the desktop's (`phone_lacks`).
    /// The app's tabs are its windows (`phone_window`); the app decides what a key does.
    fn toggle_window(&mut self, f: RadioFunction) {
        let Some(w) = phone_window(f) else { return };
        log::info!("Panels: the {} key", f.config_key());
        if let Some(l) = self.listener.as_deref() {
            l.window_key(w.screen, w.radio);
        }
    }
    fn toggle_recording(&mut self) {}
    fn toggle_playback(&mut self) {}
    /// As the desktop's: the switch sent, and shown at once (`keep` holds it).
    fn yaesu_switch(&mut self, slot: u8, bit: u8) {
        let toggles = if slot == 1 { &mut self.f.yaesu2_feature_toggles } else { &mut self.f.yaesu_feature_toggles };
        let on = *toggles & (1 << bit) != 0;
        *toggles ^= 1 << bit;
        self.queue.push(Command::SetYaesuControl(slot, bit, if on { 0 } else { 1 }));
    }
    fn select_sdr_mode(&mut self, rx2: bool, mode: u8) {
        if rx2 {
            self.f.rx2_mode = mode;
            self.queue.push(Command::SetModeRx2(mode));
        } else {
            self.f.mode = mode;
            self.queue.push(Command::SetMode(mode));
        }
    }
    fn select_sdr_agc(&mut self, rx2: bool, agc: u8) {
        let id = if rx2 { sdr_remote_core::protocol::ControlId::Rx2AgcMode } else { sdr_remote_core::protocol::ControlId::AgcMode };
        if rx2 {
            self.f.rx2_agc_mode = agc;
        } else {
            self.f.agc_mode = agc;
        }
        self.queue.push(Command::SetControl(id, u16::from(agc)));
    }
    fn select_yaesu_mode(&mut self, slot: u8, mode: u8) {
        if slot == 1 {
            self.f.yaesu2_mode = mode;
            self.queue.push(Command::SetYaesu2Mode(mode));
        } else {
            self.f.yaesu_mode = mode;
            self.queue.push(Command::SetYaesuMode(mode));
        }
    }
    fn select_yaesu_level(&mut self, slot: u8, index: u8, value: u8) {
        let levels = if slot == 1 { &mut self.f.yaesu2_feature_levels } else { &mut self.f.yaesu_feature_levels };
        if let Some(l) = levels.get_mut(index as usize) {
            *l = value;
        }
        self.queue.push(Command::SetYaesuControl(slot, index, u16::from(value)));
    }
    // RX1's spectrum view, inside the limits of the app's sliders (`PHONE_VIEW`); RX2 has no
    // spectrum on the phone (`phone_lacks`).
    fn zoom_range(&self, allow_zoom_below_2x: bool) -> std::ops::RangeInclusive<f32> {
        (if allow_zoom_below_2x { 1.0 } else { PHONE_VIEW.zoom_least })..=PHONE_VIEW.zoom_most
    }
    fn pan_limit(&self, zoom: f32) -> f32 {
        ((0.5 - 0.5 / zoom) * PHONE_VIEW.pan_share).max(0.0)
    }
    fn ref_db_range(&self) -> std::ops::RangeInclusive<f32> {
        PHONE_VIEW.ref_db.clone()
    }
    fn range_db_range(&self) -> std::ops::RangeInclusive<f32> {
        PHONE_VIEW.range_db.clone()
    }
    fn wf_contrast_range(&self) -> std::ops::RangeInclusive<f32> {
        PHONE_VIEW.contrast.clone()
    }
    fn midi_set_zoom(&mut self, rx2: bool, zoom: f32) {
        if !self.view_steppable(rx2, SpectrumValue::Zoom) {
            return;
        }
        let zooms = self.zoom_range(self.f.allow_zoom_below_2x);
        self.f.spectrum_zoom = zoom.clamp(*zooms.start(), *zooms.end());
        let limit = self.pan_limit(self.f.spectrum_zoom);
        let pan = self.f.spectrum_pan.clamp(-limit, limit);
        // A pan the new zoom no longer allows comes in with it, as on the app's slider: one step.
        if pan != self.f.spectrum_pan {
            self.f.spectrum_pan = pan;
            self.view_set(&[SpectrumValue::Zoom, SpectrumValue::Pan]);
        } else {
            self.view_set(&[SpectrumValue::Zoom]);
        }
    }
    fn midi_set_pan(&mut self, rx2: bool, pan: f32) {
        if !self.view_steppable(rx2, SpectrumValue::Pan) {
            return;
        }
        let limit = self.pan_limit(self.f.spectrum_zoom);
        self.f.spectrum_pan = pan.clamp(-limit, limit);
        self.view_set(&[SpectrumValue::Pan]);
    }
    /// As the desktop's: a reference set by hand turns the automatic one off.
    fn midi_set_ref(&mut self, rx2: bool, ref_db: f32) {
        if !self.view_steppable(rx2, SpectrumValue::Ref) {
            return;
        }
        let r = self.ref_db_range();
        self.f.spectrum_ref_db = ref_db.clamp(*r.start(), *r.end());
        self.view_set(&[SpectrumValue::Ref]);
    }
    fn midi_set_range(&mut self, rx2: bool, range_db: f32) {
        if !self.view_steppable(rx2, SpectrumValue::Range) {
            return;
        }
        let r = self.range_db_range();
        self.f.spectrum_range_db = range_db.clamp(*r.start(), *r.end());
        self.view_set(&[SpectrumValue::Range]);
    }
    fn midi_set_contrast(&mut self, rx2: bool, contrast: f32) {
        if !self.view_steppable(rx2, SpectrumValue::Contrast) {
            return;
        }
        let c = self.wf_contrast_range();
        self.f.waterfall_contrast = contrast.clamp(*c.start(), *c.end());
        self.view_set(&[SpectrumValue::Contrast]);
    }
    // The frequency the command carries is shown at once: `keep` and the hold of the command.
    fn set_pending_freq_a(&mut self, freq: u64) {
        self.f.frequency_hz = freq;
    }
    fn set_pending_freq_b(&mut self, freq: u64) {
        self.f.rx2_frequency_hz = freq;
    }
    fn set_pending_yaesu_freq(&mut self, slot: u8, freq: u64) {
        if slot == 1 {
            self.f.yaesu2_freq_a = freq;
        } else {
            self.f.yaesu_freq_a = freq;
        }
    }
}

impl PanelView for PhonePanels {
    fn panel_config(&self) -> &SurfaceConfig {
        &self.config
    }
    fn panel_modules(&self) -> &[(String, Module, bool)] {
        &self.modules
    }
    fn surface_layer_of_panel(&self, panel: &str) -> Option<String> {
        self.layers.get(panel).cloned()
    }
    fn panel_groups_on(&self) -> &GroupsOn {
        &self.groups
    }
    fn icon(&self, f: RadioFunction) -> Option<Arc<Icon>> {
        self.icons.get(f)
    }
    fn icon_named(&self, text: &str) -> Option<Arc<Icon>> {
        self.icons.get_named(text)
    }
    fn radio_names(&self) -> RadioNames {
        self.names
    }
    fn not_available_text(&self) -> String {
        self.text(PanelText::NotAvailable)
    }
    fn base_text(&self) -> String {
        self.text(PanelText::Base)
    }
    fn in_use_text(&self) -> String {
        self.text(PanelText::InUse)
    }
    /// RX1's spectrum as the state has it, on the phone's own view, with RX1's full-band row while
    /// it is of now; no other receiver's: the phone shows only RX1's.
    fn spectrum_of(&self, rx: sdr_remote_surface::Receiver) -> Option<sdr_remote_logic::panel_spectrum::SpectrumNow<'_>> {
        if rx != sdr_remote_surface::Receiver::Rx1 {
            return None;
        }
        let s = &self.state;
        let live = sdr_remote_logic::full_row::RowLive { switched_on: s.full_spectrum_enabled, age: self.full_row_came.map(|(_, came)| came.elapsed()) }.live();
        let backdrop = live.then_some(sdr_remote_logic::panel_spectrum::Backdrop {
            bins: &s.full_spectrum_bins,
            center_hz: f64::from(s.full_spectrum_center_hz),
            span_hz: f64::from(s.full_spectrum_span_hz),
        });
        Some(sdr_remote_logic::panel_spectrum::SpectrumNow {
            backdrop,
            sequence: s.spectrum_sequence,
            bins: &s.spectrum_bins,
            center_hz: f64::from(s.spectrum_center_hz),
            span_hz: f64::from(s.spectrum_span_hz),
            marker_hz: s.frequency_hz as f64,
            filter_hz: (s.filter_low_hz, s.filter_high_hz),
            ref_db: self.f.spectrum_ref_db,
            range_db: self.f.spectrum_range_db,
            contrast: self.f.waterfall_contrast,
            fill: PHONE_SPECTRUM_FILL,
            age: self.spectrum_came.map_or(Duration::MAX, |(_, came)| came.elapsed()),
        })
    }
}

impl PanelHost for PhonePanels {
    fn panel_memory(&self) -> &PanelMemory {
        &self.memory
    }
    fn panel_memory_mut(&mut self) -> &mut PanelMemory {
        &mut self.memory
    }
    // Setting up a layer is done on the desktop's tab: on the phone every layer is as it is.
    fn panel_setup_layer(&self, _panel: &str) -> Option<String> {
        None
    }
    fn panel_setup_candidates(&self, _layer: &str, _panel: &str) -> Vec<(String, String)> {
        Vec::new()
    }
    fn panel_choose(&mut self, _module: String, _screen: String) {}
    fn panel_set_layer(&mut self, panel: &str, next: Option<String>) {
        panel_frame::set_layer(self, panel, next, "");
    }
    fn panel_toggle_group(&mut self, name: &str) -> bool {
        self.groups.toggle(&self.config, name);
        self.groups.is_on(name)
    }
    // Kept for as long as the app runs; the file is the one imported.
    fn panel_switch_carousel(&mut self, module: &str) -> bool {
        self.config.switch_carousel(module)
    }
    fn panel_ptt(&mut self, target: u8, down: bool, available: bool) {
        let target = PttTarget::of_panel(target);
        let before = self.ptt.asking();
        self.ptt.surface(target, down, available, self.config.ptt_toggle);
        // The app is told only of a change: a press that keys nothing gives no line there.
        self.ptt_changed |= self.ptt.asking() != before;
    }
    fn panel_release_ptt(&mut self, why: &str) {
        self.release_ptt(why);
    }
    fn panel_stop_tune(&mut self, why: &str) -> bool {
        let mut tune = self.shared.tune.lock().unwrap();
        let ours = tune.holds_ours();
        let acts = tune.stop_ours(Instant::now(), Server::of(&self.state));
        let still = tune.holds_ours();
        drop(tune);
        if ours && !still {
            log::info!("Panels: {why}, our TUNE stopped");
        }
        for a in acts {
            self.queue.push(a.command());
        }
        still
    }
    fn panel_setup_choice(&self, _unit: &(String, String)) -> Option<bool> {
        None
    }
    fn panel_blink_from(&self) -> Instant {
        self.blink_from
    }
    fn panel_dial_note(&self, _serial: &str) -> Option<ScreenContent> {
        None
    }
    fn panel_send(&mut self, serial: &str, output: PanelOutput) -> u64 {
        self.devices.send(serial, output)
    }
    fn panel_shown(&self, serial: &str) -> u64 {
        self.devices.shown(serial)
    }
    // Kept for as long as the app runs; the file is the one imported.
    fn panel_set_view(&mut self, module: &str, control: &str, layer: Option<&str>, view: View) {
        self.config.set_view(layer, module, control, view);
    }
}

impl PanelFrameHost for PhonePanels {
    fn panel_modules_mut(&mut self) -> &mut Vec<(String, Module, bool)> {
        &mut self.modules
    }
    fn panel_know(&mut self, serial: &str, module: Module) {
        self.config.know(serial, module);
    }
    fn panel_groups_parts(&mut self) -> (&SurfaceConfig, &mut GroupsOn) {
        (&self.config, &mut self.groups)
    }
    fn panel_layers(&self) -> &HashMap<String, String> {
        &self.layers
    }
    fn panel_layers_mut(&mut self) -> &mut HashMap<String, String> {
        &mut self.layers
    }
    fn panel_ptt_on(&mut self) -> [bool; 3] {
        self.ptt.surface_held()
    }
    fn panel_setup_choices_mut(&mut self) -> &mut HashMap<(String, String), bool> {
        &mut self.setup_choices
    }
    fn panel_started_mut(&mut self) -> &mut HashSet<String> {
        &mut self.started
    }
    fn panel_screen_without_controls(&self) -> bool {
        self.shared.without_controls.shown()
    }
    fn panel_input_seen(&mut self, _serial: &str, _control: &str, _value: InputValue) {}
    // Learning is done on the desktop.
    fn panel_dial_learns(&mut self, _serial: &str, _control: &str, _value: InputValue, _counts: bool) -> bool {
        false
    }
    fn panel_learns(&mut self, _serial: &str, _physical: &str, _control: &str, _value: InputValue) -> bool {
        false
    }
    fn panel_module_gone(&mut self, _serial: &str) {}
    fn panel_layer_changed(&mut self, _panel: &str, _setup: Option<&str>) {}
    fn panel_levels_mut(&mut self) -> &mut PanelLevels {
        &mut self.f.levels
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sdr_remote_logic::radio_state::RadioView;

    /// The phone with its panels, fed by the test instead of by USB: the server's state, the
    /// commands that went out, and the events of the modules.
    struct Phone {
        host: PhonePanels,
        state: watch::Sender<RadioState>,
        sent: mpsc::UnboundedReceiver<Command>,
        events: std_mpsc::Sender<PanelEvent>,
        events_rx: std_mpsc::Receiver<PanelEvent>,
        told: Arc<Mutex<u32>>,
        held: Arc<PanelHeldFields>,
        /// The audio keys the app was told of (`PanelListener::yaesu_audio_key`).
        listened: Arc<Mutex<Vec<u8>>>,
        /// The spectrum values the app was told of (`PanelListener::spectrum_set`).
        views: Arc<Mutex<Vec<ToldView>>>,
        /// With each, how often the app had told that value when the panel set it.
        views_app_told: Arc<Mutex<Vec<u32>>>,
        /// The window keys the app was told of (`PanelListener::window_key`).
        windows: Arc<Mutex<Vec<(PhoneScreen, u8)>>>,
    }

    /// A value of RX1's view, as `spectrum_set` tells it.
    type ToldView = (SpectrumValue, f32);

    struct Told(Arc<Mutex<u32>>, Arc<Mutex<Vec<u8>>>, Arc<Mutex<Vec<ToldView>>>, Arc<Mutex<Vec<(PhoneScreen, u8)>>>, Arc<Mutex<Vec<u32>>>);

    impl PanelListener for Told {
        fn ptt_changed(&self) {
            *self.0.lock().unwrap() += 1;
        }
        fn yaesu_audio_key(&self, slot: u8) {
            self.1.lock().unwrap().push(slot);
        }
        fn spectrum_set(&self, what: SpectrumValue, value: f32, app_told: u32) {
            self.2.lock().unwrap().push((what, value));
            self.4.lock().unwrap().push(app_told);
        }
        fn window_key(&self, screen: PhoneScreen, radio: u8) {
            self.3.lock().unwrap().push((screen, radio));
        }
    }

    impl Phone {
        fn new(config: &str) -> Self {
            let (tx, sent) = mpsc::unbounded_channel();
            let mut s = RadioState::default();
            (s.connected, s.thetis_configured, s.yaesu_connected, s.session_generation) = (true, true, true, 1);
            let (state, state_rx) = watch::channel(s);
            let held = Arc::new(PanelHeldFields::default());
            let shared = PanelShared { tx, state: state_rx, held: Arc::clone(&held), local: Arc::default(), tune: Arc::default(), without_controls: Arc::default() };
            let (devices, _rx) = PanelDevices::new(Arc::new(|| {}));
            let told = Arc::new(Mutex::new(0));
            let (listened, views, windows) = (Arc::default(), Arc::default(), Arc::default());
            let views_app_told = Arc::<Mutex<Vec<u32>>>::default();
            let listener = Told(Arc::clone(&told), Arc::clone(&listened), Arc::clone(&views), Arc::clone(&windows), Arc::clone(&views_app_told));
            let mut host = PhonePanels::new(shared, devices, Arc::new(PhonePtt::new()), Some(Box::new(listener)), Lang::En);
            let (parsed, unread) = SurfaceConfig::parse(config);
            assert!(unread.is_empty(), "{unread:?}");
            host.order(Order::Config(parsed));
            let (events, events_rx) = std_mpsc::channel();
            let mut phone = Phone { host, state, sent, events, events_rx, told, held, listened, views, windows, views_app_told };
            phone.appear("P1", Module::Keypad);
            phone.sent();
            phone
        }

        fn appear(&mut self, serial: &str, module: Module) {
            self.host.devices.open_written_for_test(serial);
            self.events.send(PanelEvent::Appeared { serial: serial.into(), module, software_ok: true }).unwrap();
            self.frame();
        }

        fn frame(&mut self) {
            self.host.frame(&self.events_rx);
        }

        fn input(&mut self, serial: &str, control: &str, value: InputValue) {
            self.queue_input(serial, control, value);
            self.frame();
        }

        /// An input for the next frame, beside others.
        fn queue_input(&mut self, serial: &str, control: &str, value: InputValue) {
            let shown = self.host.devices.shown(serial);
            self.events.send(PanelEvent::Input { serial: serial.into(), control: control.into(), value, shown, others: self.host.devices.others(serial) }).unwrap();
        }

        fn sent(&mut self) -> Vec<String> {
            let mut out = Vec::new();
            while let Ok(c) = self.sent.try_recv() {
                out.push(format!("{c:?}"));
            }
            out
        }

        fn state(&self, change: impl FnOnce(&mut RadioState)) {
            self.state.send_modify(change);
        }

        fn told(&self) -> u32 {
            *self.told.lock().unwrap()
        }
    }

    /// The panel words are the desktop's, in every language (`app.yml` of the desktop client).
    #[test]
    fn the_panel_words_are_the_desktop_s() {
        let yml = include_str!("../../sdr-remote-client/locales/app.yml");
        for (text, key) in PanelText::ALL {
            let at = yml.find(&format!("\n{key}:\n")).unwrap_or_else(|| panic!("{key}"));
            let block: Vec<&str> = yml[at + 1..].lines().skip(1).take(4).collect();
            for (line, (code, word)) in block.iter().zip(["en", "nl", "de", "fr"].into_iter().zip(text.words())) {
                assert_eq!(line.trim(), format!("{code}: \"{word}\""), "{key}");
            }
        }
    }

    /// Every frame takes the fields of the state of now, twice with other values: the frame is
    /// where the phone's panels read the server, whether the app's screen polls or not.
    #[test]
    fn every_frame_takes_the_state_of_now() {
        let mut p = Phone::new("");
        for (hz, smeter) in [(3_600_000u64, -90.0f32), (7_100_000, -60.0)] {
            p.state(|s| (s.frequency_hz, s.smeter) = (hz, smeter));
            p.frame();
            assert_eq!((p.host.frequency_hz(), p.host.smeter()), (hz, smeter));
        }
    }

    /// A PTT key on the phone in both of the panel's modes, twice in a row on one phone: it keys the
    /// app's own PTT, the app is told each time, a release lets go (on toggle the next press), and
    /// the ways out a panel has (it goes, its file changes, the wizard) each let go.
    #[test]
    fn a_ptt_key_keys_the_app_s_ptt_and_every_way_out_lets_go() {
        for toggle in [false, true] {
            let mut p = Phone::new(&format!("option:ptt_toggle:{}\nmasterhub:P1:key0:ptt\nmasterhub:P1:key1:yaesu_ptt\n", u8::from(toggle)));
            for round in 0..2 {
                let at = format!("toggle={toggle} round={round}");
                let told = p.told();
                p.input("P1", "key0", InputValue::Press(true));
                assert_eq!(p.host.ptt.asking(), Some(crate::bridge::PttTarget::Thetis), "{at}");
                assert!(p.told() > told, "{at}: the app is told");
                p.input("P1", "key0", InputValue::Press(false));
                if toggle {
                    assert_eq!(p.host.ptt.asking(), Some(crate::bridge::PttTarget::Thetis), "{at}: a release leaves it");
                    p.input("P1", "key0", InputValue::Press(true));
                    p.input("P1", "key0", InputValue::Press(false));
                }
                assert_eq!(p.host.ptt.asking(), None, "{at}");
                // Another transmitter's key: that one, one at a time.
                p.input("P1", "key0", InputValue::Press(true));
                p.input("P1", "key1", InputValue::Press(true));
                assert_eq!(p.host.ptt.asking(), Some(crate::bridge::PttTarget::Yaesu0), "{at}");
                // The panel goes: what it holds goes.
                p.events.send(PanelEvent::Gone { serial: "P1".into() }).unwrap();
                p.frame();
                assert_eq!(p.host.ptt.asking(), None, "{at}: gone");
                p.appear("P1", Module::Keypad);
                // The file changes.
                p.input("P1", "key0", InputValue::Press(true));
                let config = p.host.config.clone();
                p.host.order(Order::Config(config));
                assert_eq!(p.host.ptt.asking(), None, "{at}: the file");
                // The wizard: a press keys nothing until it is gone.
                p.input("P1", "key0", InputValue::Press(false));
                p.host.shared.without_controls.set(true);
                p.input("P1", "key0", InputValue::Press(true));
                assert_eq!(p.host.ptt.asking(), None, "{at}: the wizard");
                p.input("P1", "key0", InputValue::Press(false));
                p.host.shared.without_controls.set(false);
                // The screen button is not the panel's: the panel's way out leaves it.
                p.host.ptt.set(crate::bridge::PttTarget::Thetis, crate::bridge::PttSource::Screen, true);
                p.host.release_ptt("test");
                assert_eq!(p.host.ptt.asking(), Some(crate::bridge::PttTarget::Thetis), "{at}");
                p.host.ptt.disconnected();
            }
        }
    }

    /// A tuning knob sends through the one way out, with its hold: the frequency it sent is what
    /// the next frames show while the server still says the old one, and the server's after.
    /// Twice on one phone.
    #[test]
    fn a_turn_sends_through_the_hold_and_shows_what_it_sent() {
        let mut p = Phone::new("masterhub:K1:knob0:vfo_a_tune\n");
        p.appear("K1", Module::Knob);
        p.state(|s| s.frequency_hz = 7_100_000);
        p.frame();
        for round in 0..2u64 {
            let from = p.host.frequency_hz();
            p.input("K1", "knob0", InputValue::Relative(1));
            let sent = p.sent();
            assert_eq!(sent.len(), 1, "round {round}: {sent:?}");
            assert!(sent[0].starts_with("SetFrequency("), "round {round}: {sent:?}");
            let to = p.held.0.lock().unwrap().pending_freq.expect("its hold").0;
            assert_eq!(to, from + sdr_remote_logic::radio_function::ENCODER_STEP_HZ, "round {round}: {sent:?}");
            p.frame();
            assert_eq!(p.host.frequency_hz(), to, "round {round}: what it sent, the server not there yet");
            p.state(|s| s.frequency_hz = to);
            p.frame();
            assert_eq!(p.host.frequency_hz(), to, "round {round}");
        }
    }

    /// The level functions show the engine's levels on the phone as on the desktop: RX1 (the louder
    /// ear when binaural, either one), RX2, each Yaesu while it is listened to, and the microphone,
    /// a Yaesu's while the app keys it. Every frame takes each of them into the panels' levels, so
    /// a soft level right after a loud one keeps the loud one as its peak. While the app transmits,
    /// RX1, Radio 1 and Radio 2 show that transmitter's microphone, also with RX1's audio off. Twice
    /// with other values.
    #[test]
    fn the_level_functions_show_the_engine_s_levels() {
        use RadioFunction::*;
        let mut p = Phone::new("");
        p.state(|s| (s.rx1_enabled, s.rx2_enabled, s.rx2_present, s.yaesu2_connected) = (true, true, true, true));
        {
            let mut local = p.host.shared.local.lock().unwrap();
            (local.yaesu_enabled, local.yaesu_listening) = ([true, true], true);
        }
        let levels = [MicLevel, Rx1Level, Rx2Level, Radio1Level, Radio2Level];
        for round in 0..2u8 {
            let v = |n: u8| f32::from(n + round * 10) / 100.0;
            // The right ear the louder: heard in round 1, binaural; round 0 only the left is heard.
            let (left, right) = (v(2), v(3));
            let rx1 = if round == 1 { right } else { left };
            p.state(|s| {
                (s.capture_level, s.playback_level, s.playback_level_bin_r, s.playback_level_rx2) = (v(1), left, right, v(4));
                (s.playback_level_yaesu, s.playback_level_yaesu2, s.yaesu_mic_levels, s.yaesu_mic_level) = (v(5), v(6), [v(7), v(8)], v(9));
                s.binaural = round == 1;
            });
            // Each starts anew at its loud level (a level shown moves only every `LEVEL_EVERY`).
            p.host.f.levels.clear();
            p.frame();
            let f = &p.host.f;
            let loud = [v(1), rx1, v(4), v(5), v(6)];
            for (func, level) in levels.iter().zip(loud) {
                assert!(f.available(*func), "round {round}: {func:?}");
                assert_eq!(f.panel_level(*func), Some((level, false)), "round {round}: {func:?}");
            }
            assert_eq!((f.mic_level(0), f.mic_level(1), f.mic_level(2)), (v(1), v(7), v(8)), "round {round}");
            // A soft level right after: each keeps the loud one as its peak, so each was taken.
            p.state(|s| {
                (s.capture_level, s.playback_level, s.playback_level_bin_r, s.playback_level_rx2) = (0.01, 0.01, 0.01, 0.01);
                (s.playback_level_yaesu, s.playback_level_yaesu2) = (0.01, 0.01);
            });
            p.frame();
            for (func, level) in levels.iter().zip(loud) {
                assert_eq!(p.host.f.level_shown(*func).map(|l| l.peak), Some(level), "round {round}: {func:?} kept its peak");
            }
            // Keying radio 2 from the app: Mic Level is that radio's, as the engine takes it.
            p.host.shared.local.lock().unwrap().yaesu_ptt = [false, true];
            p.frame();
            assert_eq!(p.host.f.panel_level(MicLevel), Some((v(9), false)), "round {round}: radio 2's microphone");
            p.host.shared.local.lock().unwrap().yaesu_ptt = [false; 2];
            p.frame();
        }
        // While the app transmits, a receiver's level is its transmitter's microphone: RX1 also with
        // its audio off, and each Yaesu while it is keyed. Taken into the panels' levels as any
        // level: a soft microphone right after a loud one keeps the loud one as its peak. Let go and
        // keyed again on the same phone, twice.
        p.state(|s| s.rx1_enabled = false);
        let mic_is = |s: &mut RadioState, keyed: usize, level: f32| match keyed {
            0 => s.capture_level = level,
            slot => s.yaesu_mic_levels[slot - 1] = level,
        };
        for round in 0..2u8 {
            for (keyed, func) in [(0usize, Rx1Level), (1, Radio1Level), (2, Radio2Level)] {
                let loud = 0.31 + 0.1 * f32::from(round) + 0.01 * keyed as f32;
                {
                    let mut local = p.host.shared.local.lock().unwrap();
                    local.ptt = keyed == 0;
                    local.yaesu_ptt = [keyed == 1, keyed == 2];
                }
                p.state(|s| mic_is(s, keyed, loud));
                p.frame();
                assert_eq!(p.host.f.panel_level(func), Some((loud, true)), "round {round}: {func:?} keyed");
                p.state(|s| mic_is(s, keyed, 0.02));
                p.frame();
                let shown = p.host.f.level_shown(func).expect("a level while keyed");
                assert_eq!((shown.peak, shown.mic), (loud, true), "round {round}: {func:?} keeps the loud microphone as its peak");
                {
                    let mut local = p.host.shared.local.lock().unwrap();
                    (local.ptt, local.yaesu_ptt) = (false, [false; 2]);
                }
                p.frame();
                let shown = p.host.f.panel_level(func);
                assert!(shown.is_none_or(|(_, m)| !m), "round {round}: {func:?} let go: {shown:?}");
            }
        }
        // A Yaesu not listened to shows no level, the one listened to does.
        {
            let mut local = p.host.shared.local.lock().unwrap();
            local.yaesu_enabled = [false, true];
        }
        p.frame();
        assert_eq!((p.host.f.panel_level(Radio1Level), p.host.f.panel_level(Radio2Level).is_some()), (None, true));
        {
            let mut local = p.host.shared.local.lock().unwrap();
            (local.yaesu_enabled, local.yaesu_listening) = ([true, true], false);
        }
        p.frame();
        assert_eq!((p.host.f.panel_level(Radio1Level), p.host.f.panel_level(Radio2Level)), (None, None), "the app listens to the SDR");
    }

    /// The band keys on the phone go by a memory per band as the desktop's do: the band left keeps
    /// its frequency, filter and NR, the band gone to gives back its own, or its default frequency
    /// when it keeps nothing, the NR after the edges. Nothing from 0 Hz. The memory is in a file
    /// beside the pictures, so a phone started again (a second `PhonePanels` on the same file) has
    /// it too. RX1 and RX2, each twice up and back on one phone, and then on a phone started again.
    #[test]
    fn the_band_keys_go_by_a_memory_per_band() {
        let home = std::env::temp_dir().join(format!("tl-bands-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        let icons = home.join(sdr_remote_logic::panel_icons::ICON_DIR);
        for (rx2, up, down) in [(false, "band_up", "band_down"), (true, "rx2_band_up", "rx2_band_down")] {
            let _ = std::fs::remove_file(home.join(BAND_FILE));
            let (freq, low, high, nr) = if rx2 {
                ("SetFrequencyRx2(", "SetControl(Rx2FilterLow", "SetControl(Rx2FilterHigh", "SetControl(Rx2NoiseReduction")
            } else {
                ("SetFrequency(", "SetControl(FilterLow", "SetControl(FilterHigh", "SetControl(NoiseReduction")
            };
            // The radio says `hz` and `nr` once a frequency sent is past the hold's least time.
            let radio_says = |p: &mut Phone, hz: u64, nr: u8| {
                {
                    let mut held = p.held.0.lock().unwrap();
                    let pending = if rx2 { &mut held.rx2_pending_freq } else { &mut held.pending_freq };
                    if let Some((sent, at)) = *pending {
                        *pending = Some((sent, at - Duration::from_millis(500)));
                    }
                }
                p.state(|s| if rx2 { (s.frequency_rx2_hz, s.rx2_nr_level) = (hz, nr) } else { (s.frequency_hz, s.nr_level) = (hz, nr) });
                p.frame();
            };
            let press = |p: &mut Phone, key: &str| {
                p.input("P1", key, InputValue::Press(true));
                p.input("P1", key, InputValue::Press(false));
                p.sent()
            };
            let at = |sent: &[String], what: &str, value: &str| {
                sent.iter().position(|c| c.starts_with(what) && c.contains(value)).unwrap_or_else(|| panic!("rx2 {rx2}: {what} {value} in {sent:?}"))
            };
            for run in 0..2u8 {
                let mut p = Phone::new(&format!("masterhub:P1:key0:{up}\nmasterhub:P1:key1:{down}\n"));
                p.host.order(Order::Icons(icons.clone()));
                p.state(|s| {
                    (s.rx2_enabled, s.rx2_present, s.rx2_heard) = (true, true, true);
                    if rx2 { (s.mode_rx2, s.filter_rx2_low_hz, s.filter_rx2_high_hz) = (1, 100, 2_800) } else { (s.mode, s.filter_low_hz, s.filter_high_hz) = (1, 100, 2_800) }
                });
                // No frequency yet: a band key does nothing.
                radio_says(&mut p, 0, 0);
                assert_eq!(press(&mut p, "key0"), Vec::<String>::new(), "rx2 {rx2}, run {run}: from 0 Hz");
                assert_eq!(p.host.band_writes, 0, "rx2 {rx2}, run {run}: nothing written from 0 Hz");
                for cycle in 0..2u8 {
                    let what = format!("rx2 {rx2}, run {run}, cycle {cycle}");
                    let (nr40, nr30) = (2 + cycle, 3 + cycle);
                    radio_says(&mut p, 7_074_000, nr40);
                    let sent = press(&mut p, "key0");
                    if run == 0 && cycle == 0 {
                        assert_eq!(sent, [format!("{freq}10120000)")], "{what}: 30m keeps nothing yet");
                    } else {
                        // What 30m kept the cycle before (on a phone started again: the last run's).
                        let before = if cycle == 0 { 1u8 } else { cycle - 1 };
                        at(&sent, freq, &format!("{})", 10_125_000 + u64::from(before)));
                        let nr_before = 3 + before;
                        assert_eq!(sent.iter().any(|c| c.starts_with(nr)), nr_before != nr40, "{what}: 30m's NR when it differs: {sent:?}");
                        if nr_before != nr40 {
                            at(&sent, nr, &format!(", {nr_before})"));
                        }
                    }
                    let shown = if rx2 { p.host.f.rx2_frequency_hz } else { p.host.f.frequency_hz };
                    assert!(shown / 1_000_000 == 10, "{what}: shown at once: {shown}");
                    assert_eq!(p.host.band_writes, 2 * u32::from(cycle) + 1, "{what}: written once for the switch up");
                    // Tuned on 30m, another NR, then back: 40m gives back what it kept.
                    radio_says(&mut p, shown, nr40);
                    radio_says(&mut p, 10_125_000 + u64::from(cycle), nr30);
                    let sent = press(&mut p, "key1");
                    at(&sent, freq, "7074000");
                    let (lo, hi, n) = (at(&sent, low, ", 100)"), at(&sent, high, ", 2800)"), at(&sent, nr, &format!(", {nr40})")));
                    assert!(lo < n && hi < n, "{what}: NR after the edges: {sent:?}");
                    let kept = sdr_remote_logic::band_memory::read_text(&std::fs::read_to_string(home.join(BAND_FILE)).unwrap());
                    assert_eq!(kept.get("40m").map(|m| (m.frequency_hz, m.nr_level)), Some((7_074_000, nr40)), "{what}");
                    assert_eq!(kept.get("30m").map(|m| (m.frequency_hz, m.nr_level)), Some((10_125_000 + u64::from(cycle), nr30)), "{what}");
                    assert_eq!(p.host.band_writes, 2 * (u32::from(cycle) + 1), "{what}: one write per switch");
                }
                // A write that cannot finish leaves the file there as it was: the new one goes
                // beside it first (here a folder in its place makes that fail), and the switch goes on.
                let file = home.join(BAND_FILE);
                let was = std::fs::read(&file).unwrap();
                let beside = file.with_extension("conf.new");
                std::fs::create_dir_all(&beside).unwrap();
                radio_says(&mut p, 7_080_000, 2);
                let sent = press(&mut p, "key0");
                assert!(sent.iter().any(|c| c.starts_with(freq)), "rx2 {rx2}, run {run}: the switch goes on: {sent:?}");
                assert_eq!(std::fs::read(&file).unwrap(), was, "rx2 {rx2}, run {run}: the file as it was");
                assert_eq!(p.host.band_writes, 4, "rx2 {rx2}, run {run}: not written");
                std::fs::remove_dir_all(&beside).unwrap();
                p.host.band_writes = 0;
                press(&mut p, "key1");
                assert_eq!(p.host.band_writes, 1, "rx2 {rx2}, run {run}: written again");
                let kept = sdr_remote_logic::band_memory::read_text(&std::fs::read_to_string(&file).unwrap());
                assert!(kept.contains_key("30m") && kept.contains_key("40m"), "rx2 {rx2}, run {run}: {kept:?}");
                // The next run starts from the file as the cycles left it.
                std::fs::write(&file, &was).unwrap();
            }
        }
        let _ = std::fs::remove_dir_all(&home);
    }

    /// RX1's spectrum comes while a panel's screen shows it, and goes when neither that screen nor
    /// the app's asks for it any more: one wish for both (`PhoneLocal::spectrum_wanted`), asked
    /// once per change. Twice, on one phone.
    #[test]
    fn rx1_s_spectrum_comes_while_a_panel_shows_it() {
        use sdr_remote_surface::mapping::View;
        let mut p = Phone::new("masterhub:P1:key0:rx1_meter\n");
        let asks = |p: &mut Phone| p.sent().into_iter().filter(|c| c.starts_with("EnableSpectrum") || c.starts_with("SetSpectrumMaxBins")).collect::<Vec<_>>();
        let on = [format!("SetSpectrumMaxBins({PHONE_SPECTRUM_MAX_BINS})"), "EnableSpectrum(true)".to_string()];
        let app = |p: &Phone, on: bool| p.host.shared.local.lock().unwrap().spectrum_app = on;
        p.frame();
        assert_eq!(asks(&mut p), Vec::<String>::new(), "an S meter does not ask for it");
        for round in 0..2u8 {
            for view in [View::Spectrum, View::Waterfall, View::Both] {
                p.host.panel_set_view("P1", "key0", None, view);
                p.frame();
                p.frame();
                assert_eq!(asks(&mut p), on, "round {round}: {view:?}, asked once, with the app's size");
                p.host.panel_set_view("P1", "key0", None, View::SMeter);
                p.frame();
                p.frame();
                assert_eq!(asks(&mut p), ["EnableSpectrum(false)"], "round {round}: {view:?}, no longer");
            }
            // While the app's screen asks for it too, the panel's going does not stop it; the app's
            // going then does.
            app(&p, true);
            p.host.panel_set_view("P1", "key0", None, View::Spectrum);
            p.frame();
            assert_eq!(asks(&mut p), on, "round {round}");
            p.host.panel_set_view("P1", "key0", None, View::SMeter);
            p.frame();
            assert_eq!(asks(&mut p), Vec::<String>::new(), "round {round}: the app's screen still shows it");
            app(&p, false);
            p.frame();
            assert_eq!(asks(&mut p), ["EnableSpectrum(false)"], "round {round}: neither shows it");
        }
        assert_eq!(p.host.shared.local.lock().unwrap().spectrum_wanted(), false);
        // The app's size, wherever the app turns the spectrum on: every production Kotlin file read,
        // each call's whole argument; five places today, the bridge's wrapper apart.
        fn kotlin(dir: &std::path::Path, out: &mut Vec<(std::path::PathBuf, String)>) {
            for entry in std::fs::read_dir(dir).expect("the app's sources") {
                let path = entry.expect("an entry").path();
                if path.is_dir() {
                    kotlin(&path, out);
                } else if path.extension().is_some_and(|e| e == "kt") {
                    out.push((path.clone(), std::fs::read_to_string(&path).expect("a Kotlin file")));
                }
            }
        }
        let mut files = Vec::new();
        kotlin(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("android/app/src/main/java"), &mut files);
        assert!(files.len() > 20, "the app's sources found: {}", files.len());
        let mut places = 0;
        for (path, kt) in &files {
            for line in kt.lines().filter(|l| l.contains("setSpectrumMaxBins(") && !l.contains("fun setSpectrumMaxBins(")) {
                for call in line.split("setSpectrumMaxBins(").skip(1) {
                    let argument = &call[..call.find(')').expect("a closed call")];
                    assert!(argument == PHONE_SPECTRUM_MAX_BINS.to_string() || argument == format!("{PHONE_SPECTRUM_MAX_BINS}u"), "{}: {line}", path.display());
                    places += 1;
                }
            }
        }
        assert_eq!(places, 5, "every place the app sets it");
        // The one way of the view model's own: what it is given goes to the bridge as it is.
        let wrappers: Vec<&str> = files.iter().flat_map(|(_, kt)| kt.lines().filter(|l| l.contains("fun setSpectrumMaxBins(")).collect::<Vec<_>>()).collect();
        assert_eq!(wrappers, ["    fun setSpectrumMaxBins(bins: Int) { bridge?.setSpectrumMaxBins(bins.toUShort()) }"], "the wrapper passes it on");
    }

    /// A Yaesu's meter on the phone's panels: its S reading from the state as the desktop's reads it
    /// (`yaesu_raw_to_dbm`), with its held peak, which a new session does not keep; nothing before
    /// it is heard in a session. Twice.
    #[test]
    fn a_panel_shows_a_yaesu_s_reading() {
        use sdr_remote_core::s_meter::{scale, text, yaesu_raw_to_dbm};
        use sdr_remote_logic::panel_spectrum::meter_view;
        use sdr_remote_surface::mapping::View;
        use sdr_remote_surface::screen::ViewKind;
        use sdr_remote_surface::Receiver;
        let mut p = Phone::new("masterhub:P1:key0:radio1_meter\n");
        let at = |raw: u16| (scale::share_of_dbm(yaesu_raw_to_dbm(raw)) * 100.0).round() / 100.0;
        let bar = |p: &mut Phone, rx: Receiver| match meter_view(&mut p.host, rx, View::SMeter).kind {
            ViewKind::Meter(m) => (m.text, m.share, m.peak),
            other => panic!("{other:?}"),
        };
        for round in 1..=2u64 {
            // The second session starts below the first one's peak: that peak is gone with it.
            let first = if round == 1 { 150 } else { 120 };
            p.state(|s| {
                (s.session_generation, s.yaesu_connected, s.yaesu2_connected) = (round, true, true);
                (s.yaesu_heard, s.yaesu2_heard, s.yaesu_smeter, s.yaesu2_smeter) = (false, false, first, 30);
            });
            p.frame();
            assert_eq!(bar(&mut p, Receiver::Radio1), (String::new(), 0.0, None), "round {round}: not heard yet");
            p.state(|s| (s.yaesu_heard, s.yaesu2_heard) = (true, true));
            p.frame();
            assert_eq!(bar(&mut p, Receiver::Radio1), (text(yaesu_raw_to_dbm(first)), at(first), Some(at(first))), "round {round}: no peak of before");
            assert_eq!(bar(&mut p, Receiver::Radio2).1, at(30), "round {round}: its own slot");
            p.state(|s| s.yaesu_smeter = 90);
            p.frame();
            assert_eq!(bar(&mut p, Receiver::Radio1), (text(yaesu_raw_to_dbm(90)), at(90), Some(at(first))), "round {round}: the peak held");
            assert!(matches!(meter_view(&mut p.host, Receiver::Radio1, View::Waterfall).kind, ViewKind::Spectrum(ref l) if l.is_empty()), "round {round}: no spectrum of a Yaesu");
        }
    }

    /// A panel's screen shows RX1's spectrum as the state has it, on the phone's own view, with the
    /// phone's fill; it says when none came; no other receiver's comes.
    #[test]
    fn a_panel_shows_rx1_s_spectrum_from_the_state() {
        use sdr_remote_logic::panel_spectrum::{meter_view, NO_SPECTRUM};
        use sdr_remote_surface::mapping::View;
        use sdr_remote_surface::screen::ViewKind;
        use sdr_remote_surface::Receiver;
        let mut p = Phone::new("");
        assert!(p.host.spectrum_of(Receiver::Rx1).is_some_and(|now| now.bins.is_empty() && now.age == Duration::MAX), "none came yet");
        assert_eq!(meter_view(&mut p.host, Receiver::Rx1, View::Spectrum).note.as_deref(), Some(NO_SPECTRUM));
        for round in 0..2u16 {
            let (ref_db, range_db, contrast) = if round == 0 { (-35.0, 80.0, 1.5) } else { (-50.0, 110.0, 0.75) };
            sdr_remote_logic::radio_fields::told_view(&mut p.host.shared.local.lock().unwrap(), Some(4.0), Some(0.0), Some(ref_db), Some(range_db), Some(contrast), Some(false), Some(false), false);
            let bins: Vec<u16> = (0..400).map(|n| (n * 97 + round * 13) % 4000).collect();
            let bins_now = bins.clone();
            // The last came long ago: a new one starts its age again.
            if let Some((sequence, _)) = p.host.spectrum_came {
                p.host.spectrum_came = Some((sequence, Instant::now() - Duration::from_secs(5)));
            }
            p.state(|s| {
                (s.spectrum_bins, s.spectrum_sequence) = (bins_now, 7 + round);
                (s.spectrum_center_hz, s.spectrum_span_hz) = (14_200_000, 48_000);
                (s.frequency_hz, s.filter_low_hz, s.filter_high_hz) = (14_201_000, 100, 2_900);
            });
            p.frame();
            let now = p.host.spectrum_of(Receiver::Rx1).expect("RX1");
            assert_eq!((now.sequence, now.bins, now.center_hz, now.span_hz), (7 + round, &bins[..], 14_200_000.0, 48_000.0), "round {round}");
            assert_eq!((now.marker_hz, now.filter_hz, now.fill), (14_201_000.0, (100, 2_900), PHONE_SPECTRUM_FILL), "round {round}");
            assert_eq!((now.ref_db, now.range_db, now.contrast), (ref_db, range_db, contrast), "round {round}: the phone's own view");
            assert!(now.age < Duration::from_secs(1), "round {round}: {:?}", now.age);
            let view = meter_view(&mut p.host, Receiver::Rx1, View::Spectrum);
            assert_eq!(view.note, None, "round {round}");
            assert!(matches!(view.kind, ViewKind::Spectrum(ref line) if !line.is_empty()), "round {round}");
            assert!(view.band.is_some(), "round {round}: the passband");
            for rx in [Receiver::Rx2, Receiver::Vrx1, Receiver::Vrx2, Receiver::Radio1, Receiver::Radio2] {
                assert!(p.host.spectrum_of(rx).is_none(), "round {round}: {rx:?}");
            }
        }
        // The same spectrum again is not new: its age goes on from when it came.
        let came = p.host.spectrum_came;
        p.frame();
        assert_eq!(p.host.spectrum_came, came);
        // A new session: the same number with other bins is new, twice.
        for session in [20u64, 21] {
            let (sequence, _) = came.expect("came");
            p.host.spectrum_came = Some((sequence, Instant::now() - Duration::from_secs(5)));
            p.state(|s| {
                s.session_generation = session;
                s.spectrum_bins = vec![1000 + session as u16; 400];
            });
            p.frame();
            let now = p.host.spectrum_of(Receiver::Rx1).expect("RX1");
            assert_eq!(now.sequence, sequence, "session {session}: the same number");
            assert!(now.age < Duration::from_secs(1), "session {session}: new, {:?}", now.age);
        }
        // The phone's own fill, as its screen draws it.
        let kt = include_str!("../android/app/src/main/java/com/sdrremote/ui/components/SpectrumView.kt");
        assert!(kt.contains(&format!("c.copy(alpha = {PHONE_SPECTRUM_FILL}f)")), "the fill of SpectrumView.kt");
    }

    /// A panel's waterfall gets RX1's full-band row from the state, as the desktop's does: only
    /// while it is of now - not before one came, not switched off, not one that stopped coming,
    /// and not in a new session before one came in it. Twice.
    #[test]
    fn a_panel_gets_rx1_s_full_band_row_while_it_is_of_now() {
        use sdr_remote_surface::Receiver;
        let mut p = Phone::new("");
        let under = |p: &Phone| p.host.spectrum_of(Receiver::Rx1).expect("RX1").backdrop.map(|b| (b.bins[0], b.center_hz, b.span_hz));
        assert_eq!(under(&p), None, "none came yet");
        for (round, session) in [(0u16, 30u64), (1, 31)] {
            p.state(|s| {
                s.session_generation = session;
                s.full_spectrum_enabled = true;
                (s.full_spectrum_bins, s.full_spectrum_sequence) = (vec![500 + round; 64], 9 + round);
                (s.full_spectrum_center_hz, s.full_spectrum_span_hz) = (7_100_000, 192_000);
            });
            p.frame();
            assert_eq!(under(&p), Some((500 + round, 7_100_000.0, 192_000.0)), "round {round}: of now");
            assert!(p.host.spectrum_of(Receiver::Rx2).is_none(), "round {round}: the phone has only RX1");
            p.state(|s| s.full_spectrum_enabled = false);
            p.frame();
            assert_eq!(under(&p), None, "round {round}: switched off");
            p.state(|s| s.full_spectrum_enabled = true);
            let (sequence, _) = p.host.full_row_came.expect("came");
            p.host.full_row_came = Some((sequence, Instant::now() - Duration::from_secs(5)));
            p.frame();
            assert_eq!(under(&p), None, "round {round}: one that stopped coming");
            // A new session, the row emptied as the engine does: when it came is forgotten.
            p.host.full_row_came = Some((sequence, Instant::now()));
            p.state(|s| {
                s.session_generation = session + 100;
                s.full_spectrum_bins.clear();
            });
            p.frame();
            assert_eq!((under(&p), p.host.full_row_came), (None, None), "round {round}: a new session");
        }
    }

    /// A zoom or pan step's tell goes with its own command, and only with it. A step refused
    /// inside it sends nothing, also when the app is back where the frame took it before the
    /// commands go; of two pans in one frame whose second cannot be sent, only the first is told;
    /// with the way out closed nothing is told and the phone keeps what it had. Twice each.
    #[test]
    fn a_zoom_or_pan_step_is_told_with_its_own_command_only() {
        use sdr_remote_logic::radio_fields::told_view;
        use RadioFunction::*;
        use SpectrumValue as V;
        let mut p = Phone::new("masterhub:K1:knob0:spectrum_zoom\nmasterhub:K1:knob1:spectrum_pan\nmasterhub:K1:knob2:ref_level\n");
        p.appear("K1", Module::Knob);
        p.frame();
        assert_eq!((SpectrumZoom.config_key(), SpectrumPan.config_key(), RefLevel.config_key()), ("spectrum_zoom", "spectrum_pan", "ref_level"));
        let told = |p: &Phone| std::mem::take(&mut *p.views.lock().unwrap());
        let local = |p: &Phone| p.host.shared.local.lock().unwrap().clone();
        let knob = |pan: bool| if pan { "knob1" } else { "knob0" };
        told_view(&mut p.host.shared.local.lock().unwrap(), Some(8.0), Some(0.0), Some(-30.0), Some(70.0), Some(1.0), Some(true), Some(false), true);
        p.frame();
        p.sent();
        told(&p);
        // Refused inside the step, the app back where the frame took it before the commands go.
        for round in 0..2u8 {
            for pan in [false, true] {
                let was = local(&p);
                p.host.in_step = vec![Box::new(|l: &mut PhoneLocal| l.command_sent(&Command::SetSpectrumPan(0.004)))];
                let back = was.spectrum_pan;
                p.host.after_events = Some(Box::new(move |l: &mut PhoneLocal| l.command_sent(&Command::SetSpectrumPan(back))));
                p.input("K1", knob(pan), InputValue::Relative(1));
                assert_eq!(p.sent(), Vec::<String>::new(), "round {round}, pan {pan}: refused, not sent");
                assert!(told(&p).is_empty(), "round {round}, pan {pan}");
                assert_eq!((local(&p).spectrum_zoom, local(&p).spectrum_pan), (was.spectrum_zoom, was.spectrum_pan), "round {round}, pan {pan}");
                assert_eq!((p.host.f.spectrum_zoom, p.host.f.spectrum_pan), (was.spectrum_zoom, 0.004), "round {round}, pan {pan}: the copy is the app's in the step");
                p.frame();
            }
        }
        // A zoom and the pan it clamps are one step: refused together, also when the app is back
        // where the frame took it after the step, and taken together; in both limits, twice.
        for allow in [false, true] {
            for round in 0..2u8 {
                let limit = (0.5 - 0.5 / 8.0) * PHONE_VIEW.pan_share;
                told_view(&mut p.host.shared.local.lock().unwrap(), Some(8.0), Some(limit), None, None, None, None, Some(allow), true);
                p.frame();
                p.sent();
                told(&p);
                let was = local(&p);
                p.host.in_step = vec![
                    Box::new(|l: &mut PhoneLocal| l.command_sent(&Command::SetSpectrumPan(0.004))),
                    Box::new(move |l: &mut PhoneLocal| l.command_sent(&Command::SetSpectrumPan(limit))),
                ];
                p.input("K1", knob(false), InputValue::Relative(-1));
                assert_eq!(p.sent(), Vec::<String>::new(), "allow {allow}, round {round}: no zoom, no clamped pan");
                assert!(told(&p).is_empty(), "allow {allow}, round {round}");
                assert_eq!((local(&p).spectrum_zoom, local(&p).spectrum_pan), (was.spectrum_zoom, 0.004), "allow {allow}, round {round}: the app's");
                assert_eq!(p.host.in_step.len(), 1, "allow {allow}, round {round}: one step, asked once");
                // The frame's copy is the app's again: a later step of the frame rests on it.
                assert_eq!((p.host.f.spectrum_zoom, p.host.f.spectrum_pan), (was.spectrum_zoom, 0.004), "allow {allow}, round {round}: the copy");
                p.host.in_step = Vec::new();
                p.frame();
                // Not refused: the zoom and its pan both go.
                told_view(&mut p.host.shared.local.lock().unwrap(), Some(8.0), Some(limit), None, None, None, None, Some(allow), true);
                p.frame();
                p.sent();
                told(&p);
                p.input("K1", knob(false), InputValue::Relative(-1));
                let went = p.sent();
                assert!(went.len() == 2 && went[0].starts_with("SetSpectrumZoom") && went[1].starts_with("SetSpectrumPan"), "allow {allow}, round {round}: {went:?}");
                assert_eq!(told(&p).len(), 2, "allow {allow}, round {round}");
            }
        }
        // Back to where the next part starts.
        told_view(&mut p.host.shared.local.lock().unwrap(), Some(8.0), Some(0.0), None, None, None, None, Some(false), true);
        p.frame();
        // A reference refused inside the step: the frame's copy is the app's again. Twice.
        for round in 0..2u8 {
            let app_ref = -55.0 - f32::from(round);
            p.host.in_step = vec![Box::new(move |l: &mut PhoneLocal| told_view(l, None, None, Some(app_ref), None, None, None, None, false))];
            p.input("K1", "knob2", InputValue::Relative(1));
            assert!(told(&p).is_empty(), "round {round}: the reference refused");
            assert_eq!(p.host.f.spectrum_ref_db, app_ref, "round {round}: the copy is the app's");
            p.host.in_step = Vec::new();
            p.frame();
            p.sent();
            told(&p);
        }
        p.sent();
        told(&p);
        // Two pans in one frame; the way out closes after the first.
        let (_keep, fresh) = mpsc::unbounded_channel();
        let mut rx = Some(std::mem::replace(&mut p.sent, fresh));
        let mut gone = Vec::new();
        for round in 0..2u8 {
            let was = local(&p).spectrum_pan;
            let first = Arc::new(Mutex::new(None));
            let seen = first.clone();
            let mut closing = rx.take();
            p.host.before_view_send = Some(Box::new(move |at, l: &PhoneLocal| {
                if at == 1 {
                    *seen.lock().unwrap() = Some(l.spectrum_pan);
                    if let Some(rx) = closing.as_mut() {
                        rx.close();
                    }
                }
            }));
            for _ in 0..2 {
                let shown = p.host.devices.shown("K1");
                p.events.send(PanelEvent::Input { serial: "K1".into(), control: "knob1".into(), value: InputValue::Relative(1), shown, others: p.host.devices.others("K1") }).unwrap();
            }
            p.frame();
            p.host.before_view_send = None;
            let first = first.lock().unwrap().take();
            if round == 0 {
                let first = first.expect("the second pan's turn came");
                assert!(first > was, "the first pan went");
                assert_eq!(told(&p), [(V::Pan, first)], "only the pan that went is told");
                assert_eq!(local(&p).spectrum_pan, first, "the second is not kept");
            } else {
                assert!(told(&p).is_empty(), "closed: nothing told");
                assert_eq!(local(&p).spectrum_pan, was, "closed: nothing kept");
            }
            gone.push(first);
        }
        // The way out closed: a zoom and a pan are not told and not kept, twice.
        for round in 0..2u8 {
            for pan in [false, true] {
                let was = local(&p);
                p.input("K1", knob(pan), InputValue::Relative(1));
                assert!(told(&p).is_empty(), "round {round}, pan {pan}");
                assert_eq!((local(&p).spectrum_zoom, local(&p).spectrum_pan), (was.spectrum_zoom, was.spectrum_pan), "round {round}, pan {pan}");
                p.frame();
            }
        }
    }

    /// RX1's spectrum knobs on the phone: nothing before the app told its view; then each turn
    /// steps from the one before, also two before the app answered, inside the app's sliders
    /// (`PHONE_VIEW`), with and without zoom below 2x. Zoom and pan go to the server with the
    /// value shown, and the pan a zoom no longer allows with it; the rest stays on the phone. Each
    /// turn tells the app its one value and keeps that one only, so a value the app changed
    /// meanwhile stays; a reference turned by hand ends the automatic one. RX2 has none. Twice
    /// on one phone, the second time from a view the app changed itself.
    #[test]
    fn rx1_s_spectrum_knobs_step_from_where_they_are() {
        use sdr_remote_logic::radio_fields::told_view;
        use RadioFunction::*;
        use SpectrumValue as V;
        let knobs = [("K1", "knob0", SpectrumZoom), ("K1", "knob1", SpectrumPan), ("K1", "knob2", RefLevel), ("K2", "knob0", SpectrumRange), ("K2", "knob1", WaterfallContrast), ("K2", "knob2", Rx2SpectrumZoom)];
        let config: String = knobs.iter().map(|(m, k, f)| format!("masterhub:{m}:{k}:{}\n", f.config_key())).collect();
        let mut p = Phone::new(&config);
        p.appear("K1", Module::Knob);
        p.appear("K2", Module::Knob);
        p.frame();
        let turn = |p: &mut Phone, n: usize, by: i8| {
            let (m, k, _) = knobs[n];
            p.input(m, k, InputValue::Relative(by));
        };
        let told = |p: &Phone| std::mem::take(&mut *p.views.lock().unwrap());
        let local = |p: &Phone| p.host.shared.local.lock().unwrap().clone();
        // Not told yet: nothing moves, nothing goes.
        for n in 0..5 {
            turn(&mut p, n, 1);
        }
        assert_eq!(p.sent(), Vec::<String>::new(), "before the app told its view");
        assert!(told(&p).is_empty());
        for round in 0..2u8 {
            let allow = round == 1;
            let (zoom, ref_db, range, contrast) = if round == 0 { (20.0f32, -30.0f32, 70.0f32, 1.0f32) } else { (8.0, -45.0, 100.0, 0.5) };
            told_view(&mut p.host.shared.local.lock().unwrap(), Some(zoom), Some(0.0), Some(ref_db), Some(range), Some(contrast), Some(true), Some(allow), true);
            p.frame();
            // Zoom twice before the app answered: the second from the first, sent as shown.
            turn(&mut p, 0, 1);
            turn(&mut p, 0, 1);
            let z2 = p.host.f.spectrum_zoom;
            assert!((z2 - zoom * 1.1 * 1.1).abs() < 1e-3, "round {round}: {z2}");
            let z1 = zoom * 1.1_f32.powi(1);
            assert_eq!(p.sent(), [format!("{:?}", Command::SetSpectrumZoom(z1)), format!("{:?}", Command::SetSpectrumZoom(z2))], "round {round}");
            assert_eq!(told(&p), [(V::Zoom, z1), (V::Zoom, z2)], "round {round}: one value each, no pan to clamp");
            assert_eq!(local(&p).spectrum_zoom, z2, "round {round}: kept for the next frame");
            // Pan as far as it goes either way, sent as shown.
            let limit = (0.5 - 0.5 / z2) * PHONE_VIEW.pan_share;
            for (by, to) in [(100i8, limit), (-100, -limit)] {
                turn(&mut p, 1, by);
                assert_eq!(p.host.f.spectrum_pan, to, "round {round}: pan by {by}");
                p.frame();
                assert_eq!(p.sent(), [format!("{:?}", Command::SetSpectrumPan(to))], "round {round}: pan by {by}");
                assert_eq!(told(&p), [(V::Pan, to)], "round {round}");
                assert_eq!(local(&p).spectrum_pan, to, "round {round}");
            }
            // A zoom out that no longer allows the pan: the pan comes in with it, as on the slider.
            let least = if allow { 1.0 } else { PHONE_VIEW.zoom_least };
            turn(&mut p, 0, -120);
            assert_eq!(p.host.f.spectrum_zoom, least, "round {round}: zoom below 2x {allow}");
            let narrow = ((0.5 - 0.5 / least) * PHONE_VIEW.pan_share).max(0.0);
            let pan = (-limit).clamp(-narrow, narrow);
            assert_eq!(p.host.f.spectrum_pan.to_bits(), pan.to_bits(), "round {round}");
            p.frame();
            assert_eq!(p.sent(), [format!("{:?}", Command::SetSpectrumZoom(least)), format!("{:?}", Command::SetSpectrumPan(pan))], "round {round}");
            assert_eq!(told(&p), [(V::Zoom, least), (V::Pan, pan)], "round {round}");
            turn(&mut p, 0, 120);
            assert_eq!(p.host.f.spectrum_zoom, PHONE_VIEW.zoom_most, "round {round}");
            p.host.midi_set_zoom(false, z2);
            p.frame();
            p.frame();
            p.sent();
            told(&p);
            // The app changes the range meanwhile; a reference by hand keeps it, and ends the
            // automatic one: a step of 5 dB.
            told_view(&mut p.host.shared.local.lock().unwrap(), None, None, None, Some(range + 10.0), None, None, None, true);
            turn(&mut p, 2, -1);
            assert_eq!(told(&p), [(V::Ref, ref_db - 5.0)], "round {round}");
            assert_eq!((local(&p).view.ref_db, local(&p).view.auto_ref, local(&p).view.range_db), (ref_db - 5.0, false, range + 10.0), "round {round}: the app's range stays");
            // A value the app changed after this frame took the view, before a panel's value of the
            // same frame: kept too, either way round.
            p.frame();
            told(&p);
            told_view(&mut p.host.shared.local.lock().unwrap(), None, None, None, Some(range + 20.0), None, None, None, true);
            p.host.midi_set_ref(false, ref_db - 5.0);
            assert_eq!(local(&p).view.range_db, range + 20.0, "round {round}: the app's range, in the frame");
            p.frame();
            told_view(&mut p.host.shared.local.lock().unwrap(), None, None, Some(ref_db - 10.0), None, None, Some(true), None, false);
            p.host.midi_set_range(false, range);
            assert_eq!((local(&p).view.ref_db, local(&p).view.auto_ref), (ref_db - 10.0, true), "round {round}: the app's reference, in the frame");
            assert_eq!(told(&p), [(V::Ref, ref_db - 5.0), (V::Range, range)], "round {round}");
            told_view(&mut p.host.shared.local.lock().unwrap(), None, None, Some(ref_db - 5.0), None, None, Some(false), None, false);
            // A step on a value the app told after this frame took it rests on a value gone: not
            // taken, so nothing goes, is kept or is told, each value; told before the frame took it,
            // or after the step, the step goes. Twice.
            for pass in 0..2u8 {
                p.frame();
                p.sent();
                told(&p);
                let app = move |w: V, l: &mut PhoneLocal| {
                    let v = match w { V::Zoom => z2 * 1.5, V::Pan => 0.001, V::Ref => ref_db - 7.0, V::Range => range + 3.0, V::Contrast => contrast * 1.5 };
                    told_view(l, (w == V::Zoom).then_some(v), (w == V::Pan).then_some(v), (w == V::Ref).then_some(v), (w == V::Range).then_some(v), (w == V::Contrast).then_some(v), None, None, false);
                    v
                };
                let step = |p: &mut Phone, w: V| match w {
                    V::Zoom => p.host.midi_set_zoom(false, z2 * 1.1),
                    V::Pan => p.host.midi_set_pan(false, 0.0),
                    V::Ref => p.host.midi_set_ref(false, ref_db - 6.0),
                    V::Range => p.host.midi_set_range(false, range + 1.0),
                    V::Contrast => p.host.midi_set_contrast(false, contrast * 1.1),
                };
                fn at_local(l: &PhoneLocal, w: V) -> f32 {
                    match w { V::Zoom => l.spectrum_zoom, V::Pan => l.spectrum_pan, V::Ref => l.view.ref_db, V::Range => l.view.range_db, V::Contrast => l.view.contrast }
                }
                let at = |p: &Phone, w: V| at_local(&local(p), w);
                for w in [V::Zoom, V::Pan, V::Ref, V::Range, V::Contrast] {
                    let v = app(w, &mut p.host.shared.local.lock().unwrap());
                    step(&mut p, w);
                    assert_eq!(at(&p, w), v, "round {round}, pass {pass}: {w:?}, the app's stays");
                    assert!(told(&p).is_empty(), "round {round}, pass {pass}: {w:?} not told");
                    p.frame();
                    assert_eq!(p.sent(), Vec::<String>::new(), "round {round}, pass {pass}: {w:?} not sent");
                    // Told before the frame took it: the step goes (zoom and pan told as their
                    // command goes, at the end of a frame).
                    step(&mut p, w);
                    if matches!(w, V::Zoom | V::Pan) {
                        p.frame();
                    }
                    assert_eq!(told(&p).first().map(|t| t.0), Some(w), "round {round}, pass {pass}: {w:?} taken from the frame's value");
                    // And the app's value told after the step, in the step's frame: the app's is newer,
                    // also once the frame's commands went, and the step's callback carries the count
                    // it rested on.
                    p.frame();
                    p.sent();
                    told(&p);
                    p.views_app_told.lock().unwrap().clear();
                    let rested_on = p.host.view_told_taken[w as usize];
                    let v = app(w, &mut PhoneLocal::default());
                    p.host.after_events = Some(Box::new(move |l: &mut PhoneLocal| {
                        app(w, l);
                    }));
                    turn(&mut p, w as usize, 1);
                    if matches!(w, V::Zoom | V::Pan) {
                        // Its command held back, so not shown either.
                        assert!(told(&p).is_empty(), "round {round}, pass {pass}: {w:?} held back, not told");
                    } else {
                        assert_eq!(told(&p).first().map(|t| t.0), Some(w), "round {round}, pass {pass}: {w:?} stepped in the frame");
                        assert_eq!(p.views_app_told.lock().unwrap().first(), Some(&rested_on), "round {round}, pass {pass}: {w:?}, the count the step rested on");
                    }
                    assert_eq!(at(&p, w), v, "round {round}, pass {pass}: {w:?}, the app's after the frame's commands");
                    assert!(!p.sent().iter().any(|c| c.starts_with("SetSpectrumZoom") || c.starts_with("SetSpectrumPan")), "round {round}, pass {pass}: {w:?}, no zoom or pan of the panel after the app's");
                    p.views_app_told.lock().unwrap().clear();
                }
                // The app tells inside a step, after it was found steppable and before it is kept:
                // the step is not kept, told or sent, and the app's value stays, so the next step
                // goes from it.
                for w in [V::Ref, V::Range, V::Contrast, V::Zoom, V::Pan] {
                    p.frame();
                    p.sent();
                    told(&p);
                    p.views_app_told.lock().unwrap().clear();
                    let rested_on = p.host.view_told_taken[w as usize];
                    let v = app(w, &mut PhoneLocal::default());
                    p.host.in_step = vec![Box::new(move |l: &mut PhoneLocal| {
                        app(w, l);
                    })];
                    turn(&mut p, w as usize, 1);
                    assert!(told(&p).is_empty(), "round {round}, pass {pass}: {w:?} inside the step, not told");
                    assert!(!p.sent().iter().any(|c| c.starts_with("SetSpectrumZoom") || c.starts_with("SetSpectrumPan")), "round {round}, pass {pass}: {w:?} inside the step, not sent");
                    assert_eq!(at(&p, w), v, "round {round}, pass {pass}: {w:?} inside the step, the app's stays");
                    assert_eq!(p.host.shared.local.lock().unwrap().view_told[w as usize], rested_on.wrapping_add(1), "round {round}, pass {pass}: {w:?}, the app's count moved on");
                    // The next step goes from the app's value.
                    turn(&mut p, w as usize, 1);
                    assert_eq!(told(&p).first().map(|t| t.0), Some(w), "round {round}, pass {pass}: {w:?}, the next step");
                    assert_ne!(at(&p, w), v, "round {round}, pass {pass}: {w:?}, the next step moved on from the app's");
                    p.host.in_step = Vec::new();
                }
                // Zoom below 2x is a limit a zoom step rests on: the app turning it off in the step's
                // frame, inside the step or before it, holds the step back.
                {
                    let allow_was = local(&p).view.allow_zoom_below_2x;
                    told_view(&mut p.host.shared.local.lock().unwrap(), Some(2.0), Some(0.0), None, None, None, None, Some(true), false);
                    p.frame();
                    p.sent();
                    told(&p);
                    let off = |l: &mut PhoneLocal| {
                        told_view(l, None, None, None, None, None, None, Some(false), false);
                    };
                    p.host.in_step = vec![Box::new(off)];
                    turn(&mut p, V::Zoom as usize, -1);
                    assert!(told(&p).is_empty(), "round {round}, pass {pass}: below 2x turned off inside the step");
                    assert_eq!(p.sent(), Vec::<String>::new(), "round {round}, pass {pass}: below 2x turned off inside the step, nothing sent");
                    told_view(&mut p.host.shared.local.lock().unwrap(), None, None, None, None, None, None, Some(true), false);
                    p.frame();
                    p.sent();
                    p.host.after_events = Some(Box::new(off));
                    turn(&mut p, V::Zoom as usize, -1);
                    assert!(told(&p).is_empty(), "round {round}, pass {pass}: below 2x turned off after the step");
                    assert_eq!(p.sent(), Vec::<String>::new(), "round {round}, pass {pass}: below 2x turned off after the step, nothing sent");
                    assert!(!local(&p).view.allow_zoom_below_2x && local(&p).spectrum_zoom >= 2.0, "round {round}, pass {pass}: no zoom below 2x");
                    told_view(&mut p.host.shared.local.lock().unwrap(), Some(z2), Some(0.0), None, None, None, None, Some(allow_was), false);
                    p.frame();
                    p.sent();
                    told(&p);
                }
                // Zoom and pan rest on each other: the app's pan told after the frame took it stops a
                // zoom step, which would clamp the pan from before, and the app's zoom a pan step.
                for (told_w, step_w) in [(V::Pan, V::Zoom), (V::Zoom, V::Pan)] {
                    p.frame();
                    p.sent();
                    let v = app(told_w, &mut p.host.shared.local.lock().unwrap());
                    step(&mut p, step_w);
                    assert!(told(&p).is_empty(), "round {round}, pass {pass}: {step_w:?} after the app's {told_w:?}");
                    p.frame();
                    assert_eq!(p.sent(), Vec::<String>::new(), "round {round}, pass {pass}: {step_w:?} after the app's {told_w:?}, nothing sent");
                    assert_eq!(at(&p, told_w), v, "round {round}, pass {pass}: the app's {told_w:?} stays");
                }
                // The app's own slider sends zoom or pan at once and tells it later: before a step,
                // the step is not taken; after it, the step's commands do not go.
                for (slid, step_w) in [(V::Pan, V::Zoom), (V::Zoom, V::Pan), (V::Pan, V::Pan), (V::Zoom, V::Zoom)] {
                    let slide = move |l: &mut PhoneLocal| {
                        let c = if slid == V::Zoom { Command::SetSpectrumZoom(z2 * 1.25) } else { Command::SetSpectrumPan(-0.002) };
                        l.command_sent(&c);
                        at_local(l, slid)
                    };
                    p.frame();
                    p.sent();
                    let v = slide(&mut p.host.shared.local.lock().unwrap());
                    step(&mut p, step_w);
                    assert!(told(&p).is_empty(), "round {round}, pass {pass}: {step_w:?} after the app's {slid:?} slider");
                    p.frame();
                    assert_eq!(p.sent(), Vec::<String>::new(), "round {round}, pass {pass}: {step_w:?} after the app's {slid:?} slider, nothing sent");
                    assert_eq!(at(&p, slid), v, "round {round}, pass {pass}: the app's {slid:?} slider stays");
                    // The slider after the step, in the same frame: the step's commands wait for
                    // the frame's end, and then do not go.
                    told_view(&mut p.host.shared.local.lock().unwrap(), Some(z2), Some(0.0), None, None, None, None, None, false);
                    p.frame();
                    p.sent();
                    let v = slide(&mut PhoneLocal { spectrum_zoom: z2, spectrum_pan: 0.0, ..PhoneLocal::default() });
                    p.host.after_events = Some(Box::new(move |l: &mut PhoneLocal| {
                        slide(l);
                    }));
                    turn(&mut p, step_w as usize, 1);
                    assert!(told(&p).is_empty(), "round {round}, pass {pass}: {step_w:?} before the slider, held back so not told");
                    assert!(!p.sent().iter().any(|c| c.starts_with("SetSpectrumZoom") || c.starts_with("SetSpectrumPan")), "round {round}, pass {pass}: {step_w:?} before the app's {slid:?} slider, not sent after it");
                    assert_eq!(at(&p, slid), v, "round {round}, pass {pass}: the app's {slid:?} slider after the panel's step");
                    told_view(&mut p.host.shared.local.lock().unwrap(), Some(z2), Some(0.0), None, None, None, None, None, false);
                }
            }
            told_view(&mut p.host.shared.local.lock().unwrap(), Some(z2), Some(0.0), Some(ref_db - 5.0), Some(range + 10.0), Some(contrast), Some(false), None, false);
            p.frame();
            p.sent();
            told(&p);
            // Each value a panel sets carries how often the app had told that value: a value the
            // app tells after it is newer, which the app sees by its own count.
            p.frame();
            told(&p);
            p.views_app_told.lock().unwrap().clear();
            let count = |p: &Phone, w: V| p.host.shared.local.lock().unwrap().view_told[w as usize];
            let before = count(&p, V::Range);
            p.host.midi_set_range(false, range);
            told_view(&mut p.host.shared.local.lock().unwrap(), None, None, None, Some(range + 1.0), None, None, None, true);
            told_view(&mut p.host.shared.local.lock().unwrap(), None, None, None, Some(f32::NAN), None, None, None, true);
            assert_eq!(count(&p, V::Range), before + 2, "round {round}: each told, also one not taken");
            p.frame();
            p.host.midi_set_range(false, range);
            assert_eq!(std::mem::take(&mut *p.views_app_told.lock().unwrap()), [before, before + 2], "round {round}");
            assert_eq!(told(&p).len(), 2, "round {round}");
            for w in [V::Zoom, V::Pan, V::Ref, V::Contrast] {
                let n = count(&p, w);
                told_view(&mut p.host.shared.local.lock().unwrap(), (w == V::Zoom).then_some(z2), (w == V::Pan).then_some(0.0), (w == V::Ref).then_some(ref_db - 5.0), None, (w == V::Contrast).then_some(contrast), None, None, false);
                assert_eq!(count(&p, w), n + 1, "round {round}: {w:?} counts on its own");
                assert_eq!(count(&p, V::Range), before + 2, "round {round}: {w:?} leaves the range's count");
            }
            // An automatic reference does not count: a panel's reference is never older than it.
            let n = count(&p, V::Ref);
            told_view(&mut p.host.shared.local.lock().unwrap(), None, None, Some(-20.0), None, None, Some(true), None, true);
            told_view(&mut p.host.shared.local.lock().unwrap(), None, None, Some(-21.0), None, None, None, None, true);
            assert_eq!(count(&p, V::Ref), n, "round {round}: automatic references");
            told_view(&mut p.host.shared.local.lock().unwrap(), None, None, Some(ref_db - 5.0), None, None, Some(false), None, false);
            assert_eq!(count(&p, V::Ref), n + 1, "round {round}: by hand");
            // Range and contrast to their ends, each kept on its own.
            p.frame();
            turn(&mut p, 3, 100);
            turn(&mut p, 4, -100);
            assert_eq!(told(&p), [(V::Range, *PHONE_VIEW.range_db.end()), (V::Contrast, *PHONE_VIEW.contrast.start())], "round {round}");
            let l = local(&p);
            assert_eq!((l.view.ref_db, l.view.range_db, l.view.contrast, l.view.auto_ref, l.view.allow_zoom_below_2x), (ref_db - 5.0, *PHONE_VIEW.range_db.end(), *PHONE_VIEW.contrast.start(), false, allow), "round {round}");
            p.frame();
            assert_eq!(p.sent(), Vec::<String>::new(), "round {round}: reference, range and contrast stay on the phone");
            // The app's automatic reference, from before it heard of the turn, does not undo it; a
            // reference the app set by hand does, and so does the automatic one turned on again.
            let at = |p: &Phone| p.host.shared.local.lock().unwrap().view.ref_db;
            told_view(&mut p.host.shared.local.lock().unwrap(), None, None, Some(-12.0), None, None, None, None, true);
            assert_eq!(at(&p), ref_db - 5.0, "round {round}: an automatic reference after the turn");
            told_view(&mut p.host.shared.local.lock().unwrap(), None, None, Some(-13.0), None, None, None, None, false);
            assert_eq!(at(&p), -13.0, "round {round}: by hand");
            told_view(&mut p.host.shared.local.lock().unwrap(), None, None, Some(-14.0), None, None, Some(true), None, true);
            assert_eq!(at(&p), -14.0, "round {round}: automatic again");
            // RX2 has no spectrum on the phone, also asked for straight.
            p.frame();
            let before = (p.host.f.spectrum_zoom, p.host.f.spectrum_ref_db);
            p.host.midi_set_zoom(true, 50.0);
            p.host.midi_set_ref(true, -60.0);
            assert_eq!((p.host.f.spectrum_zoom, p.host.f.spectrum_ref_db), before, "round {round}: RX2 sets nothing");
            turn(&mut p, 5, 1);
            assert_eq!(p.sent(), Vec::<String>::new(), "round {round}: RX2");
            assert!(told(&p).is_empty(), "round {round}: RX2 tells nothing");
        }
    }

    /// The limits a panel keeps RX1's view in are those of the app's sliders, and of the screen's
    /// pan that follows a zoom: two languages, so held here.
    #[test]
    fn the_phone_s_view_limits_are_the_app_s_sliders() {
        let sliders = include_str!("../android/app/src/main/java/com/sdrremote/ui/components/SpectrumView.kt");
        let screen = include_str!("../android/app/src/main/java/com/sdrremote/ui/screens/MainScreen.kt");
        let v = &PHONE_VIEW;
        for (src, line) in [
            (sliders, format!("val zoomMin = if (allowZoomBelow2x) 1f else {}f", v.zoom_least)),
            (sliders, format!("value = ln(zoom.coerceIn(zoomMin, {}f) / zoomMin)", v.zoom_most)),
            (sliders, format!("val maxPan = (0.5f - 0.5f / zoom) * {}f", v.pan_share)),
            (screen, format!("val maxPan = (0.5f - 0.5f / z) * {}f", v.pan_share)),
            (sliders, format!("valueRange = {}f..{}f,", v.ref_db.start(), v.ref_db.end())),
            (sliders, format!("valueRange = {}f..{}f,", v.range_db.start(), v.range_db.end())),
            (sliders, format!("val newContrast = 10f.pow(t).coerceIn({}f, {}f)", v.contrast.start(), v.contrast.end())),
        ] {
            assert_eq!(src.matches(line.as_str()).count(), 1, "{line}");
        }
    }

    /// The app's side of RX1's view, where no toets runs (no Kotlin harness): each of the seven
    /// values goes to the panels when it changed, the automatic reference goes along; a panel's
    /// value is confirmed field by field, and each of the five sets its own state. And the TX gate
    /// of the keys and the radio buttons reads the PTT asked for now.
    #[test]
    fn the_app_tells_and_takes_rx1_s_view_value_by_value() {
        let vm = include_str!("../android/app/src/main/java/com/sdrremote/viewmodel/SdrViewModel.kt").replace("\r\n", "\n");
        let tell = &vm[vm.find("private fun tellSpectrumLook()").unwrap()..];
        let tell = &tell[..tell.find("\n    }\n").unwrap()];
        for field in ["zoom", "pan", "ref", "range", "contrast", "autoRef", "allowBelow2x"] {
            assert_eq!(tell.matches(&format!("v.{field}.takeIf {{ a == null || it != a.{field} }},")).count(), 1, "{field}");
        }
        assert_eq!(tell.matches("                    v.autoRef,\n").count(), 1, "ref_by_auto");
        // In the order of `set_phone_view` and of `SpectrumValue`, each from its own state.
        let order = ["ZOOM to v.zoom", "PAN to v.pan", "REF to v.ref", "RANGE to v.range", "CONTRAST to v.contrast"];
        let at: Vec<usize> = order.iter().map(|o| tell.find(&format!("SpectrumValue.{o}.takeIf")).unwrap_or_else(|| panic!("{o}"))).collect();
        assert!(at.windows(2).all(|w| w[0] < w[1]), "the order told");
        // The whole list, five pairs and nothing after: one more pair would count twice there and
        // once here.
        let pairs: String = ["ZOOM", "PAN", "REF", "RANGE", "CONTRAST"]
            .iter()
            .map(|w| {
                let f = w.to_lowercase();
                format!("                    SpectrumValue.{w} to v.{f}.takeIf {{ a == null || it != a.{f} }},\n")
            })
            .collect();
        assert_eq!(tell.matches(&format!("val told = listOf(\n{pairs}                )\n")).count(), 1, "the told list whole");
        assert_eq!(tell.matches("told").count(), 7, "told built once, read by its five, counted in one loop");
        let args: String = (0..5).map(|i| format!("                    told[{i}].second,\n")).collect();
        assert!(tell.contains(&format!("b.setPhoneView(\n{args}")), "the arguments in that order");
        assert!(tell.contains("for ((what, value) in told) if (value != null && !(what == SpectrumValue.REF && v.autoRef)) lookTold[what.ordinal]++"), "each value told counts, an automatic reference not");
        let look = &vm[vm.find("private fun spectrumLook() = SpectrumLook(").unwrap()..];
        let look = &look[..look.find("\n    )\n").unwrap()];
        let sources = ["spectrumZoomState.floatValue", "spectrumPanState.floatValue", "spectrumRefState.floatValue", "spectrumRangeState.floatValue", "waterfallContrastState.floatValue", "autoRefEnabledState.value", "allowZoomBelow2xState.value"];
        let at: Vec<usize> = sources.iter().map(|o| look.find(o).unwrap_or_else(|| panic!("{o}"))).collect();
        assert!(at.windows(2).all(|w| w[0] < w[1]), "the view read in the order of its fields");
        assert!(vm.contains("val zoom: Float, val pan: Float, val ref: Float, val range: Float, val contrast: Float,\n        val autoRef: Boolean, val allowBelow2x: Boolean,"));
        let take = &vm[vm.find("private fun panelSpectrumSet(").unwrap()..];
        let take = &take[..take.find("\n    }\n").unwrap()];
        for (state, copy) in [
            ("spectrumZoomState.floatValue = value", "agreed.copy(zoom = value)"),
            ("spectrumPanState.floatValue = value", "agreed.copy(pan = value)"),
            ("spectrumRefState.floatValue = value", "agreed.copy(ref = value, autoRef = false)"),
            ("spectrumRangeState.floatValue = value", "agreed.copy(range = value)"),
            ("waterfallContrastState.floatValue = value", "agreed.copy(contrast = value)"),
        ] {
            assert_eq!((take.matches(state).count(), take.matches(copy).count()), (1, 1), "{state}");
        }
        assert_eq!(vm.matches("lookAgreed = ").count(), 2, "set by the teller and by a panel's value only");
        // The tellers' first emission runs inside `init`: what it reads and writes is declared
        // before it, or it is null then (a crash at start) and set again after it.
        let init = vm.find("\n    init {\n").unwrap();
        for field in [
            "private var lookAgreed: SpectrumLook? = null",
            "private val lookTold = IntArray(",
            "private var tabBeforeKey: Pair<TabShown, TabShown>? = null",
            // And what the poll reads, which `init` starts.
            "private var lastTxChainRadio: Int = -1",
            "private var thetisAutostartSent: Boolean? = null",
            "private var lastHeadsetActive: Boolean? = null",
            "private var lastHeadsetForEq: Boolean? = null",
            "private val networkMeter = ",
        ] {
            assert!(vm.find(field).unwrap_or_else(|| panic!("{field}")) < init, "{field} before init");
        }
        // A panel's value older than the app's is not taken: told since, or changed here.
        // The refusal stops: log and return, nothing after it for that value.
        assert!(take.contains("if (lookTold[what.ordinal].toUInt() != appTold || changedHere) {\n            Log.i(TAG, \"Panels: RX1's spectrum $what from a panel, older than the app's, not shown\")\n            return\n        }\n"));
        // The count moves in one place only: told, then read.
        assert_eq!(vm.matches("lookTold").count(), 3, "declared, raised once, read once");
        assert_eq!(vm.matches("lookTold[what.ordinal]++").count(), 1);
        let changed = &take[take.find("val changedHere = when (what) {").unwrap()..];
        for f in ["ZOOM -> mine.zoom != agreed.zoom", "PAN -> mine.pan != agreed.pan", "REF -> mine.ref != agreed.ref && !mine.autoRef", "RANGE -> mine.range != agreed.range", "CONTRAST -> mine.contrast != agreed.contrast"] {
            assert!(changed.contains(&format!("SpectrumValue.{f}\n")), "{f}");
        }
        assert_eq!(vm.matches("private fun transmittingNow(): Boolean = ptt.asking() != null").count(), 1);
        assert_eq!(vm.matches("if (transmittingNow()) {").count(), 2, "the audio key and selectRadio");
        assert!(!vm.contains("_state.value.transmitting") && !vm.contains("if (st.transmitting)"), "no gate on the poll's copy");
        // A window key's way back is a tab with its radio, chosen through the radio buttons' gate,
        // and gone with any other tab or radio.
        assert_eq!(vm.matches("private data class TabShown(val devices: Boolean, val chat: Boolean, val subTab: Int, val radio: Int)").count(), 1);
        let show = &vm[vm.find("private fun show(tab: TabShown): Boolean {").unwrap()..];
        assert!(show[..show.find("\n    }\n").unwrap()].contains("selectRadio(tab.radio)"));
        let screen = &vm[vm.find("private fun tellScreen()").unwrap()..];
        let screen = &screen[..screen.find("\n    }\n").unwrap()];
        assert!(screen.contains("val tab = tabShown()\n"), "compared as it is now, not as a flow told it");
        assert_eq!(screen.matches("if (tabBeforeKey?.second != tab) tabBeforeKey = null").count(), 1);
        // Back only while the screen is as the key left it, and never to a radio not there.
        let key = &vm[vm.find("private fun panelWindowKey(").unwrap()..];
        let key = &key[..key.find("\n    }\n").unwrap()];
        assert!(key.contains("if (before != null && before.second != now) {"));
        // A radio's own tab asks for its radio also when it is the one chosen: back, forth and shown.
        assert_eq!(key.matches("if (needsRadio(back) && !radioConnected(back.radio)) {\n                Log.i(TAG, \"Panels: the $name window key: radio not connected\")\n                tabBeforeKey = null\n                return\n").count(), 1);
        assert_eq!(key.matches("if (needsRadio(to) && !radioConnected(to.radio)) {\n            Log.i(TAG, \"Panels: the $name window key: radio not connected\")\n            return\n").count(), 1);
        assert!(show[..show.find("\n    }\n").unwrap()].contains("if (needsRadio(tab) && !radioConnected(tab.radio)) return false"));
        assert!(vm.contains("private fun needsRadio(tab: TabShown): Boolean =\n        tab.radio != sel() || (tab.devices && !tab.chat && tab.subTab == YAESU_DEVICE_TAB)\n"));
    }

    /// A window key on the phone: RX1's and the two radios' are there, RX2's not; each press is
    /// told to the app, which decides (`panelWindowKey`); the key shows the tab the app shows, a
    /// radio's only with that radio. Twice.
    #[test]
    fn a_window_key_tells_the_app_and_shows_its_tab() {
        use sdr_remote_logic::radio_fields::PhoneShows;
        use RadioFunction::*;
        let mut p = Phone::new("masterhub:P1:key0:rx1_window\nmasterhub:P1:key1:radio1_window\nmasterhub:P1:key2:radio2_window\nmasterhub:P1:key3:rx2_window\n");
        p.state(|s| (s.yaesu_heard, s.yaesu2_heard, s.yaesu2_connected) = (true, true, true));
        p.frame();
        assert!(!p.host.f.available(Rx2Window), "no RX2 window on the phone");
        for round in 0..2u8 {
            for (key, f, to) in [("key0", Rx1Window, (PhoneScreen::Radio, 0u8)), ("key1", Radio1Window, (PhoneScreen::Yaesu, 0)), ("key2", Radio2Window, (PhoneScreen::Yaesu, 1))] {
                assert!(p.host.f.available(f), "round {round}: {f:?}");
                for _ in 0..2 {
                    p.input("P1", key, InputValue::Press(true));
                    p.input("P1", key, InputValue::Press(false));
                }
                assert_eq!(std::mem::take(&mut *p.windows.lock().unwrap()), [to, to], "round {round}: {f:?} twice, no answer between");
            }
            p.input("P1", "key3", InputValue::Press(true));
            p.input("P1", "key3", InputValue::Press(false));
            assert!(p.windows.lock().unwrap().is_empty(), "round {round}: RX2's window");
            // What the app shows, on the keys.
            for (screen, radio, on) in [
                (PhoneScreen::Radio, 1, [true, false, false]),
                (PhoneScreen::Yaesu, 0, [false, true, false]),
                (PhoneScreen::Yaesu, 1, [false, false, true]),
                (PhoneScreen::Devices, 0, [false; 3]),
                (PhoneScreen::Chat, 1, [false; 3]),
            ] {
                p.host.shared.local.lock().unwrap().screen = PhoneShows { screen, radio };
                p.frame();
                let shown = [Rx1Window, Radio1Window, Radio2Window].map(|f| p.host.f.is_on(f));
                assert_eq!(shown, on.map(Some), "round {round}: {screen:?} {radio}");
            }
            assert_eq!(p.sent(), Vec::<String>::new(), "round {round}: a window key sends nothing");
        }
        // A radio's window without its radio: not there.
        p.state(|s| s.yaesu2_connected = false);
        p.frame();
        assert!(!p.host.f.available(Radio2Window));
    }

    /// A Yaesu audio key tells the app which radio's key it is, each press, also two before the app
    /// answered (the app decides on what it does by then); the key shows what the app listens to.
    /// Both radios, twice.
    #[test]
    fn a_yaesu_audio_key_tells_the_app_each_press() {
        use RadioFunction::*;
        let mut p = Phone::new("masterhub:P1:key0:radio1_audio\nmasterhub:P1:key1:radio2_audio\n");
        p.state(|s| (s.yaesu_heard, s.yaesu2_heard, s.yaesu2_connected) = (true, true, true));
        p.frame();
        for round in 0..2u8 {
            for (key, slot, func) in [("key0", 0u8, Radio1Audio), ("key1", 1, Radio2Audio)] {
                assert!(p.host.f.available(func), "round {round}: {func:?}");
                for _ in 0..2 {
                    p.input("P1", key, InputValue::Press(true));
                    p.input("P1", key, InputValue::Press(false));
                }
                assert_eq!(std::mem::take(&mut *p.listened.lock().unwrap()), [slot, slot], "round {round}: {func:?} twice, no answer between");
            }
        }
        // What the app listens to shows on the key, through the one way out; the key sends nothing.
        for (listening, on) in [(true, Some(true)), (false, Some(false))] {
            {
                let mut local = p.host.shared.local.lock().unwrap();
                local.yaesu_enabled = [true, false];
                local.command_sent(&Command::SetYaesuIsListeningRadio(listening));
            }
            p.frame();
            assert_eq!((p.host.f.is_on(Radio1Audio), p.host.f.is_on(Radio2Audio)), (on, Some(false)), "listening {listening}");
        }
        assert_eq!(p.sent(), Vec::<String>::new(), "the key sends nothing itself");
    }

    /// RX2's filter key on the phone holds the edges it sent against the server's, as RX1's, until
    /// the server's mode changes. Twice on one phone.
    #[test]
    fn rx2_s_filter_key_holds_what_it_sent() {
        let mut p = Phone::new("masterhub:P1:key0:rx2_filter_widen\n");
        p.state(|s| (s.rx2_enabled, s.rx2_present, s.rx2_heard, s.mode_rx2, s.filter_rx2_low_hz, s.filter_rx2_high_hz) = (true, true, true, 1, 600, 2400));
        p.frame();
        for round in 0..2u8 {
            let before = (p.host.f.rx2_filter_low_hz, p.host.f.rx2_filter_high_hz);
            p.input("P1", "key0", InputValue::Press(true));
            let shown = (p.host.f.rx2_filter_low_hz, p.host.f.rx2_filter_high_hz);
            assert!(shown.0 != before.0 && shown.1 != before.1, "round {round}: a step of both edges, {before:?} to {shown:?}");
            p.input("P1", "key0", InputValue::Press(false));
            let sent = p.sent();
            assert_eq!(sent.len(), 2, "round {round}: {sent:?}");
            assert!(sent.iter().all(|c| c.contains("Rx2Filter")), "round {round}: {sent:?}");
            assert_eq!((p.host.f.rx2_filter_low_hz, p.host.f.rx2_filter_high_hz), shown, "round {round}: the release keeps it");
            p.frame();
            assert_eq!((p.host.f.rx2_filter_low_hz, p.host.f.rx2_filter_high_hz), shown, "round {round}: held against the server's");
            assert!(p.held.0.lock().unwrap().rx2_filter_changed_at.is_some(), "round {round}");
            // The server's mode ends it.
            p.state(|s| s.mode_rx2 = if round == 0 { 0 } else { 1 });
            p.frame();
            assert_eq!((p.host.f.rx2_filter_low_hz, p.host.f.rx2_filter_high_hz), (600, 2400), "round {round}: the server's");
        }
    }

    /// The Yaesu's power knob on the phone shows what it sent while the radio still reads back the
    /// old value, and the radio's after it read it back. Twice on one phone.
    #[test]
    fn a_yaesu_power_knob_holds_what_it_sent() {
        let mut p = Phone::new("masterhub:K1:knob0:radio1_rf_power\n");
        p.appear("K1", Module::Knob);
        p.state(|s| (s.yaesu_heard, s.yaesu_tx_power) = (true, 40));
        p.frame();
        for round in 0..2u8 {
            assert_eq!(p.host.f.yaesu_rf_power, 40, "round {round}");
            p.input("K1", "knob0", InputValue::Relative(1));
            let sent = p.sent();
            assert_eq!(sent.len(), 1, "round {round}: {sent:?}");
            assert!(sent[0].starts_with("SetControl(YaesuRfPower"), "round {round}: {sent:?}");
            let shown = p.host.f.yaesu_rf_power;
            assert_ne!(shown, 40, "round {round}: a step");
            assert_eq!(p.held.0.lock().unwrap().yaesu[0].power_pending.map(|x| x.0), Some(shown), "round {round}: waits");
            p.frame();
            assert_eq!(p.host.f.yaesu_rf_power, shown, "round {round}: held against the radio's");
            // Read back, and the radio's after.
            let mut held = p.held.0.lock().unwrap();
            held.yaesu[0].changed_at = None;
            drop(held);
            p.state(|s| s.yaesu_tx_power = shown as u8);
            p.frame();
            assert_eq!(p.held.0.lock().unwrap().yaesu[0].power_pending, None, "round {round}: read back");
            p.state(|s| s.yaesu_tx_power = 40);
            p.frame();
        }
    }

    /// The steps of the list are taken, others not: none, one between two, one past the last.
    #[test]
    fn only_a_step_of_the_list_is_taken() {
        for hz in sdr_remote_logic::radio_function::ENCODER_STEPS {
            assert!(is_knob_step(hz), "{hz}");
        }
        for hz in [0, 2, 50, 999, 1_001, 10_000] {
            assert!(!is_knob_step(hz), "{hz}");
        }
    }

    /// The knob step the settings chose is the step of a turn, and a second choice the next one;
    /// it stays over a frame that takes the server's state again. Twice each.
    #[test]
    fn a_turn_tunes_the_step_the_settings_chose() {
        let mut p = Phone::new("masterhub:K1:knob0:vfo_a_tune\n");
        p.appear("K1", Module::Knob);
        let mut at = 7_100_000;
        p.state(|s| s.frequency_hz = at);
        p.frame();
        for step in [1_000u64, 10] {
            p.host.order(Order::EncoderStep(step));
            for round in 0..2 {
                p.input("K1", "knob0", InputValue::Relative(1));
                let sent = p.sent();
                assert_eq!(sent, vec![format!("SetFrequency({})", at + step)], "{step} Hz round {round}");
                at += step;
                p.state(|s| s.frequency_hz = at);
                p.frame();
            }
        }
    }

    /// A key held into a new session, or over a link that went and came back, holds nothing after
    /// it: the panel's PTT goes there, and its release does not stop what a key of the next session
    /// holds on the same transmitter. Both ways, twice each on one phone.
    #[test]
    fn a_key_of_the_last_session_stops_nothing_in_the_next() {
        use crate::bridge::PttTarget;
        let mut p = Phone::new("masterhub:P1:key0:ptt\nmasterhub:P1:key1:ptt\n");
        let mut generation = 1;
        for way in ["a new session", "the link went"] {
            for round in 0..2 {
                let at = format!("{way} round {round}");
                p.input("P1", "key0", InputValue::Press(true));
                assert_eq!(p.host.ptt.asking(), Some(PttTarget::Thetis), "{at}: the old key");
                if way == "a new session" {
                    generation += 1;
                    p.state(|s| s.session_generation = generation);
                    p.frame();
                } else {
                    p.state(|s| s.connected = false);
                    p.frame();
                    assert_eq!(p.host.ptt.asking(), None, "{at}: the link is gone");
                    p.state(|s| s.connected = true);
                    p.frame();
                }
                assert_eq!(p.host.ptt.asking(), None, "{at}: the last session's PTT goes");
                assert!(p.host.memory.ptt.is_empty(), "{at}: and no key holds it");
                p.input("P1", "key1", InputValue::Press(true));
                p.input("P1", "key0", InputValue::Press(false));
                assert_eq!(p.host.ptt.asking(), Some(PttTarget::Thetis), "{at}: the old key's release leaves the new");
                p.input("P1", "key1", InputValue::Press(false));
                assert_eq!(p.host.ptt.asking(), None, "{at}: the new key's release ends it");
            }
        }
    }

    /// A mode key while the tail of our own transmission runs (`tx_window_open`) gives no mode, as
    /// on the desktop: the server drops it while it transmits. After the tail, exactly one. For RX1
    /// and RX2, twice each.
    #[test]
    fn a_mode_key_waits_for_the_tail_of_the_transmission() {
        let mut p = Phone::new("masterhub:P1:key0:mode_usb\nmasterhub:P1:key1:rx2_mode_usb\n");
        for (key, command) in [("key0", "SetMode("), ("key1", "SetModeRx2(")] {
            for round in 0..2 {
                let at = format!("{key} round {round}");
                p.state(|s| s.tx_window_open = true);
                p.frame();
                p.input("P1", key, InputValue::Press(true));
                p.input("P1", key, InputValue::Press(false));
                assert_eq!(p.sent(), Vec::<String>::new(), "{at}: in the tail");
                p.state(|s| s.tx_window_open = false);
                p.frame();
                p.input("P1", key, InputValue::Press(true));
                p.input("P1", key, InputValue::Press(false));
                let sent = p.sent();
                assert_eq!(sent.iter().filter(|c| c.starts_with(command)).count(), 1, "{at}: after the tail {sent:?}");
            }
        }
    }

    /// Two clicks of a Yaesu's frequency knob before the radio answers tune two steps: the second
    /// goes on from what the first sent (the engine answers a Yaesu frequency only when the radio
    /// says it). Both radios, two rounds each.
    #[test]
    fn two_clicks_on_a_yaesu_tune_two_steps() {
        let mut p = Phone::new("masterhub:K1:knob0:radio1_frequency\nmasterhub:K1:knob1:radio2_frequency\n");
        p.appear("K1", Module::Knob);
        p.state(|s| (s.yaesu2_connected, s.yaesu_heard, s.yaesu2_heard, s.yaesu_freq_a, s.yaesu2_freq_a) = (true, true, true, 14_200_000, 7_100_000));
        p.frame();
        let step = sdr_remote_logic::radio_function::ENCODER_STEP_HZ;
        for (knob, command) in [("knob0", "SetYaesuFreq"), ("knob1", "SetYaesu2Freq")] {
            for round in 0..2 {
                let at = if knob == "knob0" { p.host.f.yaesu_freq_a } else { p.host.f.yaesu2_freq_a };
                p.input("K1", knob, InputValue::Relative(1));
                p.frame();
                p.input("K1", knob, InputValue::Relative(1));
                let sent = p.sent();
                assert_eq!(sent, vec![format!("{command}({})", at + step), format!("{command}({})", at + 2 * step)], "{knob} round {round}");
                p.state(|s| if knob == "knob0" { s.yaesu_freq_a = at + 2 * step } else { s.yaesu2_freq_a = at + 2 * step });
                p.frame();
            }
        }
    }

    /// The wizard is read at the press: one that comes up between two frames lets a press in the
    /// next frame key nothing, before that frame could see it as an order; and a key held when it
    /// comes up lets go at the next frame. When it goes, a press keys again. Twice.
    #[test]
    fn a_press_reads_the_wizard_at_the_press() {
        let mut p = Phone::new("masterhub:P1:key0:ptt\n");
        for round in 0..2 {
            let at = format!("round {round}");
            p.host.shared.without_controls.set(true);
            p.input("P1", "key0", InputValue::Press(true));
            assert_eq!(p.host.ptt.asking(), None, "{at}: in the frame it came up in");
            p.input("P1", "key0", InputValue::Press(false));
            p.host.shared.without_controls.set(false);
            p.input("P1", "key0", InputValue::Press(true));
            assert_eq!(p.host.ptt.asking(), Some(crate::bridge::PttTarget::Thetis), "{at}: it went");
            let told = p.told();
            p.host.shared.without_controls.set(true);
            p.frame();
            assert_eq!(p.host.ptt.asking(), None, "{at}: held when it came up");
            assert!(p.told() > told, "{at}: the app is told");
            p.input("P1", "key0", InputValue::Press(false));
            p.host.shared.without_controls.set(false);
            p.frame();
            // Up and gone again before a frame saw it: a key held then lets go all the same.
            p.input("P1", "key0", InputValue::Press(true));
            assert_eq!(p.host.ptt.asking(), Some(crate::bridge::PttTarget::Thetis), "{at}: keyed again");
            let told = p.told();
            p.host.shared.without_controls.set(true);
            p.host.shared.without_controls.set(false);
            p.frame();
            assert_eq!(p.host.ptt.asking(), None, "{at}: up and gone between frames");
            assert!(p.told() > told, "{at}: the app is told of that too");
            p.input("P1", "key0", InputValue::Press(false));
            p.frame();
        }
    }

    /// The wizard's two facts are one value: coming up sets both at once, going clears only that it
    /// is up, and the frames take that it came up once. Twice on one flag.
    #[test]
    fn the_wizard_coming_up_is_one_step() {
        let flag = WizardFlag::default();
        for round in 0..2 {
            let at = format!("round {round}");
            assert!(!flag.shown() && !flag.came_up(), "{at}: at rest");
            flag.set(true);
            assert!(flag.shown(), "{at}: up");
            assert!(flag.came_up() && flag.shown(), "{at}: it came up, and is up still");
            assert!(!flag.came_up(), "{at}: taken once");
            flag.set(true);
            flag.set(false);
            assert!(!flag.shown(), "{at}: gone");
            assert!(flag.came_up(), "{at}: up and gone before a frame looked");
            flag.set(false);
            assert!(!flag.came_up() && !flag.shown(), "{at}: gone twice");
        }
        let text = sdr_remote_core::source_text::production_code(include_str!("panels.rs"));
        let set = &text[text.find("impl WizardFlag {").expect("the flag")..];
        let set = &set[..set.find("\n}\n").expect("its end")];
        assert!(set.contains("self.0.fetch_or(Self::SHOWN | Self::CAME_UP, Ordering::SeqCst);"), "both in one write: {set}");
        assert_eq!(set.matches(".store(").count(), 0, "no second write");
    }

    /// What the settings give the panels, as a test sees it.
    #[derive(Default)]
    struct Given(Mutex<Vec<String>>);

    impl PanelOrders for Given {
        fn set_config(&self, config: SurfaceConfig) {
            self.0.lock().unwrap().push(format!("config {}", config.mappings.len()));
        }
        fn set_encoder_step(&self, hz: u64) {
            self.0.lock().unwrap().push(format!("step {hz}"));
        }
        fn set_icon_dir(&self, dir: std::path::PathBuf) {
            self.0.lock().unwrap().push(format!("icons {}", dir.display()));
        }
        fn wake(&self) {
            self.0.lock().unwrap().push("wake".into());
        }
    }

    impl Given {
        fn take(&self) -> Vec<String> {
            std::mem::take(&mut self.0.lock().unwrap())
        }
    }

    /// Each setting is kept for the panels' start and given to running ones: set before a start, the
    /// start gives it; set while they run, they get it at once; a step not of the list is not kept
    /// nor given. The panel file, the knob step, the pictures' folder and the wizard, twice on one
    /// bridge's settings.
    #[test]
    fn a_setting_is_kept_for_the_start_and_given_to_running_panels() {
        let settings = PanelSettings::default();
        let (two, unread) = SurfaceConfig::parse("masterhub:P1:key0:ptt\nmasterhub:P1:key1:yaesu_ptt\n");
        assert!(unread.is_empty(), "{unread:?}");
        let (one, _) = SurfaceConfig::parse("masterhub:P1:key0:ptt\n");
        for round in 0..2 {
            let at = format!("round {round}");
            let before = Given::default();
            settings.set_config(two.clone(), None);
            assert!(settings.set_encoder_step(1_000, None), "{at}");
            assert!(!settings.set_encoder_step(7, None), "{at}: not of the list");
            settings.set_without_controls(true, None);
            let dir = settings.set_icon_home(std::path::Path::new("home"), None);
            assert_eq!(dir, std::path::Path::new("home").join(sdr_remote_logic::panel_icons::ICON_DIR), "{at}");
            settings.start(&before);
            assert_eq!(before.take(), ["config 2".to_string(), "step 1000".into(), format!("icons {}", dir.display()), "wake".into()], "{at}: the start");
            assert!(settings.without_controls().shown(), "{at}: the frames read it");
            let running = Given::default();
            settings.set_config(one.clone(), Some(&running));
            assert!(settings.set_encoder_step(10, Some(&running)), "{at}");
            assert!(!settings.set_encoder_step(2_000, Some(&running)), "{at}: not of the list");
            settings.set_without_controls(false, Some(&running));
            let other = settings.set_icon_home(std::path::Path::new("other"), Some(&running));
            assert_eq!(running.take(), ["config 1".to_string(), "step 10".into(), "wake".into(), format!("icons {}", other.display())], "{at}: while they run");
            assert_eq!(settings.encoder_step(), 10, "{at}");
            assert!(!settings.without_controls().shown(), "{at}");
        }
    }

    /// A setting set as the panels start: a setter that finds no panels holds their start off until
    /// it has kept the setting, so the panels started get it. Twice.
    #[test]
    fn a_setting_set_as_the_panels_start_reaches_them() {
        for round in 0..2 {
            let settings = Arc::new(PanelSettings::default());
            let started: Arc<Mutex<Option<Arc<Given>>>> = Arc::default();
            let (inside_tx, inside) = std_mpsc::channel();
            let (go, go_rx) = std_mpsc::channel::<()>();
            let setter = {
                let (settings, started) = (Arc::clone(&settings), Arc::clone(&started));
                std::thread::spawn(move || {
                    settings.set_with(
                        || {
                            let found = started.lock().unwrap().clone();
                            inside_tx.send(()).unwrap();
                            go_rx.recv().unwrap();
                            found
                        },
                        |s, running| {
                            assert!(matches!(s.gate.try_lock(), Err(std::sync::TryLockError::WouldBlock)), "kept under the gate");
                            s.set_encoder_step(10, running)
                        },
                    )
                })
            };
            inside.recv().unwrap();
            let starter = {
                let (settings, started) = (Arc::clone(&settings), Arc::clone(&started));
                std::thread::spawn(move || {
                    settings.starting(|s| {
                        assert!(matches!(s.gate.try_lock(), Err(std::sync::TryLockError::WouldBlock)), "the start under the gate");
                        let p = Arc::new(Given::default());
                        s.start(&*p);
                        *started.lock().unwrap() = Some(p);
                    })
                })
            };
            // A start that did not wait would have read the step before it was kept.
            std::thread::sleep(Duration::from_millis(100));
            go.send(()).unwrap();
            assert!(setter.join().unwrap(), "round {round}");
            starter.join().unwrap();
            let p = started.lock().unwrap().clone().expect("started");
            assert!(p.take().contains(&"step 10".to_string()), "round {round}: the panels have the step");
        }
    }

    /// A setting set while panels run is kept and given to those panels, under the gate (the
    /// lookup and the setting alike), the step and the folder of pictures alike; a start after it
    /// reads the last. Twice on one set of settings, the folder another each time.
    #[test]
    fn a_setting_reaches_the_panels_that_run() {
        let settings = PanelSettings::default();
        let running = Arc::new(Given::default());
        let gated = |s: &PanelSettings| matches!(s.gate.try_lock(), Err(std::sync::TryLockError::WouldBlock));
        for (round, hz, home) in [(0, 10, "home"), (1, 1_000, "away")] {
            let found = || {
                assert!(gated(&settings), "round {round}: the lookup under the gate");
                Some(Arc::clone(&running))
            };
            assert!(settings.set_with(found, |s, p| { assert!(gated(s), "round {round}"); s.set_encoder_step(hz, p) }), "round {round}");
            let dir = settings.set_with(found, |s, p| { assert!(gated(s), "round {round}"); s.set_icon_home(std::path::Path::new(home), p) });
            assert_eq!(dir, std::path::Path::new(home).join(sdr_remote_logic::panel_icons::ICON_DIR), "round {round}");
            assert_eq!(settings.encoder_step(), hz, "round {round}: kept");
            assert_eq!(running.take(), [format!("step {hz}"), format!("icons {}", dir.display())], "round {round}: given");
            let fresh = Given::default();
            settings.starting(|s| s.start(&fresh));
            assert!(fresh.take().contains(&format!("icons {}", dir.display())), "round {round}: a start reads the last folder");
        }
    }

    /// The bridge sets the panels only through their settings, each setting in one step with
    /// telling the running panels (the second argument is the panels the bridge has, never a stand-in),
    /// and under the gate the panels' start takes before it reads the settings.
    #[test]
    fn the_bridge_sets_the_panels_through_their_settings() {
        let bridge = sdr_remote_core::source_text::production_code(include_str!("bridge.rs"));
        for call in [
            "self.with_panel_settings(|settings, running| settings.set_config(config, running));",
            "self.with_panel_settings(|settings, running| settings.set_encoder_step(hz, running))",
            "self.with_panel_settings(|settings, running| settings.set_without_controls(shown, running));",
            "self.with_panel_settings(|settings, running| settings.set_icon_home(std::path::Path::new(&home), running));",
            "settings.start(&started);",
            "without_controls: settings.without_controls(),",
        ] {
            assert_eq!(bridge.matches(call).count(), 1, "{call}");
        }
        // The one step: the panels the bridge has, asked under the settings' gate.
        let helper = &bridge[bridge.find("fn with_panel_settings<R>(").expect("the helper")..];
        let helper = &helper[..helper.find("\n    }\n").expect("its end")];
        assert_eq!(helper.lines().nth(1).map(str::trim), Some("self.panel_settings.set_with(|| self.panels(), set)"), "{helper}");
        // The start: under the same gate, the panels' lock taken in it, and the settings read before they are published.
        let start = &bridge[bridge.find("pub fn panels_start(").expect("the start")..];
        let start = &start[..start.find("\n    }\n").expect("its end")];
        let order = ["self.panel_settings.starting(|settings| {", "self.panels.lock()", "settings.start(&started);", "*panels = Some("];
        let at: Vec<usize> = order.iter().map(|o| start.find(o).unwrap_or_else(|| panic!("{o}"))).collect();
        assert!(at.windows(2).all(|w| w[0] < w[1]), "{order:?} in this order");
        assert_eq!(bridge.matches("self.panel_settings.set_with(").count(), 1, "the helper only");
        assert_eq!(bridge.matches("self.panel_settings.starting(").count(), 1, "the start only");
        assert_eq!(bridge.matches("self.panel_settings.set_").count(), 1, "no setting past the helper");
        for elsewhere in ["p.set_config(", "p.set_encoder_step(", "started.set_"] {
            assert_eq!(bridge.matches(elsewhere).count(), 0, "{elsewhere}");
        }
    }

    /// The pictures of the app's copy are on the keys, by function and by name, and a folder whose
    /// content was replaced (a second import) shows its own and none of the first's. Twice.
    #[test]
    fn the_keys_show_the_pictures_of_the_app_s_copy() {
        fn png() -> Vec<u8> {
            let img = image::RgbaImage::from_pixel(4, 4, image::Rgba([200, 30, 30, 255]));
            let mut out = std::io::Cursor::new(Vec::new());
            img.write_to(&mut out, image::ImageFormat::Png).expect("encodes");
            out.into_inner()
        }
        let dir = std::env::temp_dir().join(format!("tl-phone-icons-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut p = Phone::new("");
        p.host.icons = sdr_remote_logic::panel_icons::IconShelf::reading_now(dir.clone());
        for round in 0..2 {
            let at = format!("round {round}");
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("ptt.png"), png()).unwrap();
            std::fs::write(dir.join("mute.png"), png()).unwrap();
            p.frame();
            assert!(p.host.icon(RadioFunction::Ptt).is_some(), "{at}: by function");
            assert!(p.host.icon_named("MUTE").is_some(), "{at}: by name");
            assert!(p.host.icon(RadioFunction::YaesuPtt).is_none(), "{at}");
            // A second import: the folder has another set.
            std::fs::remove_dir_all(&dir).unwrap();
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("yaesu_ptt.png"), png()).unwrap();
            p.frame();
            assert!(p.host.icon(RadioFunction::YaesuPtt).is_some(), "{at}: the second set");
            assert!(p.host.icon(RadioFunction::Ptt).is_none() && p.host.icon_named("MUTE").is_none(), "{at}: none of the first");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The pictures' folder reaches the frames the way the app gives it: the bridge's settings, the
    /// panels' order, the frames' order queue, then the reader. Set while the panels run and kept for
    /// panels started after; a second import (the folder's content replaced) shows only its own. Twice
    /// on one bridge's settings.
    #[test]
    fn the_folder_the_app_gives_reaches_the_keys() {
        fn png() -> Vec<u8> {
            let img = image::RgbaImage::from_pixel(4, 4, image::Rgba([30, 200, 30, 255]));
            let mut out = std::io::Cursor::new(Vec::new());
            img.write_to(&mut out, image::ImageFormat::Png).expect("encodes");
            out.into_inner()
        }
        // Panels whose orders the test carries to its own frames, as `run` does.
        fn panels(orders: std_mpsc::Sender<Order>) -> Panels {
            let (devices, _events) = PanelDevices::new(Arc::new(|| {}));
            Panels { devices, orders, waker: Arc::default(), present: Mutex::default(), font: None }
        }
        let until = |p: &mut Phone, orders: &std_mpsc::Receiver<Order>, what: &dyn Fn(&Phone) -> bool| -> bool {
            let from = Instant::now();
            while from.elapsed() < Duration::from_secs(6) {
                take_orders(&mut p.host, orders);
                p.frame();
                if what(p) {
                    return true;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            false
        };
        let home = std::env::temp_dir().join(format!("tl-phone-icon-home-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let settings = PanelSettings::default();
        for round in 0..2 {
            let at = format!("round {round}");
            // Running panels: the app says where its copy is.
            let mut p = Phone::new("");
            let (tx, rx) = std_mpsc::channel();
            let running = panels(tx);
            let dir = settings.set_icon_home(&home, Some(&running));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("ptt.png"), png()).unwrap();
            assert!(until(&mut p, &rx, &|p| p.host.icon(RadioFunction::Ptt).is_some()), "{at}: the running panels read it");
            // A second import.
            std::fs::remove_dir_all(&dir).unwrap();
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("yaesu_ptt.png"), png()).unwrap();
            assert!(
                until(&mut p, &rx, &|p| p.host.icon(RadioFunction::YaesuPtt).is_some() && p.host.icon(RadioFunction::Ptt).is_none()),
                "{at}: the second set and none of the first"
            );
            // Panels started after: the start gives the folder kept.
            let mut q = Phone::new("");
            let (tx, rx) = std_mpsc::channel();
            settings.start(&panels(tx));
            assert!(until(&mut q, &rx, &|q| q.host.icon(RadioFunction::YaesuPtt).is_some()), "{at}: kept for the next start");
        }
        let _ = std::fs::remove_dir_all(&home);
    }

    /// Every frame of `frames` takes what the bridge ordered before it draws: the file, the language,
    /// the knob step and the pictures' folder reach the frames only so. The loop keeps its host, so
    /// this is read from the source; `the_folder_the_app_gives_reaches_the_keys` goes through
    /// `take_orders` itself.
    #[test]
    fn each_frame_takes_the_orders_first() {
        let src = sdr_remote_core::source_text::production_code(include_str!("panels.rs"));
        let lp = &src[src.find("fn frames(").expect("the loop")..];
        let lp = &lp[..lp.find("\n}\n").expect("its end")];
        let take = lp.find("take_orders(&mut host, &orders);").expect("the loop takes the orders");
        let frame = lp.find("host.frame(&events)").expect("and draws");
        assert!(take < frame, "the orders before the frame");
        assert_eq!(src.matches("orders.try_recv()").count(), 1, "one place takes them");
    }

    /// What the app copies of a chosen folder is what the reader reads: a picture by its name, in any
    /// case, no larger than the reader takes.
    #[test]
    fn the_app_copies_what_the_reader_reads() {
        use sdr_remote_logic::panel_icons::ICON_FILE_MAX;
        for (name, len, wanted) in [
            ("ptt.png", 10, true),
            ("PTT.PNG", 10, true),
            ("ptt.png", ICON_FILE_MAX, true),
            ("ptt.png", ICON_FILE_MAX + 1, false),
            ("ptt.jpg", 10, false),
            (".png", 10, false),
            ("ptt", 10, false),
            ("a/ptt.png", 10, false),
            ("a\\ptt.png", 10, false),
            ("../ptt.png", 10, false),
        ] {
            assert_eq!(sdr_remote_logic::panel_icons::is_icon_file(name, len), wanted, "{name} {len}");
        }
    }

    /// The app's import of a folder of pictures: one at a time; the last set put back first if an
    /// import stopped between its moves, and no import while it could not be (it is the only set
    /// there is then); a file taken by the reader's rule (a folder in it counted as
    /// left out), copied into a folder of its own, and only that whole folder put in place of the last
    /// set, which comes back when that fails, and is said when it cannot. The panels are told where
    /// the copy is at their start, after the last set is back. Line ends of either kind.
    #[test]
    fn the_app_puts_a_new_set_of_pictures_in_place_whole() {
        let kotlin = include_str!("../android/app/src/main/java/com/sdrremote/viewmodel/SdrViewModel.kt").replace("\r\n", "\n");
        let import = &kotlin[kotlin.find("fun importPanelIcons(").expect("the import")..];
        let import = &import[..import.find("\n    }\n").expect("its end")];
        let order = [
            "panelIconImport.withLock {",
            "try {",
            "if (!restorePanelIcons(dir)) throw java.io.IOException(",
            "fresh.deleteRecursively()",
            "if (name == null || folder || !b.panelIconWanted(name, c.getLong(2).toULong())) {\n                                skipped++",
            "java.io.File(fresh, name).outputStream()",
            "dir.renameTo(last)",
            "fresh.renameTo(dir)",
            "!last.renameTo(dir)",
            "could not be put back",
            "last.deleteRecursively()\n                    uniffi.sdr_remote.logLine(",
        ];
        let mut from = 0;
        for step in order {
            let at = import[from..].find(step).unwrap_or_else(|| panic!("{step}, after the step before"));
            from += at + step.len();
        }
        assert!(!import.contains("MIME_TYPE_DIR) continue"), "a folder is counted");
        let home = kotlin.find("b.setPanelIconHome(getApplication<Application>().filesDir.absolutePath)").expect("the panels are told");
        let back = kotlin[home..].find("restorePanelIcons(icons)").expect("the last set back at the start");
        assert!(back < kotlin[home..].find("showPanelIcons(").expect("before the count"));
        let restore = &kotlin[kotlin.find("private fun restorePanelIcons(").expect("the restore")..];
        let restore = &restore[..restore.find("\n    }\n").expect("its end")];
        assert!(restore.contains("if (dir.exists() || !last.exists()) return true"), "{restore}");
        let put_back = restore.find("if (last.renameTo(dir)) {").expect("put back");
        let failed = restore.find("could not be put back").expect("said");
        assert!(restore[put_back..failed].contains("return true") && restore[failed..].contains("return false"), "back: true, not back: false: {restore}");
        assert_eq!(import.matches("restorePanelIcons(").count(), 1, "the one restore, whose answer stops the import");
    }

    /// A new session: what the panels hold of the last one goes (`panel_frame::new_session`).
    #[test]
    fn a_new_session_ends_what_the_panels_hold_of_the_last() {
        let mut p = Phone::new("");
        for n in 0..2u64 {
            p.host.f.ub_chosen = Some((14_200, Instant::now()));
            p.host.f.surface_tune_asked_at = Some(Instant::now());
            p.state(|s| s.session_generation = 10 + n);
            p.frame();
            assert_eq!((p.host.f.ub_chosen, p.host.f.surface_tune_asked_at), (None, None), "session {n}");
        }
    }

    /// The fields with a rule are followed by the frames and nowhere else, and what the panels ask
    /// goes out through the one way out (`phone_send`), after `keep`; the way out is held for the
    /// take and for the keep and the sending, not in between.
    #[test]
    fn the_frame_is_the_one_poll_and_sends_through_the_one_way_out() {
        let src = &sdr_remote_core::source_text::production_code(include_str!("panels.rs"));
        assert_eq!(src.matches(".follow(&state").count(), 1);
        // The frame's one way out, and the panels' going (`panels_spectrum_gone`).
        assert_eq!(src.matches("phone_send(").count(), 2);
        assert_eq!(src.matches("phone_send(&shared.tx, &mut held, &mut local, Command::EnableSpectrum(wanted));").count(), 1);
        assert!(src.find("self.f.keep(&taken, &mut held);").unwrap() < src.find("phone_send(&self.shared.tx").unwrap(), "kept, then sent");
        // On a fault the panels' PTT lets go before anything else is done.
        let run = &src[src.find("\nfn run(").unwrap()..src.find("\nfn panels_spectrum_gone(").unwrap()];
        assert!(run.find("ptt.surface_gone();").unwrap() < run.find("panels_spectrum_gone(&shared);").unwrap(), "the PTT first");
        assert!(run.find("l.ptt_changed();").unwrap() < run.find("panels_spectrum_gone(&shared);").unwrap(), "and said before the spectrum's wish");
        assert_eq!(src.matches("self.shared.tx.send(").count(), 0, "nothing past the holds");
        // The screens' way out is not held over the events and the modules' output.
        let lock = "held_lock.0.lock()";
        assert_eq!(src.matches(lock).count(), 2);
        assert!(src.find("drop(held);").unwrap() < src.find("panel_frame::event(self, event)").unwrap(), "let go before the events");
        assert!(src.find("panel_output::update(self);").unwrap() < src.rfind(lock).unwrap(), "taken again after the output");
    }

    /// A USB link that answers as a MasterHub module does, counts its closing and keeps how many
    /// bytes each read asked for.
    struct FakeUsb {
        feature: Mutex<Vec<u8>>,
        closed: Arc<Mutex<u32>>,
        asked: Arc<Mutex<Vec<u32>>>,
    }

    impl PanelUsbLink for FakeUsb {
        fn read(&self, max: u32, ms: i32) -> Result<Vec<u8>, PanelError> {
            self.asked.lock().unwrap().push(max);
            std::thread::sleep(Duration::from_millis(ms.max(1) as u64));
            Ok(Vec::new())
        }
        fn write(&self, report: Vec<u8>) -> Result<u32, PanelError> {
            Ok(report.len() as u32)
        }
        fn send_feature(&self, report: Vec<u8>) -> Result<(), PanelError> {
            *self.feature.lock().unwrap() = report;
            Ok(())
        }
        fn get_feature(&self, _id: u8, _max: u32) -> Result<Vec<u8>, PanelError> {
            Ok(self.feature.lock().unwrap().clone())
        }
        fn close(&self) {
            *self.closed.lock().unwrap() += 1;
        }
    }

    fn fake(closed: &Arc<Mutex<u32>>) -> Box<dyn PanelUsbLink> {
        Box::new(FakeUsb { feature: Mutex::default(), closed: Arc::clone(closed), asked: Arc::default() })
    }

    /// A link whose every read is `len` bytes, also past what is asked, as a transfer that took
    /// more than one report; counting up from 0x41.
    struct ReportUsb {
        len: usize,
    }

    impl PanelUsbLink for ReportUsb {
        fn read(&self, _max: u32, _ms: i32) -> Result<Vec<u8>, PanelError> {
            Ok((0..self.len).map(|i| 0x41u8.wrapping_add(i as u8)).collect())
        }
        fn write(&self, report: Vec<u8>) -> Result<u32, PanelError> {
            Ok(report.len() as u32)
        }
        fn send_feature(&self, _report: Vec<u8>) -> Result<(), PanelError> {
            Ok(())
        }
        fn get_feature(&self, _id: u8, _max: u32) -> Result<Vec<u8>, PanelError> {
            Ok(Vec::new())
        }
        fn close(&self) {}
    }

    /// Each kind of module has the report length it was measured with; a read gives the decoder
    /// that much and no more, also when the transfer brought more, and the rest of the buffer is
    /// left as it was. A link of a module not known yet is not held to one. Twice each.
    #[test]
    fn a_read_gives_one_report_of_the_module() {
        use sdr_remote_surface::masterhub::Module;
        let lengths = [
            (Module::Base, 64),
            (Module::Keypad, 64),
            (Module::Fader, 64),
            (Module::Knob, 64),
            (Module::Roller, 64),
            (Module::Dial, 64),
            (Module::StreonorS6, 512),
            (Module::N4Pro, 512),
        ];
        assert_eq!(lengths.len(), Module::ALL.len(), "every kind of module");
        for (module, report) in lengths {
            assert_eq!(module.input_report_len(), report, "{module:?}");
            let mut link = UsbLink::new(Box::new(ReportUsb { len: 2 * report }), "R");
            link.report = module.input_report_len();
            let mut buf = [0xeeu8; 1100];
            for _ in 0..2 {
                assert_eq!(link.read_timeout(&mut buf, 0), Ok(report), "{module:?}");
                assert_eq!(&buf[..2], &[0x41, 0x42]);
                assert!(buf[report..].iter().all(|&b| b == 0xee), "{module:?}: nothing past one report");
            }
        }
        let link = UsbLink::new(Box::new(ReportUsb { len: 2048 }), "R");
        let mut buf = [0u8; 1024];
        assert_eq!(link.read_timeout(&mut buf, 0), Ok(1024), "not held to a report: the buffer");
    }

    /// A module started through the app's way in asks each read for one report of its kind: the
    /// MasterHub's keys 64 bytes, the S6 and the N4 512, also after it was let go and taken again.
    #[test]
    fn a_started_module_asks_for_one_report_of_its_kind() {
        use sdr_remote_surface::{n4pro, streonor};
        let panels = panels_for_test();
        let kinds = [
            (masterhub::VENDOR_ID, 0x01fe, "K1", 64u32),
            (streonor::VENDOR_ID, streonor::S6_MINI, "S1", 512),
            (n4pro::VENDOR_ID, n4pro::N4_PRO, "N1", 512),
        ];
        for (vendor, product, serial, report) in kinds {
            for round in 0..2 {
                let asked = Arc::new(Mutex::new(Vec::new()));
                let link = Box::new(FakeUsb { feature: Mutex::default(), closed: Arc::default(), asked: Arc::clone(&asked) });
                let path = format!("/dev/{serial}/{round}");
                assert!(panels.attached(vendor, product, serial.into(), path.clone(), link), "{serial} round {round}");
                until("two reads", || asked.lock().unwrap().len() >= 2);
                let seen = asked.lock().unwrap().clone();
                assert!(seen.iter().all(|&n| n == report), "{serial} round {round}: {seen:?}");
                panels.detached(&path);
                until("it goes", || panels.wanted(vendor, product, serial));
            }
        }
    }

    /// The Kotlin side gives all a transfer brought, so that more than one report shows.
    #[test]
    fn the_app_gives_all_a_transfer_brought() {
        let kotlin = include_str!("../android/app/src/main/java/com/sdrremote/panels/PanelUsb.kt");
        assert!(kotlin.contains("            val n = b.position()\n") || kotlin.contains("            val n = b.position()\r\n"));
        assert!(!kotlin.contains("minOf(b.position()"));
    }

    /// The app's side of a panel's PTT: the listener goes through the one change of every PTT and
    /// does nothing after the app went, and while the wizard is up only lets go; the wizard tells the
    /// panels before it ends the app's own sources. Line ends of either kind.
    #[test]
    fn the_app_hears_a_panel_ptt_through_the_one_change() {
        let kotlin = include_str!("../android/app/src/main/java/com/sdrremote/viewmodel/SdrViewModel.kt").replace("\r\n", "\n");
        let listener = kotlin.find("override fun pttChanged()").expect("the listener");
        let body = &kotlin[listener..listener + kotlin[listener..].find("\n            }\n").expect("its end")];
        for line in ["if (cleared) return@post", "if (wizardShown && ptt.asking() != null) {", "reconcilePtt(activePttTarget)"] {
            assert_eq!(body.matches(line).count(), 1, "{line}");
        }
        let wizard = kotlin.find("fun setWizardShown(shown: Boolean)").expect("the wizard");
        let tell = kotlin[wizard..].find("bridge?.setPanelScreenWithoutControls(shown)").expect("the panels are told");
        let own = kotlin[wizard..].find("ptt.screenGone()").expect("the app's own");
        assert!(tell < own);
    }

    /// A PTT switched on (switch mode) on a key a roller's carousel shows on, also in its first
    /// layer: switching the carousel on takes the key, so it lets go; switched off and on again the
    /// same. A PTT on a key no carousel takes stays as it is through the same switch. Twice.
    #[test]
    fn a_carousel_that_takes_a_key_with_a_ptt_on_it_lets_go() {
        for taken in [true, false] {
            let key = if taken { "key3" } else { "key4" };
            let mut p = Phone::new(&format!(
                "option:ptt_toggle:1\ncarousel:masterhub:R1:roller0:off:A,B:show:P1:key3:switch:P1:key2\nready:A\nready:B\nmasterhub:P1:{key}:ptt\nin:A:masterhub:P1:{key}:ptt\n"
            ));
            p.appear("R1", Module::Roller);
            for round in 0..2 {
                let at = format!("taken={taken} round {round}");
                p.input("P1", key, InputValue::Press(true));
                p.input("P1", key, InputValue::Press(false));
                assert!(p.host.ptt.asking().is_some(), "{at}: switched on");
                p.input("P1", "key2", InputValue::Press(true));
                p.input("P1", "key2", InputValue::Press(false));
                assert_eq!(p.host.ptt.asking().is_none(), taken, "{at}: the carousel on");
                p.input("P1", "key2", InputValue::Press(true));
                p.input("P1", "key2", InputValue::Press(false));
                if !taken {
                    p.input("P1", key, InputValue::Press(true));
                    p.input("P1", key, InputValue::Press(false));
                }
                assert!(p.host.ptt.asking().is_none(), "{at}: off at the end");
            }
        }
    }

    /// A TUNE switched on on a key a roller's carousel shows on: switching the carousel on takes the
    /// key, so the TUNE stops; switched off and on again the same. With the link down as it is taken
    /// the TUNE cannot be stopped then, and it is as the link is back. A TUNE on a key no carousel
    /// takes stays through the same switch. Twice.
    #[test]
    fn a_carousel_that_takes_a_key_with_the_tune_on_it_stops_the_tune() {
        for taken in [true, false] {
            let key = if taken { "key3" } else { "key4" };
            let mut p = Phone::new(&format!(
                "carousel:masterhub:R1:roller0:off:A,B:show:P1:key3:switch:P1:key2\nready:A\nready:B\nmasterhub:P1:{key}:tune_toggle\n"
            ));
            p.appear("R1", Module::Roller);
            p.state(|s| (s.connected, s.power_on) = (true, true));
            let tuning = |p: &Phone| p.host.shared.tune.lock().unwrap().shown();
            for (round, down, new_session) in [(0, false, false), (0, true, false), (0, true, true), (1, false, false), (1, true, false), (1, true, true)] {
                let at = format!("taken={taken} round {round} down={down} new session {new_session}");
                p.input("P1", key, InputValue::Press(true));
                p.input("P1", key, InputValue::Press(false));
                assert!(tuning(&p), "{at}: on");
                p.sent();
                if down {
                    p.state(|s| s.connected = false);
                }
                p.input("P1", "key2", InputValue::Press(true));
                p.input("P1", "key2", InputValue::Press(false));
                if down {
                    p.frame();
                    assert!(tuning(&p), "{at}: no link, not stopped yet");
                    assert!(!p.sent().iter().any(|c| c == "ThetisTune(false)"), "{at}: nothing sent without a link");
                    // A new session seen a frame before the link is.
                    p.state(|s| s.session_generation += u64::from(new_session));
                    p.frame();
                    p.state(|s| (s.connected, s.thetis_tune, s.thetis_tune_known) = (true, true, true));
                    p.frame();
                }
                assert_eq!(!tuning(&p), taken, "{at}: the carousel on");
                assert_eq!(p.sent().iter().any(|c| c == "ThetisTune(false)"), taken, "{at}: sent");
                p.state(|s| s.thetis_tune = false);
                p.input("P1", "key2", InputValue::Press(true));
                p.input("P1", "key2", InputValue::Press(false));
                if !taken {
                    p.input("P1", key, InputValue::Press(true));
                    p.input("P1", key, InputValue::Press(false));
                }
                assert!(!tuning(&p), "{at}: off at the end");
            }
        }
        // A switch chosen on the key with the TUNE on it, in a new file: that takes the function
        // off the key, so only the look before knows the TUNE was there. A new file that only takes
        // the TUNE off its key leaves it on. Twice.
        let file = |switch: &str| format!("carousel:masterhub:R1:roller0:off:A,B:show:P1:key3:switch:P1:{switch}\nready:A\nready:B\nmasterhub:P1:key4:tune_toggle\n");
        let mut p = Phone::new(&file("key2"));
        p.appear("R1", Module::Roller);
        p.state(|s| (s.connected, s.power_on) = (true, true));
        let tuning = |p: &Phone| p.host.shared.tune.lock().unwrap().shown();
        for round in 0..2 {
            p.input("P1", "key4", InputValue::Press(true));
            p.input("P1", "key4", InputValue::Press(false));
            assert!(tuning(&p), "round {round}: on");
            // A new file without the TUNE on its key, no carousel taking it: it stays on.
            p.host.order(Order::Config(SurfaceConfig::parse(&file("key2").replace("masterhub:P1:key4:tune_toggle\n", "")).0));
            p.frame();
            assert!(tuning(&p), "round {round}: a change of the file leaves it on");
            p.host.order(Order::Config(SurfaceConfig::parse(&file("key2")).0));
            p.frame();
            p.sent();
            p.host.order(Order::Config(SurfaceConfig::parse(&file("key4")).0));
            p.frame();
            assert!(!tuning(&p), "round {round}: the switch took its key");
            assert!(p.sent().iter().any(|c| c == "ThetisTune(false)"), "round {round}: sent");
            p.host.order(Order::Config(SurfaceConfig::parse(&file("key2")).0));
            p.frame();
        }
    }

    /// What a carousel took already is no reason to let go: a file read with a carousel on whose
    /// screen has a PTT (its line before the carousel's, as a file is written, so it is read), then
    /// a PTT switched on elsewhere stays through the frames and through switching another carousel
    /// on. Twice.
    #[test]
    fn a_ptt_stays_when_a_carousel_takes_nothing_new() {
        let file = |on: &str| {
            format!(
                "option:ptt_toggle:1\nmasterhub:P1:key3:ptt\nmasterhub:P1:key4:ptt\n\
                 carousel:masterhub:R1:roller0:{on}:A,B:show:P1:key3:switch:P1:key2\ncarousel:masterhub:K1:knob0:off:A,B\nready:A\nready:B\n"
            )
        };
        for on in ["off", "on"] {
            let (read, unread) = SurfaceConfig::parse(&file(on));
            assert!(unread.is_empty(), "{on}: every line read, {unread:?}");
            assert!(read.controls_that_key_the_transmitter().iter().any(|(m, c, _)| m == "P1" && c == "key3"), "{on}: the PTT on its screen");
        }
        let mut p = Phone::new(&file("off"));
        p.appear("R1", Module::Roller);
        p.appear("K1", Module::Knob);
        p.host.order(Order::Config(SurfaceConfig::parse(&file("on")).0));
        p.frame();
        for round in 0..2 {
            p.input("P1", "key4", InputValue::Press(true));
            p.input("P1", "key4", InputValue::Press(false));
            p.frame();
            assert!(p.host.ptt.asking().is_some(), "round {round}: through the frame");
            p.input("K1", "knobpress0", InputValue::Press(true));
            p.input("K1", "knobpress0", InputValue::Press(false));
            p.frame();
            assert!(p.host.ptt.asking().is_some(), "round {round}: through another carousel on");
            p.input("K1", "knobpress0", InputValue::Press(true));
            p.input("K1", "knobpress0", InputValue::Press(false));
            p.input("P1", "key4", InputValue::Press(true));
            p.input("P1", "key4", InputValue::Press(false));
            assert!(p.host.ptt.asking().is_none(), "round {round}: off by its key");
        }
    }

    /// A panel tells the app only when the PTT changed: a release in the switch mode and a way out
    /// with nothing held tell nothing; a press that keys and one that lets go do. Twice.
    #[test]
    fn a_panel_tells_the_app_only_of_a_change() {
        let mut p = Phone::new("option:ptt_toggle:1\nmasterhub:P1:key0:ptt\n");
        for round in 0..2 {
            let at = format!("round {round}");
            let told = p.told();
            p.input("P1", "key0", InputValue::Press(true));
            assert_eq!(p.told(), told + 1, "{at}: it keyed");
            p.input("P1", "key0", InputValue::Press(false));
            assert_eq!(p.told(), told + 1, "{at}: a release in the switch mode");
            p.input("P1", "key0", InputValue::Press(true));
            p.input("P1", "key0", InputValue::Press(false));
            assert_eq!(p.told(), told + 2, "{at}: it let go");
            let config = p.host.config.clone();
            p.host.order(Order::Config(config));
            p.frame();
            assert_eq!(p.told(), told + 2, "{at}: nothing held, nothing to tell");
        }
    }

    /// The app's USB link: a feature report counts only when all of it went, and a close runs each
    /// of its steps on its own, the connection's close always. Line ends of either kind.
    #[test]
    fn the_app_s_link_sends_a_whole_feature_and_always_closes() {
        let kotlin = include_str!("../android/app/src/main/java/com/sdrremote/panels/PanelUsb.kt").replace("\r\n", "\n");
        let feature = &kotlin[kotlin.find("override fun sendFeature(").expect("the feature write")..];
        let feature = &feature[..feature.find("\n        }\n").expect("its end")];
        assert_eq!(feature.matches("if (sent != data.size) throw PanelException.Failed(").count(), 1);
        assert!(!feature.contains("if (sent < 0)"));
        let close = &kotlin[kotlin.find("override fun close()").expect("close")..];
        let close = &close[..close.find("\n        }\n").expect("its end")];
        for step in ["pending?.cancel()", "pending?.close()", "connection.releaseInterface(iface)", "connection.close()"] {
            let at = close.find(step).unwrap_or_else(|| panic!("{step}"));
            assert!(close[..at].trim_end().ends_with("try {"), "{step} in a try of its own");
        }
        assert!(close.trim_end().ends_with("onClose()"), "the app hears it after all of them");
    }

    /// The lines a read said, by the link's serial.
    static SAID: Mutex<Vec<String>> = Mutex::new(Vec::new());

    fn hear(line: &str) {
        SAID.lock().unwrap().push(line.to_string());
    }

    fn said_by(serial: &str) -> Vec<String> {
        let from = format!("Surface: {serial} ");
        SAID.lock().unwrap().iter().filter(|l| l.starts_with(&from)).cloned().collect()
    }

    /// A read is said in the developer mode only, with the bytes that came, of how many were asked,
    /// its first twelve, and the second report's first twelve when more came, at 64 and at 512;
    /// 400 reads are said, the next one says that the rest is not, and after that nothing.
    #[test]
    fn a_read_is_said_with_its_length_until_the_count_is_full() {
        let bytes: Vec<u8> = (0..=255u8).cycle().take(1024).collect();
        assert_eq!(read_note("S1", 16, 64, 64, &bytes[..16]), "Surface: S1 read 16 bytes of 64: 00 01 02 03 04 05 06 07 08 09 0a 0b");
        assert_eq!(
            read_note("S1", 128, 64, 64, &bytes[..128]),
            "Surface: S1 read 128 bytes of 64: 00 01 02 03 04 05 06 07 08 09 0a 0b | at 64: 40 41 42 43 44 45 46 47 48 49 4a 4b"
        );
        assert_eq!(
            read_note("S1", 1024, 512, 512, &bytes),
            "Surface: S1 read 1024 bytes of 512: 00 01 02 03 04 05 06 07 08 09 0a 0b | at 512: 00 01 02 03 04 05 06 07 08 09 0a 0b"
        );
        let mut link = UsbLink::new(Box::new(ReportUsb { len: 128 }), "LOGR");
        link.report = 64;
        link.say = hear;
        let mut buf = [0u8; 512];
        let first = "Surface: LOGR read 128 bytes of 64: 41 42 43 44 45 46 47 48 49 4a 4b 4c | at 64: 81 82 83 84 85 86 87 88 89 8a 8b 8c";
        sdr_remote_core::dev_mode::set(false);
        for _ in 0..2 {
            assert_eq!(link.read_timeout(&mut buf, 0), Ok(64));
        }
        assert!(said_by("LOGR").is_empty(), "outside the developer mode nothing is said");
        assert_eq!(link.reads.load(std::sync::atomic::Ordering::Relaxed), 0, "nor counted");
        sdr_remote_core::dev_mode::set(true);
        for _ in 0..READS_LOGGED + 3 {
            assert_eq!(link.read_timeout(&mut buf, 0), Ok(64));
        }
        sdr_remote_core::dev_mode::set(false);
        let said = said_by("LOGR");
        assert_eq!(said.len(), READS_LOGGED as usize + 1, "400 reads and the stop");
        assert!(said[..READS_LOGGED as usize].iter().all(|l| l == first), "{:?}", &said[..2]);
        assert_eq!(said[READS_LOGGED as usize], "Surface: LOGR 400 reads logged, the rest not");
        let mut empty = UsbLink::new(Box::new(FakeUsb { feature: Mutex::default(), closed: Arc::default(), asked: Arc::default() }), "LOGE");
        empty.say = hear;
        sdr_remote_core::dev_mode::set(true);
        for _ in 0..2 {
            assert_eq!(empty.read_timeout(&mut buf, 0), Ok(0));
        }
        sdr_remote_core::dev_mode::set(false);
        assert!(said_by("LOGE").is_empty(), "nothing came, nothing said");
    }

    fn until(what: &str, mut done: impl FnMut() -> bool) {
        let from = Instant::now();
        while !done() {
            assert!(from.elapsed() < Duration::from_secs(5), "{what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// A panel through the app's way in: it comes, a second offer of it while it is open is let go,
    /// it goes and its link is closed, and it comes back on another path; twice on one start. The
    /// panels stopping closes what is open. The app has no next round of its own, so a panel that
    /// came back has to be taken at once.
    #[test]
    fn a_panel_comes_goes_and_comes_back_through_the_app_s_way_in() {
        let (tx, _sent) = mpsc::unbounded_channel();
        let (_state, state_rx) = watch::channel(RadioState::default());
        let shared = PanelShared { tx, state: state_rx, held: Arc::default(), local: Arc::default(), tune: Arc::default(), without_controls: Arc::default() };
        let told = Arc::new(Mutex::new(0));
        let panels = Panels::start(shared, Arc::new(PhonePtt::new()), Box::new(Told(Arc::clone(&told), Arc::default(), Arc::default(), Arc::default(), Arc::default())), Lang::En);
        let closed = Arc::new(Mutex::new(0));
        let keypad = (masterhub::VENDOR_ID, 0x01fe);
        for round in 0..2u32 {
            let path = format!("/dev/bus/usb/001/{round}");
            assert!(panels.wanted(keypad.0, keypad.1, "P1"), "round {round}");
            assert!(panels.attached(keypad.0, keypad.1, "P1".into(), path.clone(), fake(&closed)), "round {round}");
            assert!(!panels.wanted(keypad.0, keypad.1, "P1"), "round {round}: open");
            let before = *closed.lock().unwrap();
            assert!(!panels.attached(keypad.0, keypad.1, "P1".into(), "/dev/other".into(), fake(&closed)), "round {round}");
            assert_eq!(*closed.lock().unwrap(), before + 1, "round {round}: the second offer let go");
            panels.detached(&path);
            until("the panel goes", || panels.wanted(keypad.0, keypad.1, "P1"));
            until("its link closed", || *closed.lock().unwrap() == before + 2);
        }
        assert!(!panels.wanted(0x046d, 0x0825, "x") && !panels.wanted(keypad.0, keypad.1, ""), "not a panel, no serial");
        let before = *closed.lock().unwrap();
        assert!(!panels.attached(keypad.0, keypad.1, String::new(), "/dev/x".into(), fake(&closed)), "no serial is not taken");
        assert!(!panels.attached(0x046d, 0x0825, "x".into(), "/dev/y".into(), fake(&closed)), "not a panel");
        assert_eq!(*closed.lock().unwrap(), before + 2, "and both let go");
        assert!(panels.attached(keypad.0, keypad.1, "P1".into(), "/dev/last".into(), fake(&closed)));
        let before = *closed.lock().unwrap();
        drop(panels);
        until("the panels stop and close what is open", || *closed.lock().unwrap() == before + 1);
    }

    /// A link whose handshake does not come back: every try waits, as a module that does not answer.
    struct SlowUsb {
        closed: Arc<Mutex<u32>>,
    }

    impl PanelUsbLink for SlowUsb {
        fn read(&self, _max: u32, ms: i32) -> Result<Vec<u8>, PanelError> {
            std::thread::sleep(Duration::from_millis(ms.max(1) as u64));
            Ok(Vec::new())
        }
        fn write(&self, report: Vec<u8>) -> Result<u32, PanelError> {
            Ok(report.len() as u32)
        }
        fn send_feature(&self, _report: Vec<u8>) -> Result<(), PanelError> {
            std::thread::sleep(Duration::from_millis(100));
            Ok(())
        }
        fn get_feature(&self, _id: u8, _max: u32) -> Result<Vec<u8>, PanelError> {
            Ok(Vec::new())
        }
        fn close(&self) {
            *self.closed.lock().unwrap() += 1;
        }
    }

    fn panels_for_test() -> Panels {
        let (tx, _sent) = mpsc::unbounded_channel();
        let (_state, state_rx) = watch::channel(RadioState::default());
        let shared = PanelShared { tx, state: state_rx, held: Arc::default(), local: Arc::default(), tune: Arc::default(), without_controls: Arc::default() };
        Panels::start(shared, Arc::new(PhonePtt::new()), Box::new(Told(Arc::default(), Arc::default(), Arc::default(), Arc::default(), Arc::default())), Lang::En)
    }

    /// While a module's handshake takes seconds, the panels go on answering: a panel that goes, the
    /// wizard and another question come back at once, twice. The app's main thread asks those.
    #[test]
    fn a_slow_handshake_holds_up_nothing_else() {
        let panels = Arc::new(panels_for_test());
        let closed = Arc::new(Mutex::new(0));
        let slow = {
            let (p, c) = (Arc::clone(&panels), Arc::clone(&closed));
            std::thread::spawn(move || p.attached(masterhub::VENDOR_ID, 0x01fe, "P1".into(), "/dev/1".into(), Box::new(SlowUsb { closed: c })))
        };
        std::thread::sleep(Duration::from_millis(50));
        for round in 0..2 {
            let from = Instant::now();
            panels.detached("/dev/other");
            PanelSettings::default().set_without_controls(round == 0, Some(&*panels));
            assert!(panels.wanted(masterhub::VENDOR_ID, 0x01fe, "P2"), "round {round}");
            assert!(from.elapsed() < Duration::from_millis(100), "round {round}: {:?}", from.elapsed());
        }
        assert!(!slow.is_finished(), "the handshake was still going");
        slow.join().unwrap();
        // The bridge holds the panels' own lock for a copy and no longer (`SdrBridge::panels`):
        // only that, the start and the shutdown take it.
        let bridge = sdr_remote_core::source_text::production_code(include_str!("bridge.rs"));
        assert_eq!(bridge.matches("self.panels.lock()").count(), 3);
        for site in ["self.panels.lock().unwrap().clone()", "let mut panels = self.panels.lock().unwrap();", "let stopping = self.panels.lock().unwrap().take();"] {
            assert_eq!(bridge.matches(site).count(), 1, "{site}");
        }
        // The shutdown stops them, also while a handshake still holds them.
        assert_eq!(bridge.matches("if let Some(p) = stopping {\n            p.stop();").count(), 1);
    }

    /// A panel pulled out while its handshake runs (twice), and panels stopped while it runs (the app
    /// shuts down; after that nothing starts, `stopped_panels_take_nothing`): the module does not
    /// stay open after the handshake.
    #[test]
    fn a_handshake_that_outlives_its_panel_keeps_nothing_open() {
        for way in ["pulled out", "stopped"] {
            let panels = Arc::new(panels_for_test());
            for round in 0..2 {
                let at = format!("{way} round {round}");
                let path = format!("/dev/{round}");
                let slow = {
                    let (p, path) = (Arc::clone(&panels), path.clone());
                    std::thread::spawn(move || p.attached(masterhub::VENDOR_ID, 0x01fe, "P1".into(), path, Box::new(SlowUsb { closed: Arc::default() })))
                };
                std::thread::sleep(Duration::from_millis(30));
                assert!(!slow.is_finished(), "{at}: in its handshake");
                if way == "pulled out" {
                    panels.detached(&path);
                } else {
                    panels.stop();
                }
                slow.join().unwrap();
                let from = Instant::now();
                while panels.devices.is_open("P1") && from.elapsed() < Duration::from_secs(3) {
                    std::thread::sleep(Duration::from_millis(10));
                }
                assert!(!panels.devices.is_open("P1"), "{at}: still open");
                if way == "stopped" {
                    break;
                }
            }
        }
    }

    /// After the panels stopped (a frame fell over), nothing is wanted or started any more, and what
    /// the app still offers is let go: twice.
    #[test]
    fn stopped_panels_take_nothing() {
        let panels = panels_for_test();
        panels.devices.stop();
        let closed = Arc::new(Mutex::new(0));
        for round in 0..2u32 {
            assert!(!panels.wanted(masterhub::VENDOR_ID, 0x01fe, "P1"), "round {round}");
            assert!(!panels.attached(masterhub::VENDOR_ID, 0x01fe, "P1".into(), "/dev/1".into(), fake(&closed)), "round {round}");
            assert_eq!(*closed.lock().unwrap(), round + 1, "round {round}: let go");
        }
    }

    /// The panels' wish for RX1's spectrum goes with their frames, however they end: a frame that
    /// falls over and the panels that stop. The app's wish stays: with it nothing goes, without it
    /// the spectrum is no longer asked for. Each twice.
    #[test]
    fn the_panels_spectrum_wish_goes_with_their_frames() {
        use sdr_remote_surface::mapping::View;
        for fall in [true, false] {
            for app in [false, true] {
                for pass in 0..2u8 {
                    let mut p = Phone::new("masterhub:P1:key0:rx1_meter\n");
                    p.host.shared.local.lock().unwrap().spectrum_app = app;
                    p.host.panel_set_view("P1", "key0", None, View::Spectrum);
                    p.frame();
                    assert_eq!(p.host.shared.local.lock().unwrap().spectrum_asked, true, "fall {fall}, app {app}, pass {pass}");
                    p.sent();
                    let local = Arc::clone(&p.host.shared.local);
                    let Phone { mut host, events_rx, mut sent, .. } = p;
                    if fall {
                        host.fall_over = true;
                    } else {
                        host.devices.stop();
                    }
                    let (_orders, orders_rx) = std_mpsc::channel();
                    run(host, events_rx, orders_rx, Arc::new(Waker::default()));
                    let l = local.lock().unwrap().clone();
                    assert!(!l.spectrum_panel, "fall {fall}, app {app}, pass {pass}: the panels' wish went");
                    assert_eq!((l.spectrum_app, l.spectrum_asked), (app, app), "fall {fall}, app {app}, pass {pass}: the app's stays");
                    let mut asks = Vec::new();
                    while let Ok(c) = sent.try_recv() {
                        if matches!(c, Command::EnableSpectrum(_)) {
                            asks.push(format!("{c:?}"));
                        }
                    }
                    let expected: &[&str] = if app { &[] } else { &["EnableSpectrum(false)"] };
                    assert_eq!(asks, expected, "fall {fall}, app {app}, pass {pass}");
                }
            }
        }
    }

    /// A frame that falls over with a panel key holding the PTT: the PTT goes, the app is told, and
    /// the screens' way out still works for the release, though the frame held it when it fell.
    #[test]
    fn a_frame_that_falls_over_lets_go_of_the_panel_ptt() {
        let mut p = Phone::new("masterhub:P1:key0:ptt\n");
        p.input("P1", "key0", InputValue::Press(true));
        assert_eq!(p.host.ptt.asking(), Some(crate::bridge::PttTarget::Thetis));
        p.sent();
        let ptt = Arc::clone(&p.host.ptt);
        let told = p.told();
        let Phone { mut host, events_rx, held, mut sent, told: told_now, .. } = p;
        host.fall_over = true;
        let (_orders, orders_rx) = std_mpsc::channel();
        run(host, events_rx, orders_rx, Arc::new(Waker::default()));
        assert_eq!(ptt.asking(), None, "the PTT goes");
        assert!(*told_now.lock().unwrap() > told, "the app is told");
        assert!(held.0.is_poisoned(), "the frame held it when it fell");
        // As `send_shown` takes it (`send_shown_from`, which every send of the screens goes through).
        let (tx, mut out) = mpsc::unbounded_channel();
        let mut h = held.0.lock().unwrap_or_else(|e| e.into_inner());
        assert!(phone_send(&tx, &mut h, &mut PhoneLocal::default(), Command::SetPtt(false)));
        assert!(matches!(out.try_recv(), Ok(Command::SetPtt(false))));
        assert!(sent.try_recv().is_err());
        let bridge = sdr_remote_core::source_text::production_code(include_str!("bridge.rs"));
        assert!(bridge.contains("    fn send_shown(&self, command: Command) -> bool {\n        self.send_shown_from(|_| command)\n    }"));
        let at = bridge.find("fn send_shown_from(").unwrap();
        let body = &bridge[at..at + bridge[at..].find("\n    }\n").unwrap()];
        assert_eq!(body.matches(".lock().unwrap_or_else(|e| e.into_inner())").count(), 2, "{body}");
        let at = bridge.find("impl PhonePtt {").unwrap();
        let body = &bridge[at..at + bridge[at..].find("\n}\n").unwrap()];
        assert_eq!(body.matches("self.inner.lock()").count(), 1, "one lock for the PTT, poison or not");
    }

    /// The app is offered exactly the panels: every module kind ThetisLink works, by maker and
    /// product, and nothing else of those makers (`masterhub::known`, the one list). What a comment
    /// holds is no element, no other markup is there to hold one (CDATA), and an element that names
    /// more than the two ids (a class) offers less.
    #[test]
    fn the_usb_filter_has_exactly_the_panels() {
        let mut xml = include_str!("../android/app/src/main/res/xml/panel_device_filter.xml").to_string();
        while let Some(from) = xml.find("<!--") {
            let to = from + xml[from..].find("-->").expect("a comment ends") + 3;
            xml.replace_range(from..to, " ");
        }
        // No other form of markup, which a split would read as an element: CDATA, a DOCTYPE, an
        // instruction past the declaration.
        assert!(!xml.contains("<!"), "only elements and comments");
        assert_eq!(xml.matches("<?").count(), 1, "the declaration only");
        assert!(xml.starts_with("<?xml "), "the declaration first");
        // Every element, however its attributes are spread over lines; each names both ids and no more.
        let entries: Vec<(u16, u16)> = xml
            .split("<usb-device")
            .skip(1)
            .map(|e| {
                let e = &e[..e.find("/>").expect("each closes itself")];
                usb_element_ids(e).unwrap_or_else(|why| panic!("{why}: {e:?}"))
            })
            .collect();
        assert_eq!(entries.len(), xml.matches("usb-device").count(), "every usb-device is an element read here");
        let mut modules: Vec<Module> = entries
            .iter()
            .map(|&(vendor, product)| match masterhub::known(vendor, product) {
                Known::Module(m) => m,
                other => panic!("{vendor}:{product}: {other:?}"),
            })
            .collect();
        modules.sort_by_key(|m| m.name());
        let mut all = Module::ALL.to_vec();
        all.sort_by_key(|m| m.name());
        assert_eq!(modules, all);
    }

    /// XML 1.0's white space: space, tab, LF and CR, and no other (a no-break space is none, and
    /// the build refuses a file that has one where white space must be).
    fn is_xml_space(c: char) -> bool {
        matches!(c, ' ' | '\t' | '\n' | '\r')
    }

    /// The vendor's and the product's id of a `usb-device` element, `e` the text between its name and
    /// `/>`: both ids, in decimal between double quotes, apart by XML's white space, and nothing else.
    fn usb_element_ids(e: &str) -> Result<(u16, u16), String> {
        if !e.starts_with(is_xml_space) {
            return Err("no white space after the name".into());
        }
        let mut ids = (None, None);
        let mut names = Vec::new();
        for attr in e.split(is_xml_space).filter(|a| !a.is_empty()) {
            let (name, value) = attr.split_once('=').ok_or(format!("no value: {attr:?}"))?;
            let value = value.strip_prefix('"').and_then(|v| v.strip_suffix('"')).ok_or(format!("not in double quotes: {attr:?}"))?;
            let value: u16 = value.parse().map_err(|_| format!("not a decimal id: {attr:?}"))?;
            match name {
                "vendor-id" => ids.0 = Some(value),
                "product-id" => ids.1 = Some(value),
                _ => {}
            }
            names.push(name);
        }
        names.sort_unstable();
        match (names[..] == ["product-id", "vendor-id"], ids) {
            (true, (Some(vendor), Some(product))) => Ok((vendor, product)),
            _ => Err(format!("both ids and nothing else, not {names:?}")),
        }
    }

    /// An element is read with XML's white space only: tab, LF and CR are, a no-break space is not,
    /// after the name and between the ids alike. A third name, a hex id or single quotes are refused.
    #[test]
    fn a_usb_element_is_read_with_xml_s_white_space_only() {
        assert_eq!(usb_element_ids(" vendor-id=\"1\"\t\r\n product-id=\"2\" "), Ok((1, 2)));
        for bad in [
            "\u{a0}vendor-id=\"1\" product-id=\"2\"",
            " vendor-id=\"1\"\u{a0}product-id=\"2\"",
            " vendor-id=\"1\" product-id=\"2\" class=\"3\"",
            " vendor-id=\"0x1\" product-id=\"2\"",
            " vendor-id='1' product-id=\"2\"",
            " vendor-id=\"1\"",
        ] {
            assert!(usb_element_ids(bad).is_err(), "{bad:?}");
        }
    }

    /// A device is a panel by the one list of ids, and an unknown or foreign one is not taken.
    #[test]
    fn a_device_is_a_panel_by_the_one_list() {
        assert!(is_panel(sdr_remote_surface::streonor::VENDOR_ID, sdr_remote_surface::streonor::S6_MINI));
        assert!(is_panel(sdr_remote_surface::n4pro::VENDOR_ID, sdr_remote_surface::n4pro::N4_PRO));
        assert!(is_panel(masterhub::VENDOR_ID, 0x01fe));
        assert!(!is_panel(masterhub::VENDOR_ID, 0x7777));
        assert!(!is_panel(0x046d, 0x0825));
    }
}
