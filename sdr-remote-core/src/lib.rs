// SPDX-License-Identifier: GPL-2.0-or-later

pub mod background_fetch;
pub mod band_plan;
pub mod cat_health;
pub mod thetis_power;
pub mod tuner_settings;
pub mod yaesu_rx_gain;
pub mod audio_channels;
#[cfg(feature = "audio-stream")]
pub mod audio_stream;
pub mod auth;
pub mod codec;
pub mod control_ack;
pub mod conf_layout;
pub mod dev_mode;
pub mod device_name;
pub mod diagnose;
pub mod filter_fit;
pub mod held_power;
pub mod ftx1_ex_chart;
pub mod jitter;
pub mod oslang;
pub mod path;
pub mod protocol;
pub mod radio_software;
pub mod resample;
pub mod rf2k_drive;
pub mod rx_only_notice;
pub mod s_meter;
#[doc(hidden)]
pub mod source_text;
pub mod spectrum_colour;
pub mod stream;
pub mod ultrabeam;

// For `dev_info!`, so a crate that uses the macro needs no `log` of its own.
#[doc(hidden)]
pub use log as __log;

/// ThetisLink version - shared by server and client
pub const VERSION: &str = "2.15.0";

/// Build number for dev builds - displayed alongside version for testing.
/// Set to None for release builds (only show version).
pub const BUILD: Option<u32> = None;

/// Version string with optional build number: "0.1.5" or "0.1.5 (build 1)"
pub fn version_string() -> String {
    match BUILD {
        Some(b) => format!("{} (build {})", VERSION, b),
        None => VERSION.to_string(),
    }
}

/// Column header of the Yaesu memory blob (tab-separated, one line per channel).
///
/// Single source of truth for a format with three readers: the server writes it,
/// the desktop client parses it, and the Android client parses it. All three
/// look columns up BY NAME - never by position - so adding a column here cannot
/// silently shift what another reader shows. Matches the .tab export of the
/// Yaesu programmer, which is why the names are what they are.
pub const YAESU_MEMORY_TAB_HEADER: &str = "Channel Number	Receive Frequency	Transmit Frequency	Offset Frequency	Offset Direction	Operating Mode	Tx Operating Mode	Name	Tone Mode	CTCSS	DCS	Narrow	Skip	Attenuator	Tuner	AGC	Noise Blanker	IPO	DNR	Step	Comment	";

/// Audio sample rate used over the network (Opus narrowband)
pub const NETWORK_SAMPLE_RATE: u32 = 8_000;

/// Audio sample rate for wideband Opus (16kHz)
pub const NETWORK_SAMPLE_RATE_WIDEBAND: u32 = 16_000;

/// Audio sample rate used by audio devices (cpal/WASAPI default)
pub const DEVICE_SAMPLE_RATE: u32 = 48_000;

/// Opus frame duration in milliseconds
pub const FRAME_DURATION_MS: u32 = 20;

/// Samples per Opus frame at network sample rate (8kHz * 20ms = 160)
pub const FRAME_SAMPLES: usize = (NETWORK_SAMPLE_RATE * FRAME_DURATION_MS / 1000) as usize;

/// Samples per Opus frame at wideband rate (16kHz * 20ms = 320)
pub const FRAME_SAMPLES_WIDEBAND: usize =
    (NETWORK_SAMPLE_RATE_WIDEBAND * FRAME_DURATION_MS / 1000) as usize;

/// Samples per frame at device sample rate (48kHz * 20ms = 960)
pub const DEVICE_FRAME_SAMPLES: usize = (DEVICE_SAMPLE_RATE * FRAME_DURATION_MS / 1000) as usize;

/// Copy a frame that came over QUIC into a receive
/// buffer, or say it does not fit: too large is dropped whole, never cut off
/// into a packet that parses as something else. One rule for the server and the
/// client.
pub fn take_frame(data: &[u8], buf: &mut [u8]) -> Option<usize> {
    if data.len() > buf.len() {
        log::debug!("a {} B tunnel frame does not fit the {} B receive buffer: dropped", data.len(), buf.len());
        return None;
    }
    buf[..data.len()].copy_from_slice(data);
    Some(data.len())
}

#[cfg(test)]
mod take_frame_tests {
    /// Fits: copied whole. Too large: dropped, never cut.
    #[test]
    fn a_frame_is_taken_whole_or_not_at_all() {
        let mut buf = [0u8; 8];
        assert_eq!(super::take_frame(&[1, 2, 3], &mut buf), Some(3));
        assert_eq!(&buf[..3], &[1, 2, 3]);
        assert_eq!(super::take_frame(&[0u8; 9], &mut buf), None, "too large: dropped, not cut");
        assert_eq!(super::take_frame(&[7u8; 8], &mut buf), Some(8), "exactly the buffer fits");
    }

    /// The server and the client both take their tunnel frames through this one
    /// rule (a text pin: their receive paths need a running transport).
    #[test]
    fn both_ends_use_it() {
        let server = include_str!("../../sdr-remote-server/src/tracked_socket.rs");
        let engine = include_str!("../../sdr-remote-logic/src/engine.rs");
        // Twice since build 256: the QUIC endpoint, and the trial's way in of a
        // development build (`trial.rs`) - the same helper, not a copy.
        assert_eq!(server.matches(concat!("take_", "frame(&data, buf)")).count(), 2, "the server");
        assert_eq!(engine.matches(concat!("sdr_remote_core::take_", "frame(&data, buf)")).count(), 1, "the client");
    }
}

/// Default server port
pub const DEFAULT_PORT: u16 = 4580;

/// Maximum UDP packet size (32768 spectrum bins + header + margin)
pub const MAX_PACKET_SIZE: usize = 33_000;

/// Number of spectrum bins sent per frame (legacy, used for wideband)
pub const SPECTRUM_BINS: usize = 1024;

/// Maximum spectrum bins per packet (server-side view extraction)
pub const MAX_SPECTRUM_SEND_BINS: usize = 32_768;

/// Default spectrum bins for new clients (backward compatible)
pub const DEFAULT_SPECTRUM_BINS: usize = 8192;

/// The largest FFT size the server runs, in K (a power of two). The server
/// clamps a requested size to it and a client offers nothing above it.
pub const MAX_FFT_SIZE_K: u16 = 512;

/// The top of the clients' squelch slider, 0..=SQL_LEVEL_MAX: TCI's `sql_level`
/// (-140..0 dB, Thetis and hpsdr-rs alike) moved up by this much. One number for
/// the server's conversion, both desktop sliders and the MIDI mapping; until
/// 2.14.2-dev build 5 the sliders and MIDI ran to 160, twenty steps that all
/// meant 0 dB.
pub const SQL_LEVEL_MAX: u16 = 140;

/// The range of the AGC gain in dB (TCI `agc_gain`; Thetis clamps a setting to
/// it). It travels on the wire as an i16 cast to u16, like the RIT offset. One
/// range for the server, the desktop sliders and MIDI; until build 5 the
/// sliders ran 0..120 and the server read the gain as unsigned, so a report
/// below 0 dB was dropped.
pub const AGC_GAIN_DB: std::ops::RangeInclusive<i16> = -20..=120;

/// The lowest AGC gain a client offers and sends: the bottom of `AGC_GAIN_DB`
/// for a server that says `Capabilities::SIGNED_AGC_GAIN`, 0 dB for any other
/// (it would read a negative gain as 120).
pub fn agc_gain_floor(server_signed_agc_gain: bool) -> i16 {
    if server_signed_agc_gain { *AGC_GAIN_DB.start() } else { 0 }
}

/// The AGC gain a client's controls span, in dB: from `agc_gain_floor` to the
/// top of `AGC_GAIN_DB`. The sliders and the MIDI knob all take it from here.
pub fn agc_gain_range(server_signed_agc_gain: bool) -> std::ops::RangeInclusive<f32> {
    agc_gain_floor(server_signed_agc_gain) as f32..=*AGC_GAIN_DB.end() as f32
}

#[cfg(test)]
mod agc_gain_floor_tests {
    /// Both positions: a server that reads signed dB gets the whole range, an
    /// older one nothing below 0.
    #[test]
    fn below_zero_only_for_a_server_that_reads_it() {
        assert_eq!(super::agc_gain_floor(true), -20);
        assert_eq!(super::agc_gain_floor(false), 0);
        assert_eq!(super::agc_gain_range(true), -20.0..=120.0);
        assert_eq!(super::agc_gain_range(false), 0.0..=120.0);
    }
}

/// Compute FFT size for a given DDC sample rate, targeting ~25 FPS with 87.5% overlap.
/// Returns a power-of-two FFT size (minimum 4096).
/// At 384 kHz: 128K bins -> ~23 FPS, ~3 Hz/bin.
pub fn ddc_fft_size(sample_rate_hz: u32) -> usize {
    // Hop size = fft_size / 8. For ~25 FPS: fft_size / 8 = sample_rate / 25
    // -> fft_size = sample_rate * 8 / 25.
    let target = (sample_rate_hz as usize) * 8 / 25;
    target.next_power_of_two().max(4096)
}

/// Hop size for overlap: 1/8 of FFT size (87.5% overlap).
pub fn ddc_hop_size(fft_size: usize) -> usize {
    fft_size / 8
}

/// Number of bins for full DDC waterfall rows (sent alongside extracted view)
pub const FULL_SPECTRUM_BINS: usize = 8192;

/// Default spectrum frame rate
pub const DEFAULT_SPECTRUM_FPS: u8 = 15;

// -- DDC spectrum dB<->u16 packing (wire contract, server pack <-> client unpack) --
//
// A packed bin value `v` encodes `dB = FLOOR + (v / MAX) * RANGE`. The server
// packs bins with these constants and every client MUST unpack with the same
// ones, or every bin mis-scales. These are the single source of truth; both
// sides reference them instead of copying the literals -150 / 120 / 65535.
// NOTE: the server's *wideband* FFT path deliberately uses a different scale
// (see `sdr-remote-server/src/spectrum.rs`) and is intentionally not unified.

/// dB value that packs to bin 0 (noise floor of the DDC pack scale).
pub const SPECTRUM_PACK_FLOOR_DB: f32 = -150.0;
/// dB span covered by the full u16 range.
pub const SPECTRUM_PACK_RANGE_DB: f32 = 120.0;
/// Full-scale packed bin value (u16::MAX as f32).
pub const SPECTRUM_PACK_MAX: f32 = 65535.0;

/// Pack a dB value into the u16 wire bin (inverse of [`unpack_spectrum_db`]).
pub fn pack_spectrum_db(db: f32) -> u16 {
    (((db - SPECTRUM_PACK_FLOOR_DB) / SPECTRUM_PACK_RANGE_DB) * SPECTRUM_PACK_MAX)
        .clamp(0.0, SPECTRUM_PACK_MAX) as u16
}

/// Recover the dB value from a packed u16 bin (inverse of [`pack_spectrum_db`]).
pub fn unpack_spectrum_db(v: u16) -> f32 {
    SPECTRUM_PACK_FLOOR_DB + (v as f32 / SPECTRUM_PACK_MAX) * SPECTRUM_PACK_RANGE_DB
}

// Shared DSP utilities

/// The top of the [`dbm_to_display`] scale (S9+60 dB).
pub const DISPLAY_MAX: u16 = 228;

/// S9 on the [`dbm_to_display`] scale: below it 2 units per dB from S0, above it the dB over S9.
pub const DISPLAY_S9: u16 = 108;

/// Client-side helper: map dBm to a 0-228 display unit for arc-position math.
/// 0-108 = S0..S9 (12 raw units per S-unit = 6 dB/S, IARU Region 1).
/// S0 = -127 dBm, S9 = -73 dBm (HF reference, 50 uV across 50 ohm).
/// 108-228 = S9+dB zone, 2 raw units per dB - uniform with S1..S9.
/// Not used on the wire any more; the server sends raw dBm x 10 in `SmeterPacket.level`.
pub fn dbm_to_display(dbm: f32) -> u16 {
    let s9 = DISPLAY_S9 as f32;
    if dbm <= -73.0 {
        ((dbm + 127.0) * 2.0).clamp(0.0, s9) as u16
    } else {
        (s9 + (dbm + 73.0) * 2.0).clamp(s9, DISPLAY_MAX as f32) as u16
    }
}

#[cfg(test)]
mod spectrum_pack_tests {
    use super::*;

    /// S9+60 dB is the top of the display scale, S9 its middle mark, and nothing goes past the top.
    #[test]
    fn the_display_scale_ends_at_its_top() {
        assert_eq!(dbm_to_display(-13.0), DISPLAY_MAX);
        assert_eq!(dbm_to_display(20.0), DISPLAY_MAX);
        assert_eq!(dbm_to_display(-73.0), DISPLAY_S9);
        assert_eq!(DISPLAY_S9, 108);
    }

    #[test]
    fn spectrum_db_pack_roundtrip() {
        // The pack scale is the client/server wire contract. Assert the
        // documented anchors and that pack-then-unpack is stable within one bin.
        assert_eq!(pack_spectrum_db(SPECTRUM_PACK_FLOOR_DB), 0);
        assert_eq!(pack_spectrum_db(SPECTRUM_PACK_FLOOR_DB + SPECTRUM_PACK_RANGE_DB), 65535);
        // -30 dB is the documented full-scale reference (-150 + 120).
        assert_eq!(pack_spectrum_db(-30.0), 65535);
        for &db in &[-150.0f32, -120.0, -93.0, -73.0, -50.0, -30.0] {
            let back = unpack_spectrum_db(pack_spectrum_db(db));
            assert!((back - db).abs() <= SPECTRUM_PACK_RANGE_DB / SPECTRUM_PACK_MAX + 0.01,
                "roundtrip drift at {db} dB: got {back}");
        }
    }
}
