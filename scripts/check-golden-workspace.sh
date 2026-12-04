#!/usr/bin/env bash
#
# Checks that the golden workspace of a release is committed in the core
# (ADR 0037). Each release, from v0.1.0-rc.1 on, leaves one in
# `atelier-core/tests/fixtures/workspaces/v<version>/`: every later version
# opens it, upgrades it and must find exactly what it held. A release that
# forgot to make it would leave a gap no later version can fill.
#
# Versions before 0.1.0-rc.1 need none: before the first release, a change
# of format refuses older workspaces instead of upgrading them (ADR 0009).
# Those are 0.0.x, and the alpha, beta and rc.0 versions of 0.1.0.
#
# `scripts/release.sh` runs it; `scripts/test-check-golden-workspace.sh`
# tests it.
#
# Usage:
#
#   scripts/check-golden-workspace.sh <atelier-core folder> <version>
#
# Example: `scripts/check-golden-workspace.sh ../atelier-core 0.1.0-rc.1`.
# It exits with 0 when the golden workspace is there or not needed, and 1
# (with what to do) when it is missing.

# -e: stop on the first failing command. -u: error on undefined variables.
# -o pipefail: a pipeline fails if any command in it fails.
set -euo pipefail

fail() {
    echo "error: $1" >&2
    exit 1
}

[[ $# -eq 2 ]] || fail "usage: scripts/check-golden-workspace.sh <atelier-core folder> <version>"
core="$1"
version="${2#v}"

[[ "${version}" =~ ^([0-9]+)\.([0-9]+)\.([0-9]+)(-([0-9A-Za-z.]+))?$ ]] ||
    fail "'${version}' is not a valid version (expected X.Y.Z or X.Y.Z-rc.1)"
major="${BASH_REMATCH[1]}"
minor="${BASH_REMATCH[2]}"
patch="${BASH_REMATCH[3]}"
pre_release="${BASH_REMATCH[5]}"

# Whether this version comes before 0.1.0-rc.1, the first one with a golden
# workspace. Any unknown pre-release label of 0.1.0 counts as needing one:
# when in doubt, ask for it.
before_first_golden() {
    if ((major == 0 && minor == 0)); then
        return 0
    fi
    if ((major == 0 && minor == 1 && patch == 0)); then
        case "${pre_release}" in
            alpha* | beta* | rc.0) return 0 ;;
        esac
    fi
    return 1
}

if before_first_golden; then
    echo "ok: ${version} comes before 0.1.0-rc.1 and needs no golden workspace"
    exit 0
fi

folder="tests/fixtures/workspaces/v${version}"
missing=()
for file in workspace.db keys phrase.txt expected.txt; do
    # `ls-files` lists what is committed or staged; the release script has
    # already checked that nothing is left uncommitted.
    if [[ -z "$(git -C "${core}" ls-files -- "${folder}/${file}")" ]]; then
        missing+=("${file}")
    fi
done

if ((${#missing[@]} > 0)); then
    {
        echo "error: atelier-core has no committed golden workspace for ${version}."
        echo "Missing in ${folder}/: ${missing[*]}"
        echo
        echo "Every release from 0.1.0-rc.1 on leaves one (ADR 0037). In atelier-core:"
        echo
        echo "  cargo run --example make_golden_workspace -- ${version}"
        echo "  ATELIER_BLESS=1 cargo test --test golden"
        echo
        echo "Then commit ${folder}/ and push 'proto'."
    } >&2
    exit 1
fi

echo "ok: golden workspace ${folder}/"
