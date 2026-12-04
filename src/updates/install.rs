//! Putting a checked update in place of the running app (ADR 0038).
//!
//! Two moments:
//!
//! 1. **Preparing**, as soon as the download's signature is checked: the
//!    update is put next to the installed app, under a hidden name
//!    (`.Atelier-update.app`, `.Atelier-update.AppImage`). On macOS it is
//!    unpacked with `ditto` (which keeps Apple's signature), then Apple's
//!    signature, its team, its bundle id and its version are checked.
//!    Nothing of the installed app is touched yet: any failure only
//!    removes what was prepared.
//! 2. **Installing**, when the app quits: one step of the file system puts
//!    the update in the app's place. On macOS `renamex_np(RENAME_SWAP)`
//!    swaps the two bundles at once; on Linux `rename` replaces the
//!    AppImage at once. There is no moment without an app, even if the
//!    computer stops in the middle. What is left over (the old bundle) is
//!    removed then, or at the next launch.
//!
//! Next to the app, so both are on the same disk: a rename can't move
//! between disks.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The hidden name an update is prepared under, next to the app, without
/// its extension.
const STAGED_NAME: &str = ".Atelier-update";

/// Why this copy of Atelier can't update itself (Settings then offers the
/// download page).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CannotUpdateHere {
    /// It doesn't run from an installed app (`cargo run`), or isn't an
    /// AppImage on Linux.
    NotInstalled,
    /// macOS runs it from a hidden read-only copy, because it was opened
    /// where it was downloaded.
    Translocated,
    /// It can't write in the folder that holds it (the disk image, or a
    /// folder of another user).
    ReadOnlyFolder(PathBuf),
    /// This system has no updater yet.
    UnsupportedSystem,
}

impl fmt::Display for CannotUpdateHere {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotInstalled => write!(formatter, "This copy of Atelier isn't installed."),
            Self::Translocated => write!(
                formatter,
                "Move Atelier to your Applications folder, then open it again."
            ),
            Self::ReadOnlyFolder(folder) => write!(
                formatter,
                "Atelier can't write in {}, where it is installed.",
                folder.display()
            ),
            Self::UnsupportedSystem => {
                write!(formatter, "Atelier can't update itself on this system yet.")
            }
        }
    }
}

/// Why an update couldn't be prepared or installed. The installed app is
/// untouched in every case.
#[derive(Debug)]
pub enum InstallError {
    /// The archive couldn't be unpacked, or doesn't hold one app.
    Unpack(String),
    /// Apple's signature of the update is missing, broken, or from
    /// another team than the running app's.
    AppleSignature(String),
    /// The update isn't the app or the version it should be.
    WrongContent(String),
    /// Reading or writing the files failed.
    Files(io::Error),
}

impl fmt::Display for InstallError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unpack(reason) => write!(formatter, "the update can't be unpacked ({reason})"),
            Self::AppleSignature(reason) => {
                write!(
                    formatter,
                    "the update's Apple signature was refused ({reason})"
                )
            }
            Self::WrongContent(reason) => write!(formatter, "the update was refused ({reason})"),
            Self::Files(error) => write!(formatter, "the update can't be put in place ({error})"),
        }
    }
}

impl std::error::Error for InstallError {}

impl From<io::Error> for InstallError {
    fn from(error: io::Error) -> Self {
        Self::Files(error)
    }
}

/// The installed app an update replaces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstallTarget {
    /// A macOS bundle (`/Applications/Atelier.app`).
    MacApp(PathBuf),
    /// A Linux AppImage (`~/Applications/Atelier.AppImage`).
    AppImage(PathBuf),
}

impl InstallTarget {
    /// The installed app this process runs from, if it can update itself.
    pub fn of_running_app() -> Result<Self, CannotUpdateHere> {
        let target = if cfg!(target_os = "macos") {
            let executable = std::env::current_exe().map_err(|_| CannotUpdateHere::NotInstalled)?;
            // …/Atelier.app/Contents/MacOS/atelier
            let bundle = executable
                .ancestors()
                .nth(3)
                .filter(|bundle| {
                    bundle
                        .extension()
                        .is_some_and(|extension| extension == "app")
                })
                .ok_or(CannotUpdateHere::NotInstalled)?;
            if bundle.to_string_lossy().contains("/AppTranslocation/") {
                return Err(CannotUpdateHere::Translocated);
            }
            Self::MacApp(bundle.to_path_buf())
        } else if cfg!(target_os = "linux") {
            // Set by the AppImage's own launcher to the file it runs from.
            let appimage = std::env::var_os("APPIMAGE").ok_or(CannotUpdateHere::NotInstalled)?;
            Self::AppImage(PathBuf::from(appimage))
        } else {
            return Err(CannotUpdateHere::UnsupportedSystem);
        };
        target.check_writable()?;
        Ok(target)
    }

    /// The installed app's path, which the app relaunches after installing.
    pub fn path(&self) -> &Path {
        match self {
            Self::MacApp(path) | Self::AppImage(path) => path,
        }
    }

    fn folder(&self) -> &Path {
        self.path().parent().unwrap_or(Path::new("/"))
    }

    /// Where the update is prepared, next to the app.
    fn staged_path(&self) -> PathBuf {
        let extension = match self {
            Self::MacApp(_) => "app",
            Self::AppImage(_) => "AppImage",
        };
        self.folder().join(format!("{STAGED_NAME}.{extension}"))
    }

    /// The folder an archive is unpacked into before its app is checked.
    fn unpacking_folder(&self) -> PathBuf {
        self.folder().join(STAGED_NAME)
    }

    /// Tries to write a file next to the app: the only sure way to know
    /// (a disk image is read-only whatever the permissions say).
    fn check_writable(&self) -> Result<(), CannotUpdateHere> {
        let probe = self.folder().join(format!("{STAGED_NAME}-probe"));
        match fs::write(&probe, b"") {
            Ok(()) => {
                let _ = fs::remove_file(&probe);
                Ok(())
            }
            Err(_) => Err(CannotUpdateHere::ReadOnlyFolder(
                self.folder().to_path_buf(),
            )),
        }
    }

    /// Removes what an earlier update left next to the app: one prepared
    /// but never installed, or the old app after a swap. Called at launch;
    /// failures are only logged.
    pub fn tidy_up(&self) {
        for leftover in [self.staged_path(), self.unpacking_folder()] {
            if let Err(error) = remove_any(&leftover)
                && error.kind() != io::ErrorKind::NotFound
            {
                log::warn!("{} can't be removed: {error}", leftover.display());
            }
        }
    }

    /// Prepares the checked `download` of `version` next to the app (see
    /// the module's doc). Anything prepared is removed if a check fails.
    pub fn prepare(&self, download: &Path, version: &str) -> Result<StagedUpdate, InstallError> {
        self.tidy_up();
        let result = match self {
            Self::MacApp(installed) => self.prepare_mac_app(installed, download, version),
            Self::AppImage(_) => self.prepare_appimage(download),
        };
        if result.is_err() {
            self.tidy_up();
        }
        result.map(|()| StagedUpdate {
            target: self.clone(),
            version: version.to_string(),
        })
    }

    fn prepare_appimage(&self, download: &Path) -> Result<(), InstallError> {
        let staged = self.staged_path();
        fs::copy(download, &staged)?;
        make_executable(&staged)?;
        fs::File::open(&staged)?.sync_all()?;
        Ok(())
    }

    fn prepare_mac_app(
        &self,
        installed: &Path,
        archive: &Path,
        version: &str,
    ) -> Result<(), InstallError> {
        let unpacking = self.unpacking_folder();
        fs::create_dir_all(&unpacking)?;
        mac::unpack(archive, &unpacking)?;
        let unpacked = only_app_in(&unpacking)?;
        let staged = self.staged_path();
        fs::rename(&unpacked, &staged)?;
        let _ = fs::remove_dir_all(&unpacking);

        mac::verify_signature(&staged)?;
        let running_team = mac::team_id(installed)?;
        let update_team = mac::team_id(&staged)?;
        if running_team != update_team {
            return Err(InstallError::AppleSignature(format!(
                "signed by team {update_team:?} instead of {running_team:?}"
            )));
        }
        let running_id = mac::plist_value(installed, "CFBundleIdentifier")?;
        let update_id = mac::plist_value(&staged, "CFBundleIdentifier")?;
        if running_id != update_id {
            return Err(InstallError::WrongContent(format!(
                "it is the app {update_id}, not {running_id}"
            )));
        }
        let update_version = mac::plist_value(&staged, "CFBundleShortVersionString")?;
        if update_version != version {
            return Err(InstallError::WrongContent(format!(
                "it is version {update_version}, not {version}"
            )));
        }
        Ok(())
    }
}

/// An update prepared next to the app, waiting for the app to quit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StagedUpdate {
    target: InstallTarget,
    /// The version it installs.
    pub version: String,
}

impl StagedUpdate {
    /// Puts the update in the app's place, in one step, then removes the
    /// old app. Returns the path to relaunch. On failure the installed app
    /// is still the old one, whole.
    pub fn install(&self) -> Result<PathBuf, InstallError> {
        let staged = self.target.staged_path();
        if !staged.exists() {
            return Err(InstallError::Files(io::Error::new(
                io::ErrorKind::NotFound,
                "the prepared update is gone",
            )));
        }
        match &self.target {
            InstallTarget::MacApp(installed) => {
                swap(&staged, installed)?;
                // The old app is now at the staged path.
                self.target.tidy_up();
            }
            InstallTarget::AppImage(installed) => fs::rename(&staged, installed)?,
        }
        Ok(self.target.path().to_path_buf())
    }
}

/// The one `.app` folder `folder` holds.
fn only_app_in(folder: &Path) -> Result<PathBuf, InstallError> {
    let mut apps = Vec::new();
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        if path.extension().is_some_and(|extension| extension == "app") {
            apps.push(path);
        }
    }
    match <[PathBuf; 1]>::try_from(apps) {
        Ok([app]) => Ok(app),
        Err(apps) => Err(InstallError::Unpack(format!(
            "{} apps in the archive instead of one",
            apps.len()
        ))),
    }
}

fn remove_any(path: &Path) -> io::Result<()> {
    if fs::symlink_metadata(path)?.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

#[cfg(unix)]
fn make_executable(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))
}

#[cfg(not(unix))]
fn make_executable(_path: &Path) -> io::Result<()> {
    Ok(())
}

/// Exchanges the two folders `first` and `second` in one step of the file
/// system: each name then holds what the other held.
#[cfg(target_os = "macos")]
fn swap(first: &Path, second: &Path) -> io::Result<()> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;

    let to_c = |path: &Path| {
        CString::new(path.as_os_str().as_bytes())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "a path holds a zero byte"))
    };
    let first = to_c(first)?;
    let second = to_c(second)?;
    // SAFETY: both pointers come from `CString`s that live until the call
    // returns, as `renamex_np` requires; it keeps neither.
    let result = unsafe { libc::renamex_np(first.as_ptr(), second.as_ptr(), libc::RENAME_SWAP) };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(not(target_os = "macos"))]
fn swap(_first: &Path, _second: &Path) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "bundles are only swapped on macOS",
    ))
}

/// The macOS tools the updater runs, by their full path so nothing else
/// named like them can be run instead.
mod mac {
    use super::InstallError;
    use std::path::Path;
    use std::process::Command;

    /// Unpacks a `.zip` made by `ditto -c -k --keepParent`, keeping
    /// Apple's signature and the files' attributes.
    pub fn unpack(archive: &Path, into: &Path) -> Result<(), InstallError> {
        let output = Command::new("/usr/bin/ditto")
            .arg("-x")
            .arg("-k")
            .arg(archive)
            .arg(into)
            .output()
            .map_err(|error| InstallError::Unpack(error.to_string()))?;
        if output.status.success() {
            Ok(())
        } else {
            Err(InstallError::Unpack(
                String::from_utf8_lossy(&output.stderr).trim().to_string(),
            ))
        }
    }

    /// Checks Apple's signature of the whole bundle, every file in it.
    pub fn verify_signature(app: &Path) -> Result<(), InstallError> {
        let output = Command::new("/usr/bin/codesign")
            .args(["--verify", "--deep", "--strict"])
            .arg(app)
            .output()
            .map_err(|error| InstallError::AppleSignature(error.to_string()))?;
        if output.status.success() {
            Ok(())
        } else {
            Err(InstallError::AppleSignature(
                String::from_utf8_lossy(&output.stderr).trim().to_string(),
            ))
        }
    }

    /// The Apple team that signed `app`; `None` for an ad-hoc signature,
    /// which has none.
    pub fn team_id(app: &Path) -> Result<Option<String>, InstallError> {
        let output = Command::new("/usr/bin/codesign")
            .args(["--display", "--verbose=2"])
            .arg(app)
            .output()
            .map_err(|error| InstallError::AppleSignature(error.to_string()))?;
        // `codesign` writes its description to the error output.
        let description = String::from_utf8_lossy(&output.stderr);
        if !output.status.success() {
            return Err(InstallError::AppleSignature(description.trim().to_string()));
        }
        Ok(description
            .lines()
            .find_map(|line| line.strip_prefix("TeamIdentifier="))
            .map(str::trim)
            .filter(|team| *team != "not set")
            .map(str::to_string))
    }

    /// The value of `key` in the bundle's `Info.plist`.
    pub fn plist_value(app: &Path, key: &str) -> Result<String, InstallError> {
        let output = Command::new("/usr/libexec/PlistBuddy")
            .arg("-c")
            .arg(format!("Print :{key}"))
            .arg(app.join("Contents/Info.plist"))
            .output()
            .map_err(|error| InstallError::WrongContent(error.to_string()))?;
        if output.status.success() {
            Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
        } else {
            Err(InstallError::WrongContent(format!(
                "its Info.plist has no {key}"
            )))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_appimage_update_replaces_the_file_in_one_step() {
        let folder = tempfile::tempdir().unwrap();
        let installed = folder.path().join("Atelier.AppImage");
        fs::write(&installed, b"old").unwrap();
        let download = folder.path().join("download");
        fs::write(&download, b"new").unwrap();
        let target = InstallTarget::AppImage(installed.clone());

        let staged = target.prepare(&download, "0.2.0").unwrap();
        assert_eq!(
            fs::read(&installed).unwrap(),
            b"old",
            "untouched until quitting"
        );
        assert_eq!(staged.install().unwrap(), installed);
        assert_eq!(fs::read(&installed).unwrap(), b"new");
        assert!(!target.staged_path().exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&installed).unwrap().permissions().mode();
            assert_eq!(mode & 0o111, 0o111, "executable");
        }
    }

    #[test]
    fn leftovers_of_an_earlier_update_are_tidied_up() {
        let folder = tempfile::tempdir().unwrap();
        let target = InstallTarget::MacApp(folder.path().join("Atelier.app"));
        fs::create_dir_all(target.staged_path().join("Contents")).unwrap();
        fs::create_dir_all(target.unpacking_folder()).unwrap();
        target.tidy_up();
        assert!(!target.staged_path().exists());
        assert!(!target.unpacking_folder().exists());
        // Nothing to tidy is fine too.
        target.tidy_up();
    }

    #[test]
    fn installing_without_a_prepared_update_changes_nothing() {
        let folder = tempfile::tempdir().unwrap();
        let installed = folder.path().join("Atelier.AppImage");
        fs::write(&installed, b"old").unwrap();
        let staged = StagedUpdate {
            target: InstallTarget::AppImage(installed.clone()),
            version: "0.2.0".into(),
        };
        assert!(staged.install().is_err());
        assert_eq!(fs::read(&installed).unwrap(), b"old");
    }

    #[test]
    fn a_folder_that_cannot_be_written_is_reported() {
        let target = InstallTarget::AppImage(PathBuf::from("/nonexistent-folder/Atelier.AppImage"));
        assert_eq!(
            target.check_writable(),
            Err(CannotUpdateHere::ReadOnlyFolder(PathBuf::from(
                "/nonexistent-folder"
            )))
        );
    }

    #[test]
    fn the_test_process_is_not_an_installed_app() {
        // `cargo test` runs a bare executable: the updater must stay off.
        if cfg!(target_os = "macos") {
            assert_eq!(
                InstallTarget::of_running_app(),
                Err(CannotUpdateHere::NotInstalled)
            );
        }
    }

    #[cfg(target_os = "macos")]
    mod mac_bundles {
        use super::*;
        use std::process::Command;

        const BUNDLE_ID: &str = "com.atelier-brainhelper.atelier";

        /// A tiny app bundle, signed ad hoc like the builds of today,
        /// with `marker` as its executable's content.
        fn make_app(at: &Path, bundle_id: &str, version: &str, marker: &str) {
            fs::create_dir_all(at.join("Contents/MacOS")).unwrap();
            fs::write(
                at.join("Contents/Info.plist"),
                format!(
                    r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>{bundle_id}</string>
<key>CFBundleExecutable</key><string>atelier</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>{version}</string>
</dict></plist>
"#
                ),
            )
            .unwrap();
            fs::write(
                at.join("Contents/MacOS/atelier"),
                format!("#!/bin/sh\n# {marker}\n"),
            )
            .unwrap();
            make_executable(&at.join("Contents/MacOS/atelier")).unwrap();
            run(
                "/usr/bin/codesign",
                &["--force", "--deep", "--sign", "-"],
                at,
            );
        }

        fn zip(app: &Path, archive: &Path) {
            let status = Command::new("/usr/bin/ditto")
                .args(["-c", "-k", "--keepParent"])
                .arg(app)
                .arg(archive)
                .status()
                .unwrap();
            assert!(status.success());
        }

        fn run(tool: &str, arguments: &[&str], path: &Path) {
            let output = Command::new(tool)
                .args(arguments)
                .arg(path)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
        }

        fn executable_text(app: &Path) -> String {
            fs::read_to_string(app.join("Contents/MacOS/atelier")).unwrap()
        }

        /// An installed 0.1.0 and the archive of an update, in `folder`.
        fn installed_and_update(
            folder: &Path,
            update_id: &str,
            update_version: &str,
        ) -> (PathBuf, PathBuf) {
            let installed = folder.join("Applications/Atelier.app");
            make_app(&installed, BUNDLE_ID, "0.1.0", "old");
            let built = folder.join("build/Atelier.app");
            make_app(&built, update_id, update_version, "new");
            let archive = folder.join("Atelier-0.2.0-macos.zip");
            zip(&built, &archive);
            (installed, archive)
        }

        #[test]
        fn a_mac_update_is_prepared_then_swapped_in() {
            let folder = tempfile::tempdir().unwrap();
            let (installed, archive) = installed_and_update(folder.path(), BUNDLE_ID, "0.2.0");
            let target = InstallTarget::MacApp(installed.clone());

            let staged = target.prepare(&archive, "0.2.0").unwrap();
            assert!(
                executable_text(&installed).contains("old"),
                "untouched until quitting"
            );
            assert!(!target.unpacking_folder().exists());

            assert_eq!(staged.install().unwrap(), installed);
            assert!(executable_text(&installed).contains("new"));
            assert!(!target.staged_path().exists(), "the old app is removed");
            mac::verify_signature(&installed).unwrap();
        }

        #[test]
        fn swapping_exchanges_two_folders() {
            let folder = tempfile::tempdir().unwrap();
            let first = folder.path().join("first");
            let second = folder.path().join("second");
            fs::create_dir(&first).unwrap();
            fs::create_dir(&second).unwrap();
            fs::write(first.join("which"), "first").unwrap();
            fs::write(second.join("which"), "second").unwrap();
            swap(&first, &second).unwrap();
            assert_eq!(fs::read_to_string(first.join("which")).unwrap(), "second");
            assert_eq!(fs::read_to_string(second.join("which")).unwrap(), "first");
        }

        #[test]
        fn an_update_changed_after_signing_is_refused() {
            let folder = tempfile::tempdir().unwrap();
            let installed = folder.path().join("Applications/Atelier.app");
            make_app(&installed, BUNDLE_ID, "0.1.0", "old");
            let built = folder.path().join("build/Atelier.app");
            make_app(&built, BUNDLE_ID, "0.2.0", "new");
            fs::write(
                built.join("Contents/MacOS/atelier"),
                "#!/bin/sh\n# changed\n",
            )
            .unwrap();
            let archive = folder.path().join("update.zip");
            zip(&built, &archive);
            let target = InstallTarget::MacApp(installed.clone());

            let error = target.prepare(&archive, "0.2.0").unwrap_err();
            assert!(
                matches!(error, InstallError::AppleSignature(_)),
                "{error:?}"
            );
            assert!(executable_text(&installed).contains("old"));
            assert!(!target.staged_path().exists());
        }

        #[test]
        fn an_update_of_another_version_is_refused() {
            let folder = tempfile::tempdir().unwrap();
            let (installed, archive) = installed_and_update(folder.path(), BUNDLE_ID, "0.1.5");
            let target = InstallTarget::MacApp(installed.clone());
            let error = target.prepare(&archive, "0.2.0").unwrap_err();
            assert!(matches!(error, InstallError::WrongContent(_)), "{error:?}");
            assert!(executable_text(&installed).contains("old"));
            assert!(!target.staged_path().exists());
        }

        #[test]
        fn an_update_of_another_app_is_refused() {
            let folder = tempfile::tempdir().unwrap();
            let (installed, archive) =
                installed_and_update(folder.path(), "org.example.other", "0.2.0");
            let target = InstallTarget::MacApp(installed.clone());
            let error = target.prepare(&archive, "0.2.0").unwrap_err();
            assert!(matches!(error, InstallError::WrongContent(_)), "{error:?}");
        }

        #[test]
        fn an_archive_that_is_not_a_zip_is_refused() {
            let folder = tempfile::tempdir().unwrap();
            let installed = folder.path().join("Applications/Atelier.app");
            make_app(&installed, BUNDLE_ID, "0.1.0", "old");
            let archive = folder.path().join("update.zip");
            fs::write(&archive, "not a zip").unwrap();
            let target = InstallTarget::MacApp(installed.clone());
            let error = target.prepare(&archive, "0.2.0").unwrap_err();
            assert!(matches!(error, InstallError::Unpack(_)), "{error:?}");
            assert!(!target.unpacking_folder().exists());
        }

        #[test]
        fn a_local_release_candidate_takes_the_official_release() {
            // Both are signed ad hoc, on Alexandre's Mac and by the release
            // workflow: neither has a team, so the team check passes
            // (ADR 0043).
            let folder = tempfile::tempdir().unwrap();
            let installed = folder.path().join("Applications/Atelier.app");
            make_app(&installed, BUNDLE_ID, "0.0.5-rc.1", "candidate");
            let built = folder.path().join("build/Atelier.app");
            make_app(&built, BUNDLE_ID, "0.0.5", "official");
            let archive = folder.path().join("Atelier-0.0.5-macos-aarch64.zip");
            zip(&built, &archive);
            let target = InstallTarget::MacApp(installed.clone());

            let staged = target.prepare(&archive, "0.0.5").unwrap();
            assert_eq!(staged.install().unwrap(), installed);
            assert!(executable_text(&installed).contains("official"));
            assert_eq!(
                mac::plist_value(&installed, "CFBundleShortVersionString").unwrap(),
                "0.0.5"
            );
        }

        #[test]
        fn an_ad_hoc_signature_has_no_team() {
            let folder = tempfile::tempdir().unwrap();
            let app = folder.path().join("Atelier.app");
            make_app(&app, BUNDLE_ID, "0.1.0", "old");
            assert_eq!(mac::team_id(&app).unwrap(), None);
        }
    }
}
