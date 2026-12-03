//! The screen shown when a newer Atelier updated the workspace and this
//! version can't open it (ADR 0039 in the docs repository): two copies of
//! Atelier on one computer, or an update undone by hand.
//!
//! - Nothing is changed until the user chooses.
//! - "Update Atelier" opens the page of the newest release, until the
//!   built-in updater exists.
//! - "Restore the backup from before the update…" puts back the backup
//!   that newer Atelier made just before it updated the workspace, after
//!   a confirmation. What was written since isn't lost: the workspace as
//!   it is now is kept in a backup first (`NewerWorkspace::restore_backup`).
//!   Then the workspace opens as usual.
//! - "Quit".
//!
//! Like the screen that makes a workspace ready, the words shown never say
//! "upgrade", "layout" or "migration".

use std::path::PathBuf;
use std::time::SystemTime;

use atelier_core::{DocumentId, NewerWorkspace, Workspace};
use gpui::{Context, IntoElement, Render, SharedString, Window, div, prelude::*, px};

use crate::key_screens::{
    button, open_opened_and_close, open_workspace_and_close, screen_frame, sentence, title,
};
use crate::last_version::LATEST_RELEASE_ADDRESS;
use crate::{app_log, theme, window_frame};

/// The version a simulated newer Atelier says it is
/// (`--simulate-newer-workspace`).
pub const SIMULATED_NEWER_VERSION: &str = "99.0.0";

/// The screen.
pub struct NewerWorkspaceScreen {
    target: Target,
    /// The version of Atelier that updated the workspace, if it says.
    written_by: Option<String>,
    /// The backup to put back, if this computer has one.
    before_update: Option<PathBuf>,
    /// Whether the user asked to restore and must now confirm.
    confirming: bool,
    /// Why the last restore failed.
    error: Option<SharedString>,
}

/// The workspace behind the screen.
enum Target {
    /// A real one, still locked; `None` once it has been handed on.
    Real(Option<Box<NewerWorkspace>>),
    /// `--simulate-newer-workspace`: a workspace of this version, shown as
    /// is when "restored". Nothing is changed on disk.
    Simulated(Option<(Box<Workspace>, DocumentId)>),
}

impl NewerWorkspaceScreen {
    /// The screen for `newer`, offering the newest backup made before its
    /// update, if this computer has one.
    pub fn new(newer: Box<NewerWorkspace>) -> Self {
        let before_update = match crate::editor::backup_folder_of(newer.workspace_id()) {
            Ok(backups) => match newer.before_update_backups(&backups) {
                Ok(found) => found.first().map(|backup| backup.path().to_path_buf()),
                Err(error) => {
                    log::warn!("the backups from before the update can't be listed: {error}");
                    None
                }
            },
            Err(reason) => {
                log::warn!("no backups folder: {reason}");
                None
            }
        };
        log::info!(
            "the workspace was updated by Atelier {} (layout {}): it can't be opened",
            newer.written_by().unwrap_or("?"),
            newer.found_layout()
        );
        Self {
            written_by: newer.written_by().map(str::to_string),
            before_update,
            target: Target::Real(Some(newer)),
            confirming: false,
            error: None,
        }
    }

    /// The screen as if a newer Atelier had updated `workspace`
    /// (`--simulate-newer-workspace`, development builds only). "Restore"
    /// opens it as it is.
    pub fn simulated(workspace: Box<Workspace>, start_page: DocumentId) -> Self {
        log::info!("simulating a workspace updated by a newer Atelier: nothing is changed");
        Self {
            target: Target::Simulated(Some((workspace, start_page))),
            written_by: Some(SIMULATED_NEWER_VERSION.to_string()),
            before_update: Some(PathBuf::from("simulated backup")),
            confirming: false,
            error: None,
        }
    }

    /// Puts the backup back and opens the workspace, closing this window;
    /// or says what went wrong, the workspace untouched.
    fn restore(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(backup) = self.before_update.clone() else {
            return;
        };
        match &mut self.target {
            Target::Simulated(simulated) => {
                if let Some((workspace, _)) = simulated.take() {
                    log::info!("simulated restore: the workspace opens as it is");
                    open_workspace_and_close(*workspace, window, cx);
                }
            }
            Target::Real(newer) => {
                let Some(workspace) = newer.as_mut() else {
                    return;
                };
                let restored =
                    crate::editor::backup_folder_of(workspace.workspace_id()).and_then(|backups| {
                        workspace
                            .restore_backup(&backup, &backups, SystemTime::now())
                            .map_err(|error| error.to_string())
                    });
                match restored {
                    Ok(opened) => {
                        log::info!("restored the backup from before the update");
                        // The folder's lock now belongs to what was opened.
                        newer.take();
                        open_opened_and_close(opened, window, cx);
                    }
                    Err(reason) => {
                        log::error!("restoring the backup from before the update: {reason}");
                        self.error = Some(sentence(&reason).into());
                        self.confirming = false;
                        cx.notify();
                    }
                }
            }
        }
    }
}

/// The title of the screen.
const TITLE: &str = "This workspace was updated by a newer Atelier";

/// What the screen says first: who updated the workspace, and that
/// nothing was changed.
fn explanation_text(written_by: Option<&str>) -> String {
    let running = env!("CARGO_PKG_VERSION");
    let who = match written_by {
        Some(version) => format!("Atelier {version}"),
        None => "A newer version of Atelier".to_string(),
    };
    format!(
        "{who} updated it, and this version ({running}) can't open it. Nothing was changed. \
         Update Atelier to open it."
    )
}

/// What the confirmation says before a restore.
const CONFIRM_TEXT: &str = "Your workspace will go back to how it was just before that update. \
     What was written since isn't lost: it's kept in a backup, which the newer Atelier can \
     restore.";

/// What the screen says when this computer has no backup to put back.
const NO_BACKUP_TEXT: &str = "There's no backup from before that update on this computer.";

impl Render for NewerWorkspaceScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let has_backup = self.before_update.is_some();
        let screen = screen_frame(window, cx)
            .child(title(TITLE))
            .child(
                div()
                    .text_color(theme::text_muted())
                    .child(explanation_text(self.written_by.as_deref())),
            )
            .when(!has_backup, |screen| {
                screen.child(div().text_color(theme::text_muted()).child(NO_BACKUP_TEXT))
            })
            .when_some(self.error.clone(), |screen, error| {
                screen.child(
                    div()
                        .text_size(px(13.))
                        .text_color(theme::danger())
                        .child(error),
                )
            });
        let buttons = div().flex().flex_wrap().gap(px(10.));
        let buttons = if self.confirming {
            buttons
                .child(
                    button("cancel-restore", "Cancel", false).on_click(cx.listener(
                        |screen, _, _, cx| {
                            screen.confirming = false;
                            cx.notify();
                        },
                    )),
                )
                .child(
                    button("confirm-restore", "Restore", true)
                        .on_click(cx.listener(|screen, _, window, cx| screen.restore(window, cx))),
                )
        } else {
            buttons
                .child(button("quit", "Quit", false).on_click(|_, _, cx| cx.quit()))
                .when_some(app_log::log_path(), |buttons, log| {
                    buttons.child(
                        button("show-log", "Show the log", false)
                            .on_click(move |_, _, cx| cx.reveal_path(log)),
                    )
                })
                .when(has_backup, |buttons| {
                    buttons.child(
                        button(
                            "restore-before-update",
                            "Restore the backup from before the update…",
                            false,
                        )
                        .on_click(cx.listener(|screen, _, _, cx| {
                            screen.confirming = true;
                            cx.notify();
                        })),
                    )
                })
                .child(
                    button("update-atelier", "Update Atelier", true)
                        .on_click(|_, _, cx| cx.open_url(LATEST_RELEASE_ADDRESS)),
                )
        };
        let screen = screen
            .when(self.confirming, |screen| {
                screen.child(div().child(CONFIRM_TEXT))
            })
            .child(buttons);
        window_frame::frame(screen, window)
    }
}

#[cfg(test)]
mod tests {
    use gpui::{TestAppContext, VisualTestContext};

    use super::*;

    #[test]
    fn the_screen_never_uses_the_words_of_the_code() {
        for text in [
            TITLE.to_string(),
            explanation_text(Some("0.3.0")),
            explanation_text(None),
            CONFIRM_TEXT.to_string(),
            NO_BACKUP_TEXT.to_string(),
        ] {
            let lowercase = text.to_lowercase();
            for word in ["upgrade", "layout", "migration", "schema"] {
                assert!(!lowercase.contains(word), "{text:?} says {word:?}");
            }
        }
    }

    #[test]
    fn the_explanation_names_both_versions_and_says_nothing_changed() {
        let text = explanation_text(Some("0.3.0"));
        assert!(text.starts_with("Atelier 0.3.0 updated it"));
        assert!(text.contains(env!("CARGO_PKG_VERSION")));
        assert!(text.contains("Nothing was changed."));
        assert!(explanation_text(None).starts_with("A newer version of Atelier"));
    }

    fn simulated_screen(cx: &mut TestAppContext) -> &mut VisualTestContext {
        let (_, cx) = cx.add_window_view(|_, _| {
            NewerWorkspaceScreen::simulated(Box::new(Workspace::new()), DocumentId::new())
        });
        cx.run_until_parked();
        cx
    }

    fn click(selector: &'static str, cx: &mut VisualTestContext) {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is drawn"));
        cx.simulate_click(bounds.center(), gpui::Modifiers::none());
        cx.run_until_parked();
    }

    #[gpui::test]
    fn update_atelier_opens_the_newest_release(cx: &mut TestAppContext) {
        let cx = simulated_screen(cx);
        click("update-atelier", cx);
        assert_eq!(cx.opened_url().as_deref(), Some(LATEST_RELEASE_ADDRESS));
    }

    #[gpui::test]
    fn restoring_asks_first_and_can_be_cancelled(cx: &mut TestAppContext) {
        let cx = simulated_screen(cx);
        assert!(cx.debug_bounds("confirm-restore").is_none());
        click("restore-before-update", cx);
        assert!(cx.debug_bounds("confirm-restore").is_some());
        assert!(
            cx.debug_bounds("update-atelier").is_none(),
            "only the confirmation"
        );
        click("cancel-restore", cx);
        assert!(cx.debug_bounds("confirm-restore").is_none());
        assert!(cx.debug_bounds("update-atelier").is_some());
    }

    #[gpui::test]
    fn without_a_backup_restoring_isnt_offered(cx: &mut TestAppContext) {
        let (_, cx) = cx.add_window_view(|_, _| {
            let mut screen =
                NewerWorkspaceScreen::simulated(Box::new(Workspace::new()), DocumentId::new());
            screen.before_update = None;
            screen
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("restore-before-update").is_none());
        assert!(cx.debug_bounds("update-atelier").is_some());
    }
}
