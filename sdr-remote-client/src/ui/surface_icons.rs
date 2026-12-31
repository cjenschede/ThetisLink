// SPDX-License-Identifier: GPL-2.0-or-later
//! The panels' pictures on the desktop: the `icons` folder next to the running client, read by the
//! reader the app uses too (`sdr_remote_logic::panel_icons`).

pub(super) use sdr_remote_logic::panel_icons::IconShelf;
use sdr_remote_logic::panel_icons::{ICON_DIR, LOOK_EVERY};

/// The `icons` folder next to the running client: what the shelf reads and where a picture let
/// go on the drawing of a panel is put.
pub(super) fn folder() -> Option<std::path::PathBuf> {
    std::env::current_exe().ok().and_then(|exe| exe.parent().map(|d| d.join(ICON_DIR)))
}

/// The shelf of the `icons` folder next to the running client.
pub(super) fn beside_the_client() -> IconShelf {
    match folder() {
        Some(dir) => IconShelf::watching(dir, LOOK_EVERY),
        None => IconShelf::default(),
    }
}
