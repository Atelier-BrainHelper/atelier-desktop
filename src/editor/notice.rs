//! The notice bar: a message at the top of the page area when something
//! went wrong, such as a page that can't be opened (saved by an older
//! prototype of Atelier, ADR 0009), a save that failed, or a database
//! change that was refused. Until now these only went to the terminal.
//!
//! One message is shown at a time (a new one replaces it); it stays until
//! its ✕ is clicked or another page opens. Every message also goes to the
//! terminal, for the logs.

use atelier_core::{DocumentId, PageFormatError, StoreError};
use gpui::{AnyElement, Context, MouseButton, SharedString, div, prelude::*, px};

use super::Editor;
use crate::theme;

/// The notice saying the app closed unexpectedly last time, and where the
/// log says why.
fn previous_crash_notice() -> SharedString {
    let place = crate::app_log::log_path().map_or_else(
        || "the log".to_string(),
        |path| {
            let home = std::env::var("HOME").unwrap_or_default();
            let shown = path.display().to_string();
            match shown.strip_prefix(&home) {
                Some(in_home) if !home.is_empty() => format!("~{in_home}"),
                _ => shown,
            }
        },
    );
    format!("Atelier closed unexpectedly last time. What happened is written in {place}.").into()
}

impl Editor {
    /// Says, in the notice bar, that the app closed unexpectedly last time
    /// (`main` asks `app_log` once, then tells the window it opens).
    pub fn report_previous_crash(&mut self) {
        self.notice = Some(previous_crash_notice());
    }

    /// Shows `message` in the notice bar, replacing the one shown, and
    /// writes it to the log. The caller redraws (`cx.notify()`), as after
    /// any change.
    pub(super) fn show_notice(&mut self, message: impl AsRef<str>) {
        let message = as_sentence(message.as_ref());
        log::info!("notice: {message}");
        self.notice = Some(message.into());
    }

    /// The ✕ of the notice bar.
    pub(super) fn dismiss_notice(&mut self, cx: &mut Context<Self>) {
        if self.notice.take().is_some() {
            cx.notify();
        }
    }

    /// A page couldn't be opened: says which one and why. The page shown
    /// stays the same.
    pub(super) fn report_unreadable_page(&mut self, page_id: DocumentId, cx: &mut Context<Self>) {
        let title = self
            .workspace
            .info(page_id)
            .map(|info| info.title.clone())
            .unwrap_or_default();
        let errors = self.workspace.take_load_errors();
        self.show_notice(unreadable_page_message(&title, errors.first()));
        for other_error in errors.iter().skip(1) {
            log::warn!("loading: {other_error}");
        }
        cx.notify();
    }

    /// The notice bar, when there is a message.
    pub(super) fn render_notice(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let message = self.notice.clone()?;
        Some(
            div()
                .flex()
                .items_start()
                .gap(px(12.))
                .px(px(16.))
                .py(px(10.))
                .bg(theme::palette(cx).notice_background)
                .text_color(theme::palette(cx).notice_text)
                .text_size(px(14.))
                .child(div().flex_1().child(message))
                .child(
                    div()
                        .id("close-notice")
                        .debug_selector(|| "close-notice".to_string())
                        .px(px(6.))
                        .rounded(px(4.))
                        .cursor_pointer()
                        .hover(|button| button.bg(theme::palette(cx).hover))
                        .child("✕")
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|editor, _, _, cx| {
                                cx.stop_propagation();
                                editor.dismiss_notice(cx);
                            }),
                        ),
                )
                .into_any_element(),
        )
    }
}

/// Why a page can't be opened, for the notice bar: a page from an older
/// prototype gets an explanation and what to do; other errors are quoted.
pub(super) fn unreadable_page_message(title: &str, error: Option<&StoreError>) -> String {
    let title = if title.is_empty() { "Untitled" } else { title };
    match error {
        Some(StoreError::DamagedPage(_, PageFormatError::OlderPrototype(_))) => format!(
            "“{title}” can't be opened: it was saved by an older prototype of Atelier, \
             and prototypes don't convert their old pages. Create a new workspace to keep \
             going."
        ),
        Some(error) => format!("“{title}” can't be opened: {error}"),
        None => format!("“{title}” can't be opened"),
    }
}

/// Errors from the core are written as lowercase clauses ("the page is
/// damaged"): the notice bar shows sentences.
pub(super) fn as_sentence(text: &str) -> String {
    let mut characters = text.trim().chars();
    let Some(first) = characters.next() else {
        return String::new();
    };
    let mut sentence: String = first.to_uppercase().chain(characters).collect();
    if !sentence.ends_with(['.', '!', '?']) {
        sentence.push('.');
    }
    sentence
}

#[cfg(test)]
mod tests {
    use atelier_core::Caret;
    use gpui::{Modifiers, TestAppContext};

    use super::*;
    use crate::editor::test_support::{open_editor_on, workspace_with_old_pages};

    #[test]
    fn a_page_from_an_older_prototype_says_what_to_do() {
        let error = StoreError::DamagedPage(DocumentId::new(), PageFormatError::OlderPrototype(2));
        let message = unreadable_page_message("Trip", Some(&error));
        assert!(message.starts_with("“Trip” can't be opened: it was saved by an older prototype"));
        assert!(message.contains("Create a new workspace"));
        assert_eq!(
            unreadable_page_message("", None),
            "“Untitled” can't be opened"
        );
    }

    #[test]
    fn messages_become_sentences() {
        assert_eq!(as_sentence("the page is damaged"), "The page is damaged.");
        assert_eq!(as_sentence("Done."), "Done.");
        assert_eq!(as_sentence("  "), "");
    }

    #[gpui::test]
    fn opening_a_page_from_an_older_prototype_shows_why_and_stays_put(cx: &mut TestAppContext) {
        let (workspace, pages) = workspace_with_old_pages(&["Today", "Old notes"], &[1]);
        let (editor, cx) = open_editor_on(cx, workspace, pages[0], Caret::new(0, 0));
        editor.update(cx, |editor, cx| editor.open_document(pages[1], cx));
        editor.read_with(cx, |editor, _| {
            let notice = editor.notice.clone().expect("a notice is shown");
            assert!(
                notice.starts_with("“Old notes” can't be opened"),
                "{notice}"
            );
            assert_eq!(
                editor.history.current_document(),
                pages[0],
                "still on “Today”"
            );
        });
    }

    #[gpui::test]
    fn the_notice_closes_with_its_button(cx: &mut TestAppContext) {
        let (workspace, pages) = workspace_with_old_pages(&["Today", "Old notes"], &[1]);
        let (editor, cx) = open_editor_on(cx, workspace, pages[0], Caret::new(0, 0));
        editor.update(cx, |editor, cx| editor.open_document(pages[1], cx));
        cx.run_until_parked();
        let close_button = cx
            .debug_bounds("close-notice")
            .expect("the notice bar is drawn");
        cx.simulate_click(close_button.center(), Modifiers::none());
        editor.read_with(cx, |editor, _| assert_eq!(editor.notice, None));
    }

    #[gpui::test]
    fn opening_a_readable_page_clears_the_notice(cx: &mut TestAppContext) {
        let (workspace, pages) = workspace_with_old_pages(&["Today", "Old notes", "Ideas"], &[1]);
        let (editor, cx) = open_editor_on(cx, workspace, pages[0], Caret::new(0, 0));
        editor.update(cx, |editor, cx| {
            editor.open_document(pages[1], cx);
            editor.open_document(pages[2], cx);
        });
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.notice, None);
            assert_eq!(editor.history.current_document(), pages[2]);
        });
    }

    #[gpui::test]
    fn a_window_after_a_crash_says_so(cx: &mut TestAppContext) {
        let mut workspace = atelier_core::Workspace::new();
        let page = workspace.create_page("Notes");
        let (editor, cx) = crate::editor::test_support::open_editor_on(
            cx,
            workspace,
            page,
            atelier_core::Caret::new(0, 0),
        );
        editor.update(cx, |editor, _| editor.report_previous_crash());
        editor.read_with(cx, |editor, _| {
            let notice = editor.notice.clone().expect("a notice");
            assert!(notice.contains("closed unexpectedly"), "{notice}");
        });
    }
}
