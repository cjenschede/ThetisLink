# Changelog

All notable changes to ThetisLink are documented in this file. The format is
loosely based on [Keep a Changelog](https://keepachangelog.com/) and the
project follows [Semantic Versioning](https://semver.org/). Public releases
are tagged on the [`cjenschede/ThetisLink`](https://github.com/cjenschede/ThetisLink)
mirror and shipped as zipped binary bundles via that repository's Releases
page; this file is the user-facing summary so an upgrade-decision can be made
from one document.

For the protocol-level technical reference and the in-depth multi-tuner
hardware notes, see `Technical-Reference.md` and `User-Manual-EN.md`
(English) or `Technische-Referentie.md` and `User-Manual.md` (Dutch).

---

## [2.15.0] 2026-12-31 (Control panels on the desktop and the phone, and the automatic StockCorner tuner with a Yaesu on the Amplitec)

> **Who this release changes things for.** **Anyone with a control panel**: a MasterHub, a Streonor S6 Mini or a Stream
> Dock N4 Pro drives ThetisLink from the desktop client (Windows and Linux) and from the Android app over USB OTG, with
> its keys, knobs and screens. **Anyone with an Amplitec and a Yaesu**: port B can go to a Yaesu, which then tunes the
> StockCorner on that antenna automatically, on its own carrier. **Anyone running the server on Linux**: a stop from the system closes the server's window, lets
> go of the PTT and puts the radios back, and a 991A no longer stays silent when its audio is opened again. **Everyone**: `serde_json` is updated for three security advisories.
>
> **Works with 2.14.3, 2.14.2, 2.14.1, 2.14.0, 2.13.1 and 2.13.2, in both directions.** What is new travels in two new
> controls and in flags of a packet that was there already; an older program passes over them. Against an older server
> a panel that shows RX2 gets no live state of RX2, and the Tune key stays by the SDR.
>
> **Thetis.** Unchanged: stock Thetis v2.10.3.15 suffices, and the fork **PA3GHM TL2-18** still applies.
>
> **Going back to 2.14.3 works, with two things to set again.** A 2.14.3 server puts port B back on RX2. A microphone that
> has a TX profile for both Thetis and hpsdr-rs has none in 2.14.3 until you choose one there. The panel file is not read by
> 2.14.3 and stays as it is.

### Control panels
- Three kinds of panel: the **MasterHub** (its base with the keypad, knobs, fader, dial and roller), the **Streonor S6
  Mini** and the **Stream Dock N4 Pro**. Several can be connected at once; each has its own layers, groups and screens.
- On the **desktop**, the panel is set up in the **Panel drawing** window (MIDI tab, under Control surfaces): the panel
  as it lies, with what each control does. Drag a function onto a control, or touch the control on the panel to learn
  it. Every radio function that MIDI has can go on a panel, 274 in all.
- **Layers** turn a key into a menu: a layer key opens a layer of other functions, with a way back. **Groups** give the
  knobs other functions while their key is on. A **Layer carousel** turns through layers on a knob, the dial or a roller;
  on the N4 Pro a **Swipe carousel** puts more places under its four knobs. Wizards in the window set up groups and
  carousels.
- The keys and screens show their function, its value or state, and your own pictures (a folder `icons` next to the
  client, or a PNG or JPEG dropped on a control). A key can be shown the other way round, grey with a text of its own
  (for example MUTE). Screens can show a receiver's S-meter, spectrum or waterfall.
- On the **phone**, connect the panel over USB OTG and import the desktop's `thetislink-surfaces.conf` and the icon folder
  in the settings, under **Control panels (USB)**. Layouts are set up on the desktop.
- On **Linux**, a panel needs read and write access to its `/dev/hidraw` device: the package's README gives the udev rule.
- A panel PTT lets go whenever the panel, the window, the connection or the setup wizard goes, and it stays on through a
  change of layer. A key whose equipment is not there says **Not available** and does nothing.

### Transmitting
- A microphone keeps a TX profile per radio software, and the PTT chooses the one the connected radio software has.
- Each radio has its own microphone level.
- After the setup wizard no PTT goes on until the space bar and the mouse button are up.
- A roger beep no longer interrupts the voice on another transmitter.

### Amplitec, tuners and amplifiers
- **Port B** can go to RX2, Yaesu 1 or Yaesu 2 (server setting **On B:**). B is not switched while that Yaesu transmits.
- A Yaesu on B tunes the StockCorner on B's antenna on its own carrier: press **SC Tune** in its window, then its PTT
  within 10 s. It tunes in FM with the power set under **Tune Yaesu:** in the server, and goes back to its mode and power
  afterwards. The Tune key in the top bar stays for port A; on the phone the key sits next to the PTT of the chosen radio.
- While a StockCorner tunes, a new PTT and CW are refused, and the client is told why.
- No Amplitec port is switched while the radio software transmits; the server looks again right before it switches.
- The power of a Tune shows on the meters, the forward power shows the highest of the last second, the amplifiers' power
  the highest of three seconds, and the SWR starts anew with each over and each Tune.

### Server
- With hpsdr-rs, CTUN of RX2 is switched on when hpsdr-rs names itself.
- On Linux, SIGTERM, SIGINT and SIGHUP close the server's window as its close button does: the PTT is released and the
  radios are put back. A server started with options has no window; it does the same on a SIGTERM (`systemctl stop`) or
  Ctrl+C, but not on a SIGHUP.
- A Yaesu's sound card is let go before it is opened again, and the sound cards are listed one at a time; on Linux a
  991A stayed silent until a restart when its audio was opened again.
- The server's log says when a queue loses audio or a message, and why.
- Closing the server waits until the radios are put back and the PstRotator ports are free.

### Other
- A knob on the spectrum range or reference level moves 5 dB a click, as its slider does. The RIT and XIT sliders leave
  an offset alone until they are moved.
- The band keys of a panel work on the phone too: one band memory for the desktop and the phone.
- Relay and chat: SQLite 3.55.0, and the container images with the packages of mid-December.

### Security
- Dependencies that had a published security advisory (RustSec) in 2.14.3, updated or removed in this release:
  - `serde_json` updated from 1.0.150 to 1.0.157: RUSTSEC-2026-0649 (Deserializing RawValue from Map skips JSON validation); RUSTSEC-2026-0650 (Parsing Value from untrusted input can overflow stack); RUSTSEC-2026-0659 (Deserialization of `bool` in a map key can produce non-UTF-8 error message).
- `serde_json` is in the server, the desktop client, the app, the chat and the relay: update all of them, the relay image included.

---

## [2.14.3] 2026-12-04 (Power with hpsdr-rs, a sturdier relay, and the security updates of the dependencies)

> **Who this release changes things for.** **Anyone who runs hpsdr-rs**: Power on/off now works with it, and shutting the
> program down is a control of its own that hpsdr-rs does not take. **Anyone who sends a problem report**: a long report
> from the server now arrives whole. **Anyone who hosts a relay**: the relay and the chat set limits before a station signs
> in, the relay stops instead of going on without its station registry, and the dashboard says what it cannot read.
> **Everyone**: dependencies with a published security advisory are updated (see Security below), and
> [SECURITY.md](https://github.com/cjenschede/ThetisLink/security/policy) says how to report a vulnerability.
>
> **Works with 2.14.2, 2.14.1, 2.14.0, 2.13.1 and 2.13.2, in both directions.** A server's report goes out in the same
> parts an older client already reads, and every client since 2.7.0 sends the install id a relay with a registry asks for.
>
> **Thetis.** Unchanged: stock Thetis v2.10.3.15 suffices, and the fork **PA3GHM TL2-18** still applies.
>
> **Going back to 2.14.2 works.** This release saves no new settings.

### hpsdr-rs
- **Power** switches hpsdr-rs on and off (an hpsdr-rs newer than 0.16.0). This is in the 2.14.3 desktop client and app; a
  server of 2.14.2 already passes it on.
- Shutting the program down by holding Power is a control of its own, **Shutdown**. hpsdr-rs does not take it, so the long
  hold shuts nothing down there, and letting go still switches Power. Whether a long hold shuts down is decided once, when
  the press starts.

### Problem reports
- The server's report travels in parts, each on a QUIC stream of its own, paced, so a long report no longer gets lost on the
  way to the client. Two reports cannot mix on a slow line, and the sending stops when the client is gone.

### Relay and chat (for whoever hosts one)
- Limits before a station signs in: at most 256 KiB per WebSocket message, at most 64 connections waiting, and a time limit
  on the handshake. A station name with a control character is refused. The chat serves at most 32 connections at once.
- A station registry that does not open stops the relay instead of falling back to the shared token, and the start line
  names the number of stations. A client without an install id is refused when the relay runs with a registry.
- The dashboard says what it cannot read (a figure as unknown per station, an error instead of an empty list), never
  answers a failed write as done, and does not let you edit limits it cannot read.
- One Caddyfile for every relay, with the edge chosen by `THETISLINK_EDGE`. The relay and the chat have a lock file of
  their own, with the same versions as the rest of ThetisLink.
- SQLite 3.54.1 in the relay and the chat.

### Other
- The **Chat** button sits at the top on the desktop and on the server.
- On the desktop a held button (Power, and the three PTT buttons in hold mode) counts only while the pointer is on its
  clickable part, and a Power press that ended while the screen did not see it sends nothing on release.

### Security
- Dependencies that had a published security advisory (RustSec) in 2.14.2, updated or removed in this release:
  - `cookie` updated from 0.18.1 to 0.18.3: RUSTSEC-2026-0594 (Private cookie nonces can repeat in processes that fork).
  - `libsqlite3-sys` updated from 0.30.1 to 0.39.1: RUSTSEC-2026-0459 (`libsqlite3-sys` via C SQLite CVE-2026-119375).
  - `quinn-proto` updated from 0.11.14 to 0.11.19: RUSTSEC-2026-0185 (Remote memory exhaustion in quinn-proto from unbounded out-of-order stream reassembly); RUSTSEC-2026-0338 (Remote peer can panic quinn-proto with zero-length STREAM frames during unordered reads); RUSTSEC-2026-0339 (Unbounded growth of pending connection ID retirements in quinn-proto); RUSTSEC-2026-0340 (Peer minimum ACK delay can panic quinn-proto when ACK_FREQUENCY transmission is enabled); RUSTSEC-2026-0342 (Zero-length DATAGRAM frames bypass the receive buffer limit in quinn-proto); RUSTSEC-2026-0523 (MAX_STREAM_DATA frame can open streams beyond the stream limit); RUSTSEC-2026-0524 (Long Retry token can panic or exhaust memory in a QUIC client).
  - `quinn-udp` updated from 0.5.14 to 0.5.16: RUSTSEC-2026-0538 (Receive loop can spin after a truncated datagram).
  - `rustls` updated from 0.23.45 to 0.23.46: RUSTSEC-2026-0346 (`Debug` impls for client session values expose TLS secrets); RUSTSEC-2026-0347 (Buffered application data sent to outer server after ECH rejection); RUSTSEC-2026-0348 (Brotli certificate decompression can allocate up to 1 GiB before authentication); RUSTSEC-2026-0349 (Unauthenticated ServerHello can downgrade later connections to classical key exchange).
- `quinn-proto`, `quinn-udp` and `rustls` carry every ThetisLink connection (QUIC) of the server, the desktop client and the app, and `cookie` is in the desktop client: update those three. `libsqlite3-sys` (SQLite) is in the relay and the chat only: rebuild a relay you host.

---

## [2.14.2] 2026-11-28 (hpsdr-rs by its own name, the live buffers, the tuners from a client, and the chat count per station)

> **Who this release changes things for.** **Anyone who runs hpsdr-rs instead of Thetis**: ThetisLink now knows it by
> name, every screen calls it hpsdr, controls hpsdr-rs does not take are greyed, and transmitting through it no longer
> stutters at the start of an over. **Anyone who wants to see the audio chain**: the buffers of the transmit and the
> receive chain are drawn live, on the desktop and on the phone. **Anyone with JC-4s or JC-3s tuners**: their live
> voltage and five settings can be read and set from the desktop and the phone. **Anyone with a Yaesu**: the server sets
> each radio's receive level, with a level button, so every client hears the same. **Anyone in the chat**: the number of
> unread messages is kept per station, the same on every client, and shown as soon as the program runs. **Anyone who
> reports a problem**: the phone now sends the server's log too, and every client asks before it sends a report without
> it. **Anyone whose COM ports get a new number on Windows**: the server finds them again.
>
> **Works with 2.14.1, 2.14.0, 2.13.1 and 2.13.2, in both directions.** What is new is sent only to a program that asks
> for it. Against an older server the live buffers stay empty, the tuner settings are not sent, and the client corrects
> a Yaesu's receive level itself as before. Against an older client the server's receive level for a Yaesu comes on top
> of the small correction that client still adds (about 6 dB for an FT-991A, 2 dB for an FTX-1); update the clients
> with the server for the same level everywhere.
>
> **Thetis.** Unchanged: stock Thetis v2.10.3.15 suffices, and the fork **PA3GHM TL2-18** still applies.
>
> **Going back to 2.14.1 works.** The new settings (the receive level per Yaesu, the USB identity of the COM ports) are
> ignored by an older version; the COM port numbers stay saved as before.

### hpsdr-rs (in development)
- The server recognises hpsdr-rs by the line it announces itself with, and every screen names the radio software as it
  is: hpsdr or Thetis. Controls hpsdr-rs does not take (power on/off, starting it automatically, APF, auto AGC, diversity and VFO sync) are greyed and
  send nothing.
- RX2's frequency goes to hpsdr-rs's extra receiver, not to VFO B.
- Its TX filter, sent with signs in LSB, no longer reads as 0 Hz in the client.
- Transmitting: the server fills 130 ms before it answers the first audio request of an over, so a late packet uses the
  reserve instead of making a gap. An audio request is answered only while a ThetisLink client holds the PTT, so
  hpsdr-rs keyed on its own keeps its own microphone.

### The live buffers
- **Live buffers** under a fold on the server screen of the desktop client, and a **Buffers** button beside Spectrum on
  the phone: the three receive buffers on the top row (RX 1 server, RX 2 network, RX 3 playback) and the three transmit
  buffers below them (TX 1 client, TX 2 network, TX 3 radio), drawn live over the last 30 seconds. The server sends them
  only while a screen draws them.

### Tuners
- The tuner tab is called **JC-Xs antenna tuner(s)** and shows, per tuner, the live voltage of its yellow wire and its
  five settings (threshold, hysteresis, min press, min tune time, tuned below), with the same ranges and
  explanations as the server screen. A setting changed from a client is applied and saved on the server.

### Yaesu
- The receive level of each Yaesu is set on the server: a slider in dB, a **Set level** button that measures a station and
  puts its peaks at -10 dBFS, and **Default**. It is kept per server and applied there, so the desktop, the phone, the
  level bars and the recordings all hear the same. See the installation guide.

### Chat and problem reports
- The number after **Chat** is the number of messages your station has not read yet. The chat service keeps it, so it
  is the same on every client, and it is there shortly after the program starts, without opening the chat. A message
  counts as read when the newest one was on screen for five seconds with the chat window in front (on the phone: the
  app in front).
- The phone sends the connected server's log with a report, as the desktop does: a tick, the state of the transfer,
  and the log shown before it goes.
- The report form says that both logs make a good report. Sending without the server's log (not connected, the tick
  off, or a log that did not arrive) asks first and says why. In the server's own window the form says that a report
  from a client connected to that server is fuller. Every report says at the end what it holds of the other side.
- A relay address you type is taken by the chat only once it has stood still for a second.

### Other
- On Windows the server keeps the USB identity of each COM port and finds the port again when Windows gives it another
  number; a sound device found under another Windows number is recognised too.
- The spectrum keeps running during a local transmission and during a TUNE.
- The squelch slider covers the whole range of the radio software (0 to 140), and the AGC gain goes down to -20 dB (to a
  server that reads it).
- Every arrow that folds something open sits between two lines, on all three programs.

---

## [2.14.1] 2026-11-21 (ThetisLink for Linux as a download, for a PC and for a Raspberry Pi)

> **Who this release changes things for.** **Anyone who wants ThetisLink on Linux**: the
> server and the desktop client now come as a ready package, for x86_64 PCs and for 64-bit
> ARM such as a Raspberry Pi, with no Rust or build tools needed. **Anyone with an SPE
> amplifier on a Linux server**: switching it on from ThetisLink now works there too.
> On Windows and Android little changes: the chat checks its https against a built-in list
> of root certificates instead of the Windows certificate store (see Other), the about screens
> no longer name CatSync where it does not run, and a chat request that fails is logged once
> with its cause.
>
> **Works with 2.14.0, 2.13.1 and 2.13.2, in both directions.** Nothing changed in what
> travels between the programs, so you can update one program at a time.
>
> **Thetis.** Unchanged: stock Thetis v2.10.3.15 suffices, and the fork **PA3GHM TL2-18**
> still applies.
>
> **Going back to 2.14.0 works.** No new settings are written.

### Linux (in development)
- Two packages beside the ZIP on the Releases page:
  `ThetisLink-2.14.1-linux-x86_64.tar.gz` for a PC and
  `ThetisLink-2.14.1-linux-aarch64.tar.gz` for 64-bit ARM such as a Raspberry Pi. Each
  holds the server, the desktop client, a `README.txt` with what the system needs, and the
  licence files. They need glibc 2.35 or newer: Ubuntu 22.04, Debian 12, Raspberry Pi OS 12
  (64-bit) or newer. The installation guide (2.9) says how to start them.
- The programs no longer need OpenSSL, GTK or WebKitGTK on Linux: https goes through
  rustls, and the embedded web view is for Windows only (on Linux the WebSDR opens in the
  browser, as before).
- Every package comes out the same, byte for byte, when it is built again, also on a
  GitHub machine and from the public source: anyone can check that the download is the
  published code.
- An SPE amplifier on a Linux server switches on. Linux raises DTR when it opens a serial
  port, and the amplifier answers the RTS pulse only with DTR low; the server sets DTR
  low after RTS low, before the pulse.
- On Linux the server still works together with hpsdr-rs; both are in development and the
  basics work, as in 2.14.0.

### Other
- On Windows the chat now checks the certificate of its https connection against the root
  certificates built into ThetisLink (the Mozilla list), and no longer against the Windows certificate store. Behind a network that opens https
  with a root certificate of its own (some company proxies) the chat then does not connect.
- The third-party licence list now carries the licence text of the hidapi crate, which was
  missing, also in earlier releases.
- A chat request that fails is logged once with its cause, and a line follows when it
  works again.
- `SHA256SUMS.txt` in the ZIP also lists the two Linux packages. Checking only the ZIP:
  `sha256sum -c --ignore-missing SHA256SUMS.txt`; the PowerShell check in the installation
  guide then reports the two packages as `MISSING`, which is expected.

---

## [2.14.0] 2026-11-14 (A TUNE that goes off with its client, the volume on Thetis's own scale, and ThetisLink on Linux)

> **Who this release changes things for.** **Anyone who tunes from the desktop or the
> phone**: a TUNE you start goes off when your client goes, also when the link drops;
> the TUNE button on both shows what Thetis does, and a PA that was put in standby for
> the tune goes back only once the tune really ended. **Anyone who sets the receive
> volume from a client**: the percent is now Thetis's own setting, so 50 % in the
> client is 50 in Thetis, a slider no longer jumps back one step after you let go, and
> every screen follows 0 % too. **Anyone with an Amplitec on a receive-only
> position**: nothing ThetisLink sends there keys the transmitter. **Anyone with a Yaesu
> that is switched on after the server**: its sound card is used at the rate it opened
> at, instead of stuttering. **Anyone who wants to run ThetisLink on Linux**: the server
> and the desktop client build and run there from source; the server works together
> with hpsdr-rs. Both are still in development: the basics work.
>
> **Works with 2.13.1 and 2.13.2, in both directions.** Nothing changed in what travels
> between the programs. You can update one program at a time. Coming from 2.12 or
> older? Then update the server, the desktop client and the Android app together: 2.13
> does not talk to 2.12 (see 2.13.0).
>
> **Thetis.** Unchanged: stock Thetis v2.10.3.15 suffices, and the fork **PA3GHM TL2-18**
> from 2.13.0 still applies.
>
> **Going back to 2.13.2 works.** No new settings are written that an older version
> would trip over.

### Transmitting and tuning
- A TUNE started from a client goes off when that client leaves or its link drops, and
  a TUNE the client could not hand on to Thetis does not count as one.
- The TUNE button on the desktop and the phone follows one rule and shows what Thetis
  does. A PA put in standby for the tune goes back only after an end the server
  confirmed, also when that end came while the link was away.
- On a receive-only Amplitec position the server refuses every command that would key
  the transmitter, whichever path sent it. A switch to such a position is refused while
  anything is on the air; otherwise the server blocks transmitting first and switches
  once that block stands and nothing is on the air (the request is dropped after three
  seconds if that does not happen).

### Receive audio and volume
- The RX volume uses Thetis's own scale in both directions: the percent is Thetis's own
  setting, so 50 % in the client is 50 in Thetis and a slider no longer jumps back a step
  after you let go. 0 % is a real value on both screens. The volume of Thetis's sub
  receiver no longer lands in RX1.
- A sound card is opened in its own sample format (16-bit cards included).
- A Yaesu switched on after the server follows the rate its sound card opened at.
- A sound device that disappears gives one log line instead of thousands.

### Spectrum
- The calibration against the S-meter learns only from an empty passband, and waits
  after a signal or a transmission, so a signal no longer pulls the whole spectrum down.
- The waterfall is drawn again only where it changed (less CPU).

### Phone
- A slider goes back to the server's value after you let go when the radio or PA
  holds another value (the drive a PA in Operate holds, a Yaesu value the radio
  refused). The desktop already did this.

### Linux (build from source, in development)
- The server and the desktop client build and run on Linux. On Linux the server works
  together with hpsdr-rs, a TCI server for HPSDR radios by another author. Both are
  still in development and not finished. The basics work: receiving, transmitting, the
  spectrum, the volume and controlling the radio; QSOs have been made this way.
- hpsdr-rs (tested with 0.12 and 0.13) reports a single transmit profile (`Default`), so
  there is nothing to choose and the sound of the transmit signal is set in hpsdr-rs
  itself; it does not answer the volume of RX2. Releasing the PTT gives a loud remnant
  of audio and a short S-meter kick for a fraction of a second: to be improved, not in
  the way of a QSO.
- On Linux remote reboot and shutdown are refused, and serial ports are listed under
  their `/dev/serial/by-id` names. There is no Linux download in this release; the
  installation guide says what to build with.

### Server log
- A line with each receiver's volume once it stands still, and a line when receive audio
  over TCI arrives more than 2 % off the rate its frames announce (a source that stutters).

---

## [2.13.2] 2026-11-08 (The transmit spectrum of a Yaesu, a tuner that says when it did not tune, and serial devices that come back)

> **Who this release changes things for.** **Anyone who transmits through a Yaesu
> from the desktop**: the EQ section shows the transmit spectrum, what the encoder
> really sends, with the EQ curve over it. **Anyone with a StockCorner tuner on an
> MCP2221A**: the first tune after switching the tuner on works, a tune that did not
> tune is reported as failed instead of done, and no tune starts while the tuner is
> off. **Anyone with an UltraBeam RCU-06 or an SPE Expert on a serial port**: after a
> re-plugged USB cable, or when the device is switched on after the server, it comes
> back by itself, as the Amplitec already did. The Android app itself does not change;
> what it shows of the tuner and the serial devices follows the server.
>
> **Works with 2.13.1, in both directions.** Nothing changed in what travels between
> the programs. You can update one program at a time.
>
> **"Tuned below" is on by default, at 4.5 V.** A tune whose yellow wire settles at or
> above that level counts as failed (Timeout in the tuner block of the clients, Tune X
> on the tune button, "NOT tuned" in the server log). If your tuner rests higher
> after a good tune, set the level between the two (the manual says how), or 0 to
> switch the check off.
>
> **Going back to 2.13.1 works.** A 2.13.1 server ignores the three new tuner
> settings, and drops them the next time it saves its settings: after a new update
> they start at their defaults again.
>
> **Thetis.** Unchanged: stock Thetis v2.10.3.15 suffices, and the fork
> **PA3GHM TL2-18** from 2.13.0 still applies.

### Added

- **The transmit spectrum of a Yaesu** (desktop client, in the Equalizer section of
  each Yaesu): what the Opus encoder takes, after the gain, EQ, compressor, AGC and
  limiter. **Live** while you transmit, the **last over** as an average (a roger beep
  left out) with its **peak hold**, and the **EQ** that sounds over it; over a played
  WAV, which goes out without the EQ, it says so instead of drawing the curve. A
  logarithmic frequency axis from 50 Hz (or linear), 4 or 8 kHz wide, a plot you can
  pull taller, and the pointer reads the frequency and the level of each line. The
  copy is made only while the spectrum is on screen, and the transmit path never
  waits for it.
- **Tuner timing per tuner** in the MCP2221A block of the server: a **minimum press**
  (400 ms by default), a **minimum tune time** (0) and **Tuned below** (4.5 V), each
  with a field to type the value.

### Changed

- **The first tune after switching a StockCorner tuner on works.** Right after
  power-on the JC-Control needs a press of about a quarter second; the start button is
  now held for at least 400 ms, counted from the press.
- **A tune that did not tune is reported as failed.** After the tune the server reads
  where the yellow wire comes to rest: at or above **Tuned below** it was not a tune.
  A **Tune OK** goes back to idle when the wire rests that high again (the tuner was
  switched off and on again).
- **No tune while the tuner is off or busy.** With the yellow wire already low before
  the press, the server does not press and does not key the carrier, reports Timeout
  and says why in its log.
- **The UltraBeam and the SPE Expert reconnect by themselves**, through the same
  block as the Amplitec: after a re-plugged USB cable, and when they are switched on
  after the server started. After a re-plugged cable the log says once that the device
  is lost and when it is back. A device that moved to a new COM number needs a server
  restart.
- **The five lines of the tuner log in the server window are in English**; they were in
  Dutch whatever the language of the server.

## [2.13.1] 2026-11-05 (A direct connection outlives the relay, the transmit gain is set in dB, and Windows needs nothing extra)

> **Who this release changes things for.** **Anyone who connects through the
> relay and then runs straight** (D+R, L+R): when the relay goes away, the
> running connection now carries on, and the R turns red so you can see it.
> **Anyone with a Yaesu**: every transmission starts with 120 ms of lead instead
> of 80 ms, for more margin against gaps on a mobile network. **Anyone installing
> on a fresh Windows PC**: the server and the desktop client no longer need the
> Microsoft Visual C++ Redistributable. **Anyone looking for what went wrong
> after a restart**: the server keeps the log of the run before, and a problem
> report takes it along. **Anyone who transmits from the desktop or the phone**:
> the TX gain is now set in dB at the front of the chain, a limiter at -1 dB sits
> right before the encoder, and a Yaesu EQ profile or phone preset carries the mic
> gain, compressor and AGC with it. Set the gain with the compressor and AGC off.
> **Anyone with a Yaesu**: a recording gets the same receive correction as the
> speaker, and with the radios set by the installation guide a server setting gives
> every 2.13.1 client a small receive correction instead of the large one. Set the radios up and tick it only once the server and every client run 2.13.1: a 2.13.0 client keeps the large correction and plays tuned radios far too loud (an FTX-1 by about 22 dB).
> **Anyone who wants the manuals as PDF**: they are back in the package.
> **Anyone who uses the spectrum on the desktop**: every spectrum window is the
> same panel with the same rows, the VRX gets an AGC like that of its receiver, and
> at high zoom the spectrum is drawn where the server cuts it.
>
> **Works with 2.13.0.** What was added to what travels between the programs is
> ignored by an older program: a bit for the Yaesu receive-level setting, and a
> finer pan and VRX width that a 2.13.1 client sends only to a server that
> says it takes them. So a 2.13.1 program connects to a 2.13.0 one and the other way
> round. You can update one program at a time. The repair for a relay outage sits in the
> desktop client and the app; the red R on the server needs a 2.13.1 server. Two
> repairs below work only once every client runs 2.13.1: a 2.13.0 client still sends
> an FFT size chosen with its spectrum closed, a 2.13.0 phone its 128K on a second
> *Connect* (and the desktop offers 1024K), and a 2.13.0 client still sets VFO sync
> back to its last choice after a network change or a reconnect.
>
> **Going back to 2.13.0 works, with four things to know.** A 2.13.0 desktop
> client leaves your settings alone at its start, but its first full save (moving
> the window is one) drops the advanced EQ and the compressor timing from your
> Yaesu EQ profiles, and the active profile may then point to nothing. A 2.13.0
> program that reads a Yaesu mic gain of 0 (off) turns it into its old minimum of
> 0.02, which is audible. And a 2.13.0 app that saves over a phone preset made by
> this version drops the TX chain from it. And with the radios set by the
> installation guide for the receive levels, a 2.13.0 program on either side
> (server or client) plays them far too loud (an FTX-1 by about 22 dB): set the
> radios back to their factory levels first.
>
> **Thetis.** Unchanged: stock Thetis v2.10.3.15 suffices, and the fork
> **PA3GHM TL2-18** from 2.13.0 still applies.

### Changed

- **Every spectrum and waterfall window is one and the same.** RX1, RX2, VRX1 and
  VRX2, in the main window and in a window of their own, draw the same rows of
  settings, grid, labels, colours, S-meter, span and DX spots, and react the same:
  click, drag and scroll tune, in the spectrum and in the waterfall. New for the
  VRX: dragging tunes it, and DX spots show. Scrolling over a filter edge now tunes
  on the VRX too, as it does on RX; drag the edge to change the filter. Hovering
  over a spectrum or waterfall shows what clicking, dragging and scrolling do.
- **The VRX's AGC behaves like that of its receiver.** It follows the AGC mode
  and AGC-T of RX1 (VRX1) or RX2 (VRX2): a weak signal gets quieter as on RX1,
  where the VRX used to lift it by up to 100 dB; Long and Slow hold the gain after
  a peak, Med and Fast come back sooner. Its level sits closer to RX1's.
- **A Yaesu starts every transmission with 120 ms of lead** in its sound card,
  up from 80 ms. That is 40 ms more delay on every Yaesu transmission, in return
  for more room before a gap on the network becomes a gap on the air. Thetis is
  not affected.
- **No Visual C++ Redistributable needed.** The server and the desktop client
  carry their own C runtime. A PC that never had the redistributable used to
  refuse to start them with "VCRUNTIME140.dll was not found".
- **One server per PC.** A second ThetisLink Server on the same PC is refused
  with a message that one is already open, and leaves the running one and its
  log alone.
- **The server signs in at the relay only once it has its port.** A server that
  could not get port 4580 (because another program held it) used to sign in at
  the relay first, and so pushed a working server of the same station elsewhere
  off the relay.
- **The TX gain is set in dB, at the front of the transmit chain**, for Thetis and
  both Yaesu radios, on the desktop and the phone: from -24 to +30 dB, off at the
  bottom. A limiter at -1 dB sits right before the encoder, so a loud peak is held
  there instead of clipping; this is the one change everyone may hear. A stored
  gain keeps its meaning: with the compressor and AGC off, a profile sounds as
  loud as before. **Set the gain with the compressor and AGC off**, then switch
  them on. With the AGC on, the slider no longer sets the level (the AGC evens it
  out, and how much depends on the stored setting), and changing the gain gives a
  dip of a few seconds.
- **A stored Thetis gain below 6% (0.063) starts at -24 dB**, the bottom of the new
  scale: 10 dB or more louder than before. Off (0) stays off. The settings file
  changes only at the next save of that setting.
- **The Yaesu TX EQ works at the microphone's real sample rate.** On a 16 kHz
  microphone its curve holds up to about 3 kHz. On the phone, a Bluetooth headset
  at 8 kHz puts the top band at 3600 Hz, so a preset sounds different there than
  on the phone's own microphone.
- **The desktop spectrum draws the filter passband, its edges and the VFO line
  in the phone's colours**, mixed the way the phone mixes them: the passband a
  touch bluer, the edges and the VFO line a little less bright than before. The RIT
  line is mixed the same way. The VRX waterfall no longer has a thin line at the
  VRX frequency: it looks like the RX waterfall.

### Added

- **The red R.** When the relay can no longer be reached but the direct part of
  the connection still runs, the letters stay (D+R, L+R) and the R turns red, on
  the phone, the desktop and per client on the server. Hover or tap to read that
  the relay cannot be reached; the chat waits until it is back.
- **The log of the previous run is kept.** At every start the server moves its
  log aside as `thetislink-server.previous.log` before it opens a new one. If
  that cannot be done (because another program holds one of the two files), the
  new log says so on its first line, naming both files.
- **A problem report from the server takes the previous run's log along**,
  cleaned the same way as the current one and shown to you before it goes. A
  report then carries up to about 1.5 MB from the server instead of 1 MB.
- **An advanced Yaesu TX EQ on the desktop**: twenty channels, each with its kind,
  frequency, Q and gain, with the response curve, and adjustable compressor attack
  and release. It sits behind an Advanced checkbox that each profile keeps; the
  five-band EQ stays the standard, and it is what the phone has.
- **A Yaesu EQ profile (desktop) and a phone preset carry the TX chain**: the mic
  gain, the compressor (on the desktop with its attack and release) and the AGC.
  Choosing one sets them. The phone applies its preset on a headset change, a radio
  change and when you choose it, so a change made by hand on the phone lasts until
  the next of those; save it in the preset to keep it. A profile or preset saved by
  an earlier version has no chain: choosing it leaves the mic gain and the chain as
  they are, and saving it once adds them.
- **A CLIP lamp** next to the microphone meter, on the desktop and the phone, lights
  when the raw microphone reaches full scale.
- **A server setting for Yaesu receive levels set by the installation guide.** With
  the FT-991A at OUT LEVEL 100 and the FTX-1 at its top Windows level on one
  receiver's channel, each radio's sound card runs near its best level; ticking
  *Yaesu receive levels set by the installation guide* then has every 2.13.1 client use a
  small receive correction (FT-991A +6 dB, FTX-1 +2 dB) instead of the large one for
  factory levels (+10 dB and +24.5 dB). Off by default; an older server or client
  keeps the large one. Set the radios up and tick it only once the server and every client run 2.13.1: a 2.13.0 client keeps the large correction and plays tuned radios far too loud (an FTX-1 by about 22 dB).
- **The manuals are back in the release package as PDF**: the user manual, the
  installation guide and the technical reference, each in Dutch and English. They
  had been missing since v2.5.0.
- **Fill under the spectrum curve** (desktop). Every spectrum panel (RX1, RX2 and
  the VRX) has a *Fill* field from 0 to 100: how visible the area under the curve
  is, from only the curve (0) to a solid fill (100). Each column takes the colour
  of its peak. One value for all panels, kept in the client settings; 15 by
  default.

### Fixed

- **A VRX filter is drawn where it is heard.** Its presets (1.8, 2.1, 2.4 kHz and
  more) lay beside the server's raster of 62.5 Hz, so the passband on screen was up
  to 31 Hz from the one heard; every VRX filter now lies on that raster, also one
  saved by an earlier version.
- **A spectrum closed during a network interruption stays closed** after it, and
  a zoom or pan made while the spectrum was off arrives.
- **MIDI keeps a spectrum to the limits of its rows.** Zoom, pan, reference level
  and waterfall contrast from a MIDI controller could go past what the rows allow
  (a pan the server then cut elsewhere, a zoom below 2x with that switched off),
  and the reference level and contrast from it were not saved; a contrast from
  MIDI was also lost on a band change.
- **The FFT size goes only from a client that looks at that spectrum.** The FFT size
  is one setting per receiver, shared by every client. A size chosen with the spectrum
  closed, or the phone's 128K on a second *Connect* while already connected, went to
  the server anyway and changed the resolution for the others; it now waits until that
  spectrum opens. A spectrum that opens during a session now sends the size chosen in its
  row (it used to keep whatever the server ran), a VRX window sends its receiver's
  size when it opens (not on every zoom step), and a client that goes back from a
  Yaesu to Thetis sends its size again. As before, a client with its spectrum open
  sends its size on every new session, so the last one to connect sets it for all. A
  client on Auto sends nothing when it opens a spectrum or a VRX window, connects or
  comes back from a Yaesu, and
  keeps what the server runs; choosing Auto again with the spectrum open sets it back
  (chosen with the spectrum closed, Auto is not sent when the spectrum opens).
- **The FFT row stops at 512K**, the largest size the server runs. It offered
  1024K, which ran as 512K while the row said 1024K. A saved 1024K now loads as 512K.
- **VFO sync is no longer set back after a network change.** It is Thetis's own
  setting, for every client, and a desktop client sent its last choice again on
  every new session, also when the sync had been switched off in Thetis or by
  another client since.
- **The manual no longer promises a CW macro stop or keying from a button.**
  Neither was ever there: CW is keyed from a paddle on the desktop client, and
  macros are run and stopped in Thetis.
- **At high zoom the spectrum no longer misses a strip at one edge.** A small pan
  (below 0.001 of the receiver) was drawn by the desktop client but never sent, so
  the server cut its window elsewhere and part of the screen had no fine bins: at
  1024x up to half of it. The pan now goes to the server in steps of 1/65534 and
  the client draws exactly the pan the server receives. An older server, which
  does not know the fine pan, gets only the coarse one, and the desktop client then
  draws with that one.
- **Zoomed in, the frequency labels get the digits they need.** Below 100 Hz per
  grid line they came out the same twice; each label now shows its grid step, down
  to 1 Hz, and the VFO frequency gets the extra digits too. Desktop RX, VRX and the
  phone alike.
- **The VRX zooms in as far as its slider goes.** It asked the server for its window
  in whole kHz, at least 1, so it stopped where the window was 1 kHz wide (about
  200x at 384 kHz); it now asks in steps of 25 Hz. A VRX that is panned also draws the
  window the server cuts, instead of one beside it.
- **A Yaesu recording gets the receive correction too.** Recordings of a Yaesu were 10
  to 25 dB quieter than of Thetis, because they missed the receive correction the
  speaker and the level bar get. They now get it (not the volume). A new
  recording played back through a radio (TX) is therefore as loud as a recording
  of Thetis, and louder than one made with an earlier version.
- **A direct connection found through the relay (D+R, L+R) no longer drops when
  the relay becomes unreachable.** It carries on as long as the direct path
  answers. When the relay is back, the connection goes through it for a moment
  and then straight again, with a short gap in the audio. This was a known
  limitation of 2.13.0.
- **A desktop client started with its own profile** gets its own relay identity
  and device name, instead of sharing those of the default profile.
- **A PTT held while the audio device changes keeps transmitting**, for example
  when a headset connects or disconnects during a transmission. The transmission
  used to go silent while the PTT still showed as held, and the speaker came back
  on in the middle of it.
- **The app runs once.** Starting ThetisLink again while it runs (from a shortcut
  or another app) brings the running app forward. It used to open a second one on
  top, with its own connection.

### Compliance

- **The Java and Kotlin libraries in the app are listed with their licence**:
  AndroidX and Jetpack Compose, the Kotlin standard library, kotlinx.coroutines,
  the JetBrains annotations, Guava's listenablefuture and JNA, all under the Apache
  License 2.0 (JNA is offered under Apache-2.0 or LGPL-2.1-or-later and used under
  Apache-2.0). They are in `compliance/sbom.spdx.json` and `ATTRIBUTION.md`, and the
  build stops when the app holds a library the list does not have. Earlier releases
  listed only the Rust side.
- **The Gradle Wrapper in the source** (`gradle-wrapper.jar`, Gradle 8.6,
  Apache-2.0) is named in `ATTRIBUTION.md`.
- **The PDF manuals embed only Open Sans and Source Code Pro**, and both licence
  texts travel in the package (`Apache-2.0.txt`, `OFL-1.1-Source-Code-Pro.txt`).
- **What is built in that cargo does not see is named**: libopus (BSD-3-Clause) in
  all three programs, the fonts of the desktop programs (Ubuntu Light, Hack,
  emoji-icon-font), the WebView2 loader in the desktop client, HIDAPI (under its
  original licence), the Rust standard library, and the C++ runtime and libffi in
  the app. `NOTICE.md` names each of them, and the licence texts of libopus, the
  fonts and the WebView2 loader travel with them. The licence
  texts, the SBOM and the third-party licence list are in the zip now and also
  beside the programs on the release page; earlier releases had the SBOM and the
  list only as separate downloads and lacked the other texts.

### Known limitations

- **A new connection cannot be made while the relay is unreachable** if a relay is
  set up, also when the server is on the same network. A connection that was
  already running carries on (see above).
- **Two servers on different PCs with the same relay station** still push each
  other out. On one PC the second server is now refused.
- The other limitations listed for 2.13.0 still apply, apart from the one fixed
  above.

---

## [2.13.0] 2026-10-25 (One encrypted connection, at home and on the road)

> **Who this release changes things for.** **Everyone**, because the connection
> itself is new. Desktop, phone and server now talk over a single encrypted QUIC
> connection: straight to the server on your own network, through a forwarded
> port, or through the relay, and when the relay can find a shorter way it moves
> the running connection over without dropping it. **Anyone operating from a
> phone on the move**, where a change of network used to mean a silent link for
> seconds: the app reconnects at once. **Anyone
> on a hotel or company network that blocks UDP**, which now still connects, over
> an emergency route through the relay. **Anyone with a Yaesu**, whose transmit
> audio is now buffered and timed the way Thetis's always was. And **anyone who
> wants to know the server is the one they think it is**: the password check now
> runs both ways.
>
> **Breaking change: update everything at once.** This is the first release
> that does not talk to the previous one. A 2.12 app or desktop client cannot
> connect to a 2.13 server, and a 2.13 app cannot connect to a 2.12 server. The
> older side does not say why: it reports "Server not reachable" with advice
> about the firewall, which has nothing to do with it. Through the relay, the 2.13
> side does say it ("The other side runs an older version of ThetisLink") and
> the older side says nothing. So update the server, the desktop client and the
> Android app together. Keep the old ZIP until all three are done.
>
> **Your settings are kept.** The switches for "Audio over UDP", "connect via
> QUIC" and "QUIC via the relay" are gone; their keys are no longer read and
> disappear at the next save. An old settings file simply gives you QUIC. The
> relay settings, the password and the 2FA key carry over unchanged. The server
> still listens on **port 4580**, now as QUIC over UDP, so a port you forwarded
> keeps working.
>
> **Going back to 2.12.0** works only for all three programs together, as above.
> 2.12 ignores the settings it does not know, including the new **Allow direct
> connections** switch, so a 2.12 server accepts direct connections whatever you
> chose here. On Android, a lower version cannot be installed over a higher one:
> going back means uninstalling the app first, and that removes its settings.
>
> **Thetis.** Stock Thetis v2.10.3.15 still suffices. The Thetis fork **PA3GHM
> TL2-18** is released at the same time, as its own release in
> [`cjenschede/Thetis`](https://github.com/cjenschede/Thetis); with its
> ThetisLink extensions switched on you get the extras listed at the end.

### Added

- **One encrypted connection for everything.** Audio, spectrum, controls and PTT
  travel over one QUIC connection (TLS 1.3), directly or through the relay. The
  relay passes it on and cannot read it. Plain, unencrypted UDP is gone.
- **The connection finds the shortest way by itself.** With the relay set up, the
  app connects through it and then tries a direct path, with the relay's help to
  get through both routers. When that works, the same connection carries on
  directly; when the direct path falls silent, it goes back through the relay.
  If app and server sit behind the same router, the traffic stays on your own
  network. A direct path is only tried after the password has been checked.
- **You can see which way the connection takes.** The phone shows the letters,
  the desktop the full name:
  - **L**: straight to the server on your own network;
  - **D**: straight to the server over the internet (a forwarded port);
  - **R**: everything through the relay, also while a direct path is being tried;
  - **D+R**: found through the relay, the traffic now straight;
  - **L+R**: found through the relay, the traffic over your own network;
  - **R (TCP)**: everything through the relay over TCP (see the next item).

  The server shows the same letters per client.
- **A network that blocks UDP still connects.** Some hotel, company and guest
  networks let no UDP through. The app then sends the same encrypted connection
  over the relay's TCP line on port 443, without waiting; when no UDP has come
  through after about ten seconds, it says so: "This
  network lets no UDP through; ThetisLink uses a fallback route over TCP (more
  delay)". On a network where UDP works you never see it.
- **The password check runs both ways.** The server now proves that it knows the
  password too, and the proof is tied to the encrypted connection it was made on.
  A server that cannot prove it is refused, with a message that says so, which
  is what you see against something sitting in between.
- **Allow direct connections** (server settings, under the relay). Switch it off and
  clients reach the server through the relay only: your home address stays out
  of sight of guests. Available only when a relay is set up, so it cannot lock
  everyone out. Applies at the next start.
- **After a network change the app reconnects at once.** When the phone moves
  from Wi-Fi to mobile data, or back, the relay session ends and a new one starts
  on the new network straight away, with a short retry ladder while the new
  network is still coming up. The phone notices the moment the new network is
  there and tries again at once, instead of waiting for the next retry.
- **Both ends say when they are not the same version.** Each program tells the
  other its version and build; if they differ, the connect screen and the
  statistics say so.
- **A transmitter that loses its connection lets you hear it.** When a session
  ends while you are pressing PTT, the app sounds three short beeps, once, so you
  know the transmitter is off without looking at the screen. And a press that
  gets no answer from the server ends after 3 seconds, with the same tone.
- **The desktop only uses the microphone you chose.** If it is missing, the PTT
  buttons read **No mic**, transmitting is off, and it opens again by itself when
  you plug it back in. ThetisLink no longer falls back to the Windows default
  microphone.
- **A warning when an RX-only antenna position cannot be guarded.** On an
  antenna position marked receive-only, ThetisLink keeps Thetis from
  transmitting. With stock Thetis it now does so through Thetis's own "Receive
  only" (CAT `ZZTI`), and it switches that back only if it set it itself. If
  Thetis cannot be guarded at that moment, every screen says so.
- **A notice when a Yaesu would transmit on its USB lines.** Some menu settings
  of the FT-991A (047, 060, 071, 076, 108) and the FTX-1 (RPTT SELECT, PC KEYING)
  make the radio transmit when Windows raises RTS or DTR on its USB port, for
  example at start-up. ThetisLink keys by CAT and does not need them; the server
  now names the menus and the setting to choose.
- **The RF2K-S drive table can be edited from the desktop and the phone.** Both
  show the server's table, send only what you changed, and the server writes it
  to the amplifier with the names it reads it with.
- **The server's status panel shows each transmitter.** One chip per
  transmitter, red while that transmitter says it transmits; per radio the
  reason a port does not open; Thetis shown as not configured when there is no
  TCI address.
- **DX cluster spots go to Thetis** also when no client is connected.
- **A developer mode** for measuring and testing, opened with a code. Without it
  none of its tools or log lines are there. It is not described further here.

### Changed

- **Yaesu transmit audio is buffered and timed like Thetis's.** It goes through
  the same jitter buffer, waits for the radio to be on the air before it plays,
  and plays out what you said before the radio goes back to receive. Each
  transmission starts with **80 ms of lead** in the radio's sound card, so the
  first syllable is not cut: that is 80 ms of extra delay on every Yaesu
  transmission.
- **A lost audio packet is rebuilt where possible.** All receive streams rebuild
  a lost frame from the redundancy carried in the next packet before falling
  back to concealment.
- **The playback buffer aims at 40 ms** on desktop and phone alike, and lets go of
  extra delay only when it has not been needed for a while, one frame at a time,
  so a delay built up after a bad stretch shrinks again without a gap.
- **Cleaner resampling.** Every rate change uses one anti-alias filter chosen for
  its direction; a stream at the same rate goes through untouched.
- **Filter edges always fit the mode.** A band memory restores only edges that fit
  its mode, the server sends Thetis only edges that fit, and a dragged edge stops
  at the carrier. This ends LSB coming back with a USB filter on 60 m and 160 m,
  and MIDI "wider" stopping after two presses.
- **The spectrum after a band change starts clean**: no frame of the old band
  under the new centre, no empty picture or dark waterfall row, and every channel
  re-runs its fast auto-reference.
- **Desktop settings are grouped** under fold-outs that remember whether they
  were open; language, scale and theme have their own group. One line style runs
  through the client, the server and the chat.
- **A command-line start of the server** reads the password, the 2FA key and the
  relay from the saved settings, and does not start without a password.
- **2FA**: a client at the code step gets two minutes; a code that gets no answer
  starts a new attempt; after a mistyped password you can try again at once.

### Fixed

- **No old speech after a silence.** Audio that waited in a transmit buffer
  through a gap no longer keys Thetis or a radio when the next packet arrives,
  and a press no longer runs into a new session after a network change.
- **A PTT or TUNE left behind by a client that vanished** is released at
  Thetis's next report: on stock Thetis too.
- **Controls are not repeated into a new session.** A control the old session
  left unacknowledged is no longer sent again after a network change, where a
  repeated PTT or tune could key a transmitter.
- **A VRX on an odd carrier bin** sounds as clean as one on an even bin. A VRX
  also follows the receiver's real DDC centre now.
- **A Yaesu that was on standby** is recognised once it is switched on.
- **The FTX-1 menu scan** gives way to a waiting command and carries on under a
  microphone transmission.
- **The Amplitec switch** clears its port before asking, like the other serial
  devices.
- **Security**: the dependency advisories reachable from ThetisLink are closed
  (TLS included), and certificates from the distrusted eMudhra intermediates are
  no longer accepted.

### Known limitations

- **A mix of 2.12 and 2.13 clients on one station** makes the station's relay line
  switch between the version message and green every few seconds: the relay
  messages do not say which client they come from.
- **Against an older version you get two messages that do not refer to each
  other**: the relay line names the older version, and after 5 seconds the
  connection reports "Server not reachable".
- **The phone does not show the relay's messages**; the desktop shows them on the
  connect screen, the server as a tooltip on its status panel.
- **A direct connection found through the relay (D+R, L+R) drops when the relay
  becomes unreachable**, and with a relay set up the app cannot connect again
  until the relay is back: also when the server is on the same network.
- **Two servers started with the same relay station push each other out.** A
  command-line start now registers with the station in the saved settings.
- **A TUNE from a client on an RX-only antenna position** is stopped within
  200 ms, not refused beforehand. This is older than 2.13.
- **The Android app asks for location only in the developer mode**, but the
  permission is declared in the app, so app information lists it.

### With the Thetis fork TL2-18 (ThetisLink extensions on)

- The spectrum follows whoever tuned last: tune in Thetis and Thetis scrolls its
  own display, tune in ThetisLink and ThetisLink recentres.
- **TL Lean**: one button turns Thetis's displays and meters off on a station
  where Thetis only serves ThetisLink, and back again.
- Receive audio comes back 30–40 ms sooner after a PTT release.
- Two fixes in the fork that apply with the extensions off as well: a TCI client
  that keyed or tuned and went away no longer leaves MOX or TUNE on, and Thetis
  no longer stops at close on an ADC overload message.

## [2.12.0] 2026-09-20 (A real paddle, and it keys the radio itself)

> **Who this release changes things for.** **Anyone who sends CW.** A paddle on
> an MCP2221A board plugs into the desktop client, and what you key goes either
> to Thetis or straight to a connected Yaesu: over the second COM port the radio
> already presents on its USB cable, with no wire to the KEY jack. The client
> makes the characters, the server plays the edges out at exact moments, and you
> hear a sidetone locally while you send. **Anyone with an FTX-1**, whose 405
> menu settings are now read in the background instead of holding up the
> controls. And **anyone with a Yaesu**, which is no longer asked to transmit
> while the server is still reading its memories.
>
> **One thing to check before you install: the Android app needs a 64-bit phone
> or tablet (arm64).** It always did: the native library is built for arm64
> only, but until now the installer accepted a 32-bit device and the app fell
> over on the first tap, saying nothing useful. It is now refused at install time
> with a plain "not compatible". If your device is 32-bit, this release will not
> install where the previous one did; the previous one did not work either.
>
> **Safe to install.** A client and a server on either version still talk to each
> other. The protocol version is unchanged and the one new field in the radio
> status is additive: an older server sends zero, which reads as "not loading",
> which is what an older server means. Your settings file is read as it stands
> and gains keys for the Morse key and the Bluetooth button; an older version
> ignores keys it does not know.
>
> **Going back to 2.11.0 works.** Nothing here writes a file an older version
> cannot read, and the wire format is the one 2.11.0 already speaks. The menu
> ThetisLink changes on your radio for CW (PC KEYING) is put back when the server
> stops, so a radio is not left configured for a version you no longer run.

### Added

- **A Morse key.** A paddle wired to an Adafruit MCP2221A on the PC that runs the
  desktop client: GP0 and GP1 for the paddle contacts, GP2 for a straight key.
  The client reads the board directly, turns contacts into elements, and sends
  the key edges with their timings to the server. Settings for speed, iambic A or
  B, swapped paddles, a straight key, the sidetone and how long the transmitter
  stays up after the last character. The manual has the wiring, including the
  pull-up the board does not have.
- **Keying a Yaesu directly.** Choose under "Key to" whether the key goes to
  Thetis or to one of the radios. A Yaesu is keyed over the RTS line of the
  second COM port it presents on the same USB cable: ThetisLink finds that port
  itself. It sets the radio's PC KEYING menu to RTS on the first run (`060` on the
  FT-991A, `020114` on the FTX-1), remembers what was there, and puts it back when
  the server stops. If it was already on RTS, it is left alone. Both models were
  keyed in the field, in either radio slot.
- **The FTX-1's menu is read in the background.** All 405 settings, one item at a
  time in the gaps between the ordinary polling, so the controls stay usable
  while it runs. About 73 seconds, against six minutes for the first version of
  this scan.
- **A Bluetooth PTT button on the desktop**, the same YPC21 / PTT-Z01 class the
  phone already supported.
- **The phone can draw itself smaller**, which is what earns it a usable
  landscape layout, and it now says where the transmitter went and where it
  stopped.

### Changed

- **Nothing transmits while a radio is still reading its settings.** When the
  server connects to a Yaesu it reads the memory channels and the tones; that
  takes a couple of seconds, and during it a PTT-off could be left waiting behind
  a long read, which would leave the radio transmitting. The PTT button of that
  radio now reads LOADING and the server refuses to key it. Only transmitting is
  refused: everything else stays usable, and the background menu scan does not
  block at all.
- **The Exit button is gone from the server window.** The window's own close
  button does exactly the same, including putting the radios back.
- **Starting Thetis automatically decides once.** The choice is made on the
  server's first report after connecting, so closing Thetis yourself no longer
  starts it again.
- **A refusal appears on the button of the radio it is about**, reading "PTT
  blocked", where it used to say "TX elsewhere" on a button that had nothing to
  do with it.
- **The loss figure measures the link, not one stream.** It is pooled over every
  stream you actually asked for, a stream the server stops is reported as such
  instead of counting as loss, and a duplicate packet no longer stands in for one
  that never came.
- **The desktop and the phone share more of their rules.** What a PTT button
  shows, how a filter width steps, when Thetis is started, and where a transmit
  choice falls back to now live in one place instead of being written twice.

### Fixed

- **The internal ATU spoke the wrong dialect on the second radio.** The tune and
  tuner-on/off commands were chosen by radio slot rather than by model, so an
  FT-991A in the second slot was sent the FTX-1's commands and the other way
  round. They follow the model now.
- **A memory write belonged to nobody.** The memory data and the write command
  can arrive in either order, and both halves were shared between clients. With
  two stations connected, one could write the other's memory bank to the radio.
  Each half now carries the client it came from.
- **A radio that lost its USB while transmitting** is put back on receive rather
  than left with a carrier out.
- **The S-meter keeps working** when you close Thetis and start a different
  version of it.
- **A radio is left as you had it.** Menu 060 and the USB routing go back to what
  they were when the server stops, and a radio that is still transmitting at that
  moment is taken off the air first.
- **A menu value you set by hand is no longer overwritten** by the background
  scan that was reading the menus at that moment.
- **The server notices sooner that a client is gone**, so the transmitter is
  released earlier, and a radio that is already on is no longer sent a power-on
  command that held its CAT line busy for a second and a half.

## [2.11.0] 2026-09-07 (One microphone can reach several transmitters, and a cable that comes loose no longer leaves a carrier behind)

> **Who this release changes things for.** **Anyone with more than one
> transmitter**: a Thetis and a radio, or two radios. One microphone can now
> reach several of them at once, the busy sign belongs to each transmitter
> separately instead of being shared, and a refusal now says which radio it is
> about, so turning one down no longer lets go of the other. **Anyone operating
> in a shack where the transmitter reaches its own cabling**: a radio that loses
> its USB in mid-sentence used to keep transmitting an unmodulated carrier, with
> its window gone from the screen and no way to stop it from a distance. And
> **anyone using the phone**, which gains a Bluetooth PTT button and a way to
> leave that says goodbye instead of falling silent.
>
> **Safe to install.** A client and a server on either version still talk to each
> other. The refusal packet keeps its four bytes and the protocol version is
> unchanged; two spare flag bits now carry which transmitter a refusal is about,
> and zero means "not stated", which is what every earlier server sends: a newer
> client then falls back to exactly what it did before. Both directions are held
> by tests rather than by argument. Your settings file is read as it stands and
> gains one line for the multi-transmitter switch; an older version ignores a key
> it does not know.
>
> **Going back to 2.10.0 works.** Nothing in this release writes a file an older
> version cannot read, and the wire format it speaks is the one 2.10.0 already
> understands.

### Added

- **Multi-TX: one microphone to several transmitters at once.** A checkbox in the
  Server tab, off by default. With it off, one transmitter at a time: whoever is
  already transmitting keeps it, and a held key starts as soon as the first one
  frees up. With it on, the same microphone goes to every keyed transmitter, so
  Thetis and both radios together. Desktop only; the phone keys one radio.
- **A Bluetooth PTT button on the phone.** Support for the YPC21 / PTT-Z01 class
  of button, including the ones that report a press on two characteristics at
  once. A button that drops out of range releases the transmitter rather than
  leaving it keyed.
- **An exit on the phone that says goodbye.** Swiping the app out of the recents
  list is invisible to the server, which then waits fifteen seconds for a silence.
  There is a button now, and the server log says `disconnected` where it used to
  say `timed out`.

### Changed

- **Every PTT control follows one rule, on the desktop and on the phone.** Mouse,
  spacebar, MIDI, the on-screen button and the Bluetooth button used to each keep
  their own idea of whether you were transmitting, which showed up as a button
  that stayed red after the transmission had ended, or a press that fired later
  when you thought you were done. A held control now takes over from a latched
  one, a latching press switches the transmission rather than its own button, and
  every way a transmission can end (refused, the radio stopping, the link going,
  a screen going away) goes through the same exit.
- **The busy sign belongs to a transmitter, not to the station.** With two radios,
  "TX in use" used to be one answer for both. Ownership is now per transmitter,
  and the sign is drawn from it.
- **A refusal says which transmitter it is about, and why.** Whether another
  operator holds it or the server let go itself, and for which radio. A held key
  may keep asking in the first case; in the second it has to be released first,
  because asking again walks straight back into the same time-out.

### Fixed

- **A radio that loses its USB while transmitting no longer transmits into
  nothing.** CAT keying is a latch: the radio holds the last thing it was told,
  and when the cable goes there is nobody left to say stop. The audio rides on
  that same cable, so from that moment the other station hears a carrier and no
  voice. The radio's window now stays on screen with **USB LOST** on its transmit
  control instead of disappearing, the transmission is ended as soon as the cable
  comes back, and if the cable stays away past the radio's own time-out the
  server lets the transmitter go by itself. Keying up again takes a fresh press,
  on purpose: a radio that takes its own USB down is saying something about the
  installation.
- **An answer you put aside stays aside.** It belonged to the machine you were
  sitting at, so the same answer came back on the phone. It belongs to the
  station now, and the desktop and the phone agree about it.
- **The link comes back on its own after a network change on the phone**, without
  needing the app to be reopened.

## [2.10.0] 2026-08-20 (A first start on the server claims nothing, and two radios stay apart)

> **Who this release changes things for.** **Anyone installing ThetisLink for the
> first time**: the server used to open in Dutch with half a dozen devices
> ticked, so the first thing you did was switch off things you do not own. And
> **anyone running two Yaesu radios**, because until now the two could not hold
> different settings: granting a permission on one granted it on the other, for
> good. If you run one radio and have had ThetisLink for a while, the visible
> changes are small, but see the last entry under *Fixed*, which is about not
> losing your settings file.
>
> **Safe to install.** A client and a server on either version still talk to each
> other. The wire format itself is unchanged; the only addition is one flag bit in
> the state a server already sends (it says "this server has no DX cluster"), and
> it is inverted on purpose: an older server never sets it and a client reads its
> absence as the old behaviour, so neither side has to know about the other. Stock Thetis v2.10.3.x
> suffices: no fork change is required. Your existing configuration is read as
> it stands: three settings that used to apply to both radios at once are now per
> radio, and an older file hands its answer to both of them. Nothing needs
> reinstalling or reconfiguring: the binaries replace the previous ones and the
> Android app updates over the one you have.
>
> **Going back to 2.9.1 is not symmetric.** Once this version has saved your
> configuration, 2.9.1 does not know the per-radio keys and falls back to its
> defaults for those three settings. Keep a copy of your `.conf` if you want to
> be able to step back.

### Added

- **A first start on the server opens bare, and in the language of the machine.** With no
  configuration file yet, every optional device is off: Amplitec, the tuners,
  SPE, RF2K-S, UltraBeam, the rotor, the DX cluster, the second receiver, and
  every "open this window at startup" tick. You switch on what you have actually
  connected rather than switching off what you do not. The interface opens in the
  Windows display language where ThetisLink has that translation (Dutch, German,
  French) and in English otherwise. This applies to a *first* start only: once
  there is a configuration file, the language in it is your choice and is never
  overwritten.

- **German and French reach the screens you see before connecting.** Both
  translations existed, but the connect screen, the wizard and the status line
  under them were English regardless. They are not any more: on the desktop, and
  on Android, where that line now follows the phone as the rest of the app
  already did.

- **The settings screen asks the port which radio is on it.** Pick a COM port and
  ThetisLink asks the radio what it is, then shows the settings that belong to
  that model instead of guessing from which slot it sits in. It remembers the
  answer, so the next start offers the same controls without opening the port
  again.

- **The FT-991A memory-write condition is a window you can read.** It was a line
  of small print next to a tick box; it is now a window with the text and an
  Accept button.

### Fixed

- **Two radios of the same type can hold different settings.** Three settings
(switch to SSB on PTT, permission to write memory channels, and which side of
  the USB audio to take) were stored once and applied to both slots. Granting
  memory-write on one radio granted it on the other, permanently, and the two
  could never differ. They are per radio now, and an existing configuration hands
  its answer to both.

- **The EX menu, the audio channel and the model-specific controls follow the
  radio, not the slot.** ThetisLink worked out what kind of radio you had from
  *which* slot it was in rather than from what the radio said it was, so an FTX-1
  in the first slot got an FT-991A's menu structure. Found in five places.

- **An FT-991A on a port ThetisLink had to identify was never recognised.** The
  identification opened the port without hardware flow control, which that radio
  requires, so it stayed silent and ThetisLink fell back to a guess that happened
  to look the same in the log.

- **No modulation when the transmit device was left on "same as the input".**
  ThetisLink matched the name of the capture endpoint, which is a different
  device from the playback endpoint on the same radio. It now looks for the
  radio's own output.

- **Rows that do not apply are not shown.** The roger beep lists only the
  channels this station has, and disappears entirely when there are none. The DX
  spots switch is gone where the server has no cluster: it promised a stream
  that could never arrive, and the subscription now comes off by itself.
  Diversity is hidden on a single-receiver radio. And the two radio slots are
  named honestly: "Yaesu 1" until the server says what it is, rather than a model
  name that was a startup guess.

- **The chat explains what it is, and the button is always there.** Without a
  relay configured the window used to say little and the button was easy to miss;
  it now says what a relay does (that your home network stops being the critical
  part, that it usually needs no router change, and that it works from a mobile
  connection or behind carrier-grade NAT) and it says plainly that the person
  running a relay may refuse and may stop. "Report a problem" needs a relay and
  now says so instead of failing quietly. And a relay address left in your
  settings with the tick switched off is no longer described as "this relay
  offers no chat": there is no relay configured, and that is what it says.

- **Android: the settings row is reachable without Thetis**, the chat tab is
  there whether or not a relay is configured, and the version display shows the
  build again.

- **The server log says a thing once.** Settings that were not switched on
  reported their values continuously, a retry loop repeated the same warning over
  a hundred times, and a connecting client produced a burst of lines that read
  like changes. What is logged now is the change, not the state.

- **An answer you put aside stays aside, and no longer takes the whole window.**
  When the administrator answers a problem report, the answer appears above the
  chat. Clicking it away worked until the next start, and then every answer was
  back: the folding away was never written down. Worse, the strip that shows
  them had no limit and no scrollbar, so with a few answers unread it took the
  whole window: the conversation and the "Report a problem" button were squeezed
  to nothing underneath it, and there was no way to scroll to them. Two people
  reported it, one of whom could no longer read the chat at all. The strip is
  bounded and scrolls now, on the desktop, on the server and on the phone,
  which also gains a way to put an answer aside, which it never had. Folding
  away is remembered per machine: put one aside on the phone and it is still
  there in the server window, because each keeps its own note of what it has
  seen.

- **A settings file that cannot be read is no longer overwritten.** If the file
  is there but locked (by another program, a backup, a virus scanner) ThetisLink
  used to treat that as "nothing has ever been configured here" and could write a
  fresh, empty configuration over it. On the client that could happen at the first
  successful connect and left a file with a single line in it. Both now refuse to
  write a file they could not read, and the server says so on screen instead of
  only in the log.


## [2.9.1] 2026-08-20 (A gap is the codec again, and muting is silent)

> **Who this release changes things for.** Everyone who noticed a hiss in 2.9.0,
> and **anyone whose only incoming audio is a radio**: a Yaesu without Thetis, or a
> Thetis station with its own audio switched off. That second group gets a
> connection-stability fix that has nothing to do with the hiss, and anyone who
> works **60m**, which the band buttons never properly recognised. See below.
>
> **Safe to install.** The wire protocol is unchanged from 2.9.0, so a client and
> a server on either version still talk to each other. Stock Thetis v2.10.3.x
> suffices: no fork change is required. Nothing needs reinstalling or
> reconfiguring: the binaries replace the previous ones and the Android app
> updates over the one you have.

### Fixed

- **The noise that appeared in 2.9.0 is gone.** 2.9.0 added a noise generator
  that had never been part of ThetisLink. It arrived in the same change that
  brought concealment to every channel (only the second of those was intended)
  and it is what made a gap louder and harder-edged than the band it stands in
  for. Removed.

  What fills a gap is the codec's own concealment and nothing added to it, as it
  has been since the first build: extrapolated from your own signal, which is why
  it sounds like your own receiver rather than like noise. Everything 2.9.0 got
  right stays: every stream conceals in its own format, on every channel.

- **Switching a channel off is quiet at once, and switching it back on starts
  silent.** This is what made muting audible, and it was never the generator:
  turning audio off stops the stream at the server, the client read that as a
  dropout, and it kept filling the silence. It did so in every earlier version:
  before 2.9.0 for as long as the session lasted. A channel you have switched off
  is now simply off, and switching it back on starts cleanly instead of with a
  hiss.

- **A stream you switch off forgets what it heard.** Without that, a gap in a
  later listening session could be concealed from audio belonging to the previous
  one. Now applies to all six streams (RX1, RX2, both VRX and both radio slots)
  and to both ways into a later session: the audio button and a reconnect.

- **A station listening only to a radio holds its connection as well as any
  other.** Dropping the link needs two independent signals to agree (a silent
  heartbeat *and* silent audio) but audio arriving from a radio was not counted
  as a sign of life. Whenever a radio was the only thing playing, that left the
  check hanging on the heartbeat alone, so a noisy moment could drop a connection
  that would otherwise have held. It affects a Yaesu without Thetis, and equally a
  Thetis station whose own audio is switched off. Both radio slots now count.

- **60m is a band again.** Clicking it moved the frequency but left the button
  grey, and the reason reached further than the colour: the table that says which
  band a frequency is in skipped straight from 80m to 40m, so nothing remembered
  per band (the band memory, the waterfall contrast) could be kept for 60m
  either. The button also landed 500 Hz below where the band starts; it now goes
  to 5.354 MHz, inside the allocation and at the start of its all-modes segment.
  The range recognised as 60m is deliberately wide, because the channels differ
  per country. Android carries the label too.

### Known and deliberate

- **A gap early in a listening session sounds like silence rather than like the
  band.** The codec needs to have decoded for a while before its concealment
  has anything to extrapolate from, and narrowband and wideband are separate
  decoders, so switching between them starts the other one from nothing. The two
  do not take equally long: narrowband is carrying the band again within seconds,
  wideband needs far longer. A station left running is past it either way. Nothing
  on this side estimates a level, so this is the codec's own behaviour, as it was
  before 2.9.0; closing it would mean feeding an idle decoder frames it never
  received.

- **A gap longer than eight seconds falls silent.** Concealment is meant to carry
  a hiccup, not to stand in for a link that is gone. Unchanged from 2.9.0.

---

## [2.9.0] 2026-08-18 (A dropout sounds like the band again · surviving a network change · chat and problem reports on a relay)

> **Who this release changes things for.** Read this bit and skip the rest if it
> does not apply to you.
>
> - **Everyone.** A short interruption sounds like band noise again instead of
>   silence, on every channel rather than only the first: concealment had been
>   running on the wrong decoder, quietly, for as long as wideband audio has
>   existed. And a phone that changes between WiFi and mobile data gets its audio
>   back by itself, which it did not before.
> - **Stations on a relay.** A chat room shared with the other users of it, and a
>   button that reports a problem straight to the administrator with your log
>   attached: cleaned, and shown to you before it goes. Both optional; neither
>   is needed to operate.
> - **Nobody has to do anything.** No settings change, no configuration is
>   invalidated, and a station without a relay sees none of the new surface.
>
### Chat and problem reporting: an invitation, and what it is not

Stations on a relay get two things that work independently of each other.

**A room** shared with the people using the same relay. One room, no channels, no
private messages, no files. Messages carry a time and you can answer one message
in particular. Your own typo is yours to fix for fifteen minutes.

**A report button** that sends a problem straight to the administrator with your
log and settings attached: cleaned, and you see exactly what travels before it
is sent. That works whether or not you join the conversation: reporting and
chatting are separate choices.

**What it is not.** It is not a service. The relay this runs on is PA3GHM's own
server: he pays for it, he runs it, and it is there for as long as he enjoys
running it. **He may decline a request and he may stop the service.** That is
written here because it is fairer said in advance than afterwards.

Want to join? Ask PA3GHM at **pa3ghm@gmail.com**, with your callsign and a short
note about your setup. A no is a valid answer and needs no explanation.

**Without a relay** you see none of this, and the rest of ThetisLink works exactly
as before: audio, PTT, spectrum, the radio. The chat is deliberately the least
important thing on the screen and must never hold anything else up. Running your
own relay? The chat service is a separate container and its source is in this
repository, so you can put it beside your own.

**Before you agree to anything** you get a screen telling you what is kept, for
how long, and who the administrator is. You choose the name you appear under,
and worth knowing in advance: a callsign appears in a public register with your
name and address, so pick something else if you would rather not share that.
Without agreeing, the rest of ThetisLink works as usual; only the conversation is
unavailable. You can withdraw at any time.

> **Feature release.** The wire protocol gains **two packet types**
> (`0x35` `ServerReportRequest`, `0x36` `ServerReportPart`) for fetching a connected
> server's log from a client; everything else is unchanged and an older peer that
> knows neither simply never asks and never answers. A new service runs beside the
> relay in its own container: a chat update cannot stop the relay. Stock Thetis
> v2.10.3.x remains sufficient.

### Added
- **A log the phone keeps for itself.** Android's system log is one ring buffer
  shared with the whole device, so on a busy phone ThetisLink's own lines are
  evicted within minutes: a fault reproduced this morning could not be read
  back this afternoon, which is exactly the kind that only happens on mobile
  data. The app now writes the same lines to a file of its own as well, in the
  same shape and on the same clock as the desktop log, so the two can be laid
  side by side in one report. It lives in the app's private storage, is capped
  at 2 MB with one older copy, and goes when the app is uninstalled. It holds no
  passwords, keys or access codes, and no longer the relay address either: that
  is written as `<relay>` from the start, on the desktop too, so the one thing a
  report must never carry is not sitting in plain text in a file. A report sends
  the last stretch of it, cleaned as always, and you see it before it goes.
- **The chat entrance is only offered where there is a chat behind it.** Most
  stations never run a relay, and the chat lives on one. The Android tab used to
  be there for everyone: a third of the tab row leading nowhere. It now appears
  only for a station that goes through a relay, and the relay has to be switched
  on rather than merely filled in, because the chat needs the ticket the relay
  hands out on connecting. A relay that carries no chat is deliberately a
  different case: the entrance stays, and the screen behind it says why it is
  empty.
- **The chat, on Android.** The phone gets the same chat as the desktop: the
  consent screen, the conversation with times and replies, correcting your own
  typo, leaving with or without your messages, and the unread count on the tab
  so a message finds you rather than the other way round. It is one tab beside
  *Radio* and *Devices*, and while it is open the spectrum pauses like it does
  on the devices screen: the chat is the least important thing on that screen
  and stays that way. Reporting a problem works without joining, and the
  administrator's answer arrives in the same place. A report from the phone
  carries a log like the desktop's does: see *A log the phone keeps for
  itself* below.
- **A typo in the chat is yours to fix, for fifteen minutes.** An *edit* button
  on your own messages puts the text back in the input field; Send saves the
  correction, and every reader's copy is brought up to date with a *(edited)*
  marker on it. After fifteen minutes the conversation owns the text (others
  have answered what it said) and the button simply disappears rather than
  opening a field the service would refuse. Only your own messages, judged by
  station rather than by name, and a message whose author left cannot be edited
  by anyone.
- **A missing radio now says why, when the server can tell.** Windows gives a
  COM port to one program at a time, and other 991A/FTX-1 control software
  left running in the background is the single most common reason a radio
  "is not there" in ThetisLink. The server now recognises the two nameable
  failures when it tries to open the port (*in use by another program* and
  *does not exist*) shows them under the port selector in its own GUI, writes
  them in the log, and sends them with the radio presence so the desktop client
  shows the reason in the Devices tab instead of nothing. The presence packet
  gains two additive bytes for this; older clients and servers are unaffected
  in both directions.
- **Chat, in the server GUI and the desktop client.** One room for the users of a
  relay, behind a *Chat* button. Messages carry a time, and *reply* answers one
  message in particular, shown above the answer as a quoted line: one level deep,
  so a conversation stays a list you read from top to bottom. The chat hangs off
  the relay connection; without a relay there is nothing to see, and a chat that is
  down leaves audio, PTT, spectrum and the radio entirely alone.
- **The server is a station, not an accessory.** It gets the same window as the
  client rather than a smaller one: it runs beside Thetis and drives the radio
  whether or not anybody has a client open. Both draw the same component, so the
  two cannot drift apart, and the consent text exists once.
- **Report a problem.** Your description is the report (what you were doing, what
  you expected, what happened instead) and the log plus settings are an attachment
  with a tickbox. It is on by default, and nothing is read from your disk while it
  is off. You see exactly what will be sent before it goes.
- **Reporting works without joining the chat.** Joining means agreeing to a name
  others see; a report is a private line to the administrator. Somebody who wants no
  part of the conversation can still report a fault, and the answer still reaches
  them.
- **A report can carry the connected server's log as well.** A second tickbox, shown
  only when there is a server to ask. The server cleans its own files before a byte
  leaves and sends them in numbered parts, so an incomplete transfer says
  "163 of 171 parts" instead of attaching a shorter log that looks whole.
- **An answer comes back.** The administrator's reply appears at the top of the chat
  window, whether or not you joined the conversation. One way and short; for
  anything needing a conversation there is the e-mail address on the consent screen.
- **A postbox page for the administrator**, served by the chat container at
  `/chat/admin`: the list, one report at a time, an answer back, a download under a
  name you choose, and remove-when-collected. Same password as the relay
  administration, and arriving from that page needs no second login.

### Changed
- **The spectrum pan range now follows the span instead of a fixed factor.**
  One rule for RX1, RX2 and both VRX windows, with the tighter of two limits
  winning: never more than the window you are looking at (half a screen either
  way, so more zoom means less pan and the slider means the same thing at every
  zoom), and never past the edge of the spectrum there is (so below about 2x the
  pan cannot reach a whole window; there is nothing beyond the edge to pan to,
  and at 1x there is no pan at all). It replaces a flat five-percent factor
  unrelated to either span or zoom: at 8x it offered a fifth of what fits, at
  32x more than the window was wide.
- **The relay dashboard no longer calls a connected device "last seen two days
  ago".** "Last seen" freezes at session start, so a server that stays
  connected for days read as long gone while the connection counter said
  otherwise. A device with a live session now shows a green *connected* badge
  with "since ..." under it; the frozen time remains for devices that are
  actually gone.
- **Settings in a report are chosen by family rather than one by one.** 158 of 165
  client settings and 121 of 124 server settings now travel; the ones left behind
  are the password, the relay token and the relay URLs. An absolute veto on any name
  containing `password`, `secret`, `token`, `key`, `url`, `instance`, `credential`
  or `auth` is checked first and wins: every sensitive key matches a safe family on
  its prefix, so without it the families would have shipped the lot.
- **Addresses inside settings are scrubbed rather than withheld.** `tci=<ip>:40001`
  still says the link is configured and on which port, which is half of what
  explains a server problem.
- **The consent screen names the administrator** (who they are and where to reach
  them for access or removal) and asks for the age confirmation as a tickbox.
  Consent text version 2.

### Fixed
- **The phone's consent screen now warns about a callsign, as the desktop
  always did.** It asks for "callsign or nickname" and said nothing about a
  callsign appearing in a public register with name and address, so the one
  place that decision is made was the one place the warning was missing. The
  model behind the chat is shared between desktop and phone; the texts are two
  copies, and this is what that costs. A test now fails when a consent line
  exists on one platform and not the other.

  **Upgrading from 2.8.0:** a client older than this records its agreement
  against whatever version the service names, because it echoes that number
  back rather than sending its own. An agreement logged as version 3 by an
  older client was therefore given to the version 3 text without the removal
  clause. Anyone who agreed on 2.8.0 and wants to see the current text can
  leave the chat and rejoin.
- **A dropout sounds like the band again, on every channel.** Concealment (the
  noise that stands in for audio while a link hiccups) always ran through the
  narrowband decoder, so with wideband audio switched on it ran on a decoder
  that had never heard anything and produced silence. Error correction had the
  same fault, which is why it came and went: the server only switches error
  correction on when packets are being lost, and while it ran it fed that
  decoder enough history to conceal with. Each stream now decodes, corrects and
  conceals in its own format, and both radios, both VRX and RX2 conceal at all,
  which they never did. Opus itself is inaudible after about a quarter of a
  second, measured, so a longer gap is carried by generated noise at the
  stream's own noise floor, three decibels under it. Recordings made during a
  dropout are no longer shorter than what was heard; the level meters
  deliberately still ignore concealed audio, because that bar answers "is
  anything still arriving".
- **Audio survives a phone changing network.** Switching between WiFi and mobile
  data left the control channel working and the audio gone until the app was
  killed. Two faults, one on each side. In the app, a second relay monitor could
  start while the first was still running; both carry the same install id, the
  relay gives a returning client its own slot back and closes the older
  connection, and the two then evicted each other every five seconds for as long
  as the app ran. In the relay, the connection that dies after a network change
  revoked the audio capability by client id, and that id had just been handed
  to the connection replacing it, so the live client lost the key it had been
  issued twelve seconds earlier. Capabilities now belong to a connection, and a
  connection serial is never reused.
- **Receive audio no longer turns rough after the first transmission.** With the
  wideband option on, RX audio was clean from a fresh server and slightly rough
  from the first PTT onwards, until the server was restarted: a phone, which
  listens to the narrowband stream, never heard it, and switching the option off
  made it clean at once. The wideband resampler and encoder carry state across
  the pause a transmission makes and were never told the stream had stopped;
  they are now rebuilt when it resumes, which is what a server restart did
  minus the restart.
- **Transmitting no longer buys permanent RX audio latency.** Thetis pauses its
  receive audio while transmitting and hands over what it held in one burst
  afterwards. The mixer takes one frame per 20 ms tick and never catches up, so
  that burst stayed in the buffer for the rest of the session: measured at a
  station as one frame before transmitting, two after the first, five after the
  next, and never coming down. Each transmission cost twenty to eighty
  milliseconds that nothing gave back. After a pause the backlog is now dropped
  rather than carried, and the log says how much was dropped.
- **The VFO and filter markers now follow the pan.** They were placed at "the
  centre of the view minus the pan offset", which is the VFO only when the
  client knows the full span, and it only learns that once the full-band row
  has been switched on. Until then the offset was multiplied by zero, so the
  markers sat in the middle of the screen while the spectrum panned underneath
  them. That is also why switching the full-band row on once made the pan
  behave for the rest of the session. The markers are now the VFO itself,
  smoothed on the same clock as the view so the two still travel together while
  tuning.
- **The FT-991A power button works at once instead of a minute later.** A radio
  on standby keeps its CAT port alive (that is how it can be switched on at
  all) but answers nothing else. ThetisLink still ran its connect-time reads
  against it: 117 memory channels, 20 tones and 153 menu items, all into
  timeouts, well over a minute of them. A *power on* pressed during that minute
  waited in the queue behind it, and the radio duly woke up when the futile
  reading finished. Measured twice at a station: click at 22:57:40, radio on at
  22:59:01. Nothing is read from a radio that reports itself off now; the reads
  keep their turn and happen the moment it is on. Also stops the session
  starting with unreadable values recorded as zeroes.
- **A second report no longer carries the first one's server log.** The server's
  log was fetched when the tickbox was ticked and never again, so reopening the
  form with the box still on attached whatever had arrived last time: labelled
  "received" and looking perfectly fresh. A report about a fault could thus
  arrive with a server log from before the test, which is to say with no
  evidence in it. Opening the form now asks the server again, and Send waits
  for the answer as it already did.
- **An Android report now carries ThetisLink's own log rather than Android's.**
  The log was filtered to the app's process, which also returns everything the
  framework says about it: window, input method and renderer chatter, in such
  volume that the app's own lines were a rounding error. It is filtered to
  ThetisLink's own tags now, with crashes kept.
- **An open memory table no longer refuses to show what the server holds.** The
  client held back every list the server pushed while that table was open, not
  only while it had unsaved edits, so somebody watching the table, which is
  usually why it is open, never saw an update at all. A restored FTX-1 tone sat
  in the server's list for minutes while the client showed the old one. Unsaved
  edits still win over an incoming push; nothing else does.
- **A restored FTX-1 tone now also reaches the radio.** The kept tones came
  back into the list correctly, but the set had already been given the tone the
  list held a second earlier: read straight off the radio, which for this model
  is the 100.0 Hz it falls back to. The list said 77.0 and the radio transmitted
  100.0. The tone keeper now waits until the connect-time reads are in, and
  applies the list again as soon as the kept tones have been merged.
- **An FTX-1's memory tones now survive a restart.** That radio cannot store a
  CTCSS tone in a memory channel over CAT, so ThetisLink holds it in the
  server's list and applies it to the set when the channel is recalled, but
  that list lived in memory only, so a server restart read the radio again,
  found no tones, and the operator's work was gone. The tones are now kept in a
  small file beside the server's configuration, per slot and stamped with the
  radio model so a different radio in that slot cannot inherit them. The
  FT-991A is untouched: it stores its own tones, and there the radio remains
  the thing that knows.
- **A report carries more of what a diagnosis needs.** The log tail went from
  200 kB to 1 MB: the old size was set against a postbox limit that has since
  gone up, and a fault that started an hour earlier had already scrolled out of
  view. The server's own memory list for each radio travels with it too, which
  is the one thing a report could not show and precisely what a missing tone
  turns on.
- **A radio that took a moment to answer was dropped for the whole session.**
  The server GUI gave a radio five seconds to be found, while looking for one
  on a silent port can take six: a radio that is simply switched off. When it
  ran over, that slot was discarded and no client saw the radio again until a
  restart, *and* the half-built radio kept a thread running: opening the port,
  reading memories, writing convincing log lines about a radio nothing was
  connected to. The wait is now twenty seconds (it guards against a hung
  driver, not against a slow radio), an abandoned radio stops its threads, and
  the log says plainly that the slot is gone until a restart.
- **The problem-report form did not close after a successful send.** Nothing
  visibly happened, so the obvious thing to do was press Send again, and
  again. One reporter sent fifteen copies that way and then hit the day's
  limit, at which point reporting the actual fault was impossible. The form now
  closes on the service's confirmation and says the report was sent, as it did
  before the shared-model refactor lost that step.
- **The reporting limits are now stated before the work, not after it.** How
  many reports a station may still send today travels with the chat state, so
  the form says "none left today" when it opens instead of at the send button
  after a description has been written and a log read. The refusal is also
  shown *in* the form rather than only in the conversation behind it.
- **Those limits went up where they were too tight**: 100 reports per station
  per day (was 15; one station has three front ends now), 4 MB per report (was
  512 kB, and a report carrying both a client and a server log passes that), 8
  MB at the request layer and at the TLS front (both were 1 MB), and a 200 MB
  postbox backlog (was 20 MB). A body over the ceiling now gets a *413* saying
  so and leaves a line in the service log; it used to be dropped without a word,
  which reads exactly like a relay that is down.
- **A radio that was off at server start could still end up in the wrong
  dialect.** The probe that reads `ID;` when the port finally opens asked once;
  the first read after opening a serial port routinely comes back empty, and
  when it did, an FTX-1 was driven as an FT-991A for the whole session: no
  memory channels, no menu values, V/M and Mem+/- dead. It now drains the port
  and asks up to three times, exactly as the startup detection has always done.
  Found through a problem report from the field, with the server log attached.
- **A pasted table no longer reads as a wall of empty boxes in the desktop
  chat.** The standard UI font covers little beyond latin-1, so line-drawing
  characters came out as tofu on the desktop while a phone showed the table
  fine. Someone else's message is not ours to write, so those characters are
  now drawn as the ASCII they came from (`|`, `-`, `+`), along with the curly
  quotes, dashes and ellipses a word processor leaves behind. Display only:
  what was sent is unchanged, and every other front end still shows the
  original.
- **A problem report from Android can carry the log and settings after all.**
  It said no log could travel, which was true of a file but not of the log
  itself: an app may read its own system log without any permission, and the
  settings sit in its own preferences. Both are now offered with a tickbox, on
  by default, cleaned by the same redaction the desktop uses and shown in full
  before sending: the preview is the safeguard, on a phone as much as anywhere.
- **The chat input grows with the message.** A longer message no longer scrolls
  out of its own single line; the field grows to about five rows (then scrolls),
  so everything can be read back before it goes. Enter still sends: a
  deliberate line break is Shift+Enter.
- **The Send button of the problem-report form no longer needs a window
  resize.** Inside a small chat window the form could spawn so small that the
  buttons fell off the bottom. Everything above the buttons now scrolls, and the
  button row stays in reach at any window size.
- **Switching the FT-991A on from standby now follows the ritual the radio
  demands.** Yaesu's CAT manual is explicit: power-ON needs dummy data first,
  then a pause of one to two seconds, then the command. ThetisLink sent the bare
  command, which a sleeping set ignores: the power button only worked after the
  radio had been switched on by hand once. Found by the second real user. The
  FTX-1 has no CAT power-on at all (its PS command only knows OFF); ThetisLink
  now says so in the log instead of sending a command the set cannot obey.
- **The relay address examples now show `wss://`.** Both the client and the
  server GUI hinted `ws://relay.example.com:18080` in the empty relay field:
  a form that cannot reach a relay behind TLS. The first user who copied it
  could not connect. It reads `wss://relay.example.com` now.
- **The PTT watchdog no longer takes the radio's word for whether we are asking
  to transmit.** Its timer was disarmed whenever the radio's `TX;` answer read
  "not transmitting", and the FT-991A's `TX;` answer is known-unreliable, so a
  single spurious answer mid-transmission could silently switch off the
  time-out protection for the rest of that transmission, on exactly the radio
  that has no other net. Whether ThetisLink is asking for TX is something it
  knows without asking the radio, and that is what arms the timer now.
- **A radio that was off at server start is no longer driven with the wrong
  dialect all session.** A silent port is assumed to be an FT-991A; when the
  radio is switched on later and answers `ID;` with a model this build knows,
  the serial thread now adopts that radio's own dialect on the spot: memory
  channels, menu reads and the client's radio panel follow. Previously the
  mismatch was a single log warning and the assumption stuck until a server
  restart.
- **The unread counter on the Chat button can now actually appear.** New
  messages were only fetched while the chat window was open, and an open window
  clears the counter, so the number the design promised could never be seen.
  A closed window now checks once per half minute (members only); open windows
  keep the 3-second rhythm.
- **Building a server report no longer holds up audio and PTT.** Reading and
  cleaning the 200 kB log, and pacing its two hundred datagrams onto the wire,
  ran inside the same loop that carries transmit audio: a report requested
  during somebody's transmission stalled it audibly. The work now runs on its
  own thread; at most one at a time, as before.
- **Sending a report can no longer silently drop the server's log.** With the
  server-log box ticked and the transfer still underway, the Send button now
  waits (saying why) instead of sending a report without the half that was asked
  for. A transfer that failed does not block sending: the report itself then
  records that the log was requested and did not arrive.
- **"0 of 0 parts" now says what it means.** Asking the server for its log twice
  within 20 seconds is refused server-side by design; the client used to show a
  transfer failure with zero everywhere. It now says the server answers once per
  20 seconds and to try again shortly.
- **The reply-quote marker is now the ">" of quoted e-mail** instead of an arrow
  glyph the standard UI font cannot draw on every machine.
- **Agreeing to the consent text always looped back to "read it again".** The window
  showed consent text version 2, but the agreement was sent carrying version 1 (the
  number lived in a place the sending thread could not see) so the service refused
  it, the window asked the reader to start over, and no amount of reading ever got
  anyone into the chat. The version now travels with the agreement itself. Found by
  the first person who tried to join.
- **An unrecognised radio ID was called an FTX-1.** A station with a single FT-991A
  was driven all session as an FTX-1 (no memory channels, no menu values, the IF
  frame parsed as gibberish) because the first `ID;` after opening a port came back
  garbled and the guess stuck. The port is drained after opening, the ID is asked up
  to three times, and an unrecognised code is no longer a model.
- **The two radio slots disagreed about what to assume** when no radio answered:
  slot 0 said FT-991A and slot 1 said FTX-1, so the same fault behaved differently
  depending on which slot a radio sat in. Both assume the 991A dialect now, which is
  what the documentation always said.
- **`sdr-remote-theme` and `sdr-remote-layout` were never published.** Both have been
  listed as workspace members since they were created and neither was ever copied to
  the public repository, so a public clone could not resolve the workspace and could
  not build at all. The coherence check now reads the member list from the staged
  manifest instead of a hand-kept list.
- **The Android app is no longer readable over a USB cable.** Every release so far
  was built in a mode that let anyone with a cable read the app's private storage,
  which holds the relay token, the saved password and the log file. That mode is
  off. The signing key is unchanged, so this installs over an existing app as an
  ordinary update and nothing needs reinstalling. One consequence: reading the log
  with `adb run-as` no longer works. The log still travels with a problem report,
  which was always the route that mattered for a phone that is not plugged into
  anything.

---

## [2.8.0] 2026-08-08 (Radio data ready the moment you connect · UI scale · arrangement memories · Android audio fixed)

> **Feature release.** The wire protocol stays **VERSION = 3** and there are **no new
> control ids**: what changed is the *value* on two existing ones, chosen so old and new
> peers keep working in both directions (see the Technical Reference). Stock Thetis
> v2.10.3.x remains sufficient; no Thetis-fork change is required. Desktop client, Windows
> server and Android client are all rebuilt.

### Fixed
- **Android: a Yaesu radio stayed silent.** Switching on *Yaesu active* mutes the Thetis
  audio, and the Android app did that by setting the **master volume** to zero, which since
  v2.7.0 also covers the Yaesu path, so the switch silenced the radio it had just switched
  on. The level meters kept moving throughout, because they are measured before the volume is
  applied, which made it look like a radio or squelch problem. Thetis is now silenced with
  the client-only RX volumes. **This affected the released v2.7.0 APK.**
- **Android: the memory list disappeared behind the EX menu.** Both travelled through one
  field, told apart by a prefix; now that the server pushes both on connect they arrived
  together and the second replaced the first. They have their own field now.
- **FTX-1: changing frequency on a memory channel snapped back a few seconds later.**
  The escape from memory to VFO sends `MA`, which only COPIES the channel into the VFO.
  The FT-991A leaves memory operation on that; the FTX-1 does not, so it kept working
  from the channel and put its own frequency back at its own pace while ThetisLink showed
  VFO. Leaving is a separate command there (`VM` with parameters, P1=0 MAIN P2=00 VFO).
  The **V/M button** shared this snap-back and is fixed with it, but see the entry
  below for the more serious fault it also had.
- **The V/M button overwrote a memory channel.** One click stored whatever the VFO
  happened to hold into the current memory channel, destroying what was there. It was
  wired to a bare `VM;`, which both CAT manuals give as a WRITE (*VFO-A to memory
  channel* on the FT-991A, *MAIN-side to memory channel* on the FTX-1) and not as the
  toggle its label suggests. There was no confirmation and nothing in the log, so a
  channel could be gone without anyone noticing. **This affected every release since
  v2.0.0.**
  The toggle now leaves memory with `MA` (plus `VM000;` on an FTX-1) and enters it with
  a plain recall, and writes nothing at all. The parameterised `VM P1 P2P2` on the same
  manual page is the mode switch; the bare form is the write.
- **FTX-1: after transmitting FM from a memory channel you were left in VFO on the
  wrong frequency.** The mode restore after PTT-off recalls the channel, and that recall
  used the three-digit `MC` form, which this radio rejects. Nothing showed it: the
  transmission itself had worked and the failure was one silent command at the end.
  Every other FTX-1 path already used the five-digit form.
- **Coming back to the memory channel you had just left did not work** on either radio:
  you had to select a different one first. Clicking a channel recalled it *and* opened the
  row editor, so the row turned into a form and the one row you most wanted to click again
  had nothing left to click. Colour now says where the radio is rather than which row was
  last touched: **green** the radio is on this channel, **amber** the channel you left when
  you tuned into VFO, click it to come back. The whole row is the target, not the channel
  number alone; double-click opens the editor, which also gained a **Close**: it had no
  way out at all before.
- **The memory row offered two controls that led nowhere.** Its unlabelled "x" read as a
  close button but removed the row, and could not do more than that: a memory channel
  cannot be erased over CAT on either radio. And the **offset column was a dropdown of ten
  fixed values** matching neither radio, which the server never read back when writing,
  so every choice made there went nowhere. Neither radio stores a shift *amount* per
  channel; the record holds the direction and the size is a per-band menu setting (991A
  80-83, FTX-1 EX 010316-010319). The column is display-only now, derived from transmit
  minus receive frequency.
- **ThetisLink kept transmitting after the radio had stopped.** Set a TX time-out timer
  on the radio, hold PTT past it, and the radio drops back to receive while ThetisLink
  goes on showing TX and sending transmit audio, because nothing ever told it what the
  radio was doing. Two independent releases now cover it. The **FTX-1 reports its real
  transmit state** (`RI` P4, already in the 200 ms poll, so no extra CAT traffic), which
  catches any cause at all: the timer, a fault, or a hand on the set's own PTT. It waits
  for four consecutive answers so a single garbled frame can never cut a live
  transmission. And **both radios expose their TX time-out timer in the EX menu** (991A
  036, FTX-1 030112), read once when the radio connects, so ThetisLink stops 1.5 s before
  the radio does, so you hear a clean end rather than a cut. The FT-991A has no
  reliable transmit readback of its own, so the timer is its only net. Nothing was added
  to the PTT-on path; keying is as fast as it was.
- **The PTT latch stayed held after the radio let go.** The button went grey, because it
  follows the reported state, but the latch behind it did not: the next click only
  released a PTT that had already stopped, so it took a *second* click to key again. It
  now lets go on a confirmed transmitting -> not-transmitting edge, for both radios.
- **The EX menu dropdown silently dropped choices it could not parse.** The FT-991A TX
  time-out timer offered nothing but "OFF" and so could not be set from ThetisLink at
  all: its encoding is `00:OFF 01-30 min`, and the parser kept only the parts containing
  a colon, binning the range and 30 of the 31 settings with it. The same split cut any
  label at its first space, so `6:SKY BLUE` was offered as "SKY": a colour the radio
  does not have. Six menus were affected: TX TOT (36) and WIRES DG-ID (153) lost a whole
  range; DISPLAY COLOR (6), CW FREQ DISPLAY (59), SPECTRUM COLOR (117) and WATERFALL
  COLOR (118) had truncated labels.
- **FTX-1: the tones in the list were replaced by 100.0 Hz on every connect.** The
  server reads the tones from the radio when it connects and merges them into the list.
  This radio cannot store a tone in a memory channel and reports 100.0 Hz for one that
  has none, which is exactly what the CAT memory-write command (`MW`) leaves behind on
  every channel it writes. So each connect replaced the real tones with the damage, in
  the very copy ThetisLink uses to put the tone back on the radio each time it lands on
  a channel (see the FTX-1 tone entry below). For the FTX-1 the list is the truth now: a read fills an empty
  tone (one set on the radio's own front panel does work) but never overwrites a value
  already there. The FT-991A stores tones properly and is unchanged: for it a read is
  the truth.
- **A client that dropped without warning and came straight back got nothing.** State
  is pushed once per subscriber and then only on change, with the recipient lists pruned
  against the connected clients. That works when a client leaves cleanly, because it is
  gone from that list, but a client that drops silently (a crash, a network blip, a
  kill) and returns on the same address inside the 15-second session timeout never left,
  so it stayed marked as already-served. A freshly started client then sat with an empty
  memory table and EX menu until the slow safety net came round, up to a minute later.
  Joining is now counted, so anyone arriving is served regardless of what the address
  list says.
- **FTX-1: the tones now work in practice, and writing memories asks first.** This radio
  cannot *store* a tone in a memory channel over CAT, and that is documented rather than
  merely observed: `MW` carries a field for the tone **mode** but none for the tone
  **number** (P9 is `00: (Fixed)`), and `MW` is set-only so there is nothing to read back.
  Writing a memory therefore also resets that channel's tone to 100.0 Hz **in the radio**,
  which is what was behind "the repeater stopped opening after a write". ThetisLink now
  keeps the tones in its own list and re-applies the right one every time the radio lands
  on a channel, so transmitting through ThetisLink works normally. The limit is stated
  plainly rather than glossed over: **this holds only while ThetisLink is connected**; the
  radio on its own will transmit 100.0 Hz on channels that were written. Because a write
  costs those tones, **FTX-1 memory writing is off by default** and refused until the
  condition is accepted in the server settings (Yaesu tab). Reading is never gated, and the
  FT-991A (which stores tones properly) is unaffected.
- **Android: the MIC meter stayed at -80 dB while transmitting.** The Yaesu TX level is
  measured in the shared engine but was never carried across to Android, and the Yaesu panel
  showed the Thetis capture level instead, which reads silence while a Yaesu is keyed. Audio
  went out and stations heard it; only the meter was blind. **This affected the released v2.7.0
  APK.**
- **Android: the Volume slider quietly attenuated the Yaesu.** That slider is the Thetis level
  in practice, since the Yaesu panel has its own, but it drove the master, which covers every
  path. A setting that is right for Thetis then left a Yaesu barely audible while its own
  slider read full open. The two levels are stored separately now and the slider reloads when
  you switch, so it shows the level it is actually controlling.
- **Android: FTX-1 EX settings showed a bare number.** The name lookup read the FTX-1's
  six-digit address as an FT-991A menu number and always missed. A table of 440 labels was
  added, generated from the chart the desktop already uses.
- **The tones no longer disappear from the memory list.** They are not part of the bulk read,
  so every fresh read produced a list with empty tone columns and replaced the good one:
  pressing *Read radio* lost them just as effectively. A read now carries over the tones
  already known, but only for channels whose frequency is unchanged.
- **FT-991A: the memory read no longer comes up one channel short.** The CTCSS pre-read's
  answer could land in the first memory query, after which every channel received the
  previous channel's answer and the last was never collected: a list one channel short with
  silently shifted data.
- **The master volume no longer snaps back to 100 %** (desktop), and a saved window layout is
  restored correctly on a display that is not at 100 % scale.

### Added
- **The radio's data is there the moment you connect.** Memory channels, tones and EX
  settings are read **once when the radio connects** and kept by the server; every client is
  then served from that copy instead of making the radio walk its channels again. That walk
  took about a second on the FT-991A and several on the FTX-1 (405 EX values), during which
  no other CAT command could get through. *Consequence:* a channel or setting changed **on
  the radio itself** is noticed after pressing **Read radio**, which always fetches fresh.
- **UI scale, 50 %–150 %, in both the client and the server GUI.** It scales the contents of
  the windows, not their position, so a saved layout survives a change of scale. `Ctrl +` /
  `Ctrl -` do the same and are remembered.
- **Arrangement memories.** Five slots that hold a whole layout: *Store* records where every
  open window is, *Recall* puts them all back and reopens a window that was closed. Real
  positions are stored rather than the grid, so a layout fine-tuned by hand comes back as you
  left it. A recall made before a radio is connected completes itself when that radio
  appears. The painted matrix now survives a restart as well, and the grid goes up to 18×18.
- Both memory lists **start empty** instead of loading a saved file, so what is on screen
  demonstrably came from the radio. *Load file* still loads a saved list on request.

### Changed
- **One push mechanism for every kind of state.** State that used to be re-sent whenever the
  *number* of clients changed is now tracked per client, so a client arriving while another
  leaves can no longer be missed. Everything gains a slow full resend as a safety net,
  because a push is not guaranteed to arrive: the small state every 10 s, the larger blocks
  every 60 s. Recorded in full in the project's internal design note.
- The window arranger is **one implementation shared by the client and the server GUI**
  instead of two copies that had drifted apart; the server GUI gains the UI scale, the 18×18
  grid and the arrangement memories it lacked.

## [2.7.0] 2026-08-07 (VRX audio reliability · Yaesu CTCSS/DCS from the client · rebuilt audio-level meters · shared full-band spectrum row)

> **Feature release.** The wire protocol stays **VERSION = 3**: everything added here is
> **additive** (three new control ids), so a v2.7.0 client keeps working with a v2.6.x server
> and vice versa: the new options simply stay inactive on an older peer. Stock Thetis
> v2.10.3.x remains sufficient; no Thetis-fork change is required. Desktop client, Windows
> server and Android client are all rebuilt.

### Added
- **CTCSS and DCS can be set from the client.** A memory channel's tone can now be read from
  the radio and written back to it, for the FT-991A. *Read tones* walks the memory channels that
  actually have a tone mode and fills the list; a scan is paused for the walk and resumed
  afterwards, and the radio returns to the channel it was on. DCS codes work the same way as
  CTCSS tones (all 104 codes).
  **FTX-1 limitation:** that radio exposes no safe CAT route for storing a tone: the write path
  is deliberately disabled there rather than left to corrupt a memory channel. Reading works.
- **Optional full-band spectrum row, shared by RX and VRX.** A checkbox in the *Server* tab
  ("Full-band spectrum row per (V)RX chain") controls the extra full-DDC row that sits underneath
  the zoomed view. It is what keeps a waterfall's history filled after tuning or zooming. One row
  per receiver chain now serves both the RX window and the VRX riding that same DDC, instead of
  only the RX window, so a VRX waterfall no longer shows gaps after retuning, and the case where
  the row was missing entirely (VRX on, RX spectrum off) is covered. Switching it off roughly
  halves the spectrum bandwidth per chain; every waterfall then follows its own view.
- **Thetis can be started automatically when the client launches** (desktop and Android). If
  Thetis is not running yet, the server starts it on request rather than leaving the client on a
  connect error.
- **Several ThetisLink clients on one PC.** Named profiles keep settings, window positions and
  audio devices apart; a bare profile name is accepted as well as `--profile`. A single-instance
  guard stops a second client from silently fighting the first over the connection, audio and
  spectrum: it now reports "already running" and exits.
- **The client log carries timestamps.** Anyone who sends a log in for support notices it at once,
  and it makes a client log comparable with the server log line by line.
- **The Amplitec power-limit table now lives on the server**, editable in the Amplitec window
  under port B: configuration belongs with the hardware. The client shows it read-only.

### Changed
- **The audio-level bars measure the link, not the volume slider.** They are taken *before* the
  volume is applied, so a channel that is simply turned down no longer reads as a dead stream.
  Every bar also falls back to zero within about half a second once its stream stops, instead of
  freezing on its last value, which is what makes the bar usable for spotting a stream that is
  not arriving at all.
- **The Yaesu receive path is calibrated per radio model.** The two USB CODECs deliver line
  levels about 14 dB apart; both the meter and the playback gain now use the same per-model
  constant. **After the upgrade the FT-991A sounds about 16 dB quieter: set its volume higher than
  you are used to.** It used to run that much hot, which was audible at the very bottom of the
  volume slider where every other channel had already gone quiet.
- **The channel controls say what they do.** Each channel is a block with the channel name as a
  heading and two buttons under it, *audio* and *venster* (window): previously the channel name
  itself was the audio switch, above two different words ("spec", "win") for the same window
  toggle. The audio switch also appears inside every channel window, so a channel can be muted
  from either place.
- **The "VRX" button next to *Arrange* is gone.** It toggled both VRX windows at once from a
  third place; every channel now has its own *venster* button in its own block, so the shortcut
  was a second way to do the same thing, and the one that said least about what it would do.
- **The master volume is really a master.** It applies to every playback channel (RX1, RX2, both
  VRX channels and both Yaesu slots) instead of RX only, and it no longer changes identity into
  the VFO A volume depending on which windows are open. RX1 gained its own `VFO A:` slider in the
  Radio tab for that (not to be confused with `RX1 Vol:` on the Thetis tab, which drives Thetis's
  own volume). With a single audio channel the slider is simply labelled *Volume*.
  **On upgrade:** the master used to affect RX only. If it was not at maximum, VRX and Yaesu audio
  is now quieter than you are used to: on the FT-991A that lands on top of the recalibration
  above, so check that channel first.
- **VRX tuning follows the configured step.** The band edge is derived from hardware widths and
  therefore lands on an arbitrary frequency; stepping into it now stops on the last point that is
  still on the step grid, instead of parking the readout on a stray remainder. The scroll step is
  a fixed 1 kHz like RX, where it used to shrink with the zoom factor.
- **The connect error names Thetis**, not "the radio": with a Yaesu attached, "radio not
  connected" pointed at the wrong thing.
- **The server GUI is translated** (English / Nederlands / Deutsch / Français). A handful of
  status and error strings are still Dutch.

### Fixed
- **VRX audio now starts reliably and stays clean after retuning.** Three independent causes sat
  under one symptom: a stale DDC centre could keep a channel permanently distorted after a missed
  push (the centre is re-read periodically now); the relay's duplicate filter ignored the channel
  id, so VRX1 and VRX2 ate each other's frames; and a channel that was switched off and on again
  restarted its sequence, which the same filter read as already-delivered; the wait before audio
  appeared was exactly as long as the previous listening session.
- **A VRX stays inside the DDC band, and the spectrum shows the edge honestly.** Tuning stops
  where the audio stops, and the spectrum draws the requested window with empty bins outside the
  DDC instead of silently rescaling, so the display no longer suggests signal beyond what can be
  heard.
- **Silence is no longer mistaken for a broken UDP path**, and a resumed audio stream plays
  immediately instead of waiting out its old sequence.
- **Yaesu memory handling.** The client shows what the radio actually reports instead of
  inventing fields; irrelevant fields for the current mode are shown as dashes; clicking a memory
  recalls it on the radio whose list was clicked (the FTX-1 needs a different recall form);
  writing while a scan is running now works; and an FTX-1 channel is no longer re-stored after
  setting its tone, which used to overwrite the channel with the current VFO.
- **A MIDI wheel no longer runs a Yaesu away.** Every tick used to become its own CAT write over
  the serial link, with a round trip each; turning faster than the radio could keep up filled a
  queue that went on stepping for minutes after the knob had stopped, and blocked other CAT
  traffic while it drained. Only the last frequency of each pass is sent now, the same
  coalescing the Thetis VFO already had. Requires the new client: the coalescing sits there, so a
  v2.6.x client against a v2.7.0 server keeps the old behaviour.
- **A VRX runtime is created at the rate its filter calls for**, instead of being built narrowband
  and immediately torn down again on the first frame.
- **Windows and layout.** Yaesu pop-outs reopen at their saved position after a reconnect and are
  gated on radio presence rather than on the audio flag; the RX1 inline/pop-out choice and the
  Yaesu chip toggles survive a restart; split geometry returns correctly after a join.
- **No more empty RX1 spectrum window in a Yaesu-only setup.** The window is gated on Thetis
  being configured, so a setup without it no longer opens a window with nothing in it.
- **The VRX window choice survives a restart.** It is derived from the high-resolution-spectrum
  setting instead of starting closed every time.
- **RX2 spectrum peak-hold decays at the same rate as RX1** (shared constant).

### Internal
- The refactor track continued: the per-channel spectrum model now carries RX1 and RX2 as well as
  the VRX channels, with one shared auto-reference derivation for all four; the Yaesu memory blob
  has a single owner; the server's control dispatch has no catch-all left, so the compiler forces
  every control to be handled; the Yaesu server code and the server GUI were split out of their
  god-files; and every pop-out goes through one shared lifecycle helper.
- A hardware-free audio harness pins six measurement properties (levels before volume, VRX
  parity, per-model Yaesu meter *and* playback calibration, TX peak after gain, and every channel
  falling back to zero when its stream stops), so a future unification cannot silently undo an
  operator-measured correction.
- The design rule for where a control belongs is written down: the core is a task (RX1 receiving
  and transmitting) not a device class.

---

## [2.6.0] 2026-07-31 (Window-arranger matrix (client + server) · multilingual server GUI · analog s-meter rework · Yaesu memory & standby fixes)

> **Feature release.** All changes are **client- or server-local** (UI, layout and CAT-timing
> logic): there is **no wire-protocol change**. The protocol stays **VERSION = 3** and is fully
> backward-compatible with v2.5.x, so a v2.6.0 client and an older server (or vice versa) keep
> working. Stock Thetis v2.10.3.x is sufficient (no Thetis-fork change required). The desktop
> client, the Windows server and the Android client are all rebuilt; the Android change is the
> peak-hold tick on the audio-level bars: no protocol impact.

### Added
- **"Arrange windows" is now a matrix placer (up to 12×12).** The *Schik* panel was rebuilt: pick a
  grid size with a drag-picker, select a window and **paint it onto the cells**; a single window may
  span several adjacent cells and is stretched over that block. **Drag from the first to the last
  cell to fill a whole rectangle in one gesture** (with a live preview). The main window can now be
  arranged too, and the palette lists every server-available window (a window that is off is opened
  automatically when you apply). Per monitor its own grid.
- **The window-arranger is now also in the server GUI.** A *Schik* button (Running mode) arranges the
  server's own device windows (main window plus tuner, Amplitec, SPE, RF2K-S, UltraBeam and rotor)
  over a grid (up to 12×12), with the same rectangle-drag selection and multi-monitor support. The
  palette only lists backends that are actually running.
- **The server GUI is now multilingual (English / Nederlands / Deutsch / Français).** A language
  picker in *Settings* switches the interface live and remembers the choice. The whole Settings
  screen and the device pop-outs (tuner, Amplitec, SPE, UltraBeam, rotor, macro editor) are
  translated; product names, ham abbreviations and units stay as-is. Default is Dutch. *(The desktop
  and Android clients were already multilingual since v2.5.0.)*

### Changed
- **Analog s-meter reworked for a constant, more readable shape.** The meter now keeps a **fixed
  width/height ratio** regardless of window size (it scales uniformly instead of distorting), uses
  only the arc zone (the empty bottom is dropped), sits tightly around the scale so **"1" and "+60"
  are just fully visible**, and grows larger for RX/VRX when there is room: filling the full row
  height instead of staying under-sized.
- **Peak-hold on the audio-level bars.** Each audio-level bar (and the Android meters) now shows a
  brief max-hold tick (~1.5 s) and the dB read-out follows the held peak.
- **EQ on/off is shown next to the Equalizer chevron** (FT-991A + FTX-1), so the equaliser state is
  visible without expanding the section: matching the Android layout.

### Fixed
- **Turning the FT-991A on from the client is no longer delayed ~30–40 s.** When the radio was in
  standby, the memory auto-read on connect ground through all 117 channels (each timing out) and
  blocked the CAT thread, so a *power-on* click only took effect after the read finished. The read
  now aborts within ~1 s once the radio is detected as not responding, so power-on is processed
  immediately; a non-responding read no longer clears the shown memory list either.
- **FT-991A memory is read reliably and no longer shows a stale count.** The memory auto-read fires on
  radio detection (independent of the audio-enable), so with audio off it shows the radio (23) rather
  than the loaded file (24).
- **FTX-1 memory reads reliably and auto-loads on USB detection**, matching the 991A.
- **Collapsible sections remember their state across restart.** The RX-bandwidth, Amplitec power-cap
  and FTX-1 memory/settings chevrons now persist open/closed, so startup matches how you left it.
- **RX1 "Auto ref" now sticks.** A config save during a TX-spectrum override no longer writes the
  temporary TX default, so the auto-reference toggle keeps the setting you chose.

## [2.5.0] 2026-07-30 (Independent channels · VRX windows + window-arranger · per-channel s-meter · Yaesu power & per-band TX power · Yaesu mode-gating + memory→VFO · multilingual (EN/NL/DE/FR) · Android parity)

> **Feature release.** Several **additive, backward-compatible** wire fields were added
> (`tx_power_max`, `Rx1Enable`, `YaesuStateEnable`, `YaesuPowerOnOff`, and a `SINGLE_RECEIVER`
> state flag):
> old clients ignore them and the new client falls back gracefully against an old server, so
> there is no protocol break. The wire protocol stays **VERSION = 3** and is
> backward-compatible with v2.4.x. The later additions in this release (multilingual UI,
> Yaesu control gating, memory→VFO escape, and reading the 991A clarifier offset back) are
> client- or server-local or reuse existing fields, so they add **no further wire change**.
> The server-side features below need the 2.5.0 **server**; the
> desktop and Android clients are both updated. Stock Thetis v2.10.3.x is sufficient (no
> Thetis-fork change required for these features).
>
> **Relay packaging.** The relay ships as a **source + Docker-Compose bundle**
> (`thetislink-relay-source.tar.gz`, a checksummed release asset in `SHA256SUMS.txt`):
> **not** a prebuilt binary or container image. Self-host it with
> `docker compose up -d --build`. It is only needed for internet remote access behind
> CGNAT / without a port-forward; a direct (LAN or port-forward) connection does not use it.

### Added
- **Every channel now has its own independent audio and spectrum switches.** RX1, RX2, VRX1 and
  VRX2 each get a separate audio-tick and spectrum-toggle, so you can run any combination: for
  example only a VRX spectrum with no RX audio, to save bandwidth. A VRX is now a fully standalone
  channel with its **own spectrum and s-meter**, no longer tied to whether its parent RX is on.
- **VRX1 and VRX2 are separate, independently-placeable windows** (previously one combined window).
- **"Arrange windows" drag-grid.** A new *Schik* button opens a panel where you drag the open
  spectrum/Yaesu windows into rows and snap them onto the screen in one click (side-by-side,
  stacked, 2×2, 2-plus-1, …). Layouts are **per monitor**: pick a screen, arrange its windows,
  apply everything at once.
- **Per-channel s-meter style.** Click any s-meter to switch it between the analog arc and the bar;
  the choice is remembered per channel (RX1/RX2/VRX1/VRX2/Yaesu 1/Yaesu 2). The separate
  "S: Analog/Bar" button is gone.
- **Yaesu radios on the main screen.** Each connected Yaesu shows a compact chip (audio on/off +
  open-window button) at the top, so you no longer have to go to Devices to enable it.
- **Yaesu audio can be muted while the control window stays live.** The audio subscription and the
  radio-state subscription are now separate server-side, so muting a Yaesu keeps its frequency,
  s-meter and CAT updating in the open window (and stops the audio bandwidth).
- **Yaesu power control.** The FT-991A gets a clickable **Power / Standby** button (CAT `PS`:
  standby keeps the USB/CAT alive so the radio can be woken remotely). The FTX-1 shows the power
  state as a label only, because it powers off completely (USB drops, so it cannot be woken
  remotely).
- **Yaesu TX-power slider now matches the radio's real per-band maximum.** The server reads the
  FT-991A's max-power menus (EX137–140) and the slider runs 5 W…max for the current band (e.g. 50 W
  on 2 m/70 cm, your EX value on HF). The FTX-1 follows the same per-band limits per head.
- **"Single receiver" server setting.** For radios with only one receiver you can switch RX2 off in
  the server; clients then hide RX2 and VRX2 everywhere.
- **Consistent "Yaesu N: type" naming** (e.g. *Yaesu 1: 991A*) across the whole UI: main screen,
  device panels, window titles, and the server-status tab.
- **SWR alarm.** A red **HIGH SWR** indicator plus an audible warning tone when the radio reports a
  high SWR during transmit: on both the desktop and Android.
- **The server settings window now follows the same light/dark theme** as the client.
- **Android:** when no Thetis is configured, the Radio tab shows the Yaesu view directly (with the
  "Yaesu active" toggle re-labelled as the audio on/off), and the FT-991A gets the same
  Power/Standby button as the desktop. The Yaesu **EQ sliders are now half-height** (more compact
  panel), and you can **recall a memory channel by tapping it** in the list. The EQ sliders and the
  memory-channel list are **collapsible behind a chevron** (so you don't nudge them while scrolling),
  and the app now **exits cleanly** when swiped away.
- **The apps are now multilingual.** The interface is **English by default**, with **Dutch, German
  and French** translations. The Android app follows your phone's language automatically (falling
  back to English if it is set to another language); the desktop client has a **language picker** in
  the server tab. Ham-radio terminology, mode names and product names are deliberately left
  untranslated.
- **Changing frequency on a Yaesu in memory mode now slides it to VFO.** When you tune an FT-991A
  or FTX-1 that is sitting on a memory channel, the radio copies that channel to VFO-A, keeps its
  mode, and follows your new frequency, so you spin off a memory channel seamlessly instead of the
  tune being ignored.

### Changed
- **The server-status tab is now dynamic:** it shows only the audio levels, streams, recording
  options and data-usage of the components that are actually active, instead of a fixed list.
- **The channel chips moved to their own row** (RX1 aligned under the VFO-A volume) so the main
  window can be made narrower.
- **Yaesu controls now grey out when they don't apply to the current band or mode.** Verified
  against the FT-991A operating manual: IPO/ATT/ATU are HF–50 MHz only, BK-IN/APF are CW-only,
  Contour is greyed in CW, and so on, so you can see at a glance what the radio will accept. The
  FT-991A's **CW/CW-R modes are now labelled CW-L/CW-U** to match the sideband.

### Fixed
- A series of coupling bugs where a channel's **spectrum secretly depended on its audio** being on:
  a VRX spectrum showing empty without VRX audio, the loss metric jumping to 100 % on a VRX-only
  setup (which then dropped the spectrum), RX2 audio disappearing when RX1 audio was turned off,
  the RX2 spectrum centring on the wrong frequency without RX2 audio, and RX2 audio volume being
  muted by the pop-out. Spectrum-without-audio now works correctly for every channel.
- **Pop-out window positions now restore reliably** after snapping, closing and reopening
  (RX1/RX2/VRX/Yaesu windows): previously some close paths lost the saved position.
- **The Yaesu TX-power slider no longer bounces** after you release it (it now waits for the radio
  to confirm your value before following the read-back).
- Stale **HIGH SWR** is cleared when a radio disconnects.
- **The client now follows the CLAR (clarifier) knob on the FT-991A itself.** The 991A does not
  report its clarifier offset directly, so it is now read from the IF status: turning the physical
  CLAR knob (including in memory mode) is reflected in the client's RIT/XIT display.
- **A transient network reset no longer stops the server.** `recv_from` errors such as
  ConnectionReset/Aborted (common on Windows when a client drops) are handled instead of being
  fatal.
- **Audio error-recovery now rebuilds the resampler**, fixing a case where audio could stay broken
  after a device glitch until a restart.



## [2.4.4] 2026-07-17 (WebSDR per radio · Yaesu Mem+/Mem- empty-skip · spacebar-PTT in Yaesu windows · no phantom Thetis-PTT)

> **Patch release.** No wire-protocol change (`VERSION` stays 3, fully interoperable with
> v2.4.x). Stock Thetis v2.10.3.15 is sufficient: no Thetis-fork change. Desktop updated;
> Android functionally unchanged, APK rebuilt at 2.4.4.

### Added
- **The WebSDR selection is now remembered per radio.** Thetis, the FT-991A and the FTX-1 each
  keep their own WebSDR URL (and highlighted favourite), so choosing a WebSDR for one radio no
  longer changes it for the others. The favourites list stays a shared pool, and the single
  embedded window shows the WebSDR of whichever radio you open it for. Existing configs migrate:
  the old single URL applies to all three at first, then they can be set apart.

### Fixed
- **Yaesu Mem+ / Mem- now skips empty memory channels.** Previously it stepped the channel
  number by ±1 and got stuck on a gap (the FT-991A rejects a recall of an empty channel). It now
  jumps to the next/previous **filled** channel (using the list from the last memory read, with
  wrap-around), so one click always moves one populated channel: on the FT-991A and the FTX-1.
- **The spacebar now keys the Yaesu radio when its pop-out window has focus.** The radio-1/radio-2
  windows are separate viewports with their own keyboard input, so the main-window spacebar-PTT
  handler never saw them. Spacebar in a radio window now keys that radio (combined with the mouse
  PTT, respecting the TX-in-use lock and PTT spike-protection).
- **The main-window PTT button no longer lights up when no Thetis is configured.** With no Thetis
  present the Thetis PTT keys nothing, so the button now stays grey/disabled and the
  spacebar/mouse/MIDI can no longer turn it red.

### Changed
- **Deleting a memory row now shows a short popup** instead of a permanent line above the table,
  making clear the row is removed from the local list only. A memory channel cannot be erased
  from the radio over CAT: that is only possible on the radio's own front panel (hold
  F(M-LIST), select the channel, tap ERASE).

## [2.4.3] 2026-07-17 (Relay connection clarity · client colour-coding · slider mouse-wheel)

> **Patch release.** No wire-protocol change (`VERSION` stays 3, fully interoperable with
> v2.4.x). Stock Thetis v2.10.3.15 is sufficient: no Thetis-fork change. Desktop and Android
> both updated; the APK is rebuilt at 2.4.3.

### Changed
- **When connected through the relay, the connection area no longer shows the direct server
  IP** (which is not the actual route: the relay decides the destination via station/token,
  so the IP was misleading). It now shows **"Via relay: &lt;station&gt;"** plus the live relay
  status on desktop, and the relay destination on Android. Direct connections are unchanged.
- **The server's client list colour-codes each client by connection type**: direct clients in
  ThetisLink blue, relayed clients in cyan (with a "(relay)" tag and a small legend). The amber
  authenticating/stale cue still takes precedence.

### Added
- **Mouse-wheel scroll on every desktop slider.** Hovering a slider and scrolling now nudges it
  by one step per notch (volumes/gains/squelch/RIT-XIT/CW/drive/monitor, diversity gain/phase,
  the VRX and RX1/RX2 spectrum ref/range/zoom/pan/waterfall controls, and all Yaesu 1 & 2
  controls). Disabled read-out sliders do not scroll.
- **A restart notice when toggling the relay on _or_ off** (previously only shown when turning
  it on), on the desktop and the Android settings page, so it is clear the change takes effect after
  a restart.

### Notes
- The documentation now states explicitly that **the server supports both connection methods at
  the same time**: with a relay configured, each client independently chooses direct or relay,
  so one server can serve a mix of direct and relayed clients concurrently. The installation
  overview now shows both methods with their own diagram.

## [2.4.2] 2026-07-16 (Recorded-audio playback to the radio: clean modulation · Thetis TX-EQ bypass · play-volume)

> **Patch release.** One additive wire-protocol addition only (a new client→server control
> `ThetisTxeq = 0x90`); `VERSION` stays 3, so a direct connection stays fully interoperable
> with v2.4.0 / v2.4.1 (an older peer simply ignores the new control). Stock Thetis v2.10.3.15
> is sufficient: no Thetis-fork change. Android is functionally unchanged; the APK is rebuilt
> at 2.4.2.

### Fixed
- **Recorded audio transmitted through the radio was overmodulated / distorted.** Playback to
  the transmitter (TX inject) ran through the live-microphone processing chain (5-band EQ,
  compressor, AGC and the 4× mic-gain boost) so an already line-level recording clipped.
  Playback now bypasses the mic chain entirely for Thetis and both Yaesu radios: the recording
  goes out clean at line level (only the play-volume scaling is applied). Live-microphone
  transmit is unchanged.
- **Playback to the 2nd Yaesu (FTX-1 / radio 2) did not come through.** The WAV-TX inject path
  was missing the radio-2 PTT case, so a recording only reached the main radio and the first
  Yaesu.
- **RX audio was muted on all receivers during transmit.** Pressing PTT on one receiver
  silenced the audio of every other receiver in that client. RX audio now stays audible during
  TX; the internal-speaker mute (to suppress the PTT plop) applies only when PTT
  spike-protection is enabled.
- **State was not reset after a playback ended or on disconnect.** The live microphone could
  stay mic-chain-bypassed after a recording finished, and Thetis TX-EQ could be left off after
  a manual disconnect or app shutdown mid-playback. Both are now reset / restored on teardown.

### Added
- **Thetis TX-EQ is bypassed automatically while a recording is played to the main radio,** and
  restored afterwards: mirroring Thetis's own record/playback behaviour, so the transmit
  profile's EQ does not colour the recording. The server reads the operator's actual TX-EQ
  setting first and restores that exact state (falls back to on if it cannot read it).
- **Play-volume slider** next to Play/Stop (0–2×) to trim the level of a recording sent to the
  transmitter.
- **Transmit level meter during playback**: the audio bar shows the level of the audio
  actually being transmitted while a recording plays, instead of the (muted) microphone.

### Notes
- Recordings at a sample rate other than 8 kHz or 16 kHz (only possible with an externally
  imported WAV: ThetisLink records only 8/16 kHz) are now refused with a clear log message
  instead of being played back at the wrong speed.

## [2.4.1] 2026-07-16 (Rotor link screen · Settings visibility · recorded-audio TX playback rate · FT-991A memory 100+)

> **Patch release.** Bug fixes only, no protocol or feature changes. Fully interoperable
> with v2.4.0; wire protocol `VERSION` stays 3. Stock Thetis v2.10.3.15 is sufficient.

### Fixed
- **Rotor (MCP2221A) could not be linked from a clean config.** The MCP2221A section had no
  "link an existing board" step for the rotor (tuners already had one) so an
  already-programmed `rot_` board could not be attached to the rotor slot from a fresh
  `thetislink-server.conf`; it stayed amber even though the scan detected the board. A link
  row (MCP-serial dropdown) now writes the rotor entry and selects the MCP2221A rotor backend
  in one action; "Add board → Rotor" also sets the backend.
- **Settings button disappeared after an MCP2221A scan.** The status/scan list could push the
  bottom Settings button out of view (the panel itself does not scroll), forcing an Exit +
  restart. The bottom controls now reserve the correct height, so Exit and Settings stay
  visible regardless of the list length.
- **Recorded audio played back too slowly / stuttering through the radio.** Playback to the
  transmitter (TX inject) ignored the recording's sample rate: a 16 kHz recording played at
  half speed on the main radio, and any recording played 3–6× too slow through a Yaesu.
  The TX-inject path is now sample-rate-aware (speaker playback was already correct).
  Recording itself was already correct for every channel (RX1/RX2/Yaesu 1-2/VRX1-2).
- **FT-991A memory channels 100–117 were not read.** The memory read stopped at channel 099,
  so the FT-991A PMS channels (100–117, i.e. P-1L…P-9U) never appeared in the memory editor:
  a channel stored at 100+ went missing. The read now covers the full CAT range 001–117 (the
  write side already accepted it). The FTX-1 is unaffected: its regular memory is 001–099 and
  its PMS uses a different (`P-01L`) addressing, so that path stays at 099.

## [2.4.0] 2026-07-15 (Relay v2 UDP audio + auto TCP fallback · Yaesu SSB-over-USB & TX processing · full Android Yaesu parity · expanded monitoring · desktop themes)

> **A broad release.** Beyond the relay, this version brings remote **SSB transmit over
> the Yaesu USB audio**, client-side **TX compressor/AGC** and **clarifier** for the Yaesu,
> a large **Android Yaesu parity** push (dual-radio, full DSP panel, touch tuning, internal
> ATU), **mobile data-saving**, and a much **expanded connection monitor**.
>
> **Compatibility.** The TL wire-protocol `VERSION` stays 3 (additive), so a direct
> (LAN / port-forward) connection is fully backwards-compatible. The **relay** path is a
> coordinated upgrade: the relay, server and client (and Android) should all run 2.4.0
> together; a mixed setup keeps working but stays on the reliable wss/TCP audio path.
> Stock Thetis v2.10.3.15 is sufficient; no Thetis-fork change.

### Relay v2: low-latency audio through the VPS relay
- **Audio + PTT over UDP.** Relayed audio now travels over bare UDP (no retransmit /
  head-of-line blocking) instead of wss/TCP, matching the direct-connection latency feel.
  Control and spectrum stay on the encrypted wss channel.
- **Automatic UDP↔wss fallback (make-before-break).** When a network blocks or degrades
  UDP, the audio auto-falls-back to the reliable wss/TCP path within ~2 s and returns to
  UDP once it recovers (with hysteresis so it never flaps). During transmit the audio is
  sent over both paths, so PTT is never lost. A small **transport indicator** ("UDP" /
  "TCP fallback") shows which path is active: on desktop and Android. There can be a
  brief (~0.5–1.5 s) gap only on a sudden total UDP loss; gradual degradation is seamless.
- **UDP capability-token rotation.** The per-session UDP token has a bounded TTL and is
  rotated over wss before it expires, so an active session never drops and no token
  outlives its lifetime. A choice of UDP (low latency) vs wss (encrypted) audio is exposed
  as a setting on desktop, server and Android.
- **Admin dashboard (web).** Manage stations and devices (block / rename), see per-device
  and per-station monthly usage, set data/device/client quotas, and download a one-click
  consistent **database backup**. Argon2id login, CSRF protection, per-IP login rate-limit;
  the API is internal-only behind the TLS reverse proxy.

### Yaesu: SSB transmit over the USB audio
- **SSB over the USB CODEC.** The Yaesu radios now transmit **SSB** using the streamed USB
  microphone audio, not just FM/DATA. On the **FT-991A** this switches SSB MIC SELECT=REAR
  + PORT SELECT=USB per PTT (restored on release); the **FTX-1** uses its own internal
  automatic modulation source, which ThetisLink leaves untouched. Previously SSB TX
  required the local hand mic.
- **FM auto-DATA unchanged; SSB does not use DATA.** The automatic FM → DATA-FM switch (for
  USB-mic FM TX) is unchanged. SSB stays in the normal SSB mode with the REAR/USB routing
  above: the earlier SSB → DATA-LSB/USB approach was reverted (carrier offset + narrow
  data filters are unsuitable for speech).
- **Hybrid per-PTT routing + Exit.** SSB USB-routing is applied per-PTT by default and
  restored between overs (presence-based restore in opt-out mode); an explicit **Exit**
  button returns the radio to its fixed MIC/DATA baseline. The TX-audio output is retried
  until the USB CODEC device is free.

### Yaesu: TX audio processing & clarifier
- **Client-side compressor + AGC, per radio.** A transmit compressor and an AGC toggle run
  in the client audio engine for the Yaesu TX branch (desktop and Android), independently
  per radio, alongside the existing per-radio TX EQ. Includes FTX-1 TX-mute and
  volume-restore fixes and a clean **AGC cycle** (FAST → MID → SLOW → AUTO).
- **Clarifier (RIT/XIT).** Clarifier control for both radios: RIT/XIT enable, offset
  steps and clear.

### Android: Yaesu parity
- **Dual-radio on Android.** A radio 1 / radio 2 selector brings the second Yaesu to the
  Android client, with per-radio PTT/volume routing.
- **Full DSP panel.** Collapsible DSP controls (ATT/AGC/NB/NR/IPO/Contour/APF/Notch/Proc/
  AMC) with adjustable sliders.
- **Touch frequency tuning.** A large tappable digit tuner plus a stepper for direct
  on-screen tuning of the Yaesu.
- **Internal ATU** (Tune + ATU on/off) and the **clarifier** (RIT/XIT + offset) on Android.

### Mobile data-saving
- **Yaesu-only clients skip the Thetis RX stream.** A client that only listens to a Yaesu
  radio no longer receives the Thetis RX audio, cutting mobile data.
- **On-demand Yaesu streaming.** Yaesu data is streamed only while its window is open/
  active (short spectrum grace on resume); a dynamic presence-push keeps a single Yaesu
  stream alive when shared.

### WebSDR
- **Reload button** for a quick recovery of the embedded WebSDR/KiwiSDR view after a
  network interruption.

### Desktop theming
- **Selectable UI themes** (Classic (light), Dark, Slate) plus a **Custom** theme with
  live colour pickers for background, widgets, text and the slider knob. Applied
  immediately and persisted.

### Connection monitoring
- **Greatly expanded per-stream statistics.** The Statistics panel now reports every audio
  stream separately (Thetis RX, Yaesu 1/2 and VRX1/VRX2) each with its own jitter,
  jitter-buffer depth and packet count (and loss where the transport exposes it), alongside
  RTT and up/down bandwidth. The Down (RX) figure expands into a per-packet-type breakdown
  of the recent window, and the relay transport ("UDP" / "TCP fallback") is shown inline.
  On both desktop and Android.
- **Server-side bandwidth breakdown.** The server Status panel shows per-client down/up
  bandwidth, split into audio / spectrum / other, so it is clear where the traffic goes.

### Robustness fixes
- **Main window self-heal.** A window position saved on a since-disconnected or rearranged
  second monitor no longer opens off-screen: it falls back to the primary monitor.
- **Spectrum toggle no longer cuts RX1 audio** for clients that also have a Yaesu radio
  configured.
- **Jitter-buffer recovery.** The per-stream jitter buffers re-baseline on a large backward
  sequence jump (stream restart) and reset cleanly on disconnect, avoiding stuck audio.
- **Spectrum safety net.** A conservative default `max_bins` (2048) guards against an
  oversized spectrum request; the Android spectrum grace/`max_bins` handshake is honoured
  on connect and resume.

### Compliance / hygiene
- Refreshed dependency **SBOM** + **THIRD-PARTY-LICENSES** bundle; all licenses verified
  GPL-2.0-or-later compatible. Source line-endings normalized to LF; internal development
  markers removed from product source.

---

## [2.3.0] 2026-06-27 (Synchronous AM (SAM-PLL) + AM auto-tune + TX modulation bandwidth)

> **Backwards-compatible with 2.1.x / 2.2.0.** Wire-protocol `VERSION` stays 3:
> the new VRX-AFC and TX-filter packet/control types are purely additive
> (`0x2A`/`0x2B`, control `0x75`–`0x79`) and are sent only to clients that
> support them, so older clients keep working. Stock Thetis (v2.10.3.14+) is
> sufficient for the TX-bandwidth feature; no Thetis-fork update is required for
> this release. The Android client is unchanged this release (it has no VRX);
> the bundled APK is rebuilt at 2.3.0. Download `ThetisLink-2.3.0.zip` from the
> [Releases page](https://github.com/cjenschede/ThetisLink/releases): the ZIP
> contains both Windows binaries, the Android APK, the PDF manuals, `LICENSE`
> and `SHA256SUMS.txt`. SBOM and third-party license artefacts are attached to
> the same release as separate assets.

### Added: Synchronous AM with a carrier-tracking PLL (SAM)

The VRX **SAM** mode is now a real synchronous-AM demodulator: a
critically-damped (ζ=1.0) carrier-tracking PLL locks onto the AM carrier and
demodulates against the recovered phase, mirroring Thetis/WDSP `amd.c`. This
removes the beat-note of the previous pseudo-SAM when the tuning is a few Hz
off and stays clean through selective fading. Capture range ±3 kHz.

### Added: AM auto-tune-to-carrier (AFC) + per-VRX audio rate

In SAM with auto-tune enabled, the listen frequency continuously follows the AM
carrier onto exact zero-beat (the client VFO follows). The tracker is a
two-speed, noise-robust AFC (fast pull-in when far out, slow ~2 s tracking near
the carrier, 5 Hz deadband) that holds a strong/wide carrier without hunting and
preserves the lock across an NB↔WB audio-rate rebuild. Each VRX gets its own
audio-rate selector (**NB (8 kHz) / WB (16 kHz) / Auto**) independently per
channel; Auto widens to 16 kHz when the filter is opened past ~4 kHz.

### Added: Settable TX modulation bandwidth (desktop, Thetis tab)

The main-radio TX modulation bandwidth is now adjustable from the desktop
client's Thetis tab: **Follow RX bandwidth** (TX mirrors the RX filter 1:1,
manual fields greyed) or independent **Low/High** edges. Range 0–8 kHz (TX audio
is 16 kS/s, so the audio passband tops out at 8 kHz; a wider RX filter is flagged
and clamped). In symmetric modes (AM/SAM/DSB/FM) the RX spectrum filter edges now
mirror, so dragging one edge moves both sides: matching how Thetis enforces a
symmetric filter.

### Fixed

- During PTT, mode changes are no longer forwarded to Thetis: works around a
  Thetis desync where a mode change mid-transmit updated the indicator but not
  the actual mode.
- **Follow RX bandwidth** is now available immediately on connect: the server
  reads the TX filter band at TCI connect (`tx_filter_band_ex`) instead of only
  learning it when Thetis first changes it, so a server restart is no longer
  needed for the feature to work.
- **Pop-out windows on a disconnected monitor** are recovered automatically: the
  client validates each saved pop-out position against the live monitor layout
  (Windows) and opens off-screen windows on the primary monitor instead. A manual
  **"Recenter windows"** button (Server tab) is also available.
- AFC handoff is clamp-aware at the ±3 kHz capture edge (no offset double-count
  or drift).

## [2.2.0] 2026-06-18 (Virtual receivers + dual-radio FT-991A/FTX-1)

> **Backwards-compatible with 2.1.x.** Wire-protocol `VERSION` stays 3: the new
> VRX and second-radio packet types are purely additive (`0x21`–`0x29`) and are
> sent only to clients that explicitly subscribe, so a v2.1.x client keeps working
> and never receives the new types. Pair with **Thetis fork PA3GHM TL2-4** for the
> full feature-set; stock Thetis remains supported. Download
> `ThetisLink-2.2.0.zip` from the
> [Releases page](https://github.com/cjenschede/ThetisLink/releases): the ZIP
> contains both Windows binaries, the Android APK, all PDF manuals, `LICENSE` and
> `SHA256SUMS.txt`. SBOM and third-party license artefacts are attached to the
> same release as separate download assets.

### Added: Virtual receivers (VRX)

Two independent **virtual receivers** (VRX1 on RX1/VFO-A and VRX2 on RX2/VFO-B)
are carved out of the wideband DDC I/Q stream by an FFT channelizer (new
`vrx-rs` crate). Each VRX has its own listen frequency, mode (USB/LSB/AM/SAM/FM),
filter, high-resolution spectrum + waterfall and S-meter, shown together in a
joint pop-out window and mixed into the main audio alongside RX1/RX2/Yaesu.
Audio is Opus narrowband (8 kHz) or wideband (16 kHz). Per-DDC-bucket frequency
memory and full state persistence (enable/frequency/mode/filter) across
reconnects.

A browser-readable, illustrated explanation of the whole VRX signal chain (from
radio wave to sound) is published on GitHub Pages:
**[How a VRX works](https://cjenschede.github.io/ThetisLink/VRX-explained.html)**
(English) · **[Hoe een VRX werkt](https://cjenschede.github.io/ThetisLink/VRX-uitleg.html)**
(Nederlands), with a companion document on the server → client network path.

### Added: Second radio (FT-991A + FTX-1, dual-radio)

A second Yaesu radio can run alongside the first as an **independent channel**
(slot 1), each with its own CAT serial port, USB audio, frequency, mode, PTT and
memory. The radio model is **auto-detected** from the CAT `ID;` response
(`0670` = FT-991A, `0840` = FTX-1); a bring-up probe logs a warning if the
detected model does not match the configured slot (possible USB-enumeration
swap). New additive packet types carry the slot-1 audio/state/frequency/memory,
plus a `RadioInfo` broadcast so dual-radio-aware clients label the panels
correctly. The Yaesu **FTX-1 WIRES-X** EX-menu fields are added to the EX editor.
Two identically-named `USB Audio CODEC` devices can be disambiguated with a
**`#N` index suffix** in the audio-device selector.

### Added: FTX-1 software squelch

The FTX-1's hardware squelch does not gate its USB audio, so an FM channel
streams noise continuously. A **server-side software squelch** now polls the
radio's busy state (`RI`) and fades the audio to silence when the squelch is
closed: **FM-family modes only**; SSB/CW/AM/data always pass through (where the
busy flag is meaningless).

### Added: Switchable radio RX bandwidth + dynamic recording rate

One client switch now sets the **RX audio bandwidth** (narrow 8 kHz / wide
16 kHz) for the Thetis receiver, the VRX channels and the connected Yaesu radios
together (receive only; transmit stays wideband). WAV recording sample-rate
auto-scales with that setting.

### Fixed: VRX traffic isolation for older clients

VRX audio (`AudioVrx`) and high-resolution VRX spectrum (`SpectrumVrx1/2`) are
now gated by **per-client subscription** (mirroring the second-radio gate), so a
v2.1.x client that never enables VRX receives none of the new packet types: no
parse errors, no log-spam, no wasted bandwidth. The FM demodulator's phase
discriminator was corrected to use a full-quadrant `atan2`.

## [2.1.1] 2026-06-07 (PstRotator + Log4OM direct rotor control)

> **Backwards-compatible with 2.1.0.** Wire-protocol unchanged. Adds a
> parallel UDP+TCP listener on the server so PstRotator (any mode) or
> Log4OM (via PstRotator-emulation) can command the active rotor backend
> directly. Existing TCI-client rotor control is unchanged.

### Added: PstRotator listener (parallel input source)

The server now opens a combined UDP + TCP listener (default port
12001, configurable via `pstrotator_listen_enabled` / `pstrotator_listen_port`
in `thetislink-server.conf`) that accepts rotor commands from PstRotator
or any PstRotator-compatible application. Commands are routed through
the active rotor backend (EA7HG, PstRotator-outgoing, or Adafruit
MCP2221A), so PstRotator can drive a G-1000DXC connected via the
Adafruit breakout without any intermediate hardware.

Supported protocol formats (auto-detected per packet):

- **Yaesu GS-232A / GS-232B** (text): `M<nnn>\r` (goto), `S\r` (stop),
  `C\r` (query → `+<nnn>\r`), `C2\r` (query → `+0aaa+0eee\r`)
- **Prosistel binary / EA7HG**: `\x02AG<nnn>\r` or `AAG<nnn>\r` (goto),
  `\x02A?\r` or `AA?\r` (query → `\x02A,?,<nnn>,<R|B>\r`),
  `\x02AG999\r` or `AAR\r` (stop)
- **PstRotator native XML**: `<PST><AZIMUTH>nnn.n</AZIMUTH></PST>`
  (goto), `<PST>AZ?</PST>` (query → `AZ:<nnn.n>\r`),
  `<PST><STOP>1</STOP></PST>` (stop)
- **AZ-text broadcast**: `AZ:nnn.n\r` (PstRotator's simulator output,
  treated as feedback within 30 s of a real goto to avoid override)

The TCP path also pushes TL2-originated targets back to PstRotator
(`M<nnn>\r` or `\x02AG<nnn>\r` depending on detected protocol), so
PstRotator's compass shows the same target indicator regardless of
which side initiated the move. **Note:** PstRotator's client-mode UI
may not visualise externally-pushed targets: this is a protocol-side
limitation of GS-232A / Prosistel, not a TL2 issue.

### Added: Log4OM direct (PstRotator-emulation)

Log4OM does not natively support `rotctld` or other generic rotor
protocols: its only rotor option is PstRotator. To drive the rotor
without a PstRotator instance running, point Log4OM's PstRotator
settings at the TL2 server:

1. In Log4OM: **Settings → External Services → PstRotator** (or
   equivalent rotator-control panel)
2. Set **Host** to the TL2 server's IP (e.g. `192.168.1.2`): change
   from `localhost` / `127.0.0.1`
3. Set **Port** to TL2's PstRotator listener port (default `12001`)
4. Stop PstRotator on the Win4OM PC if it is running (no longer needed)

Log4OM now sends `<PST><AZIMUTH>nnn</AZIMUTH></PST>` directly to TL2.
TL2 acts as a drop-in PstRotator replacement. Metadata tags Log4OM
also sends (`<CALL>`, `<NAME>`, `<QTH>`, `<FREQUENCY>`, `<MODE>`,
`<GRID>`, `<COMMENT>`, `<COUNTRY>`, `<CONTINENT>`) are silently
ignored: no parse-fail warnings in the server log.

### Fixed: Rotor target oscillation when PstRotator simulator broadcasts AZ:nn

When PstRotator's "UDP output" was enabled in parallel with the
EA7HG-UDP controller, PstRotator's internal rotor simulator
broadcast `AZ:nn\r` packets ~1 Hz that the listener interpreted as
new goto commands. Each simulator step pulled the rotor to that
position, causing visible stepwise oscillation. The listener now
classifies AZ-broadcasts that arrive within 30 s of a real
`AAG`/`M` goto as simulator-feedback and silently drops them.
AZ-broadcasts outside that window continue to work as goto commands
for AZ-only PstRotator output configurations.

### Changed: Server-log volume

The high-frequency raw-packet log lines (`PstRotator listen RX from
...`) are now emitted at `debug!` level instead of `info!`. The
default-level log shows only actionable rotor events
(`compass X° → mech Y°` on a real goto, connect/disconnect, parse
warnings on truly unknown packets). Use `RUST_LOG=debug` to restore
the full RX visibility for diagnostics.

### Fixed: Rotor direction-reversal ramp protection

When a running GoTo received a new target on the opposite side of the
compass (delta sign flip), the Adafruit MCP2221A backend previously
flipped the CW/CCW gates while the DAC was still at full speed,
causing the motor to slam from full-power one direction to full-power
the other. The poll-tick now detects a direction mismatch between the
desired rotation and the active gate; while `current_dac` is above
the dead-band it leaves the gates alone and ramps the DAC down to
zero first. Once stopped, the gates switch to the new direction and
the normal soft-start ramps back up. Existing `ramp_pct_per_sec`
controls both phases: no separate reversal rate.

### Fixed: Yaesu FT-991A memory write

"Write radio" from the FT-991A memory-edit window previously reported
success in the server log but the radio silently rejected the writes,
and a follow-up "Read radio" surfaced the unchanged state. Three
underlying issues, all addressed:

- **UDP packet-reorder race.** The client sends the tab-text data
  (~2.7 kB, IP-fragmented) and the write-trigger control (8 B) in
  quick succession. The control routinely overtook the data on the
  wire, so the server saw a trigger without data and dropped it. A
  latch on the trigger now fires the write when the data arrives,
  regardless of order.
- **MT frame P9 violation.** The CTCSS-tone index was emitted in the
  P9 field where the FT-991A spec requires literal `"00"`. Any
  channel with `Tone ENC` (or any non-default tone-mode) was silently
  rejected. P9 is now hard-coded to `"00"`; the per-channel
  CTCSS-tone *frequency* is no longer transmitted via MT.
- **FM force-mapped to DATA-FM on storage.** All `FM` / `FM-N` /
  `DATA-FM` / `C4FM` channels were stored as DATA-FM, leaving the
  radio in DATA-FM after every Write-radio cycle (USB-mic only,
  no local mic). The mode-mapping now round-trips correctly: `FM`
  stays `FM`, `FM-N` stays `FM-N`, `AM-N` stays `AM-N`, `C4FM` stays
  `C4FM`. The runtime FM ↔ DATA-FM swap during remote PTT
  (`set_ptt()`) is unchanged.

**Note:** the per-channel CTCSS *frequency* is no longer written via
MT: only the tone-mode (on/off, ENC/DCS) propagates. Set the CTCSS
frequency from the radio's front-panel menu (or wait for a follow-up
patch that drives the dedicated `CN` command). Tone-mode aan/uit
works as expected.

---

## [2.1.0]: 2026-06 (Yaesu rotor MCP2221A backend, wideband Thetis RX, Amplitec reliability)

> **Backwards-compatible with 2.0.4.** Wire-protocol unchanged: a
> 2.0.4 client talks to a 2.1.0 server (and vice versa) without
> issues. The new rotor backend, wideband RX opt-in and Amplitec
> reconnect logic are all server-side; clients see them through the
> existing TCI/Rotor/Amplitec channels. Pair 2.1.0 with the matching
> Thetis-fork build **PA3GHM TL2-4** to unlock the full feature-set;
> stock Thetis remains supported via the standard fallback paths.

### Added: Yaesu G-1000DXC rotor via Adafruit MCP2221A

A third rotor backend joins the existing **EA7HG** and **PstRotator**
options, driving a Yaesu G-1000DXC's EXT CONTROL port directly from
a Adafruit MCP2221A breakout (5 V mod) without any intermediate
controller PCB or third-party software. The on-board MCP2221A speaks
GPIO (CW/CCW gates via BST82 low-side switches), DAC (speed) and ADC
(position feedback) over USB-HID; ThetisLink does all the control
logic in-process.

- **Soft-start / soft-stop ramp**: configurable acceleration
  (`ramp_pct_per_sec`, 1–200 %/s, default 50 %/s) protects heavy mast
  hardware. The GoTo soft-stop landing computes a deceleration
  distance from the current speed + ramp-rate and reaches the target
  within ±1° without overshoot.
- **Adaptive sample rate**: ADC polled at 30 Hz during motion
  (33 ms tick, intentionally off the 50/60 Hz mains-ripple multiples)
  with a 10-sample median filter for control loop responsiveness, and
  at 1 Hz when idle with a 60-sample median for a calm position
  display.
- **Shortest-route option** for rotors with overlap range
  (`max_deg > 360`): with the checkbox enabled, a GoTo from e.g. 350°
  to 30° picks the 40° CW path through the overlap zone instead of
  the 320° CCW path through the dead band.
- **Manual override**: the server-UI's CW/CCW test buttons and
  speed-slider take precedence over the ramp loop while you debug
  hardware; the ramp resumes control when the next client GoTo
  arrives.
- **Calibration wizard**: "Park CCW" / "Park CW" buttons capture the
  Yaesu position-pin voltage at the mechanical endpoints; the linear
  mapping survives the slightly above-spec voltage range some
  G-1000DXC units exhibit (up to ~7.5 V on pin 4, well above the
  schema-documented 4.5 V).

The client side stays unchanged: the existing Rotor window (compass
circle, GoTo input, Stop button) drives the new backend through the
same `Rotor` facade as EA7HG and PstRotator.

### Added: Optional wideband Thetis RX audio

A new server checkbox **"ThetisLink extensions WB RX"** lifts the
fixed 48 kHz RX-audio rate when paired with a Thetis-fork that
supports the wideband-IQ extension. Owners with capable network and
desktop hardware can now stream RX at the wider rate without giving
up the standard fallback for stock Thetis. Default off: the existing
narrow-band path is unchanged.

### Added: Modular multi-tuner wizard

The server's MCP2221A tuner-bridge section now supports multiple tuner
slots driven from a `Vec<TunerConfig>` schema. Each slot is added via
a board-scan wizard that classifies detected USB devices (Tuner vs
Rotor vs Unprogrammed) and writes the chosen function to the board's
EEPROM. Per-slot rename, delete and threshold-slider; the surrounding
**MCP2221A** section is now collapsible and its expanded/collapsed
state persists across restarts.

### Fixed: Amplitec reconnect after power cycle

The Amplitec 6/2 serial worker thread no longer dies on the first
USB-error. It loops with a 5-second retry, marks the device as
disconnected during the outage and reconnects automatically when the
controller comes back online. The Amplitec window now also appears
even when the device is offline at server start: previously a missed
COM-port at boot made the whole UI section invisible until a server
restart.

### Fixed: RX2 mode-switch filter restore

Switching RX2 to a mode the client had never seen (USB → CW for
example) restored the filter edges from the new mode's defaults
instead of carrying over the obsolete previous mode's filter. A
one-line guard in the client's modulation handler honours the
server's filter-band update during the switch instead of overwriting
it with stale state.

### Fixed: RX2 spectrum filter-drag isolation

Per-channel filter-edge drag keys decoupled the RX1 and RX2 drag
state, so a filter-edge drag on RX2 no longer pulls RX1's filter
along by accident.

### Fixed: Yaesu EQ profile mic-gain persistence

The Yaesu FT-991A equalizer profile now saves the mic-gain slider
together with the band/treble levels; switching profiles or
restarting the client preserves the slider value.

### Fixed: Yaesu TX resampler aliasing

Sharper anti-alias filter on the client's Yaesu TX audio resampler;
high-frequency artefacts in the transmitted audio are reduced.

### Fixed: Server status panel scroll-jump

The Status panel's "Active clients" and "Recent connect attempts"
sections briefly shrank to a 1-line "snapshot busy…" placeholder
whenever the SessionManager lock was contended. The lost rows pulled
the scrollable content above any expanded section underneath, so
scrolling down to inspect the MCP2221A panel kept jumping back up.
Snapshots are now cached and reused on contention; the layout stays
stable across renders.

### Fixed: Graceful server auto-restart

Auto-restart now runs the hardware-Arc Drop handlers before the new
process spawns, releasing cpal audio streams and the TCI WebSocket
cleanly. Audio on the new instance works on the first try instead of
requiring a manual stop+start cycle.

### Fixed: UltraBeam element-lengths at connect

Initial element-length read on connect; the UI no longer briefly
shows zeros for the first ~300 ms after the UltraBeam controller
appears on the network.

### Fixed: Yaesu audio cold-start fail-soft

Yaesu output stream retry-loop + de-duplicated retry logs prevent the
"audio device disappeared at boot" failure mode where the server
gave up after one attempt; the first poll after the device enumerates
correctly now succeeds quietly.

### Changed: UI polish across server and client

- All `CollapsingHeader` widgets replaced by a custom `chevron_label`
  with a geometric triangle marker, ASCII-only to avoid the egui
  default font's missing-glyph tofu on some Windows setups
- Server Settings tab now wrapped in a `ScrollArea` so the panel
  stays usable on smaller displays
- Amplitec antenna-button two-line layout with prominent alias label;
  rename via right-click context menu; auto-scale buttons on long
  names
- Client frequency-digit hover blocks the parent `ScrollArea` so
  mouse-wheel digit edits no longer scroll the surrounding panel
- Rotor poll-thread log noise demoted to `debug!` (per-tick
  `set_direction` and 5-second ADC stats): no longer floods the
  default server log

### Compliance

- New driver module `mcp2221_yaesu_rotor.rs` carries an
  `SPDX-License-Identifier: GPL-2.0-or-later` header. The vendored
  `mcp2221-hal` crate keeps its original MIT/Apache-2 dual license
  alongside ThetisLink's GPL-2.0-or-later distribution as before.
- SBOM (`compliance/sbom.spdx.json`) and third-party-licenses bundle
  regenerated for v2.1.0.
- No new third-party crate additions on top of v2.0.4 beyond what the
  workspace already depended on.

### Hardware reference: Yaesu G-1000DXC + MCP2221A

For owners building the same setup: the rotor printje uses a
**1.8 kΩ + 2.2 kΩ** divider (ratio 1.818) on the position-feedback
pin, mapping the 0–4.8 V (or higher, depending on unit) Yaesu output
into the MCP2221A's internal 4.096 V ADC reference with a safe
margin. The initial 1.8 kΩ + 10 kΩ design (ratio 1.18) clipped above
~365° on some units; rebuild with 2.2 kΩ if you observe ADC
saturation past the 365° mark. A 10 µF cap parallel to the 2.2 kΩ
suppresses the 100 Hz mains-rectifier ripple visible on the position
signal. Recalibrate with **Park CCW** + **Park CW** after any divider
change.

---

## [2.0.4]: 2026-05 (bandwidth toolkit, preventive TX-inhibit, power-cap, PstRotator)

> **Backwards-compatible with 2.0.3.** Wire-protocol additive only:
> one new control ID (`DxSpotsEnabled`); older clients ignore it,
> older servers default the new behaviour to ON. Mix v2.0.3 and
> v2.0.4 freely while you roll out, but pair v2.0.4 with the
> matching Thetis-fork build to unlock the full feature-set.

### Added: Preventive RX-only TX-inhibit (Thetis-fork TL2-3 required)

A new chokepoint between ThetisLink and Thetis stops the radio from
transmitting on an antenna position marked as **RX-only**, before TX
can briefly come up. When the fork-side ThetisLink extensions are
enabled, ThetisLink drives Thetis' "Receive only" flag directly via
the new `rx_only_ex` TCI command: MOX, spacebar, hardware-PTT and
VOX are all refused at the source instead of being flipped back
reactively. The reactive ZZTX0 catch-all remains the safety floor
for stock Thetis (no fork extensions) and for any path the
preventive gate cannot reach.

- Server-side state machine handles takeover, level-maintain and
  release, including a bootstrap-stale clear so a leftover
  `RXOnly=true` from a previous session is wiped within ~1 ms after
  the cap is detected.
- The Thetis-fork `RXOnly` setter now broadcasts a TCI push-notify on
  every real transition, so external Setup → "Receive only" toggles
  are visible to ThetisLink in real time (was: only on TCI SET/GET
  echoes, which left ThetisLink with a stale cache).
- Server-side dedup on the `rx_only_ex` notification keeps the log
  clean when fork-broadcast and handler-echo arrive together.

Requires Thetis fork **PA3GHM TL2-3** or newer for the full
preventive path. Stock Thetis falls back to the reactive ZZTX0
catch-all without any user action.

### Added: Reactive RF power-cap per antenna position

Per-Amplitec-A position the server enforces a maximum forward-power
(`amplitec_max_w`) by sending the PA's own `DriveDown` button (SPE
Expert or RF2K-S): not ZZPC, which the PA pushes back through the
TCI loop. Mode-multipliers are applied universally: SSB/CW × 1.0,
AM × 0.5, FM/DIG × 0.4. A counter remembers how many DriveDowns
were sent on the active position and restores them as DriveUps when
the user switches to a different position.

- New first-class GUI editor in the Amplitec tab (6 rows × max W
  + TX-blocked checkbox) replaces the previous file-edit workflow.
- Rate-limited to one DriveDown per second to let the PA-meter
  settle; brief CW-bursts under that interval may pass the cap
  (reactive only: preventive coverage exists on RX-only positions).
- Tuner first-config: the server UI now shows tuner slots without
  requiring an existing instance, breaking the catch-22 for new
  installs.

### Added: PstRotator UDP/XML rotor backend

Native PstRotator support alongside the existing rotctl-TCP backend.
Per-installation choice via `rotor_backend = pstrotator` in the
server config. Integer-degree AZIMUTH commands; AZ/EL replies parsed
fallible; offline-timeout marks status `false` cleanly. Host field
is a **numeric IP address**: no DNS resolution. mDNS troubleshooting
notes added to the manuals.

### Added: Editable WebSDR favorite names

Favorites in the WebSDR list now have an explicit Edit-toggle so a
rename commits on Done / loss of focus and survives reconnect.

### Added: Server-tab bandwidth monitor + DX-spots opt-out

The desktop Server tab now shows the live UDP bandwidth in both
directions:

- **Down (RX)** and **Up (TX)** in Kbit/s, updated every 500 ms.
- Click on Down to expand a per-stream breakdown (audio, spectrum,
  S-meter, DX-spots, …) refreshed every 5 s.
- A **DX spots ontvangen** checkbox lets you opt out of the DX-cluster
  spot stream on metered links. The Android client has the same
  switch in Settings.

The monitor counts UDP application-payload bytes; the operating-
system network meter typically reads 1.5–2× higher because it
includes IP/UDP/Ethernet headers. The Android DX-spots toggle
resets to ON when the app restarts (no preference persistence).

### Fixed: DX-cluster spot broadcast storm (~90 Kbit/s → ~6 Kbit/s)

The server used to re-send all cached DX-cluster spots to every
client on every equipment-tick (5 Hz). With ~100 spots in cache this
consumed ~90 Kbit/s steady-state on each client. The broadcast now
sends only new spots per tick and triggers a full age-refresh every
10 s: about 15× less data without a user-visible change.

### Fixed: Server log spam

Two periodic log sources became state-change-driven:

- `PowerCap state` only logs when `(pos, mode, pa_in_operate, cap)`
  transitions: used to fire every 2 s regardless. PA-meter fluctuations
  are intentionally excluded from the snapshot so they don't reintroduce
  the spam.
- `DX Cluster` reconnect now emits one line per failure plus one
  line on recovery (`reconnected after N failed attempts`) instead of
  the previous three lines per backoff cycle.

### Notes for upgraders

- A v2.0.3 client connects to a v2.0.4 server without problems; the
  new `DxSpotsEnabled` control is simply unused, default = ON.
- A v2.0.4 client connects to a v2.0.3 server without problems; the
  opt-out toggle is harmless (server ignores the unknown control)
  but you cannot turn off the spot stream on the older server.
- The new preventive TX-inhibit only activates when paired with a
  **Thetis fork build PA3GHM TL2-3 or newer**. Stock Thetis remains
  fully supported via the reactive ZZTX0 fallback that already
  existed in v2.0.3.

---

## [2.0.3]: 2026-05 (multi-tuner + wire-protocol breaking change)

> **Breaking change: wire-protocol version bumped from 2 → 3.**
> A v2.0.3 server and a v2.0.2 client (or vice versa) are not compatible:
> the S-meter payload layout was rearranged to support multi-source
> subscriptions (Sig peak-hold, Avg true-mean, MaxBin) and an S9-frequency
> band-shift. Mismatched pairs are detected in the handshake and the user
> sees a localised `ProtocolVersionMismatch` modal ("Server is too old" /
> "Client is too old") instead of garbled audio or a silent connect failure.
> Upgrade server, desktop client and Android client together.

### Added: multi-tuner runtime via Adafruit MCP2221A USB-HID

- Up to **two physical StockCorner JC-4s / JC-3s tuners in parallel**, each
  driven through its own MCP2221A breakout (replaces the v2.0.2 serial-port
  RTS/CTS flow). JC-4s and JC-3s share the same control protocol; the model
  alias is cosmetic.
- **Per-tuner status panel rows** with: connection state, MCP serial
  dropdown, Amplitec-A position binding, live yellow-wire voltage,
  threshold slider (0.5 V – 4.5 V, default 2.25 V), hysteresis slider
  (0.1 V – 2.0 V, default 0.50 V), and the derived `active < … V` /
  `idle > … V` edge display. An amber **⚠ clamped** warning appears when
  the slider combination falls outside the physically reachable yellow
  range so the user sees that the configuration would never trigger.
- **USB board scan + "Program serial"** UI: identify anonymous boards by
  HID path, give each one a unique serial that survives a USB-replug.
- **USB auto-reconnect** (5 s retry interval) for tuner bridges that drop
  the link after first connecting: no server restart needed to recover
  from a cable replug or hub reset.
- **Collapsible MCP2221A section** at the bottom of the status panel with
  its open/closed state persisted across server restarts
  (`mcp2221_section_expanded` config key).

### Added: S-meter and TCI sensor layer

- Multi-source S-meter subscription via the `rx_channel_sensors_ex` TCI
  payload: peak-hold ("Sig"), true-mean ("Avg"), and the single highest
  FFT-bin in the passband ("MaxBin") are all cached server-side; clients
  pick the source they want via `SmeterSource`.
- **S9-frequency band shift** (HF vs VHF/UHF S-meter scale) honours the
  Thetis-fork-provided crossover frequency (`s9_frequency_ex`); falls
  back to 50 MHz against stock Thetis.
- FWD-power continues to update during TX with Sig/MaxBin subscription
  active (previous bundle showed zero forward power when the client
  switched away from the Avg source).

### Added: CTUN, MIDI, Spectrum

- **CTUN coupled-recenter mirror**: server now syncs the second RX
  spectrum so rapid VFO-A tuning does not leave RX2 lagging.
- **MIDI client-side VFO coalesce** + auto-recenter ownership handshake
  with the Thetis fork: extreme MIDI wheel input no longer fills the
  VFO queue, and the fork-side smooth-scroll guard now also works when
  no ThetisLink server is connected.
- Connect-time RX1/RX2 spectrum **balancing** so both RX paths come up
  at roughly the same moment; Auto-FFT retuned to ~25 FPS.

### Added: Persistence and UI polish

- PA `active_pa` choice and per-PA pre-Operate drive snapshots survive
  a non-graceful shutdown (process kill / power loss) without waiting
  for the next `start_server()` write.
- RF2K-S drive restore guard: no `ZZPC000;` is sent if the snapshot
  is missing.
- Status-panel **protocol version-mismatch** banner: previously the
  mismatch was silent; now there is a visible row when a v2.0.2 client
  contacts the v2.0.3 server (or vice versa).
- Scrollable Radio tab, resizable spectrum split, persisted pop-out
  window geometry.

### Changed

- Tuner removal: the v2.0.2 `assume_tuned` checkbox, `TUNER_DONE_ASSUMED`
  state (5) and the 500 ms assume-deadline pad were retired now that
  feedback-driven tune-detection works reliably in production. The
  client/Android paths that still recognise state 5 are harmless dead
  paths and will be removed in v2.0.4.
- Voltage divider on the yellow tune-status wire: both R1 and R2
  moved from 10 kΩ to **1 MΩ** to reduce loading on the JC-Control
  LED circuit. Ratio (1:1, ×2 in voltage) and the threshold defaults are
  unchanged. The full wiring schema is documented separately and
  available on request.

### Fixed

- **Config RMW race** in the status-panel write paths: per-tuner MCP
  serial, Amplitec-pos, threshold and hysteresis edits now go through
  `config::modify_config(|c| …)` so the load/mutate/save sequence is
  atomic under `CONFIG_LOCK`, closing the same race that was fixed for
  the RF2K drive snapshot earlier in the v2.0.3 cycle but had been
  reintroduced by the new tuner UI.
- **ADC dedup** in the tuner thread: the bridge `snapshot()` rate-limits
  USB ADC polls to 100 ms while the tuner thread runs the active/idle
  edge loops at 25 ms. The thread now checks the
  `DebugSnapshot.last_adc_at` timestamp and only counts a consecutive
  edge when the timestamp has advanced: defeating the "count the same
  cached sample twice" failure mode that defeated noise rejection.
- **Threshold/hysteresis edge-clamp**: slider combinations like
  threshold 0.5 V + hysteresis 2.0 V used to produce an unreachable
  active edge at −0.5 V. The bridge now clamps the computed edges to
  the physically reachable range `[0, ADC_VREF × divider]` and exposes
  `edges_clamped: bool` so the UI can show an amber warning instead of
  silently locking the tuner.

### Compliance

- `vendor/mcp2221-hal/` v0.1.0 (Copyright © 2025 Rob Wells, MIT branch
  of the dual-licensed `MIT OR Apache-2.0` source) added as a vendored
  Rust crate; attribution added to `NOTICE.md` and the full MIT license
  text is reproduced in `compliance/THIRD-PARTY-LICENSES.html` and the
  SPDX SBOM at `compliance/sbom.spdx.json`. The Apache-2.0 alternative
  is deliberately not used because Apache-2.0's patent-grant clauses
  are not compatible with the `GPL-2.0-or-later` licence ThetisLink
  itself is distributed under.
- All `compliance/*` artefacts regenerated for the v2.0.3 binary set.

---

## [2.0.2]: 2026-05 (log-spam hotfix)

- Server-side `DiversityPhaseEx`, `DiversityGainEx` and
  `DiversityGainMultiEx` TCI notifications now log INFO only on a real
  value change. Thetis pushes these at every diversity tick (~10–20 Hz)
  which previously filled the server log at hundreds of thousands of
  lines per session.
- Functional behaviour and wire protocol unchanged (`VERSION = 2`):
  fully interoperable with v2.0.0 and v2.0.1.

## [2.0.1]: 2026-05 (connect-experience release)

- First-run 4-step setup wizard (Find server → Password → 2FA →
  Connected).
- mDNS local-network discovery: clients auto-find servers on the same
  WiFi/LAN.
- Nine differentiated connect states with platform-aware NL/EN hints
  including a smart `TciUnreachable` hint that knows whether Thetis is
  running, starting up, or fully stopped.
- Server status panel: bind address, TCI status, active clients with
  RTT / loss / jitter, audio routing chips, recent connect attempts.
- Server-side RX2 audio-filter fix (no more phantom CH2 stream when RX2
  is off).
- "Restart setup wizard" button.
- Wire protocol unchanged (`VERSION = 2`): fully interoperable with
  v2.0.0.

## [2.0.0]: 2026-04 (TL2 release)

- Yaesu FT-991A auto-DFM PTT toggle (FM ↔ DATA-FM with memory restore).
- Server-side CTUN auto-recenter (Thetis-fork `auto_recenter_ex`).
- Live diversity null-circle broadcast (Smart / Ultra).
- Filter-preset push (F1..VAR2/NONE), per-RX DDC sample rate
  (48..1536 kHz), `tci_caps_ex` capability broadcast.
- DX cluster click-to-tune, SWR display in TX meter.
- CW keyer + macros over TCI.
- Single-TCI-only architecture: separate CAT connection retired.
- **Wire-protocol VERSION bumped from 1 → 2.**

## [1.0.0]: 2026-03

- First public release on [`cjenschede/ThetisLink`](https://github.com/cjenschede/ThetisLink).

## [0.5.0]

- Yaesu FT-991A support, Bluetooth headset (Android), diversity-receive
  fix, TCI control elements, RF2K-S reset, PTT modes, DX cluster.

## [0.4.9]

- Wideband Opus TX, device-switch fix.

## [0.4.2]

- Configurable FFT size, dynamic spectrum bins, Android power-button fix.

## [0.4.1]

- WebSDR / KiwiSDR integration, frequency sync, TX-spectrum auto-override.

## [0.4.0]

- TCI WebSocket, waterfall click-to-tune (Android).

## [0.3.2]

- MIDI controller support, PTT toggle with LED, mic AGC.

## [0.3.1]

- Band memory, FM filter fix, macOS client.

## [0.3.0]

- Full RX2 / VFO-B support, DDC spectrum + waterfall.
