//! The height of a gallery's cards, worked out without drawing them.
//!
//! Every card of a gallery is as tall as its tallest card: the one whose
//! values, once wrapped, take the most lines. So the cards line up, and a
//! view block's gallery knows where each line of cards is without drawing
//! it (see `gallery::render_inline_gallery`), the way its table does with
//! rows of one height.
//!
//! The values are measured with the text system, as `gallery`'s
//! `value_preview` draws them: text wraps at the card's width, option pills
//! wrap as a flex line does. The height is kept until the workspace, the
//! cards, their width or the day changes.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use atelier_core::{
    CalendarDate, DocumentId, Property, PropertyType, PropertyValue, SelectOptionId, ViewsOwner,
};
use gpui::{FontId, IndentAdjustment, LineFragment, LineWrapperHandle, TextSystem, font, px};

use super::Editor;
use super::gallery::{
    CARD_LINE_GAP, CARD_MIN_HEIGHT, CARD_PADDING, CARD_PILL_GAP, CARD_VALUE_HEIGHT,
    CARD_VALUE_LINE_HEIGHT, CARD_VALUE_PADDING_Y, CARD_VALUE_TEXT_SIZE, shows_on_cards,
};
use super::table::{PILL_DOT_GAP, PILL_DOT_SIZE, PILL_PADDING_X, TABLE_TEXT_SIZE, find_option};
use crate::theme;

/// A gallery's card height, with what it was worked out from.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct KeptCardHeight {
    /// A fingerprint of the workspace's revision, the cards, their
    /// width, their properties, their covers and the day.
    fingerprint: u64,
    height: f32,
}

impl Editor {
    /// How tall every card of `owner`'s gallery is: as tall as the
    /// tallest of `card_rows`, showing `shown_properties` at `card_width`
    /// (and a cover band when `shows_covers`). At least
    /// [`CARD_MIN_HEIGHT`].
    pub(super) fn gallery_card_height(
        &self,
        owner: ViewsOwner,
        card_rows: &[DocumentId],
        shown_properties: &[&Property],
        shows_covers: bool,
        card_width: f32,
    ) -> f32 {
        let today = CalendarDate::today();
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        self.workspace.revision().hash(&mut hasher);
        card_rows.hash(&mut hasher);
        for property in shown_properties {
            property.id.hash(&mut hasher);
        }
        shows_covers.hash(&mut hasher);
        card_width.to_bits().hash(&mut hasher);
        format!("{today:?}").hash(&mut hasher);
        let fingerprint = hasher.finish();
        if let Some(kept) = self.pane.gallery_card_heights.borrow().get(&owner)
            && kept.fingerprint == fingerprint
        {
            return kept.height;
        }
        let height = self.measure_gallery_card_height(
            owner,
            card_rows,
            shown_properties,
            shows_covers,
            card_width,
            today,
        );
        self.pane.gallery_card_heights.borrow_mut().insert(
            owner,
            KeptCardHeight {
                fingerprint,
                height,
            },
        );
        height
    }

    /// [`Editor::gallery_card_height`], measured again.
    fn measure_gallery_card_height(
        &self,
        owner: ViewsOwner,
        card_rows: &[DocumentId],
        shown_properties: &[&Property],
        shows_covers: bool,
        card_width: f32,
        today: CalendarDate,
    ) -> f32 {
        let database = self.workspace.database(owner.database());
        let mut measure = CardValueMeasure::new(
            self.text_system.clone(),
            card_width - 2. * CARD_PADDING,
            today,
        );
        let tallest_values = card_rows
            .iter()
            .map(|&row| {
                let values = self.workspace.property_values(row);
                shown_properties
                    .iter()
                    .filter_map(|property| {
                        let value = values.zip(database).and_then(|(values, database)| {
                            database.source().visible_value(values, property.id)
                        });
                        measure.value_height(property, value)
                    })
                    .map(|value_height| CARD_LINE_GAP + value_height)
                    .sum::<f32>()
            })
            .fold(0., f32::max);
        let cover = if shows_covers {
            theme::GALLERY_COVER_HEIGHT
        } else {
            0.
        };
        // The title takes one line, as tall as a value's.
        (cover + 2. * CARD_PADDING + CARD_VALUE_HEIGHT + tallest_values).max(CARD_MIN_HEIGHT)
    }
}

/// Measures how tall a card's values are once wrapped in a card
/// `inner_width` wide (without its padding), as `value_preview` draws
/// them.
struct CardValueMeasure {
    text_system: Arc<TextSystem>,
    /// Wraps text values, in their font and size.
    text_wrapper: LineWrapperHandle,
    /// The font of the option pills.
    pill_font: FontId,
    /// The width of each option pill measured, by its name and whether it
    /// has a status's dot.
    pill_widths: HashMap<(String, bool), f32>,
    inner_width: f32,
    today: CalendarDate,
}

impl CardValueMeasure {
    fn new(text_system: Arc<TextSystem>, inner_width: f32, today: CalendarDate) -> Self {
        let text_wrapper =
            text_system.line_wrapper(font(theme::UI_FONT_FAMILY), px(CARD_VALUE_TEXT_SIZE));
        let pill_font = text_system.resolve_font(&font(theme::UI_FONT_FAMILY));
        Self {
            text_system,
            text_wrapper,
            pill_font,
            pill_widths: HashMap::new(),
            inner_width,
            today,
        }
    }

    /// How tall `value` of `property` is on a card. `None` when the card
    /// doesn't show it: the same cases as `value_preview`.
    fn value_height(&mut self, property: &Property, value: Option<&PropertyValue>) -> Option<f32> {
        if !shows_on_cards(property) {
            return None;
        }
        match (&property.kind, value?) {
            (PropertyType::Checkbox, PropertyValue::Checkbox(_)) => Some(CARD_VALUE_HEIGHT),
            (PropertyType::Number { format }, PropertyValue::Number(number)) => {
                Some(self.text_height(&format.display(*number)))
            }
            (kind, PropertyValue::Select(option_id)) => {
                Some(self.pills_height(kind, &[*option_id], false))
            }
            (kind, PropertyValue::Status(option_id)) => {
                Some(self.pills_height(kind, &[*option_id], true))
            }
            (kind, PropertyValue::MultiSelect(option_ids)) if !option_ids.is_empty() => {
                Some(self.pills_height(kind, option_ids, false))
            }
            (
                _,
                PropertyValue::Text(text)
                | PropertyValue::Url(text)
                | PropertyValue::Email(text)
                | PropertyValue::Phone(text),
            ) if !text.trim().is_empty() => Some(self.text_height(text)),
            (_, date @ PropertyValue::Date { .. }) => date
                .date_label(self.today)
                .map(|label| self.text_height(&label)),
            _ => None,
        }
    }

    /// How tall `text` is once wrapped: its lines, and the space above
    /// and below them.
    fn text_height(&mut self, text: &str) -> f32 {
        let inner_width = px(self.inner_width);
        let line_count: usize = text
            .split('\n')
            .map(|paragraph| {
                let breaks = self
                    .text_wrapper
                    .wrap_line(
                        &[LineFragment::text(paragraph)],
                        inner_width,
                        IndentAdjustment::default(),
                    )
                    .count();
                breaks + 1
            })
            .sum();
        (line_count as f32 * CARD_VALUE_LINE_HEIGHT + 2. * CARD_VALUE_PADDING_Y)
            .max(CARD_VALUE_HEIGHT)
    }

    /// How tall the pills of `option_ids` are, put side by side and
    /// wrapped to the card's width.
    fn pills_height(
        &mut self,
        kind: &PropertyType,
        option_ids: &[SelectOptionId],
        is_status: bool,
    ) -> f32 {
        let mut line_count = 1;
        let mut line_width = 0.;
        for &option_id in option_ids {
            let Some((name, _)) = find_option(kind, option_id) else {
                continue;
            };
            let pill_width = self.pill_width(name, is_status);
            if line_width > 0. && line_width + CARD_PILL_GAP + pill_width > self.inner_width {
                line_count += 1;
                line_width = pill_width;
            } else if line_width > 0. {
                line_width += CARD_PILL_GAP + pill_width;
            } else {
                line_width = pill_width;
            }
        }
        line_count as f32 * CARD_VALUE_HEIGHT + (line_count - 1) as f32 * CARD_PILL_GAP
    }

    /// How wide the pill of the option `name` is (see `option_pill`).
    fn pill_width(&mut self, name: &str, is_status: bool) -> f32 {
        let key = (name.to_string(), is_status);
        if let Some(&width) = self.pill_widths.get(&key) {
            return width;
        }
        let text_width: f32 = name
            .chars()
            .map(|character| {
                self.text_system
                    .advance(self.pill_font, px(TABLE_TEXT_SIZE), character)
                    .map_or(0., |advance| f32::from(advance.width))
            })
            .sum();
        let dot = if is_status {
            PILL_DOT_SIZE + PILL_DOT_GAP
        } else {
            0.
        };
        let width = text_width + 2. * PILL_PADDING_X + dot;
        self.pill_widths.insert(key, width);
        width
    }
}
