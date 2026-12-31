# ThetisLink

> **Current release: [v2.15.0](https://github.com/cjenschede/ThetisLink/releases/tag/v2.15.0)**:
> **Control panels on the desktop and the phone, and the automatic StockCorner tuner with a Yaesu on the Amplitec.**
> A MasterHub, a Streonor S6 Mini or a Stream Dock N4 Pro drives ThetisLink with its keys, knobs and screens, from the
> desktop client and from the Android app over USB OTG. Amplitec port B can go to a Yaesu, which then tunes the
> StockCorner on that antenna automatically. On Linux a stop from the system closes the
> server's window, which lets go of the PTT and puts the radios back. `serde_json` is updated for three security advisories; see Security in the
> changelog, and [SECURITY.md](https://github.com/cjenschede/ThetisLink/security/policy) for how to report a vulnerability.
> **Works with 2.14.3, 2.14.2, 2.14.1, 2.14.0, 2.13.1 and 2.13.2 in both directions**, so you can update one program at a time.
> Coming from 2.12 or older? Then update the server, the desktop client and the Android app
> together: 2.13 does not talk to 2.12 (see the changelog for 2.13.0). Coming from 2.13.0? Read the
> 2.13.1 notes on the receive levels first.
> **Stock Thetis v2.10.3.15 suffices**; the Thetis fork **PA3GHM TL2-18** adds the extras listed
> in the changelog.
> Download `ThetisLink-2.15.0.zip` from the
> [Releases page](https://github.com/cjenschede/ThetisLink/releases). The ZIP
> contains both Windows binaries, the Android APK, all manuals,
> `SHA256SUMS.txt` and the licence files (`LICENSE`, `NOTICE.md`, `ATTRIBUTION.md`, the SBOM, the
> third-party licence list and the licence texts), which are also attached to the
> release as separate downloads. The two Linux packages
> (`ThetisLink-2.15.0-linux-x86_64.tar.gz`, `ThetisLink-2.15.0-linux-aarch64.tar.gz`) are separate
> downloads beside it.

Remote control for your SDR over the network: audio, spectrum, PTT and full radio
control via TCI WebSocket.

**ThetisLink works with every radio that Thetis or hpsdr-rs supports, and with the Yaesu
FT-991A and FTX-1.** ThetisLink talks to the SDR program, not to the radio behind it, so the
radio that program drives is the radio you operate. It works with two SDR programs:

- **Thetis**: the reference. Everything ThetisLink does, it does with Thetis (stock
  v2.10.3.15, or the PA3GHM fork for the extras).
- **hpsdr-rs**: a TCI server for HPSDR radios by another author, on Windows, on Linux
  and on a Raspberry Pi. Stable from hpsdr-rs 0.19.0; not everything ThetisLink does
  with Thetis works with hpsdr-rs yet.

A Yaesu FT-991A or FTX-1 connects straight to the server over CAT and USB audio, up to
two at a time, beside the SDR. Where this documentation says Thetis, it means Thetis; what
holds for hpsdr-rs is said there.

## Components

- **ThetisLink Server**: runs on the Thetis PC (Windows), controls the radio via TCI; also for Linux (x86_64 and Raspberry Pi); on Windows and Linux it works together with hpsdr-rs as well (from 0.19.0)
- **ThetisLink Client**: desktop client (Windows and Linux, the Linux one in development; also builds from source on macOS, experimental) with spectrum, waterfall and full control
- **ThetisLink Android**: mobile client app

## Features

- Real-time bidirectional audio (Opus codec, minimal latency)
- One encrypted QUIC connection for audio, spectrum, controls and PTT: directly (LAN, or over the internet via a router port-forward) or through a self-hosted VPS relay (works behind CGNAT, no port-forward). Through the relay, the connection moves to a direct path by itself when one can be found, and falls back to the relay's TCP line on a network that blocks UDP. One server serves direct and relayed clients at the same time, or the relay only if you choose
- Spectrum and waterfall display (up to 1536 kHz with the PA3GHM Thetis fork)
- Full RX2/VFO-B support with diversity reception
- Virtual receivers (VRX1/VRX2): two independent receivers carved from the wideband DDC stream by an FFT channelizer, each with its own frequency, mode (USB/LSB/AM/SAM/FM), filter, high-resolution spectrum/waterfall and S-meter, including synchronous AM (SAM) with a carrier-tracking PLL, AM auto-tune-to-carrier, and a per-VRX NB/WB/Auto audio rate
- A Morse paddle or straight key on the desktop client, read from an Adafruit MCP2221A USB-HID breakout, keying Thetis or a connected Yaesu.
- External device control: Amplitec 6/2, up to six StockCorner JC-4s/JC-3s tuners in parallel (MCP2221A USB-HID), SPE Expert 1.3K-FA, RF2K-S, UltraBeam RCU-06 (the Amplitec, the SPE and the UltraBeam reconnect by themselves over USB), and three rotor backends (EA7HG Visual Rotor, PstRotator, and direct Yaesu G-1000DXC via MCP2221A: 5 V breakout, BST82 gate switches, position-feedback ADC)
- Up to two Yaesu radios (FT-991A and/or FTX-1, any mix) running in parallel as independent channels alongside the Thetis SDR: each with its own CAT COM port, USB audio, frequency, mode, PTT and memory channels (model auto-detected)
- MIDI controller support (desktop + Android)
- Control panels (MasterHub, Streonor S6 Mini, Stream Dock N4 Pro) with keys, knobs and screens (desktop + Android over USB OTG)
- Bluetooth PTT on the phone, of two kinds. A **BLE transmit button** of the YPC21 / PTT-Z01 class is found, connected and reconnected by the app itself under **Settings > BT PTT button**: no pairing in the Android settings, it keeps working behind a locked screen because the button is in your hand, and a button that goes out of range releases the transmitter instead of leaving it keyed (Android 12 or newer). Shutter-style buttons (e.g. ZL-01), which present themselves as an external touch device, still work as they did: those need the screen awake
- Embedded WebSDR / KiwiSDR panel with frequency sync and auto-mute on TX (Windows)
- DX Cluster with spectrum overlay
- Mandatory password authentication, checked both ways and tied to the encrypted connection, with optional TOTP 2FA
- Smart and Ultra diversity auto-null algorithms
- Chat and problem reporting for stations on the same relay (see below); both optional,
  and neither needed to operate

## Try it over the internet: the PA3GHM test relay

ThetisLink can be used over the internet in two ways: **directly**, if you can forward a port
on your router, or **through a relay**, where the station and the client each make an outgoing
connection to a rendezvous server that pairs them. The relay path needs no port-forward and no
fixed IP address.

You can host a relay yourself: the source is attached to every release and the manual walks
through it. But to lower the threshold, **PA3GHM runs a relay you can be added to on request.**

**This is likely for you if:**

- your internet connection sits behind CGNAT, or you use mobile data, and an incoming
  connection simply is not possible;
- you cannot or would rather not open a port on your router;
- you would like to see whether remote operation suits you before setting up a VPS of your own.

**Please read this first.** It is an **experimental setup with a limited number of places**,
run as a hobby alongside the project. There is no guarantee of availability, capacity or
continuity, and a place may be reclaimed if the load calls for it. It is meant for trying
things out and for operators who have no alternative: not as permanent infrastructure for a
station you depend on. If ThetisLink becomes part of your regular operating, hosting your own
relay is the better answer, and the project supports that fully.

**Requesting access:** send an email to **PA3GHM@gmail.com** with your callsign and a short
note about your setup (which radio, and why a direct connection is not an option for you).
You will receive the connection details and a station key.

**What comes with it, since 2.9.0.** Stations on this relay also get a chat room shared with
the other users of it, and a **Report a problem** button that goes straight to me with your log
and settings attached: cleaned first, and you see exactly what travels before it is sent.
Reporting works whether or not you join the chat; they are separate choices. Both live on the
relay, so without one there is nothing to see, and everything else in ThetisLink works as it
always did.

The same applies to these as to the relay itself: they run because I enjoy running them. I may
decline a request or stop the service, and a no needs no explanation. What is kept, and for how
long, is on the screen before you agree to anything, and one thing worth knowing in advance: a
callsign appears in a public register with your name and address, so you can pick any other name
to appear under.

Running your own relay? The chat service is a separate container and its source is in this
repository, so you can put it beside your own.

73, PA3GHM

## Documentation

**Illustrated explainers (GitHub Pages):** <https://cjenschede.github.io/ThetisLink/>

- [How a VRX works](https://cjenschede.github.io/ThetisLink/VRX-explained.html): the virtual-receiver signal chain from radio wave to sound (NL: [Hoe een VRX werkt](https://cjenschede.github.io/ThetisLink/VRX-uitleg.html))
- [The network path](https://cjenschede.github.io/ThetisLink/Network-explained.html): how audio, spectrum and control travel over the network (NL: [Het netwerkpad](https://cjenschede.github.io/ThetisLink/Netwerk-uitleg.html))

Included with each release:

- `Installatie.md` / `Installation.md`: installation guide (Dutch / English)
- `User-Manual.md` / `User-Manual-EN.md`: user manual (Dutch / English)
- `Technische-Referentie.md` / `Technical-Reference.md`: technical reference

## Thetis compatibility

ThetisLink talks to the radio through Thetis. It targets **Thetis v2.10.3.15**
(the latest official release by ramdor) and works with stock Thetis out of the
box. Optionally use the [PA3GHM Thetis fork](https://github.com/cjenschede/Thetis/tree/thetislink-tl2)
(branch `thetislink-tl2`) for the additional `_ex` TCI extensions ThetisLink can
use (capability broadcast, per-RX filter preset, diversity control suite,
server-side DDC recenter, relaxed IQ-stream rate cap, wideband RX audio,
modulation-change filter fan-out). These arrived across several releases, so the
install guide names the fork build that carries all of them. All
extensions are gated behind the **ThetisLink extensions** checkbox in Setup
> Network > IQ Stream; with the checkbox unchecked the fork behaves like
stock Thetis, apart from a few fixes of defects in standard Thetis that always apply (see the fork's release notes).

**hpsdr-rs** works stably with ThetisLink from version **0.19.0**. Not everything ThetisLink does with Thetis is there
with hpsdr-rs: what hpsdr-rs does not take is greyed and sends nothing.

The Thetis fork is maintained separately from this repository. Its per-file
source headers grant the GNU General Public License "version 2 or (at your
option) any later version", corresponding to the SPDX identifier
`GPL-2.0-or-later`. For authoritative details, see that repository's own
`LICENSE`, `LICENSE-DUAL-LICENSING`, and source-file headers.

## License and attribution

ThetisLink is distributed under **GNU General Public License v2.0-or-later**.
See:

- [`LICENSE`](LICENSE): canonical GPLv2 text
- [`NOTICE.md`](NOTICE.md): top-level notice
- [`ATTRIBUTION.md`](ATTRIBUTION.md): Thetis-lineage contributor attribution
  and scope of this project's derivative relationship
- [`LICENSE-COMMERCIAL.md`](LICENSE-COMMERCIAL.md): commercial licensing
  enquiries (the GPL version is appropriate for amateur radio and personal use)

ThetisLink builds upon the work of the OpenHPSDR Thetis lineage. We acknowledge
all upstream contributors: see `ATTRIBUTION.md` for the full list.

## Support

If you find ThetisLink useful, consider buying me a coffee:

[Donate via PayPal](https://paypal.me/PA3GHM)

73 de PA3GHM
