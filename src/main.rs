//! # Atelier desktop app
//!
//! Entry point of the desktop application. This file only does the setup:
//! keyboard shortcuts, the macOS menu bar, and the main window. Everything
//! else lives in modules:
//!
//! - [`editor`]: the window: sidebar, top bar and block editor;
//! - [`navigation`]: back and forward between pages;
//! - [`theme`]: colors and typography (design tokens);
//! - [`sample`]: the demo pages shown at launch, and big generated ones;
//! - [`perf`]: timings printed with `--timings`;
//! - [`fonts`]: the fonts shipped with the app.
//!
//! The editing rules themselves live in `atelier-core` (the core repository,
//! next to this one).

mod editor;
mod fonts;
mod navigation;
mod perf;
mod sample;
mod theme;

use editor::Editor;
use gpui::{
    App, Bounds, Focusable, KeyBinding, Menu, MenuItem, QuitMode, TitlebarOptions, WindowBounds,
    WindowOptions, actions, point, prelude::*, px, size,
};

// App-level actions (see the note on `actions!` in editor.rs).
actions!(atelier, [Quit]);

/// Program entry point: builds the demo pages, then starts GPUI's event loop.
fn main() {
    perf::start();
    let (workspace, start_page) = sample::workspace_from_args();

    // Everything below runs once the app has launched. The program ends when
    // the user quits (Cmd+Q, or closing the last window).
    // Closing the last window quits the app (macOS apps usually keep
    // running; we will revisit this once there are several windows).
    gpui_platform::application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx: &mut App| {
            fonts::load_bundled_fonts(cx);
            bind_all_keys(cx);
            // Shortcuts depend on the keyboard layout (see `editor::bind_keys`):
            // switching from AZERTY to QWERTY, for example, registers them again.
            cx.on_keyboard_layout_change(|cx| {
                cx.clear_key_bindings();
                bind_all_keys(cx);
            })
            .detach();
            cx.on_action(|_: &Quit, cx| cx.quit());
            cx.set_menus(vec![Menu {
                name: "Atelier".into(),
                items: vec![MenuItem::action("Quit Atelier", Quit)],
                disabled: false,
            }]);
            let bounds = Bounds::centered(None, size(px(1200.), px(800.)), cx);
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
                        window_min_size: Some(size(px(720.), px(480.))),
                        // Identifier used by Linux desktops (Wayland) to group
                        // windows and find the app icon.
                        app_id: Some("atelier".into()),
                        ..Default::default()
                    },
                    |_, cx| cx.new(|cx| Editor::new(workspace, start_page, cx)),
                )
                .expect("could not open the main window");

            window
                .update(cx, |editor, window, cx| {
                    let focus_handle = editor.focus_handle(cx);
                    window.focus(&focus_handle, cx);
                    cx.activate(true);
                })
                .expect("the main window closed during startup");
        });
}

/// Registers every keyboard shortcut of the app: the editor's, then Quit.
fn bind_all_keys(cx: &mut App) {
    editor::bind_keys(cx);
    let quit_keys = if cfg!(target_os = "macos") {
        "cmd-q"
    } else {
        "ctrl-q"
    };
    cx.bind_keys([KeyBinding::new(quit_keys, Quit, None)]);
}
