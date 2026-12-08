//! The date panel (ADR 0014): a click on a date in the text opens it, to
//! change the date or remove it.
//!
//! From top to bottom: a field for the date, which understands what the
//! `@` menu does (`friday at 9am`, `dec 31`, `in 2 weeks`); a field for the
//! time when the date has one; what the typed text means; the month's
//! calendar; "Include time" and "Clear".
//!
//! **Mouse**: a click on a day, "Today" or "Include time" changes the date
//! in the page at once, one undo step each, and the panel stays open.
//!
//! **Keyboard**: nothing changes before it is confirmed. Enter applies, or
//! goes on to the time when the date has one and the typed sentence gave
//! none; Tab switches between the two fields; Cmd+Enter applies from
//! anywhere; Down enters the calendar, where the arrows move by day and by
//! week; an empty date field removes the date; Escape closes.
//!
//! The same panel adds a new date over selected text ("Date" in the text
//! menu): the field starts on "today", and the first change replaces the
//! selected text with the date.

use std::ops::Range;

use atelier_core::{
    CalendarDate, CalendarMonth, Caret, EditKind, INLINE_OBJECT_CHARACTER, TimeOfDay,
};
use gpui::{
    AnyElement, Context, CursorStyle, Div, MouseButton, Pixels, Point, Stateful, div, prelude::*,
    px,
};

use super::Editor;
use super::menu::{self, Shortcut};
use super::text_field::TextField;
use crate::theme;

/// The headings of the calendar's columns: weeks start on Monday.
const WEEKDAY_LABELS: [&str; 7] = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"];
/// The height of one day of the calendar.
const DAY_HEIGHT: f32 = 28.;

/// Where the keyboard is in the date panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PanelFocus {
    /// Typing the date.
    DateField,
    /// Typing the time.
    TimeField,
    /// Moving in the calendar, on this day.
    Calendar(CalendarDate),
}

/// The date being changed.
pub(super) struct DateEditor {
    /// The block holding the date.
    block_index: usize,
    /// The offset of the date's character.
    offset: usize,
    /// Where the panel opens, under the date, in the window.
    position: Point<Pixels>,
    /// For a new date: the selected text it replaces. `None` once the date
    /// is in the text.
    replaced_text: Option<Range<usize>>,
    /// The date the panel shows: it has a time when "Include time" is on.
    date: CalendarDate,
    /// The date as typed.
    date_field: TextField,
    /// The time as typed.
    time_field: TextField,
    /// Where the keyboard is.
    focus: PanelFocus,
    /// The month the calendar shows.
    shown_month: CalendarMonth,
}

/// What the fields of the panel mean.
#[derive(Debug, PartialEq, Eq)]
enum TypedDate {
    /// A date: it replaces the old one.
    Date(CalendarDate),
    /// An empty date field: the date goes.
    Removed,
    /// The date field holds something that isn't a date.
    NotADate,
    /// The time field holds something that isn't a time.
    NotATime,
}

impl DateEditor {
    /// A panel on `date`, its date field holding `typed` all selected.
    fn new(
        block_index: usize,
        offset: usize,
        position: Point<Pixels>,
        date: CalendarDate,
        typed: String,
    ) -> Self {
        Self {
            block_index,
            offset,
            position,
            replaced_text: None,
            date,
            date_field: TextField::all_selected(typed),
            time_field: time_field_of(date),
            focus: PanelFocus::DateField,
            shown_month: CalendarMonth::of(date),
        }
    }

    /// The field that receives typing.
    pub(super) fn field(&self) -> &TextField {
        match self.focus {
            PanelFocus::TimeField => &self.time_field,
            PanelFocus::DateField | PanelFocus::Calendar(_) => &self.date_field,
        }
    }

    /// The field that receives typing, to change it.
    pub(super) fn field_mut(&mut self) -> &mut TextField {
        match self.focus {
            PanelFocus::TimeField => &mut self.time_field,
            PanelFocus::DateField | PanelFocus::Calendar(_) => &mut self.date_field,
        }
    }

    /// What the two fields mean, seen from `today`. A time typed with the
    /// date (`friday at 9am`) wins over the time field.
    fn typed(&self, today: CalendarDate) -> TypedDate {
        let typed_day = self.date_field.text();
        if typed_day.trim().is_empty() {
            return TypedDate::Removed;
        }
        let Some(date) = CalendarDate::parse(typed_day, today) else {
            return TypedDate::NotADate;
        };
        if date.time().is_some() || self.date.time().is_none() {
            return TypedDate::Date(date);
        }
        match TimeOfDay::parse(self.time_field.text()) {
            Some(time) => TypedDate::Date(date.with_time(Some(time))),
            None => TypedDate::NotATime,
        }
    }

    /// Takes `date` as the panel's date: both fields write it out, and the
    /// calendar shows its month.
    fn show(&mut self, date: CalendarDate) {
        self.date = date;
        self.date_field = TextField::all_selected(date.with_time(None).to_string());
        self.time_field = time_field_of(date);
        self.shown_month = CalendarMonth::of(date);
    }

    /// Puts the keyboard in `focus`, a field's text all selected so typing
    /// replaces it.
    fn focus_on(&mut self, focus: PanelFocus) {
        self.focus = focus;
        let field = self.field_mut();
        *field = TextField::all_selected(field.text().to_string());
    }
}

/// The time field of a date: its time written out, empty without one.
fn time_field_of(date: CalendarDate) -> TextField {
    TextField::all_selected(date.time().map(TimeOfDay::label).unwrap_or_default())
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
        let typed = date.with_time(None).to_string();
        self.date_editor = Some(DateEditor::new(block_index, offset, position, date, typed));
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
        let offset = selected_range.start;
        let typed = "today".to_string();
        let mut date_editor = DateEditor::new(block_index, offset, position, self.today, typed);
        date_editor.replaced_text = Some(selected_range);
        self.date_editor = Some(date_editor);
        cx.notify();
    }

    /// Writes `new_date` in the page (`None` removes the date), as one undo
    /// step. Does nothing when the page already says so.
    fn write_date(&mut self, new_date: Option<CalendarDate>) {
        let Some(date_editor) = &mut self.date_editor else {
            return;
        };
        let (block_index, offset) = (date_editor.block_index, date_editor.offset);
        if let Some(replaced_text) = date_editor.replaced_text.clone() {
            // No date yet: removing leaves the selected text as it was.
            let Some(new_date) = new_date else {
                return;
            };
            date_editor.replaced_text = None;
            self.start_undo_step(EditKind::Other);
            self.edit_page(|page| {
                let start = page.replace_text(block_index, replaced_text, "")?;
                page.insert_date(Caret::new(block_index, start.offset), new_date)
            });
            return;
        }
        let written = self
            .page()
            .date_at(block_index, offset)
            .map(|(_, date)| date);
        if written == new_date {
            return;
        }
        self.start_undo_step(EditKind::Other);
        self.edit_page(|page| page.set_date(block_index, offset, new_date));
    }

    /// Writes `new_date`, closes the panel and puts the cursor right after
    /// the date (where it was, once removed).
    fn write_date_and_close(&mut self, new_date: Option<CalendarDate>, cx: &mut Context<Self>) {
        let was_never_written = self
            .date_editor
            .as_ref()
            .is_some_and(|date_editor| date_editor.replaced_text.is_some() && new_date.is_none());
        self.write_date(new_date);
        let Some(date_editor) = self.date_editor.take() else {
            return;
        };
        if was_never_written {
            return cx.notify();
        }
        let after_date = match new_date {
            Some(_) => date_editor.offset + INLINE_OBJECT_CHARACTER.len_utf8(),
            None => date_editor.offset,
        };
        self.set_caret(Caret::new(date_editor.block_index, after_date), cx);
    }

    /// Enter in the panel. Text that isn't a date or a time keeps it open.
    pub(super) fn date_panel_enter(&mut self, cx: &mut Context<Self>) {
        let today = self.today;
        let Some(date_editor) = &mut self.date_editor else {
            return;
        };
        match date_editor.focus {
            PanelFocus::Calendar(day) => {
                let date = day.with_time(date_editor.date.time());
                date_editor.show(date);
                if date.time().is_some() {
                    date_editor.focus_on(PanelFocus::TimeField);
                    cx.notify();
                } else {
                    self.write_date_and_close(Some(date), cx);
                }
            }
            PanelFocus::DateField => match date_editor.typed(today) {
                TypedDate::Date(date) => {
                    let sentence = date_editor.date_field.text();
                    let gave_a_time = CalendarDate::parse(sentence, today)
                        .is_some_and(|typed| typed.time().is_some());
                    if date.time().is_some() && !gave_a_time {
                        date_editor.show(date);
                        date_editor.focus_on(PanelFocus::TimeField);
                        cx.notify();
                    } else {
                        self.write_date_and_close(Some(date), cx);
                    }
                }
                TypedDate::Removed => self.write_date_and_close(None, cx),
                TypedDate::NotADate | TypedDate::NotATime => {}
            },
            PanelFocus::TimeField => self.confirm_date_panel(cx),
        };
    }

    /// Cmd+Enter: applies what the panel holds, wherever the keyboard is.
    /// Returns `false` when the panel isn't open.
    pub(super) fn confirm_date_panel_if_open(&mut self, cx: &mut Context<Self>) -> bool {
        if self.date_editor.is_none() {
            return false;
        }
        self.confirm_date_panel(cx);
        true
    }

    fn confirm_date_panel(&mut self, cx: &mut Context<Self>) {
        let Some(date_editor) = &self.date_editor else {
            return;
        };
        let new_date = match (date_editor.focus, date_editor.typed(self.today)) {
            (PanelFocus::Calendar(day), _) => Some(day.with_time(date_editor.date.time())),
            (_, TypedDate::Date(date)) => Some(date),
            (_, TypedDate::Removed) => None,
            (_, TypedDate::NotADate | TypedDate::NotATime) => return,
        };
        self.write_date_and_close(new_date, cx);
    }

    /// Tab and Shift+Tab: from one field to the other, once the one left
    /// makes sense. Returns `false` when the panel isn't open.
    pub(super) fn date_panel_tab(&mut self, cx: &mut Context<Self>) -> bool {
        let today = self.today;
        let Some(date_editor) = &mut self.date_editor else {
            return false;
        };
        if let PanelFocus::Calendar(_) = date_editor.focus {
            date_editor.focus_on(PanelFocus::DateField);
        } else if let TypedDate::Date(date) = date_editor.typed(today) {
            let next = match date_editor.focus {
                PanelFocus::DateField if date.time().is_some() => PanelFocus::TimeField,
                _ => PanelFocus::DateField,
            };
            date_editor.show(date);
            date_editor.focus_on(next);
        }
        cx.notify();
        true
    }

    /// Down from the date field enters the calendar; there, the arrows move
    /// by `days`. Returns `false` when the key is for a field.
    pub(super) fn move_in_date_calendar(&mut self, days: i64, cx: &mut Context<Self>) -> bool {
        let today = self.today;
        let Some(date_editor) = &mut self.date_editor else {
            return false;
        };
        let day = match date_editor.focus {
            PanelFocus::Calendar(day) => day.add_days(days).unwrap_or(day),
            PanelFocus::DateField if days == 7 => match date_editor.typed(today) {
                TypedDate::Date(date) => date.with_time(None),
                _ => date_editor.date.with_time(None),
            },
            PanelFocus::DateField | PanelFocus::TimeField => return false,
        };
        date_editor.focus = PanelFocus::Calendar(day);
        date_editor.shown_month = CalendarMonth::of(day);
        cx.notify();
        true
    }

    /// Typing or deleting while in the calendar goes back to the date
    /// field.
    pub(super) fn date_panel_before_typing(&mut self) {
        if let Some(date_editor) = &mut self.date_editor
            && matches!(date_editor.focus, PanelFocus::Calendar(_))
        {
            date_editor.focus_on(PanelFocus::DateField);
        }
    }

    /// The calendar follows the date as it is typed.
    pub(super) fn date_panel_after_typing(&mut self) {
        let today = self.today;
        if let Some(date_editor) = &mut self.date_editor
            && let TypedDate::Date(date) = date_editor.typed(today)
        {
            date_editor.shown_month = CalendarMonth::of(date);
        }
    }

    /// A click on a day of the calendar, or on "Today": the date moves
    /// there, keeping its time, and the page changes at once.
    fn pick_day(&mut self, day: CalendarDate, cx: &mut Context<Self>) {
        let today = self.today;
        let Some(date_editor) = &mut self.date_editor else {
            return;
        };
        // A time typed and not confirmed yet comes along.
        let time = match date_editor.typed(today) {
            TypedDate::Date(typed) => typed.time(),
            _ => date_editor.date.time(),
        };
        let date = day.with_time(time);
        date_editor.show(date);
        date_editor.focus = PanelFocus::DateField;
        self.write_date(Some(date));
        cx.notify();
    }

    /// "Include time": a time is added at the workspace's default reminder
    /// time, or taken away.
    fn toggle_include_time(&mut self, cx: &mut Context<Self>) {
        let today = self.today;
        let default_time = self.workspace.settings().default_reminder_time;
        let Some(date_editor) = &mut self.date_editor else {
            return;
        };
        let current = match date_editor.typed(today) {
            TypedDate::Date(date) => date,
            _ => date_editor.date,
        };
        let time = current.time().is_none().then_some(default_time);
        let date = current.with_time(time);
        date_editor.show(date);
        date_editor.focus_on(match time {
            Some(_) => PanelFocus::TimeField,
            None => PanelFocus::DateField,
        });
        self.write_date(Some(date));
        cx.notify();
    }

    /// The arrows above the calendar: another month, the date unchanged.
    fn show_month(&mut self, month: Option<CalendarMonth>, cx: &mut Context<Self>) {
        if let (Some(date_editor), Some(month)) = (&mut self.date_editor, month) {
            date_editor.shown_month = month;
            cx.notify();
        }
    }

    /// Escape, or the cursor going elsewhere: the date panel closes without
    /// changing anything more. Returns `false` when it wasn't open.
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
        let meaning = match date_editor.typed(self.today) {
            TypedDate::Date(date) => date.label(self.today),
            TypedDate::Removed => "Enter removes the date".to_string(),
            TypedDate::NotADate => "Not a date".to_string(),
            TypedDate::NotATime => "Not a time".to_string(),
        };
        let has_time = date_editor.date.time().is_some();
        let date_field = self.render_panel_field(PanelFocus::DateField, cx)?;
        let time_field = has_time
            .then(|| self.render_panel_field(PanelFocus::TimeField, cx))
            .flatten();

        let include_time = menu::button(
            "date-include-time",
            "icons/clock.svg",
            "Include time",
            if has_time {
                Shortcut::Hint("✓")
            } else {
                Shortcut::None
            },
            cx,
        )
        .debug_selector(|| "date-include-time".to_string())
        .on_click(cx.listener(|editor, _, _, cx| editor.toggle_include_time(cx)));
        let clear = menu::button("date-clear", "icons/x.svg", "Clear", Shortcut::None, cx)
            .debug_selector(|| "date-clear".to_string())
            .on_click(cx.listener(|editor, _, _, cx| editor.write_date_and_close(None, cx)));

        let panel = menu::panel("date-editor", cx)
            .debug_selector(|| "date-editor".to_string())
            .child(self.popover_layers(cx))
            .on_mouse_down_out(cx.listener(|editor, _, _, cx| {
                editor.close_date_editor(cx);
            }))
            .child(
                menu::group()
                    .child(date_field)
                    .children(time_field)
                    .child(menu::title(meaning, cx)),
            )
            .child(self.render_calendar(date_editor, cx))
            .child(menu::separator(cx))
            .child(
                menu::group()
                    .child(self.with_menu_hover(include_time, ("date-editor", 0), cx))
                    .child(self.with_menu_hover(clear, ("date-editor", 1), cx)),
            );
        Some(
            menu::at_position(
                date_editor.position,
                menu::fade_in("date-editor-fade", panel),
            )
            .into_any_element(),
        )
    }

    /// The date or the time field. Only the one with the keyboard shows its
    /// cursor; a click gives the keyboard to the other.
    fn render_panel_field(&self, which: PanelFocus, cx: &mut Context<Self>) -> Option<AnyElement> {
        let date_editor = self.date_editor.as_ref()?;
        let (field, name, placeholder) = match which {
            PanelFocus::TimeField => (&date_editor.time_field, "date-time-field", "9:00 AM"),
            _ => (&date_editor.date_field, "date-day-field", "friday at 9am"),
        };
        let has_keyboard = date_editor.focus == which;
        let container = div()
            .flex()
            .items_center()
            .w_full()
            .h(px(theme::MENU_SEARCH_HEIGHT))
            .px(px(theme::MENU_BUTTON_PADDING_X))
            .rounded(px(theme::MENU_BUTTON_RADIUS))
            .bg(theme::palette(cx).hover)
            .overflow_hidden();
        let content = if has_keyboard {
            field.render(container, placeholder, cx)
        } else {
            container.child(field.text().to_string()).into_any_element()
        };
        Some(
            div()
                .id(name)
                .debug_selector(move || name.to_string())
                .w_full()
                .cursor(CursorStyle::IBeam)
                .on_click(cx.listener(move |editor, _, _, cx| {
                    if let Some(date_editor) = &mut editor.date_editor {
                        date_editor.focus_on(which);
                        cx.notify();
                    }
                }))
                .child(content)
                .into_any_element(),
        )
    }

    /// The month's heading with its arrows and "Today", then its weeks.
    fn render_calendar(&self, date_editor: &DateEditor, cx: &mut Context<Self>) -> Div {
        let month = date_editor.shown_month;
        let selected = match date_editor.typed(self.today) {
            TypedDate::Date(date) => date.with_time(None),
            _ => date_editor.date.with_time(None),
        };
        let highlighted = match date_editor.focus {
            PanelFocus::Calendar(day) => Some(day),
            _ => None,
        };
        let today = self.today;

        let heading = div()
            .flex()
            .items_center()
            .w_full()
            .pl(px(theme::MENU_BUTTON_PADDING_X))
            .child(div().flex_1().child(month.label()))
            .child(
                calendar_button("date-today", cx)
                    .px(px(6.))
                    .child("Today")
                    .on_click(cx.listener(move |editor, _, _, cx| editor.pick_day(today, cx))),
            )
            .child(
                calendar_button("date-previous-month", cx)
                    .w(px(24.))
                    .child("‹")
                    .on_click(
                        cx.listener(move |editor, _, _, cx| {
                            editor.show_month(month.previous(), cx)
                        }),
                    ),
            )
            .child(
                calendar_button("date-next-month", cx)
                    .w(px(24.))
                    .child("›")
                    .on_click(
                        cx.listener(move |editor, _, _, cx| editor.show_month(month.next(), cx)),
                    ),
            );

        let weekdays = div()
            .flex()
            .w_full()
            .text_color(theme::palette(cx).text_muted)
            .children(
                WEEKDAY_LABELS
                    .iter()
                    .map(|label| div().flex_1().flex().justify_center().child(*label)),
            );

        let mut calendar = div()
            .flex()
            .flex_col()
            .w_full()
            .child(heading)
            .child(weekdays);
        for week in month.weeks() {
            let mut row = div().flex().w_full();
            for day in week {
                let cell = div().flex_1().h(px(DAY_HEIGHT));
                let Some(day) = day else {
                    row = row.child(cell);
                    continue;
                };
                let palette = theme::palette(cx);
                let name = format!("date-day-{day}");
                let button = cell
                    .id(gpui::SharedString::from(name.clone()))
                    .debug_selector(move || name)
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(theme::MENU_BUTTON_RADIUS))
                    .border_1()
                    .border_color(gpui::transparent_black())
                    .cursor(CursorStyle::PointingHand)
                    .when(!month.contains(day), |cell| {
                        cell.text_color(palette.text_muted)
                    })
                    .when(day == today, |cell| cell.text_color(palette.accent))
                    .when(day == selected, |cell| {
                        cell.bg(palette.cta).text_color(palette.cta_text)
                    })
                    .when(day != selected, |cell| {
                        cell.hover(|style| style.bg(theme::palette(cx).hover))
                    })
                    .when(highlighted == Some(day), |cell| {
                        cell.border_color(palette.text)
                    })
                    .child(day.day().to_string())
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |editor, _, _, cx| editor.pick_day(day, cx)));
                row = row.child(button);
            }
            calendar = calendar.child(row);
        }
        calendar
    }
}

/// A small button of the calendar's heading; its id is also what tests find
/// it by.
fn calendar_button(name: &'static str, cx: &gpui::App) -> Stateful<Div> {
    div()
        .id(name)
        .debug_selector(move || name.to_string())
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .h(px(24.))
        .rounded(px(theme::MENU_BUTTON_RADIUS))
        .cursor(CursorStyle::PointingHand)
        .text_color(theme::palette(cx).text_muted)
        .hover(|style| style.bg(theme::palette(cx).hover))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

#[cfg(test)]
mod tests {
    use super::*;
    use atelier_core::{BlockKind, TextMark, TextStyle};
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
            assert_eq!(date_editor.field().text(), "2026-12-25");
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
            assert_eq!(editor.pane.caret, Caret::new(1, 7));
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

    fn evening(day: CalendarDate) -> CalendarDate {
        day.with_time(TimeOfDay::new(18, 0))
    }

    fn written_date(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> Option<CalendarDate> {
        editor.read_with(cx, |editor, _| {
            editor.page().date_at(1, 4).map(|(_, date)| date)
        })
    }

    fn click_on(selector: &'static str, cx: &mut VisualTestContext) {
        cx.run_until_parked();
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is not drawn"));
        cx.simulate_click(bounds.center(), Modifiers::none());
    }

    fn is_open(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> bool {
        editor.read_with(cx, |editor, _| editor.date_editor.is_some())
    }

    #[gpui::test]
    fn a_click_on_a_day_changes_the_date_and_keeps_the_panel(cx: &mut TestAppContext) {
        let (editor, cx, on_the_date) = page_with_a_date(cx);
        cx.simulate_click(on_the_date, Modifiers::none());
        click_on("date-day-2026-12-18", cx);
        assert_eq!(written_date(&editor, cx), CalendarDate::new(2026, 12, 18));
        assert!(is_open(&editor, cx));
        cx.simulate_keystrokes("escape secondary-z");
        assert_eq!(
            written_date(&editor, cx),
            Some(christmas()),
            "one undo step"
        );
    }

    #[gpui::test]
    fn the_arrows_show_other_months_without_changing_the_date(cx: &mut TestAppContext) {
        let (editor, cx, on_the_date) = page_with_a_date(cx);
        cx.simulate_click(on_the_date, Modifiers::none());
        click_on("date-next-month", cx);
        click_on("date-next-month", cx);
        click_on("date-previous-month", cx);
        editor.read_with(cx, |editor, _| {
            let shown = editor.date_editor.as_ref().unwrap().shown_month;
            assert_eq!(shown.label(), "January 2027");
        });
        assert_eq!(written_date(&editor, cx), Some(christmas()));
    }

    #[gpui::test]
    fn include_time_adds_the_default_reminder_time_then_removes_it(cx: &mut TestAppContext) {
        let (editor, cx, on_the_date) = page_with_a_date(cx);
        cx.simulate_click(on_the_date, Modifiers::none());
        click_on("date-include-time", cx);
        let morning = christmas().with_time(TimeOfDay::new(8, 0));
        assert_eq!(written_date(&editor, cx), Some(morning));
        click_on("date-include-time", cx);
        assert_eq!(written_date(&editor, cx), Some(christmas()));
    }

    #[gpui::test]
    fn clear_removes_the_date_and_closes(cx: &mut TestAppContext) {
        let (editor, cx, on_the_date) = page_with_a_date(cx);
        cx.simulate_click(on_the_date, Modifiers::none());
        click_on("date-clear", cx);
        assert_eq!(written_date(&editor, cx), None);
        assert!(!is_open(&editor, cx));
    }

    #[gpui::test]
    fn enter_goes_on_to_the_time_when_the_sentence_gives_none(cx: &mut TestAppContext) {
        let (editor, cx, on_the_date) = page_with_a_date(cx);
        cx.simulate_click(on_the_date, Modifiers::none());
        click_on("date-include-time", cx);
        click_on("date-day-field", cx);
        cx.simulate_input("2026-12-31");
        cx.simulate_keystrokes("enter");
        assert!(is_open(&editor, cx));
        cx.simulate_input("6pm");
        cx.simulate_keystrokes("enter");
        assert!(!is_open(&editor, cx));
        let new_year_eve = CalendarDate::new(2026, 12, 31).unwrap();
        assert_eq!(written_date(&editor, cx), Some(evening(new_year_eve)));
    }

    #[gpui::test]
    fn command_enter_applies_from_the_date_field(cx: &mut TestAppContext) {
        let (editor, cx, on_the_date) = page_with_a_date(cx);
        cx.simulate_click(on_the_date, Modifiers::none());
        click_on("date-include-time", cx);
        click_on("date-day-field", cx);
        cx.simulate_input("2026-12-31");
        cx.simulate_keystrokes("secondary-enter");
        assert!(!is_open(&editor, cx));
        let new_year_eve = CalendarDate::new(2026, 12, 31).unwrap();
        assert_eq!(
            written_date(&editor, cx),
            Some(new_year_eve.with_time(TimeOfDay::new(8, 0)))
        );
    }

    #[gpui::test]
    fn tab_switches_fields_and_text_that_is_not_a_time_is_refused(cx: &mut TestAppContext) {
        let (editor, cx, on_the_date) = page_with_a_date(cx);
        cx.simulate_click(on_the_date, Modifiers::none());
        cx.simulate_input("2026-12-25 at 6pm");
        cx.simulate_keystrokes("tab");
        cx.simulate_input("later");
        cx.simulate_keystrokes("tab enter secondary-enter");
        assert!(is_open(&editor, cx));
        assert_eq!(written_date(&editor, cx), Some(christmas()), "unchanged");
        cx.simulate_keystrokes("secondary-a");
        cx.simulate_input("18:00");
        cx.simulate_keystrokes("shift-tab enter enter");
        assert_eq!(written_date(&editor, cx), Some(evening(christmas())));
    }

    #[gpui::test]
    fn the_calendar_is_reached_and_walked_with_the_arrows(cx: &mut TestAppContext) {
        let (editor, cx, on_the_date) = page_with_a_date(cx);
        cx.simulate_click(on_the_date, Modifiers::none());
        // Into the calendar on the 25th, then a week later and a day back.
        cx.simulate_keystrokes("down down left enter");
        assert!(!is_open(&editor, cx));
        assert_eq!(written_date(&editor, cx), CalendarDate::new(2026, 12, 31));
    }

    #[gpui::test]
    fn typing_in_the_calendar_goes_back_to_the_date_field(cx: &mut TestAppContext) {
        let (editor, cx, on_the_date) = page_with_a_date(cx);
        cx.simulate_click(on_the_date, Modifiers::none());
        cx.simulate_keystrokes("down");
        cx.simulate_input("2027-01-02");
        cx.simulate_keystrokes("enter");
        assert_eq!(written_date(&editor, cx), CalendarDate::new(2027, 1, 2));
    }
}
