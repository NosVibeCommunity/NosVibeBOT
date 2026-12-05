//! The library of the player: their configs, their sets, and which configs each character
//! plays (its loadout). All of it is `.yaml` files in the data directory of NosVibeBOT, which
//! can be copied, shared and edited by hand:
//!
//! * `configs/<id>.yaml` — a config, in the shape the UI downloads and takes back.
//! * `sets/<id>.yaml` — a set: a loadout with a name, to give a character in one go.
//! * `characters/<character id>.yaml` — the loadout of a character.
//!
//! The files are read once, when NosVibeBOT starts (a loadout: the first time its character
//! is seen), and written whenever something changes. A file that cannot be read is left
//! alone and said in the log.
//!
//! A config or a set is kept in the file named after its id. One that the player put there
//! under another name (`Farm.skills.yaml`) is given that name when NosVibeBOT starts; where
//! that cannot be done, it stays where it is, and changing and deleting it reach it there.
//!
//! What cannot be written is still played: the library holds it until NosVibeBOT closes, and
//! whoever asked is told that it was not saved. Saving it again tries again.

use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
    time::UNIX_EPOCH,
};

use crate::config::{Config, Loadout};
use anyhow::{Context, Result, anyhow, ensure};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

/// A set: a loadout with a name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ConfigSet {
    pub id: String,
    pub name: String,
    pub loadout: Loadout,
}

pub struct Library {
    /// The data directory: where the three folders are.
    root: PathBuf,
    state: Mutex<State>,
}

struct State {
    configs: HashMap<String, Config>,
    config_files: Shelf,
    sets: Vec<ConfigSet>,
    set_files: Shelf,
    /// What the characters that were seen play.
    characters: HashMap<u32, Loadout>,
}

impl Library {
    /// Reads the library kept in a data directory.
    pub fn open(root: PathBuf) -> Self {
        let (config_files, configs) = Shelf::read::<Config>(root.join("configs"), "config", |config| &config.id);
        let (set_files, mut sets) = Shelf::read::<ConfigSet>(root.join("sets"), "set", |set| &set.id);
        sets.sort_by_key(|set| set.name.to_lowercase());
        let configs = configs.into_iter().map(|config| (config.id.clone(), config)).collect();
        Self { root, state: Mutex::new(State { configs, config_files, sets, set_files, characters: HashMap::new() }) }
    }

    // ---- configs --------------------------------------------------------------------

    pub fn config(&self, id: &str) -> Option<Config> {
        self.state.lock().unwrap().configs.get(id).cloned()
    }

    /// Every config, by name.
    pub fn configs(&self) -> Vec<Config> {
        let mut configs: Vec<Config> = self.state.lock().unwrap().configs.values().cloned().collect();
        configs.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then_with(|| a.id.cmp(&b.id)));
        configs
    }

    /// When the file of a config was last written, in Unix seconds; 0 if it cannot be told.
    pub fn written(&self, id: &str) -> u64 {
        let path = self.state.lock().unwrap().config_files.path(id);
        let modified = path.ok().and_then(|path| fs::metadata(path).ok()).and_then(|meta| meta.modified().ok());
        modified.and_then(|time| time.duration_since(UNIX_EPOCH).ok()).map(|since| since.as_secs()).unwrap_or_default()
    }

    /// Takes configs as they are now: they were made, or changed. Fails if one of them
    /// could not be written; it is held all the same, until NosVibeBOT closes.
    pub fn put(&self, configs: &[Config]) -> Result<()> {
        let mut state = self.state.lock().unwrap();
        let mut failed = Vec::new();
        for config in configs {
            // One that could not be written the last time is written now, changed or not.
            if state.configs.get(&config.id) == Some(config) && !state.config_files.unsaved.contains(&config.id) {
                continue;
            }
            match state.config_files.write(&config.id, config) {
                Ok(Ok(())) => {}
                Ok(Err(e)) => failed.push(format!("'{}' was not saved: {e:#}", config.name)),
                // Without a file name there is nothing to hold it under either.
                Err(e) => {
                    failed.push(format!("'{}' was not kept: {e:#}", config.name));
                    continue;
                }
            }
            state.configs.insert(config.id.clone(), config.clone());
        }
        told(failed)
    }

    /// Deletes configs. Fails if a file of one could not be deleted: it is gone until
    /// NosVibeBOT starts again.
    pub fn remove(&self, ids: &[String]) -> Result<()> {
        let mut state = self.state.lock().unwrap();
        let mut failed = Vec::new();
        for id in ids {
            state.configs.remove(id);
            failed.extend(state.config_files.remove(id));
        }
        told(failed)
    }

    // ---- sets -----------------------------------------------------------------------

    pub fn sets(&self) -> Vec<ConfigSet> {
        self.state.lock().unwrap().sets.clone()
    }

    /// Keeps a set: a new one, or one that changed. Fails if it could not be written; it
    /// is held all the same, until NosVibeBOT closes.
    pub fn put_set(&self, set: ConfigSet) -> Result<()> {
        // The file is written under the lock: two saves of a set never write at once, and
        // the one that came last is the one both the file and the library hold.
        let mut state = self.state.lock().unwrap();
        let written = state.set_files.write(&set.id, &set)?.with_context(|| format!("the set '{}' was not saved", set.name));
        match state.sets.iter_mut().find(|known| known.id == set.id) {
            Some(known) => *known = set,
            None => state.sets.push(set),
        }
        written
    }

    /// Deletes a set. Fails if its file could not be deleted: it is gone until NosVibeBOT
    /// starts again.
    pub fn remove_set(&self, id: &str) -> Result<()> {
        let mut state = self.state.lock().unwrap();
        state.sets.retain(|set| set.id != id);
        told(state.set_files.remove(id))
    }

    // ---- loadouts -------------------------------------------------------------------

    /// What a character plays; nothing if it was never given anything.
    pub fn loadout(&self, character_id: u32) -> Loadout {
        let mut state = self.state.lock().unwrap();
        if let Some(loadout) = state.characters.get(&character_id) {
            return loadout.clone();
        }
        let loadout = match read::<Loadout>(&self.loadout_path(character_id)) {
            Ok(loadout) => loadout.unwrap_or_default(),
            Err(e) => {
                tracing::warn!("{e:#}: the character plays nothing until it is given something");
                Loadout::default()
            }
        };
        state.characters.insert(character_id, loadout.clone());
        loadout
    }

    /// Gives a character a loadout. It plays it even if the file cannot be written; then
    /// this fails, and what it plays is forgotten when NosVibeBOT closes.
    pub fn equip(&self, character_id: u32, loadout: Loadout) -> Result<()> {
        let path = self.loadout_path(character_id);
        self.state.lock().unwrap().characters.insert(character_id, loadout.clone());
        write(&path, &loadout).context("what the character plays could not be saved")
    }

    fn loadout_path(&self, character_id: u32) -> PathBuf {
        self.root.join("characters").join(format!("{character_id}.yaml"))
    }
}

/// The files of one folder: those of the configs, or those of the sets. The two never mix,
/// though a config and a set may well have the same id.
struct Shelf {
    folder: PathBuf,
    /// What is kept here, in a word, for when something goes wrong: `config`.
    what: &'static str,
    /// Where one is kept that is not in the file named after its id, by its id.
    elsewhere: HashMap<String, PathBuf>,
    /// More files that hold the same id as one that was read, by that id: they were left
    /// out, and go when it is deleted.
    doubles: HashMap<String, Vec<PathBuf>>,
    /// The ones the library holds but could not write, by their ids.
    unsaved: HashSet<String>,
}

impl Shelf {
    /// Everything in the `.yaml` files of a folder that can be read (`id` tells the id of
    /// each), and the shelf that knows where each came from.
    ///
    /// Of several files with the same id, the one named after it counts, or else the first
    /// by name. A file with another name is given the name of its id, unless a file of that
    /// name is there already (one that cannot be read, say): then it stays where it is.
    fn read<T: DeserializeOwned>(folder: PathBuf, what: &'static str, id: impl Fn(&T) -> &str) -> (Self, Vec<T>) {
        let mut shelf = Self { folder, what, elsewhere: HashMap::new(), doubles: HashMap::new(), unsaved: HashSet::new() };
        let Ok(entries) = fs::read_dir(&shelf.folder) else { return (shelf, Vec::new()) };
        let mut files: Vec<PathBuf> =
            entries.flatten().map(|entry| entry.path()).filter(|path| path.extension().is_some_and(|ext| ext == "yaml")).collect();
        // In the same order every time, so that the same file wins every time.
        files.sort();

        // What can be read, with whether the file is named after the id it holds. Windows
        // does not tell `A.yaml` from `a.yaml`, so neither is told apart here.
        let mut read_files = Vec::new();
        for path in files {
            match read::<T>(&path) {
                Ok(Some(value)) if is_id(id(&value)) => {
                    let named = path.file_stem().and_then(|stem| stem.to_str()).is_some_and(|stem| stem.eq_ignore_ascii_case(id(&value)));
                    read_files.push((path, named, value));
                }
                Ok(Some(value)) => tracing::warn!("{} is left out: its id, '{}', is not a UUID", path.display(), id(&value)),
                Ok(None) => {}
                Err(e) => tracing::warn!("{e:#}: it is left out"),
            }
        }
        // The ones named after their ids first: they win over the others.
        read_files.sort_by_key(|(_, named, _)| !named);

        let mut found: Vec<T> = Vec::new();
        for (path, named, value) in read_files {
            let key = id(&value).to_owned();
            if found.iter().any(|known| id(known) == key) {
                tracing::warn!("{} is left out: another file holds the {what} {key} too", path.display());
                shelf.doubles.entry(key).or_default().push(path);
                continue;
            }
            let own = shelf.folder.join(format!("{key}.yaml"));
            if path != own {
                // A file of that name that is in the way was not read (or is this very
                // file, under Windows): it is left alone, and this one stays where it is.
                let moved = !named && !own.exists() && fs::rename(&path, &own).is_ok();
                match moved {
                    true => tracing::info!("{} is now {}, after its id", path.display(), own.display()),
                    false => {
                        shelf.elsewhere.insert(key, path);
                    }
                }
            }
            found.push(value);
        }
        (shelf, found)
    }

    /// Where the one with this id is kept. The id comes from outside and may become a file
    /// name, so nothing but the characters of a UUID is let through.
    fn path(&self, id: &str) -> Result<PathBuf> {
        ensure!(is_id(id), "'{id}' is not the id of a {}", self.what);
        Ok(self.elsewhere.get(id).cloned().unwrap_or_else(|| self.folder.join(format!("{id}.yaml"))))
    }

    /// Writes one to its file. Fails outright if its id cannot name a file; otherwise
    /// answers with whether it was written, and remembers if it was not.
    fn write<T: Serialize>(&mut self, id: &str, value: &T) -> Result<Result<()>> {
        let written = write(&self.path(id)?, value);
        match written.is_ok() {
            true => self.unsaved.remove(id),
            false => self.unsaved.insert(id.to_owned()),
        };
        Ok(written)
    }

    /// Deletes every file that holds the one with this id. Answers with what could not be
    /// deleted, and why.
    fn remove(&mut self, id: &str) -> Vec<String> {
        let Ok(path) = self.path(id) else { return Vec::new() };
        self.elsewhere.remove(id);
        self.unsaved.remove(id);
        let doubles = self.doubles.remove(id).unwrap_or_default();
        std::iter::once(path).chain(doubles).filter_map(|file| delete(&file).err()).map(|e| format!("{e:#}")).collect()
    }
}

fn is_id(id: &str) -> bool {
    id.len() == 36 && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
}

/// `None` if there is no such file.
fn read<T: DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(serde_yaml::from_slice(&bytes).with_context(|| format!("cannot make sense of {}", path.display()))?)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("cannot read {}", path.display())),
    }
}

/// What went wrong, as one failure; none if nothing did.
fn told(failed: Vec<String>) -> Result<()> {
    match failed.is_empty() {
        true => Ok(()),
        false => Err(anyhow!(failed.join("; "))),
    }
}

fn write<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).with_context(|| format!("cannot make the folder {}", folder.display()))?;
    }
    // Written next to the file and moved over it, so that a crash never leaves half a file.
    let draft = path.with_extension("yaml.tmp");
    fs::write(&draft, serde_yaml::to_string(value)?).with_context(|| format!("cannot write {}", draft.display()))?;
    fs::rename(&draft, path).with_context(|| format!("cannot write {}", path.display()))
}

fn delete(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e).with_context(|| format!("cannot delete {}", path.display())),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const A: &str = "6f1c0c1e-0000-4000-8000-00000000000a";
    const B: &str = "6f1c0c1e-0000-4000-8000-00000000000b";

    /// A data directory of its own, gone when the test is over.
    struct Folder(PathBuf);

    impl Folder {
        fn new() -> Self {
            Self(std::env::temp_dir().join(format!("nosvibebot-library-{}", uuid::Uuid::new_v4())))
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn config(id: &str, name: &str) -> Config {
        serde_json::from_value(json!({ "id": id, "name": name, "kind": "skills", "config": { "rules": [] } })).unwrap()
    }

    fn skills(id: &str) -> Loadout {
        Loadout { skills: Some(id.into()), ..Loadout::default() }
    }

    #[test]
    fn what_it_is_given_is_there_the_next_time() {
        let folder = Folder::new();
        let library = Library::open(folder.0.clone());
        assert_eq!(library.loadout(7), Loadout::default());

        library.put(&[config(A, "First"), config(B, "Second")]).unwrap();
        library.put(&[config(A, "Renamed")]).unwrap();
        library.equip(7, skills(A)).unwrap();
        library.put_set(ConfigSet { id: B.into(), name: "Farm".into(), loadout: skills(B) }).unwrap();

        let again = Library::open(folder.0.clone());
        assert_eq!(again.config(A).unwrap().name, "Renamed");
        assert_eq!(again.configs().len(), 2);
        assert_eq!(again.loadout(7), skills(A));
        assert_eq!(again.sets()[0].name, "Farm");
        assert!(again.written(A) > 0);

        again.remove(&[A.into()]).unwrap();
        again.remove_set(B).unwrap();
        let last = Library::open(folder.0.clone());
        assert!(last.config(A).is_none() && last.config(B).is_some() && last.sets().is_empty());
    }

    #[test]
    fn an_id_never_names_a_file_elsewhere() {
        let folder = Folder::new();
        let library = Library::open(folder.0.clone());
        assert!(library.put(&[config("..\\..\\evil", "Evil")]).is_err());
        assert!(library.config("..\\..\\evil").is_none());
        assert!(library.put_set(ConfigSet { id: "../evil".into(), name: "Evil".into(), loadout: Loadout::default() }).is_err());
        assert!(!folder.0.parent().unwrap().join("evil.yaml").exists());
    }

    #[test]
    fn a_file_under_another_name_is_changed_and_deleted_too() {
        let folder = Folder::new();
        let configs = folder.0.join("configs");
        fs::create_dir_all(&configs).unwrap();
        let text = serde_yaml::to_string(&config(A, "Farm")).unwrap();
        fs::write(configs.join("Farm.skills.yaml"), &text).unwrap();
        // One that has its own file already, and a copy of it under another name.
        fs::write(configs.join(format!("{B}.yaml")), serde_yaml::to_string(&config(B, "Mine")).unwrap()).unwrap();
        fs::write(configs.join("Old copy.yaml"), serde_yaml::to_string(&config(B, "Stale")).unwrap()).unwrap();

        let library = Library::open(folder.0.clone());
        assert_eq!(library.config(A).unwrap().name, "Farm");
        assert_eq!(library.config(B).unwrap().name, "Mine");
        assert!(!configs.join("Farm.skills.yaml").exists() && configs.join(format!("{A}.yaml")).exists());

        library.put(&[config(A, "Renamed")]).unwrap();
        assert_eq!(Library::open(folder.0.clone()).config(A).unwrap().name, "Renamed");

        library.remove(&[A.into(), B.into()]).unwrap();
        assert!(Library::open(folder.0.clone()).configs().is_empty());
        assert_eq!(fs::read_dir(&configs).unwrap().count(), 0);
    }

    #[test]
    fn a_file_that_is_in_the_way_is_left_alone() {
        let folder = Folder::new();
        let configs = folder.0.join("configs");
        fs::create_dir_all(&configs).unwrap();
        // The file named after the id makes no sense; a good copy lies next to it.
        let broken = configs.join(format!("{A}.yaml"));
        fs::write(&broken, "kind: [").unwrap();
        let good = configs.join("Farm.skills.yaml");
        fs::write(&good, serde_yaml::to_string(&config(A, "Farm")).unwrap()).unwrap();
        // And one whose file is named after its id in capitals, as Windows allows.
        let capitals = configs.join(format!("{}.yaml", B.to_uppercase()));
        fs::write(&capitals, serde_yaml::to_string(&config(B, "Mine")).unwrap()).unwrap();

        let library = Library::open(folder.0.clone());
        assert_eq!(library.config(A).unwrap().name, "Farm");
        assert_eq!(library.config(B).unwrap().name, "Mine");

        // Changing the copy changes the copy, and what is in the way stays as it is.
        library.put(&[config(A, "Renamed"), config(B, "Mine too")]).unwrap();
        assert_eq!(fs::read_to_string(&broken).unwrap(), "kind: [");
        let again = Library::open(folder.0.clone());
        assert_eq!(again.config(A).unwrap().name, "Renamed");
        assert_eq!(again.config(B).unwrap().name, "Mine too");
        assert_eq!(again.configs().len(), 2);

        again.remove(&[A.into(), B.into()]).unwrap();
        assert!(!good.exists() && !capitals.exists());
        assert!(Library::open(folder.0.clone()).configs().is_empty());
    }

    #[test]
    fn a_config_and_a_set_of_the_same_id_keep_their_files_apart() {
        let folder = Folder::new();
        let (configs, sets) = (folder.0.join("configs"), folder.0.join("sets"));
        fs::create_dir_all(&configs).unwrap();
        fs::create_dir_all(&sets).unwrap();
        let set = |name: &str| serde_yaml::to_string(&ConfigSet { id: A.into(), name: name.into(), loadout: Loadout::default() }).unwrap();
        fs::write(configs.join(format!("{A}.yaml")), serde_yaml::to_string(&config(A, "Config")).unwrap()).unwrap();
        fs::write(sets.join(format!("{A}.yaml")), set("Set")).unwrap();
        fs::write(sets.join("Old set.yaml"), set("Old")).unwrap();

        let library = Library::open(folder.0.clone());
        library.remove(&[A.into()]).unwrap();
        assert!(sets.join(format!("{A}.yaml")).exists() && sets.join("Old set.yaml").exists());
        assert_eq!(library.sets()[0].name, "Set");

        library.remove_set(A).unwrap();
        assert_eq!(fs::read_dir(&sets).unwrap().count(), 0);
    }

    #[test]
    fn what_could_not_be_written_is_written_when_it_is_saved_again() {
        let folder = Folder::new();
        fs::create_dir_all(&folder.0).unwrap();
        let in_the_way = folder.0.join("configs");
        fs::write(&in_the_way, "").unwrap();
        let library = Library::open(folder.0.clone());
        assert!(library.put(&[config(A, "First")]).is_err());

        // The same again, once it can be written: it is, though nothing about it changed.
        fs::remove_file(&in_the_way).unwrap();
        library.put(&[config(A, "First")]).unwrap();
        assert_eq!(Library::open(folder.0.clone()).config(A).unwrap().name, "First");
    }

    #[test]
    fn what_cannot_be_written_is_said_and_played_all_the_same() {
        let folder = Folder::new();
        // A file where the folder of the configs should be: nothing can be written there.
        fs::create_dir_all(&folder.0).unwrap();
        fs::write(folder.0.join("configs"), "").unwrap();
        fs::write(folder.0.join("sets"), "").unwrap();
        let library = Library::open(folder.0.clone());

        assert!(library.put(&[config(A, "First")]).is_err());
        assert_eq!(library.config(A).unwrap().name, "First");
        assert!(library.put_set(ConfigSet { id: B.into(), name: "Farm".into(), loadout: skills(A) }).is_err());
        assert_eq!(library.sets().len(), 1);
    }

    #[test]
    fn a_file_that_makes_no_sense_is_left_out_and_left_alone() {
        let folder = Folder::new();
        fs::create_dir_all(folder.0.join("configs")).unwrap();
        let broken = folder.0.join("configs").join(format!("{A}.yaml"));
        fs::write(&broken, "kind: [").unwrap();
        let library = Library::open(folder.0.clone());
        assert!(library.configs().is_empty());
        assert!(broken.exists());
    }
}
