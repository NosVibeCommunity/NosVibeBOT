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

use serde::{Deserialize, Serialize};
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
    UpdateManager::new_boxed(Box::new(Feed { source, whole_only: switching }), Some(options), None)
}

/// The releases of a channel, as NosVibeBOT asks for them.
struct Feed {
    source: Box<dyn UpdateSource>,
    /// Without delta packages: those patch the version before them in the same channel,
    /// which is not what is installed after a change of channel.
    whole_only: bool,
}

impl UpdateSource for Feed {
    fn get_release_feed(&self, channel: &str, app: &Manifest, _staged_user_id: &str) -> Result<VelopackAssetFeed, velopack::Error> {
        // Velopack would send a random id of this installation along (for releases rolled
        // out to some installations first): with it, every check of one player could be told
        // apart from the others'. Nothing about the player is sent, so none is.
        let mut feed = self.source.get_release_feed(channel, app, "")?;
        if self.whole_only {
            feed.Assets.retain(|asset| !asset.Type.eq_ignore_ascii_case("Delta"));
        }
        Ok(feed)
    }

    fn download_release_entry(
        &self,
        asset: &VelopackAsset,
        local_file: &Path,
        progress: Option<Sender<i16>>,
    ) -> Result<(), velopack::Error> {
        self.source.download_release_entry(asset, local_file, progress)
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

/// Written to the data folder (`update.json`) as NosVibeBOT hands over to Velopack to install
/// an update, so that the next NosVibeBOT to start knows: one that starts meanwhile gives way,
/// and one that is still the old version knows that the update failed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Updating {
    from: String,
    to: String,
    /// When, in Unix seconds.
    at: u64,
}

/// How long Velopack is given to install an update and start NosVibeBOT again.
const UPDATING_FOR: u64 = 120;

const UPDATING_FILE: &str = "update.json";

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_secs())
}

/// Notes that NosVibeBOT is being updated to `to`; Velopack is told to next.
fn note_updating(to: &str) {
    let Ok(data) = config::data_dir() else { return };
    let updating = Updating { from: VERSION.to_owned(), to: to.to_owned(), at: now() };
    if let Err(e) =
        serde_json::to_vec(&updating).map_err(std::io::Error::other).and_then(|json| std::fs::write(data.join(UPDATING_FILE), json))
    {
        tracing::warn!("updates: cannot note the update: {e}");
    }
}

/// What a NosVibeBOT that starts does about updates.
#[derive(Debug, PartialEq, Eq)]
enum OnStart {
    /// Starts, and installs a downloaded update first if there is one.
    Install,
    /// Starts without installing: the last update failed, and is not tried again at once.
    SkipInstall,
    /// Starts as a second NosVibeBOT does (the first one shows its window).
    Run,
    /// Exits: the first NosVibeBOT is being replaced by an update, and Velopack starts the new
    /// version by itself.
    GiveWay,
}

/// `updater_busy`: whether Velopack's updater holds its lock, which it does from when this
/// NosVibeBOT has exited until the update is installed.
fn on_start(first_instance: bool, updating: Option<&Updating>, now: u64, updater_busy: impl FnOnce() -> bool) -> OnStart {
    if !first_instance {
        let replacing = updating.is_some_and(|updating| now.saturating_sub(updating.at) < UPDATING_FOR);
        return if replacing { OnStart::GiveWay } else { OnStart::Run };
    }
    match updating {
        // Still the version that was being updated: either Velopack is installing the new one
        // right now (started by hand meanwhile), or it could not (a file of it in use, say)
        // and started this one again.
        Some(updating) if updating.from == VERSION && updating.to != VERSION => {
            if updater_busy() {
                OnStart::GiveWay
            } else {
                OnStart::SkipInstall
            }
        }
        _ => OnStart::Install,
    }
}

/// Whether Velopack's updater is installing an update now: it holds the lock of the
/// packages folder while it does.
fn updater_busy() -> bool {
    auto_locate_app_manifest(LocationContext::FromCurrentExe).is_ok_and(|locator| locator.try_get_exclusive_lock().is_err())
}

/// What NosVibeBOT does about updates as it starts, once it runs as administrator: installs
/// one downloaded before (Velopack waits for this process to exit, installs it and starts
/// NosVibeBOT again, with the same arguments), or gives way to one being installed. Answers
/// whether this process is to exit at once.
///
/// Only the first NosVibeBOT that runs installs: one started while another runs would replace
/// the files of the one that plays. An older version (after a change of channel) is not
/// installed here; `Runtime::apply_update` does that.
pub fn update_on_start(first_instance: bool) -> bool {
    if !installed() {
        return false;
    }
    let file = config::data_dir().ok().map(|data| data.join(UPDATING_FILE));
    let updating: Option<Updating> =
        file.as_ref().and_then(|file| std::fs::read(file).ok()).and_then(|json| serde_json::from_slice(&json).ok());
    let decided = on_start(first_instance, updating.as_ref(), now(), updater_busy);
    if first_instance
        && decided != OnStart::GiveWay
        && let Some(file) = &file
    {
        // Read once: whatever it said is done with. Not while the update goes on: what it
        // says is still true.
        let _ = std::fs::remove_file(file);
    }
    match decided {
        OnStart::GiveWay => {
            tracing::info!("updates: another NosVibeBOT is being updated; it starts again by itself");
            true
        }
        OnStart::Run => false,
        OnStart::SkipInstall => {
            let updating = updating.expect("only skipped after an update");
            tracing::warn!("updates: {} could not be installed; not trying again until the next start", updating.to);
            false
        }
        OnStart::Install => install_downloaded(),
    }
}

fn install_downloaded() -> bool {
    let Some(channel) = config::data_dir().ok().and_then(|data| Settings::load(&data).update_channel) else { return false };
    forget_other_channels(channel);
    let Ok(manager) = UpdateManager::new(NoneSource {}, None, None) else { return false };
    let Some(downloaded) = manager.get_update_pending_restart() else { return false };
    tracing::info!("updates: installing {} downloaded before", downloaded.Version);
    note_updating(&downloaded.Version);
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
                // An update downloaded before stays ready: the restart that installs it needs no
                // connection.
                match self.updates.known.lock().unwrap().ready.as_ref().filter(|(_, ready)| is_downloaded(ready)) {
                    Some((_, ready)) => {
                        UpdateState::Ready { version: ready.TargetFullRelease.Version.clone(), downgrade: ready.IsDowngrade }
                    }
                    None => UpdateState::Failed { reason: format!("cannot update from the {} releases: {e}", channel.name()) },
                }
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
        note_updating(&info.TargetFullRelease.Version);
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

    fn updating(from: &str, to: &str, at: u64) -> super::Updating {
        super::Updating { from: from.into(), to: to.into(), at }
    }

    #[test]
    fn the_first_one_to_start_installs_an_update() {
        use super::{OnStart, on_start};
        assert_eq!(on_start(true, None, 1000, || false), OnStart::Install);
        // The update worked: this is the new version.
        assert_eq!(on_start(true, Some(&updating("0.0.1", crate::VERSION, 990)), 1000, || false), OnStart::Install);
    }

    /// Velopack starts the old version again when it could not install the new one: that
    /// one opens, instead of handing over to Velopack again and again.
    #[test]
    fn a_failed_update_is_not_tried_again_at_once() {
        use super::{OnStart, on_start};
        assert_eq!(on_start(true, Some(&updating(crate::VERSION, "9.9.9", 990)), 1000, || false), OnStart::SkipInstall);
    }

    /// Started by hand while Velopack installs the update (the first one has exited): the
    /// old version does not open, to be closed by Velopack a moment later.
    #[test]
    fn one_started_while_the_update_is_installed_gives_way() {
        use super::{OnStart, on_start};
        assert_eq!(on_start(true, Some(&updating(crate::VERSION, "9.9.9", 990)), 1000, || true), OnStart::GiveWay);
    }

    /// One that starts while the first is being replaced does not run the old version.
    #[test]
    fn a_second_one_gives_way_to_an_update() {
        use super::{OnStart, UPDATING_FOR, on_start};
        assert_eq!(on_start(false, Some(&updating(crate::VERSION, "9.9.9", 990)), 1000, || false), OnStart::GiveWay);
        assert_eq!(on_start(false, Some(&updating(crate::VERSION, "9.9.9", 1000 - UPDATING_FOR)), 1000, || false), OnStart::Run);
        assert_eq!(on_start(false, None, 1000, || false), OnStart::Run);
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
