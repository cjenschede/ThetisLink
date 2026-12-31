// SPDX-License-Identifier: GPL-2.0-or-later
//
// One self-contained channel spectrum.
//
// The boundary is enforced by the type system, not by discipline: bins
// arrive EXCLUSIVELY via `ingest(SpectrumSnapshot)`, and the snapshot carries
// a `ChannelId` that is matched against `self.channel`. `update_smeter` /
// `update_auto_ref` derive from `self.bins`; never from another channel. A
// function that operates on a `ChannelSpectrum` cannot by construction read RX
// data: it is not in scope.

use std::time::Instant;

use super::WaterfallRingBuffer;

/// Convert a packed u16 bin to dB via the shared wire-contract unpack in core
/// (single source of truth; can never drift from the server pack scale).
fn bin_db(val: u16) -> f64 {
    sdr_remote_core::unpack_spectrum_db(val) as f64
}

/// Channel identity; travels with every spectrum packet and with the bundle.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(crate) enum ChannelId {
    Rx1,
    Rx2,
    Vrx1,
    Vrx2,
}

impl ChannelId {
    fn short(self) -> &'static str {
        match self {
            ChannelId::Rx1 => "rx1",
            ChannelId::Rx2 => "rx2",
            ChannelId::Vrx1 => "vrx1",
            ChannelId::Vrx2 => "vrx2",
        }
    }
}

/// Typed input. The ONLY way to get bins into a `ChannelSpectrum`.
/// `channel` proves which stream the bins come from; a wrong
/// source fails the assert (test) / is ignored (release).
pub(crate) struct SpectrumSnapshot {
    pub channel: ChannelId,
    pub bins: Vec<u16>,
    pub center_hz: u32,
    pub span_hz: u32,
    pub sequence: u16,
}

/// S-meter state for the no-data contract: no NaN/sentinel jump
/// when there is (still) no data.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(crate) enum SmeterState {
    /// Channel off, or no bins received yet; s-meter not valid.
    NoData,
    /// Live measurement from own bins.
    Active,
}

/// Auto-ref state.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(crate) enum AutoRefState {
    /// No bins yet to base a ref on.
    NoData,
    /// Ref is settling in (fast EMA, first ~45 frames).
    Converging,
    /// Settled (slow EMA).
    Settled,
}

/// Everything for ONE channel spectrum + s-meter. A method that operates on
/// this cannot read another channel; the RX data is not in scope.
pub(crate) struct ChannelSpectrum {
    channel: ChannelId,
    // Received data (this channel): private, fillable only via ingest().
    bins: Vec<u16>,
    center_hz: u32,
    span_hz: u32,
    sequence: u16,
    /// When the last spectrum was taken; `None` before the first of this session.
    received_at: Option<Instant>,
    waterfall: WaterfallRingBuffer,
    // Full-band backdrop: the DDC row this channel lives in. NOT this channel's
    // own data - it is display background only, and is deliberately kept out of
    // `bins` so the s-meter and auto-ref keep measuring this channel alone.
    backdrop_bins: Vec<u16>,
    backdrop_center_hz: u32,
    backdrop_span_hz: u32,
    // S-meter (derived from self.bins).
    smeter_dbm: f32,
    smeter_peak: f32,
    smeter_peak_time: Instant,
    smeter_initialized: bool,
    smeter_state: SmeterState,
    // Auto-ref derivation (writes ref_db back to the caller).
    auto_ref_value: f32,
    auto_ref_frames: u32,
    auto_ref_initialized: bool,
    auto_ref_state: AutoRefState,
    /// The band of the frequency this channel listens on, as `update_auto_ref`
    /// last saw it: a change restarts the fast phase (build 238).
    auto_ref_band: Option<String>,
    /// The level last handed to the caller: it only moves when the derived
    /// value is `AUTO_REF_STEP_DB` or more away from it.
    auto_ref_shown: Option<f32>,
}

/// How far the derived auto-ref may drift from the level on screen before the
/// screen follows. The derivation creeps towards its target on every frame;
/// handing each creep on made the waterfall draw itself whole every frame.
pub(crate) const AUTO_REF_STEP_DB: f32 = 1.0;

/// The S meter of a channel with nothing to read (off, or a new session): its reading and its
/// needle, below any signal.
const SMETER_FLOOR_DBM: f32 = -127.0;

impl ChannelSpectrum {
    pub(crate) fn new(channel: ChannelId) -> Self {
        Self {
            channel,
            bins: Vec::new(),
            center_hz: 0,
            span_hz: 0,
            sequence: 0,
            received_at: None,
            waterfall: WaterfallRingBuffer::new(200),
            backdrop_bins: Vec::new(),
            backdrop_center_hz: 0,
            backdrop_span_hz: 0,
            smeter_dbm: SMETER_FLOOR_DBM,
            smeter_peak: SMETER_FLOOR_DBM,
            smeter_peak_time: Instant::now(),
            smeter_initialized: false,
            smeter_state: SmeterState::NoData,
            auto_ref_value: -20.0,
            auto_ref_frames: 0,
            auto_ref_initialized: false,
            auto_ref_state: AutoRefState::NoData,
            auto_ref_band: None,
            auto_ref_shown: None,
        }
    }

    /// Typed input. Proves that the bins belong to THIS channel; a
    /// wrong source fails the assert (test) and is silently ignored in release
    /// instead of shown incorrectly.
    pub(crate) fn ingest(&mut self, snap: SpectrumSnapshot) {
        debug_assert_eq!(snap.channel, self.channel, "spectrum source != channel");
        if snap.channel != self.channel {
            return;
        }
        self.bins = snap.bins;
        self.center_hz = snap.center_hz;
        self.span_hz = snap.span_hz;
        self.sequence = snap.sequence;
        self.received_at = Some(Instant::now());
        // Two layers when a backdrop is available: the wide DDC row underneath,
        // this channel's extracted view on top. That is what keeps the waterfall
        // history filled after tuning or zooming - old rows then still carry data
        // outside the window they were recorded in. Deduplication is on the view
        // sequence, because the view is the channel's own stream; the backdrop is
        // whatever came in alongside it.
        if self.backdrop_bins.is_empty() || self.backdrop_span_hz == 0 {
            self.waterfall
                .push_full_only(&self.bins, self.center_hz, self.span_hz, self.sequence);
        } else {
            self.waterfall.push(
                &self.backdrop_bins, self.backdrop_center_hz, self.backdrop_span_hz,
                self.sequence,
                &self.bins, self.center_hz, self.span_hz,
            );
        }
    }

    /// Hand this channel the full-band row of the DDC it lives in (VRX1 rides
    /// RX1's DDC, VRX2 rides RX2's). Purely a display backdrop for the waterfall:
    /// it never reaches `bins`, so the s-meter and auto-ref cannot see it.
    ///
    /// The same row already goes to the RX window, so on a link where the RX
    /// spectrum is running this costs nothing extra - it is one row per DDC per
    /// client, not one per window.
    pub(crate) fn set_backdrop(&mut self, bins: &[u16], center_hz: u32, span_hz: u32) {
        if self.backdrop_bins.len() == bins.len() {
            self.backdrop_bins.copy_from_slice(bins);
        } else {
            self.backdrop_bins = bins.to_vec();
        }
        self.backdrop_center_hz = center_hz;
        self.backdrop_span_hz = span_hz;
    }

    /// Drop the backdrop (option switched off, or the source RX stopped).
    pub(crate) fn clear_backdrop(&mut self) {
        self.backdrop_bins.clear();
        self.backdrop_span_hz = 0;
    }

    /// Channel disabled / high-res off: clear bins so render shows the
    /// "(spectrum not received yet)" placeholder and the s-meter falls
    /// to NoData.
    pub(crate) fn clear(&mut self) {
        self.bins.clear();
    }

    /// Whether a spectrum with this sequence is new: another than the last, or the first of a
    /// session, which may carry the number the last session's last one had.
    pub(crate) fn takes(&self, sequence: u16) -> bool {
        sequence != self.sequence || self.received_at.is_none()
    }

    /// How long ago the last spectrum came; `None` before the first of this session.
    pub(crate) fn age(&self) -> Option<std::time::Duration> {
        self.received_at.map(|t| t.elapsed())
    }

    /// A new session: what came in the last one is not this one's, so the next is taken whatever
    /// its number, and until then a panel shows none; and the S meter's needle starts over at its
    /// first value, as a channel that was just switched on has it.
    pub(crate) fn new_session(&mut self) {
        self.received_at = None;
        (self.smeter_peak, self.smeter_peak_time) = (SMETER_FLOOR_DBM, Instant::now());
    }

    pub(crate) fn sequence(&self) -> u16 {
        self.sequence
    }
    pub(crate) fn bins(&self) -> &[u16] {
        &self.bins
    }
    pub(crate) fn center_hz(&self) -> u32 {
        self.center_hz
    }
    pub(crate) fn span_hz(&self) -> u32 {
        self.span_hz
    }
    pub(crate) fn waterfall(&self) -> &WaterfallRingBuffer {
        &self.waterfall
    }
    pub(crate) fn smeter_dbm(&self) -> f32 {
        self.smeter_dbm
    }
    pub(crate) fn smeter_peak(&self) -> f32 {
        self.smeter_peak
    }
    #[allow(dead_code)]
    pub(crate) fn smeter_state(&self) -> SmeterState {
        self.smeter_state
    }
    #[allow(dead_code)]
    pub(crate) fn auto_ref_state(&self) -> AutoRefState {
        self.auto_ref_state
    }

    /// Restart auto-ref (on mode/freq change): next frame settles in fresh.
    pub(crate) fn reset_auto_ref(&mut self) {
        self.auto_ref_frames = 0;
        self.auto_ref_initialized = false;
        self.auto_ref_state = AutoRefState::NoData;
        self.auto_ref_shown = None;
    }

    /// Per-VRX S-meter: integrate spectrum power over the SSB passband with
    /// partial-bin weighting at the edges, EMA ballistics. Source: `self.bins`
    /// (own channel), never an RX field. `cal_offset_db` matches the main RX meter.
    ///
    /// No-data contract: disabled or empty bins → NoData without
    /// jump/NaN; at the first real frame the EMA settles in smoothly.
    pub(crate) fn update_smeter(
        &mut self,
        enabled: bool,
        vrx_freq_hz: u64,
        filt_low_hz: i32,
        filt_high_hz: i32,
        cal_offset_db: f32,
    ) {
        if !enabled {
            self.smeter_dbm = SMETER_FLOOR_DBM;
            self.smeter_peak = SMETER_FLOOR_DBM;
            self.smeter_initialized = false;
            self.smeter_state = SmeterState::NoData;
            return;
        }
        let dbm = match Self::compute_smeter(
            &self.bins,
            self.center_hz,
            self.span_hz,
            vrx_freq_hz,
            filt_low_hz,
            filt_high_hz,
            cal_offset_db,
        ) {
            Some(v) => v,
            None => {
                // No usable bins: hold the last value (no jump),
                // mark NoData.
                self.smeter_state = SmeterState::NoData;
                return;
            }
        };

        // EMA ballistics (per frame; spectrum ~15 FPS → Δt ≈ 66 ms):
        // fast attack (~15 ms τ), slow decay (~400 ms τ).
        let alpha_attack = 1.0_f32 - (-0.066_f32 / 0.015).exp();
        let alpha_decay = 1.0_f32 - (-0.066_f32 / 0.400).exp();
        self.smeter_dbm = if !self.smeter_initialized {
            dbm
        } else {
            let alpha = if dbm > self.smeter_dbm { alpha_attack } else { alpha_decay };
            alpha * dbm + (1.0 - alpha) * self.smeter_dbm
        };
        self.smeter_initialized = true;
        self.smeter_state = SmeterState::Active;

        // A VRX channel knows no transmission: its reading is its own bins.
        sdr_remote_logic::state::smeter_peak_hold(&mut self.smeter_peak, &mut self.smeter_peak_time, self.smeter_dbm, false);
    }

    fn compute_smeter(
        bins: &[u16],
        center_hz: u32,
        span_hz: u32,
        vrx_freq_hz: u64,
        filt_low_hz: i32,
        filt_high_hz: i32,
        cal_offset_db: f32,
    ) -> Option<f32> {
        if bins.is_empty() || span_hz == 0 {
            return None;
        }
        let hz_per_bin = span_hz as f64 / bins.len() as f64;
        let start_hz = center_hz as f64 - span_hz as f64 / 2.0;
        let lo_hz = vrx_freq_hz as f64 + filt_low_hz as f64;
        let hi_hz = vrx_freq_hz as f64 + filt_high_hz as f64;
        if hi_hz <= lo_hz {
            return None;
        }
        let lo_bin_f = (lo_hz - start_hz) / hz_per_bin;
        let hi_bin_f = (hi_hz - start_hz) / hz_per_bin;
        let lo_bin = lo_bin_f.floor() as i32;
        let hi_bin = hi_bin_f.ceil() as i32;
        if hi_bin <= 0 || lo_bin >= bins.len() as i32 {
            return None;
        }
        let mut power_mw = 0.0_f64;
        for i in lo_bin.max(0)..hi_bin.min(bins.len() as i32) {
            // Partial-bin weighting: full=1.0, edge=fraction within the passband.
            let bin_lo = i as f64;
            let bin_hi = (i + 1) as f64;
            let overlap_lo = bin_lo.max(lo_bin_f);
            let overlap_hi = bin_hi.min(hi_bin_f);
            let frac = (overlap_hi - overlap_lo).max(0.0).min(1.0);
            if frac <= 0.0 {
                continue;
            }
            let db = bin_db(bins[i as usize]);
            power_mw += frac * 10.0_f64.powf(db / 10.0);
        }
        if power_mw > 0.0 {
            Some(10.0 * power_mw.log10() as f32 + cal_offset_db)
        } else {
            None
        }
    }

    /// Per-VRX auto-ref: EMA on the average noise floor (SSB passband ±3 kHz
    /// around the VRX freq skipped). Source: `self.bins` (own channel). Returns
    /// the new `ref_db` (the caller writes it to its `vrx*_ref_db`), or
    /// `None` if there are (still) no bins; then no jump.
    /// Auto-ref from the noise floor, excluding the passband being listened to.
    ///
    /// `pass_lo_hz`/`pass_hi_hz` are offsets from `listen_freq_hz`, so a caller
    /// passes what it actually excludes: a VRX its fixed +/-3 kHz window, an RX
    /// its own filter edges. Before this was shared, RX1, RX2 and both VRX
    /// channels each carried their own copy of this loop - the same arithmetic
    /// four times, differing only in which band it skipped.
    ///
    /// The level it returns holds still until the derivation is
    /// `AUTO_REF_STEP_DB` away from it, and after a restart (band change,
    /// "auto" switched on) the first value comes through at once.
    pub(crate) fn update_auto_ref(
        &mut self,
        enabled: bool,
        listen_freq_hz: u64,
        pass_lo_hz: i32,
        pass_hi_hz: i32,
        range_db: f32,
    ) -> Option<f32> {
        if !enabled {
            return None;
        }
        // Each channel restarts the fast phase on its own band change (build
        // 238). Until then only RX1 did, from `sync_state.rs`, and RX2 and the
        // VRX channels crept to the new floor at the slow rate until "auto" was
        // switched off and on.
        let band = super::helpers::freq_to_band(listen_freq_hz);
        if band != self.auto_ref_band {
            self.auto_ref_band = band;
            self.reset_auto_ref();
        }
        if self.bins.is_empty() || self.span_hz == 0 {
            self.auto_ref_state = AutoRefState::NoData;
            return None;
        }
        let nbins = self.bins.len();
        let hz_per_bin = self.span_hz as f64 / nbins as f64;
        let start_hz = self.center_hz as f64 - self.span_hz as f64 / 2.0;
        let pass_lo = listen_freq_hz as f64 + pass_lo_hz as f64;
        let pass_hi = listen_freq_hz as f64 + pass_hi_hz as f64;
        let lo_bin = ((pass_lo - start_hz) / hz_per_bin) as i32;
        let hi_bin = ((pass_hi - start_hz) / hz_per_bin) as i32;
        let mut sum_db = 0.0f64;
        let mut count = 0u32;
        for (i, &val) in self.bins.iter().enumerate() {
            let idx = i as i32;
            if idx >= lo_bin && idx <= hi_bin {
                continue;
            }
            sum_db += bin_db(val);
            count += 1;
        }
        if count == 0 {
            self.auto_ref_state = AutoRefState::NoData;
            return None;
        }
        let avg_db = sum_db / count as f64;
        let target = avg_db as f32 + range_db - 2.0;
        if !self.auto_ref_initialized {
            self.auto_ref_value = target;
            self.auto_ref_initialized = true;
        } else {
            let alpha = if self.auto_ref_frames < 45 { 0.10 } else { 0.002 };
            self.auto_ref_value = alpha * target + (1.0 - alpha) * self.auto_ref_value;
        }
        self.auto_ref_frames += 1;
        self.auto_ref_state = if self.auto_ref_frames < 45 {
            AutoRefState::Converging
        } else {
            AutoRefState::Settled
        };
        let shown = match self.auto_ref_shown {
            Some(shown) if (self.auto_ref_value - shown).abs() < AUTO_REF_STEP_DB => shown,
            _ => self.auto_ref_value,
        };
        self.auto_ref_shown = Some(shown);
        Some(shown)
    }

    /// Observability: compact per-channel state for a log line.
    pub(crate) fn debug_line(&self, audio_on: bool, spectrum_on: bool) -> String {
        format!(
            "ch {}: audio={} spectrum={} bins={} seq={} center={} span={} smeter={:.0}dBm/{:?}",
            self.channel.short(),
            if audio_on { "on" } else { "off" },
            if spectrum_on { "on" } else { "off" },
            self.bins.len(),
            self.sequence,
            self.center_hz,
            self.span_hz,
            self.smeter_dbm,
            self.smeter_state,
        )
    }
}

#[cfg(test)]
mod boundary_guard {
    use super::{AutoRefState, ChannelId, ChannelSpectrum, SpectrumSnapshot};

    // CI boundary: the channel-spectrum logic
    // may NEVER read the flat RX fields of another channel. This test fails the
    // build as soon as such a reference creeps into this file; the type system enforces
    /// Build a channel with a flat noise floor plus one loud bin inside the
    /// passband, so auto-ref has something to exclude.
    fn seeded(channel: ChannelId, center_hz: u32, span_hz: u32) -> ChannelSpectrum {
        let mut cs = ChannelSpectrum::new(channel);
        // A sloping floor, not a flat one: excluding a wider band only changes the
        // average if the excluded part differs from the rest.
        let mut bins: Vec<u16> = (0..512u16).map(|i| 10_000 + i * 40).collect();
        bins[256] = 60_000; // strong signal at centre - must be excluded
        cs.ingest(SpectrumSnapshot {
            channel,
            bins,
            center_hz,
            span_hz,
            sequence: 1,
        });
        cs
    }

    #[test]
    fn every_channel_derives_auto_ref_the_same_way() {
        // Once RX1, RX2, VRX1 and VRX2 each carried their own copy of
        // this loop - the same arithmetic four times, differing only in which
        // band it skipped. Identical input on any two channels must therefore
        // give an identical result; if it does not, the copies drifted again.
        let center = 14_200_000u32;
        let span = 192_000u32;
        let mut a = seeded(ChannelId::Rx1, center, span);
        let mut b = seeded(ChannelId::Vrx1, center, span);
        let ra = a.update_auto_ref(true, center as u64, -3_000, 3_000, 60.0);
        let rb = b.update_auto_ref(true, center as u64, -3_000, 3_000, 60.0);
        assert_eq!(ra, rb, "the same input must derive the same ref on any channel");
        assert!(ra.is_some(), "a seeded channel must produce a ref");
    }

    /// Every channel settles fast after its own band change, and slowly within
    /// a band (build 238). The band change is the only restart besides "auto"
    /// switched on: `sync_state.rs` no longer restarts RX1 by itself.
    #[test]
    fn every_channel_settles_fast_after_its_own_band_change() {
        let settle = |cs: &mut ChannelSpectrum, freq: u64| {
            for _ in 0..50 {
                cs.update_auto_ref(true, freq, -3_000, 3_000, 60.0);
            }
            cs.auto_ref_state()
        };
        for ch in [ChannelId::Rx1, ChannelId::Rx2, ChannelId::Vrx1, ChannelId::Vrx2] {
            let mut cs = seeded(ch, 14_200_000, 192_000);
            assert_eq!(settle(&mut cs, 14_200_000), AutoRefState::Settled, "{ch:?}");
            cs.update_auto_ref(true, 14_250_000, -3_000, 3_000, 60.0);
            assert_eq!(cs.auto_ref_state(), AutoRefState::Settled, "{ch:?}: the same band stays slow");
            // Twice: to another band and back.
            for freq in [7_100_000u64, 14_200_000] {
                cs.update_auto_ref(true, freq, -3_000, 3_000, 60.0);
                assert_eq!(cs.auto_ref_state(), AutoRefState::Converging, "{ch:?}: a new band at {freq}");
                assert_eq!(settle(&mut cs, freq), AutoRefState::Settled, "{ch:?}");
            }
        }
        let sync = include_str!("sync_state.rs");
        assert_eq!(sync.matches("reset_auto_ref()").count(), 0, "one place restarts on a band change");
    }

    /// The level handed on holds still while the derivation creeps, follows
    /// once the derivation is a step away, and comes through at once after a
    /// restart (build 23 of 2.13.3-dev). Each channel alike.
    #[test]
    fn the_auto_ref_moves_in_steps_of_at_least_one_db() {
        use super::AUTO_REF_STEP_DB;
        assert_eq!(AUTO_REF_STEP_DB, 1.0, "the step the owner chose");
        let center = 14_200_000u32;
        for ch in [ChannelId::Rx1, ChannelId::Rx2, ChannelId::Vrx1, ChannelId::Vrx2] {
            let mut cs = seeded(ch, center, 192_000);
            let first = cs.update_auto_ref(true, center as u64, -3_000, 3_000, 60.0).unwrap();
            assert_eq!(first, cs.auto_ref_value, "{ch:?}: the first value comes through at once");
            // The floor rises, then falls back: the derivation creeps after it
            // on every frame, and the screen follows in steps, both ways.
            let mut shown = first;
            for (sequence, offset, rising) in [(2u16, 9_000i32, true), (3, 0, false)] {
                let bins: Vec<u16> = (0..512u16).map(|i| ((10_000 + i as i32 * 40) + offset).clamp(0, 65_535) as u16).collect();
                cs.ingest(SpectrumSnapshot { channel: ch, bins, center_hz: center, span_hz: 192_000, sequence });
                let start = shown;
                let (mut crept, mut followed) = (0, 0);
                for frame in 0..3_000 {
                    let before = cs.auto_ref_value;
                    let now = cs.update_auto_ref(true, center as u64, -3_000, 3_000, 60.0).unwrap();
                    if cs.auto_ref_value != before {
                        crept += 1;
                    }
                    assert!((now - cs.auto_ref_value).abs() < AUTO_REF_STEP_DB, "{ch:?} frame {frame}: within a step");
                    if now != shown {
                        assert!((now - shown).abs() >= AUTO_REF_STEP_DB, "{ch:?} frame {frame}: {shown} to {now}");
                        followed += 1;
                        shown = now;
                    }
                }
                assert!(crept > 1_000, "{ch:?}: the derivation crept {crept} times");
                assert!(followed >= 5 && followed < 60, "{ch:?}: the screen followed {followed} times");
                assert_eq!(shown > start + 5.0, rising, "{ch:?}: {start} to {shown}, rising {rising}");
                assert_eq!(shown < start - 5.0, !rising, "{ch:?}: {start} to {shown}, rising {rising}");
            }
            // A pause (a transmission) while the screen lags the derivation:
            // nothing comes through, and afterwards the level held before it.
            let lagging: Vec<u16> = (0..512u16).map(|i| (10_000 + i * 40).saturating_add(600)).collect();
            cs.ingest(SpectrumSnapshot { channel: ch, bins: lagging, center_hz: center, span_hz: 192_000, sequence: 4 });
            let mut ticks = 0;
            while (cs.update_auto_ref(true, center as u64, -3_000, 3_000, 60.0).unwrap() - cs.auto_ref_value).abs() < 0.3 {
                ticks += 1;
                assert!(ticks < 10_000, "{ch:?}: the screen never lagged");
            }
            let before_pause = cs.update_auto_ref(true, center as u64, -3_000, 3_000, 60.0).unwrap();
            assert!((before_pause - cs.auto_ref_value).abs() >= 0.3, "{ch:?}: the screen lags");
            for _ in 0..20 {
                assert_eq!(cs.update_auto_ref(false, center as u64, -3_000, 3_000, 60.0), None, "{ch:?}: paused");
            }
            assert_eq!(cs.update_auto_ref(true, center as u64, -3_000, 3_000, 60.0), Some(before_pause), "{ch:?}: the level from before the pause");
            // Second pass, through a restart: to another band, where the first
            // value comes through at once, and back.
            for freq in [7_100_000u64, center as u64] {
                let restarted = cs.update_auto_ref(true, freq, -3_000, 3_000, 60.0).unwrap();
                assert_eq!(restarted, cs.auto_ref_value, "{ch:?}: at once after the band change to {freq}");
            }
        }
    }

    #[test]
    fn the_excluded_passband_comes_from_the_caller() {
        // RX excludes its filter edges, VRX a fixed +/-3 kHz. That difference is
        // real and must stay expressible - it is why the band is a parameter
        // rather than a constant inside the shared code.
        let center = 14_200_000u32;
        let span = 192_000u32;
        let mut narrow = seeded(ChannelId::Rx1, center, span);
        let mut wide = seeded(ChannelId::Rx1, center, span);
        let n = narrow.update_auto_ref(true, center as u64, -200, 200, 60.0).unwrap();
        let w = wide.update_auto_ref(true, center as u64, -90_000, 90_000, 60.0).unwrap();
        assert!(
            n != w,
            "excluding a wider band must change the derived ref ({n} vs {w});              if these are equal the passband parameter is being ignored"
        );
    }

    // the scope boundary, this test enforces that the boundary is not bypassed via the text.
    // The needles are assembled from pieces so the test does not match itself.
    /// The backdrop is another channel's data on purpose - the DDC row this
    /// channel lives in. It may reach the waterfall and nothing else: the moment
    /// it leaks into `bins`, the s-meter would read the whole band instead of
    /// this channel, which is exactly the boundary this module exists to hold.
    #[test]
    fn the_backdrop_never_reaches_the_channel_measurements() {
        let center = 14_200_000u32;
        let span = 12_000u32;
        let mut with_backdrop = seeded(ChannelId::Vrx1, center, span);
        let mut without = seeded(ChannelId::Vrx1, center, span);
        // A backdrop far louder than anything in the channel itself.
        let loud: Vec<u16> = vec![65_535; 1024];
        with_backdrop.set_backdrop(&loud, center, 192_000);
        with_backdrop.ingest(SpectrumSnapshot {
            channel: ChannelId::Vrx1,
            bins: (0..512u16).map(|i| 10_000 + i * 40).collect(),
            center_hz: center,
            span_hz: span,
            sequence: 2,
        });
        without.ingest(SpectrumSnapshot {
            channel: ChannelId::Vrx1,
            bins: (0..512u16).map(|i| 10_000 + i * 40).collect(),
            center_hz: center,
            span_hz: span,
            sequence: 2,
        });
        with_backdrop.update_smeter(true, center as u64, -3_000, 3_000, 0.0);
        without.update_smeter(true, center as u64, -3_000, 3_000, 0.0);
        assert_eq!(
            with_backdrop.smeter_dbm(), without.smeter_dbm(),
            "a backdrop must not move the s-meter"
        );
        assert_eq!(
            with_backdrop.update_auto_ref(true, center as u64, -3_000, 3_000, 60.0),
            without.update_auto_ref(true, center as u64, -3_000, 3_000, 60.0),
            "a backdrop must not move the auto-ref"
        );
        assert_eq!(
            with_backdrop.bins(), without.bins(),
            "a backdrop must never end up in the channel's own bins"
        );
    }

    /// A VRX channel's peak needle holds as every meter's does (`smeter_peak_hold`): it takes a
    /// stronger reading, holds over a weaker one, and lets go after `SMETER_PEAK_HOLD_S`. Twice
    /// on the same channel.
    #[test]
    fn a_vrx_peak_holds_as_the_desktop_s_meters_hold_theirs() {
        use std::time::{Duration, Instant};
        let center = 14_200_000u32;
        let span = 12_000u32;
        let mut cs = seeded(ChannelId::Vrx1, center, span);
        let feed = |cs: &mut ChannelSpectrum, level: u16, sequence: u16| {
            cs.ingest(SpectrumSnapshot { channel: ChannelId::Vrx1, bins: vec![level; 512], center_hz: center, span_hz: span, sequence });
            cs.update_smeter(true, center as u64, -3_000, 3_000, 0.0);
        };
        let mut sequence = 2;
        for pass in 0..2 {
            for _ in 0..40 {
                feed(&mut cs, 50_000, sequence);
                sequence += 1;
            }
            let strong = cs.smeter_dbm();
            assert_eq!(cs.smeter_peak(), strong, "pass {pass}: the peak takes a stronger reading");
            feed(&mut cs, 10_000, sequence);
            sequence += 1;
            assert!(cs.smeter_dbm() < strong, "pass {pass}: the reading falls");
            assert_eq!(cs.smeter_peak(), strong, "pass {pass}: the peak holds");
            cs.smeter_peak_time = Instant::now() - Duration::from_secs_f32(sdr_remote_logic::state::SMETER_PEAK_HOLD_S + 0.1);
            feed(&mut cs, 10_000, sequence);
            sequence += 1;
            assert_eq!(cs.smeter_peak(), cs.smeter_dbm(), "pass {pass}: let go after the hold");
            // A new session starts it over, below any reading and on a moment of its own.
            cs.smeter_peak_time = Instant::now() - Duration::from_secs(60);
            cs.new_session();
            assert_eq!(cs.smeter_peak(), super::SMETER_FLOOR_DBM, "pass {pass}: started over");
            assert!(cs.smeter_peak_time.elapsed() < Duration::from_secs(1), "pass {pass}: its moment is the new session's");
            feed(&mut cs, 10_000, sequence);
            sequence += 1;
            assert_eq!(cs.smeter_peak(), cs.smeter_dbm(), "pass {pass}: and the next reading is the peak");
        }
        assert_eq!(include_str!("channel_spectrum.rs").matches(&format!("{}127.0", "-")).count(), 1, "the floor written once");
    }

    #[test]
    fn no_cross_channel_rx_field_references() {
        let src = include_str!("channel_spectrum.rs");
        let forbidden = [
            concat!("full", "_spectrum"),
            concat!("rx2_full", "_spectrum"),
            concat!("spectrum", "_bins"),
        ];
        for needle in forbidden {
            assert!(
                !src.contains(needle),
                "channel_spectrum.rs holds a forbidden cross-channel RX reference: '{}'. \
                 Channel spectrum logic must derive ONLY from self.bins.",
                needle
            );
        }
    }
}
