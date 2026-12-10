//! Reordering the options of a select, multi-select or status property by
//! dragging their handle, in a cell's menu or in the property menu's "Edit
//! property" page. Both change the property itself, so every view, cell
//! and board follows.
//!
//! A status property's options are listed under their group's heading;
//! dropping one under another heading moves it to that group. While
//! dragging, a line shows where the option would land. Releasing saves the
//! new order as one undo step; Escape leaves the option where it was.
//!
//! The places are found among the lines drawn in the last frame, which
//! record their bounds in [`OptionDragBounds`].

use std::{cell::RefCell, rc::Rc};

use atelier_core::{
    EditKind, OptionColor, PropertyId, PropertyType, SelectOptionId, StatusGroup, ViewsOwner,
};
use gpui::{
    AnyElement, Bounds, Context, CursorStyle, MouseButton, MouseDownEvent, Pixels, Point, canvas,
    div, prelude::*, px, svg,
};

use super::Editor;
use crate::theme;

/// How far the mouse must move, in pixels, for a press to be a drag.
const DRAG_START_DISTANCE: f32 = 4.;

/// One line of a list of options.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum OptionLine {
    /// The heading of a status group.
    Heading(StatusGroup),
    /// An option, with its group for a status.
    Option(SelectOptionId, Option<StatusGroup>),
}

/// The lines drawn in the last frame.
pub(super) type OptionDragBounds = Rc<RefCell<Vec<(OptionLine, Bounds<Pixels>)>>>;

/// Where a dragged option would land.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct OptionPlace {
    /// Just before this option, or last (of its group) when `None`.
    before: Option<SelectOptionId>,
    /// The group it joins, for a status.
    group: Option<StatusGroup>,
}

/// An option pressed to be dragged.
pub(super) struct OptionDrag {
    owner: ViewsOwner,
    property: PropertyId,
    option: SelectOptionId,
    start_position: Point<Pixels>,
    /// Whether the mouse moved far enough: a drag, not a click.
    moved: bool,
    /// Where the option would land if released now.
    place: Option<OptionPlace>,
}

/// The name of a status group in the menus.
pub(super) fn status_group_name(group: StatusGroup) -> &'static str {
    match group {
        StatusGroup::ToDo => "To-do",
        StatusGroup::InProgress => "In progress",
        StatusGroup::Complete => "Complete",
    }
}

/// An option as a menu lists it.
pub(super) struct ListedOption<'kind> {
    pub(super) id: SelectOptionId,
    pub(super) name: &'kind str,
    pub(super) color: OptionColor,
    /// Its group, for a status.
    pub(super) group: Option<StatusGroup>,
}

/// The options of a property in the order the menus and boards show them:
/// the saved order, a status's options by group first.
pub(super) fn listed_options(kind: &PropertyType) -> Vec<ListedOption<'_>> {
    match kind {
        PropertyType::Select { options } | PropertyType::MultiSelect { options } => options
            .iter()
            .map(|option| ListedOption {
                id: option.id,
                name: &option.name,
                color: option.color,
                group: None,
            })
            .collect(),
        PropertyType::Status { options } => {
            let mut listed: Vec<ListedOption<'_>> = options
                .iter()
                .map(|status| ListedOption {
                    id: status.option.id,
                    name: &status.option.name,
                    color: status.option.color,
                    group: Some(status.group),
                })
                .collect();
            // A stable sort: the saved order within each group.
            listed.sort_by_key(|option| option.group.map(|group| group as usize));
            listed
        }
        _ => Vec::new(),
    }
}

/// The lines of a property's options: each option, and for a status the
/// heading of each of the three groups before its options.
pub(super) fn option_lines(kind: &PropertyType) -> Vec<OptionLine> {
    let options = listed_options(kind);
    if !matches!(kind, PropertyType::Status { .. }) {
        return options
            .iter()
            .map(|option| OptionLine::Option(option.id, None))
            .collect();
    }
    let mut lines = Vec::new();
    for group in [
        StatusGroup::ToDo,
        StatusGroup::InProgress,
        StatusGroup::Complete,
    ] {
        lines.push(OptionLine::Heading(group));
        lines.extend(
            options
                .iter()
                .filter(|option| option.group == Some(group))
                .map(|option| OptionLine::Option(option.id, Some(group))),
        );
    }
    lines
}

/// The place meant by the pointer at height `pointer`, among `lines` from
/// top to bottom with the height of their middle.
fn place_at(lines: &[(OptionLine, Pixels)], pointer: Pixels) -> Option<OptionPlace> {
    let mut group_above = None;
    for &(line, middle) in lines {
        match line {
            OptionLine::Heading(group) => {
                // Above a heading: last of the group before it.
                if pointer < middle && group_above.is_some() {
                    return Some(OptionPlace {
                        before: None,
                        group: group_above,
                    });
                }
                group_above = Some(group);
            }
            OptionLine::Option(option, group) => {
                if pointer < middle {
                    return Some(OptionPlace {
                        before: Some(option),
                        group,
                    });
                }
                group_above = group;
            }
        }
    }
    (!lines.is_empty()).then_some(OptionPlace {
        before: None,
        group: group_above,
    })
}

impl Editor {
    /// Mouse press on an option's handle: a drag if the mouse moves.
    fn start_option_drag(
        &mut self,
        owner: ViewsOwner,
        property: PropertyId,
        option: SelectOptionId,
        event: &MouseDownEvent,
    ) {
        if self.is_view_frozen(owner.database()) {
            return;
        }
        self.pane.option_drag = Some(OptionDrag {
            owner,
            property,
            option,
            start_position: event.position,
            moved: false,
            place: None,
        });
    }

    /// Whether the press that is ending became a drag, so it isn't a click.
    pub(super) fn press_became_option_drag(&self) -> bool {
        self.pane
            .option_drag
            .as_ref()
            .is_some_and(|drag| drag.moved)
    }

    /// The mouse moved with the button held: updates where the option
    /// would land.
    pub(super) fn update_option_drag(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let lines: Vec<(OptionLine, Pixels)> = self
            .pane
            .option_drag_bounds
            .borrow()
            .iter()
            .map(|&(line, bounds)| (line, bounds.center().y))
            .collect();
        let Some(drag) = &mut self.pane.option_drag else {
            return;
        };
        let distance = position - drag.start_position;
        if distance.x.abs() > px(DRAG_START_DISTANCE) || distance.y.abs() > px(DRAG_START_DISTANCE)
        {
            drag.moved = true;
        }
        if drag.moved {
            let place = place_at(&lines, position.y);
            crate::haptics::tick_on_new_drop_target(&drag.place, &place, cx);
            drag.place = place;
        }
        cx.notify();
    }

    /// The button was released: saves the new order, as one undo step
    /// (nothing when the option stays where it was).
    pub(super) fn finish_option_drag(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.pane.option_drag.take() else {
            return;
        };
        cx.notify();
        let Some(place) = drag.place.filter(|_| drag.moved) else {
            return;
        };
        let database = drag.owner.database();
        let move_option = |source: &mut atelier_core::DataSource| {
            source.move_option(drag.property, drag.option, place.before, place.group)
        };
        // Tried on a copy first: a drop in place is not a change.
        let Some(current) = self.workspace.database(database) else {
            return;
        };
        let mut moved = current.source().clone();
        if move_option(&mut moved).is_err()
            || moved.property(drag.property) == current.source().property(drag.property)
        {
            return;
        }
        self.start_undo_step(EditKind::Other);
        if let Err(error) = self
            .workspace
            .edit_database(database, |database, _| move_option(database.source_mut()))
        {
            self.show_notice(error.to_string());
        }
    }

    /// Escape while dragging: the option stays where it was. Returns
    /// `false` when no option was being dragged.
    pub(super) fn cancel_option_drag(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(drag) = self.pane.option_drag.take() else {
            return false;
        };
        cx.notify();
        drag.moved
    }

    /// Whether this option is being dragged (its line fades).
    pub(super) fn is_option_dragged(&self, option: SelectOptionId) -> bool {
        self.pane
            .option_drag
            .as_ref()
            .is_some_and(|drag| drag.moved && drag.option == option)
    }

    /// The handle left of an option, which starts its drag.
    pub(super) fn option_handle(
        &self,
        index: usize,
        owner: ViewsOwner,
        property: PropertyId,
        option: SelectOptionId,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .id(("option-handle", index))
            .debug_selector(move || format!("option-handle-{index}"))
            .flex_none()
            .cursor(CursorStyle::OpenHand)
            .child(
                svg()
                    .path("icons/drag-handle.svg")
                    .w(px(theme::DRAG_HANDLE_DOTS_WIDTH))
                    .h(px(theme::DRAG_HANDLE_DOTS_HEIGHT))
                    .text_color(theme::palette(cx).icon),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |editor, event: &MouseDownEvent, _, _| {
                    editor.start_option_drag(owner, property, option, event);
                }),
            )
            // A click on the handle is not a click on the line.
            .on_click(|_, _, cx| cx.stop_propagation())
            .into_any_element()
    }

    /// Makes a line of a list of options a place to drop on: records its
    /// bounds, and draws the drop line on it when the dragged option would
    /// land there. `next` is the line under it.
    pub(super) fn option_drop_target<Element: ParentElement + Styled>(
        &self,
        element: Element,
        line: OptionLine,
        next: Option<OptionLine>,
        cx: &gpui::App,
    ) -> Element {
        let place = self
            .pane
            .option_drag
            .as_ref()
            .filter(|drag| drag.moved)
            .and_then(|drag| drag.place);
        let above = matches!(
            (place, line),
            (Some(OptionPlace { before: Some(before), .. }), OptionLine::Option(option, _))
                if before == option
        );
        // Last of a group: under its last line, heading or option.
        let line_group = match line {
            OptionLine::Heading(group) => Some(group),
            OptionLine::Option(_, group) => group,
        };
        let ends_group = !matches!(next, Some(OptionLine::Option(..)));
        let below = ends_group
            && place.is_some_and(|place| place.before.is_none() && place.group == line_group);
        let drop_line = || {
            div()
                .absolute()
                .left_0()
                .right_0()
                .h(px(theme::COLUMN_DROP_LINE_WIDTH))
                .rounded(px(2.))
                .bg(theme::palette(cx).accent)
        };
        let bounds = self.pane.option_drag_bounds.clone();
        let mut element = element.relative();
        if above {
            element = element.child(drop_line().top(px(-1.5)));
        }
        if below {
            element = element.child(drop_line().bottom(px(-1.5)));
        }
        element.child(
            canvas(
                move |drawn, _, _| bounds.borrow_mut().push((line, drawn)),
                |_, _, _, _| {},
            )
            .absolute()
            .size_full(),
        )
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{Caret, DocumentId, Workspace};
    use gpui::{Modifiers, TestAppContext, VisualTestContext, point};

    use super::*;
    use crate::editor::test_support::{click, open_editor_on};

    /// A "Films" database with a "Kind" multi-select of three options and
    /// one row.
    fn films() -> (Workspace, DocumentId, PropertyId, DocumentId) {
        let mut workspace = Workspace::new();
        let films = workspace.create_database("Films");
        let kind = workspace
            .add_property(
                films,
                "Kind",
                PropertyType::MultiSelect {
                    options: Vec::new(),
                },
            )
            .unwrap();
        for name in ["Film", "Serie", "Anime"] {
            workspace
                .add_option(films, kind, name, OptionColor::Blue)
                .unwrap();
        }
        let row = workspace.add_database_row(films, "Dune").unwrap();
        (workspace, films, kind, row)
    }

    fn option_names(
        editor: &gpui::Entity<Editor>,
        films: DocumentId,
        kind: PropertyId,
        cx: &mut VisualTestContext,
    ) -> Vec<String> {
        editor.read_with(cx, |editor, _| {
            let database = editor.workspace.database(films).unwrap();
            listed_options(&database.source().property(kind).unwrap().kind)
                .iter()
                .map(|option| option.name.to_string())
                .collect()
        })
    }

    /// Drags the handle of the third option above the first one.
    fn drag_last_to_the_top(cx: &mut VisualTestContext) {
        cx.run_until_parked();
        let from = cx.debug_bounds("option-handle-2").unwrap().center();
        let first = cx.debug_bounds("option-handle-0").unwrap().center();
        let to = point(first.x, first.y - px(8.));
        cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
    }

    #[gpui::test]
    fn dragging_in_a_cell_menu_reorders_the_options_without_choosing(cx: &mut TestAppContext) {
        let (workspace, films, kind, row) = films();
        let (editor, cx) = open_editor_on(cx, workspace, films, Caret::new(0, 0));
        click("cell-1", cx);
        drag_last_to_the_top(cx);
        assert_eq!(
            option_names(&editor, films, kind, cx),
            ["Anime", "Film", "Serie"]
        );
        editor.read_with(cx, |editor, _| {
            assert!(
                editor
                    .workspace
                    .property_values(row)
                    .unwrap()
                    .entries()
                    .is_empty()
            );
        });
        cx.simulate_keystrokes("escape secondary-z");
        assert_eq!(
            option_names(&editor, films, kind, cx),
            ["Film", "Serie", "Anime"]
        );
    }

    #[gpui::test]
    fn dragging_in_edit_property_reorders_the_options(cx: &mut TestAppContext) {
        let (workspace, films, kind, _) = films();
        let (editor, cx) = open_editor_on(cx, workspace, films, Caret::new(0, 0));
        click("header-cell-1", cx);
        click("edit-property", cx);
        drag_last_to_the_top(cx);
        assert_eq!(
            option_names(&editor, films, kind, cx),
            ["Anime", "Film", "Serie"]
        );
    }

    #[test]
    fn the_pointer_finds_the_place_between_the_lines() {
        let (first, second) = (SelectOptionId::new(), SelectOptionId::new());
        let lines = [
            (OptionLine::Heading(StatusGroup::ToDo), px(10.)),
            (OptionLine::Option(first, Some(StatusGroup::ToDo)), px(40.)),
            (OptionLine::Heading(StatusGroup::InProgress), px(70.)),
            (OptionLine::Heading(StatusGroup::Complete), px(100.)),
            (
                OptionLine::Option(second, Some(StatusGroup::Complete)),
                px(130.),
            ),
        ];
        let place = |before, group| Some(OptionPlace { before, group });
        assert_eq!(
            place_at(&lines, px(0.)),
            place(Some(first), Some(StatusGroup::ToDo)),
            "above everything: first of the first group"
        );
        assert_eq!(
            place_at(&lines, px(60.)),
            place(None, Some(StatusGroup::ToDo)),
            "last of the group above a heading"
        );
        assert_eq!(
            place_at(&lines, px(90.)),
            place(None, Some(StatusGroup::InProgress)),
            "into an empty group"
        );
        assert_eq!(
            place_at(&lines, px(500.)),
            place(None, Some(StatusGroup::Complete))
        );
    }
}
