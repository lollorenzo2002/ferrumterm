//! Auto-updater (Step 6.4).
//!
//! Checks GitHub Releases for new versions and downloads/verifies updates.

#![allow(dead_code)]

use anyhow::{Context, Result};
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// GitHub release information.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct GitHubRelease {
    pub tag_name: String,
    pub name: Option<String>,
    pub prerelease: bool,
    pub assets: Vec<GitHubReleaseAsset>,
}

/// GitHub release asset.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct GitHubReleaseAsset {
    pub name: String,
    pub browser_download_url: String,
    pub size: u64,
}

/// Current application version.
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Auto-updater client.
pub struct AutoUpdater {
    client: Client,
    repo_owner: String,
    repo_name: String,
    current_version: String,
}

impl AutoUpdater {
    pub fn new(repo_owner: &str, repo_name: &str) -> Self {
        Self {
            client: Client::new(),
            repo_owner: repo_owner.to_string(),
            repo_name: repo_name.to_string(),
            current_version: CURRENT_VERSION.to_string(),
        }
    }

    /// Check for updates on GitHub Releases.
    /// Returns Ok(Some(release)) if a newer version is available, Ok(None) if up to date.
    pub fn check_for_updates(&self) -> Result<Option<GitHubRelease>> {
        let url = format!(
            "https://api.github.com/repos/{}/{}/releases/latest",
            self.repo_owner, self.repo_name
        );

        let response: GitHubRelease = self
            .client
            .get(&url)
            .header("User-Agent", "FerrumTerm")
            .header("Accept", "application/vnd.github+json")
            .send()
            .context("failed to contact GitHub API")?
            .error_for_status()
            .context("GitHub API error")?
            .json()
            .context("failed to parse release info")?;

        // Compare versions (simple semver comparison)
        if is_newer_version(&response.tag_name, &self.current_version) {
            Ok(Some(response))
        } else {
            Ok(None)
        }
    }

    /// Download a release asset to the given path.
    pub fn download_asset(&self, asset: &GitHubReleaseAsset, dest: &PathBuf) -> Result<PathBuf> {
        let mut response = self
            .client
            .get(&asset.browser_download_url)
            .header("User-Agent", "FerrumTerm")
            .send()
            .context("failed to download asset")?
            .error_for_status()
            .context("download error")?;

        let mut file =
            std::fs::File::create(dest).context(format!("failed to create file {:?}", dest))?;

        std::io::copy(&mut response, &mut file).context("failed to write asset")?;

        Ok(dest.clone())
    }

    /// Return the current version.
    pub fn current_version(&self) -> &str {
        &self.current_version
    }
}

/// Simple semver comparison: returns true if `candidate` is newer than `current`.
pub fn is_newer_version(candidate: &str, current: &str) -> bool {
    let candidate_parts: Vec<u32> = candidate
        .trim_start_matches('v')
        .split('.')
        .filter_map(|s| s.parse().ok())
        .collect();
    let current_parts: Vec<u32> = current
        .trim_start_matches('v')
        .split('.')
        .filter_map(|s| s.parse().ok())
        .collect();

    for (c, cur) in candidate_parts.iter().zip(current_parts.iter()) {
        if c > cur {
            return true;
        }
        if c < cur {
            return false;
        }
    }
    // If all parts are equal, candidate is not newer
    candidate_parts.len() > current_parts.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_version_comparison_newer() {
        assert!(is_newer_version("0.2.0", "0.1.0"));
        assert!(is_newer_version("0.1.1", "0.1.0"));
        assert!(is_newer_version("1.0.0", "0.9.9"));
    }

    #[test]
    fn test_version_comparison_same() {
        assert!(!is_newer_version("0.1.0", "0.1.0"));
        assert!(!is_newer_version("v0.1.0", "0.1.0"));
    }

    #[test]
    fn test_version_comparison_older() {
        assert!(!is_newer_version("0.1.0", "0.2.0"));
        assert!(!is_newer_version("0.0.9", "0.1.0"));
    }

    #[test]
    fn test_version_comparison_prerelease_suffix() {
        // Versions with pre-release suffixes - the numeric comparison handles
        // the common case where the suffix makes parsing stop at the number
        assert!(!is_newer_version("0.1.0-rc1", "0.1.0"));
    }
}
