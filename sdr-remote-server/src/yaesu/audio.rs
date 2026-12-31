// SPDX-License-Identifier: GPL-2.0-or-later
//! Yaesu server-side audio: cpal capture/playback stream builders + device
//! enumeration. Extracted verbatim from `yaesu/mod.rs` - pure relocation, no
//! behaviour change. `use super::*;` pulls in the shared imports (Arc/Mutex,
//! info/warn); `pub(super)` keeps the stream builders callable from the poll
//! loop / reconnect in the parent module.

use super::*;

// --- Audio stream builders (used for initial setup + reconnect) ---

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

/// One at a time in the whole server: listing the sound devices, opening a stream and letting one go.
/// On Linux listing opens every card it lists (cpal's ALSA `try_open`, both directions, without
/// waiting), and each device listed keeps its card open for as long as it lives; a card that is busy
/// then drops out of the list unseen. Two radios opening at once, or the settings window's lists beside
/// an open, miss each other's cards, and a radio opened then stays without its audio until the watchdog
/// tries again. Taken also when poisoned: it guards the cards, not data. Another program on the same
/// cards is not held by it. No one holds it across a wait: it is held as long as a listing and an open
/// take. The poll loop of a radio (which also passes its PTT on) only tries it (`try_cards`); the same
/// thread waits for it only while it reconnects, when the port is gone and no PTT reaches the radio.
pub(super) fn cards() -> Cards {
    if CARDS_HELD.with(|h| h.get()) {
        return Cards(None);
    }
    Cards::held(CARDS.lock().unwrap_or_else(|e| e.into_inner()))
}

/// The cards if no one else has them, without waiting: `None` while another lists, opens or lets go.
/// While it is held, `cards` on the same thread does not wait for it.
pub(super) fn try_cards() -> Option<Cards> {
    if CARDS_HELD.with(|h| h.get()) {
        return Some(Cards(None));
    }
    match CARDS.try_lock() {
        Ok(guard) => Some(Cards::held(guard)),
        Err(std::sync::TryLockError::Poisoned(e)) => Some(Cards::held(e.into_inner())),
        Err(std::sync::TryLockError::WouldBlock) => None,
    }
}

static CARDS: std::sync::Mutex<()> = std::sync::Mutex::new(());
thread_local! {
    static CARDS_HELD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The cards held by this thread (`cards`, `try_cards`); `None` inside an outer hold on the same thread.
pub(super) struct Cards(Option<std::sync::MutexGuard<'static, ()>>);

impl Cards {
    fn held(guard: std::sync::MutexGuard<'static, ()>) -> Self {
        CARDS_HELD.with(|h| h.set(true));
        Cards(Some(guard))
    }
}

/// Whether this thread holds the cards: what lets `cards` inside a hold not wait.
#[cfg(test)]
fn cards_held_here() -> bool {
    CARDS_HELD.with(|h| h.get())
}

impl Drop for Cards {
    fn drop(&mut self) {
        if self.0.is_some() {
            CARDS_HELD.with(|h| h.set(false));
        }
    }
}

/// Splits a configured device-pattern into (name-substring, position). An optional
/// suffix "#N" picks the **N-th** (1-based) device that matches the name -
/// needed when two radios have an identically named USB audio device
/// (e.g. 2× "USB Audio CODEC"). No suffix = #1 (first match) = unchanged behaviour.
/// Example config: `yaesu2_audio=USB Audio CODEC#2`. The third value says
/// whether the conf named the position itself: only then may two candidates
/// be told apart by it (`nth_device`).
fn parse_device_pattern(pattern: &str) -> (String, usize, bool) {
    if let Some((name, idx)) = pattern.rsplit_once('#') {
        if let Ok(n) = idx.trim().parse::<usize>() {
            if n >= 1 {
                return (name.to_string(), n, true);
            }
        }
    }
    (pattern.to_string(), 1, false)
}

/// The device name inside a Windows endpoint name, or the whole thing when
/// there is no such part.
///
/// Windows names the two ends of one USB sound device after their ROLE, in the
/// operator's own language, with the device itself in brackets:
///
/// ```text
///   Microfoon (2- USB Audio Device)     <- capture
///   Speakers (2- USB Audio Device)      <- playback
/// ```
///
/// Only the bracketed part is the device. That is what makes "use the same
/// device for output as for input" possible without knowing that the prefix is
/// "Microfoon" in Dutch, "Microphone" in English and "Mikrofon" in German.
///
/// A name with no brackets - an FT-991A presents both ends as plain
/// "USB Audio CODEC" - comes back unchanged, which is exactly the case that has
/// always worked.
fn device_core_name(full: &str) -> &str {
    let Some(open) = full.rfind('(') else {
        return full;
    };
    let Some(close) = full[open + 1..].find(')') else {
        return full;
    };
    let inner = full[open + 1..open + 1 + close].trim();
    if inner.is_empty() {
        full
    } else {
        inner
    }
}

/// A Windows sound device name as it is compared once the name as saved is not
/// there: lower case, and without the number Windows puts before the device
/// (`sdr_remote_core::device_name`, the rule the desktop client uses too).
/// Windows hands that number out again when the USB device comes back on
/// another socket or hub (field 2026-11-26: "2-" became "5-").
fn name_key(full: &str) -> String {
    sdr_remote_core::device_name::without_windows_number(full).to_lowercase()
}

/// The `pos`-th (1-based) of `names` that contains `needle`: first as written,
/// then by `name_key`. By key, more than one candidate without an explicit
/// position (`#N` in the conf) is not a choice this side may make: two radios
/// with the same device would then be a guess, so it is `Ambiguous`.
fn nth_device(names: &[String], needle: &str, pos: usize, explicit_pos: bool) -> DeviceMatch {
    let lower = needle.to_lowercase();
    if lower.is_empty() {
        return DeviceMatch::None;
    }
    if let Some(i) = names.iter().enumerate().filter(|(_, n)| n.to_lowercase().contains(&lower)).map(|(i, _)| i).nth(pos.saturating_sub(1)) {
        return DeviceMatch::AsSaved(i);
    }
    let key = name_key(needle);
    let by_key: Vec<usize> = names.iter().enumerate().filter(|(_, n)| name_key(n).contains(&key)).map(|(i, _)| i).collect();
    if !explicit_pos && by_key.len() > 1 {
        return DeviceMatch::Ambiguous(by_key.len());
    }
    match by_key.get(pos.saturating_sub(1)) {
        Some(&i) => DeviceMatch::Renumbered(i),
        None => DeviceMatch::None,
    }
}

/// What `nth_device` found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DeviceMatch {
    /// Under the name as saved.
    AsSaved(usize),
    /// Under the same name with another Windows number.
    Renumbered(usize),
    /// That many devices fit once the number is left out, and the conf does not say which.
    Ambiguous(usize),
    None,
}


/// Which of the three rules found the output device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OutputMatch {
    /// The configured name matched an endpoint outright.
    Exact,
    /// The bracketed device inside the configured name matched. This is the one
    /// that makes "same device as the input" work on Windows.
    SameDevice,
    /// Neither did; fell back to a plain "USB Audio CODEC" at the same position.
    Codec,
}

struct OutputChoice {
    index: usize,
    step: OutputMatch,
    /// Found under another Windows number than the one saved (`name_key`).
    renumbered: bool,
}

/// Pick the output endpoint for a configured pattern, out of the names the host
/// offers. Pure, so the ORDER of the rules can be tested without a sound card -
/// and the order is where this went wrong.
///
/// Three rules, most specific first:
///
/// 1. the configured name, as given;
/// 2. the device inside its brackets - "Microfoon (2- USB Audio Device)" is the
///    capture end of the same box as "Speakers (2- USB Audio Device)";
/// 3. a plain "USB Audio CODEC" at the same position, the long-standing
///    fallback that keeps a single-radio FT-991A setup working.
///
/// Rule 2 is new. Without it "use the same device for output as for input"
/// could only ever work on a device that names both ends identically; on
/// everything Windows names by role it silently found nothing, and the operator
/// got no modulation while the right endpoint sat in the list (2026-08-20).
///
/// Rules 1 and 2 also find the device under another Windows number
/// (`nth_device`); `renumbered` says so. More than one candidate by name
/// without a `#N` is `Err` with their count: a guess there could send one
/// radio's audio to another's codec.
fn choose_output(names: &[String], pat_name: &str, pos: usize, explicit_pos: bool) -> Result<Option<OutputChoice>, usize> {
    match nth_device(names, pat_name, pos, explicit_pos) {
        DeviceMatch::AsSaved(index) => return Ok(Some(OutputChoice { index, step: OutputMatch::Exact, renumbered: false })),
        DeviceMatch::Renumbered(index) => return Ok(Some(OutputChoice { index, step: OutputMatch::Exact, renumbered: true })),
        DeviceMatch::Ambiguous(n) => return Err(n),
        DeviceMatch::None => {}
    }
    let core = device_core_name(pat_name);
    if !core.eq_ignore_ascii_case(pat_name) {
        match nth_device(names, core, pos, explicit_pos) {
            DeviceMatch::AsSaved(index) => return Ok(Some(OutputChoice { index, step: OutputMatch::SameDevice, renumbered: false })),
            DeviceMatch::Renumbered(index) => return Ok(Some(OutputChoice { index, step: OutputMatch::SameDevice, renumbered: true })),
            DeviceMatch::Ambiguous(n) => return Err(n),
            DeviceMatch::None => {}
        }
    }
    // The long-standing fallback, unchanged: the `pos`-th plain codec.
    Ok(match nth_device(names, "usb audio codec", pos, true) {
        DeviceMatch::AsSaved(index) | DeviceMatch::Renumbered(index) => Some(OutputChoice { index, step: OutputMatch::Codec, renumbered: false }),
        _ => None,
    })
}

/// An empty device list in the platform's own words, and its usual cause: one
/// source for the startup listing (`log_input_devices`) and every lookup that
/// finds nothing (`device_not_found`).
#[cfg(windows)]
pub(super) const NO_DEVICES: &str = "Windows hands out an empty list";
#[cfg(windows)]
pub(super) const NO_DEVICES_CAUSE: &str = "The usual cause is a Remote Desktop session: while one is connected it \
    takes the machine's sound cards out of the session. Disconnect it, or set its audio to play on the remote \
    computer, and then restart the server: the device list is only read at startup";
#[cfg(not(windows))]
pub(super) const NO_DEVICES: &str = "the sound system hands out an empty list";
#[cfg(not(windows))]
pub(super) const NO_DEVICES_CAUSE: &str = "Check that the sound cards are connected and that this user may use \
    them (`aplay -l` lists them), and then restart the server: the device list is only read at startup";

/// Why a device could not be found - said so that the reader can act on it.
///
/// An empty list and a name that does not match are two different faults with
/// the same old wording. On 2026-09-03 a station lost its transmit audio for an
/// evening: Windows handed out no sound cards at all, and the server said four
/// times per five seconds that it could not find one particular device. The
/// sentence that mattered - there are none - was logged once at startup and
/// scrolled away. So say it in the warning itself, and name the cause, because
/// there is one ordinary cause and the operator cannot guess it.
pub(super) fn device_not_found(kind: &str, wanted: &str, pos: usize, available: &[String]) -> String {
    if available.is_empty() {
        format!("no {kind} devices AT ALL: {NO_DEVICES}, so '{wanted}' was never looked for. {NO_DEVICES_CAUSE}")
    } else {
        format!(
            "no {kind} device matching '{wanted}' (#{pos}) among the {n} present: {available:?}",
            n = available.len()
        )
    }
}

/// More than one device fits once Windows' number is left out, and the conf
/// does not say which (`#N`): said with the candidates, so the operator can
/// pick one in the settings instead of a radio getting another's audio.
pub(super) fn device_ambiguous(kind: &str, wanted: &str, n: usize, available: &[String]) -> String {
    format!(
        "{kind} device '{wanted}' is not there under that name, and {n} devices fit without Windows' number: not guessed; choose it again in the settings. Present: {available:?}"
    )
}

/// Build a cpal input capture stream that feeds into an existing tokio sender.
pub(super) fn build_capture_stream(
    device_pattern: &str,
    tx: crate::queue_report::QuietTx<(u32, Vec<f32>)>,
    last_audio_time: Arc<std::sync::atomic::AtomicU64>,
    prefix: &str,
    // Dual-RX channel choice (FTX-1): 0 = L, 1 = R, 2 = mix (average). L and R
    // carry the radio's two receivers separately - heard on the radio with both
    // switched on, 2026-08-20. Mono devices ignore this (the downmix branch
    // does not run).
    channel: u8,
) -> Result<(cpal::Stream, u32), String> {
    let _cards = cards();
    let host = cpal::default_host();
    let (pat_name, pos, explicit) = parse_device_pattern(device_pattern);
    // Collect first, so a failure can say what WAS there. Picking straight out
    // of the iterator consumed the only list we had, and then the message could
    // only repeat the name we asked for.
    let devices: Vec<_> = host.input_devices()
        .map_err(|e| format!("enumerate input devices: {}", e))?
        .collect();
    let names: Vec<String> = devices.iter().map(|d| d.name().unwrap_or_default()).collect();
    let idx = match nth_device(&names, &pat_name, pos, explicit) {
        DeviceMatch::AsSaved(i) => i,
        DeviceMatch::Renumbered(i) => {
            info!("{} audio input '{}' found under another Windows number: '{}'", prefix, pat_name, names[i]);
            i
        }
        DeviceMatch::Ambiguous(n) => return Err(device_ambiguous("input", &pat_name, n, &names)),
        DeviceMatch::None => return Err(device_not_found("input", &pat_name, pos, &names)),
    };
    let device = devices.into_iter().nth(idx).expect("index from this list");

    let device_name = device.name().unwrap_or_default();
    // Device name with prefix: crucial for edge-case 6 (two identical
    // "USB Audio CODEC" devices -> this way you see which device belongs to which radio).
    info!("{} audio input: {}", prefix, device_name);

    let config = device.default_input_config()
        .map_err(|e| format!("input config: {}", e))?;
    let sample_rate = config.sample_rate().0;
    let channels = config.channels() as usize;
    info!("{} audio: {}Hz, {} channels, {:?}", prefix, sample_rate, channels, config.sample_format());
    let prefix_err = prefix.to_string();

    // In the device's own sample format (16-bit on a USB codec under ALSA); f32 here.
    let stream = sdr_remote_core::audio_stream::build_input_stream_f32(
        &device,
        &config,
        move |data: &[f32], _: &cpal::InputCallbackInfo| {
            // Latency trade-off (since v2.0.0):
            // Per-callback Vec allocation is deliberately accepted on this server-side
            // Yaesu RX path. Its latency cost is weighed against the cost of avoiding
            // it, and it stays because:
            //   (a) the server runs on the Thetis PC, no local real-time audio output;
            //       audio latency is overshadowed by encode + network path
            //   (b) alloc cost ~50µs is <0.5% of the ~10ms frame budget - not
            //       audible under normal load
            //   (c) Vec::with_capacity(frames) prevents grow-realloc with a stable
            //       input config
            //   (d) tokio::mpsc::Sender consumes the Vec (ownership move); zero
            //       alloc requires a Vec pool with a return channel - a non-trivial
            //       refactor.
            let frames = data.len() / channels.max(1);
            let mut mono: Vec<f32> = Vec::with_capacity(frames);
            if channels > 1 {
                for ch in data.chunks(channels) {
                    let s = match channel {
                        0 => ch[0],
                        1 => *ch.get(1).unwrap_or(&ch[0]),
                        _ => ch.iter().sum::<f32>() / ch.len() as f32, // mix
                    };
                    mono.push(s);
                }
            } else {
                mono.extend_from_slice(data);
            }
            // A full queue is counted here and said by the receive loop
            // (`yaesu_audio_loop`): this is the audio thread, which writes
            // nothing to the log. Its block size the loop says too, at the
            // rate of this stream: the shared rate is set only after
            // `play()`, and a block of an older stream can still wait.
            tx.try_send((sample_rate, mono));
            // Update watchdog timestamp
            let now_ms = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            last_audio_time.store(now_ms, std::sync::atomic::Ordering::Relaxed);
        },
        move |err| { log::warn!("{} audio capture error: {} (further errors of this stream are not logged)", prefix_err, err); },
    ).map_err(|e| format!("build input stream: {}", e))?;

    stream.play().map_err(|e| format!("start capture: {}", e))?;
    info!("{} audio capture started", prefix);

    Ok((stream, sample_rate))
}

/// The range of block sizes a capture stream delivers, at its rate. A
/// sound card under ALSA does not keep one size: on the Pi the blocks go
/// between one and two periods (25 to 50 ms at 44.1 kHz) about a hundred
/// times a minute. The queue holds blocks, so its length moves with them;
/// what is said is the range, when it widens, and the rate, when it changes.
#[derive(Debug, Default)]
pub(crate) struct BlockRange {
    rate: Option<u32>,
    lo: usize,
    hi: usize,
}

/// What a block has to say about the range.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum RangeNews {
    /// The first block, or the first at another rate (always said).
    Rate { from: Option<u32>, frames: usize, rate: u32 },
    /// A block smaller or larger than any before at this rate.
    Widened { lo: usize, hi: usize, rate: u32 },
}

impl BlockRange {
    pub(crate) fn note(&mut self, frames: usize, rate: u32) -> Option<RangeNews> {
        if self.rate != Some(rate) {
            let from = self.rate.replace(rate);
            self.lo = frames;
            self.hi = frames;
            return Some(RangeNews::Rate { from, frames, rate });
        }
        if frames < self.lo || frames > self.hi {
            self.lo = self.lo.min(frames);
            self.hi = self.hi.max(frames);
            return Some(RangeNews::Widened { lo: self.lo, hi: self.hi, rate });
        }
        None
    }
}

/// The line for a range: the block size or sizes, in ms, and the time the
/// queue of `blocks` holds with blocks of that size.
pub(crate) fn capture_block_line(prefix: &str, news: &RangeNews, blocks: usize) -> String {
    let ms = |frames: usize, rate: u32| frames * 1000 / rate.max(1) as usize;
    match *news {
        RangeNews::Rate { from, frames, rate } => {
            let head = match from {
                None => format!("{prefix} audio capture: {frames} frames per block at {rate} Hz"),
                Some(old) => format!("{prefix} audio capture: rate changed from {old} to {rate} Hz, {frames} frames per block"),
            };
            format!("{head} ({} ms); the queue of {blocks} blocks holds {} ms", ms(frames, rate), ms(frames * blocks, rate))
        }
        RangeNews::Widened { lo, hi, rate } => format!(
            "{prefix} audio capture: blocks now {lo} to {hi} frames at {rate} Hz ({} to {} ms); the queue of {blocks} blocks holds {} to {} ms",
            ms(lo, rate),
            ms(hi, rate),
            ms(lo * blocks, rate),
            ms(hi * blocks, rate)
        ),
    }
}

/// Build a cpal output playback stream with a swappable ring buffer producer.
pub(super) fn build_output_stream(
    device_pattern: &str,
    producer_handle: Arc<Mutex<Option<ringbuf::HeapProd<f32>>>>,
    gaps: super::tx_timing::OutputGaps,
    prefix: &str,
) -> Result<(cpal::Stream, u32), String> {
    let _cards = cards();
    let host = cpal::default_host();
    let (pat_name, pos, explicit) = parse_device_pattern(device_pattern);
    // Per-radio output device. When two radios both report as
    // "USB Audio CODEC" (edge-case 6) the TX path MUST match the output device
    // that belongs to THIS radio - otherwise radio-1's TX audio goes to
    // radio-0's codec; the device name must stay per slot. The #N position is
    // what tells two identically named devices apart.
    let devices: Vec<cpal::Device> = host
        .output_devices()
        .map_err(|e| format!("enumerate output devices: {}", e))?
        .collect();
    let names: Vec<String> = devices
        .iter()
        .map(|d| d.name().unwrap_or_default())
        .collect();

    let choice = choose_output(&names, &pat_name, pos, explicit)
        .map_err(|n| device_ambiguous("output", &pat_name, n, &names))?;
    if let Some(c) = choice.as_ref().filter(|c| c.renumbered) {
        info!("{} audio output '{}' found under another Windows number: '{}'", prefix, pat_name, names[c.index]);
    }
    if let Some(step) = choice.as_ref().map(|c| c.step) {
        if step != OutputMatch::Exact {
            log::debug!(
                "{} output '{}' #{} matched by {:?}: {}",
                prefix, pat_name, pos, step,
                choice.as_ref().map(|c| names[c.index].as_str()).unwrap_or("")
            );
        }
    }
    let device = match choice {
        Some(c) => devices.into_iter().nth(c.index).expect("index from this list"),
        None => {
            return Err(device_not_found("output", &pat_name, pos, &names));
        }
    };

    let device_name = device.name().unwrap_or_default();
    info!("{} audio output: {}", prefix, device_name);

    let config = device.default_output_config()
        .map_err(|e| format!("output config: {}", e))?;
    let sample_rate = config.sample_rate().0;
    let channels = config.channels() as usize;
    info!("{} audio output: {}Hz, {} channels, {:?}", prefix, sample_rate, channels, config.sample_format());
    let prefix_err = prefix.to_string();

    // Create new ring buffer
    use ringbuf::traits::Split;
    let (producer, mut consumer) = ringbuf::HeapRb::<f32>::new(sample_rate as usize * 2).split();

    // A zero the ring could not give, in the middle of an over, is counted
    // (build 263; until then it was silence nobody saw).
    let mut watch = super::tx_timing::GapWatch::default();
    // In the device's own sample format, as the capture above.
    let stream = sdr_remote_core::audio_stream::build_output_stream_f32(
        &device,
        &config,
        move |data: &mut [f32], _: &cpal::OutputCallbackInfo| {
            use ringbuf::traits::{Consumer as _, Observer as _};
            let (keyed, over) = (gaps.keyed(), gaps.over());
            for sample in data.iter_mut() {
                let popped = consumer.try_pop();
                *sample = popped.unwrap_or(0.0);
                if let Some(n) = watch.sample(popped.is_some(), keyed, over) {
                    gaps.add(n / channels.max(1) as u64);
                }
            }
            // What is left, for the lead's rebuild in the radio's task (build 278).
            gaps.set_ring_ms(super::tx_timing::queued_ms(consumer.occupied_len(), consumer.capacity().get()));
        },
        move |err| { log::warn!("{} audio output error: {} (further errors of this stream are not logged)", prefix_err, err); },
    ).map_err(|e| format!("build output stream: {}", e))?;

    stream.play().map_err(|e| format!("start playback: {}", e))?;
    // Only now the bridge thread writes to the new ring: published before the
    // stream stood, a build or start that failed left the stream that is still
    // open reading a ring nobody wrote to any more - silent transmit audio.
    *producer_handle.lock().unwrap() = Some(producer);
    info!("{} audio output started", prefix);

    Ok((stream, sample_rate))
}

/// The rate a radio's sound card opened at, one per direction. The holder of
/// the open stream sets it (`StreamHolder::opened`); what converts to or from
/// the card reads it and rebuilds when it changes (`RateFollower`). A radio
/// switched on after the server started opens at the card's own rate (44100 Hz
/// on a USB codec under ALSA), and the loops converted on at the 48000 they
/// started with: one tick in twelve empty, a steady hiccup.
#[derive(Clone, Debug)]
pub struct OpenRate(Arc<std::sync::atomic::AtomicU32>);

impl OpenRate {
    /// Until a stream opens: the rate the loops start at.
    pub fn new(hz: u32) -> Self {
        Self(Arc::new(std::sync::atomic::AtomicU32::new(hz)))
    }

    pub fn get(&self) -> u32 {
        self.0.load(std::sync::atomic::Ordering::Relaxed)
    }

    fn set(&self, hz: u32) {
        self.0.store(hz, std::sync::atomic::Ordering::Relaxed);
    }
}

/// What a converter remembers of the rate it was built for. A rate counts as
/// followed only once the converter for it stands (`built`): a rebuild that
/// failed is tried again on the next block, and logged once (`failed`).
#[derive(Debug)]
pub struct RateFollower {
    built_for: u32,
    failed_for: u32,
}

impl RateFollower {
    pub fn new(hz: u32) -> Self {
        Self { built_for: hz, failed_for: 0 }
    }

    /// The rate the card opened at, while the converter is built for another;
    /// the converter is then rebuilt for it.
    pub fn changed(&self, open: u32) -> Option<u32> {
        if open == self.built_for || open == 0 {
            return None;
        }
        Some(open)
    }

    /// The converter for `hz` stands.
    pub fn built(&mut self, hz: u32) {
        self.built_for = hz;
        self.failed_for = 0;
    }

    /// A rebuild for `hz` failed; true the first time for this rate, so the
    /// line is logged once while the rebuild is tried on every block.
    pub fn failed(&mut self, hz: u32) -> bool {
        let first = self.failed_for != hz;
        self.failed_for = hz;
        first
    }
}

/// Thread-safe holder for a cpal::Stream that can be swapped on reconnect,
/// with the rate it opened at: a stream goes in only with its rate, so no
/// opener can leave the rate behind (five of them threw it away,
/// `Ok((stream, _rate))`, and the two at the start kept it in a local that
/// nothing updated afterwards).
pub(super) struct StreamHolder {
    stream: Mutex<Option<cpal::Stream>>,
    rate: OpenRate,
}
// SAFETY: cpal::Stream on Windows (WASAPI) uses COM handles safe to move between threads.
unsafe impl Send for StreamHolder {}
unsafe impl Sync for StreamHolder {}

impl StreamHolder {
    pub(super) fn new(rate: OpenRate) -> Self {
        Self { stream: Mutex::new(None), rate }
    }
    /// A stream that plays, and the rate it plays at. A rebuild that failed
    /// never gets here, so the stream that stays keeps its rate. The one it
    /// replaces lets go of its card under `cards`, as `close` does.
    pub(super) fn opened(&self, stream: cpal::Stream, hz: u32) {
        let old = self.stream.lock().unwrap().replace(stream);
        self.rate.set(hz);
        let_go(old);
    }
    pub(super) fn close(&self) {
        let old = self.stream.lock().unwrap().take();
        let_go(old);
    }
    pub(super) fn is_set(&self) -> bool {
        self.stream.lock().unwrap().is_some()
    }
    pub(super) fn rate(&self) -> OpenRate {
        self.rate.clone()
    }
}

/// A holder that is dropped lets go of its stream as `close` does, under `cards`: the poll loop's clones of a
/// radio go when its thread ends, and that is not through `close`.
impl Drop for StreamHolder {
    fn drop(&mut self) {
        let old = self.stream.get_mut().unwrap_or_else(|e| e.into_inner()).take();
        let_go(old);
    }
}

/// A stream let go of its card while no other lists or opens (`cards`): dropping it is where its card
/// comes free. Not under the holder's own lock, which `is_set` takes from the poll loop.
fn let_go(old: Option<cpal::Stream>) {
    if old.is_some() {
        let _cards = cards();
        drop(old);
    }
}

/// Both lists, inputs and outputs: what the settings window asks on its own thread.
pub fn available_audio_lists() -> (Vec<String>, Vec<String>) {
    (available_audio_inputs(), available_audio_outputs())
}

/// List available audio input devices (for UI combo box).
pub fn available_audio_inputs() -> Vec<String> {
    let _cards = cards();
    let host = cpal::default_host();
    host.input_devices()
        .map(|devices| {
            devices.filter_map(|d| d.name().ok()).collect()
        })
        .unwrap_or_default()
}

/// Enumerate output (render) devices - for the separate Yaesu TX/output device
/// picker.
pub fn available_audio_outputs() -> Vec<String> {
    let _cards = cards();
    let host = cpal::default_host();
    host.output_devices()
        .map(|devices| {
            devices.filter_map(|d| d.name().ok()).collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod capture_block_tests {
    use super::{capture_block_line, BlockRange, RangeNews};

    /// The first block and a change of rate are always said; a block outside
    /// the range seen at this rate widens it and is said; one inside is not.
    /// The sizes are the Pi's (1103 to 2249 frames at 44.1 kHz).
    #[test]
    fn the_range_is_said_when_it_widens_and_the_rate_when_it_changes() {
        let mut r = BlockRange::default();
        assert_eq!(r.note(1146, 44_100), Some(RangeNews::Rate { from: None, frames: 1146, rate: 44_100 }));
        assert_eq!(r.note(1146, 44_100), None);
        assert_eq!(r.note(1103, 44_100), Some(RangeNews::Widened { lo: 1103, hi: 1146, rate: 44_100 }));
        assert_eq!(r.note(2249, 44_100), Some(RangeNews::Widened { lo: 1103, hi: 2249, rate: 44_100 }));
        let mut said = 0;
        for f in [1146, 2205, 1103, 2249, 1190, 2117, 2161, 1147] {
            if r.note(f, 44_100).is_some() {
                said += 1;
            }
        }
        assert_eq!(said, 0, "inside the range: nothing, however often the size moves");
        assert_eq!(r.note(1103, 48_000), Some(RangeNews::Rate { from: Some(44_100), frames: 1103, rate: 48_000 }));
        assert_eq!(r.note(2249, 48_000), Some(RangeNews::Widened { lo: 1103, hi: 2249, rate: 48_000 }), "a new range at the new rate");
        assert!(r.note(1103, 44_100).is_some(), "and back to the old rate");
    }

    /// The lines: the queue's length follows the block size, in ms at the
    /// block's rate.
    #[test]
    fn the_first_block_says_how_long_the_queue_is() {
        let line = capture_block_line("Yaesu", &RangeNews::Rate { from: None, frames: 480, rate: 48_000 }, 64);
        assert_eq!(line, "Yaesu audio capture: 480 frames per block at 48000 Hz (10 ms); the queue of 64 blocks holds 640 ms");
        let line = capture_block_line("Yaesu", &RangeNews::Rate { from: Some(48_000), frames: 1146, rate: 44_100 }, 64);
        assert_eq!(line, "Yaesu audio capture: rate changed from 48000 to 44100 Hz, 1146 frames per block (25 ms); the queue of 64 blocks holds 1663 ms");
        let line = capture_block_line("Yaesu", &RangeNews::Widened { lo: 1103, hi: 2249, rate: 44_100 }, 64);
        assert_eq!(line, "Yaesu audio capture: blocks now 1103 to 2249 frames at 44100 Hz (25 to 50 ms); the queue of 64 blocks holds 1600 to 3263 ms");
        assert!(capture_block_line("Yaesu", &RangeNews::Rate { from: None, frames: 480, rate: 0 }, 64).contains("480 frames"), "a rate of 0 does not divide by zero");
    }

    /// The wiring no test above can reach: the callback sends its own
    /// stream's rate with each block, and the loop notes each block with the
    /// rate it came with, not the shared rate.
    #[test]
    fn the_block_carries_its_rate_into_the_range() {
        let code = |s: &str| sdr_remote_core::source_text::production_code(s).to_string();
        let audio = code(include_str!("audio.rs"));
        let lp = code(include_str!("../audio_loops.rs"));
        assert_eq!(audio.matches("tx.try_send((sample_rate, mono));").count(), 1);
        assert_eq!(lp.matches("Some((block_rate, samples)) => {").count(), 1);
        assert_eq!(lp.matches("block_range.note(samples.len(), block_rate)").count(), 1);
        assert_eq!(lp.matches("block_range.note(").count(), 1, "one place notes a block");
        assert_eq!(lp.matches("follow.changed(block_rate)").count(), 1, "the resamplers follow the block's rate");
        assert_eq!(lp.matches("follow.changed(").count(), 1);
    }
}

#[cfg(test)]
mod device_name_tests {
    use super::device_core_name;

    /// The case the operator hit: Windows names the two ends of one USB device
    /// after their role, in the operator's own language, and only the bracketed
    /// part is the device. "Same device as the input" has to survive that.
    #[test]
    fn the_device_is_what_is_inside_the_brackets() {
        assert_eq!(device_core_name("Microfoon (2- USB Audio Device)"), "2- USB Audio Device");
        assert_eq!(device_core_name("Speakers (2- USB Audio Device)"), "2- USB Audio Device");
        assert_eq!(device_core_name("Microphone (3- BEHRINGER UMC202HD)"), "3- BEHRINGER UMC202HD");
        // Both ends reduce to the same device - that is the whole point.
        assert_eq!(
            device_core_name("Microfoon (2- USB Audio Device)"),
            device_core_name("Speakers (2- USB Audio Device)")
        );
    }

    /// A name without brackets is already the device. The FT-991A presents both
    /// ends as plain "USB Audio CODEC", which is the case that always worked and
    /// must keep working untouched.
    #[test]
    fn a_plain_name_is_left_alone() {
        assert_eq!(device_core_name("USB Audio CODEC"), "USB Audio CODEC");
        assert_eq!(device_core_name(""), "");
        assert_eq!(device_core_name("Weird ("), "Weird (");
        assert_eq!(device_core_name("Empty ()"), "Empty ()");
    }
}

#[cfg(test)]
mod output_choice_tests {
    use super::{choose_output, OutputMatch};

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    /// The operator's case, and the one that was broken: "same device for
    /// output as for input" hands this function the CAPTURE name. No playback
    /// endpoint carries it, and the device is only findable through the part in
    /// brackets.
    #[test]
    fn the_capture_name_finds_the_playback_end_of_the_same_box() {
        let out = names(&["Speakers (2- USB Audio Device)", "Speakers (Realtek)"]);
        let c = choose_output(&out, "Microfoon (2- USB Audio Device)", 1, false).unwrap().expect("found");
        assert_eq!(c.index, 0);
        assert_eq!(c.step, OutputMatch::SameDevice);
    }

    /// An explicitly configured output still wins outright - the new rule may
    /// never step in front of what the operator picked from the list.
    #[test]
    fn an_explicit_choice_is_taken_as_given() {
        let out = names(&["Speakers (Realtek)", "Speakers (2- USB Audio Device)"]);
        let c = choose_output(&out, "Speakers (2- USB Audio Device)", 1, false).unwrap().expect("found");
        assert_eq!(c.index, 1);
        assert_eq!(c.step, OutputMatch::Exact);
    }

    /// The FT-991A names both ends "USB Audio CODEC" and has always matched on
    /// the first rule. That must not change.
    #[test]
    fn the_codec_case_still_matches_first_time() {
        let out = names(&["USB Audio CODEC", "Speakers (Realtek)"]);
        let c = choose_output(&out, "USB Audio CODEC", 1, false).unwrap().expect("found");
        assert_eq!(c.index, 0);
        assert_eq!(c.step, OutputMatch::Exact);
    }

    /// Two identical codecs, one per radio: the position is what keeps radio 2's
    /// transmit audio out of radio 1's codec.
    #[test]
    fn the_position_still_tells_two_identical_codecs_apart() {
        let out = names(&["USB Audio CODEC", "USB Audio CODEC"]);
        assert_eq!(choose_output(&out, "USB Audio CODEC", 1, true).unwrap().unwrap().index, 0);
        assert_eq!(choose_output(&out, "USB Audio CODEC", 2, true).unwrap().unwrap().index, 1);
        assert!(choose_output(&out, "USB Audio CODEC", 3, true).unwrap().is_none());
    }

    /// Last resort, unchanged: an unknown name falls back to a plain codec.
    #[test]
    fn an_unknown_name_falls_back_to_the_codec() {
        let out = names(&["USB Audio CODEC"]);
        let c = choose_output(&out, "Something Else", 1, false).unwrap().expect("found");
        assert_eq!(c.step, OutputMatch::Codec);
        assert!(choose_output(&names(&["Speakers (Realtek)"]), "Something Else", 1, false).unwrap().is_none());
    }

    /// Windows hands out another number before the device when it comes back
    /// on another USB socket (field 2026-11-26: "2-" became "5-"). The device is
    /// found under its name without that number, and it is said so; the name as
    /// saved is still tried first. Both ends: input (`nth_device`) and output.
    #[test]
    fn a_device_is_found_under_another_windows_number() {
        use super::{name_key, nth_device, parse_device_pattern, DeviceMatch};
        assert_eq!(name_key("Microfoon (5- USB Audio CODEC )"), "microfoon (usb audio codec )");
        assert_eq!(name_key("Microfoon (2- USB Audio CODEC )"), name_key("Microfoon (5- USB Audio CODEC )"));
        assert_eq!(name_key("12- USB Audio Device"), "usb audio device", "the bracketed part on its own");
        assert_eq!(name_key("IN 1-2 (5- BEHRINGER UMC 202HD 192k)"), "in 1-2 (behringer umc 202hd 192k)", "1-2 is no number of Windows");
        assert_eq!(name_key("Speakers (Realtek)"), "speakers (realtek)");
        let inputs = names(&["Microfoon (5- USB Audio Device)", "Microfoon (5- USB Audio CODEC )", "Microfoon (Realtek High Definition Audio)"]);
        assert_eq!(nth_device(&inputs, "Microfoon (5- USB Audio CODEC )", 1, false), DeviceMatch::AsSaved(1));
        assert_eq!(nth_device(&inputs, "Microfoon (2- USB Audio CODEC )", 1, false), DeviceMatch::Renumbered(1));
        assert_eq!(nth_device(&inputs, "Microfoon (2- USB Audio Device)", 1, false), DeviceMatch::Renumbered(0));
        assert_eq!(nth_device(&inputs, "Microfoon (2- Something Else)", 1, false), DeviceMatch::None);
        let out = names(&["Luidsprekers (Realtek High Definition Audio)", "Luidsprekers (5- USB Audio Device)", "Luidsprekers (5- USB Audio CODEC )"]);
        let c = choose_output(&out, "Luidsprekers (2- USB Audio CODEC )", 1, false).unwrap().expect("found");
        assert_eq!((c.index, c.step, c.renumbered), (2, OutputMatch::Exact, true));
        // "Same device as the input", under another number.
        let c = choose_output(&out, "Microfoon (2- USB Audio Device)", 1, false).unwrap().expect("found");
        assert_eq!((c.index, c.step, c.renumbered), (1, OutputMatch::SameDevice, true));
        let c = choose_output(&out, "Luidsprekers (5- USB Audio Device)", 1, false).unwrap().expect("found");
        assert!(!c.renumbered, "found as saved");
        assert_eq!(parse_device_pattern("USB Audio CODEC#2"), ("USB Audio CODEC".to_string(), 2, true));
        assert_eq!(parse_device_pattern("Microfoon (2- USB Audio CODEC )"), ("Microfoon (2- USB Audio CODEC )".to_string(), 1, false));
    }

    /// Two radios with the same device, both renumbered: the conf does not say
    /// which, so nothing is guessed. With a position (`#N`) the operator did say.
    #[test]
    fn two_renumbered_twins_are_not_guessed() {
        use super::{nth_device, DeviceMatch};
        let inputs = names(&["Microfoon (5- USB Audio CODEC )", "Microfoon (6- USB Audio CODEC )"]);
        assert_eq!(nth_device(&inputs, "Microfoon (2- USB Audio CODEC )", 1, false), DeviceMatch::Ambiguous(2));
        assert_eq!(nth_device(&inputs, "Microfoon (2- USB Audio CODEC )", 2, true), DeviceMatch::Renumbered(1));
        assert_eq!(nth_device(&inputs, "Microfoon (6- USB Audio CODEC )", 1, false), DeviceMatch::AsSaved(1), "as saved still wins");
        let out = names(&["Luidsprekers (5- USB Audio CODEC )", "Luidsprekers (6- USB Audio CODEC )"]);
        assert_eq!(choose_output(&out, "Luidsprekers (2- USB Audio CODEC )", 1, false).err(), Some(2));
        let msg = super::device_ambiguous("output", "Luidsprekers (2- USB Audio CODEC )", 2, &out);
        assert!(msg.contains("not guessed") && msg.contains("(6- USB Audio CODEC )"), "{msg}");
    }
}


#[cfg(test)]
mod device_message_tests {
    use super::{device_not_found, OpenRate, RateFollower, StreamHolder, NO_DEVICES, NO_DEVICES_CAUSE};

    /// The evening this was written for: nothing to choose from.
    #[test]
    fn an_empty_list_says_so_and_names_the_cause() {
        let msg = device_not_found("output", "Luidsprekers (USB Audio CODEC )", 1, &[]);
        assert!(msg.contains("AT ALL"), "{msg}");
        assert!(msg.contains(NO_DEVICES) && msg.contains(NO_DEVICES_CAUSE), "{msg}");
        #[cfg(windows)]
        assert!(msg.contains("Remote Desktop"), "{msg}");
        #[cfg(not(windows))]
        assert!(!msg.contains("Windows") && !msg.contains("Remote Desktop"), "{msg}");
        assert!(msg.contains("restart the server"), "{msg}");
    }

    /// The other fault, which the old wording could not be told apart from:
    /// devices exist, the name has shifted. Then the candidates are the answer.
    #[test]
    fn a_shifted_name_shows_what_was_there() {
        let have = vec![
            "Microfoon (2- USB Audio CODEC )".to_string(),
            "Microfoon (3- RODE NT-USB)".to_string(),
        ];
        let msg = device_not_found("input", "Microfoon (USB Audio CODEC )", 1, &have);
        assert!(!msg.contains("AT ALL"), "{msg}");
        assert!(msg.contains("2 present"), "{msg}");
        assert!(msg.contains("2- USB Audio CODEC"), "{msg}");
    }

    /// The transmit ring goes to the bridge only once the new stream plays: a
    /// reopen that fails keeps the stream that is open, writing into its ring.
    #[test]
    fn the_transmit_ring_is_published_after_the_stream_plays() {
        let src = sdr_remote_core::source_text::production_code(include_str!("audio.rs"));
        let body = &src[src.find("pub(super) fn build_output_stream(").unwrap()..];
        let played = body.find("stream.play().map_err(").unwrap();
        let published = body.find("*producer_handle.lock().unwrap() = Some(producer);").unwrap();
        assert!(played < published, "published after the stream plays");
        assert_eq!(src.matches("*producer_handle.lock().unwrap() = Some(producer);").count(), 1);
    }

    /// A converter follows the rate the card opened at: until the converter
    /// for it stands, the second change too, and nothing for the same rate or
    /// for no rate. A rebuild that failed is asked for again, logged once.
    #[test]
    fn a_converter_follows_the_rate_the_card_opened_at() {
        let rate = OpenRate::new(48_000);
        let mut follow = RateFollower::new(rate.get());
        assert_eq!(follow.changed(rate.get()), None, "built for it");
        for pass in 0..2 {
            rate.set(44_100);
            assert_eq!(follow.changed(rate.get()), Some(44_100), "pass {pass}: the radio switched on later");
            assert!(follow.failed(44_100), "pass {pass}: a failed rebuild is logged");
            assert_eq!(follow.changed(rate.get()), Some(44_100), "pass {pass}: and asked for again");
            assert!(!follow.failed(44_100), "pass {pass}: logged once");
            follow.built(44_100);
            assert_eq!(follow.changed(rate.get()), None, "pass {pass}: built, so once");
            rate.set(48_000);
            assert_eq!(follow.changed(rate.get()), Some(48_000), "pass {pass}: and back");
            follow.built(48_000);
            assert_eq!(follow.changed(rate.get()), None, "pass {pass}: built again");
        }
        assert_eq!(follow.changed(0), None, "no rate is no change");
        // The holder keeps the rate of the stream it holds: a rebuild that
        // failed leaves both as they were.
        let holder = StreamHolder::new(OpenRate::new(48_000));
        let shared = holder.rate();
        holder.rate.set(44_100);
        assert_eq!(shared.get(), 44_100, "every reader sees the holder's rate");
        holder.close();
        assert!(!holder.is_set());
        assert_eq!(shared.get(), 44_100, "closing does not invent a rate");
    }

    /// One lists, opens or lets go at a time (`cards`): a second waits until the first is done, also after
    /// a holder panicked; `try_cards` does not wait, and under it `cards` on the same thread does not
    /// either. Every place in the server (every file) that lists the devices or builds a stream takes it
    /// first, in its own function, and a stream let go (closed, replaced or its holder dropped) is
    /// dropped under it: read from the code, as a test cannot open a card. Twice.
    #[test]
    fn one_lists_opens_or_lets_go_at_a_time() {
        use super::{cards, cards_held_here, try_cards, CARDS};
        use std::sync::mpsc;
        use std::time::Duration;
        // `try_cards` until it gets them, at most 5 s: other tests here list or open too.
        fn free_soon() -> Option<super::Cards> {
            for _ in 0..500 {
                if let Some(c) = try_cards() {
                    return Some(c);
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            None
        }
        for pass in 0..2 {
            // Free and clean, as it is in use: the holder that panicked below leaves it poisoned. Another
            // test in this process may hold the cards for a moment: the one in `main.rs` that runs
            // `run_server_async`, which lists the devices (`log_input_devices`).
            CARDS.clear_poison();
            drop(free_soon().expect("free and clean, the cards"));
            assert!(!cards_held_here(), "pass {pass}: and let go");
            let held = cards();
            let (done, got) = mpsc::channel();
            let second = std::thread::spawn(move || {
                let _cards = cards();
                done.send(()).unwrap();
            });
            assert!(got.recv_timeout(Duration::from_millis(100)).is_err(), "pass {pass}: the second waits");
            drop(held);
            got.recv_timeout(Duration::from_secs(5)).expect("and goes once the first is done");
            second.join().unwrap();
            let _ = std::thread::spawn(|| {
                let _cards = cards();
                panic!("a holder that panics");
            })
            .join();
            drop(cards());
            let tried = free_soon().expect("free");
            drop(cards());
            assert!(cards_held_here(), "pass {pass}: one inside a hold leaves the cards to the holder");
            let (done, got) = mpsc::channel();
            let other = std::thread::spawn(move || done.send(try_cards().is_none()).unwrap());
            assert!(got.recv_timeout(Duration::from_secs(5)).unwrap(), "pass {pass}: another thread does not get them, and does not wait");
            other.join().unwrap();
            drop(tried);
            assert!(!cards_held_here(), "pass {pass}: the holder lets them go");
            assert!(std::thread::spawn(|| free_soon().is_some()).join().unwrap(), "pass {pass}: free again");
        }
        fn walk(dir: &std::path::Path, out: &mut Vec<(String, String)>) {
            for e in std::fs::read_dir(dir).unwrap() {
                let path = e.unwrap().path();
                if path.is_dir() {
                    walk(&path, out);
                } else if path.extension().is_some_and(|x| x == "rs") {
                    let src = std::fs::read_to_string(&path).unwrap();
                    out.push((path.display().to_string(), sdr_remote_core::source_text::without_line_comments(&sdr_remote_core::source_text::production_code(&src))));
                }
            }
        }
        // Where the function around a place begins: the last line before it that starts one, also
        // indented in an `impl` and with any `pub(...)`.
        fn function_start(before: &str) -> Option<usize> {
            let mut at = before.len();
            for line in before.lines().rev() {
                at -= line.len();
                let mut l = line.trim_start();
                if let Some(rest) = l.strip_prefix("pub") {
                    l = if rest.starts_with('(') { rest.split_once(')').map_or(rest, |(_, r)| r) } else { rest }.trim_start();
                }
                for word in ["const ", "async ", "unsafe ", "extern \"C\" "] {
                    l = l.strip_prefix(word).unwrap_or(l);
                }
                if l.starts_with("fn ") {
                    return Some(at);
                }
                at = at.saturating_sub(1);
            }
            None
        }
        // The head it finds is the one around the place, not the start of the file or another function.
        assert_eq!(function_start("fn a() {\n    let _cards = cards();\n    x"), Some(0), "a function from its first line");
        let two = "fn a() {\n    let _cards = cards();\n}\n\nimpl B {\n    pub(crate) fn c(&self) {\n        x";
        assert_eq!(function_start(two), two.find("    pub(crate) fn c"), "an indented method, not the function before it");
        let mut server = Vec::new();
        walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut server);
        assert!(server.len() > 50, "the whole server read");
        let mut asked = 0;
        for (file, src) in &server {
            let what_lists = [".input_devices()", ".output_devices()", ".devices()", "default_input_device(", "default_output_device(", "audio_stream::build_input_stream_f32(", "audio_stream::build_output_stream_f32("];
            for what in what_lists {
                for (at, _) in src.match_indices(what) {
                    asked += 1;
                    let start = function_start(&src[..at]).expect("in a function");
                    assert!(src[start..at].contains("let _cards = cards();") || src[start..at].contains("let _cards = audio::cards();"), "{what} in {file} at {at}: after the cards are taken, in its own function");
                }
            }
        }
        assert_eq!(asked, 8, "four lists of inputs and outputs, two builders, and the log at the start");
        let audio = server.iter().find(|(f, _)| f.ends_with("audio.rs") && f.contains("yaesu")).map(|(_, s)| s.clone()).unwrap();
        assert_eq!(audio.matches("let_go(old);").count(), 3, "closed, replaced and the holder dropped");
        // The poll loop passes the PTT on: it only tries the cards, at the watchdog and the output's recovery.
        let poll = server.iter().find(|(f, _)| f.ends_with("poll.rs") && f.contains("yaesu")).map(|(_, s)| s.clone()).unwrap();
        assert_eq!(poll.matches("try_cards()").count(), 2, "the watchdog and the output's recovery try");
        assert_eq!(poll.matches("cards()").count(), 2, "and nothing there waits for them");
        assert_eq!(poll.matches("if let Some(_cards) = free {").count(), 2, "and builds only with them held");
        assert_eq!(audio.matches("let _cards = cards();\n        drop(old);").count(), 1, "dropped under the cards");
    }

    /// The settings window never asks the system for its audio devices on its drawing thread: each of
    /// the four Yaesu lists asks `available_audio_lists` on its own thread when it is opened, and the
    /// window takes the answer in at the top of a frame (`audio_lists`). The serial ports at start too.
    #[test]
    fn the_settings_window_asks_the_devices_on_their_own_thread() {
        let ui = sdr_remote_core::source_text::without_line_comments(&sdr_remote_core::source_text::production_code(include_str!("../ui/update.rs")));
        assert_eq!(ui.matches("available_audio_inputs(").count() + ui.matches("available_audio_outputs(").count(), 0, "not on the drawing's thread");
        assert_eq!(ui.matches("self.audio_lists.ask(crate::yaesu::available_audio_lists);").count(), 4, "each list asks when opened");
        assert_eq!(ui.matches("available_audio_lists").count(), 4, "and nothing else asks it there");
        assert_eq!(ui.matches("if let Some((inputs, outputs)) = self.audio_lists.take() {").count(), 1, "and the answer is taken in");
        let start = sdr_remote_core::source_text::without_line_comments(&sdr_remote_core::source_text::production_code(include_str!("../ui/app_state.rs")));
        assert_eq!(start.matches("lists.ask(crate::yaesu::available_audio_lists);").count(), 1, "asked at start");
        // The serial ports the same way: asked on their own thread at start, taken in at the top of a frame.
        assert_eq!(start.matches("list.ask(serial_port_names);").count(), 1, "the ports asked at start");
        assert_eq!(start.matches("serial_ports::names()").count(), 1, "and only there, in the asking");
        assert_eq!(ui.matches("if let Some(ports) = self.serial_port_list.take() {").count(), 1, "and taken in");
    }

    /// Every opener hands its stream and its rate to the holder in one call,
    /// and every converter of a radio's audio follows the rate.
    #[test]
    fn every_opener_and_every_converter_uses_the_open_rate() {
        let code = |s: &str| sdr_remote_core::source_text::production_code(s).to_string();
        let (m, poll) = (code(include_str!("mod.rs")), code(include_str!("poll.rs")));
        let audio = code(include_str!("audio.rs"));
        let opened = "Ok((stream, rate)) => capture_stream.opened(stream, rate)";
        assert_eq!(m.matches(opened).count(), 1);
        assert_eq!(m.matches("Ok((stream, rate)) => output_stream.opened(stream, rate)").count(), 1);
        assert_eq!(poll.matches("capture_stream.opened(stream, rate);").count(), 2, "reconnect and watchdog");
        assert_eq!(poll.matches("output_stream.opened(stream, rate);").count(), 3, "reconnect, watchdog, recovery");
        let builders = [&m, &poll].iter().map(|t| t.matches("build_capture_stream(").count() + t.matches("build_output_stream(").count()).sum::<usize>();
        assert_eq!(builders, 7, "each opener above, and no other");
        for t in [&m, &poll] {
            assert!(!t.contains("_rate)) =>"), "a rate thrown away");
        }
        assert_eq!(audio.matches("self.rate.set(hz);").count(), 1, "only an open stream sets it");
        // Both builders hand on the rate the card itself opened at.
        assert_eq!(audio.matches("let sample_rate = config.sample_rate().0;").count(), 2, "both builders take the card's rate");
        assert_eq!(audio.matches("Ok((stream, sample_rate))").count(), 2, "and hand that rate on");
        // Which rate goes where: the capture holder's to the receive loop, the
        // output holder's to the transmit task and the bridge.
        assert_eq!(m.matches("capture_rate: capture_stream.rate(),").count(), 1);
        assert_eq!(m.matches("output_rate: output_stream.rate(),").count(), 1);
        assert_eq!(m.matches("let output_rate = output_stream.rate();").count(), 1);
        // Code only, whitespace folded: a comment line in between changes nothing.
        let squash = |t: &str| t.lines().map(str::trim).filter(|l| !l.starts_with("//")).collect::<Vec<_>>().join(" ")
            .split_whitespace().collect::<Vec<_>>().join(" ");
        // The bridge reads it per block, and its hold limit from that read.
        let bridge = &m[m.find("while let Some(samples) = rx.recv().await {").unwrap()..];
        let bridge = squash(&bridge[..bridge.find("let taken = hold.take(").unwrap()]);
        assert_eq!(bridge, "while let Some(samples) = rx.recv().await { let tx_rate = output_rate.get(); \
            let hold_max = (tx_rate as u64 * tx_timing::HOLD_MAX_MS / 1000) as usize;", "per block, before it is used");
        // The receive loop: the start and a rebuild both build everything that
        // hangs on the rate in one value, and a rebuild comes before the block
        // goes in and counts only once it stands.
        let rx = code(include_str!("../audio_loops.rs"));
        let at_rate = &rx[rx.find("impl RxAtRate {").unwrap()..];
        let at_rate = squash(&at_rate[..at_rate.find("fn line(").unwrap()]);
        assert!(at_rate.contains("let frame = (hz * 20 / 1000) as usize; Ok(Self { hz, buf: RadioBuffer::new(frame), \
            nb: resampler(hz, NETWORK_SAMPLE_RATE, frame, UpFilter::Long)"), "{at_rate}");
        assert!(at_rate.contains("wb: resampler(hz, NETWORK_SAMPLE_RATE_WIDEBAND, frame, UpFilter::Long)"), "{at_rate}");
        assert_eq!(rx.matches("RxAtRate::new(").count(), 2, "the start and the rebuild");
        assert_eq!(rx.matches("let mut rx = RxAtRate::new(sample_rate)?;").count(), 1);
        // Both arms, to their end: the line from the builder, and a failed
        // rebuild that does not count as followed and is logged once.
        assert!(squash(&rx).contains("if let Some(hz) = follow.changed(block_rate) { match RxAtRate::new(hz) { \
            Ok(built) => { rx = built; follow.built(hz); \
            info!(\"Yaesu slot {} RX resamplers: {}; the sound card opened at {} Hz\", slot, rx.line(), hz); } \
            Err(e) => { if follow.failed(hz) { \
            log::error!(\"Yaesu slot {} RX resamplers for {} Hz: {:#}; the old ones stay, tried again on every block\", slot, hz, e); } } } }"),
            "the receive rebuild, whole");
        assert_eq!(rx.matches("info!(\"Yaesu slot {} RX resamplers: {}\", slot, rx.line());").count(), 1, "the start line, from the builder");
        assert!(rx.find("if let Some(hz) = follow.changed(block_rate) {").unwrap()
            < rx.find("rx.buf.push(&samples);").unwrap(), "rebuilt before the block goes in");
        assert_eq!(rx.matches("rx.buf.push(&samples);").count(), 1);
        // The transmit task: the same for its one resampler.
        let tx = code(include_str!("../tx_recover.rs"));
        assert!(squash(&tx).contains("fn to_card(hz: u32) -> anyhow::Result<Resampler> { \
            resampler(NETWORK_SAMPLE_RATE_WIDEBAND, hz, FRAME_SAMPLES_WIDEBAND, UpFilter::Long) }"));
        assert_eq!(tx.matches("to_card(").count(), 4, "defined, the start, the rebuild and each new over");
        assert_eq!(tx.matches("let mut to_radio = match to_card(tx_rate.get()) {").count(), 1);
        assert!(squash(&tx).contains("if let Some(hz) = follow.changed(tx_rate.get()) { match to_card(hz) { \
            Ok(r) => { to_radio = r; follow.built(hz); \
            info!(\"{} TX resampler: the sound card plays at {} Hz now; {}\", label, hz, to_radio.built()); } \
            Err(e) => { if follow.failed(hz) { \
            log::error!(\"{} TX resampler for {} Hz: {:#}; the old one stays, tried again on every tick\", label, hz, e); } } } }"),
            "the transmit rebuild, whole");
        assert!(squash(&tx).contains("\"{} TX task started (wideband Opus, jitter buffer as Thetis); {}\", label, to_radio.built() );"),
            "the start line, from the resampler");
        let net = code(include_str!("../network.rs"));
        assert_eq!(net.matches("Some((rx, y.capture_rate.clone(), y.status_arc()))").count(), 2, "both radios");
        assert_eq!(net.matches("map(|y| y.output_rate.clone());").count(), 2, "both radios");
        // Each radio's transmit task on its own card: the two blocks are a
        // mirror, and one letter decides which card a task follows.
        let net = squash(&net);
        for radio in ["yaesu", "yaesu2"] {
            let block = format!("let tx_audio_tx = {radio}.as_ref().and_then(|y| y.tx_audio_tx.clone()); \
                let tx_rate = {radio}.as_ref().map(|y| y.output_rate.clone()); \
                let timing = {radio}.as_ref().map(|y| y.status_arc().lock().unwrap().tx_timing.clone());");
            assert_eq!(net.matches(&block).count(), 1, "{radio}: its own card");
        }
        // And each radio's receive loop on its own capture and its own slot.
        for (radio, slot) in [("yaesu", 0), ("yaesu2", 1)] {
            let block = format!("let {radio}_audio = {radio}.as_ref().and_then(|y| {{ \
                let rx = y.audio_rx.lock().ok().and_then(|mut a| a.take())?; \
                Some((rx, y.capture_rate.clone(), y.status_arc())) }});");
            assert_eq!(net.matches(&block).count(), 1, "{radio}: its own capture");
            let call = format!("start, audio_stats, server_start, {slot}, {radio}_status, rx_gains)");
            assert_eq!(net.matches(&call).count(), 1, "{radio}: its own slot");
        }
    }
}
