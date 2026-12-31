// SPDX-License-Identifier: GPL-2.0-or-later

//! A stop from outside the window: SIGTERM (`systemctl stop`, a shutdown), SIGINT and SIGHUP
//! on Linux. The server then closes the way it does when its window is closed: the window's
//! loop sees the request, closes the window, and `Drop for ServerApp` stops the server and
//! waits for it (`ui::startup::CLOSE_SERVER_WAIT`), so the PTT is released and each Yaesu is
//! put back before the process ends. Without this the default of the signal ended the process
//! at once, past all of that.
//!
//! The signals are taken once, for the life of the process (`listen`): once a signal is
//! registered with tokio, its default no longer applies, also after the listener is gone, so a
//! listener that lived with one server would leave a stopped server deaf to SIGTERM.
//!
//! Not here: the end of a Windows session (logging off, shutting down). The GUI server frees
//! its console (`hide_console`), so no console event reaches it, and winit leaves the window's
//! end-of-session messages to the default, which ends the process.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use std::time::Duration;

/// How long after a stop from outside the process ends anyway, should the window's loop never
/// get to closing (a loop that hangs). Above the wait for the server's end when the window
/// closes (`ui::startup::CLOSE_SERVER_WAIT`, a test there holds it), with room for the window
/// to get there first, and below the 90 s after which systemd ends a unit itself.
// Only `listen` uses it, and that is empty on Windows.
#[cfg_attr(not(unix), allow(dead_code))]
pub(crate) const EXIT_AT_THE_LATEST: Duration = Duration::from_secs(15);

/// A stop asked from outside: asked once, the window closed once, and whoever must hear of it
/// woken each time it is asked.
pub(crate) struct StopRequest {
    asked: AtomicBool,
    closing: AtomicBool,
    wake: OnceLock<Box<dyn Fn() + Send + Sync>>,
}

impl StopRequest {
    pub(crate) const fn new() -> Self {
        Self { asked: AtomicBool::new(false), closing: AtomicBool::new(false), wake: OnceLock::new() }
    }

    /// Ask for the stop, by `name` (the signal). True the first time; a second signal changes
    /// nothing and says so, so it neither cuts the wait short nor goes unseen.
    // Only `listen` asks, and that is empty on Windows.
    #[cfg_attr(not(unix), allow(dead_code))]
    pub(crate) fn ask(&self, name: &str) -> bool {
        let first = !self.asked.swap(true, Ordering::SeqCst);
        if first {
            log::info!("{name}: closing as when the window is closed (the radios are put back first)");
        } else {
            log::info!("{name} again: already closing");
        }
        if let Some(wake) = self.wake.get() {
            wake();
        }
        first
    }

    pub(crate) fn asked(&self) -> bool {
        self.asked.load(Ordering::SeqCst)
    }

    /// True exactly once after a stop was asked: the moment to close the window.
    pub(crate) fn take_close(&self) -> bool {
        self.asked() && !self.closing.swap(true, Ordering::SeqCst)
    }

    /// Who must hear of a stop (the window's loop). Set once; a stop asked before it was set
    /// wakes it at once.
    pub(crate) fn on_ask(&self, wake: impl Fn() + Send + Sync + 'static) {
        if self.wake.set(Box::new(wake)).is_ok() && self.asked() {
            if let Some(wake) = self.wake.get() {
                wake();
            }
        }
    }
}

/// The one stop request of this process.
pub(crate) static STOP: StopRequest = StopRequest::new();

/// Take SIGTERM, SIGINT and SIGHUP for the rest of the process and turn each into `STOP.ask`.
/// After the first, the process ends at `EXIT_AT_THE_LATEST` should it still be there.
#[cfg(unix)]
pub(crate) fn listen() {
    let spawned = std::thread::Builder::new().name("exit-signal".into()).spawn(|| {
        // With IO: tokio's signal driver hangs under it, and without it `signal()` panics rather
        // than failing, so no signal would be taken and none would say so.
        let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
            Ok(rt) => rt,
            Err(e) => {
                log::warn!("signals: no runtime to wait for them ({e}); a SIGTERM ends the server without putting the radios back");
                return;
            }
        };
        rt.block_on(async {
            use tokio::signal::unix::{signal, Signal, SignalKind};
            // One by one: a signal taken stays taken, also when the next one fails, so each says
            // for itself what holds for it (taken here, or still its default: the process ends at
            // once, without the put back).
            let take = |kind: SignalKind, name: &str| match signal(kind) {
                Ok(s) => Some(s),
                Err(e) => {
                    log::warn!("signals: could not take {name} ({e}); it ends the server at once, without putting the radios back");
                    None
                }
            };
            let mut term = take(SignalKind::terminate(), "SIGTERM");
            let mut int = take(SignalKind::interrupt(), "SIGINT");
            let mut hup = take(SignalKind::hangup(), "SIGHUP");
            if term.is_none() && int.is_none() && hup.is_none() {
                return;
            }
            async fn next(s: &mut Option<Signal>) {
                match s {
                    Some(s) => {
                        s.recv().await;
                    }
                    None => std::future::pending().await,
                }
            }
            loop {
                let name = tokio::select! {
                    _ = next(&mut term) => "SIGTERM",
                    _ = next(&mut int) => "SIGINT",
                    _ = next(&mut hup) => "SIGHUP",
                };
                if STOP.ask(name) {
                    std::thread::spawn(|| {
                        std::thread::sleep(EXIT_AT_THE_LATEST);
                        log::warn!("still here {} s after a stop from outside: exiting now", EXIT_AT_THE_LATEST.as_secs());
                        std::process::exit(1);
                    });
                }
            }
        });
    });
    if let Err(e) = spawned {
        log::warn!("signals: no thread to wait for them ({e}); a SIGTERM ends the server without putting the radios back");
    }
}

/// On Windows the GUI server has no console after `hide_console`, so there is nothing to take
/// (see the module's last paragraph).
#[cfg(not(unix))]
pub(crate) fn listen() {}

#[cfg(test)]
mod tests {
    use super::StopRequest;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    /// Asked twice: the first counts, the second is seen and changes nothing; the window closes
    /// once; whoever listens is woken each time, also when it starts to listen after the ask.
    #[test]
    fn a_stop_from_outside_closes_once_and_wakes_each_time() {
        for listen_first in [true, false] {
            let stop = StopRequest::new();
            let woken = Arc::new(AtomicUsize::new(0));
            let listen = |stop: &StopRequest| {
                let w = woken.clone();
                stop.on_ask(move || {
                    w.fetch_add(1, Ordering::SeqCst);
                });
            };
            assert!(!stop.asked() && !stop.take_close(), "nothing before it is asked");
            if listen_first {
                listen(&stop);
            }
            assert!(stop.ask("SIGTERM"), "{listen_first}: the first ask counts");
            if !listen_first {
                listen(&stop);
            }
            assert_eq!(woken.load(Ordering::SeqCst), 1, "{listen_first}: woken once");
            assert!(!stop.ask("SIGTERM"), "{listen_first}: a second does not count again");
            assert_eq!(woken.load(Ordering::SeqCst), 2, "{listen_first}: but it is woken again");
            assert!(stop.asked(), "{listen_first}: still asked");
            assert!(stop.take_close(), "{listen_first}: the window closes");
            assert!(!stop.take_close(), "{listen_first}: once");
        }
    }

    /// Where the signals go: taken once in `main` before the window, the window woken by them,
    /// its loop closing on them, no server started and no new process spawned after one. Read as
    /// text, letter for letter: a rewrite that does the same (another name, another order) turns
    /// it red, and then it is to be changed along with the code.
    #[test]
    fn the_stop_from_outside_goes_the_way_of_the_window() {
        use sdr_remote_core::source_text::{production_code, without_line_comments};
        let main = without_line_comments(&production_code(include_str!("main.rs")));
        let listen = main.find("exit_signal::listen();").expect("taken in main");
        let window = main.find("eframe::run_native(").expect("the window");
        assert!(listen < window, "before the window");
        assert_eq!(main.matches("exit_signal::listen();").count(), 1, "once");
        assert_eq!(main.matches("exit_signal::STOP.on_ask(").count(), 1, "the window woken by it");
        assert!(main.contains("exit_signal::STOP.on_ask(move || ctx.request_repaint());"), "by a repaint");
        let update = without_line_comments(&production_code(include_str!("ui/update.rs")));
        assert_eq!(update.matches("crate::exit_signal::STOP.take_close()").count(), 1, "the loop closes on it");
        let close = update.find("if crate::exit_signal::STOP.take_close() {").expect("the loop closes on it");
        // The whole statement with its own indentation: one line in it, and under nothing else (a
        // condition around it pushes it in, one inside it adds a line). `take_close` is taken once,
        // so a condition would lose the stop.
        assert!(
            update.contains("\n        if crate::exit_signal::STOP.take_close() {\n            ctx.send_viewport_cmd(egui::ViewportCommand::Close);\n        }\n"),
            "by closing the window, in its own block under nothing else"
        );
        // Nothing above it leaves the frame, so the order of the text is the order it runs in.
        let start = update.find("fn update(&mut self, ctx: &egui::Context").expect("the loop");
        assert!(!update[start..close].contains("return"), "and nothing above it returns from the frame");
        // Before the restart and before the loop branches on its mode, so in every mode (Settings too).
        assert!(close < update.find("if auto_restart_requested() {").expect("the restart"), "before the restart");
        assert!(close < update.find("match self.mode").expect("the modes"), "before the modes");
        assert!(update.contains("if self.pending_autostart && !crate::exit_signal::STOP.asked() {"), "no server started after it");
        let ui = without_line_comments(&production_code(include_str!("ui/mod.rs")));
        let spawn = &ui[ui.find("fn spawn_replacement_and_exit()").expect("the restart's spawn")..];
        let exe = spawn.find("std::env::current_exe()").expect("the new process");
        assert!(spawn[..exe].contains("crate::exit_signal::STOP.asked()"), "no new process after it");
        assert!(spawn[..exe].contains("std::process::exit(0);"), "it ends instead");
    }

    /// The listener itself, read as text: on Windows it is not even compiled. It takes the three
    /// signals, asks the stop for each, and its last resort waits by the constant.
    #[test]
    fn the_listener_takes_the_three_and_waits_by_its_constant() {
        use sdr_remote_core::source_text::{production_code, without_line_comments};
        let own = without_line_comments(&production_code(include_str!("exit_signal.rs")));
        let listen = &own[own.find("#[cfg(unix)]\npub(crate) fn listen() {").expect("the listener")..];
        let listen = &listen[..listen.find("\n}\n").expect("its end")];
        for k in ["take(SignalKind::terminate(), \"SIGTERM\")", "take(SignalKind::interrupt(), \"SIGINT\")", "take(SignalKind::hangup(), \"SIGHUP\")"] {
            assert!(listen.contains(k), "it takes {k}");
        }
        for k in ["_ = next(&mut term) => \"SIGTERM\"", "_ = next(&mut int) => \"SIGINT\"", "_ = next(&mut hup) => \"SIGHUP\""] {
            assert!(listen.contains(k), "it waits for {k}");
        }
        assert!(listen.contains("Builder::new_current_thread().enable_all().build()"), "on a runtime that has the signal driver (under IO)");
        assert!(listen.contains("Ok(s) => Some(s),"), "a signal it takes is kept");
        assert!(listen.contains("Some(s) => {\n                        s.recv().await;\n                    }"), "and each waits on its own signal");
        assert!(listen.contains("None => std::future::pending().await,"), "and one it did not take never comes");
        assert!(listen.contains("if term.is_none() && int.is_none() && hup.is_none() {\n                return;"), "it gives up only when none is taken");
        assert!(listen.contains("if STOP.ask(name) {"), "each asks the stop");
        assert!(listen.contains("std::thread::sleep(EXIT_AT_THE_LATEST);"), "the last resort waits by its constant");
        assert!(listen.contains("std::process::exit(1);"), "and then ends the process");
        assert!(!listen.contains("from_secs(") && !listen.contains("from_millis("), "and by no number of its own");

        // The command line: Ctrl+C, and on Linux SIGTERM too.
        let main = without_line_comments(&production_code(include_str!("main.rs")));
        let cli = &main[main.find("async fn cli_stop_from_outside() {").expect("the command line's stop")..];
        let cli = &cli[..cli.find("\n}\n").expect("its end")];
        assert!(cli.contains("signal(SignalKind::terminate())") && cli.contains("_ = term.recv() => {}"), "SIGTERM");
        assert!(cli.contains("_ = tokio::signal::ctrl_c() => {}"), "and Ctrl+C");
        assert!(cli.contains("_ = term.recv() => {}\n            }\n            return;"), "and either ends it");
        assert_eq!(cli.matches("ctrl_c()").count(), 2, "on Windows too (the second, outside the unix block)");
        assert!(cli.trim_end().ends_with("let _ = tokio::signal::ctrl_c().await;"), "which is what is left there");
        assert!(main.contains("_ = cli_stop_from_outside() => {"), "which the command line waits for");
    }
}
