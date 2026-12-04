//! The date panel (ADR 0014 step 5a): a click on a date in the text opens
//! it, to change the date or remove it.
//!
//! The panel is a field holding the date as written out (`2026-12-25
//! 17:00`), all selected, so typing replaces it: anything the `@` menu
//! understands works (`friday at 9am`, `dec 31`, `in 2 weeks`). Under the
//! field, what the typed text means (`Nov 20 at 9:00 AM`) or that it
//! isn't a date. Enter applies, an empty field removes the date, Escape
//! cancels. Reminders (step 5b) will come into this panel.
//!
//! The same panel adds a new date over selected text ("Date" in the text
//! menu): the field starts on "today", and Enter replaces the selected text
//! with the date typed.

use std::ops::Range;

use atelier_core::{CalendarDate, Caret, EditKind};
use gpui::{AnyElement, Context, Pixels, Point, anchored, deferred, div, prelude::*, px};

use super::Editor;
use super::cell_editing::menu_panel;
use super::text_field::TextField;
use crate::theme;

/// The date being changed.
pub(super) struct DateEditor {
    /// The block holding the date.
    block_index: usize,
    /// The offset of the date's character.
    offset: usize,
    /// The date as typed.
    pub(super) field: TextField,
    /// Where the panel opens, under the date, in the window.
    position: Point<Pixels>,
    /// For a new date: the selected text it replaces. `None` when the
    /// panel changes a date already in the text.
    replaced_text: Option<Range<usize>>,
}

/// What Enter does with the text of the date field.
#[derive(Debug, PartialEq, Eq)]
enum TypedDate {
    /// A date: it replaces the old one.
    Date(CalendarDate),
    /// Nothing: the date goes.
    Removed,
    /// Not a date: Enter does nothing.
    NotADate,
}

impl Editor {
    /// A click on a date: opens the panel on it.
    pub(super) fn open_date_editor_on(
        &mut self,
        block_index: usize,
        offset: usize,
        cx: &mut Context<Self>,
    ) {
        // The panel changes the date: a read-only workspace keeps it.
        if self.is_read_only() {
            return;
        }
        let Some((_, date)) = self.page().date_at(block_index, offset) else {
            return;
        };
        // Clicking elsewhere first leaves any other field.
        self.close_fields(cx);
        let position = self.field_position_below(block_index, offset);
        self.date_editor = Some(DateEditor {
            block_index,
            offset,
            field: TextField::all_selected(date.to_string()),
            position,
            replaced_text: None,
        });
        cx.notify();
    }

    /// "Date" in the text menu: opens the panel for a new date that will
    /// replace `selected_range` of a block.
    pub(super) fn open_new_date_editor(
        &mut self,
        block_index: usize,
        selected_range: Range<usize>,
        cx: &mut Context<Self>,
    ) {
        if self.is_read_only() {
            return;
        }
        self.close_fields(cx);
        let position = self.field_position_below(block_index, selected_range.start);
        self.date_editor = Some(DateEditor {
            block_index,
            offset: selected_range.start,
            field: TextField::all_selected("today"),
            position,
            replaced_text: Some(selected_range),
        });
        cx.notify();
    }

    /// What the text of the date field means.
    fn typed_date(&self) -> Option<TypedDate> {
        let typed = self.date_editor.as_ref()?.field.text();
        Some(if typed.trim().is_empty() {
            TypedDate::Removed
        } else {
            match CalendarDate::parse(typed, self.today) {
                Some(date) => TypedDate::Date(date),
                None => TypedDate::NotADate,
            }
        })
    }

    /// Enter in the date field: changes the date, or removes it when the
    /// field is empty. Text that isn't a date keeps the panel open. The
    /// cursor goes right after the date.
    pub(super) fn apply_date(&mut self, cx: &mut Context<Self>) {
        let new_date = match self.typed_date() {
            None | Some(TypedDate::NotADate) => return,
            Some(TypedDate::Date(date)) => Some(date),
            Some(TypedDate::Removed) => None,
        };
        let Some(date_editor) = self.date_editor.take() else {
            return;
        };
        let (block_index, offset) = (date_editor.block_index, date_editor.offset);
        if let Some(replaced_text) = date_editor.replaced_text {
            return self.put_new_date(block_index, replaced_text, new_date, cx);
        }
        self.start_undo_step(EditKind::Other);
        if let Some(caret) = self.edit_page(|page| page.set_date(block_index, offset, new_date)) {
            self.set_caret(caret, cx);
        }
        cx.notify();
    }

    /// A new date replaces the selected text, as one undo step; an empty
    /// field leaves the text as it was.
    fn put_new_date(
        &mut self,
        block_index: usize,
        replaced_text: Range<usize>,
        new_date: Option<CalendarDate>,
        cx: &mut Context<Self>,
    ) {
        let Some(new_date) = new_date else {
            return cx.notify();
        };
        self.start_undo_step(EditKind::Other);
        let caret = self.edit_page(|page| {
            let start = page.replace_text(block_index, replaced_text, "")?;
            page.insert_date(Caret::new(block_index, start.offset), new_date)
        });
        if let Some(caret) = caret {
            self.set_caret(caret, cx);
        }
        cx.notify();
    }

    /// Escape, or the cursor going elsewhere: the date panel closes without
    /// changing anything. Returns `false` when it wasn't open.
    pub(super) fn close_date_editor(&mut self, cx: &mut Context<Self>) -> bool {
        if self.date_editor.take().is_none() {
            return false;
        }
        cx.notify();
        true
    }

    /// The date panel, when open.
    pub(super) fn render_date_editor(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let date_editor = self.date_editor.as_ref()?;
        let field = date_editor.field.render(
            div()
                .flex()
                .items_center()
                .h(px(30.))
                .px(px(8.))
                .mx(px(4.))
                .rounded(px(4.))
                .bg(theme::palette(cx).hover)
                .overflow_hidden(),
            "Type a date, like friday at 9am",
            cx,
        );
        let meaning = match self.typed_date()? {
            TypedDate::Date(date) => date.label(self.today),
            TypedDate::Removed => "Enter removes the date".to_string(),
            TypedDate::NotADate => "Not a date".to_string(),
        };
        Some(
            deferred(
                anchored()
                    .position(date_editor.position)
                    .snap_to_window_with_margin(px(8.))
                    .child(
                        menu_panel("date-editor", cx)
                            .w(px(300.))
                            .pt(px(4.))
                            .on_mouse_down_out(cx.listener(|editor, _, _, cx| {
                                editor.close_date_editor(cx);
                            }))
                            .child(field)
                            .child(
                                div()
                                    .px(px(10.))
                                    .pt(px(6.))
                                    .text_size(px(14.))
                                    .child(meaning),
                            )
                            .child(
                                div()
                                    .px(px(10.))
                                    .pt(px(4.))
                                    .text_size(px(12.))
                                    .text_color(theme::palette(cx).text_muted)
                                    .child("Enter to apply · empty to remove · Esc to cancel"),
                            ),
                    ),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use atelier_core::{BlockKind, Caret, INLINE_OBJECT_CHARACTER, TextMark, TextStyle};
    use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, point};

    use crate::editor::test_support::open_editor;

    const PAGE: &[(BlockKind, &str, usize)] = &[
        (BlockKind::Title, "T", 0),
        (BlockKind::Paragraph, "due ", 0),
    ];

    fn christmas() -> CalendarDate {
        CalendarDate::new(2026, 12, 25).unwrap()
    }

    /// The page with a date at the end of its paragraph, and where to
    /// click on it.
    fn page_with_a_date(
        cx: &mut TestAppContext,
    ) -> (Entity<Editor>, &mut VisualTestContext, Point<Pixels>) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 4));
        editor.update(cx, |editor, cx| {
            editor.start_undo_step(EditKind::Other);
            let caret = editor
                .edit_page(|page| page.insert_date(Caret::new(1, 4), christmas()))
                .unwrap();
            editor.set_caret(caret, cx);
        });
        cx.run_until_parked();
        let on_the_date = editor.read_with(cx, |editor, _| {
            let layout = editor.block_layout(1).unwrap();
            // Inside the drawn label, whatever the font.
            let position = layout.position_for_index(6).unwrap();
            point(position.x, position.y + layout.line_height() / 2.)
        });
        (editor, cx, on_the_date)
    }

    fn marks(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> Vec<TextMark> {
        editor.read_with(cx, |editor, _| editor.page().blocks[1].marks.clone())
    }

    #[gpui::test]
    fn a_click_on_a_date_opens_it_written_out(cx: &mut TestAppContext) {
        let (editor, cx, on_the_date) = page_with_a_date(cx);
        cx.simulate_click(on_the_date, Modifiers::none());
        editor.read_with(cx, |editor, _| {
            let date_editor = editor.date_editor.as_ref().unwrap();
            assert_eq!(date_editor.field.text(), "2026-12-25");
        });
    }

    #[gpui::test]
    fn typing_a_new_date_then_enter_changes_it(cx: &mut TestAppContext) {
        let (editor, cx, on_the_date) = page_with_a_date(cx);
        cx.simulate_click(on_the_date, Modifiers::none());
        cx.simulate_input("dec 31 at 11pm");
        cx.simulate_keystrokes("enter");
        let new_year_eve = CalendarDate::new(
            editor.read_with(cx, |editor, _| editor.today.year()),
            12,
            31,
        )
        .unwrap()
        .with_time(atelier_core::TimeOfDay::new(23, 0));
        assert_eq!(
            marks(&editor, cx),
            [TextMark::new(4..7, TextStyle::Date { date: new_year_eve })]
        );
        editor.read_with(cx, |editor, _| {
            assert!(editor.date_editor.is_none());
            assert_eq!(editor.caret, Caret::new(1, 7));
        });
        cx.simulate_keystrokes("secondary-z");
        assert_eq!(
            marks(&editor, cx),
            [TextMark::new(4..7, TextStyle::Date { date: christmas() })],
            "undo"
        );
    }

    #[gpui::test]
    fn text_that_is_not_a_date_keeps_the_panel_open(cx: &mut TestAppContext) {
        let (editor, cx, on_the_date) = page_with_a_date(cx);
        cx.simulate_click(on_the_date, Modifiers::none());
        cx.simulate_input("someday");
        cx.simulate_keystrokes("enter");
        editor.read_with(cx, |editor, _| assert!(editor.date_editor.is_some()));
        cx.simulate_keystrokes("escape");
        editor.read_with(cx, |editor, _| assert!(editor.date_editor.is_none()));
        assert_eq!(
            marks(&editor, cx),
            [TextMark::new(4..7, TextStyle::Date { date: christmas() })]
        );
    }

    #[gpui::test]
    fn an_empty_field_removes_the_date(cx: &mut TestAppContext) {
        let (editor, cx, on_the_date) = page_with_a_date(cx);
        cx.simulate_click(on_the_date, Modifiers::none());
        cx.simulate_keystrokes("backspace enter");
        editor.read_with(cx, |editor, _| {
            let block = &editor.page().blocks[1];
            assert_eq!(block.text, "due ");
            assert!(!block.text.contains(INLINE_OBJECT_CHARACTER));
            assert!(block.marks.is_empty());
        });
    }
}
