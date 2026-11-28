// SPDX-License-Identifier: GPL-2.0-or-later
//! Sound device names as Windows hands them out, and the one rule for finding
//! a chosen device again: by its name, or else by its name without the number
//! Windows puts before a USB device. The desktop client (its microphone and
//! speaker) and the server (a Yaesu's sound card) both ask here.

/// A device name without the number Windows puts in front of a USB device
/// ("Microphone (2- USB Audio CODEC)" -> "Microphone (USB Audio CODEC)").
/// Windows renumbers when a device comes back on another socket or hub, and a
/// stored name then stops matching the same device. Only that number is
/// ignored: in the first bracket, or at the start of a name that is the
/// bracketed part on its own ("2- USB Audio CODEC").
pub fn without_windows_number(name: &str) -> String {
    fn number_len(s: &str) -> Option<usize> {
        let digits = s.chars().take_while(|c| c.is_ascii_digit()).count();
        (digits > 0 && s[digits..].starts_with("- ")).then_some(digits + 2)
    }
    if let Some(n) = number_len(name) {
        return name[n..].to_string();
    }
    let Some(open) = name.find('(') else { return name.to_string() };
    let rest = &name[open + 1..];
    match number_len(rest) {
        Some(n) => format!("{}({}", &name[..open], &rest[n..]),
        None => name.to_string(),
    }
}

/// Which of these device names is the chosen one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    /// The name itself.
    Exact(usize),
    /// The only one that differs just in the Windows number.
    Renumbered(usize),
    /// More than one differs just in the Windows number: two of the same
    /// codec, and the number was what told them apart. None is taken (the first
    /// in the list could be the other codec).
    Ambiguous(usize),
    Missing,
}

/// The chosen name among the names there are: exactly, or else the one and
/// only name that differs just in the Windows number.
pub fn choose(names: &[String], wanted: &str) -> Choice {
    if let Some(i) = names.iter().position(|n| n == wanted) {
        return Choice::Exact(i);
    }
    let want = without_windows_number(wanted);
    let same: Vec<usize> = (0..names.len()).filter(|&i| without_windows_number(&names[i]) == want).collect();
    match same.len() {
        0 => Choice::Missing,
        1 => Choice::Renumbered(same[0]),
        n => Choice::Ambiguous(n),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The choice: the name itself first; without the number only when exactly
    /// one fits - two of the same codec are told apart by that number, and the
    /// first in the list could be the other one.
    #[test]
    fn the_chosen_device_is_found_or_none_is_taken() {
        let names = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let two = names(&["Microphone (Realtek(R) Audio)", "Microphone (2- USB Audio CODEC)", "Microphone (3- USB Audio CODEC)"]);
        assert_eq!(choose(&two, "Microphone (3- USB Audio CODEC)"), Choice::Exact(2));
        assert_eq!(choose(&two, "Microphone (4- USB Audio CODEC)"), Choice::Ambiguous(2), "none of two is taken");
        let one = names(&["Microphone (Realtek(R) Audio)", "Microphone (RODE NT-USB)"]);
        assert_eq!(choose(&one, "Microphone (2- RODE NT-USB)"), Choice::Renumbered(1), "the field case of 13-10");
        assert_eq!(choose(&one, "Microphone (2- Jabra Link 380)"), Choice::Missing);
        assert_eq!(choose(&[], "Microphone (2- RODE NT-USB)"), Choice::Missing);
        // The server's case (field 2026-11-26): "2-" became "5-".
        let server = names(&["Microfoon (5- USB Audio Device)", "Microfoon (5- USB Audio CODEC )"]);
        assert_eq!(choose(&server, "Microfoon (2- USB Audio CODEC )"), Choice::Renumbered(1));
    }

    /// The Windows number in front of a USB device is the one thing ignored.
    #[test]
    fn only_the_windows_number_is_ignored() {
        assert_eq!(without_windows_number("Microphone (2- USB Audio CODEC)"), "Microphone (USB Audio CODEC)");
        assert_eq!(without_windows_number("Microphone (12- USB Audio CODEC)"), "Microphone (USB Audio CODEC)");
        assert_eq!(
            without_windows_number("Microphone (3- USB Audio CODEC)"),
            without_windows_number("Microphone (2- USB Audio CODEC)")
        );
        // The bracketed part on its own, as the server compares it.
        assert_eq!(without_windows_number("2- USB Audio Device"), "USB Audio Device");
        // Anything else stays as it is: another device is another device.
        assert_eq!(without_windows_number("Microphone (Realtek(R) Audio)"), "Microphone (Realtek(R) Audio)");
        assert_eq!(without_windows_number("Headset (2 Pro)"), "Headset (2 Pro)");
        assert_eq!(without_windows_number("IN 1-2 (5- BEHRINGER UMC 202HD 192k)"), "IN 1-2 (BEHRINGER UMC 202HD 192k)");
        assert_eq!(without_windows_number("No brackets"), "No brackets");
        assert_ne!(
            without_windows_number("Microphone (2- USB Audio CODEC)"),
            without_windows_number("Microphone (2- Jabra Link 380)")
        );
    }
}
