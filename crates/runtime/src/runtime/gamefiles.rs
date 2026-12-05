//! The game's data files: where they are, and the images and names read from them.

use anyhow::{Context, Result};
use nosvibebot_game::Position;
use nosvibebot_gamefiles::{CatalogEntry, CatalogKind, ImageRef};

use nosvibebot_clients::GameClient;
use nosvibebot_game::Integrity;

use super::{Runtime, find};
use crate::{config::check_game_data, views::SettingsView};

impl Runtime {
    /// The settings of NosVibeBOT.
    pub fn settings(&self) -> SettingsView {
        self.describe_settings(None)
    }

    /// Sets the folder of the game's data files (`NostaleData`) to read icons, maps and the
    /// catalog from while no game client tells; none forgets it. Answers with the settings
    /// as they are then: if the folder cannot be used, they say why and it is not kept.
    pub fn set_game_data(&self, path: Option<String>) -> SettingsView {
        let problem = self.keep_game_data(path).err();
        self.describe_settings(problem)
    }

    fn keep_game_data(&self, path: Option<String>) -> Result<(), String> {
        let folder = path.map(|path| std::path::PathBuf::from(path.trim().trim_matches('"'))).filter(|path| !path.as_os_str().is_empty());
        if let Some(folder) = &folder {
            check_game_data(folder)?;
        }
        let mut settings = self.settings.lock().unwrap();
        settings.game_data = folder;
        settings.save(&self.data).map_err(|e| format!("cannot keep the settings: {e:#}"))
    }

    fn describe_settings(&self, problem: Option<String>) -> SettingsView {
        let (game_data, minimize_to_tray, names, update_channel) = {
            let settings = self.settings.lock().unwrap();
            (settings.game_data.clone(), settings.minimize_to_tray, settings.names.clone(), settings.update_channel)
        };
        let problem = problem.or_else(|| game_data.as_deref().and_then(|folder| check_game_data(folder).err()));
        let detected = self.state.lock().unwrap().clients.iter().find_map(|client| client.data_dir().ok().filter(|dir| dir.is_dir()));
        SettingsView {
            game_data: game_data.map(|folder| folder.display().to_string()),
            detected_game_data: detected.map(|folder| folder.display().to_string()),
            problem,
            minimize_to_tray,
            anonymous_names: names.enabled,
            chosen_names: names.chosen,
            update_channel,
        }
    }

    /// The game's data files to read for a client: those of its own installation, or else
    /// the folder the player set, or else those of any client running now.
    pub(super) fn game_dir(&self, client_id: &str) -> Result<std::path::PathBuf> {
        let state = self.state.lock().unwrap();
        if let Ok(dir) = find(&state, client_id).and_then(|client| client.data_dir())
            && dir.is_dir()
        {
            return Ok(dir);
        }
        if let Some(folder) = self.settings.lock().unwrap().game_data.clone()
            && check_game_data(&folder).is_ok()
        {
            return Ok(folder);
        }
        state
            .clients
            .iter()
            .find_map(|client| client.data_dir().ok().filter(|dir| dir.is_dir()))
            .context("no game files: start a game client, or set the NostaleData folder in Settings")
    }

    /// Reads an image from the game files of the installation the client runs from.
    pub async fn image(&self, client_id: &str, image: ImageRef) -> Result<Option<Vec<u8>>> {
        let data_dir = self.game_dir(client_id)?;
        let images = self.images.clone();
        tokio::task::spawn_blocking(move || images.load(data_dir, image)).await?
    }

    /// How the bot walks a route of map `map_id`, from the cell grid of the map: for each
    /// point, the way from it to the next one (and from the last back to the first if the
    /// route is `closed`), as the cells where the way turns, the next point last; `None` for
    /// one there is no way along. `None` if the game files have no grid of the map.
    pub async fn route_ways(
        &self,
        client_id: &str,
        map_id: u32,
        points: Vec<Position>,
        closed: bool,
    ) -> Result<Option<Vec<Option<Vec<Position>>>>> {
        let files = self.images.files(self.game_dir(client_id)?);
        tokio::task::spawn_blocking(move || {
            let Some(grid) = files.grid(map_id)? else { return Ok(None) };
            let legs = if closed && points.len() > 1 { points.len() } else { points.len().saturating_sub(1) };
            let ways = (0..legs)
                .map(|leg| {
                    let (from, to) = (points[leg], points[(leg + 1) % points.len()]);
                    let way = grid.way((from.x, from.y), (to.x, to.y))?;
                    Some(way.into_iter().map(|(x, y)| Position { x, y }).collect())
                })
                .collect();
            Ok(Some(ways))
        })
        .await?
    }

    /// Looks through the monsters or items of the installation the client runs from, named
    /// in the client's language.
    pub async fn search(&self, client_id: &str, kind: CatalogKind, query: String) -> Result<Vec<CatalogEntry>> {
        let data_dir = self.game_dir(client_id)?;
        // Named in the language of the client asked about, or of any client running now.
        let (client, layout) = {
            let state = self.state.lock().unwrap();
            // Only the official game client is read from here.
            let official = |client: &GameClient| state.integrity.get(&client.id()) == Some(&Integrity::Official);
            let client = find(&state, client_id).ok().or_else(|| state.clients.first().cloned()).filter(official);
            let layout = client.as_ref().and_then(|client| state.layouts.get(&client.id())).and_then(|resolved| resolved.layout.clone());
            (client, layout)
        };
        let images = self.images.clone();
        tokio::task::spawn_blocking(move || {
            let language = match (client, layout) {
                (Some(client), Some(layout)) => client.language(layout.text()),
                _ => None,
            };
            images.search(data_dir, language.as_deref(), kind, &query)
        })
        .await?
    }
}
