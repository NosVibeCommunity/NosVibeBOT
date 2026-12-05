//! Images for the UI, and the cell grids of maps for the bots, read from the data
//! files of the game installations on this machine. One installation is opened once and
//! shared by every client running from it.

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex},
};

use anyhow::Result;
use nosvibebot_gamefiles::GameFiles;
use nosvibebot_gamefiles::{CatalogEntry, CatalogKind, ImageRef};

#[derive(Default)]
pub struct Images {
    installations: Mutex<HashMap<PathBuf, Arc<GameFiles>>>,
}

impl Images {
    /// The image as a PNG file; `None` if the game has no such image. Reads from disk.
    pub fn load(&self, data_dir: PathBuf, image: ImageRef) -> Result<Option<Vec<u8>>> {
        let files = self.files(data_dir);
        Ok(match image {
            ImageRef::Icon { id } => files.icon(id)?,
            ImageRef::Map { id } => files.map(id)?,
        })
    }

    /// The kinds of monster, item or skill matching `query`, named in `language` when the game
    /// has it. Reads from disk the first time for each language.
    pub fn search(&self, data_dir: PathBuf, language: Option<&str>, kind: CatalogKind, query: &str) -> Result<Vec<CatalogEntry>> {
        let catalog = self.files(data_dir).catalog(language)?;
        Ok(match kind {
            CatalogKind::Monster => catalog
                .search_monsters(query)
                .into_iter()
                .map(|monster| CatalogEntry {
                    vnum: monster.vnum,
                    name: monster.name.clone(),
                    icon: monster.icon,
                    level: Some(monster.level),
                    is_boss: monster.is_boss,
                })
                .collect(),
            CatalogKind::Item => catalog
                .search_items(query)
                .into_iter()
                .map(|item| CatalogEntry { vnum: item.vnum, name: item.name.clone(), icon: item.icon, level: None, is_boss: false })
                .collect(),
            CatalogKind::Skill => catalog
                .search_skills(query)
                .into_iter()
                .map(|skill| CatalogEntry { vnum: skill.vnum, name: skill.name.clone(), icon: skill.icon, level: None, is_boss: false })
                .collect(),
        })
    }

    /// The data files of the installation in `data_dir`, opened as they are needed.
    pub fn files(&self, data_dir: PathBuf) -> Arc<GameFiles> {
        let mut installations = self.installations.lock().unwrap();
        installations.entry(data_dir).or_insert_with_key(|data_dir| Arc::new(GameFiles::new(data_dir))).clone()
    }
}
