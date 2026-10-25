//! # Atelier desktop app
//!
//! Entry point of the desktop application. This file only does the setup:
//! keyboard shortcuts, the macOS menu bar, and the main window. Everything
//! else lives in modules:
//!
//! - [`editor`]: the block editor (input handling and drawing);
//! - [`theme`]: colors and typography (design tokens);
//! - [`sample`]: the demo page shown at launch.
//!
//! The editing rules themselves live in `atelier-core` (the core repository,
//! next to this one).

mod editor;
mod sample;
mod theme;

use editor::Editor;
use gpui::{
    App, Application, Bounds, Focusable, KeyBinding, Menu, MenuItem, TitlebarOptions, WindowBounds,
    WindowOptions, actions, point, prelude::*, px, size,
};

// App-level actions (see the note on `actions!` in editor.rs).
actions!(atelier, [Quit]);

/// Program entry point: builds the demo page, then starts GPUI's event loop.
fn main() {
    let page = sample::page_from_args();

    // Everything below runs once the app has launched. The program ends when
    // the user quits (Cmd+Q, or closing the last window).
    Application::new().run(move |cx: &mut App| {
        editor::bind_keys(cx);
        let quit_keys = if cfg!(target_os = "macos") {
            "cmd-q"
        } else {
            "ctrl-q"
        };
        cx.bind_keys([KeyBinding::new(quit_keys, Quit, None)]);
        cx.on_action(|_: &Quit, cx| cx.quit());
        cx.set_menus(vec![Menu {
            name: "Atelier".into(),
            items: vec![MenuItem::action("Quit Atelier", Quit)],
        }]);
        // Closing the last window quits the app (macOS apps usually keep
        // running; we will revisit this once there are several windows).
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let bounds = Bounds::centered(None, size(px(980.), px(760.)), cx);
        let window = cx
            .open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    // Transparent title bar: our content goes up to the top
                    // edge of the window, like Notion or Arc.
                    titlebar: Some(TitlebarOptions {
                        title: Some("Atelier".into()),
                        appears_transparent: true,
                        traffic_light_position: Some(point(px(14.), px(13.))),
                    }),
                    window_min_size: Some(size(px(480.), px(360.))),
                    // Identifier used by Linux desktops (Wayland) to group
                    // windows and find the app icon.
                    app_id: Some("atelier".into()),
                    ..Default::default()
                },
                |_, cx| cx.new(|cx| Editor::new(page, cx)),
            )
            .expect("could not open the main window");

        window
            .update(cx, |editor, window, cx| {
                window.focus(&editor.focus_handle(cx));
                cx.activate(true);
            })
            .expect("the main window closed during startup");
    });
}
