//! Downloads an update into a folder of its own under the temp folder, with progress, within a size limit.

use std::path::{Path, PathBuf};

use tokio::io::AsyncWriteExt;
use url::Url;

/// Larger than any release file (the AppImage is ~120 MB), small enough that a broken feed cannot fill the disk.
pub const MAX_BYTES: u64 = 1024 * 1024 * 1024;

/// The folder updates download into: emptied before each download, so old ones never pile up.
pub fn folder() -> PathBuf {
    std::env::temp_dir().join("dissent-update")
}

/// Downloads `url` with `client` to `folder/name`, calling `progress(done, total)` after each chunk. A partial file
/// is removed on failure.
pub async fn fetch(
    client: &reqwest::Client,
    url: &Url,
    folder: &Path,
    name: &str,
    mut progress: impl FnMut(u64, Option<u64>),
) -> Result<PathBuf, String> {
    let _ = tokio::fs::remove_dir_all(folder).await;
    tokio::fs::create_dir_all(folder).await.map_err(|e| format!("Could not make a folder for the download: {e}"))?;
    let path = folder.join(name);
    let result = write(client, url, &path, &mut progress).await;
    if result.is_err() {
        let _ = tokio::fs::remove_file(&path).await;
    }
    result.map(|()| path)
}

async fn write(client: &reqwest::Client, url: &Url, path: &Path, progress: &mut impl FnMut(u64, Option<u64>)) -> Result<(), String> {
    let fail = |e: reqwest::Error| format!("The download failed: {e}");
    let mut response = client.get(url.clone()).send().await.map_err(fail)?.error_for_status().map_err(fail)?;
    let total = response.content_length();
    if total.is_some_and(|t| t > MAX_BYTES) {
        return Err("The download is larger than any release of Dissent.".into());
    }
    let mut file = tokio::fs::File::create(path).await.map_err(|e| format!("Could not save the download: {e}"))?;
    let mut done = 0u64;
    progress(0, total);
    while let Some(chunk) = response.chunk().await.map_err(fail)? {
        done += chunk.len() as u64;
        if done > MAX_BYTES {
            return Err("The download is larger than any release of Dissent.".into());
        }
        file.write_all(&chunk).await.map_err(|e| format!("Could not save the download: {e}"))?;
        progress(done, total);
    }
    if total.is_some_and(|t| t != done) {
        return Err("The download ended early.".into());
    }
    file.sync_all().await.map_err(|e| format!("Could not save the download: {e}"))?;
    Ok(())
}
