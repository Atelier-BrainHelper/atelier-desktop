//! Which kind of build this is, and the version it says it is (ADRs 0039
//! and 0043 in the docs repository).
//!
//! Three kinds, chosen when the app is compiled:
//!
//! - **official**: made by the release workflow
//!   (`.github/workflows/release.yml`), which sets `ATELIER_OFFICIAL_BUILD`;
//! - **release candidate**: made on Alexandre's computer by
//!   `scripts/install-candidate.sh`, which sets `ATELIER_CANDIDATE_VERSION`
//!   to the full version (`0.0.5-rc.1`);
//! - **development**: every other build (`cargo run`, `scripts/run.sh`, a
//!   disk image made by hand, the tests).
//!
//! Official builds and release candidates use the real data folder
//! ("Atelier") and the updater; development builds keep their data apart
//! ("Atelier Dev"), so nothing launched from a project folder can change the
//! installed app's workspace.

/// How this copy of Atelier was built. See the module's doc.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BuildKind {
    /// Made by the release workflow, published to everyone.
    Official,
    /// Made and installed locally for a freeze's daily use; updates itself
    /// to the official release that follows.
    ReleaseCandidate,
    /// Anything else.
    Development,
}

impl BuildKind {
    /// The kind given by the two compile-time markers. Both set is a
    /// mistake in a script: the build fails rather than guess.
    const fn from_markers(official: Option<&str>, candidate_version: Option<&str>) -> Self {
        match (official, candidate_version) {
            (Some(_), Some(_)) => {
                panic!("ATELIER_OFFICIAL_BUILD and ATELIER_CANDIDATE_VERSION can't both be set")
            }
            (Some(_), None) => Self::Official,
            (None, Some(_)) => Self::ReleaseCandidate,
            (None, None) => Self::Development,
        }
    }

    /// Whether this build uses the installed app's data folder, log and
    /// workspace, and runs the updater against the official feed.
    pub(crate) const fn is_installed_app(self) -> bool {
        matches!(self, Self::Official | Self::ReleaseCandidate)
    }
}

/// The kind of this build.
pub(crate) const BUILD_KIND: BuildKind = BuildKind::from_markers(
    option_env!("ATELIER_OFFICIAL_BUILD"),
    option_env!("ATELIER_CANDIDATE_VERSION"),
);

/// The version this copy of Atelier says it is, everywhere it shows or
/// compares it (Settings, the updater, the cards, the log, the user
/// agent): a release candidate's full version (`0.0.5-rc.1`), otherwise
/// the one in `Cargo.toml` (`0.0.5`). The candidate's version lives only
/// in the build, so `Cargo.toml` never carries a suffix.
pub(crate) const APP_VERSION: &str = match option_env!("ATELIER_CANDIDATE_VERSION") {
    Some(version) => version,
    None => env!("CARGO_PKG_VERSION"),
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tests_are_a_development_build() {
        // Guards the real data folder: `cargo test` must never write there.
        const { assert!(!BUILD_KIND.is_installed_app()) };
        assert_eq!(BUILD_KIND, BuildKind::Development);
        assert_eq!(APP_VERSION, env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn each_marker_gives_its_kind() {
        assert_eq!(
            BuildKind::from_markers(Some("1"), None),
            BuildKind::Official
        );
        assert_eq!(
            BuildKind::from_markers(None, Some("0.0.5-rc.1")),
            BuildKind::ReleaseCandidate
        );
        assert_eq!(BuildKind::from_markers(None, None), BuildKind::Development);
    }

    #[test]
    #[should_panic(expected = "can't both be set")]
    fn both_markers_are_refused() {
        BuildKind::from_markers(Some("1"), Some("0.0.5-rc.1"));
    }

    #[test]
    fn official_builds_and_candidates_are_the_installed_app() {
        assert!(BuildKind::Official.is_installed_app());
        assert!(BuildKind::ReleaseCandidate.is_installed_app());
        assert!(!BuildKind::Development.is_installed_app());
    }
}
