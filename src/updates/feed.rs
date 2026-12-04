//! The update feed: a small signed JSON file, one per channel, that says
//! which version is the newest and where to download it (ADR 0038).
//!
//! ```json
//! {
//!   "version": "0.2.0",
//!   "date": "2026-12-14",
//!   "notes": "https://github.com/…/releases/tag/v0.2.0",
//!   "format": 11,
//!   "downloads": {
//!     "macos-aarch64": {
//!       "path": "/Atelier-BrainHelper/atelier-desktop/releases/download/v0.2.0/Atelier-0.2.0-macos-aarch64.zip",
//!       "size": 31457280,
//!       "signature": "untrusted comment: …\n…\ntrusted comment: atelier 0.2.0 macos-aarch64\n…\n"
//!     }
//!   }
//! }
//! ```
//!
//! The feed is published by the release workflow next to its minisign
//! signature (`stable.json.minisig`), signed as "atelier feed stable" or
//! "atelier feed candidates". Each download carries its own signature,
//! signed as "atelier <version> <system>-<processor>". A download's
//! address is a path on the feed's own server: a feed can't send the app
//! to download from anywhere else.

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::fmt;

use serde::Deserialize;

use super::signature::{SignatureError, TrustedKeys};
use crate::last_version::compare_versions;

/// Where the official feeds are published: the assets of a GitHub Release
/// named `update-feeds`, rewritten by the release workflow at each
/// release. Every installed app reads this address: it never changes.
pub const OFFICIAL_FEEDS_ADDRESS: &str =
    "https://github.com/Atelier-BrainHelper/atelier-desktop/releases/download/update-feeds/";

/// The most bytes a feed may have: it is a few kilobytes.
pub const FEED_SIZE_LIMIT: u64 = 64 * 1024;

/// The most bytes an update may have.
pub const DOWNLOAD_SIZE_LIMIT: u64 = 1024 * 1024 * 1024;

/// Which releases the app follows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Channel {
    /// The releases (`vX.Y.Z` tags). The default.
    #[default]
    Stable,
    /// The release candidates (`vX.Y.Z-rc.N`), then the release they lead
    /// to: for Alexandre and the testers.
    ReleaseCandidates,
}

impl Channel {
    /// The feed's file name, in the feeds' folder.
    pub fn feed_file_name(self) -> &'static str {
        match self {
            Self::Stable => "stable.json",
            Self::ReleaseCandidates => "candidates.json",
        }
    }

    /// What the feed's signature must say it signs.
    pub fn signed_as(self) -> &'static str {
        match self {
            Self::Stable => "atelier feed stable",
            Self::ReleaseCandidates => "atelier feed candidates",
        }
    }

    /// The name kept in the preferences file.
    pub fn preference_name(self) -> &'static str {
        match self {
            Self::Stable => "stable",
            Self::ReleaseCandidates => "candidates",
        }
    }

    /// The channel kept as `name` in the preferences file.
    pub fn from_preference_name(name: &str) -> Option<Self> {
        match name {
            "stable" => Some(Self::Stable),
            "candidates" => Some(Self::ReleaseCandidates),
            _ => None,
        }
    }

    /// The name shown in Settings.
    pub fn label(self) -> &'static str {
        match self {
            Self::Stable => "Stable",
            Self::ReleaseCandidates => "Release candidates",
        }
    }
}

/// The feed, as published.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Feed {
    /// The newest version of the channel.
    pub version: String,
    /// The day it was released (`2026-12-14`).
    pub date: String,
    /// Where its release notes are read.
    pub notes: String,
    /// The workspace format of this version (the core's
    /// `SCHEMA_VERSION`). Newer than the running app's, its first launch
    /// makes the workspace ready for it (ADR 0037), and older versions
    /// can't write to it any more.
    pub format: u32,
    /// The downloads, by system and processor (`macos-aarch64`).
    pub downloads: BTreeMap<String, FeedDownload>,
}

/// One download of the feed.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct FeedDownload {
    /// Its path on the feed's server (starts with one `/`).
    pub path: String,
    /// Its size in bytes.
    pub size: u64,
    /// Its minisign signature, whole.
    pub signature: String,
}

/// A newer version this computer can install.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AvailableUpdate {
    /// Its version (`0.2.0`).
    pub version: String,
    /// Where its release notes are read.
    pub notes: String,
    /// Whether its first launch makes the workspace ready for it (see
    /// [`Feed::format`]): said before installing.
    pub readies_workspace: bool,
    /// The full address of the download.
    pub address: String,
    /// The download's size in bytes.
    pub size: u64,
    /// The download's minisign signature.
    pub signature: String,
    /// What the download's signature must say it signs.
    pub signed_as: String,
}

/// Why a feed was refused.
#[derive(Debug)]
pub enum FeedError {
    /// Its signature was refused.
    Signature(SignatureError),
    /// It isn't a feed (not JSON, or fields missing).
    Unreadable(String),
    /// It has no download for this system and processor.
    NoDownloadForThisComputer(String),
    /// A download's path isn't a path on the feed's server, or is too big.
    BadDownload(String),
}

impl fmt::Display for FeedError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Signature(error) => write!(formatter, "the update list was refused: {error}"),
            Self::Unreadable(reason) => {
                write!(formatter, "the update list can't be read ({reason})")
            }
            Self::NoDownloadForThisComputer(platform) => {
                write!(
                    formatter,
                    "there is no update for this computer ({platform})"
                )
            }
            Self::BadDownload(reason) => write!(formatter, "the update can't be used ({reason})"),
        }
    }
}

impl std::error::Error for FeedError {}

/// This computer's system and processor, as the feed names them
/// (`macos-aarch64`, `linux-x86_64`).
pub fn this_platform() -> String {
    let system = if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else {
        "linux"
    };
    format!("{system}-{}", std::env::consts::ARCH)
}

/// Checks the feed's signature, then reads it.
pub fn read_feed(
    bytes: &[u8],
    signature_text: &str,
    channel: Channel,
    keys: &TrustedKeys,
) -> Result<Feed, FeedError> {
    keys.verify_bytes(bytes, signature_text, channel.signed_as())
        .map_err(FeedError::Signature)?;
    serde_json::from_slice(bytes).map_err(|error| FeedError::Unreadable(error.to_string()))
}

/// The update `feed` offers to this computer, if it is newer than
/// `running_version` (whose workspace format is `running_format`).
///
/// **Never backwards**: a feed offering the running version or an older
/// one gives `None`, even signed, so an old feed served again can't take
/// the app back to a version with a known bug. A version that can't be
/// read is ignored the same way.
pub fn available_update(
    feed: &Feed,
    feed_address: &str,
    running_version: &str,
    running_format: u32,
    platform: &str,
) -> Result<Option<AvailableUpdate>, FeedError> {
    if compare_versions(running_version, &feed.version) != Some(Ordering::Less) {
        return Ok(None);
    }
    let download = feed
        .downloads
        .get(platform)
        .ok_or_else(|| FeedError::NoDownloadForThisComputer(platform.to_string()))?;
    if download.size > DOWNLOAD_SIZE_LIMIT {
        return Err(FeedError::BadDownload(format!(
            "{} bytes is too big",
            download.size
        )));
    }
    let address = address_on_same_server(feed_address, &download.path)?;
    Ok(Some(AvailableUpdate {
        version: feed.version.clone(),
        notes: feed.notes.clone(),
        readies_workspace: feed.format > running_format,
        address,
        size: download.size,
        signature: download.signature.clone(),
        signed_as: download_signed_as(&feed.version, platform),
    }))
}

/// What a download's signature must say it signs.
pub fn download_signed_as(version: &str, platform: &str) -> String {
    format!("atelier {version} {platform}")
}

/// The full address of `path` on the server of `feed_address`. Refuses
/// anything but a plain path (`//other.host/…` would name another server).
fn address_on_same_server(feed_address: &str, path: &str) -> Result<String, FeedError> {
    let plain_path = path.starts_with('/')
        && !path.starts_with("//")
        && !path.contains('\\')
        && !path.chars().any(char::is_whitespace);
    if !plain_path {
        return Err(FeedError::BadDownload(format!("{path} isn't a path")));
    }
    let after_scheme = feed_address
        .find("://")
        .map(|index| index + 3)
        .ok_or_else(|| FeedError::BadDownload(format!("{feed_address} has no server")))?;
    let server_end = feed_address[after_scheme..]
        .find('/')
        .map_or(feed_address.len(), |index| after_scheme + index);
    Ok(format!("{}{path}", &feed_address[..server_end]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn fixture(name: &str) -> Vec<u8> {
        std::fs::read(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/updates")
                .join(name),
        )
        .unwrap()
    }

    fn fixture_text(name: &str) -> String {
        String::from_utf8(fixture(name)).unwrap()
    }

    fn stable_feed() -> Feed {
        read_feed(
            &fixture("stable.json"),
            &fixture_text("stable.json.minisig"),
            Channel::Stable,
            &TrustedKeys::test(),
        )
        .unwrap()
    }

    const FEED_ADDRESS: &str = "https://example.org/releases/download/update-feeds/stable.json";

    #[test]
    fn a_signed_feed_is_read() {
        let feed = stable_feed();
        assert_eq!(feed.version, "0.2.0");
        assert_eq!(feed.format, 11);
        assert!(feed.downloads.contains_key("macos-aarch64"));
    }

    #[test]
    fn the_candidates_feed_is_refused_as_the_stable_one() {
        let error = read_feed(
            &fixture("candidates.json"),
            &fixture_text("candidates.json.minisig"),
            Channel::Stable,
            &TrustedKeys::test(),
        )
        .unwrap_err();
        assert!(
            matches!(
                error,
                FeedError::Signature(SignatureError::UnexpectedComment { .. })
            ),
            "{error:?}"
        );
        read_feed(
            &fixture("candidates.json"),
            &fixture_text("candidates.json.minisig"),
            Channel::ReleaseCandidates,
            &TrustedKeys::test(),
        )
        .unwrap();
    }

    #[test]
    fn a_changed_feed_is_refused() {
        let changed = fixture_text("stable.json").replace("0.2.0", "0.2.1");
        let error = read_feed(
            changed.as_bytes(),
            &fixture_text("stable.json.minisig"),
            Channel::Stable,
            &TrustedKeys::test(),
        )
        .unwrap_err();
        assert!(
            matches!(error, FeedError::Signature(SignatureError::Invalid)),
            "{error:?}"
        );
    }

    #[test]
    fn a_newer_version_is_offered_with_its_download() {
        let update = available_update(&stable_feed(), FEED_ADDRESS, "0.1.0", 10, "macos-aarch64")
            .unwrap()
            .unwrap();
        assert_eq!(update.version, "0.2.0");
        assert!(update.readies_workspace, "format 11 after 10");
        assert_eq!(
            update.address,
            "https://example.org/downloads/v0.2.0/update.bin"
        );
        assert_eq!(update.signed_as, "atelier 0.2.0 macos-aarch64");
    }

    #[test]
    fn an_update_of_the_same_format_leaves_the_workspace_as_it_is() {
        let update = available_update(&stable_feed(), FEED_ADDRESS, "0.1.0", 11, "macos-aarch64")
            .unwrap()
            .unwrap();
        assert!(!update.readies_workspace);
    }

    #[test]
    fn a_release_candidate_is_updated_to_its_release() {
        let update = available_update(
            &stable_feed(),
            FEED_ADDRESS,
            "0.2.0-rc.3",
            11,
            "macos-aarch64",
        )
        .unwrap();
        assert!(update.is_some());
    }

    #[test]
    fn the_same_or_an_older_version_is_never_offered() {
        for running in ["0.2.0", "0.2.1", "1.0.0"] {
            let update =
                available_update(&stable_feed(), FEED_ADDRESS, running, 11, "macos-aarch64")
                    .unwrap();
            assert_eq!(update, None, "running {running}");
        }
    }

    #[test]
    fn an_unreadable_version_is_never_offered() {
        let mut feed = stable_feed();
        feed.version = "latest".into();
        assert_eq!(
            available_update(&feed, FEED_ADDRESS, "0.1.0", 11, "macos-aarch64").unwrap(),
            None
        );
    }

    #[test]
    fn a_computer_without_a_download_is_told_so() {
        let error = available_update(&stable_feed(), FEED_ADDRESS, "0.1.0", 11, "windows-x86_64")
            .unwrap_err();
        assert!(
            matches!(error, FeedError::NoDownloadForThisComputer(_)),
            "{error:?}"
        );
    }

    #[test]
    fn a_download_on_another_server_is_refused() {
        for path in [
            "//evil.example/update.zip",
            "https://evil.example/update.zip",
            "update.zip",
            "/a\\b",
            "/a b",
        ] {
            let mut feed = stable_feed();
            feed.downloads.get_mut("macos-aarch64").unwrap().path = path.into();
            let error =
                available_update(&feed, FEED_ADDRESS, "0.1.0", 11, "macos-aarch64").unwrap_err();
            assert!(
                matches!(error, FeedError::BadDownload(_)),
                "{path}: {error:?}"
            );
        }
    }

    #[test]
    fn a_download_too_big_is_refused() {
        let mut feed = stable_feed();
        feed.downloads.get_mut("macos-aarch64").unwrap().size = DOWNLOAD_SIZE_LIMIT + 1;
        let error =
            available_update(&feed, FEED_ADDRESS, "0.1.0", 11, "macos-aarch64").unwrap_err();
        assert!(matches!(error, FeedError::BadDownload(_)), "{error:?}");
    }

    #[test]
    fn the_platform_names_the_system_and_the_processor() {
        let platform = this_platform();
        assert!(
            ["macos-", "linux-", "windows-"]
                .iter()
                .any(|system| platform.starts_with(system)),
            "{platform}"
        );
        assert!(platform.ends_with(std::env::consts::ARCH));
    }

    #[test]
    fn channels_keep_their_preference_names() {
        for channel in [Channel::Stable, Channel::ReleaseCandidates] {
            assert_eq!(
                Channel::from_preference_name(channel.preference_name()),
                Some(channel)
            );
        }
        assert_eq!(Channel::from_preference_name("nightly"), None);
    }
}
