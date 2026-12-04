#!/usr/bin/env bash
#
# Tries the whole updater on this Mac, without a real release (ADR 0038):
# builds the app, installs a copy in a test folder, makes a pretend newer
# version of it, signs it and its feed with the TEST key, and serves them
# on 127.0.0.1. The test copy, started with `--update-feed`, finds the
# update, downloads it, checks it, and installs it when it quits or with
# Settings › Updates › "Restart to update".
#
# The pretend update is the same app with a higher version in its
# Info.plist: after the update the app still says the old version
# inside, so it offers the same update again. Enough to see every step.
#
# Output, in `target/update-test/` (removed and made again each time):
#
#   Applications/Atelier.app          the "installed" copy to run
#   feeds/stable.json(.minisig)       the feed, signed as "atelier feed stable"
#   downloads/v<version>/…zip(.minisig)  the update, signed with its version
#
# Usage, from anywhere in the repository (macOS only for now):
#
#   scripts/serve-test-update.sh [--no-build] [port]
#
# `--no-build` reuses `target/bundle/Atelier.app` from an earlier run.
# Stop the server with Ctrl-C.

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

[[ "$(uname)" == "Darwin" ]] || fail "this script only runs on macOS for now."

build=true
port=8765
for argument in "$@"; do
    case "${argument}" in
        --no-build) build=false ;;
        -*) fail "unknown option ${argument}" ;;
        *) port="${argument}" ;;
    esac
done

# The first `version = "…"` line of Cargo.toml is the app's version; the
# pretend update is the next patch.
version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)"
base="${version%%-*}"
IFS=. read -r major minor patch <<< "${base}"
update_version="${major}.${minor}.$((patch + 1))"
platform="macos-$(uname -m | sed 's/arm64/aarch64/')"

test_key="tests/fixtures/updates/test-key"
sign() { scripts/test-minisign.py sign "${test_key}" "$1" "$2"; }

if [[ "${build}" == true ]]; then
    step "Building Atelier ${version} (not official: updates need --update-feed)"
    scripts/bundle-macos.sh
fi
built="target/bundle/Atelier.app"
[[ -d "${built}" ]] || fail "${built} not found (run without --no-build)."

folder="target/update-test"
step "Making the test folder ${folder}"
rm -rf "${folder}"
mkdir -p "${folder}/Applications" "${folder}/feeds" "${folder}/downloads/v${update_version}"
ditto "${built}" "${folder}/Applications/Atelier.app"

step "Making the pretend update ${update_version}"
pretend="${folder}/pretend/Atelier.app"
mkdir -p "${folder}/pretend"
ditto "${built}" "${pretend}"
/usr/libexec/PlistBuddy -c "Set :CFBundleShortVersionString ${update_version}" "${pretend}/Contents/Info.plist"
/usr/libexec/PlistBuddy -c "Set :CFBundleVersion ${update_version}" "${pretend}/Contents/Info.plist"
codesign --force --deep --sign - "${pretend}"
archive_name="Atelier-${update_version}-${platform}.zip"
archive="${folder}/downloads/v${update_version}/${archive_name}"
ditto -c -k --keepParent "${pretend}" "${archive}"
rm -rf "${folder}/pretend"
sign "${archive}" "atelier ${update_version} ${platform}"

step "Writing and signing the feed"
size="$(stat -f %z "${archive}")"
python3 -I - "${folder}/feeds/stable.json" "${update_version}" "${platform}" \
    "/downloads/v${update_version}/${archive_name}" "${size}" "${archive}.minisig" << 'PYTHON'
import json, sys
feed_path, version, platform, path, size, signature_path = sys.argv[1:]
feed = {
    "version": version,
    "date": "2026-12-03",
    "notes": "https://github.com/Atelier-BrainHelper/atelier-desktop/releases",
    # The same workspace format as the running app: nothing to make ready.
    "format": int(open("../atelier-core/src/storage/sqlite.rs").read().split("pub const SCHEMA_VERSION: u32 = ")[1].split(";")[0]),
    "downloads": {
        platform: {"path": path, "size": int(size), "signature": open(signature_path).read()},
    },
}
open(feed_path, "w").write(json.dumps(feed, indent=2) + "\n")
PYTHON
sign "${folder}/feeds/stable.json" "atelier feed stable"

step "Serving on http://127.0.0.1:${port} (Ctrl-C to stop)"
cat << HELP
In another terminal, start the test copy:

  ${folder}/Applications/Atelier.app/Contents/MacOS/atelier --update-feed http://127.0.0.1:${port}/feeds/

Then Settings › Updates › "Check now" (or wait 30 seconds), and
"Restart to update". The data is in "Atelier Dev", like every build that
isn't official.
HELP
python3 -I -m http.server --bind 127.0.0.1 --directory "${folder}" "${port}"
