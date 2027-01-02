//! 封面与音频文件的本地缓存。
//!
//! - 缓存目录：`$BOB_CACHE_DIR`，否则 `dirs::cache_dir()/bob`，否则临时目录。
//! - 音频：`<cache>/audio/<song_id>.mp3`
//! - 封面：`<cache>/covers/<fnv1a64(url)>.img`
//!
//! 只允许从 `*.music.126.net` 下载媒体，避免把任意 URL 当作代理目标。

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::source::error::SourceError;

pub const DEFAULT_USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
pub const REFERER: &str = "https://music.163.com/";

const MAX_AUDIO_BYTES: u64 = 160 * 1024 * 1024;
const MAX_COVER_BYTES: u64 = 16 * 1024 * 1024;
const MIN_AUDIO_BYTES: u64 = 1024;
const MIN_COVER_BYTES: u64 = 16;

/// FNV-1a 64 位哈希，用于稳定地把 URL 映射成文件名。
pub fn stable_hash(input: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in input.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

pub fn cache_root() -> PathBuf {
    if let Ok(dir) = std::env::var("BOB_CACHE_DIR")
        && !dir.trim().is_empty()
    {
        return PathBuf::from(dir);
    }
    dirs::cache_dir()
        .map(|dir| dir.join("bob"))
        .unwrap_or_else(|| std::env::temp_dir().join("bob-cache"))
}

pub fn audio_dir() -> PathBuf {
    cache_root().join("audio")
}

pub fn cover_dir() -> PathBuf {
    cache_root().join("covers")
}

pub fn audio_cache_path(song_id: u64) -> PathBuf {
    audio_dir().join(format!("{song_id}.mp3"))
}

pub fn cover_cache_path(url: &str) -> PathBuf {
    cover_dir().join(format!("{:016x}.img", stable_hash(url)))
}

pub fn has_at_least(path: &Path, min_bytes: u64) -> bool {
    std::fs::metadata(path)
        .map(|meta| meta.is_file() && meta.len() >= min_bytes)
        .unwrap_or(false)
}

/// 只允许 http/https 且主机为 `music.126.net` 或其子域名。
pub fn is_allowed_media_url(url: &str) -> bool {
    let Ok(parsed) = reqwest::Url::parse(url) else {
        return false;
    };
    if !matches!(parsed.scheme(), "http" | "https") {
        return false;
    }
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let host = host.to_ascii_lowercase();
    host == "music.126.net" || host.ends_with(".music.126.net")
}

async fn download_bytes(
    client: &reqwest::Client,
    url: &str,
    max_bytes: u64,
) -> Result<Vec<u8>, SourceError> {
    if !is_allowed_media_url(url) {
        return Err(SourceError::network(format!(
            "拒绝下载非网易云媒体地址: {url}"
        )));
    }

    let response = client
        .get(url)
        .header(reqwest::header::USER_AGENT, DEFAULT_USER_AGENT)
        .header(reqwest::header::REFERER, REFERER)
        .timeout(Duration::from_secs(120))
        .send()
        .await
        .map_err(|error| SourceError::network(format!("下载媒体失败: {error}")))?;

    if !response.status().is_success() {
        return Err(SourceError::network(format!(
            "下载媒体返回 HTTP {}",
            response.status()
        )));
    }

    if let Some(length) = response.content_length()
        && length > max_bytes
    {
        return Err(SourceError::network(format!("媒体文件过大: {length} 字节")));
    }

    let bytes = response
        .bytes()
        .await
        .map_err(|error| SourceError::network(format!("读取媒体数据失败: {error}")))?;

    if bytes.is_empty() {
        return Err(SourceError::network("媒体数据为空"));
    }
    if bytes.len() as u64 > max_bytes {
        return Err(SourceError::network(format!(
            "媒体文件过大: {} 字节",
            bytes.len()
        )));
    }
    Ok(bytes.to_vec())
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), SourceError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| SourceError::network(format!("创建缓存目录失败: {error}")))?;
    }
    let tmp_name = format!(
        "{}.{}.part",
        path.file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("bob"),
        std::process::id()
    );
    let tmp_path = path.with_file_name(tmp_name);
    std::fs::write(&tmp_path, bytes)
        .map_err(|error| SourceError::network(format!("写入缓存失败: {error}")))?;
    std::fs::rename(&tmp_path, path)
        .map_err(|error| SourceError::network(format!("提交缓存失败: {error}")))?;
    Ok(())
}

/// 下载并缓存歌曲音频，返回本地 MP3 路径。
pub async fn ensure_audio(
    client: &reqwest::Client,
    url: &str,
    song_id: u64,
) -> Result<PathBuf, SourceError> {
    let path = audio_cache_path(song_id);
    if has_at_least(&path, MIN_AUDIO_BYTES) {
        return Ok(path);
    }
    let bytes = download_bytes(client, url, MAX_AUDIO_BYTES).await?;
    if (bytes.len() as u64) < MIN_AUDIO_BYTES {
        return Err(SourceError::network(format!(
            "音频数据过短: {} 字节",
            bytes.len()
        )));
    }
    write_atomic(&path, &bytes)?;
    Ok(path)
}

/// 获取封面字节（优先磁盘缓存）。
pub async fn ensure_cover(client: &reqwest::Client, url: &str) -> Result<Vec<u8>, SourceError> {
    let path = cover_cache_path(url);
    if has_at_least(&path, MIN_COVER_BYTES)
        && let Ok(bytes) = std::fs::read(&path)
        && !bytes.is_empty()
    {
        return Ok(bytes);
    }
    let bytes = download_bytes(client, url, MAX_COVER_BYTES).await?;
    write_atomic(&path, &bytes)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_is_stable_and_distinct() {
        assert_eq!(
            stable_hash("https://p1.music.126.net/a.jpg"),
            stable_hash("https://p1.music.126.net/a.jpg")
        );
        assert_ne!(
            stable_hash("https://p1.music.126.net/a.jpg"),
            stable_hash("https://p1.music.126.net/b.jpg")
        );
        assert_eq!(stable_hash(""), 0xcbf2_9ce4_8422_2325);
    }

    #[test]
    fn allows_only_netease_media_hosts() {
        assert!(is_allowed_media_url("https://p1.music.126.net/abc.jpg"));
        assert!(is_allowed_media_url("http://m801.music.126.net/2027/x.mp3"));
        assert!(is_allowed_media_url("https://music.126.net/a"));
        assert!(!is_allowed_media_url(
            "https://p1.music.126.net.evil.com/a.jpg"
        ));
        assert!(!is_allowed_media_url(
            "https://evil.com/music.126.net/a.mp3"
        ));
        assert!(!is_allowed_media_url("file:///etc/passwd"));
        assert!(!is_allowed_media_url("ftp://m801.music.126.net/a.mp3"));
        assert!(!is_allowed_media_url(""));
    }

    #[test]
    fn audio_and_cover_paths_are_deterministic() {
        let audio = audio_cache_path(1330348068);
        assert!(audio.ends_with("1330348068.mp3"));
        let cover = cover_cache_path("https://p1.music.126.net/x.jpg");
        assert_eq!(cover, cover_cache_path("https://p1.music.126.net/x.jpg"));
        assert!(cover.extension().and_then(|e| e.to_str()) == Some("img"));
    }
}
