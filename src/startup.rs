//! Which workspace the app opens at launch, and where it lives on disk
//! (ADR 0007 in the docs repository).
//!
//! - By default, the user's workspace, in the app's data folder:
//!   `~/Library/Application Support/Atelier/workspaces/<id>/` on macOS. The
//!   first launch creates it with the welcome pages; the next ones open it
//!   again, with everything written since.
//! - `--workspace <folder>`: the workspace in that folder (created if
//!   needed). Useful to try things without touching one's real notes.
//! - `--stress` and `--bench <n>`: generated workspaces, in memory only, so
//!   they never mix with real notes.

use std::path::{Path, PathBuf};

use atelier_core::{DocumentId, SqlitePageStore, StoreError, Workspace};

use crate::sample;

/// What the app opens at launch.
pub enum Startup {
    /// A workspace, and the page to show first.
    Ready(Box<Workspace>, DocumentId),
    /// The workspace is already open in another copy of the app.
    AlreadyOpen,
    /// The workspace could not be opened: what went wrong, for the user.
    Failed(String),
}

/// Reads the command line and opens the workspace to show.
pub fn open_from_args() -> Startup {
    let mut args = std::env::args().skip(1);
    let mut workspace_folder = None;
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
    open_workspace_folder(&folder)
}

/// Opens the workspace in `folder`, creating it with the welcome pages if
/// it is new (or empty). The first top-level page is shown first.
fn open_workspace_folder(folder: &Path) -> Startup {
    let opened = SqlitePageStore::open_folder(folder).and_then(Workspace::open);
    let mut workspace = match opened {
        Ok(workspace) => workspace,
        Err(StoreError::AlreadyOpen(_)) => return Startup::AlreadyOpen,
        Err(error) => return Startup::Failed(error.to_string()),
    };
    if workspace.document_count() == 0 {
        sample::fill_welcome(&mut workspace);
        if let Err(error) = workspace.save_changes() {
            return Startup::Failed(error.to_string());
        }
    }
    match workspace.root_documents().first().copied() {
        Some(start_page) => Startup::Ready(Box::new(workspace), start_page),
        None => Startup::Failed("the workspace has no top-level page".to_string()),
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

/// Where each OS expects an app to keep its data.
fn app_data_folder() -> Result<PathBuf, String> {
    let environment = |name: &str| std::env::var_os(name).map(PathBuf::from);
    let folder = if cfg!(target_os = "macos") {
        environment("HOME").map(|home| home.join("Library/Application Support/Atelier"))
    } else if cfg!(target_os = "windows") {
        environment("APPDATA").map(|app_data| app_data.join("Atelier"))
    } else {
        environment("XDG_DATA_HOME")
            .or_else(|| environment("HOME").map(|home| home.join(".local/share")))
            .map(|data| data.join("atelier"))
    };
    folder.ok_or_else(|| "the home folder could not be found".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_folder_gets_the_welcome_pages_and_keeps_them() {
        let parent = tempfile::tempdir().unwrap();
        let folder = parent.path().join("workspace");
        let first_page = match open_workspace_folder(&folder) {
            Startup::Ready(workspace, start_page) => {
                assert!(workspace.document_count() > 1, "welcome pages");
                assert!(!workspace.has_unsaved_changes(), "saved at once");
                start_page
            }
            _ => panic!("the new workspace should open"),
        };
        // The first workspace is closed (dropped above): open it again.
        match open_workspace_folder(&folder) {
            Startup::Ready(workspace, start_page) => {
                assert_eq!(start_page, first_page, "same pages, not new ones");
                assert_eq!(workspace.validate(), Ok(()));
            }
            _ => panic!("the saved workspace should open again"),
        }
    }

    #[test]
    fn a_workspace_open_elsewhere_is_reported() {
        let folder = tempfile::tempdir().unwrap();
        let first = open_workspace_folder(folder.path());
        assert!(matches!(first, Startup::Ready(..)));
        assert!(matches!(
            open_workspace_folder(folder.path()),
            Startup::AlreadyOpen
        ));
    }
}
