//! The layouts of the game clients: what the DLL (and the outside reader) need to know
//! about a version of the game — code signatures, classes, field offsets.
//!
//! They are files on this machine, in the `layouts` folder of the data directory: one
//! `.json` file per version of the game executable, named after it (`0.9.3.3261.json`), in
//! the format apps/dll/src/game/layout/spec.hpp describes. Nothing about the game is built
//! into the code. When the game is updated, a player makes the file for the new version
//! (a copy of the latest, with what moved put right) and NosVibeBOT takes it at once: the
//! folder is looked at again every moment, no restart is needed.
//!
//! The layouts NosVibeBOT was built with are written into the folder the first time, and
//! never over a file that is there. For a version without a file of its own, the layout of
//! the highest version is used, which the UI shows as not made for it.

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, ensure};
use nosvibebot_game::ClientLayout;
use nosvibebot_link::{Layout, LayoutSource};
use serde::Serialize;
use serde_json::{Map, Value};
use tokio::sync::watch;

/// The layouts this NosVibeBOT was built with, by the version of the game they are for.
const BUILT_IN: [(&str, &str); 4] = [
    ("0.9.3.3246", include_str!("../layouts/0.9.3.3246.json")),
    ("0.9.3.3261", include_str!("../layouts/0.9.3.3261.json")),
    ("0.9.3.3262", include_str!("../layouts/0.9.3.3262.json")),
    ("0.9.3.3263", include_str!("../layouts/0.9.3.3263.json")),
];

/// How long the folder is trusted to be as it was last read.
const READ_AGAIN_AFTER: Duration = Duration::from_secs(1);

/// A client's version and the layout it is read with.
#[derive(Debug, Clone, Default)]
pub struct Resolved {
    pub game_version: Option<String>,
    pub layout: Option<Arc<Layout>>,
}

impl Resolved {
    /// What the UI is told about it; `problem` is what the DLL said of it, if anything.
    pub fn describe(&self, problem: Option<String>) -> ClientLayout {
        let layout_version = self.layout.as_ref().map(|layout| layout.game_version.clone());
        ClientLayout {
            exact: layout_version.is_some() && layout_version == self.game_version,
            game_version: self.game_version.clone(),
            layout_version,
            problem,
        }
    }
}

pub struct Layouts {
    folder: PathBuf,
    state: Mutex<State>,
    /// Bumped whenever the layouts in the folder change.
    changed: watch::Sender<u64>,
}

#[derive(Default)]
struct State {
    /// The layouts in the folder, by the version they are for.
    layouts: HashMap<String, Arc<Layout>>,
    /// The files they were read from, as they were then: when written, and how long.
    files: Vec<(PathBuf, Option<SystemTime>, u64)>,
    read_at: Option<Instant>,
    /// The versions of the executables seen, by path, with the time the file was written.
    versions: HashMap<PathBuf, (Option<SystemTime>, Option<String>)>,
}

impl Layouts {
    /// The layouts of a folder. The ones NosVibeBOT was built with are put there first,
    /// where there is no file for their version yet.
    pub fn open(folder: PathBuf) -> Self {
        if let Err(e) = fs::create_dir_all(&folder) {
            tracing::warn!("cannot make the folder {}: {e}", folder.display());
        }
        for (version, text) in BUILT_IN {
            let path = folder.join(format!("{version}.json"));
            if !path.exists()
                && let Err(e) = fs::write(&path, text)
            {
                tracing::warn!("cannot write {}: {e}", path.display());
            }
        }
        Self { folder, state: Mutex::default(), changed: watch::Sender::new(0) }
    }

    /// Where the layout files are.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// The versions of the game there is a layout for, the lowest first.
    pub fn versions(&self) -> Vec<String> {
        let mut state = self.state.lock().unwrap();
        self.read(&mut state);
        let mut versions: Vec<String> = state.layouts.keys().cloned().collect();
        versions.sort_by_key(|version| order(version));
        versions
    }

    /// The version of the game executable at `path` and the layout for it. Blocking: reads files.
    pub fn for_executable(&self, path: &Path) -> Resolved {
        let game_version = self.version_of(path);
        let layout = game_version.as_deref().and_then(|version| self.for_version(version));
        Resolved { game_version, layout }
    }

    /// The same for the executable of the process `pid`.
    pub fn for_pid(&self, pid: u32) -> Resolved {
        crate::executable_of(pid).map(|path| self.for_executable(&path)).unwrap_or_default()
    }

    /// The layout for a version of the game: the one made for it, or else the one for the
    /// highest version there is a file for; none if the folder has no layout at all.
    pub fn for_version(&self, version: &str) -> Option<Arc<Layout>> {
        let mut state = self.state.lock().unwrap();
        self.read(&mut state);
        state.layouts.get(version).or_else(|| state.layouts.values().max_by_key(|layout| order(&layout.game_version))).cloned()
    }

    /// Reads the folder again, if it was not just read and its files are not as they were.
    fn read(&self, state: &mut State) {
        if state.read_at.is_some_and(|at| at.elapsed() < READ_AGAIN_AFTER) {
            return;
        }
        state.read_at = Some(Instant::now());
        let mut files: Vec<(PathBuf, Option<SystemTime>, u64)> = fs::read_dir(&self.folder)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("json")))
            .map(|path| {
                let meta = fs::metadata(&path).ok();
                let written = meta.as_ref().and_then(|meta| meta.modified().ok());
                (path, written, meta.map(|meta| meta.len()).unwrap_or_default())
            })
            .collect();
        files.sort();
        if files == state.files {
            return;
        }
        let first = state.files.is_empty() && state.layouts.is_empty();
        state.layouts.clear();
        for (path, ..) in &files {
            let Some(version) = path.file_stem().and_then(|stem| stem.to_str()) else { continue };
            let data = fs::read_to_string(path).map_err(|e| e.to_string()).and_then(|text| {
                // A file saved by an editor that marks it as UTF-8 starts with that mark.
                serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())
            });
            match data {
                Ok(mut data) if data.is_object() => {
                    complete(&mut data, version);
                    state.layouts.insert(version.to_owned(), Arc::new(Layout::new(version.to_owned(), data)));
                }
                Ok(_) => tracing::warn!("{} is not a layout: it is left out", path.display()),
                Err(e) => tracing::warn!("{} cannot be read as a layout ({e}): it is left out", path.display()),
            }
        }
        state.files = files;
        let mut versions: Vec<&str> = state.layouts.keys().map(String::as_str).collect();
        versions.sort_by_key(|version| order(version));
        match (first, versions.is_empty()) {
            (_, true) => tracing::warn!("no layouts in {}: NosVibeBOT cannot read any game client", self.folder.display()),
            (true, false) => tracing::info!("layouts for game versions {} read from {}", versions.join(", "), self.folder.display()),
            (false, false) => tracing::info!("the layouts changed: now for game versions {}", versions.join(", ")),
        }
        self.changed.send_modify(|generation| *generation += 1);
    }

    /// The version of a game executable, remembered until the file changes.
    pub fn version_of(&self, path: &Path) -> Option<String> {
        let modified = fs::metadata(path).and_then(|meta| meta.modified()).ok();
        if let Some((known, version)) = self.state.lock().unwrap().versions.get(path)
            && *known == modified
        {
            return version.clone();
        }
        let version = crate::file_version(path);
        self.state.lock().unwrap().versions.insert(path.to_owned(), (modified, version.clone()));
        version
    }

    /// Resolves whenever the layouts change.
    pub fn subscribe(&self) -> watch::Receiver<u64> {
        self.changed.subscribe()
    }
}

impl LayoutSource for Layouts {
    fn for_pid(&self, pid: u32) -> Option<Arc<Layout>> {
        Layouts::for_pid(self, pid).layout
    }

    fn changes(&self) -> watch::Receiver<u64> {
        self.subscribe()
    }
}

/// What versions are ordered by: their numbers, one after the other.
fn order(version: &str) -> Vec<u64> {
    version.split('.').map(|part| part.parse().unwrap_or_default()).collect()
}

// ---- the files, for whoever edits them ---------------------------------------------------

/// The parts of a layout whose entries are counted.
const SECTIONS: [&str; 5] = ["globals", "functions", "classes", "fields", "constants"];

/// A layout file, as the layout editor lists it.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LayoutFile {
    pub game_version: String,
    /// Unix seconds.
    pub updated_at: u64,
    /// How many entries each section has.
    pub counts: Map<String, Value>,
    /// Why the file cannot be used, if it cannot.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
}

impl Layouts {
    /// The layout files in the folder, one per version of the game, the lowest first.
    pub fn files(&self) -> Result<Vec<LayoutFile>> {
        let files = fs::read_dir(&self.folder).with_context(|| format!("cannot read {}", self.folder.display()))?;
        let mut layouts: Vec<LayoutFile> = files
            .flatten()
            .filter_map(|file| {
                let path = file.path();
                let version = path.file_stem()?.to_str()?.to_owned();
                (path.extension()? == "json" && is_version(&version)).then(|| describe(version, &path))
            })
            .collect();
        layouts.sort_by_key(|layout| order(&layout.game_version));
        Ok(layouts)
    }

    /// The layout for a version of the game, as its file holds it.
    pub fn file(&self, version: &str) -> Result<Value> {
        read_layout(&self.path(version)?)
    }

    /// Writes the layout for a version of the game. Game clients of that version that are
    /// found from now on get it: the folder is looked at again every moment.
    pub fn save(&self, version: &str, data: &Value) -> Result<()> {
        ensure!(data.is_object(), "a layout is a JSON object");
        let path = self.path(version)?;
        // Written next to the file and moved over it, so that no half of a layout is ever read.
        let draft = path.with_extension("json.tmp");
        fs::write(&draft, serde_json::to_vec_pretty(data)?).with_context(|| format!("cannot write {}", draft.display()))?;
        fs::rename(&draft, &path).with_context(|| format!("cannot write {}", path.display()))
    }

    /// Deletes the layout for a version of the game. One NosVibeBOT was built with is put
    /// back the next time NosVibeBOT starts.
    pub fn remove(&self, version: &str) -> Result<()> {
        let path = self.path(version)?;
        fs::remove_file(&path).with_context(|| format!("cannot delete {}", path.display()))
    }

    /// Where the layout for a version is kept. The version comes from the UI and becomes a
    /// file name, so nothing but numbers and dots is let through.
    fn path(&self, version: &str) -> Result<PathBuf> {
        ensure!(is_version(version), "'{version}' is not a version of the game");
        Ok(self.folder.join(format!("{version}.json")))
    }
}

fn describe(game_version: String, path: &Path) -> LayoutFile {
    let modified = fs::metadata(path).ok().and_then(|meta| meta.modified().ok());
    let updated_at = modified.and_then(|time| time.duration_since(UNIX_EPOCH).ok()).map(|since| since.as_secs()).unwrap_or_default();
    let (data, problem) = match read_layout(path) {
        Ok(data) => (data, None),
        Err(e) => (Value::Null, Some(format!("{e:#}"))),
    };
    let count = |section: &str| data.get(section).and_then(Value::as_object).map_or(0, Map::len);
    let counts = SECTIONS.iter().map(|section| (section.to_string(), count(section).into())).collect();
    LayoutFile { game_version, updated_at, counts, problem }
}

/// Adds to a layout what the built-in one of its version has and it lacks (the newest built-in
/// one for a version NosVibeBOT has none of): a file written by an older NosVibeBOT does not know
/// what a newer DLL asks for. What the file says stays.
fn complete(data: &mut Value, version: &str) {
    let built_in = BUILT_IN.iter().find(|(known, _)| *known == version).or_else(|| BUILT_IN.iter().max_by_key(|(known, _)| order(known)));
    let Some((_, text)) = built_in else { return };
    let Ok(Value::Object(built_in)) = serde_json::from_str::<Value>(text) else { return };
    let Some(data) = data.as_object_mut() else { return };
    for (section, entries) in built_in {
        let Value::Object(entries) = entries else { continue };
        let Value::Object(known) = data.entry(section).or_insert_with(|| Value::Object(Map::new())) else { continue };
        for (key, entry) in entries {
            known.entry(key).or_insert(entry);
        }
    }
}

fn read_layout(path: &Path) -> Result<Value> {
    let text = fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))?;
    // Editors of Windows like to put a byte order mark first.
    let data: Value =
        serde_json::from_str(text.trim_start_matches('\u{feff}')).with_context(|| format!("{} is not JSON", path.display()))?;
    ensure!(data.is_object(), "{} is not a layout", path.display());
    Ok(data)
}

/// Whether a text is a version of the game, as `1.2.3.4`: up to four numbers.
fn is_version(text: &str) -> bool {
    let parts: Vec<&str> = text.split('.').collect();
    parts.len() <= 4 && parts.iter().all(|part| (1..=5).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(PathBuf);

    impl Folder {
        fn new() -> Self {
            Self(std::env::temp_dir().join(format!("nosvibebot-layouts-{}", uuid::Uuid::new_v4())))
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// Lets the folder be read again at once.
    fn forget_reading(layouts: &Layouts) {
        layouts.state.lock().unwrap().read_at = None;
    }

    #[test]
    fn a_layout_of_an_older_nosvibebot_gets_what_it_lacks_from_the_built_in_one() {
        let mut data = serde_json::json!({ "fields": { "player.kName": { "offset": "0x999" } } });
        complete(&mut data, "0.9.3.3263");
        assert_eq!(data["fields"]["player.kName"]["offset"], "0x999", "what the file says stays");
        assert!(data["fields"]["player.kMorph"].is_object());
        assert!(data["constants"]["player.kPortraitBase"].is_object());
        // A version NosVibeBOT has no layout of: what the newest one says.
        let mut newer = serde_json::json!({ "fields": {} });
        complete(&mut newer, "0.9.3.9999");
        assert_eq!(newer["fields"]["player.kMorph"], data["fields"]["player.kMorph"]);
    }

    #[test]
    fn the_built_in_layouts_are_written_once_and_never_over_a_file() {
        let folder = Folder::new();
        let layouts = Layouts::open(folder.0.clone());
        assert_eq!(layouts.versions(), ["0.9.3.3246", "0.9.3.3261", "0.9.3.3262", "0.9.3.3263"]);
        // Each build is read with its own: 3262 is not 3263, whose inventory is larger.
        for version in ["0.9.3.3262", "0.9.3.3263"] {
            assert_eq!(layouts.for_version(version).unwrap().game_version, version);
        }

        fs::write(folder.0.join("0.9.3.3261.json"), r#"{"globals":{"mine":{"pattern":"AA"}}}"#).unwrap();
        let again = Layouts::open(folder.0.clone());
        assert_eq!(again.for_version("0.9.3.3261").unwrap().data()["globals"]["mine"]["pattern"], "AA");
    }

    #[test]
    fn a_version_without_a_file_gets_the_highest_and_a_new_file_is_taken_at_once() {
        let folder = Folder::new();
        let layouts = Layouts::open(folder.0.clone());
        let resolved = Resolved { game_version: Some("0.9.4.10".into()), layout: layouts.for_version("0.9.4.10") };
        assert_eq!(resolved.layout.as_ref().unwrap().game_version, "0.9.3.3263");
        assert!(!resolved.describe(None).exact);

        let mut changes = layouts.subscribe();
        changes.borrow_and_update();
        fs::write(folder.0.join("0.9.4.10.json"), r#"{"note":"mine","globals":{"g":{"pattern":"AA","note":"where"}}}"#).unwrap();
        forget_reading(&layouts);
        let layout = layouts.for_version("0.9.4.10").unwrap();
        assert_eq!(layout.game_version, "0.9.4.10");
        assert_eq!(layout.data()["globals"]["g"], serde_json::json!({ "pattern": "AA" }), "what the file says");
        assert!(!layout.text().contains("note"), "the notes are not for the DLL");
        // What it lacks, from the newest layout NosVibeBOT has.
        assert!(layout.data()["fields"]["player.kMorph"].is_object());
        assert!(changes.has_changed().unwrap());
        // 0.9.4.10 is higher than 0.9.4.9, as numbers and not as text.
        assert_eq!(layouts.for_version("0.9.4.9").unwrap().game_version, "0.9.4.10");
    }

    #[test]
    fn a_file_that_is_not_a_layout_is_left_out() {
        let folder = Folder::new();
        let layouts = Layouts::open(folder.0.clone());
        fs::write(folder.0.join("9.9.9.9.json"), "{ not json").unwrap();
        forget_reading(&layouts);
        assert_eq!(layouts.for_version("9.9.9.9").unwrap().game_version, "0.9.3.3263");
    }

    #[test]
    fn only_versions_become_file_names() {
        assert!(is_version("0.9.3.3261"));
        assert!(is_version("12"));
        assert!(!is_version(""));
        assert!(!is_version("..\\settings"));
        assert!(!is_version("1.2.3.4.5"));
        assert!(!is_version("1..2"));
        assert!(!is_version("1.x"));
    }

    #[test]
    fn versions_sort_as_numbers() {
        assert!(order("0.9.3.3261") > order("0.9.3.999"));
    }
}
