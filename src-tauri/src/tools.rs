use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

use crate::error::ApiError;
use crate::http;
use crate::logic;
use crate::paths;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolInfo {
    pub id: String,
    pub name: String,
    pub installed: bool,
    pub version: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolsStatus {
    pub ready: bool,
    pub ytdlp_version: Option<String>,
    pub tools: Vec<ToolInfo>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ToolsProgress {
    name: String,
    percent: Option<f64>,
    status: String,
}

#[derive(Debug, Deserialize)]
struct Release {
    assets: Vec<Asset>,
}

#[derive(Debug, Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    digest: Option<String>,
}

#[tauri::command]
pub async fn tools_status() -> Result<ToolsStatus, ApiError> {
    tauri::async_runtime::spawn_blocking(status_blocking)
        .await
        .map_err(|err| ApiError::msg(format!("Could not read tools: {err}")))?
}

#[tauri::command]
pub async fn install_tools(app: AppHandle, force: bool) -> Result<ToolsStatus, ApiError> {
    tauri::async_runtime::spawn_blocking(move || install_blocking(&app, force))
        .await
        .map_err(|err| ApiError::msg(format!("Setup stopped: {err}")))?
}

fn status_blocking() -> Result<ToolsStatus, ApiError> {
    let ytdlp = version_of("yt-dlp", &["--version"]);
    let ffmpeg = version_of("ffmpeg", &["-version"]);
    let qjs = qjs_version();
    let deno = version_of("deno", &["--version"]);
    let js_installed = qjs.is_some() || deno.is_some();
    let js_version = qjs.clone().or(deno);
    let js_name = if qjs.is_some() {
        "QuickJS"
    } else {
        "JavaScript runtime"
    };
    let tools = vec![
        ToolInfo {
            id: "yt-dlp".into(),
            name: "yt-dlp".into(),
            installed: ytdlp.is_some(),
            version: ytdlp.clone(),
        },
        ToolInfo {
            id: "ffmpeg".into(),
            name: "ffmpeg".into(),
            installed: ffmpeg.is_some(),
            version: ffmpeg,
        },
        ToolInfo {
            id: "js".into(),
            name: js_name.into(),
            installed: js_installed,
            version: js_version,
        },
    ];
    let ready = tools.iter().all(|tool| tool.installed);
    Ok(ToolsStatus {
        ready,
        ytdlp_version: ytdlp,
        tools,
    })
}

fn qjs_version() -> Option<String> {
    let path = paths::tool_path("qjs").ok()?;
    if !path.is_file() {
        return None;
    }
    let output = Command::new(path)
        .arg("--help")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .ok()?;
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    if !text.to_ascii_lowercase().contains("quickjs") && !output.status.success() {
        return None;
    }
    Some(
        text.lines()
            .map(str::trim)
            .find(|line| line.to_ascii_lowercase().contains("quickjs"))
            .unwrap_or("QuickJS")
            .to_string(),
    )
}

pub(crate) fn version_of(name: &str, args: &[&str]) -> Option<String> {
    let path = paths::tool_path(name).ok()?;
    if !path.is_file() {
        return None;
    }
    let output = Command::new(&path)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .ok()?;
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    if !output.status.success() {
        return None;
    }
    let line = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("installed");
    Some(line.to_string())
}

fn install_blocking(app: &AppHandle, force: bool) -> Result<ToolsStatus, ApiError> {
    let bin = paths::bin_dir()?;
    if force {
        for name in ["yt-dlp", "ffmpeg", "ffprobe", "qjs", "deno"] {
            let _ = std::fs::remove_file(bin.join(paths::exe(name)));
        }
    }
    let client = http::client()?;
    if version_of("yt-dlp", &["--version"]).is_none() {
        install_ytdlp(app, &client)?;
    } else {
        emit(app, "yt-dlp", Some(100.0), "Already installed");
    }
    if version_of("ffmpeg", &["-version"]).is_none() {
        install_ffmpeg(app, &client)?;
    } else {
        emit(app, "ffmpeg", Some(100.0), "Already installed");
    }
    let js_ok = qjs_version().is_some() || version_of("deno", &["--version"]).is_some();
    if !js_ok {
        install_javascript(app, &client)?;
    } else {
        emit(app, "js", Some(100.0), "Already installed");
    }
    status_blocking()
}

fn install_ytdlp(app: &AppHandle, client: &Client) -> Result<(), ApiError> {
    emit(app, "yt-dlp", None, "Looking up the latest yt-dlp release…");
    let release = latest_release(client, "yt-dlp/yt-dlp")?;
    let asset_name = ytdlp_asset_name()?;
    let asset = find_asset(&release, asset_name)?;
    let sums = find_asset(&release, "SHA2-512SUMS")?;
    let sums_text = client
        .get(&sums.browser_download_url)
        .send()?
        .error_for_status()?
        .text()?;
    let expected = logic::hash_for_name(&sums_text, asset_name).ok_or_else(|| {
        ApiError::msg("yt-dlp checksum file has no entry for this platform. Refusing to install.")
    })?;
    let tmp = paths::tmp_dir()?.join(asset_name);
    download_verified(
        app,
        client,
        "yt-dlp",
        &asset.browser_download_url,
        &tmp,
        &expected,
        Check::Sha512,
    )?;
    if let Some(digest) = &asset.digest {
        let sha = http::parse_github_digest(digest)?;
        http::require_sha256(&tmp, &sha)?;
    }
    install_binary(&tmp, &paths::tool_path("yt-dlp")?)?;
    emit(app, "yt-dlp", Some(100.0), "yt-dlp installed");
    Ok(())
}

fn install_ffmpeg(app: &AppHandle, client: &Client) -> Result<(), ApiError> {
    emit(app, "ffmpeg", None, "Looking up an ffmpeg build…");
    if std::env::consts::OS == "macos" {
        return install_ffmpeg_macos(app, client);
    }
    let release = latest_release(client, "yt-dlp/FFmpeg-Builds")?;
    let asset_name = ffmpeg_asset_name()?;
    let asset = find_asset(&release, asset_name)?;
    let expected =
        http::parse_github_digest(asset.digest.as_deref().ok_or_else(|| {
            ApiError::msg("ffmpeg release has no checksum. Refusing to install.")
        })?)?;
    if let Ok(sums) = find_asset(&release, "checksums.sha256") {
        let text = client
            .get(&sums.browser_download_url)
            .send()?
            .error_for_status()?
            .text()?;
        if let Some(line) = logic::hash_for_name(&text, asset_name) {
            if line != expected {
                return Err(ApiError::msg(
                    "ffmpeg checksums disagree. Refusing to install.",
                ));
            }
        }
    }
    let tmp = paths::tmp_dir()?.join(asset_name);
    download_verified(
        app,
        client,
        "ffmpeg",
        &asset.browser_download_url,
        &tmp,
        &expected,
        Check::Sha256,
    )?;
    let found = extract_bins(&tmp, &paths::bin_dir()?)?;
    let _ = std::fs::remove_file(&tmp);
    if !found {
        return Err(ApiError::msg("The ffmpeg archive did not contain ffmpeg."));
    }
    emit(app, "ffmpeg", Some(100.0), "ffmpeg installed");
    Ok(())
}

fn install_ffmpeg_macos(app: &AppHandle, client: &Client) -> Result<(), ApiError> {
    for kind in ["ffmpeg.zip", "ffprobe.zip"] {
        let (zip_url, sum_url) = martin_urls(kind)?;
        let sums = client.get(&sum_url).send()?.error_for_status()?.text()?;
        let filename = zip_url.rsplit('/').next().unwrap_or(kind);
        let expected = logic::hash_for_name(&sums, filename).ok_or_else(|| {
            ApiError::msg("ffmpeg checksum file was unreadable. Refusing to install.")
        })?;
        let tmp = paths::tmp_dir()?.join(filename);
        download_verified(
            app,
            client,
            "ffmpeg",
            &zip_url,
            &tmp,
            &expected,
            Check::Sha256,
        )?;
        let found = extract_bins(&tmp, &paths::bin_dir()?)?;
        let _ = std::fs::remove_file(&tmp);
        if kind.starts_with("ffmpeg") && !found {
            return Err(ApiError::msg("The ffmpeg archive did not contain ffmpeg."));
        }
    }
    emit(app, "ffmpeg", Some(100.0), "ffmpeg installed");
    Ok(())
}

fn install_javascript(app: &AppHandle, client: &Client) -> Result<(), ApiError> {
    if let Some(asset_name) = qjs_asset_name() {
        match install_qjs(app, client, asset_name) {
            Ok(()) => return Ok(()),
            Err(err) => {
                emit(
                    app,
                    "js",
                    None,
                    &format!("QuickJS failed ({}). Trying Deno…", err.message),
                );
            }
        }
    }
    install_deno(app, client)
}

fn install_qjs(app: &AppHandle, client: &Client, asset_name: &str) -> Result<(), ApiError> {
    emit(app, "js", None, "Looking up QuickJS…");
    let release = latest_release(client, "quickjs-ng/quickjs")?;
    let asset = find_asset(&release, asset_name)?;
    let expected =
        http::parse_github_digest(asset.digest.as_deref().ok_or_else(|| {
            ApiError::msg("QuickJS release has no checksum. Refusing to install.")
        })?)?;
    let tmp = paths::tmp_dir()?.join(asset_name);
    download_verified(
        app,
        client,
        "js",
        &asset.browser_download_url,
        &tmp,
        &expected,
        Check::Sha256,
    )?;
    install_binary(&tmp, &paths::tool_path("qjs")?)?;
    if qjs_version().is_none() {
        let _ = std::fs::remove_file(paths::tool_path("qjs")?);
        return Err(ApiError::msg("QuickJS did not run after install."));
    }
    emit(app, "js", Some(100.0), "QuickJS installed");
    Ok(())
}

fn install_deno(app: &AppHandle, client: &Client) -> Result<(), ApiError> {
    emit(app, "js", None, "Looking up Deno…");
    let release = latest_release(client, "denoland/deno")?;
    let asset_name = deno_asset_name()?;
    let asset = find_asset(&release, asset_name)?;
    let expected = http::parse_github_digest(
        asset
            .digest
            .as_deref()
            .ok_or_else(|| ApiError::msg("Deno release has no checksum. Refusing to install."))?,
    )?;
    let tmp = paths::tmp_dir()?.join(asset_name);
    download_verified(
        app,
        client,
        "js",
        &asset.browser_download_url,
        &tmp,
        &expected,
        Check::Sha256,
    )?;
    let found = extract_bins(&tmp, &paths::bin_dir()?)?;
    let _ = std::fs::remove_file(&tmp);
    if !found {
        return Err(ApiError::msg("The Deno archive did not contain deno."));
    }
    emit(app, "js", Some(100.0), "Deno installed");
    Ok(())
}

enum Check {
    Sha256,
    Sha512,
}

fn download_verified(
    app: &AppHandle,
    client: &Client,
    id: &str,
    url: &str,
    dest: &Path,
    expected: &str,
    check: Check,
) -> Result<(), ApiError> {
    let label = match id {
        "yt-dlp" => "yt-dlp",
        "ffmpeg" => "ffmpeg",
        _ => "JavaScript runtime",
    };
    http::download_file(client, url, dest, |got, total| {
        let percent = total.map(|size| {
            if size == 0 {
                0.0
            } else {
                (got as f64 / size as f64) * 100.0
            }
        });
        let status = match total {
            Some(size) if size > 0 => {
                format!("Downloading {label}… {}%", percent.unwrap_or(0.0) as u32)
            }
            _ => format!("Downloading {label}…"),
        };
        emit(app, id, percent, &status);
    })?;
    emit(app, id, None, &format!("Checking {label}…"));
    match check {
        Check::Sha256 => http::require_sha256(dest, expected)?,
        Check::Sha512 => http::require_sha512(dest, expected)?,
    }
    Ok(())
}

fn install_binary(tmp: &Path, dest: &Path) -> Result<(), ApiError> {
    if dest.exists() {
        let _ = std::fs::remove_file(dest);
    }
    std::fs::rename(tmp, dest).or_else(|_| {
        std::fs::copy(tmp, dest)?;
        std::fs::remove_file(tmp)?;
        Ok::<(), std::io::Error>(())
    })?;
    make_executable(dest)
}

fn latest_release(client: &Client, repo: &str) -> Result<Release, ApiError> {
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    Ok(client
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .send()?
        .error_for_status()?
        .json()?)
}

fn find_asset<'a>(release: &'a Release, name: &str) -> Result<&'a Asset, ApiError> {
    release
        .assets
        .iter()
        .find(|asset| asset.name == name)
        .ok_or_else(|| ApiError::msg(format!("The release has no {name} file.")))
}

fn ytdlp_asset_name() -> Result<&'static str, ApiError> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => Ok("yt-dlp_linux"),
        ("linux", "aarch64") => Ok("yt-dlp_linux_aarch64"),
        ("macos", "x86_64" | "aarch64") => Ok("yt-dlp_macos"),
        ("windows", "x86_64") => Ok("yt-dlp.exe"),
        ("windows", "aarch64") => Ok("yt-dlp_arm64.exe"),
        (os, arch) => Err(ApiError::msg(format!("No yt-dlp build for {os} {arch}."))),
    }
}

fn ffmpeg_asset_name() -> Result<&'static str, ApiError> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => Ok("ffmpeg-master-latest-linux64-gpl.tar.xz"),
        ("linux", "aarch64") => Ok("ffmpeg-master-latest-linuxarm64-gpl.tar.xz"),
        ("windows", "x86_64") => Ok("ffmpeg-master-latest-win64-gpl.zip"),
        ("windows", "aarch64") => Ok("ffmpeg-master-latest-winarm64-gpl.zip"),
        (os, arch) => Err(ApiError::msg(format!("No ffmpeg build for {os} {arch}."))),
    }
}

fn qjs_asset_name() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => Some("qjs-linux-x86_64"),
        ("linux", "aarch64") => Some("qjs-linux-aarch64"),
        ("macos", "aarch64") => Some("qjs-darwin-arm64"),
        ("macos", "x86_64") => Some("qjs-darwin-x86_64"),
        ("windows", "x86_64") => Some("qjs-windows-x86_64.exe"),
        _ => None,
    }
}

fn deno_asset_name() -> Result<&'static str, ApiError> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => Ok("deno-x86_64-unknown-linux-gnu.zip"),
        ("linux", "aarch64") => Ok("deno-aarch64-unknown-linux-gnu.zip"),
        ("macos", "aarch64") => Ok("deno-aarch64-apple-darwin.zip"),
        ("macos", "x86_64") => Ok("deno-x86_64-apple-darwin.zip"),
        ("windows", "x86_64") => Ok("deno-x86_64-pc-windows-msvc.zip"),
        ("windows", "aarch64") => Ok("deno-aarch64-pc-windows-msvc.zip"),
        (os, arch) => Err(ApiError::msg(format!(
            "No JavaScript runtime build for {os} {arch}."
        ))),
    }
}

fn martin_urls(kind: &str) -> Result<(String, String), ApiError> {
    let arch = match std::env::consts::ARCH {
        "aarch64" | "arm64" => "arm64",
        "x86_64" => "amd64",
        other => {
            return Err(ApiError::msg(format!(
                "Unsupported macOS architecture: {other}"
            )))
        }
    };
    let start =
        format!("https://ffmpeg.martin-riedl.de/redirect/latest/macos/{arch}/release/{kind}");
    let client = http::client_no_redirect()?;
    let response = client.get(&start).send()?;
    if !response.status().is_redirection() {
        return Err(ApiError::msg(
            "ffmpeg download did not publish a checksumed file.",
        ));
    }
    let location = response
        .headers()
        .get(reqwest::header::LOCATION)
        .and_then(|value| value.to_str().ok())
        .ok_or_else(|| ApiError::msg("ffmpeg download did not publish a location."))?;
    let zip_url = if location.starts_with("http") {
        location.to_string()
    } else {
        format!("https://ffmpeg.martin-riedl.de{location}")
    };
    let sum_url = format!("{zip_url}.sha256");
    Ok((zip_url, sum_url))
}

fn extract_bins(archive: &Path, dest: &Path) -> Result<bool, ApiError> {
    let name = archive
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("");
    if name.ends_with(".tar.xz") {
        extract_tar_xz(archive, dest)
    } else if name.ends_with(".zip") {
        extract_zip(archive, dest)
    } else {
        Err(ApiError::msg("Unknown archive type."))
    }
}

fn wanted_name(name: &str) -> bool {
    matches!(
        name,
        "ffmpeg" | "ffprobe" | "ffmpeg.exe" | "ffprobe.exe" | "deno" | "deno.exe"
    )
}

fn extract_zip(archive: &Path, dest: &Path) -> Result<bool, ApiError> {
    let file = std::fs::File::open(archive)?;
    let mut zip = zip::ZipArchive::new(file).map_err(|err| ApiError::msg(err.to_string()))?;
    let mut found = false;
    for index in 0..zip.len() {
        let mut entry = zip
            .by_index(index)
            .map_err(|err| ApiError::msg(err.to_string()))?;
        if entry.is_dir() {
            continue;
        }
        let Some(path) = entry.enclosed_name().map(PathBuf::from) else {
            continue;
        };
        let Some(fname) = path.file_name().and_then(|value| value.to_str()) else {
            continue;
        };
        if !wanted_name(fname) {
            continue;
        }
        let out = dest.join(fname);
        let mut outfile = std::fs::File::create(&out)?;
        std::io::copy(&mut entry, &mut outfile)?;
        outfile.flush()?;
        make_executable(&out)?;
        found = true;
    }
    Ok(found)
}

fn extract_tar_xz(archive: &Path, dest: &Path) -> Result<bool, ApiError> {
    let file = std::fs::File::open(archive)?;
    let decoder = xz2::read::XzDecoder::new(file);
    let mut tar = tar::Archive::new(decoder);
    let mut found = false;
    for entry in tar.entries()? {
        let mut entry = entry?;
        let path = entry.path()?.into_owned();
        if path
            .components()
            .any(|component| matches!(component, std::path::Component::ParentDir))
        {
            continue;
        }
        let Some(fname) = path.file_name().and_then(|value| value.to_str()) else {
            continue;
        };
        if !wanted_name(fname) {
            continue;
        }
        let out = dest.join(fname);
        entry.unpack(&out)?;
        make_executable(&out)?;
        found = true;
    }
    Ok(found)
}

fn emit(app: &AppHandle, name: &str, percent: Option<f64>, status: &str) {
    let _ = app.emit(
        "tools-progress",
        ToolsProgress {
            name: name.to_string(),
            percent,
            status: status.to_string(),
        },
    );
}

#[cfg(unix)]
fn make_executable(path: &Path) -> Result<(), ApiError> {
    use std::os::unix::fs::PermissionsExt;
    let mut permissions = std::fs::metadata(path)?.permissions();
    permissions.set_mode(0o755);
    std::fs::set_permissions(path, permissions)?;
    Ok(())
}

#[cfg(windows)]
fn make_executable(_path: &Path) -> Result<(), ApiError> {
    Ok(())
}
