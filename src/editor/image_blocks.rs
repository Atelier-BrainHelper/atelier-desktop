//! Images inside a page (`BlockKind::Image`, ADR 0017).
//!
//! - `/image` asks for an image file; files dropped on a block of the page
//!   (from the Finder or Nautilus) go below that block: images as image
//!   blocks, other files as file blocks (see `file_blocks`). The core
//!   checks the image and keeps it, encrypted, in the workspace
//!   (`Workspace::add_image`); a HEIC photo is first turned into a JPEG, as
//!   for covers. The cursor then waits in the text block below the image.
//! - An image is drawn at its own width, at most the text's, never
//!   cropped: its height follows its proportions.
//!
//! Memory: an image is decoded when its block (or a gallery card showing
//! it as a cover) is drawn, and the page's list only draws what is on
//! screen. The editor keeps at most [`DECODED_IMAGE_LIMIT`] decoded images
//! besides those drawn in the current frame, forgetting the ones drawn
//! longest ago.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use atelier_core::{AssetId, BlockKind, EditKind, ImageKind, MAX_FILE_BYTES, image_size};
use gpui::{
    AnyElement, Context, ExternalPaths, Image, ObjectFit, PathPromptOptions, div, img, prelude::*,
    px,
};

use super::Editor;
use super::page_cover::{convert_heic_to_jpeg, image_format, is_heic};
use crate::theme;

/// How many decoded images the editor keeps at most.
pub(super) const DECODED_IMAGE_LIMIT: usize = 24;

/// An image of a block or a cover, decoded and ready to draw.
pub(super) struct DecodedImage {
    pub(super) image: Arc<Image>,
    /// Its width and height in pixels, when its header could be read.
    size: Option<(u32, u32)>,
    /// The frame it was last drawn in: the oldest go first.
    last_drawn: u64,
}

/// A file read from disk, before the workspace keeps it.
pub(super) enum ReadFile {
    /// An image (a HEIC photo already turned into a JPEG).
    Image(Vec<u8>),
    /// Any other file, with its name.
    Other { name: String, bytes: Vec<u8> },
}

/// A file the workspace kept, to place in the page.
enum KeptMedia {
    Image(AssetId),
    File {
        file: AssetId,
        size: u64,
        name: String,
    },
}

/// Reads a file chosen or dropped by the user: an image (a HEIC photo is
/// turned into a JPEG), or any other file with its name. A file larger than
/// the workspace accepts is refused before being read.
fn read_dropped_file(path: &Path) -> Result<ReadFile, String> {
    let name = path.file_name().map_or_else(
        || "File".to_string(),
        |name| name.to_string_lossy().into_owned(),
    );
    let size = std::fs::metadata(path)
        .map_err(|error| format!("{name} can't be read: {error}"))?
        .len();
    if size > MAX_FILE_BYTES as u64 {
        return Err(format!(
            "{name} is {} MB, more than the {} MB allowed",
            size.div_ceil(1024 * 1024),
            MAX_FILE_BYTES / (1024 * 1024)
        ));
    }
    let bytes = std::fs::read(path).map_err(|error| format!("{name} can't be read: {error}"))?;
    if ImageKind::of(&bytes).is_some() {
        Ok(ReadFile::Image(bytes))
    } else if is_heic(&bytes) {
        convert_heic_to_jpeg(path).map(ReadFile::Image)
    } else {
        Ok(ReadFile::Other { name, bytes })
    }
}

/// The decoded images of image blocks, by image.
pub(super) type DecodedImages = HashMap<AssetId, DecodedImage>;

impl Editor {
    /// Decodes an image if it isn't yet, and marks it as drawn in this
    /// frame. Past [`DECODED_IMAGE_LIMIT`] images, the one drawn longest ago
    /// is forgotten, never one drawn in this frame: a screen showing more
    /// images than the limit would otherwise decode them again at every
    /// frame.
    pub(super) fn keep_image_decoded(&mut self, image: AssetId) {
        let frame = self.frame_number;
        if let Some(decoded) = self.decoded_images.get_mut(&image) {
            decoded.last_drawn = frame;
            return;
        }
        let Some(bytes) = self.workspace.asset(image) else {
            return;
        };
        let Some(kind) = ImageKind::of(&bytes) else {
            return;
        };
        if self.decoded_images.len() >= DECODED_IMAGE_LIMIT
            && let Some(oldest) = self
                .decoded_images
                .iter()
                .filter(|(_, decoded)| decoded.last_drawn < frame)
                .min_by_key(|(_, decoded)| decoded.last_drawn)
                .map(|(id, _)| *id)
        {
            self.decoded_images.remove(&oldest);
        }
        self.decoded_images.insert(
            image,
            DecodedImage {
                image: Arc::new(Image::from_bytes(image_format(kind), bytes.to_vec())),
                size: image_size(&bytes),
                last_drawn: frame,
            },
        );
    }

    /// `/image` and `/file`: asks for a file, then puts it at
    /// `block_index` (an image becomes an image block, anything else a file
    /// block).
    pub(super) fn choose_block_file(
        &mut self,
        block_index: usize,
        prompt: &'static str,
        cx: &mut Context<Self>,
    ) {
        let chosen_paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(prompt.into()),
        });
        cx.spawn(async move |editor, cx| {
            let Ok(Ok(Some(paths))) = chosen_paths.await else {
                return;
            };
            editor
                .update(cx, |editor, cx| editor.add_files(block_index, paths, cx))
                .ok();
        })
        .detach();
    }

    /// Files dropped on a block: each goes below it, in order.
    pub(super) fn drop_files(
        &mut self,
        block_index: usize,
        paths: &ExternalPaths,
        cx: &mut Context<Self>,
    ) {
        self.add_files(block_index, paths.paths().to_vec(), cx);
    }

    /// Reads files off the interface's thread (converting HEIC photos),
    /// then puts them at `block_index`, one under the other, as one undo
    /// step. A file that can't be read is reported and skipped.
    fn add_files(&mut self, block_index: usize, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let page = self.history.current_page();
        let read = cx.background_executor().spawn(async move {
            paths
                .iter()
                .map(|path| read_dropped_file(path))
                .collect::<Vec<_>>()
        });
        cx.spawn(async move |editor, cx| {
            let read = read.await;
            editor
                .update(cx, |editor, cx| {
                    // The user may have opened another page meanwhile.
                    if editor.history.current_page() != page {
                        return;
                    }
                    editor.place_media(block_index, read, cx);
                })
                .ok();
        })
        .detach();
    }

    /// Puts images and files read from disk at `block_index`, one under
    /// the other, as one undo step, and the cursor in the text block below
    /// the last.
    pub(super) fn place_media(
        &mut self,
        block_index: usize,
        read: Vec<Result<ReadFile, String>>,
        cx: &mut Context<Self>,
    ) {
        let mut kept: Vec<KeptMedia> = Vec::new();
        for result in read {
            let added = result.and_then(|file| match file {
                ReadFile::Image(bytes) => self
                    .workspace
                    .add_image(bytes)
                    .map(KeptMedia::Image)
                    .map_err(|error| error.to_string()),
                ReadFile::Other { name, bytes } => {
                    let size = bytes.len() as u64;
                    self.workspace
                        .add_file(bytes)
                        .map(|file| KeptMedia::File { file, size, name })
                        .map_err(|error| error.to_string())
                }
            });
            match added {
                Ok(media) => kept.push(media),
                Err(message) => self.show_notice(format!("A file wasn't added: {message}")),
            }
        }
        if kept.is_empty() {
            return cx.notify();
        }
        self.close_fields(cx);
        self.start_undo_step(EditKind::Other);
        let block_count = self.page().blocks.len();
        let mut after = block_index.min(block_count - 1);
        let caret = self.edit_page(|page| {
            for media in kept {
                after = match media {
                    KeptMedia::Image(image) => page.place_image_block(after, image),
                    KeptMedia::File { file, size, name } => {
                        page.place_file_block(after, file, size, &name)
                    }
                };
            }
            match page.blocks.get(after + 1) {
                Some(next) if next.kind.has_text() => Some(atelier_core::Caret::new(after + 1, 0)),
                _ => page.insert_block_after(after, BlockKind::Paragraph),
            }
        });
        if let Some(caret) = caret {
            self.set_caret(caret, cx);
        }
        cx.notify();
    }

    /// An image block: its image at its own width, at most the text's,
    /// never cropped. Before the image is decoded (or when it can't be), a
    /// grey frame keeps its place.
    pub(super) fn render_image_block(&self, block_index: usize, image: AssetId) -> AnyElement {
        let depth = self.page().blocks[block_index].depth;
        let text_width =
            theme::PAGE_WIDTH - 2. * theme::PAGE_SIDE_PADDING - theme::INDENT_WIDTH * depth as f32;
        let decoded = self.decoded_images.get(&image);
        let (width, height) = match decoded.and_then(|decoded| decoded.size) {
            Some((natural_width, natural_height)) if natural_width > 0 => {
                let width = (natural_width as f32).min(text_width);
                (width, width * natural_height as f32 / natural_width as f32)
            }
            _ => (text_width, text_width * 9. / 16.),
        };
        let frame = div()
            .id(("image-block", block_index))
            .debug_selector(move || format!("image-block-{block_index}"))
            .w(px(width))
            .h(px(height))
            .max_w_full()
            .rounded(px(4.))
            .overflow_hidden();
        let picture = match decoded {
            Some(decoded) => frame
                .child(
                    img(decoded.image.clone())
                        .size_full()
                        .object_fit(ObjectFit::Contain),
                )
                .into_any_element(),
            None => frame.bg(theme::hover()).into_any_element(),
        };
        div().py(px(6.)).child(picture).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{Caret, Workspace};
    use gpui::TestAppContext;

    use super::*;
    use crate::editor::test_support::open_editor_on;

    /// A tiny PNG: 2 pixels wide, 1 high.
    fn png() -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        bytes.extend_from_slice(&[0, 0, 0, 2, 0, 0, 0, 1]);
        bytes
    }

    #[gpui::test]
    fn an_image_goes_below_the_block_and_the_cursor_below_it(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let page = workspace.create_page("Trip");
        workspace.edit_page(page, |page| {
            page.blocks[1].text = "Day one".to_string();
        });
        let (editor, cx) = open_editor_on(cx, workspace, page, Caret::new(1, 0));
        editor.update(cx, |editor, cx| {
            editor.place_media(
                1,
                vec![Ok(ReadFile::Image(png())), Ok(ReadFile::Image(png()))],
                cx,
            );
        });
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            let kinds: Vec<bool> = editor
                .page()
                .blocks
                .iter()
                .map(|block| matches!(block.kind, BlockKind::Image { .. }))
                .collect();
            assert_eq!(kinds, [false, false, true, true, false]);
            assert_eq!(editor.caret, Caret::new(4, 0));
        });
        assert!(cx.debug_bounds("image-block-2").is_some());
        // One undo step for both.
        cx.simulate_keystrokes("secondary-z");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.page().blocks.len(), 2);
        });
    }

    #[gpui::test]
    fn a_file_that_is_not_an_image_is_reported(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let page = workspace.create_page("Trip");
        let (editor, cx) = open_editor_on(cx, workspace, page, Caret::new(1, 0));
        editor.update(cx, |editor, cx| {
            editor.place_media(1, vec![Ok(ReadFile::Image(b"plain text".to_vec()))], cx);
        });
        editor.read_with(cx, |editor, _| {
            assert!(editor.notice.is_some());
            assert!(editor.page().images().is_empty());
        });
    }

    #[gpui::test]
    fn the_image_keeps_its_proportions_and_the_text_width(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let page = workspace.create_page("Trip");
        let (editor, cx) = open_editor_on(cx, workspace, page, Caret::new(1, 0));
        // 2000 by 1000 pixels: wider than the text.
        let mut wide = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        wide.extend_from_slice(&[0, 0, 7, 208, 0, 0, 3, 232]);
        editor.update(cx, |editor, cx| {
            editor.place_media(1, vec![Ok(ReadFile::Image(wide))], cx);
        });
        cx.simulate_resize(gpui::size(px(1400.), px(900.)));
        cx.run_until_parked();
        let bounds = cx.debug_bounds("image-block-1").unwrap();
        let text_width = theme::PAGE_WIDTH - 2. * theme::PAGE_SIDE_PADDING;
        assert!((bounds.size.width - px(text_width)).abs() < px(1.));
        assert!((bounds.size.height - px(text_width / 2.)).abs() < px(1.));
    }
}
