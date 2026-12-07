use std::path::Path;

use regex::Regex;
use serde::Serialize;
use serde_json::Value;
use url::Url;

use crate::error::ApiError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Site {
    YouTube,
    Facebook,
    Instagram,
    Dailymotion,
}

impl Site {
    pub fn label(self) -> &'static str {
        match self {
            Self::YouTube => "YouTube",
            Self::Facebook => "Facebook",
            Self::Instagram => "Instagram",
            Self::Dailymotion => "Dailymotion",
        }
    }
}

pub fn classify(input: &str) -> Result<Site, ApiError> {
    let url = Url::parse(input.trim())
        .map_err(|_| ApiError::msg("Paste a full video URL, including https://."))?;
    if url.scheme() != "https" && url.scheme() != "http" {
        return Err(ApiError::msg("Paste a full video URL, including https://."));
    }
    let host = url.host_str().unwrap_or("").to_ascii_lowercase();
    let site = site_from_host(&host).ok_or_else(|| {
        ApiError::msg("Get v1 only handles YouTube, Facebook, Instagram, Dailymotion.")
    })?;
    if is_collection(&url, site) {
        return Err(ApiError::msg(
            "Playlists and channels are not in v1. Paste a single video URL.",
        ));
    }
    Ok(site)
}

fn host_matches(host: &str, root: &str) -> bool {
    host == root || host.ends_with(&format!(".{root}"))
}

fn site_from_host(host: &str) -> Option<Site> {
    if host_matches(host, "youtube.com") || host == "youtu.be" || host.ends_with(".youtu.be") {
        Some(Site::YouTube)
    } else if host_matches(host, "facebook.com")
        || host == "fb.watch"
        || host.ends_with(".fb.watch")
        || host == "fb.com"
        || host.ends_with(".fb.com")
    {
        Some(Site::Facebook)
    } else if host_matches(host, "instagram.com") {
        Some(Site::Instagram)
    } else if host_matches(host, "dailymotion.com") || host == "dai.ly" || host.ends_with(".dai.ly")
    {
        Some(Site::Dailymotion)
    } else {
        None
    }
}

fn is_collection(url: &Url, site: Site) -> bool {
    let path = url.path().to_ascii_lowercase();
    let first = path.split('/').find(|s| !s.is_empty()).unwrap_or("");
    match site {
        Site::YouTube => {
            if matches!(
                first,
                "playlist" | "channel" | "c" | "user" | "results" | "feed"
            ) || path.starts_with("/@")
            {
                return true;
            }
            let has_list = url.query_pairs().any(|(k, _)| k == "list");
            let has_video = url.query_pairs().any(|(k, _)| k == "v");
            has_list && !has_video && !path.contains("/shorts/")
        }
        Site::Dailymotion => path.starts_with("/playlist") || path.starts_with("/user/"),
        Site::Facebook | Site::Instagram => false,
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FormatOption {
    pub id: String,
    pub label: String,
    pub detail: String,
    pub needs_ffmpeg: bool,
}

pub fn format_options(info: &Value, ffmpeg: bool) -> Vec<FormatOption> {
    let max_height = info
        .get("formats")
        .and_then(|v| v.as_array())
        .map(|formats| {
            formats
                .iter()
                .filter_map(|format| {
                    let vcodec = format
                        .get("vcodec")
                        .and_then(|v| v.as_str())
                        .unwrap_or("none");
                    if vcodec == "none" || vcodec.is_empty() {
                        return None;
                    }
                    format.get("height").and_then(|h| h.as_u64())
                })
                .max()
                .unwrap_or(0)
        })
        .unwrap_or(0);

    let mut options = Vec::new();
    if ffmpeg {
        options.push(FormatOption {
            id: "merge".into(),
            label: "Best quality".into(),
            detail: "Merges the best video and audio into one MP4.".into(),
            needs_ffmpeg: true,
        });
        for (id, height, label) in [
            ("h1080", 1080u64, "1080p"),
            ("h720", 720, "720p"),
            ("h360", 360, "360p"),
        ] {
            if max_height >= height {
                options.push(FormatOption {
                    id: id.into(),
                    label: label.into(),
                    detail: format!("Up to {label}, merged into MP4."),
                    needs_ffmpeg: true,
                });
            }
        }
    }
    options.push(FormatOption {
        id: "single".into(),
        label: "Single file".into(),
        detail: "One file, no merge. Usually a lower resolution.".into(),
        needs_ffmpeg: false,
    });
    options.push(FormatOption {
        id: "audio".into(),
        label: "Audio only".into(),
        detail: if ffmpeg {
            "Best audio, saved as M4A.".into()
        } else {
            "Best audio file, without conversion.".into()
        },
        needs_ffmpeg: false,
    });
    options
}

pub struct DownloadPlan {
    pub selector: String,
    pub merge_mp4: bool,
    pub extract_audio: bool,
    pub embed_metadata: bool,
}

pub fn download_plan(format_id: &str, ffmpeg: bool, site: Site) -> Result<DownloadPlan, ApiError> {
    let needs_merge = matches!(format_id, "merge" | "h1080" | "h720" | "h360");
    if needs_merge && !ffmpeg {
        return Err(ApiError::msg(
            "ffmpeg is missing. Use “single file” or re-run setup.",
        ));
    }
    // Instagram/Facebook already ship progressive MP4; preferring bv*+ba remuxes and often corrupts.
    let progressive_first = matches!(site, Site::Instagram | Site::Facebook);
    let embed_metadata = !progressive_first;
    let plan = match format_id {
        "merge" => DownloadPlan {
            selector: if progressive_first {
                "b/bv*+ba".into()
            } else {
                "bv*+ba/b".into()
            },
            merge_mp4: true,
            extract_audio: false,
            embed_metadata,
        },
        "h1080" => DownloadPlan {
            selector: height_selector(1080, progressive_first),
            merge_mp4: true,
            extract_audio: false,
            embed_metadata,
        },
        "h720" => DownloadPlan {
            selector: height_selector(720, progressive_first),
            merge_mp4: true,
            extract_audio: false,
            embed_metadata,
        },
        "h360" => DownloadPlan {
            selector: height_selector(360, progressive_first),
            merge_mp4: true,
            extract_audio: false,
            embed_metadata,
        },
        "single" => DownloadPlan {
            selector: "b[ext=mp4]/b".into(),
            merge_mp4: false,
            extract_audio: false,
            embed_metadata,
        },
        "audio" => DownloadPlan {
            selector: "ba/b".into(),
            merge_mp4: false,
            extract_audio: ffmpeg,
            embed_metadata,
        },
        _ => {
            return Err(ApiError::msg("Choose a format from the list."));
        }
    };
    Ok(plan)
}

fn height_selector(height: u64, progressive_first: bool) -> String {
    if progressive_first {
        format!(
            "b[height<={height}][ext=mp4]/b[height<={height}]/bv*[height<={height}]+ba/b"
        )
    } else {
        format!("bv*[height<={height}]+ba/b")
    }
}

pub fn map_error(log: &str) -> String {
    let lower = log.to_lowercase();
    if lower.contains("nsig")
        || lower.contains("no supported javascript runtime")
        || lower.contains("n challenge")
        || lower.contains("signature solving failed")
    {
        return "YouTube needs the JS tool. Re-run setup or Update.".into();
    }
    if lower.contains("sign in to confirm") || lower.contains("not a bot") {
        return "YouTube wants a login. Add cookies.txt from a browser that can play this.".into();
    }
    if lower.contains("po token")
        || lower.contains("http error 403")
        || (lower.contains("403") && lower.contains("forbidden"))
    {
        return "YouTube blocked this format. Try Update yt-dlp, or add cookies.".into();
    }
    if lower.contains("could not copy") && lower.contains("cookie")
        || lower.contains("could not find firefox")
        || lower.contains("could not find chrome")
        || (lower.contains("cookies") && lower.contains("browser") && lower.contains("not found"))
    {
        return "Firefox cookies were not found. Open Firefox and sign in, or use a cookies.txt file.".into();
    }
    if lower.contains("no video found") || lower.contains("cannot parse data") {
        return "This post may be private. Add cookies, or confirm it opens logged out.".into();
    }
    if (lower.contains("instagram")
        || lower.contains("login required")
        || lower.contains("requested content is not available"))
        && (lower.contains("login")
            || lower.contains("cookies")
            || lower.contains("private")
            || lower.contains("not available"))
    {
        return "This post may be private. Add cookies from a logged-in browser.".into();
    }
    if lower.contains("ffmpeg")
        && (lower.contains("not found")
            || lower.contains("not installed")
            || lower.contains("merge") && lower.contains("abort"))
    {
        return "ffmpeg is missing. Use “single file” or re-run setup.".into();
    }
    if lower.contains("unsupported url") {
        return "Get v1 only handles YouTube, Facebook, Instagram, Dailymotion.".into();
    }
    if lower.contains("checksum") || lower.contains("sha512") || lower.contains("sha256") {
        return "Download corrupted. Check the network and retry.".into();
    }
    if lower.contains("unable to download api page") || lower.contains("unable to extract") {
        return "Update yt-dlp, then retry. Site extractors change often.".into();
    }
    last_error_line(log).unwrap_or_else(|| {
        "The download failed. Open the technical log, then try Update yt-dlp.".into()
    })
}

fn last_error_line(log: &str) -> Option<String> {
    log.lines()
        .rev()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with("GET_FILE:"))
        .map(|line| {
            let trimmed = line.strip_prefix("ERROR:").unwrap_or(line).trim();
            if trimmed.chars().count() > 280 {
                format!("{}…", trimmed.chars().take(280).collect::<String>())
            } else {
                trimmed.to_string()
            }
        })
}

pub fn wants_impersonation(site: Site, log: &str) -> bool {
    site == Site::Facebook
        && (log.contains("No video found")
            || log.contains("Cannot parse data")
            || log.contains("no video found")
            || log.contains("cannot parse data"))
}

pub fn impersonation_unavailable(log: &str) -> bool {
    let lower = log.to_lowercase();
    lower.contains("impersonate target") || lower.contains("no impersonate")
}

#[derive(Debug, Clone, Default)]
pub struct ProgressSnap {
    pub percent: Option<f64>,
    pub speed: Option<String>,
    pub eta: Option<String>,
}

pub fn parse_progress(line: &str) -> ProgressSnap {
    let percent = Regex::new(r"\[download\]\s+(\d+(?:\.\d+)?)%")
        .ok()
        .and_then(|re| re.captures(line))
        .and_then(|cap| cap.get(1))
        .and_then(|m| m.as_str().parse::<f64>().ok());
    // "at 1.2MiB/s" or "in 00:01 at 1.2MiB/s"
    let speed = Regex::new(r"\bat\s+(\S+/s)\b")
        .ok()
        .and_then(|re| re.captures(line))
        .and_then(|cap| cap.get(1))
        .map(|m| m.as_str().to_string())
        .filter(|s| s != "Unknown/s");
    let eta = Regex::new(r"\bETA\s+(\S+)")
        .ok()
        .and_then(|re| re.captures(line))
        .and_then(|cap| cap.get(1))
        .map(|m| m.as_str().to_string())
        .filter(|s| s != "Unknown");
    ProgressSnap {
        percent,
        speed,
        eta,
    }
}

pub fn hash_for_name(contents: &str, name: &str) -> Option<String> {
    for line in contents.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let hash = parts.next()?.to_ascii_lowercase();
        let file = parts.next()?.trim_start_matches('*');
        let file = Path::new(file)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(file);
        if file == name && hash.chars().all(|c| c.is_ascii_hexdigit()) {
            return Some(hash);
        }
    }
    None
}

pub fn first_json_object(text: &str) -> Option<&str> {
    let start = text.find('{')?;
    let end = text.rfind('}')?;
    if end <= start {
        return None;
    }
    Some(&text[start..=end])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_known_hosts() {
        assert_eq!(
            classify("https://www.youtube.com/watch?v=dQw4w9WgXcQ").unwrap(),
            Site::YouTube
        );
        assert_eq!(
            classify("https://youtu.be/dQw4w9WgXcQ").unwrap(),
            Site::YouTube
        );
        assert_eq!(
            classify("https://www.instagram.com/reel/abc/").unwrap(),
            Site::Instagram
        );
        assert_eq!(
            classify("https://www.facebook.com/watch/?v=1").unwrap(),
            Site::Facebook
        );
        assert_eq!(classify("https://dai.ly/x123").unwrap(), Site::Dailymotion);
    }

    #[test]
    fn classifies_instagram_and_facebook_reels() {
        assert_eq!(
            classify("https://www.instagram.com/reel/CxYz123AbCd/").unwrap(),
            Site::Instagram
        );
        assert_eq!(
            classify("https://instagram.com/reel/CxYz123AbCd").unwrap(),
            Site::Instagram
        );
        assert_eq!(
            classify("https://www.facebook.com/reel/1234567890").unwrap(),
            Site::Facebook
        );
        assert_eq!(
            classify("https://m.facebook.com/reel/1234567890/").unwrap(),
            Site::Facebook
        );
        assert_eq!(
            classify("https://fb.watch/abcdefghi/").unwrap(),
            Site::Facebook
        );
    }

    #[test]
    fn rejects_other_hosts_and_playlists() {
        assert!(classify("https://vimeo.com/1").is_err());
        assert!(classify("https://www.youtube.com/playlist?list=PL123").is_err());
        assert!(classify("not a url").is_err());
        assert!(classify("https://www.youtube.com/watch?v=abc&list=PL1").is_ok());
    }

    #[test]
    fn reads_checksum_lines() {
        let text = "abc123  yt-dlp_linux\nff00 *ffmpeg.zip\n";
        assert_eq!(
            hash_for_name(text, "yt-dlp_linux").as_deref(),
            Some("abc123")
        );
        assert_eq!(hash_for_name(text, "ffmpeg.zip").as_deref(), Some("ff00"));
    }

    #[test]
    fn maps_youtube_runtime_error() {
        let message = map_error("ERROR: nsig extraction failed");
        assert!(message.contains("JS tool"));
    }

    #[test]
    fn parses_download_progress_line() {
        let snap = parse_progress(
            "[download]  45.5% of  10.00MiB at  1.25MiB/s ETA 00:04",
        );
        assert_eq!(snap.percent, Some(45.5));
        assert_eq!(snap.speed.as_deref(), Some("1.25MiB/s"));
        assert_eq!(snap.eta.as_deref(), Some("00:04"));
        let done = parse_progress("[download] 100% of 1.00MiB in 00:01 at 1.00MiB/s");
        assert_eq!(done.percent, Some(100.0));
        assert_eq!(done.speed.as_deref(), Some("1.00MiB/s"));
        assert!(parse_progress("[youtube] Extracting URL").percent.is_none());
    }

    #[test]
    fn offers_heights_only_when_present() {
        let info = serde_json::json!({
            "formats": [
                {"vcodec": "avc1", "height": 720},
                {"vcodec": "none", "height": 1080}
            ]
        });
        let ids: Vec<_> = format_options(&info, true)
            .into_iter()
            .map(|o| o.id)
            .collect();
        assert!(ids.contains(&"merge".to_string()));
        assert!(ids.contains(&"h720".to_string()));
        assert!(!ids.contains(&"h1080".to_string()));
        assert!(ids.contains(&"single".to_string()));
    }

    #[test]
    fn instagram_prefers_progressive_mp4() {
        let ig = download_plan("h720", true, Site::Instagram).unwrap();
        assert!(ig.selector.starts_with("b[height<=720]"));
        assert!(!ig.embed_metadata);
        let yt = download_plan("h720", true, Site::YouTube).unwrap();
        assert_eq!(yt.selector, "bv*[height<=720]+ba/b");
        assert!(yt.embed_metadata);
        let best = download_plan("merge", true, Site::Instagram).unwrap();
        assert_eq!(best.selector, "b/bv*+ba");
    }
}
