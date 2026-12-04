//! File browser.
//!
//! Provides [`FileBrowser`] for navigating the local filesystem. All paths
//! are confined to a root directory to prevent path traversal (security
//! condition M-02 analog).

use std::fmt;
use std::path::{Path, PathBuf};
use thiserror::Error;

/// Error type for file browser operations.
#[derive(Debug, Clone, Error)]
pub enum FileBrowserError {
    #[error("path traversal detected: {0}")]
    PathTraversal(String),
    #[error("path outside root: {0}")]
    PathOutsideRoot(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("not a directory: {0}")]
    NotADirectory(String),
    #[error("io error: {0}")]
    Io(String),
}

/// A single entry returned by [`FileBrowser::list_entries`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEntry {
    /// Name of the entry (file or directory).
    pub name: String,
    /// Full path to the entry.
    pub path: PathBuf,
    /// Whether the entry is a directory.
    pub is_dir: bool,
    /// Size in bytes (0 for directories).
    pub size: u64,
}

/// A file browser scoped to a root directory.
pub struct FileBrowser {
    root: PathBuf,
    current_dir: PathBuf,
    selected: Option<PathBuf>,
    show_hidden: bool,
}

impl Default for FileBrowser {
    fn default() -> Self {
        Self::new()
    }
}

impl FileBrowser {
    /// Create a new file browser starting in the current working directory.
    ///
    /// The current working directory is used as both the root and the initial
    /// current directory.
    pub fn new() -> Self {
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let root = cwd.clone();
        Self {
            root,
            current_dir: cwd,
            selected: None,
            show_hidden: false,
        }
    }

    /// Navigate to `path`, resolving it relative to the current directory.
    ///
    /// Rejects `..` traversal that escapes the root and absolute paths outside
    /// the root (security condition M-02 analog).
    pub fn navigate(&mut self, path: &Path) -> Result<(), FileBrowserError> {
        let target = if path.is_absolute() {
            path.to_path_buf()
        } else {
            self.current_dir.join(path)
        };

        let canonical = self.canonicalize_and_validate(&target)?;

        let metadata = canonical
            .metadata()
            .map_err(|e| FileBrowserError::Io(e.to_string()))?;
        if !metadata.is_dir() {
            return Err(FileBrowserError::NotADirectory(format!(
                "{}",
                canonical.display()
            )));
        }

        self.current_dir = canonical;
        Ok(())
    }

    /// Return the list of entries in the current directory.
    pub fn list_entries(&self) -> Vec<FileEntry> {
        let entries = match std::fs::read_dir(&self.current_dir) {
            Ok(e) => e,
            Err(_) => return Vec::new(),
        };
        let mut result = Vec::new();
        for entry in entries.flatten() {
            let metadata = match entry.metadata() {
                Ok(m) => m,
                Err(_) => continue,
            };
            let name = entry.file_name().to_string_lossy().to_string();
            if !self.show_hidden && name.starts_with('.') {
                continue;
            }
            result.push(FileEntry {
                name,
                path: entry.path(),
                is_dir: metadata.is_dir(),
                size: metadata.len(),
            });
        }
        result.sort_by(|a, b| a.name.cmp(&b.name));
        result
    }

    /// Select `path` as the currently selected entry.
    ///
    /// Rejects paths outside the root directory (security condition M-02).
    pub fn select(&mut self, path: &Path) -> Result<(), FileBrowserError> {
        let canonical = self.canonicalize_and_validate(path)?;
        self.selected = Some(canonical);
        Ok(())
    }

    /// Return the currently selected path, if any.
    pub fn selected_path(&self) -> Option<&Path> {
        self.selected.as_deref()
    }

    /// Toggle showing hidden files.
    pub fn toggle_hidden(&mut self) {
        self.show_hidden = !self.show_hidden;
    }

    /// Return whether hidden files are shown.
    pub fn show_hidden(&self) -> bool {
        self.show_hidden
    }

    /// Return the current directory.
    pub fn current_dir(&self) -> &Path {
        &self.current_dir
    }

    /// Return the root directory.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Canonicalize `path` relative to root and validate it stays within root.
    fn canonicalize_and_validate(&self, path: &Path) -> Result<PathBuf, FileBrowserError> {
        let canonical = path
            .canonicalize()
            .or_else(|_| match path.parent() {
                Some(parent) => parent
                    .canonicalize()
                    .map(|p| p.join(path.file_name().unwrap_or_default())),
                None => Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "cannot canonicalize",
                )),
            })
            .map_err(|e| FileBrowserError::Io(e.to_string()))?;

        // Confine to root: the canonical path must be within root_dir. This
        // catches `..` traversal that escapes the root (security condition
        // M-02 analog).
        if !is_within_root(&canonical, &self.root) {
            return Err(FileBrowserError::PathOutsideRoot(format!(
                "{}",
                canonical.display()
            )));
        }

        Ok(canonical)
    }
}

/// Return `true` if `path` is within `root` (or equal to root).
fn is_within_root(path: &Path, root: &Path) -> bool {
    path == root || path.starts_with(root)
}

impl fmt::Debug for FileBrowser {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FileBrowser")
            .field("root", &self.root)
            .field("current_dir", &self.current_dir)
            .field("selected", &self.selected)
            .field("show_hidden", &self.show_hidden)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{env, fs, process};

    static BROWSER_TEST_COUNTER: std::sync::atomic::AtomicU64 =
        std::sync::atomic::AtomicU64::new(0);

    fn test_temp_dir() -> PathBuf {
        let n = BROWSER_TEST_COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        env::temp_dir().join(format!(
            "ferrumterm-browser-test-{process}-{n}",
            process = process::id()
        ))
    }

    fn make_browser_with_root() -> (FileBrowser, PathBuf) {
        let root = test_temp_dir().join("root");
        fs::create_dir_all(&root).expect("create root");
        fs::create_dir_all(root.join("subdir")).expect("create subdir");
        fs::write(root.join("hello.txt"), "world").expect("write hello.txt");
        fs::write(root.join("subdir/nested.txt"), "nested").expect("write nested.txt");
        let browser = FileBrowser::new();
        // Override root/current_dir to the temp root for the test.
        let mut browser = browser;
        browser.root = root.clone();
        browser.current_dir = root.clone();
        (browser, root)
    }

    #[test]
    fn file_browser_starts_in_cwd() {
        // Arrange / Act
        let browser = FileBrowser::new();

        // Assert: current dir equals the process cwd.
        assert_eq!(browser.current_dir(), env::current_dir().unwrap().as_path());
        assert_eq!(browser.root(), browser.current_dir());
    }

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn file_browser_navigate_subdir_works() {
        // Arrange
        let (mut browser, root) = make_browser_with_root();

        // Act
        browser
            .navigate(Path::new("subdir"))
            .expect("navigate subdir");

        // Assert
        assert_eq!(browser.current_dir(), root.join("subdir").as_path());
        let entries: Vec<String> = browser
            .list_entries()
            .iter()
            .map(|e| e.name.clone())
            .collect();
        assert!(entries.contains(&"nested.txt".to_string()));
    }

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn file_browser_navigate_parent_works() {
        // Arrange
        let (mut browser, root) = make_browser_with_root();
        browser
            .navigate(Path::new("subdir"))
            .expect("navigate subdir");

        // Act
        browser.navigate(Path::new("..")).expect("navigate parent");

        // Assert: back at root.
        assert_eq!(browser.current_dir(), root.as_path());
    }

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn file_browser_select_and_get_selected() {
        // Arrange
        let (mut browser, _root) = make_browser_with_root();
        let path = browser.current_dir().join("hello.txt");

        // Act
        browser.select(&path).expect("select path within root");

        // Assert
        assert_eq!(browser.selected_path(), Some(path.as_path()));
    }

    #[test]
    fn file_browser_select_rejects_path_outside_root() {
        // Arrange
        let (mut browser, _root) = make_browser_with_root();
        let outside = std::env::temp_dir().join("outside_root.txt");

        // Act
        let err = browser.select(&outside).unwrap_err();

        // Assert: path outside root is rejected.
        assert!(
            matches!(err, FileBrowserError::PathOutsideRoot(_)),
            "expected PathOutsideRoot, got {err:?}"
        );
        assert!(browser.selected_path().is_none());
    }

    #[test]
    fn file_browser_toggle_hidden() {
        // Arrange
        let mut browser = FileBrowser::new();

        // Act / Assert
        assert!(!browser.show_hidden());
        browser.toggle_hidden();
        assert!(browser.show_hidden());
        browser.toggle_hidden();
        assert!(!browser.show_hidden());
    }

    #[test]
    fn file_browser_path_traversal_rejected() {
        // Arrange
        let (mut browser, _root) = make_browser_with_root();

        // Act / Assert: `../..` traversal escapes the root and is rejected.
        let err = browser.navigate(Path::new("../..")).unwrap_err();
        assert!(
            matches!(err, FileBrowserError::PathOutsideRoot(_)),
            "expected PathOutsideRoot, got {err:?}"
        );
    }

    #[test]
    fn file_browser_absolute_outside_root_rejected() {
        // Arrange
        let (mut browser, _root) = make_browser_with_root();

        // Act / Assert: an absolute path outside root is rejected.
        let err = browser.navigate(Path::new("/etc")).unwrap_err();
        assert!(
            matches!(err, FileBrowserError::PathOutsideRoot(_)),
            "expected PathOutsideRoot, got {err:?}"
        );
    }

    #[test]
    fn file_browser_list_entries_returns_entries() {
        // Arrange
        let (browser, _root) = make_browser_with_root();

        // Act
        let entries = browser.list_entries();

        // Assert
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        assert!(names.contains(&"hello.txt"));
        assert!(names.contains(&"subdir"));
        assert!(entries.iter().any(|e| e.name == "subdir" && e.is_dir));
    }

    #[test]
    fn file_browser_hidden_files_filtered_by_default() {
        // Arrange
        let (mut browser, root) = make_browser_with_root();
        fs::write(root.join(".hidden"), "secret").expect("write hidden file");

        // Act
        let entries = browser.list_entries();
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();

        // Assert: hidden file not shown by default.
        assert!(!names.contains(&".hidden"));

        // Act: show hidden.
        browser.toggle_hidden();
        let entries = browser.list_entries();
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        assert!(names.contains(&".hidden"));
    }

    #[test]
    fn file_browser_error_display_variants() {
        // Arrange / Act / Assert
        assert!(
            format!("{}", FileBrowserError::PathTraversal("../x".to_string()))
                .contains("path traversal detected")
        );
        assert!(
            format!("{}", FileBrowserError::PathOutsideRoot("/etc".to_string()))
                .contains("path outside root")
        );
        assert_eq!(
            format!("{}", FileBrowserError::NotFound("x".to_string())),
            "not found: x"
        );
        assert!(
            format!("{}", FileBrowserError::NotADirectory("x".to_string()))
                .contains("not a directory")
        );
        assert!(format!("{}", FileBrowserError::Io("nope".to_string())).contains("io error"));
    }
}
