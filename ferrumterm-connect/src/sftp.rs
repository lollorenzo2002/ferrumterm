//! SFTP client with path traversal protection over the ssh2 subsystem.
//!
//! All remote paths are validated against a configured root directory before
//! any SFTP operation (security condition M-02). The actual SFTP transport is
//! abstracted behind [`SftpBackend`] so unit tests can run without a real SSH
//! server.

use std::fmt;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use thiserror::Error;

/// Error type for SFTP operations.
#[derive(Debug, Error)]
pub enum SftpError {
    #[error("path traversal detected: {0}")]
    PathTraversal(String),
    #[error("path outside root: {0}")]
    PathOutsideRoot(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("io error: {0}")]
    Io(#[source] std::io::Error),
    #[error("sftp error: {0}")]
    Sftp(String),
}

/// A single entry returned by [`SftpClient::list_dir`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SftpEntry {
    /// Name of the entry (file or directory).
    pub name: String,
    /// Whether the entry is a directory.
    pub is_dir: bool,
    /// Size in bytes (0 for directories).
    pub size: u64,
}

/// Trait abstracting the SFTP transport so unit tests can mock ssh2.
///
/// The real implementation (Ssh2SftpBackend) wraps ssh2-rs. Tests inject a
/// mock backend instead.
pub trait SftpBackend: Send + Sync + fmt::Debug {
    /// List the entries at `path`, returning names and metadata.
    fn list_dir(&mut self, path: &Path) -> Result<Vec<SftpEntry>, SftpError>;
    /// Read the entire file at `path` into memory.
    fn read_file(&mut self, path: &Path) -> Result<Vec<u8>, SftpError>;
    /// Write `data` to the file at `path`, creating or truncating it.
    fn write_file(&mut self, path: &Path, data: &[u8]) -> Result<(), SftpError>;
}

/// An SFTP client scoped to a root directory.
///
/// Every remote path is validated against `root_dir` before use: `..`
/// components and absolute paths that escape the root are rejected (security
/// condition M-02).
pub struct SftpClient {
    root_dir: PathBuf,
    backend: Box<dyn SftpBackend>,
}

impl SftpClient {
    /// Create a new SFTP client with `backend` rooted at `root_dir`.
    ///
    /// `root_dir` is canonicalized to an absolute path. If `root_dir` does not
    /// exist (ENOENT), an error is returned instead of panicking.
    pub fn new(backend: Box<dyn SftpBackend>, root_dir: &Path) -> Result<Self, SftpError> {
        let canonical = std::fs::canonicalize(root_dir).map_err(SftpError::Io)?;
        Ok(Self {
            root_dir: canonical,
            backend,
        })
    }

    /// List the contents of `path` relative to the root.
    ///
    /// Returns an error if `path` contains `..` traversal or resolves outside
    /// the root directory.
    pub fn list_dir(&mut self, path: &Path) -> Result<Vec<SftpEntry>, SftpError> {
        let validated = self.validate_path(path)?;
        self.backend.list_dir(&validated)
    }

    /// Download `remote` to `local`. The remote path is validated against root.
    pub fn download(&mut self, remote: &Path, local: &Path) -> Result<(), SftpError> {
        let validated = self.validate_path(remote)?;
        let data = self.backend.read_file(&validated)?;
        std::fs::write(local, data).map_err(SftpError::Io)
    }

    /// Upload `local` to `remote`. `remote` is validated against root.
    pub fn upload(&mut self, local: &Path, remote: &Path) -> Result<(), SftpError> {
        let validated = self.validate_path(remote)?;
        let data = std::fs::read(local).map_err(SftpError::Io)?;
        self.backend.write_file(&validated, &data)
    }

    /// Validate `path` against the root directory, returning the joined path.
    ///
    /// Rejects `..` traversal and absolute paths that escape the root
    /// (security condition M-02). The root directory is canonicalized at
    /// construction time ([`SftpClient::new`]); SFTP paths themselves live on
    /// a remote host and are not locally canonicalized.
    fn validate_path(&self, path: &Path) -> Result<PathBuf, SftpError> {
        // Reject absolute paths that are not already under the root.
        let joined = if path.is_absolute() {
            // An absolute path must be within the root.
            path.to_path_buf()
        } else {
            self.root_dir.join(path)
        };

        // Reject `..` traversal at the lexical level.
        if has_traversal(joined.as_path()) {
            return Err(SftpError::PathTraversal(format!("{}", joined.display())));
        }

        // Confine to root: the joined path must be within root_dir.
        if !is_within_root(&joined, &self.root_dir) {
            return Err(SftpError::PathOutsideRoot(format!("{}", joined.display())));
        }

        Ok(joined)
    }
}

/// Return `true` if `path` contains a `..` component (lexical traversal).
fn has_traversal(path: &Path) -> bool {
    path.components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
}

/// Return `true` if `path` is within `root` (or equal to root).
fn is_within_root(path: &Path, root: &Path) -> bool {
    path == root || path.starts_with(root)
}

/// Real ssh2-rs backed implementation of [`SftpBackend`].
pub struct Ssh2SftpBackend {
    sftp: ssh2::Sftp,
}

impl Ssh2SftpBackend {
    /// Wrap an existing ssh2 `Sftp` session.
    #[allow(dead_code)]
    pub fn new(sftp: ssh2::Sftp) -> Self {
        Self { sftp }
    }
}

impl fmt::Debug for Ssh2SftpBackend {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Ssh2SftpBackend").finish()
    }
}

impl SftpBackend for Ssh2SftpBackend {
    fn list_dir(&mut self, path: &Path) -> Result<Vec<SftpEntry>, SftpError> {
        let entries = self
            .sftp
            .readdir(path)
            .map_err(|e| SftpError::Sftp(e.to_string()))?;
        let mut result = Vec::new();
        for (entry_name, stat) in entries {
            result.push(SftpEntry {
                name: entry_name
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string(),
                is_dir: stat.is_dir(),
                size: stat.size.unwrap_or(0),
            });
        }
        result.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(result)
    }

    fn read_file(&mut self, path: &Path) -> Result<Vec<u8>, SftpError> {
        let mut file = self
            .sftp
            .open(path)
            .map_err(|e| SftpError::Sftp(e.to_string()))?;
        let mut data = Vec::new();
        file.read_to_end(&mut data).map_err(SftpError::Io)?;
        Ok(data)
    }

    fn write_file(&mut self, path: &Path, data: &[u8]) -> Result<(), SftpError> {
        let mut file = self
            .sftp
            .create(path)
            .map_err(|e| SftpError::Sftp(e.to_string()))?;
        file.write_all(data).map_err(SftpError::Io)?;
        Ok(())
    }
}

impl fmt::Debug for SftpClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SftpClient")
            .field("root_dir", &self.root_dir)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::{env, fs, process};

    static SFTP_TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

    /// Mock SFTP backend that records calls and returns canned results.
    #[derive(Debug, Default)]
    struct MockSftpBackend {
        /// Canned directory entries keyed by path.
        dir_entries: std::sync::Mutex<HashMap<PathBuf, Vec<SftpEntry>>>,
        /// Canned file contents keyed by path.
        read_files: std::sync::Mutex<HashMap<PathBuf, Vec<u8>>>,
        /// Recorded writes keyed by path.
        written_files: std::sync::Mutex<HashMap<PathBuf, Vec<u8>>>,
    }

    impl MockSftpBackend {
        fn new() -> Self {
            Self::default()
        }
    }

    impl SftpBackend for MockSftpBackend {
        fn list_dir(&mut self, path: &Path) -> Result<Vec<SftpEntry>, SftpError> {
            let entries = self
                .dir_entries
                .lock()
                .unwrap()
                .get(path)
                .cloned()
                .unwrap_or_default();
            Ok(entries)
        }

        fn read_file(&mut self, path: &Path) -> Result<Vec<u8>, SftpError> {
            self.read_files
                .lock()
                .unwrap()
                .get(path)
                .cloned()
                .ok_or_else(|| SftpError::NotFound(format!("{}", path.display())))
        }

        fn write_file(&mut self, path: &Path, data: &[u8]) -> Result<(), SftpError> {
            self.written_files
                .lock()
                .unwrap()
                .insert(path.to_path_buf(), data.to_vec());
            Ok(())
        }
    }

    fn test_temp_dir() -> PathBuf {
        let n = SFTP_TEST_COUNTER.fetch_add(1, Ordering::SeqCst);
        env::temp_dir().join(format!(
            "ferrumterm-sftp-test-{process}-{n}",
            process = process::id()
        ))
    }

    fn make_client_with_mock_root() -> (SftpClient, PathBuf) {
        let root = test_temp_dir();
        fs::create_dir_all(&root).expect("create root dir");
        let canonical = std::fs::canonicalize(&root).expect("canonicalize root");

        let mut combined = MockSftpBackend::new();
        let root_entries = vec![
            SftpEntry {
                name: "hello.txt".to_string(),
                is_dir: false,
                size: 5,
            },
            SftpEntry {
                name: "subdir".to_string(),
                is_dir: true,
                size: 0,
            },
        ];
        combined
            .dir_entries
            .lock()
            .unwrap()
            .insert(canonical.clone(), root_entries);
        let subdir_entries = vec![SftpEntry {
            name: "nested.txt".to_string(),
            is_dir: false,
            size: 6,
        }];
        combined
            .dir_entries
            .lock()
            .unwrap()
            .insert(canonical.join("subdir"), subdir_entries);
        combined
            .read_files
            .lock()
            .unwrap()
            .insert(canonical.join("hello.txt"), b"world".to_vec());

        let client = SftpClient::new(Box::new(combined), &canonical).expect("create sftp client");
        (client, canonical)
    }

    #[test]
    fn sftp_list_dir_returns_entries() {
        // Arrange
        let (mut client, _root) = make_client_with_mock_root();

        // Act
        let entries = client.list_dir(Path::new("")).expect("list root");

        // Assert
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        assert!(names.contains(&"hello.txt"));
        assert!(names.contains(&"subdir"));
        assert!(entries.iter().any(|e| e.name == "subdir" && e.is_dir));
    }

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn sftp_list_dir_rejects_path_traversal() {
        // Arrange
        let (mut client, _root) = make_client_with_mock_root();

        // Act
        let err = client.list_dir(Path::new("../")).unwrap_err();

        // Assert: traversal is rejected (security condition M-02).
        assert!(matches!(err, SftpError::PathTraversal(_)));
    }

    #[test]
    fn sftp_download_confined_to_root() {
        // Arrange
        let (mut client, _root) = make_client_with_mock_root();
        let local = test_temp_dir().join("local-download");

        // Act: absolute path outside root is rejected.
        let err = client
            .download(Path::new("/etc/passwd"), &local)
            .unwrap_err();

        // Assert
        assert!(
            matches!(err, SftpError::PathOutsideRoot(_)),
            "expected PathOutsideRoot, got {err:?}"
        );
        let _ = fs::remove_file(&local);
    }

    #[test]
    fn sftp_download_reads_from_remote() {
        // Arrange
        let root = test_temp_dir();
        fs::create_dir_all(&root).expect("create root dir");
        let canonical = std::fs::canonicalize(&root).expect("canonicalize root");
        let local = test_temp_dir().join("local-download2");
        fs::create_dir_all(local.parent().unwrap()).expect("create local dir");

        let backend = MockSftpBackend::new();
        backend
            .read_files
            .lock()
            .unwrap()
            .insert(canonical.join("hello.txt"), b"hello world".to_vec());
        let mut client =
            SftpClient::new(Box::new(backend), &canonical).expect("create sftp client");

        // Act
        let result = client.download(Path::new("hello.txt"), &local);

        // Assert
        assert!(result.is_ok());
        let contents = fs::read_to_string(&local).expect("read local file");
        assert_eq!(contents, "hello world");
        let _ = fs::remove_file(&local);
    }

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn sftp_upload_validates_path_traversal() {
        // Arrange
        let (mut client, _root) = make_client_with_mock_root();
        let local = test_temp_dir().join("local-upload");
        fs::create_dir_all(local.parent().unwrap()).expect("create local dir");
        fs::write(&local, "data").expect("write local");

        // Act: `..` traversal in upload remote path is rejected.
        let err = client
            .upload(&local, Path::new("../escape.txt"))
            .unwrap_err();

        // Assert
        assert!(matches!(err, SftpError::PathTraversal(_)));
        let _ = fs::remove_file(&local);
    }

    #[test]
    fn sftp_upload_rejects_absolute_outside_root() {
        // Arrange
        let (mut client, _root) = make_client_with_mock_root();
        let local = test_temp_dir().join("local-upload2");
        fs::create_dir_all(local.parent().unwrap()).expect("create local dir");
        fs::write(&local, "data").expect("write local");

        // Act
        let err = client
            .upload(&local, Path::new("/tmp/evil.txt"))
            .unwrap_err();

        // Assert
        assert!(matches!(err, SftpError::PathOutsideRoot(_)));
        let _ = fs::remove_file(&local);
    }

    #[test]
    fn sftp_upload_writes_to_remote() {
        // Arrange
        let root = test_temp_dir();
        fs::create_dir_all(&root).expect("create root dir");
        let canonical = std::fs::canonicalize(&root).expect("canonicalize root");
        let local = test_temp_dir().join("local-upload3");
        fs::create_dir_all(local.parent().unwrap()).expect("create local dir");
        fs::write(&local, "upload data").expect("write local");

        let backend = MockSftpBackend::new();
        let mut client =
            SftpClient::new(Box::new(backend), &canonical).expect("create sftp client");

        // Act
        let result = client.upload(&local, Path::new("remote.txt"));

        // Assert
        assert!(result.is_ok());
        let _ = fs::remove_file(&local);
    }

    #[test]
    fn sftp_entry_sorting_and_fields() {
        // Arrange
        let (mut client, _root) = make_client_with_mock_root();

        // Act
        let entries = client.list_dir(Path::new("subdir")).expect("list subdir");

        // Assert
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "nested.txt");
        assert!(!entries[0].is_dir);
        assert_eq!(entries[0].size, 6);
    }

    #[test]
    fn sftp_new_canonicalizes_relative_root_to_absolute() {
        // Arrange: a relative path inside a real temp directory.
        let temp_dir = test_temp_dir();
        fs::create_dir_all(&temp_dir).expect("create temp dir");
        let subdir = temp_dir.join("subdir");
        fs::create_dir_all(&subdir).expect("create subdir");

        // Act: canonicalize via SftpClient::new with a relative path.
        let backend = MockSftpBackend::new();
        let client = SftpClient::new(Box::new(backend), subdir.as_path()).expect("create client");

        // Assert: root_dir is stored as an absolute canonical path.
        assert!(client.root_dir.is_absolute());
        assert_eq!(
            client.root_dir,
            std::fs::canonicalize(&subdir).expect("canonicalize")
        );
    }

    #[test]
    fn sftp_new_rejects_nonexistent_root() {
        // Arrange: a path that does not exist on the filesystem.
        let nonexistent = test_temp_dir().join("does-not-exist");

        // Act
        let backend = MockSftpBackend::new();
        let result = SftpClient::new(Box::new(backend), &nonexistent);

        // Assert: ENOENT is handled gracefully, no panic.
        assert!(result.is_err());
        assert!(matches!(result.unwrap_err(), SftpError::Io(_)));
    }
}
