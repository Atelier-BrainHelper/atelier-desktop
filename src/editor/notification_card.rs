//! The notification card: a card in the bottom-right corner of the window
//! that tells about something new, with a title, a line of text and a
//! button (glossary: "Notification card"). Two say something about
//! updates (ADR 0038 in the docs repository): Atelier was updated, with
//! "What's new"; a newer version is ready, with "Restart to update".
//!
//! - One card at a time: a new one replaces the one shown.
//! - It goes by itself after `theme::NOTIFICATION_CARD_SHOWN_FOR_MS`,
//!   unless the pointer comes on it: from then on it stays until its ✕ or
//!   its button is clicked.
//! - Problems never go in a card: they stay in the notice bar. Short
//!   feedback ("Copied") will be a toast, a smaller thing.

use std::time::Duration;

use gpui::{
    AnyElement, BoxShadow, Context, FontWeight, MouseButton, SharedString, Task, div, point,
    prelude::*, px,
};

use super::Editor;
use super::menu::fade_in;
use crate::theme;

/// The card shown, if any.
pub(super) struct NotificationCard {
    title: SharedString,
    text: SharedString,
    button: Option<CardButton>,
    /// Hides the card when its time is up; dropped (and so cancelled) for
    /// good once the pointer came on the card.
    hiding: Option<Task<()>>,
}

/// The one button a card may have.
struct CardButton {
    label: &'static str,
    action: CardAction,
}

/// What a card's button does.
enum CardAction {
    /// Opens a web page.
    Open(String),
    /// Installs the update the updater prepared, then relaunches the app.
    RestartToUpdate,
}

impl Editor {
    /// Says that Atelier was updated since it last ran on this device,
    /// from `previous_version` to this one, with a link to what's new
    /// (`main` asks `last_version` once, then tells the window it opens).
    pub fn announce_update(&mut self, previous_version: &str, cx: &mut Context<Self>) {
        let running = crate::build_kind::APP_VERSION;
        self.show_notification_card(
            "Atelier was updated",
            versions_text(previous_version, running),
            Some(CardButton {
                label: "What's new",
                action: CardAction::Open(crate::last_version::release_notes_address(running)),
            }),
            cx,
        );
    }

    /// Says that a newer version is downloaded, checked and ready: it is
    /// installed when the app quits, or now with "Restart to update". Said
    /// once per update; Settings › Updates keeps the same button.
    pub(super) fn announce_ready_update(
        &mut self,
        update: &crate::updates::feed::AvailableUpdate,
        cx: &mut Context<Self>,
    ) {
        self.show_notification_card(
            format!("Atelier {} is ready", update.version),
            ready_update_text(update.readies_workspace),
            Some(CardButton {
                label: "Restart to update",
                action: CardAction::RestartToUpdate,
            }),
            cx,
        );
    }

    /// Shows a card, replacing the one shown.
    fn show_notification_card(
        &mut self,
        title: impl Into<SharedString>,
        text: impl Into<SharedString>,
        button: Option<CardButton>,
        cx: &mut Context<Self>,
    ) {
        let title = title.into();
        let text = text.into();
        log::info!("notification card: {title} ({text})");
        let hiding = cx.spawn(async move |editor, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(theme::NOTIFICATION_CARD_SHOWN_FOR_MS))
                .await;
            editor
                .update(cx, |editor, cx| editor.hide_notification_card(cx))
                .ok();
        });
        self.notification_card = Some(NotificationCard {
            title,
            text,
            button,
            hiding: Some(hiding),
        });
        cx.notify();
    }

    /// Takes the card away.
    fn hide_notification_card(&mut self, cx: &mut Context<Self>) {
        if self.notification_card.take().is_some() {
            cx.notify();
        }
    }

    /// The pointer came on the card: the user noticed it, so it stays
    /// until they close it.
    fn keep_notification_card(&mut self) {
        if let Some(card) = &mut self.notification_card {
            card.hiding = None;
        }
    }

    /// The card, when there is one, in the window's bottom-right corner.
    pub(super) fn render_notification_card(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let card = self.notification_card.as_ref()?;
        let panel = div()
            .id("notification-card")
            .debug_selector(|| "notification-card".to_string())
            .occlude()
            .absolute()
            .right(px(theme::NOTIFICATION_CARD_MARGIN))
            .bottom(px(theme::NOTIFICATION_CARD_MARGIN))
            .w(px(theme::NOTIFICATION_CARD_WIDTH))
            .flex()
            .flex_col()
            .gap(px(4.))
            .p(px(14.))
            .rounded(px(theme::MENU_RADIUS))
            .bg(theme::surface())
            .border_1()
            .border_color(theme::border())
            .shadow(vec![BoxShadow {
                color: theme::menu_shadow(),
                offset: point(px(0.), px(theme::MENU_SHADOW_OFFSET)),
                blur_radius: px(theme::MENU_SHADOW_BLUR),
                spread_radius: px(0.),
                inset: false,
            }])
            .font_family(theme::UI_FONT_FAMILY)
            .text_size(px(13.))
            .line_height(px(18.))
            .text_color(theme::text())
            .on_hover(cx.listener(|editor, pointer_on_it: &bool, _, _| {
                if *pointer_on_it {
                    editor.keep_notification_card();
                }
            }))
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(card.title.clone()),
                    )
                    .child(
                        div()
                            .id("close-notification-card")
                            .debug_selector(|| "close-notification-card".to_string())
                            .flex_shrink_0()
                            .px(px(6.))
                            .rounded(px(4.))
                            .cursor_pointer()
                            .text_color(theme::text_muted())
                            .hover(|button| button.bg(theme::hover()))
                            .child("✕")
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|editor, _, _, cx| {
                                    cx.stop_propagation();
                                    editor.hide_notification_card(cx);
                                }),
                            ),
                    ),
            )
            .child(
                div()
                    .text_color(theme::text_muted())
                    .child(card.text.clone()),
            )
            .children(card.button.as_ref().map(|button| {
                let restarts = matches!(button.action, CardAction::RestartToUpdate);
                let address = match &button.action {
                    CardAction::Open(address) => Some(address.clone()),
                    CardAction::RestartToUpdate => None,
                };
                div().pt(px(8.)).flex().child(
                    div()
                        .id("notification-card-button")
                        .debug_selector(|| "notification-card-button".to_string())
                        .px(px(12.))
                        .py(px(4.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .bg(theme::accent())
                        .text_color(theme::background())
                        .font_weight(theme::UI_MEDIUM_WEIGHT)
                        .child(button.label)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |editor, _, _, cx| {
                                cx.stop_propagation();
                                editor.hide_notification_card(cx);
                                if let Some(address) = &address {
                                    cx.open_url(address);
                                }
                                if restarts
                                    && let Some(updater) = crate::updates::Updater::global(cx)
                                {
                                    updater.update(cx, |updater, cx| updater.restart_to_update(cx));
                                }
                            }),
                        ),
                )
            }));
        Some(fade_in("notification-card", panel).into_any_element())
    }
}

/// The line under "Atelier 0.2.0 is ready": when it installs, and whether
/// older versions will still change the workspace after it.
fn ready_update_text(readies_workspace: bool) -> &'static str {
    if readies_workspace {
        "It is installed when you quit. Older versions of Atelier won't be able to change your workspace after it."
    } else {
        "It is installed when you quit."
    }
}

/// "0.1.0 → 0.2.0".
fn versions_text(previous_version: &str, running: &str) -> String {
    format!("{previous_version} → {running}")
}

#[cfg(test)]
mod tests {
    use atelier_core::Caret;
    use gpui::{Modifiers, TestAppContext, VisualTestContext, point, px};

    use super::*;
    use crate::editor::test_support::{click, is_drawn, open_editor};

    const PAGE: &[(atelier_core::BlockKind, &str, usize)] =
        &[(atelier_core::BlockKind::Title, "Notes", 0)];

    /// An editor that was just told about an update from 0.0.1.
    fn after_an_update(cx: &mut TestAppContext) -> &mut VisualTestContext {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(0, 0));
        editor.update(cx, |editor, cx| editor.announce_update("0.0.1", cx));
        cx
    }

    /// Lets the card's time run out.
    fn wait_until_it_would_go(cx: &mut VisualTestContext) {
        cx.run_until_parked();
        cx.executor().advance_clock(Duration::from_millis(
            theme::NOTIFICATION_CARD_SHOWN_FOR_MS + 100,
        ));
        cx.run_until_parked();
    }

    #[test]
    fn the_text_names_both_versions() {
        assert_eq!(versions_text("0.1.0", "0.2.0"), "0.1.0 → 0.2.0");
    }

    #[gpui::test]
    fn the_update_card_shows_then_goes_by_itself(cx: &mut TestAppContext) {
        let cx = after_an_update(cx);
        assert!(is_drawn("notification-card", cx));
        assert!(is_drawn("notification-card-button", cx));
        wait_until_it_would_go(cx);
        assert!(!is_drawn("notification-card", cx));
    }

    #[gpui::test]
    fn once_the_pointer_came_on_it_the_card_stays_until_closed(cx: &mut TestAppContext) {
        let cx = after_an_update(cx);
        cx.run_until_parked();
        let card = cx
            .debug_bounds("notification-card")
            .expect("the card is drawn");
        cx.simulate_mouse_move(card.center(), None, Modifiers::none());
        cx.simulate_mouse_move(point(px(5.), px(5.)), None, Modifiers::none());
        wait_until_it_would_go(cx);
        wait_until_it_would_go(cx);
        assert!(is_drawn("notification-card", cx), "it stays");
        click("close-notification-card", cx);
        assert!(!is_drawn("notification-card", cx));
    }

    #[gpui::test]
    fn whats_new_opens_the_release_notes_of_this_version(cx: &mut TestAppContext) {
        let cx = after_an_update(cx);
        click("notification-card-button", cx);
        assert_eq!(
            cx.opened_url(),
            Some(crate::last_version::release_notes_address(
                crate::build_kind::APP_VERSION
            ))
        );
        assert!(
            !is_drawn("notification-card", cx),
            "the card goes once used"
        );
    }

    #[test]
    fn the_ready_card_says_when_the_workspace_changes() {
        assert_eq!(ready_update_text(false), "It is installed when you quit.");
        assert!(ready_update_text(true).contains("Older versions of Atelier"));
    }

    #[gpui::test]
    fn a_ready_update_shows_its_card_once_and_restarts_to_install(cx: &mut TestAppContext) {
        use crate::updates::Updater;
        use crate::updates::testing::{fixture, serve, setup};

        let server = serve();
        let folder = tempfile::tempdir().unwrap();
        let installed = folder.path().join("Atelier.AppImage");
        let updater = cx.update(|cx| Updater::start(setup(&server, folder.path(), "0.1.0"), cx));
        let restart = cx.expect_restart();
        let (_, cx) = open_editor(cx, PAGE, Caret::new(0, 0));

        updater.update(cx, |updater, cx| updater.check(true, cx));
        cx.run_until_parked();
        assert!(is_drawn("notification-card", cx), "the ready card shows");

        // Its button installs now, then relaunches the installed app.
        click("notification-card-button", cx);
        let mut restart = restart;
        let (relaunched, _) = restart.try_recv().unwrap().expect("the app restarts");
        assert_eq!(relaunched, Some(installed.clone()));
        assert_eq!(std::fs::read(&installed).unwrap(), fixture("update.bin"));
        assert!(!is_drawn("notification-card", cx));

        // Shown once: the next change of the updater doesn't bring it back.
        updater.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        assert!(!is_drawn("notification-card", cx));
    }

    #[gpui::test]
    fn the_card_holds_its_parts_within_its_width(cx: &mut TestAppContext) {
        let cx = after_an_update(cx);
        cx.run_until_parked();
        let card = cx.debug_bounds("notification-card").unwrap();
        for part in ["notification-card-button", "close-notification-card"] {
            let part_bounds = cx.debug_bounds(part).unwrap();
            assert!(
                part_bounds.right() <= card.right(),
                "{part} {part_bounds:?} sticks out of {card:?}"
            );
        }
    }
}
