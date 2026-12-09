//! The open workspace's reminders: handed to the system after each save,
//! and the page opened by a click on their notification.

use std::rc::Rc;

use atelier_core::{CalendarDate, DocumentId};
use gpui::Context;

use super::{Editor, displayed_title};
use crate::reminders::{MOST_PLANNED, PlannedReminder, ReminderScheduler};

impl Editor {
    /// Rings the workspace's reminders through `scheduler`, from now on.
    pub fn use_reminder_scheduler(&mut self, scheduler: Rc<dyn ReminderScheduler>) {
        self.reminder_scheduler = Some(scheduler);
        self.schedule_reminders();
    }

    /// Hands the reminders to come to the scheduler, when they changed.
    pub(super) fn schedule_reminders(&mut self) {
        let Some(scheduler) = self.reminder_scheduler.clone() else {
            return;
        };
        let planned: Vec<PlannedReminder> = self
            .workspace
            .upcoming_reminders(CalendarDate::now())
            .into_iter()
            .take(MOST_PLANNED)
            .map(|reminder| {
                let info = self.workspace.info(reminder.page);
                PlannedReminder {
                    tag: format!("{}/{}", reminder.page.0, reminder.rings_at),
                    title: displayed_title(info.map_or("", |info| info.title.as_str())).to_string(),
                    rings_at: reminder.rings_at,
                }
            })
            .collect();
        if self.planned_reminders.as_ref() != Some(&planned) {
            scheduler.replace_all(&planned);
            self.planned_reminders = Some(planned);
        }
    }

    /// A click on the notification tagged `tag`: opens its page, if it is
    /// still there.
    pub fn open_reminder(&mut self, tag: &str, cx: &mut Context<Self>) {
        let page = tag
            .split_once('/')
            .and_then(|(page, _)| page.parse::<DocumentId>().ok())
            .filter(|&page| self.workspace.info(page).is_some());
        if let Some(page) = page {
            self.open_document(page, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use atelier_core::{Caret, Reminder, TextDate, Workspace};
    use gpui::TestAppContext;

    use super::*;
    use crate::editor::test_support::open_editor_on;

    /// Keeps the last list it was given.
    #[derive(Default)]
    struct Recorder(RefCell<Vec<PlannedReminder>>);

    impl ReminderScheduler for Recorder {
        fn replace_all(&self, reminders: &[PlannedReminder]) {
            *self.0.borrow_mut() = reminders.to_vec();
        }
    }

    #[gpui::test]
    fn reminders_are_handed_over_after_a_save_and_a_click_opens_the_page(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let journal = workspace.create_page("Journal");
        let trip = workspace.create_page("Trip");
        let (editor, cx) = open_editor_on(cx, workspace, journal, Caret::new(1, 0));
        let recorder = Rc::new(Recorder::default());
        let next_year = CalendarDate::today().add_days(365).unwrap();
        editor.update(cx, |editor, cx| {
            editor.use_reminder_scheduler(recorder.clone());
            assert!(recorder.0.borrow().is_empty());
            let date = TextDate {
                reminder: Some(Reminder::AtTime),
                ..next_year.into()
            };
            editor
                .workspace
                .edit_page(trip, |page| page.insert_date(Caret::new(1, 0), date));
            editor.save_now();
            let planned = recorder.0.borrow().clone();
            assert_eq!(planned.len(), 1);
            assert_eq!(planned[0].title, "Trip");
            editor.open_reminder(&planned[0].tag, cx);
            assert_eq!(editor.pane.shown_page, trip);
        });
    }
}
