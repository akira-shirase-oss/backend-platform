//! Local filesystem blob store for per-project object storage.
//!
//! Files are stored under `<root>/<project>/<storage_key>.bin` where `storage_key` is a
//! generated UUIDv7 (never caller-supplied paths), preventing path traversal by design.

use std::path::{Path, PathBuf};

use uuid::Uuid;

/// Local blob store rooted at `root`.
#[derive(Debug, Clone)]
pub struct BlobStore {
    root: PathBuf,
}

impl BlobStore {
    /// Creates a new blob store at `root` (directory created lazily on write).
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    fn path_for(&self, project: &str, storage_key: &str) -> Option<PathBuf> {
        // Strict allowlist: project slug + UUID storage key only.
        if !project
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
            || !storage_key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return None;
        }
        Some(self.root.join(project).join(format!("{storage_key}.bin")))
    }

    /// Writes `bytes` under a freshly generated storage key and returns the key.
    pub async fn put(&self, project: &str, bytes: &[u8]) -> std::io::Result<String> {
        let key = Uuid::now_v7().to_string();
        let Some(target) = self.path_for(project, &key) else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "invalid storage key or project",
            ));
        };
        if let Some(parent) = target.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        tokio::fs::write(&target, bytes).await?;
        Ok(key)
    }

    /// Reads the raw bytes for `(project, storage_key)`.
    pub async fn get(&self, project: &str, storage_key: &str) -> std::io::Result<Vec<u8>> {
        let Some(target) = self.path_for(project, storage_key) else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "invalid storage key or project",
            ));
        };
        tokio::fs::read(&target).await
    }

    /// Removes a stored blob if present.
    pub async fn delete(&self, project: &str, storage_key: &str) {
        if let Some(target) = self.path_for(project, storage_key) {
            let _ = tokio::fs::remove_file(&target).await;
        }
    }

    /// Root directory (for diagnostics/tests).
    pub fn root(&self) -> &Path {
        &self.root
    }
}
