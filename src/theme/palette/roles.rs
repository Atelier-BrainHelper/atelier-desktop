//! What the interface derives from the tokens: the same few colours at the
//! strength a given role needs (a see-through accent for drop targets, the
//! Paper's opacity in each mode, the one overlay shadow…). Keeping them
//! here, named after their role, keeps the strengths consistent across the
//! app.

use gpui::{BoxShadow, Hsla, point, px};

use super::Palette;
use crate::theme::appearance::Mode;
use crate::theme::colour::mix;
use crate::theme::paper;

/// How much of its colour something that can't be used right now keeps:
/// see-through, so it stays visible but faint on every surface.
const DISABLED_OPACITY: f32 = 0.35;

impl Palette {
    /// Unavailable text, such as the back arrow with no page to go back to.
    pub fn text_disabled(&self) -> Hsla {
        self.text.opacity(DISABLED_OPACITY)
    }

    /// An icon that can't be used right now.
    pub fn icon_disabled(&self) -> Hsla {
        self.icon.opacity(DISABLED_OPACITY)
    }

    /// Selected blocks (Escape, Shift+arrows, a drag across blocks):
    /// lighter than a text selection.
    pub fn block_selection(&self) -> Hsla {
        self.selection.opacity(0.65)
    }

    /// The accent, lightly: a chip of the search, a setting the view
    /// applies, a table row ticked with its box, a drop area.
    pub fn accent_wash(&self) -> Hsla {
        self.accent.opacity(0.1)
    }

    /// Rows a Shift+click would select, while Shift is held over a row's
    /// box: half as strong as selected rows.
    pub fn accent_preview_wash(&self) -> Hsla {
        self.accent.opacity(0.05)
    }

    /// What a dragged page or block would go inside.
    pub fn drop_target(&self) -> Hsla {
        self.accent.opacity(0.18)
    }

    /// The flash of the block a search result leads to, at its strongest.
    /// Each frame scales it down (see `block_flash`).
    pub fn block_flash(&self) -> Hsla {
        self.accent.opacity(0.22)
    }

    /// The outline of the sidebar row the keyboard acts on.
    pub fn keyboard_outline(&self) -> Hsla {
        self.accent.opacity(0.55)
    }

    /// The cross marking a whiteboard's centre: the accent, barely there.
    pub fn whiteboard_centre_cross(&self) -> Hsla {
        self.accent.opacity(0.35)
    }

    /// The shortcut in a hover tooltip, quieter than its name.
    pub fn tooltip_shortcut(&self) -> Hsla {
        self.tooltip_text.opacity(0.6)
    }

    /// A hovered window button, when the app draws them (Linux).
    pub fn window_button_hover(&self) -> Hsla {
        self.text.opacity(0.16)
    }

    /// The Paper's colour over the softened content under it.
    pub fn paper_tint(&self) -> Hsla {
        self.paper.opacity(match self.mode {
            Mode::Light => paper::PAPER_OPACITY_LIGHT,
            Mode::Dark => paper::PAPER_OPACITY_DARK,
        })
    }

    /// Whether menus are made of the Paper (dark mode) rather than tracing
    /// paper (light mode).
    pub fn menus_are_paper(&self) -> bool {
        self.mode == Mode::Dark
    }

    /// The colour over what a menu softens: the Paper in dark mode, a
    /// nearly opaque tracing paper in light mode.
    pub fn menu_tint(&self) -> Hsla {
        if self.menus_are_paper() {
            self.paper_tint()
        } else {
            self.surface.opacity(paper::TRACING_PAPER_OPACITY)
        }
    }

    /// The colour the sidebar's list fades into at its scrolling edges:
    /// the sheet when pinned, the Paper over the page when floating, and
    /// in between while it moves (`floating_amount` from 0 to 1).
    pub fn sidebar_scroll_fade(&self, floating_amount: f32) -> Hsla {
        let floating = self.page.blend(self.paper_tint());
        mix(self.app_background, floating, floating_amount)
    }

    /// The fill of the sidebar's search field and favourite tiles: a
    /// field on the sheet when pinned, a field of the Paper when floating
    /// (an opaque field would vanish into the dark Paper), and in between
    /// while it moves (`floating_amount` from 0 to 1).
    pub fn sidebar_field(&self, floating_amount: f32) -> Hsla {
        mix(self.field, self.paper_field, floating_amount)
    }

    /// The sidebar's search field under the pointer, pinned or floating
    /// as in [`Palette::sidebar_field`].
    pub fn sidebar_field_hover(&self, floating_amount: f32) -> Hsla {
        mix(self.selected_row, self.paper_selected_row, floating_amount)
    }

    /// The one shadow of the app, under what floats (the floating sidebar,
    /// menus, the search palette), at `strength` (1 when fully shown).
    pub fn overlay_shadow(&self, strength: f32) -> BoxShadow {
        BoxShadow {
            color: self.shadow.opacity(strength),
            offset: point(px(0.), px(paper::OVERLAY_SHADOW_OFFSET)),
            blur_radius: px(paper::OVERLAY_SHADOW_BLUR),
            spread_radius: px(0.),
            inset: false,
        }
    }

    /// A gallery's or a board's card, lifted by `lift` (0 resting, 1
    /// under the pointer): the neutral surface of the menus, taking a hint
    /// of the Paper's tint as it lifts. Always opaque: a see-through card
    /// would show its own shadow through it.
    pub fn card_surface(&self, lift: f32) -> Hsla {
        mix(self.surface, self.paper, lift * paper::CARD_LIFTED_TINT)
    }

    /// The shadow under a lifted card, at `lift` (1 when fully lifted).
    pub fn card_shadow(&self, lift: f32) -> BoxShadow {
        BoxShadow {
            color: self.shadow.opacity(lift),
            offset: point(px(0.), px(paper::CARD_SHADOW_OFFSET)),
            blur_radius: px(paper::CARD_SHADOW_BLUR),
            spread_radius: px(0.),
            inset: false,
        }
    }

    /// The 1 px highlight inside the Paper's top edge.
    pub fn paper_highlight(&self) -> BoxShadow {
        BoxShadow {
            color: self.edge,
            offset: point(px(0.), px(1.)),
            blur_radius: px(0.),
            spread_radius: px(0.),
            inset: true,
        }
    }
}
