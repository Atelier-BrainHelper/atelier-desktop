//! The app's only HTTP client (ADR 0038 in the docs repository).
//!
//! Everything Atelier fetches from the network goes through
//! [`NetworkClient`]: the update feed and the updates themselves today,
//! images from web addresses and link previews later. One place holds the
//! timeouts, the proxy (read from `HTTPS_PROXY`/`ALL_PROXY`, like most
//! tools), the certificates and the user agent (`Atelier/0.2.0`).
//!
//! Views never call it: they ask the module that needs the network (the
//! updater), which calls it on a background thread. Every call blocks the
//! thread it runs on.

#[cfg(test)]
pub(crate) mod test_server;

use std::fmt;
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// How long connecting to a server may take.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// How long a server may take to start answering once asked.
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(30);
/// How long a whole body may take to arrive: generous, for a big update on
/// a slow connection.
const BODY_TIMEOUT: Duration = Duration::from_secs(30 * 60);
/// How many bytes are read at once while downloading to a file.
const DOWNLOAD_CHUNK_SIZE: usize = 64 * 1024;

/// What went wrong while fetching something.
#[derive(Debug)]
pub enum NetworkError {
    /// The server couldn't be reached: no connection, an unknown name, a
    /// refused connection or a timeout.
    Unreachable(String),
    /// The server answered with an error status (404, 500…).
    Status(u16),
    /// The answer was bigger than allowed.
    TooBig {
        /// The most bytes that were allowed.
        limit: u64,
    },
    /// A download stopped short of, or went past, the size it should have.
    WrongSize {
        /// The size that was announced.
        expected: u64,
        /// The bytes that arrived.
        received: u64,
    },
    /// The address isn't one the client may fetch (not HTTPS, or invalid).
    BadAddress(String),
    /// The download was stopped on purpose.
    Cancelled,
    /// The downloaded file couldn't be written.
    File(io::Error),
    /// Anything else the HTTP library reported.
    Other(String),
}

impl fmt::Display for NetworkError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreachable(reason) => {
                write!(formatter, "the server can't be reached ({reason})")
            }
            Self::Status(status) => write!(formatter, "the server answered with error {status}"),
            Self::TooBig { limit } => write!(formatter, "the answer is bigger than {limit} bytes"),
            Self::WrongSize { expected, received } => write!(
                formatter,
                "the download has {received} bytes instead of {expected}"
            ),
            Self::BadAddress(address) => write!(formatter, "the address {address} can't be used"),
            Self::Cancelled => write!(formatter, "the download was stopped"),
            Self::File(error) => write!(formatter, "the download can't be saved ({error})"),
            Self::Other(reason) => write!(formatter, "{reason}"),
        }
    }
}

impl std::error::Error for NetworkError {}

impl From<ureq::Error> for NetworkError {
    fn from(error: ureq::Error) -> Self {
        match error {
            ureq::Error::StatusCode(status) => Self::Status(status),
            ureq::Error::BodyExceedsLimit(limit) => Self::TooBig { limit },
            ureq::Error::BadUri(address) => Self::BadAddress(address),
            ureq::Error::RequireHttpsOnly(address) => Self::BadAddress(address),
            ureq::Error::Timeout(_) => Self::Unreachable("it took too long".into()),
            ureq::Error::HostNotFound => Self::Unreachable("unknown server name".into()),
            ureq::Error::ConnectionFailed => Self::Unreachable("connection failed".into()),
            ureq::Error::Io(error) => Self::Unreachable(error.to_string()),
            other => Self::Other(other.to_string()),
        }
    }
}

/// The app's HTTP client. Cheap to clone: clones share their connections.
#[derive(Clone, Debug)]
pub struct NetworkClient {
    agent: ureq::Agent,
}

impl NetworkClient {
    /// The client of the app: HTTPS only.
    pub fn new() -> Self {
        Self::with_https_only(true)
    }

    /// A client that also fetches plain `http://` addresses: only for the
    /// tests' local server and the `--update-feed` option of development
    /// builds.
    pub fn allowing_plain_http() -> Self {
        Self::with_https_only(false)
    }

    fn with_https_only(https_only: bool) -> Self {
        let config = ureq::Agent::config_builder()
            .https_only(https_only)
            .user_agent(user_agent())
            .timeout_connect(Some(CONNECT_TIMEOUT))
            .timeout_recv_response(Some(RESPONSE_TIMEOUT))
            .timeout_recv_body(Some(BODY_TIMEOUT))
            .build();
        Self {
            agent: config.into(),
        }
    }

    /// Fetches `address` whole, refusing an answer over `limit` bytes (the
    /// update feed is a few kilobytes: a huge answer is never right).
    pub fn get_bytes(&self, address: &str, limit: u64) -> Result<Vec<u8>, NetworkError> {
        let mut response = self.agent.get(address).call()?;
        let bytes = response
            .body_mut()
            .with_config()
            .limit(limit)
            .read_to_vec()?;
        Ok(bytes)
    }

    /// Downloads `address` into the file `destination` (created or
    /// replaced), checking that exactly `expected_size` bytes arrive.
    ///
    /// `progress` is called with the bytes received so far after each
    /// chunk. Setting `cancelled` stops the download at the next chunk.
    /// On any failure the file is removed, so a half-written download is
    /// never left behind.
    pub fn download_to_file(
        &self,
        address: &str,
        expected_size: u64,
        destination: &Path,
        mut progress: impl FnMut(u64),
        cancelled: &AtomicBool,
    ) -> Result<(), NetworkError> {
        let result = self.download_into(
            address,
            expected_size,
            destination,
            &mut progress,
            cancelled,
        );
        if result.is_err() {
            let _ = std::fs::remove_file(destination);
        }
        result
    }

    fn download_into(
        &self,
        address: &str,
        expected_size: u64,
        destination: &Path,
        progress: &mut dyn FnMut(u64),
        cancelled: &AtomicBool,
    ) -> Result<(), NetworkError> {
        let mut response = self.agent.get(address).call()?;
        if let Some(announced) = response.body().content_length()
            && announced != expected_size
        {
            return Err(NetworkError::WrongSize {
                expected: expected_size,
                received: announced,
            });
        }
        let mut reader = response.body_mut().as_reader();
        let mut file = File::create(destination).map_err(NetworkError::File)?;
        let mut chunk = vec![0; DOWNLOAD_CHUNK_SIZE];
        let mut received: u64 = 0;
        loop {
            if cancelled.load(Ordering::Relaxed) {
                return Err(NetworkError::Cancelled);
            }
            let read = reader
                .read(&mut chunk)
                .map_err(|error| NetworkError::Unreachable(error.to_string()))?;
            if read == 0 {
                break;
            }
            received += read as u64;
            if received > expected_size {
                return Err(NetworkError::WrongSize {
                    expected: expected_size,
                    received,
                });
            }
            file.write_all(&chunk[..read]).map_err(NetworkError::File)?;
            progress(received);
        }
        if received != expected_size {
            return Err(NetworkError::WrongSize {
                expected: expected_size,
                received,
            });
        }
        // On disk before anyone checks it: a crash right after must not
        // leave a file that only looks complete.
        file.sync_all().map_err(NetworkError::File)?;
        Ok(())
    }
}

impl Default for NetworkClient {
    fn default() -> Self {
        Self::new()
    }
}

/// The user agent sent with every request: the app and its version,
/// nothing that identifies the user or the device.
pub fn user_agent() -> String {
    format!("Atelier/{}", crate::build_kind::APP_VERSION)
}

#[cfg(test)]
mod tests {
    use super::test_server::{TestResponse, TestServer};
    use super::*;

    #[test]
    fn the_user_agent_names_only_the_app_and_its_version() {
        assert_eq!(
            user_agent(),
            format!("Atelier/{}", crate::build_kind::APP_VERSION)
        );
    }

    #[test]
    fn get_bytes_returns_the_body() {
        let server = TestServer::start(vec![("/feed.json", TestResponse::ok(b"{}".to_vec()))]);
        let client = NetworkClient::allowing_plain_http();
        let bytes = client
            .get_bytes(&server.address("/feed.json"), 1024)
            .unwrap();
        assert_eq!(bytes, b"{}");
    }

    #[test]
    fn the_user_agent_is_sent() {
        let server = TestServer::start(vec![("/feed.json", TestResponse::ok(b"{}".to_vec()))]);
        NetworkClient::allowing_plain_http()
            .get_bytes(&server.address("/feed.json"), 1024)
            .unwrap();
        let request = server.requests().pop().unwrap();
        assert!(
            request
                .to_ascii_lowercase()
                .contains(&format!("user-agent: {}", user_agent()).to_ascii_lowercase()),
            "{request}"
        );
    }

    #[test]
    fn a_missing_file_is_a_status_error() {
        let server = TestServer::start(vec![]);
        let error = NetworkClient::allowing_plain_http()
            .get_bytes(&server.address("/nothing"), 1024)
            .unwrap_err();
        assert!(matches!(error, NetworkError::Status(404)), "{error:?}");
    }

    #[test]
    fn an_answer_over_the_limit_is_refused() {
        let server = TestServer::start(vec![("/big", TestResponse::ok(vec![b'a'; 2000]))]);
        let error = NetworkClient::allowing_plain_http()
            .get_bytes(&server.address("/big"), 1000)
            .unwrap_err();
        assert!(matches!(error, NetworkError::TooBig { .. }), "{error:?}");
    }

    #[test]
    fn the_app_client_refuses_plain_http() {
        let server = TestServer::start(vec![("/feed.json", TestResponse::ok(b"{}".to_vec()))]);
        let error = NetworkClient::new()
            .get_bytes(&server.address("/feed.json"), 1024)
            .unwrap_err();
        assert!(matches!(error, NetworkError::BadAddress(_)), "{error:?}");
    }

    #[test]
    fn a_closed_port_is_unreachable() {
        let address = TestServer::closed_address();
        let error = NetworkClient::allowing_plain_http()
            .get_bytes(&address, 1024)
            .unwrap_err();
        assert!(matches!(error, NetworkError::Unreachable(_)), "{error:?}");
    }

    #[test]
    fn a_download_is_written_whole_with_its_progress() {
        let body: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
        let server = TestServer::start(vec![("/update.zip", TestResponse::ok(body.clone()))]);
        let folder = tempfile::tempdir().unwrap();
        let destination = folder.path().join("update.zip");
        let mut reported = Vec::new();
        NetworkClient::allowing_plain_http()
            .download_to_file(
                &server.address("/update.zip"),
                body.len() as u64,
                &destination,
                |received| reported.push(received),
                &AtomicBool::new(false),
            )
            .unwrap();
        assert_eq!(std::fs::read(&destination).unwrap(), body);
        assert_eq!(reported.last().copied(), Some(body.len() as u64));
        assert!(reported.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn a_download_of_another_size_is_refused_and_removed() {
        let server = TestServer::start(vec![("/update.zip", TestResponse::ok(vec![1; 100]))]);
        let folder = tempfile::tempdir().unwrap();
        let destination = folder.path().join("update.zip");
        let error = NetworkClient::allowing_plain_http()
            .download_to_file(
                &server.address("/update.zip"),
                99,
                &destination,
                |_| {},
                &AtomicBool::new(false),
            )
            .unwrap_err();
        assert!(matches!(error, NetworkError::WrongSize { .. }), "{error:?}");
        assert!(!destination.exists());
    }

    #[test]
    fn a_download_cut_short_is_refused_and_removed() {
        let server = TestServer::start(vec![(
            "/update.zip",
            TestResponse::cut_short(vec![1; 1000], 400),
        )]);
        let folder = tempfile::tempdir().unwrap();
        let destination = folder.path().join("update.zip");
        let error = NetworkClient::allowing_plain_http()
            .download_to_file(
                &server.address("/update.zip"),
                1000,
                &destination,
                |_| {},
                &AtomicBool::new(false),
            )
            .unwrap_err();
        assert!(
            matches!(
                error,
                NetworkError::WrongSize { .. } | NetworkError::Unreachable(_)
            ),
            "{error:?}"
        );
        assert!(!destination.exists());
    }

    #[test]
    fn a_cancelled_download_stops_and_is_removed() {
        let server = TestServer::start(vec![("/update.zip", TestResponse::ok(vec![1; 1000]))]);
        let folder = tempfile::tempdir().unwrap();
        let destination = folder.path().join("update.zip");
        let error = NetworkClient::allowing_plain_http()
            .download_to_file(
                &server.address("/update.zip"),
                1000,
                &destination,
                |_| {},
                &AtomicBool::new(true),
            )
            .unwrap_err();
        assert!(matches!(error, NetworkError::Cancelled), "{error:?}");
        assert!(!destination.exists());
    }
}
