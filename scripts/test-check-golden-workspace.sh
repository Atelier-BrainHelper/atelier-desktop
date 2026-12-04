#!/usr/bin/env bash
#
# Tests `scripts/check-golden-workspace.sh` against a throwaway git
# repository that stands in for atelier-core. `scripts/check.sh` runs it.
#
# Usage, from anywhere in the repository:
#
#   scripts/test-check-golden-workspace.sh

# -e: stop on the first failing command. -u: error on undefined variables.
# -o pipefail: a pipeline fails if any command in it fails.
set -euo pipefail

cd "$(dirname "$0")/.."
check="$(pwd)/scripts/check-golden-workspace.sh"

fake_core="$(mktemp -d)"
trap 'rm -rf "${fake_core}"' EXIT
git -C "${fake_core}" init --quiet
# A fixed author, so the test works on a machine with no git identity (CI).
commit() {
    git -C "${fake_core}" -c user.name=test -c user.email=test@example.invalid \
        commit --quiet --allow-empty -m "$1"
}
commit "start"

failures=0

# expect <ok|refused> <version> <test name>
expect() {
    local expected="$1" version="$2" name="$3" outcome
    if "${check}" "${fake_core}" "${version}" > /dev/null 2>&1; then
        outcome=ok
    else
        outcome=refused
    fi
    if [[ "${outcome}" == "${expected}" ]]; then
        echo "ok: ${name}"
    else
        echo "FAILED: ${name} (expected ${expected}, got ${outcome})" >&2
        failures=$((failures + 1))
    fi
}

# make_golden <version> <files…>: writes these files of its golden folder.
make_golden() {
    local folder="${fake_core}/tests/fixtures/workspaces/v$1"
    shift
    mkdir -p "${folder}"
    for file in "$@"; do
        echo "${file}" > "${folder}/${file}"
    done
}

expect ok 0.0.1-alpha "a test release before 0.1 needs no golden workspace"
expect ok 0.1.0-alpha "an alpha of 0.1.0 needs no golden workspace"
expect ok 0.1.0-beta.2 "a beta of 0.1.0 needs no golden workspace"
expect refused 0.1.0-rc.1 "the first release candidate needs its golden workspace"
expect refused 0.1.0 "a release needs its golden workspace"
expect refused 0.1.1 "a patch release needs its golden workspace"
expect refused 0.2.0-alpha "a pre-release after 0.1.0 needs its golden workspace"
expect refused 1.0.0 "a major release needs its golden workspace"
expect refused not-a-version "an invalid version is refused"

make_golden 0.1.0-rc.1 workspace.db keys phrase.txt
git -C "${fake_core}" add .
commit "three files of four"
expect refused 0.1.0-rc.1 "a golden workspace missing a file is refused"

make_golden 0.1.0-rc.1 expected.txt
expect refused 0.1.0-rc.1 "a golden file that is not committed is refused"

git -C "${fake_core}" add .
commit "the whole golden workspace"
expect ok 0.1.0-rc.1 "a committed golden workspace passes"
expect ok v0.1.0-rc.1 "a version given as a tag passes too"
expect refused 0.1.0-rc.2 "another candidate needs its own golden workspace"

make_golden 0.1.0 workspace.db keys phrase.txt expected.txt
git -C "${fake_core}" add .
commit "the release's golden workspace"
expect ok 0.1.0 "a release with its committed golden workspace passes"

if ((failures > 0)); then
    echo "${failures} golden workspace check test(s) failed" >&2
    exit 1
fi
echo "All golden workspace check tests passed"
