use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};

use crate::error::ApiError;
use crate::logic::{self, FormatOption};
use crate::paths;
use crate::tools;

const MAX_ACTIVE_QUEUE: usize = 10;

pub struct DownloadState {
    pub inner: Arc<Mutex<QueueInner>>,
}

impl Default for DownloadState {
    fn default() -> Self {
        Self {
            inner: Arc::new(Mutex::new(QueueInner::default())),
        }
    }
}

#[derive(Default)]
pub struct QueueInner {
    jobs: Vec<DownloadJob>,
    next_id: u64,
    active: Option<ActiveDownload>,
    worker_running: bool,
}

pub struct ActiveDownload {
    pub job_id: String,
    pub pid: u32,
    pub cancelled: Arc<AtomicBool>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadJob {
    pub id: String,
    pub url: String,
    pub format_id: String,
    pub title: String,
    pub status: String,
    pub percent: Option<f64>,
    pub speed: Option<String>,
    pub eta: Option<String>,
    pub path: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    #[serde(default)]
    pub save_dir: String,
    #[serde(default = "cookies_off")]
    pub cookies_mode: String,
    #[serde(default)]
    pub cookies_path: String,
    #[serde(default = "channel_stable")]
    pub ytdlp_channel: String,
    #[serde(default)]
    pub last_url: String,
}

fn cookies_off() -> String {
    "off".into()
}

fn channel_stable() -> String {
    "stable".into()
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            save_dir: String::new(),
            cookies_mode: cookies_off(),
            cookies_path: String::new(),
            ytdlp_channel: channel_stable(),
            last_url: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Probe {
    pub site: String,
    pub id: String,
    pub title: String,
    pub uploader: Option<String>,
    pub duration: Option<f64>,
    pub thumbnail: Option<String>,
    pub formats: Vec<FormatOption>,
    pub ffmpeg_present: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadResult {
    pub path: Option<String>,
    pub folder: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct DownloadProgress {
    job_id: String,
    percent: Option<f64>,
    speed: Option<String>,
    eta: Option<String>,
    status: String,
    line: String,
}

#[tauri::command]
pub async fn get_settings() -> Result<Settings, ApiError> {
    tauri::async_runtime::spawn_blocking(load_settings)
        .await
        .map_err(|err| ApiError::msg(format!("Could not read settings: {err}")))?
}

#[tauri::command]
pub async fn set_settings(settings: Settings) -> Result<Settings, ApiError> {
    tauri::async_runtime::spawn_blocking(move || save_settings(settings))
        .await
        .map_err(|err| ApiError::msg(format!("Could not save settings: {err}")))?
}

#[tauri::command]
pub async fn probe_url(url: String) -> Result<Probe, ApiError> {
    tauri::async_runtime::spawn_blocking(move || probe_blocking(url))
        .await
        .map_err(|err| ApiError::msg(format!("Lookup stopped: {err}")))?
}

#[tauri::command]
pub fn enqueue_download(
    app: AppHandle,
    state: State<'_, DownloadState>,
    url: String,
    format_id: String,
    title: String,
) -> Result<DownloadJob, ApiError> {
    logic::classify(&url)?;
    let inner = state.inner.clone();
    let job = {
        let mut q = lock(&inner);
        let unfinished = q
            .jobs
            .iter()
            .filter(|j| j.status == "queued" || j.status == "running")
            .count();
        if unfinished >= MAX_ACTIVE_QUEUE {
            return Err(ApiError::msg(format!(
                "Queue is full ({MAX_ACTIVE_QUEUE}). Wait for a download to finish."
            )));
        }
        q.next_id += 1;
        let job = DownloadJob {
            id: q.next_id.to_string(),
            url: url.trim().to_string(),
            format_id,
            title: if title.trim().is_empty() {
                "Download".into()
            } else {
                title
            },
            status: "queued".into(),
            percent: None,
            speed: None,
            eta: None,
            path: None,
            error: None,
        };
        q.jobs.push(job.clone());
        job
    };
    emit_queue(&app, &inner);
    kick_worker(app, inner);
    Ok(job)
}

#[tauri::command]
pub fn list_downloads(state: State<'_, DownloadState>) -> Result<Vec<DownloadJob>, ApiError> {
    Ok(lock(&state.inner).jobs.clone())
}

#[tauri::command]
pub fn cancel_download(
    app: AppHandle,
    state: State<'_, DownloadState>,
    job_id: String,
) -> Result<(), ApiError> {
    let inner = state.inner.clone();
    let mut q = lock(&inner);
    let Some(job) = q.jobs.iter_mut().find(|j| j.id == job_id) else {
        return Ok(());
    };
    match job.status.as_str() {
        "queued" => {
            job.status = "cancelled".into();
            drop(q);
            emit_queue(&app, &inner);
        }
        "running" => {
            if let Some(active) = q.active.as_ref() {
                if active.job_id == job_id {
                    active.cancelled.store(true, Ordering::SeqCst);
                    if active.pid != 0 {
                        signal_stop(active.pid);
                    }
                }
            }
        }
        _ => {}
    }
    Ok(())
}

#[tauri::command]
pub async fn update_ytdlp() -> Result<String, ApiError> {
    tauri::async_runtime::spawn_blocking(update_blocking)
        .await
        .map_err(|err| ApiError::msg(format!("Update stopped: {err}")))?
}

fn load_settings() -> Result<Settings, ApiError> {
    let path = paths::settings_path()?;
    let mut settings = if path.is_file() {
        let text = std::fs::read_to_string(path)?;
        serde_json::from_str(&text).unwrap_or_else(|_| Settings::default())
    } else {
        Settings::default()
    };
    if settings.save_dir.trim().is_empty() {
        settings.save_dir = paths::default_save_dir().to_string_lossy().to_string();
    }
    if !matches!(settings.cookies_mode.as_str(), "off" | "firefox" | "file") {
        settings.cookies_mode = cookies_off();
    }
    if !matches!(settings.ytdlp_channel.as_str(), "stable" | "nightly") {
        settings.ytdlp_channel = channel_stable();
    }
    Ok(settings)
}

fn save_settings(settings: Settings) -> Result<Settings, ApiError> {
    if !matches!(settings.cookies_mode.as_str(), "off" | "firefox" | "file") {
        return Err(ApiError::msg("Unknown cookies setting."));
    }
    if !matches!(settings.ytdlp_channel.as_str(), "stable" | "nightly") {
        return Err(ApiError::msg("Unknown update channel."));
    }
    let mut settings = settings;
    if settings.save_dir.trim().is_empty() {
        settings.save_dir = paths::default_save_dir().to_string_lossy().to_string();
    }
    let path = paths::settings_path()?;
    let json =
        serde_json::to_string_pretty(&settings).map_err(|err| ApiError::msg(err.to_string()))?;
    std::fs::write(path, json)?;
    Ok(settings)
}

fn probe_blocking(url: String) -> Result<Probe, ApiError> {
    let site = logic::classify(&url)?;
    let mut remembered = load_settings()?;
    remembered.last_url = url.clone();
    let _ = save_settings(remembered);
    let first = run_probe(&url, false)?;
    if first.code == 0 {
        return parse_probe(site, &first.stdout);
    }
    let first_log = join_log(&first.stderr, &first.stdout);
    if logic::wants_impersonation(site, &first_log) {
        let second = run_probe(&url, true)?;
        if second.code == 0 {
            return parse_probe(site, &second.stdout);
        }
        let second_log = join_log(&second.stderr, &second.stdout);
        let log = format!("{first_log}\n--- impersonation retry ---\n{second_log}");
        if logic::impersonation_unavailable(&second_log) {
            return Err(ApiError::new(logic::map_error(&first_log), log));
        }
        return Err(ApiError::new(logic::map_error(&log), log));
    }
    Err(ApiError::new(logic::map_error(&first_log), first_log))
}

struct Captured {
    code: i32,
    stdout: String,
    stderr: String,
}

fn run_probe(url: &str, impersonate: bool) -> Result<Captured, ApiError> {
    let mut args = vec!["-J".into(), "--no-download".into(), "--no-progress".into()];
    if impersonate {
        args.push("--impersonate".into());
        args.push("chrome-99".into());
    }
    args.push("--".into());
    args.push(url.to_string());
    let output = run_captured(&args, Duration::from_secs(180))?;
    Ok(Captured {
        code: output.status.code().unwrap_or(1),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    })
}

fn parse_probe(site: logic::Site, stdout: &str) -> Result<Probe, ApiError> {
    let json_text = logic::first_json_object(stdout)
        .ok_or_else(|| ApiError::new("yt-dlp did not return video details.", stdout.to_string()))?;
    let value: serde_json::Value = serde_json::from_str(json_text)
        .map_err(|err| ApiError::new(err.to_string(), stdout.to_string()))?;
    let ffmpeg_present = paths::tool_path("ffmpeg")?.is_file();
    let title = value
        .get("title")
        .and_then(|item| item.as_str())
        .unwrap_or("Untitled")
        .to_string();
    let id = value
        .get("id")
        .and_then(|item| item.as_str())
        .unwrap_or("")
        .to_string();
    let uploader = value
        .get("uploader")
        .and_then(|item| item.as_str())
        .or_else(|| value.get("channel").and_then(|item| item.as_str()))
        .map(str::to_string);
    let duration = value.get("duration").and_then(|item| item.as_f64());
    let thumbnail = value
        .get("thumbnail")
        .and_then(|item| item.as_str())
        .map(str::to_string);
    Ok(Probe {
        site: site.label().to_string(),
        id,
        title,
        uploader,
        duration,
        thumbnail,
        formats: logic::format_options(&value, ffmpeg_present),
        ffmpeg_present,
    })
}

fn kick_worker(app: AppHandle, inner: Arc<Mutex<QueueInner>>) {
    {
        let mut q = lock(&inner);
        if q.worker_running {
            return;
        }
        if !q.jobs.iter().any(|j| j.status == "queued") {
            return;
        }
        q.worker_running = true;
    }
    std::thread::spawn(move || {
        loop {
            let next = {
                let mut q = lock(&inner);
                match q.jobs.iter_mut().find(|j| j.status == "queued") {
                    Some(job) => {
                        job.status = "running".into();
                        Some((job.id.clone(), job.url.clone(), job.format_id.clone()))
                    }
                    None => {
                        q.worker_running = false;
                        None
                    }
                }
            };
            let Some((job_id, url, format_id)) = next else {
                break;
            };
            emit_queue(&app, &inner);
            let result = download_blocking(app.clone(), inner.clone(), job_id.clone(), url, format_id);
            {
                let mut q = lock(&inner);
                if let Some(job) = q.jobs.iter_mut().find(|j| j.id == job_id) {
                    match &result {
                        Ok(done) => {
                            job.status = "done".into();
                            job.path = done.path.clone().or_else(|| Some(done.folder.clone()));
                            job.percent = Some(100.0);
                            job.speed = None;
                            job.eta = None;
                            job.error = None;
                        }
                        Err(err) if err.cancelled => {
                            job.status = "cancelled".into();
                            job.error = None;
                        }
                        Err(err) => {
                            job.status = "failed".into();
                            job.error = Some(err.message.clone());
                        }
                    }
                }
                q.active = None;
            }
            emit_queue(&app, &inner);
        }
    });
}

fn emit_queue(app: &AppHandle, inner: &Mutex<QueueInner>) {
    let jobs = lock(inner).jobs.clone();
    let _ = app.emit("download-queue", jobs);
}

fn download_blocking(
    app: AppHandle,
    inner: Arc<Mutex<QueueInner>>,
    job_id: String,
    url: String,
    format_id: String,
) -> Result<DownloadResult, ApiError> {
    let site = logic::classify(&url)?;
    let settings = load_settings()?;
    let folder = settings.save_dir.clone();
    if folder.trim().is_empty() {
        return Err(ApiError::msg("Choose a folder to save the file."));
    }
    std::fs::create_dir_all(&folder)?;
    let ffmpeg = paths::tool_path("ffmpeg")?.is_file();
    let plan = logic::download_plan(&format_id, ffmpeg, site)?;
    let args = download_args(&plan, &folder, &url, false);
    let first = stream_download(&app, &inner, &job_id, &args)?;
    if first.cancelled {
        return Err(ApiError::cancelled(first.log));
    }
    if first.ok {
        return Ok(DownloadResult {
            path: first.path,
            folder,
        });
    }
    if logic::wants_impersonation(site, &first.log) {
        let retry_args = download_args(&plan, &folder, &url, true);
        let second = stream_download(&app, &inner, &job_id, &retry_args)?;
        if second.cancelled {
            return Err(ApiError::cancelled(second.log));
        }
        if second.ok {
            return Ok(DownloadResult {
                path: second.path,
                folder,
            });
        }
        let log = format!("{}\n--- impersonation retry ---\n{}", first.log, second.log);
        if logic::impersonation_unavailable(&second.log) {
            return Err(ApiError::new(logic::map_error(&first.log), log));
        }
        return Err(ApiError::new(logic::map_error(&log), log));
    }
    Err(ApiError::new(logic::map_error(&first.log), first.log))
}

fn download_args(
    plan: &logic::DownloadPlan,
    folder: &str,
    url: &str,
    impersonate: bool,
) -> Vec<String> {
    let mut args = vec![
        "-f".into(),
        plan.selector.clone(),
        "-P".into(),
        folder.to_string(),
        "-o".into(),
        "%(title)s [%(id)s].%(ext)s".into(),
        "--print".into(),
        "after_move:GET_FILE:%(filepath)s".into(),
    ];
    if plan.embed_metadata {
        args.push("--embed-metadata".into());
    }
    if plan.merge_mp4 {
        args.push("--merge-output-format".into());
        args.push("mp4".into());
    }
    if plan.extract_audio {
        args.push("-x".into());
        args.push("--audio-format".into());
        args.push("m4a".into());
    }
    if impersonate {
        args.push("--impersonate".into());
        args.push("chrome-99".into());
    }
    args.push("--".into());
    args.push(url.to_string());
    args
}

struct StreamEnd {
    ok: bool,
    cancelled: bool,
    path: Option<String>,
    log: String,
}

fn stream_download(
    app: &AppHandle,
    inner: &Arc<Mutex<QueueInner>>,
    job_id: &str,
    args: &[String],
) -> Result<StreamEnd, ApiError> {
    let mut cmd = ytdlp_command(args)?;
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    prepare_group(&mut cmd);
    let mut child = cmd
        .spawn()
        .map_err(|err| ApiError::msg(format!("Could not start yt-dlp: {err}")))?;
    let pid = child.id();
    let cancelled = Arc::new(AtomicBool::new(false));
    {
        let mut q = lock(inner);
        q.active = Some(ActiveDownload {
            job_id: job_id.to_string(),
            pid,
            cancelled: cancelled.clone(),
        });
    }
    if cancelled.load(Ordering::SeqCst) {
        signal_stop(pid);
    }

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let log: Arc<Mutex<String>> = Arc::new(Mutex::new(String::new()));
    let saved: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    // stdout/stderr both emit; keep last % so non-progress lines do not wipe the bar
    let last: Arc<Mutex<logic::ProgressSnap>> = Arc::new(Mutex::new(logic::ProgressSnap {
        percent: None,
        speed: None,
        eta: None,
    }));

    let job_id_owned = job_id.to_string();
    let app_out = app.clone();
    let log_out = log.clone();
    let saved_out = saved.clone();
    let last_out = last.clone();
    let inner_out = inner.clone();
    let job_out = job_id_owned.clone();
    let stdout_thread = std::thread::spawn(move || {
        if let Some(pipe) = stdout {
            read_pipe(pipe, &app_out, &log_out, &saved_out, &last_out, &inner_out, &job_out);
        }
    });
    let app_err = app.clone();
    let log_err = log.clone();
    let saved_err = saved.clone();
    let last_err = last.clone();
    let inner_err = inner.clone();
    let job_err = job_id_owned;
    let stderr_thread = std::thread::spawn(move || {
        if let Some(pipe) = stderr {
            read_pipe(pipe, &app_err, &log_err, &saved_err, &last_err, &inner_err, &job_err);
        }
    });

    let status = child.wait();
    let _ = stdout_thread.join();
    let _ = stderr_thread.join();
    let code = status.map(|value| value.code().unwrap_or(1)).unwrap_or(1);
    let was_cancelled = cancelled.load(Ordering::SeqCst);
    let path = lock(&saved).clone();
    let log_text = lock(&log).clone();
    Ok(StreamEnd {
        ok: code == 0,
        cancelled: was_cancelled,
        path,
        log: log_text,
    })
}

fn read_pipe(
    pipe: impl std::io::Read,
    app: &AppHandle,
    log: &Arc<Mutex<String>>,
    saved: &Arc<Mutex<Option<String>>>,
    last: &Arc<Mutex<logic::ProgressSnap>>,
    inner: &Arc<Mutex<QueueInner>>,
    job_id: &str,
) {
    let mut reader = std::io::BufReader::new(pipe);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        // yt-dlp may still use \r without a following \n on some lines
        match read_progress_chunk(&mut reader, &mut buf) {
            Ok(false) => break,
            Ok(true) => {}
            Err(_) => break,
        }
        let line = String::from_utf8_lossy(&buf).trim().to_string();
        if line.is_empty() {
            continue;
        }
        if let Some(path) = line.strip_prefix("GET_FILE:") {
            let path = path.trim();
            if !path.is_empty() {
                *lock(saved) = Some(path.to_string());
            }
        }
        {
            let mut text = lock(log);
            text.push_str(&line);
            text.push('\n');
        }
        let snap = logic::parse_progress(&line);
        let (percent, speed, eta) = {
            let mut held = lock(last);
            if snap.percent.is_some() {
                held.percent = snap.percent;
            }
            if snap.speed.is_some() {
                held.speed = snap.speed.clone();
            }
            if snap.eta.is_some() {
                held.eta = snap.eta.clone();
            }
            (held.percent, held.speed.clone(), held.eta.clone())
        };
        {
            let mut q = lock(inner);
            if let Some(job) = q.jobs.iter_mut().find(|j| j.id == job_id) {
                job.percent = percent;
                job.speed = speed.clone();
                job.eta = eta.clone();
            }
        }
        let status = clip(&line, 180);
        let _ = app.emit(
            "download-progress",
            DownloadProgress {
                job_id: job_id.to_string(),
                percent,
                speed,
                eta,
                status,
                line,
            },
        );
    }
}

fn read_progress_chunk(
    reader: &mut impl std::io::BufRead,
    buf: &mut Vec<u8>,
) -> std::io::Result<bool> {
    let mut byte = [0u8; 1];
    loop {
        match reader.read(&mut byte)? {
            0 => return Ok(!buf.is_empty()),
            _ if byte[0] == b'\n' || byte[0] == b'\r' => return Ok(true),
            _ => buf.push(byte[0]),
        }
    }
}

fn update_blocking() -> Result<String, ApiError> {
    let settings = load_settings()?;
    let args = if settings.ytdlp_channel == "nightly" {
        vec!["--update-to".into(), "nightly".into()]
    } else {
        vec!["-U".into()]
    };
    let output = run_captured(&args, Duration::from_secs(180))?;
    let log = join_log(
        &String::from_utf8_lossy(&output.stderr),
        &String::from_utf8_lossy(&output.stdout),
    );
    if !output.status.success() {
        return Err(ApiError::new(logic::map_error(&log), log));
    }
    tools::version_of("yt-dlp", &["--version"])
        .ok_or_else(|| ApiError::new("yt-dlp updated, but the new version did not run.", log))
}

fn ytdlp_command(extra: &[String]) -> Result<Command, ApiError> {
    let binary = paths::tool_path("yt-dlp")?;
    if !binary.is_file() {
        return Err(ApiError::msg(
            "yt-dlp is not installed. Finish setup first.",
        ));
    }
    let settings = load_settings()?;
    let mut cmd = Command::new(binary);
    // Piped stderr is block-buffered in Python; without this, % never reaches the UI live.
    cmd.env("PYTHONUNBUFFERED", "1");
    cmd.arg("--ignore-config")
        .arg("--no-playlist")
        .arg("--no-mtime")
        .arg("--restrict-filenames")
        .arg("--no-warnings")
        .arg("--no-colors")
        .arg("--progress")
        .arg("--newline");
    if let Some(runtime) = js_runtime_arg()? {
        cmd.arg("--js-runtimes").arg(runtime);
    }
    if paths::tool_path("ffmpeg")?.is_file() {
        cmd.arg("--ffmpeg-location").arg(paths::bin_dir()?);
    }
    for arg in cookie_args(&settings)? {
        cmd.arg(arg);
    }
    for arg in extra {
        cmd.arg(arg);
    }
    cmd.stdin(Stdio::null());
    Ok(cmd)
}

fn js_runtime_arg() -> Result<Option<String>, ApiError> {
    let qjs = paths::tool_path("qjs")?;
    if qjs.is_file() {
        return Ok(Some(format!("quickjs:{}", qjs.display())));
    }
    let deno = paths::tool_path("deno")?;
    if deno.is_file() {
        return Ok(Some(format!("deno:{}", deno.display())));
    }
    Ok(None)
}

fn cookie_args(settings: &Settings) -> Result<Vec<String>, ApiError> {
    match settings.cookies_mode.as_str() {
        "off" => Ok(Vec::new()),
        "firefox" => Ok(vec!["--cookies-from-browser".into(), "firefox".into()]),
        "file" => {
            let path = PathBuf::from(&settings.cookies_path);
            if settings.cookies_path.trim().is_empty() || !path.is_file() {
                return Err(ApiError::msg(
                    "Choose a cookies.txt file, or turn cookies off.",
                ));
            }
            Ok(vec!["--cookies".into(), settings.cookies_path.clone()])
        }
        _ => Err(ApiError::msg("Unknown cookies setting.")),
    }
}

fn run_captured(args: &[String], timeout: Duration) -> Result<std::process::Output, ApiError> {
    let mut cmd = ytdlp_command(args)?;
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    prepare_group(&mut cmd);
    let child = cmd
        .spawn()
        .map_err(|err| ApiError::msg(format!("Could not start yt-dlp: {err}")))?;
    let pid = child.id();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(child.wait_with_output());
    });
    match rx.recv_timeout(timeout) {
        Ok(Ok(output)) => Ok(output),
        Ok(Err(err)) => Err(ApiError::msg(err.to_string())),
        Err(_) => {
            signal_stop(pid);
            Err(ApiError::msg(
                "This took too long. Check the connection and try again.",
            ))
        }
    }
}

fn prepare_group(cmd: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        unsafe {
            cmd.pre_exec(|| {
                if libc::setpgid(0, 0) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x00000200);
    }
}

fn signal_stop(pid: u32) {
    #[cfg(unix)]
    unsafe {
        libc::kill(-(pid as i32), libc::SIGKILL);
        libc::kill(pid as i32, libc::SIGKILL);
    }
    #[cfg(windows)]
    {
        let _ = Command::new("taskkill")
            .args(["/F", "/T", "/PID", &pid.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

fn join_log(stderr: &str, stdout: &str) -> String {
    match (stderr.trim().is_empty(), stdout.trim().is_empty()) {
        (true, true) => String::new(),
        (false, true) => stderr.trim().to_string(),
        (true, false) => stdout.trim().to_string(),
        (false, false) => format!("{}\n{}", stderr.trim(), stdout.trim()),
    }
}

fn clip(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        format!("{}…", text.chars().take(max).collect::<String>())
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|err| err.into_inner())
}
