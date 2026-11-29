//! What the shown views of databases give (their rows in order, a board's
//! columns), kept until something could change it.
//!
//! Filtering and sorting walk every row of a database: 25 ms for 50,000
//! rows with a text filter and two sorts. A frame asks for the same view
//! several times (to list a board, to draw it, to measure its width), and
//! every frame of a scroll asks again. The result only depends on the
//! workspace's content, the view's settings and the day (filters like
//! "before today"), so it is kept with them and computed again only when
//! one of them changes.
//!
//! The workspace's content is followed through [`Workspace::revision`],
//! which goes up with every change. Rows' values loaded from storage don't
//! change it, so a view is only kept once its database is open: the editor
//! opens the databases it shows at the start of every frame, before
//! drawing them.
//!
//! [`Workspace::revision`]: atelier_core::Workspace::revision

use std::cell::RefCell;
use std::collections::HashMap;

use atelier_core::{CalendarDate, View, ViewsOwner};

/// What one database's shown view gave, and what it was computed from.
struct KeptResult<Output> {
    revision: u64,
    today: CalendarDate,
    view: View,
    output: Output,
}

/// The last result of a computation on the shown view of each database
/// and of each view block.
pub(super) struct ViewCache<Output> {
    kept: RefCell<HashMap<ViewsOwner, KeptResult<Output>>>,
}

impl<Output> Default for ViewCache<Output> {
    fn default() -> Self {
        Self {
            kept: RefCell::default(),
        }
    }
}

impl<Output: Clone> ViewCache<Output> {
    /// The result for `view` of `owner`: the kept one when the
    /// workspace's `revision`, the view and `today` are those it was
    /// computed from, otherwise `compute`'s, which is kept.
    pub(super) fn get_or_compute(
        &self,
        owner: ViewsOwner,
        revision: u64,
        today: CalendarDate,
        view: &View,
        compute: impl FnOnce() -> Output,
    ) -> Output {
        if let Some(kept) = self.kept.borrow().get(&owner)
            && kept.revision == revision
            && kept.today == today
            && kept.view == *view
        {
            return kept.output.clone();
        }
        let output = compute();
        self.kept.borrow_mut().insert(
            owner,
            KeptResult {
                revision,
                today,
                view: view.clone(),
                output: output.clone(),
            },
        );
        output
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use atelier_core::ViewLayout;

    use super::*;

    #[test]
    fn a_result_is_computed_again_only_when_its_inputs_change() {
        let cache: ViewCache<usize> = ViewCache::default();
        let database = ViewsOwner::Database(atelier_core::DocumentId::new());
        let today = CalendarDate::new(2026, 11, 28).unwrap();
        let table = View::new("Table", ViewLayout::Table);
        let computed = Cell::new(0);
        let compute = || {
            computed.set(computed.get() + 1);
            computed.get()
        };
        assert_eq!(cache.get_or_compute(database, 1, today, &table, compute), 1);
        assert_eq!(cache.get_or_compute(database, 1, today, &table, compute), 1);
        // A change in the workspace.
        assert_eq!(cache.get_or_compute(database, 2, today, &table, compute), 2);
        // Another day.
        let tomorrow = CalendarDate::new(2026, 11, 29).unwrap();
        assert_eq!(
            cache.get_or_compute(database, 2, tomorrow, &table, compute),
            3
        );
        // Other settings for the view.
        let gallery = View::new("Table", ViewLayout::Gallery);
        assert_eq!(
            cache.get_or_compute(database, 2, tomorrow, &gallery, compute),
            4
        );
        assert_eq!(
            cache.get_or_compute(database, 2, tomorrow, &gallery, compute),
            4
        );
    }
}
