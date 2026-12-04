//! The "Update Atelier" button of the screens about a newer workspace
//! (ADR 0038 and ADR 0039 in the docs repository): the newer-workspace
//! screen and the read-only bar.
//!
//! When this copy updates itself, the button goes through the updater:
//! a click checks the channel and downloads, the button shows the
//! progress, then becomes "Restart to update". Otherwise (a development
//! build, a package manager's build, an app it can't replace, nothing
//! newer, a failure) it opens the download page, with a line saying why
//! when there is one.
//!
//! A version that doesn't open the workspace either (older than the one
//! that updated it, as when that one was a release candidate and this
//! copy follows Stable) isn't offered as the way to open it.

use std::cmp::Ordering;

use gpui::{App, IntoElement, ParentElement, SharedString, Styled, div, px};
use gpui::{InteractiveElement, StatefulInteractiveElement};

use crate::key_screens::button;
use crate::last_version::{LATEST_RELEASE_ADDRESS, compare_versions};
use crate::updates::feed::Channel;
use crate::updates::{Updater, UpdaterState};

/// What the button does now.
#[derive(Clone, Debug, PartialEq, Eq)]
enum UpdateStep {
    /// Opens the download page, with a line saying why when there is one.
    OpenDownloadPage { note: Option<String> },
    /// Asks the updater to check the channel and download.
    Check,
    /// Waiting for the updater: what the button says meanwhile.
    Waiting(String),
    /// Installs the ready update and relaunches.
    RestartToUpdate,
}

/// The step for the updater's `state` and `channel` (`None` when this
/// copy doesn't update itself), for a workspace updated by `written_by`.
fn update_step(updater: Option<(&UpdaterState, Channel)>, written_by: Option<&str>) -> UpdateStep {
    let Some((state, channel)) = updater else {
        return UpdateStep::OpenDownloadPage { note: None };
    };
    match state {
        UpdaterState::Off(_) => UpdateStep::OpenDownloadPage { note: None },
        UpdaterState::Idle => UpdateStep::Check,
        UpdaterState::Checking => UpdateStep::Waiting("Checking…".to_string()),
        UpdaterState::Downloading { received, size, .. } => {
            let percent = (*received * 100).checked_div(*size).unwrap_or(0).min(100);
            UpdateStep::Waiting(format!("Downloading… {percent}%"))
        }
        UpdaterState::Ready(update) => match written_by {
            Some(needed) if compare_versions(&update.version, needed) == Some(Ordering::Less) => {
                UpdateStep::OpenDownloadPage {
                    note: Some(format!(
                        "Atelier {} is ready, but this workspace needs Atelier {needed} or newer.",
                        update.version
                    )),
                }
            }
            _ => UpdateStep::RestartToUpdate,
        },
        UpdaterState::UpToDate => UpdateStep::OpenDownloadPage {
            note: Some(format!(
                "There's no newer Atelier on the {} channel.",
                channel.label()
            )),
        },
        UpdaterState::CannotInstallHere { version, reason } => UpdateStep::OpenDownloadPage {
            note: Some(format!("Atelier {version} is available. {reason}")),
        },
        UpdaterState::Failed(message) => UpdateStep::OpenDownloadPage {
            note: Some(message.clone()),
        },
    }
}

/// The button, with its line when there is one, for a workspace updated
/// by `written_by`. The view drawing it must be redrawn when the updater
/// changes (it observes `Updater::global`).
pub fn update_atelier_button(written_by: Option<&str>, cx: &App) -> impl IntoElement {
    let updater = Updater::global(cx);
    let step = update_step(
        updater.as_ref().map(|updater| {
            let updater = updater.read(cx);
            (updater.state(), updater.channel())
        }),
        written_by,
    );
    let (note, action) = match step {
        UpdateStep::OpenDownloadPage { note } => (
            note,
            button("update-atelier", "Update Atelier", true)
                .on_click(|_, _, cx| cx.open_url(LATEST_RELEASE_ADDRESS)),
        ),
        UpdateStep::Check => (
            None,
            button("update-atelier", "Update Atelier", true).on_click(|_, _, cx| {
                if let Some(updater) = Updater::global(cx) {
                    updater.update(cx, |updater, cx| updater.check(true, cx));
                }
            }),
        ),
        UpdateStep::Waiting(label) => (None, button("update-atelier", label, false)),
        UpdateStep::RestartToUpdate => (
            None,
            button("update-atelier", "Restart to update", true).on_click(|_, _, cx| {
                if let Some(updater) = Updater::global(cx) {
                    updater.update(cx, |updater, cx| updater.restart_to_update(cx));
                }
            }),
        ),
    };
    div()
        .flex()
        .items_center()
        .gap(px(12.))
        .children(note.map(|note| {
            div()
                .debug_selector(|| "update-atelier-note".to_string())
                .text_size(px(13.))
                .child(SharedString::from(note))
        }))
        .child(action)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::updates::feed::AvailableUpdate;
    use crate::updates::install::CannotUpdateHere;

    fn ready(version: &str) -> UpdaterState {
        UpdaterState::Ready(AvailableUpdate {
            version: version.to_string(),
            notes: String::new(),
            readies_workspace: false,
            address: String::new(),
            size: 1,
            signature: String::new(),
            signed_as: String::new(),
        })
    }

    #[test]
    fn without_the_updater_the_button_opens_the_download_page() {
        let open = UpdateStep::OpenDownloadPage { note: None };
        assert_eq!(update_step(None, Some("0.2.0")), open);
        let off = UpdaterState::Off("Updated by Homebrew".to_string());
        assert_eq!(update_step(Some((&off, Channel::Stable)), None), open);
    }

    #[test]
    fn the_button_checks_then_waits_then_restarts() {
        let stable = Channel::Stable;
        assert_eq!(
            update_step(Some((&UpdaterState::Idle, stable)), Some("0.2.0")),
            UpdateStep::Check
        );
        assert_eq!(
            update_step(Some((&UpdaterState::Checking, stable)), None),
            UpdateStep::Waiting("Checking…".to_string())
        );
        let downloading = UpdaterState::Downloading {
            version: "0.2.0".to_string(),
            received: 40,
            size: 100,
        };
        assert_eq!(
            update_step(Some((&downloading, stable)), None),
            UpdateStep::Waiting("Downloading… 40%".to_string())
        );
        assert_eq!(
            update_step(Some((&ready("0.2.0"), stable)), Some("0.2.0")),
            UpdateStep::RestartToUpdate
        );
        assert_eq!(
            update_step(Some((&ready("0.3.0"), stable)), Some("0.2.0")),
            UpdateStep::RestartToUpdate
        );
    }

    #[test]
    fn a_version_older_than_the_workspace_isnt_offered_to_open_it() {
        let step = update_step(Some((&ready("0.2.0"), Channel::Stable)), Some("0.3.0-rc.1"));
        assert_eq!(
            step,
            UpdateStep::OpenDownloadPage {
                note: Some(
                    "Atelier 0.2.0 is ready, but this workspace needs Atelier 0.3.0-rc.1 or newer."
                        .to_string()
                )
            }
        );
    }

    #[test]
    fn nothing_newer_or_a_failure_says_why_and_opens_the_download_page() {
        let note_of = |state: UpdaterState| match update_step(
            Some((&state, Channel::ReleaseCandidates)),
            Some("0.2.0"),
        ) {
            UpdateStep::OpenDownloadPage { note } => note.unwrap(),
            other => panic!("{other:?}"),
        };
        assert_eq!(
            note_of(UpdaterState::UpToDate),
            "There's no newer Atelier on the Release candidates channel."
        );
        assert!(
            note_of(UpdaterState::CannotInstallHere {
                version: "0.2.0".to_string(),
                reason: CannotUpdateHere::Translocated,
            })
            .starts_with("Atelier 0.2.0 is available. Move Atelier")
        );
        assert_eq!(
            note_of(UpdaterState::Failed("Couldn't check.".to_string())),
            "Couldn't check."
        );
    }
}
