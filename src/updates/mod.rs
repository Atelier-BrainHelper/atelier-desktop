//! The updater (ADR 0038 in the docs repository): checks for a newer
//! version, downloads it, checks it, and installs it when the app quits.
//!
//! - [`feed`]: the signed list of the newest version, per channel;
//! - [`signature`]: the minisign signatures and the keys the app trusts;
//! - [`install`]: the update put in place of the app when it quits;
//! - [`check`]: the work itself, blocking, without any interface;
//! - [`Updater`]: the app-wide object that schedules that work on
//!   background threads and keeps its state for Settings.
//!
//! It runs only in the installed app, an official build or a local release
//! candidate (`build_kind`, ADRs 0039 and 0043), or in a development build given `--update-feed <address>` (feeds served
//! on this computer, signed by the test key). Views only read its state
//! and ask it to act; they never touch the network themselves.

pub mod check;
pub mod feed;
pub mod install;
pub mod signature;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use gpui::{App, AppContext, Context, Entity, Global, Task};

use check::{FeedSource, UpdateError};
use feed::{AvailableUpdate, Channel};
use install::{CannotUpdateHere, InstallTarget, StagedUpdate};

use crate::build_kind::{APP_VERSION, BUILD_KIND};
use crate::preferences::{DevicePreferences, PreferencesFile};
use crate::startup::app_data_folder;

/// How long after launch the first check waits: the app's own start
/// comes first.
const FIRST_CHECK_DELAY: Duration = Duration::from_secs(30);
/// How often the app checks again while it runs.
const CHECK_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);
/// How often the download's progress is shown again.
const PROGRESS_INTERVAL: Duration = Duration::from_millis(250);

/// The package manager that builds this copy and updates it instead of
/// the updater ("Homebrew", "Flathub"), set when compiling.
const UPDATED_BY: Option<&str> = option_env!("ATELIER_UPDATED_BY");

/// The development option giving a local feeds' folder.
const UPDATE_FEED_OPTION: &str = "--update-feed";

/// What the updater is doing, or knows, now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdaterState {
    /// This copy doesn't update itself: why, for Settings.
    Off(String),
    /// Nothing checked yet.
    Idle,
    /// Reading the feed.
    Checking,
    /// The feed offers nothing newer.
    UpToDate,
    /// Downloading a newer version.
    Downloading {
        /// The version downloaded.
        version: String,
        /// The bytes received so far.
        received: u64,
        /// The download's size.
        size: u64,
    },
    /// A newer version is ready, installed when the app quits.
    Ready(AvailableUpdate),
    /// A newer version exists, but this copy can't install it itself:
    /// Settings offers the download page.
    CannotInstallHere {
        /// The newer version.
        version: String,
        /// Why it can't be installed here.
        reason: CannotUpdateHere,
    },
    /// The last check or download failed: what went wrong, for the user.
    Failed(String),
}

/// Where the updater reads, what it replaces, and where it keeps its
/// files: everything that differs between the app and the tests.
pub struct UpdaterSetup {
    /// The feeds, or why this copy doesn't update itself.
    pub source: Result<FeedSource, String>,
    /// The installed app, or why it can't be replaced.
    pub target: Result<InstallTarget, CannotUpdateHere>,
    /// Where downloads are kept while they are checked.
    pub downloads_folder: PathBuf,
    /// Where the choices of Settings are kept (`None`: not kept).
    pub preferences_file: Option<PreferencesFile>,
    /// The version that runs.
    pub running_version: String,
    /// Its workspace format.
    pub running_format: u32,
    /// This computer, as the feed names it (`macos-aarch64`).
    pub platform: String,
}

impl UpdaterSetup {
    /// The setup of the app that runs, from how it was built and its
    /// command line.
    pub fn of_running_app() -> Self {
        let arguments: Vec<String> = std::env::args().collect();
        let source = if let Some(manager) = UPDATED_BY {
            Err(format!("Atelier is updated by {manager}."))
        } else if BUILD_KIND.is_installed_app() {
            Ok(FeedSource::official())
        } else if let Some(address) = update_feed_option(&arguments) {
            log::info!("updates: reading the test feeds at {address}");
            Ok(FeedSource::local_test(&address))
        } else {
            Err("Updates are off in development builds.".to_string())
        };
        let data_folder = app_data_folder().ok();
        Self {
            source,
            target: InstallTarget::of_running_app(),
            downloads_folder: data_folder
                .clone()
                .unwrap_or_else(std::env::temp_dir)
                .join("updates"),
            preferences_file: data_folder
                .map(|_| PreferencesFile::in_app_data_folder())
                .and_then(Result::ok),
            running_version: APP_VERSION.to_string(),
            running_format: atelier_core::SCHEMA_VERSION,
            platform: feed::this_platform(),
        }
    }
}

/// The address after `--update-feed`, accepted only by development builds:
/// the test key it trusts signs anything anyone wants.
fn update_feed_option(arguments: &[String]) -> Option<String> {
    if BUILD_KIND.is_installed_app() {
        return None;
    }
    let position = arguments
        .iter()
        .position(|argument| argument == UPDATE_FEED_OPTION)?;
    arguments.get(position + 1).cloned()
}

/// The app-wide updater, kept as a GPUI global (see [`Updater::global`]).
pub struct Updater {
    state: UpdaterState,
    /// `None` when this copy doesn't update itself.
    source: Option<FeedSource>,
    target: Result<InstallTarget, CannotUpdateHere>,
    downloads_folder: PathBuf,
    preferences_file: Option<PreferencesFile>,
    running_version: String,
    running_format: u32,
    platform: String,
    automatic: bool,
    channel: Channel,
    /// The update prepared next to the app, installed when it quits.
    staged: Option<StagedUpdate>,
    /// Whether the window was told that the prepared update is ready
    /// (its notification card is shown once).
    announced_ready: bool,
    /// The download's bytes so far, written by the background thread.
    received: Arc<AtomicU64>,
    /// Set to stop a running download.
    cancelled: Arc<AtomicBool>,
    /// The check or download running now, if any.
    work: Option<Task<()>>,
    _schedule: Option<Task<()>>,
}

struct GlobalUpdater(Entity<Updater>);

impl Global for GlobalUpdater {}

impl Updater {
    /// Creates the app's updater, keeps it as a global, and starts its
    /// schedule: a first check 30 s after launch, then every 6 hours,
    /// while "Update automatically" is on.
    pub fn start(setup: UpdaterSetup, cx: &mut App) -> Entity<Self> {
        let updater = cx.new(|cx| Self::new(setup, cx));
        cx.set_global(GlobalUpdater(updater.clone()));
        updater
    }

    /// The app's updater, once [`Updater::start`] ran.
    pub fn global(cx: &App) -> Option<Entity<Self>> {
        cx.try_global::<GlobalUpdater>()
            .map(|global| global.0.clone())
    }

    fn new(setup: UpdaterSetup, cx: &mut Context<Self>) -> Self {
        let preferences = setup
            .preferences_file
            .as_ref()
            .map(PreferencesFile::load)
            .unwrap_or_default();
        let (state, source) = match setup.source {
            Ok(source) => (UpdaterState::Idle, Some(source)),
            Err(reason) => (UpdaterState::Off(reason), None),
        };
        let mut updater = Self {
            state,
            source,
            target: setup.target,
            downloads_folder: setup.downloads_folder,
            preferences_file: setup.preferences_file,
            running_version: setup.running_version,
            running_format: setup.running_format,
            platform: setup.platform,
            automatic: preferences.automatic_updates,
            channel: preferences.update_channel,
            staged: None,
            announced_ready: false,
            received: Arc::new(AtomicU64::new(0)),
            cancelled: Arc::new(AtomicBool::new(false)),
            work: None,
            _schedule: None,
        };
        if updater.source.is_some() {
            updater.tidy_up(cx);
            updater._schedule = Some(cx.spawn(async move |updater, cx| {
                cx.background_executor().timer(FIRST_CHECK_DELAY).await;
                loop {
                    let still_there = updater
                        .update(cx, |updater, cx| {
                            if updater.automatic {
                                updater.check(false, cx);
                            }
                        })
                        .is_ok();
                    if !still_there {
                        break;
                    }
                    cx.background_executor().timer(CHECK_INTERVAL).await;
                }
            }));
            // An update ready when the app quits replaces it then.
            cx.on_app_quit(|updater, _| {
                updater.install_staged();
                async {}
            })
            .detach();
        }
        updater
    }

    /// What the updater is doing, or knows.
    pub fn state(&self) -> &UpdaterState {
        &self.state
    }

    /// Whether "Update automatically" is on.
    pub fn automatic(&self) -> bool {
        self.automatic
    }

    /// The channel followed.
    pub fn channel(&self) -> Channel {
        self.channel
    }

    /// The update that just became ready, the first time it is asked
    /// for: the window then shows its notification card, once.
    pub fn take_ready_announcement(&mut self) -> Option<AvailableUpdate> {
        match &self.state {
            UpdaterState::Ready(update) if !self.announced_ready => {
                self.announced_ready = true;
                Some(update.clone())
            }
            _ => None,
        }
    }

    /// Whether this copy updates itself at all (Settings hides its
    /// controls otherwise).
    pub fn is_on(&self) -> bool {
        self.source.is_some()
    }

    /// Removes what an earlier update left behind: a download never
    /// finished, the old app after a swap. Off the interface's thread.
    fn tidy_up(&self, cx: &mut Context<Self>) {
        let downloads_folder = self.downloads_folder.clone();
        let target = self.target.clone().ok();
        cx.background_executor()
            .spawn(async move {
                if downloads_folder.exists()
                    && let Err(error) = std::fs::remove_dir_all(&downloads_folder)
                {
                    log::warn!("updates: old downloads can't be removed: {error}");
                }
                if let Some(target) = target {
                    target.tidy_up();
                }
            })
            .detach();
    }

    /// Reads the feed now ("Check now", or the schedule). A newer version
    /// is then downloaded and prepared, when updates are automatic or
    /// the user asked.
    pub fn check(&mut self, user_asked: bool, cx: &mut Context<Self>) {
        let Some(source) = self.source.clone() else {
            return;
        };
        if self.is_busy() || self.staged.is_some() {
            return;
        }
        self.state = UpdaterState::Checking;
        cx.notify();
        let channel = self.channel;
        let running_version = self.running_version.clone();
        let running_format = self.running_format;
        let platform = self.platform.clone();
        self.work = Some(cx.spawn(async move |updater, cx| {
            let found = cx
                .background_executor()
                .spawn(async move {
                    check::find_update(
                        &source,
                        channel,
                        &running_version,
                        running_format,
                        &platform,
                    )
                })
                .await;
            let _ = updater.update(cx, |updater, cx| updater.found(found, user_asked, cx));
        }));
    }

    fn is_busy(&self) -> bool {
        matches!(
            self.state,
            UpdaterState::Checking | UpdaterState::Downloading { .. }
        )
    }

    fn found(
        &mut self,
        found: Result<Option<AvailableUpdate>, UpdateError>,
        user_asked: bool,
        cx: &mut Context<Self>,
    ) {
        self.work = None;
        self.state = match found {
            Ok(None) => UpdaterState::UpToDate,
            Err(error) => {
                log::warn!("updates: the check failed: {error}");
                UpdaterState::Failed(format!("Couldn't check for updates: {error}."))
            }
            Ok(Some(update)) => match &self.target {
                Err(reason) => UpdaterState::CannotInstallHere {
                    version: update.version,
                    reason: reason.clone(),
                },
                Ok(_) if !self.automatic && !user_asked => UpdaterState::Idle,
                Ok(target) => {
                    let target = target.clone();
                    self.download(update, target, cx);
                    return;
                }
            },
        };
        cx.notify();
    }

    fn download(&mut self, update: AvailableUpdate, target: InstallTarget, cx: &mut Context<Self>) {
        let Some(source) = self.source.clone() else {
            return;
        };
        log::info!("updates: downloading Atelier {}", update.version);
        self.state = UpdaterState::Downloading {
            version: update.version.clone(),
            received: 0,
            size: update.size,
        };
        cx.notify();
        self.received.store(0, Ordering::Relaxed);
        self.cancelled.store(false, Ordering::Relaxed);
        let received = Arc::clone(&self.received);
        let cancelled = Arc::clone(&self.cancelled);
        let downloads_folder = self.downloads_folder.clone();
        self.work = Some(cx.spawn(async move |updater, cx| {
            let background_update = update.clone();
            let preparing = cx.background_executor().spawn(async move {
                check::download_and_prepare(
                    &source,
                    &background_update,
                    &target,
                    &downloads_folder,
                    |bytes| received.store(bytes, Ordering::Relaxed),
                    &cancelled,
                )
            });
            // The progress is shown while the download runs.
            let showing_progress = cx.spawn({
                let updater = updater.clone();
                async move |cx| {
                    loop {
                        cx.background_executor().timer(PROGRESS_INTERVAL).await;
                        let downloading = updater
                            .update(cx, |updater, cx| updater.show_progress(cx))
                            .unwrap_or(false);
                        if !downloading {
                            break;
                        }
                    }
                }
            });
            let prepared = preparing.await;
            drop(showing_progress);
            let _ = updater.update(cx, |updater, cx| updater.prepared(update, prepared, cx));
        }));
    }

    /// Shows the bytes received so far; `false` once nothing downloads.
    fn show_progress(&mut self, cx: &mut Context<Self>) -> bool {
        if let UpdaterState::Downloading { received, .. } = &mut self.state {
            *received = self.received.load(Ordering::Relaxed);
            cx.notify();
            true
        } else {
            false
        }
    }

    fn prepared(
        &mut self,
        update: AvailableUpdate,
        prepared: Result<StagedUpdate, UpdateError>,
        cx: &mut Context<Self>,
    ) {
        self.work = None;
        self.state = match prepared {
            Ok(staged) => {
                log::info!("updates: Atelier {} is ready to install", update.version);
                self.staged = Some(staged);
                self.announced_ready = false;
                UpdaterState::Ready(update)
            }
            Err(UpdateError::Network(crate::network::NetworkError::Cancelled)) => {
                UpdaterState::Idle
            }
            Err(error) => {
                log::warn!("updates: Atelier {} was refused: {error}", update.version);
                UpdaterState::Failed(format!("Couldn't get Atelier {}: {error}.", update.version))
            }
        };
        cx.notify();
    }

    /// Turns "Update automatically" on or off, and keeps the choice. Off
    /// stops a download that runs.
    pub fn set_automatic(&mut self, automatic: bool, cx: &mut Context<Self>) {
        self.automatic = automatic;
        if !automatic && matches!(self.state, UpdaterState::Downloading { .. }) {
            self.cancelled.store(true, Ordering::Relaxed);
        }
        self.save_preferences();
        cx.notify();
    }

    /// Follows `channel` from now on, keeps the choice, and checks again
    /// when updates are automatic.
    pub fn set_channel(&mut self, channel: Channel, cx: &mut Context<Self>) {
        if channel == self.channel {
            return;
        }
        self.channel = channel;
        self.save_preferences();
        if !self.is_busy() && self.staged.is_none() {
            self.state = if self.source.is_some() {
                UpdaterState::Idle
            } else {
                self.state.clone()
            };
            if self.automatic {
                self.check(false, cx);
            }
        }
        cx.notify();
    }

    fn save_preferences(&self) {
        let Some(file) = &self.preferences_file else {
            return;
        };
        let preferences = DevicePreferences {
            automatic_updates: self.automatic,
            update_channel: self.channel,
            ..file.load()
        };
        if let Err(error) = file.save(preferences) {
            log::warn!("updates: the choice wasn't kept: {error}");
        }
    }

    /// "Restart to update": installs the update now, then relaunches the
    /// app. If installing fails, the app keeps running as it is.
    pub fn restart_to_update(&mut self, cx: &mut Context<Self>) {
        if let Some(relaunch) = self.install_staged() {
            cx.set_restart_path(relaunch);
            cx.restart();
        }
        cx.notify();
    }

    /// Installs the prepared update, if any; the path to relaunch on
    /// success. A failure leaves the old app and is shown.
    fn install_staged(&mut self) -> Option<PathBuf> {
        let staged = self.staged.take()?;
        match staged.install() {
            Ok(path) => {
                log::info!("updates: Atelier {} installed", staged.version);
                Some(path)
            }
            Err(error) => {
                log::error!(
                    "updates: Atelier {} couldn't be installed: {error}",
                    staged.version
                );
                self.state = UpdaterState::Failed(format!(
                    "Couldn't install Atelier {}: {error}.",
                    staged.version
                ));
                None
            }
        }
    }
}

/// What the tests of the updater and of the window share: the fixtures'
/// update, served on this computer, and an updater that reads it.
#[cfg(test)]
pub(crate) mod testing {
    use super::*;
    use crate::network::test_server::{TestResponse, TestServer};
    use std::fs;

    pub(crate) fn fixture(name: &str) -> Vec<u8> {
        fs::read(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/updates")
                .join(name),
        )
        .unwrap()
    }

    pub(crate) fn serve() -> TestServer {
        TestServer::start(vec![
            (
                "/feeds/stable.json",
                TestResponse::ok(fixture("stable.json")),
            ),
            (
                "/feeds/stable.json.minisig",
                TestResponse::ok(fixture("stable.json.minisig")),
            ),
            (
                "/downloads/v0.2.0/update.bin",
                TestResponse::ok(fixture("update.bin")),
            ),
        ])
    }

    /// An updater reading `server`, replacing an AppImage in `folder`.
    pub(crate) fn setup(
        server: &TestServer,
        folder: &std::path::Path,
        running: &str,
    ) -> UpdaterSetup {
        let installed = folder.join("Atelier.AppImage");
        fs::write(&installed, b"old").unwrap();
        UpdaterSetup {
            source: Ok(FeedSource::local_test(&server.address("/feeds"))),
            target: Ok(InstallTarget::AppImage(installed)),
            downloads_folder: folder.join("updates"),
            preferences_file: Some(PreferencesFile::at(folder.join("preferences.txt"))),
            running_version: running.to_string(),
            running_format: 11,
            platform: "macos-aarch64".to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{fixture, serve, setup};
    use super::*;
    use gpui::TestAppContext;
    use std::fs;

    #[test]
    fn the_development_option_names_the_feeds() {
        let arguments: Vec<String> = ["atelier", "--update-feed", "http://127.0.0.1:8000/"]
            .map(String::from)
            .to_vec();
        assert_eq!(
            update_feed_option(&arguments).as_deref(),
            Some("http://127.0.0.1:8000/")
        );
        assert_eq!(update_feed_option(&["atelier".to_string()]), None);
    }

    #[gpui::test]
    fn a_newer_version_is_made_ready_then_installed_on_quit(cx: &mut TestAppContext) {
        let server = serve();
        let folder = tempfile::tempdir().unwrap();
        let installed = folder.path().join("Atelier.AppImage");
        let updater = cx.update(|cx| Updater::start(setup(&server, folder.path(), "0.1.0"), cx));

        updater.update(cx, |updater, cx| updater.check(true, cx));
        cx.run_until_parked();
        let state = updater.read_with(cx, |updater, _| updater.state().clone());
        assert!(
            matches!(&state, UpdaterState::Ready(update) if update.version == "0.2.0"),
            "{state:?}"
        );
        assert_eq!(
            fs::read(&installed).unwrap(),
            b"old",
            "untouched until quitting"
        );

        let relaunch = updater.update(cx, |updater, _| updater.install_staged());
        assert_eq!(relaunch, Some(installed.clone()));
        assert_eq!(fs::read(&installed).unwrap(), fixture("update.bin"));
    }

    #[gpui::test]
    fn an_up_to_date_app_says_so(cx: &mut TestAppContext) {
        let server = serve();
        let folder = tempfile::tempdir().unwrap();
        let updater = cx.update(|cx| Updater::start(setup(&server, folder.path(), "0.2.0"), cx));
        updater.update(cx, |updater, cx| updater.check(true, cx));
        cx.run_until_parked();
        updater.read_with(cx, |updater, _| {
            assert_eq!(updater.state(), &UpdaterState::UpToDate);
        });
    }

    #[gpui::test]
    fn without_automatic_updates_the_schedule_sends_nothing(cx: &mut TestAppContext) {
        let server = serve();
        let folder = tempfile::tempdir().unwrap();
        let setup = setup(&server, folder.path(), "0.1.0");
        let file = setup.preferences_file.clone().unwrap();
        file.save(DevicePreferences {
            automatic_updates: false,
            ..DevicePreferences::default()
        })
        .unwrap();
        let updater = cx.update(|cx| Updater::start(setup, cx));
        cx.executor()
            .advance_clock(FIRST_CHECK_DELAY + CHECK_INTERVAL);
        cx.run_until_parked();
        assert!(server.requests().is_empty());
        updater.read_with(cx, |updater, _| {
            assert_eq!(updater.state(), &UpdaterState::Idle);
        });
    }

    #[gpui::test]
    fn the_schedule_checks_thirty_seconds_after_launch(cx: &mut TestAppContext) {
        let server = serve();
        let folder = tempfile::tempdir().unwrap();
        let updater = cx.update(|cx| Updater::start(setup(&server, folder.path(), "0.2.0"), cx));
        cx.run_until_parked();
        assert!(server.requests().is_empty(), "nothing at launch");
        cx.executor().advance_clock(FIRST_CHECK_DELAY);
        cx.run_until_parked();
        assert_eq!(server.requests().len(), 2, "the feed and its signature");
        updater.read_with(cx, |updater, _| {
            assert_eq!(updater.state(), &UpdaterState::UpToDate);
        });
    }

    #[gpui::test]
    fn a_copy_that_cannot_install_offers_the_download_page(cx: &mut TestAppContext) {
        let server = serve();
        let folder = tempfile::tempdir().unwrap();
        let mut setup = setup(&server, folder.path(), "0.1.0");
        setup.target = Err(CannotUpdateHere::Translocated);
        let updater = cx.update(|cx| Updater::start(setup, cx));
        updater.update(cx, |updater, cx| updater.check(true, cx));
        cx.run_until_parked();
        updater.read_with(cx, |updater, _| {
            assert_eq!(
                updater.state(),
                &UpdaterState::CannotInstallHere {
                    version: "0.2.0".into(),
                    reason: CannotUpdateHere::Translocated,
                }
            );
        });
    }

    #[gpui::test]
    fn a_copy_without_updates_says_why_and_sends_nothing(cx: &mut TestAppContext) {
        let server = serve();
        let folder = tempfile::tempdir().unwrap();
        let mut setup = setup(&server, folder.path(), "0.1.0");
        setup.source = Err("Atelier is updated by Flathub.".into());
        let updater = cx.update(|cx| Updater::start(setup, cx));
        updater.update(cx, |updater, cx| updater.check(true, cx));
        cx.executor().advance_clock(FIRST_CHECK_DELAY);
        cx.run_until_parked();
        assert!(server.requests().is_empty());
        updater.read_with(cx, |updater, _| {
            assert!(!updater.is_on());
            assert_eq!(
                updater.state(),
                &UpdaterState::Off("Atelier is updated by Flathub.".into())
            );
        });
    }

    #[gpui::test]
    fn the_choices_are_kept(cx: &mut TestAppContext) {
        let server = serve();
        let folder = tempfile::tempdir().unwrap();
        let setup = setup(&server, folder.path(), "0.2.0");
        let file = setup.preferences_file.clone().unwrap();
        let updater = cx.update(|cx| Updater::start(setup, cx));
        updater.update(cx, |updater, cx| {
            updater.set_automatic(false, cx);
            updater.set_channel(Channel::ReleaseCandidates, cx);
        });
        let kept = file.load();
        assert!(!kept.automatic_updates);
        assert_eq!(kept.update_channel, Channel::ReleaseCandidates);
    }
}
