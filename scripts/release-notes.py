"""Drafts and checks the release notes of a version (ADR 0050).

Each release has its notes in `release-notes/X.Y.Z.md`, written for the
people who use the app. The website and the GitHub Release show them as
they are, so their format is small and fixed:

    # Atelier 0.0.6

    An optional paragraph saying what this release is about.

    ## Added
    - One sentence per change.

    ## Improved
    ## Fixed
    ## Known issues

Only these four sections, in this order, each optional. A section may be
split into topics with `### Dates` lines: then every item is under a
topic, a topic has at least one item and appears once per section. Items are single
bullets; a long one goes on over the next lines, indented by two spaces.
Inside them, only `code`, **bold** and [links](https://…).

Usage, from anywhere in the repository:

    python3 scripts/release-notes.py draft 0.0.6   writes a draft from the commits
    python3 scripts/release-notes.py check 0.0.6   checks the notes before a release

`draft` lists the commits of the core and of the desktop app since the
last release: `feat` under Added, `perf` and `style` under Improved, `fix`
under Fixed; the others (refactor, test, docs, ci, build, chore) are left
out. The draft starts with a marker line: rewrite each item for users,
then remove the marker. `scripts/release.sh` runs `check`, which refuses
a draft.

Only the Python standard library is used.
"""

from __future__ import annotations

import re
import subprocess
import sys
from pathlib import Path

DESKTOP = Path(__file__).resolve().parent.parent
CORE = DESKTOP.parent / "atelier-core"
NOTES_FOLDER = DESKTOP / "release-notes"

# The sections a release may have, in the order they must appear.
SECTIONS = ["Added", "Improved", "Fixed", "Known issues"]
# Which commits go in which section of a draft (Conventional Commits types).
SECTION_OF_COMMIT_TYPE = {"feat": "Added", "perf": "Improved", "style": "Improved", "fix": "Fixed"}
DRAFT_MARKER = "<!-- draft: rewrite each item for the people who use the app, then remove this line -->"

VERSION = re.compile(r"\d+\.\d+\.\d+")
RELEASE_TAG = re.compile(r"v(\d+)\.(\d+)\.(\d+)")
COMMIT_SUBJECT = re.compile(r"(?P<type>[a-z]+)(\((?P<scope>[^)]*)\))?!?: (?P<summary>.+)")
# What a line of the notes may be, after the title (and the website's
# date line, which only the website's copy has).
SECTION_HEADING = re.compile(r"## (.+)")
TOPIC_HEADING = re.compile(r"### (.+)")
ITEM_START = re.compile(r"- \S")
ITEM_CONTINUATION = re.compile(r"  \S")


def last_release_tag(repository: Path) -> str:
    """The highest official tag (`vX.Y.Z`, no suffix) of a repository: the
    alpha tags and `update-feeds` are not releases."""
    tags = subprocess.run(
        ["git", "-C", str(repository), "tag", "--list", "v*"], capture_output=True, text=True, check=True
    ).stdout.split()
    releases = [tag for tag in tags if RELEASE_TAG.fullmatch(tag)]
    if not releases:
        sys.exit(f"error: {repository.name} has no release tag (vX.Y.Z)")
    return max(releases, key=lambda tag: tuple(int(part) for part in RELEASE_TAG.fullmatch(tag).groups()))


def commit_subjects(repository: Path, since_tag: str) -> list[str]:
    """The subjects of the commits made since a tag, oldest first, merges
    left out."""
    return subprocess.run(
        ["git", "-C", str(repository), "log", "--no-merges", "--reverse", "--format=%s", f"{since_tag}..HEAD"],
        capture_output=True,
        text=True,
        check=True,
    ).stdout.splitlines()


def draft(version: str) -> None:
    """Writes `release-notes/<version>.md` from the commits since the last
    release. Never overwrites notes already there."""
    notes_file = NOTES_FOLDER / f"{version}.md"
    if notes_file.exists():
        sys.exit(f"error: {notes_file.relative_to(DESKTOP)} already exists; edit it, or delete it to start again")

    items_by_section: dict[str, list[str]] = {section: [] for section in SECTIONS}
    for repository in (CORE, DESKTOP):
        since_tag = last_release_tag(repository)
        print(f"{repository.name}: commits since {since_tag}")
        for subject in commit_subjects(repository, since_tag):
            commit = COMMIT_SUBJECT.fullmatch(subject)
            if not commit or commit["type"] not in SECTION_OF_COMMIT_TYPE:
                continue
            summary = commit["summary"][0].upper() + commit["summary"][1:]
            # The scope stays as a hint for the rewrite ("[table]").
            hint = f"[{commit['scope']}] " if commit["scope"] else ""
            items_by_section[SECTION_OF_COMMIT_TYPE[commit["type"]]].append(f"- {hint}{summary}")

    lines = [DRAFT_MARKER, f"# Atelier {version}", ""]
    for section, items in items_by_section.items():
        if items:
            lines += [f"## {section}", *items, ""]
    NOTES_FOLDER.mkdir(exist_ok=True)
    notes_file.write_text("\n".join(lines), encoding="utf-8")
    item_count = sum(len(items) for items in items_by_section.values())
    print(f"wrote {notes_file.relative_to(DESKTOP)}: {item_count} items to rewrite for users")


def format_problems(version: str, text: str) -> list[str]:
    """Everything in the notes that breaks the format, as messages with
    their line number; an empty list means the notes are fine."""
    lines = text.splitlines()
    problems = []
    if DRAFT_MARKER in lines:
        problems.append("still a draft: rewrite the items for users, then remove the marker line")
        # Checked without it, so the draft's other problems show too.
        lines = [line for line in lines if line != DRAFT_MARKER]

    if not lines or lines[0] != f"# Atelier {version}":
        problems.append(f"line 1: the title must be '# Atelier {version}'")
    sections_seen: list[str] = []
    topics_seen: list[str] = []  # the topics of the current section
    open_topic: tuple[int, str] | None = None  # line and name of a topic with no item yet
    item_count = 0
    previous_line = ""

    def close_topic() -> None:
        nonlocal open_topic
        if open_topic:
            problems.append(f"line {open_topic[0]}: empty topic '{open_topic[1]}'")
        open_topic = None

    for number, line in enumerate(lines[1:], start=2):
        heading = SECTION_HEADING.fullmatch(line)
        topic = TOPIC_HEADING.fullmatch(line)
        if heading:
            close_topic()
            topics_seen = []
            section = heading.group(1)
            if section not in SECTIONS:
                problems.append(f"line {number}: unknown section '{section}' (allowed: {', '.join(SECTIONS)})")
            elif section in sections_seen or (
                sections_seen and SECTIONS.index(section) < SECTIONS.index(sections_seen[-1])
            ):
                problems.append(f"line {number}: '{section}' is repeated or out of order ({', '.join(SECTIONS)})")
            else:
                sections_seen.append(section)
        elif topic:
            close_topic()
            if not sections_seen:
                problems.append(f"line {number}: a topic before any section")
            elif topic.group(1) in topics_seen:
                problems.append(f"line {number}: topic '{topic.group(1)}' is repeated in its section")
            topics_seen.append(topic.group(1))
            open_topic = (number, topic.group(1))
        elif ITEM_START.match(line):
            if not sections_seen:
                problems.append(f"line {number}: an item before any section")
            elif not topics_seen and _topics_follow(lines, number):
                problems.append(f"line {number}: an item outside a topic (a topic follows in this section)")
            open_topic = None
            item_count += 1
        elif ITEM_CONTINUATION.match(line):
            if not (ITEM_START.match(previous_line) or ITEM_CONTINUATION.match(previous_line)):
                problems.append(f"line {number}: an indented line that doesn't follow an item")
        elif line.strip() and sections_seen:
            problems.append(f"line {number}: only items ('- …') may follow a section heading")
        elif line.startswith("#"):
            problems.append(f"line {number}: only '## Section' headings are allowed after the title")
        previous_line = line
    close_topic()
    if item_count == 0:
        problems.append("no item: a release says at least one thing")
    return problems


def _topics_follow(lines: list[str], item_line: int) -> bool:
    """Whether a `### topic` comes later in the section of the item on
    `item_line` (counted from 1): then that item is outside every topic."""
    for line in lines[item_line:]:
        if SECTION_HEADING.fullmatch(line):
            return False
        if TOPIC_HEADING.fullmatch(line):
            return True
    return False


def check(version: str) -> None:
    """Stops with the list of problems if the notes of `version` are
    missing, still a draft, or outside the format."""
    notes_file = NOTES_FOLDER / f"{version}.md"
    shown_path = notes_file.relative_to(DESKTOP)
    if not notes_file.exists():
        sys.exit(f"error: {shown_path} is missing: write it with 'python3 scripts/release-notes.py draft {version}'")
    problems = format_problems(version, notes_file.read_text(encoding="utf-8"))
    if problems:
        sys.exit("\n".join(f"error: {shown_path}: {problem}" for problem in problems))
    print(f"ok: {shown_path}")


def main() -> None:
    if len(sys.argv) != 3 or sys.argv[1] not in ("draft", "check") or not VERSION.fullmatch(sys.argv[2]):
        sys.exit("usage: python3 scripts/release-notes.py draft|check X.Y.Z   (example: draft 0.0.6)")
    command, version = sys.argv[1], sys.argv[2]
    if command == "draft":
        draft(version)
    else:
        check(version)


if __name__ == "__main__":
    main()
