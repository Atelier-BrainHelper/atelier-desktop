#!/usr/bin/env bash
#
# Cuts a release of Atelier: checks that everything is ready, then merges
# `proto` into `main` and pushes a tag `v<version>` in the three repositories
# (core, docs, desktop). Pushing the desktop tag is what starts the GitHub
# workflow that builds and publishes the DMG and the AppImage.
#
# What it does, in order:
#
#   1. Checks every repository: on `proto`, nothing uncommitted, in sync with
#      GitHub, tag not used yet, `main` not ahead of what we have.
#   2. Checks that the version in Cargo.toml (core and desktop) is exactly
#      the version released.
#   3. From 0.1.0 on, checks that the core has this version's golden
#      workspace committed (`scripts/check-golden-workspace.sh`, ADR 0037).
#   4. Checks the release notes, `release-notes/<version>.md`: written,
#      no longer a draft, in the format (`scripts/release-notes.py`, ADR 0050).
#   5. Removes old bundles (`--clean`: also the whole `target/` folders).
#   6. Runs `scripts/check.sh` of the core and of the desktop app.
#   7. Shows what it will do and asks you to type the version to confirm.
#   8. In each repository, core first: merges `proto` into `main`, tags it,
#      pushes `main` and the tag, goes back to `proto`.
#
# The order matters: the workflow clones the core at the same tag, so the core
# tag must exist on GitHub before the desktop tag is pushed.
#
# Usage, from anywhere in the repository:
#
#   scripts/release.sh [--dry-run] [--clean] <version>
#
# Example: `scripts/release.sh 0.0.4` creates the tag `v0.0.4`.
# `--dry-run` runs every check but changes and pushes nothing.
#
# Only official releases go through this script, and their version is a
# plain number (X.Y.Z, no suffix): a release candidate (`0.0.5-rc.1`) is
# built and installed on this computer by `scripts/install-candidate.sh`,
# never tagged or published (ADR 0043).
#
# Before running it, look at the "CI" workflow on GitHub (Actions tab): the
# script cannot see whether it is green.

# -e: stop on the first failing command. -u: error on undefined variables.
# -o pipefail: a pipeline fails if any command in it fails.
set -euo pipefail

# Always run from the repository root, whatever the current directory.
cd "$(dirname "$0")/.."

step() { printf '\n\033[1m==> %s\033[0m\n' "$1"; }
fail() {
    echo "error: $1" >&2
    exit 1
}

dry_run=false
clean_all=false
version=""
for argument in "$@"; do
    case "${argument}" in
        --dry-run) dry_run=true ;;
        --clean) clean_all=true ;;
        -*) fail "unknown option ${argument}" ;;
        *) version="${argument}" ;;
    esac
done

[[ -n "${version}" ]] || fail "usage: scripts/release.sh [--dry-run] [--clean] <version>   (example: 0.0.4)"
if [[ "${version}" =~ ^[0-9]+\.[0-9]+\.[0-9]+-.+$ ]]; then
    fail "'${version}' has a suffix: official versions are plain numbers (X.Y.Z). A release candidate is installed with scripts/install-candidate.sh."
fi
[[ "${version}" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] ||
    fail "'${version}' is not a valid version (expected X.Y.Z, for example 0.0.4)"
tag="v${version}"

# The repositories, in the order they are released: the core first.
core="$(cd .. && pwd)/atelier-core"
docs="$(cd .. && pwd)/atelier-docs"
desktop="$(pwd)"
repositories=("${core}" "${docs}" "${desktop}")

for repository in "${repositories[@]}"; do
    [[ -d "${repository}/.git" ]] || fail "${repository} is not a git repository (clone the three repositories side by side)."
done

step "Checking the repositories"
for repository in "${repositories[@]}"; do
    name="$(basename "${repository}")"
    git_in() { git -C "${repository}" "$@"; }

    [[ "$(git_in branch --show-current)" == "proto" ]] || fail "${name}: you must be on the 'proto' branch."
    [[ -z "$(git_in status --porcelain)" ]] || fail "${name}: there are uncommitted changes (commit or stash them)."

    git_in fetch --quiet origin
    [[ "$(git_in rev-parse proto)" == "$(git_in rev-parse origin/proto)" ]] ||
        fail "${name}: 'proto' and 'origin/proto' differ (push or pull first)."
    git_in rev-parse --verify --quiet origin/main > /dev/null || fail "${name}: 'origin/main' does not exist."

    if [[ -n "$(git_in tag --list "${tag}")" ]] || [[ -n "$(git_in ls-remote --tags origin "refs/tags/${tag}")" ]]; then
        fail "${name}: the tag ${tag} already exists."
    fi
    echo "ok: ${name}"
done

step "Checking the versions"
for repository in "${core}" "${desktop}"; do
    cargo_version="$(sed -n 's/^version = "\(.*\)"/\1/p' "${repository}/Cargo.toml" | head -n 1)"
    [[ "${cargo_version}" == "${version}" ]] ||
        fail "$(basename "${repository}")/Cargo.toml says ${cargo_version}, but ${tag} needs exactly ${version}."
    echo "ok: $(basename "${repository}") ${cargo_version}"
done

step "Checking the golden workspace"
scripts/check-golden-workspace.sh "${core}" "${version}"

step "Checking the release notes"
python3 scripts/release-notes.py check "${version}"

step "Cleaning"
rm -rf "${desktop}/target/bundle"
if [[ "${clean_all}" == true ]]; then
    (cd "${core}" && cargo clean)
    (cd "${desktop}" && cargo clean)
fi

step "Core checks"
"${core}/scripts/check.sh"

step "Desktop checks"
"${desktop}/scripts/check.sh"

step "Ready to release ${tag}"
echo "For each of atelier-core, atelier-docs, atelier-desktop (in this order):"
echo "  - merge 'proto' into 'main' (merge commit)"
echo "  - create the tag ${tag}"
echo "  - push 'main' and ${tag} to GitHub"
echo "Pushing the desktop tag starts the build and publishes the GitHub Release."

if [[ "${dry_run}" == true ]]; then
    echo
    echo "Dry run: nothing was changed or pushed."
    exit 0
fi

echo
read -r -p "Type the version (${version}) to confirm: " confirmation
[[ "${confirmation}" == "${version}" ]] || fail "not confirmed, nothing was changed."

released=()
# If something fails midway, say what is already published: it cannot be undone
# automatically, so the person must know where things stand.
on_failure() {
    echo >&2
    echo "The release stopped midway. Already pushed: ${released[*]:-nothing}." >&2
    echo "Check each repository with 'git status' before trying again." >&2
}
trap on_failure ERR

for repository in "${repositories[@]}"; do
    name="$(basename "${repository}")"
    step "Releasing ${name}"
    git -C "${repository}" checkout main
    git -C "${repository}" merge --ff-only origin/main
    git -C "${repository}" merge --no-ff proto -m "chore(release): ${tag}"
    git -C "${repository}" tag -a "${tag}" -m "Atelier ${version}"
    git -C "${repository}" push origin main "${tag}"
    git -C "${repository}" checkout proto
    released+=("${name}")
done

trap - ERR
step "Released ${tag}"
echo "Follow the build: https://github.com/Atelier-BrainHelper/atelier-desktop/actions"
