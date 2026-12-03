//! The updater's work, without any interface: finding a newer version in
//! the feed, then downloading, checking and preparing it. Every function
//! here blocks: the [`Updater`](super::Updater) runs them on a background
//! thread.

use std::fmt;
use std::fs;
use std::path::Path;
use std::sync::atomic::AtomicBool;

use super::feed::{self, AvailableUpdate, Channel, FEED_SIZE_LIMIT, FeedError};
use super::install::{InstallError, InstallTarget, StagedUpdate};
use super::signature::{SignatureError, TrustedKeys};
use crate::network::{NetworkClient, NetworkError};

/// The most bytes a feed's signature may have.
const SIGNATURE_SIZE_LIMIT: u64 = 4 * 1024;

/// Where the feeds are read, and which keys sign them.
#[derive(Clone, Debug)]
pub struct FeedSource {
    /// The folder holding the feeds, ending with `/`.
    pub feeds_address: String,
    /// The keys whose signatures are accepted.
    pub keys: TrustedKeys,
    /// The client that fetches them.
    pub client: NetworkClient,
}

impl FeedSource {
    /// The official feeds, signed by the official keys, over HTTPS.
    pub fn official() -> Self {
        Self {
            feeds_address: feed::OFFICIAL_FEEDS_ADDRESS.to_string(),
            keys: TrustedKeys::official(),
            client: NetworkClient::new(),
        }
    }

    /// Feeds served on this computer for trying the updater, signed by the
    /// test key (`--update-feed`, builds that aren't official only).
    pub fn local_test(feeds_address: &str) -> Self {
        let mut feeds_address = feeds_address.to_string();
        if !feeds_address.ends_with('/') {
            feeds_address.push('/');
        }
        Self {
            feeds_address,
            keys: TrustedKeys::test(),
            client: NetworkClient::allowing_plain_http(),
        }
    }

    fn feed_address(&self, channel: Channel) -> String {
        format!("{}{}", self.feeds_address, channel.feed_file_name())
    }
}

/// Why checking for, or getting, an update failed.
#[derive(Debug)]
pub enum UpdateError {
    /// Fetching failed.
    Network(NetworkError),
    /// The feed was refused.
    Feed(FeedError),
    /// The download's signature was refused.
    Signature(SignatureError),
    /// The update couldn't be prepared.
    Install(InstallError),
    /// The downloads' folder couldn't be used.
    Files(std::io::Error),
}

impl fmt::Display for UpdateError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Network(error) => error.fmt(formatter),
            Self::Feed(error) => error.fmt(formatter),
            Self::Signature(error) => write!(formatter, "the download was refused: {error}"),
            Self::Install(error) => error.fmt(formatter),
            Self::Files(error) => write!(formatter, "the download can't be kept ({error})"),
        }
    }
}

impl std::error::Error for UpdateError {}

/// Reads the feed of `channel` and says which newer version this computer
/// can install, if any. `running_format` is the running app's workspace
/// format.
pub fn find_update(
    source: &FeedSource,
    channel: Channel,
    running_version: &str,
    running_format: u32,
    platform: &str,
) -> Result<Option<AvailableUpdate>, UpdateError> {
    let feed_address = source.feed_address(channel);
    let feed_bytes = source
        .client
        .get_bytes(&feed_address, FEED_SIZE_LIMIT)
        .map_err(UpdateError::Network)?;
    let signature_bytes = source
        .client
        .get_bytes(&format!("{feed_address}.minisig"), SIGNATURE_SIZE_LIMIT)
        .map_err(UpdateError::Network)?;
    let signature_text = String::from_utf8_lossy(&signature_bytes);
    let feed = feed::read_feed(&feed_bytes, &signature_text, channel, &source.keys)
        .map_err(UpdateError::Feed)?;
    feed::available_update(
        &feed,
        &feed_address,
        running_version,
        running_format,
        platform,
    )
    .map_err(UpdateError::Feed)
}

/// Downloads `update` into `downloads_folder`, checks its signature, and
/// prepares it next to the installed app. The download is removed
/// afterwards, whatever happens.
pub fn download_and_prepare(
    source: &FeedSource,
    update: &AvailableUpdate,
    target: &InstallTarget,
    downloads_folder: &Path,
    progress: impl FnMut(u64),
    cancelled: &AtomicBool,
) -> Result<StagedUpdate, UpdateError> {
    fs::create_dir_all(downloads_folder).map_err(UpdateError::Files)?;
    let download = downloads_folder.join(format!("Atelier-{}.download", update.version));
    let result = (|| {
        source
            .client
            .download_to_file(&update.address, update.size, &download, progress, cancelled)
            .map_err(UpdateError::Network)?;
        source
            .keys
            .verify_file(&download, &update.signature, &update.signed_as)
            .map_err(UpdateError::Signature)?;
        target
            .prepare(&download, &update.version)
            .map_err(UpdateError::Install)
    })();
    let _ = fs::remove_file(&download);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::network::test_server::{TestResponse, TestServer};
    use std::path::PathBuf;

    fn fixture(name: &str) -> Vec<u8> {
        fs::read(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/updates")
                .join(name),
        )
        .unwrap()
    }

    /// The fixtures' feed and download, served like the real ones.
    fn serve(download: Vec<u8>) -> TestServer {
        TestServer::start(vec![
            (
                "/feeds/stable.json",
                TestResponse::ok(fixture("stable.json")),
            ),
            (
                "/feeds/stable.json.minisig",
                TestResponse::ok(fixture("stable.json.minisig")),
            ),
            ("/downloads/v0.2.0/update.bin", TestResponse::ok(download)),
        ])
    }

    /// The fixtures' download is signed for this platform.
    const PLATFORM: &str = "macos-aarch64";

    #[test]
    fn a_newer_version_is_found_downloaded_and_prepared() {
        let server = serve(fixture("update.bin"));
        let source = FeedSource::local_test(&server.address("/feeds"));
        let update = find_update(&source, Channel::Stable, "0.1.0", 11, PLATFORM)
            .unwrap()
            .unwrap();
        assert_eq!(update.version, "0.2.0");

        let folder = tempfile::tempdir().unwrap();
        let installed = folder.path().join("Atelier.AppImage");
        fs::write(&installed, b"old").unwrap();
        let downloads = folder.path().join("data/updates");
        let staged = download_and_prepare(
            &source,
            &update,
            &InstallTarget::AppImage(installed.clone()),
            &downloads,
            |_| {},
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(staged.version, "0.2.0");
        assert_eq!(
            fs::read_dir(&downloads).unwrap().count(),
            0,
            "download removed"
        );

        staged.install().unwrap();
        assert_eq!(fs::read(&installed).unwrap(), fixture("update.bin"));
    }

    #[test]
    fn nothing_is_found_when_the_app_is_up_to_date() {
        let server = serve(fixture("update.bin"));
        let source = FeedSource::local_test(&server.address("/feeds/"));
        assert_eq!(
            find_update(&source, Channel::Stable, "0.2.0", 11, PLATFORM).unwrap(),
            None
        );
    }

    #[test]
    fn a_changed_download_is_refused_and_the_app_kept() {
        let mut changed = fixture("update.bin");
        changed[0] ^= 1;
        let server = serve(changed);
        let source = FeedSource::local_test(&server.address("/feeds"));
        let update = find_update(&source, Channel::Stable, "0.1.0", 11, PLATFORM)
            .unwrap()
            .unwrap();

        let folder = tempfile::tempdir().unwrap();
        let installed = folder.path().join("Atelier.AppImage");
        fs::write(&installed, b"old").unwrap();
        let downloads = folder.path().join("updates");
        let error = download_and_prepare(
            &source,
            &update,
            &InstallTarget::AppImage(installed.clone()),
            &downloads,
            |_| {},
            &AtomicBool::new(false),
        )
        .unwrap_err();
        assert!(
            matches!(error, UpdateError::Signature(SignatureError::Invalid)),
            "{error:?}"
        );
        assert_eq!(fs::read(&installed).unwrap(), b"old");
        assert_eq!(fs::read_dir(&downloads).unwrap().count(), 0);
        assert_eq!(
            fs::read_dir(folder.path()).unwrap().count(),
            2,
            "only the app and the downloads' folder"
        );
    }

    #[test]
    fn a_feed_without_its_signature_is_refused() {
        let server = TestServer::start(vec![(
            "/feeds/stable.json",
            TestResponse::ok(fixture("stable.json")),
        )]);
        let source = FeedSource::local_test(&server.address("/feeds"));
        let error = find_update(&source, Channel::Stable, "0.1.0", 11, PLATFORM).unwrap_err();
        assert!(
            matches!(error, UpdateError::Network(NetworkError::Status(404))),
            "{error:?}"
        );
    }

    #[test]
    fn the_official_source_reads_the_official_feeds_over_https() {
        let source = FeedSource::official();
        assert!(source.feeds_address.starts_with("https://"));
        assert!(source.feeds_address.ends_with('/'));
        assert_eq!(
            source.feed_address(Channel::ReleaseCandidates),
            format!("{}candidates.json", feed::OFFICIAL_FEEDS_ADDRESS)
        );
    }
}
