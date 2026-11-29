#!/usr/bin/env bash
#
# Builds and runs the app like `cargo run`, but on macOS signs it first with
# a stable local code-signing identity.
#
# Why: `cargo build` gives the app a new signature at every rebuild, and the
# macOS Keychain remembers "Always Allow" for one signature only, so it asks
# for the Mac's password again (twice) after each rebuild. Signed with the
# same certificate every time, the app keeps its permission.
#
# Setup, once per Mac: create a code-signing certificate in Keychain Access
# (Certificate Assistant > Create a Certificate, type "Code Signing"), then
# put its name in your shell profile (~/.zshrc):
#
#   export ATELIER_SIGNING_IDENTITY="<the certificate's name>"
#
# Without it, the app runs unsigned (and the Keychain keeps asking).
#
# Usage, from anywhere in the repository:
#
#   scripts/run.sh [--release] [app arguments…]
#   scripts/run.sh --workspace /tmp/demo --insecure-dev-keys

# -e: stop on the first failing command. -u: error on undefined variables.
# -o pipefail: a pipeline fails if any command in it fails.
set -euo pipefail

# Always run from the repository root, whatever the current directory.
cd "$(dirname "$0")/.."

profile="debug"
if [[ "${1:-}" == "--release" ]]; then
    profile="release"
    shift
    cargo build --release
else
    cargo build
fi
app="target/${profile}/atelier"

if [[ "$(uname)" == "Darwin" ]]; then
    identity="${ATELIER_SIGNING_IDENTITY:-}"
    if [[ -z "${identity}" ]]; then
        echo "note: ATELIER_SIGNING_IDENTITY is not set, so the app is not signed:" \
            "macOS will ask for the keychain again after each rebuild." >&2
    else
        # --force replaces the signature the linker gave the app.
        codesign --force --sign "${identity}" "${app}"
    fi
fi

exec "${app}" "$@"
