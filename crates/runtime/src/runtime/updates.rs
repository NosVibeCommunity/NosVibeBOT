//! The updates of NosVibeBOT (docs/ARCHITECTURE.md, "Updates"). Velopack installed it, and
//! Velopack finds, downloads and installs its newer versions: from the GitHub releases of
//! the channel the player chose, stable or dev.
//!
//! A newer version is looked for when NosVibeBOT starts, then every few hours, and is
//! downloaded in the background. It is installed when NosVibeBOT next starts
//! ([`install_downloaded`]), or at once when the player asks (`Runtime::apply_update`).
//! A build that Velopack did not install (`cargo run`, `pnpm build`) updates nothing.

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock, mpsc::Sender},
    time::Duration,
};

use velopack::{
    UpdateCheck, UpdateInfo, UpdateManager, UpdateOptions, VelopackAsset, VelopackAssetFeed,
    bundle::Manifest,
    locator::{LocationContext, auto_locate_app_manifest, find_local_full_packages},
    sources::{FileSource, GithubSource, HttpSource, NoneSource, UpdateSource},
};

use super::Runtime;
use crate::{
    VERSION,
    config::{self, Settings, UpdateChannel},
    views::{SettingsView, Update, UpdateState, UpdatesView},
};

/// Where the releases of NosVibeBOT are.
const REPOSITORY: &str = "https://github.com/NosVibeCommunity/NosVibeBOT";
/// The files of the newest stable release: GitHub's `latest` is never a pre-release.
const LATEST_STABLE: &str = "https://github.com/NosVibeCommunity/NosVibeBOT/releases/latest/download";
/// How often a newer version is looked for, after the first time at the start.
const CHECK_EVERY: Duration = Duration::from_secs(4 * 60 * 60);
/// A folder of releases made with `vpk pack`, to update from in place of GitHub: for trying
/// updates out.
const FEED_OVERRIDE: &str = "NOSVIBEBOT_UPDATE_FEED";

/// What the updater knows and does.
#[derive(Default)]
pub(super) struct Updates {
    known: Mutex<Known>,
    /// Held while a newer version is looked for and downloaded: one at a time.
    checking: tokio::sync::Mutex<()>,
}

#[derive(Default)]
struct Known {
    state: Option<UpdateState>,
    /// The update that is downloaded, and the channel it is of.
    ready: Option<(UpdateChannel, UpdateInfo)>,
    /// The version that ran before this one, if another did.
    updated_from: Option<String>,
}

/// Whether Velopack installed this NosVibeBOT: only then can it update itself.
fn installed() -> bool {
    static INSTALLED: OnceLock<bool> = OnceLock::new();
    *INSTALLED.get_or_init(|| match UpdateManager::new(NoneSource {}, None, None) {
        Ok(_) => true,
        Err(e) => {
            tracing::info!("updates: off, this NosVibeBOT was not installed by its setup ({e})");
            false
        }
    })
}

/// Velopack, set to update from the releases of a channel.
fn manager(channel: UpdateChannel) -> Result<UpdateManager, velopack::Error> {
    // The channel the installed version was packed for. Another one has releases of its
    // own, and what is installed is no base to patch them onto: only whole packages are
    // downloaded from there. Going to stable may be going back to an older version, which
    // is what the player asked for. Going to dev never is: until dev has a version newer
    // than this one, this one stays (dev is a pre-release of the next stable version, so
    // right after a stable release, the newest dev one is older).
    let packed = auto_locate_app_manifest(LocationContext::FromCurrentExe)?.get_manifest_channel();
    let switching = packed != channel.name();
    let options = UpdateOptions {
        AllowVersionDowngrade: switching && channel == UpdateChannel::Stable,
        ExplicitChannel: Some(channel.name().to_owned()),
        MaximumDeltasBeforeFallback: 0,
    };
    let source: Box<dyn UpdateSource> = match std::env::var_os(FEED_OVERRIDE) {
        Some(folder) => {
            tracing::warn!("updates: from {}, not from GitHub ({FEED_OVERRIDE})", PathBuf::from(&folder).display());
            Box::new(FileSource::new(folder))
        }
        // Stable: the newest stable release, whatever number of dev releases came after it
        // (GitHub's list of releases, which Velopack reads, holds the newest ten only).
        None if channel == UpdateChannel::Stable => Box::new(HttpSource::new(LATEST_STABLE)),
        // Dev: a dev release is a pre-release, and the newest one is among the newest ten.
        None => Box::new(GithubSource::new(REPOSITORY, None, true)),
    };
    let source: Box<dyn UpdateSource> = if switching { Box::new(WholePackages(source)) } else { source };
    UpdateManager::new_boxed(source, Some(options), None)
}

/// A feed without its delta packages: those patch the version before them in the same
/// channel, which is not what is installed after a change of channel.
struct WholePackages(Box<dyn UpdateSource>);

impl UpdateSource for WholePackages {
    fn get_release_feed(&self, channel: &str, app: &Manifest, staged_user_id: &str) -> Result<VelopackAssetFeed, velopack::Error> {
        let mut feed = self.0.get_release_feed(channel, app, staged_user_id)?;
        feed.Assets.retain(|asset| !asset.Type.eq_ignore_ascii_case("Delta"));
        Ok(feed)
    }

    fn download_release_entry(
        &self,
        asset: &VelopackAsset,
        local_file: &Path,
        progress: Option<Sender<i16>>,
    ) -> Result<(), velopack::Error> {
        self.0.download_release_entry(asset, local_file, progress)
    }
}

/// Deletes the packages downloaded from another channel than this one, but for the one of
/// the version that runs: Velopack installs whatever newer package it finds, and the player
/// changed their mind about where updates come from.
fn forget_other_channels(channel: UpdateChannel) {
    let Ok(locator) = auto_locate_app_manifest(LocationContext::FromCurrentExe) else { return };
    let running = locator.get_manifest().version;
    for (path, package) in find_local_full_packages(&locator.get_packages_dir()) {
        if package.channel != channel.name() && package.version != running {
            tracing::info!("updates: forgetting {} of the {} channel", package.version, package.channel);
            if let Err(e) = std::fs::remove_file(&path) {
                tracing::warn!("updates: cannot delete {}: {e}", path.display());
            }
        }
    }
}

/// Whether the package of an update is (still) in Velopack's folder of packages.
fn is_downloaded(update: &UpdateInfo) -> bool {
    auto_locate_app_manifest(LocationContext::FromCurrentExe)
        .is_ok_and(|locator| locator.get_packages_dir().join(&update.TargetFullRelease.FileName).is_file())
}

/// Installs the update downloaded before, if there is a newer version of the player's
/// channel: Velopack waits for this process to exit, installs it and starts NosVibeBOT
/// again, with the same arguments. Answers whether it does, and so whether this process is
/// to exit at once.
///
/// Only for the first NosVibeBOT that runs: one started while another runs would replace
/// the files of the one that plays. An older version (after a change of channel) is not
/// installed here; `Runtime::apply_update` does that.
pub fn install_downloaded() -> bool {
    if !installed() {
        return false;
    }
    let Some(channel) = config::data_dir().ok().and_then(|data| Settings::load(&data).update_channel) else { return false };
    forget_other_channels(channel);
    let Ok(manager) = UpdateManager::new(NoneSource {}, None, None) else { return false };
    let Some(downloaded) = manager.get_update_pending_restart() else { return false };
    tracing::info!("updates: installing {} downloaded before", downloaded.Version);
    match manager.wait_exit_then_apply_updates(&downloaded, false, true, std::env::args().skip(1)) {
        Ok(()) => true,
        Err(e) => {
            tracing::warn!("updates: cannot install {}: {e}", downloaded.Version);
            false
        }
    }
}

impl Runtime {
    /// What the updater knows.
    pub fn updates(&self) -> UpdatesView {
        let channel = self.settings.lock().unwrap().update_channel;
        let known = self.updates.known.lock().unwrap();
        UpdatesView {
            version: VERSION.to_owned(),
            channel,
            installed: installed(),
            state: known.state.clone().unwrap_or(UpdateState::Idle),
            updated_from: known.updated_from.clone(),
        }
    }

    /// Notes which version runs: if another one ran before, NosVibeBOT was updated since.
    pub(crate) fn remember_version(&self) {
        let mut settings = self.settings.lock().unwrap();
        let before = settings.last_version.replace(VERSION.to_owned());
        if before.as_deref() == Some(VERSION) {
            return;
        }
        if let Err(e) = settings.save(&self.data) {
            tracing::warn!("cannot keep which version runs: {e:#}");
        }
        if let Some(before) = before {
            tracing::info!("updated from {before} to {VERSION}");
            self.updates.known.lock().unwrap().updated_from = Some(before);
        }
    }

    /// Sets the channel NosVibeBOT updates from, and looks there for a version at once.
    /// What was downloaded from another channel is forgotten. Call it on the tokio runtime.
    pub fn set_update_channel(self: &Arc<Self>, channel: UpdateChannel) -> Result<SettingsView, String> {
        let before = self.settings.lock().unwrap().update_channel;
        let view = self.change_settings(|settings| {
            settings.update_channel = Some(channel);
            Ok(())
        })?;
        if before != Some(channel) {
            {
                let mut known = self.updates.known.lock().unwrap();
                known.ready = None;
                // Checking from now on, until the check below says otherwise: whoever listens
                // can tell an idle updater after it from one that has not started yet.
                known.state = installed().then_some(UpdateState::Checking);
            }
            if installed() {
                forget_other_channels(channel);
            }
            self.tell_updates();
            let runtime = self.clone();
            tokio::spawn(async move { runtime.check_for_updates().await });
        }
        Ok(view)
    }

    /// Looks for a newer version on the player's channel, and downloads it. Nothing is
    /// looked for before the player chose a channel, nor by a NosVibeBOT that cannot update.
    pub async fn check_for_updates(self: &Arc<Self>) {
        if !installed() {
            return;
        }
        let _one_at_a_time = self.updates.checking.lock().await;
        let Some(channel) = self.settings.lock().unwrap().update_channel else { return };
        self.set_update_state(UpdateState::Checking);
        let runtime = self.clone();
        let found = tokio::task::spawn_blocking(move || runtime.check_and_download(channel)).await;
        // The player may have chosen another channel meanwhile: then this is of no use (what
        // it downloaded goes), and that channel is being looked at already.
        if let Some(now) = self.settings.lock().unwrap().update_channel
            && now != channel
        {
            forget_other_channels(now);
            return;
        }
        let state = match found {
            Ok(Ok(Some(info))) => {
                let state = UpdateState::Ready { version: info.TargetFullRelease.Version.clone(), downgrade: info.IsDowngrade };
                self.updates.known.lock().unwrap().ready = Some((channel, *info));
                state
            }
            Ok(Ok(None)) => {
                self.updates.known.lock().unwrap().ready = None;
                UpdateState::Idle
            }
            Ok(Err(e)) => {
                tracing::warn!("updates: {e}");
                UpdateState::Failed { reason: format!("cannot update from the {} releases: {e}", channel.name()) }
            }
            Err(e) => UpdateState::Failed { reason: format!("the update failed: {e}") },
        };
        tracing::info!("updates: {state:?}");
        self.set_update_state(state);
    }

    /// Looks for a newer version every few hours, from the start of NosVibeBOT on.
    pub(crate) async fn keep_updated(self: Arc<Self>) {
        loop {
            self.check_for_updates().await;
            tokio::time::sleep(CHECK_EVERY).await;
        }
    }

    /// Installs the update that is downloaded: Velopack waits for NosVibeBOT to exit,
    /// installs it and starts NosVibeBOT again. Whoever calls it exits NosVibeBOT next.
    /// Call it on the tokio runtime.
    pub fn apply_update(self: &Arc<Self>) -> Result<(), String> {
        let (channel, info) = self.updates.known.lock().unwrap().ready.clone().ok_or("no update is downloaded yet")?;
        // Another NosVibeBOT that started meanwhile may have deleted it: Velopack does with
        // an older version than the one that runs (after a change to stable).
        if !is_downloaded(&info) {
            self.updates.known.lock().unwrap().ready = None;
            let runtime = self.clone();
            tokio::spawn(async move { runtime.check_for_updates().await });
            return Err(format!("{} has to be downloaded again; try once it is ready", info.TargetFullRelease.Version));
        }
        let manager = manager(channel).map_err(|e| format!("cannot install the update: {e}"))?;
        tracing::info!("updates: installing {} now", info.TargetFullRelease.Version);
        manager
            .wait_exit_then_apply_updates(&info.TargetFullRelease, false, true, std::env::args().skip(1))
            .map_err(|e| format!("cannot install the update: {e}"))
    }

    /// Asks the channel for its newest version; downloads it if it is another than the one
    /// that runs. Answers with what is then downloaded, if anything. Blocking.
    fn check_and_download(&self, channel: UpdateChannel) -> Result<Option<Box<UpdateInfo>>, velopack::Error> {
        let manager = manager(channel)?;
        let UpdateCheck::UpdateAvailable(info) = manager.check_for_updates()? else { return Ok(None) };
        let version = info.TargetFullRelease.Version.clone();
        let downloaded = self.updates.known.lock().unwrap().ready.as_ref().map(|(_, ready)| ready.TargetFullRelease.Version.clone());
        if downloaded.as_deref() == Some(version.as_str()) && is_downloaded(&info) {
            return Ok(Some(info));
        }
        // How far it got is only told while the channel is still the one asked about.
        let still_wanted = || self.settings.lock().unwrap().update_channel == Some(channel);
        self.set_update_state(UpdateState::Downloading { version: version.clone(), percent: 0 });
        let (progress, told) = std::sync::mpsc::channel::<i16>();
        std::thread::scope(|scope| {
            // Velopack tells how far it got until the download ends, and with it the sender.
            scope.spawn(|| {
                let mut last = 0;
                for percent in told {
                    let percent = percent.clamp(0, 100) as u8;
                    if percent != last && still_wanted() {
                        last = percent;
                        self.set_update_state(UpdateState::Downloading { version: version.clone(), percent });
                    }
                }
            });
            manager.download_updates(&info, Some(progress))
        })?;
        Ok(Some(info))
    }

    fn set_update_state(&self, state: UpdateState) {
        self.updates.known.lock().unwrap().state = Some(state);
        self.tell_updates();
    }

    fn tell_updates(&self) {
        self.announce(None, Update::Updates { updates: self.updates() });
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        config::{Settings, UpdateChannel},
        testing::{Folder, runtime},
        views::UpdateState,
    };

    /// A test is no NosVibeBOT that Velopack installed: it never looks for updates.
    #[tokio::test]
    async fn a_build_that_was_not_installed_updates_nothing() {
        let folder = Folder::new();
        let runtime = runtime(&folder);
        runtime.set_update_channel(UpdateChannel::Dev).unwrap();
        runtime.check_for_updates().await;
        let updates = runtime.updates();
        assert!(!updates.installed);
        assert_eq!(updates.channel, Some(UpdateChannel::Dev));
        assert_eq!(updates.state, UpdateState::Idle);
        assert!(runtime.apply_update().is_err());
        assert_eq!(Settings::load(&folder.0).update_channel, Some(UpdateChannel::Dev));
    }

    #[test]
    fn another_version_than_the_last_one_is_an_update() {
        let folder = Folder::new();
        Settings { last_version: Some("0.0.9".into()), ..Settings::default() }.save(&folder.0).unwrap();
        let updated = runtime(&folder);
        updated.remember_version();
        assert_eq!(updated.updates().updated_from.as_deref(), Some("0.0.9"));
        assert_eq!(Settings::load(&folder.0).last_version.as_deref(), Some(crate::VERSION));

        // The next start runs the same version: nothing to tell.
        let next = runtime(&folder);
        next.remember_version();
        assert_eq!(next.updates().updated_from, None);
    }

    #[test]
    fn the_first_start_is_no_update() {
        let folder = Folder::new();
        let runtime = runtime(&folder);
        runtime.remember_version();
        assert_eq!(runtime.updates().updated_from, None);
        assert!(Settings::load(&folder.0).update_channel.is_none(), "the channel is the player's to choose");
    }

    /// Settings of a version from before the channels are read by one that has them, and
    /// the other way round.
    #[test]
    fn settings_stay_readable_by_older_and_newer_versions() {
        let old: Settings = serde_json::from_str(r#"{"minimizeToTray":true}"#).unwrap();
        assert_eq!(old.update_channel, None);
        let new: Settings = serde_json::from_str(r#"{"updateChannel":"dev","lastVersion":"0.1.0","someLaterField":1}"#).unwrap();
        assert_eq!(new.update_channel, Some(UpdateChannel::Dev));
        let written = serde_json::to_value(&new).unwrap();
        assert_eq!(written["updateChannel"], "dev");
    }
}
