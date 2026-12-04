//! Tests of the palette: the reference values of the specimen, and the
//! rules every tint must keep in both modes (legible text, near-neutral
//! greys, a sheet darker than the page in dark mode…).

use super::*;
use crate::theme::colour::{Oklch, contrast_ratio, hex};
use atelier_core::OptionColor;

/// Every tint in both modes.
fn every_palette() -> impl Iterator<Item = Palette> {
    Tint::ALL
        .into_iter()
        .flat_map(|tint| Mode::ALL.map(|mode| Palette::new(tint, mode)))
}

#[test]
fn the_default_palette_gives_the_reference_tokens() {
    // Values written by make_tokens.py into atelier.tokens.json.
    let light = Palette::new(Tint::Blue, Mode::Light);
    assert_eq!(hex(light.app_background), "#f6f7f7");
    assert_eq!(hex(light.page), "#fefeff");
    assert_eq!(hex(light.paper), "#eff3f8");
    assert_eq!(hex(light.text), "#323334");
    assert_eq!(hex(light.stroke), "#cbd2d9");
    assert_eq!(hex(light.accent), "#2d72d3");
    assert_eq!(hex(light.cta), "#366fb8");

    let dark = Palette::new(Tint::Blue, Mode::Dark);
    assert_eq!(hex(dark.app_background), "#121417");
    assert_eq!(hex(dark.page), "#181a1b");
    assert_eq!(hex(dark.text), "#e4e4e5");
    assert_eq!(hex(dark.stroke), "#313941");
    assert_eq!(hex(dark.check), "#3673cb");
}

#[test]
fn carbon_strokes_take_a_quarter_of_the_hue() {
    let carbon = Palette::new(Tint::Carbon, Mode::Light);
    assert_eq!(hex(carbon.stroke), "#d0d1d3");
    assert_eq!(
        hex(Palette::new(Tint::Carbon, Mode::Dark).stroke),
        "#37383a"
    );
}

#[test]
fn the_text_reads_well_on_every_surface() {
    for palette in every_palette() {
        for (surface_name, surface) in [
            ("page", palette.page),
            ("sheet", palette.app_background),
            ("code", palette.code_background),
            ("callout", palette.callout_background),
        ] {
            let contrast = contrast_ratio(palette.text, surface);
            assert!(
                contrast >= 7.,
                "{:?} {:?}: text on {surface_name} is {contrast:.2}",
                palette.tint,
                palette.mode
            );
        }
    }
}

#[test]
fn secondary_text_and_icons_stay_legible() {
    for palette in every_palette() {
        // ADR 0044's muted text (lightness .60 in light mode) reads at
        // about 3.9: under the 4.5 asked of body text, above the 3 of large
        // text, and above the app's earlier grey.
        let muted = contrast_ratio(palette.text_muted, palette.page);
        let icon = contrast_ratio(palette.icon, palette.page);
        assert!(
            muted >= 3.5,
            "{:?} {:?}: {muted:.2}",
            palette.tint,
            palette.mode
        );
        assert!(
            icon >= 3.,
            "{:?} {:?}: {icon:.2}",
            palette.tint,
            palette.mode
        );
    }
}

#[test]
fn the_label_of_a_call_to_action_reads_on_it() {
    for palette in every_palette() {
        let contrast = contrast_ratio(palette.cta_text, palette.cta);
        assert!(
            contrast >= 3.,
            "{:?} {:?}: {contrast:.2}",
            palette.tint,
            palette.mode
        );
        let soft = contrast_ratio(palette.cta_soft_text, palette.cta_soft);
        assert!(
            soft >= 4.5,
            "{:?} {:?}: {soft:.2}",
            palette.tint,
            palette.mode
        );
    }
}

#[test]
fn a_white_tick_shows_on_a_ticked_to_do() {
    let white = Oklch::new(1., 0., 0.).to_hsla();
    for palette in every_palette() {
        let contrast = contrast_ratio(white, palette.check);
        assert!(
            contrast >= 3.,
            "{:?} {:?}: {contrast:.2}",
            palette.tint,
            palette.mode
        );
    }
}

#[test]
fn links_stand_out_from_the_page() {
    for palette in every_palette() {
        let contrast = contrast_ratio(palette.accent, palette.page);
        assert!(
            contrast >= 3.,
            "{:?} {:?}: {contrast:.2}",
            palette.tint,
            palette.mode
        );
    }
}

#[test]
fn bars_and_tooltips_are_legible() {
    for palette in every_palette() {
        for (name, text, background) in [
            ("notice", palette.notice_text, palette.notice_background),
            ("Bin", palette.bin_text, palette.bin_background),
            ("tooltip", palette.tooltip_text, palette.tooltip_background),
        ] {
            let contrast = contrast_ratio(text, palette.page.blend(background));
            assert!(
                contrast >= 4.5,
                "{:?} {:?}: {name} is {contrast:.2}",
                palette.tint,
                palette.mode
            );
        }
    }
}

#[test]
fn the_page_and_the_sheet_are_nearly_grey() {
    for palette in every_palette() {
        for colour in [palette.page, palette.app_background, palette.text] {
            let rgba = colour.to_rgb();
            let spread = rgba.r.max(rgba.g).max(rgba.b) - rgba.r.min(rgba.g).min(rgba.b);
            assert!(
                spread < 0.025,
                "{:?} {:?}: {}",
                palette.tint,
                palette.mode,
                hex(colour)
            );
        }
    }
}

#[test]
fn sidebar_fields_show_on_the_sheet_and_on_the_floating_paper() {
    for palette in every_palette() {
        let floating_paper = palette.page.blend(palette.paper_tint());
        for (place, background, floating_amount) in [
            ("sheet", palette.app_background, 0.),
            ("Paper", floating_paper, 1.),
        ] {
            let field = background.blend(palette.sidebar_field(floating_amount));
            let difference = (field.to_rgb().r - background.to_rgb().r).abs()
                + (field.to_rgb().g - background.to_rgb().g).abs()
                + (field.to_rgb().b - background.to_rgb().b).abs();
            assert!(
                difference > 0.06,
                "{:?} {:?}: a field on the {place} differs by {difference:.3}",
                palette.tint,
                palette.mode
            );
        }
    }
}

#[test]
fn the_page_stands_out_from_the_sheet_in_both_modes() {
    for tint in Tint::ALL {
        let light = Palette::new(tint, Mode::Light);
        assert!(light.page.l > light.app_background.l, "{tint:?}");
        let dark = Palette::new(tint, Mode::Dark);
        assert!(dark.page.l > dark.app_background.l, "{tint:?}");
    }
}

#[test]
fn dark_mode_is_dark_and_light_mode_light() {
    for tint in Tint::ALL {
        assert!(Palette::new(tint, Mode::Light).page.l > 0.9, "{tint:?}");
        assert!(Palette::new(tint, Mode::Dark).page.l < 0.2, "{tint:?}");
    }
}

#[test]
fn every_tint_has_its_own_accent() {
    for mode in Mode::ALL {
        for (index, tint) in Tint::ALL.iter().enumerate() {
            for other in &Tint::ALL[index + 1..] {
                assert_ne!(
                    hex(Palette::new(*tint, mode).accent),
                    hex(Palette::new(*other, mode).accent),
                    "{tint:?} and {other:?} in {mode:?}"
                );
            }
        }
    }
}

#[test]
fn option_chips_are_legible_in_both_modes() {
    let options = [
        OptionColor::Default,
        OptionColor::Gray,
        OptionColor::Brown,
        OptionColor::Orange,
        OptionColor::Yellow,
        OptionColor::Green,
        OptionColor::Blue,
        OptionColor::Purple,
        OptionColor::Pink,
        OptionColor::Red,
    ];
    for palette in every_palette() {
        for option in options {
            let (background, text) = palette.option_colors(option);
            let contrast = contrast_ratio(text, palette.page.blend(background));
            assert!(
                contrast >= 4.5,
                "{:?} {:?} {option:?}: {contrast:.2}",
                palette.tint,
                palette.mode
            );
        }
    }
}
