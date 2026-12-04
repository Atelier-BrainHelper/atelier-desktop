//! The Settings panel (ADR 0014): the workspace's settings, opened by the
//! "Settings" entry of the sidebar or Cmd+, (Ctrl+, outside macOS), as a
//! screen over the whole window whose rows scroll.
//!
//! The settings belong to the workspace (the core's `WorkspaceSettings`),
//! saved with its pages. For now there is one: the default reminder time,
//! when a reminder on a date without a time rings. Its field takes the
//! keyboard like the other fields: anything that reads as a time (`8am`,
//! `7:30 pm`, `17:45`), Enter to apply, Escape to close without changing
//! it.

use atelier_core::{ImportDestination, TimeOfDay, WorkspaceSettings, WorkspaceVersions};
use gpui::{
    AnyElement, Context, CursorStyle, FontWeight, IntoElement, MouseButton, div, prelude::*, px,
    relative,
};

use super::Editor;
use super::sidebar::sidebar_icon;
use super::text_field::TextField;
use crate::build_kind::BuildKind;
use crate::preferences::{DevicePreferences, PreferencesFile};
use crate::theme::{self, PaperColor};
use crate::window_frame::WindowButtonsSide;

/// The Settings panel, while open.
pub(super) struct SettingsPanel {
    /// The default reminder time, as typed.
    pub(super) reminder_time_field: TextField,
}

impl Editor {
    /// The "Settings" entry or Cmd+,: opens the panel, or closes it.
    pub(super) fn toggle_settings(&mut self, cx: &mut Context<Self>) {
        if self.close_settings(cx) {
            return;
        }
        // Leaves any other field first.
        self.close_fields(cx);
        let reminder_time = self.workspace.settings().default_reminder_time;
        self.settings_panel = Some(SettingsPanel {
            reminder_time_field: TextField::all_selected(reminder_time.label()),
        });
        cx.notify();
    }

    /// The time typed in the default reminder time field, `None` when it
    /// isn't one.
    fn typed_reminder_time(&self) -> Option<TimeOfDay> {
        let panel = self.settings_panel.as_ref()?;
        TimeOfDay::parse(panel.reminder_time_field.text())
    }

    /// Applies this device's saved preferences, and saves the next changes
    /// to `preferences_file`.
    pub fn use_preferences_file(&mut self, preferences_file: PreferencesFile) {
        self.paper_color = preferences_file.load().paper_color;
        self.preferences_file = Some(preferences_file);
    }

    /// A paper color swatch: tints the app at once, panel still open, so
    /// that colors can be compared, and remembers it on this device.
    pub(super) fn select_paper_color(&mut self, paper_color: PaperColor, cx: &mut Context<Self>) {
        self.paper_color = paper_color;
        self.save_preferences(cx);
        cx.notify();
    }

    /// A "Window buttons" choice (Linux): moves the buttons of every window
    /// at once, panel still open, and remembers it on this device.
    pub(super) fn select_window_buttons_side(
        &mut self,
        window_buttons_side: WindowButtonsSide,
        cx: &mut Context<Self>,
    ) {
        cx.set_global(window_buttons_side);
        self.save_preferences(cx);
        // The small windows draw their buttons too.
        cx.refresh_windows();
    }

    /// Saves this device's preferences, when there is a file for them. A
    /// failed save is only logged: the choice still applies until the app
    /// closes.
    fn save_preferences(&self, cx: &Context<Self>) {
        let Some(preferences_file) = &self.preferences_file else {
            return;
        };
        // Read first: the file also holds choices made elsewhere (the
        // updater's), which this panel must keep.
        let preferences = DevicePreferences {
            paper_color: self.paper_color,
            window_buttons_side: WindowButtonsSide::current(cx),
            ..preferences_file.load()
        };
        if let Err(error) = preferences_file.save(preferences) {
            log::warn!("the device's preferences weren't saved: {error}");
        }
    }

    /// Enter in the settings: applies the typed time and closes the panel.
    /// Text that isn't a time keeps the panel open.
    pub(super) fn apply_settings(&mut self, cx: &mut Context<Self>) {
        let Some(default_reminder_time) = self.typed_reminder_time() else {
            return;
        };
        self.workspace.set_settings(WorkspaceSettings {
            default_reminder_time,
        });
        self.close_settings(cx);
    }

    /// Escape, a click outside, or the entry again: the panel closes,
    /// keeping what was applied. Returns `false` when it wasn't open.
    pub(super) fn close_settings(&mut self, cx: &mut Context<Self>) -> bool {
        if self.settings_panel.take().is_none() {
            return false;
        }
        cx.notify();
        true
    }

    // --- Drawing ------------------------------------------------------------

    /// The "Settings" entry at the bottom of the sidebar.
    pub(super) fn render_settings_entry(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let is_open = self.settings_panel.is_some();
        div()
            .id("settings-entry")
            .tooltip(super::tooltip::for_command(Box::new(super::ToggleSettings)))
            .flex()
            .items_center()
            .justify_center()
            .size(px(18.))
            .rounded(px(4.))
            .cursor(CursorStyle::PointingHand)
            .hover(|style| style.bg(theme::hover()))
            .when(is_open, |entry| entry.bg(theme::sidebar_selected()))
            .child(sidebar_icon(
                "icons/sliders-horizontal.svg",
                15.,
                theme::sidebar_icon(),
            ))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|editor, _, window, cx| {
                window.focus(&editor.focus_handle, cx);
                editor.toggle_settings(cx);
            }))
    }

    /// The Settings screen, over the whole window when open: a dimmed
    /// backdrop and a centred panel whose rows scroll when the window is
    /// too short for them.
    pub(super) fn render_settings_screen(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let panel = self.settings_panel.as_ref()?;
        let field = panel.reminder_time_field.render(
            div()
                .flex()
                .items_center()
                .w(px(120.))
                .h(px(30.))
                .px(px(8.))
                .rounded(px(4.))
                .bg(theme::hover())
                .overflow_hidden(),
            "8:00 AM",
        );
        let hint = match self.typed_reminder_time() {
            Some(_) => "Enter to apply · Esc to close",
            None => "Not a time: try 8am or 7:30 pm",
        };
        let rows = div()
            .id("settings-rows")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(theme::SETTINGS_PADDING))
            .pb(px(theme::SETTINGS_PADDING))
            .child(self.render_paper_color_row(cx))
            // Elsewhere, the system draws the window buttons.
            .when(cfg!(target_os = "linux"), |panel| {
                panel.child(self.render_window_buttons_row(cx))
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child("Default reminder time")
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(theme::text_muted())
                                    .child("For reminders on a date without a time"),
                            ),
                    )
                    .child(field),
            )
            .child(
                div()
                    .pt(px(8.))
                    .text_size(px(12.))
                    .text_color(theme::text_muted())
                    .child(hint),
            )
            .child(self.render_import_row(cx))
            .child(self.render_shortcuts_row(cx))
            .child(self.render_export_row(cx))
            .children(self.render_backups_rows(cx))
            .children(self.render_updates_rows(cx))
            .child(self.render_about_row());
        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .p(px(theme::SETTINGS_PADDING))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(16.))
                    .child("Settings"),
            )
            .child(
                settings_button("settings-done", "Done")
                    .debug_selector(|| "settings-done".to_string())
                    .on_click(cx.listener(|editor, _, _, cx| {
                        editor.close_settings(cx);
                    })),
            );
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .p(px(theme::SETTINGS_SCREEN_MARGIN))
                .flex()
                .items_center()
                .justify_center()
                .bg(theme::backdrop())
                .child(
                    div()
                        .id("settings-panel")
                        .debug_selector(|| "settings-panel".to_string())
                        .occlude()
                        .w(px(theme::SETTINGS_WIDTH))
                        .max_h(relative(1.))
                        .flex()
                        .flex_col()
                        .bg(theme::surface())
                        .rounded(px(10.))
                        .shadow_lg()
                        .text_size(px(14.))
                        .text_color(theme::text())
                        .font_weight(FontWeight::NORMAL)
                        .on_mouse_down_out(cx.listener(|editor, _, _, cx| {
                            editor.close_settings(cx);
                        }))
                        .child(header)
                        .child(rows),
                )
                .into_any_element(),
        )
    }

    /// The "About" section: this version of Atelier, and the versions
    /// behind the workspace (ADR 0039): its format, and which version
    /// created it or last updated it, when and from which.
    fn render_about_row(&self) -> impl IntoElement {
        let (app_line, workspace_lines) = about_lines(
            crate::build_kind::APP_VERSION,
            crate::build_kind::BUILD_KIND,
            self.workspace.versions(),
        );
        div()
            .id("settings-about")
            .debug_selector(|| "settings-about".to_string())
            .mt(px(12.))
            .pt(px(12.))
            .border_t_1()
            .border_color(theme::border())
            .child(div().child("About"))
            .child(div().child(app_line))
            .children(workspace_lines.into_iter().map(|line| {
                div()
                    .text_size(px(12.))
                    .text_color(theme::text_muted())
                    .child(line)
            }))
    }

    /// The "Import" section: a whole workspace exported from another app,
    /// imported to the top level.
    fn render_import_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .mt(px(12.))
            .pt(px(12.))
            .border_t_1()
            .border_color(theme::border())
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .child(
                div().flex_1().min_w_0().child("Import").child(
                    div()
                        .text_size(px(12.))
                        .text_color(theme::text_muted())
                        .child("A workspace exported from Notion as HTML (.zip)"),
                ),
            )
            .when(!self.is_read_only(), |section| {
                section.child(
                    div()
                        .id("settings-import-workspace")
                        .debug_selector(|| "settings-import-workspace".to_string())
                        .px(px(8.))
                        .py(px(4.))
                        .rounded(px(4.))
                        .bg(theme::hover())
                        .cursor(CursorStyle::PointingHand)
                        .hover(|style| style.bg(theme::border()))
                        .flex_none()
                        .child("Import a Notion workspace…")
                        .on_click(cx.listener(|editor, _, _, cx| {
                            editor.close_settings(cx);
                            editor.choose_import_files(ImportDestination::TopLevel, cx);
                        })),
                )
            })
    }

    /// The "Export" section: the whole workspace, as Markdown or HTML.
    /// The "Keyboard shortcuts" row: opens the list of shortcuts.
    fn render_shortcuts_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .mt(px(12.))
            .pt(px(12.))
            .border_t_1()
            .border_color(theme::border())
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .child(
                div().flex_1().min_w_0().child("Keyboard shortcuts").child(
                    div()
                        .text_size(px(12.))
                        .text_color(theme::text_muted())
                        .child("As you type them on your keyboard"),
                ),
            )
            .child(
                settings_button("settings-shortcuts", "Show…")
                    .debug_selector(|| "settings-shortcuts".to_string())
                    .on_click(cx.listener(|editor, _, _, cx| {
                        editor.open_shortcuts_list(cx);
                    })),
            )
    }

    fn render_export_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .mt(px(12.))
            .pt(px(12.))
            .border_t_1()
            .border_color(theme::border())
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .child(
                div().flex_1().min_w_0().child("Export").child(
                    div()
                        .text_size(px(12.))
                        .text_color(theme::text_muted())
                        .child("Every page as Markdown or HTML, readable without Atelier"),
                ),
            )
            .child(
                settings_button("settings-export-workspace", "Export workspace…").on_click(
                    cx.listener(|editor, _, _, cx| {
                        editor.close_settings(cx);
                        editor.open_export_dialog_for_workspace(cx);
                    }),
                ),
            )
    }

    /// The "Backups" section: when the last backup was made, "Back up
    /// now", the latest backups with "Restore", a backup kept elsewhere,
    /// and the folder. Nothing for a workspace that isn't saved in a file.
    fn render_backups_rows(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let backups = self.backups.as_ref()?;
        let summary = match backups.list.first() {
            Some(newest) => format!(
                "Encrypted, made every day and kept for 6 months. Latest: {}",
                newest.made_at_text()
            ),
            None => "Encrypted, made every day and kept for 6 months. None yet".to_string(),
        };
        let latest = backups
            .list
            .iter()
            .take(5)
            .enumerate()
            .map(|(index, backup)| {
                let path = backup.path().to_path_buf();
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .text_size(px(12.))
                    .child(
                        div()
                            .text_color(theme::text_muted())
                            .child(super::backups::backup_label(backup)),
                    )
                    .child(
                        settings_button(("settings-restore-backup", index), "Restore…").on_click(
                            cx.listener(move |editor, _, _, cx| {
                                editor.ask_to_restore(path.clone(), cx);
                            }),
                        ),
                    )
            });
        let back_up_label = if self.is_backing_up() {
            "Backing up…"
        } else {
            "Back up now"
        };
        Some(
            div()
                .mt(px(12.))
                .pt(px(12.))
                .border_t_1()
                .border_color(theme::border())
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.))
                        .child(
                            div().flex_1().min_w_0().child("Backups").child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(theme::text_muted())
                                    .child(summary),
                            ),
                        )
                        .child(
                            settings_button("settings-back-up-now", back_up_label)
                                .on_click(cx.listener(|editor, _, _, cx| editor.back_up_now(cx))),
                        ),
                )
                .children(latest)
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(8.))
                        .child(
                            settings_button("settings-restore-file", "Restore from a file…")
                                .on_click(cx.listener(|editor, _, _, cx| {
                                    editor.choose_backup_file(cx);
                                })),
                        )
                        .child(
                            settings_button("settings-show-backups", "Show in Finder").on_click(
                                cx.listener(|editor, _, _, cx| editor.show_backups_folder(cx)),
                            ),
                        ),
                ),
        )
    }

    /// The "Window buttons" setting (Linux): one choice per side.
    fn render_window_buttons_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let current_side = WindowButtonsSide::current(cx);
        let choices = WindowButtonsSide::ALL
            .iter()
            .enumerate()
            .map(|(index, &side)| {
                div()
                    .id(("window-buttons-side", index))
                    .px(px(8.))
                    .py(px(2.))
                    .rounded(px(4.))
                    .cursor(CursorStyle::PointingHand)
                    .map(|choice| {
                        if side == current_side {
                            choice.bg(theme::sidebar_selected())
                        } else {
                            choice.hover(|style| style.bg(theme::hover()))
                        }
                    })
                    .child(side.name())
                    .on_click(cx.listener(move |editor, _, _, cx| {
                        editor.select_window_buttons_side(side, cx);
                    }))
            });
        div()
            .pb(px(12.))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .child(
                div().flex_1().min_w_0().child("Window buttons").child(
                    div()
                        .text_size(px(12.))
                        .text_color(theme::text_muted())
                        .child("Minimise, maximise and close"),
                ),
            )
            .child(div().flex().items_center().gap(px(2.)).children(choices))
    }

    /// The "Paper colour" setting: its current name and one swatch per color.
    fn render_paper_color_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let swatches = PaperColor::ALL.iter().enumerate().map(|(index, &color)| {
            let is_selected = color == self.paper_color;
            div()
                .id(("paper-color", index))
                .size(px(theme::PAPER_SWATCH_SIZE))
                .rounded_full()
                .bg(color.swatch())
                .border_2()
                .border_color(if is_selected {
                    theme::text()
                } else {
                    theme::border()
                })
                .cursor(CursorStyle::PointingHand)
                .on_click(cx.listener(move |editor, _, _, cx| {
                    editor.select_paper_color(color, cx);
                }))
        });
        div()
            .pb(px(12.))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .pb(px(6.))
                    .child("Paper colour")
                    .child(
                        div()
                            .text_color(theme::text_muted())
                            .child(self.paper_color.name()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(theme::PAPER_SWATCH_GAP))
                    .children(swatches),
            )
    }
}

/// A small button of the Settings panel.
/// The lines of the "About" section: "Atelier 0.2.0" (and whether this is
/// a release candidate or a development build), then the workspace's format and where it comes
/// from. The user's word for a new format is "updated".
fn about_lines(
    app_version: &str,
    build_kind: BuildKind,
    versions: &WorkspaceVersions,
) -> (String, Vec<String>) {
    let app_line = match build_kind {
        BuildKind::Official => format!("Atelier {app_version}"),
        BuildKind::ReleaseCandidate => format!("Atelier {app_version} · release candidate"),
        BuildKind::Development => format!("Atelier {app_version} · development build"),
    };
    let mut workspace_lines = vec![format!("Workspace format {}", versions.format)];
    if let Some(upgrade) = &versions.last_upgrade {
        let mut line = format!("Updated by Atelier {}", upgrade.by);
        if let Some(date) = upgrade.date_text() {
            line.push_str(&format!(" on {date}"));
        }
        if let Some(from) = &upgrade.from {
            line.push_str(&format!(", from {from}"));
        }
        workspace_lines.push(line);
    }
    if let Some(created_by) = &versions.created_by {
        workspace_lines.push(format!("Created by Atelier {created_by}"));
    }
    (app_line, workspace_lines)
}

pub(super) fn settings_button(
    id: impl Into<gpui::ElementId>,
    label: &'static str,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .px(px(8.))
        .py(px(4.))
        .rounded(px(4.))
        .bg(theme::hover())
        .cursor(CursorStyle::PointingHand)
        .hover(|style| style.bg(theme::border()))
        .flex_none()
        .child(label)
}

#[cfg(test)]
mod tests {
    use super::*;
    use atelier_core::{BlockKind, Caret};
    use gpui::{Entity, TestAppContext, VisualTestContext};

    use crate::editor::test_support::open_editor;

    const PAGE: &[(BlockKind, &str, usize)] = &[
        (BlockKind::Title, "T", 0),
        (BlockKind::Paragraph, "text", 0),
    ];

    fn reminder_time(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> TimeOfDay {
        editor.read_with(cx, |editor, _| {
            editor.workspace.settings().default_reminder_time
        })
    }

    #[test]
    fn about_says_which_versions_made_and_updated_the_workspace() {
        let versions = atelier_core::WorkspaceVersions {
            format: 11,
            created_by: Some("0.1.0".to_string()),
            last_upgrade: Some(atelier_core::WorkspaceUpgrade {
                by: "0.2.0".to_string(),
                from: Some("0.1.0".to_string()),
                at: None,
            }),
        };
        let (app_line, workspace_lines) = about_lines("0.2.0", BuildKind::Official, &versions);
        assert_eq!(app_line, "Atelier 0.2.0");
        assert_eq!(
            workspace_lines,
            [
                "Workspace format 11",
                "Updated by Atelier 0.2.0, from 0.1.0",
                "Created by Atelier 0.1.0",
            ]
        );
    }

    #[test]
    fn about_tells_a_development_build_and_a_workspace_without_history() {
        let (app_line, workspace_lines) = about_lines(
            "0.2.0",
            BuildKind::Development,
            &atelier_core::WorkspaceVersions::default(),
        );
        assert_eq!(app_line, "Atelier 0.2.0 · development build");
        assert_eq!(workspace_lines.len(), 1, "only its format");
        for line in workspace_lines.iter().chain([&app_line]) {
            let lowercase = line.to_lowercase();
            assert!(!lowercase.contains("upgrade") && !lowercase.contains("layout"));
        }
    }

    #[test]
    fn about_shows_a_release_candidate_with_its_full_version() {
        let (app_line, _) = about_lines(
            "0.0.5-rc.1",
            BuildKind::ReleaseCandidate,
            &atelier_core::WorkspaceVersions::default(),
        );
        assert_eq!(app_line, "Atelier 0.0.5-rc.1 · release candidate");
    }

    #[gpui::test]
    fn the_settings_show_the_about_section(cx: &mut TestAppContext) {
        let (_, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        cx.simulate_keystrokes("secondary-,");
        cx.run_until_parked();
        assert!(cx.debug_bounds("settings-about").is_some());
    }

    #[gpui::test]
    fn the_settings_cover_the_window_and_stay_inside_it(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        cx.simulate_keystrokes("secondary-,");
        cx.run_until_parked();
        let panel = cx
            .debug_bounds("settings-panel")
            .expect("the panel is drawn");
        let window = cx.update(|window, _| window.viewport_size());
        assert!(panel.origin.y >= px(0.) && panel.bottom() <= window.height);
        assert!(panel.origin.x >= px(0.) && panel.right() <= window.width);
        // Every row is there, the last ones reached by scrolling.
        assert!(cx.debug_bounds("settings-about").is_some());

        let done = cx.debug_bounds("settings-done").unwrap().center();
        cx.simulate_click(done, gpui::Modifiers::none());
        editor.read_with(cx, |editor, _| assert!(editor.settings_panel.is_none()));
    }

    #[gpui::test]
    fn the_settings_open_on_the_current_reminder_time(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        cx.simulate_keystrokes("secondary-,");
        editor.read_with(cx, |editor, _| {
            let panel = editor.settings_panel.as_ref().unwrap();
            assert_eq!(panel.reminder_time_field.text(), "8:00 AM");
        });
        cx.simulate_keystrokes("secondary-,");
        editor.read_with(cx, |editor, _| assert!(editor.settings_panel.is_none()));
    }

    #[gpui::test]
    fn choosing_a_paper_color_keeps_the_settings_open(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        cx.simulate_keystrokes("secondary-,");
        editor.update(cx, |editor, cx| {
            assert_eq!(editor.paper_color, PaperColor::Ice);
            editor.select_paper_color(PaperColor::Sage, cx);
        });
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.paper_color, PaperColor::Sage);
            assert!(editor.settings_panel.is_some());
        });
    }

    #[gpui::test]
    fn a_chosen_paper_color_is_back_at_the_next_launch(cx: &mut TestAppContext) {
        let folder = tempfile::tempdir().unwrap();
        let preferences_path = folder.path().join("preferences.txt");
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        editor.update(cx, |editor, cx| {
            editor.use_preferences_file(PreferencesFile::at(&preferences_path));
            editor.select_paper_color(PaperColor::Lilac, cx);
            editor.paper_color = PaperColor::default();
            editor.use_preferences_file(PreferencesFile::at(&preferences_path));
            assert_eq!(editor.paper_color, PaperColor::Lilac);
        });
    }

    #[gpui::test]
    fn a_chosen_window_buttons_side_applies_and_is_saved(cx: &mut TestAppContext) {
        let folder = tempfile::tempdir().unwrap();
        let preferences_path = folder.path().join("preferences.txt");
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        cx.simulate_keystrokes("secondary-,");
        editor.update(cx, |editor, cx| {
            assert_eq!(WindowButtonsSide::current(cx), WindowButtonsSide::Left);
            editor.use_preferences_file(PreferencesFile::at(&preferences_path));
            editor.select_paper_color(PaperColor::Lilac, cx);
            editor.select_window_buttons_side(WindowButtonsSide::System, cx);
            assert_eq!(WindowButtonsSide::current(cx), WindowButtonsSide::System);
            assert!(editor.settings_panel.is_some());
        });
        let saved = PreferencesFile::at(&preferences_path).load();
        assert_eq!(saved.window_buttons_side, WindowButtonsSide::System);
        // Choosing a side keeps the paper color chosen before.
        assert_eq!(saved.paper_color, PaperColor::Lilac);
    }

    #[gpui::test]
    fn typing_a_time_then_enter_changes_the_default_reminder_time(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        cx.simulate_keystrokes("secondary-,");
        cx.simulate_input("7:30 pm");
        cx.simulate_keystrokes("enter");
        assert_eq!(reminder_time(&editor, cx), TimeOfDay::new(19, 30).unwrap());
        editor.read_with(cx, |editor, _| {
            assert!(editor.settings_panel.is_none());
            assert_eq!(
                editor.page().blocks[1].text,
                "text",
                "the page is untouched"
            );
        });
    }

    #[gpui::test]
    fn text_that_is_not_a_time_changes_nothing(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        cx.simulate_keystrokes("secondary-,");
        cx.simulate_input("early");
        cx.simulate_keystrokes("enter");
        editor.read_with(cx, |editor, _| assert!(editor.settings_panel.is_some()));
        cx.simulate_keystrokes("escape");
        editor.read_with(cx, |editor, _| assert!(editor.settings_panel.is_none()));
        assert_eq!(reminder_time(&editor, cx), TimeOfDay::new(8, 0).unwrap());
    }
}
