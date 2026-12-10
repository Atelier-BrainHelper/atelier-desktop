//! The date panel (ADR 0014): a click on a date in the text, or on a row's
//! "Date" property (ADR 0055), opens it, to change the date or remove it.
//!
//! From top to bottom: a field for the date, which understands what the
//! `@` menu does (`friday at 9am`, `dec 31`, `in 2 weeks`) and periods
//! (`dec 24 to dec 28`); fields for the time and the end when the date has
//! them; what the typed text means; the month's calendar; "Include time",
//! "End date", "Remind" (its choices unfold under it) and "Clear".
//!
//! **Mouse**: a click on a day, "Today", a switch or a reminder changes the
//! date in the page at once, one undo step each, and the panel stays open.
//! While the end field has the keyboard, a day sets the end.
//!
//! **Keyboard**: nothing changes before it is confirmed. Enter applies, or
//! goes on to the time when the date has one and the typed sentence gave
//! none; Tab goes from the date to the time, the end and the reminder,
//! where Up and Down choose; Cmd+Enter applies from anywhere; Down from a
//! date field enters the calendar, where the arrows move by day and by
//! week; an empty date field removes the date; Escape closes.
//!
//! The same panel adds a new date over selected text ("Date" in the text
//! menu): the field starts on "today", and the first change replaces the
//! selected text with the date.

use std::ops::Range;

use atelier_core::{
    CalendarDate, CalendarMonth, Caret, DocumentId, EditKind, INLINE_OBJECT_CHARACTER, PropertyId,
    Reminder, TextDate, TimeOfDay,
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
    /// Typing the end of a period.
    EndField,
    /// Choosing the reminder, its choices unfolded.
    Remind,
    /// Moving in the calendar, on this day, for the start or the end.
    Calendar { day: CalendarDate, for_end: bool },
}

/// Where the date the panel changes is kept.
enum DateTarget {
    /// A date in the page's text.
    Text {
        /// The block holding the date.
        block_index: usize,
        /// The offset of the date's character.
        offset: usize,
        /// Where the panel opens, under the date, in the window.
        position: Point<Pixels>,
        /// For a new date: the selected text it replaces. `None` once the
        /// date is in the text.
        replaced_text: Option<Range<usize>>,
    },
    /// A row's "Date" property; the panel opens under its cell.
    Cell {
        row: DocumentId,
        property: PropertyId,
        /// Whether the cell is in the side panel (see `CellEditor`).
        in_panel: bool,
    },
}

/// The date being changed.
pub(super) struct DateEditor {
    target: DateTarget,
    /// The date the panel shows: it has a time when "Include time" is on,
    /// an end when "End date" is.
    date: TextDate,
    /// The date as typed.
    date_field: TextField,
    /// The time as typed.
    time_field: TextField,
    /// The end of the period as typed.
    end_field: TextField,
    /// Takes what is typed while choosing a reminder, to ignore it.
    ignored_typing: TextField,
    /// Where the keyboard is.
    focus: PanelFocus,
    /// The month the calendar shows.
    shown_month: CalendarMonth,
}

/// What the fields of the panel mean.
#[derive(Debug, PartialEq, Eq)]
enum TypedDate {
    /// A date: it replaces the old one.
    Date(TextDate),
    /// An empty date field: the date goes.
    Removed,
    /// The date field holds something that isn't a date.
    NotADate,
    /// The time field holds something that isn't a time.
    NotATime,
    /// The end comes before the start.
    EndsBeforeStart,
}

impl DateEditor {
    /// A panel on `date`, its date field holding `typed` all selected.
    fn new(target: DateTarget, date: TextDate, typed: String) -> Self {
        Self {
            target,
            date,
            date_field: TextField::all_selected(typed),
            time_field: time_field_of(date.start),
            end_field: end_field_of(date),
            ignored_typing: TextField::default(),
            focus: PanelFocus::DateField,
            shown_month: CalendarMonth::of(date.start),
        }
    }

    /// The field that receives typing.
    pub(super) fn field(&self) -> &TextField {
        match self.focus {
            PanelFocus::TimeField => &self.time_field,
            PanelFocus::EndField => &self.end_field,
            PanelFocus::Remind => &self.ignored_typing,
            PanelFocus::DateField | PanelFocus::Calendar { .. } => &self.date_field,
        }
    }

    /// The field that receives typing, to change it.
    pub(super) fn field_mut(&mut self) -> &mut TextField {
        match self.focus {
            PanelFocus::TimeField => &mut self.time_field,
            PanelFocus::EndField => &mut self.end_field,
            PanelFocus::Remind => &mut self.ignored_typing,
            PanelFocus::DateField | PanelFocus::Calendar { .. } => &mut self.date_field,
        }
    }

    /// What the fields mean, seen from `today`. A time or an end typed with
    /// the date (`friday at 9am`, `dec 24 to dec 28`) wins over its field.
    fn typed(&self, today: CalendarDate) -> TypedDate {
        let typed_date = self.date_field.text();
        if typed_date.trim().is_empty() {
            return TypedDate::Removed;
        }
        let Some(mut date) = TextDate::parse(typed_date, today) else {
            return TypedDate::NotADate;
        };
        if date.start.time().is_none() && self.date.start.time().is_some() {
            match TimeOfDay::parse(self.time_field.text()) {
                Some(time) => date.start = date.start.with_time(Some(time)),
                None => return TypedDate::NotATime,
            }
        }
        let typed_end = self.end_field.text().trim();
        if date.end.is_none() && self.date.end.is_some() && !typed_end.is_empty() {
            match CalendarDate::parse(typed_end, today) {
                Some(end) => date.end = Some(end),
                None => return TypedDate::NotADate,
            }
        }
        if !date.is_valid() {
            return TypedDate::EndsBeforeStart;
        }
        let has_time = date.start.time().is_some();
        date.reminder = self
            .date
            .reminder
            .map(|reminder| reminder.fitting(has_time));
        TypedDate::Date(date)
    }

    /// What the fields mean, or the panel's date while they mean nothing.
    fn current(&self, today: CalendarDate) -> TextDate {
        match self.typed(today) {
            TypedDate::Date(date) => date,
            _ => self.date,
        }
    }

    /// Takes `date` as the panel's date: the fields write it out, and the
    /// calendar shows its start's month.
    fn show(&mut self, date: TextDate) {
        self.date = date;
        self.date_field = TextField::all_selected(date.start.with_time(None).to_string());
        self.time_field = time_field_of(date.start);
        self.end_field = end_field_of(date);
        self.shown_month = CalendarMonth::of(date.start);
    }

    /// Puts the keyboard in `focus`, a field's text all selected so typing
    /// replaces it.
    fn focus_on(&mut self, focus: PanelFocus) {
        self.focus = focus;
        let field = self.field_mut();
        *field = TextField::all_selected(field.text().to_string());
    }

    /// Where Tab goes from one place to the next, in the order drawn.
    fn tab_order(&self) -> Vec<PanelFocus> {
        let mut order = vec![PanelFocus::DateField];
        if self.date.start.time().is_some() {
            order.push(PanelFocus::TimeField);
        }
        if self.date.end.is_some() {
            order.push(PanelFocus::EndField);
        }
        order.push(PanelFocus::Remind);
        order
    }
}

/// `date` with `day` picked in the calendar, as its start or its end. A day
/// that would turn the period backwards becomes both its ends.
fn with_day(date: TextDate, day: CalendarDate, for_end: bool) -> TextDate {
    let mut picked = date;
    if for_end {
        picked.end = Some(day);
    } else {
        picked.start = day.with_time(date.start.time());
    }
    if !picked.is_valid() {
        picked.start = day.with_time(date.start.time());
        picked.end = Some(day);
    }
    picked
}

/// The end field of a date: its end written out, empty without one.
fn end_field_of(date: TextDate) -> TextField {
    TextField::all_selected(date.end.map(|end| end.to_string()).unwrap_or_default())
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
        let typed = date.start.with_time(None).to_string();
        let target = DateTarget::Text {
            block_index,
            offset,
            position,
            replaced_text: None,
        };
        self.date_editor = Some(DateEditor::new(target, date, typed));
        cx.notify();
    }

    /// A click on a "Date" cell: opens the panel on the row's date, or on
    /// "today" for an empty cell, which stays empty until something is
    /// chosen or confirmed.
    pub(super) fn open_cell_date_editor(
        &mut self,
        row: DocumentId,
        property: PropertyId,
        cx: &mut Context<Self>,
    ) {
        let current = self
            .shown_value(row, property)
            .and_then(|value| value.date());
        let typed = current.map_or_else(
            || "today".to_string(),
            |date| date.start.with_time(None).to_string(),
        );
        let date = current.unwrap_or_else(|| self.today.into());
        let target = DateTarget::Cell {
            row,
            property,
            in_panel: self.panel_in_place,
        };
        self.slash_menu = None;
        self.date_editor = Some(DateEditor::new(target, date, typed));
        cx.notify();
    }

    /// Whether the panel is open on this cell, in the pane in place.
    pub(super) fn is_editing_date_cell(&self, row: DocumentId, property: PropertyId) -> bool {
        self.date_editor.as_ref().is_some_and(|date_editor| {
            matches!(
                date_editor.target,
                DateTarget::Cell { row: edited_row, property: edited, in_panel }
                    if edited_row == row
                        && edited == property
                        && in_panel == self.panel_in_place
            )
        })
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
        let today = self.today.into();
        let target = DateTarget::Text {
            block_index,
            offset,
            position,
            replaced_text: Some(selected_range),
        };
        self.date_editor = Some(DateEditor::new(target, today, typed));
        cx.notify();
    }

    /// Writes `new_date` where the date is kept (`None` removes it), as one
    /// undo step. Does nothing when it already says so.
    fn write_date(&mut self, new_date: Option<TextDate>) {
        let Some(date_editor) = &mut self.date_editor else {
            return;
        };
        let (block_index, offset, replaced_text) = match &mut date_editor.target {
            &mut DateTarget::Cell { row, property, .. } => {
                return self.write_cell_date(row, property, new_date);
            }
            DateTarget::Text {
                block_index,
                offset,
                replaced_text,
                ..
            } => (*block_index, *offset, replaced_text),
        };
        if let Some(range) = replaced_text.clone() {
            // No date yet: removing leaves the selected text as it was.
            let Some(new_date) = new_date else {
                return;
            };
            *replaced_text = None;
            self.start_undo_step(EditKind::Other);
            self.edit_page(|page| {
                let start = page.replace_text(block_index, range, "")?;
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

    /// Writes `new_date` in a row's "Date" property.
    fn write_cell_date(
        &mut self,
        row: DocumentId,
        property: PropertyId,
        new_date: Option<TextDate>,
    ) {
        let current = self
            .shown_value(row, property)
            .and_then(|value| value.date());
        if current == new_date {
            return;
        }
        self.start_undo_step(EditKind::Other);
        let result = match new_date {
            Some(date) => self
                .workspace
                .set_property_value(row, property, date.into()),
            None => self.workspace.clear_property_value(row, property),
        };
        if let Err(error) = result {
            self.show_notice(error.to_string());
        }
    }

    /// Writes `new_date`, closes the panel and, for a date in the text, puts
    /// the cursor right after it (where it was, once removed).
    fn write_date_and_close(&mut self, new_date: Option<TextDate>, cx: &mut Context<Self>) {
        let was_never_written = new_date.is_none()
            && self.date_editor.as_ref().is_some_and(|date_editor| {
                matches!(
                    date_editor.target,
                    DateTarget::Text {
                        replaced_text: Some(_),
                        ..
                    }
                )
            });
        self.write_date(new_date);
        let Some(date_editor) = self.date_editor.take() else {
            return;
        };
        cx.notify();
        let DateTarget::Text {
            block_index,
            offset,
            ..
        } = date_editor.target
        else {
            return;
        };
        if was_never_written {
            return;
        }
        let after_date = match new_date {
            Some(_) => offset + INLINE_OBJECT_CHARACTER.len_utf8(),
            None => offset,
        };
        self.set_caret(Caret::new(block_index, after_date), cx);
    }

    /// Enter in the panel. Text that isn't a date or a time keeps it open.
    pub(super) fn date_panel_enter(&mut self, cx: &mut Context<Self>) {
        let today = self.today;
        let Some(date_editor) = &mut self.date_editor else {
            return;
        };
        match date_editor.focus {
            PanelFocus::Calendar { day, for_end } => {
                let date = with_day(date_editor.current(today), day, for_end);
                date_editor.show(date);
                if date.start.time().is_some() && !for_end {
                    date_editor.focus_on(PanelFocus::TimeField);
                    cx.notify();
                } else {
                    self.write_date_and_close(Some(date), cx);
                }
            }
            PanelFocus::DateField => match date_editor.typed(today) {
                TypedDate::Date(date) => {
                    let sentence = date_editor.date_field.text();
                    let gave_a_time = TextDate::parse(sentence, today)
                        .is_some_and(|typed| typed.start.time().is_some());
                    if date.start.time().is_some() && !gave_a_time {
                        date_editor.show(date);
                        date_editor.focus_on(PanelFocus::TimeField);
                        cx.notify();
                    } else {
                        self.write_date_and_close(Some(date), cx);
                    }
                }
                TypedDate::Removed => self.write_date_and_close(None, cx),
                TypedDate::NotADate | TypedDate::NotATime | TypedDate::EndsBeforeStart => {}
            },
            PanelFocus::TimeField | PanelFocus::EndField | PanelFocus::Remind => {
                self.confirm_date_panel(cx);
            }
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
            (PanelFocus::Calendar { day, for_end }, _) => {
                Some(with_day(date_editor.current(self.today), day, for_end))
            }
            (_, TypedDate::Date(date)) => Some(date),
            (_, TypedDate::Removed) => None,
            (_, TypedDate::NotADate | TypedDate::NotATime | TypedDate::EndsBeforeStart) => {
                return;
            }
        };
        self.write_date_and_close(new_date, cx);
    }

    /// Tab and Shift+Tab: to the next or previous place, once the fields
    /// make sense. Returns `false` when the panel isn't open.
    pub(super) fn date_panel_tab(&mut self, forward: bool, cx: &mut Context<Self>) -> bool {
        let today = self.today;
        let Some(date_editor) = &mut self.date_editor else {
            return false;
        };
        if let PanelFocus::Calendar { .. } = date_editor.focus {
            date_editor.focus_on(PanelFocus::DateField);
        } else if let TypedDate::Date(date) = date_editor.typed(today) {
            date_editor.show(date);
            let order = date_editor.tab_order();
            let current = order
                .iter()
                .position(|&place| place == date_editor.focus)
                .unwrap_or(0);
            let step = if forward { 1 } else { order.len() - 1 };
            date_editor.focus_on(order[(current + step) % order.len()]);
        }
        cx.notify();
        true
    }

    /// The arrows, `days` apart in the calendar's terms: Down (7) from a
    /// date field enters the calendar, where they move; on the reminder, Up
    /// and Down choose. Returns `false` when the key is for a field.
    pub(super) fn move_in_date_calendar(&mut self, days: i64, cx: &mut Context<Self>) -> bool {
        let today = self.today;
        let Some(date_editor) = &mut self.date_editor else {
            return false;
        };
        let (day, for_end) = match date_editor.focus {
            PanelFocus::Calendar { day, for_end } => (day.add_days(days).unwrap_or(day), for_end),
            PanelFocus::DateField if days == 7 => {
                (date_editor.current(today).start.with_time(None), false)
            }
            PanelFocus::EndField if days == 7 => {
                let date = date_editor.current(today);
                (date.end.unwrap_or(date.start).with_time(None), true)
            }
            PanelFocus::Remind => {
                // Left and Right have nothing to do here.
                if days.abs() == 7 {
                    let date = date_editor.current(today);
                    let reminder = next_reminder(date, days > 0);
                    date_editor.date.reminder = reminder;
                    cx.notify();
                }
                return true;
            }
            PanelFocus::DateField | PanelFocus::TimeField | PanelFocus::EndField => return false,
        };
        date_editor.focus = PanelFocus::Calendar { day, for_end };
        date_editor.shown_month = CalendarMonth::of(day);
        cx.notify();
        true
    }

    /// Typing or deleting while in the calendar goes back to the date
    /// field.
    pub(super) fn date_panel_before_typing(&mut self) {
        if let Some(date_editor) = &mut self.date_editor
            && matches!(date_editor.focus, PanelFocus::Calendar { .. })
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
            date_editor.shown_month = CalendarMonth::of(date.start);
        }
    }

    /// A click in the panel that changes the date: `change` gets what the
    /// panel holds (a time typed and not confirmed yet comes along), the
    /// page is written at once, and the keyboard goes to `focus`.
    fn change_date(
        &mut self,
        change: impl FnOnce(TextDate) -> TextDate,
        focus: PanelFocus,
        cx: &mut Context<Self>,
    ) {
        let today = self.today;
        let Some(date_editor) = &mut self.date_editor else {
            return;
        };
        let date = change(date_editor.current(today));
        date_editor.show(date);
        date_editor.focus_on(focus);
        self.write_date(Some(date));
        cx.notify();
    }

    /// A click on a day of the calendar, or on "Today": the start moves
    /// there, keeping its time, or the end when its field has the keyboard.
    fn pick_day(&mut self, day: CalendarDate, cx: &mut Context<Self>) {
        let for_end = self
            .date_editor
            .as_ref()
            .is_some_and(|date_editor| date_editor.focus == PanelFocus::EndField);
        let focus = if for_end {
            PanelFocus::EndField
        } else {
            PanelFocus::DateField
        };
        self.change_date(|date| with_day(date, day, for_end), focus, cx);
    }

    /// "Include time": a time is added at the workspace's default reminder
    /// time, or taken away.
    fn toggle_include_time(&mut self, cx: &mut Context<Self>) {
        let default_time = self.workspace.settings().default_reminder_time;
        let adds_time = self
            .date_editor
            .as_ref()
            .is_some_and(|date_editor| date_editor.date.start.time().is_none());
        let focus = if adds_time {
            PanelFocus::TimeField
        } else {
            PanelFocus::DateField
        };
        self.change_date(
            |mut date| {
                date.start = date.start.with_time(adds_time.then_some(default_time));
                date.reminder = date.reminder.map(|reminder| reminder.fitting(adds_time));
                // A period within one day may now end before it starts.
                if !date.is_valid() {
                    date.end = date.end.map(|end| end.with_time(None));
                }
                date
            },
            focus,
            cx,
        );
    }

    /// "End date": the date becomes a period ending the day it starts, or
    /// loses its end.
    fn toggle_end_date(&mut self, cx: &mut Context<Self>) {
        let adds_end = self
            .date_editor
            .as_ref()
            .is_some_and(|date_editor| date_editor.date.end.is_none());
        let focus = if adds_end {
            PanelFocus::EndField
        } else {
            PanelFocus::DateField
        };
        self.change_date(
            |mut date| {
                date.end = adds_end.then(|| date.start.with_time(None));
                date
            },
            focus,
            cx,
        );
    }

    /// A click on one of the reminder's choices.
    fn choose_reminder(&mut self, reminder: Option<Reminder>, cx: &mut Context<Self>) {
        self.change_date(
            |date| TextDate { reminder, ..date },
            PanelFocus::DateField,
            cx,
        );
    }

    /// A click on "Remind": its choices unfold, or fold again.
    fn toggle_reminder_choices(&mut self, cx: &mut Context<Self>) {
        if let Some(date_editor) = &mut self.date_editor {
            date_editor.focus_on(match date_editor.focus {
                PanelFocus::Remind => PanelFocus::DateField,
                _ => PanelFocus::Remind,
            });
            cx.notify();
        }
    }

    /// The arrows above the calendar: another month, the date unchanged.
    fn show_month(&mut self, month: Option<CalendarMonth>, cx: &mut Context<Self>) {
        if let (Some(date_editor), Some(month)) = (&mut self.date_editor, month) {
            date_editor.shown_month = month;
            cx.notify();
        }
    }

    /// Puts the keyboard of the open panel on the time.
    pub(super) fn focus_date_panel_time(&mut self) {
        if let Some(date_editor) = &mut self.date_editor {
            date_editor.focus_on(PanelFocus::TimeField);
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
    pub(super) fn render_date_panel(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let date_editor = self.date_editor.as_ref()?;
        let meaning = match date_editor.typed(self.today) {
            TypedDate::Date(date) => date.label(self.today),
            TypedDate::Removed => "Enter removes the date".to_string(),
            TypedDate::NotADate => "Not a date".to_string(),
            TypedDate::NotATime => "Not a time".to_string(),
            TypedDate::EndsBeforeStart => "The end is before the start".to_string(),
        };
        let has_time = date_editor.date.start.time().is_some();
        let has_end = date_editor.date.end.is_some();
        let date_field = self.render_panel_field(PanelFocus::DateField, cx)?;
        let time_field = has_time
            .then(|| self.render_panel_field(PanelFocus::TimeField, cx))
            .flatten();
        let end_field = has_end
            .then(|| self.render_panel_field(PanelFocus::EndField, cx))
            .flatten();

        let include_time = menu::button(
            "date-include-time",
            "icons/clock.svg",
            "Include time",
            tick(has_time),
            cx,
        )
        .debug_selector(|| "date-include-time".to_string())
        .on_click(cx.listener(|editor, _, _, cx| editor.toggle_include_time(cx)));
        let end_date = menu::button(
            "date-end",
            "icons/calendar.svg",
            "End date",
            tick(has_end),
            cx,
        )
        .debug_selector(|| "date-end".to_string())
        .on_click(cx.listener(|editor, _, _, cx| editor.toggle_end_date(cx)));
        let reminder_name = date_editor
            .date
            .reminder
            .map_or("None", |reminder| reminder.label(has_time));
        let remind = menu::button(
            "date-remind",
            "icons/clock.svg",
            "Remind",
            Shortcut::Hint(reminder_name),
            cx,
        )
        .debug_selector(|| "date-remind".to_string())
        .on_click(cx.listener(|editor, _, _, cx| editor.toggle_reminder_choices(cx)));
        let reminder_choices = (date_editor.focus == PanelFocus::Remind)
            .then(|| self.render_reminder_choices(date_editor.date, cx));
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
                    .children(end_field)
                    .child(menu::title(meaning, cx)),
            )
            .child(self.render_calendar(date_editor, cx))
            .child(menu::separator(cx))
            .child(
                menu::group()
                    .child(self.with_menu_hover(include_time, ("date-editor", 0), cx))
                    .child(self.with_menu_hover(end_date, ("date-editor", 1), cx))
                    .child(self.with_menu_hover(remind, ("date-editor", 2), cx))
                    .children(reminder_choices)
                    .child(self.with_menu_hover(clear, ("date-editor", 3), cx)),
            );
        Some(menu::fade_in("date-editor-fade", panel).into_any_element())
    }

    /// The panel of a date in the text, drawn over the window. A cell draws
    /// its own, under it (see [`Editor::render_date_panel`]).
    pub(super) fn render_date_editor(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let DateTarget::Text { position, .. } = self.date_editor.as_ref()?.target else {
            return None;
        };
        let panel = self.render_date_panel(cx)?;
        Some(menu::at_position(position, panel).into_any_element())
    }

    /// The date or the time field. Only the one with the keyboard shows its
    /// cursor; a click gives the keyboard to the other.
    fn render_panel_field(&self, which: PanelFocus, cx: &mut Context<Self>) -> Option<AnyElement> {
        let date_editor = self.date_editor.as_ref()?;
        let (field, name, placeholder) = match which {
            PanelFocus::TimeField => (&date_editor.time_field, "date-time-field", "9:00 AM"),
            PanelFocus::EndField => (&date_editor.end_field, "date-end-field", "End date"),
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

    /// "None" and the reminders `date` can have, under "Remind".
    fn render_reminder_choices(&self, date: TextDate, cx: &mut Context<Self>) -> Div {
        let has_time = date.start.time().is_some();
        let choices =
            reminder_options(has_time)
                .into_iter()
                .enumerate()
                .map(|(index, reminder)| {
                    let name = reminder.map_or("None", |reminder| reminder.label(has_time));
                    let choice = menu::button_with_content(
                        ("date-reminder", index),
                        div()
                            .pl(px(theme::MENU_ICON_SIZE + theme::MENU_ICON_GAP))
                            .child(name),
                        tick(date.reminder == reminder),
                        cx,
                    )
                    .debug_selector(move || format!("date-reminder-{index}"))
                    .on_click(cx.listener(move |editor, _, _, cx| {
                        editor.choose_reminder(reminder, cx);
                    }));
                    self.with_menu_hover(choice, ("date-editor", 10 + index), cx)
                });
        menu::group().children(choices)
    }

    /// The month's heading with its arrows and "Today", then its weeks.
    fn render_calendar(&self, date_editor: &DateEditor, cx: &mut Context<Self>) -> Div {
        let month = date_editor.shown_month;
        let date = date_editor.current(self.today);
        let selected = date.start.with_time(None);
        let selected_end = date.end.map(|end| end.with_time(None));
        let highlighted = match date_editor.focus {
            PanelFocus::Calendar { day, .. } => Some(day),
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
                    .when(
                        selected_end.is_some_and(|end| day > selected && day < end),
                        |cell| cell.bg(palette.hover),
                    )
                    .when(day == selected || Some(day) == selected_end, |cell| {
                        cell.bg(palette.cta).text_color(palette.cta_text)
                    })
                    .when(day != selected && Some(day) != selected_end, |cell| {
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

/// The tick of a line that is on.
fn tick(is_on: bool) -> Shortcut {
    if is_on {
        Shortcut::Hint("✓")
    } else {
        Shortcut::None
    }
}

/// "None", then the reminders a date can have.
fn reminder_options(has_time: bool) -> Vec<Option<Reminder>> {
    std::iter::once(None)
        .chain(Reminder::choices(has_time).iter().copied().map(Some))
        .collect()
}

/// The reminder after the one of `date` (before it when not `down`), going
/// round.
fn next_reminder(date: TextDate, down: bool) -> Option<Reminder> {
    let options = reminder_options(date.start.time().is_some());
    let current = options
        .iter()
        .position(|&option| option == date.reminder)
        .unwrap_or(0);
    let step = if down { 1 } else { options.len() - 1 };
    options[(current + step) % options.len()]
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
            [TextMark::new(
                4..7,
                TextStyle::Date {
                    date: new_year_eve.into()
                }
            )]
        );
        editor.read_with(cx, |editor, _| {
            assert!(editor.date_editor.is_none());
            assert_eq!(editor.pane.caret, Caret::new(1, 7));
        });
        cx.simulate_keystrokes("secondary-z");
        assert_eq!(
            marks(&editor, cx),
            [TextMark::new(
                4..7,
                TextStyle::Date {
                    date: christmas().into()
                }
            )],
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
            [TextMark::new(
                4..7,
                TextStyle::Date {
                    date: christmas().into()
                }
            )]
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
            editor.page().date_at(1, 4).map(|(_, date)| date.start)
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

    fn written(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> TextDate {
        editor.read_with(cx, |editor, _| editor.page().date_at(1, 4).unwrap().1)
    }

    #[gpui::test]
    fn end_date_makes_a_period_and_a_day_sets_its_end(cx: &mut TestAppContext) {
        let (editor, cx, on_the_date) = page_with_a_date(cx);
        cx.simulate_click(on_the_date, Modifiers::none());
        click_on("date-end", cx);
        click_on("date-day-2026-12-28", cx);
        assert_eq!(written(&editor, cx).start, christmas());
        assert_eq!(written(&editor, cx).end, CalendarDate::new(2026, 12, 28));
        click_on("date-end", cx);
        assert_eq!(written(&editor, cx).end, None);
    }

    #[gpui::test]
    fn a_typed_period_fills_both_ends(cx: &mut TestAppContext) {
        let (editor, cx, on_the_date) = page_with_a_date(cx);
        cx.simulate_click(on_the_date, Modifiers::none());
        cx.simulate_input("2026-12-28 to 2026-12-24");
        cx.simulate_keystrokes("enter");
        assert!(is_open(&editor, cx), "backwards");
        cx.simulate_keystrokes("secondary-a");
        cx.simulate_input("2026-12-24 to 2026-12-28");
        cx.simulate_keystrokes("enter");
        assert_eq!(
            written(&editor, cx).start,
            CalendarDate::new(2026, 12, 24).unwrap()
        );
        assert_eq!(written(&editor, cx).end, CalendarDate::new(2026, 12, 28));
    }

    #[gpui::test]
    fn a_click_on_a_reminder_sets_it(cx: &mut TestAppContext) {
        let (editor, cx, on_the_date) = page_with_a_date(cx);
        cx.simulate_click(on_the_date, Modifiers::none());
        click_on("date-remind", cx);
        // Without a time: None, On the day, 1 day before.
        click_on("date-reminder-2", cx);
        assert_eq!(written(&editor, cx).reminder, Some(Reminder::OneDayBefore));
        assert!(is_open(&editor, cx));
    }

    #[gpui::test]
    fn a_reminder_is_chosen_from_the_keyboard(cx: &mut TestAppContext) {
        let (editor, cx, on_the_date) = page_with_a_date(cx);
        cx.simulate_click(on_the_date, Modifiers::none());
        cx.simulate_keystrokes("tab down");
        cx.simulate_input("ignored");
        cx.simulate_keystrokes("backspace");
        assert_eq!(written(&editor, cx).reminder, None, "not confirmed yet");
        cx.simulate_keystrokes("enter");
        assert_eq!(written(&editor, cx).reminder, Some(Reminder::AtTime));
        assert_eq!(written(&editor, cx).start, christmas());
    }
}
