//! Checking the minisign signatures of the update feed and of the
//! downloads, against the public keys built into the app.
//!
//! A signature covers the file **and** its trusted comment, which says
//! what the file is ("atelier feed stable", "atelier 0.2.0
//! macos-aarch64"). Checking the comment too means a correctly signed file
//! can't be passed off as another one: the candidates' feed of older
//! versions as the stable one, or an older update as the newest.

use std::fmt;
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use minisign_verify::{PublicKey, Signature};

/// The official public keys, in minisign's format (the second line of a
/// `.pub` file): the current one, then the spare kept offline, so the key
/// can be changed without stranding the apps already installed (ADR 0038).
/// Made by Alexandre on 2026-12-03 with `minisign -G`: the current key
/// signs in the release workflow (`MINISIGN_SECRET_KEY`), the spare is
/// kept offline with its password.
const OFFICIAL_PUBLIC_KEYS: [&str; 2] = [
    // Current.
    "RWT0wPYOcHC1PSfdbIa+aHLSEe2y+e/R/IBVfjFSzHB0SFjwBOrP5Wrp",
    // Spare, offline.
    "RWRK77Krj61F1AOQROCPC32Md53yMeyktoSLbzoJE3ipKfpvT2VedwmL",
];

/// The test key of `tests/fixtures/updates/`, trusted only by builds that
/// aren't official, and only with `--update-feed` (see `updates::Updater`).
const TEST_PUBLIC_KEY: &str = "RWRQjhnKX5Jl/aIuUes2mMgVErFLY1V7KR7j/bySV+IyWXLP97vAr1aE";

/// Why a signature was refused.
#[derive(Debug)]
pub enum SignatureError {
    /// The signature text isn't a minisign signature.
    Unreadable(String),
    /// It was made with a key the app doesn't trust.
    UnknownKey,
    /// The file or its trusted comment was changed after signing.
    Invalid,
    /// It is valid, but signs another file than the one expected.
    UnexpectedComment {
        /// What the comment should say.
        expected: String,
        /// What it says.
        found: String,
    },
    /// The file to check couldn't be read.
    File(io::Error),
}

impl fmt::Display for SignatureError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreadable(reason) => write!(formatter, "the signature can't be read ({reason})"),
            Self::UnknownKey => write!(formatter, "it is signed with an unknown key"),
            Self::Invalid => write!(formatter, "its signature doesn't match"),
            Self::UnexpectedComment { expected, found } => {
                write!(
                    formatter,
                    "it is signed as \"{found}\" instead of \"{expected}\""
                )
            }
            Self::File(error) => write!(formatter, "the file can't be read ({error})"),
        }
    }
}

impl std::error::Error for SignatureError {}

/// The public keys whose signatures the app accepts.
#[derive(Clone)]
pub struct TrustedKeys {
    keys: Vec<PublicKey>,
}

impl fmt::Debug for TrustedKeys {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "TrustedKeys({} keys)", self.keys.len())
    }
}

impl TrustedKeys {
    /// The keys of official releases.
    pub fn official() -> Self {
        Self::from_base64(&OFFICIAL_PUBLIC_KEYS).expect("the official public keys are valid")
    }

    /// The test key, for the local test update of builds that aren't
    /// official.
    pub fn test() -> Self {
        Self::from_base64(&[TEST_PUBLIC_KEY]).expect("the test public key is valid")
    }

    /// Keys from the second lines of `.pub` files.
    pub fn from_base64(keys: &[&str]) -> Result<Self, SignatureError> {
        let keys = keys
            .iter()
            .map(|key| {
                PublicKey::from_base64(key)
                    .map_err(|error| SignatureError::Unreadable(error.to_string()))
            })
            .collect::<Result<_, _>>()?;
        Ok(Self { keys })
    }

    /// Checks that `signature_text` signs `bytes` with a trusted key, and
    /// that its trusted comment is exactly `expected_comment`.
    pub fn verify_bytes(
        &self,
        bytes: &[u8],
        signature_text: &str,
        expected_comment: &str,
    ) -> Result<(), SignatureError> {
        let signature = decode(signature_text)?;
        let key = self.key_of(&signature)?;
        key.verify(bytes, &signature, false)
            .map_err(|_| SignatureError::Invalid)?;
        check_comment(&signature, expected_comment)
    }

    /// Like [`Self::verify_bytes`], for a file read in chunks (an update
    /// weighs tens of megabytes).
    pub fn verify_file(
        &self,
        path: &Path,
        signature_text: &str,
        expected_comment: &str,
    ) -> Result<(), SignatureError> {
        let signature = decode(signature_text)?;
        let key = self.key_of(&signature)?;
        let mut verifier = key
            .verify_stream(&signature)
            .map_err(|error| SignatureError::Unreadable(error.to_string()))?;
        let mut file = File::open(path).map_err(SignatureError::File)?;
        let mut chunk = vec![0; 64 * 1024];
        loop {
            let read = file.read(&mut chunk).map_err(SignatureError::File)?;
            if read == 0 {
                break;
            }
            verifier.update(&chunk[..read]);
        }
        verifier.finalize().map_err(|_| SignatureError::Invalid)?;
        check_comment(&signature, expected_comment)
    }

    /// The trusted key that made `signature`. A signature names its key by
    /// an id, so the right one is found without trying them all.
    fn key_of(&self, signature: &Signature) -> Result<&PublicKey, SignatureError> {
        // `verify` checks the key id first: an empty input tells whether
        // the ids match without hashing anything big.
        self.keys
            .iter()
            .find(|key| {
                !matches!(
                    key.verify(&[], signature, false),
                    Err(minisign_verify::Error::UnexpectedKeyId)
                )
            })
            .ok_or(SignatureError::UnknownKey)
    }
}

fn decode(signature_text: &str) -> Result<Signature, SignatureError> {
    Signature::decode(signature_text.trim())
        .map_err(|error| SignatureError::Unreadable(error.to_string()))
}

/// The comment is checked only after the signature, which covers it.
fn check_comment(signature: &Signature, expected_comment: &str) -> Result<(), SignatureError> {
    let found = signature.trusted_comment();
    if found == expected_comment {
        Ok(())
    } else {
        Err(SignatureError::UnexpectedComment {
            expected: expected_comment.to_string(),
            found: found.to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/updates")
            .join(name)
    }

    fn read(name: &str) -> Vec<u8> {
        std::fs::read(fixture(name)).unwrap()
    }

    fn read_text(name: &str) -> String {
        std::fs::read_to_string(fixture(name)).unwrap()
    }

    /// The second line of a `.pub` file.
    fn public_key_line(name: &str) -> String {
        read_text(name).lines().nth(1).unwrap().to_string()
    }

    const COMMENT: &str = "atelier 0.2.0 macos-aarch64";

    #[test]
    fn the_built_in_test_key_is_the_fixtures_key() {
        assert_eq!(TEST_PUBLIC_KEY, public_key_line("test-key.pub"));
    }

    #[test]
    fn the_test_key_is_not_an_official_key() {
        assert!(!OFFICIAL_PUBLIC_KEYS.contains(&TEST_PUBLIC_KEY));
    }

    #[test]
    fn a_signed_file_is_accepted() {
        TrustedKeys::test()
            .verify_bytes(
                &read("update.bin"),
                &read_text("update.bin.minisig"),
                COMMENT,
            )
            .unwrap();
        TrustedKeys::test()
            .verify_file(
                &fixture("update.bin"),
                &read_text("update.bin.minisig"),
                COMMENT,
            )
            .unwrap();
    }

    #[test]
    fn a_changed_file_is_refused() {
        let mut bytes = read("update.bin");
        bytes[0] ^= 1;
        let error = TrustedKeys::test()
            .verify_bytes(&bytes, &read_text("update.bin.minisig"), COMMENT)
            .unwrap_err();
        assert!(matches!(error, SignatureError::Invalid), "{error:?}");

        let folder = tempfile::tempdir().unwrap();
        let changed = folder.path().join("update.bin");
        std::fs::write(&changed, &bytes).unwrap();
        let error = TrustedKeys::test()
            .verify_file(&changed, &read_text("update.bin.minisig"), COMMENT)
            .unwrap_err();
        assert!(matches!(error, SignatureError::Invalid), "{error:?}");
    }

    #[test]
    fn a_changed_trusted_comment_is_refused() {
        let signature =
            read_text("update.bin.minisig").replace(COMMENT, "atelier 9.0.0 macos-aarch64");
        let error = TrustedKeys::test()
            .verify_bytes(
                &read("update.bin"),
                &signature,
                "atelier 9.0.0 macos-aarch64",
            )
            .unwrap_err();
        assert!(matches!(error, SignatureError::Invalid), "{error:?}");
    }

    #[test]
    fn a_file_signed_as_something_else_is_refused() {
        let error = TrustedKeys::test()
            .verify_bytes(
                &read("update.bin"),
                &read_text("update.bin.minisig"),
                "atelier 0.3.0 macos-aarch64",
            )
            .unwrap_err();
        assert!(
            matches!(error, SignatureError::UnexpectedComment { ref found, .. } if found == COMMENT),
            "{error:?}"
        );
    }

    #[test]
    fn a_signature_from_an_unknown_key_is_refused() {
        let other = TrustedKeys::from_base64(&[&public_key_line("other-test-key.pub")]).unwrap();
        let error = other
            .verify_bytes(
                &read("update.bin"),
                &read_text("update.bin.minisig"),
                COMMENT,
            )
            .unwrap_err();
        assert!(matches!(error, SignatureError::UnknownKey), "{error:?}");
    }

    #[test]
    fn the_right_key_is_found_among_several() {
        let both = TrustedKeys::from_base64(&[
            &public_key_line("other-test-key.pub"),
            &public_key_line("test-key.pub"),
        ])
        .unwrap();
        both.verify_bytes(
            &read("update.bin"),
            &read_text("update.bin.minisig"),
            COMMENT,
        )
        .unwrap();
    }

    #[test]
    fn the_official_keys_refuse_a_test_signature() {
        let error = TrustedKeys::official()
            .verify_bytes(
                &read("update.bin"),
                &read_text("update.bin.minisig"),
                COMMENT,
            )
            .unwrap_err();
        assert!(matches!(error, SignatureError::UnknownKey), "{error:?}");
    }

    #[test]
    fn the_official_keys_are_two_different_valid_keys() {
        assert_eq!(TrustedKeys::official().keys.len(), 2);
        assert_ne!(OFFICIAL_PUBLIC_KEYS[0], OFFICIAL_PUBLIC_KEYS[1]);
    }

    #[test]
    fn a_signature_of_the_real_minisign_tool_is_accepted() {
        // The release workflow signs with the `minisign` tool, not with
        // the test signer: this fixture was made by it, with a throwaway
        // key, so the two formats can't drift apart.
        let keys = TrustedKeys::from_base64(&[&public_key_line("real-minisign-key.pub")]).unwrap();
        keys.verify_bytes(
            &read("real-minisign.bin"),
            &read_text("real-minisign.bin.minisig"),
            "atelier 0.2.0 linux-x86_64",
        )
        .unwrap();
        keys.verify_file(
            &fixture("real-minisign.bin"),
            &read_text("real-minisign.bin.minisig"),
            "atelier 0.2.0 linux-x86_64",
        )
        .unwrap();
    }

    #[test]
    fn text_that_is_not_a_signature_is_refused() {
        let error = TrustedKeys::test()
            .verify_bytes(&read("update.bin"), "hello", COMMENT)
            .unwrap_err();
        assert!(matches!(error, SignatureError::Unreadable(_)), "{error:?}");
    }
}
