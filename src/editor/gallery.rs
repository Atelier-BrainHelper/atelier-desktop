//! A database's gallery view (ADR 0008): a grid of cards, one per row the
//! view shows, in its order (its filters and sorts).
//!
//! The cards fill the gallery's width: as many columns as fit at
//! [`card_min_width`], stretched so the right edge lines up with the "New"
//! button above. The view's card size (small, medium or large) sets that
//! width and the cover's height.
//!
//! A card shows the page's cover, its icon and title, then the values of
//! the view's shown properties that aren't empty. A click on a value edits
//! it in place, as in the table; an empty value is filled in on the page. Covers come
//! as a band at the top of every card once one of the gallery's cards has
//! one (an empty band for the others), so the cards stay aligned. A click
//! elsewhere on a card opens its page in the side panel. A last card, "+ New page", adds a
//! row (with the values the view's filters ask for) and opens it.
//!
//! In full page, each line of cards is one item of the page's list, so
//! only the lines on screen are drawn, however many rows the database has.
//! The gallery shows its first [`GALLERY_CARDS_PER_LOAD`] cards, then "Load
//! more" adds as many again. Inside a page (see `inline_database`), the
//! grid is drawn in the database's block, as many cards as its row limit allows.

use std::sync::Arc;

use atelier_core::{
    BlockKind, CalendarDate, CardSize, DocumentId, Property, PropertyType, PropertyValue,
    SelectOptionId, ViewsOwner,
};
use gpui::{
    AnyElement, Context, CursorStyle, Div, ElementId, FontWeight, MouseButton, MouseDownEvent,
    ObjectFit, RenderImage, Stateful, canvas, div, img, prelude::*, px,
};

use super::decoded_images::ImageUse;
use super::material::{PaperCorners, paper_edge, paper_grain};
use super::table::{CellPlace, checkbox, find_option, option_pill, ui_icon};
use super::{Editor, ListItem, displayed_title};
use crate::theme;

/// Space between two cards, across and down.
const CARD_GAP: f32 = 16.;

/// The narrowest a card of `card_size` gets. A gallery fits as many
/// columns of cards as this allows, then stretches them to fill its width
/// exactly, so its right edge lines up with the "New" button above it.
pub(super) fn card_min_width(card_size: CardSize) -> f32 {
    match card_size {
        CardSize::Small => theme::GALLERY_SMALL_CARD_MIN_WIDTH,
        CardSize::Medium => theme::GALLERY_MEDIUM_CARD_MIN_WIDTH,
        CardSize::Large => theme::GALLERY_LARGE_CARD_MIN_WIDTH,
    }
}

/// The widest a stretched card of `card_size` gets: one pixel more and
/// another column would fit. Covers are decoded for this width.
pub(super) fn max_card_width(card_size: CardSize) -> f32 {
    2. * card_min_width(card_size) + CARD_GAP
}

/// Height of the cover band of a card of `card_size`.
pub(super) fn card_cover_height(card_size: CardSize) -> f32 {
    match card_size {
        CardSize::Small => theme::GALLERY_SMALL_COVER_HEIGHT,
        CardSize::Medium => theme::GALLERY_MEDIUM_COVER_HEIGHT,
        CardSize::Large => theme::GALLERY_LARGE_COVER_HEIGHT,
    }
}

/// How many columns of cards of `card_size` fit in a gallery
/// `gallery_width` wide (at least one).
fn cards_per_line(gallery_width: f32, card_size: CardSize) -> usize {
    ((gallery_width + CARD_GAP) / (card_min_width(card_size) + CARD_GAP))
        .floor()
        .max(1.) as usize
}

/// How wide each card is in a gallery `gallery_width` wide with
/// `columns` cards per line.
fn gallery_card_width(gallery_width: f32, columns: usize) -> f32 {
    (gallery_width - (columns - 1) as f32 * CARD_GAP) / columns as f32
}

/// Cards a full-page gallery shows at first, and adds at each "Load more".
pub(super) const GALLERY_CARDS_PER_LOAD: usize = 100;

/// Where a card is shown, which decides what it does and shows.
pub(super) enum CardRole {
    /// In a gallery: a click opens its page in the side panel, and it may
    /// show a cover, `cover_height` tall. Every card of a gallery is
    /// `height` tall (see `Editor::gallery_card_height`).
    Gallery {
        cover: CardCover,
        cover_height: f32,
        height: f32,
    },
    /// In a board: its page opens after a press that didn't drag it (see
    /// `card_drag`), and it never shows a cover.
    Board,
}

/// What a gallery's card shows above its title.
pub(super) enum CardCover {
    /// Nothing: no card of its gallery has a cover.
    Hidden,
    /// An empty band: its page has no cover (or it isn't decoded), but
    /// other cards of its gallery have one.
    Blank,
    /// Its page's cover, decoded at the card's size.
    Image(Arc<RenderImage>),
}

/// One value of a card, for [`Editor::render_card_value`].
struct CardValue<'a> {
    owner: ViewsOwner,
    row: DocumentId,
    property: &'a Property,
    value: Option<&'a PropertyValue>,
    /// Its place among the view's shown properties: names its element.
    index: usize,
}

/// Height of a card's value line, and of its field while it is edited.
pub(super) const CARD_VALUE_HEIGHT: f32 = 24.;
/// How far a card value's hover and field reach past its text.
const CARD_VALUE_PADDING_X: f32 = 4.;
/// Space between a card's title and values.
pub(super) const CARD_LINE_GAP: f32 = 6.;
/// Space around a card's title and values.
pub(super) const CARD_PADDING: f32 = 12.;
/// The shortest a card gets.
pub(super) const CARD_MIN_HEIGHT: f32 = 72.;
/// Text size of a card's values.
pub(super) const CARD_VALUE_TEXT_SIZE: f32 = 13.;
/// Height of each line of a card's text value, once wrapped.
pub(super) const CARD_VALUE_LINE_HEIGHT: f32 = 18.;
/// Space above and below a card's text value: one line of text is as
/// tall as a line of pills ([`CARD_VALUE_HEIGHT`]).
pub(super) const CARD_VALUE_PADDING_Y: f32 = 3.;
/// Space between a card's option pills, across and down.
pub(super) const CARD_PILL_GAP: f32 = 4.;
/// Element ids of a card's edited values, apart from the table's cells
/// and a row page's properties.
const CARD_VALUE_IDS: usize = usize::MAX / 4;

/// Whether cards show `property`'s values: not the title, which heads
/// the card, nor the times, which have no value yet.
pub(super) fn shows_on_cards(property: &Property) -> bool {
    !matches!(
        property.kind,
        PropertyType::Title | PropertyType::CreatedTime | PropertyType::LastEditedTime
    )
}

/// What a card shows for a value, read only: the same as a table cell. `None`
/// for an empty cell, and for the title and the times (the title heads the
/// card; the times have no value yet). Long values wrap.
///
/// `card_heights::CardValueMeasure` measures the same values without
/// drawing them: a change here goes there too.
fn value_preview(
    property: &Property,
    value: Option<&PropertyValue>,
    cx: &gpui::App,
) -> Option<AnyElement> {
    let text_line = |text: String| {
        div()
            .flex_1()
            .min_w_0()
            .py(px(CARD_VALUE_PADDING_Y))
            .line_height(px(CARD_VALUE_LINE_HEIGHT))
            .child(text)
            .into_any_element()
    };
    let pills = |kind: &PropertyType, option_ids: &[SelectOptionId], is_status: bool| {
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_wrap()
            .gap(px(CARD_PILL_GAP))
            .children(option_ids.iter().filter_map(|&option_id| {
                find_option(kind, option_id)
                    .map(|(name, color)| option_pill(name, color, is_status, cx))
            }))
            .into_any_element()
    };
    match (&property.kind, value?) {
        (PropertyType::Title | PropertyType::CreatedTime | PropertyType::LastEditedTime, _) => None,
        (PropertyType::Checkbox, PropertyValue::Checkbox(is_checked)) => Some(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(checkbox(*is_checked, cx))
                .child(
                    div()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(property.name.clone()),
                )
                .into_any_element(),
        ),
        (PropertyType::Number { format }, PropertyValue::Number(number)) => {
            Some(text_line(format.display(*number)))
        }
        (kind, PropertyValue::Select(option_id)) => Some(pills(kind, &[*option_id], false)),
        (kind, PropertyValue::Status(option_id)) => Some(pills(kind, &[*option_id], true)),
        (kind, PropertyValue::MultiSelect(option_ids)) if !option_ids.is_empty() => {
            Some(pills(kind, option_ids, false))
        }
        (
            _,
            PropertyValue::Text(text)
            | PropertyValue::Url(text)
            | PropertyValue::Email(text)
            | PropertyValue::Phone(text),
        ) if !text.trim().is_empty() => Some(text_line(text.clone())),
        (_, date @ PropertyValue::Date { .. }) => {
            date.date_label(CalendarDate::today()).map(text_line)
        }
        _ => None,
    }
}

impl Editor {
    /// A row's card: in a gallery its cover, then its page's icon and
    /// title, then the non-empty values of `shown_properties`. A gallery's
    /// card opens its page on click (see [`CardRole`]). Its width is the
    /// caller's: a gallery's or a board column's.
    pub(super) fn render_row_card(
        &self,
        owner: ViewsOwner,
        shown_properties: &[&Property],
        row: DocumentId,
        id: impl Into<ElementId>,
        role: CardRole,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let info = self.workspace.info(row);
        let title = displayed_title(info.map_or("", |info| info.title.as_str())).to_string();
        let values = self.workspace.property_values(row);
        let database = self.workspace.database(owner.database());
        let card_key = (owner, row);
        let previews: Vec<AnyElement> = shown_properties
            .iter()
            .enumerate()
            .filter_map(|(index, property)| {
                let value = values.zip(database).and_then(|(values, database)| {
                    database.source().visible_value(values, property.id)
                });
                self.render_card_value(
                    CardValue {
                        owner,
                        row,
                        property,
                        value,
                        index,
                    },
                    cx,
                )
            })
            .collect();
        let (opens_on_click, cover, cover_height, gallery_height) = match role {
            CardRole::Gallery {
                cover,
                cover_height,
                height,
            } => (true, cover, cover_height, Some(height)),
            CardRole::Board => (false, CardCover::Hidden, 0., None),
        };
        let in_gallery = gallery_height.is_some();
        let cover_band = match cover {
            CardCover::Hidden => None,
            CardCover::Blank => Some(cover_band(cover_height).bg(theme::palette(cx).hover)),
            // Clipping only cuts square corners: the image rounds its own
            // top corners to follow the card's.
            CardCover::Image(image) => Some(
                cover_band(cover_height).child(
                    img(image)
                        .size_full()
                        .rounded_t(px(CARD_RADIUS))
                        .object_fit(ObjectFit::Cover),
                ),
            ),
        };
        let content = div()
            .flex()
            .flex_col()
            .gap(px(CARD_LINE_GAP))
            .p(px(CARD_PADDING))
            .child(
                div()
                    .when(in_gallery, |title| {
                        title.h(px(CARD_VALUE_HEIGHT)).flex_none()
                    })
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(
                        self.render_row_icon(row, "card-icon", cx)
                            .debug_selector(move || format!("card-icon-{row:?}")),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(title),
                    ),
            )
            .children(previews);
        // Resting, the card lies flat in the menus' neutral colour; lifted,
        // it rises, casts a small shadow and takes a hint of the Paper's
        // tint (see `card_lift`).
        let lift = self.card_lift(card_key);
        let palette = theme::palette(cx);
        card(id)
            .when_some(gallery_height, |card, height| card.h(px(height)))
            .relative()
            .top(px(-theme::CARD_LIFT_HEIGHT * lift))
            .bg(palette.card_surface(lift))
            .when(lift > 0., |card| {
                card.shadow(vec![palette.card_shadow(lift)])
            })
            .on_hover(cx.listener(move |editor, hovered: &bool, _, cx| {
                editor.hover_card(card_key, *hovered, cx);
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |editor, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.focus(&editor.focus_handle, cx);
                    editor.open_row_menu(owner, row, event.position, cx);
                }),
            )
            .child(paper_grain(
                PaperCorners::Rounded(CARD_RADIUS),
                theme::PAPER_GRAIN,
            ))
            .child(
                div()
                    .relative()
                    .overflow_hidden()
                    .rounded(px(CARD_RADIUS))
                    .children(cover_band)
                    .child(content),
            )
            .child(paper_edge(CARD_RADIUS, palette))
            .when(opens_on_click, |card| {
                card.on_click(cx.listener(move |editor, _, window, cx| {
                    window.focus(&editor.focus_handle, cx);
                    editor.close_fields(cx);
                    editor.open_row_from(Some(owner), row, cx);
                }))
            })
    }

    /// One value of a card, which a click edits without opening the
    /// page: a text field or an options menu, as in the table, or a
    /// checkbox ticked at once. `None` for a property cards don't show
    /// (the title, the computed dates) or an empty value: an empty value
    /// is filled in on the page. In a read-only workspace the values are
    /// only drawn, and a click opens the page.
    fn render_card_value(
        &self,
        card_value: CardValue,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let CardValue {
            owner,
            row,
            property,
            value,
            index,
        } = card_value;
        if !shows_on_cards(property) {
            return None;
        }
        let property_id = property.id;
        let value_line = || {
            div()
                .id(("card-value", index))
                .debug_selector(move || format!("card-value-{row:?}-{index}"))
                // The hover and the field reach a little past the text,
                // which stays lined up with the title.
                .mx(px(-CARD_VALUE_PADDING_X))
                .px(px(CARD_VALUE_PADDING_X))
                .min_h(px(CARD_VALUE_HEIGHT))
                .flex()
                .items_center()
                .rounded(px(4.))
                .text_size(px(CARD_VALUE_TEXT_SIZE))
                .text_color(theme::palette(cx).text_muted)
        };
        if self.is_editing(row, property_id) {
            // The press and the click stay in the edited value: the card
            // neither starts a drag nor opens the page.
            let place = CellPlace {
                number: CARD_VALUE_IDS + index,
                owner: Some(owner),
                row,
            };
            let field_area = div()
                .w_full()
                .h(px(CARD_VALUE_HEIGHT))
                .flex()
                .items_center()
                .px(px(CARD_VALUE_PADDING_X))
                .rounded(px(4.))
                .overflow_hidden();
            return Some(
                value_line()
                    .px_0()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .text_color(theme::palette(cx).text)
                    .child(self.render_cell(field_area, place, property, value, cx))
                    .into_any_element(),
            );
        }
        let preview = value_preview(property, value, cx)?;
        if self.is_read_only() || self.is_database_locked(owner.database()) {
            return Some(value_line().child(preview).into_any_element());
        }
        let is_checkbox = property.kind == PropertyType::Checkbox;
        Some(
            value_line()
                .cursor(CursorStyle::PointingHand)
                .hover(|style| style.bg(theme::palette(cx).hover))
                .child(preview)
                .on_click(cx.listener(move |editor, _, window, cx| {
                    cx.stop_propagation();
                    if !editor.take_card_press_for_value() {
                        return;
                    }
                    window.focus(&editor.focus_handle, cx);
                    if is_checkbox {
                        editor.close_fields(cx);
                        editor.click_checkbox_cell(Some(owner), row, property_id, false, cx);
                    } else {
                        editor.start_cell_edit(row, property_id, cx);
                    }
                }))
                .into_any_element(),
        )
    }

    /// The rows whose cards a gallery shows: the first ones of its shown
    /// view, as many as "Load more" allows in full page, or as its row
    /// limit allows in a view block; then, in a view block, the rows just
    /// added (see [`Editor::kept_new_rows`]).
    pub(super) fn gallery_card_rows(&self, owner: ViewsOwner) -> Vec<DocumentId> {
        let database_id = owner.database();
        let mut rows = self.shown_rows(owner);
        let limit = if self.page().id == database_id {
            self.gallery_card_limit(owner)
        } else {
            self.inline_row_limit(owner)
        };
        // `shown_rows` puts the kept rows last.
        let kept_count = self.kept_new_rows(owner).len();
        let listed_count = rows.len() - kept_count;
        if listed_count > limit {
            rows.drain(limit..listed_count);
        }
        rows
    }

    /// Whether a gallery's cards show a cover band: when one of its cards'
    /// pages has a cover image.
    fn gallery_shows_covers(&self, card_rows: &[DocumentId]) -> bool {
        card_rows.iter().any(|&row| {
            self.workspace
                .info(row)
                .is_some_and(|info| info.cover.is_some())
        })
    }

    /// What `row`'s card shows above its title, in a gallery that shows
    /// covers or not. Its image must have been decoded for this frame (see
    /// [`Editor::keep_gallery_covers_decoded`]).
    fn card_cover(
        &self,
        row: DocumentId,
        gallery_shows_covers: bool,
        card_size: CardSize,
    ) -> CardCover {
        if !gallery_shows_covers {
            return CardCover::Hidden;
        }
        self.workspace
            .info(row)
            .and_then(|info| info.cover)
            .and_then(|image| {
                self.decoded_images
                    .copy(image, ImageUse::CardCover(card_size))
            })
            .map_or(CardCover::Blank, CardCover::Image)
    }

    /// Decodes the covers of the gallery cards that the list's item
    /// `item_index` shows, before it is drawn: a line of a full-page
    /// gallery, or a gallery inside the page.
    pub(super) fn keep_gallery_covers_decoded(
        &mut self,
        item_index: usize,
        cx: &mut Context<Self>,
    ) {
        let block_count = self.page().blocks.len();
        let (owner, card_rows): (ViewsOwner, Vec<DocumentId>) = if item_index < block_count {
            let block = &self.page().blocks[item_index];
            match block.kind {
                BlockKind::DatabaseView { database } => {
                    let owner = ViewsOwner::Block {
                        page: self.page().id,
                        block: block.id,
                        database,
                    };
                    if !self.shows_gallery(owner) {
                        return;
                    }
                    (owner, self.gallery_card_rows(owner))
                }
                _ => return,
            }
        } else {
            match self.pane.listed_items.get(item_index) {
                Some(&ListItem::GalleryLine {
                    database,
                    first_card,
                    card_count,
                    ..
                }) => {
                    let owner = ViewsOwner::Database(database);
                    let line_rows = self
                        .gallery_card_rows(owner)
                        .into_iter()
                        .skip(first_card)
                        .take(card_count)
                        .collect();
                    (owner, line_rows)
                }
                _ => return,
            }
        };
        let covers: Vec<_> = card_rows
            .iter()
            .filter_map(|&row| self.workspace.info(row).and_then(|info| info.cover))
            .collect();
        let card_size = self.gallery_card_size(owner);
        for cover in covers {
            self.keep_image_decoded(cover, ImageUse::CardCover(card_size), cx);
        }
    }

    /// How many cards a full-page gallery shows, before its "Load more".
    fn gallery_card_limit(&self, owner: ViewsOwner) -> usize {
        self.pane
            .gallery_card_limits
            .get(&owner)
            .copied()
            .unwrap_or(GALLERY_CARDS_PER_LOAD)
    }

    /// "Load more" under a full-page gallery: it shows
    /// [`GALLERY_CARDS_PER_LOAD`] more cards. Kept until the window closes.
    fn load_more_gallery_cards(&mut self, owner: ViewsOwner, cx: &mut Context<Self>) {
        let limit = self.gallery_card_limit(owner);
        self.pane
            .gallery_card_limits
            .insert(owner, limit + GALLERY_CARDS_PER_LOAD);
        cx.notify();
    }

    /// How many cards fit side by side in a full-page gallery, from its
    /// width in the last frame (at least one). Before the first frame, the
    /// list's width without its side padding stands in.
    fn gallery_cards_per_line(&self, owner: ViewsOwner) -> usize {
        cards_per_line(
            self.full_page_gallery_width(),
            self.gallery_card_size(owner),
        )
    }

    /// How big the cards of `owner`'s gallery are: its shown view's
    /// setting.
    pub(super) fn gallery_card_size(&self, owner: ViewsOwner) -> CardSize {
        self.workspace
            .database(owner.database())
            .map(|database| self.shown_view(owner, database).card_size)
            .unwrap_or_default()
    }

    /// A full-page gallery's width in the last frame. Before the first
    /// frame, the list's width without its side padding stands in: as
    /// noted at the start of the frame, since this is also read while the
    /// list lays out its items.
    fn full_page_gallery_width(&self) -> f32 {
        self.pane.gallery_width.get().map_or_else(
            || {
                let list_width = f32::from(self.pane.page_viewport.size.width);
                list_width - 2. * theme::DATABASE_SIDE_PADDING
            },
            f32::from,
        )
    }

    /// The items of the page's list for a full-page gallery: its shown
    /// cards by lines (the "+ New page" card ends the last line once every
    /// card is shown), then "Load more" when some are hidden.
    pub(super) fn gallery_list_items(&self, owner: ViewsOwner) -> Vec<ListItem> {
        let database_id = owner.database();
        let rows = self.shown_rows(owner);
        let shown_count = rows.len().min(self.gallery_card_limit(owner));
        let hidden_count = rows.len() - shown_count;
        let ends_with_new_card = hidden_count == 0;
        let slot_count = shown_count + usize::from(ends_with_new_card);
        let cards_per_line = self.gallery_cards_per_line(owner);
        // Every line is as tall as the gallery's tallest card: a value
        // changing anywhere can change every line's height.
        let card_height = self.full_page_gallery_card_height(owner, cards_per_line);
        let mut items = Vec::with_capacity(slot_count.div_ceil(cards_per_line) + 1);
        let mut first_card = 0;
        while first_card < slot_count {
            let card_count = cards_per_line.min(slot_count - first_card);
            let line_rows = &rows[first_card..(first_card + card_count).min(shown_count)];
            items.push(ListItem::GalleryLine {
                database: database_id,
                first_card,
                card_count,
                columns: cards_per_line,
                content: self.gallery_line_fingerprint(line_rows, card_height),
            });
            first_card += card_count;
        }
        if hidden_count > 0 {
            items.push(ListItem::GalleryLoadMore {
                database: database_id,
                hidden_count,
            });
        }
        items
    }

    /// How tall every card of a full-page gallery is, with `columns`
    /// cards per line (see `Editor::gallery_card_height`).
    fn full_page_gallery_card_height(&self, owner: ViewsOwner, columns: usize) -> f32 {
        let Some(database) = self.workspace.database(owner.database()) else {
            return CARD_MIN_HEIGHT;
        };
        let view = self.shown_view(owner, database);
        let shown_properties: Vec<&Property> = database.source().shown_properties(view).collect();
        let card_rows = self.gallery_card_rows(owner);
        self.gallery_card_height(
            owner,
            &card_rows,
            &shown_properties,
            self.gallery_cover_height(owner, &card_rows),
            gallery_card_width(self.full_page_gallery_width(), columns),
        )
    }

    /// How tall the cover band of `owner`'s gallery's cards is: none
    /// when none of `card_rows` has a cover.
    fn gallery_cover_height(&self, owner: ViewsOwner, card_rows: &[DocumentId]) -> f32 {
        if self.gallery_shows_covers(card_rows) {
            card_cover_height(self.gallery_card_size(owner))
        } else {
            0.
        }
    }

    /// A fingerprint of what a line of cards shows: its pages, their icons,
    /// titles, covers and values, and the cards' height. It changes when
    /// the line could change height, so the list measures it again.
    fn gallery_line_fingerprint(&self, line_rows: &[DocumentId], card_height: f32) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        card_height.to_bits().hash(&mut hasher);
        for &row in line_rows {
            row.hash(&mut hasher);
            if let Some(info) = self.workspace.info(row) {
                info.title.hash(&mut hasher);
                format!("{:?}", info.icon).hash(&mut hasher);
                info.cover.hash(&mut hasher);
            }
            format!("{:?}", self.workspace.property_values(row)).hash(&mut hasher);
        }
        hasher.finish()
    }

    /// One line of a full-page gallery: the cards at `card_indexes` among
    /// the shown ones, the last being "+ New page" once every card is
    /// shown, in a grid of `columns`.
    pub(super) fn render_gallery_line(
        &self,
        owner: ViewsOwner,
        card_indexes: std::ops::Range<usize>,
        columns: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let first_card = card_indexes.start;
        let database_id = owner.database();
        let Some(database) = self.workspace.database(database_id) else {
            return div().into_any_element();
        };
        let view = self.shown_view(owner, database);
        let shown_properties: Vec<&Property> = database.source().shown_properties(view).collect();
        let card_rows = self.gallery_card_rows(owner);
        let shows_covers = self.gallery_shows_covers(&card_rows);
        let card_size = self.gallery_card_size(owner);
        let card_height = self.full_page_gallery_card_height(owner, columns);
        let editor_id = cx.entity_id();
        let cards = card_indexes.map(|index| match card_rows.get(index) {
            Some(&row) => self
                .render_row_card(
                    owner,
                    &shown_properties,
                    row,
                    ("gallery-card", index),
                    CardRole::Gallery {
                        cover: self.card_cover(row, shows_covers, card_size),
                        cover_height: card_cover_height(card_size),
                        height: card_height,
                    },
                    cx,
                )
                .debug_selector(move || format!("gallery-card-{index}"))
                .into_any_element(),
            _ => self.render_new_gallery_card(owner, cx),
        });
        // The line measures the gallery's width as it is drawn: when the
        // window was resized, the columns were worked out from the old
        // width, and another frame redraws them.
        let gallery_width = self.pane.gallery_width.clone();
        let width_probe = canvas(
            move |bounds, _, cx| {
                let measured = bounds.size.width;
                if gallery_width.get() != Some(measured) {
                    gallery_width.set(Some(measured));
                    if cards_per_line(f32::from(measured), card_size) != columns {
                        cx.defer(move |cx| cx.notify(editor_id));
                    }
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        // Every line has the same columns, so a short last line keeps the
        // cards' width.
        div()
            .relative()
            .child(width_probe)
            .when(first_card == 0, |line| line.pt(px(12.)))
            .pb(px(CARD_GAP))
            .grid()
            .grid_cols(columns as u16)
            .items_start()
            .gap(px(CARD_GAP))
            .children(cards)
            .into_any_element()
    }

    /// "Load more" under a full-page gallery showing only its first cards.
    pub(super) fn render_gallery_load_more(
        &self,
        owner: ViewsOwner,
        hidden_count: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .pb(px(16.))
            .child(
                load_more_button(
                    "gallery-load-more",
                    hidden_count.min(GALLERY_CARDS_PER_LOAD),
                    cx,
                )
                .debug_selector(|| "gallery-load-more".to_string())
                .w(px(card_min_width(CardSize::Medium)))
                .on_click(cx.listener(move |editor, _, _, cx| {
                    editor.load_more_gallery_cards(owner, cx);
                })),
            )
            .into_any_element()
    }

    /// The "+ New page" card ending a gallery: adds a row and opens it. A
    /// read-only workspace leaves its place empty.
    fn render_new_gallery_card(&self, owner: ViewsOwner, cx: &mut Context<Self>) -> AnyElement {
        if self.is_read_only() {
            return div().into_any_element();
        }
        new_page_card("gallery-new-card", cx)
            .debug_selector(|| "gallery-new-card".to_string())
            .on_click(cx.listener(move |editor, _, window, cx| {
                window.focus(&editor.focus_handle, cx);
                editor.add_table_row(owner, cx);
            }))
            .into_any_element()
    }

    /// A gallery inside a page: the cards of the first rows its shown view
    /// shows (its row limit), then the cards just added, then "+ New
    /// page", in one grid.
    ///
    /// Every card has the same height (see `gallery_card_height`), so
    /// only the lines of cards near the screen are drawn, as a view
    /// block's table draws its rows: empty space of the same height
    /// stands for the others. The last line is always drawn: "+ New page"
    /// may make it shorter.
    pub(super) fn render_inline_gallery(
        &self,
        block_index: usize,
        owner: ViewsOwner,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let database_id = owner.database();
        let Some(database) = self.workspace.database(database_id) else {
            return div().into_any_element();
        };
        let view = self.shown_view(owner, database);
        let shown_properties: Vec<&Property> = database.source().shown_properties(view).collect();
        let card_rows = self.gallery_card_rows(owner);
        let shows_covers = self.gallery_shows_covers(&card_rows);
        let card_size = self.gallery_card_size(owner);
        // In a page, the gallery is as wide as the page's text.
        let columns = cards_per_line(theme::PAGE_WIDTH, card_size);
        let card_height = self.gallery_card_height(
            owner,
            &card_rows,
            &shown_properties,
            self.gallery_cover_height(owner, &card_rows),
            gallery_card_width(theme::PAGE_WIDTH, columns),
        );
        // The cards just added come last, with no "…" before them: they
        // open in the side panel, where their title is typed.
        let mut slots: Vec<GallerySlot> = card_rows
            .iter()
            .enumerate()
            .map(|(index, &row)| GallerySlot::Card(index, row))
            .collect();
        slots.push(GallerySlot::NewCard);
        let line_count = slots.len().div_ceil(columns);
        let line_pitch = card_height + CARD_GAP;
        let drawn_lines = self.view_block_drawn_rows(block_index, owner, line_count, line_pitch);
        let drawn_end = drawn_lines.end.min(line_count);
        let drawn_start = drawn_lines.start.min(drawn_end);
        let mut render_lines = |lines: std::ops::Range<usize>| -> AnyElement {
            let first_slot = lines.start * columns;
            let end_slot = (lines.end * columns).min(slots.len());
            let slot_elements: Vec<AnyElement> = slots[first_slot..end_slot]
                .iter()
                .map(|slot| match *slot {
                    GallerySlot::Card(index, row) => self
                        .render_row_card(
                            owner,
                            &shown_properties,
                            row,
                            ("gallery-card", index),
                            CardRole::Gallery {
                                cover: self.card_cover(row, shows_covers, card_size),
                                cover_height: card_cover_height(card_size),
                                height: card_height,
                            },
                            cx,
                        )
                        .debug_selector(move || format!("gallery-card-{index}"))
                        .into_any_element(),
                    GallerySlot::NewCard => self.render_new_gallery_card(owner, cx),
                })
                .collect();
            div()
                .pb(px(CARD_GAP))
                .grid()
                .grid_cols(columns as u16)
                .items_start()
                .gap(px(CARD_GAP))
                .children(slot_elements)
                .into_any_element()
        };
        let lines_space = |line_count: usize| {
            div()
                .flex_none()
                .h(px(line_count as f32 * line_pitch))
                .into_any_element()
        };
        let mut parts = vec![
            self.view_block_rows_top_probe(owner),
            lines_space(drawn_start),
        ];
        if drawn_start < drawn_end {
            parts.push(render_lines(drawn_start..drawn_end));
        }
        if drawn_end < line_count {
            parts.push(lines_space(line_count - 1 - drawn_end));
            parts.push(render_lines(line_count - 1..line_count));
        }
        div()
            .debug_selector(move || format!("gallery-{database_id:?}"))
            .pt(px(12.))
            .flex()
            .flex_col()
            .children(parts)
            .into_any_element()
    }
}

/// A place in a view block's gallery grid.
enum GallerySlot {
    /// The card of a row: its index among the gallery's cards, and the row.
    Card(usize, DocumentId),
    /// "+ New page", last.
    NewCard,
}

/// The band at the top of a card that holds its cover, `height` tall, its
/// top corners rounded like the card's.
fn cover_band(height: f32) -> Div {
    div()
        .w_full()
        .rounded_t(px(CARD_RADIUS))
        .h(px(height))
        .flex_none()
        .overflow_hidden()
}

/// An empty card: a bordered box, lit under the mouse. The caller sets its
/// width.
fn card(id: impl Into<ElementId>) -> Stateful<Div> {
    div()
        .id(id)
        .min_h(px(72.))
        .flex()
        .flex_col()
        .rounded(px(CARD_RADIUS))
        .text_size(px(14.))
        .cursor(CursorStyle::PointingHand)
}

/// Rounding of a card's corners.
const CARD_RADIUS: f32 = 8.;

/// "Load more" at the end of a gallery or a board column that shows only
/// its first cards: `count` more come with a click. The caller sets its
/// width and what a click does.
pub(super) fn load_more_button(
    id: impl Into<ElementId>,
    count: usize,
    cx: &gpui::App,
) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(32.))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .rounded(px(6.))
        .text_size(px(14.))
        .text_color(theme::palette(cx).text_muted)
        .cursor(CursorStyle::PointingHand)
        .hover(|style| style.bg(theme::palette(cx).hover))
        .child(ui_icon("icons/arrow-down.svg", 14.).text_color(theme::palette(cx).text_muted))
        .child(format!("Load {count} more"))
}

/// "…" before the cards just added at the end of a board column in a
/// view block, when cards are hidden in between: the new cards were added
/// at the end.
pub(super) fn hidden_cards_gap(cx: &gpui::App) -> Div {
    div()
        .min_h(px(32.))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(14.))
        .text_color(theme::palette(cx).text_muted)
        .child("…")
}

/// The "+ New page" card ending a gallery or a board column. The caller
/// sets its width and what a click does.
pub(super) fn new_page_card(id: impl Into<ElementId>, cx: &gpui::App) -> Stateful<Div> {
    // Not a page yet: a plain outline, no Paper.
    card(id)
        .border_1()
        .border_color(theme::palette(cx).stroke)
        .hover(|style| style.bg(theme::palette(cx).hover))
        .min_h(px(44.))
        .p(px(12.))
        .items_center()
        .justify_center()
        .flex_row()
        .gap(px(6.))
        .text_color(theme::palette(cx).text_muted)
        .child(ui_icon("icons/plus.svg", 16.).text_color(theme::palette(cx).text_muted))
        .child("New page")
}

#[cfg(test)]
mod tests {
    use atelier_core::{Caret, PropertyId, ViewLayout, Workspace};
    use gpui::{Pixels, TestAppContext, VisualTestContext};

    use super::*;
    use crate::editor::icon_picker::IconTarget;
    use crate::editor::test_support::{click, is_drawn, open_editor_on};

    /// A "Books" database with an "Author" column and rows Dune and Emma.
    fn books() -> (Workspace, DocumentId, PropertyId, [DocumentId; 2]) {
        let mut workspace = Workspace::new();
        let books = workspace.create_database("Books");
        let author = workspace
            .add_property(books, "Author", PropertyType::Text)
            .unwrap();
        let rows = [("Dune", "Frank Herbert"), ("Emma", "Jane Austen")].map(|(title, writer)| {
            let row = workspace.add_database_row(books, title).unwrap();
            workspace
                .set_property_value(row, author, PropertyValue::Text(writer.to_string()))
                .unwrap();
            row
        });
        (workspace, books, author, rows)
    }

    /// Opens the shown view's "Layout type" page.
    fn open_layout_type(cx: &mut VisualTestContext) {
        click("view-settings", cx);
        click("view-layout-type", cx);
    }

    #[gpui::test]
    fn a_gallery_shows_one_card_per_row_and_a_click_opens_it(cx: &mut TestAppContext) {
        let (mut workspace, books, _, [dune, _]) = books();
        let view = workspace.database(books).unwrap().views()[0].id;
        workspace
            .edit_views(ViewsOwner::Database(books), |views| {
                views.set_view_layout(view, ViewLayout::Gallery)
            })
            .unwrap();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        assert!(is_drawn("gallery-card-0", cx));
        assert!(is_drawn("gallery-card-1", cx));
        assert!(!is_drawn("header-cell-0", cx), "no table header");
        click("gallery-card-0", cx);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.panel_page(), Some(dune));
        });
    }

    /// A "Books" gallery of `row_count` books.
    fn big_gallery(row_count: usize) -> (Workspace, DocumentId) {
        let mut workspace = Workspace::new();
        let books = workspace.create_database("Books");
        for number in 0..row_count {
            workspace
                .add_database_row(books, format!("Book {number}"))
                .unwrap();
        }
        let view = workspace.database(books).unwrap().views()[0].id;
        workspace
            .edit_views(ViewsOwner::Database(books), |views| {
                views.set_view_layout(view, ViewLayout::Gallery)
            })
            .unwrap();
        (workspace, books)
    }

    #[gpui::test]
    fn a_click_on_a_cards_icon_changes_it_without_opening_the_page(cx: &mut TestAppContext) {
        let (mut workspace, books, _, [dune, _]) = books();
        let view = workspace.database(books).unwrap().views()[0].id;
        workspace
            .edit_views(ViewsOwner::Database(books), |views| {
                views.set_view_layout(view, ViewLayout::Gallery)
            })
            .unwrap();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click(format!("card-icon-{dune:?}").leak(), cx);
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.history.current_document(),
                books,
                "still on the gallery"
            );
            let picker = editor.icon_picker.as_ref().expect("the picker opens");
            assert_eq!(picker.target, IconTarget::Page(dune));
        });
    }

    /// The books as a gallery, opened at 1200 × 800.
    fn books_gallery(
        workspace: Workspace,
        books: DocumentId,
        cx: &mut TestAppContext,
    ) -> (gpui::Entity<Editor>, &mut VisualTestContext) {
        let mut workspace = workspace;
        let view = workspace.database(books).unwrap().views()[0].id;
        workspace
            .edit_views(ViewsOwner::Database(books), |views| {
                views.set_view_layout(view, ViewLayout::Gallery)
            })
            .unwrap();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1200.), px(800.)));
        cx.run_until_parked();
        (editor, cx)
    }

    #[gpui::test]
    fn a_click_on_a_cards_value_edits_it_in_place(cx: &mut TestAppContext) {
        let (workspace, books, author, [dune, _]) = books();
        let (editor, cx) = books_gallery(workspace, books, cx);
        // The author is the second shown property, after the title.
        click(format!("card-value-{dune:?}-1").leak(), cx);
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.history.current_document(),
                books,
                "the page stays closed"
            );
            assert!(editor.is_editing(dune, author));
        });
        cx.simulate_keystrokes("secondary-a");
        cx.simulate_input("F. Herbert");
        cx.simulate_keystrokes("enter");
        editor.read_with(cx, |editor, _| {
            assert!(!editor.is_editing(dune, author));
            let values = editor.workspace.property_values(dune).unwrap();
            let database = editor.workspace.database(books).unwrap();
            assert_eq!(
                database.source().visible_value(values, author),
                Some(&PropertyValue::Text("F. Herbert".to_string()))
            );
        });
    }

    #[gpui::test]
    fn a_click_beside_the_values_still_opens_the_page(cx: &mut TestAppContext) {
        let (workspace, books, _, [dune, _]) = books();
        let (editor, cx) = books_gallery(workspace, books, cx);
        click(format!("card-icon-{dune:?}").leak(), cx);
        cx.simulate_keystrokes("escape");
        let card = cx.debug_bounds("gallery-card-0").unwrap();
        // The bottom right corner: no value there.
        let beside = card.bottom_right() - gpui::point(px(6.), px(6.));
        cx.simulate_click(beside, gpui::Modifiers::none());
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.panel_page(), Some(dune));
        });
    }

    #[gpui::test]
    fn a_big_gallery_draws_only_the_lines_on_screen(cx: &mut TestAppContext) {
        let (workspace, books) = big_gallery(GALLERY_CARDS_PER_LOAD);
        let (_, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1200.), px(800.)));
        assert!(is_drawn("gallery-card-0", cx));
        assert!(is_drawn("gallery-card-1", cx), "several cards per line");
        assert!(
            !is_drawn("gallery-card-99", cx),
            "the last lines are far below the window"
        );
    }

    #[gpui::test]
    fn load_more_shows_the_next_cards(cx: &mut TestAppContext) {
        let (workspace, books) = big_gallery(GALLERY_CARDS_PER_LOAD + 30);
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        let load_more = |editor: &Editor| {
            editor.pane.listed_items.iter().find_map(|item| match item {
                ListItem::GalleryLoadMore { hidden_count, .. } => Some(*hidden_count),
                _ => None,
            })
        };
        editor.read_with(cx, |editor, _| assert_eq!(load_more(editor), Some(30)));
        editor.update(cx, |editor, cx| {
            editor.load_more_gallery_cards(ViewsOwner::Database(books), cx)
        });
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            assert_eq!(load_more(editor), None, "every card is shown");
            let shown_cards: usize = editor
                .pane
                .listed_items
                .iter()
                .map(|item| match item {
                    ListItem::GalleryLine { card_count, .. } => *card_count,
                    _ => 0,
                })
                .sum();
            assert_eq!(
                shown_cards,
                GALLERY_CARDS_PER_LOAD + 30 + 1,
                "and the new card"
            );
        });
    }

    #[gpui::test]
    fn a_card_shows_its_page_cover_and_the_others_a_blank_band(cx: &mut TestAppContext) {
        let (mut workspace, books, _, [dune, emma]) = books();
        let photo = image::RgbImage::from_pixel(800, 600, image::Rgb([20, 120, 200]));
        let mut png = Vec::new();
        image::DynamicImage::ImageRgb8(photo)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let image = workspace.add_image(png).unwrap();
        workspace.edit_page(dune, |page| {
            page.cover = Some(atelier_core::PageCover::centered(image));
        });
        let view = workspace.database(books).unwrap().views()[0].id;
        workspace
            .edit_views(ViewsOwner::Database(books), |views| {
                views.set_view_layout(view, ViewLayout::Gallery)
            })
            .unwrap();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        assert!(is_drawn("gallery-card-0", cx));
        editor.read_with(cx, |editor, _| {
            let copy = editor
                .decoded_images
                .copy(image, ImageUse::CardCover(CardSize::Medium))
                .expect("decoded to draw");
            assert!(
                copy.size(0).width.0 <= 2 * max_card_width(CardSize::Medium) as i32,
                "a copy at the card's size"
            );
            assert!(matches!(
                editor.card_cover(dune, true, CardSize::Medium),
                CardCover::Image(_)
            ));
            assert!(matches!(
                editor.card_cover(emma, true, CardSize::Medium),
                CardCover::Blank
            ));
            let card_rows = editor.gallery_card_rows(ViewsOwner::Database(books));
            assert!(editor.gallery_shows_covers(&card_rows));
        });
    }

    #[gpui::test]
    fn without_covers_cards_have_no_band(cx: &mut TestAppContext) {
        let (workspace, books) = big_gallery(3);
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        editor.read_with(cx, |editor, _| {
            let card_rows = editor.gallery_card_rows(ViewsOwner::Database(books));
            assert!(!editor.gallery_shows_covers(&card_rows));
            assert!(matches!(
                editor.card_cover(card_rows[0], false, CardSize::Medium),
                CardCover::Hidden
            ));
        });
    }

    #[gpui::test]
    fn the_new_card_adds_a_row_and_opens_it(cx: &mut TestAppContext) {
        let (mut workspace, books, _, _) = books();
        let view = workspace.database(books).unwrap().views()[0].id;
        workspace
            .edit_views(ViewsOwner::Database(books), |views| {
                views.set_view_layout(view, ViewLayout::Gallery)
            })
            .unwrap();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("gallery-new-card", cx);
        editor.read_with(cx, |editor, _| {
            let rows = editor
                .workspace
                .database(books)
                .unwrap()
                .source()
                .rows()
                .to_vec();
            assert_eq!(rows.len(), 3);
            assert_eq!(editor.panel_page(), Some(rows[2]));
        });
    }

    #[gpui::test]
    fn layout_type_switches_a_table_to_a_gallery(cx: &mut TestAppContext) {
        let (workspace, books, _, _) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        assert!(is_drawn("header-cell-0", cx));
        open_layout_type(cx);
        click("view-layout-gallery", cx);
        assert!(is_drawn("gallery-card-0", cx));
        assert!(!is_drawn("header-cell-0", cx));
        editor.read_with(cx, |editor, _| {
            let database = editor.workspace.database(books).unwrap();
            assert_eq!(database.views()[0].layout, ViewLayout::Gallery);
        });
        // Undo brings the table back.
        cx.simulate_keystrokes("secondary-z");
        assert!(is_drawn("header-cell-0", cx));
    }

    /// The left and right edges of the element tagged `selector`.
    fn edges(selector: &'static str, cx: &mut VisualTestContext) -> (Pixels, Pixels) {
        cx.run_until_parked();
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is drawn"));
        (bounds.left(), bounds.right())
    }

    #[gpui::test]
    fn a_full_line_of_cards_ends_under_the_new_button(cx: &mut TestAppContext) {
        let (workspace, books) = big_gallery(12);
        let (_, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1200.), px(800.)));
        let (first_left, first_right) = edges("gallery-card-0", cx);
        let (_, new_button_right) = edges("new-row-button", cx);
        let card_width = first_right - first_left;
        assert!(
            card_width >= px(card_min_width(CardSize::Medium)),
            "{card_width:?}"
        );
        let per_line = ((new_button_right - first_left + px(CARD_GAP))
            / (card_width + px(CARD_GAP)))
        .round() as usize;
        let last_of_line: &'static str =
            Box::leak(format!("gallery-card-{}", per_line - 1).into_boxed_str());
        let (_, line_right) = edges(last_of_line, cx);
        assert!(
            (line_right - new_button_right).abs() < px(1.),
            "the line ends at {line_right:?}, the button at {new_button_right:?}"
        );
    }

    #[gpui::test]
    fn the_last_line_keeps_the_width_of_the_cards(cx: &mut TestAppContext) {
        // One card and "+ New page": a short line, whatever the width.
        let (workspace, books) = big_gallery(1);
        let (_, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1200.), px(800.)));
        let (left, right) = edges("gallery-card-0", cx);
        let (new_left, new_right) = edges("gallery-new-card", cx);
        assert!((right - left) - (new_right - new_left) < px(1.));
        assert!(right - left >= px(card_min_width(CardSize::Medium)));
        let (_, new_button_right) = edges("new-row-button", cx);
        assert!(new_right < new_button_right, "a short line doesn't stretch");
    }

    #[gpui::test]
    fn an_inline_gallery_ends_under_its_new_button(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let notes = workspace.create_page("Notes");
        let (books, block) = workspace
            .create_database_view(
                notes,
                1,
                atelier_core::ViewSource::New {
                    title: "Books".into(),
                },
            )
            .unwrap();
        let owner = ViewsOwner::Block {
            page: notes,
            block,
            database: books,
        };
        for title in ["Dune", "Emma", "Ubik"] {
            workspace.add_database_row(books, title).unwrap();
        }
        let view = workspace.views(owner).unwrap()[0].id;
        workspace
            .edit_views(owner, |views| {
                views.set_view_layout(view, ViewLayout::Gallery)
            })
            .unwrap();
        let (_, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1200.), px(800.)));
        let (first_left, first_right) = edges("gallery-card-0", cx);
        let (_, second_right) = edges("gallery-card-1", cx);
        let (_, new_button_right) = edges("new-row-button", cx);
        assert!(first_right - first_left >= px(card_min_width(CardSize::Medium)));
        assert!(
            (second_right - new_button_right).abs() < px(1.),
            "two cards per line in a page, ending at {new_button_right:?}: {second_right:?}"
        );
    }

    /// A lifted card rises out of its line: the line must not be clipped,
    /// or the card's top and its shadow are cut off (from the second line).
    #[gpui::test]
    fn gallery_lines_are_not_clipped(cx: &mut TestAppContext) {
        let (workspace, books) = big_gallery(12);
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1200.), px(800.)));
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            let gallery_lines: Vec<usize> = (0..editor.pane.listed_items.len())
                .filter(|&index| {
                    matches!(
                        editor.pane.listed_items.get(index),
                        Some(ListItem::GalleryLine { .. })
                    )
                })
                .collect();
            assert!(gallery_lines.len() > 1);
            for index in gallery_lines {
                assert!(!editor.item_scrolls_sideways(index), "line {index}");
            }
        });
    }

    #[gpui::test]
    fn a_card_lifts_under_the_pointer_and_settles_when_it_leaves(cx: &mut TestAppContext) {
        let (workspace, books) = big_gallery(2);
        let rows = workspace.database(books).unwrap().source().rows().to_vec();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1200.), px(800.)));
        cx.run_until_parked();
        let key = (ViewsOwner::Database(books), rows[0]);
        let over_card = cx.debug_bounds("gallery-card-0").unwrap().center();
        cx.simulate_mouse_move(over_card, None, gpui::Modifiers::none());
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| assert!(editor.is_card_lifted(key)));
        let far_away = gpui::point(px(5.), px(780.));
        cx.simulate_mouse_move(far_away, None, gpui::Modifiers::none());
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| assert!(!editor.is_card_lifted(key)));
    }

    #[gpui::test]
    fn a_gallery_inside_a_page_shows_its_cards(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let notes = workspace.create_page("Notes");
        let (books, block) = workspace
            .create_database_view(
                notes,
                1,
                atelier_core::ViewSource::New {
                    title: "Books".into(),
                },
            )
            .unwrap();
        // The block shows its own views (ADR 0023).
        let owner = ViewsOwner::Block {
            page: notes,
            block,
            database: books,
        };
        workspace.add_database_row(books, "Dune").unwrap();
        let view = workspace.views(owner).unwrap()[0].id;
        workspace
            .edit_views(owner, |views| {
                views.set_view_layout(view, ViewLayout::Gallery)
            })
            .unwrap();
        let (_, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        assert!(is_drawn("inline-database-1", cx));
        assert!(is_drawn("gallery-card-0", cx));
        assert!(is_drawn("gallery-new-card", cx));
    }

    #[gpui::test]
    fn a_card_added_in_a_gallery_view_block_shows_last(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let notes = workspace.create_page("Notes");
        let (books, block) = workspace
            .create_database_view(
                notes,
                1,
                atelier_core::ViewSource::New {
                    title: "Books".into(),
                },
            )
            .unwrap();
        let owner = ViewsOwner::Block {
            page: notes,
            block,
            database: books,
        };
        for number in 0..30 {
            workspace
                .add_database_row(books, format!("Book {number}"))
                .unwrap();
        }
        let view = workspace.views(owner).unwrap()[0].id;
        workspace
            .edit_views(owner, |views| {
                views.set_view_layout(view, ViewLayout::Gallery)?;
                views.set_row_limit(view, atelier_core::RowLimit::Ten)
            })
            .unwrap();
        let (_, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1200.), px(8000.)));
        click("new-row-button", cx);
        // The 10 cards shown, then the new one, with no "…": it opens in
        // the side panel.
        assert!(!is_drawn("view-block-gap-1", cx));
        assert!(is_drawn("gallery-card-10", cx));
        assert!(!is_drawn("gallery-card-11", cx));
        // "Load more" counts the hidden cards, not the new one.
        click("view-block-load-more-1", cx);
        assert!(
            is_drawn("gallery-card-20", cx),
            "20 cards, then the new one"
        );
        assert!(!is_drawn("gallery-card-21", cx));
    }

    #[gpui::test]
    fn every_card_is_as_tall_as_the_tallest_one(cx: &mut TestAppContext) {
        let (mut workspace, books) = big_gallery(2);
        let summary = workspace
            .add_property(books, "Summary", PropertyType::Text)
            .unwrap();
        let first_book = workspace.database(books).unwrap().source().rows()[0];
        let long_text = "A desert planet, a noble family, a spice that everyone wants. ".repeat(4);
        workspace
            .set_property_value(first_book, summary, PropertyValue::Text(long_text))
            .unwrap();
        let (_, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1200.), px(800.)));
        cx.run_until_parked();
        let first_card = cx.debug_bounds("gallery-card-0").unwrap();
        let second_card = cx.debug_bounds("gallery-card-1").unwrap();
        assert_eq!(second_card.size.height, first_card.size.height);
        // The summary wraps on several lines, and the card was measured
        // to hold them all, with its padding below.
        let summary_index = 1;
        let summary_line = cx
            .debug_bounds(format!("card-value-{first_book:?}-{summary_index}").leak())
            .unwrap();
        assert!(
            summary_line.size.height > px(3. * CARD_VALUE_LINE_HEIGHT),
            "it wraps: {:?}",
            summary_line.size.height
        );
        let room_below = first_card.bottom() - summary_line.bottom();
        assert!(
            (room_below - px(CARD_PADDING)).abs() < px(1.),
            "the card ends right under its last value: {room_below:?}"
        );
    }

    #[gpui::test]
    fn a_view_block_gallery_draws_only_the_cards_near_the_screen(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let notes = workspace.create_page("Notes");
        let (books, block) = workspace
            .create_database_view(
                notes,
                1,
                atelier_core::ViewSource::New {
                    title: "Books".into(),
                },
            )
            .unwrap();
        let owner = ViewsOwner::Block {
            page: notes,
            block,
            database: books,
        };
        for number in 0..100 {
            workspace
                .add_database_row(books, format!("Book {number}"))
                .unwrap();
        }
        let view = workspace.views(owner).unwrap()[0].id;
        workspace
            .edit_views(owner, |views| {
                views.set_view_layout(view, ViewLayout::Gallery)?;
                views.set_row_limit(view, atelier_core::RowLimit::Hundred)
            })
            .unwrap();
        let (_, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1200.), px(800.)));
        cx.run_until_parked();
        // A second frame, once the block knows where its cards start.
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        assert!(is_drawn("gallery-card-0", cx));
        assert!(!is_drawn("gallery-card-90", cx), "far below the screen");
        // The empty space stands for exactly the lines not drawn: the
        // last line, "+ New page" alone, is where the grid puts it.
        let columns = cards_per_line(theme::PAGE_WIDTH, CardSize::Medium);
        let line_count = 101_usize.div_ceil(columns);
        let first_card = cx.debug_bounds("gallery-card-0").unwrap();
        let pitch = f32::from(first_card.size.height) + CARD_GAP;
        let first_card_top = first_card.top();
        let new_card_top = cx.debug_bounds("gallery-new-card").unwrap().top();
        assert_eq!(
            new_card_top - first_card_top,
            px((line_count - 1) as f32 * pitch)
        );
    }

    #[gpui::test]
    fn the_card_size_sets_how_many_cards_fit_on_a_line(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let notes = workspace.create_page("Notes");
        let (books, block) = workspace
            .create_database_view(
                notes,
                1,
                atelier_core::ViewSource::New {
                    title: "Books".into(),
                },
            )
            .unwrap();
        let owner = ViewsOwner::Block {
            page: notes,
            block,
            database: books,
        };
        for number in 0..8 {
            workspace
                .add_database_row(books, format!("Book {number}"))
                .unwrap();
        }
        let view = workspace.views(owner).unwrap()[0].id;
        workspace
            .edit_views(owner, |views| {
                views.set_view_layout(view, ViewLayout::Gallery)
            })
            .unwrap();
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1200.), px(2000.)));
        cx.run_until_parked();
        let first_card_on_second_line = |cx: &mut VisualTestContext| {
            let first_top = cx.debug_bounds("gallery-card-0").unwrap().top();
            (1..8)
                .find(|&index| {
                    let selector = format!("gallery-card-{index}").leak();
                    cx.debug_bounds(selector).unwrap().top() > first_top
                })
                .unwrap()
        };
        assert_eq!(first_card_on_second_line(cx), 2, "medium: two per line");
        for (choice, cards_per_line) in [("view-card-size-large", 1), ("view-card-size-small", 4)] {
            editor.update(cx, |editor, cx| editor.toggle_view_menu(owner, cx));
            cx.run_until_parked();
            click("view-card-size", cx);
            click(choice, cx);
            editor.update(cx, |editor, cx| editor.close_view_menu(cx));
            cx.run_until_parked();
            assert_eq!(first_card_on_second_line(cx), cards_per_line, "{choice}");
        }
    }

    #[gpui::test]
    fn only_a_gallery_offers_a_card_size(cx: &mut TestAppContext) {
        let (workspace, books) = big_gallery(1);
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        let owner = ViewsOwner::Database(books);
        editor.update(cx, |editor, cx| editor.toggle_view_menu(owner, cx));
        cx.run_until_parked();
        assert!(is_drawn("view-card-size", cx));
        editor.update(cx, |editor, cx| {
            editor.close_view_menu(cx);
            let view = editor.workspace.views(owner).unwrap()[0].id;
            editor
                .workspace
                .edit_views(owner, |views| {
                    views.set_view_layout(view, ViewLayout::Table)
                })
                .unwrap();
            editor.toggle_view_menu(owner, cx);
        });
        cx.run_until_parked();
        assert!(!is_drawn("view-card-size", cx));
    }

    #[gpui::test]
    fn a_view_can_open_its_pages_in_full_page(cx: &mut TestAppContext) {
        let (workspace, books, _, [dune, _]) = books();
        let owner = ViewsOwner::Database(books);
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        editor.update(cx, |editor, cx| editor.toggle_view_menu(owner, cx));
        cx.run_until_parked();
        click("view-page-opening", cx);
        click("view-page-opening-full-page", cx);
        editor.update(cx, |editor, cx| editor.close_view_menu(cx));
        cx.run_until_parked();
        // Dune's title, in the table.
        click("cell-0", cx);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.panel_page(), None, "no side panel");
            assert_eq!(editor.page().id, dune, "the row's page instead of the view");
        });
        cx.simulate_keystrokes("secondary-[");
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| assert_eq!(editor.page().id, books));
    }

    #[gpui::test]
    fn a_view_can_open_its_pages_in_the_centre(cx: &mut TestAppContext) {
        let (workspace, books, _, [dune, _]) = books();
        let owner = ViewsOwner::Database(books);
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1400.), px(900.)));
        editor.update(cx, |editor, cx| editor.toggle_view_menu(owner, cx));
        cx.run_until_parked();
        click("view-page-opening", cx);
        click("view-page-opening-centre", cx);
        editor.update(cx, |editor, cx| editor.close_view_menu(cx));
        cx.run_until_parked();
        click("cell-0", cx);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.panel_page(), Some(dune));
            assert_eq!(
                editor.history.current_document(),
                books,
                "the view stays under it"
            );
        });
        assert!(is_drawn("centred-panel-veil", cx));
        // Centred: as far from the window's left as from its right.
        let panel = cx.debug_bounds("side-panel").unwrap();
        let page_area = cx.debug_bounds("centred-panel-veil").unwrap();
        let room_left = panel.left() - page_area.left();
        let room_right = page_area.right() - panel.right();
        assert!(
            (room_left - room_right).abs() < px(1.),
            "{room_left:?} {room_right:?}"
        );
        // A press on the veil closes it.
        let veil_corner = page_area.origin + gpui::point(px(10.), px(10.));
        cx.simulate_click(veil_corner, gpui::Modifiers::none());
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| assert_eq!(editor.panel_page(), None));
    }

    #[gpui::test]
    fn command_o_grows_a_centred_page_into_the_full_page(cx: &mut TestAppContext) {
        let (mut workspace, books, _, [dune, _]) = books();
        let owner = ViewsOwner::Database(books);
        let view = workspace.database(books).unwrap().views()[0].id;
        workspace
            .edit_views(owner, |views| {
                views.set_page_opening(view, atelier_core::PageOpening::Centre)
            })
            .unwrap();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("cell-0", cx);
        assert!(is_drawn("centred-panel-veil", cx));
        cx.simulate_keystrokes("secondary-o");
        cx.run_until_parked();
        // Step 1: the panel's content fades out; the panel stays open.
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.panel_page(), Some(dune));
            assert!(editor.panel_motion.is_fading_out());
        });
        assert!(is_drawn("centred-panel-veil", cx));
        // Steps 2 and 3, once faded out.
        editor.update(cx, |editor, cx| {
            let faded_out =
                std::time::Instant::now() + crate::editor::panel_motion::CENTRED_FADE_OUT_DURATION;
            editor.advance_panel_motion(faded_out, cx);
        });
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.history.current_document(), dune);
            assert_eq!(editor.panel_page(), None);
        });
        assert!(!is_drawn("centred-panel-veil", cx));
        // The page grows from the panel's place in the centre, not from
        // the right edge.
        assert!(is_drawn("centred-growth", cx));
        assert!(!is_drawn("left-page", cx));
        let growing = cx.debug_bounds("centred-growth-card").unwrap();
        let page_area = cx.debug_bounds("centred-growth").unwrap();
        assert!(
            growing.size.width < page_area.size.width,
            "it starts smaller"
        );
        editor.update(cx, |editor, _| editor.panel_motion.finish());
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        assert!(!is_drawn("centred-growth", cx), "gone once grown");
    }
}
