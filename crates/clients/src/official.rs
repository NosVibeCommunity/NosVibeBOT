//! Whether a game client is the official NosTale: its executable and `EWSF.EWS` have the
//! hashes Gameforge's patchlist gives for them. NosVibeBOT reads only those clients by itself;
//! the client of a private server may guard its memory against being read.

use std::{
    collections::{BTreeMap, HashMap},
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex},
    time::SystemTime,
};

use anyhow::{Context, Result, ensure};
use nosvibebot_game::Integrity;
use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};

/// Where Gameforge lists the files of the latest NosTale, each with its SHA-1.
pub const PATCHLIST_HOST: &str = "spark.gameforge.com";
pub const PATCHLIST_PATH: &str = "/api/v1/patching/download/latest/nostale/default?locale=en&architecture=x64&branchToken";

/// The files of an installation that tell an official client: the game itself, and what
/// guards it.
const EXECUTABLE: &str = "NostaleClientX.exe";
const GUARD: &str = "EWSF.EWS";

/// What the official files are, from the patchlist.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Official {
    /// The build of the game the patchlist is for.
    pub build: u64,
    /// The SHA-1 of each file that is checked, by its name in lower case.
    pub sha1: BTreeMap<String, String>,
}

impl Official {
    /// Takes what is checked from the patchlist as Gameforge serves it:
    /// `{"entries": [{"file": "NostaleClientX.exe", "sha1": "…", …}, …], "build": 6153}`.
    pub fn from_patchlist(text: &str) -> Result<Self> {
        #[derive(Deserialize)]
        struct Patchlist {
            entries: Vec<Entry>,
            #[serde(default)]
            build: u64,
        }
        #[derive(Deserialize)]
        struct Entry {
            file: String,
            #[serde(default)]
            sha1: String,
        }
        let patchlist: Patchlist = serde_json::from_str(text).context("the patchlist is not what Gameforge serves")?;
        let sha1: BTreeMap<String, String> = patchlist
            .entries
            .into_iter()
            .filter(|entry| [EXECUTABLE, GUARD].iter().any(|name| entry.file.eq_ignore_ascii_case(name)))
            .map(|entry| (entry.file.to_ascii_lowercase(), entry.sha1.to_ascii_lowercase()))
            .collect();
        ensure!(sha1.len() == 2, "the patchlist names no {EXECUTABLE} or no {GUARD}");
        Ok(Self { build: patchlist.build, sha1 })
    }

    /// Whether the installation of the executable at `executable` has the official files.
    pub fn check(&self, executable: &Path) -> Integrity {
        let folder = executable.parent().unwrap_or(Path::new(""));
        let files = [(EXECUTABLE, executable.to_owned()), (GUARD, folder.join(GUARD))];
        for (name, path) in files {
            let Some(wanted) = self.sha1.get(&name.to_ascii_lowercase()) else { return Integrity::Unchecked };
            match sha1_of(&path) {
                Ok(found) if found == *wanted => {}
                Ok(_) => return Integrity::Modified,
                // No such file is no official installation; one that cannot be read is not known.
                Err(_) if !path.exists() => return Integrity::Modified,
                Err(e) => {
                    tracing::debug!("cannot read {}: {e:#}", path.display());
                    return Integrity::Unchecked;
                }
            }
        }
        Integrity::Official
    }
}

/// The SHA-1 of the files read so far, kept until a file changes: a client is checked with
/// every scan, and its executable is megabytes long.
/// A file as it was when hashed (when it was written, how long it is), and its SHA-1.
type Hashed = (Option<SystemTime>, u64, String);
static HASHES: LazyLock<Mutex<HashMap<PathBuf, Hashed>>> = LazyLock::new(Mutex::default);

/// The SHA-1 of a file, in lower-case hex.
fn sha1_of(path: &Path) -> Result<String> {
    let meta = fs::metadata(path)?;
    let (modified, len) = (meta.modified().ok(), meta.len());
    if let Some((known_modified, known_len, sha1)) = HASHES.lock().unwrap().get(path)
        && (*known_modified, *known_len) == (modified, len)
    {
        return Ok(sha1.clone());
    }
    let mut file = fs::File::open(path)?;
    let mut hasher = Sha1::new();
    let mut buffer = vec![0; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    let sha1: String = hasher.finalize().iter().map(|byte| format!("{byte:02x}")).collect();
    HASHES.lock().unwrap().insert(path.to_owned(), (modified, len, sha1.clone()));
    Ok(sha1)
}

/// Gets the patchlist from Gameforge, with the HTTP of Windows (its certificates and proxy).
/// Blocking.
pub fn fetch() -> Result<Official> {
    let text = crate::web::get(PATCHLIST_HOST, PATCHLIST_PATH).context("cannot get the official patchlist")?;
    Official::from_patchlist(&text)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATCHLIST: &str = r#"{"entries":[
        {"path":"/a","sha1":"A26550DD","file":"NostaleData\\NSmpData04.NOS","flags":1,"size":1,"folder":false},
        {"path":"/b","sha1":"b17a0255","file":"EWSF.EWS","flags":1,"size":2,"folder":false},
        {"path":"/c","sha1":"B9E87FE4","file":"NostaleClientX.exe","flags":1,"size":3,"folder":false}
    ],"totalSize":6,"build":6153}"#;

    #[test]
    fn the_patchlist_gives_the_files_that_are_checked() {
        let official = Official::from_patchlist(PATCHLIST).unwrap();
        assert_eq!(official.build, 6153);
        assert_eq!(
            official.sha1,
            BTreeMap::from([("ewsf.ews".to_owned(), "b17a0255".to_owned()), ("nostaleclientx.exe".to_owned(), "b9e87fe4".to_owned())])
        );
        assert!(Official::from_patchlist(r#"{"entries":[],"build":1}"#).is_err());
    }

    #[test]
    fn an_installation_is_official_only_with_both_files_as_the_patchlist_says() {
        let folder = std::env::temp_dir().join(format!("nosvibebot-official-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&folder).unwrap();
        let executable = folder.join(EXECUTABLE);
        fs::write(&executable, b"game").unwrap();
        fs::write(folder.join(GUARD), b"guard").unwrap();
        let official = Official {
            build: 1,
            sha1: BTreeMap::from([
                ("nostaleclientx.exe".to_owned(), sha1_of(&executable).unwrap()),
                ("ewsf.ews".to_owned(), sha1_of(&folder.join(GUARD)).unwrap()),
            ]),
        };
        assert_eq!(official.check(&executable), Integrity::Official);

        // Another guard: a private server's.
        std::thread::sleep(std::time::Duration::from_millis(20));
        fs::write(folder.join(GUARD), b"another guard").unwrap();
        assert_eq!(official.check(&executable), Integrity::Modified);
        // None at all.
        fs::remove_file(folder.join(GUARD)).unwrap();
        assert_eq!(official.check(&executable), Integrity::Modified);
        fs::remove_dir_all(&folder).unwrap();
    }

    /// Asks Gameforge: `cargo test -p nosvibebot-clients official -- --ignored`.
    #[test]
    #[ignore = "goes online"]
    fn the_patchlist_is_fetched_from_gameforge() {
        let official = fetch().unwrap();
        assert!(official.build > 0);
        assert!(official.sha1.values().all(|sha1| sha1.len() == 40), "{official:?}");
    }

    #[test]
    fn a_file_is_hashed_as_sha1() {
        let path = std::env::temp_dir().join(format!("nosvibebot-sha1-{}", uuid::Uuid::new_v4()));
        fs::write(&path, b"abc").unwrap();
        assert_eq!(sha1_of(&path).unwrap(), "a9993e364706816aba3e25717850c26c9cd0d89d");
        fs::remove_file(&path).unwrap();
    }
}
