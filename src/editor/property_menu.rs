//! The menu of a database property, opened by clicking its column header:
//! its name, "Edit property" (options or number format), "Change type",
//! "Filter", "Hide" (in the shown view), "Duplicate", "Copy" (its name)
//! and "Delete property". The "+" at the end of the header opens the same
//! menu on its "new property" page: a list of types. The view menu's "Edit
//! properties" opens it too, under the view settings button.
//!
//! "Filter" adds a filter on the property to the shown view and opens it
//! in the view menu (see `view_filters`).
//!
//! Every change goes through `Workspace::edit_database`, which also updates
//! the rows (a retyped property converts their values), and is one undo
//! step. The name is saved when the menu closes (Enter, Escape, a click
//! outside).
//!
//! A click on the header (or "+") whose menu is open closes it, as a
//! second click on a button would. The press closes the menu before the
//! header sees the click, so the menu remembers the press that closed it
//! (`ClosingPress`), and the header doesn't open it again for that click.

use std::mem::discriminant;

use atelier_core::{
    Currency, EditKind, NumberFormat, NumberStyle, PropertyId, PropertyType, SelectOption,
    SortDirection, StatusGroup, StatusOption, ViewsOwner,
};
use gpui::{
    AnyElement, ClickEvent, ClipboardItem, Context, MouseDownEvent, Pixels, Point, SharedString,
    div, prelude::*, px,
};

use super::Editor;
use super::cell_editing::{OPTION_COLORS, has_options, menu_line, options_of};
use super::icon_picker::IconTarget;
use super::menu::{self, Shortcut};
use super::table::{option_pill, property_icon, property_icon_of};
use super::text_field::TextField;
use super::view_filters::is_filterable;
use super::view_sorts::{direction_icon, is_sortable, sort_direction_of};
use crate::theme;

/// The open property menu.
pub(super) struct PropertyMenu {
    /// Where the menu opened: a database's own views, or a view block's.
    /// The property is the database's.
    pub(super) owner: ViewsOwner,
    /// The property, `None` for the "+" menu (choosing the type of a new
    /// property).
    pub(super) property: Option<PropertyId>,
    /// The name being typed.
    name: TextField,
    /// What the menu shows.
    page: MenuPage,
    /// Opened from the view menu's "Edit properties": drawn under the view
    /// settings button instead of under the property's header (which the
    /// view may hide).
    pub(super) opened_from_view_menu: bool,
}

/// The press outside the property menu that closed it: which menu, and
/// where the press was. A click whose press is this one closed the menu
/// and doesn't open it again.
pub(super) struct ClosingPress {
    /// The closed menu's place and property (`None` for the "+" menu).
    target: (ViewsOwner, Option<PropertyId>),
    /// Where the button went down.
    position: Point<Pixels>,
}

/// The pages of the property menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MenuPage {
    /// The name and the actions.
    Main,
    /// The options (colors, removal) or the number format.
    EditProperty,
    /// The list of types to change to.
    ChangeType,
    /// The list of types for a new property.
    NewProperty,
}

impl PropertyMenu {
    /// The name field, when it takes typing (on the menu's first page).
    pub(super) fn name_field(&self) -> Option<&TextField> {
        (self.page == MenuPage::Main && self.property.is_some()).then_some(&self.name)
    }

    pub(super) fn name_field_mut(&mut self) -> Option<&mut TextField> {
        (self.page == MenuPage::Main && self.property.is_some()).then_some(&mut self.name)
    }
}

/// The types offered for a new property, or to change to. Created and
/// last edited times come with the pages' dates.
fn offered_types() -> Vec<PropertyType> {
    vec![
        PropertyType::Text,
        PropertyType::Number {
            format: NumberFormat::default(),
        },
        PropertyType::Select {
            options: Vec::new(),
        },
        PropertyType::MultiSelect {
            options: Vec::new(),
        },
        PropertyType::status_with_default_options(),
        PropertyType::Checkbox,
        PropertyType::Url,
        PropertyType::Email,
        PropertyType::Phone,
        PropertyType::Date,
    ]
}

/// The number formats offered, with their names.
fn number_formats() -> Vec<(&'static str, NumberStyle)> {
    vec![
        ("Number", NumberStyle::Plain),
        ("Number with commas", NumberStyle::Thousands),
        ("Percent", NumberStyle::Percent),
        ("Euro", NumberStyle::Currency(Currency::Euro)),
        ("Dollar", NumberStyle::Currency(Currency::Dollar)),
        ("Pound", NumberStyle::Currency(Currency::Pound)),
        ("Yen", NumberStyle::Currency(Currency::Yen)),
        ("Swiss franc", NumberStyle::Currency(Currency::SwissFranc)),
    ]
}

/// The type a property gets when the user picks `chosen` in "Change type",
/// keeping what can be kept: options go from one option type to another
/// (with their ids, so cells keep their choice), and a number keeps its
/// format.
fn changed_kind(old: &PropertyType, chosen: &PropertyType) -> PropertyType {
    let old_options: Vec<SelectOption> = match old {
        PropertyType::Select { options } | PropertyType::MultiSelect { options } => options.clone(),
        PropertyType::Status { options } => {
            options.iter().map(|status| status.option.clone()).collect()
        }
        _ => Vec::new(),
    };
    match chosen {
        PropertyType::Select { .. } => PropertyType::Select {
            options: old_options,
        },
        PropertyType::MultiSelect { .. } => PropertyType::MultiSelect {
            options: old_options,
        },
        PropertyType::Status { .. } => match old {
            PropertyType::Status { .. } => old.clone(),
            _ if old_options.is_empty() => PropertyType::status_with_default_options(),
            _ => PropertyType::Status {
                options: old_options
                    .into_iter()
                    .map(|option| StatusOption {
                        option,
                        group: StatusGroup::ToDo,
                    })
                    .collect(),
            },
        },
        PropertyType::Number { .. } => match old {
            PropertyType::Number { .. } => old.clone(),
            _ => chosen.clone(),
        },
        _ => chosen.clone(),
    }
}

impl Editor {
    // --- Opening and closing ----------------------------------------------------

    /// Opens the menu of a property (a click on its header).
    pub(super) fn open_property_menu(
        &mut self,
        owner: ViewsOwner,
        property: PropertyId,
        cx: &mut Context<Self>,
    ) {
        let database = owner.database();
        // Sorting, filtering, hiding and editing all change the database.
        if self.is_view_frozen(database) {
            return;
        }
        self.close_fields(cx);
        let Some(definition) = self
            .workspace
            .database(database)
            .and_then(|database| database.source().property(property))
        else {
            return;
        };
        self.property_menu = Some(PropertyMenu {
            owner,
            property: Some(property),
            name: TextField::new(definition.name.clone()),
            page: MenuPage::Main,
            opened_from_view_menu: false,
        });
        cx.notify();
    }

    /// Opens the "+" menu: the types of a new property.
    pub(super) fn open_new_property_menu(&mut self, owner: ViewsOwner, cx: &mut Context<Self>) {
        self.close_fields(cx);
        self.property_menu = Some(PropertyMenu {
            owner,
            property: None,
            name: TextField::default(),
            page: MenuPage::NewProperty,
            opened_from_view_menu: false,
        });
        cx.notify();
    }

    /// A press outside the property menu: closes it, remembering the press
    /// (see `ClosingPress`).
    fn close_property_menu_on_press(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        self.property_menu_closing_press = self.property_menu.as_ref().map(|menu| ClosingPress {
            target: (menu.owner, menu.property),
            position: event.position,
        });
        self.close_property_menu(cx);
    }

    /// Whether `click`, on the header of `property` (or on "+" for `None`),
    /// is the one whose press just closed that header's menu: the click
    /// then leaves it closed.
    pub(super) fn click_closed_its_property_menu(
        &mut self,
        owner: ViewsOwner,
        property: Option<PropertyId>,
        click: &ClickEvent,
    ) -> bool {
        let Some(press) = self.property_menu_closing_press.take() else {
            return false;
        };
        let ClickEvent::Mouse(mouse_click) = click else {
            return false;
        };
        press.target == (owner, property) && press.position == mouse_click.down.position
    }

    /// Closes the property menu, saving its name if it changed (and isn't
    /// blank).
    pub(super) fn close_property_menu(&mut self, cx: &mut Context<Self>) {
        let Some(menu) = self.property_menu.take() else {
            return;
        };
        cx.notify();
        let Some(property) = menu.property else {
            return;
        };
        let new_name = menu.name.text().trim().to_string();
        let current_name = self
            .workspace
            .database(menu.owner.database())
            .and_then(|database| database.source().property(property))
            .map(|definition| definition.name.clone());
        if new_name.is_empty() || current_name.as_deref() == Some(new_name.as_str()) {
            return;
        }
        self.start_undo_step(EditKind::Other);
        report(
            &mut self.notice,
            self.workspace
                .edit_database(menu.owner.database(), |database, rows| {
                    database
                        .source_mut()
                        .rename_property(property, new_name, rows.iter_mut())
                }),
        );
    }

    /// Shows another page of the menu.
    fn show_menu_page(&mut self, page: MenuPage, cx: &mut Context<Self>) {
        if let Some(menu) = &mut self.property_menu {
            menu.page = page;
        }
        cx.notify();
    }

    /// The database and property of the open menu.
    pub(super) fn menu_target(&self) -> Option<(ViewsOwner, PropertyId)> {
        let menu = self.property_menu.as_ref()?;
        Some((menu.owner, menu.property?))
    }

    // --- Actions ----------------------------------------------------------------

    /// "+" menu: adds a property of this type, named after it, then shows
    /// its menu with the name selected, ready to be typed over.
    fn add_property_of_type(&mut self, kind: PropertyType, cx: &mut Context<Self>) {
        let Some(owner) = self.property_menu.as_ref().map(|menu| menu.owner) else {
            return;
        };
        let database = owner.database();
        self.start_undo_step(EditKind::Other);
        let name = kind.label().to_string();
        let Some(property) = report(
            &mut self.notice,
            self.workspace.add_property(database, name.clone(), kind),
        ) else {
            return;
        };
        self.property_menu = Some(PropertyMenu {
            owner,
            property: Some(property),
            name: TextField::all_selected(name),
            page: MenuPage::Main,
            opened_from_view_menu: false,
        });
        cx.notify();
    }

    /// "Change type": converts the property and its values.
    fn change_property_type(&mut self, chosen: PropertyType, cx: &mut Context<Self>) {
        let Some((owner, property)) = self.menu_target() else {
            return;
        };
        let database = owner.database();
        let Some(old_kind) = self
            .workspace
            .database(database)
            .and_then(|database| database.source().property(property))
            .map(|definition| definition.kind.clone())
        else {
            return;
        };
        let new_kind = changed_kind(&old_kind, &chosen);
        if new_kind != old_kind {
            self.start_undo_step(EditKind::Other);
            report(
                &mut self.notice,
                self.workspace.edit_database(database, |database, rows| {
                    database.change_property_type(property, new_kind, rows.iter_mut())
                }),
            );
        }
        self.show_menu_page(MenuPage::Main, cx);
    }

    /// "Edit property" of a number: its display format.
    fn set_number_style(&mut self, style: NumberStyle, cx: &mut Context<Self>) {
        let Some((owner, property)) = self.menu_target() else {
            return;
        };
        let database = owner.database();
        let new_kind = PropertyType::Number {
            format: NumberFormat {
                style,
                decimal_places: None,
            },
        };
        self.start_undo_step(EditKind::Other);
        report(
            &mut self.notice,
            self.workspace.edit_database(database, |database, rows| {
                database.change_property_type(property, new_kind, rows.iter_mut())
            }),
        );
        cx.notify();
    }

    /// "Edit property" of an option: gives it the next color.
    fn recolor_option(&mut self, option: atelier_core::SelectOptionId, cx: &mut Context<Self>) {
        let Some((owner, property)) = self.menu_target() else {
            return;
        };
        let database = owner.database();
        let current_color = self
            .workspace
            .database(database)
            .and_then(|database| database.source().property(property))
            .and_then(|definition| {
                options_of(&definition.kind)
                    .into_iter()
                    .find(|(id, _, _)| *id == option)
                    .map(|(_, _, color)| color)
            });
        let next_color = OPTION_COLORS
            .iter()
            .position(|color| Some(*color) == current_color)
            .map_or(OPTION_COLORS[0], |index| {
                OPTION_COLORS[(index + 1) % OPTION_COLORS.len()]
            });
        self.start_undo_step(EditKind::Other);
        report(
            &mut self.notice,
            self.workspace.edit_database(database, |database, rows| {
                database
                    .source_mut()
                    .recolor_option(property, option, next_color, rows.iter_mut())
            }),
        );
        cx.notify();
    }

    /// "Edit property": removes an option (cells that used it lose it).
    fn remove_option(&mut self, option: atelier_core::SelectOptionId, cx: &mut Context<Self>) {
        let Some((owner, property)) = self.menu_target() else {
            return;
        };
        let database = owner.database();
        self.start_undo_step(EditKind::Other);
        report(
            &mut self.notice,
            self.workspace.edit_database(database, |database, rows| {
                database.remove_option(property, option, rows.iter_mut())
            }),
        );
        cx.notify();
    }

    /// "Duplicate property", with its values.
    fn duplicate_property(&mut self, cx: &mut Context<Self>) {
        let Some((owner, property)) = self.menu_target() else {
            return;
        };
        let database = owner.database();
        self.close_property_menu(cx);
        self.start_undo_step(EditKind::Other);
        report(
            &mut self.notice,
            self.workspace.edit_database(database, |database, rows| {
                database
                    .source_mut()
                    .duplicate_property(property, rows.iter_mut())
            }),
        );
    }

    /// "Hide": the shown view stops showing the property (the view menu's
    /// "Property visibility" shows it again). The values stay.
    fn hide_property(&mut self, cx: &mut Context<Self>) {
        let Some((owner, property)) = self.menu_target() else {
            return;
        };
        let database_id = owner.database();
        self.close_property_menu(cx);
        let Some(database) = self.workspace.database(database_id) else {
            return;
        };
        let view = self.shown_view(owner, database).id;
        self.set_property_hidden(owner, view, property, true, cx);
    }

    /// "Copy": puts the property's name in the clipboard.
    fn copy_property_name(&mut self, cx: &mut Context<Self>) {
        let Some((owner, property)) = self.menu_target() else {
            return;
        };
        let database = owner.database();
        if let Some(definition) = self
            .workspace
            .database(database)
            .and_then(|database| database.source().property(property))
        {
            cx.write_to_clipboard(ClipboardItem::new_string(definition.name.clone()));
        }
        self.close_property_menu(cx);
    }

    /// "Delete property", with its values (Cmd+Z brings them back).
    fn delete_property(&mut self, cx: &mut Context<Self>) {
        let Some((owner, property)) = self.menu_target() else {
            return;
        };
        let database = owner.database();
        self.property_menu = None;
        self.start_undo_step(EditKind::Other);
        report(
            &mut self.notice,
            self.workspace.edit_database(database, |database, rows| {
                database.remove_property(property, rows.iter_mut())
            }),
        );
        cx.notify();
    }

    // --- Drawing ------------------------------------------------------------------

    /// The open property menu, drawn under its header cell.
    pub(super) fn render_property_menu(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(menu) = &self.property_menu else {
            return div().into_any_element();
        };
        let definition = menu.property.and_then(|property| {
            self.workspace
                .database(menu.owner.database())
                .and_then(|database| database.source().property(property))
        });
        let mut lines: Vec<AnyElement> = Vec::new();
        match (menu.page, definition) {
            (MenuPage::NewProperty, _) => {
                lines.push(menu_heading("Type", cx));
                lines.extend(
                    offered_types()
                        .into_iter()
                        .enumerate()
                        .map(|(index, kind)| {
                            let label = kind.label();
                            menu_line(("new-property-type", index), cx)
                                .child(property_icon(&kind, cx))
                                .child(label)
                                .on_click(cx.listener(move |editor, _, _, cx| {
                                    editor.add_property_of_type(kind.clone(), cx);
                                }))
                                .into_any_element()
                        }),
                );
            }
            (MenuPage::Main, Some(definition)) => {
                return self.render_property_menu_main(menu, definition, cx);
            }
            (MenuPage::ChangeType, Some(definition)) => {
                lines.push(back_line("Change type", cx));
                lines.extend(
                    offered_types()
                        .into_iter()
                        .enumerate()
                        .map(|(index, kind)| {
                            let is_current = discriminant(&kind) == discriminant(&definition.kind);
                            menu_line(("change-type-to", index), cx)
                                .child(property_icon(&kind, cx))
                                .child(kind.label())
                                .child(div().flex_1())
                                .when(is_current, |line| line.child("✓"))
                                .on_click(cx.listener(move |editor, _, _, cx| {
                                    editor.change_property_type(kind.clone(), cx);
                                }))
                                .into_any_element()
                        }),
                );
            }
            (MenuPage::EditProperty, Some(definition)) => {
                lines.push(back_line("Edit property", cx));
                if let PropertyType::Number { format } = &definition.kind {
                    lines.push(menu_heading("Number format", cx));
                    lines.extend(number_formats().into_iter().enumerate().map(
                        |(index, (label, style))| {
                            menu_line(("number-format", index), cx)
                                .child(label)
                                .child(div().flex_1())
                                .when(format.style == style, |line| line.child("✓"))
                                .on_click(cx.listener(move |editor, _, _, cx| {
                                    editor.set_number_style(style, cx);
                                }))
                                .into_any_element()
                        },
                    ));
                } else {
                    lines.push(menu_heading("Options · click one to change its colour", cx));
                    lines.extend(options_of(&definition.kind).into_iter().enumerate().map(
                        |(index, (option, name, color))| {
                            menu_line(("edit-option", index), cx)
                                .child(option_pill(name, color, false, cx))
                                .child(div().flex_1())
                                .child(
                                    div()
                                        .id(("remove-option", index))
                                        .px(px(6.))
                                        .rounded(px(4.))
                                        .text_color(theme::palette(cx).text_muted)
                                        .hover(|style| {
                                            style
                                                .bg(theme::palette(cx).stroke)
                                                .text_color(theme::palette(cx).danger)
                                        })
                                        .child("×")
                                        .on_click(cx.listener(move |editor, _, _, cx| {
                                            cx.stop_propagation();
                                            editor.remove_option(option, cx);
                                        })),
                                )
                                .on_click(cx.listener(move |editor, _, _, cx| {
                                    editor.recolor_option(option, cx);
                                }))
                                .into_any_element()
                        },
                    ));
                }
            }
            // The property was removed meanwhile (undo): nothing to show.
            _ => {}
        }
        self.property_menu_panel(cx)
            .child(menu::group().children(lines))
            .into_any_element()
    }

    /// The panel of the property menu, closing it on a click outside.
    fn property_menu_panel(&self, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        menu::panel("property-menu", cx)
            .debug_selector(|| "property-menu".to_string())
            .child(self.popover_layers(cx))
            .on_mouse_down_out(cx.listener(|editor, event, _, cx| {
                editor.close_property_menu_on_press(event, cx);
            }))
    }

    /// The first page of the menu: the name, then the actions. The title
    /// is the pages' own title: it can be renamed and copied, nothing else.
    fn render_property_menu_main(
        &self,
        menu: &PropertyMenu,
        definition: &atelier_core::Property,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_title = definition.kind == PropertyType::Title;
        let is_editable =
            has_options(&definition.kind) || matches!(definition.kind, PropertyType::Number { .. });
        let hover_key = |line: usize| ("property-menu", line);

        let mut type_group = menu::group();
        if is_editable {
            let edit = menu::button(
                "edit-property",
                "icons/pencil-line.svg",
                "Edit Property",
                Shortcut::Submenu,
                cx,
            )
            .debug_selector(|| "edit-property".to_string())
            .on_click(
                cx.listener(|editor, _, _, cx| editor.show_menu_page(MenuPage::EditProperty, cx)),
            );
            type_group = type_group.child(self.with_menu_hover(edit, hover_key(0), cx));
        }
        if !is_title {
            let change_type = menu::button(
                "change-type",
                "icons/repeat-2.svg",
                "Change Type",
                Shortcut::Submenu,
                cx,
            )
            .debug_selector(|| "change-type".to_string())
            .on_click(
                cx.listener(|editor, _, _, cx| editor.show_menu_page(MenuPage::ChangeType, cx)),
            );
            type_group = type_group.child(self.with_menu_hover(change_type, hover_key(1), cx));
        }

        let mut view_group = menu::group();
        if is_sortable(&definition.kind) {
            let current_sort = self
                .workspace
                .database(menu.owner.database())
                .map(|database| self.shown_view(menu.owner, database))
                .and_then(|view| sort_direction_of(view, definition.id));
            for (line, direction, id, label) in [
                (
                    6,
                    SortDirection::Ascending,
                    "sort-ascending",
                    "Sort ascending",
                ),
                (
                    7,
                    SortDirection::Descending,
                    "sort-descending",
                    "Sort descending",
                ),
            ] {
                // A tick on the direction the view sorts by now; choosing it
                // again stops sorting.
                let tick = if current_sort == Some(direction) {
                    Shortcut::Hint("✓")
                } else {
                    Shortcut::None
                };
                let button = menu::button(id, direction_icon(direction), label, tick, cx)
                    .debug_selector(move || id.to_string())
                    .on_click(cx.listener(move |editor, _, _, cx| {
                        editor.sort_from_property_menu(direction, cx)
                    }));
                view_group = view_group.child(self.with_menu_hover(button, hover_key(line), cx));
            }
        }
        if is_filterable(&definition.kind) {
            let filter = menu::button(
                "filter-property",
                "icons/filter.svg",
                "Filter",
                Shortcut::None,
                cx,
            )
            .debug_selector(|| "filter-property".to_string())
            .on_click(cx.listener(|editor, _, _, cx| editor.filter_from_property_menu(cx)));
            view_group = view_group.child(self.with_menu_hover(filter, hover_key(8), cx));
        }
        if !is_title {
            let hide = menu::button(
                "hide-property",
                "icons/eye-off.svg",
                "Hide",
                Shortcut::None,
                cx,
            )
            .debug_selector(|| "hide-property".to_string())
            .on_click(cx.listener(|editor, _, _, cx| editor.hide_property(cx)));
            view_group = view_group.child(self.with_menu_hover(hide, hover_key(2), cx));
        }

        let mut copy_group = menu::group();
        if !is_title {
            let duplicate = menu::button(
                "duplicate-property",
                "icons/copy-plus.svg",
                "Duplicate",
                Shortcut::None,
                cx,
            )
            .debug_selector(|| "duplicate-property".to_string())
            .on_click(cx.listener(|editor, _, _, cx| editor.duplicate_property(cx)));
            copy_group = copy_group.child(self.with_menu_hover(duplicate, hover_key(3), cx));
        }
        let copy = menu::button(
            "copy-property",
            "icons/copy.svg",
            "Copy",
            Shortcut::None,
            cx,
        )
        .debug_selector(|| "copy-property".to_string())
        .on_click(cx.listener(|editor, _, _, cx| editor.copy_property_name(cx)));
        copy_group = copy_group.child(self.with_menu_hover(copy, hover_key(4), cx));
        if !is_title {
            let delete = menu::destructive_button(
                "delete-property",
                "icons/trash-2.svg",
                "Delete Property",
                Shortcut::None,
                self.menu_hover_amount(hover_key(5)) >= 1.,
                cx,
            )
            .debug_selector(|| "delete-property".to_string())
            .on_click(cx.listener(|editor, _, _, cx| editor.delete_property(cx)));
            copy_group = copy_group.child(self.with_menu_hover(delete, hover_key(5), cx));
        }

        let name_field = menu.name.render(menu::name_box(cx), "Property name", cx);
        let target = IconTarget::Property(menu.owner.database(), definition.id);
        let icon_square = menu::icon_square(
            "property-icon",
            property_icon_of(definition, theme::MENU_ICON_SIZE, cx),
            cx,
        )
        .debug_selector(|| "property-icon".to_string())
        .on_click(cx.listener(move |editor, _, window, cx| {
            editor.open_icon_picker_for(target, window.mouse_position(), cx)
        }));
        self.property_menu_panel(cx)
            .child(menu::name_header(icon_square, name_field))
            .when(!is_title, |panel| {
                panel.child(type_group).child(menu::separator(cx))
            })
            .child(view_group)
            .child(menu::separator(cx))
            .child(copy_group)
            .into_any_element()
    }
}

/// Shows a refused change in the notice bar (the menu then stays as it
/// was), and gives back the result of an accepted one. A free function
/// rather than a method: it is called with `self.workspace` borrowed for the
/// change itself, so it only borrows the `notice` field.
fn report<T>(
    notice: &mut Option<SharedString>,
    result: Result<T, atelier_core::DatabaseError>,
) -> Option<T> {
    result
        .map_err(|error| {
            log::warn!("database: {error}");
            *notice = Some(super::notice::as_sentence(&error.to_string()).into());
        })
        .ok()
}

/// A small grey title inside a menu.
fn menu_heading(text: &'static str, cx: &gpui::App) -> AnyElement {
    div()
        .px(px(10.))
        .pt(px(6.))
        .pb(px(2.))
        .text_size(px(12.))
        .text_color(theme::palette(cx).text_muted)
        .child(text)
        .into_any_element()
}

/// The first line of a sub-page: "‹" and its title, back to the first page.
fn back_line(title: &'static str, cx: &mut Context<Editor>) -> AnyElement {
    menu_line("menu-back", cx)
        .font_weight(theme::UI_MEDIUM_WEIGHT)
        .child(div().text_color(theme::palette(cx).text_muted).child("‹"))
        .child(title)
        .on_click(cx.listener(|editor, _, _, cx| editor.show_menu_page(MenuPage::Main, cx)))
        .into_any_element()
}
