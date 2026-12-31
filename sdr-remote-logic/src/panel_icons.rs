// SPDX-License-Identifier: GPL-2.0-or-later
//! The pictures the user gives the panels' keys: a folder of `<function>.png`, one per function,
//! named as the function is in the panel file (`RadioFunction::from_config_key`, so an older name of
//! a function counts too). A picture named otherwise is kept under its own name: for the text of an
//! inverse (`mute.png` for `MUTE`), or for the key of a layer or a group with that name (`rotor.png`
//! for `menu/Rotor`). ThetisLink ships none. The desktop reads the `icons` folder next to the client,
//! the app the copy it keeps of a folder the user chose; one reader for both. A thread of its own
//! looks at the folder every few seconds and reads what changed; the frames only take over what it
//! finished, so a large or slow file never holds up a frame.

use sdr_remote_surface::render::Icon;
use sdr_remote_surface::RadioFunction;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::io::Read;
use std::time::{Duration, Instant, SystemTime};

/// How often the folder is looked at: a directory listing, so cheap, and soon enough for someone
/// who just put a picture there.
pub const LOOK_EVERY: Duration = Duration::from_secs(2);

/// The name of the folder: next to the desktop client, and of the app's copy.
pub const ICON_DIR: &str = "icons";

/// A file larger than this is not read: no icon needs it.
pub const ICON_FILE_MAX: u64 = 4 * 1024 * 1024;

/// How often a file that could not be read is tried at once while it stays the same: the second
/// covers a file read while it was being written. After that it is tried every `RETRY_AFTER`, so
/// a copy that keeps the source's time and length is read in the end, and the log gets a line a
/// minute at most.
const TRIES: u8 = 2;
const RETRY_AFTER: Duration = Duration::from_secs(60);

/// What a picture being written into the folder is called until it is complete: `<name>.png` with
/// this after it, so that `is_icon_name` does not take it for a picture (its extension is not
/// `png`) and the folder is never read half written.
pub const PART_SUFFIX: &str = ".part";

/// Whether a file of the folder is a picture for a key: a `.png`, in any case, with a name before it,
/// and a name only (no folder in it, of either kind). The one rule for the folder and for what the
/// app copies of a folder chosen (`is_icon_file`). A file being written (`PART_SUFFIX`) is none.
pub fn is_icon_name(name: &str) -> bool {
    if name.contains(['/', '\\']) {
        return false;
    }
    let path = Path::new(name);
    path.file_stem().is_some() && path.extension().and_then(|x| x.to_str()).is_some_and(|x| x.eq_ignore_ascii_case("png"))
}

/// Whether the app copies a file of a folder chosen: a picture (`is_icon_name`) no larger than
/// `ICON_FILE_MAX`, which is not read.
pub fn is_icon_file(name: &str, len: u64) -> bool {
    is_icon_name(name) && len <= ICON_FILE_MAX
}

/// The icons by the function's own name (`config_key`), or by their own name when that is no
/// function's.
type Icons = HashMap<String, Arc<Icon>>;

/// A picture file as it was seen: its path as the folder gave it, when it was written, its length.
#[derive(Clone, PartialEq)]
struct Seen {
    path: PathBuf,
    modified: Option<SystemTime>,
    len: u64,
}

/// What reads the folder: on the icon thread, or at once in a test.
pub struct Loader {
    dir: PathBuf,
    /// Per function: the file it was read from and the icon, the last that could be read.
    read: HashMap<String, (Seen, Arc<Icon>)>,
    /// Files that could not be read, as they were, how often they were tried, and when last.
    failed: HashMap<PathBuf, (Seen, u8, Instant)>,
    retry_after: Duration,
    next_id: u64,
    /// What was last logged, so the same is not logged every look.
    logged: Option<String>,
}

impl Loader {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir, read: HashMap::new(), failed: HashMap::new(), retry_after: RETRY_AFTER, next_id: 0, logged: None }
    }

    /// Looks at the folder once. The icons when they changed, else `None`. A folder that cannot
    /// be read (other than not being there) changes nothing.
    pub fn look(&mut self) -> Option<Icons> {
        let files = match list(&self.dir) {
            Ok(files) => files,
            Err(e) => {
                self.log_once(format!("Surface icons: {ICON_DIR}/ not read ({e})"));
                return None;
            }
        };
        // Per function the file that counts: one with the function's own name before one with an
        // older name, else the first by path. Another name is kept as it is.
        let mut unknown = Vec::new();
        let mut named: Vec<(bool, String, Seen, String)> = Vec::new();
        for (stem, seen) in files {
            match RadioFunction::from_config_key(&stem) {
                Some(f) => named.push((stem != f.config_key(), f.config_key().to_string(), seen, stem)),
                None => {
                    unknown.push(stem.clone());
                    named.push((false, stem.clone(), seen, stem));
                }
            }
        }
        named.sort_by(|a, b| (a.0, &a.2.path).cmp(&(b.0, &b.2.path)));
        let mut chosen: HashMap<String, Seen> = HashMap::new();
        let mut doubles = Vec::new();
        for (_, key, seen, stem) in named {
            if chosen.contains_key(&key) {
                doubles.push(stem);
            } else {
                chosen.insert(key, seen);
            }
        }
        // A function whose file is gone loses its icon.
        let before = self.read.len();
        self.read.retain(|key, _| chosen.contains_key(key.as_str()));
        let mut changed = self.read.len() != before;
        self.failed.retain(|path, _| chosen.values().any(|s| &s.path == path));
        for (key, seen) in chosen {
            if self.read.get(&key).is_some_and(|(s, _)| *s == seen) {
                continue;
            }
            if self.failed.get(&seen.path).is_some_and(|(s, tries, at)| *s == seen && *tries >= TRIES && at.elapsed() < self.retry_after) {
                continue;
            }
            self.next_id += 1;
            let result = read_bounded(&seen.path).and_then(|bytes| Icon::from_png(&bytes, self.next_id));
            match result {
                Ok(icon) => {
                    self.failed.remove(&seen.path);
                    self.read.insert(key, (seen, Arc::new(icon)));
                    changed = true;
                }
                Err(e) => {
                    // The last good icon of this function stays.
                    let tries = match self.failed.get(&seen.path) {
                        Some((s, tries, _)) if *s == seen => tries.saturating_add(1),
                        _ => 1,
                    };
                    log::warn!("Surface icon {}: not read ({e})", seen.path.display());
                    self.failed.insert(seen.path.clone(), (seen, tries, Instant::now()));
                }
            }
        }
        let mut names: Vec<&str> = self.read.keys().filter(|k| !unknown.contains(k)).map(String::as_str).collect();
        names.sort();
        let mut line = format!("Surface icons: {} in {ICON_DIR}/ ({})", names.len(), names.join(", "));
        if !unknown.is_empty() {
            unknown.sort();
            line += &format!("; not the name of a function, kept for an inverse text, a layer or a group: {}", unknown.join(", "));
        }
        if !doubles.is_empty() {
            line += &format!("; a second file for the same function, not used: {}", doubles.join(", "));
        }
        self.log_once(line);
        changed.then(|| self.read.iter().map(|(k, (_, icon))| (k.clone(), icon.clone())).collect())
    }

    fn log_once(&mut self, line: String) {
        if self.logged.as_ref() != Some(&line) {
            log::info!("{line}");
            self.logged = Some(line);
        }
    }
}

/// The icons the screens draw, as the icon thread last finished them.
#[derive(Default)]
pub struct IconShelf {
    icons: Icons,
    /// The thread that looks at the folder (`BackgroundFetch::watch`); it ends when the shelf goes.
    thread: Option<sdr_remote_core::background_fetch::BackgroundFetch<Icons>>,
    /// In a test: read here, at every `refresh`.
    #[cfg(any(test, feature = "testing"))]
    now: Option<Loader>,
}

impl IconShelf {
    /// A shelf whose thread looks at `dir` every `every`.
    pub fn watching(dir: PathBuf, every: Duration) -> Self {
        let thread = sdr_remote_core::background_fetch::BackgroundFetch::default();
        let mut loader = Loader::new(dir);
        if !thread.watch("surface-icons", every, move || loader.look()) {
            return Self::default();
        }
        let mut shelf = Self::default();
        shelf.thread = Some(thread);
        shelf
    }

    /// A shelf that reads `dir` at once at every `refresh`, for a test.
    #[cfg(any(test, feature = "testing"))]
    pub fn reading_now(dir: PathBuf) -> Self {
        let mut shelf = Self::default();
        shelf.now = Some(Loader::new(dir));
        shelf
    }

    /// Holds a picture of nothing under each of `names`, with that name as its bytes, and reads no
    /// folder, for a test.
    #[cfg(any(test, feature = "testing"))]
    pub fn set_for_test(&mut self, names: Vec<String>) {
        *self = Self::default();
        self.icons = names.into_iter().zip(1..).map(|(n, id)| (n.clone(), Arc::new(Icon { id, w: 0, h: 0, rgba: n.into_bytes() }))).collect();
    }

    /// The picture for `f`, if there is one that could be read.
    pub fn get(&self, f: RadioFunction) -> Option<Arc<Icon>> {
        self.icons.get(f.config_key()).cloned()
    }

    /// The picture with the name `text` (in lower case): the text of an inverse, or the name of a
    /// layer or a group. An older name of a function finds that function's picture.
    pub fn get_named(&self, text: &str) -> Option<Arc<Icon>> {
        let name = text.to_ascii_lowercase();
        self.icons.get(&name).cloned().or_else(|| self.get(RadioFunction::from_config_key(&name)?))
    }

    /// Takes over what the icon thread finished; never waits for it.
    pub fn refresh(&mut self) {
        if let Some(icons) = self.thread.as_ref().and_then(|t| t.take()) {
            self.icons = icons;
        }
        #[cfg(any(test, feature = "testing"))]
        if let Some(icons) = self.now.as_mut().and_then(Loader::look) {
            self.icons = icons;
        }
    }
}

/// A file's bytes, at most `ICON_FILE_MAX` of them: the bound is on what is read, so a file that
/// grew since the folder was looked at is refused too.
fn read_bounded(path: &Path) -> Result<Vec<u8>, String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    file.take(ICON_FILE_MAX + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > ICON_FILE_MAX {
        return Err(format!("larger than {ICON_FILE_MAX} bytes"));
    }
    Ok(bytes)
}

/// The PNG files in `dir` by their name without `.png` in lower case, with the path the folder
/// gave (on a file system that tells case apart, only that path opens it); none when there is no
/// such folder. A file the folder lists but cannot describe makes the whole look fail: a file
/// missing from an incomplete list would otherwise count as taken away.
fn list(dir: &Path) -> std::io::Result<Vec<(String, Seen)>> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut out: Vec<(String, Seen)> = Vec::new();
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        let png = path.file_name().and_then(|n| n.to_str()).is_some_and(is_icon_name);
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()).map(|s| s.to_ascii_lowercase()) else { continue };
        if !png {
            continue;
        }
        let meta = entry.metadata()?;
        if meta.is_file() {
            out.push((stem, Seen { path, modified: meta.modified().ok(), len: meta.len() }));
        }
    }
    out.sort_by(|a, b| a.1.path.cmp(&b.1.path));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;
    use std::sync::mpsc;

    fn png(colour: [u8; 3], size: u32) -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(size, size, image::Rgba([colour[0], colour[1], colour[2], 255]));
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).expect("encodes");
        out.into_inner()
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tl-icons-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    /// A picture being written (`PART_SUFFIX` after its name) is no picture of the folder, even a
    /// whole one: it is read only once it has its own name. Twice.
    #[test]
    fn a_picture_being_written_is_not_read() {
        let dir = temp_dir("part");
        std::fs::create_dir_all(&dir).unwrap();
        let file = format!("{}.png", RadioFunction::Ptt.config_key());
        assert!(is_icon_name(&file) && !is_icon_name(&format!("{file}{PART_SUFFIX}")), "the rule");
        let mut shelf = IconShelf::reading_now(dir.clone());
        for pass in 0..2 {
            let (part, whole) = (dir.join(format!("{file}{PART_SUFFIX}")), dir.join(&file));
            let _ = std::fs::remove_file(&whole);
            std::fs::write(&part, png([200, 0, 0], 16)).unwrap();
            shelf.refresh();
            assert!(shelf.get(RadioFunction::Ptt).is_none(), "pass {pass}: not while it is written");
            std::fs::rename(&part, &whole).unwrap();
            shelf.refresh();
            assert!(shelf.get(RadioFunction::Ptt).is_some(), "pass {pass}: read under its own name");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A picture named as a function is read and given to that function only; a name that is no
    /// function and a file that is no picture are left out; a changed file is read again, an
    /// unchanged one not, and one taken away is gone. Twice through, in the same shelf.
    #[test]
    fn the_icons_folder_is_read_as_it_changes() {
        let dir = temp_dir("changes");
        let mut shelf = IconShelf::reading_now(dir.clone());
        shelf.refresh();
        assert!(shelf.get(RadioFunction::ModeCycle).is_none(), "no folder, no icons");

        std::fs::create_dir_all(&dir).unwrap();
        let mode = dir.join(format!("{}.png", RadioFunction::ModeCycle.config_key()));
        std::fs::write(&mode, png([200, 0, 0], 16)).unwrap();
        // Upper case is the same name; the file is opened by the path the folder gave.
        let ptt = dir.join(format!("{}.PNG", RadioFunction::Ptt.config_key().to_uppercase()));
        std::fs::write(&ptt, png([0, 200, 0], 16)).unwrap();
        std::fs::write(dir.join("not_a_function.png"), png([0, 0, 200], 16)).unwrap();
        std::fs::write(dir.join(format!("{}.png", RadioFunction::AgcMode.config_key())), b"no picture").unwrap();
        std::fs::write(dir.join(format!("{}.txt", RadioFunction::NrToggle.config_key())), png([0, 0, 200], 16)).unwrap();
        for _ in 0..2 {
            shelf.refresh();
            let icon = shelf.get(RadioFunction::ModeCycle).expect("the mode cycle's picture");
            assert_eq!((icon.w, &icon.rgba[..3]), (16, &[200u8, 0, 0][..]));
            assert!(shelf.get(RadioFunction::Ptt).is_some(), "upper case");
            assert!(shelf.get(RadioFunction::AgcMode).is_none(), "no picture");
            assert!(shelf.get(RadioFunction::NrToggle).is_none(), "not a PNG");
            assert!(shelf.get(RadioFunction::Rx2ModeCycle).is_none(), "another function");
            assert!(shelf.get_named("NOT_A_FUNCTION").is_some(), "another name is kept under its own");
            assert!(shelf.get_named(RadioFunction::AgcMode.config_key()).is_none(), "no picture");
        }
        let first = shelf.get(RadioFunction::ModeCycle).unwrap().id;
        shelf.refresh();
        assert_eq!(shelf.get(RadioFunction::ModeCycle).unwrap().id, first, "nothing changed: not read again");
        // Another file changes: this one is still not read again.
        std::fs::write(&ptt, png([0, 200, 0], 20)).unwrap();
        shelf.refresh();
        assert_eq!(shelf.get(RadioFunction::ModeCycle).unwrap().id, first, "another changed: this one not read again");
        assert_eq!(shelf.get(RadioFunction::Ptt).unwrap().w, 20, "the changed one is");

        std::fs::write(&mode, png([0, 0, 200], 24)).unwrap();
        shelf.refresh();
        let changed = shelf.get(RadioFunction::ModeCycle).unwrap();
        assert_ne!(changed.id, first, "changed: read again");
        assert_eq!(&changed.rgba[..3], &[0, 0, 200]);

        std::fs::remove_file(&mode).unwrap();
        shelf.refresh();
        assert!(shelf.get(RadioFunction::ModeCycle).is_none(), "taken away");
        assert!(shelf.get(RadioFunction::Ptt).is_some(), "the others stay");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A file that cannot be read - half written, say - leaves the last good picture, and is tried
    /// again: also when it is then whole with the same length and time, as a copy that sets both
    /// first does. A file too large is not read.
    #[test]
    fn a_picture_that_cannot_be_read_leaves_the_last_good_one() {
        let dir = temp_dir("failed");
        std::fs::create_dir_all(&dir).unwrap();
        let mode = dir.join(format!("{}.png", RadioFunction::ModeCycle.config_key()));
        let at = SystemTime::now() - Duration::from_secs(60);
        let write = |bytes: &[u8]| {
            std::fs::write(&mode, bytes).unwrap();
            std::fs::File::options().write(true).open(&mode).unwrap().set_modified(at).unwrap();
        };
        let mut shelf = IconShelf::reading_now(dir.clone());
        write(&png([200, 0, 0], 16));
        shelf.refresh();
        let good = shelf.get(RadioFunction::ModeCycle).expect("read").id;
        let next = png([0, 200, 0], 20);
        // As it is being written: its full length, not yet its content. Another picture comes in
        // the same look, so the shelf gets a new set.
        write(&vec![0u8; next.len()]);
        std::fs::write(dir.join(format!("{}.png", RadioFunction::Ptt.config_key())), png([0, 0, 200], 16)).unwrap();
        shelf.refresh();
        assert!(shelf.get(RadioFunction::Ptt).is_some(), "the new set");
        assert_eq!(shelf.get(RadioFunction::ModeCycle).expect("the last good one stays").id, good);
        write(&next);
        shelf.refresh();
        let icon = shelf.get(RadioFunction::ModeCycle).expect("read again");
        assert_eq!((icon.w, &icon.rgba[..3]), (20, &[0u8, 200, 0][..]), "whole now, same length and time");
        // Too large: not read, the last good one stays.
        let mut big = png([0, 0, 200], 16);
        big.resize(ICON_FILE_MAX as usize + 1, 0);
        std::fs::write(&mode, &big).unwrap();
        shelf.refresh();
        assert_eq!(&shelf.get(RadioFunction::ModeCycle).expect("stays").rgba[..3], &[0, 200, 0]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A file that stays broken is tried twice, then left until `retry_after` has gone, then
    /// tried again; the bound on the bytes is on what is read.
    #[test]
    fn a_broken_file_is_tried_again_after_a_while() {
        let dir = temp_dir("broken");
        std::fs::create_dir_all(&dir).unwrap();
        let mode = dir.join(format!("{}.png", RadioFunction::ModeCycle.config_key()));
        std::fs::write(&mode, b"no picture").unwrap();
        let mut loader = Loader::new(dir.clone());
        loader.retry_after = Duration::from_millis(300);
        let tries = |loader: &Loader| loader.failed.get(&mode).map(|(_, n, _)| *n);
        loader.look();
        loader.look();
        assert_eq!(tries(&loader), Some(2), "twice at once");
        let read_so_far = loader.next_id;
        for _ in 0..3 {
            loader.look();
        }
        assert_eq!(loader.next_id, read_so_far, "then not read again for a while");
        std::thread::sleep(Duration::from_millis(350));
        loader.look();
        assert_eq!(loader.next_id, read_so_far + 1, "after the while, once more");
        assert_eq!(tries(&loader), Some(3));
        // The bound is on what is read.
        let big = dir.join("big.png");
        std::fs::write(&big, vec![0u8; ICON_FILE_MAX as usize + 1]).unwrap();
        assert!(read_bounded(&big).is_err());
        std::fs::write(&big, vec![0u8; ICON_FILE_MAX as usize]).unwrap();
        assert_eq!(read_bounded(&big).map(|b| b.len()), Ok(ICON_FILE_MAX as usize));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A folder that cannot be read (here: a file where the folder was) changes nothing; a
    /// folder that is gone takes the icons away.
    #[test]
    fn a_folder_that_cannot_be_read_changes_nothing() {
        let dir = temp_dir("unreadable");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("{}.png", RadioFunction::ModeCycle.config_key())), png([200, 0, 0], 16)).unwrap();
        let mut shelf = IconShelf::reading_now(dir.clone());
        shelf.refresh();
        assert!(shelf.get(RadioFunction::ModeCycle).is_some());
        std::fs::remove_dir_all(&dir).unwrap();
        std::fs::write(&dir, b"a file, not a folder").unwrap();
        assert!(list(&dir).is_err_and(|e| e.kind() != std::io::ErrorKind::NotFound));
        shelf.refresh();
        assert!(shelf.get(RadioFunction::ModeCycle).is_some(), "not readable: the icons stay");
        std::fs::remove_file(&dir).unwrap();
        shelf.refresh();
        assert!(shelf.get(RadioFunction::ModeCycle).is_none(), "gone: the icons go");
    }

    /// An older name of a function finds its picture as the panel file finds the function; with
    /// both names there, the function's own name counts.
    #[test]
    fn an_older_name_of_a_function_finds_its_picture() {
        let dir = temp_dir("names");
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(RadioFunction::from_config_key("rx1_volume"), Some(RadioFunction::VfoAVolume));
        std::fs::write(dir.join("rx1_volume.png"), png([200, 0, 0], 16)).unwrap();
        let mut shelf = IconShelf::reading_now(dir.clone());
        shelf.refresh();
        assert_eq!(&shelf.get(RadioFunction::VfoAVolume).expect("by its older name").rgba[..3], &[200, 0, 0]);
        assert_eq!(&shelf.get_named("RX1_VOLUME").expect("a layer of that name").rgba[..3], &[200, 0, 0]);
        assert!(shelf.get_named("rx2_volume").is_none(), "no file");
        std::fs::write(dir.join(format!("{}.png", RadioFunction::VfoAVolume.config_key())), png([0, 200, 0], 16)).unwrap();
        shelf.refresh();
        assert_eq!(&shelf.get(RadioFunction::VfoAVolume).expect("by its own name").rgba[..3], &[0, 200, 0]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Waits until `done`, at most ten seconds.
    fn until(mut done: impl FnMut() -> bool) -> bool {
        let end = Instant::now() + Duration::from_secs(10);
        while !done() {
            if Instant::now() > end {
                return false;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        true
    }

    /// The thread reads the folder, twice changed, and the shelf takes it over without ever
    /// waiting for it; a dropped shelf's thread ends, whether it had something to send or not.
    #[test]
    fn the_icon_thread_reads_the_folder() {
        let dir = temp_dir("thread");
        std::fs::create_dir_all(&dir).unwrap();
        let mode = dir.join(format!("{}.png", RadioFunction::ModeCycle.config_key()));
        std::fs::write(&mode, png([200, 0, 0], 16)).unwrap();
        let mut shelf = IconShelf::watching(dir.clone(), Duration::from_millis(10));
        assert!(until(|| {
            shelf.refresh();
            shelf.get(RadioFunction::ModeCycle).is_some()
        }));
        for (colour, size) in [([0, 200, 0], 20), ([0, 0, 200], 24)] {
            std::fs::write(&mode, png(colour, size)).unwrap();
            assert!(until(|| {
                shelf.refresh();
                shelf.get(RadioFunction::ModeCycle).is_some_and(|i| i.w == size)
            }), "changed to {size}");
        }
        let running = shelf.thread.as_ref().expect("a thread").running();
        drop(shelf);
        assert!(until(|| !running.load(Ordering::Relaxed)), "the thread ends");
        let _ = std::fs::remove_dir_all(&dir);

        // Nothing to send, ever: `refresh` does not wait, and the thread still ends.
        let empty = temp_dir("thread-none");
        let (done_tx, done_rx) = mpsc::channel();
        let shelf = IconShelf::watching(empty.clone(), Duration::from_millis(10));
        let running = shelf.thread.as_ref().expect("a thread").running();
        std::thread::spawn(move || {
            let mut shelf = shelf;
            for _ in 0..20 {
                shelf.refresh();
            }
            let _ = done_tx.send(shelf.get(RadioFunction::ModeCycle).is_none());
        });
        assert_eq!(done_rx.recv_timeout(Duration::from_secs(5)), Ok(true), "refresh returns at once");
        assert!(until(|| !running.load(Ordering::Relaxed)), "ends without having sent");

        // Dropped before the thread published anything.
        let early = temp_dir("thread-early");
        std::fs::create_dir_all(&early).unwrap();
        std::fs::write(early.join(format!("{}.png", RadioFunction::ModeCycle.config_key())), png([200, 0, 0], 16)).unwrap();
        let shelf = IconShelf::watching(early.clone(), Duration::from_millis(10));
        let running = shelf.thread.as_ref().expect("a thread").running();
        drop(shelf);
        assert!(until(|| !running.load(Ordering::Relaxed)), "ends when dropped at once");
        let _ = std::fs::remove_dir_all(&early);
    }
}
