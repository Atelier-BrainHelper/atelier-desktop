//! Filtering a database view from the interface (ADR 0008). The core
//! decides which rows pass (`FilterCondition::matches`); this module lets
//! the user choose the filters and shows which ones are on.
//!
//! - The view menu's "Filter" page lists the view's filters; a click opens
//!   one, "×" removes it. Under them, "Add a filter" lists the properties.
//! - A filter's page lists the conditions that fit its property's type
//!   ("Contains", ">", "Is any of"…), then what it looks for: a text or
//!   number field, or the property's options to tick. "Delete filter" at
//!   the bottom.
//! - The property menu's "Filter" adds a filter on that property and opens
//!   its page.
//! - Under the view tabs, one chip per filter sums it up ("Status: Done");
//!   a click opens its page.
//!
//! While the user types a filter's text or number, the table already shows
//! the result: the rows come from a draft of the view
//! ([`Editor::filter_draft_view`]). The typed value is saved once, as one
//! undo step, when its page is left (back, Enter, Escape, a click
//! outside). Every other change is one undo step at once.
//!
//! A date filter's day is typed like a date after `@` (`dec 25`, `friday`);
//! `today`, `tomorrow` and `yesterday` stay relative (see `DateTarget`).
//!
//! The created and last edited times can't be filtered yet: pages don't
//! keep their dates, so the menus leave them out.

use atelier_core::{
    CalendarDate, Database, DateTarget, EditKind, Filter, FilterCondition, Property, PropertyType,
    SelectOptionId, View, ViewId, ViewsOwner,
};
use gpui::{AnyElement, Context, div, prelude::*, px};

use super::Editor;
use super::cell_editing::options_of;
use super::menu::{self, Shortcut};
use super::table::{option_pill, property_icon_of};
use super::text_field::TextField;
use super::view_menu::{PropertyReturn, ViewMenu, ViewMenuPage};
use super::view_sorts::view_setting_chip;
use crate::theme;

/// Whether the menus offer to filter a property of this type: every type
/// but the times, which have no value yet.
pub(super) fn is_filterable(kind: &PropertyType) -> bool {
    !matches!(
        kind,
        PropertyType::CreatedTime | PropertyType::LastEditedTime
    )
}

/// The condition a new filter on a property of this type starts with, not
/// filled in yet: it hides nothing until the user says what to look for.
fn default_condition(kind: &PropertyType) -> FilterCondition {
    match kind {
        PropertyType::Number { .. } => FilterCondition::NumberEquals(None),
        PropertyType::Select { .. }
        | PropertyType::MultiSelect { .. }
        | PropertyType::Status { .. } => FilterCondition::IsAnyOf(Vec::new()),
        PropertyType::Checkbox => FilterCondition::IsChecked(true),
        PropertyType::Date => FilterCondition::DateIs(None),
        _ => FilterCondition::TextContains(String::new()),
    }
}

/// The conditions a filter's page offers, one line each. Choosing one
/// keeps what the filter looked for when it can (see [`with_choice`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ConditionChoice {
    Contains,
    DoesNotContain,
    Is,
    Equals,
    GreaterThan,
    LessThan,
    IsAnyOf,
    IsNoneOf,
    IsEmpty,
    IsNotEmpty,
    IsChecked,
    IsNotChecked,
    DateIs,
    DateBefore,
    DateAfter,
    DateOnOrBefore,
    DateOnOrAfter,
}

/// The conditions offered for a property of this type, in menu order.
fn choices_for(kind: &PropertyType) -> &'static [ConditionChoice] {
    use ConditionChoice::*;
    match kind {
        PropertyType::Number { .. } => &[Equals, GreaterThan, LessThan, IsEmpty, IsNotEmpty],
        PropertyType::Select { .. }
        | PropertyType::MultiSelect { .. }
        | PropertyType::Status { .. } => &[IsAnyOf, IsNoneOf, IsEmpty, IsNotEmpty],
        PropertyType::Checkbox => &[IsChecked, IsNotChecked],
        PropertyType::Date => &[
            DateIs,
            DateBefore,
            DateAfter,
            DateOnOrBefore,
            DateOnOrAfter,
            IsEmpty,
            IsNotEmpty,
        ],
        _ => &[Contains, DoesNotContain, Is, IsEmpty, IsNotEmpty],
    }
}

/// The line a condition is on.
fn choice_of(condition: &FilterCondition) -> ConditionChoice {
    match condition {
        FilterCondition::TextContains(_) => ConditionChoice::Contains,
        FilterCondition::TextDoesNotContain(_) => ConditionChoice::DoesNotContain,
        FilterCondition::TextIs(_) => ConditionChoice::Is,
        FilterCondition::NumberEquals(_) => ConditionChoice::Equals,
        FilterCondition::NumberGreaterThan(_) => ConditionChoice::GreaterThan,
        FilterCondition::NumberLessThan(_) => ConditionChoice::LessThan,
        FilterCondition::IsAnyOf(_) => ConditionChoice::IsAnyOf,
        FilterCondition::IsNoneOf(_) => ConditionChoice::IsNoneOf,
        FilterCondition::IsEmpty => ConditionChoice::IsEmpty,
        FilterCondition::IsNotEmpty => ConditionChoice::IsNotEmpty,
        FilterCondition::IsChecked(true) => ConditionChoice::IsChecked,
        FilterCondition::IsChecked(false) => ConditionChoice::IsNotChecked,
        FilterCondition::DateIs(_) => ConditionChoice::DateIs,
        FilterCondition::DateBefore(_) => ConditionChoice::DateBefore,
        FilterCondition::DateAfter(_) => ConditionChoice::DateAfter,
        FilterCondition::DateOnOrBefore(_) => ConditionChoice::DateOnOrBefore,
        FilterCondition::DateOnOrAfter(_) => ConditionChoice::DateOnOrAfter,
    }
}

/// The label of a condition's line.
fn choice_label(choice: ConditionChoice) -> &'static str {
    match choice {
        ConditionChoice::Contains => "Contains",
        ConditionChoice::DoesNotContain => "Does not contain",
        ConditionChoice::Is => "Is",
        ConditionChoice::Equals => "=",
        ConditionChoice::GreaterThan => ">",
        ConditionChoice::LessThan => "<",
        ConditionChoice::IsAnyOf => "Is any of",
        ConditionChoice::IsNoneOf => "Is none of",
        ConditionChoice::IsEmpty => "Is empty",
        ConditionChoice::IsNotEmpty => "Is not empty",
        ConditionChoice::IsChecked => "Is checked",
        ConditionChoice::IsNotChecked => "Is not checked",
        ConditionChoice::DateIs => "Is",
        ConditionChoice::DateBefore => "Is before",
        ConditionChoice::DateAfter => "Is after",
        ConditionChoice::DateOnOrBefore => "Is on or before",
        ConditionChoice::DateOnOrAfter => "Is on or after",
    }
}

/// The condition of a line, keeping what `previous` looked for when it can:
/// the text from one text condition to another, the number between number
/// conditions, the options between "any of" and "none of".
fn with_choice(choice: ConditionChoice, previous: &FilterCondition) -> FilterCondition {
    let text = match previous {
        FilterCondition::TextIs(text)
        | FilterCondition::TextContains(text)
        | FilterCondition::TextDoesNotContain(text) => text.clone(),
        _ => String::new(),
    };
    let number = match previous {
        FilterCondition::NumberEquals(number)
        | FilterCondition::NumberGreaterThan(number)
        | FilterCondition::NumberLessThan(number) => *number,
        _ => None,
    };
    let target = match previous {
        FilterCondition::DateIs(target)
        | FilterCondition::DateBefore(target)
        | FilterCondition::DateAfter(target)
        | FilterCondition::DateOnOrBefore(target)
        | FilterCondition::DateOnOrAfter(target) => *target,
        _ => None,
    };
    let options = match previous {
        FilterCondition::IsAnyOf(options) | FilterCondition::IsNoneOf(options) => options.clone(),
        _ => Vec::new(),
    };
    match choice {
        ConditionChoice::Contains => FilterCondition::TextContains(text),
        ConditionChoice::DoesNotContain => FilterCondition::TextDoesNotContain(text),
        ConditionChoice::Is => FilterCondition::TextIs(text),
        ConditionChoice::Equals => FilterCondition::NumberEquals(number),
        ConditionChoice::GreaterThan => FilterCondition::NumberGreaterThan(number),
        ConditionChoice::LessThan => FilterCondition::NumberLessThan(number),
        ConditionChoice::IsAnyOf => FilterCondition::IsAnyOf(options),
        ConditionChoice::IsNoneOf => FilterCondition::IsNoneOf(options),
        ConditionChoice::IsEmpty => FilterCondition::IsEmpty,
        ConditionChoice::IsNotEmpty => FilterCondition::IsNotEmpty,
        ConditionChoice::IsChecked => FilterCondition::IsChecked(true),
        ConditionChoice::IsNotChecked => FilterCondition::IsChecked(false),
        ConditionChoice::DateIs => FilterCondition::DateIs(target),
        ConditionChoice::DateBefore => FilterCondition::DateBefore(target),
        ConditionChoice::DateAfter => FilterCondition::DateAfter(target),
        ConditionChoice::DateOnOrBefore => FilterCondition::DateOnOrBefore(target),
        ConditionChoice::DateOnOrAfter => FilterCondition::DateOnOrAfter(target),
    }
}

/// Whether a condition looks for a typed text, number or day.
fn takes_typed_value(condition: &FilterCondition) -> bool {
    matches!(
        condition,
        FilterCondition::TextIs(_)
            | FilterCondition::TextContains(_)
            | FilterCondition::TextDoesNotContain(_)
            | FilterCondition::NumberEquals(_)
            | FilterCondition::NumberGreaterThan(_)
            | FilterCondition::NumberLessThan(_)
            | FilterCondition::DateIs(_)
            | FilterCondition::DateBefore(_)
            | FilterCondition::DateAfter(_)
            | FilterCondition::DateOnOrBefore(_)
            | FilterCondition::DateOnOrAfter(_)
    )
}

/// The day a date condition looks for, `None` for other conditions (and
/// for a date condition not filled in).
fn date_target(condition: &FilterCondition) -> Option<DateTarget> {
    match condition {
        FilterCondition::DateIs(target)
        | FilterCondition::DateBefore(target)
        | FilterCondition::DateAfter(target)
        | FilterCondition::DateOnOrBefore(target)
        | FilterCondition::DateOnOrAfter(target) => *target,
        _ => None,
    }
}

/// The text or number a condition looks for, as the field shows it.
fn typed_value(condition: &FilterCondition) -> String {
    match condition {
        FilterCondition::TextIs(text)
        | FilterCondition::TextContains(text)
        | FilterCondition::TextDoesNotContain(text) => text.clone(),
        FilterCondition::NumberEquals(Some(number))
        | FilterCondition::NumberGreaterThan(Some(number))
        | FilterCondition::NumberLessThan(Some(number)) => number.to_string(),
        _ => date_target(condition).map_or_else(String::new, DateTarget::editing_text),
    }
}

/// The condition looking for `typed` instead. A number or a day that
/// can't be read (or nothing typed) leaves the condition not filled in.
/// `today`, `tomorrow` and `yesterday` stay relative.
fn with_typed_value(condition: &FilterCondition, typed: &str) -> FilterCondition {
    let number = parse_number(typed);
    let target = DateTarget::parse(typed, CalendarDate::today());
    match condition {
        FilterCondition::TextIs(_) => FilterCondition::TextIs(typed.to_string()),
        FilterCondition::TextContains(_) => FilterCondition::TextContains(typed.to_string()),
        FilterCondition::TextDoesNotContain(_) => {
            FilterCondition::TextDoesNotContain(typed.to_string())
        }
        FilterCondition::NumberEquals(_) => FilterCondition::NumberEquals(number),
        FilterCondition::NumberGreaterThan(_) => FilterCondition::NumberGreaterThan(number),
        FilterCondition::NumberLessThan(_) => FilterCondition::NumberLessThan(number),
        FilterCondition::DateIs(_) => FilterCondition::DateIs(target),
        FilterCondition::DateBefore(_) => FilterCondition::DateBefore(target),
        FilterCondition::DateAfter(_) => FilterCondition::DateAfter(target),
        FilterCondition::DateOnOrBefore(_) => FilterCondition::DateOnOrBefore(target),
        FilterCondition::DateOnOrAfter(_) => FilterCondition::DateOnOrAfter(target),
        other => other.clone(),
    }
}

/// A typed number: spaces around it are ignored and a decimal comma is
/// read as a point ("2,5" is 2.5), as French keyboards type it. `None` if
/// it isn't a finite number.
fn parse_number(typed: &str) -> Option<f64> {
    typed
        .trim()
        .replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|number| number.is_finite())
}

/// A filter summed up for its chip and its line in the "Filter" page:
/// "Status: Done, In progress", "Price: > 10", or the property's name alone
/// while the condition is not filled in.
fn filter_summary(property: &Property, condition: &FilterCondition) -> String {
    let option_names = |options: &[SelectOptionId]| -> String {
        options_of(&property.kind)
            .into_iter()
            .filter(|(id, _, _)| options.contains(id))
            .map(|(_, name, _)| name)
            .collect::<Vec<_>>()
            .join(", ")
    };
    let wanted = match condition {
        FilterCondition::TextContains(text) => quoted("contains", text),
        FilterCondition::TextDoesNotContain(text) => quoted("does not contain", text),
        FilterCondition::TextIs(text) => quoted("is", text),
        FilterCondition::NumberEquals(number) => number.map(|number| format!("= {number}")),
        FilterCondition::NumberGreaterThan(number) => number.map(|number| format!("> {number}")),
        FilterCondition::NumberLessThan(number) => number.map(|number| format!("< {number}")),
        FilterCondition::IsAnyOf(options) => {
            Some(option_names(options)).filter(|names| !names.is_empty())
        }
        FilterCondition::IsNoneOf(options) => Some(option_names(options))
            .filter(|names| !names.is_empty())
            .map(|names| format!("not {names}")),
        FilterCondition::IsEmpty => Some("is empty".to_string()),
        FilterCondition::IsNotEmpty => Some("is not empty".to_string()),
        FilterCondition::IsChecked(true) => Some("checked".to_string()),
        FilterCondition::IsChecked(false) => Some("not checked".to_string()),
        FilterCondition::DateIs(target) => dated("is", *target),
        FilterCondition::DateBefore(target) => dated("before", *target),
        FilterCondition::DateAfter(target) => dated("after", *target),
        FilterCondition::DateOnOrBefore(target) => dated("on or before", *target),
        FilterCondition::DateOnOrAfter(target) => dated("on or after", *target),
    };
    match wanted {
        Some(wanted) => format!("{}: {wanted}", property.name),
        None => property.name.clone(),
    }
}

/// "before today", or `None` without a day (the condition is not filled
/// in).
fn dated(verb: &str, target: Option<DateTarget>) -> Option<String> {
    target.map(|target| format!("{verb} {}", target.label(CalendarDate::today())))
}

/// "contains dune", or `None` for a blank text (the condition is not
/// filled in).
fn quoted(verb: &str, text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| format!("{verb} {text}"))
}

impl Editor {
    // --- The filter being typed ---------------------------------------------

    /// The open database's view as the table shows it while a filter's
    /// text or number is being typed: the view with that filter looking
    /// for what is typed so far. `None` when no filter is being typed for
    /// this database's shown view.
    pub(super) fn filter_draft_view(&self, owner: ViewsOwner) -> Option<View> {
        let menu = self.view_menu.as_ref()?;
        let ViewMenuPage::FilterEdit(position) = menu.page else {
            return None;
        };
        let field = menu.filter_field.as_ref()?;
        if menu.owner != owner {
            return None;
        }
        let mut draft = self.owner_view(owner, menu.view)?.clone();
        let filter = draft.filters.get_mut(position)?;
        filter.condition = with_typed_value(&filter.condition, field.text());
        Some(draft)
    }

    /// Saves the text or number typed on a filter's page, as one undo step,
    /// if it changed. Called when the page is left.
    pub(super) fn commit_filter_value(&mut self) {
        let Some(menu) = &self.view_menu else {
            return;
        };
        let ViewMenuPage::FilterEdit(position) = menu.page else {
            return;
        };
        let Some(field) = &menu.filter_field else {
            return;
        };
        let (owner, view_id) = (menu.owner, menu.view);
        let Some(filter) = self
            .owner_view(owner, view_id)
            .and_then(|view| view.filters.get(position))
        else {
            return;
        };
        let typed_filter = Filter {
            property: filter.property,
            condition: with_typed_value(&filter.condition, field.text()),
        };
        if typed_filter == *filter {
            return;
        }
        self.start_undo_step(EditKind::Other);
        if let Err(error) = self.workspace.edit_views(owner, |views| {
            views.set_filter(view_id, position, typed_filter)
        }) {
            self.show_notice(error.to_string());
        }
    }

    // --- Actions --------------------------------------------------------------

    /// Opens a filter's page in the view menu, its field ready for typing
    /// when its condition takes a text or number.
    fn open_filter_page(&mut self, position: usize, cx: &mut Context<Self>) {
        self.show_view_menu_page(ViewMenuPage::FilterEdit(position), cx);
        let Some(menu) = &self.view_menu else {
            return;
        };
        let condition = self
            .owner_view(menu.owner, menu.view)
            .and_then(|view| view.filters.get(position))
            .map(|filter| filter.condition.clone());
        if let (Some(condition), Some(menu)) = (condition, &mut self.view_menu) {
            menu.filter_field = takes_typed_value(&condition)
                .then(|| TextField::all_selected(typed_value(&condition)));
        }
    }

    /// A click on a filter chip, or the property menu's "Filter": opens the
    /// shown view's menu on a filter's page.
    pub(super) fn open_view_filter_menu(
        &mut self,
        owner: ViewsOwner,
        position: usize,
        cx: &mut Context<Self>,
    ) {
        if self.view_menu.is_none() {
            self.toggle_view_menu(owner, cx);
        }
        self.open_filter_page(position, cx);
    }

    /// Adds a filter on a property to a view, not filled in yet, and opens
    /// its page: one undo step.
    fn add_view_filter(
        &mut self,
        owner: ViewsOwner,
        view: ViewId,
        property: &Property,
        cx: &mut Context<Self>,
    ) {
        let new_filter = Filter {
            property: property.id,
            condition: default_condition(&property.kind),
        };
        self.commit_filter_value();
        self.start_undo_step(EditKind::Other);
        match self
            .workspace
            .edit_views(owner, |views| views.add_filter(view, new_filter))
        {
            Ok(position) => self.open_view_filter_menu(owner, position, cx),
            Err(error) => self.show_notice(error.to_string()),
        }
    }

    /// The property menu's "Filter": adds a filter on that property to the
    /// shown view, and opens its page.
    pub(super) fn filter_from_property_menu(&mut self, cx: &mut Context<Self>) {
        let Some((owner, property_id)) = self.menu_target() else {
            return;
        };
        let database_id = owner.database();
        let Some(database) = self.workspace.database(database_id) else {
            return;
        };
        let view_id = self.shown_view(owner, database).id;
        let Some(property) = database.source().property(property_id).cloned() else {
            return;
        };
        let from_view_menu = self
            .property_menu
            .as_ref()
            .is_some_and(|menu| menu.opened_from_view_menu);
        self.close_property_menu(cx);
        self.add_view_filter(owner, view_id, &property, cx);
        if let Some(menu) = &mut self.view_menu {
            menu.back_to_property = Some(PropertyReturn {
                property: property_id,
                opened_from_view_menu: from_view_menu,
            });
            let message = format!("Filter added on “{}”", property.name);
            self.show_toast(message, None, cx);
        }
    }

    /// Back from the filter the property menu added: to that menu.
    fn back_to_property_menu(
        &mut self,
        owner: ViewsOwner,
        back: PropertyReturn,
        cx: &mut Context<Self>,
    ) {
        self.close_view_menu(cx);
        self.open_property_menu(owner, back.property, cx);
        if let Some(menu) = &mut self.property_menu {
            menu.opened_from_view_menu = back.opened_from_view_menu;
        }
    }

    /// Replaces a filter's condition (keeping what it looked for when it
    /// can): one undo step.
    fn choose_filter_condition(
        &mut self,
        position: usize,
        choice: ConditionChoice,
        cx: &mut Context<Self>,
    ) {
        self.commit_filter_value();
        let Some(menu) = &self.view_menu else {
            return;
        };
        let (owner, view_id) = (menu.owner, menu.view);
        let Some(filter) = self
            .owner_view(owner, view_id)
            .and_then(|view| view.filters.get(position))
            .cloned()
        else {
            return;
        };
        let new_filter = Filter {
            property: filter.property,
            condition: with_choice(choice, &filter.condition),
        };
        if new_filter != filter {
            self.start_undo_step(EditKind::Other);
            if let Err(error) = self.workspace.edit_views(owner, |views| {
                views.set_filter(view_id, position, new_filter)
            }) {
                self.show_notice(error.to_string());
            }
        }
        // Back on the page, with a field if the new condition takes one.
        self.open_filter_page(position, cx);
    }

    /// Ticks or unticks an option of an "is any of" or "is none of" filter:
    /// one undo step.
    fn toggle_filter_option(
        &mut self,
        position: usize,
        option: SelectOptionId,
        cx: &mut Context<Self>,
    ) {
        let Some(menu) = &self.view_menu else {
            return;
        };
        let (owner, view_id) = (menu.owner, menu.view);
        let Some(mut filter) = self
            .owner_view(owner, view_id)
            .and_then(|view| view.filters.get(position))
            .cloned()
        else {
            return;
        };
        self.start_undo_step(EditKind::Other);
        let result = self.workspace.edit_views(owner, |views| {
            if let FilterCondition::IsAnyOf(options) | FilterCondition::IsNoneOf(options) =
                &mut filter.condition
            {
                if let Some(index) = options.iter().position(|chosen| *chosen == option) {
                    options.remove(index);
                } else {
                    options.push(option);
                }
            }
            views.set_filter(view_id, position, filter)
        });
        if let Err(error) = result {
            self.show_notice(error.to_string());
        }
        cx.notify();
    }

    /// Removes a filter from a view, and shows the "Filter" page: one undo
    /// step.
    fn remove_view_filter(&mut self, position: usize, cx: &mut Context<Self>) {
        let Some(menu) = &mut self.view_menu else {
            return;
        };
        // What was typed for it doesn't matter any more.
        menu.filter_field = None;
        let (owner, view_id) = (menu.owner, menu.view);
        self.start_undo_step(EditKind::Other);
        if let Err(error) = self
            .workspace
            .edit_views(owner, |views| views.remove_filter(view_id, position))
        {
            self.show_notice(error.to_string());
        }
        self.show_view_menu_page(ViewMenuPage::Filters, cx);
    }

    // --- Drawing --------------------------------------------------------------

    /// The view menu's "Filter" page, under its back line: the view's
    /// filters, then the properties it could filter.
    pub(super) fn render_filters_page(
        &self,
        owner: ViewsOwner,
        database: &Database,
        view: &View,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let view_id = view.id;
        let hover_key = |line: usize| ("view-menu-filter", line);
        let mut sections: Vec<AnyElement> = Vec::new();

        let filter_lines: Vec<AnyElement> = view
            .filters
            .iter()
            .enumerate()
            .filter_map(|(position, filter)| {
                let property = database.source().property(filter.property)?;
                let remove = menu::remove_button("view-filter-remove", position, cx).on_click(
                    cx.listener(move |editor, _, _, cx| {
                        cx.stop_propagation();
                        editor.remove_view_filter(position, cx);
                    }),
                );
                let line = menu::button_with_icon(
                    ("view-filter", position),
                    property_icon_of(property, theme::MENU_ICON_SIZE, cx),
                    filter_summary(property, &filter.condition),
                    Shortcut::None,
                    cx,
                )
                .debug_selector(move || format!("view-filter-{position}"))
                .child(remove)
                .on_click(cx.listener(move |editor, _, _, cx| {
                    editor.open_filter_page(position, cx);
                }));
                Some(
                    self.with_menu_hover(line, hover_key(position), cx)
                        .into_any_element(),
                )
            })
            .collect();
        if filter_lines.is_empty() {
            sections.push(menu::title("No filters yet", cx).into_any_element());
        } else {
            sections.push(menu::title("Rows where", cx).into_any_element());
            sections.push(menu::group().children(filter_lines).into_any_element());
        }

        let add_lines: Vec<AnyElement> = database
            .source()
            .properties()
            .iter()
            .enumerate()
            .filter(|(_, property)| is_filterable(&property.kind))
            .map(|(property_index, property)| {
                let added_property = property.clone();
                let line = menu::button_with_icon(
                    ("view-add-filter", property_index),
                    property_icon_of(property, theme::MENU_ICON_SIZE, cx),
                    property.name.clone(),
                    Shortcut::None,
                    cx,
                )
                .debug_selector(move || format!("view-add-filter-{property_index}"))
                .on_click(cx.listener(move |editor, _, _, cx| {
                    editor.add_view_filter(owner, view_id, &added_property, cx);
                }));
                self.with_menu_hover(line, hover_key(100 + property_index), cx)
                    .into_any_element()
            })
            .collect();
        sections.push(menu::separator(cx).into_any_element());
        sections.push(menu::title("Add a filter", cx).into_any_element());
        sections.push(menu::group().children(add_lines).into_any_element());
        sections
    }

    /// One filter's page: back to the "Filter" page, the conditions that
    /// fit its property, what it looks for, and "Delete filter".
    pub(super) fn render_filter_edit_page(
        &self,
        menu: &ViewMenu,
        database: &Database,
        view: &View,
        position: usize,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let hover_key = |line: usize| ("view-menu-filter-edit", line);
        let property_return = menu.back_to_property;
        let owner = menu.owner;
        let back = menu::button(
            "view-filter-back",
            "icons/chevron-left.svg",
            if property_return.is_some() {
                "Property"
            } else {
                "Filter"
            },
            Shortcut::None,
            cx,
        )
        .debug_selector(|| "view-filter-back".to_string())
        .on_click(cx.listener(move |editor, _, _, cx| match property_return {
            Some(back) => editor.back_to_property_menu(owner, back, cx),
            None => editor.show_view_menu_page(ViewMenuPage::Filters, cx),
        }));
        let mut sections = vec![
            div()
                .w_full()
                .child(self.with_menu_hover(back, hover_key(0), cx))
                .into_any_element(),
        ];
        let Some(filter) = view.filters.get(position) else {
            return sections;
        };
        let Some(property) = database.source().property(filter.property) else {
            return sections;
        };
        let current_choice = choice_of(&filter.condition);
        let condition_lines: Vec<AnyElement> = choices_for(&property.kind)
            .iter()
            .enumerate()
            .map(|(line_index, &choice)| {
                let tick = if choice == current_choice {
                    Shortcut::Hint("✓")
                } else {
                    Shortcut::None
                };
                let line = menu::button(
                    ("filter-condition", line_index),
                    "icons/filter.svg",
                    choice_label(choice),
                    tick,
                    cx,
                )
                .debug_selector(move || format!("filter-condition-{line_index}"))
                .on_click(cx.listener(move |editor, _, _, cx| {
                    editor.choose_filter_condition(position, choice, cx)
                }));
                self.with_menu_hover(line, hover_key(10 + line_index), cx)
                    .into_any_element()
            })
            .collect();
        sections.push(menu::title(property.name.clone(), cx).into_any_element());
        sections.push(menu::group().children(condition_lines).into_any_element());

        if let Some(field) = &menu.filter_field {
            let placeholder = match property.kind {
                PropertyType::Number { .. } => "A number",
                PropertyType::Date => "A day: today, dec 25…",
                _ => "Text to look for",
            };
            sections.push(menu::separator(cx).into_any_element());
            sections.push(
                div()
                    .px(px(8.))
                    .py(px(4.))
                    .flex()
                    .debug_selector(|| "filter-value".to_string())
                    .child(field.render(menu::name_box(cx), placeholder, cx))
                    .into_any_element(),
            );
        }

        if let FilterCondition::IsAnyOf(chosen) | FilterCondition::IsNoneOf(chosen) =
            &filter.condition
        {
            let is_status = matches!(property.kind, PropertyType::Status { .. });
            let option_lines: Vec<AnyElement> = options_of(&property.kind)
                .into_iter()
                .enumerate()
                .map(|(option_index, (option_id, name, color))| {
                    let tick = if chosen.contains(&option_id) {
                        Shortcut::Hint("✓")
                    } else {
                        Shortcut::None
                    };
                    let line = menu::button_with_content(
                        ("filter-option", option_index),
                        option_pill(name, color, is_status, cx),
                        tick,
                        cx,
                    )
                    .debug_selector(move || format!("filter-option-{option_index}"))
                    .on_click(cx.listener(move |editor, _, _, cx| {
                        editor.toggle_filter_option(position, option_id, cx)
                    }));
                    self.with_menu_hover(line, hover_key(100 + option_index), cx)
                        .into_any_element()
                })
                .collect();
            sections.push(menu::separator(cx).into_any_element());
            if option_lines.is_empty() {
                sections.push(menu::title("This property has no options", cx).into_any_element());
            } else {
                sections.push(menu::group().children(option_lines).into_any_element());
            }
        }

        let delete = menu::destructive_button(
            "delete-filter",
            "icons/trash-2.svg",
            "Delete filter",
            Shortcut::None,
            self.menu_hover_amount(hover_key(1)) >= 1.,
            cx,
        )
        .debug_selector(|| "delete-filter".to_string())
        .on_click(cx.listener(move |editor, _, _, cx| editor.remove_view_filter(position, cx)));
        sections.push(menu::separator(cx).into_any_element());
        sections.push(
            menu::group()
                .child(self.with_menu_hover(delete, hover_key(1), cx))
                .into_any_element(),
        );
        sections
    }

    /// The chips of a view's filters, under the view tabs: each sums its
    /// filter up; a click opens its page.
    pub(super) fn render_filter_chips(
        &self,
        owner: ViewsOwner,
        database: &Database,
        view: &View,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        view.filters
            .iter()
            .enumerate()
            .filter_map(|(position, filter)| {
                let property = database.source().property(filter.property)?;
                Some(
                    view_setting_chip(
                        ("filter-chip", position),
                        "icons/filter.svg",
                        filter_summary(property, &filter.condition),
                        cx,
                    )
                    .debug_selector(move || format!("filter-chip-{position}"))
                    .on_click(cx.listener(move |editor, _, window, cx| {
                        window.focus(&editor.focus_handle, cx);
                        editor.open_view_filter_menu(owner, position, cx);
                    }))
                    .into_any_element(),
                )
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{Caret, PropertyId, PropertyValue, Workspace};
    use gpui::{Entity, TestAppContext, VisualTestContext};

    use super::*;
    use crate::editor::ListItem;
    use crate::editor::test_support::{click, is_drawn, open_editor_on};
    use atelier_core::DocumentId;

    /// A "Books" database: Dune (Herbert, done, owned, 9.5), Emma (Austen,
    /// not started, 7) and Persuasion (Austen, in progress, owned, no
    /// price), with "Author", "Status", "Owned" and "Price" columns (1 to 4).
    fn books() -> (Workspace, DocumentId, PropertyId, PropertyId) {
        let mut workspace = Workspace::new();
        let books = workspace.create_database("Books");
        let author = workspace
            .add_property(books, "Author", PropertyType::Text)
            .unwrap();
        let status = workspace
            .add_property(books, "Status", PropertyType::status_with_default_options())
            .unwrap();
        let owned = workspace
            .add_property(books, "Owned", PropertyType::Checkbox)
            .unwrap();
        let price = workspace
            .add_property(
                books,
                "Price",
                PropertyType::Number {
                    format: Default::default(),
                },
            )
            .unwrap();
        let options = workspace
            .database(books)
            .unwrap()
            .source()
            .property(status)
            .unwrap()
            .kind
            .option_ids();
        for (title, writer, status_option, is_owned, book_price) in [
            ("Dune", "Herbert", options[2], true, Some(9.5)),
            ("Emma", "Austen", options[0], false, Some(7.)),
            ("Persuasion", "Austen", options[1], true, None),
        ] {
            let row = workspace.add_database_row(books, title).unwrap();
            let mut set =
                |property, value| workspace.set_property_value(row, property, value).unwrap();
            set(author, PropertyValue::Text(writer.to_string()));
            set(status, PropertyValue::Status(status_option));
            set(owned, PropertyValue::Checkbox(is_owned));
            if let Some(book_price) = book_price {
                set(price, PropertyValue::Number(book_price));
            }
        }
        (workspace, books, author, status)
    }

    /// The titles of the table's rows, top to bottom.
    fn shown_titles(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> Vec<String> {
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            editor
                .list_items()
                .into_iter()
                .filter_map(|item| match item {
                    ListItem::TableRow { row, .. } => {
                        Some(editor.workspace.info(row)?.title.clone())
                    }
                    _ => None,
                })
                .collect()
        })
    }

    /// The first view's filters.
    fn filters(
        editor: &Entity<Editor>,
        books: DocumentId,
        cx: &mut VisualTestContext,
    ) -> Vec<Filter> {
        editor.read_with(cx, |editor, _| {
            editor.workspace.database(books).unwrap().views()[0]
                .filters
                .clone()
        })
    }

    #[gpui::test]
    fn typing_in_a_text_filter_filters_live_and_saves_once(cx: &mut TestAppContext) {
        let (workspace, books, author, _) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("header-cell-1", cx);
        click("filter-property", cx);
        assert!(is_drawn("filter-value", cx));
        cx.simulate_input("aus");
        assert_eq!(shown_titles(&editor, cx), ["Emma", "Persuasion"]);
        // Not saved yet: only the draft filters the table.
        assert_eq!(
            filters(&editor, books, cx)[0].condition,
            FilterCondition::TextContains(String::new())
        );
        cx.simulate_keystrokes("enter");
        assert!(!is_drawn("view-menu", cx));
        assert_eq!(
            filters(&editor, books, cx),
            vec![Filter {
                property: author,
                condition: FilterCondition::TextContains("aus".into()),
            }]
        );
        assert_eq!(shown_titles(&editor, cx), ["Emma", "Persuasion"]);
        // One undo step for the text, one for the filter.
        cx.simulate_keystrokes("secondary-z");
        assert_eq!(shown_titles(&editor, cx), ["Dune", "Emma", "Persuasion"]);
        cx.simulate_keystrokes("secondary-z");
        assert!(filters(&editor, books, cx).is_empty());
    }

    #[gpui::test]
    fn options_are_ticked_and_kept_when_the_condition_changes(cx: &mut TestAppContext) {
        let (workspace, books, _, _) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("view-settings", cx);
        click("view-filters-page", cx);
        click("view-add-filter-2", cx);
        click("filter-option-2", cx);
        assert_eq!(shown_titles(&editor, cx), ["Dune"]);
        click("filter-option-1", cx);
        assert_eq!(shown_titles(&editor, cx), ["Dune", "Persuasion"]);
        // "Is none of" keeps the two options.
        click("filter-condition-1", cx);
        assert_eq!(shown_titles(&editor, cx), ["Emma"]);
    }

    #[gpui::test]
    fn a_number_filter_reads_a_decimal_comma(cx: &mut TestAppContext) {
        let (workspace, books, _, _) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("header-cell-4", cx);
        click("filter-property", cx);
        click("filter-condition-1", cx);
        cx.simulate_input("7,5");
        assert_eq!(shown_titles(&editor, cx), ["Dune"]);
        click("view-filter-back", cx);
        assert_eq!(
            filters(&editor, books, cx)[0].condition,
            FilterCondition::NumberGreaterThan(Some(7.5))
        );
        assert!(is_drawn("filter-property", cx), "back on the property menu");
    }

    #[gpui::test]
    fn a_chip_sums_up_the_filter_and_opens_it(cx: &mut TestAppContext) {
        let (workspace, books, _, _) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("header-cell-3", cx);
        click("filter-property", cx);
        cx.simulate_keystrokes("escape");
        assert_eq!(shown_titles(&editor, cx), ["Dune", "Persuasion"]);
        assert!(is_drawn("filter-chip-0", cx));
        click("filter-chip-0", cx);
        assert!(is_drawn("delete-filter", cx));
        click("delete-filter", cx);
        assert!(filters(&editor, books, cx).is_empty());
        assert!(!is_drawn("filter-chip-0", cx));
    }

    #[gpui::test]
    fn a_new_row_gets_the_values_its_filters_ask_for(cx: &mut TestAppContext) {
        let (workspace, books, _, status) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("header-cell-2", cx);
        click("filter-property", cx);
        click("filter-option-2", cx);
        cx.simulate_keystrokes("escape");
        click("table-new-row", cx);
        cx.simulate_input("Foundation");
        cx.simulate_keystrokes("enter");
        assert_eq!(shown_titles(&editor, cx), ["Dune", "Foundation"]);
        editor.read_with(cx, |editor, _| {
            let database = editor.workspace.database(books).unwrap();
            let new_row = *database.source().rows().last().unwrap();
            let done = database
                .source()
                .property(status)
                .unwrap()
                .kind
                .option_ids()[2];
            let values = editor.workspace.property_values(new_row).unwrap();
            assert_eq!(
                database.source().visible_value(values, status),
                Some(&PropertyValue::Status(done))
            );
        });
    }

    #[gpui::test]
    fn times_are_not_offered_for_filtering(cx: &mut TestAppContext) {
        let (mut workspace, books, _, _) = books();
        workspace
            .add_property(books, "Edited", PropertyType::LastEditedTime)
            .unwrap();
        let (_, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("header-cell-5", cx);
        assert!(!is_drawn("filter-property", cx));
        cx.simulate_keystrokes("escape");
        click("view-settings", cx);
        click("view-filters-page", cx);
        assert!(is_drawn("view-add-filter-4", cx));
        assert!(!is_drawn("view-add-filter-5", cx));
    }

    /// A "Tasks" database with a "Due" date column and one row, "Pay rent".
    fn tasks() -> (Workspace, DocumentId, PropertyId, DocumentId) {
        let mut workspace = Workspace::new();
        let tasks = workspace.create_database("Tasks");
        let due = workspace
            .add_property(tasks, "Due", PropertyType::Date)
            .unwrap();
        let rent = workspace.add_database_row(tasks, "Pay rent").unwrap();
        (workspace, tasks, due, rent)
    }

    #[gpui::test]
    fn a_date_cell_is_typed_like_a_date_after_at(cx: &mut TestAppContext) {
        let (workspace, tasks, due, rent) = tasks();
        let (editor, cx) = open_editor_on(cx, workspace, tasks, Caret::new(0, 0));
        click("cell-1", cx);
        cx.simulate_input("yesterday to tomorrow");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            let database = editor.workspace.database(tasks).unwrap();
            let values = editor.workspace.property_values(rent).unwrap();
            let today = CalendarDate::today();
            let Some(value) = database.source().visible_value(values, due) else {
                panic!("the date was saved");
            };
            assert_eq!(
                value.date_label(today).as_deref(),
                Some("Yesterday → Tomorrow")
            );
        });
    }

    #[gpui::test]
    fn a_date_filter_keeps_today_relative(cx: &mut TestAppContext) {
        let (mut workspace, tasks, due, rent) = tasks();
        let late = workspace.add_database_row(tasks, "Renew passport").unwrap();
        let today = CalendarDate::today();
        let yesterday = CalendarDate::parse("yesterday", today).unwrap();
        let tomorrow = CalendarDate::parse("tomorrow", today).unwrap();
        for (row, day) in [(rent, tomorrow), (late, yesterday)] {
            workspace
                .set_property_value(
                    row,
                    due,
                    PropertyValue::Date {
                        start: day,
                        end: None,
                        reminder: None,
                    },
                )
                .unwrap();
        }
        let (editor, cx) = open_editor_on(cx, workspace, tasks, Caret::new(0, 0));
        click("header-cell-1", cx);
        click("filter-property", cx);
        click("filter-condition-1", cx);
        cx.simulate_input("today");
        cx.simulate_keystrokes("enter");
        assert_eq!(shown_titles(&editor, cx), ["Renew passport"]);
        assert_eq!(
            filters(&editor, tasks, cx)[0].condition,
            FilterCondition::DateBefore(Some(DateTarget::Today))
        );
        assert!(is_drawn("filter-chip-0", cx));
    }
}
