//! Reads what NosVibeBOT needs from the game's own data files (the `NostaleData` folder of an
//! installed client): icons, map layouts, the cell grids of maps, and the names of the
//! monsters and items. Nothing here talks to a running game.
//!
//! Images are handed out as PNG bytes, ready to be shown by a UI.

#![forbid(unsafe_code)]

mod archive;
mod catalog;
mod dialogs;
mod entry;
mod grid;
mod image;
mod path;
mod text;

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex, OnceLock},
};

pub use archive::Archive;
pub use catalog::{Catalog, ItemKind, MonsterKind, SEARCH_LIMIT, SkillKind};
pub use dialogs::Dialogs;
pub use entry::{CatalogEntry, CatalogKind, ImageRef};
pub use grid::MapGrid;
pub use path::{MAX_LEG, Spot};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("cannot read {}: {source}", path.display())]
    Io { path: PathBuf, source: std::io::Error },
    #[error("{} is not a valid game archive: {reason}", path.display())]
    Malformed { path: PathBuf, reason: &'static str },
    #[error("cannot encode the image: {0}")]
    Encode(#[from] png::EncodingError),
}

pub type Result<T> = std::result::Result<T, Error>;

/// Item, skill and portrait icons, keyed by icon id.
const ICONS: &str = "NSipData.NOS";
/// Which cells of each map can be walked on, keyed by map id.
const MAP_CELLS: &str = "NStcData.NOS";
/// The language whose names are used when the client's is not known or not installed.
const DEFAULT_LANGUAGE: &str = "UK";

/// The data files of one game installation. Archives are opened on first use and kept open.
pub struct GameFiles {
    data_dir: PathBuf,
    icons: OnceLock<Archive>,
    map_cells: OnceLock<Archive>,
    /// By language code; read on first use, and kept.
    catalogs: Mutex<HashMap<String, Arc<Catalog>>>,
    dialogs: OnceLock<Arc<Dialogs>>,
}

impl GameFiles {
    /// `data_dir` is the `NostaleData` folder next to the game executable.
    pub fn new(data_dir: impl Into<PathBuf>) -> Self {
        Self {
            data_dir: data_dir.into(),
            icons: OnceLock::new(),
            map_cells: OnceLock::new(),
            catalogs: Mutex::default(),
            dialogs: OnceLock::new(),
        }
    }

    /// The icon with this id as a PNG; `None` if the game has no such icon.
    pub fn icon(&self, id: u32) -> Result<Option<Vec<u8>>> {
        let archive = self.archive(&self.icons, ICONS)?;
        let Some(sprite) = archive.read(id)? else {
            return Ok(None);
        };
        let frame = image::first_frame(&sprite).ok_or_else(|| archive.malformed("icon has no readable frame"))?;
        Ok(Some(frame.to_png()?))
    }

    /// The layout of a map as a PNG with one pixel per cell: walkable cells are opaque,
    /// everything else is transparent. `None` if the game has no such map.
    pub fn map(&self, id: u32) -> Result<Option<Vec<u8>>> {
        Ok(match self.grid(id)? {
            Some(grid) => Some(image::map_layout(&grid).to_png()?),
            None => None,
        })
    }

    /// The cell grid of a map; `None` if the game has no such map.
    pub fn grid(&self, id: u32) -> Result<Option<MapGrid>> {
        let archive = self.archive(&self.map_cells, MAP_CELLS)?;
        let Some(cells) = archive.read(id)? else {
            return Ok(None);
        };
        MapGrid::parse(&cells).map(Some).ok_or_else(|| archive.malformed("map has no readable cell grid"))
    }

    /// The monsters and items of the game, named in `language` (a code such as `UK`) if it
    /// is installed, otherwise in English or in whichever language is. Slow the first time
    /// for each language: it reads and decodes several megabytes.
    pub fn catalog(&self, language: Option<&str>) -> Result<Arc<Catalog>> {
        let installed = |code: &str| self.data_dir.join(format!("NSlangData_{code}.NOS")).is_file();
        let language = match language.filter(|code| installed(code)) {
            Some(code) => code.to_owned(),
            None if installed(DEFAULT_LANGUAGE) => DEFAULT_LANGUAGE.to_owned(),
            None => self.any_language().unwrap_or_else(|| DEFAULT_LANGUAGE.to_owned()),
        };
        if let Some(catalog) = self.catalogs.lock().unwrap().get(&language) {
            return Ok(catalog.clone());
        }
        // Read without the lock: two first searches at once read twice, which is harmless.
        let catalog = Arc::new(Catalog::read(&self.data_dir, &language)?);
        self.catalogs.lock().unwrap().insert(language, catalog.clone());
        Ok(catalog)
    }

    /// The NPC dialogs of the game, as far as which of them have one way through. Read on
    /// first use, and kept.
    pub fn dialogs(&self) -> Result<Arc<Dialogs>> {
        if let Some(dialogs) = self.dialogs.get() {
            return Ok(dialogs.clone());
        }
        let path = self.data_dir.join(catalog::DATA);
        let records = text::read_records(&path, |name| name.eq_ignore_ascii_case("npctalk.dat"))?;
        let (_, payload) = records.first().ok_or(Error::Malformed { path, reason: "no npctalk.dat" })?;
        let dialogs = Arc::new(Dialogs::parse(&text::dat_rows(payload)));
        Ok(self.dialogs.get_or_init(|| dialogs).clone())
    }

    /// The code of some installed language file.
    fn any_language(&self) -> Option<String> {
        std::fs::read_dir(&self.data_dir).ok()?.flatten().find_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            Some(name.strip_prefix("NSlangData_")?.strip_suffix(".NOS")?.to_owned())
        })
    }

    fn archive<'a>(&self, slot: &'a OnceLock<Archive>, name: &str) -> Result<&'a Archive> {
        if let Some(archive) = slot.get() {
            return Ok(archive);
        }
        let archive = Archive::open(self.data_dir.join(name))?;
        Ok(slot.get_or_init(|| archive))
    }
}
