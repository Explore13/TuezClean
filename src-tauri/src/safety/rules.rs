//! Static protected locations (by place, not by file name — name rules live in `Guard`). A path is protected if it is inside one of these,
//! or if it is an ancestor of one (deleting it would delete the protected item).

use std::path::{Path, PathBuf};

use super::Protection;

/// System locations (on the sealed volume or system-owned on the Data volume).
const SYSTEM_ROOTS: &[&str] = &[
    "/System",
    "/usr",
    "/bin",
    "/sbin",
    "/private",
    "/etc",
    "/var",
    "/tmp",
    "/Library",
    "/opt",
    "/cores",
    "/dev",
    "/Volumes",
    "/Users/Shared",
];

/// Folders that may never be removed themselves (their contents can be reviewed).
const ROOT_FOLDERS: &[&str] = &["/", "/Applications", "/Users"];
const HOME_ROOT_FOLDERS: &[&str] = &[
    "Desktop",
    "Documents",
    "Downloads",
    "Library",
    "Movies",
    "Music",
    "Pictures",
    "Public",
    "Applications",
    "Workspace",
];

const HOME_SECRETS: &[&str] = &[
    ".ssh",
    ".gnupg",
    ".oci",
    ".aws",
    ".azure",
    ".kube",
    ".config/gcloud",
    ".config/gh",
    ".docker/config.json",
    ".netrc",
    ".npmrc",
    "Library/Keychains",
];

const HOME_PERSONAL_LIBRARIES: &[&str] = &[
    "Library/Mail",
    "Library/Messages",
    "Library/Calendars",
    "Library/Application Support/AddressBook",
    "Library/Group Containers/group.com.apple.notes",
    "Library/Containers/com.apple.Notes",
    "Library/Photos",
    "Music/Music",
];

const PERSONAL_LIBRARY_EXTENSIONS: &[&str] = &["photoslibrary", "musiclibrary", "tvlibrary"];

const HOME_CLOUD: &[&str] = &["Library/CloudStorage", "Library/Mobile Documents"];

pub struct ProtectedRoots {
    pub home: PathBuf,
    secrets: Vec<PathBuf>,
    personal: Vec<PathBuf>,
    cloud: Vec<PathBuf>,
    own: Vec<PathBuf>,
    pub user_protected: Vec<PathBuf>,
}

impl ProtectedRoots {
    pub fn new(home: &Path, own: Vec<PathBuf>, user_protected: Vec<PathBuf>) -> Self {
        let under = |list: &[&str]| list.iter().map(|p| home.join(p)).collect();
        Self {
            home: home.to_path_buf(),
            secrets: under(HOME_SECRETS),
            personal: under(HOME_PERSONAL_LIBRARIES),
            cloud: under(HOME_CLOUD),
            own,
            user_protected,
        }
    }

    /// First matching protection for a path as the user sees it.
    pub fn classify(&self, path: &Path) -> Option<(Protection, &'static str)> {
        // Root and user root folders themselves, and anything above the home folder.
        if ROOT_FOLDERS.iter().any(|r| path == Path::new(r))
            || HOME_ROOT_FOLDERS.iter().any(|r| path == self.home.join(r))
            || self.home.starts_with(path)
        {
            return Some((
                Protection::UserRootFolder,
                "This is a main folder of your Mac. Its contents can be reviewed, but the folder itself stays.",
            ));
        }
        // The home folder's descendants are user data; system roots elsewhere are off limits.
        if !path.starts_with(&self.home) && SYSTEM_ROOTS.iter().any(|r| path.starts_with(r)) {
            return Some((
                Protection::System,
                "It belongs to macOS. Removing it could break your Mac.",
            ));
        }
        if related(path, &self.secrets) {
            return Some((
                Protection::Secrets,
                "It holds keys, passwords, or tokens. Losing it can lock you out of accounts.",
            ));
        }
        if related(path, &self.personal)
            || path.ancestors().any(|a| {
                a.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| PERSONAL_LIBRARY_EXTENSIONS.contains(&e))
            })
        {
            return Some((
                Protection::PersonalLibrary,
                "It is part of a personal library (Photos, Mail, Messages, Notes, Contacts, Calendar, Music).",
            ));
        }
        if related(path, &self.cloud) {
            return Some((
                Protection::CloudFolder,
                "It is in a cloud folder. Deleting it here deletes it from the cloud too. Use “make online-only” instead.",
            ));
        }
        if related(path, &self.own) {
            return Some((Protection::DiskPilot, "It is part of DiskPilot itself."));
        }
        if related(path, &self.user_protected) {
            return Some((
                Protection::UserProtected,
                "You marked this as protected in Settings.",
            ));
        }
        None
    }
}

/// True if `path` is inside any root, or contains any root.
fn related(path: &Path, roots: &[PathBuf]) -> bool {
    roots
        .iter()
        .any(|root| path.starts_with(root) || root.starts_with(path))
}
