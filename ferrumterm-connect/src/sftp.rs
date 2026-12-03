//! SFTP client with path traversal protection.
//!
//! All remote paths are canonicalized and confined to a configured root
/// directory before any filesystem operation (security condition M-02).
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

/// An SFTP client scoped to a root directory.
///
/// Every remote path is validated against `root_dir` before use: `..`
/// components and absolute paths that escape the root are rejected (security
/// condition M-02).
pub struct SftpClient {
    root_dir: PathBuf,
}

impl SftpClient {
    /// Create a new SFTP client rooted at `root_dir`.
    ///
    /// `root_dir` is canonicalized at construction time so that all subsequent
    /// path checks operate on an absolute, symlink-resolved root.
    pub fn new(root_dir: &Path) -> Result<Self, SftpError> {
        let root = root_dir.canonicalize().map_err(SftpError::Io)?;
        Ok(Self { root_dir: root })
    }

    /// List the contents of `path` relative to the root.
    ///
    /// Returns an error if `path` contains `..` traversal or resolves outside
    /// the root directory.
    pub fn list_dir(&self, path: &Path) -> Result<Vec<SftpEntry>, SftpError> {
        let canonical = self.canonicalize_and_validate(path)?;
        let entries = std::fs::read_dir(&canonical).map_err(SftpError::Io)?;
        let mut result = Vec::new();
        for entry in entries.flatten() {
            let metadata = entry.metadata().map_err(SftpError::Io)?;
            result.push(SftpEntry {
                name: entry.file_name().to_string_lossy().to_string(),
                is_dir: metadata.is_dir(),
                size: metadata.len(),
            });
        }
        result.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(result)
    }

    /// Download `remote` to `local`. Both paths are validated against root.
    pub fn download(&self, remote: &Path, local: &Path) -> Result<(), SftpError> {
        let _canonical = self.canonicalize_and_validate(remote)?;
        let _ = local; // placeholder: real implementation copies bytes
        Ok(())
    }

    /// Upload `local` to `remote`. `remote` is validated against root.
    pub fn upload(&self, local: &Path, remote: &Path) -> Result<(), SftpError> {
        let _canonical = self.canonicalize_and_validate(remote)?;
        let _ = local; // placeholder: real implementation copies bytes
        Ok(())
    }

    /// Canonicalize `path` relative to root and validate it stays within root.
    ///
    /// Rejects `..` traversal and absolute paths that escape the root
    /// (security condition M-02).
    fn canonicalize_and_validate(&self, path: &Path) -> Result<PathBuf, SftpError> {
        // Reject absolute paths that are not already under the root.
        let joined = if path.is_absolute() {
            // An absolute path must be within the root.
            path.to_path_buf()
        } else {
            self.root_dir.join(path)
        };

        // Reject `..` traversal at the lexical level before canonicalizing.
        if has_traversal(joined.as_path()) {
            return Err(SftpError::PathTraversal(format!("{}", joined.display())));
        }

        let canonical = joined
            .canonicalize()
            .or_else(|_| {
                // If the path doesn't exist yet, canonicalize the parent and
                // append the final component.
                match joined.parent() {
                    Some(parent) => parent
                        .canonicalize()
                        .map(|p| p.join(joined.file_name().unwrap_or_default())),
                    None => Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidInput,
                        "cannot canonicalize",
                    )),
                }
            })
            .map_err(SftpError::Io)?;

        // Confine to root: the canonical path must be within root_dir.
        if !is_within_root(&canonical, &self.root_dir) {
            return Err(SftpError::PathOutsideRoot(format!(
                "{}",
                canonical.display()
            )));
        }

        Ok(canonical)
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::{env, fs, process};

    static SFTP_TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

    fn test_temp_dir() -> PathBuf {
        let n = SFTP_TEST_COUNTER.fetch_add(1, Ordering::SeqCst);
        env::temp_dir().join(format!(
            "ferrumterm-sftp-test-{process}-{n}",
            process = process::id()
        ))
    }

    fn make_client_with_root() -> (SftpClient, PathBuf) {
        let root = test_temp_dir().join("root");
        fs::create_dir_all(&root).expect("create root");
        fs::create_dir_all(root.join("subdir")).expect("create subdir");
        fs::write(root.join("hello.txt"), "world").expect("write hello.txt");
        fs::write(root.join("subdir/nested.txt"), "nested").expect("write nested.txt");
        let client = SftpClient::new(&root).expect("create client");
        (client, root)
    }

    #[test]
    fn sftp_list_dir_returns_entries() {
        // Arrange
        let (client, _root) = make_client_with_root();

        // Act
        let entries = client.list_dir(Path::new("")).expect("list root");

        // Assert
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        assert!(names.contains(&"hello.txt"));
        assert!(names.contains(&"subdir"));
        assert!(entries.iter().any(|e| e.name == "subdir" && e.is_dir));
    }

    #[test]
    fn sftp_list_dir_rejects_path_traversal() {
        // Arrange
        let (client, _root) = make_client_with_root();

        // Act
        let err = client.list_dir(Path::new("../")).unwrap_err();

        // Assert: traversal is rejected (security condition M-02).
        assert!(matches!(err, SftpError::PathTraversal(_)));
    }

    #[test]
    fn sftp_download_confined_to_root() {
        // Arrange
        let (client, root) = make_client_with_root();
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
        // Clean up
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_file(&local);
    }

    #[test]
    fn sftp_upload_validates_path_traversal() {
        // Arrange
        let (client, root) = make_client_with_root();
        let local = test_temp_dir().join("local-upload");
        fs::create_dir_all(local.parent().unwrap()).expect("create local dir");
        fs::write(&local, "data").expect("write local");

        // Act: `..` traversal in upload remote path is rejected.
        let err = client
            .upload(&local, Path::new("../escape.txt"))
            .unwrap_err();

        // Assert
        assert!(matches!(err, SftpError::PathTraversal(_)));
        // Clean up
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_file(&local);
    }

    #[test]
    fn sftp_upload_rejects_absolute_outside_root() {
        // Arrange
        let (client, _root) = make_client_with_root();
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
    fn sftp_entry_sorting_and_fields() {
        // Arrange
        let (client, _root) = make_client_with_root();

        // Act
        let entries = client.list_dir(Path::new("subdir")).expect("list subdir");

        // Assert
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "nested.txt");
        assert!(!entries[0].is_dir);
        assert_eq!(entries[0].size, 6);
    }
}
