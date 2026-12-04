//! The "Updates" section of Settings (ADR 0038): what the updater is
//! doing, "Update automatically", the channel, "Check now", "Restart to
//! update", and the download page when this copy can't update itself.
//!
//! The section only reads the [`Updater`]'s state and asks it to act: it
//! never touches the network.

use gpui::{Context, CursorStyle, Entity, IntoElement, ParentElement, Styled, div, prelude::*, px};

use super::Editor;
use super::settings::settings_button;
use crate::last_version::LATEST_RELEASE_ADDRESS;
use crate::theme;
use crate::updates::feed::Channel;
use crate::updates::{Updater, UpdaterState};

impl Editor {
    /// The "Updates" section; nothing when the app has no updater (the
    /// UI tests).
    pub(super) fn render_updates_rows(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let updater: Entity<Updater> = Updater::global(cx)?;
        let (state, automatic, channel, is_on) = {
            let updater = updater.read(cx);
            (
                updater.state().clone(),
                updater.automatic(),
                updater.channel(),
                updater.is_on(),
            )
        };
        let status =
            update_status_lines(&state, crate::build_kind::APP_VERSION, automatic, channel);
        let mut section = div()
            .id("settings-updates")
            .debug_selector(|| "settings-updates".to_string())
            .mt(px(12.))
            .pt(px(12.))
            .border_t_1()
            .border_color(theme::border())
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(div().child("Updates"))
            .children(status.into_iter().map(|line| {
                div()
                    .text_size(px(12.))
                    .text_color(theme::text_muted())
                    .child(line)
            }));
        if !is_on {
            return Some(section);
        }

        let mut actions = div().flex().flex_wrap().items_center().gap(px(6.));
        match &state {
            UpdaterState::Ready(update) => {
                let notes = update.notes.clone();
                actions = actions
                    .child(
                        settings_button("settings-restart-to-update", "Restart to update")
                            .on_click(cx.listener({
                                let updater = updater.clone();
                                move |_, _, _, cx| {
                                    updater.update(cx, |updater, cx| updater.restart_to_update(cx));
                                }
                            })),
                    )
                    .child(
                        settings_button("settings-update-notes", "What's new")
                            .on_click(move |_, _, cx| cx.open_url(&notes)),
                    );
            }
            UpdaterState::CannotInstallHere { .. } => {
                actions = actions.child(
                    settings_button("settings-update-download", "Download…")
                        .on_click(|_, _, cx| cx.open_url(LATEST_RELEASE_ADDRESS)),
                );
            }
            UpdaterState::Checking | UpdaterState::Downloading { .. } => {}
            _ => {
                actions = actions.child(
                    settings_button("settings-update-check", "Check now").on_click(cx.listener({
                        let updater = updater.clone();
                        move |_, _, _, cx| {
                            updater.update(cx, |updater, cx| updater.check(true, cx));
                        }
                    })),
                );
            }
        }
        section = section.child(actions).child(choice_row(
            "Update automatically",
            "Check, download, and install when you quit",
            [("On", true), ("Off", false)],
            automatic,
            "settings-update-automatic",
            {
                let updater = updater.clone();
                move |automatic, cx: &mut gpui::App| {
                    updater.update(cx, |updater, cx| updater.set_automatic(automatic, cx));
                }
            },
        ));
        section = section.child(choice_row(
            "Channel",
            "Release candidates come before each release, for testing",
            [
                (Channel::Stable.label(), Channel::Stable),
                (
                    Channel::ReleaseCandidates.label(),
                    Channel::ReleaseCandidates,
                ),
            ],
            channel,
            "settings-update-channel",
            move |channel, cx: &mut gpui::App| {
                updater.update(cx, |updater, cx| updater.set_channel(channel, cx));
            },
        ));
        Some(section)
    }
}

/// A setting with a few choices side by side, the current one marked.
fn choice_row<Value: Copy + PartialEq + 'static>(
    title: &'static str,
    description: &'static str,
    choices: [(&'static str, Value); 2],
    current: Value,
    id: &'static str,
    choose: impl Fn(Value, &mut gpui::App) + Clone + 'static,
) -> impl IntoElement {
    let buttons = choices
        .into_iter()
        .enumerate()
        .map(|(index, (label, value))| {
            let choose = choose.clone();
            div()
                .id((id, index))
                .px(px(8.))
                .py(px(2.))
                .rounded(px(4.))
                .cursor(CursorStyle::PointingHand)
                .map(|choice| {
                    if value == current {
                        choice.bg(theme::sidebar_selected())
                    } else {
                        choice.hover(|style| style.bg(theme::hover()))
                    }
                })
                .child(label)
                .on_click(move |_, _, cx| choose(value, cx))
        });
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .child(
            div().child(title).child(
                div()
                    .text_size(px(12.))
                    .text_color(theme::text_muted())
                    .child(description),
            ),
        )
        .child(div().flex().items_center().gap(px(2.)).children(buttons))
}

/// The lines saying what the updater does or knows, for the version
/// `running`.
fn update_status_lines(
    state: &UpdaterState,
    running: &str,
    automatic: bool,
    channel: Channel,
) -> Vec<String> {
    let mut lines = match state {
        UpdaterState::Off(reason) => vec![reason.clone()],
        UpdaterState::Idle if automatic => {
            vec!["Atelier checks for updates by itself.".to_string()]
        }
        UpdaterState::Idle => vec!["Atelier doesn't check for updates by itself.".to_string()],
        UpdaterState::Checking => vec!["Checking for updates…".to_string()],
        UpdaterState::UpToDate => vec![format!("Atelier {running} is up to date.")],
        UpdaterState::Downloading {
            version,
            received,
            size,
        } => {
            let percent = (*received * 100).checked_div(*size).unwrap_or(0).min(100);
            vec![format!("Downloading Atelier {version}… {percent}%")]
        }
        UpdaterState::Ready(update) => {
            let mut lines = vec![format!(
                "Atelier {} is ready. It is installed when you quit.",
                update.version
            )];
            if update.readies_workspace {
                lines.push(
                    "It will get your workspace ready for it: older versions of Atelier \
                     won't be able to change it any more."
                        .to_string(),
                );
            }
            lines
        }
        UpdaterState::CannotInstallHere { version, reason } => {
            vec![format!("Atelier {version} is available. {reason}")]
        }
        UpdaterState::Failed(message) => vec![message.clone()],
    };
    // Going back to Stable from a candidate never installs an older
    // version: say how long this one stays.
    if channel == Channel::Stable && running.contains('-') && !matches!(state, UpdaterState::Off(_))
    {
        lines.push(format!(
            "You keep Atelier {running} until a newer stable release comes out."
        ));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::updates::feed::AvailableUpdate;
    use crate::updates::install::CannotUpdateHere;

    fn ready(readies_workspace: bool) -> UpdaterState {
        UpdaterState::Ready(AvailableUpdate {
            version: "0.2.0".into(),
            notes: "https://example.org/notes".into(),
            readies_workspace,
            address: "https://example.org/update.zip".into(),
            size: 10,
            signature: String::new(),
            signed_as: String::new(),
        })
    }

    #[test]
    fn a_ready_update_says_when_it_installs() {
        let lines = update_status_lines(&ready(false), "0.1.0", true, Channel::Stable);
        assert_eq!(
            lines,
            ["Atelier 0.2.0 is ready. It is installed when you quit."]
        );
    }

    #[test]
    fn an_update_that_readies_the_workspace_says_so_before_installing() {
        let lines = update_status_lines(&ready(true), "0.1.0", true, Channel::Stable);
        assert_eq!(lines.len(), 2);
        assert!(lines[1].contains("older versions of Atelier"));
    }

    #[test]
    fn the_download_shows_its_progress() {
        let state = UpdaterState::Downloading {
            version: "0.2.0".into(),
            received: 25,
            size: 100,
        };
        assert_eq!(
            update_status_lines(&state, "0.1.0", true, Channel::Stable),
            ["Downloading Atelier 0.2.0… 25%"]
        );
        let empty = UpdaterState::Downloading {
            version: "0.2.0".into(),
            received: 0,
            size: 0,
        };
        assert_eq!(
            update_status_lines(&empty, "0.1.0", true, Channel::Stable),
            ["Downloading Atelier 0.2.0… 0%"]
        );
    }

    #[test]
    fn a_copy_that_cannot_install_says_why() {
        let state = UpdaterState::CannotInstallHere {
            version: "0.2.0".into(),
            reason: CannotUpdateHere::Translocated,
        };
        assert_eq!(
            update_status_lines(&state, "0.1.0", true, Channel::Stable),
            [
                "Atelier 0.2.0 is available. Move Atelier to your Applications folder, then open it again."
            ]
        );
    }

    #[test]
    fn a_candidate_on_the_stable_channel_says_it_stays() {
        let lines =
            update_status_lines(&UpdaterState::UpToDate, "0.2.0-rc.3", true, Channel::Stable);
        assert_eq!(
            lines,
            [
                "Atelier 0.2.0-rc.3 is up to date.",
                "You keep Atelier 0.2.0-rc.3 until a newer stable release comes out."
            ]
        );
        let candidates = update_status_lines(
            &UpdaterState::UpToDate,
            "0.2.0-rc.3",
            true,
            Channel::ReleaseCandidates,
        );
        assert_eq!(candidates.len(), 1);
    }

    #[gpui::test]
    fn the_settings_show_the_updates_section(cx: &mut gpui::TestAppContext) {
        use crate::editor::test_support::open_editor;
        use crate::updates::UpdaterSetup;
        use atelier_core::{BlockKind, Caret};

        let folder = tempfile::tempdir().unwrap();
        cx.update(|cx| {
            Updater::start(
                UpdaterSetup {
                    source: Err("Updates are off in development builds.".into()),
                    target: Err(CannotUpdateHere::NotInstalled),
                    downloads_folder: folder.path().join("updates"),
                    preferences_file: None,
                    running_version: "0.1.0".into(),
                    running_format: 11,
                    platform: "macos-aarch64".into(),
                },
                cx,
            )
        });
        let (_, cx) = open_editor(cx, &[(BlockKind::Title, "T", 0)], Caret::new(0, 0));
        cx.simulate_keystrokes("secondary-,");
        cx.run_until_parked();
        assert!(cx.debug_bounds("settings-updates").is_some());
    }

    #[test]
    fn idle_says_whether_updates_are_automatic() {
        assert_eq!(
            update_status_lines(&UpdaterState::Idle, "0.1.0", false, Channel::Stable),
            ["Atelier doesn't check for updates by itself."]
        );
    }
}
