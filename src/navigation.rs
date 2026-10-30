//! Back and forward between pages, like a web browser.
//!
//! The history belongs to a window, not to the documents: it is never saved
//! or synced (ADR 0004 in the docs repository).

use atelier_core::DocumentId;

/// The pages visited in one window: the current one, the ones before it
/// (Back, ⌘[) and the ones after it (Forward, ⌘]).
///
/// Opening a page from anywhere (sidebar, page block, breadcrumb) is a
/// [`visit`](Self::visit): it clears the forward pages, as in a browser.
#[derive(Debug)]
pub struct NavigationHistory {
    /// Pages before the current one, the most recent last.
    back_pages: Vec<DocumentId>,
    /// The page shown in the window.
    current_page: DocumentId,
    /// Pages left by going back, the next one last.
    forward_pages: Vec<DocumentId>,
}

impl NavigationHistory {
    /// A history that starts on `start_page`, with nothing to go back to.
    pub fn new(start_page: DocumentId) -> Self {
        Self {
            back_pages: Vec::new(),
            current_page: start_page,
            forward_pages: Vec::new(),
        }
    }

    /// The page shown in the window.
    pub fn current_page(&self) -> DocumentId {
        self.current_page
    }

    /// Opens `page`. Does nothing if it is already the current page, so
    /// clicking the same page twice doesn't fill the history.
    pub fn visit(&mut self, page: DocumentId) {
        if page == self.current_page {
            return;
        }
        self.back_pages.push(self.current_page);
        self.current_page = page;
        self.forward_pages.clear();
    }

    /// Goes back one page and returns it, or `None` at the start.
    pub fn go_back(&mut self) -> Option<DocumentId> {
        let previous_page = self.back_pages.pop()?;
        self.forward_pages.push(self.current_page);
        self.current_page = previous_page;
        Some(previous_page)
    }

    /// Goes forward one page and returns it, or `None` at the end.
    pub fn go_forward(&mut self) -> Option<DocumentId> {
        let next_page = self.forward_pages.pop()?;
        self.back_pages.push(self.current_page);
        self.current_page = next_page;
        Some(next_page)
    }

    /// Whether Back would do something (to grey out the button).
    pub fn can_go_back(&self) -> bool {
        !self.back_pages.is_empty()
    }

    /// Whether Forward would do something (to grey out the button).
    pub fn can_go_forward(&self) -> bool {
        !self.forward_pages.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn back_and_forward_retrace_the_visits() {
        let [home, travel, japan] = [DocumentId::new(), DocumentId::new(), DocumentId::new()];
        let mut history = NavigationHistory::new(home);
        history.visit(travel);
        history.visit(japan);

        assert_eq!(history.go_back(), Some(travel));
        assert_eq!(history.go_back(), Some(home));
        assert_eq!(history.go_back(), None);
        assert_eq!(history.current_page(), home);

        assert_eq!(history.go_forward(), Some(travel));
        assert_eq!(history.go_forward(), Some(japan));
        assert_eq!(history.go_forward(), None);
    }

    #[test]
    fn visiting_after_going_back_clears_forward() {
        let [home, travel, ideas] = [DocumentId::new(), DocumentId::new(), DocumentId::new()];
        let mut history = NavigationHistory::new(home);
        history.visit(travel);
        history.go_back();
        history.visit(ideas);

        assert!(!history.can_go_forward());
        assert_eq!(history.go_back(), Some(home));
    }

    #[test]
    fn visiting_the_current_page_changes_nothing() {
        let home = DocumentId::new();
        let mut history = NavigationHistory::new(home);
        history.visit(home);
        assert!(!history.can_go_back());
    }
}
