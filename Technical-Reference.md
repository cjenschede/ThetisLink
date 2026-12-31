# ThetisLink v2.15.0: Technical Reference

## 1. Overview

ThetisLink is a system for remote operation of an SDR through Thetis or hpsdr-rs (every radio that works with one of them, reached over TCI and never addressed directly) and of up to two Yaesu transceivers (FT-991A / FTX-1) connected straight to the server, over a network connection. What a radio offers is what the SDR program offers for it: RX2 and diversity need a second receiver, and the spectrum width follows the sample rate that radio can deliver. It provides bidirectional real-time audio streaming, PTT control, DDC spectrum/waterfall display, full RX2/VFO-B support, diversity, Yaesu memory channel management and radio settings editor over one encrypted QUIC connection with Opus codec.

**Version:** v2.15.0 (shared version number in `sdr-remote-core::VERSION`)
**Development language:** Rust + Kotlin (Android UI)
**Target platform:** Windows 10/11 and Android 8+ (arm64); macOS (Intel/Apple Silicon) from source, experimental; Linux x86_64 and aarch64 (server and desktop client) as a package since v2.14.1, in development
**Design priority:** latency > bandwidth > features

### Thetis compatibility

ThetisLink requires **Thetis v2.10.3.15** or newer (the latest official release by Richard Samphire, MW0LGE / [ramdor/Thetis](https://github.com/ramdor/Thetis)). Older Thetis versions do not fully support the TCI WebSocket protocol: in particular IQ streaming and audio routing do not work correctly.

There is also a **PA3GHM ThetisLink fork** ([cjenschede/Thetis](https://github.com/cjenschede/Thetis/tree/thetislink-tl2), branch `thetislink-tl2`) with extensions specifically for ThetisLink. This fork adds:

- **Extended IQ spectrum**: up to **1536 kHz** IQ bandwidth via TCI (standard Thetis is limited to 384 kHz)
- **TCI `_ex` commands**: CTUN, VFO sync, step attenuator, FM deviation, diversity, DDC sample rate, AGC auto, VFO swap, all via TCI instead of CAT
- **Push notifications**: real-time state updates to TCI clients when Thetis state changes
- **Diversity auto-null**: Smart and Ultra algorithms running server-side in Thetis (DSP speed)
- **BroadcastDiversityPhase/Gain**: real-time circle plot updates during auto-null sweep

All extensions are behind the **"ThetisLink extensions"** checkbox in Setup → Network → IQ Stream. With this option unchecked, the stock TCI extension behaviour of v2.10.3.15 is preserved, apart from a few fixes of defects in standard Thetis that always apply (TL2-4, TL2-6, TL2-7, TL2-17, TL2-18) (the fork still carries its own build tag, release notes and About metadata). The current ThetisLink fork build tag is **TL2-18**.

**hpsdr-rs** works stably with ThetisLink from version **0.19.0**. Not everything ThetisLink does with Thetis is there
with hpsdr-rs: what hpsdr-rs does not take is greyed and sends nothing.

The default IQ sample rate is 384 kHz. With ThetisLink extensions the user can choose from: 48, 96, 192, 384, 768 or **1536 kHz**, selectable per receiver via the DDC sample rate dropdown in the client.

**Repos:**
- ThetisLink: [cjenschede/ThetisLink](https://github.com/cjenschede/ThetisLink) (public release repo, tag `v2.15.0`)
- Thetis fork: [cjenschede/Thetis](https://github.com/cjenschede/Thetis) (branch `thetislink-tl2`)
- Original Thetis: [ramdor/Thetis](https://github.com/ramdor/Thetis)

### v2.15.0 highlights

**Control panels.** The MasterHub, the Streonor S6 Mini and the Stream Dock N4 Pro over USB HID, in the desktop client
and in the app (USB OTG), from one crate, `sdr-remote-surface`: the 274 radio functions MIDI uses too, the panel file
`thetislink-surfaces.conf` (layers, groups, carousels, screens) and what the screens show. **Port B to a Yaesu** (`amplitec_b_radio`), with the
Yaesu's own tune of its StockCorner (`amplitec_tune_watts`); where the Tune key goes travels as flags in the equipment
status. **Two new controls**, `Rx2StateEnable` (0xA2) and `TunePower` (0xA3, only to a client with capability bit 8);
no new packet type. **Linux**: SIGTERM, SIGINT and SIGHUP close the server's window as its close button does (a server with its window). A program of 2.15.0 talks
to one of 2.14.3, 2.14.2, 2.14.1, 2.14.0, 2.13.1 and 2.13.2.

### v2.14.3 highlights

**Power with hpsdr-rs.** `start;`/`stop;` also go to hpsdr-rs (newer than 0.16.0); shutting down is a control of
its own, Shutdown, sent only to radio software that takes it. On the desktop a held button counts only on its clickable part. **The
server's report in parts**: `ServerReportPart`, each part on a QUIC stream of its own, paced, one report at a time per server; the
packet format is that of 2.14.2. **The relay**: limits before a hello (256 KiB per WebSocket message, 64 connections
waiting, a clock on the handshake), a station name with a control character refused; a station registry that does not
open stops the relay; a client without an install id is refused in registry mode; the dashboard names what it cannot read.
**The chat** at most 32 connections at once. Relay and chat with a `Cargo.lock` of their own and SQLite 3.54.1
(`rusqlite` 0.41.1). A program of 2.14.3 talks to one of 2.14.2, 2.14.1, 2.14.0, 2.13.1 and 2.13.2.

### v2.14.2 highlights

**hpsdr-rs as the TCI source.** The server recognises hpsdr-rs by its `app_ex` line, puts RX2's frequency on its extra
receiver (`vfo:1,0`), fills the TX ring 130 ms before the first answer of an over, and answers a TX audio request only
while a ThetisLink client holds the PTT; the heartbeat flags `RADIO_IS_HPSDR_RS` and `RADIO_NAMED_HPSDR_RS` let the
clients name the software and grey what it does not take. **Live buffers**: `BufferView` (0x3B) and `RxBufferView`
(0x3C), only to a client that asks (capability bits 6 and 7). **Tuners from a client**: the live state in the tuner
packet, setting with `CMD_TUNE_SET`. **Receive gain per Yaesu on the server** (`yaesu_rx_gain_db`, bit 3 of byte 10 of
`YaesuPresence`). **Finding COM ports again** on Windows (`port_ids`). **Chat**: an unread count per station on the chat
service (`read_marks`, `POST /chat/read`); a report says what it holds of the other side. A 2.14.2 program talks to one
of 2.14.1, 2.14.0, 2.13.1 and 2.13.2.

### v2.14.1 highlights

**Linux packages.** `tools/build-linux.sh` builds the server and the desktop client for x86_64 (on Ubuntu 22.04) and
aarch64 (on a Raspberry Pi, in a container of the same image), and packs them with the licence texts and a README into
`ThetisLink-<version>-linux-<arch>.tar.gz`, the same bytes on every machine. A release compares each package with a
GitHub Actions build of the same commit and with a build of the public tree. glibc 2.35 or newer; no OpenSSL (https
through rustls) and no GTK or WebKitGTK (the embedded web view is Windows only). An SPE session sets DTR low after RTS
low, because Linux raises DTR when it opens a port. Nothing changed on the wire; a 2.14.1 program talks to a 2.14.0,
2.13.1 or 2.13.2 one.

### v2.14.0 highlights

**A TUNE that goes off with its client.** A TUNE a client started goes off when that client leaves or loses its link;
a TUNE counts as ours only once it was handed to Thetis. The TUNE button on desktop and phone is one state machine
(`sdr_remote_logic::tune_button`) and shows what Thetis does; a PA put in standby for the tune comes back only after an
end the server confirmed. On a receive-only Amplitec position the TCI send refuses every command that keys the
transmitter, whichever path sent it.

**The volume on Thetis's own scale.** The percent is Thetis's setting (a linear gain), sent as `20*log10` of it with a quarter step added, 0 % is
-60 dB (`volume_to_db`/`volume_from_db` in the server). 0 % is a real value on both screens. The volume of Thetis's sub
receiver (`rx_volume:<r>,1`) no longer counts as RX1's.

**Sound and spectrum.** A sound card opens in its own sample format (`audio_stream`); a Yaesu switched on after the
server follows the rate its card opened at. The spectrum's calibration against the S-meter learns from an empty
passband only. **Linux:** the server and the desktop client build and run on Linux, from source only and in
development; the server works there together with hpsdr-rs as the TCI source. Nothing changed on the wire; a 2.14.0 program talks to a 2.13.1 or 2.13.2 one.

### v2.13.2 highlights

**The transmit spectrum of a Yaesu** (`sdr_remote_logic::tx_tap`, `ui/tx_spectrum.rs` in the
desktop client). The engine copies each Yaesu transmit frame where the level meter reads it, right
before the Opus encoder, at 16 kHz, only while a spectrum is drawn, and with `try_lock` so the
transmit path never waits. The screen runs the FFT (2048 points): live, and the Welch average and
peak of the last over, kept in one-second blocks up to 5 minutes.

**The tuner on an MCP2221A** presses for at least `min_press_ms` (400 ms), reads where the yellow wire
settles after the tune, and reports Timeout at or above `tuned_below_v` (4.5 V); it does not press when
the wire is already low. **Serial devices** (`serial_link`): the UltraBeam and the SPE Expert reopen
their port after a lost port and find a device switched on after the server, as the Amplitec did. No
change on the wire; a 2.13.2 program talks to a 2.13.1 one.

### v2.13.1 highlights

**A direct connection outlives the relay.** When the relay session ends while the
client has a confirmed direct path (L+R, D+R), the client keeps its socket and that
path, sends only over it, and makes no new offers. It lets the socket go once the
direct path has been silent for `DIRECT_SILENCE`, and takes a new socket when the
relay hands out a session again. Two connection kinds, `DirectRelayGone` and
`LocalRelayGone`, carry this state to the three screens: the same letters, the R in
red. No change on the wire; a 2.13.1 program talks to a 2.13.0 one.

**The Windows programs carry their own C runtime** (`+crt-static`); both build paths
check the finished exe for a dependency on the Visual C++ runtime. The Yaesu transmit
lead is 120 ms. The server takes a named mutex (one server per PC) before it opens its log, and
signs in at the relay only after its socket is bound. It moves its previous log aside
as `thetislink-server.previous.log`, and a problem report carries that file too,
cleaned the same way and limited to half the tail of the current one.

**The transmit chain.** The TX gain (Thetis and both Yaesu radios) is the first step
of the chain, in dB from -24 to +30 with off at the bottom, on one scale in the core
that the desktop and the phone both use; a limiter at -1 dB is the last step before
the Opus encoder. A stored gain keeps its meaning, so a profile with the compressor
and AGC off sounds as before; a stored Thetis gain below 0.063 starts at -24 dB. The
Yaesu EQ runs at the microphone's capture rate. A desktop Yaesu EQ profile holds the
five bands on its first line (the form earlier versions read), the twenty
parametric channels and the Advanced checkbox on a second, and the chain (compressor,
attack, release, AGC) on a third; a phone preset holds its five bands followed by the
chain. A reopen of the audio during a press opens the capture gate and sets the
playback mute again.

**Yaesu receive levels.** The receive correction per radio model (`yaesu_rx_correction`
in the client's engine) has two tables: factory (FT-991A +10 dB, FTX-1 +24.5 dB) and
tuned (+6.0 dB, +2.0 dB), for radios set by the installation guide so their USB CODEC
runs near -10 dBFS. The server's setting `yaesu_rx_levels_tuned` chooses, carried as bit
2 of byte 10 of `YaesuPresence`; an older server reads as factory, an older client
ignores the bit. Both then use the factory table, which plays tuned radios far too
loud (an FTX-1 by about 22 dB); the installation guide therefore asks for the
server and every client on 2.13.1 first. Between 2.13.1 programs: until a session's first presence
packet the client uses the tuned (small) table, at worst a moment too quiet, never
too loud. A Yaesu recording now
gets the same correction as the speaker and the meter.

**The spectrum.** RX1, RX2, VRX1 and VRX2 draw one panel (`spectrum_view_rows` and
`spectrum_panel_view`, from one `SpectrumPanel` description), with a Fill field (0-100)
shared by all panels and kept in the client settings. The pan goes to the server in
steps of 1/65534 (`SpectrumPanFine`, `Rx2SpectrumPanFine`) and the VRX width in steps of
25 Hz (`VrxSpectrumSpanFine`, `VrxSpectrumSpanFine2`), only to a server that sets
`Capabilities::FINE_SPECTRUM_VIEW`; for an older server the engine holds them back and
sends the coarse controls only. The VRX has its own AGC (`vrx-rs`, `agc.rs`) that follows
the AGC mode and AGC-T of its receiver: a hold and a recovery per mode, and a gain that
stops at AGC-T. The FFT size is one per receiver and goes only from a client with that
spectrum open, or once per open of a VRX cut from it; the row and the server stop at
`MAX_FFT_SIZE_K` (512K). VFO sync is no longer replayed after a new session.

### v2.13.0 highlights

**One encrypted connection, direct or through the relay.** Plain UDP and the classic
relay tunnel are gone. Desktop, phone and server talk over one QUIC connection
(quinn, TLS 1.3) on UDP: directly on port 4580, or through the relay on UDP 443, where
a route layer under quinn puts each packet in a TLU1 header and the relay passes it
on unread. A packet that fits one datagram goes as a datagram, the rest on a short
stream. The password proof is bound to the TLS session (`Binding`), and since this
version the server proves that it knows the password too; a server without a proof
is refused (chapter 27). Wire `VERSION` stays 3, but a v2.12 program no longer gets a
connection: it drops a QUIC packet, and the other way round. Through the relay the new
side says so ("runs an older version"); otherwise nobody does.

**The connection finds the shortest way by itself.** After the password, client and
server punch a hole through the relay (`PunchOffer` 0x38, `PunchReady` 0x39), and the
same QUIC connection carries on directly (D+R); behind the same router, over the own
network (L+R). On a network that lets no UDP through it travels over the relay's wss
line (TCP 443) as R (TCP). The way has one name in every program
(`sdr_remote_core::path::PathKind`). On the server, direct connections can be switched
off (`allow_direct`), only with a relay set up.

**A Yaesu transmits the way Thetis does.** One transmit path for three transmitters:
an arriving transmit packet goes through one decision (`tx_intake`), every transmitter
has a jitter buffer with the same rules, the PTT is the flag on the audio packets, and
a Yaesu starts every transmission with 80 ms of lead in its sound card. After a
silence inside one press a transmit buffer is emptied, so old speech never keys a
transmitter.

### v2.12.0 highlights

**A real paddle, and it keys the radio itself.** The desktop client reads a paddle
straight off an MCP2221A (GP0/GP1 the paddle contacts, GP2 a straight key; no
internal pull-ups, so the resistor is required). The keyer runs on the reader
thread, the sidetone sounds locally and at once, and the edges travel **with their
durations** to the server, which plays them out at exact moments rather than
passing them on as they arrive. The target is per run: Thetis over TCI (`keyer:`),
or a Yaesu over the **RTS line of its second COM port**, the same USB cable, no
wire to the KEY jack. The server finds that sibling port itself (VID/PID/serial)
and sets the PC KEYING menu to RTS: `060` on the FT-991A, address `020114` on the
FTX-1, chosen per **model** and not per slot. What was there is remembered and put
back at exit, and only if something was actually written. Wire `VERSION` is
unchanged; the `loading` byte in the radio status is additive (an older server
sends zero = not loading).

**Loading and transmitting exclude each other, but only transmitting is refused.**
On connect the server reads memory channels and tones; during such a long read a
PTT-**off** could be left queued behind it. That radio's button reads LOADING and
the server refuses to key it. The FTX-1's menu scan deliberately does not count
towards this: those 405 values are read in the gaps between the polls, one address
per step, with a budget of 150 ms per batch.

**The loss meter measures the link.** A window per stream, pooled rather than
maximised, a stream the server stopped reported separately instead of counted as
loss, and duplicate packets no longer counted as arrivals.

### v2.11.0 highlights

**One microphone can reach more than one transmitter, and a cable that comes loose no
longer leaves a carrier behind.** Compatible with v2.10.x: wire `VERSION` is unchanged and
`PttDenied` keeps its four bytes. Two spare bits in the flags byte now carry **which**
transmitter a refusal is about (0 = not stated, 1 = Thetis, 2 = radio 1, 3 = radio 2); zero is
what any older server sends, and the client then falls back on its old assumption that a
refusal covers everything it is asking for. Ownership of a transmitter has become **per
transmitter**, so the busy marker and a refusal touch that one only. The operator's PTT intent
runs through one shared rule (`ptt_intent`) on both platforms, with named exits, instead of
each control having an idea of its own. New on the server side: if a radio loses its serial
port while ThetisLink had it keyed, the transmitter is released anyway when the port is
reopened, and if the port stays away past the radio's own TX time-out the server may take it
that transmission has ended, without anything to send. Both report that to the client through
the same `auto_release` counter. With the radio's time-out set to zero that second route does
not exist: that is not an assumption but the absence of a brake.

### v2.10.0 highlights

**A first start on the server claims nothing, and two radios of the same type stay apart.**
Compatible with v2.9.x: wire `VERSION` is unchanged and there are no new control ids. While
there is no `thetislink-server.conf`, the server starts bare: every device, the second receiver
and every open-window-at-startup tick off; the language then comes from the Windows display
language (NL/DE/FR, English otherwise) and only then. Three settings that were **shared** are
now **per slot** (`yaesu_/yaesu2_ssb_switch_on_ptt`, `_memory_write_ack`, `_audio_channel`);
the old shared keys (including `ftx1_memory_write_ack` and `yaesu2_audio_channel`, which was
the shared one despite its name) seed both slots on read. A radio's model is **asked of the
port** when the COM port is picked rather than derived from the slot number; that decides the
EX menu dialect, the capture channel and which controls are shown. The ack flags gain
`NO_DX_CLUSTER` (inverted, so an older server keeps behaving as before), on which the client
drops its spot subscription. Going back to v2.9.1 is **not** symmetric: it does not know the
per-slot keys.

### v2.9.1 highlights

**A gap is the codec again, and switching audio off is silent.** Wire protocol unchanged from
v2.9.0. The noise generator that came along in v2.9.0 is removed; what fills a gap is the
codec's own concealment. A stream that is switched off resets its decoder (on all six channels
and on a reconnect) so a later gap is not filled from a previous session. Audio from a radio
counts as a sign of life in the connection check, which had been costing a station without
Thetis audio its connection. 60m is in both band tables.

### v2.9.0 highlights

**Concealment on every channel, recovery after a network change, and chat + problem reporting
on a relay.** Wire `VERSION` unchanged, with two new packet types for fetching the server log
(`0x35`, `0x36`); an older peer that knows neither never asks and never answers. Concealment
and error correction had until then always run through the narrowband decoder, wideband audio
or not, and only on the first channel; from here every stream decodes in its own format. A
phone that changes between WiFi and mobile data gets its audio back by itself. The chat is a
separate container beside the relay, with a report button that attaches the log: cleaned, and
shown to you before it goes. The Android APK is no longer debuggable; the app keeps its own
log file instead.

### v2.8.0 highlights

**The radio's data is there the moment you connect, one arranger for both applications, and
three Android faults that shipped in v2.7.0.** Backwards-compatible with v2.7.x: wire
`VERSION` stays 3 and there are **no new control ids**; what changed is the *value* on two
existing ones (`0` = read the radio now, `1` = the server's copy will do), chosen so old and
new peers keep working in both directions. Memory channels, tones and EX settings are read
**once when the radio connects** and kept by the server, so a client is served from that copy
instead of making the radio walk its channels again: that walk took about a second on the
FT-991A and several on the FTX-1's 405 EX values, during which no other CAT command could get
through. State reaches clients through **one push mechanism**: a fresh subscriber gets the
current value once, after that only changes, with a slow full resend as a safety net because a
push is not guaranteed to arrive. The **window arranger is now one implementation** shared by
the desktop client and the server GUI instead of two copies that had drifted apart; the server
GUI gains the UI scale, the 18×18 grid and five **arrangement memories** it lacked. On
**Android**, three faults that were in the released v2.7.0 APK: a Yaesu stayed silent when it
was switched on (the master volume mutes Thetis, and since v2.7.0 the master also covers the
Yaesu), the memory list disappeared behind the EX menu (both travelled through one field), and
the FTX-1's EX settings showed bare numbers instead of names. Also fixed: the tones no longer
vanish from the memory list on every read, and the FT-991A memory read no longer comes up one
channel short.

### v2.7.0 highlights

**VRX audio reliability, CTCSS/DCS from the client, rebuilt audio-level meters, and a full-band spectrum row shared between an RX and the VRX on the same DDC.** Backwards-compatible with v2.6.x: wire `VERSION` stays 3; the additions are three client→server-only `ControlId` values (`YaesuCatMonitor 0x96` reserved/no-op, `YaesuReadMemoryTones 0x97`, `FullSpectrumEnabled 0x98`, see [Protocol additions (v2.7.0)](#control-ids)). **VRX audio now starts reliably and stays clean after retuning**: three independent causes sat under one symptom; a stale DDC centre after a missed push, a relay duplicate-filter that ignored the channel id so VRX1 and VRX2 ate each other's frames, and a restarted stream taken for its own duplicate (the wait before audio appeared equalled the length of the previous listening session). A VRX also **stays inside the DDC band** and the spectrum draws the edge honestly instead of silently rescaling. **CTCSS and DCS can be read and written per memory channel on the FT-991A** (all 104 DCS codes; *Read tones* walks the channels that have a tone mode, pausing and resuming a running scan, and returns to the channel the radio was on): the FTX-1 can read but not write, because no safe CAT route exists there. The **audio-level bars measure the link rather than the volume slider** (taken before the volume), fall back to zero within about half a second once a stream stops, and the **Yaesu receive path is calibrated per radio model** for both the meter and the playback gain (the FT-991A used to run ~16 dB hot). The **full-DDC spectrum row is shared** by the RX window and the VRX riding the same DDC: one row per client per chain, with a checkbox to switch it off (roughly halving spectrum bandwidth). Fixes: a MIDI wheel no longer runs a Yaesu away (frequency commands are coalesced, as the Thetis VFO already did), VRX tuning stays on the step grid including at the band edge, and the relay no longer reads a dead UDP path as recovered. Stock Thetis v2.10.3.15 suffices; no fork change required. From this release `Cargo.lock` is tracked and the release builds run with `--locked`, so the published binaries, the SBOM and the third-party licence report all describe the same dependency set.

### v2.6.0 highlights

**UI / server-side only: no wire-protocol change (VERSION stays 3, backwards-compatible with v2.5.x).** The window-arranger was rebuilt as a **matrix placer** (grid-picker up to 12×12, cell painting with spanning, rectangle drag-select) and is now **also built into the server GUI** to arrange the server's own device windows (multi-monitor via the ported `window_placement`). The **server GUI is now multilingual** (rust-i18n, EN/NL/DE/FR, language picker in Settings; the Settings screen and device pop-outs are translated). The **analog S-meter** was reworked to a constant, uniformly-scaling shape (fixed aspect ratio, top-60% arc zone, tight around the scale, larger RX/VRX). Fixes: the **991A memory read aborts on a non-responding (standby) radio** so a power-on click is no longer blocked ~30–40 s, 991A/FTX-1 memory reads reliably and auto-loads, collapsible-section states persist, and RX1 "Auto ref" sticks across a TX-spectrum override. Android: APK rebuild (peak-hold tick on the audio-level bars).

### v2.5.0 highlights

**Independent per-channel audio + spectrum, separate VRX windows with a per-monitor window-arranger, click-to-toggle S-meter, Yaesu on the main screen with power/standby + per-band TX power, a single-receiver setting, and a high-SWR alarm.** Backwards-compatible with v2.4.x: wire `VERSION` stays 3; the additions are two trailing `YaesuState` fields (`hi_swr`, `tx_power_max`, ignored by older clients), five new per-client-gated `ControlId` values (`Rx1Enable 0x91`, `YaesuStateEnable`/`Yaesu2StateEnable 0x92/0x93`, `YaesuPowerOnOff`/`Yaesu2PowerOnOff 0x94/0x95`) and a `SINGLE_RECEIVER` heartbeat flag (see [Protocol additions (v2.5.0)](#protocol-additions-v250)). Every channel (RX1/RX2/VRX1/VRX2/Yaesu 1-2) is now its own audio + spectrum subscription (opening a window turns its data on, closing turns it off) so a VRX is a fully standalone channel with its own spectrum and S-meter. **VRX1/VRX2 each get their own window** (previously one combined pop-out) and an **Arrange-windows** drag-grid snaps all open windows into a layout, assignable **per monitor**. The **S-meter type is switched by clicking the meter** and remembered per channel. Yaesu radios appear on the **main screen** (enable + window button, presence-gated) with consistent **"Yaesu N: type"** naming from the server; the **audio can be muted while the control window stays live** (separate audio vs. state subscription); the FT-991A gets a **Power/Standby** button (CAT `PS`; the FTX-1 is label-only because its USB drops on power-off); and the **TX-power slider follows the radio's real per-band maximum** (HF/50/144/430 max-power menus read at connect, enforced server-side). A **high-SWR warning beep** sounds for the Yaesu radios (991A `RI0`, FTX-1 `RI`). A **single-receiver** server setting hides RX2/VRX2 for one-receiver radios. Android gains the 991A power button and a Yaesu-first Radio tab when no Thetis is configured. No Thetis-fork update is required (stock v2.10.3.15 suffices).

### v2.4.0 highlights

**Relay v2 (low-latency UDP audio + automatic TCP fallback), an admin dashboard, expanded connection monitoring and desktop themes.** Backwards-compatible with v2.3.x: wire `VERSION` stays 3; all relay additions live in the relay layer and its tunnel, not in the radio protocol. Relayed audio + PTT now travel over bare UDP (previously wss/TCP) with automatic make-before-break UDP↔wss fallback when a network blocks or degrades UDP, plus a transport indicator on desktop and Android; UDP session tokens rotate over wss before expiry. A web admin dashboard manages stations/devices with per-device usage and quotas and a one-click database backup (`VACUUM INTO`, Argon2id login, CSRF, per-IP rate-limit, internal-only behind the TLS proxy). The **Statistics panel is greatly expanded**: per-stream jitter, jitter-buffer depth, packet count and loss for Thetis RX / Yaesu 1-2 / VRX1-2, plus RTT, up/down bandwidth with a per-packet-type breakdown and the live transport indicator (desktop + Android). This release also brings a large **Yaesu** step-up: **SSB transmit over the USB audio** (FT-991A: per-PTT SSB MIC SELECT=REAR + PORT SELECT=USB, restored on release; FTX-1: internal auto modulation-source left untouched; FM auto-DATA only, not SSB; hybrid per-PTT routing + Exit), a client-side **TX compressor + AGC** per radio and a **clarifier (RIT/XIT)**; plus a big **Android Yaesu-parity** push (dual-radio selector, full DSP panel, touch frequency tuning, internal ATU). **Mobile data-saving** stops the Thetis RX stream to Yaesu-only clients and streams Yaesu data only while its window is active. The desktop client also gains selectable UI themes (Classic/Dark/Slate/Custom) and off-screen-window self-heal. No Thetis-fork update is required (stock v2.10.3.15 suffices).

### v2.3.0 highlights

**Synchronous AM (SAM-PLL) + AM auto-tune + TX modulation bandwidth.** Backwards-compatible with v2.1.x/v2.2.0: wire `VERSION` stays 3; the new packet/control types (`0x2A`/`0x2B`, control `0x75`–`0x79`) are purely additive and capability-gated. The VRX SAM mode is now a real synchronous-AM demodulator (critically-damped carrier-tracking PLL, ±3 kHz capture); SAM auto-tune-to-carrier (two-speed noise-robust AFC) follows the carrier with the client VFO; each VRX has an independent NB/WB/Auto audio rate. The main-radio TX modulation bandwidth is settable from the desktop Thetis tab (Follow RX, or independent low/high, 0–8 kHz). The Android client is unchanged (no VRX) and no Thetis-fork update is required (stock v2.10.3.14+ suffices).

### v2.2.0 highlights

**Virtual receivers (VRX) and a second Yaesu radio (FT-991A + FTX-1).** Backwards-compatible with v2.1.x: wire `VERSION` stays 3; the new packet types (`0x21`–`0x29`) are purely additive and per-client subscription-gated, so a v2.1.x peer never receives them. Server, desktop client and Android client carry `VERSION = "2.2.0"`; pair with **Thetis fork PA3GHM TL2-4** for the full feature-set, stock Thetis remains supported.

- **Virtual receivers (VRX1/VRX2)**: two independent receivers carved from the wideband DDC I/Q stream by an FFT channelizer (`vrx-rs` crate), each with its own frequency, mode (USB/LSB/AM/SAM/FM), filter, high-res spectrum/waterfall and S-meter in a joint pop-out window; NB (8 kHz) / WB (16 kHz) Opus audio; per-DDC-bucket frequency memory and state persistence. See §28 and the illustrated explainer at <https://cjenschede.github.io/ThetisLink/VRX-explained.html>.
- **Dual-radio (slot 1)**: a second Yaesu runs as an independent channel with auto-detected model (`ID;` → `0670` = FT-991A, `0840` = FTX-1), per-radio audio/CAT/memory, a `RadioInfo` broadcast for panel naming, FTX-1 WIRES-X EX-menu fields and a server-side software squelch (FM-family only). See §29.
- **Switchable RX bandwidth + `#N` device index**: one switch sets narrow/wide RX audio for Thetis, the VRX channels and the Yaesu radios together (receive only); a `#N` suffix disambiguates two identically-named USB Audio CODEC devices. WAV recording rate auto-scales.

### v2.1.0 highlights

**Yaesu G-1000DXC rotor via MCP2221A, opt-in wideband Thetis RX, Amplitec reconnect, RX2 filter fixes.** Backwards-compatible with v2.0.4: wire protocol unchanged; all extensions are server-side and visible through the existing Rotor / Amplitec / TCI channels. Server, desktop client and Android client carry the same `VERSION = "2.1.0"`; pair with **Thetis fork PA3GHM TL2-4** for the full feature-set, fall back to stock Thetis without losing safety guarantees.

- **Yaesu G-1000DXC rotor via Adafruit MCP2221A**: third rotor backend alongside EA7HG and PstRotator. Direct control of the Yaesu EXT CONTROL DIN-7 connector through an MCP2221A breakout in **5 V mode** (3 V solder-jumper cut, 5 V pad bridged on the Adafruit underside). GPIO0/1 → BST82 SOT-23 low-side switches on pin 1 (R/CW) and pin 2 (L/CCW), with 100 kΩ gate pull-down to prevent spurious rotation during USB reset. GP2 (5-bit DAC) → speed pin 3 with DAC-Vref = Vdd. GP3 (10-bit ADC, internal Vrm = 4.096 V) ← position-feedback pin 4 through a **1.8 kΩ + 2.2 kΩ** divider (ratio 1.818, max measurable ~7.45 V: some G-1000DXC units exceed the schema-spec of 4.5 V and reach ~7.3 V on pin 4 at 450°). The server-side poll thread combines adaptive sample rate (30 Hz motion / 1 Hz idle, median filter rejecting 50/100 Hz mains ripple), soft-start / soft-stop ramp (`ramp_pct_per_sec`, 1-200 %/s, default 50), 1° GoTo deadband with deceleration-distance-based landing, shortest-route option for `max_deg > 360°` (target ± 360 evaluated against the mechanical distance), and a manual-mode override that lets the server-UI test buttons + speed slider win over the ramp loop. The driver publishes the same `Rotor` facade as the other backends, so the existing Rotor window on both clients works without modification.
- **Opt-in wideband Thetis RX audio**: checkbox in the Server tab raises the RX audio sample rate above the stock 48 kHz when the Thetis-fork extension is present. Default off; stock-Thetis path unchanged. Requires Thetis fork **PA3GHM TL2-4** for the wideband-IQ command.
- **Modular multi-tuner wizard**: `Vec<TunerConfig>` schema replaces the previous 2-tuner-hardcoded path. Per-slot Add via board-scan + classification (Tuner / Rotor / Unprogrammed) + EEPROM write of the chosen function. Per-slot Rename, Delete (with server restart) and threshold/hysteresis slider. The MCP2221A block in the Status panel is collapsible; open/closed state persists across restarts.
- **Amplitec 6/2 reconnect + offline start**: serial worker thread has a 5-second retry loop. On a power-cycle of the Amplitec the driver marks `connected = false` and keeps retrying until the device returns: no server restart needed. On server start with the Amplitec offline the instance is still created so the window appears; the connection follows automatically once the port becomes available.
- **RX2 mode-switch filter restore**: the client's `handleModulation` path now honours the server's filter-band update during a mode switch (USB → CW, etc.) instead of carrying over the stale filter edges of the previous mode.
- **RX2 spectrum filter-drag isolation**: per-channel filter-edge drag-state keys decouple RX1 and RX2; a drag on RX2 no longer pulls RX1's filter along.
- **Yaesu EQ profile mic-gain persistence**: the mic-gain slider is now saved with the band/treble values when an EQ profile is stored.
- **Yaesu TX resampler anti-alias**: sharper filter curve on the client TX resampler reduces aliasing artefacts in the transmitted audio.
- **Status panel scroll stability**: `try_lock` contention on the SessionManager previously rendered a 1-line "snapshot busy…" placeholder, which made the ScrollArea clamp its scroll position whenever a parent section briefly shrank. A snapshot cache now absorbs lock failures and keeps the section height constant.
- **Graceful server auto-restart**: Drop handlers on all hardware Arcs (Yaesu, Amplitec, Tuner, SPE, RF2K, UltraBeam) now run before the child process spawns, so cpal audio streams and the TCI WebSocket release cleanly. Audio on the new instance works on the first attempt without a manual stop+start cycle.
- **UI polish**: all CollapsingHeader widgets replaced by `chevron_label` with a geometric triangle glyph (ASCII-only, no egui-default-font tofu). Server Settings tab wrapped in a ScrollArea for smaller displays. Amplitec antenna rename via right-click context menu, plus auto-scale buttons for long names. Client frequency-digit hover blocks the parent ScrollArea so mouse-wheel digit edits no longer scroll the surrounding panel. Rotor-poll log spam (per-tick `set_direction` + 5-second ADC stats) demoted to `debug!`.
- **Hardware note, Yaesu rotor printje**: builders reproducing the same setup, use **1.8 kΩ + 2.2 kΩ** for the position-feedback divider (ratio 1.818). The initial 1.8 kΩ + 10 kΩ design (ratio 1.18) clipped above ~365° on some G-1000DXC units where pin 4 climbs above 4.8 V. A 10 µF capacitor in parallel with the 2.2 kΩ resistor suppresses the 100 Hz mains-rectifier ripple on the position signal. After any divider change **recalibrate** via Park CCW + Park CW: the stored `v_at_0deg` / `v_at_max_deg` values depend on the ratio.

### v2.0.4 highlights

**Bandwidth toolkit, preventive TX-inhibit, power-cap, PstRotator.** Backwards-compatible with v2.0.3: wire-protocol additive only (one new `ControlId::DxSpotsEnabled = 0x65`). Server, desktop client and Android client all carry the same `VERSION = "2.0.4"`; pair with **Thetis fork PA3GHM TL2-3** for the full feature-set, fall back to stock Thetis without losing safety guarantees.

- **Preventive RX-only TX-inhibit**: new `rx_only_ex` TCI command lets ThetisLink set Thetis' "Receive only" flag directly on an RX-only Amplitec-A position. MOX, spacebar, hardware-PTT and VOX are refused at the source, not flipped back reactively. Server-side state machine handles takeover, level-maintain (echo-gated) and release, including a bootstrap-stale clear within ~1 ms of cap detection. The Thetis-fork `RXOnly` setter now broadcasts a TCI push-notify so external Setup → "Receive only" toggles are visible to ThetisLink in real time. The reactive `ZZTX0` catch-all remains the safety floor for stock Thetis.
- **Reactive RF power-cap per Amplitec position**: `amplitec_max_w[]` per position; the active PA's own `DriveDown` button (SPE Expert or RF2K-S) is sent until the FWD-meter is under the cap. Mode-multipliers SSB/CW × 1.0, AM × 0.5, FM/DIG × 0.4. Rate-limited to one step per second to let the PA-meter settle: brief CW-bursts under that interval may pass the reactive cap; preventive coverage exists on RX-only positions only. Per-PA `DriveDown` counter is restored as `DriveUp` when the operator switches away from the position. New first-class GUI editor in the Amplitec tab replaces file-edit workflows.
- **PstRotator UDP/XML rotor backend**: native PstRotator protocol alongside the existing rotctl-TCP backend. Per-installation choice via `rotor_backend = pstrotator`. Integer-degree AZIMUTH commands; AZ/EL replies parsed fallible; offline-timeout marks status `false`. Host field is a **numeric IP address** (no DNS resolution: `SocketAddr::parse` only accepts numeric literals).
- **Server-tab bandwidth monitor**: live Down (RX) and Up (TX) Kbit/s, updated every 500 ms; the Down row is clickable to expand a per-`PacketType` breakdown refreshed every 5 s. The monitor counts UDP application-payload bytes (header + opus/control/spectrum); the operating-system network meter typically reads 1.5-2× higher because it includes IP/UDP/Ethernet headers. Use the relative changes between settings, not the absolute number, when comparing to OS-level reporting.
- **DX-cluster spot broadcast storm fix (~90 Kbit/s → ~6 Kbit/s)**: the server used to re-send all cached spots every equipment-tick (5 Hz); now it dedups on `(callsign, freq, mode)` and triggers a full age-refresh every 10 s. A new per-client opt-out (`ControlId::DxSpotsEnabled = 0x65`, default ON) lets metered-link users disable the stream entirely. Desktop checkbox in the Server tab; Android switch in Settings. The Android opt-out resets to ON on app restart (no preference persistence).
- **WebSDR favorites edit-toggle**: explicit Edit / Done flow for renaming favorites; commits on `lost_focus` and survives reconnect.
- **Server-log cleanup**: `PowerCap state` now logs only on `(pos, mode, pa_in_operate, cap)` transitions (was: every 2 s heartbeat). DX-cluster reconnect emits one line per failure plus one line on recovery (was: three lines per backoff cycle). Both reduce log noise during long runs without losing transition visibility.

### v2.0.3 highlights

**Multi-tuner release + wire-protocol breaking change.** Wire-protocol `VERSION` u8 bumped from 2 → 3 (S-meter payload rearranged). v2.0.2 clients against a v2.0.3 server (or vice versa) receive a localised `ProtocolVersionMismatch` modal ("Server is too old" / "Client is too old") instead of garbled audio or a silent connect failure: the server sends a 4-byte back-channel rejection packet `[MAGIC, VERSION, 0xFF, 0x00]` so the client can detect the mismatch.

- **Multi-tuner runtime**: up to two physical StockCorner JC-4s / JC-3s tuners in parallel via Adafruit MCP2221A USB-HID breakouts (replaces the v2.0.2 serial-port RTS/CTS flow). Per-tuner threshold + hysteresis sliders on the yellow tune-status wire (1 MΩ + 1 MΩ divider, default 2.25 V / 0.50 V). Board scan + serial programming UI in the status panel. Automatic USB reconnect with 5 s retry interval. Collapsible MCP2221A section with its open/closed state persisted across restarts.
- **S-meter overhaul**: multi-source subscription via `rx_channel_sensors_ex` (Sig peak-hold, Avg true-mean, MaxBin), S9-frequency band shift driven by the fork-broadcast `s9_frequency_ex` (fallback 50 MHz against stock), TX FWD-power keeps updating under Sig/MaxBin selection.
- **CTUN coupled-recenter + RX1/RX2 spectrum mirror**: both RX spectra stay in sync during rapid tuning, Auto FFT retuned to ~25 FPS, connect-time balancing so RX1 and RX2 come up at the same moment.
- **MIDI client-side VFO coalesce + auto-recenter handshake**: extreme MIDI wheel input no longer fills Thetis' VFO queue; auto-recenter ownership handshake with the Thetis fork now also works when no ThetisLink server is connected.
- **PA active_pa + drive-snapshot persistence**: survives process kill / power loss without waiting for the next `start_server()` write.
- **Status-panel protocol version-mismatch banner**: previously silent, now a visible row and ringbuffer entry.
- **Hardware-doc update**: the impedance of the yellow-line voltage divider was raised from 10 kΩ + 10 kΩ to **1 MΩ + 1 MΩ** (ratio 1:1, ×2 in voltage, unchanged; only much less loading on the JC-Control LED circuit).
- **Cleanup**: `assume_tuned` / `TUNER_DONE_ASSUMED` (state 5) / 500 ms assume-deadline pad retired now that feedback-driven detection works reliably in production. `tuner_port` / `tuner_enabled` legacy COM-port settings UI removed from the Settings tab (multi-tuner config now lives in the status panel). Legacy config keys (`tuner_assume_tuned`, `tuner_port`, `threshold_ratio`, `baseline_override`) are silently ignored so existing config files do not break.
- **Compliance**: vendored Rust crate `mcp2221-hal` v0.1.0 (Copyright © 2025 Rob Wells), dual-licensed `MIT OR Apache-2.0`; ThetisLink uses the **MIT** branch (Apache-2.0 not compatible with GPL-2.0-only). Attribution in `NOTICE.md`, full MIT text in `compliance/THIRD-PARTY-LICENSES.html`, SPDX SBOM in `compliance/sbom.spdx.json`.

### v2.0.2 highlights

Hotfix release. `TciConnection::handle_notification` was logging every `DiversityPhaseEx`, `DiversityGainEx` and `DiversityGainMultiEx` notification at INFO. Thetis pushes these on every diversity tick (~10-20 Hz) regardless of whether the value changed, so the server log accumulated hundreds of thousands of identical lines per session (~650k for a multi-hour run). The three notification handlers now compare the incoming value to the cached one and only emit INFO on a real edge: unchanged pushes go to debug (suppressed at the default log level). State propagation, broadcasts and wire protocol stay identical; this is purely a logging-level fix. Fully interoperable with v2.0.0 / v2.0.1.

### v2.0.1 highlights

The v2.0.1 release focuses on the **connect experience**: getting a fresh user from "I installed the app" to "I'm transmitting" with less friction. Key changes on top of v2.0.0:

- **First-run connection wizard**: 4 visible steps (Find server → Password → 2FA → Connected). Subsequent starts skip the wizard automatically.
- **mDNS local-network discovery**: `_thetislink._udp.local.` published by the server and browsed by both clients. The "Found" dropdown auto-populates on the same WiFi/LAN, removing manual IP typing as a first-time hurdle. Failure is silent; manual entry stays available.
- **Differentiated connect-error feedback**: 9 connect-states (DnsResolutionFailed, NoUdpResponse, WrongPassword, WrongTotp, ProtocolVersionMismatch, TciUnreachable, …) each rendered through a shared NL/EN i18n helper. Hints are platform-aware (desktop points at the Thetis tab; Android points at the Radio-screen Power button).
- **Server Status panel**: new tab in the server UI showing bind address, Thetis TCI link state, active clients with RTT/loss/jitter and `connected_since`, audio-routing chips per channel with frame counters, recent connect-attempt ringbuffer (N=10) and configured devices.
- **Smart TciUnreachable hint**: the server reports `THETIS_RUNNING` and `THETIS_STARTING` bits so the client knows whether to suggest "press Start to launch Thetis" vs "check TCI server in Thetis Setup", and to suppress the error during the normal launch grace period.
- **Server-side RX2 audio filter**: multi-channel bundler now respects the per-client `rx2_enabled` flag, so a client with RX2 turned off no longer receives the CH2 audio stream (audible RX2 + silent extra bandwidth use, present in v2.0.0).
- **Re-run setup wizard**: small button on the desktop Server tab and the Android Radio screen for restarting the wizard without wiping config.
- **Documentation**: Installation / Installatie sections rewritten around the wizard, mDNS, language toggle, `successful_connects` config gate and the new Status/Logs split.

Wire protocol stays VERSION = 2; v2.0.0 clients and servers remain fully interoperable with v2.0.1 (no breaking change).

### v2.0.0 highlights

The v2.0.0 release is a major step compared to the v0.x line. Key changes:

- **Wire protocol VERSION = 2**: breaking change. v0.x clients/servers do not interoperate with v2.0.0. See §5.
- **TCI as single transport**: the CAT (TCP) path has been fully removed. All radio commands and audio go via TCI WebSocket :40001. See §9.
- **Server-side CTUN auto-recenter** (fork): when CTUN is on and the VFO drifts to the edge of the visible spectrum, the TL-server toggles CTUN (`ZZCN`/`ZZCO` via the TCI `run_cat_ex` relay) to force a recenter. The `auto_recenter_ex` capability is advertise-only. See §13.
- **Yaesu FT-991A auto-DFM with memory-restore**: on PTT the server temporarily switches FM → DATA-FM and on PTT-off restores via `MC<nnn>;` so memory mode and the active channel remain. See §26.
- **DDC sample rate dropdown per RX**: 48/96/192/384/768/1536 kHz, selectable per receiver (RX1/RX2). 768 and 1536 kHz only with the fork. See §16.
- **Filter preset push** (fork): the fork sends F1..VAR2/NONE over TCI; ThetisLink does not use it yet (the clients show the width, not the preset name).
- **Diversity live circle broadcast** (fork): real-time phase/gain updates during Smart/Ultra auto-null sweep. See §22.
- **Android EQ auto-switch**: mic profile and BT-headset profile switch automatically based on the selected output device.
- **BLE transmit button (YPC21 / PTT-Z01 class)**: GATT connection held by the app itself: scan, connect, service discovery and reconnect, no Android pairing. Handles buttons that report one press on two characteristics at once. Survives a locked screen; out of range releases the transmitter. Android 12+.
- **ZL-01 BT remote PTT**: supported as PTT input on Android; presents as an external touch device, so it needs a wakeful screen.
- **TX meter SWR colour-coded**: green &lt;1:2, orange 1:2..1:3, red &gt;1:3.
- **DX cluster click-to-tune**: 15 px snap on the spectrum.
- **CW keyer + macros + stop**: keyer with macro buttons and an immediate-stop button.

---

## 2. Architecture

ThetisLink uses a single TCI WebSocket connection to Thetis for audio, IQ and all radio commands. With the PA3GHM fork the additional `_ex` commands extend the surface (CTUN auto-recenter, diversity, per-RX DDC sample rate, `rx_only_ex` preventive TX-inhibit). No parallel CAT connection is required against either stock v2.10.3.15 or the fork.

```mermaid
flowchart LR
    subgraph Client["Client (laptop/phone)"]
        Mic[Microphone] --> OpusEnc[Opus Encode]
        OpusDec[Opus Decode] --> Speaker[Speaker]
        UI[UI: egui / Compose]
    end
    subgraph Server["Server (PC next to Thetis)"]
        TCI["TCI WebSocket :40001"]
    end
    OpusEnc -->|"QUIC (UDP) :4580<br>Audio + PTT"| TCI
    TCI -->|"QUIC (UDP) :4580<br>Audio"| OpusDec
    TCI -->|TX_AUDIO_STREAM| Thetis[Thetis]
    Thetis -->|RX_AUDIO_STREAM| TCI
```

Audio, IQ and all commands flow over the single TCI WebSocket (RX_AUDIO_STREAM / TX_AUDIO_STREAM plus text TCI commands). ThetisLink no longer maintains a separate CAT connection.

### Direct or via the relay

The diagram above is the **direct** path: the client opens a QUIC connection to the
server on UDP 4580. That works on a LAN, or from outside with a port-forward.

When neither side can accept an inbound connection (a client on mobile data, a
station behind CGNAT) both sides sign in **outbound** with a relay (wss, TCP 443),
and the same QUIC connection runs through the relay (UDP 443):

```mermaid
flowchart LR
    subgraph C["Client (laptop/phone)"]
        CE["ClientEngine + route layer"]
    end
    subgraph R["Relay (VPS)"]
        Room["Room 'station name'<br>1 station + max. 8 clients"]
    end
    subgraph S["Server (PC next to Thetis)"]
        SS["QuicServer + session management"]
    end
    CE -->|"wss TCP :443<br>sign-in, chat, peer messages"| Room
    CE -->|"UDP :443<br>the QUIC connection (TLU1)"| Room
    Room --> SS
    CE <-.->|"after the password: the same connection direct<br>D+R (punched) or L+R (own network :4580)"| SS
    SS --> Thetis["Thetis (TCI)"]
```

Two properties matter for the rest of this document:

**The radio protocol does not change.** Inside the QUIC connection travel the same
packets that used to go over plain UDP; nothing from chapter 5 on behaves differently
because a connection is relayed.

**The server does not know which way a client comes.** Every QUIC connection gets a
synthetic sentinel address (`198.51.100.x`), so session management, the subscriptions
and every send site treat a client as an ordinary peer.

When the relay finds a shorter way, the same connection carries on directly; on a
network that lets no UDP through, it goes over the wss line. See
[chapter 30](#30-relay-remote-operation-over-the-internet).

### Client Architecture

```mermaid
flowchart LR
    UI["SdrRemoteApp<br>(egui UI)<br>main thread"] -->|"mpsc::Sender<Command>"| Engine["ClientEngine<br>(sdr-remote-logic)<br>tokio thread"]
    Engine -->|"watch::Receiver<RadioState>"| UI
    Engine --- Audio["AudioBackend<br>ClientAudio (cpal)"]
```

The UI reads state via a `watch` channel (non-blocking borrow) and sends commands via an `mpsc` channel. The engine owns all network and audio state. This makes the business logic platform-independent: the Android client only implements `AudioBackend` (Oboe) and the UI (Compose), the engine remains identical.

### Android Client Architecture

```mermaid
flowchart LR
    Compose["Jetpack Compose<br>(Kotlin UI)<br>main thread"] -->|"connect/setPtt/etc"| Bridge["bridge.rs<br>(UniFFI FFI bridge)"]
    Bridge -->|"BridgeRadioState"| VM["SdrViewModel<br>(StateFlow)"]
    VM -->|collectAsStateWithLifecycle| Compose
    Bridge --- Engine["ClientEngine<br>(sdr-remote-logic)"]
    Engine --- Audio["AudioBackend<br>OboeAudio (AAudio)"]
    VM -->|"getState()<br>polling 33ms"| Bridge
```

**UniFFI bridge:** `sdr_remote.udl` defines the FFI interface. `uniffi-bindgen` generates Kotlin bindings. The bridge runs the `ClientEngine` in a tokio runtime on a background thread. UI polls state via `getState()` at 30fps.

**Audio:** Oboe (AAudio) with `PerformanceMode::LowLatency`, `SharingMode::Exclusive`. Capture: `InputPreset::VoiceRecognition` (no AGC/noise suppression). Playback: `Usage::Media`.

### Server Architecture

```mermaid
flowchart TB
    PTT["PttController<br>PTT safety (timeouts, tail delay)"]
    PTT --> TCI["RadioBackend::Tci<br>TciConnection"]
    TCI --> WS["WebSocket to Thetis :40001<br>Push-based state updates<br>Audio streams RX/TX<br>IQ streams - spectrum"]
```

---

## 3. Workspace Structure

```
sdr-remote/
├── Cargo.toml                  # Workspace root (members below)
├── Technische-Referentie.md    # Dutch technical reference (source)
├── sdr-remote-core/            # Shared library (protocol, codec, jitter, auth)
│   └── src/
│       ├── lib.rs              # Constants (sample rates, frame sizes, port, VERSION/BUILD)
│       ├── protocol.rs         # Packet format, ControlId, serialization, deserialization
│       ├── codec.rs            # Opus encode/decode wrapper
│       ├── jitter.rs           # Adaptive jitter buffer
│       ├── stream.rs           # Per stream: both decoders, format, concealment
│       ├── diagnose.rs         # Cleaning a problem report (log denylist / settings allowlist)
│       ├── conf_layout.rs      # Grouping .conf files as they are written
│       ├── path.rs             # Which way the connection takes now (L, D, R, D+R, L+R, R (TCP))
│       ├── control_ack.rs      # Acknowledged controls (sequence number + ControlAck)
│       ├── resample.rs         # Every audio resampler of the server and the apps
│       ├── audio_channels.rs   # Which channels of the Thetis bundle a client receives
│       ├── s_meter.rs          # The S reading as text, for every meter on every screen
│       ├── filter_fit.rs       # Whether filter edges fit a Thetis DSP mode
│       ├── rf2k_drive.rs       # RF2K-S drive table per band (SSB, AM, CONT)
│       ├── rx_only_notice.rs   # The words for an RX-only antenna position
│       ├── thetis_power.rs     # Switching Thetis on when asked
│       ├── cat_health.rs       # When to say the baud rate may be wrong
│       ├── oslang.rs           # The language at the first start on a machine
│       ├── ftx1_ex_chart.rs    # FTX-1 EX-menu labels (shared by desktop and phone)
│       ├── dev_mode.rs         # The developer mode (hidden, behind a code)
│       ├── source_text.rs      # Reading Rust source as text, for the tests
│       ├── audio_stream.rs     # A cpal stream in the sample format the device asks for
│       ├── background_fetch.rs # A slow list (the audio devices) asked for off the UI thread
│       ├── band_plan.rs        # The amateur bands by their edges, one table
│       ├── device_name.rs      # Sound device names as Windows gives them
│       ├── held_power.rs       # An amplifier's power held at its highest of the last seconds
│       ├── radio_software.rs   # The name of the radio software behind the server
│       ├── spectrum_colour.rs  # The colours of a spectrum and its waterfall
│       ├── tuner_settings.rs   # The five settings of a StockCorner tuner
│       ├── yaesu_rx_gain.rs    # The receive gain of a Yaesu, in dB
│       ├── ultrabeam.rs        # The UltraBeam band buttons, shared by server and client
│       └── auth.rs             # HMAC-SHA256 authentication + TOTP
├── sdr-remote-logic/           # Platform-independent client engine (no egui)
│   └── src/
│       ├── lib.rs              # Crate root
│       ├── state.rs            # RadioState (read-only, broadcast via watch channel)
│       ├── commands.rs         # Command enum (UI -> engine via mpsc channel)
│       ├── audio.rs            # AudioBackend trait + SWR-alarm beep mixer
│       ├── engine.rs           # ClientEngine (network, codec, resampling, jitter)
│       ├── eq.rs               # TX EQ / compressor / AGC processing
│       ├── rx_stream.rs        # Receive stream: decoders + resamplers in one type
│       ├── roger.rs            # Roger-beep generator
│       ├── i18n.rs             # NL/EN string tables
│       ├── path_name.rs        # The connection names as both apps show them
│       ├── udp_blocked.rs      # Whether this network lets UDP through to the relay (TCP route)
│       ├── session_intent.rs   # What this client asked the server for, to ask again
│       ├── station_notice.rs   # Notices about a station state that blocks the operator
│       ├── ptt_intent.rs       # What the operator asks of a transmitter (PTT)
│       ├── ptt_button.rs       # What a PTT button shows, per transmitter and front end
│       ├── ptt_denial.rs       # A refusal from the server, in a shape the UI cannot miss
│       ├── ble_ptt.rs          # The transmit decision for a Bluetooth PTT button
│       ├── tx_stream.rs        # One transmit stream to the server per transmitter
│       ├── after_tx.rs         # The RX stream right after PTT is released
│       ├── usb_lost.rs         # Notice: the server lost the radio's cable while transmitting
│       ├── cw_keyer.rs         # CW keyer: paddle contacts in, key edges out
│       ├── sidetone.rs         # CW sidetone
│       ├── filter_width.rs     # RX filter width buttons
│       ├── thetis_autostart.rs # "Start Thetis automatically": one rule for desktop and phone
│       ├── thetis_streams.rs   # Stopping the Thetis streams while listening to a Yaesu
│       ├── loss_window.rs      # How much of what was asked for actually arrived
│       ├── measure.rs          # Measurement mode: a raw record of what arrived and when
│       ├── wav_tx.rs           # Playing a WAV recording to a transmitter, with PTT
│       ├── band_memory.rs      # The memory per band of RX1 and RX2
│       ├── buffer_view.rs      # The client side of the live buffer view
│       ├── full_row.rs         # Whether a receiver's full-band row is of now
│       ├── held_fields.rs      # Fields a front-end keeps a while after it changed them
│       ├── nr_steps.rs         # The noise reduction steps of the radio software
│       ├── own_frequency.rs    # What was set here and the server may not say yet
│       ├── panel_base.rs       # Where each MasterHub module lies on its base
│       ├── panel_device.rs     # The panels' modules once found and opened
│       ├── panel_follow.rs     # What a panel takes from the server as it comes in
│       ├── panel_frame.rs      # One frame of the control panels, for every front-end
│       ├── panel_icons.rs      # The user's pictures for the panels' keys
│       ├── panel_input.rs      # What a press, a turn or a slide on a panel does
│       ├── panel_layout.rs     # Where each control of a module stands, for the drawing
│       ├── panel_leds.rs       # The colours of the LEDs of faders and knobs
│       ├── panel_levels.rs     # The audio levels as a panel shows them
│       ├── panel_look.rs       # What the screens of a panel show
│       ├── panel_output.rs     # What goes to a panel's screens, LEDs and settings
│       ├── panel_ptt.rs        # A PTT on a panel key
│       ├── panel_shown.rs      # A press does what the panel shows
│       ├── panel_spectrum.rs   # A receiver's meter on a panel screen
│       ├── panel_step.rs       # A step of a turning control
│       ├── radio_fields.rs     # Every field a panel reads, in one place
│       ├── radio_function.rs   # What a radio function does, for every front-end
│       ├── radio_state.rs      # What a radio function shows and where it stands
│       ├── radio_names.rs      # How screens and panels name a frequency, band, mode
│       ├── radio_software.rs   # Which radio software is behind the server's TCI link
│       ├── server_report.rs    # The server's report as it comes in, in parts
│       ├── tci_window.rs       # TCI controls a front-end holds after a change
│       ├── test_rounds.rs      # Values for the tests of copied server fields
│       ├── tune_button.rs      # The Thetis TUNE button with its PA bypass
│       ├── tune_key_at.rs      # Where the StockCorner's Tune key goes on a screen
│       ├── tune_meter.rs       # The Thetis meter while the radio software tunes
│       ├── tx_profile_choice.rs # Which TX profile goes with a microphone
│       ├── tx_tap.rs           # A copy of a Yaesu's transmit chain for its spectrum
│       └── wav.rs              # WAV record/playback helpers
│   └── tests/
│       ├── channel_level_parity.rs # Hardware-free audio harness: pins the six level
│       │                           # measurement points (before volume, VRX parity,
│       │                           # per-model Yaesu meter AND playback gain, TX peak
│       │                           # after gain, and every channel falling back to zero)
│       └── connect_state_machine.rs # Scripted server on loopback: connect/auth states
├── sdr-remote-theme/           # Shared UI colour palette / theme constants
├── sdr-remote-layout/          # Shared window arranger (client + server GUI)
├── sdr-remote-surface/         # The control panels: functions, panel file, screens (no UI)
│   └── src/
│       ├── lib.rs              # The radio functions shared by MIDI and the panels
│       ├── mapping.rs          # The panel file thetislink-surfaces.conf
│       ├── masterhub.rs        # The MasterHub: its modules and reports
│       ├── streonor.rs         # The Streonor S6 Mini
│       ├── n4pro.rs            # The Stream Dock N4 Pro
│       ├── base_place.rs       # Where a MasterHub module sits on its base
│       ├── antenna.rs          # Which Amplitec port has an antenna
│       ├── screen.rs           # What a panel screen shows, before it is drawn
│       └── render.rs           # The pictures on a panel's screens
├── sdr-remote-chat/            # Shared chat model + report form (desktop egui + Android)
│   └── src/                    # model.rs (no UI), worker.rs (HTTP), panel.rs (egui, feature)
├── vrx-rs/                     # VRX engine: FFT channelizer + per-VRX Opus/runtime
│   └── src/                    # channelizer.rs, agc.rs, opus.rs, runtime.rs, config.rs, wav.rs
├── sdr-remote-relay/           # Relay client library: sign-in over wss, session, retry ladder (server + client)
├── sdr-remote-quic/            # The encrypted connection: QUIC (quinn, TLS 1.3), direct or through the relay
│   └── src/
│       ├── lib.rs              # QuicServer/QuicClient, sentinel addresses, Binding for the password proof
│       ├── route.rs            # Route layer under quinn: QUIC in TLU1 through the relay, or in TLT1 over wss
│       ├── punch.rs            # Hole punching after the password (D+R) and the own network (L+R)
│       └── testing.rs          # A relay for the tests
├── thetislink-relay/           # Self-hosted VPS relay binary
│   └── src/                    # main.rs (forwarder), admin_api.rs, store.rs (SQLite)
├── thetislink-chat/            # Chat service + report postbox (own container beside the relay)
│   └── src/                    # routes.rs, postbox.rs, store.rs, admin_page.rs, ticket.rs
├── sdr-remote-server/          # Server (Windows and Linux; beside Thetis or hpsdr-rs)
│   └── src/
│       ├── main.rs             # Startup, argument parsing, shutdown
│       ├── network.rs          # QUIC server, per-client receive/send, resampling, playout timer, routing
│       ├── session.rs          # Client session management (multi-client, subscription sets)
│       ├── single_instance.rs  # One server per PC: a named mutex, taken before anything opens a port
│       ├── tracked_socket.rs   # UDP socket wrapper with per-stream counters + relay parity tests
│       ├── mdns.rs             # mDNS service advertisement (local discovery)
│       ├── tci.rs              # TciConnection: TCI WebSocket client + state + streams
│       ├── tci_commands.rs     # TCI command sender (audio/IQ/_ex commands)
│       ├── tci_parser.rs       # TCI text/binary parser
│       ├── ctun_recenter.rs    # CTUN auto-recenter (auto_recenter_ex cap)
│       ├── audio_loops.rs      # Audio bundling + IQ consumer loops
│       ├── spectrum.rs         # SpectrumProcessor: DDC FFT pipeline + test generator
│       ├── vrx_manager.rs      # Per-client VRX subscription/runtime bookkeeping
│       ├── vrx_bridge.rs       # Bridge between the IQ stream and the vrx-rs engine
│       ├── ptt.rs              # PttController: PTT safety (contains TciConnection)
│       ├── tx_recover.rs       # The transmit audio as the server receives it (Thetis and Yaesu)
│       ├── tx_intake.rs        # What an arriving transmit audio packet does, per transmitter
│       ├── tx_replay.rs        # Replay of the transmit chain
│       ├── tx_arrivals.rs      # Measurement of arriving transmit packets
│       ├── tx_denial.rs        # How often a client hears that its transmit request was refused
│       ├── tx_orphan.rs        # A transmitter the server keyed whose owner is gone
│       ├── pause_trim.rs       # Catching up the transmit buffer in speech pauses
│       ├── trial.rs            # Test setup of the transmit chain (development)
│       ├── pa_policy.rs        # Who may amplify, and the drive when nobody does
│       ├── cw_key_line.rs      # Key line of a Yaesu (RTS on the second USB COM port)
│       ├── cw_playout.rs       # CW playout: key edges in, timed out to the radio
│       ├── test_serial.rs      # Fake serial port for the tests
│       ├── power_cap.rs        # Per-position RF power cap (SPE/RF2K DriveDown)
│       ├── dxcluster.rs        # DX Cluster telnet client
│       ├── macros.rs           # CW keyer macros
│       ├── yaesu/              # Yaesu FT-991A / FTX-1 CAT (split out of yaesu.rs in v2.7.0)
│       │   ├── mod.rs          # YaesuController, YaesuState, command enum, slot plumbing
│       │   ├── poll.rs         # Connection runtime: poll cadence, command drain, watchdogs
│       │   ├── cat.rs          # Serial helpers: CatPort trait, cat_query timeouts, drain
│       │   ├── parse.rs        # CAT response parser (IF/SC/AC/RI/... -> YaesuState)
│       │   ├── memory.rs       # Memory channels + CTCSS/DCS read/write, tone walk, scan pause
│       │   ├── ex_menu.rs      # FT-991A EX-menu read/write helpers
│       │   ├── audio.rs        # Yaesu USB audio stream builders (capture + TX output)
│       │   ├── tone_store.rs   # CTCSS/DCS per channel, kept beside the radio
│       │   ├── line_ptt.rs     # Transmitting on a line of the USB port (RTS/DTR)
│       │   ├── tune_carrier.rs     # The tune of a Yaesu on its own carrier
│       │   └── tx_timing.rs    # Transmit chain of a Yaesu, timed like Thetis's
│       ├── amplitec_b.rs       # Port B of the Amplitec and the radio on it
│       ├── antenna_air.rs      # No antenna switched while the radio software transmits
│       ├── buffer_view.rs      # The live view of the transmit buffers
│       ├── exit_signal.rs      # A stop from outside the window (SIGTERM, SIGINT, SIGHUP)
│       ├── iq_queue.rs         # The TCI IQ queue to the IQ consumer
│       ├── queue_report.rs     # A bounded queue that loses something says so
│       ├── serial_link.rs      # One serial device that comes back by itself
│       ├── serial_ports.rs     # The serial ports under names that stay
│       ├── tci_audio_rate.rs   # How fast receive audio arrives over TCI
│       ├── usb_identity.rs     # Which USB device is behind a COM port (Windows)
│       ├── yaesu_rx_gain.rs    # The receive gain of both Yaesu radios
│       ├── amplitec.rs         # Amplitec antenna switch
│       ├── rf2k.rs             # RF2K-S PA HTTP controller
│       ├── spe_expert.rs       # SPE Expert 1.3K-FA serial controller
│       ├── ultrabeam.rs        # UltraBeam RCU-06 serial controller
│       ├── rotor.rs            # Rotor control (EA7HG UDP backend + dispatch)
│       ├── pstrotator.rs       # PstRotator UDP/XML rotor backend (send)
│       ├── pstrotator_listen.rs # PstRotator/Log4OM inbound listener
│       ├── mcp2221_yaesu_rotor.rs # G-1000DXC rotor via MCP2221A (ADC + soft-start)
│       ├── tuner.rs            # JC-4s/JC-3s tuner controllers (MCP2221A USB-HID)
│       ├── mcp2221_debug.rs    # MCP2221A USB-HID bridge (GP2 + GP1 ADC)
│       ├── mcp2221_scan.rs     # USB-HID board scan + serial programming
│       ├── audio_stats.rs      # Per-stream bandwidth/jitter/loss statistics
│       ├── config.rs           # Server configuration (persistent)
│       └── ui/                 # Server GUI (egui), split out of a single file in v2.7.0
│           ├── mod.rs          # ServerApp type + module wiring
│           ├── app_state.rs    # ServerApp::new (construction, config load)
│           ├── startup.rs      # ServerApp::start_server (backend spin-up)
│           ├── update.rs       # eframe update loop + screen dispatch
│           ├── status_panel.rs # Running-mode status/device panels
│           ├── arranger.rs     # Window-arranger matrix (server device windows)
│           ├── window_placement.rs # Monitor geometry helpers
│           ├── utils.rs        # Shared GUI helpers (with_timeout, formatting)
│           ├── chat_window.rs  # The chat in the server GUI
│           ├── developer_mode.rs # The developer mode in the server GUI
│           └── amplitec.rs / rf2k.rs / spe.rs / tuner.rs / ultrabeam.rs / rotor.rs / macros_ui.rs
├── sdr-remote-client/          # Desktop client (egui)
│   ├── locales/                # rust-i18n UI translations (app.yml: EN/NL/DE/FR)
│   └── src/
│       ├── main.rs             # Startup, engine + UI threading, profiles, single-instance guard
│       ├── audio.rs            # cpal AudioBackend impl + device listing
│       ├── mdns.rs             # mDNS server discovery (local network)
│       ├── midi.rs             # MIDI controller input
│       ├── surface.rs          # Control panels over USB HID (MasterHub, Streonor S6 Mini, N4 Pro)
│       ├── surface_render.rs   # The pictures on a control surface's screens
│       ├── surface_look.rs     # When the USB bus is searched for panels
│       ├── websdr.rs           # Win32 window + wry WebView (embedded WebSDR/KiwiSDR)
│       ├── catsync.rs          # WebSDR channel communication, favorites, debounced freq sync
│       ├── ble.rs              # Bluetooth PTT button (YPC21 / PTT-Z01)
│       ├── paddle.rs           # Morse paddle via MCP2221A
│       └── ui/                 # egui UI (split by area; ui/mod.rs was decomposed in v2.7.0)
│           ├── mod.rs          # SdrRemoteApp state + shared widgets (channel blocks, waterfall ring)
│           ├── app_state.rs    # App construction, config -> state, startup commands
│           ├── update.rs       # Per-frame update: panels, tab dispatch, Radio-tab body
│           ├── sync_state.rs   # RadioState -> UI state ingest (typed spectrum snapshots)
│           ├── persistence.rs  # Config save/load plumbing
│           ├── popouts.rs      # Shared pop-out lifecycle (show_popout: geometry, focus, close)
│           ├── rx_controls.rs  # RX1/RX2 control panels + RX2 spectrum
│           ├── vrx.rs          # VRX channels: send helpers, controls, spectrum panel
│           ├── spectrum.rs     # Spectrum/waterfall plot + VRX strip renderer
│           ├── spectrum_content.rs # Shared spectrum control rows (ref/zoom/FFT/height)
│           ├── channel_spectrum.rs # Per-channel spectrum + s-meter + auto-ref (typed boundary)
│           ├── tuning.rs       # Tuning helpers
│           ├── controls/       # Reusable control widgets with coverage instrumentation
│           │   ├── mod.rs / context.rs / state.rs / events.rs / coverage.rs
│           │   └── band.rs / mode.rs / frequency.rs
│           ├── meters.rs       # S-meter (bar + analog) rendering
│           ├── theme.rs        # Client-local theme helpers
│           ├── config.rs       # Config storage
│           ├── helpers.rs      # Shared widget helpers (sliders, hover)
│           ├── arranger.rs     # Window-arranger matrix (client windows, per monitor)
│           ├── window_placement.rs # Monitor geometry + pop-out placement
│           ├── wizard.rs       # First-run connect wizard
│           ├── ble_screen.rs   # Settings and events of the Bluetooth PTT button
│           ├── paddle_screen.rs # Settings and events of the Morse paddle
│           ├── developer_mode.rs # The developer mode on the server screen
│           ├── screens.rs      # Packet-type labels + remaining screen helpers
│           ├── server_screen.rs / thetis_screen.rs / devices.rs / diversity_screen.rs / midi_screen.rs / radio_function.rs / radio_state.rs / surface_screen.rs
│           ├── surface_screen/ # The panel drawing: window.rs, wizard.rs (carousels), group_wizard.rs, look.rs
│           ├── audio_levels.rs     # The audio levels of the desktop
│           ├── buffer_view.rs      # The live buffer view on the server screen
│           ├── panel_look_record.rs # What a panel shows per function, recorded (tests)
│           ├── radio_function_record.rs # What every radio function does, recorded (tests)
│           ├── radio_state_record.rs # What every radio function shows, recorded (tests)
│           ├── recording.rs        # Recording and playing back, one way for every button
│           ├── surface_icons.rs    # The panels' pictures from the icons folder
│           ├── tx_spectrum.rs      # The transmit spectrum of a Yaesu
│           ├── yaesu_panel.rs  # Yaesu control window (both slots)
│           ├── yaesu_memory.rs # Yaesu memory-channel table
│           └── yaesu_menu.rs   # Yaesu EX-menu editor (labels from core/ftx1_ex_chart.rs)
└── sdr-remote-android/         # Android client (Kotlin/Compose + Rust via UniFFI)
    ├── src/
    │   ├── lib.rs              # JNI entrypoint, Android logging
    │   ├── bridge.rs           # UniFFI bridge (Rust <-> Kotlin), AppState
    │   ├── audio_oboe.rs       # Oboe AudioBackend impl (AAudio)
    │   ├── logging.rs          # A log file the phone keeps for itself
    │   ├── panels.rs           # The control panels on the phone
    │   └── sdr_remote.udl      # UniFFI interface definition
    └── android/                # Android Studio project
        └── app/src/main/java/com/sdrremote/
            ├── MainActivity.kt
            ├── SdrUiState.kt           # Compose UI state model
            ├── viewmodel/SdrViewModel.kt
            ├── ChatUiState.kt          # Chat UI state
            ├── service/                # AudioService, AudioRouting, BlePttController, MidiController
            ├── prefs/                  # Local preferences (audio, Yaesu transmit, developer mode)
            ├── nsd/                    # mDNS server discovery
            ├── measure/                # NetworkMeter (measurement mode)
            ├── panels/                 # The control panels over USB OTG (PanelUsb)
            └── ui/
                ├── screens/            # MainScreen, ExternalDevicesScreen, ConnectWizard
                └── components/         # Compose UI components (RadioControls, StatsPanel, …)
```

> **Also workspace members:** `mcp2221-test` (a standalone MCP2221A hardware test harness) and `yaesu-key-test` (a bench tool for keying a Yaesu through a COM port line); neither is shipped. The `vendor/mcp2221-hal` directory holds a vendored dependency used by the MCP2221A paths.

> **Internationalization (i18n).** Two mechanisms side by side: (1) a hand-written NL/EN string table in `sdr-remote-logic/src/i18n.rs` for connect-status/error messages, shared with Android via UniFFI; (2) since v2.5.0 a **rust-i18n** system for the desktop UI chrome (`sdr-remote-client/locales/app.yml`, English base + NL/DE/FR) with a **language picker** in the Server tab. Android has its own string resources (`values-nl/de/fr`) with OS-language detection and an English fallback. Ham terminology, mode names and product names stay untranslated.

---

## 4. Dependencies

| Crate | Version | Purpose |
|-------|---------|---------|
| `tokio` | 1 (full) | Async runtime (UDP, TCP, timers) |
| `audiopus` | 0.3.0-rc.0 | Opus codec bindings (8kHz narrowband, 16kHz wideband) |
| `cpal` | 0.15 | Audio I/O (WASAPI on Windows, desktop client) |
| `rubato` | 0.14 | Resampling (sinc interpolation) |
| `ringbuf` | 0.4 | Lock-free SPSC ring buffer (audio thread <-> network thread) |
| `eframe`/`egui` | 0.29 | Desktop client UI |
| `log`/`env_logger` | 0.4/0.11 | Logging |
| `anyhow` | 1 | Error handling |
| `oboe` | 0.6 | Audio I/O (AAudio on Android) |
| `uniffi` | 0.28 | Rust <-> Kotlin FFI bridge |
| `rustfft` | 6 | FFT for spectrum processing (server; the transmit spectrum in the desktop client) |
| `tokio-tungstenite` | 0.24 | WebSocket: TCI to Thetis (server) and wss to the relay |
| `futures-util` | 0.3 | StreamExt/SinkExt for WebSocket (server) |
| `serialport` | 4.7 | Serial USB communication (devices) |
| `midir` | 0.10 | MIDI interface |
| `wry` | 0.54 | WebView for embedded WebSDR/KiwiSDR window (client, Windows) |
| `hmac`/`sha2` | 0.12/0.10 | HMAC-SHA256 authentication |
| `hkdf` | 0.12 | Session key derivation (HKDF-SHA256, since v2.13) |
| `rand` | 0.8 | Random nonce generation |
| `tracing`/`tracing-subscriber`/`tracing-appender` | 0.1/0.3/0.2 | Structured logging + rolling file appender |
| `quinn` | 0.11 | QUIC: the encrypted connection between app and server (since v2.13) |
| `rustls` | 0.23 | TLS 1.3 under QUIC and for wss to the relay |
| `rcgen` | 0.13 | Self-signed server certificate, new at every start (since v2.13) |
| `bytes` | 1 | Packet buffers for quinn |
| `socket2` | 0.5 | Socket options for the server's UDP port |
| `totp-lite`/`base32` | 2.0/0.5 | TOTP two-factor authentication |
| `qrcode` | 0.14 | QR code for setting up TOTP (server GUI) |
| `num_enum` | 0.7 | Protocol numbers to enums |
| `mdns-sd` | 0.19.1 | mDNS: finding the server on the own network |
| `rust-i18n` | 3 | UI translations (desktop, server GUI, chat) |
| `reqwest` | 0.12 | HTTP client (RF2K-S, chat) |
| `serde`/`serde_json` | 1 | JSON (RF2K-S, chat, relay) |
| `chrono` | 0.4 | Time and date in logs and chat |
| `mcp2221-hal` | 0.1 (vendored) | MCP2221A USB-HID (tuners, rotor, paddle) |
| `open` | 5 | Opening links in the browser (client) |
| `windows` | 0.58 | Win32/WinRT APIs (e.g. Bluetooth PTT button, system language) |
| `android_logger` | 0.14 | Logging to logcat (Android) |
| `winresource` | 0.1 | Program icon in the exe (build) |
| `hidapi` | 2.6 | USB HID for the control panels (desktop) |
| `image` | 0.25 | PNG and JPEG of the pictures on the panels |
| `ab_glyph` | 0.2 | Text on the panels' screens |
| `epaint_default_fonts` | 0.29 | The Hack font for the panels' screens in the app |

Only in the relay and the chat service on the VPS:

| Crate | Version | Purpose |
|-------|---------|---------|
| `axum` | 0.7 | HTTP/WebSocket server (relay) |
| `rusqlite` | 0.44 (bundled) | SQLite storage (stations, devices, postbox) |
| `argon2` | 0.5 | Password hash of the administrator (relay) |
| `getrandom` | 0.2 | Admin session keys (chat service) |

**Build optimization:** Dependencies are also optimized in dev mode (`[profile.dev.package."*"] opt-level = 2`) because Opus and rubato are too slow without optimization.

---

## 5. UDP Protocol

Binary hand-written protocol. Since v2.13 every packet travels inside one QUIC connection (UDP port **4580**, or through the relay): as a datagram, or on a short stream of its own when it does not fit one datagram. All multi-byte values are big-endian. Maximum packet size: 33,000 bytes (for spectrum data).

### Header (4 bytes)

Every packet starts with the same header:

| Offset | Size | Field | Value |
|--------|------|-------|-------|
| 0 | 1 | Magic | `0xAA` |
| 1 | 1 | Version | `3` (bumped 1→2 in v2.0.0, 2→3 in v2.0.3; clients and servers must share the same wire VERSION; necessary but, since v2.13, not sufficient: a client also refuses a server that gives no proof at the handshake, see section 27) |
| 2 | 1 | PacketType | See below |
| 3 | 1 | Flags | Bit 0 = PTT active; bit 1 = `AUDIO_WIDEBAND` (16 kHz Opus payload); bit 2 = `HELD_BY_OTHER`; bit 3 = `SERVER_RELEASED`; bits 4-5 = which transmitter a `PttDenied` is about; bits 6-7 spare |

### Packet Types

#### Audio Packet (0x01): variable length

Carries encoded Opus audio + PTT status. Sent 50 times per second (every 20ms).

| Offset | Size | Field | Description |
|--------|------|-------|-------------|
| 0-3 | 4 | Header | Magic, version, type=0x01, flags |
| 4-7 | 4 | Sequence | Incrementing sequence number (u32, wrapping) |
| 8-11 | 4 | Timestamp | Milliseconds since start (u32) |
| 12-13 | 2 | OpusLen | Length of opus data in bytes (u16) |
| 14+ | N | OpusData | Opus-encoded audio |

**Total:** 14 + N bytes (typically ~40-60 bytes at 12.8 kbps narrowband, ~60-80 bytes at wideband)

PTT-only packets (without audio) have OpusLen=0 and are used for PTT burst on state change.

#### AudioRx2 (0x0E)

RX2 audio from the second receiver. Same binary format as Audio.

#### AudioYaesu (0x16)

Yaesu FT-991A audio stream. Same binary format as Audio.

#### Heartbeat (0x02): 16-52 bytes

Periodically (every 500ms) sent by client for connection monitoring and RTT measurement.

| Offset | Size | Field | Description |
|--------|------|-------|-------------|
| 0-3 | 4 | Header | Magic, version, type=0x02, flags |
| 4-7 | 4 | Sequence | Heartbeat sequence number (u32) |
| 8-11 | 4 | LocalTime | Client timestamp in ms (u32) |
| 12-13 | 2 | RTT | Last measured RTT in ms (u16) |
| 14 | 1 | LossPercent | Estimated packet loss % (u8) |
| 15 | 1 | JitterMs | Estimated jitter in ms (u8) |
| 16-19 | 4 | Capabilities | Client capability flags (u32, optional) |
| 20-51 | 32 | VersionTag | Version and build of the sender (optional; since v2.13) |

Backward compatible: old clients without capabilities (16 bytes) are accepted.

#### HeartbeatAck (0x03): 12-54 bytes

Server response to Heartbeat. Echoes the client's timestamp back for RTT calculation.

| Offset | Size | Field | Description |
|--------|------|-------|-------------|
| 0-3 | 4 | Header | Magic, version, type=0x03, flags |
| 4-7 | 4 | EchoSequence | Echoed heartbeat sequence |
| 8-11 | 4 | EchoTime | Echoed client timestamp |
| 12-15 | 4 | Capabilities | The server's capabilities (u32, optional) |
| 16-19 | 4 | StateFlags | `ServerStateFlags` bitfield (u32, optional; advertised via capability bit 3) |
| 20-21 | 2 | SubscriptionMask | The subscriptions the server holds for this client (optional; since v2.13) |
| 22-53 | 32 | VersionTag | Version and build of the server (optional; since v2.13) |

Backward compatible: an older server sends only 12-16 bytes (no StateFlags); a client that reads a missing field treats it as zero. (A server from before v2.13 no longer gets past the handshake, section 27; this still describes how a short ack is read.)

**Capability flags:**

| Bit | Name | Description |
|-----|------|-------------|
| 0 | WIDEBAND_AUDIO | 16kHz wideband Opus (not set or read by any current build) |
| 1 | SPECTRUM | Spectrum/waterfall data (not set or read by any current build) |
| 2 | RX2 | RX2/VFO-B dual receiver (not set or read by any current build) |
| 3 | REPORTS_STATE_FLAGS | Server fills the HeartbeatAck StateFlags field (e.g. `SINGLE_RECEIVER`) |
| 4 | FINE_SPECTRUM_VIEW | Server takes `SpectrumPanFine`, `Rx2SpectrumPanFine`, `VrxSpectrumSpanFine` and `VrxSpectrumSpanFine2`; the client sends them only then (2.13.1) |
| 5 | SIGNED_AGC_GAIN | Server reads `AgcGain` and `Rx2AgcGain` as signed dB (i16); the client sends a gain below 0 dB only then, an older server would read -10 as 120 (2.14.2) |
| 6 | BUFFER_VIEW | From the server: it sends the live buffer view (`BufferView`). From the client, in its heartbeat: it wants the view now; the server sends to a client only while its last heartbeat in the past 2 s said so (2.14.2) |
| 7 | RX_BUFFER_VIEW | From the client only, in its heartbeat, beside bit 6: it also wants the receive buffer (`RxBufferView`). The server sends it to a client only while its last heartbeat in the past 2 s said so; a client that sets only bit 6 gets no `RxBufferView` (2.14.2) |

The server sets bits 3 to 6 whatever the client sends; it does not set bit 7, which comes from the client only. A client sets bits 6 and 7 together while it draws the buffer view. Bits 0-2 are not set or read by any current build. The client reads each bit on its own, and a bit it does not know it ignores.

#### Control Packet (0x04): 7 bytes

Sends control commands (bidirectional).

| Offset | Size | Field | Description |
|--------|------|-------|-------------|
| 0-3 | 4 | Header | Magic, version, type=0x04, flags |
| 4 | 1 | ControlId | Control type (see below) |
| 5-6 | 2 | Value | Value (u16) |
| 7-10 | 4 | Seq | Sequence number (u32), client -> server only (since v2.13, optional) |

**Acknowledged controls (since v2.13).** A client of v2.13 appends a sequence number, making
the packet 11 bytes (`YaesuControl` 0x2C: 12). A server of v2.13 answers every numbered control
with `ControlAck` (0x37, header + the sequence number, u32) and applies it only if the number is
newer than the last one it applied for the same control: a late copy of "PTT on" that arrives
after "off" is not applied. An act (a VFO swap, the V/M button, a raw Yaesu button, a clarifier step, a read or write of
memories or menus, a diversity auto-null) is not ordered: each number is done once, in whatever order it
arrives. The client repeats a control the server has not acknowledged (first after 1.5 round
trips, between 100 and 500 ms, then doubling; at most four repeats, so it gives up after 1.5 to
7.5 s), and only once
the server of this session has acknowledged at least one control. An older server reads the
first 7 (8) bytes and never acknowledges, so nothing is repeated to it; an older client sends no
number and is served as before.

**ControlId values (Thetis RX1):**

| ID | Name | Values | TCI command |
|----|------|--------|-------------|
| 0x01 | Rx1AfGain | 0-100 | `volume` / `rx_volume:0,0,dB` |
| 0x02 | PowerOnOff | 0/1 | `start;` / `stop;` |
| 0x03 | TxProfile | 0-99 | `tx_profile_ex` push + set |
| 0x04 | NoiseReduction | 0-4 (0=off, 1=NR1..4=NR4) | `rx_nr_enable_ex:0,enabled,level` |
| 0x05 | AutoNotchFilter | 0/1 | `rx_anf_enable:0,bool` |
| 0x06 | DriveLevel | 0-100 | `drive:0,level` |
| 0x0D | ThetisStarting | 0/1 | `start;` / `stop;` |
| 0x1E | MonitorOn | 0/1 | `mon_enable:bool` |
| 0x1F | ThetisTune | 0/1 | `tune:0,bool` |

**ControlId values (Spectrum):**

| ID | Name | Values | Description |
|----|------|--------|-------------|
| 0x07 | SpectrumEnable | 0/1 | Spectrum on/off per client |
| 0x08 | SpectrumFps | 5-30 | Frame rate |
| 0x09 | SpectrumZoom | 10-10240 | Zoom level (value/10 = factor, e.g. 320=32x) |
| 0x0A | SpectrumPan | 0-10000 | Pan position ((pan+0.5)x10000, 5000=center) |
| 0x0B | FilterLow | signed Hz | Filter low cut (i16 as u16) |
| 0x0C | FilterHigh | signed Hz | Filter high cut (i16 as u16) |
| 0x1A | SpectrumMaxBins | 64-32768 | Max bins per packet (0=default 8192) |
| 0x1C | SpectrumFftSize | 0, 32-512 | FFT size in K (0 = auto); the server runs the next power of two, at most `MAX_FFT_SIZE_K` (512K). Receiver-wide, for every client |
| 0x1D | SpectrumBinDepth | 8/16 | Bin depth: 8=u8 (1 byte/bin), 16=u16 (2 bytes/bin) |

**ControlId values (RX2/VFO-B):**

| ID | Name | Values | Description |
|----|------|--------|-------------|
| 0x0E | Rx2Enable | 0/1 | RX2 on/off |
| 0x0F | Rx2AfGain | 0-100 | RX2 AF volume: TCI `rx_volume:1,0,dB` |
| 0x10 | Rx2SpectrumZoom | 10-10240 | Zoom |
| 0x11 | Rx2SpectrumPan | 0-10000 | Pan |
| 0x12 | Rx2FilterLow | signed Hz | RX2 filter low |
| 0x13 | Rx2FilterHigh | signed Hz | RX2 filter high |
| 0x14 | VfoSync | 0/1 | VFO-B follows VFO-A |
| 0x15 | Rx2SpectrumEnable | 0/1 | RX2 spectrum |
| 0x16 | Rx2SpectrumFps | 5-30 | RX2 spectrum FPS |
| 0x17 | Rx2NoiseReduction | 0-4 | RX2 NR level |
| 0x18 | Rx2AutoNotchFilter | 0/1 | RX2 ANF |
| 0x19 | VfoSwap | trigger | VFO A<->B swap: TCI `vfo_swap_ex` |
| 0x1B | Rx2SpectrumMaxBins | 64-32768 | RX2 max bins |
| 0x3D | DdcSampleRateRx1 | kHz (e.g. 384) | Per-RX DDC rate (stock `iq_samplerate`, fork `ddc_sample_rate_ex`) |
| 0x3E | DdcSampleRateRx2 | kHz | Per-RX DDC rate RX2 |
| 0x9C | DdcCentreRx1 | kHz, rounded (0 = unknown) | Server → client: the RX1 DDC centre the server's VRX uses; also without the full-band spectrum (build 231) |
| 0x9D | DdcCentreRx2 | kHz | Same for RX2 |
| 0x9E | SpectrumPanFine | 0-65534 (32767 = centre) | RX1 pan in steps of 1/65534 of the receiver (6 Hz at 384 kHz). Sent beside `SpectrumPan`; once it arrives the coarse one of that session is ignored (2.13.1) |
| 0x9F | Rx2SpectrumPanFine | 0-65534 | Same for RX2; the flag that ignores the coarse pan is one for both receivers |
| 0x3F | Rx2SpectrumFftSize | 0, 32-512 | Same for RX2 |

**ControlId values, TCI Controls (v0.5.3):**

| ID | Name | Values | TCI command |
|----|------|--------|-------------|
| 0x30 | AgcMode | 0-5 (off/long/slow/med/fast/custom) | `agc_mode` |
| 0x31 | AgcGain | -20..120 dB (i16 as u16) | `agc_gain` |
| 0x32 | RitEnable | 0/1 | `rit_enable` |
| 0x33 | RitOffset | i16 as u16 (Hz) | `rit_offset` |
| 0x34 | XitEnable | 0/1 | `xit_enable` |
| 0x35 | XitOffset | i16 as u16 (Hz) | `xit_offset` |
| 0x36 | SqlEnable | 0/1 | `sql_enable` |
| 0x37 | SqlLevel | 0-140 (-140..0 dB on TCI) | `sql_level` |
| 0x38 | NoiseBlanker | 0/1 | `rx_nb_enable` |
| 0x39 | CwKeyerSpeed | 1-60 WPM | `cw_keyer_speed` |
| 0x3A | VfoLock | 0/1 | `vfo_lock` |
| 0x3B | Binaural | 0/1 | `rx_bin_enable` |
| 0x3C | ApfEnable | 0/1 | `rx_apf_enable` |

**ControlId values (Diversity):**

| ID | Name | Values | Description |
|----|------|--------|-------------|
| 0x40 | DiversityEnable | 0/1 | Diversity on/off |
| 0x41 | DiversityRef | 0=RX2, 1=RX1 | Reference source |
| 0x42 | DiversitySource | 0=RX1+RX2, 1=RX1, 2=RX2 | RX source |
| 0x43 | DiversityGainRx1 | gain x1000 | E.g. 2500 = 2.500 |
| 0x44 | DiversityGainRx2 | gain x1000 | E.g. 2500 = 2.500 |
| 0x45 | DiversityPhase | phase x100 + 18000 | 18000=0deg, 0=-180deg, 36000=+180deg |
| 0x46 | DiversityRead | trigger | Read diversity state from Thetis |
| 0x47 | DiversityGainMulti | 100-1000 (×100, = 1.00..10.00) | Diversity gain multiplier (`diversity_gain_multi_ex`, fork-only) |
| 0x48 | AgcAutoRx1 | 0/1 | AGC auto mode RX1 |
| 0x49 | AgcAutoRx2 | 0/1 | AGC auto mode RX2 |
| 0x4A | DiversityAutoNull | 1=start | Start Smart auto-null (Thetis-side) |

**ControlId values (RX2 TCI Controls):**

| ID | Name | Values | TCI command |
|----|------|--------|-------------|
| 0x50 | Rx2AgcMode | 0-5 | `agc_mode` rx=1 |
| 0x51 | Rx2AgcGain | -20..120 dB (i16 as u16) | `agc_gain` rx=1 |
| 0x52 | Rx2SqlEnable | 0/1 | `sql_enable` rx=1 |
| 0x53 | Rx2SqlLevel | 0-140 (-140..0 dB on TCI) | `sql_level` rx=1 |
| 0x54 | Rx2NoiseBlanker | 0/1 | `rx_nb_enable` rx=1 |
| 0x55 | Rx2Binaural | 0/1 | `rx_bin_enable` rx=1 |
| 0x56 | Rx2ApfEnable | 0/1 | `rx_apf_enable` rx=1 |
| 0x57 | Rx2VfoLock | 0/1 | `vfo_lock` rx=1 |

**ControlId values, Extra Controls (v0.6.x):**

| ID | Name | Values | Description |
|----|------|--------|-------------|
| 0x58 | TuneDrive | 0-100 | Tune drive level |
| 0x59 | MonitorVolume | dB (i8 as u16, typ. -40..0) | Monitor volume |
| 0x5A | Mute | 0/1 | Master mute |
| 0x5B | RxMute | 0/1 | RX mute |
| 0x5C | ManualNotchFilter | 0/1 | Manual notch filter RX1 |
| 0x5D | RxBalance | -40..+40 (i8 as u16) | RX audio balance |
| 0x5E | CwKey | 0/1 | CW key down/up |
| 0x5F | CwMacroStop | trigger | Stop CW macro |
| 0x60 | Rx2ManualNotchFilter | 0/1 | Manual notch filter RX2 |
| 0x61 | ThetisSwr | SWR x100 | SWR broadcast during TX (e.g. 150 = 1.50:1) |
| 0x62 | AudioMode | 0-2 | Audio routing (0=Mono, 1=Binaural, 2=Split) |
| 0x63 | AllowZoomBelow2x | 0/1 | Per-client setup checkbox for sub-2× zoom (smear trade-off; used by `auto_recenter_ex`) |

**ControlId values (Yaesu):**

| ID | Name | Values | Description |
|----|------|--------|-------------|
| 0x20 | YaesuEnable | 0/1 | Yaesu audio+state stream |
| 0x21 | YaesuPtt | 0/1 | Reserved: a server ignores it; a Yaesu's PTT is the flag on its `AudioYaesu` packets |
| 0x22 | YaesuFreq | - | Uses FrequencyPacket format |
| 0x23 | YaesuMicGain | gain x100 | Legacy: a Yaesu mic gain on the server (200 = 2.0x); a current client does not send it |
| 0x24 | YaesuMode | mode nr | Operating mode |
| 0x25 | YaesuReadMemories | 0 = read the radio now, 1 = the server copy will do | Read all memories |
| 0x26 | YaesuRecallMemory | 1-117 | Memory channel recall (991A 1-117 incl. PMS; FTX-1 5-digit) |
| 0x27 | YaesuWriteMemories | trigger | Write all memories |
| 0x28 | YaesuSelectVfo | 0=A, 1=B, 2=swap, 3=V/M (toggle VFO/memory) | VFO selection |
| 0x29 | YaesuSquelch | 0-255 | Squelch level |
| 0x2A | YaesuRfGain | 0-255 | RF gain |
| 0x2B | YaesuRadioMicGain | 0-100 | Radio mic gain (not ThetisLink TX gain) |
| 0x2C | YaesuRfPower | 0-100 | RF power |
| 0x2D | YaesuButton | button ID | Raw CAT button |
| 0x2E | YaesuReadMenus | 0 = read the radio now, 1 = the server copy will do | Read all 153 EX menu items |
| 0x2F | YaesuSetMenu | menu nr | Set EX menu item |

Control packets are **bidirectional**: client->server sends changes, server->client broadcasts current state.

#### Disconnect Packet (0x05): 4 bytes

Clean disconnect. Header only, no payload.

#### PttDenied Packet (0x06): 4 bytes

Server -> client, header only: one refusal, about one transmitter. Both the
reason and the transmitter ride in the flags byte.

- **Bit 3, `SERVER_RELEASED`: why.** Clear: another client holds this
  transmitter. Set: the server let go of it itself, because the radio stopped
  or its TX time-out timer was about to fire. The client has to tell the two
  apart. A held key may keep asking in the first case, because its turn comes;
  in the second it has to be released first, or it walks straight back into the
  same time-out.
- **Bits 4-5, which transmitter.** 0 = not stated, 1 = Thetis, 2 = radio 1,
  3 = radio 2. A server from before this existed sends zeroes; the client then
  falls back to assuming the refusal is about everything it is currently asking
  for, which is what it did before. That fallback is exact with one transmitter
  keyed and too broad with more, which is why the bits exist.

The packet keeps its four bytes and the protocol version is unchanged, so a
peer on either side that does not know these bits is unaffected: unknown flag
bits are ignored, and the version byte is compared exactly.

Thetis refusals are throttled to one per second per client for as long as the
request keeps arriving. Thetis PTT rides on the audio packets, so answering
every refused one is fifty a second.

#### Frequency Packet (0x07): 12 bytes

Bidirectional: server->client (readback) and client->server (set).

| Offset | Size | Field | Description |
|--------|------|-------|-------------|
| 0-3 | 4 | Header | Magic, version, type=0x07, flags |
| 4-11 | 8 | FrequencyHz | VFO-A frequency in Hz (u64) |

#### FrequencyRx2 (0x0F): 12 bytes

Same format as Frequency, for VFO-B.

#### FrequencyYaesu (0x18): 12 bytes

Same format, for Yaesu frequency setting.

#### Mode Packet (0x08): 5 bytes

Bidirectional. Mode values: 00=LSB, 01=USB, 05=FM, 06=AM (Thetis ZZMD values).

| Offset | Size | Field | Description |
|--------|------|-------|-------------|
| 0-3 | 4 | Header | Magic, version, type=0x08, flags |
| 4 | 1 | Mode | Operating mode (u8) |

#### ModeRx2 (0x10): 5 bytes

Same format, for RX2 mode.

#### S-meter Packet (0x09): 6 bytes

Server->client. Since wire VERSION 3 the `Level` field is a **signed i16 in deci-units**: on RX it is dBm×10 (e.g. -73 dBm → S9 → value -730); during TX it is forward power in watts×10. The client maps dBm to the 0-228 S-meter display scale (S0=0, S9=108, S9+60=228). (Before VERSION 3 this was an unsigned 0-260 display value.)

| Offset | Size | Field | Description |
|--------|------|-------|-------------|
| 0-3 | 4 | Header | Magic, version, type=0x09, flags |
| 4-5 | 2 | Level | S-meter level (dBm×10) or TX power (W×10): **signed i16** |

Since v2.14.2 the server sets `RADIO_ON_AIR` (0x80) in the header's flags byte while the radio is on the air, also for an over on the radio software itself or a TUNE; the client then does not count the receive audio that is missing as loss. It holds for every kind of S-meter packet. An older client ignores the bit.

#### SmeterRx2 (0x11): 6 bytes

Same format, RX2 S-meter.

#### Spectrum Packet (0x0A): 18 + N bytes

Server->client. Spectrum data centered on VFO frequency (DDC I/Q mode). Number of bins is dynamic per client (depending on screen resolution x zoom).

| Offset | Size | Field | Description |
|--------|------|-------|-------------|
| 0-3 | 4 | Header | Magic, version, type=0x0A, flags |
| 4-5 | 2 | Sequence | Frame sequence number (u16, wrapping) |
| 6-7 | 2 | NumBins | Number of spectrum bins (u16, 512-32768) |
| 8-11 | 4 | CenterFreqHz | Center frequency in Hz (u32) |
| 12-15 | 4 | SpanHz | Span in Hz (u32, = DDC sample rate) |
| 16 | 1 | RefLevel | Reference level dBm (i8) |
| 17 | 1 | DbPerUnit | Bin depth: 1=u8 (1 byte/bin), 2=u16 (2 bytes/bin) |
| 18+ | NxB | Bins | Log power values (u8: 0-255 or u16: 0-65535, maps -150...-30 dB) |

**Dynamic bins:** Desktop client automatically calculates `screen_width x zoom` (range 512-32768). Server extracts the correct number of bins from the FFT smoothed buffer per client.

#### FullSpectrum (0x0B) / FullSpectrumRx2 (0x13)

Full DDC spectrum row for waterfall history. Same format as Spectrum.

#### SpectrumRx2 (0x12)

RX2 spectrum data. Same format as Spectrum.

#### EquipmentStatus (0x0C): variable length

Server -> client, every 200ms. Status of external device.

| Field | Type | Description |
|-------|------|-------------|
| device_type | u8 | DeviceType enum |
| switch_a | u8 | Device-specific |
| switch_b | u8 | Device-specific |
| connected | bool | Hardware online |
| labels | Option\<String\> | Comma-separated extra data |

#### EquipmentCommand (0x0D): variable length

Client -> server. Command to external device.

| Field | Type | Description |
|-------|------|-------------|
| device_type | u8 | Target device |
| command_id | u8 | Command (device-specific) |
| data | Vec\<u8\> | Parameters (variable length) |

#### Spot (0x14): variable length

DX cluster spot (server -> client).

#### TxProfiles (0x15): variable length

TX profile list with names (server -> client).

#### YaesuState (0x17): variable length

Yaesu radio state (server -> client).

#### YaesuMemoryData (0x19): variable length

Yaesu memory data (server -> client, tab-separated text).

#### AudioBinR (0x1A): [deprecated]

Binaural right channel audio. Replaced by AudioMultiCh (0x1B).

#### AudioMultiCh (0x1B): variable length

Multi-channel audio: bundles 1-4 mono Opus frames in a single UDP packet. Perfect sync: all channels share a sequence number and timestamp.

| Offset | Size | Field | Description |
|--------|------|-------|-------------|
| 0-3 | 4 | Header | Magic, version, type=0x1B, flags |
| 4-7 | 4 | Sequence | Incrementing sequence number (u32, wrapping) |
| 8-11 | 4 | Timestamp | Milliseconds since start (u32) |
| 12 | 1 | ChannelCount | Number of channels (1-4) |
| 13+ | variable | Channels | Per channel: channel_id(1) + opus_len(2) + opus_data(N) |

**Channel IDs:**

| ID | Channel | Description |
|----|---------|-------------|
| 0 | RX1 | RX1 mono (or RX1-L with binaural) |
| 1 | BinR | RX1-R binaural right (only present when BIN on) |
| 2 | RX2 | RX2 mono |
| 3 | Yaesu | Reserved for future bundling |

**Per-client filtering:** Server sends all channels, client filters based on platform and audio routing mode. Android receives only CH0 (RX1) by default.

#### Authentication Packets

| Type ID | Name | Direction | Payload |
|---------|------|-----------|---------|
| 0x30 | AuthChallenge | Server -> Client | 16-byte nonce |
| 0x31 | AuthResponse | Client -> Server | 32-byte HMAC, plus the client's 16-byte nonce (since v2.13) |
| 0x32 | AuthResult | Server -> Client | 1 byte: 0=rejected, 1=accepted, 2=totp_required, plus a 32-byte server proof (since v2.13) |
| 0x33 | TotpChallenge | Server -> Client | (no payload, signals TOTP input) |
| 0x34 | TotpResponse | Client -> Server | 2-byte length + UTF-8 TOTP code (6 digits) |
| 0x37 | ControlAck | Server -> Client | 4-byte sequence number of a numbered control (since v2.13; see Control Packet) |
| 0x38 | PunchOffer | Client -> Server | the client's public address: family (4 or 6), address, port u16 (since v2.13; only inside QUIC, for a direct connection through punching) |
| 0x39 | PunchReady | Server -> Client | the address the server punched from, same layout (since v2.13; only inside QUIC) |
| 0x3A | PunchLocal | Server -> Client | the server's own port at its local address, behind the same router, same layout; the answer to an offer instead of a punch (since v2.13; only inside QUIC) |
| 0x3B | BufferView | Server -> Client | ten times a second to a client that asks for it (capability bit 6), for each transmit chain while it plays out (nothing between overs): the transmit chain (0 the radio software, Thetis or hpsdr-rs; 1 radio 1; 2 radio 2), the highest target and depth of the server's jitter buffer in 20 ms frames, the highest lead of the ring towards the radio in ms (0xFFFF: none), and running counts (let go in a pause, by the fallback, thrown above the cap); 21 bytes (since 2.14.2) |
| 0x3C | RxBufferView | Server -> Client | the server's receive buffer for the same view, where the audio waits until a 20 ms frame is full; ten times a second to a client that asks for it (capability bit 7), also while nobody transmits: the source (0 the radio software, Thetis or hpsdr-rs; 1 radio 1; 2 radio 2) and the highest fill of the interval in ms (u16, big-endian). A source with nothing measured in the interval sends nothing; today only the radio software's receive path is measured (source 0). 7 bytes (since 2.14.2) |

### Protocol additions (v2.2.0)

Wire protocol `VERSION` stays **3** in v2.2.0: the VRX and second-radio features are **purely additive**. The new packet types reuse the previously-unused `0x21`–`0x29` range and (the actual backward-compatibility guarantee) are sent only to clients that explicitly subscribe (per-client gating, see below), so a v2.1.x peer never receives them in the first place. No existing packet layout changed, so a v2.1.x client and a v2.2.0 server interoperate fully.

#### New packet types

| ID | Name | Direction | Layout / notes |
|----|------|-----------|----------------|
| 0x21 | AudioVrx | Server -> Client | VRX audio. `header(4) + sequence(4) + timestamp(4) + vrx_id(1) + opus_len(2) + opus_data(N)` = 15 + N bytes. `vrx_id` multiplexes VRX1/VRX2 on the same socket. Narrowband (8 kHz) or wideband (16 kHz) via the header `AUDIO_WIDEBAND` flag. |
| 0x22 | FrequencyVrx | Client -> Server | VRX absolute listen frequency. `header(4) + vrx_id(1) + frequency_hz(8)` = 13 bytes. The server computes the bin offset relative to the current DDC center. |
| 0x23 | SpectrumVrx1 | Server -> Client | VRX1 high-resolution extracted spectrum view. Same layout as `Spectrum` (0x0A). |
| 0x24 | SpectrumVrx2 | Server -> Client | VRX2 high-resolution extracted spectrum view. Same layout as `Spectrum`. |
| 0x25 | AudioYaesu2 | Server -> Client | Slot-1 (second radio) audio. Byte-identical layout to `AudioYaesu` (0x16). |
| 0x26 | YaesuState2 | Server -> Client | Slot-1 radio state. Byte-identical layout to `YaesuState` (0x17). |
| 0x27 | FrequencyYaesu2 | Client -> Server | Slot-1 frequency set. Byte-identical layout to `FrequencyYaesu` (0x18). |
| 0x28 | YaesuMemoryData2 | Server -> Client | Slot-1 memory data (tab-separated text). Same layout as `YaesuMemoryData` (0x19). |
| 0x29 | RadioInfo | Server -> Client | Per-radio model info: `slot(1) + model(1)` (model 0 = FT-991A, 1 = FTX-1). Lets a dual-radio-aware client label the panels correctly. Kept as a separate packet so the byte-identical slot-0 `YaesuState` stays unchanged. |

#### New ControlId values

The second-radio controls mirror the slot-0 Yaesu controls (`0x20`–`0x2F`) on the free range `0x80`–`0x8F`; the VRX controls live on `0x67`–`0x74`. Three earlier-reserved IDs are also now in use.

| ID | Name | Values | Description |
|----|------|--------|-------------|
| 0x66 | ThetisWidebandAudio | 0/1 | RX audio bandwidth: 0 = narrowband 8 kHz (default), 1 = wideband 16 kHz. No capability bit gates it: a server that does not know it stays narrowband. |
| 0x67 | VrxEnable | 0/1 | VRX1 enable + **audio-subscription gate**. When 1, server runs the channelizer on RX1 IQ and streams VRX audio. |
| 0x68 | VrxMode | 0=USB, 1=LSB, 2=AM, 3=SAM, 4=FM | VRX1 demod mode |
| 0x69 | VrxVolume | volume x100 (0..200) | VRX1 mix volume (applied client-side at mix time) |
| 0x6A | VrxEnable2 | 0/1 | VRX2 enable + audio-subscription gate (RX2 IQ + VFO-B) |
| 0x6B | VrxMode2 | 0=USB, 1=LSB, 2=AM, 3=SAM, 4=FM | VRX2 demod mode |
| 0x6C | VrxVolume2 | volume x100 | VRX2 mix gain (client-side) |
| 0x6D | VrxFilterLow | signed Hz (i16 as u16) | VRX1 SSB filter low edge |
| 0x6E | VrxFilterHigh | signed Hz | VRX1 SSB filter high edge |
| 0x6F | VrxFilterLow2 | signed Hz | VRX2 SSB filter low edge |
| 0x70 | VrxFilterHigh2 | signed Hz | VRX2 SSB filter high edge |
| 0x71 | VrxSpectrumEnable | 0/1 | VRX1 high-res spectrum extraction + spectrum-subscription gate |
| 0x72 | VrxSpectrumEnable2 | 0/1 | VRX2 high-res spectrum extraction gate |
| 0x73 | VrxSpectrumSpanKhz | kHz (u16) | VRX1 high-res spectrum window width |
| 0x74 | VrxSpectrumSpanKhz2 | kHz (u16) | VRX2 high-res spectrum window width |
| 0xA0 | VrxSpectrumSpanFine | 25 Hz steps (u16) | VRX1 window width, beside `VrxSpectrumSpanKhz`: in whole kHz the VRX stopped zooming at the DDC rate / 1000 (2.13.1) |
| 0xA1 | VrxSpectrumSpanFine2 | 25 Hz steps (u16) | Same for VRX2 |
| 0xA2 | Rx2StateEnable | 0/1 | RX2 state subscription (frequency, mode, S-meter, controls) without its audio or spectrum, as `YaesuStateEnable`; default off. An older server ignores it (2.15.0) |
| 0xA3 | TunePower | tenths of a watt | Server → client: the forward power while the radio software tunes, apart from the S-meter packet. Only to a client with capability bit 8 (`TUNE_POWER`) (2.15.0) |
| 0x80 | Yaesu2Enable | 0/1 | Slot-1 stream enable + **slot-1 subscription gate**. Mirror of `YaesuEnable` (0x20). |
| 0x81..0x8F | Yaesu2Ptt … Yaesu2SetMenu | (per slot-0 mirror) | 1:1 mirror of slot-0 Yaesu controls `0x21`–`0x2F` (PTT, freq, mic gain, mode, memory read/recall/write, VFO select, squelch, RF gain, radio mic gain, RF power, raw button, read/set EX menu). |

#### Per-client subscription gating

The new packet types are **never broadcast to every client**: each is sent only to clients that explicitly opted in, using the same mechanism that gates the second radio:

- **VRX audio** (`AudioVrx`): a client only receives it after sending `VrxEnable` (VRX1) or `VrxEnable2` (VRX2) with value 1. Server-side `SessionManager::vrx_audio_addrs(ch)` filters the broadcast list to subscribed, authenticated clients only.
- **VRX high-res spectrum** (`SpectrumVrx1/2`): gated by `VrxSpectrumEnable` / `VrxSpectrumEnable2` via `vrx_spectrum_addrs(ch)`.
- **Second radio** (`AudioYaesu2` / `YaesuState2` / `YaesuMemoryData2`): gated by `Yaesu2Enable` (default off) via `yaesu2_addrs()`, exactly as slot-0 Yaesu uses `YaesuEnable` + `yaesu_addrs()`.

Because the default for every gate is **off**, a v2.1.x client (which never sends `VrxEnable*` / `Yaesu2Enable`) receives none of the `0x21`–`0x29` packet types: no parse errors, no log spam, no wasted bandwidth.

### Additional message and control types (reference)

The following additive types were introduced across v2.0.3–v2.4.2 and are gated/negotiated per client; they are listed here for completeness alongside the main tables above.

**Server → client packet types:**

| ID | Name | Notes |
|----|------|-------|
| 0x1C | SmeterSig | RX1 S-meter "Sig" (peak-hold) source. Same 6-byte layout as `S-meter` (0x09); which sources stream is selected by `SmeterSources` (0x64). |
| 0x1D | SmeterMaxBin | RX1 S-meter "MaxBin" (strongest FFT bin) source. |
| 0x1E | SmeterRx2Sig | RX2 "Sig" source. |
| 0x1F | SmeterRx2MaxBin | RX2 "MaxBin" source. |
| 0x20 | AmplitecPowerTable | Amplitec per-band power-cap table push (`AmplitecPowerTablePacket`, SIZE 22). |
| 0x2A | FrequencyVrxActual | Actual VRX listen frequency after snapping / SAM auto-tune (server echo, per `vrx_id`). |
| 0x2B | TxFilterBand | TX modulation-filter band (low/high edges) push (`TxFilterBandPacket`, SIZE 12). |
| 0x2C | YaesuControl | Typed Yaesu control channel (SIZE 8; 12 with a sequence number from a v2.13 client, see Control Packet). |
| 0x2D | YaesuFeature | Yaesu DSP feature-state snapshot (toggles/levels/freqs; SIZE 33). |
| 0x2E | YaesuPresence | Yaesu radio presence (configured + active) per slot, plus a port-trouble code per slot: 0 = nothing to report, 1 = the COM port is held by another program, 2 = the COM port does not exist (SIZE 11; the two trouble bytes are additive; an older peer's 8-byte form reads as trouble 0, its 10-byte form as configured = present and not set). Byte 10: bit 0/1 = slot configured, bit 2 = the radios' receive levels are set by the installation guide, so clients use the small receive correction (2.13.1; an older server reads as not set), bit 3 = the server applies each radio's receive gain itself, so a client adds no correction of its own (2.14.2; an older server reads as not, and the client then corrects as before). A server that sets bit 3 always sets bit 2: an older client, which does not read bit 3, then puts only the small correction on top of the server's gain. |

**Control values (client ↔ server):**

| ID | Name | Values | Description |
|----|------|--------|-------------|
| 0x64 | SmeterSources | bitmask | Which S-meter source packets (Sig / Avg / MaxBin) the server streams. |
| 0x65 | DxSpotsEnabled | 0/1 | Per-client DX-cluster spot stream on/off (default on). |
| 0x75 | VrxAudioRate | 0=NB,1=WB,2=Auto | VRX1 audio-bandwidth mode. |
| 0x76 | VrxSamAutoTune | 0/1 | VRX1 SAM auto-tune-to-carrier. |
| 0x77 | VrxSamAutoTune2 | 0/1 | VRX2 SAM auto-tune-to-carrier. |
| 0x78 | TxFilterLow | Hz (u16) | TX modulation-filter low edge. |
| 0x79 | TxFilterHigh | Hz (u16) | TX modulation-filter high edge. |
| 0x7A | VrxAudioRate2 | 0=NB,1=WB,2=Auto | VRX2 audio-bandwidth mode. |
| 0x90 | ThetisTxeq | 0/1 | Bypass/restore Thetis TX-EQ during recorded-audio playback. |

### Protocol additions (v2.5.0)

Wire protocol `VERSION` stays **3** in v2.5.0. The additions are (a) two trailing fields on the existing `YaesuState` packet, (b) five new `ControlId` values, and (c) one heartbeat state-flag bit. All are additive and interoperate with any v2.4.x peer.

#### `YaesuState` (0x17) trailing fields

`YaesuStatePacket` gained two trailing fields, deserialised with per-field length guards (`if buf.len() > pos`), so a shorter v2.4.x packet still parses and the missing fields default to zero/false:

| Field | Type | Meaning |
|-------|------|---------|
| `hi_swr` | bool (u8) | High-SWR alarm state. Both radios via their own Hi-SWR flag: FT-991A via `RI0` (FT-991A CAT OM 1711-D), FTX-1 via the `RI` P2 flag (see §Yaesu). Drives the client-side warning beep. |
| `tx_power_max` | u8 | Radio's maximum TX power for the current band (0 = unknown). Read from the HF/50/144/430-MHz max-power EX menus at connect; the client clamps the TX-power slider range to it. |

`YaesuState2` (0x26, slot 1) carries the identical layout.

#### New ControlId values

| ID | Name | Values | Description |
|----|------|--------|-------------|
| 0x91 | Rx1Enable | 0/1 | RX1 audio subscription on/off. **Default on** on the server, so an older client that never sends it keeps receiving RX1 audio. A client using only VRX sets it to 0 to stop the RX1 audio stream (bandwidth saving). This is the mechanism behind the per-channel independent-audio feature. |
| 0x92 | YaesuStateEnable | 0/1 | Slot-0 **state/control** subscription, independent of audio. When 1 the client receives `YaesuState` + memory + feature pushes **without** the audio stream: the "mute audio, keep the control window live" split. |
| 0x93 | Yaesu2StateEnable | 0/1 | Slot-1 mirror of `YaesuStateEnable`. |
| 0x94 | YaesuPowerOnOff | 0/1 | Slot-0 power/standby. 1 → CAT `PS1;` (on), 0 → `PS0;` (standby). FT-991A only; the FTX-1 drops its USB link on power-off, so the client exposes this for the 991A only. |
| 0x95 | Yaesu2PowerOnOff | 0/1 | Slot-1 mirror of `YaesuPowerOnOff`. |
| 0x96 | YaesuCatMonitor | - | **Reserved, no-op.** Added and withdrawn within the v2.7.0 cycle: the CAT monitor is a diagnostic (it turns Auto Information on and multiplies the server log), reached with `THETISLINK_CAT_MONITOR=1` on the server instead. The server accepts and ignores the id. **Do not reuse this byte**: a v2.7.0-era client may still send it. |
| 0x97 | YaesuReadMemoryTones | slot | Read the CTCSS/DCS tone of every memory channel that has a tone mode. A tone is a current-channel setting, so the radio steps through those channels and returns; an explicit action, never part of the ordinary memory read. Value = slot (0 = radio 1, 1 = radio 2). |
| 0x98 | FullSpectrumEnabled | 0/1 | Send the full-DDC spectrum row alongside the extracted view. **Default on** on the server, so a v2.6.x server that does not know the id keeps its previous behaviour and an older client keeps receiving the row. Off roughly halves the spectrum bandwidth per receiver chain. See [Shared full-band row](#shared-full-band-row-v270). |
| 0x99 | VrxSpectrumPan | signed, 10 Hz steps (i16 as u16) | VRX1 spectrum window offset from the listening frequency; a server that does not know it keeps centring on the listening frequency |
| 0x9A | VrxSpectrumPan2 | same | Same for VRX2 |
| 0x9B | PaDriveWarning | bit 0: notice, bit 1: beep | Server -> client: the drive was raised while a PA may be amplifying out of reach (RF2K-S without its network); the notice stays until the PA is reachable again |

#### Shared full-band row (v2.7.0)

Each receiver chain produces one full-DDC spectrum row next to the zoomed view. Until v2.7.0 that row was addressed to the **RX spectrum subscribers only**, even though VRX1 rides the RX1 DDC and VRX2 the RX2 DDC: the row a VRX window needs is the very row the RX window already receives, produced by the same processor in the same frame tick.

`SessionManager::full_row_clients(chain)` now returns the **union** of the RX and VRX subscribers on that chain, filtered on `full_spectrum_enabled`. Consequences:

- **One row per client per chain**, never one per window. A client with both the RX and the VRX window open receives the same bytes once and routes them to both.
- The case where the row was **absent entirely** (VRX on, RX spectrum off) is covered.
- The existing loss gates still apply to the shared row: skip above 15 % loss, every second frame above 5 %.
- With `FullSpectrumEnabled = 0`, no row is sent on that chain and every waterfall is built from its own extracted view.

This is the only change in v2.7.0 that alters **bandwidth per client**: with the row on, a receiver chain costs the extracted view plus a full row (the row is sized at the client's `spectrum_max_bins`, capped at `FULL_SPECTRUM_BINS`).

#### Split audio vs. state subscription

The server now tracks a separate **state** address-set per slot alongside the audio set. `yaesu_state_addrs()` / `yaesu2_state_addrs()` include every client where `state_enabled || yaesu_enabled` (i.e. audio implies state), while `yaesu_addrs()` stays audio-only. State/feature/memory sends target the state set; the SSB audio stream targets the audio set. So a client can subscribe to state alone (via `YaesuStateEnable`) and mute the audio without losing the S-meter/CAT feed.

#### Heartbeat `SINGLE_RECEIVER` flag

`ServerStateFlags` in the `HeartbeatAck` gained `SINGLE_RECEIVER = 1 << 4`, set when the server is configured with **one** receiver (`rx2_present = false`). The bit is **inverted** (set = single) so an all-zero flags field from an older server keeps the default two-receiver behaviour. Clients that see the bit hide RX2 and VRX2 throughout the UI.

#### Heartbeat flags for hpsdr-rs (v2.14.2)

`ServerStateFlags` gained two bits for the radio software behind the server's TCI link. The server sets them in every `HeartbeatAck`; the client's engine (`sdr_remote_logic`) reads them, for desktop and phone alike.

- `RADIO_IS_HPSDR_RS = 1 << 7`: the radio software on the current TCI link is hpsdr-rs, recognised by its `app_ex` line (see [hpsdr-rs as TCI source](#hpsdr-rs-as-tci-source-v2142)). The server reads it from the link's identity, which is cleared with the link. Clients then name the radio tab after hpsdr-rs and grey out what hpsdr-rs does not take: starting Thetis automatically, APF, auto AGC, diversity and VFO sync (`sdr_remote_logic::radio_software`). Power on/off stays (since v2.14.3: `start;`/`stop;`, which hpsdr-rs takes after 0.16.0); its long hold sends no `shutdown_ex` (`RadioControl::Shutdown`). That one is asked with the name below (`RADIO_NAMED_HPSDR_RS`, bit 8), once when the press starts, so a link that drops or a flag that changes mid-press does not turn a hold into a shutdown. On the desktop a press starts only when the button goes down on it, and a press the screen did not see throughout (another tab, or more than 500 ms between two frames) ends without sending. Only the clickable part of the button counts, also for the PTT buttons you hold (`primary_down_on`): in the scrolled tab of the radio software (Thetis or hpsdr-rs) the drawn button lies partly under the tab row, and a press there is not a press of the button.
- `RADIO_NAMED_HPSDR_RS = 1 << 8`: the radio software the server last saw on its TCI link in this run was hpsdr-rs. This is the name the screens show while the link is down, as the server's own screen does too. While the link is up the client takes the name from bit 7; while it is down it takes bit 8, and otherwise keeps the name it last saw in this session.

Both bits are absent from an older server and with Thetis; the tab is then named Thetis.

---

## 6. Opus Codec Configuration

### Narrowband (RX audio)

| Parameter | Value | Reason |
|-----------|-------|--------|
| Sample rate | 8 kHz | Narrowband, sufficient for SSB/CW reception |
| Channels | Mono | Single audio channel |
| Application | VOIP | Optimized for voice |
| Bitrate | 12,800 bps; 20,000 bps while loss protection is on | Below about 18 kbps narrowband Opus carries no usable in-band redundancy (measured); 20 kbps leaves a margin |
| Bandwidth | Narrowband | Matches 8 kHz |
| Frame duration | 20 ms | 160 samples per frame |
| FEC | Off; on while a listener's link loses packets | Redundancy is paid for out of the sound, so it is switched on from measured loss |
| DTX | Off | A receiver is never silent: band noise between signals is signal too |
| Expected loss | 10% | Optimizes FEC overhead |

### Wideband (TX audio)

| Parameter | Value | Reason |
|-----------|-------|--------|
| Sample rate | 16 kHz | Wideband, better voice quality for TX |
| Channels | Mono | Single audio channel |
| Application | VOIP | Optimized for voice |
| Bitrate | ~24 kbps | Wideband quality |
| Frame duration | 20 ms | 320 samples per frame |
| FEC | On | In-band Forward Error Correction |

### Constants (`sdr-remote-core/src/lib.rs`)

| Constant | Value | Description |
|----------|-------|-------------|
| `NETWORK_SAMPLE_RATE` | 8000 | Narrowband Opus rate |
| `NETWORK_SAMPLE_RATE_WIDEBAND` | 16000 | Wideband Opus rate |
| `DEVICE_SAMPLE_RATE` | 48000 | Audio device rate |
| `FRAME_DURATION_MS` | 20 | Opus frame duration |
| `FRAME_SAMPLES` | 160 | 8kHz x 20ms |
| `FRAME_SAMPLES_WIDEBAND` | 320 | 16kHz x 20ms |
| `DEVICE_FRAME_SAMPLES` | 960 | 48kHz x 20ms |
| `DEFAULT_PORT` | 4580 | Server UDP port |
| `MAX_PACKET_SIZE` | 33000 | Max UDP packet size |
| `DEFAULT_SPECTRUM_BINS` | 8192 | Default spectrum bins |
| `MAX_SPECTRUM_SEND_BINS` | 32768 | Max spectrum bins per packet |
| `MAX_FFT_SIZE_K` | 512 | Largest FFT size for DDC I/Q, in K |
| `FULL_SPECTRUM_BINS` | 8192 | Full waterfall row bins |
| `DEFAULT_SPECTRUM_FPS` | 15 | Default spectrum FPS |

**Bandwidth:** ~30 kbps per direction (narrowband RX), ~60 kbps total including overhead.

---

## 7. Resampling

All resampling uses **rubato SincFixedIn** with sinc interpolation for high audio quality.

### Parameters

| Parameter | Value |
|-----------|-------|
| Sinc length | 128 taps |
| Cutoff frequency | 0.95 (relative to Nyquist) |
| Oversampling factor | 128 |
| Interpolation | Cubic |
| Window function | Blackman |

### Why SincFixedIn (and not FftFixedIn)

`FftFixedIn` with only 320 input samples (16kHz x 20ms) has too little FFT resolution for a good anti-aliasing filter. Frequencies above 4kHz fold back as audible artifacts. `SincFixedIn` with 128-point sinc filter and Blackman window gives cleaner audio, regardless of the input frame size.

### Resample paths

| Path | From | To | Where |
|------|------|----|-------|
| Server RX (TCI -> client) | 48kHz (TCI) | 8kHz | TCI RX_AUDIO_STREAM -> Opus narrowband encoder |
| Server TX (client -> TCI) | 16kHz (Opus wideband) | 48kHz | Opus wideband decode -> TCI TX_AUDIO_STREAM |
| Client TX (48kHz mic) | 48kHz | 16kHz | Resample ratio 3:1 |
| Client TX (16kHz headset) | 16kHz | 16kHz | **1:1 (no resample needed)** |
| Client RX | 8kHz | Device rate (e.g. 44.1kHz) | Opus decode -> Speaker playback |

---

## 8. PTT Safety (6 layers)

PTT safety is critical: a stuck transmitter can damage the final amplifier and interferes with other users.

### Layer 1: PTT flag in every audio packet

Every audio packet (50x/sec) carries the PTT status in the flags byte. The server checks this on every received packet.

### Layer 2: Burst on state change

On PTT on/off the client sends **5 copies** of the audio packet. This guarantees the server sees the state change, even with packet loss.

### Layer 3: Packet timeout (2s)

If the server receives **no packets for 2 seconds** while PTT is active, PTT is automatically disabled. Log level: WARN.

This was 500ms until v2.11.1. A mobile handover (walking out of wifi range onto 5G, say) stalls the packet stream for longer than that even when the connection itself survives, so transmitting through one dropped the transmitter every time. The window is now the same as layer 4, which is the point at which the client counts as gone. The release happens on the first safety check after the window has passed, and those run every 100ms, so in the worst case the transmitter is keyed for about 2.1 seconds after contact is lost: not exactly 2. Which of the two lines appears in the log also says something: the packet one means the connection itself was still alive and only the audio stream stalled.

### Layer 4: Heartbeat timeout (2s)

If the server receives **no heartbeat for 2 seconds**, the connection is considered lost and PTT is disabled. Log level: ERROR (emergency).

### Layer 5: PTT tail delay

When PTT is released, the server waits before disabling PTT via TCI (`TRX:0,false;`): the depth of the jitter buffer (20 ms per frame) plus 10 ms, at least 25 ms. This gives the audio pipeline (jitter buffer + resampling) time to drain, so the last audio is not cut off.

### Layer 6: a Yaesu's key line (v2.12.0)

Layers 1 to 5 are about **MOX on Thetis**. A Yaesu keyed for CW does not go that
way: there the RTS line **is** the transmitter, and the radio has no watchdog of
its own on it; an RTS left high transmits. So the nets are different ones:

- the playout buffer has a 3 s watchdog on a key left down, and it runs both in
  the playout thread and on the 100 ms safety tick (if that thread stalls, a key
  held down is what it stalled on);
- a goodbye or a session time-out lifts the key, by the same route as the PTT;
- a failed write to the line puts it down explicitly before the handle is given
  up: a failed key-**up** would otherwise leave a transmitting radio with nothing
  left watching it;
- when the server stops, every key line goes down **before** the menus are put
  back, and the log says whether that reached the port.

Everything that writes to a key line goes through one channel with one reader, so
two writers cannot overtake each other.

### Safety check loop

The server performs a safety check every **100ms** (PTT timeouts + state polling) and every **1 second** a session timeout check + reconnect attempt.

---

## 9. TCI Protocol

TCI (Transceiver Control Interface) is a WebSocket-based protocol built into Thetis. Default on `ws://127.0.0.1:40001`.

### Stock vs fork TCI sub-protocol

ThetisLink talks TCI to both **stock Thetis v2.10.3.15** and the **PA3GHM fork**. The base protocol is identical, but the fork adds an `_ex` extension layer that ThetisLink uses when available, including the `rx_only_ex` preventive TX-inhibit (TL2-3+) and the wideband-IQ extension (TL2-1).

**Capability negotiation:** at connect time the client requests `tci_caps_ex;`. With the fork (and the "ThetisLink extensions" Setup checkbox enabled) Thetis responds with a list of supported `_ex` capabilities (`auto_recenter_ex`, `rx_filter_preset_ex`, `ddc_sample_rate_ex`, `diversity_ex`, ...). Stock Thetis does not implement `tci_caps_ex` and the request times out → ThetisLink falls back to stock-mode behaviour.

| Feature | Stock TCI | Fork TCI (`_ex`) |
|---------|-----------|------------------|
| Capability discovery | n/a | `tci_caps_ex;` returns supported extensions |
| CTUN auto-recenter | not available (no recenter) | server-driven via `ZZCN`/`ZZCO` toggle, `auto_recenter_ex` advertise-only (no command, no push) |
| RX filter preset (F1..VAR2/NONE) | not exposed | `rx_filter_preset_ex` push + set |
| DDC sample rate | global, `IQ_SAMPLERATE` | per-RX, `ddc_sample_rate_ex:<rx>,<rate>;` |
| Max IQ rate | 384 kHz | 1536 kHz |
| Diversity auto-null | client-side sweep | server-side Smart/Ultra in DSP |
| Diversity live circle | n/a | `diversity_phase_ex` / `diversity_gain_ex` push during sweep |
| TX profile name push | n/a | `tx_profiles_ex` / `tx_profile_ex` push |
| Server-initiated shutdown | n/a | `run_cat_ex:ZZBY;` |
| AllowZoomBelow2x gate | always permitted | gated on SetupForm ControlId `0x63` |

**Behavioural impact for the user:**
- With the fork → no separate CAT process needed for ThetisLink-internal control; everything flows over the single TCI WebSocket.
- Without the fork → ThetisLink still works but loses the fork-only features above (DDC > 384 kHz, server-side recenter, filter preset readback, live diversity circle).
- **External CAT clients** (logging software, N1MM, etc.) connect directly to the Thetis CAT TCP server: independent of which TCI mode ThetisLink uses. See §10.

### Connection

1. WebSocket connect to Thetis TCI server
2. Wait for `READY;` notification
3. Subscribe to sensors: `RX_SENSORS_ENABLE:true,100;`, `TX_SENSORS_ENABLE:true,100;`
4. Start audio: `AUDIO_SAMPLERATE:48000;`, `AUDIO_START:0;`, `AUDIO_START:1;`
5. Start IQ: `IQ_SAMPLERATE:{rate};`, `IQ_START:0;`

### Push-based State Updates (text messages)

| TCI notification | Description | Mapped state |
|-----------------|-------------|-------------|
| `vfo:0,0,freq;` | VFO-A frequency | vfo_a_freq |
| `vfo:0,1,freq;` / `vfo:1,0,freq;` | VFO-B frequency (RX2); with hpsdr-rs only `vfo:1,0` | vfo_b_freq |
| `modulation:0,mode;` | Operating mode RX1 | vfo_a_mode |
| `modulation:1,mode;` | Operating mode RX2 | vfo_b_mode |
| `trx:0,bool;` | TX active | tx_active |
| `drive:0,val;` | Drive level | drive_level |
| `rx_filter_band:0,lo,hi;` | RX1 filter boundaries | filter_low_hz, filter_high_hz |
| `rx_filter_band:1,lo,hi;` | RX2 filter boundaries | rx2_filter_low/high |
| `dds:0,freq;` | DDC center frequency RX1 | dds_freq[0] |
| `dds:1,freq;` | DDC center frequency RX2 | dds_freq[1] |
| `rx_channel_sensors:R,C,dBm;` | S-meter (dBm) | smeter |
| `tx_sensors:R,mic,pwr,peak,swr;` | TX telemetry | fwd_power, swr |
| `start;` / `stop;` | Thetis start/stop | thetis_starting |
| `mon_enable:bool;` | TX Monitor | mon_on |
| `agc_mode:R,mode;` | AGC mode | agc_mode |
| `agc_gain:R,gain;` | AGC gain | agc_gain |
| `rit_enable:R,bool;` | RIT | rit_enable |
| `rit_offset:R,hz;` | RIT offset | rit_offset |
| `xit_enable:R,bool;` | XIT | xit_enable |
| `xit_offset:R,hz;` | XIT offset | xit_offset |
| `sql_enable:R,bool;` | Squelch enable | sql_enable |
| `sql_level:R,level;` | Squelch level | sql_level |
| `rx_nb_enable:R,bool;` | Noise Blanker | nb_enable |
| `cw_keyer_speed:speed;` | CW keyer speed | cw_keyer_speed |
| `vfo_lock:bool;` | VFO lock | vfo_lock |
| `rx_bin_enable:R,bool;` | Binaural | binaural |
| `rx_apf_enable:R,bool;` | Audio Peak Filter | apf_enable |
| `tx_profiles_ex:names;` | TX profile names (list) | tx_profile_names |
| `tx_profile_ex:name;` | Active TX profile name | tx_profile_name |
| `rx_channel_enable:R,C,bool;` | RX channel enable | - |
| `volume:db;` | Master volume | - |

### Binary Streams

| Stream type | Type code | Data |
|------------|-----------|------|
| `IQ_STREAM` | 0 | Complex float32 I/Q pairs |
| `RX_AUDIO_STREAM` | 1 | PCM int16/int32/float32 |
| `TX_AUDIO_STREAM` | 2 | PCM int16/int32/float32 |
| `TX_CHRONO` | 3 | Server sends TX audio as response |

TCI binary header: 16 x u32 = 64 bytes. Stream type at offset 24, sample format at offset 8 (0=int16, 2=int32, 3=float32).

### Commands via TCI

| Action | TCI command |
|--------|-------------|
| PTT on/off | `TRX:0,true;` / `TRX:0,false;` |
| VFO-A freq | `VFO:0,0,{freq};` |
| VFO-B freq | `VFO:0,1,{freq};` |
| Mode | `MODULATION:0,{mode_str};` |
| Drive | `DRIVE:0,{val};` |
| Filter | `RX_FILTER_BAND:0,{lo},{hi};` |
| NR | `RX_NB_ENABLE:0,{bool};` |
| ANF | `RX_ANF_ENABLE:0,{bool};` |
| Tune | `TUNE:0,{bool};` |
| Monitor | `MON_ENABLE:{bool};` |
| AGC mode | `AGC_MODE:{R},{mode};` |
| AGC gain | `AGC_GAIN:{R},{gain};` |
| RIT | `RIT_ENABLE:{R},{bool};` / `RIT_OFFSET:{R},{hz};` |
| XIT | `XIT_ENABLE:{R},{bool};` / `XIT_OFFSET:{R},{hz};` |
| Squelch | `SQL_ENABLE:{R},{bool};` / `SQL_LEVEL:{R},{level};` |
| NB | `RX_NB_ENABLE:{R},{bool};` |
| CW speed | `CW_KEYER_SPEED:{speed};` |
| VFO lock | `VFO_LOCK:{bool};` |
| Binaural | `RX_BIN_ENABLE:{R},{bool};` |
| APF | `RX_APF_ENABLE:{R},{bool};` |

### hpsdr-rs as TCI source (v2.14.2)

The server also talks to hpsdr-rs, a TCI server for HPSDR radios. There is one test: the `app_ex` line hpsdr-rs sends at connect, with the name `hpsdr-rs` (`SdrIdentity::is_hpsdr_rs` in `tci_parser.rs`). A version without that line reads as Thetis. The identity is cleared with the link. The server tells the clients with `RADIO_IS_HPSDR_RS` and `RADIO_NAMED_HPSDR_RS` (see [Heartbeat flags for hpsdr-rs](#heartbeat-flags-for-hpsdr-rs-v2142)).

- **RX2 on the extra receiver.** Thetis keeps RX2 on VFO B of receiver 0 (`vfo:0,1`). hpsdr-rs has a receiver of its own for it, whose VFO A is RX2 (`vfo:1,0`); its `vfo:0,1` is the main receiver's VFO B. With hpsdr-rs the server therefore sends the RX2 frequency as `VFO:1,0,<hz>;`, ignores an incoming `vfo:0,1`, and follows RX2 on `rx_channel_enable:1,0` (`SdrIdentity::rx2_vfo`). As soon as it recognises hpsdr-rs it asks for `VFO:1,0;`, because the state dump at connect gave `vfo:0,1` before `app_ex`.
- **Lead in the TX ring.** At the start of an over the TX ring builds up 130 ms for hpsdr-rs before the first TX audio request gets an answer (`HPSDR_TX_LEAD_MS` in `tci.rs`). hpsdr-rs asks until what it holds plus what it asked comes to 100 ms; with 130 ms the first 100 ms go at once and 30 ms stay in the ring. That costs 130 ms of delay at the start of an over. Until the lead stands, the first request waits at most 230 ms (the lead plus `TX_HOLD_MAX`), well under the 500 ms after which hpsdr-rs asks again. Thetis keeps its own lead and gets none here.
- **TX audio only with our PTT.** The server answers a TX audio request (`TX_CHRONO`) only while a ThetisLink client holds the PTT; this holds for any radio software. When the transmitter was keyed on the radio software itself, or by another program, the request gets no answer, not even silence. The reason is hpsdr-rs: it also asks for audio when it was keyed on its own, and in its Auto source any answer, even silence, wins over its own microphone. Without an answer it keeps its microphone.

---

## 10. Legacy CAT Reference (historical)

Earlier ThetisLink versions (≤ v1.x) used a parallel TCP CAT connection alongside TCI for commands TCI did not support. **ThetisLink v2.0.0 removed the CAT path entirely**: all radio control flows over the single TCI WebSocket from §9. The ZZ-command listing below is retained as a Thetis CAT reference for users who connect external CAT clients (logging software, N1MM, etc.) directly to the Thetis CAT server (Thetis Setup → Serial/Network/Midi CAT → Network → TCP/IP CAT Server).

| ZZ command | TCI counterpart used by ThetisLink v2.0.3 |
|------------|-------------------------------------------|
| `ZZLA` / `ZZLB` (RX1/RX2 AF volume) | `volume` / `rx_volume:1,...` |
| `ZZBY` (shutdown) | `run_cat_ex:ZZBY;` (server-initiated only) |
| `ZZCT` (CTUN) | `rx_ctun_ex` push + `rx_ctun_ex:rx,enabled;` set |
| `ZZPS` (power) | `start;` / `stop;` |
| `ZZTP` (TX profile) | `tx_profile_ex` push + `tx_profile_ex:name;` |
| `ZZTX` (PTT) | `trx:0,true;` / `trx:0,false;` |
| `ZZFA` / `ZZFB` (VFO A/B freq) | `vfo:0,0,Hz;` / `vfo:0,1,Hz;` |
| `ZZMD` / `ZZME` (RX1/RX2 mode) | `modulation:0,mode;` / `modulation:1,mode;` |
| `ZZRM1`/`ZZRM2`/`ZZRM5` (S-meter / TX power) | TCI binary `MeterPacket` push |
| `ZZPC` (drive) | `drive:0,level;` |
| `ZZNE`/`ZZNV` (NR level RX1/RX2) | `rx_nr_enable_ex:0/1,enabled,level;` |
| `ZZNT`/`ZZNU` (ANF RX1/RX2) | `rx_anf_enable:0/1,bool;` |
| `ZZFL`/`ZZFH` / `ZZFS`/`ZZFR` (filter low/high) | `rx_filter_band:0/1,low,high;` |
| `ZZVS2` (VFO swap) | `vfo_swap_ex;` (stock-supported, no cap advertised) |

The only CAT-shaped escape hatch in v2.0.3 is `run_cat_ex:<ZZ-cmd>;` over TCI: this is a TCI-only relay that asks Thetis to execute a ZZ command on its own internal CAT parser (response returns over TCI). Used by the server for niche operations such as `ZZCN0/ZZCN1` (CTUN auto-recenter) and `ZZBY` (Thetis shutdown).

---

## 11. Jitter Buffer

Adaptive jitter buffer based on RFC 3550 jitter estimation with dual-alpha EMA.

### Operation

1. **Push:** Received packets are sorted by sequence number in a `BTreeMap`
2. **Pull:** Frames are delivered in order, one per 20ms playout tick
3. **Initialization:** Waits until `target_depth` frames are buffered before playout starts
4. **Missing frames:** Triggers Opus FEC (Forward Error Correction) or PLC (Packet Loss Concealment)
5. **Late packets:** Discarded if the sequence number has already passed

### Configuration

| Parameter | Value | Description |
|-----------|-------|-------------|
| min_depth | 3 frames | Minimum 60ms buffer |
| max_depth | 20 frames | Maximum 400ms buffer (mobile networks) |
| initial_fill | 25 frames | Grace period after init/reset |

### Jitter estimation (dual-alpha EMA)

```
ts_diff_ms = (packet.timestamp - last_timestamp) / 8.0    // 8kHz sample rate
arrival_diff = packet.arrival_ms - last_arrival_ms
deviation = |arrival_diff - ts_diff_ms|
alpha = if deviation > jitter_estimate { 0.25 } else { 1/16 }  // Fast up, slow down
jitter_estimate += (deviation - jitter_estimate) * alpha
```

The dual-alpha approach ensures the buffer grows immediately on a latency spike (4G in a tunnel) but shrinks slowly when the network stabilizes. Prevents stuttering without unnecessary latency on LAN.

### Spike peak hold

In addition to the EMA jitter estimate there is a spike peak hold with instant attack and ~1 minute exponential decay:

```
if deviation > spike_peak:
    spike_peak = deviation          // instant attack
else:
    spike_peak *= 1.0 - (1.0 / 3000.0)  // At 50 pkt/sec: 3000 = 1 minute decay
```

Target depth uses the higher of jitter_estimate and spike_peak:

```
desired = (max(jitter_estimate, spike_peak) / 15.0) + 2
target_depth = clamp(desired, min_depth, max_depth)
```

### Overflow recovery

On variable networks (WiFi, 4G/5G) packets can arrive in bursts causing the buffer to fill up. Because playout rate == arrival rate (both 50 frames/sec) the buffer does not drain back to target depth on its own.

**3-part solution:**
1. **`pull()` gradual recovery:** If `depth > target_depth + 4`, drop 1 frame per pull(). Spreads recovery over multiple ticks: no audible click/stutter.
2. **`push()` hard limit:** `max_depth + 10`: prevents extreme buildup.
3. **Underflow recovery:** When buffer is empty, playout pauses (`refilling = true`) until buffer is back at target depth.

### Sequence wrapping

32-bit sequence numbers with correct wraparound detection:
```rust
fn is_seq_before(a: u32, b: u32) -> bool {
    a.wrapping_sub(b) > 0x8000_0000
}
```

---

## 12. Client UI

The desktop client uses **egui** (via eframe) for a cross-platform GUI.

### Screen layout

```
+─────────────────────────────────+
│  ThetisLink                     │
+─────────────────────────────────+
│  Server: [192.168.1.2:4580]     │
│  Status: Connected              │
+─────────────────────────────────+
│         +─────────+             │
│         │   PTT   │             │
│         +─────────+             │
│    (mouse or spacebar)          │
+─────────────────────────────────+
│  14.345.000 Hz  S9+10 / TX 50W │
│  Step: [100] [1k] [10k] [100k] │
│  Mode: [LSB] [USB] [AM] [FM]   │
│  M1  M2  M3  M4  M5  [Save]    │
+─────────────────────────────────+
│  [POWER ON]  [NR2]  [ANF] [AGC]│
│  [MON] [TUNE] [NB] [APF] [BIN] │
│  TX Profile: [Normal]           │
│  Drive:  ═══════●══  75%       │
│  AGC: Fast  Gain: 80           │
│  RIT: +150 Hz  XIT: OFF        │
│  SQL: 50  CW: 25 WPM           │
+─────────────────────────────────+
│  RX Volume: ────●────── 20%    │
│  TX Gain:   ──────●──── 50%    │
+─────────────────────────────────+
│  MIC: ████████░░░░░░ -12 dB    │
│  RX:  ██████░░░░░░░░ -18 dB    │
+─────────────────────────────────+
│  RTT:        12 ms              │
│  Jitter:     2.3 ms             │
│  Buffer:     3 frames           │
│  RX packets: 14523              │
+─────────────────────────────────+
```

### Thetis Controls

All controls are bidirectional: server receives push updates via TCI and broadcasts to all clients.

| Control | UI element | Behavior |
|---------|-----------|----------|
| **Power** | Toggle button | Green = on, red = off |
| **NR** | Cycle button | Click: OFF -> NR1 -> NR2 -> NR3 -> NR4 -> OFF |
| **ANF** | Toggle button | Highlighted when active |
| **AGC (TX)** | Toggle button | TX Automatic Gain Control on/off |
| **TX Profile** | Toggle button | Cycles between profiles, shows name |
| **Drive** | Slider | 0-100% |
| **Monitor** | Toggle button | TX Monitor on/off |
| **Tune** | Toggle button | Thetis TUNE |
| **AGC Mode** | Cycle button | OFF/Long/Slow/Med/Fast/Custom |
| **AGC Gain** | Slider | -20..120 dB (from 0 against a server before 2.14.2) |
| **RIT** | Toggle + offset | Enable + Hz offset |
| **XIT** | Toggle + offset | Enable + Hz offset |
| **SQL** | Toggle + level | Squelch enable + level (0-140) |
| **NB** | Toggle button | Noise Blanker |
| **CW Speed** | Slider | 1-60 WPM |
| **VFO Lock** | Toggle button | VFO lock |
| **Binaural** | Toggle button | Binaural mode |
| **APF** | Toggle button | Audio Peak Filter |
| **Diversity** | Panel | Enable, ref, source, gain, phase |

### PTT operation

- **Mouse click:** Press PTT button = TX, release (anywhere) = RX
- **Spacebar:** Hold down = TX, release = RX
- PTT button turns **red** during TX

### S-meter / TX Power Indicator

The meter bar is context-dependent based on PTT status:
- **RX:** S-meter on the 0-228 display scale (S0=0, S9=108, S9+60=228; server sends dBm×10). Green up to S9, red above S9.
- **TX:** Forward power bar with 0-100W scale. Fully red.

### Configuration file

`thetislink-client.conf` next to the executable, key=value format:

```
server=192.168.1.2:4580
password=MySecret
volume=0.20
tx_gain=0.50
input_device=Microphone (RODE NT-USB)
output_device=Speakers (Realtek(R) Audio)
mem1=3630000,0
mem2=7073000,0
mem3=14345000,1
spectrum_enabled=false
catsync_fav=UTwente|https://websdr.ewi.utwente.nl:8901/
catsync_fav=KiwiSDR|https://kiwisdr.example.com:8073/
```

| Key | Description | Default |
|-----|-------------|---------|
| `server` | Server address:port | `127.0.0.1:4580` |
| `password` | Server password (required, obfuscated after saving) | empty |
| `volume` | RX volume 0.0-1.0 | `0.2` |
| `tx_gain` | TX gain as a factor: 0 (off), or 0.063-31.6 (-24 to +30 dB) | `0.5` |
| `input_device` | Microphone device name (exact match) | (system default) |
| `output_device` | Speaker device name (exact match) | (system default) |
| `memN` | Memory N: frequency_hz,mode (N=1-5) | empty |
| `spectrum_enabled` | Spectrum display on/off | `false` |
| `catsync_fav` | A favorite WebSDR/KiwiSDR as `label\|url`, one line per favorite | none |

**TX Profiles:** the profile list is the radio software's own, received via `tx_profiles_ex`; without that list the client offers no profile choice. A `tx_profiles=` line from an older version is kept in the file but no longer read.

### Embedded WebSDR/KiwiSDR WebView

On Windows the desktop client provides an integrated WebView window (via `wry`, Win32 + WebView2) that allows websdr.org and KiwiSDR receivers to be operated directly from ThetisLink.

- **Frequency sync:** Tuning in ThetisLink sends the frequency (debounced, 500ms) via JavaScript injection
- **Auto-detection:** SDR type (websdr.org or KiwiSDR) is automatically recognized
- **TX mute:** On PTT the WebSDR audio is immediately muted via JavaScript (no network delay)
- **Favorites:** Persistent list in config file
- **Spectrum zoom:** On opening, the WebSDR spectrum is automatically set to maximum zoom

---

## 13. Server Architecture

### Startup

```bash
ThetisLink-Server.exe --tci ws://127.0.0.1:40001
```

The server connects via the single TCI WebSocket to Thetis for audio, IQ and all commands. There is no separate CAT connection (removed in v2.0.0).

### Session Management

The server supports **multiple simultaneous clients** with single-TX arbitration.

- Multiple clients can connect simultaneously and receive RX audio
- TX (PTT) is first-come-first-served: first client to press PTT gets the TX lock
- Other clients receive a `PttDenied` packet
- On disconnect or timeout: TX lock is released
- Session timeout: **15 seconds** without activity (mobile resilience)
- On new client: jitter buffer and Opus decoder are reset

### Connect flow

1. Client sends first Heartbeat to server address
2. Server sends AuthChallenge -> client responds with AuthResponse (HMAC-SHA256) with its own nonce appended; the server derives K = HKDF-SHA256(password, both nonces) and appends a proof HMAC(K, label‖both nonces) to its AuthResult. The client derives the same K, checks the proof, and refuses a server that gives none or a wrong one (since v2.13; an older client is still admitted, without a key)
3. If TOTP enabled: Server sends AuthResult(2) + TotpChallenge -> client shows input field -> client sends TotpResponse
4. Server registers client session (`TouchResult::NewClient`)
5. Server resets jitter buffer + decoder
6. Server responds with HeartbeatAck (+ the server's capabilities)
7. Client marks connection as "Connected" on receiving HeartbeatAck

### Disconnect flow (timeout)

1. Client receives no HeartbeatAck AND no audio packets for longer than **max(6s, rtt x 8)**; while transmitting, no HeartbeatAck for longer than **3 s** (since v2.13, with a warning tone)
2. Client marks as "Disconnected" but buffer drains via PLC so audio resumes smoothly if packets return
3. Server notices timeout after **15 seconds** and removes session

### Packet loss tracking

Client calculates loss per heartbeat window (500ms) with EMA smoothing (alpha=0.3):
```
raw_loss = (expected_packets - received_packets) / expected_packets x 100
smoothed_loss = smoothed_loss x 0.7 + raw_loss x 0.3
```

### Spectrum throttling on packet loss

Server adjusts spectrum FPS per client based on reported loss:
- **0-5% loss:** Normal FPS
- **5-15% loss:** Half FPS (skip every other frame)
- **>15% loss:** Spectrum paused: audio has priority
- Since v2.14.2 an over on the radio software itself and a TUNE do not count as loss (the server then sets `RADIO_ON_AIR` on the S-meter packets, see below), so the spectrum does not pause there.

### Server-side CTUN auto-recenter (fork)

With the PA3GHM fork enabled and `auto_recenter_ex` advertised in `tci_caps_ex`, the **TL-server owns CTUN recentering**. The capability flag is advertise-only: there is no `auto_recenter_ex:` command handler in Thetis and no `pan_ex` push contract. The server polls VFO/DDC state and toggles CTUN to force Thetis to recenter the bandscope on the current VFO.

- **Trigger evaluation** (`ctun_recenter::evaluate_trigger`): the server checks per-RX whether the VFO is leaving the safety band of the visible spectrum, gated on `effective_zoom`, `vfo_freq`, `dds_freq`, `ddc_sample_rate` and `tx_active`. PTT (local or external `thetis_tx_active`) blocks recenter.
- **Recenter action**: a brief CTUN OFF/ON burst toggled via the TCI `run_cat_ex` relay:
  - **RX1**: `ZZCN0` → 50 ms → `ZZCN1`
  - **RX2**: `ZZCO0` → 50 ms → `ZZCO1` (note: **not** `ZZCP`, which is compander)
  - During the burst a 200 ms `recentering` flag is set per RX so a second trigger cannot interrupt the toggle.
- **Gating**: only active when the fork advertises `auto_recenter_ex`. The **AllowZoomBelow2x** SetupForm checkbox (ControlId `0x63`) is the per-client setup checkbox that controls whether sub-2× zoom is permitted while recenter is on (smear trade-off).
- **Band-switch detection**: VFO jumps larger than the DDC bandwidth force CTUN re-enable (Thetis can drop CTUN per band internally).
- **Stock fallback**: without `auto_recenter_ex` the server skips recenter entirely. The client may still scroll/pan the visible window manually; there is no automatic recenter against stock v2.10.3.15.
- **hpsdr-rs** (since 2.15.0): the same trigger and burst for **RX2 only**, sent as `rx_ctun_ex:1,false;` → 50 ms → `rx_ctun_ex:1,true;` (switched off, hpsdr-rs centres the DDC of its extra receiver on the VFO; on again, it stays there). The server also puts CTUN of RX2 on when hpsdr-rs names itself (`app_ex`, which comes after READY), logging `TCI: hpsdr-rs: ThetisLink keeps CTUN on for RX2 ...`. RX1 is left to hpsdr-rs: it takes no `rx_ctun_ex` for receiver 0. The route per receiver is `ctun_recenter::ctun_route`. RX2's DDC rate, which hpsdr-rs can run apart from RX1's, is taken from the header of its IQ messages (`iq_samplerate` is receiver 0's).

---

## 14. Audio Pipeline

### Ring buffers

| Buffer | Capacity | Purpose |
|--------|---------|---------|
| Capture | 2s @ device rate | Mic -> network thread |
| Playback | 2s @ device rate | Network thread -> speaker |

Lock-free SPSC (Single Producer Single Consumer) ring buffers separate the audio callback thread from the tokio network thread.

### Capture processing (client TX)

1. cpal/Oboe callback captures audio from microphone
2. Multi-channel -> mono (first channel)
3. Push to capture ring buffer
4. Network loop (20ms tick): pop to accumulation buffer
5. Process complete frames: TX gain -> (Yaesu: EQ) -> resample -> (Yaesu: compressor) -> AGC (optional) -> limiter at -1 dB -> Opus wideband 16kHz encode -> send
6. Incomplete frames remain in accumulation buffer for next tick

**Important:** The accumulation buffer prevents sample loss. Earlier implementation with `pop_slice` on a large buffer lost the remainder after each frame, causing choppy audio.

### Server RX (TCI -> client)

1. TCI RX_AUDIO_STREAM arrival (48kHz PCM float32)
2. Resample 48kHz -> 8kHz
3. Opus narrowband encode
4. UDP send as Audio packet (0x01) to all connected clients

### Server TX (client -> TCI)

1. UDP Audio packet received -> push to jitter buffer
2. Playout timer (every 20ms): pull 1 frame from jitter buffer
3. Opus wideband 16kHz decode
4. Resample 16kHz -> 48kHz
5. Send via TCI TX_AUDIO_STREAM to Thetis

### Client RX playout

1. UDP Audio packets received -> push to jitter buffer
2. Playout timer (every 20ms): pull 1 frame from jitter buffer
3. Opus narrowband 8kHz decode
4. Resample 8kHz -> device rate
5. Push to playback ring buffer
6. Audio callback reads from playback ring buffer

### RX1/RX2 Audio

The server sends RX1 and RX2 as separate packet types (`Audio` 0x01 and `AudioRx2` 0x0E). The client decodes and mixes them:
- RX1 audio -> left or mono
- RX2 audio -> right or mono

### Yaesu Audio

Yaesu RX audio is sent as a separate packet type (`AudioYaesu` 0x16). The server captures from the Yaesu USB Audio CODEC and encodes with Opus narrowband 8kHz. TX audio for the Yaesu uses Opus wideband 16kHz.

### TX Automatic Gain Control (AGC)

Switchable client-side AGC in the TX audio path. Signal path:

```
Mic capture -> TX gain -> (Yaesu: EQ) -> resample 16kHz -> (Yaesu: compressor) -> [AGC] -> limiter -1 dB -> Opus wideband encode
```

Since 2.13.1 the TX gain is the first step and the AGC comes after it, so with the AGC on the slider no longer sets the level: the AGC evens it out. Set the gain with the AGC (and on a Yaesu the compressor) off. The limiter is the last step before the encoder.

Peak-based envelope follower with noise gate:

| Parameter | Value | Description |
|-----------|-------|-------------|
| Target | -12 dB (0.25) | Desired peak level after AGC |
| Max gain | +20 dB (10x) | Maximum amplification |
| Min gain | -20 dB (0.1x) | Minimum amplification |
| Attack | 0.3 | Fast response to loud peaks |
| Release | 0.01 | Slow return to higher gain |
| Noise gate | -60 dB (0.001) | No gain boost during silence |

### Jitter Buffer Reset on Device Switch

When switching audio device (microphone or speaker), all jitter buffers are reset to prevent frame buildup. Without reset the buffer can accumulate up to 38+ frames (~760ms delay).

### RX Volume Synchronization

The RX Volume (RX1 AF Gain) is bidirectionally synchronized between Thetis and all clients via TCI:

1. **Server -> Client:** Thetis pushes `volume:dB;` (or `rx_volume:0,0,dB;` for stock .14+) → server forwards as ControlPacket → client update
2. **Client -> Server:** Slider change → ControlPacket(Rx1AfGain) → server sends `rx_volume:0,0,dB;` over TCI

**Sync protocol:** Client only sends volume to server after the first value from the server has been received (`rx_volume_synced` flag). This prevents the client from pushing its local value to Thetis on connect.

---

## 15. External Devices on the Server

This chapter is about the devices connected to the **server**: the server talks to them and sends their state to every client. What connects to a client (a control panel, MIDI, a Morse paddle, a Bluetooth PTT button) is not part of this chapter.

ThetisLink defines 7 wire-protocol `DeviceType` values (0x01..0x07). Status is read by the server and forwarded to all connected clients. Each device can be individually enabled/disabled in the server settings. The `Rotor` value (0x06) covers three different rotor backends, mutually exclusive via the `rotor_backend` setting in the server config.

### DeviceType enum

| Value | Device | Connection |
|-------|--------|------------|
| 0x01 | Amplitec 6/2 Antenna Switch | Serial USB-TTL, 19200 baud |
| 0x02 | JC-4s / JC-3s Antenna Tuner (up to 6 in parallel) | Adafruit MCP2221A USB-HID |
| 0x03 | SPE Expert 1.3K-FA Linear Amplifier | Serial USB, 115200 baud |
| 0x04 | RF2K-S Linear Amplifier | TCP/IP |
| 0x05 | UltraBeam RCU-06 Antenna Controller | Serial USB, 19200 baud |
| 0x06 | Rotor (3 backends, one active at a time): EA7HG Visual Rotor / PstRotator (XML/UDP) / Yaesu G-1000DXC (MCP2221A, v2.1.0+) | UDP / UDP-XML / USB-HID depending on backend |
| 0x07 | RemoteServer | Internal (no external hardware: server-side reboot/shutdown control) |

> **Not in this table: the Morse paddle.** It hangs on the desktop client rather
> than on the server, so it has no device ID in this protocol. The client reads
> the MCP2221A itself and sends key edges as `CwEdges` packets; see the User
> Manual, section "Morse key: a paddle on an MCP2221A".

### Finding COM ports again after a renumbering (Windows, v2.14.2)

Windows keeps a device's COM number only when it recognises that device again. A device without a serial number of its own is recognised by the USB socket it is plugged into, so a cable in another socket can give it another number. The server therefore keeps, next to each chosen COM port, what the device is (`sdr-remote-server/src/usb_identity.rs`), in the setting `port_ids` of `thetislink-server.conf`:

```
port_ids=COM5=0403:6010:if=1,COM7=0403:6001:sn=A1B2C3D4
```

Per port: vendor id and product id (hex), `if=` for the interface of a composite device or the channel of a dual FTDI, and `sn=` for the serial number, only when the device has a real serial number of its own. The list is derived when the settings are saved and never typed; for a port that is not present at that moment, the identity kept before stays. It covers the five COM ports of the conf: radio 1, radio 2, Amplitec, SPE Expert and UltraBeam.

When the server starts with the settings GUI, it looks up every saved port that is not there, or that another device now holds, under its identity:

- **One candidate:** taken, said in the log and written back to the conf.
- **More than one** (two identical devices without a serial number): not guessed; a warning in the log asks to choose the port again.
- **None:** the port stays as it was; when another device holds it, the log says so.

A move onto a name that another port would also end up with is not taken. Two ports that swapped numbers are both taken. On Linux none of this runs: there the name under `/dev/serial/by-id/` already is such an identity.

### Amplitec 6/2 Antenna Switch

6-port coax switch with two independent switches (A and B).

**Connection:** like every serial device on the server (Amplitec, UltraBeam, SPE Expert) it runs through `serial_link`: the worker thread opens the port itself, reopens it when the link is lost, and retries every 5 s while the port is missing, including when the device is off at server start. One warning per outage, one line when the port opens again while the device does not answer yet, one line when it is back.

**ThetisLink protocol:**
- **Status:** switch_a = position A (1-6), switch_b = position B (1-6), labels = CSV with position names
- **Commands:** SetSwitchA (0x01, value=position 1-6), SetSwitchB (0x02, value=position 1-6)

### JC-4s / JC-3s Antenna Tuners (MCP2221A USB-HID bridge)

From v2.0.3 StockCorner JC-4s / JC-3s tuners (today up to six) are driven in parallel via one **Adafruit MCP2221A USB-to-HID breakout** per tuner (replacing the v2.0.2 serial RTS/CTS flow). The control protocol is identical for JC-4s and JC-3s; the model label is cosmetic.

**Hardware (per tuner):**
- GP2 (digital out) → series gate resistor → transistor (2N7000 / MMBT3904) → grey "start" wire to GND.
- GP1 (ADC) → midpoint of 1 MΩ + 1 MΩ 1:1 voltage divider on the yellow "tune-status" wire (tune-active ≈ 0 V; at rest around 5 V after power-on and clearly lower after a tune that really tuned, until the tuner loses its power: around 3.3 V on a JC-4s that was measured, the level depends on the tuner and the wiring).
- Full wiring schematics with component values and BJT/MOSFET variants: see the internal MCP2221A-JC4s wiring reference (available on request from PA3GHM).

**Native library:** `mcp2221-hal` v0.1.0: vendored at `vendor/mcp2221-hal/`, dual-licensed `MIT OR Apache-2.0`; ThetisLink uses the MIT branch (Apache-2.0 is not compatible with GPL-2.0-only). See `NOTICE.md` and `compliance/THIRD-PARTY-LICENSES.html` for attribution.

**Tune on/off** relays to Thetis via TCI `tune:0,true;` / `tune:0,false;` (forwarded over a tokio channel). With a Yaesu on Amplitec port B (v2.15.0) a tuner on B's antenna is tuned by that Yaesu on its own carrier instead (`amplitec_b`, `yaesu/tune_carrier`).

**Tune sequence:** if the yellow wire is already below the active edge before the press (the tuner is off, near 0 V, or busy), the server does nothing and reports Timeout. Otherwise the amplifier goes to Standby; GP2 goes high (the start button) and stays high until the yellow wire drops (the tuner's ACK) **and** the press has lasted `min_press_ms` (right after power-on a JC-Control needs a press of about a quarter second); then the carrier goes on and the server waits for the yellow wire to rise again. A rise sooner than `min_tune_ms` after the press is not taken as the end. After the rise the wire settles for 300 ms: at or above `tuned_below_v` the tuner did not tune and the state becomes Timeout, below it DoneOk. The carrier goes off and the amplifier back to Operate either way. The server log shows the level before the press, the moment of release and the settled level for every tune.

**Tuner states:**

| State | Value | Description | Color in UI |
|-------|-------|-------------|------------|
| Idle | 0 | No tune active | Grey |
| Tuning | 1 | Tune in progress | Blue |
| DoneOk | 2 | Tune successful | Green |
| Timeout | 3 | No ACK within 3s, no completion within 30s, not tuned (the yellow wire settled at or above `tuned_below_v`), or not ready (the wire already low before the press) | Amber (3s, then Idle) |
| Aborted | 4 | User aborted | Amber (3s, then Idle) |

State `5` (DoneAssumed) existed in v2.0.2 for the assume-tuned workaround and has been removed in v2.0.3; older clients that still expect state 5 will never see it from a v2.0.3 server.

**Per-tuner config keys** (in `thetislink-server.conf`):
- `tuner<N>_enabled`: slot on/off (N = 1 to 6)
- `tuner<N>_model`: `jc-4s` / `jc-3s` (cosmetic label)
- `tuner<N>_mcp_serial`: USB serial of the assigned MCP2221A board
- `tuner<N>_amplitec_pos`: Amplitec-A position (1..6) the tuner sits behind
- `tuner<N>_threshold_v`: switch level on the yellow wire (default 2.25 V)
- `tuner<N>_hysteresis_v`: dead band around the threshold (default 0.50 V)
- `tuner<N>_min_press_ms`: minimum press of the start button, counted from the press, never released before the ACK (default 400 ms, 0 to 2000; 0 = release on the ACK)
- `tuner<N>_min_tune_ms`: how long after the press a rise of the yellow wire may count as the end of the tune (default 0, up to 10000); it delays, it does not judge
- `tuner<N>_tuned_below_v`: the yellow wire must settle under this level after a tune for it to count as tuned (default 4.5 V, 0 to 6.0; 0 = no check). While DoneOk, a level at or above it (the tuner was switched off and on again) sets the state back to Idle
- `mcp2221_section_expanded`: open/closed state of the status panel MCP section

**Live state and settings from a client (v2.14.2).** The tuner packet (`EquipmentStatus` with `DeviceType` 0x02) carries the tuner state in `switch_a`, whether there is a tuner for the active antenna in `switch_b`, and in `labels` every tuner with its yellow wire and its five settings (`sdr_remote_core::tuner_settings`). Tuners are separated by `|`, the fields of one tuner by `;`, in this order:

```
slot;label;connected;yellow_V;threshold;hysteresis;min_press;min_tune;tuned_below;active_edge;idle_edge;clamped
```

`slot` is the slot in the conf (from 0), `label` the name (the MCP2221A serial, without the two separators), `connected` and `clamped` are 0 or 1, and `yellow_V` is empty without a reading. The two edges are the levels in volts the bridge compares each reading to; `clamped` says they were adjusted because the combination of threshold and hysteresis would never switch. A tuner with fewer than twelve fields is skipped, and a client does not read fields after the twelfth. An older client does not read the tuner's `labels`.

A client sets one setting with an `EquipmentCommand` `CMD_TUNE_SET = 0x03`, beside `CMD_TUNE_START = 0x01` and `CMD_TUNE_ABORT = 0x02`. The data is 6 bytes: slot (u8), setting (u8), value (f32, big-endian). The setting names its own tuner (the slot), not the one on the active antenna. The server clamps the value to its range and sets it on the bridge and in the conf, so it applies to the next tune and survives a restart. Data of another length, an unknown setting or a slot without a tuner is logged and otherwise ignored.

| No | Setting | Range | Step | Conf key |
|----|---------|-------|------|----------|
| 1 | threshold | 0.5 to 4.5 V | 0.01 V | `tuner<N>_threshold_v` |
| 2 | hysteresis | 0.1 to 2.0 V | 0.01 V | `tuner<N>_hysteresis_v` |
| 3 | minimum press | 0 to 2000 ms | 10 ms | `tuner<N>_min_press_ms` |
| 4 | minimum tune time | 0 to 10000 ms | 100 ms | `tuner<N>_min_tune_ms` |
| 5 | tuned below | 0 to 6.0 V (0 = no check) | 0.05 V | `tuner<N>_tuned_below_v` |

The two in ms are rounded to whole milliseconds.

Legacy v2.0.2 keys (`tuner_assume_tuned`, `tuner{1,2}_assume_tuned`, `threshold_ratio`, `baseline_override`) are silently ignored on load: existing config files do not break.

**PA protection:** during tuning SPE Expert or RF2K-S is automatically put in Standby and restored to Operate afterwards.

**Stale detection:** DoneOk turns grey if the VFO frequency has shifted more than 25 kHz from the last successful tune (tracked per tuner slot so a second tuner does not inherit the first tuner's frequency).

**USB auto-reconnect:** the tuner thread retries every 5 s while the bridge is disconnected; a successful reconnect resets the timer. No exponential back-off.

### SPE Expert 1.3K-FA Linear Amplifier

Linear amplifier, 1300W.

**Connection:** like every serial device on the server (Amplitec, UltraBeam, SPE Expert) it runs through `serial_link`: the worker thread opens the port itself, reopens it when the link is lost, and retries every 5 s while the port is missing, including when the device is off at server start. One warning per outage, one line when the port opens again while the device does not answer yet, one line when it is back. It is opened again only on a hard I/O error (the port lost); an amplifier that is off but on USB only times out and keeps its port, because opening it can move RTS and an RTS pulse switches the amplifier on.

**Hardware protocol:** Proprietary binary protocol with `0xAA 0xAA` preamble + command byte + data + XOR checksum.

| Command | Byte | Description |
|---------|------|-------------|
| Status query | 0x00 | Full status |
| Operate | 0x01 | Operate mode |
| Standby | 0x02 | Standby |
| Tune | 0x03 | Start tune cycle |
| Antenna | 0x04 | Switch antenna |
| Input | 0x05 | Switch input |
| Power level | 0x06 | L/M/H |
| Band up/down | 0x07/0x08 | Band switching |
| Power on/off | 0x09/0x0A | On/off |

**Status:** band, antenna, input, power level, forward/reflected power, SWR, temperature, voltage, current, alarm/warning flags, ATU bypass.

**UI:** Power bar with peak-hold and automatic scale (L=500W, M=1000W, H=1500W), telemetry, optional protocol log.

### RF2K-S Linear Amplifier

RF2K-S (RFKIT) solid-state linear amplifier.

**Connection:** TCP/IP (e.g. `192.168.1.3:8080`).

**Status:** band, frequency, temperature, voltage, current, forward/reflected power, SWR, error state, antenna type/number, tuner mode/setup, max power, device name.

**Commands:** rf2k_operate(bool), rf2k_tune, rf2k_ant1..4/ext, rf2k_error_reset, rf2k_close, rf2k_drive_up/down, rf2k_tuner (mode/bypass/reset/store/L/C/K control).

**UI:** Band and frequency display, forward/reflected power with SWR, temperature, voltage, current, antenna selection (4 + ext), built-in tuner control, error status with reset button.

### UltraBeam RCU-06 Antenna Controller

Controller for UltraBeam steerable Yagi antenna. Controls element lengths via stepper motors over a long (typically 50 m) cable to the mast. The RCU-06 itself tracks motor positions via encoders on that cable; ThetisLink only relays user commands and reads back status.

**Connection:** like every serial device on the server (Amplitec, UltraBeam, SPE Expert) it runs through `serial_link`: the worker thread opens the port itself, reopens it when the link is lost, and retries every 5 s while the port is missing, including when the device is off at server start. One warning per outage, one line when the port opens again while the device does not answer yet, one line when it is back. It also reopens after six polls in a row without an answer (about 15 s).

**Hardware protocol:** Proprietary framed binary protocol over RS-232 (USB-serial, 19200 baud). Frame format: `STX` (0xF5) + DLE-quoted (`SEQ`, `COM`, `DAT…`, `CHK`) + `ETX` (0xFA). DLE byte is `0xF6`. Checksum init `0x55`, per-byte `chk = (chk ^ b) + 1` over `SEQ + COM + DAT…`; verifying receive is "compute over `SEQ + COM + DAT… + CHK` should yield 1".

| Command | ID | Description |
|---------|----|----|
| Status query | 1 | Band, direction, per-motor moving bitfield, controller state, frequency |
| Retract | 2 | Retract all elements (transport position) |
| Set frequency | 3 | kHz + direction (normal / 180° / bidirectional) |
| Read elements | 9 | Element positions in mm (6 × u16) |
| Motor progress | 10 | Distance travelled (mm) + completion (0..60), single combined value for both motors |
| Modify element | 12 | Manually set one element length |

**Status response (14 bytes DAT), per-motor bitfield (v2.0.0):**

| Byte | Field | Notes |
|------|-------|-------|
| 0 | fw_major | Firmware major (e.g. 0x42 = 66) |
| 1 | fw_minor | Firmware minor (e.g. 0x04 = 4) |
| 2 | operation | 0=normal, 2=user_adj, 3=setup |
| 3-4 | frequency_khz | LE u16, kHz |
| 5 | band | 0=6m … 10=160m |
| 6 | direction | 0=normal, 1=180°, 2=bidir |
| 7 | flags | bit 0 = "any motor moving" / busy flag |
| 8 | controller_state | Internal state byte (typically 0x22 / 0x23); not motion |
| **9** | **motors_moving** | **Per-motor bitfield: bit 0 = motor 1, bit 1 = motor 2.** 0x00 = idle, 0x01 = only M1 moving, 0x02 = only M2, 0x03 = both. |
| 10 | freq_max_mhz | Maximum frequency (MHz) |
| 11-13 | trailing / reserved | Ignored by ThetisLink |

Pre-v2.0.0 the parser read byte 8 as `motors_moving`: that byte is actually a controller-state value that is non-zero even when idle, so the motor-progress poll triggered continuously and the per-motor display was meaningless. From v2.0.0 the parser reads byte 9 (validated by tracking byte transitions during a 40m → 20m band-switch and a retract operation: the bit that stays set longer corresponds to the motor with the larger element-position delta).

**Motor progress (CMD 10) is a single combined value** for both motors. The RCU-06 firmware does not expose per-motor progress. ThetisLink shows two M1 / M2 status indicators (driven by the byte 9 bitfield) plus one shared progress bar.

**Unsolicited broadcasts:** Approximately every 84-148 seconds the RCU-06 sends a 3-burst sequence of unsolicited frames containing the same DAT as a CMD_STATUS response but with `COM = 0x00` and a checksum that uses a different init/algorithm: `read_packet` reports these as "Checksum mismatch (got 129)". The poll loop recovers automatically within ~30 seconds. Logged at debug level. No functional impact (motor positions are tracked by the RCU-06 itself, independent of our PC link).

**UI:** Frequency/band display, direction indicator (forward/reverse), per-motor M1 + M2 indicators, shared motor-progress bar, element lengths per element, retract button.

### EA7HG Visual Rotor

Rotor controller for rotatable antennas. Arduino Mega 2560 with W5100 LAN module.

**Connection:** UDP to a user-configured `host:port` (no fixed default; e.g. `192.168.1.4:3010`). Based on the Prosistel protocol.

**Commands:**

| Command | Description |
|---------|-------------|
| `AA?` + CR | Position query. Response: `STX A,?,<angle>,<status> CR` |
| `AAG<nnn>` + CR | GoTo angle (nnn = 000-360 degrees) |
| `AAG999` + CR | Emergency stop |

**Important:** No STX (0x02) prefix when sending. The response from the Arduino does include STX.

**Status:** `R` = Ready (stationary), `B` = Busy (rotating).

**Polling:** Every 200ms. Offline after 3 seconds without response.

**ThetisLink protocol:**
- **Status labels:** `angle_x10,rotating,target_x10` (angle in tenths of degrees, 0-3600)
- **Commands:** CMD_ROTOR_GOTO (0x01, data=angle_x10 LE u16), CMD_ROTOR_STOP (0x02), CMD_ROTOR_CW (0x03), CMD_ROTOR_CCW (0x04)

**UI:** Clickable compass circle with green needle (current position), yellow line (target position), N/E/S/W labels with 30-degree tick marks, STOP button, GoTo text field.

---

## 16. Spectrum/Waterfall

### TCI IQ Mode

In TCI mode the server receives IQ data via the TCI WebSocket (`IQ_STREAM`). The server processes complex float32 I/Q pairs via the FFT pipeline.

```
TCI IQ_STREAM (receiver 0 or 1) -> Complex float32 I/Q pairs -> Accumulation
-> Blackman-Harris window -> Complex FFT forward (rustfft)
-> FFT-shift (DC to center)
-> |c|^2 normalization (/ N^2)
-> dB scale -> 0-255 mapping (-150 dB -> 0, -30 dB -> 255)
-> EMA smoothing (alpha=0.4)
-> Per-client extract_view(zoom, pan) -> max 32768 bins
-> Rate limit (fps per client)
-> SpectrumPacket -> clients
```

### TCI IQ Stream

Spectrum data comes via the TCI WebSocket IQ stream.

- **Source:** TCI `IQ_STREAM` command, receiver 0 (RX1) and receiver 1 (RX2)
- **Sample format:** Float32 I/Q pairs
- **Sample rate:** see "DDC sample rate per RX" below
- **Consumer:** Dedicated tokio task drains IQ channels to the spectrum processor

### DDC sample rate per RX

The IQ sample rate is configurable per receiver via the **DDC sample rate dropdown** in the client (Spectrum panel).

| Sample rate | Stock v2.10.3.15 | PA3GHM fork | Notes |
|-------------|------------------|---------------------|-------|
| 48 kHz | yes | yes | minimal IQ window, lowest CPU/network |
| 96 kHz | yes | yes | |
| 192 kHz | yes | yes | |
| 384 kHz | yes | yes | default |
| 768 kHz | no | yes | requires `tci_caps_ex` + `ddc_sample_rate_ex` |
| 1536 kHz | no | yes | maximum, requires fork |

- **Stock TCI** (`IQ_SAMPLERATE`): the rate is global per Thetis instance. Setting it for RX1 also affects RX2; the client dropdown clamps to the global value.
- **Fork TCI `_ex`** (`ddc_sample_rate_ex:<rx>,<rate>;`): rate is selectable independently per RX0 and RX1. The server emits a push update (`ddc_sample_rate_ex:<rx>,<rate>;`) so other clients see the change live.
- **Network impact**: Float32 I/Q at 1536 kHz is ~12 MB/s raw. Opus on the audio path is unaffected; only the IQ stream scales with the rate. ThetisLink streams IQ from the server's process memory to the client's spectrum processor: there is no IQ over UDP to the client; only `SpectrumPacket` (binned + smoothed) goes over the wire.
- **FFT size**: `ddc_fft_size()` scales with sample rate; the bins/pixel ratio remains constant across rates.

### FFT Configuration

Dynamic FFT size based on sample rate (`ddc_fft_size()` in `lib.rs`):

```rust
pub fn ddc_fft_size(sample_rate_hz: u32) -> usize {
    let target = (sample_rate_hz as usize) * 8 / 25;
    target.next_power_of_two().max(4096)
}
```

87.5% overlap (hop = FFT size / 8) for Thetis-quality frequency resolution.

**Configurable FFT size (client -> server):**

| FFT size | Hz/bin @384kHz | FFT/sec | Data window |
|----------|---------------|---------|-------------|
| 32768 | 11.7 | ~94 | 85ms |
| 65536 | 5.9 | ~47 | 171ms |
| 131072 (auto) | 2.9 | ~23 | 341ms |
| 262144 | 1.5 | ~12 | 683ms |
| 524288 | 0.7 | ~6 | 1365ms |

The desktop row offers the sizes from 32K up to `MAX_FFT_SIZE_K` that are at most four times the sample rate, and the
server clamps any request to that limit; Auto (0) follows `ddc_fft_size()`. The size is one per receiver, shared by
every client: a client sends it only with that spectrum open (when it opens, when the size is chosen, on a new
session, and when it comes back from a Yaesu to Thetis), and a VRX
spectrum, which is cut from its receiver's FFT, sends its receiver's size once per open. On Auto (0) a client sends nothing on an open or a new session; choosing Auto with the spectrum open sends 0. A zoom step sends none.

### Server-Side Zoom/Pan

Each client has its own zoom/pan state on the server. The smoothed buffer is calculated once per FFT frame; a view is extracted per client:

- **extract_view(zoom, pan, max_bins)**: selects visible bins, decimates to max 32768
- **Float stride**: `stride = visible as f64 / max_bins as f64`, covers full visible range
- **Max-per-group**: preserves signal peaks during decimation
- **center_freq_hz + span_hz**: per-view frequency metadata in Hz precision

### Frequency Tracking

- Server receives VFO frequency via TCI push (`vfo:0,0,freq;`)
- `center_freq_hz` in SpectrumPacket = Hz precision
- DDS center freq from TCI `dds:0,freq;`
- Band change detection: buffer reset on jump > sample_rate/4

### VFO Marker Stability

- Client `pending_freq` tracking prevents VFO marker bounce during tuning
- `pending_freq` is cleared once the server reports exactly that frequency (after at least 200 ms), or after 1 s
- During pending: the VFO marker follows the requested frequency without smoothing

### Desktop Client Rendering

- **Spectrum plot** (150px): cyan spectrum line, max-per-pixel aggregation (bins -> pixels)
- **Waterfall** (150px): scrolling texture with ring buffer, contrast setting
- **VFO marker**: red vertical line, stable during tuning (pending_freq pinning)
- **Filter passband**: grey background + yellow border lines, signed Hz offsets
- **Band markers**: only visible when band is within display range
- **Band highlight**: memory buttons turn blue at active band
- **Dynamic freq axis**: tick spacing adapts to zoom level
- **Scroll-to-tune**: scroll wheel in spectrum or waterfall = +/- 1 kHz
- **Drag-to-tune**: click and drag in spectrum = VFO follows mouse (100 Hz snap)
- **Click-to-tune**: single click on spectrum -> VFO moves (1 kHz snap)
- **Zoom/Pan sliders**: server-side zoom (1x-1024x), pan with 100ms debounce
- **Ref level (-90..0 dB) / range (20..130 dB) sliders**: configurable display range
- **Waterfall contrast slider**: power curve adjustment
- **Colormap**: black -> blue -> cyan -> yellow -> red -> white (5-point linear)

### TX Spectrum Auto-Override

On PTT the server automatically overrides the spectrum display:
- **TX:** Ref level -30 dBm, range 100 dB (120 dB with PA active)
- **RX:** User settings restored

### Android Client

- **SpectrumPlot**: Compose Canvas, 120dp high
- **WaterfallView**: Bitmap ring buffer, 100dp high
- **FPS**: 5 fps default (saves 4G bandwidth)
- **Toggle**: Button in MainScreen
- **Click-to-tune**: tap on spectrum -> VFO moves

### Test Spectrum Generator

Without IQ data the server generates simulated spectrum:
- DDC test: signals around VFO (+/- 10 kHz, +/- 30 kHz, +/- 50 kHz, +/- 65 kHz) + noise floor
- Available for UI development without hardware

---

## 17. RX2/VFO-B Support

### Overview

ThetisLink provides full support for the second receiver (RX2), on a radio that has one. This includes independent audio, spectrum/waterfall, and all controls.

### Audio

In TCI mode the server receives RX2 audio via `RX_AUDIO_STREAM` with receiver=1. The server encodes this separately and sends as `AudioRx2` (0x0E) to clients that have RX2 enabled.

### Spectrum

RX2 spectrum is processed in an independent `Rx2SpectrumProcessor`, identical to the RX1 pipeline but with its own state:
- IQ data from TCI `IQ_STREAM` receiver=1
- Own zoom/pan/fps per client
- Own smoothed buffer and FFT pipeline

### Per-client RX2 spectrum state

| Setting | Range | Default |
|---------|-------|---------|
| rx2_spectrum_enabled | bool | false |
| rx2_spectrum_fps | 5-30 | 10 |
| rx2_spectrum_zoom | 1.0-1024.0 | 1.0 |
| rx2_spectrum_pan | -0.5 to 0.5 | 0.0 |

### RX2 TCI Commands

| TCI command | Function | Range |
|-------------|----------|-------|
| `vfo:0,1,Hz;` | VFO-B frequency | u64 Hz |
| `modulation:1,mode;` | RX2 mode | LSB/USB/CW/AM/FM/DIGU/DIGL/SAM |
| `rx_volume:1,0,dB;` | RX2 AF volume | -60..0 dB (0..100% in UI) |
| `rx_filter_band:1,low,high;` | RX2 filter low/high cut | Signed Hz |
| `rx_nr_enable_ex:1,enabled,level;` | RX2 NR level | 0-4 (0=off, 1-4=NR1-NR4) |
| `rx_anf_enable:1,bool;` | RX2 ANF | true/false |
| `MeterPacket` push | RX2 S-meter | dBm via binary push |

### Desktop Client: Joined/Split Popout Windows

Two display modes:

**Split mode:** Clicking "Pop-out" opens two separate windows (RX1 + RX2).

**Joined mode:** After clicking "Join" both windows are merged:

```
+──────────────────────────────────────────────────────────+
│  VFO-A controls          │  [Join]  VFO-B controls       │
│  14.345.000 Hz  S9+10    │  7.073.000 Hz  S7             │
│  [LSB] [USB] [AM] [FM]   │  [LSB] [USB] [AM] [FM]       │
+──────────────────────────────────────────────────────────+
│  ═══════════════════ RX1 Spectrum ═══════════════════    │
│  ═══════════════════ RX2 Spectrum ═══════════════════    │
+──────────────────────────────────────────────────────────+
```

### VFO Sync / Swap

- **VfoSync** (ControlId 0x14): VFO-B automatically follows VFO-A frequency
- **VfoSwap** (ControlId 0x19): swaps VFO A and B frequencies (maps to TCI `vfo_swap_ex;`)

### Diversity

Full diversity support with controls for enable, reference source (RX1/RX2), source (RX1+RX2/RX1/RX2), gain per receiver (3 decimals), and phase adjustment. Interactive circle plot (desktop + Android) shows real-time phase/gain vector.

**Smart Auto-Null** (Thetis-side, ~9 seconds):
1. Equalize: diversity off, RX1/RX2 meters separate, gain set automatically
2. Coarse sweep: 450 degrees (360+90 overlap) AVG sweep in configurable steps
3. Fine phase: +/-15 degrees around coarse null in 1 degree steps
4. Gain optimization: +/-6dB around equalized gain in 0.5dB steps
5. Comparison: diversity off/on with result in dB

Parameters configurable via `diversity-smart.txt` (A-line):
`A coarseStep coarseSettle fineRange fineStep fineSettle gainRange gainStep gainSettle`

During the sweep Thetis broadcasts real-time `diversity_phase_ex` and `diversity_gain_ex` to all TCI clients, causing the circle plot to animate live.

---

## 18. Multi-channel Audio (v0.6.5)

Replaces the separate Audio (0x01), AudioRx2 (0x0E) and AudioBinR (0x1A) packets with a single **AudioMultiCh (0x1B)** packet that bundles per-channel mono Opus frames. Each channel is independently encoded and included in the same UDP packet.

### Channel IDs

| ID | Channel | Codec | Sample rate | Present when |
|----|---------|-------|-------------|--------------|
| 0 | RX1 | Opus narrowband | 8 kHz | Always (Thetis RX) |
| 1 | BinR | Opus narrowband | 8 kHz | Binaural on (RX1 right channel) |
| 2 | RX2 | Opus narrowband | 8 kHz | RX2 enabled |
| 3 | Yaesu RX | Opus narrowband | 8 kHz | Yaesu radio (FT-991A / FTX-1) connected |

CH3 (Yaesu) is added when a Yaesu radio (FT-991A or FTX-1) is connected via USB serial + USB Audio CODEC. The Yaesu RX path runs in parallel with the Thetis RX path; the client mixes CH0 (or CH1/2) and CH3 according to the user's audio routing settings. On Yaesu PTT the server captures from the client mic into Yaesu CH3 TX (Opus wideband 16 kHz, see §26) and routes Thetis RX away from the speaker for the duration of TX.

### Advantages

- **Zero L/R desync:** Binaural left and right are in the same packet with identical sequence/timestamp. No jitter difference between channels.
- **Atomic delivery:** All channels from the same timestamp arrive together or are lost together.
- **Per-client filtering:** Server sends all channels; client takes only what it needs. Android receives only CH0 (RX1) by default to save bandwidth.
- **Backward compatible:** Old Audio/AudioRx2 packets are still accepted as fallback.

### Packet format

See section 5 (UDP Protocol), AudioMultiCh (0x1B).

---

## 19. Audio Routing: Mono/BIN/Split (v0.6.5)

Client-side audio routing via the **Audio** dropdown (desktop) or settings (Android). Determines how received channels are mixed to the speaker.

### Modes

| Mode | Behavior | Required channels |
|------|----------|------------------|
| **Mono** | RX1 mono to both ears. RX2 mono to both ears (mix). | CH0 (+CH2 if RX2 on) |
| **BIN** | RX1-L left ear, BinR right ear (binaural). RX2 mono to both ears. | CH0, CH1, (+CH2) |
| **Split** | RX1 left ear, RX2 right ear. | CH0, CH2 |

### BIN mode and TX

Binaural is automatically disabled during TX. This is a workaround for a Thetis side-effect: BIN on during TX causes audio artifacts. The server disables `rx_bin_enable` on PTT-on and restores it on PTT-off. This is transparent to the user.

### ControlId

`AudioMode` (0x62): value 0=Mono, 1=BIN, 2=Split. Client-side only, not sent to server.

---

## 20. FEC Recovery (v0.6.5)

Improved lost-frame reconstruction via Opus Forward Error Correction in the jitter buffer.

### Mechanism

1. Jitter buffer detects a missing frame (sequence gap)
2. **Peek-ahead:** buffer checks if the next frame is already available
3. If the next frame is available: `decode_fec()` on that frame with `fec=true` reconstructs the missing frame from the embedded FEC data
4. If not available: standard PLC (Packet Loss Concealment) via `decode(None)`

### Properties

- Transparent improvement: no extra bandwidth, FEC data is already in the Opus frame (set via `set_inband_fec(true)` and `set_packet_loss_perc(...)`)
- Effective for spread loss (1-2 frames lost, next intact)
- Not effective for burst loss (multiple consecutive frames lost)

### Since v2.9.0

This section described the v0.6.5 model, which is out of date in three ways:

- **Error correction is not fixed at 10%.** The server measures the loss and
  switches correction on and off: "error correction on at N%" and "link clean
  again; error correction off". That is also why a fault on this path can come
  and go with the quality of the link.
- **Each stream picks its own format, and that choice can no longer be left
  out.** Decoder, resampler and the wideband flag belong to one type per stream
  (`RxStream`). Until 2.9.0 concealment and error correction always ran through
  the narrowband decoder, whatever arrived.
- **A gap is the codec, and nothing added to it.** Opus extrapolates from the
  stream's own signal, which is why a dropout sounds like your own receiver. On
  band noise it does not fade: measured across four seconds it holds the level,
  so nothing needs to be generated on top. (2.9.0 briefly did generate noise and
  2.9.1 removed it; the 260 ms fade figure quoted for that applies to speech.)
- **Concealment follows the subscription.** A channel the operator has switched
  off is not concealed, and switching it off forgets that decoder's history: on
  all six streams, the two radio slots included. A reconnect clears all six too,
  which until 2.9.1 only the three Thetis streams did.
- **A gap early in a listening session is silent.** The codec needs to have
  decoded for a while before it has anything to extrapolate from, and the two
  formats are separate decoders, so switching between them starts the other from
  nothing. **The two do not take equally long.** Narrowband is carrying the band
  again within seconds; wideband needs far longer, which is why the same test on
  the same channel gives a different answer depending on which format is running.
  Measured by ear on a radio stream against RX1, switching only the format.
- **Band labels are wider than any one country's allocation.** `band_label` and
  `freq_to_band` name a frequency and key per-band preferences; they decide
  nothing that is transmitted, so a channelised band like 60m is covered in full
  (5.250-5.450 MHz) rather than per region. `dxcluster::freq_to_band` on the
  server is a separate function with the same name that gates DX spots: keep
  the two in step.
- **Concealment stops after eight seconds.** It is there to carry a hiccup, not
  to stand in for a link that is gone.


---

## 21. Audio Recording and Playback (v0.6.6)

WAV recorder for RX audio in the client, with playback to speaker or TX.

### Recording

- Per audio source: **RX1**, **RX2**, **Yaesu 1**, **Yaesu 2**, **VRX1**, **VRX2** (v2.4.0), each with its own checkbox in the Server tab, shown only when that source is available/enabled
- Format: WAV, 16-bit mono (PCM). The sample rate follows the decoded stream rate: typically **8 kHz** (narrowband) or **16 kHz** (wideband), i.e. it tracks the RX-bandwidth setting; it is fixed on the first write of each file
- Filename: automatically with timestamp, e.g. `rx1_2026-04-05_14-30-00.wav`
- Recording starts/stops via checkboxes in the client GUI
- PCM after Opus decode, before resampling to device rate. Thetis and VRX as decoded; a Yaesu with the receive correction the speaker and the meter get (`yaesu_rx_correction`, not the volume), since 2.13.1; from a server that applies the gain itself (2.14.2) it is already in the audio and the client adds nothing

### Playback

Two modes:

| Mode | Description | PTT |
|------|-------------|-----|
| **Speaker** | Plays WAV via the local speaker. No network, no PTT. | Not needed |
| **TX inject** | Injects WAV audio into the TX pipeline (replaces microphone). Only active during PTT. | Required |

With TX inject the WAV data is mixed frame-by-frame (20ms) into the TX audio stream, as if it came from the microphone. Stops automatically at end of file or on PTT-off.

---

## 22. Ultra Diversity Auto-Null (v0.6.6)

Alternative to Smart Auto-Null: a continuous sweep algorithm that is more accurate by compensating for AVG meter lag.

### Algorithm

1. **Forward sweep**: 0 to 450 degrees in 1 degree steps, continuous (no per-step settle), reads AVG S-meter at each step
2. **Backward sweep**: 450 back to 0 degrees in 1 degree steps, same approach
3. **True null**: average of forward and backward minimum-phase. This compensates the AVG meter lag: forward measures "too late" (after the true minimum), backward measures "too early", the average is the actual minimum.
4. **Gain optimization**: sweep gain around the equalized value at the found null phase
5. **Comparison**: diversity off vs. on, result in dB difference

### Difference from Smart Auto-Null

| | Smart Auto-Null | Ultra Auto-Null |
|-|-----------------|-----------------|
| Steps | Coarse (configurable) + fine (1 degree) | 1 degree over full range |
| Settle | Per-step settle time | No settle, continuous |
| Direction | Forward only | Forward + backward |
| Accuracy | Depends on settle tuning | Compensates AVG lag automatically |
| Location | Thetis-side | Server-side |

---

## 23. Spectrum Colors (v0.6.7)

Level-dependent spectrum colors matching the waterfall colormap.

### Color gradient

Spectrum line and waterfall use the same normalization and the same color gradient:

| Level | Color |
|-------|-------|
| Low (noise floor) | Blue |
| Below average | Cyan |
| Average | Yellow |
| High (signal) | Red |
| Very high (strong signal) | White |

### Normalization

Each bin is normalized with the same `ref_db` and `range_db` parameters as the waterfall:

```
t = clamp((bin_db - ref_db + range_db) / range_db, 0.0, 1.0)
```

A `color_floor` of 0.25 ensures the noise floor is not black but dark blue, for better visibility.

### Platform-consistent

Desktop (egui) and Android (Compose Canvas) use identical color calculation. The colormap is hardcoded (not configurable).

---

## 24. CAT-to-TCI Translation (historical, v0.6.7)

In v0.6.7 the server learned to internally translate ZZ-style CAT commands to their TCI equivalents when the auxiliary CAT connection was unavailable. **In v2.0.0 the auxiliary CAT path is removed entirely**, so this translation layer is no longer needed at runtime: every internal command is already a TCI command. The legacy mapping below remains useful for users connecting external CAT clients to the Thetis CAT server (Thetis-side, not ThetisLink-side).

| Legacy CAT | TCI equivalent |
|------------|----------------|
| `ZZFA{freq}` | `vfo:0,0,{freq}` |
| `ZZFB{freq}` | `vfo:0,1,{freq}` |
| `ZZMD{mode}` | `modulation:0,0,{mode}` |
| `ZZME{mode}` | `modulation:0,1,{mode}` |
| `ZZTU{0/1}` | `tune:0,{true/false}` |
| `ZZTX{0/1}` | `trx:0,{true/false}` |

The v0.6.7 helper still ships in source as `cat_to_tci()` (in `ptt.rs`) for the single edge-case where a server-internal call site historically used a ZZ string; it now feeds straight into the TCI sender.

---

## 25. Remote Shutdown (v0.6.7)

In addition to remote reboot (existing), remote shutdown is now also available. Both commands go via EquipmentCommand packets.

### Commands

| Command | ID | Execution | Delay |
|---------|-----|-----------|-------|
| Reboot | `CMD_SERVER_REBOOT` (0x01) | `shutdown /r /t 5 /f` | 5 seconds |
| Shutdown | `CMD_SERVER_SHUTDOWN` (0x02) | `shutdown /s /t 5 /f` | 5 seconds |

### UI

- **Desktop client:** buttons in the Server tab (confirmation dialog)
- **Android:** buttons in the Settings menu (confirmation dialog)

The server executes the command on the Windows host where the server is running. The `/f` flag forces all applications to close.

---

## 26. Yaesu FT-991A / FTX-1 Integration

### Overview

The FT-991A is controlled via USB serial (CP210x) and USB Audio CODEC. The server communicates via CAT ASCII commands (38400 baud, 8N1, hardware flow control RTS/CTS) on the Enhanced COM Port.

### Audio paths

| Path | Direction | Codec | Sample rate | Bandwidth |
|------|-----------|-------|-------------|-----------|
| Yaesu RX | 991A USB -> server -> client | Opus narrowband | 8 kHz | ~13 kbps |
| Yaesu TX | Client mic -> server -> 991A USB | Opus wideband | 16 kHz | ~24 kbps |

**FM -> DATA-FM transparency (auto-DFM):** On Yaesu PTT the server automatically switches from FM to DATA-FM (needed for USB mic) and restores after PTT-off. The user only sees FM in all lists.

Detailed flow (PTT-toggle, server-driven). The server uses **cached** Yaesu status (populated by the 500 ms `IF;` poll loop and incremental updates). It does not actively read state at PTT transitions.

1. **PTT-on** (cached fields read: `mode_char`, `auto_dfm_active`, `vfo_select` for memory-mode flag, `memory_channel`):
   - If `mode_char == '4'` (FM) **and** `auto_dfm_active == false`:
     - Send `MD0A;` (DATA-FM on the FT-991A: mode digit `A`, **not** `MD08;`).
     - Sleep 50 ms so the radio's mode-change transient settles before TX comes up.
     - Set cached `auto_dfm_active = true` and `auto_dfm_saved_memory_channel` = `memory_channel` if currently in memory mode (`vfo_select == 1`) and `memory_channel > 0`, else 0.
     - Send `TX1;`.
   - If already in DATA-FM (`auto_dfm_active == true` from a previous toggle, or never in FM): just send `TX1;`, no mode change.
   - If `mode_char == '4'` in memory mode but `memory_channel == 0`: a warning is logged ("state not initialised") and no MC-restore will be possible at PTT-off. This catches the IF-poll-init-transient (~100 ms after cold-boot) where the cached memory channel has not arrived yet.
2. **TX**: Yaesu USB CODEC plays out client mic audio at 16 kHz Opus.
3. **PTT-off** (cached field read: `auto_dfm_saved_memory_channel`):
   - If `auto_dfm_active == true`:
     - Send `TX0;`.
     - Sleep 100 ms for the TX-transition to settle before mode-change.
     - Send `MD04;` to restore FM.
     - If `auto_dfm_saved_memory_channel > 0`: sleep 50 ms, then send `MC<nnn>;` (zero-padded, e.g. `MC012;`) to recall the saved memory channel. The radio re-enters memory mode with channel name, scanning state etc. preserved.
     - Clear cached `auto_dfm_active = false` and `auto_dfm_saved_memory_channel = 0`.
   - Else (radio was not auto-DFM'd by us): send `TX0;` and stop.
4. **Edge cases**:
   - Mode-change in memory mode forces the FT-991A out of memory mode into the VFO of that channel: this is unavoidable for getting USB mic audio routed. The MC-restore at PTT-off recovers memory mode.
   - If serial reconnect happens during TX, the cached memory channel is dropped. The user lands in DATA-FM/VFO and has to re-recall the memory channel manually.

The `auto_dfm_active: bool` and `auto_dfm_saved_memory_channel: u16` fields live on the cached Yaesu status struct (0 = no saved channel).

### Receive gain on the server (v2.14.2)

Each Yaesu's receive gain is set on the server and applied there, to the radio's audio before the squelch and the Opus encoder (`sdr_remote_core::yaesu_rx_gain`, `sdr-remote-server/src/yaesu_rx_gain.rs`). The recording, the level meter and the speaker of desktop and phone therefore all hear the same. Each server has its own value, because the operating system decides how loud a radio's USB sound card delivers.

Server settings (`thetislink-server.conf`):

- `yaesu_rx_gain_db` / `yaesu2_rx_gain_db`: the gain of radio 1 and radio 2 in dB, from -12 to +30 in steps of 0.5. Empty is the model's default, from the table `yaesu_rx_levels_tuned` chooses: factory FT-991A +10 dB and FTX-1 +24.5 dB, tuned FT-991A +6 dB and FTX-1 +2 dB. A value outside the range is clamped; NaN reads as empty.

The server screen sets the value with a slider or with a level button. The level button listens for three seconds to what the radio delivers, before the gain, and sets the gain so a station's peaks land at -10 dBFS. For that it takes not the loudest 20 ms frame but the frame a tenth from the top. Below -60 dBFS it finds no station; when not enough audio arrives within six seconds, because nobody listens to the radio, it finds nothing. In both cases the gain stays. A gain that is too high clips at full scale.

The server says it applies the gain with bit 3 of byte 10 of `YaesuPresence` (0x2E); a client then adds no correction of its own.

### Memory Channel Editor

Reads/writes memory channels via the **MT command** (Memory Tag):
- **Read:** `MT{nnn};` -> response with freq, mode, tone, shift + 12-char name
- **Write:** `MT{nnn}{freq}{clar}{mode}0{tone}{tonenum}{shift}0{TAG12};`
- **Recall:** `MC{nnn};` switches to memory mode + selects channel
- On recall via ThetisLink the radio stays in memory mode (scanning works)

Fields per channel: name, RX freq, TX freq (calculated from offset), mode, offset direction, offset freq, tone mode, CTCSS tone, AGC, NB, DNR, IPO, ATT, tuner, skip, step.

### EX Menu Editor (153 items)

All 153 setup menu items are readable and settable via the **EX command**:
- **Read:** `EX{nnn};` -> response `EX{nnn}{P2};`
- **Write:** `EX{nnn}{P2};` with P2 in fixed field length (1-8 digits)
- Enumeration items show a dropdown, numeric items a text field
- Changed values marked with * (deviation from default)
- Read-only items (RADIO ID) are shown in grey
- **Warning:** menu 031-033 (CAT RATE/TOT/RTS) changes may break the connection

### Radio Controls (Yaesu Popout Window)

| Control | CAT command | Notes |
|---------|-------------|-------|
| A/B (swap) | `SV;` | Swaps VFO A <-> B frequencies |
| V/M | `VM;` | Toggle VFO <-> Memory mode |
| Mode (8 buttons) | `MD0{x};` | LSB/USB/CW/CW-R/FM/AM/DIG-U/DIG-L |
| Band +/- | `BU0;`/`BD0;` | Band up/down (VFO-A) |
| Mem +/- | `MC{n};` | Step to the next/previous **filled** memory channel (skips empty); FT-991A covers 1-117 (incl. PMS 100-117), FTX-1 uses its own 5-digit form |
| A=B | `AB;` | Copy VFO A -> B |
| Split | `ST1;`/`ST0;` | Split mode toggle |
| Scan | `SC1;`/`SC0;` | Memory/VFO scan toggle |
| Tune | `AC002;`/`AC000;` | Tuner on/off |
| SQL | `SQ0{nnn};` | Squelch slider (0-255) |
| PWR | `PC{nnn};` (991A) / `PC{head}{nnn};` (FTX-1) | RF power slider, clamped 5 W…per-band max (`tx_power_max()` from the EX max-power menus) |
| MIC | `MG{nnn};` | Mic gain slider (0-100) |
| RF Gain | `RG0{nnn};` | RF gain slider (0-255) |

### VFO/Memory Status

Server polls `IF;` every 500ms. P7 field gives the mode:
- **VFO** (green): normal
- **VFO Split** (orange): split mode active
- **MEM nn name freq** (blue): memory mode with channel name

### Auto-reconnect

On power loss of the 991A:
1. Serial thread detects 5s no response -> status disconnected
2. Client shows "Power OFF"
3. Every 3s the server attempts to reconnect
4. On success: serial + audio capture + output are rebuilt
5. Persistent audio channels survive reconnects (network loops do not need to restart)

---

### CTCSS / DCS per memory channel (v2.7.0)

The tone *frequency* is not part of the memory record: `MT`/`MR` carry the tone
**mode** but their P9 field is fixed `00`. The tone itself is a property of the
channel the radio is currently sitting on, read and written with `CN`
(`CN0` = CTCSS number, `CN1` = DCS code) plus `CT` for the mode.

That is why reading the tones of a whole memory list is a deliberate action
rather than part of the ordinary read (`ControlId::YaesuReadMemoryTones 0x97`):
the server has to walk the channels that have a tone mode, recalling each one and
confirming the radio actually moved before reading its tone. The walk

- **pauses a running scan** (`SC;` -> `SC0;`) and resumes it in the mode it was in;
- **confirms each channel** with the model's own `MC` read form: `MC;` on the
  FT-991A, `MC0;` on the FTX-1, which carries the side digit (FTX-1 CAT OM
  2508-C p.19). Sending the wrong form asks a malformed question that the radio
  does not answer, and every channel is then skipped;
- **drains the serial input first**, because a backlog from a preceding bulk read
  would be mistaken for these confirmations;
- **aborts on TX** and returns to the channel the radio was on.

**FTX-1 limitation (v2.8.0):** reading works; *storing* a tone in a memory channel
does not, and the reason is documented rather than inferred: `MW` carries a tone
**mode** field (P8) but no tone **number** (P9 is `00: (Fixed)`), and `MW` is
set-only. Writing a memory therefore resets that channel's tone to 100.0 Hz in the
radio. ThetisLink keeps the tones in its own list and re-applies the right one every
time the radio lands on a channel, so transmitting through ThetisLink is unaffected,
but the radio on its own will transmit 100.0 Hz on channels that were written. Because
of that cost, writing to the FTX-1 is off until it is accepted in the server settings.
See [Known Limitations](#32-known-limitations) for the full account.

## 27. Network Authentication (HMAC-SHA256 + TOTP 2FA)

### Challenge-Response

ThetisLink uses password authentication via a pre-shared key (PSK) (mandatory: the server does not start without a valid password, also not from the command line) with optional TOTP two-factor authentication:

```mermaid
sequenceDiagram
    participant C as Client
    participant S as Server
    C->>S: Heartbeat (new address)
    S->>C: AuthChallenge(nonce) [16 byte random]
    C->>S: AuthResponse(HMAC, nonce_c) [HMAC-SHA256(password, nonce), own 16-byte nonce appended]
    S->>C: AuthResult(1, proof) [accepted, proof = HMAC(K, label‖nonce‖nonce_c), K = HKDF(password, nonce‖nonce_c)]
    Note over C: Client derives K and checks the proof,<br/>no or wrong proof: refused
    C->>S: Heartbeat (normal continue)
```

With TOTP 2FA enabled:

```mermaid
sequenceDiagram
    participant C as Client
    participant S as Server
    C->>S: Heartbeat (new address)
    S->>C: AuthChallenge(nonce) [16 byte random]
    C->>S: AuthResponse(HMAC, nonce_c) [HMAC-SHA256(password, nonce), own 16-byte nonce appended]
    S->>C: AuthResult(2, proof) [totp_required, the proof comes with this step]
    S->>C: TotpChallenge
    Note over C: Client shows TOTP input field<br/>Heartbeats paused
    C->>S: TotpResponse(code) [6-digit code]
    S->>C: AuthResult(1) [accepted, no proof here - it came with the password step]
    C->>S: Heartbeat (normal continue)
```

The client stops heartbeats while waiting for TOTP input. That does not keep the server's session alive: a client at the code step is not authenticated yet. The server gives it two minutes to type (since v2.13; fifteen seconds before). A code sent after that gets no answer; after five seconds the client lets go of that attempt, its heartbeats resume, the server challenges it again and it is asked for a fresh code (a server of v2.13 or later; an older one holds the old attempt for its deadline, and the client then reports no reply after five more seconds). Comes the answer late instead of never, it still counts: the client keeps the attempt's nonces until a new challenge replaces them, and connects. A client whose heartbeat arrives while the server still holds its code step (a restart, or the same address over the relay) gets a new challenge once that code step is two seconds old: before that the heartbeat may be the client's own, still in flight; what the operator touches meanwhile is not a knock.

### Properties

- **Password required**: the server does not start without a valid password (min. 8 characters, letters + digits), from the GUI, the autostart or the command line; with 2FA on, also not without a full key
- **TOTP 2FA optional**: TOTP-SHA1, 6 digits, 30 second period, +/-1 period clock skew tolerance
- **No overhead** on data packets (audio/spectrum): only IP:port check after auth
- **Brute-force protection**: 5 attempts per client (IP:port), then 60s block
- **Password** never goes over the network (only HMAC of random nonce)
- **Obfuscated storage** in config files (XOR with fixed key + hex encoding)
- **Constant-time comparison** to prevent timing side-channel attacks

### Implementation Details

- Nonce: 16 bytes (`NONCE_SIZE`), generated with `rand::thread_rng()`
- HMAC output: 32 bytes (`HMAC_SIZE`), SHA-256
- TOTP: SHA-1, 6 digits, 30s period (RFC 6238 compatible)
- TOTP secret: 20 bytes random, stored as base32
- TOTP URI: `otpauth://totp/ThetisLink?secret=BASE32&issuer=ThetisLink`
- QR code in server GUI for easy scanning with authenticator app
- Obfuscation key: `ThetisLink-PSK-2026` (XOR per byte, not cryptographic)
- AuthResult codes: 0=rejected, 1=accepted, 2=totp_required

### Configuration

**Server** (`thetislink-server.conf`, automatically saved via GUI):
```
password=<obfuscated>
totp_enabled=true
totp_secret=<obfuscated>
```

**Client** (`thetislink-client.conf` or password field):
```
password=<obfuscated>
```

**Android:** Settings dialog -> Server password. TOTP code is requested on connection.

Passwords and TOTP secrets are automatically obfuscated on saving.

---

## 28. Virtual Receivers (VRX) (v2.2.0)

Two independent **virtual receivers** (VRX1 on RX1/VFO-A and VRX2 on RX2/VFO-B) are carved out of the wideband DDC I/Q stream by an FFT channelizer (the new `vrx-rs` crate). Each VRX has its own listen frequency, demod mode, filter, high-resolution spectrum/waterfall, S-meter and audio, mixed into the main RX audio alongside RX1/RX2 and the connected Yaesu radios. State (enable/frequency/mode/filter) persists across reconnects.

For the full illustrated treatment of the signal chain (from radio wave to sound) and of the server -> client network path, see the public explainers:
- [How a VRX works](https://cjenschede.github.io/ThetisLink/VRX-explained.html)
- [The network path](https://cjenschede.github.io/ThetisLink/Network-explained.html)

### FFT-channelizer principle

The channelizer turns one wideband complex I/Q stream into a narrowband audio channel at a tunable carrier offset, without running a full-spectrum FFT per VRX:

```
Wideband DDC I/Q (96 / 192 / 384 / 768 / 1536 kHz)
  -> accumulate into FFT frames -> forward FFT
  -> select the bins around the VRX carrier offset (bin selection)
  -> iFFT of the selected band -> per-mode demodulation
  -> 8 kHz (NB) or 16 kHz (WB) audio -> Opus encode -> AudioVrx
```

The forward FFT cost is amortised across the input batch; adding a VRX channel only adds a per-channel iFFT + demod + Opus encode, not another whole-spectrum FFT. This is the same architectural pattern WebSDR / OpenWebRX use at larger scale.

### Bin width and output rates

- **62.5 Hz audio bins.** The iFFT size is chosen so the bin width is exactly 62.5 Hz at both output rates: 128-point iFFT at 8 kHz (NB) and 256-point iFFT at 16 kHz (WB). The forward FFT size scales with the input DDC rate so the FFT and iFFT bin widths match (`fft_n = ifft_n x input_rate / output_rate`). Filter edges are quantised to multiples of 62.5 Hz so they map straight onto bin indices.
- **NB output (8 kHz, Opus narrowband)** is the default: SSB/CW, ~4 kHz audio bandwidth.
- **WB output (16 kHz, Opus wideband)** is selected for AM/FM-quality audio. WB is also driven by the global RX-bandwidth switch (ControlId `ThetisWidebandAudio` 0x66, §5).

### Demodulation modes

`VrxMode` supports USB, LSB, AM, SAM and FM. SSB extracts a single sideband and emits the real part; AM demodulates by envelope; SAM coherently against the carrier, which a PLL tracks (since v2.3.0); FM emits the phase derivative between successive complex baseband samples (`atan2` quadrant-correct as of the v2.2.0 fix).

### Protocol surface

- **Audio:** `AudioVrx` (0x21), `vrx_id` selecting VRX1/VRX2, NB or WB.
- **Tuning:** `FrequencyVrx` (0x22) sets the absolute listen frequency; the server converts to a bin offset against the live DDC center. Per-DDC-bucket frequency memory keeps each VRX where it was when you return to a band.
- **High-res spectrum:** `SpectrumVrx1/2` (0x23/0x24), enabled and width-controlled by `VrxSpectrumEnable*` (0x71/0x72) + `VrxSpectrumSpanKhz*` (0x73/0x74).
- **Controls:** `VrxEnable*`, `VrxMode*`, `VrxVolume*`, `VrxFilterLow/High*` (0x67–0x70).

All VRX audio and spectrum is gated per client (see §5, *Per-client subscription gating*), so older clients never receive any VRX packet type.

---

## 29. Dual-radio: second Yaesu (slot 1) (v2.2.0)

A second Yaesu radio runs alongside the first as an **independent channel** (slot 1), each with its own CAT serial port, USB audio device, frequency, mode, PTT and memory set. Slot 0 is the existing radio (packets `0x16`–`0x19`, unchanged); slot 1 uses the additive packet variants `0x25`–`0x29` and the mirrored controls `0x80`–`0x8F`.

### Model autodetect via `ID;`

The radio model is detected from the CAT `ID;` response on bring-up (`RadioModel::from_id_code`):

| `ID;` code | Model |
|------------|-------|
| `0670` | FT-991A |
| `0840` | FTX-1 |

The Yaesu CAT dialect is largely shared, so `RadioModel` only carries the few per-model differences (autodetect code, audio device name, mode-code extras and a few command-format quirks: e.g. the FTX-1 uses 5-digit memory channels `MC0{ch:05};` and a power-head prefix `PC{head}{nnn};`, where the 991A uses 3-digit `MC{ch:03};` and `PC{nnn};`). Detection probes the serial port with a baud fallback. A bring-up probe logs a warning if the detected model does not match the configured slot (a likely USB-enumeration swap). An unknown but responsive Yaesu `ID` defaults the slot model to **FTX-1** (`detect_model` → `unwrap_or(Ftx1)`), parsed with the shared, 991A-compatible CAT dialect.

Two identically-named `USB Audio CODEC` devices (one per radio) can be disambiguated with a `#N` index suffix in the audio-device selector.

### Per-radio packet variants and RadioInfo

Slot 1 carries its own audio (`AudioYaesu2` 0x25), state (`YaesuState2` 0x26), frequency set (`FrequencyYaesu2` 0x27) and memory data (`YaesuMemoryData2` 0x28): each byte-identical in layout to its slot-0 counterpart. The server also broadcasts `RadioInfo` (0x29) (`slot + model`) so a dual-radio-aware client can label each panel correctly ("991A 1" / "FTX1" etc.). All slot-1 traffic is gated behind `Yaesu2Enable` (default off), so an unaware or older client never receives it.

### FTX-1 software squelch

The FTX-1's hardware squelch does not gate its USB audio, so an FM channel would stream noise continuously. A **server-side software squelch** addresses this:

- The fast poll loop adds `RI0;` alongside `SM0;` for both models: on the FTX-1 for the `RI` P8 busy flag (below) plus the P2 Hi-SWR flag, on the 991A for its `RI0` P2 Hi-SWR flag only. The `RI` P8 field (FTX-1) reports the radio's busy state -> `squelch_open`.
- When the squelch is closed the audio loop fades the FTX-1 (Yaesu) USB audio to silence (a short gate envelope, ~200 ms full fade) instead of cutting abruptly; only the fade edges are logged. This gates the radio's own USB audio path only: it does not touch the VRX or Thetis audio.
- **FM-family modes only.** Gating applies to internal mode 5 (FM / FM-N / DATA-FM). On SSB/CW/AM/data the busy flag is meaningless, so audio always passes through. `squelch_open` defaults to **true** (open), so a radio that is not software-squelch-gated (the 991A) or any channel before the first poll is never gated.

The FTX-1 **WIRES-X** EX-menu fields are added to the EX editor (§26).

---

## 30. Relay (remote operation over the internet)

A direct QUIC connection between client and server works on a LAN or behind a
port-forward. The relay exists for everything else: a client on mobile data, a
station behind CGNAT, a network that blocks inbound connections. Both sides sign in
**outbound** with a rendezvous server; the relay pairs them and passes the QUIC
connection on.

Two crates:

| Crate | Role |
|---|---|
| `sdr-remote-relay` | Relay **client library**, linked into both the desktop/Android client and the server. Contains the transport logic described below. |
| `thetislink-relay` | The **rendezvous binary** that runs on a VPS: forwarder, station registry (SQLite), admin dashboard. |

### 30.1 Rooms, roles and pairing

A relay connection carries a **station name** and a **role** (`station` or
`client`). Peers with the same station name share a *room*: the server connects as
the station, every client of that station as a client.

- One station slot per room; a new station connection **evicts** the previous one.
- Up to `MAX_CLIENTS = 8` clients per room. The sentinel scheme below would allow
  254, but a smaller cap keeps per-station load low so one VPS can host many
  stations.
- A client may present a **per-install id**; reconnecting with the same id
  reclaims its existing slot instead of allocating a second one. Without this a
  flapping connection fills the room and the next attempt is refused ("room full").
- The relay pings each peer every `KEEPALIVE_INTERVAL` (5 s) and reaps it after
  `PEER_DEAD_TIMEOUT` (15 s) without a frame or pong, so a half-open TCP
  connection cannot occupy a slot forever.
- Before its hello is accepted a connection has `HELLO_TIMEOUT` (10 s) for the
  WebSocket handshake and again 10 s for the hello, and no more than
  `MAX_PENDING_HELLOS` (64) connections can be at that stage at once; the next one
  is closed. The relay reads no WebSocket message or frame larger than
  `WS_MAX_MESSAGE` (256 KiB), before the hello or after it; the largest real one is
  a TLT1 frame with a full u16 payload. A hello whose station name holds a control
  character is refused: the name goes into log lines as it came.

### 30.2 One QUIC connection through the relay

Since v2.13 the relay no longer carries ThetisLink frames but the QUIC connection
itself. quinn runs on a socket of our own (the route layer,
`sdr-remote-quic/src/route.rs`): a packet for the relay gets a TLU1 header
(`magic(4) | version(1) | flags(1) | client_id(1) | seq(4 LE) | token(32)`), the relay
forwards the payload unread, and the other side receives `[client_id] + payload`. The
relay holds no key and cannot read the connection.

**The password proof is bound to the connection.** Both sides derive 32 bytes from the
TLS session (`Binding`), and the proofs of client and server (chapter 27) are computed
over it. The certificate itself is not checked: someone in the middle holds two TLS
sessions with two different bindings, and a proof that fits neither.

### 30.3 Sentinel addresses

The server addresses clients by a `SocketAddr`. Every QUIC connection gets a synthetic
address in `198.51.100.0/24` (TEST-NET-2), so session management, subscriptions and
send sites need not know which way a client comes. Below that, quinn sees each relay
client at one fixed address per `client_id` in `192.0.2.0/24` (TEST-NET-1): a quinn
server follows a known connection to a new address only after a path check, and a
quinn client accepts packets only from the address it connected to. None of these
ranges is routable.

### 30.4 The grant, punching and L+R

After signing in (wss) a side receives a **grant**: the UDP token and the relay's UDP
address. The relay binds the token to the first source it sees, so all datagrams of
one side leave from one socket. A new relay session (after a network change, with a
new token) gets a new socket and a keepalive at once.

As soon as the relay sees UDP from a side, it reports the public address it sees
(`udp-seen`). **Only after the password** does the client offer that address
(`PunchOffer`, 0x38), and the server answers with the address it punched from
(`PunchReady`, 0x39); both send packets to each other until the direct way works.
Then the same QUIC connection runs directly (**D+R**); when that way falls silent, it
goes back through the relay (**R**). When both public addresses are equal (app and
server behind the same router) the server also passes its home address inside the
connection, and the client tries it on port 4580 (**L+R**).

With **Allow direct connections** off (`allow_direct=false`, only with a relay set
up) the server accepts no one on its own port and does not punch: everything stays R.

### 30.5 The TCP fallback route, a network change and another version

**The TCP fallback route.** On a network that lets no UDP through, the same QUIC
connection travels over the wss line with the relay, in TLT1 frames
(`magic(4) | version(1) | client_id(1) | length(2 LE) | payload`). As long as the
client does not know that UDP works, it sends each packet both ways; QUIC drops the
duplicate. When the relay sees no UDP within `UDP_SEEN_WAIT` (10 s), the app shows
"This network lets no UDP through; ThetisLink uses a fallback route over TCP (more
delay)" and the way is called **R (TCP)**. On TCP everything waits behind a lost
packet; that is why this is an emergency route, and only as R.

**A network change.** On a new default network the relay library ends the running
session and starts a new one on the new network at once, with a short retry ladder
while that network is still coming up. On the phone the app passes on when the new network
is there (`networkAvailable`), and the library then cuts the running wait short. The user gets no notice of it; it
is in the log.

**Another version on the other side.** The peer messages over wss (TLR2) carry
`proto=quic`. Without it (a program from before 2.13) the library sets the relay
status to `Error` with "The other side runs an older version of ThetisLink (before
2.13): update it to this version". A peer message carries no client number: with
clients of both versions in one room, the station's message follows whoever spoke
last.

### 30.6 The VPS binary

`thetislink-relay` runs behind a TLS proxy and provides:

- the **forwarder** (`main.rs`): rooms, slots, keepalive, per-peer byte totals
  accumulated lock-free and flushed once on disconnect, never a per-frame write;
- a **station registry** in SQLite (`store.rs`): `stations`, `devices`, `admin`,
  `station_usage`. Station secrets are hashed; admin passwords use Argon2id;
- an **admin dashboard** (`admin_api.rs`) for stations, devices, per-device usage
  and quotas, and a one-click backup (`VACUUM INTO`). Login is session-based with
  CSRF protection and a per-IP rate limit, reachable only from behind the proxy.

The round-trip time and "peer online" the relay status shows come from the peer
messages (TLR2) over wss.

---

## 31. Chat and diagnosis postbox (v2.9.0)

A second service beside the relay, in its own container, with its own database
and its own route. The separation is a requirement and not a preference: a chat
update must never stop the relay, which is carrying audio and PTT.

### 31.1 Shape

```
browser ─┐
         ├─ Caddy :443 ──┬─ /chat*  → thetislink-chat :18082 ─ chat.db
client  ─┤               ├─ /admin* → thetislink-relay :18081 ─ stations.db
server  ─┘               └─ /       → thetislink-relay :18080  (wss tunnel)
```

The dependency points **chat → relay** and never the other way. The chat asks
the relay to validate an administrator password or session; the relay knows
nothing about the chat and needs no change to support it.

### 31.2 The ticket

The relay signs a short-lived ticket (HMAC-SHA256, 15 minutes, rotated at half
life) and hands it to every registered peer on the `relay-ready` reply, next to
the UDP token. The chat verifies the signature before anything in the payload
steers a decision. No ticket means no chat, which is simply a relay with no
chat behind it, and a normal state.

`THETISLINK_CHAT_KEYS` holds the signing keys, comma-separated; the first signs
and all of them verify, so a key can be rotated without a flag day.

### 31.3 Endpoints

| Method | Path | Who |
|---|---|---|
| GET | `/chat/version` | anyone: the only endpoint without a ticket |
| GET | `/chat/state` | ticket |
| POST | `/chat/consent`, `/chat/leave` | ticket |
| GET | `/chat/messages?since=` | ticket |
| POST | `/chat/read` | ticket, a member only (2.14.2) |
| POST | `/chat/message` | ticket + `chat:write` |
| POST | `/chat/message/edit` | ticket + `chat:write`: one's own message, within 15 minutes |
| POST | `/chat/diagnosis` | ticket + `chat:write` + daily counter |
| GET | `/chat/replies` | ticket |
| POST | `/chat/reply/dismiss` | ticket, also with a ban |
| GET/POST | `/chat/admin`, `/chat/admin/api/*` | administrator |
| GET/POST | `/chat/admin/diagnoses`, `/diagnosis`, `/release`, `/reply` | administrator |
| GET/POST | `/chat/admin/bans`, `/ban`, `/unban`, `/recent`, `/housekeeping`, `/prune-preview` | administrator |

A report requires **no consent**: joining the chat means agreeing to a name
others see, while a report is a private line to the administrator. Demanding the
first for the second would force a public identity for a private message.

**Unread messages per station (2.14.2).** The chat service keeps per station up to
which message it has read, in the table `read_marks` (station, last read id, time).
The "(N)" count on the chat button is therefore the same on every client of a
station. `unread` is in the answer of `/chat/state` (for a member only) and of every
`/chat/messages`; it counts the messages of others after the mark, not one's own. A
station without a mark gets one at the newest message, and so starts with nothing
unread. `POST /chat/read` with `{"id": N}` sets the mark at message N, only forward
and never past the newest message, and answers with what is still unread. A
non-member gets 403. Leaving the chat drops the station's mark.

A client marks messages read after the newest message has been on screen for five
seconds (`READ_AFTER` in `sdr-remote-chat/src/model.rs`): on desktop and server with
the chat window open, focused and not minimised, on the phone with the chat screen
open and the app in front. A newer message starts the five seconds again.

On desktop and server the relay address is a text field that is read live. The chat
takes a changed address only after it has stood still for one second
(`RELAY_SETTLE`), so typing starts no connection and sends no ticket to half an
address. The address at start applies at once. Another relay address is another
chat service: what the chat knew of the previous one is dropped.

### 31.4 The administrator side

Two ways in, and they are for different callers. A **bearer token**
(`THETISLINK_CHAT_ADMIN_TOKEN`) for a command-line client, and a **session
cookie** for the page at `/chat/admin`. The page trades a password once for a
cookie (HttpOnly, Secure, SameSite=Strict, `Path=/chat/admin`, 30-minute sliding
idle) plus a CSRF token required on anything that changes something. A bearer
token needs no CSRF: a browser never attaches one by itself.

The password it accepts is the **relay's** administrator password: one person
runs both services, so there is one thing to remember. The chat forwards what
was typed to the relay's own login and believes the answer; it stores neither
the password nor the hash. A relay that cannot be reached answers 503 and does
**not** count as a failed attempt (it says nothing about the password) while
unverifiable attempts have a counter of their own so the token cannot be guessed
freely during an outage.

The page carries a `Content-Security-Policy` with a per-response nonce on its two
inline blocks, plus `nosniff` and `no-referrer`. It displays somebody else's log,
which is the one thing on it that comes from outside.

### 31.5 Limits

| | |
|---|---|
| message | 2000 characters: keeps log fragments out of a shared room |
| retention | 90 days, or sooner at 200 000 messages |
| report | 4 MB, 100 per station per day |
| postbox | 200 MB total, uncollected reports expire after 30 days |
| request | 8 MB at Caddy, 8 MB in the reader, 10 s from accept to answer |
| connections | 32 served at once (`MAX_CONNECTIONS`); the next one is closed |

The reader's limit must stay above the report limit, and a test says so: at
64 kB it did not, and a report longer than that was silently trimmed and then
refused as malformed JSON.

### 31.6 Redaction

Two mechanisms, and the difference is the design:

- **the log gets a denylist**: relay host, IP addresses, e-mail addresses, user
  names in paths, anything key-shaped. Nobody can enumerate what a log line
  contains, so patterns are all there is. Loopback is deliberately kept:
  `127.0.0.1` is not a person and says something useful.
- **the settings get an allowlist**, by family, with an absolute veto on any name
  containing `password`, `secret`, `token`, `key`, `url`, `instance`,
  `credential` or `auth`. The veto is checked first and wins: every sensitive key
  in both config files matches a safe family on its prefix, so without it the
  families would have shipped the lot.

Everything fails closed. If the relay host cannot be worked out, nothing is
built. Callsigns are deliberately **not** stripped: they may be somebody's chosen
name and they are often what makes a report readable.

### 31.7 Fetching the server's log from a client (packet 0x35/0x36)

`ServerReportRequest` (0x35, client → server, header only) asks the connected
server for its own attachment. The server builds and cleans it with the same
code the client uses on its own files, then answers with `ServerReportPart`
(0x36):

```
header(4) | part u16 | parts u16 | len u16 | bytes
```

1100 bytes per part, with a short pause every sixteen. Nothing is acknowledged
and nothing is retransmitted; the numbering is what lets a client tell a
complete transfer from a lossy one and say "163 of 171 parts" instead of
attaching a shorter log that looks whole. A transfer that stalls times out after
20 seconds.

Only an authenticated client can ask (everything else is dropped at the auth
gate well before this) and that is the intended bar: somebody who can key the
transmitter can read the log about it.

The phone fetches the server's log the same way as the desktop, through the same
engine (`chat_request_server_report` and `chat_server_report` in
`sdr-remote-android/src/bridge.rs`; 2.14.2).

Since 2.14.2 a report says what it holds of the other side (`OtherSide` in
`sdr-remote-core/src/diagnose.rs`, one rule for desktop, server screen and phone).
After the report's own attachment comes one of five closing lines:

| Case | Line in the report |
|---|---|
| the server's log arrived | `--- the server, on its own machine ---`, followed by that log |
| asked for, but not complete | `--- the server's log was requested but did not arrive (<have> of <parts> parts) ---` |
| the reporter left it out | `--- the server's log was left out by the reporter ---` |
| not connected to a server | `--- not connected to a server: the server's log is not included ---` |
| sent from the server itself | `--- sent from the server: no client's log is included ---` |

Text that arrived counts, even if the link dropped afterwards. When a report does not
carry the server's log, the client asks before sending whether that is meant; the
server screen says beforehand that it sends no client's log.

### 31.8 Deployment

```
docker compose up -d --build thetislink-chat
docker builder prune -f
```

Only that container is touched. The second line is not tidiness: seven days of
relay builds once left 2.84 GB of build cache, and a full disk means Caddy
cannot renew a certificate: a relay taken down by a chat update, which is the
one thing the separation exists to prevent.

The chat sits behind the compose profile `chat`: naming the service, as here, starts it; a plain
`docker compose up` starts it only with `COMPOSE_PROFILES=chat` in `.env`.

---

## 32. Known Limitations

1. **HPSDR protocol coverage:** ThetisLink talks to Thetis (via TCI), not to the SDR hardware directly. Both HPSDR Protocol 1 (Hermes, Angelia, Orion) and Protocol 2 (ANAN 7000DLE, 8000DLE, G2, Hermes-Lite 2, etc.) are therefore supported as long as Thetis itself supports the device.

2. **Single TX:** Only one client can transmit at a time. Other clients receive PttDenied.

3. **Yaesu EX menu items 031-033:** Changing CAT RATE/TOT/RTS via ThetisLink may break the serial connection to the radio.

4. **macOS:** Experimental support. cpal works with CoreAudio but some USB audio devices are not correctly detected.

5. **FTX-1 CTCSS/DCS write:** the tone of a memory channel cannot be *stored* in an
   FTX-1 over CAT, and this is documented rather than merely observed: the `MW`
   command carries a tone **mode** field (P8) but no tone **number** (P9 is
   `00: (Fixed)` in the FTX-1 CAT manual) and `MW` is set-only, so there is
   nothing to read back either. Writing a memory therefore also **resets that
   channel's tone to 100.0 Hz in the radio**, with no CAT command to put it back.
   Every other route was measured and closed as well: a tone set before the store
   is wiped by the store; a tone set after it is discarded at the next channel
   change.

   **(v2.8.0)** ThetisLink works around this instead of pretending it does not
   exist. The tones live in the server's list, and every time the radio lands on a
   memory channel the server re-applies that channel's tone (`CT` + `CN`). Two CAT
   commands per channel change, nothing written to the bank, and transmitting
   through ThetisLink is unaffected. The limit is honest: this holds **only while
   ThetisLink is connected**. The radio on its own transmits whatever is stored,
   which after a write is 100.0 Hz. Because a write costs those tones, writing to the
   FTX-1 is **off by default**. *Write radio* still hands the list to the server:
   its tones are applied per channel and therefore work, but nothing goes into the
   radio; what that gives up is that an edited frequency or name lives in the
   server's list and not in the set. Only once the condition is accepted in the
   server settings (Yaesu → *Allow writing FTX-1 memory channels*) is the radio
   itself written. Reading is never gated. The FT-991A stores tones properly and is
   unaffected by all of this.

6. **Erasing a memory channel:** not possible over CAT on either radio: no command
   exists for it. A memory can be written but never cleared, so an unwanted channel
   has to be erased on the set itself. Deleting a row in the client table removes it
   from the list only; the channel stays in the radio.

7. **Older versions:** a program of v2.12 or older does not get a connection with a program of v2.13, in either direction: v2.13 speaks only QUIC, v2.12 no QUIC. The older side reports "server not reachable". Update server, desktop and app together. A v2.13 client also refuses a server that gives no proof (section 27).

8. **Mixed versions on one station:** with v2.12 and v2.13 clients in one relay room, the station's relay status switches between the version message and green, because a peer message carries no client number (section 30.5).

9. **Relay messages on the phone:** the app does not show the relay status; the desktop shows it on the connect screen, the server as a tooltip in the status panel.

10. **TUNE on an RX-only antenna position:** ThetisLink refuses a TUNE from a client beforehand; it does not reach the radio software. What remains: a TUNE or MOX at the radio PC with radio software that has no receive-only of its own is only stopped afterwards. A Yaesu on port B is refused on a receive-only position.
