// SPDX-License-Identifier: GPL-2.0-or-later
//
//! Building a problem report: the log tail and the settings, cleaned before they
//! leave the machine.
//!
//! Two different mechanisms, and the difference is the whole design:
//!
//! - **the log gets a denylist.** Nobody can enumerate what a log line contains,
//!   so patterns are all there is.
//! - **the settings get an allowlist.** Those keys *are* enumerable, so only what
//!   is named travels. That matters because the settings file holds `password`,
//!   `totp_secret` and `relay_token` - and the failure modes are not comparable.
//!   A setting added next year would be shipped silently by a denylist and
//!   withheld silently by an allowlist. One costs a question, the other costs the
//!   relay.
//!
//! Everything here fails closed. If the redaction cannot do its work, nothing is
//! sent and the user is told - never a raw log as a fallback.

/// How much of the tail to take. Enough to cover what just went wrong, far below
/// anything the postbox refuses.
/// How much of a log a report carries.
///
/// Two hundred kilobytes was chosen against a postbox that accepted half a
/// megabyte per report. With that ceiling now at four megabytes, the tail was
/// the binding limit and the wrong one: a fault that began an hour before
/// somebody pressed the button had already scrolled out, and the log then shows
/// the symptom without its cause. A megabyte is hours on a normal station and
/// still a quarter of what a report may weigh.
pub const LOG_TAIL_BYTES: u64 = 1024 * 1024;

/// How long a client waits for the server's report, from the ask and again from the
/// first part. The server paces its parts to be done well within it.
pub const SERVER_REPORT_WAIT: std::time::Duration = std::time::Duration::from_secs(20);
/// The most parts a client takes, and so the most a server makes.
pub const SERVER_REPORT_MAX_PARTS: usize = 4096;

/// Settings that never travel, whatever else says otherwise.
///
/// Checked first and it wins outright. A name matching one of these is refused
/// even if it also matches a safe family below, so a key called
/// `spectrum_secret_key` cannot slip through on the strength of its prefix.
const NEVER_SEND: &[&str] = &[
    "password", "secret", "token", "key", "url", "instance", "credential", "auth",
];

/// Families of settings that are safe to send, by prefix.
///
/// Per family rather than per name, because naming all hundred and fifty-odd
/// individually was unmaintainable and - worse - the first attempt was written
/// from the server's key names while this reads the client's file, so nine of a
/// hundred and sixty-five got through and a report explained nothing.
///
/// This is still an allowlist: a key that matches no family stays home, so
/// something added next year is withheld rather than shipped. What the families
/// buy is that a new `vrx3_volume` is useful immediately instead of needing this
/// list edited first.
const SAFE_PREFIXES: &[&str] = &[
    // The client's file.
    "spectrum_", "rx1_", "rx2_", "vrx1_", "vrx2_", "band_mem_", "midi_", "collapse_",
    "popout_", "layout_", "yaesu_", "yaesu2_", "catsync_", "amplitec_", "ub_", "mem",
    "thetis_", "relay_", "audio_", "mic_", "meter_", "auto_ref", "full_spectrum",
    "bw_", "device_", "input_", "output_", "vrx_", "waterfall_", "wf_", "window_",
    // The server's file: the accessories are where its problems live, and
    // "my rotor will not turn" is unanswerable without them.
    "rotor", "tuner", "spe_", "ultrabeam_", "rf2k_", "pstrotator_", "mcp2221_",
    "dxcluster_", "main_", "totp_enabled",
];

/// Individual settings outside any family that are worth having.
const SAFE_EXACT: &[&str] = &[
    "language", "theme", "theme_custom", "ui_zoom", "volume", "local_volume", "play_volume",
    "tx_gain", "vfo_a_volume", "vfo_b_volume", "ptt_toggle", "server", "successful_connects",
    "agc_enabled", "main_window_pos", "chat_open",
    // The server's own.
    "tci", "autostart", "active_pa",
];

fn setting_allowed(key: &str) -> bool {
    let k = key.to_ascii_lowercase();
    // The veto first, so nothing below can override it.
    if NEVER_SEND.iter().any(|bad| k.contains(bad)) {
        return false;
    }
    SAFE_EXACT.contains(&k.as_str()) || SAFE_PREFIXES.iter().any(|p| k.starts_with(p))
}

#[derive(Debug, PartialEq, Eq)]
pub enum DiagnoseError {
    /// No log to send. Not a failure of redaction, but there is nothing to do.
    NoLog(String),
    /// The redaction could not be trusted, so nothing was produced. Never falls
    /// back to sending the raw text.
    Unsafe(String),
}

impl std::fmt::Display for DiagnoseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DiagnoseError::NoLog(p) => write!(f, "no log file found at {p}"),
            DiagnoseError::Unsafe(why) => write!(f, "nothing was sent: {why}"),
        }
    }
}

/// The optional attachment: settings and the tail of the log, cleaned.
///
/// Optional on purpose. The report itself is what the operator writes; this is
/// evidence they choose to add, so it is built only once they ask for it and a
/// failure here costs them the attachment, never the report.
pub fn build_attachment(
    log_path: &str,
    settings_path: &str,
    relay_url: &str,
) -> Result<String, DiagnoseError> {
    let host = relay_host(relay_url);
    // A relay is configured but its host cannot be worked out: the one thing
    // that must never travel is then unknown, so nothing goes.
    if !relay_url.trim().is_empty() && host.is_none() {
        return Err(DiagnoseError::Unsafe(
            "the relay address could not be read, so it could not be removed".to_string(),
        ));
    }

    let raw = read_tail(log_path).ok_or_else(|| DiagnoseError::NoLog(log_path.to_string()))?;
    let settings = match std::fs::read_to_string(settings_path) {
        Ok(text) => text,
        // Settings are helpful, not essential. A missing file is worth saying so
        // in the report rather than failing the whole thing.
        Err(_) => String::new(),
    };
    build_attachment_from_text(&raw, &settings, relay_url)
}

/// The attachment, with the previous run's log after it when there is one.
///
/// The server keeps one run back beside its log; after a restart that is the
/// run the trouble was in (build 27). Cleaned by the same rules and the same
/// hosts as the current log. Half the tail, so a client log, a server log and
/// this one together stay well under what a report may weigh. A previous log
/// that is not there is no error: a first start has none.
pub fn build_attachment_with_previous(
    log_path: &str,
    previous_log_path: Option<&str>,
    settings_path: &str,
    relay_url: &str,
) -> Result<String, DiagnoseError> {
    let mut out = build_attachment(log_path, settings_path, relay_url)?;
    if let Some(previous) = previous_log_path.and_then(read_tail) {
        let settings = std::fs::read_to_string(settings_path).unwrap_or_default();
        out.push_str(&previous_section(&previous, &settings, relay_url));
    }
    Ok(out)
}

/// The previous run's log as a section of the attachment, cleaned.
fn previous_section(raw_previous: &str, raw_settings: &str, relay_url: &str) -> String {
    let (relay, own) = report_hosts(relay_url, raw_settings);
    let hosts = hosts_to_hide(&relay, &own);
    let max = (LOG_TAIL_BYTES / 2) as usize;
    format!(
        "\n--- the previous run's log (last {} kB, cleaned) ---\n{}",
        max / 1024,
        redact(tail_of(raw_previous, max), &hosts)
    )
}

/// The two hosts a report hides: the relay's, and the station's own from the
/// settings. One place, so the current log and the previous one are cleaned
/// alike.
fn report_hosts(relay_url: &str, raw_settings: &str) -> (Option<String>, Option<String>) {
    (relay_host(relay_url), server_host(raw_settings))
}

fn hosts_to_hide<'a>(relay: &'a Option<String>, own: &'a Option<String>) -> Vec<(&'a str, &'static str)> {
    let mut hosts = Vec::new();
    if let Some(h) = relay.as_deref() {
        hosts.push((h, "<relay>"));
    }
    if let Some(h) = own.as_deref() {
        hosts.push((h, "<server>"));
    }
    hosts
}

/// The same attachment, for a platform that has neither file to point at.
///
/// Android keeps its log in the system log and its settings in the framework's
/// own preferences, so both arrive as text the app already holds. Cleaning them
/// is the same job with the same rules, and it must stay the same job: two
/// redactors would be one redactor and one that quietly falls behind.
///
/// An empty settings text is said rather than left blank, exactly as a missing
/// file is - a report that explains little should not be mistaken for one that
/// arrived damaged.
pub fn build_attachment_from_text(
    raw_log: &str,
    raw_settings: &str,
    relay_url: &str,
) -> Result<String, DiagnoseError> {
    // The station's own address comes out of the settings on their way past.
    // With no settings there is no name to hide - and no `server=` line to
    // leak either, so the two absences cancel. The log can still mention it,
    // which is said in the attachment rather than left to be discovered.
    let (host, own) = report_hosts(relay_url, raw_settings);
    if !relay_url.trim().is_empty() && host.is_none() {
        return Err(DiagnoseError::Unsafe(
            "the relay address could not be read, so it could not be removed".to_string(),
        ));
    }
    let hosts = hosts_to_hide(&host, &own);
    // The tail, and only the tail: the same ceiling a file gets, so a chatty
    // platform cannot turn a report into a transfer.
    let tail = tail_of(raw_log, LOG_TAIL_BYTES as usize);
    let log = redact(tail, &hosts);
    let settings = if raw_settings.trim().is_empty() {
        "(no settings were available)".to_string()
    } else {
        allowed_settings(raw_settings, &hosts)
    };
    Ok(format!(
        "--- settings ---\n{settings}\n--- log (last {} kB, cleaned) ---\n{log}",
        LOG_TAIL_BYTES / 1024
    ))
}

/// The last `max` bytes of a text, cut at a line boundary so the first line of
/// the attachment is a whole line rather than half of one.
fn tail_of(text: &str, max: usize) -> &str {
    if text.len() <= max {
        return text;
    }
    let start = text.len() - max;
    match text[start..].find('\n') {
        Some(i) => &text[start + i + 1..],
        None => &text[start..],
    }
}

/// The report: what the operator says is wrong, with the attachment if they
/// chose to add one.
///
/// The description leads because it is the part only they can supply. A log
/// without it is a puzzle with no picture on the box, and an attachment is
/// evidence for a story that has to be told first.
///
/// Kept apart from `build_attachment` on purpose: the attachment is read from
/// disk once and then shown, and what is sent has to be what was on screen.
/// Rebuilding it at send time would re-read a log that has moved
/// on since.
///
/// The description is redacted with the same rules as the log. Not to police
/// what somebody writes about their own problem, but because the relay host is
/// refused at the far end: a description mentioning it would come back as
/// "please update the client", which explains nothing to the person who typed it.
pub fn describe(
    note: &str,
    relay_url: &str,
    version: &str,
    platform: &str,
    attachment: Option<&str>,
) -> String {
    // Only the relay here. The station's own address is not known at this
    // point - it comes from the settings, and a report may carry none - and
    // the operator writing their own address in their own sentence is a
    // different thing from a log line carrying it without them noticing.
    let relay = relay_host(relay_url);
    let hosts: Vec<(&str, &str)> = match relay.as_deref() {
        Some(h) => vec![(h, "<relay>")],
        None => Vec::new(),
    };
    let note = redact(note.trim(), &hosts);
    let mut out = format!("--- what is wrong ---\n{note}\n\nThetisLink {version} on {platform}\n");
    match attachment {
        Some(a) => {
            out.push('\n');
            out.push_str(a);
        }
        // Said rather than left blank, so a report that explains little is not
        // mistaken for one that arrived damaged.
        None => out.push_str("\n(no log or settings were attached)\n"),
    }
    out
}

/// What a report holds of the other side: the server's log on a client, and
/// on the server no client at all. Both are wanted for a good report - a fault
/// is mostly read in the two logs side by side - so a report says which of the
/// two it carries and why the other is missing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OtherSide<'a> {
    /// The server's log arrived; already cleaned on the server itself.
    ServerLog(&'a str),
    /// Asked for, and only `have` of `parts` parts arrived.
    ServerLogIncomplete { have: u16, parts: u16 },
    /// The reporter left the server's log out.
    ServerLogLeftOut,
    /// A client that was not connected to a server.
    NoServer,
    /// Sent from the server's own window: no client's log comes along.
    FromTheServer,
}

impl OtherSide<'_> {
    /// Whether the report carries both sides. A front end asks before sending
    /// when it does not, and the server says beforehand that it cannot.
    pub fn complete(&self) -> bool {
        matches!(self, OtherSide::ServerLog(_))
    }
}

/// What a report holds of the other side, from what a report form knows: one
/// rule for the desktop, the server's window and the phone.
///
/// `connected` is a link to a server now, `text` the server's log as far as it
/// arrived, `failed` how a transfer ended that did not bring it: (arrived,
/// expected). Text that arrived counts even if the link dropped afterwards.
pub fn other_side<'a>(
    this_is_the_server: bool,
    attach_server: bool,
    connected: bool,
    text: Option<&'a str>,
    failed: Option<(u16, u16)>,
) -> OtherSide<'a> {
    if this_is_the_server {
        return OtherSide::FromTheServer;
    }
    if !attach_server {
        return if connected || text.is_some() { OtherSide::ServerLogLeftOut } else { OtherSide::NoServer };
    }
    match (text, connected) {
        (Some(t), _) => OtherSide::ServerLog(t),
        (None, false) if failed.is_none() => OtherSide::NoServer,
        (None, _) => {
            let (have, parts) = failed.unwrap_or((0, 0));
            OtherSide::ServerLogIncomplete { have, parts }
        }
    }
}

/// Add what the report holds of the other side to `report` (from [`describe`]).
///
/// Appended rather than merged: two machines, two logs, and which line came
/// from where is the first thing anybody reading this needs to know. A missing
/// log is written down too, with the reason: a report that says nothing about
/// it reads as if nobody thought of it.
pub fn add_other_side(report: &mut String, other: OtherSide) {
    match other {
        OtherSide::ServerLog(t) => {
            report.push_str("\n\n--- the server, on its own machine ---\n");
            report.push_str(t);
        }
        OtherSide::ServerLogIncomplete { have, parts } => report.push_str(&format!(
            "\n\n--- the server's log was requested but did not arrive ({have} of {parts} parts) ---\n"
        )),
        OtherSide::ServerLogLeftOut => {
            report.push_str("\n\n--- the server's log was left out by the reporter ---\n")
        }
        OtherSide::NoServer => {
            report.push_str("\n\n--- not connected to a server: the server's log is not included ---\n")
        }
        OtherSide::FromTheServer => {
            report.push_str("\n\n--- sent from the server: no client's log is included ---\n")
        }
    }
}

/// The station's own server address, taken from the settings being attached.
///
/// Derived here rather than passed in, and that is the point: every caller
/// already hands over the settings, so there is no way to build an attachment
/// while forgetting to say which host to hide. A parameter would have to be
/// remembered by the desktop client, the server's own GUI and Android alike,
/// and the one that forgot would leak silently.
///
/// An IP was never the problem - those go as `<ip>` like any other. A station
/// reachable under a name is: `mystation.duckdns.org` is a house, it is not a
/// number, and nothing in the denylist recognised it (2026-08-15).
pub fn server_host(settings: &str) -> Option<String> {
    settings
        .lines()
        .filter_map(|l| l.split_once('='))
        .find(|(k, _)| SERVER_KEYS.iter().any(|n| k.trim().eq_ignore_ascii_case(n)))
        .and_then(|(_, v)| relay_host(v))
        .filter(|h| !h.chars().all(|c| c.is_ascii_digit() || c == '.'))
}

/// What the address is called in each platform's settings.
///
/// Deriving the host instead of passing it in was meant to make forgetting
/// impossible - and it moved the forgetting one step along: the desktop writes
/// `server`, Android writes `server_addr`, and matching one name exactly meant
/// the phone quietly found nothing. A silent `None` is the same leak as a
/// forgotten parameter, in the shape the comment above thought it had ruled out.
///
/// This is a hand-kept list and nothing detects a platform that is missing from
/// it: the test below checks the spellings named here, so a third client with a
/// third key name is covered only once somebody adds it. Said plainly because
/// it is easy to mistake for structure: it is a convention, and a smaller one than before.
const SERVER_KEYS: [&str; 2] = ["server", "server_addr"];

/// The host part of a relay address, for removal.
pub fn relay_host(relay_url: &str) -> Option<String> {
    let t = relay_url.trim();
    if t.is_empty() {
        return None;
    }
    let h = t
        .strip_prefix("wss://")
        .or_else(|| t.strip_prefix("ws://"))
        .or_else(|| t.strip_prefix("https://"))
        .or_else(|| t.strip_prefix("http://"))
        .unwrap_or(t);
    let h = h.split('/').next().unwrap_or(h);
    let h = h.split(':').next().unwrap_or(h).trim();
    if h.is_empty() {
        None
    } else {
        Some(h.to_string())
    }
}

/// The denylist pass over a log.
///
/// Callsigns are deliberately left alone: they may be somebody's chosen name and
/// they are often what makes a report readable.
pub fn redact(text: &str, hosts: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.lines() {
        let mut l = line.to_string();
        // A list rather than one host, because there are two kinds and they are
        // not interchangeable: the relay belongs to everybody using it, the
        // station's own address belongs to whoever lives there. Each keeps its
        // own label so a report still reads.
        for (h, label) in hosts {
            if !h.is_empty() {
                l = replace_ignore_case(&l, h, label);
            }
        }
        l = strip_ips(&l);
        l = strip_emails(&l);
        l = strip_user_paths(&l);
        l = strip_secrets(&l);
        out.push_str(&l);
        out.push('\n');
    }
    out
}

fn replace_ignore_case(hay: &str, needle: &str, with: &str) -> String {
    let (lh, ln) = (hay.to_ascii_lowercase(), needle.to_ascii_lowercase());
    let mut out = String::with_capacity(hay.len());
    let mut i = 0;
    while let Some(pos) = lh[i..].find(&ln) {
        let at = i + pos;
        out.push_str(&hay[i..at]);
        out.push_str(with);
        i = at + needle.len();
    }
    out.push_str(&hay[i..]);
    out
}

/// Addresses, IPv6 and dotted quads. Loopback stays: it says something useful
/// and identifies nobody.
///
/// Two things keep this from eating text that is not an address. A group above
/// 255 is not one, and anything directly preceded by a letter or digit is part
/// of something else - which is what saves a version number like `v2.10.3.15`
/// from being mangled into `v<ip>` and the log with it.
fn strip_ips(line: &str) -> String {
    let line = strip_ipv6(line);
    let mut out = String::with_capacity(line.len());
    let bytes: Vec<char> = line.chars().collect();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() {
            let start = i;
            let mut groups = 0;
            let mut j = i;
            loop {
                let ds = j;
                while j < bytes.len() && bytes[j].is_ascii_digit() {
                    j += 1;
                }
                if j == ds || j - ds > 3 {
                    break;
                }
                groups += 1;
                if groups == 4 {
                    break;
                }
                if j < bytes.len() && bytes[j] == '.' {
                    j += 1;
                } else {
                    break;
                }
            }
            let preceded_by_word = start > 0
                && (bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == '_');
            let groups_in_range = {
                let candidate: String = bytes[start..j].iter().collect();
                candidate
                    .split('.')
                    .all(|g| g.parse::<u16>().map(|n| n <= 255).unwrap_or(false))
            };
            if groups == 4 && !preceded_by_word && groups_in_range {
                let found: String = bytes[start..j].iter().collect();
                if found.starts_with("127.") {
                    out.push_str(&found);
                } else {
                    out.push_str("<ip>");
                }
                i = j;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    out
}

/// IPv6 addresses. Until build 122 the redaction knew only dotted quads, and
/// the phone's own public IPv6 address went into a report unchanged (field test
/// 120). A run of hex digits, colons and dots that parses as an IPv6
/// address becomes `<ip>`; loopback (`::1`) and the unspecified address (`::`)
/// stay, as `127.x` does. A time of day (`20:16:30.865`) and a MAC address
/// (`A4:C1:38:F1:3C:82`) do not parse as one, so they stay too. A run directly
/// after a letter or digit is part of a word, as in `strip_ips`.
fn strip_ipv6(line: &str) -> String {
    let chars: Vec<char> = line.chars().collect();
    let part = |c: char| c.is_ascii_hexdigit() || c == ':' || c == '.';
    let mut out = String::with_capacity(line.len());
    let mut i = 0;
    while i < chars.len() {
        let starts_a_run = part(chars[i]) && (i == 0 || !(chars[i - 1].is_ascii_alphanumeric() || chars[i - 1] == '_'));
        if !starts_a_run {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        let mut j = i;
        while j < chars.len() && part(chars[j]) {
            j += 1;
        }
        let run: String = chars[i..j].iter().collect();
        // A full stop that ends a sentence is no part of the address.
        let addr = run.trim_end_matches('.');
        let hidden = addr.matches(':').count() >= 2
            && addr
                .parse::<std::net::Ipv6Addr>()
                .map_or(false, |a| !a.is_loopback() && !a.is_unspecified());
        if hidden {
            out.push_str("<ip>");
            out.push_str(&run[addr.len()..]);
        } else {
            out.push_str(&run);
        }
        i = j;
    }
    out
}

fn strip_emails(line: &str) -> String {
    line.split_whitespace()
        .map(|w| {
            let looks_like = w.contains('@')
                && w.split('@').count() == 2
                && w.split('@').nth(1).map(|d| d.contains('.')).unwrap_or(false);
            if looks_like {
                "<email>".to_string()
            } else {
                w.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// `C:\Users\<name>\...` and `/home/<name>/...`: the folder name is the person.
fn strip_user_paths(line: &str) -> String {
    let mut l = line.to_string();
    for marker in ["\\Users\\", "/Users/", "/home/"] {
        let sep = if marker.contains('\\') { '\\' } else { '/' };
        let needle = marker.to_ascii_lowercase();
        // Walk forward through the line. The cursor only ever advances past what
        // was just replaced, which is both why a second path on the same line is
        // still found and why this cannot spin.
        let mut from = 0;
        while let Some(rel) = l[from..].to_ascii_lowercase().find(&needle) {
            let at = from + rel;
            let after = at + marker.len();
            let end = l[after..]
                .find(sep)
                .map(|e| after + e)
                .unwrap_or_else(|| {
                    l[after..]
                        .find(|c: char| c.is_whitespace() || c == '"' || c == '\'')
                        .map(|e| after + e)
                        .unwrap_or(l.len())
                });
            if end <= after {
                // A marker with nothing behind it. Step over it rather than
                // replacing an empty span for ever.
                from = after;
                continue;
            }
            l.replace_range(after..end, "<user>");
            from = after + "<user>".len();
            if from >= l.len() {
                break;
            }
        }
    }
    l
}

/// Anything that looks like it was meant to stay secret.
fn strip_secrets(line: &str) -> String {
    const MARKERS: &[&str] = &["password", "secret", "token", "key=", "apikey", "totp"];
    let lower = line.to_ascii_lowercase();
    if MARKERS.iter().any(|m| lower.contains(m)) {
        // The whole line goes, not just the value: the shapes these appear in are
        // too varied to trust a narrower cut.
        return "<line removed: it mentioned a password, key or token>".to_string();
    }
    line.to_string()
}

/// The allowlist pass over a settings file.
pub fn allowed_settings(text: &str, hosts: &[(&str, &str)]) -> String {
    let mut kept: Vec<String> = Vec::new();
    let mut withheld = 0usize;
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else { continue };
        let key = k.trim();
        if setting_allowed(key) {
            // The value gets the same treatment as a log line. Half of what
            // explains a server problem is an address - the TCI host, the
            // amplifier, the rotor - and withholding those keys outright would
            // cost more than it protects. Scrubbed, the useful half survives:
            // that it is set, and on which port.
            kept.push(format!("{key}={}", scrub_value(v.trim(), hosts)));
        } else {
            withheld += 1;
        }
    }
    if withheld > 0 {
        // Said out loud, so nobody wonders whether the list is complete: what is
        // missing was withheld on purpose.
        kept.push(format!("({withheld} other setting(s) not sent)"));
    }
    kept.join("\n")
}

/// A setting's value, cleaned the way a log line is.
///
/// Deliberately the same three passes and not a fourth idea of its own: two
/// notions of what counts as an address is one too many, and the one that gets
/// forgotten is the one that leaks.
fn scrub_value(v: &str, hosts: &[(&str, &str)]) -> String {
    let mut out = v.to_string();
    for (h, label) in hosts {
        if !h.is_empty() {
            out = replace_ignore_case(&out, h, label);
        }
    }
    strip_secrets(&strip_user_paths(&strip_emails(&strip_ips(&out))))
}

/// The last [`LOG_TAIL_BYTES`] of a log file, starting on a whole line.
///
/// Public because Android keeps its own log file now and must read it the same
/// way. Two tail readers would be one tail reader and one that quietly falls
/// behind it - the same argument that keeps the redaction in one place.
pub fn read_tail(path: &str) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    let from = len.saturating_sub(LOG_TAIL_BYTES);
    f.seek(SeekFrom::Start(from)).ok()?;
    let mut buf = Vec::new();
    f.read_to_end(&mut buf).ok()?;
    let text = String::from_utf8_lossy(&buf).to_string();
    // A cut at a byte offset lands in the middle of a line. Drop that fragment,
    // so a report does not open on the tail end of a sentence and read as a
    // damaged file.
    if from == 0 {
        return Some(text);
    }
    Some(match text.find('\n') {
        Some(i) => text[i + 1..].to_string(),
        None => text,
    })
}

#[cfg(test)]
mod tests {
    /// Every report says what it holds of the other side, and only the server's
    /// log counts as both sides.
    #[test]
    fn a_report_says_what_it_holds_of_the_other_side() {
        let cases = [
            (OtherSide::ServerLog("server lines"), "--- the server, on its own machine ---\nserver lines", true),
            (OtherSide::ServerLogIncomplete { have: 3, parts: 9 }, "did not arrive (3 of 9 parts)", false),
            (OtherSide::ServerLogLeftOut, "left out by the reporter", false),
            (OtherSide::NoServer, "not connected to a server", false),
            (OtherSide::FromTheServer, "sent from the server: no client's log", false),
        ];
        for (other, says, complete) in cases {
            let mut r = describe("it hums", "", "2.14.2", "test", None);
            let before = r.clone();
            add_other_side(&mut r, other);
            assert!(r.starts_with(&before) && r.contains(says), "{other:?}: {r}");
            assert_eq!(other.complete(), complete, "{other:?}");
        }
    }

    /// The one rule for what a form holds of the other side.
    #[test]
    fn what_a_form_holds_of_the_other_side() {
        use OtherSide::*;
        assert_eq!(other_side(true, true, true, Some("x"), None), FromTheServer, "the server's own window");
        assert_eq!(other_side(false, true, true, Some("x"), None), ServerLog("x"));
        assert_eq!(other_side(false, true, false, Some("x"), None), ServerLog("x"), "arrived, then the link went");
        assert_eq!(other_side(false, false, true, None, None), ServerLogLeftOut);
        assert_eq!(other_side(false, false, false, None, None), NoServer);
        assert_eq!(other_side(false, true, false, None, None), NoServer);
        assert_eq!(other_side(false, true, true, None, Some((2, 5))), ServerLogIncomplete { have: 2, parts: 5 });
        assert_eq!(other_side(false, true, false, None, Some((2, 5))), ServerLogIncomplete { have: 2, parts: 5 }, "asked, then the link went");
        assert_eq!(other_side(false, true, true, None, None), ServerLogIncomplete { have: 0, parts: 0 }, "still on its way");
    }

    use super::*;

    /// IPv6 addresses leave a report as `<ip>`, in every shape a log writes
    /// them; loopback, the unspecified address, a time of day and a MAC address
    /// stay (the redaction knew only dotted quads).
    #[test]
    fn ipv6_addresses_are_removed_and_lookalikes_stay() {
        for (line, want) in [
            (
                "QUIC via relay: session 1 on a new socket Some([2001:db8:2354:686f:691d:bd0:a81c:ff9c]:59198) (IPv6)",
                "QUIC via relay: session 1 on a new socket Some([<ip>]:59198) (IPv6)",
            ),
            ("from 2001:db8::1 at once", "from <ip> at once"),
            ("link-local fe80::1%3 seen", "link-local <ip>%3 seen"),
            ("mapped ::ffff:192.0.2.33 here", "mapped <ip> here"),
            ("ends with 2001:db8::7.", "ends with <ip>."),
            ("bound to [::]:0 and [::1]:4580", "bound to [::]:0 and [::1]:4580"),
            ("[20:16:30.865 INFO] a time", "[20:16:30.865 INFO] a time"),
            ("BlePtt: connecting to A4:C1:38:F1:3C:82 (gen 2)", "BlePtt: connecting to A4:C1:38:F1:3C:82 (gen 2)"),
            // Code paths: `::e` and `::bad` are valid IPv6 addresses on their own,
            // but here they are halves of a name.
            ("[20:16:30.865 INFO] sdr_remote_logic::engine - x", "[20:16:30.865 INFO] sdr_remote_logic::engine - x"),
            ("Codec::bad and Mode::cafe", "Codec::bad and Mode::cafe"),
        ] {
            assert_eq!(redact(line, &[]).trim_end(), want, "{line}");
        }
    }

    #[test]
    fn the_relay_host_is_removed_whatever_its_case() {
        let out = redact("connecting to Relay.Example.ORG:443 now", &[("relay.example.org", "<relay>")]);
        assert!(out.contains("<relay>"), "{out}");
        assert!(!out.to_lowercase().contains("relay.example.org"), "{out}");
    }

    /// Every platform's name for its own server address must be recognised.
    ///
    /// The derivation was built so that no caller could forget to say which
    /// host to hide - and then matched one key name exactly, while Android
    /// writes another. That is not a forgotten parameter, it is a silent
    /// `None`: the same leak in the shape the design thought it had ruled out.
    /// A new platform adds its name to SERVER_KEYS, and this fails until it
    /// does.
    #[test]
    fn every_platform_spelling_of_the_server_address_is_found() {
        for key in ["server", "server_addr", "SERVER", "Server_Addr"] {
            let settings = format!("volume=0.5
{key}=mystation.duckdns.org:4580
language=nl");
            assert_eq!(
                server_host(&settings).as_deref(),
                Some("mystation.duckdns.org"),
                "settings written with `{key}` left the station's own name in the log"
            );
        }
    }

    /// And the whole point of finding it: it comes out of the log.
    #[test]
    fn the_stations_own_name_is_removed_for_a_phone_too() {
        let settings = "server_addr=mystation.duckdns.org:4580
language=nl";
        let log = "connecting to mystation.duckdns.org:4580 - timed out";
        let out = build_attachment_from_text(log, settings, "wss://relay.example.org").unwrap();
        assert!(!out.contains("mystation.duckdns.org"), "own name still in the report:
{out}");
        assert!(out.contains("<server>"), "and it should say what was taken out");
    }

    /// The one thing that must never travel. If it cannot be identified, nothing
    /// goes at all - a report is not worth leaking the address for.
    #[test]
    fn an_unreadable_relay_address_stops_the_whole_report() {
        let e = build_attachment("nofile.log", "nofile.conf", "wss://");
        assert!(matches!(e, Err(DiagnoseError::Unsafe(_))), "{e:?}");
    }

    /// The previous run's log goes along after the current one, cleaned by the
    /// same rules: the station's own address from the settings and a stranger's
    /// address both leave it. No previous log, no section, and no error.
    #[test]
    fn the_previous_run_goes_along_cleaned() {
        let dir = std::env::temp_dir();
        let id = std::process::id();
        let log = dir.join(format!("tl-diag-now-{id}.log"));
        let prev = dir.join(format!("tl-diag-prev-{id}.log"));
        let conf = dir.join(format!("tl-diag-{id}.conf"));
        std::fs::write(&log, "now: tuner ok\n").unwrap();
        std::fs::write(&prev, "before: tuner timeout at station.example.net from 77.63.41.34\n").unwrap();
        std::fs::write(&conf, "server=station.example.net:4580\n").unwrap();
        let (l, p, c) = (log.to_string_lossy(), prev.to_string_lossy(), conf.to_string_lossy());
        let with = build_attachment_with_previous(&l, Some(&p), &c, "").unwrap();
        let _ = std::fs::remove_file(&prev);
        let without = build_attachment_with_previous(&l, Some(&p), &c, "").unwrap();
        let none = build_attachment_with_previous(&l, None, &c, "").unwrap();
        let _ = std::fs::remove_file(&log);
        let _ = std::fs::remove_file(&conf);
        let section = &with[with.find("--- the previous run's log").expect("the section")..];
        assert!(section.contains("before: tuner timeout at <server> from <ip>"), "{section}");
        assert!(!with.contains("77.63.41.34") && !with.contains("station.example.net"), "{with}");
        assert!(with.find("now: tuner ok").unwrap() < with.find("before:").unwrap(), "the current run first");
        assert_eq!(without, none, "a previous log that is not there adds nothing");
        assert!(!none.contains("previous run"), "{none}");
    }

    #[test]
    fn addresses_of_other_people_go_but_loopback_stays() {
        let out = redact("peer 77.63.41.34 and local 127.0.0.1 talking", &[]);
        assert!(out.contains("<ip>"), "{out}");
        assert!(!out.contains("77.63.41.34"), "{out}");
        assert!(out.contains("127.0.0.1"), "loopback identifies nobody: {out}");
    }

    /// A version number is not an address, and mangling it would make logs
    /// unreadable.
    #[test]
    fn a_version_number_is_not_an_address() {
        let out = redact("Thetis v2.10.3.15 started", &[]);
        assert!(out.contains("2.10.3.15"), "{out}");
    }

    /// 300 is not an octet, so this is not an address either.
    #[test]
    fn a_number_out_of_range_is_not_an_address() {
        let out = redact("counts 300.1.2.3 items", &[]);
        assert!(out.contains("300.1.2.3"), "{out}");
    }

    #[test]
    fn the_user_name_in_a_path_goes() {
        let out = redact(r"reading C:\Users\chiron\AppData\file.log now", &[]);
        assert!(out.contains("<user>"), "{out}");
        assert!(!out.contains("chiron"), "{out}");
        assert!(out.contains("AppData"), "the rest of the path is useful: {out}");
    }

    #[test]
    fn two_paths_on_one_line_are_both_handled() {
        let out = redact(r"from C:\Users\anna\a.txt to C:\Users\bob\b.txt", &[]);
        assert!(!out.contains("anna"), "{out}");
        assert!(!out.contains("bob"), "{out}");
    }

    #[test]
    fn an_email_address_goes() {
        let out = redact("mail to iemand@example.org about it", &[]);
        assert!(out.contains("<email>"), "{out}");
        assert!(!out.contains("example.org"), "{out}");
    }

    /// The whole line goes: the shapes a secret appears in are too varied to
    /// trust a narrower cut.
    #[test]
    fn a_line_mentioning_a_secret_is_dropped_entirely() {
        for line in [
            "relay_token=abc123",
            "using password hunter2",
            "TOTP secret is XYZ",
            "api key=zzz",
        ] {
            let out = redact(line, &[]);
            assert!(out.contains("line removed"), "{line} -> {out}");
        }
    }

    /// The description leads, because it is what makes the rest legible.
    #[test]
    fn the_users_own_words_come_first() {
        let out = describe(
            "no audio after band change",
            "",
            "v2.8.0",
            "windows",
            Some("--- settings ---
language=en
"),
        );
        assert!(
            out.starts_with("--- what is wrong ---
no audio after band change"),
            "{out}"
        );
        assert!(out.contains("language=en"), "{out}");
    }

    /// A report with nothing attached is still a report, and says so - a silent
    /// gap reads as something that went wrong on the way.
    #[test]
    fn a_report_without_an_attachment_stands_on_its_own() {
        let out = describe("PTT sticks on 60m", "", "v2.8.0", "windows", None);
        assert!(out.contains("PTT sticks on 60m"), "{out}");
        assert!(out.contains("no log or settings were attached"), "{out}");
    }

    /// The version travels either way: it is the first thing worth knowing and
    /// costs nothing to include.
    #[test]
    fn the_version_travels_whether_or_not_anything_is_attached() {
        for attached in [None, Some("--- settings ---
")] {
            let out = describe("x", "", "v2.8.0", "linux", attached);
            assert!(out.contains("ThetisLink v2.8.0 on linux"), "{out}");
        }
    }

    /// Typed into the description, the relay host would still be refused at the
    /// far end - and the refusal would name the client, not the sentence.
    #[test]
    fn the_relay_host_is_removed_from_the_description_too() {
        let out = describe(
            "cannot reach relay.example.org at all",
            "wss://relay.example.org/tunnel",
            "v2.8.0",
            "windows",
            None,
        );
        assert!(!out.contains("relay.example.org"), "{out}");
        assert!(out.contains("<relay>"), "{out}");
    }

    /// The server's accessories are where its problems live, and both files go
    /// through the same list - so this pins the half that was measured against
    /// the server's own config rather than assumed.
    #[test]
    fn the_servers_own_settings_travel_too() {
        let conf = concat!(
            "tci=127.0.0.1:40001
",
            "rotor1_enabled=true
",
            "tuner2_model=UltraBeam
",
            "spe_port=COM9
",
            "ultrabeam_enabled=false
",
            "rf2k_enabled=true
",
            "totp_enabled=true
",
        );
        let out = allowed_settings(conf, &[]);
        for want in ["rotor1_enabled=true", "tuner2_model=UltraBeam", "spe_port=COM9"] {
            assert!(out.contains(want), "{want} missing from {out}");
        }
        // Whether two-factor is on explains a login problem; the secret behind
        // it is a different key and is refused by name.
        assert!(out.contains("totp_enabled=true"), "{out}");
        assert!(!out.contains("other setting"), "nothing should be withheld: {out}");
    }

    /// A value gets the same scrubbing as a log line, which is what lets an
    /// address-shaped setting travel at all: that it is set and on which port is
    /// the useful half, and the address itself is not.
    #[test]
    fn an_address_in_a_setting_is_scrubbed_not_withheld() {
        let out = allowed_settings("tci=192.168.1.50:40001
rf2k_addr=10.0.0.5
", &[]);
        assert!(!out.contains("192.168.1.50"), "{out}");
        assert!(!out.contains("10.0.0.5"), "{out}");
        assert!(out.contains("tci=<ip>:40001"), "the port survives: {out}");
        assert!(out.contains("rf2k_addr="), "the key survives: {out}");
    }

    /// The secret the server keeps is not the one named in the veto list, so
    /// this pins it by the name it actually has in the file.
    #[test]
    fn the_servers_own_crown_jewels_never_travel() {
        let conf = "password=hunter2
totp_secret=JBSWY3DP
relay_token=abc
";
        let out = allowed_settings(conf, &[]);
        for leak in ["hunter2", "JBSWY3DP", "abc"] {
            assert!(!out.contains(leak), "{leak} leaked: {out}");
        }
    }

    #[test]
    fn the_settings_that_explain_a_problem_travel() {
        let conf = "yaesu_port=COM7\nspectrum_ref_db=-110\nvrx1_mode=USB\nlanguage=en\nmidi_device=X-Touch\n";
        let out = allowed_settings(conf, &[]);
        for want in ["yaesu_port=COM7", "spectrum_ref_db=-110", "vrx1_mode=USB", "language=en"] {
            assert!(out.contains(want), "{want} missing from {out}");
        }
    }

    /// The seven that must never leave, and each of them would have matched a
    /// safe family on its prefix - which is exactly why the veto is checked
    /// first and wins outright.
    #[test]
    fn the_sensitive_ones_never_travel_even_though_their_family_is_safe() {
        let conf = concat!(
            "password=hunter2\n",
            "relay_token=abc\n",
            "relay_url=wss://secret.example.org\n",
            "relay_instance_id=xyz\n",
            "catsync_url=http://elders.example\n",
            "catsync_url_y1=http://elders.example\n",
            "catsync_url_y2=http://elders.example\n",
        );
        let out = allowed_settings(conf, &[]);
        for leak in ["hunter2", "abc", "secret.example.org", "xyz", "elders.example"] {
            assert!(!out.contains(leak), "{leak} leaked: {out}");
        }
        assert!(out.contains("7 other setting"), "and it says so: {out}");
    }

    /// A prefix cannot buy its way past the veto.
    #[test]
    fn a_safe_family_does_not_launder_a_secret() {
        let out = allowed_settings("spectrum_secret_key=zzz\nrelay_password=q\n", &[]);
        assert!(!out.contains("zzz"), "{out}");
        assert!(!out.contains("q"), "{out}");
    }

    /// The point of an allowlist: something nobody thought of stays home, and
    /// the report says so rather than pretending it is complete.
    #[test]
    fn an_unfamiliar_key_stays_home_and_is_counted() {
        let out = allowed_settings("brand_new_thing=1\nlanguage=nl\n", &[]);
        assert!(!out.contains("brand_new_thing"), "{out}");
        assert!(out.contains("1 other setting"), "{out}");
    }

    #[test]
    fn the_host_is_taken_from_any_spelling_of_the_relay_address() {
        for url in [
            "wss://relay.example.org",
            "wss://relay.example.org:443",
            "https://relay.example.org/",
            "relay.example.org",
        ] {
            assert_eq!(relay_host(url).as_deref(), Some("relay.example.org"), "{url}");
        }
        assert_eq!(relay_host("   "), None);
    }

    /// The gap this was written for: an IP was always removed, a name never
    /// was. A station on a DDNS name was posting its own address, in the
    /// settings and in every log line that mentioned it.
    #[test]
    fn a_station_reachable_by_name_does_not_post_its_address() {
        let settings = "server=mystation.duckdns.org:4580\nlanguage=en\n";
        let log = "connecting to mystation.duckdns.org:4580 now";
        let out = build_attachment_from_text(log, settings, "wss://relay.example.org").unwrap();
        assert!(!out.contains("mystation.duckdns.org"), "{out}");
        assert!(out.contains("<server>"), "{out}");
        // The port survives, the same way it does for an address-shaped
        // setting: which port it is on explains half the problem.
        assert!(out.contains("<server>:4580"), "{out}");
    }

    /// And the relay keeps its own label, so a report still says which of the
    /// two a line was about.
    #[test]
    fn the_two_kinds_of_host_stay_apart() {
        let settings = "server=mystation.duckdns.org:4580\n";
        let log = "relay.example.org refused, falling back to mystation.duckdns.org";
        let out = build_attachment_from_text(log, settings, "wss://relay.example.org").unwrap();
        assert!(out.contains("<relay>"), "{out}");
        assert!(out.contains("<server>"), "{out}");
    }

    /// An address is still an address: nothing changes for a station on a
    /// number, which is the common case and was never leaking.
    #[test]
    fn a_station_on_a_number_is_handled_as_before() {
        let settings = "server=192.168.1.20:4580\n";
        let out = build_attachment_from_text("talking to 192.168.1.20", settings, "").unwrap();
        assert!(!out.contains("192.168.1.20"), "{out}");
        assert!(out.contains("<ip>"), "{out}");
        assert!(!out.contains("<server>"), "an IP needs no second label: {out}");
    }

    /// No settings, no name to hide - and no `server=` line to leak either.
    #[test]
    fn without_settings_there_is_nothing_to_derive_and_nothing_to_lose() {
        let out = build_attachment_from_text("just a log line", "", "").unwrap();
        assert!(out.contains("no settings were available"), "{out}");
    }

    #[test]
    fn the_server_host_is_read_from_the_settings_whatever_else_is_in_them() {
        let settings = "volume=0.2\nlanguage=nl\nserver=box.example.net:4580\n";
        assert_eq!(server_host(settings).as_deref(), Some("box.example.net"));
        assert_eq!(server_host("volume=0.2\n").as_deref(), None);
        assert_eq!(server_host("server=192.168.1.20:4580\n").as_deref(), None);
    }
}
