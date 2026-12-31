# ThetisLink v2.15.0: Installation Guide

ThetisLink is a remote control application for your SDR: audio, spectrum, PTT and full radio control over the network via TCI WebSocket. **ThetisLink works with every radio that Thetis or hpsdr-rs supports, and with the Yaesu FT-991A and FTX-1**: the radio that program drives is the radio you operate. See the compatibility note below.

**Compatibility:** ThetisLink talks over TCI WebSocket to the SDR program (**Thetis**, or **hpsdr-rs**, stable from 0.19.0, see 2.9) and not directly to the SDR hardware. With Thetis it therefore works with any SDR device supported by **Thetis v2.10.3.15** (official release by ramdor): both HPSDR Protocol 1 (Hermes, Angelia, Orion) and HPSDR Protocol 2 (ANAN-7000DLE, ANAN-8000DLE, ANAN-G2, Hermes-Lite 2, etc.). Optional: Yaesu FT-991A / FTX-1 as a second radio (via COM port).

**PA3GHM Thetis fork (optional, recommended for TL2 extensions):** ThetisLink v2.15.0 works fine with stock Thetis v2.10.3.15 over TCI alone: no separate CAT TCP connection is required. The PA3GHM fork is an **optional** drop-in replacement that adds ThetisLink-specific TL2 `_ex` extensions on top of stock Thetis: extended IQ bandwidth up to 1536 kHz (vs the 384 kHz stock cap), `tci_caps_ex` capability broadcast, server-side CTUN auto-recenter (`auto_recenter_ex`), filter-preset and per-RX DDC-rate push notifications, and diversity auto-null with live circle broadcast. All extensions sit behind the **"ThetisLink extensions"** checkbox in Thetis and are disabled by default; with the checkbox unchecked the TCI behaviour of stock v2.10.3.15 is preserved, apart from a few fixes of defects in standard Thetis that always apply (see the fork's release notes). Note that the fork does carry its own build tag, release notes and About metadata. See the User Manual (`User-Manual-EN.md`) for details.

**Disclaimer:** This software controls radio transmitters. Use at your own risk. The author is not responsible for damage to equipment, interference or violations of regulations resulting from the use of this software. Verify all safety features (PTT timeout, power limits) before transmitting.

---

## What is included in this package?

The two Linux packages are separate downloads beside the ZIP (see 2.9).

| File | Description |
|------|-------------|
| ThetisLink-Server.exe | ThetisLink Server: runs on the PC alongside Thetis |
| ThetisLink-Client.exe | ThetisLink Desktop Client: Windows |
| ThetisLink-2.15.0.apk | ThetisLink Android Client: phone/tablet |
| Installation.md, Installation.pdf | Installation guide (English, this document) |
| User-Manual-EN.md, User-Manual-EN.pdf | User manual (English) |
| Technical-Reference.md, Technical-Reference.pdf | Technical reference (English) |
| Installatie.md, Installatie.pdf | Installatiehandleiding (Nederlands) |
| User-Manual.md, User-Manual.pdf | Gebruikershandleiding (Nederlands) |
| Technische-Referentie.md, Technische-Referentie.pdf | Technische referentie (Nederlands) |
| CHANGELOG.md | What changed in each version |
| LICENSE | License |
| Apache-2.0.txt, OFL-1.1-Source-Code-Pro.txt | Licences of the two fonts in the PDFs and of the libraries in the APK |
| libopus-BSD-3-Clause.txt | Licence of the Opus codec (libopus) built into all three programs |
| UFL-1.0.txt, Hack-Regular.txt, emoji-icon-font-MIT.txt | Licences of the fonts built into the server and the desktop client |
| WebView2-SDK.txt | Licence of the WebView2 loader in the Windows desktop client |
| sbom.spdx.json, THIRD-PARTY-LICENSES.html | The components of the programs (SBOM) and the licence texts of the Rust libraries |
| NOTICE.md, ATTRIBUTION.md | Licence and attribution notices |
| thetislink-relay-source.tar.gz | Relay server source |
| SHA256SUMS.txt | Checksums for verification |

> **Configuration files:** `thetislink-server.conf` and `thetislink-client.conf` are **not bundled**. They are created when you click **Save & Start** in the server, and when the client first saves its settings (in the same folder as the exe). Until then there is no file, which is what makes the bare first start possible. This is consistent with v2.0.2: existing users retain their own settings.

---

## Overview

Thetis talks to the ThetisLink Server over a single TCI WebSocket connection; the client(s) then connect to that server. For the connection between client and server there are **two methods**: pick the one that suits your network. Through the relay, the connection then looks for a shorter way by itself (method 2b), and on a network without UDP it takes an emergency route.

### Method 1: direct connection

```mermaid
flowchart LR
    Thetis[Thetis SDR] <-->|"TCI WebSocket :40001"| Server[ThetisLink Server]
    Server <-->|"QUIC (UDP) :4580"| Desktop[ThetisLink Desktop Client<br>Windows]
    Server <-->|"QUIC (UDP) :4580"| Android[ThetisLink Android Client<br>phone]
```

The client reaches the server **directly** over UDP port 4580, with an encrypted QUIC connection. On your own network (LAN/WiFi) this works right away. From outside your network it can also be direct, provided you set up **port forwarding** (the router forwards UDP 4580 to the Server PC) and have your own public IP address.

### Method 2: via a relay (v2.4.0)

```mermaid
flowchart LR
    Thetis[Thetis SDR] <-->|"TCI WebSocket :40001"| Server[ThetisLink Server]
    Server -->|"outbound TCP + UDP :443"| Relay[Relay on external server<br>VPS]
    Desktop[ThetisLink Desktop Client] -->|"outbound TCP + UDP :443"| Relay
    Android[ThetisLink Android Client] -->|"outbound TCP + UDP :443"| Relay
```

If a direct connection is **not an option** (for example behind **CGNAT** (you do not get your own public IP address) or without access to the router) the server and the client both connect *outbound* to a **relay on an external server (VPS)**; no port forward is then needed. This method therefore does carry a **dependency on that external relay server**. Host the relay yourself, or PA3GHM can temporarily add you on request (limited number of slots); PA3GHM may decline a request or stop the service.

### Method 2b: found through the relay, then direct (v2.13.0)

```mermaid
flowchart LR
    Thetis[Thetis SDR] <-->|"TCI WebSocket :40001"| Server[ThetisLink Server]
    Server -.->|"sign-in :443"| Relay[Relay on an external server<br>VPS]
    Client[ThetisLink Client] -.->|"sign-in :443"| Relay
    Client <==>|"QUIC direct<br>D+R: over the internet<br>L+R: own network :4580"| Server
```

With the relay set up, the client first connects through the relay (**R**). Once the password has been checked, it
tries a direct path to the server with the relay's help: through both routers (**D+R**), or over your own network when
client and server sit behind the same router (**L+R**). When that works, the same connection carries on directly,
without a break; the relay stays as coordinator and safety net. No port needs to be forwarded for this. When it does
not work (not every network allows it) the connection simply stays on the relay. With **Allow direct connections**
switched off on the server, it is not tried.

### Emergency route: through the relay over TCP (v2.13.0)

```mermaid
flowchart LR
    Thetis[Thetis SDR] <-->|"TCI WebSocket :40001"| Server[ThetisLink Server]
    Server -->|"outbound :443"| Relay[Relay on an external server<br>VPS]
    Client[ThetisLink Client<br>network without UDP] -->|"TCP :443 only (wss)"| Relay
```

When the client's network lets no UDP through (some hotels, companies and guest networks), the same encrypted
connection goes over the TCP line to the relay (**R (TCP)**). This happens by itself; there is nothing to set. It
costs some delay, and you may hear an occasional hiccup.

> **The server supports both methods at the same time.** A client that types the server's address connects directly, a client with the relay set up connects through the relay. Through the relay, the connection then looks for a direct path by itself. If you want no one to come in directly, switch off **Allow direct connections** on the server (only with a relay set up).

> Both methods are detailed in full in [Network](#network) below (sections *Using via internet* and *... with the relay*).

**What travels over the connection** (identical for both methods):

**Thetis -> ThetisLink Server** (single TCI WebSocket connection):
- Audio (RX and TX streams), spectrum/waterfall (IQ data), control (frequency, mode, controls)

**ThetisLink Server -> ThetisLink Clients**:
- Everything (audio, spectrum, control, device status) in a single connection per ThetisLink Client (one encrypted QUIC connection: directly over UDP 4580, or through the relay)

---

## Requirements

| Component | Requirement |
|-----------|-------------|
| **ThetisLink Server OS** | Windows 10 or 11 |
| **Thetis** | v2.10.3.15 (ramdor) or PA3GHM fork |
| **SDR hardware** | Any HPSDR device supported by Thetis (Protocol 1 or 2) |
| **ThetisLink Desktop Client** | Windows 10 or 11 |
| **ThetisLink Android Client** | Android 8.0 (Oreo) or higher, arm64 |
| **Network** | WiFi or LAN, UDP port 4580 available |

No administrator rights required for the ThetisLink Server or ThetisLink Clients, and no Microsoft Visual C++ Redistributable: since v2.13.1 both Windows programs carry their own C runtime. ADB is optional (only needed for APK installation via command line).

---

## Step 1: Preparing Thetis

### 1.0 Installing the PA3GHM Thetis fork (recommended)

The PA3GHM fork is a modified version of Thetis with ThetisLink-specific extensions. **ThetisLink v2.15.0 works best with Thetis-fork build PA3GHM TL2-18**, released together with ThetisLink v2.13.0. Earlier fork builds also work, with fewer fork-only features; stock Thetis v2.10.3.15 remains the fallback. Installation:

1. First install the official **Thetis v2.10.3.15** using the standard installer (if you have not already done so)
2. Download `Thetis.exe` and `ChannelMaster.dll` from the PA3GHM fork: **release `TL2-18`** at [cjenschede/Thetis](https://github.com/cjenschede/Thetis/releases) (branch `thetislink-tl2`)
3. Make a **backup** of the original `Thetis.exe` and `ChannelMaster.dll` in the Thetis installation folder (e.g. rename to `Thetis-original.exe` and `ChannelMaster-original.dll`)
4. Copy the PA3GHM `Thetis.exe` and `ChannelMaster.dll` to the Thetis installation folder (overwrite the originals). Copy them **together**: an older `ChannelMaster.dll` next to the new `Thetis.exe` does start, but misses part of the fork
5. Copy `ReleaseNotes.txt` to the same folder (overwrite the existing file)
6. Start Thetis: the title bar will show "PA3GHM TL2-18" after the version number

> The fork modifies `Thetis.exe` and `ChannelMaster.dll`. All other files (database, settings) remain unchanged. You can always revert to the original version by restoring both backups. If you use the **TL Lean** button, switch it off before you close Thetis, if you will then start another Thetis on the same settings.

> **hpsdr-rs instead of Thetis?** Then this step does not apply. Set the server's TCI address to the address and port
> on which hpsdr-rs offers its TCI server (hpsdr-rs shows it), and carry on with step 2. See also 2.9.

### 1.1 Enabling the TCI Server in Thetis

Setup -> Serial/Network/Midi CAT -> Network -> **TCI Server** group:

1. Set the **Bind IP:Port** field to **`0.0.0.0:40001`**
   - `0.0.0.0` = listen on all network interfaces (loopback + LAN)
   - `40001` = the port the ThetisLink Server expects by default
   - **Note:** Thetis ships with `127.0.0.1:50001` by default. Both values must therefore be actively changed.
2. Check **TCI Server Running**

> **Why `0.0.0.0` instead of `127.0.0.1`?** With `0.0.0.0` the Thetis TCI server is reachable for:
> - the **ThetisLink Server** on the same PC (which uses `ws://127.0.0.1:40001`)
> - **network devices** that talk to Thetis directly (e.g. an **RF2K-S PA** on a different LAN IP)
> - **remote access via router/internet** (port-forwarding on port 40001)
>
> With `127.0.0.1` only the local ThetisLink Server path works: network devices and remote access drop out.
>
> If you do not want to bind wide-open, click **IPv4** (button next to the Bind field); Thetis will then fill in your local LAN IP. That restricts reachability to the LAN.

With the PA3GHM Thetis fork, on the same tab:
1. Check **ThetisLink extensions**

> ThetisLink uses TCI exclusively for radio control. The TCP/IP CAT server in Thetis does not need to be enabled for ThetisLink: it is only required if you want to connect a separate logging program or third-party CAT client to Thetis directly.

---

## Step 2: Configuring the ThetisLink Server (TL2)

### 2.1 Starting the ThetisLink Server

Copy `ThetisLink-Server.exe` to a folder on the Thetis PC. Double-click to start: no installation or administrator rights required.

The ThetisLink Server opens a GUI window where you configure everything. While there is no `thetislink-server.conf` yet, it starts **bare**: every device (Amplitec, tuners, SPE, RF2K-S, UltraBeam, rotor, DX cluster), the second receiver and all "open window at startup" boxes are off. So there is nothing to switch off: you only switch on what you have actually connected. The **language** on that first start follows the Windows display language if ThetisLink has it (NL/DE/FR), and English otherwise.

Nothing is written at startup: the config file appears the moment you click **Save & Start**. One thing is required before that: without a **password** the server will not start from the GUI. (A server started with command-line arguments needs one too: it reads the password from the saved settings and does not start without it.) It is the only setting you must fill in to be able to connect; see 2.6.

One server per PC: start a second ThetisLink Server on the same PC and it says that one is already open, and stops (v2.13.1).

### 2.2 Configuring the connection to Thetis

Enter the following in the ThetisLink Server GUI:

| Setting | Value | Notes |
|---------|-------|-------|
| **TCI** | `ws://127.0.0.1:40001` | TCI WebSocket address of Thetis |

If Thetis is running on the same PC (recommended), the default values are already correct, provided you set the Thetis TCI Server to `0.0.0.0:40001` (or `127.0.0.1:40001`) in step 1.1.

### 2.3 External devices (optional)

In the ThetisLink Server GUI you can connect external devices. Each device has an enable/disable checkbox: disabled devices retain their configuration but are not started.

| Device | Connection | Setting |
|--------|-----------|---------|
| Amplitec 6/2 antenna switch | Serial (USB) | COM port, 19200 baud |
| JC-4s / JC-3s antenna tuner (*) | USB-HID | Adafruit MCP2221A breakout (see below) |
| SPE Expert 1.3K-FA PA | Serial (USB) | COM port, 115200 baud |
| RF2K-S PA | HTTP REST | IP:port (e.g. `192.168.1.3:8080`) |
| UltraBeam RCU-06 antenna controller | Serial (USB) | COM port |
| EA7HG Visual Rotor | UDP | IP:port (e.g. `192.168.1.4:3010`) |
| PstRotator (outgoing) | UDP/XML | host:port of the PstRotator PC (e.g. `192.168.1.5:12000`) + local feedback port `12001`; supports any rotor model PstRotator itself drives |
| Yaesu G-1000DXC rotor (**) | USB-HID | Adafruit MCP2221A breakout in 5 V mode, BST82 gate switches on pin 1/2 + DAC on pin 3 + ADC via 1.8 k + 2.2 k divider on pin 4 |
| Yaesu FT-991A / FTX-1 | Serial (USB) | COM port (see below) |

> (*) The StockCorner JC-4s and JC-3s tuners do not have a standard serial interface. From v2.0.3 each tuner is driven via an **Adafruit MCP2221A USB-to-HID breakout** with a transistor stage on the grey "start" wire and a 1 MΩ + 1 MΩ voltage divider on the yellow "tune-status" wire. Up to six tuners are supported in parallel; each board receives a unique USB serial number that you program from the server status panel. The full wiring and UI flow is documented in the User Manual (`User-Manual-EN.md`). This is not an off-the-shelf product: contact for details.

> (**) From v2.1.0 the **Yaesu G-1000DXC** can also be driven directly from the ThetisLink server via an **Adafruit MCP2221A breakout in 5 V mode**, without EA7HG or any other controller software in the loop. The breakout carries two BST82 low-side switches (CW/CCW) plus a 5-bit DAC for the speed input and an ADC for position feedback through a 1.8 kΩ + 2.2 kΩ voltage divider (ratio 1.818): some G-1000DXC units reach ~7.3 V on pin 4 at 450°, so the previously-common 1.8 kΩ + 10 kΩ divider clips at the high angles. The rotor backend supports soft-start/soft-stop ramp, adaptive ADC poll (30 Hz during motion / 1 Hz at idle with a median filter rejecting mains ripple), a shortest-route option for rotors with an overlap range (`max_deg > 360°`) and a Park CCW / Park CW calibration wizard. Full hardware specs and wiring are in the User Manual (`User-Manual-EN.md`, section "Yaesu G-1000DXC via Adafruit MCP2221A"). This is also not an off-the-shelf product: contact for details.

> **The Morse paddle is the exception: it hangs on the CLIENT.** From v2.12.0 a
> paddle or straight key is read from an **Adafruit MCP2221A** breakout on the PC
> that runs the desktop client: not on the server. That is why it is not in the
> table above and not in the Server GUI. The pinout, the required resistor and the
> warning about more than one MCP2221A board in one PC are in the User Manual,
> section "Morse key: a paddle on an MCP2221A".

> **Rotor backend choice**: in the Server GUI under *Rotor → backend* choose between **EA7HG Visual Rotor**, **PstRotator (XML/UDP)** or **Yaesu G-1000DXC (MCP2221A)**. One at a time is active; the client panel (compass, GoTo, Stop) looks the same regardless: the choice only affects how the server talks to the rotor hardware. For PstRotator setup see the User Manual, section "Rotor backends → PstRotator (XML/UDP)".

#### Yaesu FT-991A / FTX-1 USB driver

The Yaesu FT-991A and FTX-1 use a **Silicon Labs CP210x** USB-to-serial chip. The driver can be downloaded at:

https://www.silabs.com/developer-tools/usb-to-uart-bridge-vcp-drivers

After installing the driver and connecting the Yaesu via USB, **two COM ports** will appear in Device Manager (e.g. COM5 and COM6). Select the **lowest** of the two: this is the CAT/serial port. The other port is for USB audio.

For Yaesu audio: in the ThetisLink Server GUI, select **USB Audio CODEC** as the audio device for the Yaesu device. The ThetisLink Server forwards this audio channel to all connected ThetisLink Clients. A second radio (e.g. FTX-1) may appear as **USB Audio Device**: pick the correct device per radio.

> **Important: disable Windows audio enhancements.** By default Windows applies "audio enhancements" (noise suppression / AGC) to recording devices. On the radio's USB audio device this makes constant band noise fade away after a few seconds with compression artifacts, as if an adaptive filter were applied. Disable it on the server PC:
>
> 1. Windows key → type `mmsys.cpl` → Enter.
> 2. **Recording** tab → select the radio's USB audio device (e.g. *Microphone (USB Audio CODEC)* for the FT-991A) → **Properties**.
> 3. **Enhancements** tab → tick **"Disable all enhancements"** → OK. (Windows 11: Settings → System → Sound → click the recording device → **Audio enhancements → Off**.)
> 4. Repeat for each connected radio audio device.
>
> Without this step the audio still sounds clear, but the noise disappears unnaturally. This is caused by Windows, not by ThetisLink.

> **Receive level of the radios.** Since 2.14.2 the server sets each radio's receive gain itself, so the desktop, the phone, the level bars and the recordings all hear the same. On the server screen, under *Configured devices*, each radio has a row **Yaesu N receive gain** with a slider in dB and the button **Set level**: tune the radio to a station, have a client listen to that radio, and press the button. The server listens for three seconds and sets the gain so the peaks land at -10 dB, where the audio of the radio software arrives. The slider fine-tunes it; **Default** goes back to the value for the radio's model. The gain is kept per server, because Windows and Linux deliver the same radio at different levels.
>
> Leave the operating system's own sound processing at its default and let ThetisLink set the level. The radio settings that help: the FT-991A at **107 SSB OUT LEVEL** **100**, and the same for the other modes you use (**046** AM, **075** FM, **073** DATA, **054** CW, **099** RTTY); for the FTX-1, **FTX-1 audio** in the server settings on the receiver you listen to (*Receiver 1 (left)* or *Receiver 2 (right)*) instead of *Both mixed*, for mixing costs 6 dB.

> **Two identically-named audio devices.** Two identical radios (e.g. 2× FT-991A) present their USB audio with the **same** name ("USB Audio CODEC"). Add a **`#N` suffix** to the audio name to select the N-th (1-based) device: `yaesu_audio=USB Audio CODEC#1` for radio 1, `yaesu2_audio=USB Audio CODEC#2` for radio 2. Without `#N` = the first device (unchanged behavior). If Windows already gives them distinct names (often a prefix like "2- USB Audio CODEC"), just use that name without `#`. The server startup log lists the device names under `Available audio input devices (N): [...]`.

### 2.4 Firewall

On first start, Windows Firewall will ask for permission. Allow **private network**.

The ThetisLink Server listens on **UDP port 4580** (QUIC). Through the relay no inbound port is needed; the server then makes outbound connections only (TCP and UDP 443). If the firewall prompt does not appear:

1. Windows Defender Firewall -> Advanced settings
2. Inbound rules -> New rule -> Program
3. Select `ThetisLink-Server.exe`
4. Allow on private network

### 2.5 Windows Defender exclusion

Windows Defender continuously scans `ThetisLink-Server.exe` because it is an unknown program. This wastes processing power unnecessarily. Exclude the folder from real-time scanning:

1. Windows Security -> Virus & threat protection -> Manage settings
2. Scroll to **Exclusions** -> Add or remove exclusions
3. Add a **Folder exclusion** for the folder containing `ThetisLink-Server.exe`

### 2.6 Password and 2FA

A password is **required**. The ThetisLink Server will not start without a valid password (minimum 8 characters, letters and digits), also when started with command-line arguments. Set the password in the ThetisLink Server GUI under **Security**. ThetisLink Clients must enter the same password to connect.

Authentication uses HMAC-SHA256 challenge-response: the password is never sent over the network. Brute-force protection is built in per ThetisLink Client.

**2FA (optional, recommended):** Below the password there is a **2FA (TOTP)** checkbox. When enabled, a QR code is displayed. Scan it with an authenticator app (Google Authenticator, Authy, Microsoft Authenticator, etc.). After scanning, the app generates a 6-digit code every 30 seconds.

When connecting, the ThetisLink Client first enters the password, after which a second input field appears for the 6-digit 2FA code. Without the code, connecting is not possible.

### 2.7 Configuration file

All settings live in `thetislink-server.conf` next to the exe. That file appears only when you click **Save & Start**; click it again to keep later changes.

---

### 2.8 Save and start

This is the step that actually starts the server, and nothing has been written to disk before it.

1. Fill in a password under **2.6**. Without one the server will not start and refuses every client.
2. Click **Save & Start**.

Only now does `thetislink-server.conf` appear next to the exe, and only now does the server accept connections. If all you have done is double-click the exe, the server is ready but not running, so do not move on to step 3 before doing this.

Later changes to the server settings are kept by clicking **Save & Start** again.

### 2.9 Server and client on Linux (a download since v2.14.1, in development)

The server and the desktop client also run on Linux. Since v2.14.1 there is a package per architecture beside the ZIP on
the Releases page: `ThetisLink-2.15.0-linux-x86_64.tar.gz` for a PC and `ThetisLink-2.15.0-linux-aarch64.tar.gz` for
64-bit ARM, such as a Raspberry Pi 4 or 5 with the 64-bit system (`uname -m` says `aarch64`; on a 32-bit system the
programs do not start). They need glibc 2.35 or newer: Ubuntu 22.04, Debian 12, Raspberry Pi OS 12 (64-bit) or newer.
Download the package with the browser on the machine itself, or copy it there.

```
tar xzf ThetisLink-2.15.0-linux-aarch64.tar.gz
cd ThetisLink-2.15.0-linux-aarch64
./ThetisLink-Server
```

Unpack it where you can write: each program keeps its settings in a file next to itself. The server without options
opens its settings window (2.4 to 2.8 apply as on Windows), so its first start needs a screen (X11 or Wayland); the
client always does. Started with options (`--tci <host:port>`, without a window) the server takes its settings from
the command line and uses only the password, the 2FA key and the relay settings from its saved file; to run with what
you set in the window, start it without options. Serial ports (radio, amplifier, rotator) are open only to the group `dialout`:
`sudo usermod -aG dialout $USER`, then log out and in again. The `README.txt` in the package names the libraries the
programs use; a desktop Linux has all of them. A control panel (MasterHub, Streonor S6 Mini, Stream Dock N4 Pro) on the
desktop client needs a udev rule once; the `README.txt` gives it.

You can also build them yourself from source (it is in the public repository, see the README) with Rust:
`cargo build --release --bin ThetisLink-Server --bin ThetisLink-Client`. Among other things this needs `pkg-config`, a
C compiler and the development packages of ALSA and libudev; Opus through `pkg-config`, or else it builds Opus
itself and then CMake is needed too. This list has not been checked on a bare machine.

The releases are built with Rust 1.93.1. `tools/build-linux.sh` in the public repository builds the way the releases
are built: Opus always from its own source, and checks on what comes out. Its first lines say what it needs.

Thetis does not run on Linux. On Linux the server works together with **hpsdr-rs** (which it can on Windows too), a TCI server for HPSDR radios by
another author. hpsdr-rs works stably with ThetisLink from version 0.19.0: receiving, transmitting, the spectrum, the
volume and controlling the radio. Not everything ThetisLink can do with Thetis can be done with hpsdr-rs yet. hpsdr-rs reports a single transmit profile
(`Default`), so there is nothing to choose: the sound of your transmit signal (EQ, compressor) is set in hpsdr-rs
itself. It does not answer the volume of RX2.

What differs from Windows:

- Rebooting and shutting down the PC remotely are refused, with a line in the log.
- A stop from the system (SIGTERM, SIGINT, SIGHUP, for example from systemd) closes the server's window as its close
  button does: the PTT is released and the radios are put back (v2.15.0). A server started with options has no window;
  it does the same on a SIGTERM (`systemctl stop`) or Ctrl+C, but not on a SIGHUP.
- Serial ports are listed under their lasting name from `/dev/serial/by-id`, so they stay the same after a reboot.
- Finding and starting Thetis happens on Windows only.

## Step 3: Installing the ThetisLink Desktop Client (Windows)

> The ThetisLink Desktop Client is there for Windows, and since v2.14.1 as a Linux package (see 2.9, still in development). A macOS build (Intel) has been experimentally tested but is not included in the distribution.

### 3.1 Installation

Copy `ThetisLink-Client.exe` to a folder on the Desktop Client PC. No installation required.

### 3.2 First launch: guided setup wizard

On the very first start, ThetisLink shows a 4-step **setup wizard**. Subsequent starts skip the wizard automatically and bring you straight to the regular UI.

1. **Find the server.** Servers on the same WiFi/LAN appear automatically in a "Found" dropdown (mDNS / Bonjour discovery). Pick yours, or type the address manually as `<server-IP>:4580` (e.g. `192.168.1.2:4580`).
2. **Enter the password** (see step 2.6). A "Show" checkbox toggles plain-text visibility.
3. **2FA code**: only when the server requires it. Enter the 6-digit code from your authenticator app.
4. **Connected.** Click *Done* to land on the regular UI.

If a step fails, ThetisLink shows a specific error (e.g. "Wrong password", "Server name not found", "Thetis is not running on the server PC") and sends you back to the right step. You can also click **Skip wizard** in the top-right to jump straight to the manual connect form.

If the ThetisLink Server and Desktop Client run on the same PC: use `127.0.0.1:4580`.

> On the first connection it may take a moment on both sides before everything is ready: the Server needs to establish the TCI connection with Thetis and initialise all external devices. This is a one-time delay; subsequent connections are immediate.

The wizard can be re-launched any time via the **Wizard** button on the Server tab.

### 3.3 Configuration

Settings are automatically saved in `thetislink-client.conf` next to the exe:
- Server address, volumes, TX gain, AGC
- Spectrum settings (ref, range, zoom, contrast per band)
- Band memories
- TX profiles
- MIDI mappings
- `language=en`, `nl`, `de` or `fr`: the language of the whole user interface (a first start takes the system's language if it is one of these, otherwise en)
- `successful_connects=N`: first-run wizard counter. Wizard is shown when this is `0` or missing. Delete this line (or set it to `0`) to force the wizard on next launch.

### 3.4 Server tab: server status at a glance

The Server tab in the client shows live connection state, audio level bars per channel, and a **Re-run setup wizard** (small "Wizard" button, top-right of the Server-address row). Use it to reconfigure without wiping config.

When the server itself runs on the Thetis PC, its window has two tabs: **Status** (compact server-state panel: bind address, Thetis TCI link, active clients with RTT/loss/jitter, audio routing chips, recent connect attempts, configured devices) and **Logs**. The Status panel is the fastest way to answer support questions like *"is the server listening?"* or *"did my connect attempt arrive?"*: a screenshot of it usually covers 80% of the diagnosis.

---

## Step 4: Installing the ThetisLink Android Client

### 4.1 Installing the APK

> **Your device has to be 64-bit (arm64).** If the install ends in "app not
> installed" or "not compatible with this device", that is why: the app carries a
> 64-bit library only. Since v2.12.0 Android refuses the install up front; before
> that it installed and the app fell over on the first tap without saying
> anything useful. Your device's architecture is under the processor or system
> information in Settings.

**Via file manager:**
1. Copy `ThetisLink-2.15.0.apk` to your phone (USB, email, or cloud)
2. Open the APK file on the phone
3. Allow "Install from unknown sources" if prompted
4. Install

**Via ADB** (with USB debugging enabled):
```
adb install ThetisLink-2.15.0.apk
```

### 4.2 Connecting: guided setup wizard

The Android app shows the same 4-step **setup wizard** on first launch (Find server → Password → 2FA → Connected). On the same WiFi the Server is auto-discovered via mDNS (Bonjour) and appears in a *Choose discovered server* dropdown: no IP typing needed. The system back-button moves to the previous wizard step; on step 1 it asks to skip to the manual form.

Subsequent launches go straight to the regular UI. To re-run the wizard later, tap the **Wizard** button on the Radio screen (next to *Settings / MIDI / About*).

Allow microphone access when prompted on first launch.

### 4.3 Bluetooth headset

The ThetisLink Android Client automatically detects connected Bluetooth headsets. After pairing a BT headset, it is automatically used for audio in/out.

### 4.4 Bluetooth PTT button

There are two kinds, and they are set up differently.

**A BLE transmit button (YPC21 / PTT-Z01 and the same class), recommended.** Do **not** pair this one in the Android Bluetooth settings: ThetisLink connects to it itself. Open **Settings > BT PTT button** in the app, tap **Choose button**, and press the button once to wake it so it appears in the list. From then on the app reconnects on its own, including after the button has been out of range or the phone's Bluetooth has been off. Because ThetisLink holds the connection rather than the touch system, the button also works while the screen is locked, and when it drops out of range the transmitter is released instead of being left keyed. Needs Android 12 or newer.

**A shutter-style button (e.g. ZL-01).** These present themselves to Android as an external one-button touch device. Pair them in the Android Bluetooth settings; ThetisLink then recognises the press as PTT. This kind only works while the screen is awake: Android delivers touch events to a wakeful screen only.

---

## Operation

After a successful connection, ThetisLink is ready to use. See the **User Manual** (`User-Manual-EN.md`) for:

- Audio, PTT and frequency control
- Spectrum and waterfall operation
- External devices (Amplitec, UltraBeam, SPE, RF2K, Yaesu, Rotor)
- MIDI controller configuration
- Diversity reception and DX Cluster
- Macros and naming conventions

---

## Network

### Local-network discovery (mDNS)

Clients on the same WiFi/LAN automatically find the server via mDNS
(Bonjour / Avahi): no IP address typing required. The "Found:" dropdown
in the desktop client and the "Choose discovered server" list in the
Android app populate within ~1 second of opening the connect screen.

If you run **multiple ThetisLink servers** on the same network, set a
human-readable label in `thetislink-server.conf` so the dropdown
distinguishes them:

```
friendly_name=Shack PC
```

Without `friendly_name` the OS hostname is used as the label. Manual IP
entry remains available for cross-subnet, VPN, and internet scenarios
where mDNS does not reach.

The Android app requires the `CHANGE_WIFI_MULTICAST_STATE` permission
for mDNS scanning. This is a *normal* Android permission, granted
automatically at install: no runtime prompt.

### Bandwidth

| Situation | Bandwidth |
|-----------|-----------|
| Audio only | ~50 kbps |
| Audio + spectrum | ~500 kbps |

### Latency

The lower the network latency, the better the experience: especially for PTT and audio.

| Network | Expectation |
|---------|-------------|
| LAN / home WiFi | Excellent (< 5 ms) |
| 4G/5G mobile | Good (adaptive jitter buffer adjusts) |
| Internet with port forwarding (D) or direct found through the relay (D+R) | Good, depending on route |
| Through the relay (R) | Good; a detour via the VPS |
| Through the relay over TCP (R (TCP)) | Usable; more delay, an occasional hiccup |

### Using via internet (port forwarding)

To use ThetisLink from outside your home network, your router must forward traffic to the ThetisLink Server PC:

1. Log in to your router (usually `192.168.1.1` or `192.168.178.1` in the browser)
2. Find the **port forwarding** setting (sometimes called "NAT", "virtual server" or "port redirect")
3. Create a rule:
   - **Protocol:** UDP
   - **External port:** 4580
   - **Internal port:** 4580
   - **Internal IP address:** the IP of the ThetisLink Server PC (e.g. `192.168.1.2`)
4. Save and restart the router if necessary

In the ThetisLink Client, use your **public IP address** as the ThetisLink Server address. You can find your public IP at e.g. whatismyip.com. If your IP address changes frequently, you can use a DynDNS service (e.g. No-IP, DuckDNS) so you always connect via the same hostname.

> **Security:** A password is always required (see step 2.6). When using over the internet, 2FA (TOTP) is strongly recommended as an additional security layer. Consider as an alternative a VPN solution (e.g. WireGuard) so that the ThetisLink Server PC is not directly exposed to the internet.

### Using via internet with the relay (v2.4.0, recommended for CGNAT / no port forward)

Port forwarding only works if you have your own public IP address and can change your router. If you have **CGNAT** (many fibre and 4G/5G providers give no public IP) or no access to the router, use the **relay** instead. Both the server (station) and the client then connect **outbound** to a relay server on a VPS: nothing incoming needs to be forwarded. See the user manual, section [Internet remote via relay], for how it works; the setup steps are below.

> **Want to try the relay without hosting your own?** For the first users who would like to try it out, PA3GHM can (on request and while slots last) temporarily add you to a test relay. Note this is a **temporary server with a limited number of slots**, so there is no guarantee of availability or continuity. Ask PA3GHM at **pa3ghm@gmail.com** or via [QRZ.com](https://www.qrz.com/db/PA3GHM): a no is a valid answer, and PA3GHM may also decide to stop the service. Otherwise, host your own with the steps below.

**A. Hosting the relay (one-time, on a VPS)**

The relay is not a ready-made download but source code + Docker. On a Linux VPS with Docker:

1. Put the relay source on the VPS (clone the repo or extract `thetislink-relay-source.tar.gz`).
2. Copy `.env.example` to `.env` and fill in: a **station key** (the token shared by the station and the client) and your **domain name** for Caddy/TLS.
3. Start: `docker compose up -d --build`. This starts the relay and Caddy; Caddy automatically obtains a TLS certificate for your domain. The admin password for the dashboard is set once inside the container (`set-admin-password`, see `DEPLOY-wss.md`).
4. The relay then listens on **port 443**: TCP for wss (sign-in, chat, and the emergency route when UDP is blocked) and UDP for the QUIC connection itself.

> The full VPS recipe (domain, Caddy, ports, updating) is in `thetislink-relay/DEPLOY-wss.md`. The `.env` file holds secrets and must **never** be made public or committed to a repository.

**A2. Chat and problem reports alongside it (optional, since v2.9.0)**

A second container can run beside the relay, holding the chat and the report
postbox. It is not needed for the relay to work: without the chat service clients
show no chat entrance and everything else carries on as before. The source is in
`thetislink-chat/` and it belongs in the same `docker-compose.yml` as the relay,
so a chat update cannot take the relay down with it.

To run it: clone the repository (the relay source package does not carry the chat),
and in `.env` uncomment `COMPOSE_PROFILES=chat` and set `THETISLINK_CHAT_KEYS` to a
long random key; then `docker compose up -d --build`. Because the relay then gets the
chat key too, compose recreates the relay container once: stations and clients drop off
for a few seconds and connect again by themselves. If you do not want it, skip this:
without the profile the chat is not started.

To switch the chat off later: `docker compose stop thetislink-chat` and
`docker compose rm -f thetislink-chat`, take `COMPOSE_PROFILES=chat` and
`THETISLINK_CHAT_KEYS` out of `.env` again (with the key left in, the relay keeps
offering a chat), and run `docker compose up -d`; the relay restarts once more.


**B. Pointing the station (ThetisLink Server) at the relay**

In the server settings GUI, the **"Relay"** block:

1. Tick **"Enable outbound relay monitor"**.
2. **Relay URL:** the address of your relay (e.g. `wss://your-relay.duckdns.org`, through Caddy).
3. **Station name:** a name for this station (e.g. `home`): the client and station must use exactly the same name.
4. **Relay token:** the station key from the relay `.env`.
5. Restart the server; the **"Relay:"** field in the status panel shows the connection state.
6. Optional: switch off **"Allow direct connections"** if everyone should come in through the relay (your home address then stays out of sight of guests).

**C. Pointing the client at the relay**

In the desktop client, Server tab, the collapsible **"Relay connection"** block:

1. Tick **"Connect via relay"**.
2. **Relay URL:** the same relay address as the station.
3. **Station name:** exactly the same station name as the station.
4. **Token:** the same station key.
5. Restart the client. On Android the same fields are in the settings.

As long as the station and client are logged in to the relay with the same name and token, you operate everything just like a direct connection. The app shows which way the connection takes (R, D+R, L+R, ...). If your network lets no UDP through, the connection moves to an emergency route over TCP by itself (R (TCP)): see the user manual.

**D. Relay dashboard (administration)**

The admin password (set with `set-admin-password`, see A) grants access to the relay's web dashboard (behind TLS): device/station management with per-device usage/quota, and a **"Backup DB"** button to download a consistent copy of the database.

---

## Troubleshooting (installation and connection)

| Problem | Solution |
|---------|----------|
| No audio after connect | Check that the Thetis TCI Server is active (Setup -> Serial/Network/Midi CAT -> Network) and the Bind IP:Port field is set to `0.0.0.0:40001` or `127.0.0.1:40001` |
| Frequency does not change | Check that the Thetis TCI Server is enabled (Setup -> Serial/Network/Midi CAT -> Network, port 40001) and the address in the ThetisLink Server GUI matches (default `ws://127.0.0.1:40001`) |
| ThetisLink Client cannot connect | Firewall is blocking UDP 4580: check firewall rules on the ThetisLink Server PC. Do server and client run the same version? A program from before 2.13 does not connect to 2.13 and reports only "Server not reachable" |
| Disconnect after a few seconds | Unstable WiFi or firewall block. Check loss% at the bottom of the ThetisLink Client |
| Spectrum shows nothing | The Thetis TCI Server must be active. Also check the TCI port in the ThetisLink Server GUI |
| External devices not responding | Check COM port setting in the ThetisLink Server GUI and whether the device is powered on |
| Rotor offline | Check IP:port in the ThetisLink Server GUI. Visual Rotor software must not be running at the same time |
| Yaesu not responding | Check COM port in the ThetisLink Server GUI. Make sure no other program is using the COM port |
| Yaesu noise fades / compression artifacts | Disable Windows "audio enhancements" on the radio's USB recording device (`mmsys.cpl` → Recording → Properties → Enhancements → disable all). See §2.3 |
| APK will not install | Allow "unknown sources" in Android settings |

For problems during use, see the User Manual (`User-Manual-EN.md`).

---

## Remote management (headless ThetisLink Server PC setup)

For an unattended Thetis + ThetisLink Server PC managed remotely via ThetisLink.

> **Note:** Automatic login without a password is only appropriate if the PC is physically secured (e.g. in a locked shack) and preferably on a separate network segment. Do not do this on a PC that is publicly accessible or on a shared network without trust.

### Automatic login (without password)

1. Open PowerShell as Administrator:
   ```powershell
   reg add "HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\PasswordLess\Device" /v DevicePasswordLessBuildVersion /t REG_DWORD /d 0 /f
   ```
2. Run `netplwiz` (Win+R -> `netplwiz`)
3. Uncheck **"Users must enter a user name and password to use this computer"** -> OK
4. Enter your **account password** (twice): **not** your PIN!
   - For a Microsoft account: your Microsoft password
   - For a domain account: your domain password
   - The Windows Hello PIN does not work here

**Note:** If two identical users appear on the login screen after this step, open `netplwiz` again, select the duplicate and click Remove.

### Auto-starting ThetisLink Server

Place a shortcut to `ThetisLink-Server.exe` in the Startup folder:
```
Win+R -> shell:startup -> paste shortcut
```

### Remote reboot and shutdown via ThetisLink

The Server tab of the client has a **Remote Reboot / Shutdown** button. Both choices act on the **Windows PC that the ThetisLink Server runs on**: not on the ThetisLink Server itself, and not on Thetis. The machine really does shut down or restart, and the connection drops.

**Shutdown works straight away; reboot needs one-time preparation.** Shutdown is executed by the server directly. Reboot goes through a Windows scheduled task that you have to create yourself. If that task does not exist, pressing **reboot** does *nothing visible*: no error appears and the client stays connected.

#### Creating the task, once

Open PowerShell **as Administrator**: without elevation, `/ru SYSTEM` fails with "Access is denied":

```powershell
schtasks /create /tn "ThetisLinkReboot" /tr "shutdown /r /t 5 /f" /sc once /st 00:00 /ru SYSTEM /rl HIGHEST /f
```

| Flag | Meaning |
|------|---------|
| `/tn "ThetisLinkReboot"` | The name the server looks for. Spell it exactly like this or it will not be found. |
| `/tr "shutdown /r /t 5 /f"` | What the task does: restart, after 5 seconds, forced. |
| `/sc once /st 00:00` | A one-off schedule. The task never runs by itself: only the server starts it. |
| `/ru SYSTEM` | Runs as SYSTEM, so it also works when nobody is logged in. |
| `/rl HIGHEST` | Highest privileges; required to be allowed to restart. |
| `/f` | Overwrites an existing task of the same name without asking. |

#### Checking that the task exists

```powershell
schtasks /query /tn "ThetisLinkReboot"
```

If this returns `ERROR: The system cannot find the file specified`, the task does not exist and the reboot button will do nothing.

Testing without the client: note that the PC really will restart 5 seconds later:

```powershell
schtasks /run /tn "ThetisLinkReboot"
```

Changed your mind: `shutdown /a` within those five seconds cancels it.

#### What the server log shows

On a reboot request the server writes two lines:

```
Client requested remote reboot
schtasks exit=... stdout=... stderr=...
```

Exit code 0 with a SUCCESS message means the task was started. If `stderr` says the system cannot find the file specified, the task is missing or carries a different name.

#### Removing the task

```powershell
schtasks /delete /tn "ThetisLinkReboot" /f
```

After that, only shutdown still works.

### SSH access (for file management via WinSCP)

Install OpenSSH Server on the ThetisLink Server PC:

1. **Settings -> Apps -> Optional features -> Add a feature** -> search for "OpenSSH Server" -> Install
2. Start the service (PowerShell as Administrator):
   ```powershell
   Start-Service sshd
   Set-Service -Name sshd -StartupType 'Automatic'
   ```
3. Connect via WinSCP on port 22 with your Windows username and password

---

## Verification

Verify the integrity of the files:

**Linux/macOS/Git Bash:**
```
sha256sum -c --ignore-missing SHA256SUMS.txt
```

`SHA256SUMS.txt` also lists the two Linux packages, which are separate downloads. `--ignore-missing` skips them when
you did not download them; the PowerShell check below reports them as `MISSING`, which is then expected.

**PowerShell (Windows):**
```powershell
Get-Content SHA256SUMS.txt | ForEach-Object {
    if ($_ -match '^([0-9a-f]{64}) +\*?(.+)$') {
        $expected = $Matches[1]; $file = $Matches[2]
        if (-not (Test-Path -LiteralPath $file)) { "$file MISSING"; return }
        $actual = (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLower()
        if ($actual -eq $expected) { "$file OK" } else { "$file FAILED" }
    }
}
```
