//! Importing from another app (ADR 0024, step 5): choosing what to import
//! (exported `.zip` files, or a folder of notes), the progress at the bottom
//! of the sidebar, cancelling, and the report.
//!
//! A whole workspace is imported from the Settings panel, to the top level;
//! a page and its sub-pages from a page's menu, under that page. The core's
//! `ImportJob` does the work a few milliseconds per frame, so the user
//! keeps working meanwhile; nothing reaches the tree until it ends, as one
//! undo step. While it runs, the page receiving it and that page's
//! ancestors can't be moved or deleted (`ImportJob::protects`).

use std::path::PathBuf;
use std::time::{Duration, Instant};

use atelier_core::{DocumentId, EditKind, ExportFiles, ImportDestination, ImportJob, ImportReport};
use gpui::{
    AnyElement, ClipboardItem, Context, CursorStyle, FontWeight, PathPromptOptions, Task, div,
    prelude::*, px,
};

use super::trash::Confirmation;
use super::{Editor, displayed_title};
use crate::theme;

/// How long the import works on each frame: the rest of the frame stays
/// for the interface.
const WORK_PER_FRAME: Duration = Duration::from_millis(8);

/// How often the import gets a slice of work.
const FRAME: Duration = Duration::from_millis(16);

/// What is being imported, which says what the user picks and how the core
/// reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ImportSource {
    /// The `.zip` files of an HTML export.
    HtmlExport,
    /// A folder of Markdown notes linked to each other, or a `.zip` of one.
    MarkdownFolder,
    /// A workspace backup: its `.zip`, or the folder it was unpacked into.
    WorkspaceBackup,
    /// A bundle of objects: its `.zip`, or the folder it was unpacked into.
    ObjectBundle,
}

impl ImportSource {
    /// Every source, in the order of the import window's tabs.
    pub(super) const ALL: [ImportSource; 4] = [
        Self::HtmlExport,
        Self::MarkdownFolder,
        Self::WorkspaceBackup,
        Self::ObjectBundle,
    ];

    /// Whether a folder can be picked, besides archives.
    fn takes_a_folder(self) -> bool {
        self != Self::HtmlExport
    }
}

/// An import running.
pub(super) struct ImportRun {
    job: ImportJob,
    /// Gives the job its slices of work; dropping it stops them.
    _ticks: Task<()>,
}

impl Editor {
    // --- Starting -------------------------------------------------------------

    /// The import window and a page's menu: asks for the
    /// `.zip` files or the folder of `source`, then starts.
    pub(super) fn choose_import_files(
        &mut self,
        source: ImportSource,
        destination: ImportDestination,
        cx: &mut Context<Self>,
    ) {
        if self.import.is_some() {
            self.show_notice("An import is already running");
            return;
        }
        let chosen_paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            // A folder of notes or an unpacked backup is picked as it is;
            // an export is one or several archives.
            directories: source.takes_a_folder(),
            multiple: source == ImportSource::HtmlExport,
            prompt: Some("Import".into()),
        });
        cx.spawn(async move |editor, cx| {
            let Ok(Ok(Some(paths))) = chosen_paths.await else {
                return;
            };
            editor
                .update(cx, |editor, cx| {
                    editor.start_import(source, paths, destination, cx)
                })
                .ok();
        })
        .detach();
    }

    /// Opens what was chosen and starts importing it.
    pub(super) fn start_import(
        &mut self,
        source: ImportSource,
        paths: Vec<PathBuf>,
        destination: ImportDestination,
        cx: &mut Context<Self>,
    ) {
        let mut export = match source {
            ImportSource::HtmlExport => ExportFiles::new(),
            // Archives among the files are attachments.
            ImportSource::MarkdownFolder
            | ImportSource::WorkspaceBackup
            | ImportSource::ObjectBundle => ExportFiles::keeping_inner_archives(),
        };
        for path in &paths {
            let added = if source.takes_a_folder() && path.is_dir() {
                export.add_folder(path)
            } else {
                export.add_zip_file(path)
            };
            if let Err(error) = added {
                self.show_notice(error.to_string());
                return;
            }
        }
        let job = match source {
            ImportSource::HtmlExport => ImportJob::new(export, destination),
            ImportSource::MarkdownFolder => ImportJob::markdown_folder(export, destination),
            ImportSource::WorkspaceBackup => ImportJob::workspace_backup(export, destination),
            ImportSource::ObjectBundle => ImportJob::object_bundle(export, destination),
        };
        let job = match job {
            Ok(job) => job,
            Err(error) => return self.show_notice(error.to_string()),
        };
        self.import_report = None;
        let ticks = cx.spawn(async move |editor, cx| {
            loop {
                cx.background_executor().timer(FRAME).await;
                let finished = editor
                    .update(cx, |editor, cx| editor.work_on_import(cx))
                    .unwrap_or(true);
                if finished {
                    break;
                }
            }
        });
        self.import = Some(ImportRun { job, _ticks: ticks });
        cx.notify();
    }

    /// One slice of work; at the end, adds the import to the workspace as
    /// one undo step and keeps its report. Returns whether the import is
    /// over (finished or cancelled).
    pub(super) fn work_on_import(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(run) = &mut self.import else {
            return true;
        };
        let built = run
            .job
            .work(&mut self.workspace, Instant::now() + WORK_PER_FRAME);
        cx.notify();
        if !built {
            return false;
        }
        let Some(run) = self.import.take() else {
            return true;
        };
        self.start_undo_step(EditKind::Other);
        let report = run.job.finish(&mut self.workspace);
        self.import_report = Some(report);
        true
    }

    // --- Cancelling and protecting --------------------------------------------

    /// The progress's "×": asks before stopping.
    fn ask_to_cancel_import(&mut self, cx: &mut Context<Self>) {
        self.ask_to_confirm(Confirmation::CancelImport, cx);
    }

    /// Stops the import: nothing of it reaches the workspace.
    pub(super) fn cancel_import(&mut self, cx: &mut Context<Self>) {
        self.import = None;
        cx.notify();
    }

    /// Whether `page` must stay where it is while an import runs: the page
    /// receiving it, or one of its ancestors. Says so in a notice.
    pub(super) fn refuses_for_import(&mut self, page: DocumentId) -> bool {
        let protected = self
            .import
            .as_ref()
            .is_some_and(|run| run.job.protects(&self.workspace, page));
        if protected {
            let title = self
                .workspace
                .info(page)
                .map_or("", |info| info.title.as_str());
            self.show_notice(format!(
                "“{}” is receiving an import: it can't be moved or deleted until the import ends",
                displayed_title(title)
            ));
        }
        protected
    }

    // --- The report ---------------------------------------------------------------

    /// "View report": opens the report of the last import.
    fn open_import_report(&mut self, cx: &mut Context<Self>) {
        self.import_report_open = true;
        cx.notify();
    }

    /// "Done": closes the report and forgets it.
    pub(super) fn close_import_report(&mut self, cx: &mut Context<Self>) {
        self.import_report_open = false;
        self.import_report = None;
        cx.notify();
    }

    /// "Copy report": the report as text, for an email or a note.
    fn copy_import_report(&mut self, cx: &mut Context<Self>) {
        if let Some(report) = &self.import_report {
            let text = report_text(report, |page| {
                self.workspace
                    .info(page)
                    .map(|info| displayed_title(&info.title).to_string())
            });
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    // --- Drawing ------------------------------------------------------------------

    /// At the bottom of the sidebar: the import's progress, or its end with
    /// a link to the report.
    pub(super) fn render_import_status(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if let Some(run) = &self.import {
            let progress = run.job.progress();
            let share = if progress.total == 0 {
                0.
            } else {
                progress.done as f32 / progress.total as f32
            };
            return Some(
                div()
                    .id("import-progress")
                    .debug_selector(|| "import-progress".to_string())
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .text_size(px(12.))
                    .text_color(theme::palette(cx).text_muted)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(format!("Importing… {} / {}", progress.done, progress.total))
                            .child(
                                div()
                                    .id("import-cancel")
                                    .debug_selector(|| "import-cancel".to_string())
                                    .px(px(4.))
                                    .rounded(px(4.))
                                    .cursor(CursorStyle::PointingHand)
                                    .hover(|style| style.bg(theme::palette(cx).hover))
                                    .child("×")
                                    .on_click(cx.listener(|editor, _, _, cx| {
                                        editor.ask_to_cancel_import(cx);
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .h(px(3.))
                            .w_full()
                            .rounded(px(2.))
                            .bg(theme::palette(cx).stroke)
                            .child(
                                div()
                                    .h_full()
                                    .w(gpui::relative(share))
                                    .rounded(px(2.))
                                    .bg(theme::palette(cx).accent),
                            ),
                    )
                    .into_any_element(),
            );
        }
        let report = self.import_report.as_ref()?;
        Some(
            div()
                .id("import-finished")
                .debug_selector(|| "import-finished".to_string())
                .flex()
                .items_center()
                .justify_between()
                .text_size(px(12.))
                .text_color(theme::palette(cx).text_muted)
                .child(format!(
                    "Import finished: {} imported",
                    count_label(report.created.len(), "document")
                ))
                .child(
                    div()
                        .id("import-view-report")
                        .debug_selector(|| "import-view-report".to_string())
                        .px(px(4.))
                        .rounded(px(4.))
                        .text_color(theme::palette(cx).text)
                        .cursor(CursorStyle::PointingHand)
                        .hover(|style| style.bg(theme::palette(cx).hover))
                        .child("View report")
                        .on_click(cx.listener(|editor, _, _, cx| editor.open_import_report(cx))),
                )
                .into_any_element(),
        )
    }

    /// The report of the last import, when open: what was imported, then
    /// every conversion, page by page (a click opens the page).
    pub(super) fn render_import_report(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.import_report_open {
            return None;
        }
        let report = self.import_report.as_ref()?;
        let button = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .debug_selector(move || id.to_string())
                .px(px(12.))
                .py(px(6.))
                .rounded(px(6.))
                .cursor(CursorStyle::PointingHand)
                .hover(|style| style.bg(theme::palette(cx).hover))
                .child(label)
        };
        let pages = report.pages.iter().enumerate().map(|(index, page_notes)| {
            let page = page_notes.page;
            let title = self
                .workspace
                .info(page)
                .map_or(page_notes.title.as_str(), |info| info.title.as_str());
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .id(("import-report-page", index))
                        .debug_selector(move || format!("import-report-page-{index}"))
                        .font_weight(FontWeight::SEMIBOLD)
                        .cursor(CursorStyle::PointingHand)
                        .hover(|style| style.text_color(theme::palette(cx).accent))
                        .child(displayed_title(title).to_string())
                        .on_click(cx.listener(move |editor, _, _, cx| {
                            editor.import_report_open = false;
                            editor.open_document(page, cx);
                        })),
                )
                .children(page_notes.notes.iter().map(|note| {
                    div()
                        .pl(px(12.))
                        .text_color(theme::palette(cx).text_muted)
                        .child(format!("• {}", sentence(note)))
                }))
        });
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(theme::palette(cx).backdrop)
                .child(
                    div()
                        .id("import-report")
                        .debug_selector(|| "import-report".to_string())
                        .occlude()
                        .w(px(520.))
                        .max_h(px(560.))
                        .p(px(20.))
                        .flex()
                        .flex_col()
                        .gap(px(12.))
                        .bg(theme::palette(cx).surface)
                        .rounded(px(10.))
                        .shadow(vec![theme::palette(cx).overlay_shadow(1.)])
                        .text_size(px(14.))
                        .on_mouse_down_out(cx.listener(|editor, _, _, cx| {
                            editor.import_report_open = false;
                            cx.notify();
                        }))
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(16.))
                                .child("Import finished"),
                        )
                        .child(
                            div()
                                .text_color(theme::palette(cx).text_muted)
                                .child(format!(
                                    "{} imported. Everything that was converted or left out is listed below.",
                                    count_label(report.created.len(), "document")
                                )),
                        )
                        .children(report.notes.iter().map(|note| {
                            div().text_color(theme::palette(cx).text_muted).child(sentence(note))
                        }))
                        .child(
                            div()
                                .id("import-report-pages")
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .flex()
                                .flex_col()
                                .gap(px(10.))
                                .children(pages),
                        )
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap(px(8.))
                                .child(button("import-report-copy", "Copy report").on_click(
                                    cx.listener(|editor, _, _, cx| editor.copy_import_report(cx)),
                                ))
                                .child(
                                    button("import-report-done", "Done")
                                        .bg(theme::palette(cx).cta)
                                        .text_color(theme::palette(cx).cta_text)
                                        .on_click(cx.listener(|editor, _, _, cx| {
                                            editor.close_import_report(cx);
                                        })),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }
}

/// The report as text: a line per page, its notes below.
fn report_text(
    report: &ImportReport,
    current_title: impl Fn(DocumentId) -> Option<String>,
) -> String {
    let mut text = format!(
        "Import: {} imported\n",
        count_label(report.created.len(), "document")
    );
    for note in &report.notes {
        text.push_str(&format!("{}\n", sentence(note)));
    }
    for page in &report.pages {
        let title = current_title(page.page).unwrap_or_else(|| page.title.clone());
        text.push_str(&format!("\n{title}\n"));
        for note in &page.notes {
            text.push_str(&format!("- {}\n", sentence(note)));
        }
    }
    text
}

/// "1 document", "16 documents".
fn count_label(count: usize, thing: &str) -> String {
    if count == 1 {
        format!("1 {thing}")
    } else {
        format!("{count} {thing}s")
    }
}

/// A note as a sentence: a capital first letter.
fn sentence(note: &str) -> String {
    let mut characters = note.chars();
    match characters.next() {
        Some(first) => first.to_uppercase().chain(characters).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::test_support::{click, is_drawn, open_editor_on};
    use atelier_core::{Caret, ImportedPageNotes, Workspace};
    use gpui::TestAppContext;

    /// A test export of the core repository, cloned next to this one.
    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../atelier-core/tests/fixtures/notion")
            .join(name)
    }

    /// Gives the import every slice of work it needs.
    fn work_to_the_end(editor: &mut Editor, cx: &mut Context<Editor>) {
        while !editor.work_on_import(cx) {}
    }

    #[gpui::test]
    fn a_workspace_import_shows_its_progress_then_its_report(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let notes = workspace.create_page("Notes");
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        editor.update(cx, |editor, cx| {
            editor.start_import(
                ImportSource::HtmlExport,
                vec![fixture("workspace.zip")],
                ImportDestination::TopLevel,
                cx,
            );
        });
        cx.run_until_parked();
        assert!(is_drawn("import-progress", cx));
        editor.update(cx, work_to_the_end);
        cx.run_until_parked();
        assert!(is_drawn("import-finished", cx));
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.workspace.root_documents().len(), 9);
            assert_eq!(editor.workspace.validate(), Ok(()));
        });
        click("import-view-report", cx);
        assert!(is_drawn("import-report", cx));
        click("import-report-done", cx);
        assert!(!is_drawn("import-report", cx));
        assert!(!is_drawn("import-finished", cx));
    }

    #[gpui::test]
    fn one_undo_takes_the_whole_import_back(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let notes = workspace.create_page("Notes");
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        editor.update(cx, |editor, cx| {
            editor.start_import(
                ImportSource::HtmlExport,
                vec![fixture("sample-page.zip")],
                ImportDestination::TopLevel,
                cx,
            );
            work_to_the_end(editor, cx);
        });
        cx.simulate_keystrokes("secondary-z");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.workspace.root_documents(), [notes]);
        });
    }

    #[gpui::test]
    fn the_page_receiving_an_import_cant_be_moved_to_the_bin(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let notes = workspace.create_page("Notes");
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        editor.update(cx, |editor, cx| {
            editor.start_import(
                ImportSource::HtmlExport,
                vec![fixture("sample-page.zip")],
                ImportDestination::Under(notes),
                cx,
            );
            editor.move_page_to_trash(notes, cx);
            assert!(!editor.workspace.is_in_trash(notes));
            assert!(editor.notice.is_some());
            work_to_the_end(editor, cx);
            // The import landed under it; once over, the page is free again.
            assert_eq!(editor.workspace.info(notes).unwrap().children.len(), 1);
            editor.move_page_to_trash(notes, cx);
            assert!(editor.workspace.is_in_trash(notes));
        });
    }

    #[gpui::test]
    fn stopping_an_import_asks_first_and_adds_nothing(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let notes = workspace.create_page("Notes");
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        editor.update(cx, |editor, cx| {
            editor.start_import(
                ImportSource::HtmlExport,
                vec![fixture("workspace.zip")],
                ImportDestination::TopLevel,
                cx,
            );
        });
        cx.run_until_parked();
        click("import-cancel", cx);
        assert!(is_drawn("confirm-cancel-import", cx));
        click("confirm-cancel-import", cx);
        assert!(!is_drawn("import-progress", cx));
        editor.read_with(cx, |editor, _| {
            assert!(editor.import.is_none());
            assert_eq!(editor.workspace.root_documents(), [notes]);
        });
    }

    #[gpui::test]
    fn a_file_that_is_not_an_export_is_refused_with_a_notice(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let notes = workspace.create_page("Notes");
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        editor.update(cx, |editor, cx| {
            let not_an_archive = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
            editor.start_import(
                ImportSource::HtmlExport,
                vec![not_an_archive],
                ImportDestination::TopLevel,
                cx,
            );
            assert!(editor.import.is_none());
            assert!(editor.notice.is_some());
        });
    }

    #[gpui::test]
    fn a_folder_of_notes_is_imported(cx: &mut TestAppContext) {
        let folder = std::env::temp_dir().join(format!("atelier-notes-{:?}", DocumentId::new()));
        std::fs::create_dir_all(folder.join("Trips")).unwrap();
        std::fs::write(folder.join("Trips/Kyoto.md"), "See [[Packing]]").unwrap();
        std::fs::write(folder.join("Packing.md"), "- socks").unwrap();
        let mut workspace = Workspace::new();
        let notes = workspace.create_page("Notes");
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        editor.update(cx, |editor, cx| {
            editor.start_import(
                ImportSource::MarkdownFolder,
                vec![folder.clone()],
                ImportDestination::Under(notes),
                cx,
            );
            work_to_the_end(editor, cx);
        });
        std::fs::remove_dir_all(&folder).unwrap();
        editor.read_with(cx, |editor, _| {
            // "Packing" and the folder "Trips", under the page chosen.
            assert_eq!(editor.workspace.info(notes).unwrap().children.len(), 2);
            assert_eq!(editor.workspace.validate(), Ok(()));
        });
    }

    #[gpui::test]
    fn a_workspace_backup_is_imported(cx: &mut TestAppContext) {
        let folder = std::env::temp_dir().join(format!("atelier-backup-{:?}", DocumentId::new()));
        std::fs::create_dir_all(&folder).unwrap();
        let index = r#"{"workspace_id": "w", "views": {"a": {"name": "Trips",
            "parent_id": "w", "collab_object_id": "a"}}}"#;
        std::fs::write(folder.join("relation_map.json"), index).unwrap();
        let mut workspace = Workspace::new();
        let notes = workspace.create_page("Notes");
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        editor.update(cx, |editor, cx| {
            editor.start_import(
                ImportSource::WorkspaceBackup,
                vec![folder.clone()],
                ImportDestination::Under(notes),
                cx,
            );
            work_to_the_end(editor, cx);
        });
        std::fs::remove_dir_all(&folder).unwrap();
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.workspace.info(notes).unwrap().children.len(), 1);
            assert_eq!(editor.workspace.validate(), Ok(()));
        });
    }

    #[gpui::test]
    fn an_object_bundle_is_imported(cx: &mut TestAppContext) {
        let folder = std::env::temp_dir().join(format!("atelier-bundle-{:?}", DocumentId::new()));
        std::fs::create_dir_all(folder.join("objects")).unwrap();
        std::fs::write(folder.join("index.json"), r#"{"formatVersion": "2.0"}"#).unwrap();
        let object = r#"{"id": "a", "type": "Page", "properties": {"Name": "Trips"}}"#;
        std::fs::write(folder.join("objects/a.json"), object).unwrap();
        let mut workspace = Workspace::new();
        let notes = workspace.create_page("Notes");
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        editor.update(cx, |editor, cx| {
            editor.start_import(
                ImportSource::ObjectBundle,
                vec![folder.clone()],
                ImportDestination::Under(notes),
                cx,
            );
            work_to_the_end(editor, cx);
        });
        std::fs::remove_dir_all(&folder).unwrap();
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.workspace.info(notes).unwrap().children.len(), 1);
            assert_eq!(editor.workspace.validate(), Ok(()));
        });
    }

    #[test]
    fn the_report_reads_as_text_with_a_line_per_page() {
        let page = DocumentId::new();
        let report = ImportReport {
            created: vec![page, DocumentId::new()],
            pages: vec![ImportedPageNotes {
                page,
                title: "Trip".into(),
                notes: vec!["tabs became toggles".into()],
            }],
            notes: Vec::new(),
        };
        assert_eq!(
            report_text(&report, |_| Some("Trip to Kyoto".into())),
            "Import: 2 documents imported\n\nTrip to Kyoto\n- Tabs became toggles\n"
        );
    }
}
