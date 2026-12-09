"""Tests of the release notes' format check (`scripts/release-notes.py`).

Run by `scripts/check.sh`; on its own: `python3 scripts/test-release-notes.py`.
Only the Python standard library is used.
"""

from __future__ import annotations

import importlib.util
import unittest
from pathlib import Path

# The script's name has a dash, so it is loaded from its path.
SCRIPT = Path(__file__).resolve().parent / "release-notes.py"
specification = importlib.util.spec_from_file_location("release_notes", SCRIPT)
release_notes = importlib.util.module_from_spec(specification)
specification.loader.exec_module(release_notes)

GOOD_NOTES = """# Atelier 0.0.6

A release about database views.

## Added
- A side panel: pages opened from a database view open on the right.
- Edit a card's values in place,
  without opening its page.

## Fixed
- Secondary text is easier to read in light mode.
"""


def problems(text: str, version: str = "0.0.6") -> list[str]:
    return release_notes.format_problems(version, text)


class FormatCheckTests(unittest.TestCase):
    def test_notes_in_the_format_have_no_problem(self) -> None:
        self.assertEqual(problems(GOOD_NOTES), [])

    def test_a_draft_is_refused_even_when_well_formed(self) -> None:
        draft = release_notes.DRAFT_MARKER + "\n" + GOOD_NOTES
        self.assertEqual(len(problems(draft)), 1)
        self.assertIn("still a draft", problems(draft)[0])

    def test_the_title_must_name_the_released_version(self) -> None:
        self.assertIn("line 1", problems(GOOD_NOTES, version="0.0.7")[0])

    def test_an_unknown_section_is_refused(self) -> None:
        notes = GOOD_NOTES.replace("## Fixed", "## Bug fixes")
        self.assertIn("unknown section 'Bug fixes'", problems(notes)[0])

    def test_sections_out_of_order_are_refused(self) -> None:
        notes = "# Atelier 0.0.6\n## Fixed\n- One.\n## Added\n- Two.\n"
        self.assertIn("out of order", problems(notes)[0])

    def test_text_after_a_section_must_be_an_item(self) -> None:
        notes = GOOD_NOTES + "A stray paragraph.\n"
        self.assertIn("only items", problems(notes)[0])

    def test_notes_without_any_item_are_refused(self) -> None:
        self.assertIn("no item", problems("# Atelier 0.0.6\n\nNothing yet.\n")[0])


GROUPED_NOTES = """# Atelier 0.0.6

## Added
### Dates
- A date panel.
### Views
- Card sizes.
"""


class TopicTests(unittest.TestCase):
    def test_topics_inside_a_section_are_in_the_format(self) -> None:
        self.assertEqual(problems(GROUPED_NOTES), [])

    def test_a_topic_outside_a_section_is_refused(self) -> None:
        notes = "# Atelier 0.0.6\n### Dates\n- One.\n"
        self.assertIn("topic", problems(notes)[0])

    def test_an_empty_topic_is_refused(self) -> None:
        notes = GROUPED_NOTES.replace("- A date panel.\n", "")
        self.assertTrue(any("empty topic 'Dates'" in problem for problem in problems(notes)))

    def test_a_topic_repeated_in_a_section_is_refused(self) -> None:
        notes = GROUPED_NOTES.replace("### Views", "### Dates")
        self.assertTrue(any("repeated" in problem for problem in problems(notes)))

    def test_an_item_before_the_first_topic_of_a_section_is_refused(self) -> None:
        notes = GROUPED_NOTES.replace("### Dates\n", "- Loose item.\n### Dates\n")
        self.assertTrue(any("outside a topic" in problem for problem in problems(notes)))

    def test_the_same_topic_may_appear_in_two_sections(self) -> None:
        notes = GROUPED_NOTES + "\n## Fixed\n### Dates\n- A fix.\n"
        self.assertEqual(problems(notes), [])


class CommitSortingTests(unittest.TestCase):
    def test_commit_subjects_give_their_type_scope_and_summary(self) -> None:
        commit = release_notes.COMMIT_SUBJECT.fullmatch("feat(table): fit columns")
        self.assertEqual((commit["type"], commit["scope"], commit["summary"]), ("feat", "table", "fit columns"))

    def test_only_user_facing_commit_types_reach_the_draft(self) -> None:
        sections = release_notes.SECTION_OF_COMMIT_TYPE
        self.assertEqual(sections["feat"], "Added")
        self.assertEqual(sections["fix"], "Fixed")
        for left_out in ("refactor", "test", "docs", "ci", "build", "chore"):
            self.assertNotIn(left_out, sections)


if __name__ == "__main__":
    unittest.main()
