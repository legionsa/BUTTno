use anyhow::{Context, Result, anyhow, bail};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::io::AsyncWriteExt;

pub const DEFAULT_MANIFEST_URL: &str =
    "https://raw.githubusercontent.com/legionsa/BUTTno/main/updates.json";

pub const VERSION: &str = "0.3.7";

pub fn current_version() -> &'static str {
    VERSION
}

pub fn platform_key() -> &'static str {
    if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else {
        "linux"
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateManifest {
    pub version: String,
    pub notes: String,
    pub pub_date: String,
    pub platforms: BTreeMap<String, UpdateAsset>,
    pub url: String,
    pub sha256: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateAsset {
    pub url: String,
    pub sha256: String,
    pub size: u64,
    pub name: String,
}

impl UpdateManifest {
    pub fn asset_for(&self, platform: &str) -> Option<UpdateAsset> {
        if let Some(asset) = self.platforms.get(platform)
            && !asset.url.trim().is_empty()
        {
            return Some(asset.clone());
        }
        if !self.url.trim().is_empty() {
            return Some(UpdateAsset {
                url: self.url.clone(),
                sha256: self.sha256.clone(),
                ..UpdateAsset::default()
            });
        }
        None
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
struct ParsedVersion {
    numbers: Vec<u64>,
    pre: Option<String>,
    post: Option<String>,
}

fn parse_version(version: &str) -> ParsedVersion {
    let trimmed = version.trim().trim_start_matches(['v', 'V']);
    let without_build = trimmed.split('+').next().unwrap_or("");
    let (main, pre) = match without_build.split_once('-') {
        Some((main, pre)) => (main, Some(pre.trim().to_ascii_lowercase())),
        None => (without_build, None),
    };
    let mut numbers = Vec::new();
    let mut post = None;
    for part in main.split('.') {
        let digits: String = part
            .chars()
            .take_while(|character| character.is_ascii_digit())
            .collect();
        let suffix = part[digits.len()..].trim();
        numbers.push(digits.parse::<u64>().unwrap_or(0));
        if !suffix.is_empty() {
            post = Some(suffix.to_ascii_lowercase());
        }
    }
    ParsedVersion {
        numbers,
        pre: pre.filter(|value| !value.is_empty()),
        post,
    }
}

pub fn is_newer(remote: &str, current: &str) -> bool {
    let remote = parse_version(remote);
    let current = parse_version(current);
    let length = remote.numbers.len().max(current.numbers.len());
    for index in 0..length {
        let left = remote.numbers.get(index).copied().unwrap_or(0);
        let right = current.numbers.get(index).copied().unwrap_or(0);
        if left != right {
            return left > right;
        }
    }
    let rank = |version: &ParsedVersion| {
        if version.pre.is_some() {
            0
        } else if version.post.is_some() {
            2
        } else {
            1
        }
    };
    let remote_rank = rank(&remote);
    let current_rank = rank(&current);
    if remote_rank != current_rank {
        return remote_rank > current_rank;
    }
    match (&remote.pre, &current.pre, &remote.post, &current.post) {
        (Some(left), Some(right), _, _) => left > right,
        (_, _, Some(left), Some(right)) => left > right,
        _ => false,
    }
}

pub async fn fetch_manifest(url: &str) -> Result<UpdateManifest> {
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(20))
        .build()
        .context("create update HTTP client")?;
    let response = client
        .get(url)
        .header("User-Agent", format!("BUTTno/{}", current_version()))
        .send()
        .await
        .context("fetch update manifest")?;
    if !response.status().is_success() {
        bail!("update manifest returned HTTP {}", response.status());
    }
    let text = response.text().await.context("read update manifest")?;
    let manifest: UpdateManifest =
        serde_json::from_str(&text).context("parse update manifest JSON")?;
    if manifest.version.trim().is_empty() {
        bail!("update manifest has no version");
    }
    Ok(manifest)
}

fn safe_file_name(asset: &UpdateAsset, url: &reqwest::Url, version: &str) -> String {
    let raw = if !asset.name.trim().is_empty() {
        asset.name.trim().to_string()
    } else {
        url.path_segments()
            .and_then(|mut segments| segments.next_back())
            .filter(|name| !name.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("BUTTno-{version}"))
    };
    raw.chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_') {
                character
            } else {
                '_'
            }
        })
        .collect()
}

pub async fn download_asset(asset: &UpdateAsset, version: &str) -> Result<PathBuf> {
    let directory = dirs::download_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("BUTTno Updates");
    download_asset_to(asset, version, &directory).await
}

pub async fn download_asset_to(
    asset: &UpdateAsset,
    version: &str,
    directory: &Path,
) -> Result<PathBuf> {
    let url = reqwest::Url::parse(asset.url.trim())
        .with_context(|| format!("invalid update URL: {}", asset.url))?;
    if !matches!(url.scheme(), "http" | "https") {
        bail!("update URL must use http or https");
    }
    tokio::fs::create_dir_all(directory)
        .await
        .context("create update download folder")?;
    let file_name = safe_file_name(asset, &url, version);
    let destination = directory.join(&file_name);
    let temp_path = directory.join(format!("{file_name}.part"));
    let _ = tokio::fs::remove_file(&temp_path).await;

    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .build()
        .context("create download HTTP client")?;
    let response = client
        .get(url)
        .header("User-Agent", format!("BUTTno/{}", current_version()))
        .send()
        .await
        .context("download update")?;
    if !response.status().is_success() {
        bail!("update download returned HTTP {}", response.status());
    }
    let mut file = tokio::fs::File::create(&temp_path)
        .await
        .context("create temporary update file")?;
    let mut hasher = Sha256::new();
    let mut downloaded = 0_u64;
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.context("read update download")?;
        downloaded += chunk.len() as u64;
        hasher.update(&chunk);
        file.write_all(&chunk)
            .await
            .context("write update download")?;
    }
    file.flush().await.context("flush update download")?;
    drop(file);

    let digest = format!("{:x}", hasher.finalize());
    let expected = asset.sha256.trim();
    if expected.is_empty() {
        let _ = tokio::fs::remove_file(&temp_path).await;
        bail!("update manifest has no SHA-256 checksum for this release");
    }
    if !digest.eq_ignore_ascii_case(expected) {
        let _ = tokio::fs::remove_file(&temp_path).await;
        bail!("SHA-256 checksum mismatch: expected {expected}, downloaded {digest}");
    }
    if asset.size > 0 && downloaded != asset.size {
        let _ = tokio::fs::remove_file(&temp_path).await;
        bail!(
            "download size mismatch: expected {} bytes, got {downloaded} bytes",
            asset.size
        );
    }
    tokio::fs::rename(&temp_path, &destination)
        .await
        .context("move update download into place")?;
    Ok(destination)
}

pub fn open_downloaded(path: &Path) -> Result<()> {
    if !path.exists() {
        return Err(anyhow!("downloaded update no longer exists"));
    }
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = std::process::Command::new("open");
        command.arg(path);
        command
    };
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut command = std::process::Command::new("cmd");
        command.args(["/C", "start", "", &path.to_string_lossy()]);
        command
    };
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let mut command = {
        let mut command = std::process::Command::new("xdg-open");
        command.arg(path);
        command
    };
    command.spawn().context("open downloaded update")?;
    Ok(())
}

#[cfg(test)]
pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn compares_versions_numerically() {
        assert!(is_newer("0.3.0", "0.2.0"));
        assert!(is_newer("0.10.0", "0.9.9"));
        assert!(is_newer("v1.0.0", "0.9.0"));
        assert!(!is_newer("0.2.0", "0.2.0"));
        assert!(!is_newer("0.1.9", "0.2.0"));
        assert!(!is_newer("0.2.0-beta", "0.2.0"));
        assert!(!is_newer("0.3.3a", "0.3.3a"));
        assert!(is_newer("0.3.4", "0.3.3a"));
        assert!(!is_newer("0.3.3", "0.3.3a"));
        assert!(is_newer("0.3.3a", "0.3.3"));
        assert!(is_newer("0.3.6h", "0.3.6b"));
        assert!(!is_newer("0.3.6b", "0.3.6h"));
        assert!(is_newer("0.3.6i", "0.3.6h"));
        assert!(is_newer("0.3.7", "0.3.6h"));
        assert!(is_newer("0.4.0", "0.3.6b"));
        assert!(is_newer("0.2.0", "0.2.0-beta"));
        assert!(!is_newer("0.3.7", "0.3.7"));
    }

    #[test]
    fn selects_platform_asset_with_legacy_fallback() {
        let manifest: UpdateManifest = serde_json::from_str(
            r#"{"version":"0.3.0","url":"https://example.com/fallback.dmg","sha256":"abc","platforms":{"macos":{"url":"https://example.com/mac.dmg","sha256":"def","size":12,"name":"BUTTno.dmg"}}}"#,
        )
        .expect("manifest");
        let mac = manifest.asset_for("macos").expect("mac asset");
        assert_eq!(mac.name, "BUTTno.dmg");
        assert_eq!(mac.sha256, "def");
        let windows = manifest.asset_for("windows").expect("fallback asset");
        assert_eq!(windows.url, "https://example.com/fallback.dmg");
    }

    #[tokio::test]
    async fn fetches_manifest_over_http() {
        let body = r#"{"version":"0.4.0","notes":"New things","platforms":{"macos":{"url":"https://example.com/app.dmg","sha256":"abc","size":5,"name":"app.dmg"}}}"#.to_string();
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let server_body = body.clone();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.expect("accept");
            let mut request = Vec::new();
            let mut buffer = [0_u8; 512];
            loop {
                let read = socket.read(&mut buffer).await.expect("read");
                request.extend_from_slice(&buffer[..read]);
                if request.windows(4).any(|window| window == b"\r\n\r\n") {
                    break;
                }
            }
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                server_body.len()
            );
            socket.write_all(response.as_bytes()).await.expect("write");
            socket
                .write_all(server_body.as_bytes())
                .await
                .expect("write body");
        });
        let manifest = fetch_manifest(&format!("http://127.0.0.1:{port}/updates.json"))
            .await
            .expect("manifest");
        assert_eq!(manifest.version, "0.4.0");
        assert_eq!(manifest.asset_for("macos").expect("asset").name, "app.dmg");
        assert!(is_newer(&manifest.version, current_version()));
        let _ = server.await;
    }

    #[tokio::test]
    async fn downloads_and_verifies_sha256() {
        let payload = b"buttno update payload".to_vec();
        let sha = sha256_hex(&payload);
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let body = payload.clone();
        let server = tokio::spawn(async move {
            for _ in 0..2 {
                let (mut socket, _) = listener.accept().await.expect("accept");
                let mut request = Vec::new();
                let mut buffer = [0_u8; 512];
                loop {
                    let read = socket.read(&mut buffer).await.expect("read");
                    request.extend_from_slice(&buffer[..read]);
                    if request.windows(4).any(|window| window == b"\r\n\r\n") {
                        break;
                    }
                }
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                socket.write_all(response.as_bytes()).await.expect("write");
                socket.write_all(&body).await.expect("write body");
            }
        });
        let dir = std::env::temp_dir().join(format!(
            "buttno-update-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let asset = UpdateAsset {
            url: format!("http://127.0.0.1:{port}/BUTTno-test.bin"),
            sha256: sha.clone(),
            size: payload.len() as u64,
            name: "BUTTno-test.bin".into(),
        };
        let path = download_asset_to(&asset, "0.3.0", &dir)
            .await
            .expect("download");
        assert_eq!(std::fs::read(&path).expect("read"), payload);
        let bad = UpdateAsset {
            sha256: "0".repeat(64),
            ..asset
        };
        let error = download_asset_to(&bad, "0.3.0", &dir)
            .await
            .expect_err("checksum mismatch");
        assert!(error.to_string().contains("SHA-256"));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = server.await;
    }
}
