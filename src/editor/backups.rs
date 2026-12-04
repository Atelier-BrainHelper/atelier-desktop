//! Automatic backups and restoring one (ADR 0032 in the docs repository).
//!
//! The core makes the backups (`BackupFolder`); the app decides when:
//!
//! - a little after the workspace opens, then every hour, it asks whether a
//!   backup is due (none yet, or the last one is a day old and the
//!   workspace changed since). If so, it saves the changes and copies the
//!   database **on a background thread**, then prunes the old backups;
//! - "Back up now" in the Settings panel does the same at once.
//!
//! Backups go to `<app data>/backups/<workspace id>/`, outside the
//! workspace's folder, so they survive it. `main` gives the folder
//! ([`Editor::use_backups`]); without it (tests, generated workspaces) the
//! app makes none.
//!
//! **Restoring** replaces the whole workspace, so it happens while nothing
//! holds it: after the confirmation, the app restarts; while it quits, once
//! the workspace is closed, the core backs up the current state ("before
//! restore", so a restore can be undone) and puts the chosen backup in
//! place. The app then opens on the restored workspace.

use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use atelier_core::{
    BACKUP_EXTENSION, BackupError, BackupFile, BackupFolder, BackupKind, BackupSource, WorkspaceId,
    restore_backup,
};
use gpui::{Context, PathPromptOptions, Task};

use super::Editor;
use super::trash::Confirmation;

/// How long after the workspace opens the first check waits: the app
/// starts at full speed.
const FIRST_CHECK_DELAY: Duration = Duration::from_secs(20);

/// How often the app asks whether a backup is due.
const CHECK_INTERVAL: Duration = Duration::from_secs(60 * 60);

/// The backups of the open workspace.
pub(super) struct Backups {
    /// Where they go.
    pub(super) folder: BackupFolder,
    /// What they copy (the workspace's database and key).
    source: BackupSource,
    /// A backup being made on a background thread, if any.
    running: Option<Task<()>>,
    /// The backups in the folder, newest first, as last read.
    pub(super) list: Vec<BackupFile>,
    /// The backup to put back when the app quits, chosen and confirmed.
    pending_restore: Option<PathBuf>,
    /// The backup waiting for the user to confirm its restore.
    pub(super) asked_restore: Option<PathBuf>,
    /// Asks whether a backup is due, every [`CHECK_INTERVAL`].
    _checks: Task<()>,
}

/// Where the backups of `source`'s workspace go: `<app data>/backups/<id>`.
pub fn backup_folder_for(source: &BackupSource) -> Result<BackupFolder, String> {
    backup_folder_of(source.workspace_id())
}

/// Where the backups of the workspace `workspace_id` go:
/// `<app data>/backups/<id>`.
pub(crate) fn backup_folder_of(workspace_id: WorkspaceId) -> Result<BackupFolder, String> {
    let app_data = crate::startup::app_data_folder()?;
    Ok(BackupFolder::new(
        app_data.join("backups").join(workspace_id.0.to_string()),
    ))
}

impl Editor {
    /// Makes backups of the open workspace into its folder of the app's
    /// data (see [`backup_folder_for`]); nothing for a workspace in memory.
    pub fn start_backups(&mut self, cx: &mut Context<Self>) {
        let Ok(Some(source)) = self.workspace.backup_source() else {
            return;
        };
        match backup_folder_for(&source) {
            Ok(folder) => self.use_backups(folder, cx),
            Err(error) => log::error!("backups: {error}"),
        }
    }

    /// Makes backups of the open workspace into `folder`: checks now (after
    /// a short delay) and every hour whether one is due.
    pub fn use_backups(&mut self, folder: BackupFolder, cx: &mut Context<Self>) {
        let source = match self.workspace.backup_source() {
            Ok(Some(source)) => source,
            Ok(None) => return,
            Err(error) => {
                log::error!("backups: {error}");
                return;
            }
        };
        let checks = cx.spawn(async move |editor, cx| {
            cx.background_executor().timer(FIRST_CHECK_DELAY).await;
            loop {
                let still_open = editor
                    .update(cx, |editor, cx| editor.back_up_if_due(cx))
                    .is_ok();
                if !still_open {
                    break;
                }
                cx.background_executor().timer(CHECK_INTERVAL).await;
            }
        });
        let list = folder.list().unwrap_or_default();
        self.backups = Some(Backups {
            folder,
            source,
            running: None,
            list,
            pending_restore: None,
            asked_restore: None,
            _checks: checks,
        });
    }

    /// The hourly check: makes a backup if one is due.
    pub(super) fn back_up_if_due(&mut self, cx: &mut Context<Self>) {
        let Some(backups) = &self.backups else {
            return;
        };
        if backups.running.is_some() {
            return;
        }
        // Saved first, so the database holds what the user sees.
        self.save_now();
        let Some(backups) = &self.backups else {
            return;
        };
        match backups
            .folder
            .is_backup_due(&backups.source, SystemTime::now())
        {
            Ok(true) => self.back_up_now(cx),
            Ok(false) => {}
            Err(error) => log::error!("backups: {error}"),
        }
    }

    /// "Back up now", or a backup that is due: saves, then copies the
    /// database on a background thread and prunes the old backups.
    pub(super) fn back_up_now(&mut self, cx: &mut Context<Self>) {
        if self
            .backups
            .as_ref()
            .is_none_or(|backups| backups.running.is_some())
        {
            return;
        }
        self.save_now();
        let Some(backups) = &mut self.backups else {
            return;
        };
        let folder = backups.folder.clone();
        let source = backups.source.clone();
        let copying = cx.background_executor().spawn(async move {
            let made = folder.back_up(&source, BackupKind::Regular, SystemTime::now())?;
            folder.prune()?;
            Ok::<BackupFile, BackupError>(made)
        });
        backups.running = Some(cx.spawn(async move |editor, cx| {
            let result = copying.await;
            editor
                .update(cx, |editor, cx| editor.backup_finished(result, cx))
                .ok();
        }));
        cx.notify();
    }

    /// A backup ended: the list is read again, a failure is told.
    fn backup_finished(&mut self, result: Result<BackupFile, BackupError>, cx: &mut Context<Self>) {
        let Some(backups) = &mut self.backups else {
            return;
        };
        backups.running = None;
        backups.list = backups.folder.list().unwrap_or_default();
        match result {
            Ok(made) => log::info!("backup made: {}", made.path().display()),
            Err(error) => {
                log::error!("backup failed: {error}");
                self.show_notice(format!("The backup failed: {error}"));
            }
        }
        cx.notify();
    }

    /// Whether a backup is being made.
    pub(super) fn is_backing_up(&self) -> bool {
        self.backups
            .as_ref()
            .is_some_and(|backups| backups.running.is_some())
    }

    /// "Restore" on a backup of the list: asks first.
    pub(super) fn ask_to_restore(&mut self, backup: PathBuf, cx: &mut Context<Self>) {
        let Some(backups) = &mut self.backups else {
            return;
        };
        backups.asked_restore = Some(backup);
        self.close_settings(cx);
        self.ask_to_confirm(Confirmation::RestoreBackup, cx);
    }

    /// "Restore from a file…": a backup kept elsewhere (an external drive,
    /// another computer's copy of this workspace's backups).
    pub(super) fn choose_backup_file(&mut self, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Restore".into()),
        });
        cx.spawn(async move |editor, cx| {
            let Ok(Ok(Some(paths))) = chosen.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            editor
                .update(cx, |editor, cx| {
                    let is_backup = path
                        .extension()
                        .is_some_and(|extension| extension == BACKUP_EXTENSION);
                    if is_backup {
                        editor.ask_to_restore(path, cx);
                    } else {
                        editor.show_notice(format!("Choose a backup file (.{BACKUP_EXTENSION})"));
                        cx.notify();
                    }
                })
                .ok();
        })
        .detach();
    }

    /// The restore is confirmed: remembered for when the app quits, then
    /// the app restarts.
    pub(super) fn restore_confirmed(&mut self, cx: &mut Context<Self>) {
        let Some(backups) = &mut self.backups else {
            return;
        };
        let Some(backup) = backups.asked_restore.take() else {
            return;
        };
        backups.pending_restore = Some(backup);
        // Quitting closes the workspace, then restores (`close_workspace`).
        #[cfg(not(test))]
        cx.restart();
        #[cfg(test)]
        cx.notify();
    }

    /// The confirmation was cancelled.
    pub(super) fn forget_asked_restore(&mut self) {
        if let Some(backups) = &mut self.backups {
            backups.asked_restore = None;
        }
    }

    /// The name of the backup waiting for a yes, for the confirmation.
    pub(super) fn asked_restore_label(&self) -> String {
        self.backups
            .as_ref()
            .and_then(|backups| backups.asked_restore.as_ref())
            .and_then(|path| path.file_stem())
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_default()
    }

    /// While quitting, the workspace closed: puts the confirmed backup in
    /// place, if any. The current state is kept as a "before restore"
    /// backup first; if anything fails, the workspace stays as it was.
    pub(super) fn restore_after_closing(&mut self) {
        let Some(backups) = &mut self.backups else {
            return;
        };
        let Some(backup) = backups.pending_restore.take() else {
            return;
        };
        match restore_backup(&backups.source, &backup, &backups.folder, SystemTime::now()) {
            Ok(before) => log::info!(
                "restored {}; the workspace before is kept in {}",
                backup.display(),
                before.path().display()
            ),
            Err(error) => log::error!("restoring {} failed: {error}", backup.display()),
        }
    }

    /// Shows the backups' folder in the Finder (the file manager).
    pub(super) fn show_backups_folder(&mut self, cx: &mut Context<Self>) {
        let Some(backups) = &self.backups else {
            return;
        };
        let folder = backups.folder.path();
        if std::fs::create_dir_all(folder).is_ok() {
            cx.reveal_path(folder);
        }
    }
}

/// "2026-11-29 14:30 · 12.4 MB", or "… · before restore", or "… · before
/// updating Atelier" (the copy made before a new version changed the
/// workspace: the user's word is "update", never "upgrade" or "layout").
pub(super) fn backup_label(backup: &BackupFile) -> String {
    let size = backup.size() as f64 / 1_000_000.0;
    let kind = match backup.kind() {
        BackupKind::Regular => String::new(),
        BackupKind::BeforeRestore => " · before restore".to_string(),
        BackupKind::BeforeUpgrade { .. } => " · before updating Atelier".to_string(),
    };
    format!("{} · {size:.1} MB{kind}", backup.made_at_text())
}

#[cfg(test)]
mod tests {
    use atelier_core::{Caret, SqlitePageStore, Workspace, WorkspaceId};
    use gpui::TestAppContext;

    use super::*;
    use crate::editor::test_support::open_editor_on;

    #[test]
    fn the_backup_before_an_update_is_labelled_in_the_users_words() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(
            folder
                .path()
                .join("Atelier 2026-12-14 09-30-12 before upgrade from layout 11.atelierbackup"),
            b"",
        )
        .unwrap();
        let backups = BackupFolder::new(folder.path());
        let listed = backups.list().unwrap();
        let label = backup_label(&listed[0]);
        assert!(label.ends_with(" · before updating Atelier"), "{label}");
        assert!(!label.contains("upgrade") && !label.contains("layout"));
    }

    /// A workspace saved in a file, so it can be backed up.
    fn workspace_in(folder: &std::path::Path) -> (Workspace, atelier_core::DocumentId) {
        let mut store = SqlitePageStore::open(&folder.join("workspace.db")).unwrap();
        store.set_workspace_id(WorkspaceId::new()).unwrap();
        let mut workspace = Workspace::open(store).unwrap();
        let page = workspace.create_page("Diary");
        workspace.save_changes().unwrap();
        (workspace, page)
    }

    #[gpui::test]
    fn back_up_now_makes_a_backup_in_the_background(cx: &mut TestAppContext) {
        let folder = tempfile::tempdir().unwrap();
        let (workspace, page) = workspace_in(folder.path());
        let (editor, cx) = open_editor_on(cx, workspace, page, Caret::new(0, 0));
        let backups_folder = BackupFolder::new(folder.path().join("backups"));
        editor.update(cx, |editor, cx| {
            editor.use_backups(backups_folder.clone(), cx);
            editor.back_up_now(cx);
            assert!(editor.is_backing_up());
        });
        cx.run_until_parked();
        editor.update(cx, |editor, _| {
            assert!(!editor.is_backing_up());
            assert_eq!(editor.backups.as_ref().unwrap().list.len(), 1);
        });
        assert_eq!(backups_folder.list().unwrap().len(), 1);
    }

    #[gpui::test]
    fn a_confirmed_restore_happens_when_the_workspace_is_closed(cx: &mut TestAppContext) {
        let folder = tempfile::tempdir().unwrap();
        let (workspace, page) = workspace_in(folder.path());
        let (editor, cx) = open_editor_on(cx, workspace, page, Caret::new(0, 0));
        let backups_folder = BackupFolder::new(folder.path().join("backups"));
        editor.update(cx, |editor, cx| {
            editor.use_backups(backups_folder.clone(), cx);
            editor.back_up_now(cx);
        });
        cx.run_until_parked();
        let backup = backups_folder.list().unwrap()[0].path().to_path_buf();
        editor.update(cx, |editor, cx| {
            editor.workspace.create_page("Written after the backup");
            editor.ask_to_restore(backup, cx);
            assert_eq!(editor.confirmation, Some(Confirmation::RestoreBackup));
            editor.confirm(cx);
            editor.close_workspace(cx);
        });
        let mut restored =
            Workspace::open(SqlitePageStore::open(&folder.path().join("workspace.db")).unwrap())
                .unwrap();
        assert_eq!(restored.document_count(), 1, "the backup's one page");
        assert!(restored.open_page(page).is_some());
        let kinds: Vec<BackupKind> = backups_folder
            .list()
            .unwrap()
            .iter()
            .map(BackupFile::kind)
            .collect();
        assert!(kinds.contains(&BackupKind::BeforeRestore));
    }

    #[gpui::test]
    fn a_workspace_in_memory_gets_no_backups(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let page = workspace.create_page("Page");
        let (editor, cx) = open_editor_on(cx, workspace, page, Caret::new(0, 0));
        let folder = tempfile::tempdir().unwrap();
        editor.update(cx, |editor, cx| {
            editor.use_backups(BackupFolder::new(folder.path()), cx);
            assert!(editor.backups.is_none());
        });
    }
}
