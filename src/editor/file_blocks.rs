//! Files attached to a page (`BlockKind::File`): a paperclip, the file's
//! name and size, then "Open" and "Save a copy…".
//!
//! The file itself is kept encrypted in the workspace (`Workspace::add_file`).
//! - "Open" writes a decrypted copy in a folder of the system's temporary
//!   folder and opens it with the system's app for its kind. That folder is
//!   emptied each time the app starts: decrypted copies don't stay around.
//! - "Save a copy…" asks where to save it, then writes it there.
//!
//! `/file` asks for a file; files dropped on a block go below it (see
//! `image_blocks`, which places images and files alike).

use std::path::{Path, PathBuf};

use atelier_core::{AssetId, DocumentId};
use gpui::{AnyElement, Context, CursorStyle, FontWeight, div, prelude::*, px};

use super::Editor;
use super::table::ui_icon;
use crate::theme;

/// The folder, inside the system's temporary folder, where opened files
/// are written.
fn opened_files_folder() -> PathBuf {
    std::env::temp_dir().join("atelier-opened-files")
}

/// Empties the folder of opened files, left by an earlier run.
pub(super) fn forget_opened_files() {
    let _ = std::fs::remove_dir_all(opened_files_folder());
}

/// A size in bytes, as people read it: `512 B`, `12 KB`, `3.4 MB`.
pub(super) fn readable_size(size: u64) -> String {
    const KILOBYTE: f64 = 1024.;
    let size = size as f64;
    if size < KILOBYTE {
        format!("{size} B")
    } else if size < KILOBYTE * KILOBYTE {
        format!("{:.0} KB", size / KILOBYTE)
    } else {
        format!("{:.1} MB", size / (KILOBYTE * KILOBYTE))
    }
}

/// A file name safe to write: no folder separators, never empty.
fn safe_file_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|character| match character {
            '/' | '\\' | ':' => '_',
            other => other,
        })
        .collect();
    let trimmed = cleaned.trim().trim_start_matches('.');
    if trimmed.is_empty() {
        "File".to_string()
    } else {
        trimmed.to_string()
    }
}

impl Editor {
    /// "Open": writes a decrypted copy of the file in the folder of opened
    /// files, and opens it with the system's app.
    fn open_block_file(&mut self, file: AssetId, name: String, cx: &mut Context<Self>) {
        let Some(bytes) = self.workspace.asset(file) else {
            return self.show_notice("The file can't be read");
        };
        let folder = opened_files_folder().join(file.0.to_string());
        let path = folder.join(safe_file_name(&name));
        let written = cx.background_executor().spawn({
            let path = path.clone();
            async move {
                std::fs::create_dir_all(&folder)?;
                std::fs::write(&path, &bytes)
            }
        });
        cx.spawn(async move |editor, cx| {
            let result = written.await;
            editor
                .update(cx, |editor, cx| match result {
                    Ok(()) => cx.open_with_system(&path),
                    Err(error) => {
                        editor.show_notice(format!("The file wasn't opened: {error}"));
                        cx.notify();
                    }
                })
                .ok();
        })
        .detach();
    }

    /// "Save a copy…": asks where, then writes the file there.
    fn save_block_file_copy(&mut self, file: AssetId, name: String, cx: &mut Context<Self>) {
        let Some(bytes) = self.workspace.asset(file) else {
            return self.show_notice("The file can't be read");
        };
        let downloads = std::env::var_os("HOME")
            .map(|home| Path::new(&home).join("Downloads"))
            .unwrap_or_else(std::env::temp_dir);
        let chosen = cx.prompt_for_new_path(&downloads, Some(&safe_file_name(&name)));
        cx.spawn(async move |editor, cx| {
            let Ok(Ok(Some(path))) = chosen.await else {
                return;
            };
            let result = std::fs::write(&path, &bytes);
            editor
                .update(cx, |editor, cx| {
                    if let Err(error) = result {
                        editor.show_notice(format!("The copy wasn't saved: {error}"));
                        cx.notify();
                    }
                })
                .ok();
        })
        .detach();
    }

    /// A file block: a paperclip, the file's name and size, then "Open" and
    /// "Save a copy…".
    pub(super) fn render_file_block(
        &self,
        block_index: usize,
        file: AssetId,
        size: u64,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let name = self.page().blocks[block_index].text.clone();
        let page: DocumentId = self.history.current_page();
        let action = |id: &'static str, label: &'static str| {
            div()
                .id((id, block_index))
                .debug_selector(move || format!("{id}-{block_index}"))
                .px(px(8.))
                .py(px(2.))
                .rounded(px(4.))
                .text_size(px(13.))
                .text_color(theme::text_muted())
                .cursor(CursorStyle::PointingHand)
                .hover(|style| style.bg(theme::hover()).text_color(theme::text()))
                .child(label)
        };
        let open_name = name.clone();
        let save_name = name.clone();
        div()
            .py(px(4.))
            .child(
                div()
                    .id(("file-block", block_index))
                    .debug_selector(move || format!("file-block-{block_index}"))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(10.))
                    .py(px(8.))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(theme::border())
                    .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(ui_icon("icons/paperclip.svg", 16.).text_color(theme::text_muted()))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .font_weight(FontWeight::MEDIUM)
                            .child(name),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(13.))
                            .text_color(theme::text_muted())
                            .child(readable_size(size)),
                    )
                    .child(action("file-open", "Open").on_click(cx.listener(
                        move |editor, _, _, cx| {
                            if editor.history.current_page() == page {
                                editor.open_block_file(file, open_name.clone(), cx);
                            }
                        },
                    )))
                    .child(action("file-save", "Save a copy…").on_click(cx.listener(
                        move |editor, _, _, cx| {
                            editor.save_block_file_copy(file, save_name.clone(), cx);
                        },
                    ))),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{BlockKind, Caret, Workspace};
    use gpui::TestAppContext;

    use super::*;
    use crate::editor::image_blocks::ReadFile;
    use crate::editor::test_support::open_editor_on;

    #[test]
    fn sizes_read_like_people_say_them() {
        assert_eq!(readable_size(512), "512 B");
        assert_eq!(readable_size(12 * 1024), "12 KB");
        assert_eq!(readable_size(3_565_158), "3.4 MB");
    }

    #[test]
    fn file_names_never_leave_their_folder() {
        assert_eq!(safe_file_name("../../etc/passwd"), "_.._etc_passwd");
        assert_eq!(safe_file_name("Ticket.pdf"), "Ticket.pdf");
        assert_eq!(safe_file_name("  "), "File");
    }

    #[gpui::test]
    fn a_file_that_is_not_an_image_becomes_a_file_block(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let page = workspace.create_page("Trip");
        let (editor, cx) = open_editor_on(cx, workspace, page, Caret::new(1, 0));
        editor.update(cx, |editor, cx| {
            editor.place_media(
                1,
                vec![Ok(ReadFile::Other {
                    name: "Ticket.pdf".to_string(),
                    bytes: b"%PDF-1.7".to_vec(),
                })],
                cx,
            );
        });
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            let block = &editor.page().blocks[1];
            assert!(matches!(block.kind, BlockKind::File { size: 8, .. }));
            assert_eq!(block.text, "Ticket.pdf");
            assert_eq!(editor.caret, Caret::new(2, 0));
        });
        assert!(cx.debug_bounds("file-block-1").is_some());
        assert!(cx.debug_bounds("file-open-1").is_some());
        cx.simulate_keystrokes("secondary-z");
        editor.read_with(cx, |editor, _| {
            assert!(editor.page().block_assets().is_empty());
        });
    }

    #[gpui::test]
    fn typing_after_choosing_slash_file_types_at_the_slash(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let page = workspace.create_page("Trip");
        // The cursor at the end of the title: Enter opens a paragraph.
        let (editor, cx) = open_editor_on(cx, workspace, page, Caret::new(0, "Trip".len()));
        cx.simulate_keystrokes("enter");
        cx.simulate_input("/");
        cx.simulate_input("file");
        cx.simulate_keystrokes("enter");
        // The file dialog is open; the user types in the page meanwhile.
        cx.simulate_input("x");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.page().blocks[1].text, "x");
            assert_eq!(editor.caret, Caret::new(1, 1));
        });
    }
}
