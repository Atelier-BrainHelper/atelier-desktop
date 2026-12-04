//! Which workspace the app opens at launch, and where it lives on disk
//! (ADR 0007 in the docs repository).
//!
//! - By default, the user's workspace, in the app's data folder:
//!   `~/Library/Application Support/Atelier/workspaces/<id>/` on macOS. The
//!   first launch creates it with the welcome pages; the next ones open it
//!   again, with everything written since. Only an official build uses
//!   that folder; every other build uses "Atelier Dev" (`OFFICIAL_BUILD`).
//! - `--workspace <folder>`: the workspace in that folder (created if
//!   needed). Useful to try things without touching one's real notes.
//! - `--stress`, `--bench <n>` and `--stress-databases [n]` (see
//!   `stress_databases`): generated workspaces, in memory only, so they
//!   never mix with real notes.
//! - `--simulate-update` and `--simulate-failed-update` (builds that
//!   aren't official only): the workspace opens as if a newer version
//!   were making it ready, to see the short screen, then the card of an
//!   update (or the failure screen). Nothing is changed on disk.
//! - `--simulate-newer-workspace` (builds that aren't official only): the
//!   screen of a workspace a newer Atelier updated; "Restore" opens the
//!   workspace as it is. Nothing is changed on disk.
//! - `--simulate-read-only-workspace` (builds that aren't official only):
//!   the workspace opens read-only, as when a newer Atelier updated it in
//!   a way this version can still read (ADR 0039). Nothing is written.
//!
//! A workspace a newer Atelier updated opens read-only when this version
//! can still read it, with a bar saying so; otherwise its own screen
//! explains (`newer_workspace_screen`).
//!
//! Workspaces on disk are encrypted. Their key is kept in the OS keychain,
//! or, with `--insecure-dev-keys`, in a plain file of the workspace folder:
//! **for scripts and automated tests only**, never for real notes.

use std::path::{Path, PathBuf};

use atelier_core::{
    DocumentId, InsecureFileKeyVault, KeyVault, LockedFolder, MissingDatabase, NewerWorkspace,
    OpenedFolder, PendingUpgrade, RecoveryPhrase, StoreError, SystemKeyVault, Workspace,
    open_workspace_folder,
};

use crate::sample;
use crate::stress_databases::StressDatabases;

/// What the app opens at launch.
pub enum Startup {
    /// A workspace, and the page to show first.
    Ready(Box<Workspace>, DocumentId),
    /// A new workspace: its recovery phrase must be shown once, then the
    /// workspace.
    ShowPhrase(Box<Workspace>, DocumentId, RecoveryPhrase),
    /// The recovery phrase is needed: the key isn't on this computer, or
    /// the keys file is missing.
    AskPhrase(Box<LockedFolder>, Box<dyn KeyVault>),
    /// The keys file is here but not the pages (`workspace.db`): put them
    /// back, or start over.
    DatabaseMissing(Box<MissingDatabase>, Box<dyn KeyVault>),
    /// The folder holds another workspace's pages.
    WrongDatabase(PathBuf),
    /// The workspace was saved by an older release: it is made ready for
    /// this one (`upgrade_screen`) before the editor opens.
    NeedsUpgrade(Box<PendingUpgrade>),
    /// A workspace ready to show, opened as if Atelier had just been
    /// updated (`--simulate-update`, `--simulate-failed-update`).
    SimulatedUpdate(Box<Workspace>, DocumentId, UpdateSimulation),
    /// The workspace was updated by a newer Atelier: this version can't
    /// open it (`newer_workspace_screen`).
    Newer(Box<NewerWorkspace>),
    /// A workspace ready to show, shown as if a newer Atelier had updated
    /// it (`--simulate-newer-workspace`).
    SimulatedNewer(Box<Workspace>, DocumentId),
    /// The workspace is already open in another copy of the app.
    AlreadyOpen,
    /// The workspace could not be opened: what went wrong, for the user.
    Failed(String),
}

/// Reads the command line and opens the workspace to show.
pub fn open_from_args() -> Startup {
    let all_args: Vec<String> = std::env::args().collect();
    if let Some(stress) = StressDatabases::from_args(&all_args) {
        let (workspace, start_page) = stress.build();
        return Startup::Ready(Box::new(workspace), start_page);
    }
    let mut args = std::env::args().skip(1);
    let mut workspace_folder = None;
    let mut insecure_dev_keys = false;
    let mut simulation = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--stress" => {
                let (workspace, start_page) = sample::stress();
                return Startup::Ready(Box::new(workspace), start_page);
            }
            "--bench" => {
                let block_count = args
                    .next()
                    .and_then(|count| count.parse().ok())
                    .unwrap_or(10_000);
                let (workspace, start_page) = sample::bench(block_count);
                return Startup::Ready(Box::new(workspace), start_page);
            }
            "--workspace" => workspace_folder = args.next().map(PathBuf::from),
            "--insecure-dev-keys" => insecure_dev_keys = true,
            "--simulate-update" => {
                simulation = Some(Simulation::Update(UpdateSimulation::Succeeds));
            }
            "--simulate-failed-update" => {
                simulation = Some(Simulation::Update(UpdateSimulation::Fails));
            }
            "--simulate-newer-workspace" => simulation = Some(Simulation::NewerWorkspace),
            "--simulate-read-only-workspace" => {
                simulation = Some(Simulation::ReadOnlyWorkspace);
            }
            _ => {}
        }
    }
    let folder = match workspace_folder {
        Some(folder) => folder,
        None => match default_workspace_folder() {
            Ok(folder) => folder,
            Err(message) => return Startup::Failed(message),
        },
    };
    let vault: Box<dyn KeyVault> = if insecure_dev_keys {
        Box::new(InsecureFileKeyVault::new(folder.join("insecure-dev-keys")))
    } else {
        Box::new(SystemKeyVault)
    };
    let startup = open_folder(&folder, vault);
    match (startup, simulation) {
        (Startup::Ready(workspace, start_page), Some(simulation)) if !OFFICIAL_BUILD => {
            match simulation {
                Simulation::Update(update) => {
                    Startup::SimulatedUpdate(workspace, start_page, update)
                }
                Simulation::NewerWorkspace => Startup::SimulatedNewer(workspace, start_page),
                Simulation::ReadOnlyWorkspace => match workspace.into_read_only() {
                    Ok(workspace) => Startup::Ready(Box::new(workspace), start_page),
                    Err(error) => Startup::Failed(error.to_string()),
                },
            }
        }
        (startup, _) => startup,
    }
}

/// What a `--simulate-…` flag asks to see.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Simulation {
    /// `--simulate-update`, `--simulate-failed-update`.
    Update(UpdateSimulation),
    /// `--simulate-newer-workspace`.
    NewerWorkspace,
    /// `--simulate-read-only-workspace`.
    ReadOnlyWorkspace,
}

/// What `--simulate-update` (it succeeds) or `--simulate-failed-update`
/// (it fails, then succeeds on "Try again") shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateSimulation {
    /// The short screen, then the editor with the card of an update.
    Succeeds,
    /// The short screen, then the failure screen.
    Fails,
}

/// The version a simulated update comes from.
pub const SIMULATED_PREVIOUS_VERSION: &str = "0.0.0";

/// Opens the encrypted workspace in `folder` with the keys of `vault`.
fn open_folder(folder: &Path, mut vault: Box<dyn KeyVault>) -> Startup {
    let opened = match open_workspace_folder(folder, vault.as_mut()) {
        Ok(opened) => opened,
        Err(StoreError::AlreadyOpen(_)) => return Startup::AlreadyOpen,
        Err(StoreError::WrongDatabase) => return Startup::WrongDatabase(folder.to_path_buf()),
        Err(error) => return Startup::Failed(error.to_string()),
    };
    match opened {
        OpenedFolder::Unlocked(workspace) => match ready_to_show(workspace) {
            Ok((workspace, start_page)) => Startup::Ready(Box::new(workspace), start_page),
            Err(message) => Startup::Failed(message),
        },
        OpenedFolder::Created { workspace, phrase } => match ready_to_show(workspace) {
            Ok((workspace, start_page)) => {
                Startup::ShowPhrase(Box::new(workspace), start_page, phrase)
            }
            Err(message) => Startup::Failed(message),
        },
        OpenedFolder::Locked(locked) => Startup::AskPhrase(Box::new(locked), vault),
        OpenedFolder::DatabaseMissing(missing) => {
            Startup::DatabaseMissing(Box::new(missing), vault)
        }
        OpenedFolder::NeedsUpgrade(pending) => Startup::NeedsUpgrade(Box::new(pending)),
        OpenedFolder::Newer(newer) => open_newer(newer),
    }
}

/// A workspace a newer Atelier updated: opened read-only when this
/// version can still read it, otherwise its screen.
fn open_newer(mut newer: NewerWorkspace) -> Startup {
    if !newer.can_be_read() {
        return Startup::Newer(Box::new(newer));
    }
    log::info!(
        "the workspace was updated by Atelier {}: opened read-only",
        newer.written_by().unwrap_or("?")
    );
    match newer
        .open_read_only()
        .map_err(|error| error.to_string())
        .and_then(ready_to_show)
    {
        Ok((workspace, start_page)) => Startup::Ready(Box::new(workspace), start_page),
        Err(message) => Startup::Failed(message),
    }
}

/// Gets an opened workspace ready to show: a new, empty one receives the
/// welcome pages (saved at once). Returns it with the page to show first,
/// the first top-level page.
pub fn ready_to_show(mut workspace: Workspace) -> Result<(Workspace, DocumentId), String> {
    // A read-only workspace takes nothing, not even the welcome pages.
    if workspace.document_count() == 0 && !workspace.is_read_only() {
        sample::fill_welcome(&mut workspace);
        workspace
            .save_changes()
            .map_err(|error| error.to_string())?;
    }
    // Nothing to tidy up here: images no page uses any more go when the app
    // quits (`Workspace::close`, ADR 0022), so opening stays instant.
    // The first top-level page that can be read: pages saved by an older
    // prototype can't (ADR 0009), and the editor needs a page to show.
    let top_level_pages = workspace.root_documents().to_vec();
    if top_level_pages.is_empty() {
        return Err("the workspace has no top-level page".to_string());
    }
    let start_page = top_level_pages
        .into_iter()
        .find(|&page_id| workspace.open_page(page_id).is_some());
    match start_page {
        Some(start_page) => Ok((workspace, start_page)),
        None => {
            let reason = workspace
                .take_load_errors()
                .first()
                .map(|error| format!(": {error}"))
                .unwrap_or_default();
            Err(format!(
                "none of the top-level pages of this workspace can be opened{reason}. \
                 Pages saved by an older prototype of Atelier can't be read: create a new \
                 workspace"
            ))
        }
    }
}

/// The folder of the user's workspace: the one already in the app's data
/// folder, or a new one (named after a fresh id) on first launch.
fn default_workspace_folder() -> Result<PathBuf, String> {
    let workspaces = app_data_folder()?.join("workspaces");
    if let Ok(entries) = std::fs::read_dir(&workspaces) {
        let mut existing: Vec<PathBuf> = entries
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .filter(|path| path.is_dir())
            .collect();
        // One workspace for now (choosing among several comes later): the
        // oldest, as ids sort by creation time.
        existing.sort();
        if let Some(folder) = existing.into_iter().next() {
            return Ok(folder);
        }
    }
    Ok(workspaces.join(DocumentId::new().0.to_string()))
}

/// Whether this is an official build: one made by the release workflow
/// (`.github/workflows/release.yml`), which sets `ATELIER_OFFICIAL_BUILD`
/// when it compiles the app. Every other build (`cargo run`,
/// `scripts/run.sh`, a disk image made on a laptop, the tests) is not, and
/// keeps its data in a folder of its own, so it can never change the
/// workspace of the installed app (ADR 0039 in the docs repository).
pub(crate) const OFFICIAL_BUILD: bool = option_env!("ATELIER_OFFICIAL_BUILD").is_some();

/// Where this build keeps its data (workspaces, backups, preferences): the
/// folder each OS expects, named "Atelier" for an official build and
/// "Atelier Dev" for every other one.
pub(crate) fn app_data_folder() -> Result<PathBuf, String> {
    data_folder(OFFICIAL_BUILD, |name| {
        std::env::var_os(name).map(PathBuf::from)
    })
}

/// The data folder of an official build or not, read from `environment`
/// (the process's variables, or fake ones in the tests).
fn data_folder(
    official: bool,
    environment: impl Fn(&str) -> Option<PathBuf>,
) -> Result<PathBuf, String> {
    let folder = if cfg!(target_os = "macos") {
        let name = if official { "Atelier" } else { "Atelier Dev" };
        environment("HOME").map(|home| home.join("Library/Application Support").join(name))
    } else if cfg!(target_os = "windows") {
        let name = if official { "Atelier" } else { "Atelier Dev" };
        environment("APPDATA").map(|app_data| app_data.join(name))
    } else {
        let name = if official { "atelier" } else { "atelier-dev" };
        environment("XDG_DATA_HOME")
            .or_else(|| environment("HOME").map(|home| home.join(".local/share")))
            .map(|data| data.join(name))
    };
    folder.ok_or_else(|| "the home folder could not be found".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fake environment where only `HOME` is set.
    fn home_only(name: &str) -> Option<PathBuf> {
        (name == "HOME").then(|| PathBuf::from("/home/someone"))
    }

    #[test]
    fn the_tests_are_not_an_official_build() {
        // Guards the real data folder: `cargo test` must never write there.
        const { assert!(!OFFICIAL_BUILD) };
    }

    #[test]
    fn a_build_that_is_not_official_keeps_its_data_apart() {
        let folder = data_folder(false, home_only).unwrap();
        let name = folder.file_name().unwrap().to_string_lossy().into_owned();
        assert!(
            name == "Atelier Dev" || name == "atelier-dev",
            "unexpected folder {folder:?}"
        );
        assert_eq!(
            folder.parent(),
            data_folder(true, home_only).unwrap().parent(),
            "both live where the OS expects app data"
        );
    }

    #[test]
    fn an_official_build_uses_the_atelier_folder() {
        let folder = data_folder(true, home_only).unwrap();
        let name = folder.file_name().unwrap().to_string_lossy().into_owned();
        assert!(
            name == "Atelier" || name == "atelier",
            "unexpected folder {folder:?}"
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn on_macos_the_data_folder_is_in_application_support() {
        assert_eq!(
            data_folder(false, home_only).unwrap(),
            PathBuf::from("/home/someone/Library/Application Support/Atelier Dev")
        );
        assert_eq!(
            data_folder(true, home_only).unwrap(),
            PathBuf::from("/home/someone/Library/Application Support/Atelier")
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn on_linux_the_data_folder_follows_xdg_data_home() {
        let environment = |name: &str| match name {
            "XDG_DATA_HOME" => Some(PathBuf::from("/data")),
            "HOME" => Some(PathBuf::from("/home/someone")),
            _ => None,
        };
        assert_eq!(
            data_folder(false, environment).unwrap(),
            PathBuf::from("/data/atelier-dev")
        );
        assert_eq!(
            data_folder(true, home_only).unwrap(),
            PathBuf::from("/home/someone/.local/share/atelier")
        );
    }

    #[test]
    fn without_a_home_folder_there_is_no_data_folder() {
        assert!(data_folder(false, |_| None).is_err());
    }

    #[test]
    fn the_app_starts_on_the_first_page_that_can_be_read() {
        let (workspace, pages) =
            crate::editor::test_support::workspace_with_old_pages(&["Old", "Today"], &[0]);
        let (_, start_page) = ready_to_show(workspace).expect("one page can be read");
        assert_eq!(start_page, pages[1]);
    }

    #[test]
    fn a_workspace_whose_pages_all_come_from_an_older_prototype_says_so() {
        let (workspace, _) =
            crate::editor::test_support::workspace_with_old_pages(&["Old", "Older"], &[0, 1]);
        let Err(message) = ready_to_show(workspace) else {
            panic!("no page can be read, so the workspace can't be shown");
        };
        assert!(message.contains("older prototype"), "{message}");
    }

    /// Keys kept in plain files of the test folder, so they survive between
    /// two openings like the keychain would.
    fn test_vault(root: &Path) -> Box<dyn KeyVault> {
        Box::new(InsecureFileKeyVault::new(root.join("keys")))
    }

    #[test]
    fn a_new_folder_shows_the_phrase_once_then_opens_directly() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("workspace");
        let first_page = match open_folder(&folder, test_vault(root.path())) {
            Startup::ShowPhrase(workspace, start_page, phrase) => {
                assert!(workspace.document_count() > 1, "welcome pages");
                assert!(!workspace.has_unsaved_changes(), "saved at once");
                assert_eq!(phrase.words().len(), 24);
                start_page
            }
            _ => panic!("a new workspace shows its phrase"),
        };
        match open_folder(&folder, test_vault(root.path())) {
            Startup::Ready(workspace, start_page) => {
                assert_eq!(start_page, first_page, "same pages, not new ones");
                assert_eq!(workspace.validate(), Ok(()));
            }
            _ => panic!("this computer has the key now"),
        }
    }

    #[test]
    fn another_computer_asks_for_the_phrase() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("workspace");
        assert!(matches!(
            open_folder(&folder, test_vault(root.path())),
            Startup::ShowPhrase(..)
        ));
        let other_computer = root.path().join("other computer");
        assert!(matches!(
            open_folder(&folder, test_vault(&other_computer)),
            Startup::AskPhrase(..)
        ));
    }

    #[test]
    fn a_workspace_open_elsewhere_is_reported() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("workspace");
        let first = open_folder(&folder, test_vault(root.path()));
        assert!(matches!(first, Startup::ShowPhrase(..)));
        assert!(matches!(
            open_folder(&folder, test_vault(root.path())),
            Startup::AlreadyOpen
        ));
    }
}
