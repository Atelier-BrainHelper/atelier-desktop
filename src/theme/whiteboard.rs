//! The sizes of whiteboards (ADR 0025): the dots that follow the zoom,
//! the zoom slider, document cards and the board's title.

use super::layout::TOP_BAR_HEIGHT;

// A whiteboard lies on the app's own background: the same colour, grain
// and dots ([`DOT_PITCH`], the palette's `dot`), the dots following the
// board's zoom.

/// The board's dots stay between this spacing on screen, in pixels, and
/// twice it, whatever the zoom: zooming out, every other dot fades away;
/// zooming in, new dots fade in between. The screen keeps about the same
/// number of dots.
pub const WHITEBOARD_MIN_DOT_SPACING: f32 = 12.;
/// Over how many pixels of spacing above [`WHITEBOARD_MIN_DOT_SPACING`]
/// the dots in between fade in: at 100 % (18 pixels) they are all there.
pub const WHITEBOARD_DOT_FADE_SPAN: f32 = 6.;

/// Width of the zoom menu's slider, in the bottom-right corner of a board.
pub const WHITEBOARD_ZOOM_SLIDER_WIDTH: f32 = 120.;
/// Thickness of the slider's track.
pub const WHITEBOARD_ZOOM_TRACK_HEIGHT: f32 = 2.;
/// Diameter of the slider's knob.
pub const WHITEBOARD_ZOOM_KNOB_SIZE: f32 = 12.;
/// The slider snaps to 100 % when this close to it, as a share of its
/// track.
pub const WHITEBOARD_ZOOM_SNAP: f32 = 0.03;
/// How long the view takes to glide back to the board centre.
pub const WHITEBOARD_CENTRE_GLIDE_MILLIS: u64 = 280;
/// Size of the cross marking the board centre, on screen whatever the zoom.
pub const WHITEBOARD_CENTRE_CROSS_SIZE: f32 = 9.;

/// Closest and farthest zoom of a whiteboard.
pub const WHITEBOARD_ZOOM_RANGE: (f32, f32) = (0.1, 4.);
/// Size of a document's card on a whiteboard, in canvas units.
pub const WHITEBOARD_CARD_WIDTH: f32 = 240.;
pub const WHITEBOARD_CARD_HEIGHT: f32 = 56.;
/// Corner radius, padding and text size of a card at 100 %.
pub const WHITEBOARD_CARD_RADIUS: f32 = 10.;
pub const WHITEBOARD_CARD_PADDING: f32 = 14.;
pub const WHITEBOARD_CARD_TEXT_SIZE: f32 = 15.;
/// Where the canvas's origin sits on screen when a board opens for the
/// first time, from the canvas's top-left corner, in pixels: under the
/// top bar and the board's title.
pub const WHITEBOARD_FIRST_VIEW_MARGIN: f32 = 120.;
/// Where the board's title sits, from the top-left corner of the board.
pub const WHITEBOARD_TITLE_TOP: f32 = TOP_BAR_HEIGHT + 8.;
pub const WHITEBOARD_TITLE_LEFT: f32 = 18.;
