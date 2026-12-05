use std::io::{Read, Write};
use std::path::Path;
use std::time::Duration;

use reqwest::blocking::Client;
use reqwest::redirect::Policy;
use sha2::{Digest, Sha256, Sha512};

use crate::error::ApiError;

pub const USER_AGENT: &str = "Get/0.1 (desktop video downloader)";

pub fn client() -> Result<Client, ApiError> {
    Ok(Client::builder()
        .user_agent(USER_AGENT)
        .timeout(Duration::from_secs(900))
        .redirect(Policy::limited(10))
        .build()?)
}

pub fn client_no_redirect() -> Result<Client, ApiError> {
    Ok(Client::builder()
        .user_agent(USER_AGENT)
        .timeout(Duration::from_secs(60))
        .redirect(Policy::none())
        .build()?)
}

pub fn download_file(
    client: &Client,
    url: &str,
    dest: &Path,
    mut on_progress: impl FnMut(u64, Option<u64>),
) -> Result<(), ApiError> {
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut response = client.get(url).send()?.error_for_status()?;
    let total = response.content_length();
    let mut file = std::fs::File::create(dest)?;
    let mut got = 0u64;
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = response.read(&mut buf)?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n])?;
        got += n as u64;
        on_progress(got, total);
    }
    file.flush()?;
    Ok(())
}

pub fn sha256_file(path: &Path) -> Result<String, ApiError> {
    hash_file(path, Sha256::new())
}

pub fn sha512_file(path: &Path) -> Result<String, ApiError> {
    hash_file(path, Sha512::new())
}

fn hash_file<D: Digest>(path: &Path, mut hasher: D) -> Result<String, ApiError> {
    let mut file = std::fs::File::open(path)?;
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

pub fn parse_github_digest(digest: &str) -> Result<String, ApiError> {
    let (algo, hexsum) = digest
        .split_once(':')
        .ok_or_else(|| ApiError::msg("Release asset has no checksum. Refusing to install."))?;
    if algo != "sha256" {
        return Err(ApiError::msg(format!(
            "Unexpected checksum type {algo}. Refusing to install."
        )));
    }
    let hexsum = hexsum.trim().to_ascii_lowercase();
    if hexsum.len() != 64 || !hexsum.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(ApiError::msg(
            "Release checksum was unreadable. Refusing to install.",
        ));
    }
    Ok(hexsum)
}

pub fn require_sha256(path: &Path, expected: &str) -> Result<(), ApiError> {
    let actual = sha256_file(path)?;
    if actual != expected.to_ascii_lowercase() {
        let _ = std::fs::remove_file(path);
        return Err(ApiError::msg(
            "Download corrupted. Check the network and retry.",
        ));
    }
    Ok(())
}

pub fn require_sha512(path: &Path, expected: &str) -> Result<(), ApiError> {
    let actual = sha512_file(path)?;
    if actual != expected.to_ascii_lowercase() {
        let _ = std::fs::remove_file(path);
        return Err(ApiError::msg(
            "Download corrupted. Check the network and retry.",
        ));
    }
    Ok(())
}
