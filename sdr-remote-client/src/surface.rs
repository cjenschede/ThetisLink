// SPDX-License-Identifier: GPL-2.0-or-later
//! Control surfaces over USB HID on the desktop (the MasterHub, the Streonor S6 Mini and the N4 Pro):
//! find the modules with hidapi and open them by serial number. One thread looks for modules
//! (`surface_look` says when); what is done with an open one is shared with the other front-ends
//! (`sdr_remote_logic::panel_device`). A module that leaves the device list, or comes back under
//! another path within one round, is also stopped by the search, so its going away does not rest
//! on the read failing.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use log::{info, warn};
use sdr_remote_logic::panel_device::{PanelDevices, PanelLink, Wake};
use sdr_remote_surface::masterhub::{self, Module};
use sdr_remote_surface::streonor;

pub use sdr_remote_logic::panel_device::vibrates;
pub use sdr_remote_logic::panel_output::PanelOutput as SurfaceOutput;

use crate::surface_look;
use crate::surface_render;

/// What the surface threads report (`panel_frame`, shared with the other front-ends).
pub use sdr_remote_logic::panel_frame::PanelEvent as SurfaceEvent;

pub struct SurfaceManager {
    pub event_rx: mpsc::Receiver<SurfaceEvent>,
    /// The UI to wake on every event, set by the first frame.
    ctx: Arc<Mutex<Option<egui::Context>>>,
    devices: PanelDevices,
}

/// How often the search looks whether there is a reason to search the bus (`surface_look`).
const LOOK_EVERY: Duration = Duration::from_secs(1);

/// A module opened with hidapi.
struct Hid(hidapi::HidDevice);

impl PanelLink for Hid {
    fn read_timeout(&self, buf: &mut [u8], ms: i32) -> Result<usize, String> {
        self.0.read_timeout(buf, ms).map_err(|e| e.to_string())
    }
    fn write(&self, report: &[u8]) -> Result<usize, String> {
        self.0.write(report).map_err(|e| e.to_string())
    }
    fn send_feature_report(&self, report: &[u8]) -> Result<(), String> {
        self.0.send_feature_report(report).map_err(|e| e.to_string())
    }
    fn get_feature_report(&self, buf: &mut [u8]) -> Result<usize, String> {
        self.0.get_feature_report(buf).map_err(|e| e.to_string())
    }
}

impl SurfaceManager {
    pub fn new() -> Self {
        let ctx: Arc<Mutex<Option<egui::Context>>> = Arc::new(Mutex::new(None));
        let woken = Arc::clone(&ctx);
        let wake: Wake = Arc::new(move || {
            if let Ok(c) = woken.lock() {
                if let Some(c) = c.as_ref() {
                    c.request_repaint();
                }
            }
        });
        let (devices, event_rx) = PanelDevices::new(wake);
        // Not in a test: each one that makes an app would open the panels on this machine, next to
        // the client that uses them.
        if !cfg!(test) {
            let search = devices.clone();
            let spawned = std::thread::Builder::new()
                .name("surface-look".into())
                .spawn(move || look_for_modules(search));
            if let Err(e) = spawned {
                warn!("Surface: could not start the module search: {e}");
            }
        }
        Self { event_rx, ctx, devices }
    }

    /// Lets the threads wake the UI the moment an input arrives, instead of at the next
    /// frame.
    pub fn set_ctx(&self, ctx: &egui::Context) {
        if let Ok(mut c) = self.ctx.lock() {
            if c.is_none() {
                *c = Some(ctx.clone());
            }
        }
    }

    /// An open module without a device (`PanelDevices::open_for_test`).
    #[cfg(test)]
    pub fn open_for_test(&self, serial: &str) -> mpsc::Receiver<(u64, SurfaceOutput)> {
        self.devices.open_for_test(serial)
    }

    /// A test module written at once (`PanelDevices::open_written_for_test`).
    #[cfg(test)]
    pub fn open_written_for_test(&self, serial: &str) {
        self.devices.open_written_for_test(serial)
    }

    /// What a test module has on it (`PanelDevices::set_shown_for_test`).
    #[cfg(test)]
    pub fn set_shown_for_test(&self, serial: &str, number: u64) {
        self.devices.set_shown_for_test(serial, number)
    }

    /// Sends output to a module (`PanelDevices::send`); its number.
    pub fn send(&self, serial: &str, output: SurfaceOutput) -> u64 {
        self.devices.send(serial, output)
    }

    /// Up to which number what was sent to a module is on it (`PanelDevices::shown`).
    pub fn shown(&self, serial: &str) -> u64 {
        self.devices.shown(serial)
    }

    /// What the other open modules have on them (`PanelDevices::others`), as an input read now
    /// carries it.
    #[cfg(test)]
    pub fn others(&self, but: &str) -> Vec<(String, u64)> {
        self.devices.others(but)
    }
}

impl Drop for SurfaceManager {
    fn drop(&mut self) {
        self.devices.stop();
    }
}

fn look_for_modules(devices: PanelDevices) {
    let mut api = match hidapi::HidApi::new() {
        Ok(a) => a,
        Err(e) => {
            warn!("Surface: HID not available, no control surfaces: {e}");
            return;
        }
    };
    let font = surface_render::screen_font().map(Arc::new);
    if font.is_none() {
        warn!("Surface: no font for the screens; they stay as they are");
    }
    // A warning is said once per module until it leaves the list, not once a second.
    let mut warned: HashSet<String> = HashSet::new();
    let mut listing_failed = false;
    let mut looking = surface_look::Looking::default();
    // The panels of the last search by serial, and whether one of them could not be opened yet.
    let mut present: HashMap<String, HashSet<String>> = HashMap::new();
    let mut not_ready = false;
    while !devices.stopping() {
        let missing = listing_failed || not_ready || devices.one_is_missing(&present);
        if !looking.now(surface_look::device_list(), missing) {
            std::thread::sleep(LOOK_EVERY);
            continue;
        }
        match api.refresh_devices() {
            Ok(()) => listing_failed = false,
            Err(e) => {
                if !listing_failed {
                    warn!("Surface: looking for modules failed (said once until it works again): {e}");
                }
                listing_failed = true;
            }
        }
        present.clear();
        not_ready = false;
        for info in api.device_list() {
            let module = match masterhub::known(info.vendor_id(), info.product_id()) {
                masterhub::Known::NotOurs => continue,
                masterhub::Known::Unknown => None,
                // A Streonor panel or an N4 Pro (the same family): only the vendor collection
                // (Windows lists a keyboard beside it; on Linux it is interface 0).
                masterhub::Known::Module(m @ (Module::StreonorS6 | Module::N4Pro)) => {
                    if info.usage_page() != streonor::VENDOR_USAGE_PAGE && !(info.usage_page() == 0 && info.interface_number() == 0) {
                        continue;
                    }
                    Some(m)
                }
                masterhub::Known::Module(m) => Some(m),
            };
            let Some(module) = module else {
                let key = format!("pid {:04x}:{:04x}", info.vendor_id(), info.product_id());
                if warned.insert(key) {
                    info!("Surface: a panel {:04x}:{:04x} is not known here; left out", info.vendor_id(), info.product_id());
                }
                continue;
            };
            let device = module.device();
            // A module with no serial cannot be told apart from another of its kind, nor
            // be mapped; seen right after a module is put on, so it is tried next round.
            let serial = match info.serial_number() {
                Some(s) if sdr_remote_surface::mapping::SurfaceConfig::storable(device, s, "x") => s.to_string(),
                // The base has nothing to map: without its serial its ring stays as it is.
                _ => {
                    not_ready |= module != Module::Base;
                    continue;
                }
            };
            let path = info.path().to_string_lossy().to_string();
            present.entry(serial.clone()).or_default().insert(path.clone());
            if devices.is_open(&serial) {
                continue;
            }
            let dev = match info.open_device(&api) {
                Ok(d) => d,
                Err(e) => {
                    if warned.insert(serial.clone()) {
                        warn!(
                            "Surface: {} {serial} could not be opened (another program using it? on Linux: access to hidraw); said once: {e}",
                            module.name()
                        );
                    }
                    continue;
                }
            };
            warned.remove(&serial);
            info!("Surface: {} {:04x}:{:04x} {serial} appeared", module.name(), info.vendor_id(), info.product_id());
            devices.start(serial, module, path, Hid(dev), font.clone());
        }
        // A module that left the list is stopped here too: its reader may not see a read
        // failure (an idle read only times out), and what it holds has to be released. A
        // module back under another path within one round was put back: the open handle
        // is the old one.
        if !listing_failed {
            devices.stop_the_ones_away(&present);
            warned.retain(|w| present.contains_key(w) || w.starts_with("pid "));
        }
        std::thread::sleep(LOOK_EVERY);
    }
}
