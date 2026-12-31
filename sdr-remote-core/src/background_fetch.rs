// SPDX-License-Identifier: GPL-2.0-or-later
//! A list that is slow to ask for (the system's audio devices: a second, and with a laptop saving power
//! up to a minute), asked on its own thread so the window that shows it keeps drawing. Once (`ask`), or
//! again and again until it is dropped (`watch`, the panel icons read from their folder). The lists a
//! window shows use it; the server's model probe still has a thread and a channel of its own.

use std::sync::{Arc, Mutex};

/// One question at a time on its own thread; its answer is picked up by the next `take` after it is in.
pub struct BackgroundFetch<T> {
    answer: Arc<Mutex<Option<T>>>,
    asking: Arc<std::sync::atomic::AtomicBool>,
    /// Set when it is dropped: a `watch` ends at its next look.
    stop: Arc<std::sync::atomic::AtomicBool>,
}

impl<T: Send + 'static> Default for BackgroundFetch<T> {
    fn default() -> Self {
        Self {
            answer: Arc::new(Mutex::new(None)),
            asking: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            stop: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        }
    }
}

impl<T> Drop for BackgroundFetch<T> {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Release);
    }
}

impl<T: Send + 'static> BackgroundFetch<T> {
    /// Asks `ask` on a thread of its own, unless a question is still out: then that one's answer is the
    /// one that comes. False when it did not start (one was out, or the thread could not be made).
    pub fn ask(&self, ask: impl FnOnce() -> T + Send + 'static) -> bool {
        use std::sync::atomic::Ordering;
        if self.asking.swap(true, Ordering::AcqRel) {
            return false;
        }
        let (answer, asking) = (self.answer.clone(), self.asking.clone());
        let started = std::thread::Builder::new().name("background-fetch".into()).spawn(move || {
            // Free again when the thread ends, also by a panic in `ask`: else no question would ever go out.
            let _free = Free(asking);
            let got = ask();
            *answer.lock().unwrap_or_else(|e| e.into_inner()) = Some(got);
        });
        if let Err(e) = &started {
            log::warn!("background-fetch: no thread to ask with ({e})");
            self.asking.store(false, Ordering::Release);
        }
        started.is_ok()
    }

    /// Looks with `look` on a thread named `name`, every `every`, until this is dropped; each answer it
    /// gives (`Some`) replaces the one not yet taken. False when it did not start (a question or a watch
    /// was out, or the thread could not be made).
    pub fn watch(&self, name: &str, every: std::time::Duration, mut look: impl FnMut() -> Option<T> + Send + 'static) -> bool {
        use std::sync::atomic::Ordering;
        if self.asking.swap(true, Ordering::AcqRel) {
            return false;
        }
        let (answer, asking, stop) = (self.answer.clone(), self.asking.clone(), self.stop.clone());
        let started = std::thread::Builder::new().name(name.into()).spawn(move || {
            let _free = Free(asking);
            while !stop.load(Ordering::Acquire) {
                if let Some(got) = look() {
                    *answer.lock().unwrap_or_else(|e| e.into_inner()) = Some(got);
                }
                std::thread::sleep(every);
            }
        });
        if let Err(e) = &started {
            log::warn!("{name}: no thread to look with ({e})");
            self.asking.store(false, Ordering::Release);
        }
        started.is_ok()
    }

    /// True for as long as its thread runs; still readable after this is dropped (a watch's thread ends
    /// at its next look then).
    pub fn running(&self) -> Arc<std::sync::atomic::AtomicBool> {
        self.asking.clone()
    }

    /// The answer that came in since the last `take`, once.
    pub fn take(&self) -> Option<T> {
        self.answer.lock().unwrap_or_else(|e| e.into_inner()).take()
    }

    /// A question is out and its answer not yet in (the window asks to be drawn again meanwhile).
    pub fn asking(&self) -> bool {
        self.asking.load(std::sync::atomic::Ordering::Acquire)
    }
}

/// Lets the next question go out when it is dropped.
struct Free(Arc<std::sync::atomic::AtomicBool>);

impl Drop for Free {
    fn drop(&mut self) {
        self.0.store(false, std::sync::atomic::Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    fn wait_for<T: Send + 'static>(f: &BackgroundFetch<T>) -> T {
        for _ in 0..500 {
            if let Some(v) = f.take() {
                return v;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("no answer");
    }

    /// A watch answers again and again, the newest replacing one not yet taken; while it runs nothing
    /// else starts; dropped, its thread ends. A look with nothing new gives nothing. Twice.
    #[test]
    fn a_watch_answers_until_it_is_dropped() {
        for pass in 0..2u32 {
            let f = BackgroundFetch::<u32>::default();
            let mut n = 0;
            assert!(f.watch("test-watch", Duration::from_millis(1), move || {
                n += 1;
                (n % 2 == 0).then_some(n)
            }), "pass {pass}: watching");
            let first = wait_for(&f);
            let later = wait_for(&f);
            assert!(first % 2 == 0 && later % 2 == 0 && later > first, "pass {pass}: answers again, only the new ones ({first}, {later})");
            assert!(!f.ask(|| 1) && !f.watch("again", Duration::from_millis(1), || Some(1)), "pass {pass}: one thread at a time");
            let running = f.running();
            assert!(running.load(std::sync::atomic::Ordering::Acquire), "pass {pass}: runs");
            drop(f);
            let mut ended = false;
            for _ in 0..500 {
                if !running.load(std::sync::atomic::Ordering::Acquire) {
                    ended = true;
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(ended, "pass {pass}: dropped, its thread ends");
            // Two answers not taken: the newest is the one that comes.
            let f = BackgroundFetch::<u32>::default();
            let looks = Arc::new(std::sync::atomic::AtomicU32::new(0));
            let counted = looks.clone();
            assert!(f.watch("test-watch", Duration::from_millis(1), move || {
                let n = counted.fetch_add(1, std::sync::atomic::Ordering::AcqRel) + 1;
                (n <= 2).then_some(n)
            }), "pass {pass}: watching again");
            while looks.load(std::sync::atomic::Ordering::Acquire) < 3 {
                std::thread::sleep(Duration::from_millis(1));
            }
            assert_eq!(f.take(), Some(2), "pass {pass}: the newest replaced the one not taken");
            assert_eq!(f.take(), None, "pass {pass}: once");
        }
    }

    /// The asker does not wait for the answer; a second question while one is out starts nothing; the
    /// answer comes once. Twice.
    #[test]
    fn the_answer_comes_later_and_once() {
        let f = BackgroundFetch::<u32>::default();
        for pass in 0..2u32 {
            let (go, wait) = mpsc::channel::<()>();
            assert!(f.ask(move || {
                wait.recv().ok();
                pass
            }), "pass {pass}: asked");
            assert!(f.asking(), "pass {pass}: out");
            assert_eq!(f.take(), None, "pass {pass}: not yet in, and the asker did not wait");
            assert!(!f.ask(|| 99), "pass {pass}: one at a time");
            go.send(()).unwrap();
            assert_eq!(wait_for(&f), pass, "pass {pass}: the first question's answer");
            assert_eq!(f.take(), None, "pass {pass}: once");
            for _ in 0..500 {
                if !f.asking() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(!f.asking(), "pass {pass}: free again");
        }
    }

    /// A question that panics leaves no answer, and the next one still goes out. Twice.
    #[test]
    fn a_question_that_panics_does_not_shut_the_next() {
        let f = BackgroundFetch::<u32>::default();
        for pass in 0..2u32 {
            assert!(f.ask(|| panic!("the question fails")), "pass {pass}: asked");
            for _ in 0..500 {
                if !f.asking() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(!f.asking(), "pass {pass}: free again after the panic");
            assert_eq!(f.take(), None, "pass {pass}: no answer");
            assert!(f.ask(move || pass), "pass {pass}: the next goes out");
            assert_eq!(wait_for(&f), pass, "pass {pass}: and its answer comes");
            while f.asking() {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }
}
