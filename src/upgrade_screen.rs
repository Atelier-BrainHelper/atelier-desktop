//! The short screen shown while a workspace saved by an older release is
//! made ready for this one, and the screen shown if that fails (ADR 0037
//! and ADR 0039 in the docs repository).
//!
//! - The slow part runs off the interface's thread
//!   (`PendingUpgrade::upgrade`: a before-upgrade backup, then one
//!   transaction), so the window keeps drawing its moving bar; the quick
//!   opening (`UpgradedWorkspace::open`) runs back on the interface's
//!   thread, which keeps the workspace.
//! - Done: the editor opens and this window closes by itself.
//! - Failed: nothing changed in the workspace. The screen says so, with
//!   what went wrong, and offers "Try again", "Show the log" and "Quit".
//!
//! The words shown never say "upgrade", "layout" or "migration": for the
//! user, the workspace is "made ready" for the new version of Atelier.

use std::time::{Duration, SystemTime};

use atelier_core::{
    BackupError, DocumentId, FailedUpgrade, PendingUpgrade, StoreError, UpgradedWorkspace,
    Workspace,
};
use gpui::{
    Animation, AnimationExt, Context, FontWeight, IntoElement, Render, SharedString, Task, Window,
    div, prelude::*, px, relative,
};

use crate::key_screens::sentence;
use crate::startup::{SIMULATED_PREVIOUS_VERSION, UpdateSimulation, ready_to_show};
use crate::{app_log, theme, window_frame};

/// How long the moving bar takes to cross the track once.
const BAR_CROSSING: Duration = Duration::from_millis(1400);

/// The screen, while the workspace is made ready, or after that failed.
pub struct UpgradeScreen {
    state: UpgradeState,
}

/// Where the screen is.
enum UpgradeState {
    /// The work runs in the background; the task opens the editor when it
    /// is done. Kept only so it runs: dropping it would cancel it.
    Running { _work: Task<()> },
    /// It failed: what "Try again" would do, and why it failed.
    Failed { retry: Retry, reason: SharedString },
}

/// What "Try again" does after a failure.
enum Retry {
    /// The upgrade again: the workspace is untouched.
    Upgrade(Box<PendingUpgrade>),
    /// The simulation again, which then succeeds (`--simulate-failed-update`).
    Simulation(Box<Workspace>, DocumentId),
    /// Nothing: the workspace was made ready but can't be shown, so trying
    /// again would change nothing. No "Try again" button.
    Nothing,
}

impl UpgradeScreen {
    /// Starts making `pending` ready in the background, and shows the
    /// short screen meanwhile.
    pub fn new(pending: Box<PendingUpgrade>, window: &Window, cx: &mut Context<Self>) -> Self {
        Self {
            state: UpgradeState::Running {
                _work: start(pending, window, cx),
            },
        }
    }

    /// Shows the screen as if a newer version were making the workspace
    /// ready, for `SIMULATED_TIME`, without changing anything; then the
    /// editor opens with the card of an update from
    /// [`SIMULATED_PREVIOUS_VERSION`], or the failure screen shows
    /// (`--simulate-update`, `--simulate-failed-update`, development builds
    /// only: see `startup`).
    pub fn simulated(
        workspace: Box<Workspace>,
        start_page: DocumentId,
        simulation: UpdateSimulation,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            state: UpgradeState::Running {
                _work: simulate(workspace, start_page, simulation, window, cx),
            },
        }
    }

    /// "Try again": starts again with the same workspace.
    fn try_again(&mut self, window: &Window, cx: &mut Context<Self>) {
        let UpgradeState::Failed { retry, .. } = &mut self.state else {
            return;
        };
        let work = match std::mem::replace(retry, Retry::Nothing) {
            Retry::Upgrade(pending) => start(pending, window, cx),
            Retry::Simulation(workspace, start_page) => simulate(
                workspace,
                start_page,
                UpdateSimulation::Succeeds,
                window,
                cx,
            ),
            Retry::Nothing => return,
        };
        self.state = UpgradeState::Running { _work: work };
        cx.notify();
    }

    /// The work ended: opens the editor and closes this window, or shows
    /// what went wrong.
    fn finished(
        &mut self,
        result: Result<UpgradedWorkspace, Box<FailedUpgrade>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (retry, failure) = match result {
            Err(failed) => {
                let FailedUpgrade { pending, error } = *failed;
                (Retry::Upgrade(Box::new(pending)), error.to_string())
            }
            // Made ready: from now on the workspace is in this version's
            // format, so trying again would change nothing.
            Ok(upgraded) => match upgraded
                .open()
                .map_err(|error| crate::startup::OpenFailure::from(error.to_string()))
                .and_then(ready_to_show)
            {
                Ok((workspace, start_page)) => {
                    crate::open_editor_window(workspace, start_page, cx);
                    window.remove_window();
                    return;
                }
                Err(failure) => (Retry::Nothing, failure.message),
            },
        };
        log::error!("the workspace could not be made ready: {failure}");
        self.state = UpgradeState::Failed {
            retry,
            reason: sentence(&failure).into(),
        };
        cx.notify();
    }
}

/// How long a simulated upgrade shows its screen: long enough to look at.
const SIMULATED_TIME: Duration = Duration::from_secs(3);

/// Waits [`SIMULATED_TIME`], then opens the editor with the card of an
/// update, or shows the failure screen. Changes nothing on disk.
fn simulate(
    workspace: Box<Workspace>,
    start_page: DocumentId,
    simulation: UpdateSimulation,
    window: &Window,
    cx: &mut Context<UpgradeScreen>,
) -> Task<()> {
    log::info!("simulating an update ({simulation:?}): nothing is changed");
    cx.spawn_in(window, async move |screen, cx| {
        cx.background_executor().timer(SIMULATED_TIME).await;
        screen
            .update_in(cx, |screen, window, cx| match simulation {
                UpdateSimulation::Succeeds => {
                    crate::open_editor_window_after_update(
                        *workspace,
                        start_page,
                        Some(SIMULATED_PREVIOUS_VERSION.to_string()),
                        cx,
                    );
                    window.remove_window();
                }
                UpdateSimulation::Fails => {
                    screen.state = UpgradeState::Failed {
                        retry: Retry::Simulation(workspace, start_page),
                        reason: "A simulated failure (--simulate-failed-update): nothing was \
                                 changed. Try again to see the update succeed."
                            .into(),
                    };
                    cx.notify();
                }
            })
            .ok();
    })
}

/// Runs the upgrade of `pending` on a background thread, then hands the
/// result to the screen.
fn start(
    pending: Box<PendingUpgrade>,
    window: &Window,
    cx: &mut Context<UpgradeScreen>,
) -> Task<()> {
    log::info!(
        "making the workspace ready: it was saved in layout {}",
        pending.from_layout()
    );
    let working = cx
        .background_executor()
        .spawn(async move { upgrade(*pending) });
    cx.spawn_in(window, async move |screen, cx| {
        let result = working.await;
        screen
            .update_in(cx, |screen, window, cx| screen.finished(result, window, cx))
            .ok();
    })
}

/// The slow part: a before-upgrade backup in the workspace's backups
/// folder, then the transaction. On failure, nothing changed.
fn upgrade(pending: PendingUpgrade) -> Result<UpgradedWorkspace, Box<FailedUpgrade>> {
    let backups = match crate::editor::backup_folder_of(pending.workspace_id()) {
        Ok(backups) => backups,
        Err(reason) => {
            return Err(Box::new(FailedUpgrade {
                pending,
                error: BackupError::Store(StoreError::Database(reason)),
            }));
        }
    };
    pending.upgrade(&backups, SystemTime::now())
}

/// The title of the short screen, naming this version of Atelier.
fn running_title() -> String {
    format!(
        "Getting your workspace ready for Atelier {}…",
        crate::build_kind::APP_VERSION
    )
}

/// The title of the failure screen.
const FAILED_TITLE: &str = "Atelier couldn't get your workspace ready";

/// What the failure screen says before the details.
const FAILED_EXPLANATION: &str = "Nothing was changed: your workspace is as it was, \
     and the previous version of Atelier still opens it. You can try again, \
     or quit and look at the log.";

impl Render for UpgradeScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let corners = window_frame::corner_radii(window);
        let screen = window_frame::round_like_window(div(), corners)
            .relative()
            .children(window_frame::title_strip(window, cx))
            .size_full()
            .flex()
            .flex_col()
            .gap(px(14.))
            .px(px(32.))
            .pt(px(44.))
            .pb(px(24.))
            .bg(theme::palette(cx).page)
            .text_color(theme::palette(cx).text)
            .font_family(theme::UI_FONT_FAMILY)
            .text_size(px(14.))
            .line_height(px(20.));
        let screen = match &self.state {
            UpgradeState::Running { .. } => {
                screen.child(title(running_title())).child(moving_bar(cx))
            }
            UpgradeState::Failed { retry, reason } => {
                let can_try_again = !matches!(retry, Retry::Nothing);
                screen
                    .child(title(FAILED_TITLE))
                    .child(
                        div()
                            .text_color(theme::palette(cx).text_muted)
                            .child(FAILED_EXPLANATION),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(theme::palette(cx).danger)
                            .child(reason.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(10.))
                            .when_some(app_log::log_path(), |buttons, log| {
                                buttons.child(
                                    button("show-log", "Show the log", false, cx)
                                        .on_click(move |_, _, cx| cx.reveal_path(log)),
                                )
                            })
                            .child(
                                button("quit", "Quit", !can_try_again, cx)
                                    .on_click(|_, _, cx| cx.quit()),
                            )
                            .when(can_try_again, |buttons| {
                                buttons.child(button("try-again", "Try again", true, cx).on_click(
                                    cx.listener(|screen, _, window, cx| {
                                        screen.try_again(window, cx)
                                    }),
                                ))
                            }),
                    )
            }
        };
        window_frame::frame(screen, window, cx)
    }
}

/// The screen's title.
fn title(text: impl Into<SharedString>) -> impl IntoElement {
    div()
        .text_size(px(17.))
        .line_height(px(24.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text.into())
}

/// A bar that keeps moving across its track: something is happening,
/// with no count to show.
fn moving_bar(cx: &gpui::App) -> impl IntoElement {
    let track = div()
        .debug_selector(|| "moving-bar".to_string())
        .w_full()
        .h(px(4.))
        .rounded(px(2.))
        .bg(theme::palette(cx).stroke)
        .overflow_hidden()
        .relative();
    let bar = div()
        .absolute()
        .top_0()
        .h_full()
        .w(relative(0.3))
        .rounded(px(2.))
        .bg(theme::palette(cx).accent)
        .with_animation(
            "moving-bar",
            Animation::new(BAR_CROSSING).repeat(),
            // From just outside the left edge to just outside the right.
            |bar, progress| bar.left(relative(-0.3 + 1.3 * progress)),
        );
    track.child(bar)
}

/// A button: filled with the accent colour when `primary`, outlined
/// otherwise.
fn button(
    id: &'static str,
    label: &'static str,
    primary: bool,
    cx: &gpui::App,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .debug_selector(move || id.to_string())
        .px(px(14.))
        .py(px(6.))
        .rounded(px(6.))
        .cursor_pointer()
        .map(|button| {
            if primary {
                button
                    .bg(theme::palette(cx).cta)
                    .text_color(theme::palette(cx).cta_text)
            } else {
                button
                    .border_1()
                    .border_color(theme::palette(cx).stroke)
                    .hover(|style| style.bg(theme::palette(cx).hover))
            }
        })
        .child(label)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every text of these screens, as the user reads it.
    fn every_text() -> Vec<String> {
        vec![
            running_title(),
            FAILED_TITLE.to_string(),
            FAILED_EXPLANATION.to_string(),
        ]
    }

    #[test]
    fn the_screens_never_use_the_words_of_the_code() {
        for text in every_text() {
            let lowercase = text.to_lowercase();
            for word in ["upgrade", "layout", "migration", "schema"] {
                assert!(!lowercase.contains(word), "{text:?} says {word:?}");
            }
        }
    }

    #[test]
    fn the_short_screen_names_this_version_of_atelier() {
        assert!(running_title().contains(crate::build_kind::APP_VERSION));
    }

    #[test]
    fn the_failure_screen_says_nothing_was_changed() {
        assert!(FAILED_EXPLANATION.starts_with("Nothing was changed"));
    }

    /// The screen in `state`, drawn in a test window.
    fn draw(state: UpgradeState, cx: &mut gpui::TestAppContext) -> &mut gpui::VisualTestContext {
        let (_, cx) = cx.add_window_view(|_, _| UpgradeScreen { state });
        cx.run_until_parked();
        cx
    }

    #[gpui::test]
    fn while_running_the_screen_shows_a_moving_bar_and_no_button(cx: &mut gpui::TestAppContext) {
        let cx = draw(
            UpgradeState::Running {
                _work: Task::ready(()),
            },
            cx,
        );
        assert!(cx.debug_bounds("moving-bar").is_some());
        assert!(cx.debug_bounds("quit").is_none());
        assert!(cx.debug_bounds("try-again").is_none());
    }

    #[gpui::test]
    fn a_simulated_failure_shows_the_failure_screen_with_try_again(cx: &mut gpui::TestAppContext) {
        let (_, cx) = cx.add_window_view(|window, cx| {
            UpgradeScreen::simulated(
                Box::new(Workspace::new()),
                DocumentId::new(),
                UpdateSimulation::Fails,
                window,
                cx,
            )
        });
        cx.run_until_parked();
        assert!(
            cx.debug_bounds("moving-bar").is_some(),
            "first the short screen"
        );
        cx.executor()
            .advance_clock(SIMULATED_TIME + Duration::from_millis(100));
        cx.run_until_parked();
        assert!(cx.debug_bounds("moving-bar").is_none());
        assert!(cx.debug_bounds("try-again").is_some());
    }

    #[gpui::test]
    fn when_opening_failed_after_the_change_only_quit_is_offered(cx: &mut gpui::TestAppContext) {
        // The workspace was made ready but can't be shown: trying again
        // would change nothing.
        let cx = draw(
            UpgradeState::Failed {
                retry: Retry::Nothing,
                reason: "The workspace has no top-level page.".into(),
            },
            cx,
        );
        assert!(cx.debug_bounds("moving-bar").is_none());
        assert!(cx.debug_bounds("quit").is_some());
        assert!(cx.debug_bounds("try-again").is_none());
    }
}
