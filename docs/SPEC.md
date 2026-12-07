# Get — Specification

Open-source desktop video downloader. No server. Windows, macOS, and Linux. YouTube, Facebook, Instagram, and Dailymotion via yt-dlp running on the user’s machine.

This document is the build spec. Implement against it. Deviations belong in a later revision of this file, not in ad-hoc code.

---

## 1. Product

Paste a public video URL → see title and formats → save a file to a folder the user picks.

Downloads, cookies, and extractor binaries never leave the machine except:

- requests **yt-dlp itself** makes to the video host
- first-run / update fetches from **official GitHub Releases** (yt-dlp, ffmpeg, QuickJS)

There is no Get backend, no CORS proxy, no hosted API, no analytics, no account.

### 1.1 In v1 / v1.1

- YouTube, Dailymotion, public Facebook (including Reels), public Instagram (including Reels)
- Video (merged MP4 when needed) and audio-only
- Progress, cancel, clear errors
- **Background queue (v1.1):** enqueue multiple single-URL jobs; one yt-dlp runs at a time (cap 10 active/queued)
- First-run download of yt-dlp, ffmpeg, and QuickJS from official releases (checksum verified)
- In-app **Update yt-dlp**
- Optional `cookies.txt` for login-walled / age-gated videos
- Optional **Use Firefox cookies** (`--cookies-from-browser firefox`)
- Remember last save folder and cookie settings locally

### 1.2 Not in v1

- Playlists, channels, paste-many batch import
- Parallel concurrent yt-dlp processes
- Browser extension
- Chrome / Edge cookie reading (unreliable on Windows; looks hostile)
- Hosted proxy or API
- Code signing / Apple notarization
- Live streams
- DRM formats
- Auto-update of the Get app itself (users download a new GitHub Release)

---

## 2. Name, identity, license

| Item | Value |
|------|--------|
| App name | **Get** |
| Repo / workspace | `/home/projects/Get` |
| Bundle ID | `dev.getapp.desktop` (change if a real domain is chosen later) |
| License | MIT for Get source |
| Third-party | `THIRD_PARTY.md` — yt-dlp (Unlicense), ffmpeg (GPL/LGPL), QuickJS (as upstream) |

Get **does not statically link** ffmpeg. ffmpeg is a separate process downloaded at runtime (mere aggregation). Do not claim ffmpeg is MIT.

README must state, near the top:

- Downloads run only on the user’s computer. Get has no server.
- YouTube / Meta / Dailymotion terms still apply. Use it for media the user has the right to save.
- Extractors break when sites change. Use **Update yt-dlp** before filing an issue.
- Cookies stay local. Do not share `cookies.txt` or paste cookies into GitHub issues.
- Release binaries are unsigned (SmartScreen / Gatekeeper warnings are expected).

---

## 3. Stack

| Layer | Choice | Why |
|-------|--------|-----|
| Shell | Tauri 2 | Small installers, native webview, process model |
| UI | Vite + React + TypeScript | Fast, typed utility UI |
| Native | Rust (thin) | Spawn processes, stream stdout, settings, kill on cancel |
| Extractor | Official yt-dlp binary | Four sites, community fixes |
| Mux | Official ffmpeg | `bestvideo+bestaudio` → one MP4 |
| YouTube JS | QuickJS (`qjs`) | Required for nsig; much smaller than Deno |
| Settings | Local JSON in app data | Default folder, cookies path, yt-dlp channel |

If QuickJS proves awkward as `--js-runtimes` on a given yt-dlp version, fall back to downloading **Deno** into the same bin directory (larger, still client-side). Document the fallback in `THIRD_PARTY.md`.

Do **not** use Electron. Do **not** reimplement site extractors.

---

## 4. Architecture

```
┌─────────────────────────────────────────┐
│  React UI  (paste, formats, progress)   │
│  invoke() / listen()                    │
└─────────────────┬───────────────────────┘
                  │ Tauri IPC
┌─────────────────▼───────────────────────┐
│  Rust commands                          │
│  probe_url · enqueue_download · cancel  │
│  update_ytdlp · setup_tools · settings  │
└─────────────────┬───────────────────────┘
                  │ spawn, stdout JSON
┌─────────────────▼───────────────────────┐
│  app-data/bin/                          │
│  yt-dlp · ffmpeg · qjs                  │
└─────────────────────────────────────────┘
```

yt-dlp is always a **subprocess**. Do not import yt-dlp as a library.

Binaries live under the OS app-data directory (`dirs::data_dir()/get/bin/`), not inside the install tree, so tool updates survive Get upgrades.

### 4.1 Rust commands

| Command | Responsibility |
|---------|----------------|
| `tools_status` | Which binaries exist; versions |
| `install_tools` | Download + verify checksums; emit `tools-progress` |
| `probe_url` | `yt-dlp -J --no-download` → title, thumbnail, duration, formats |
| `enqueue_download` | Queue a job; worker runs one yt-dlp at a time; emit `download-progress` + `download-queue` |
| `list_downloads` | Snapshot of queued / running / finished jobs |
| `cancel_download` | Cancel by job id (drop from queue or kill active process group) |
| `update_ytdlp` | `yt-dlp -U` or fetch GitHub asset (stable / nightly from settings) |
| `pick_folder` | Native folder dialog |
| `pick_cookies` | Native file dialog for `cookies.txt` |
| `get_settings` / `set_settings` | Persist defaults |

### 4.2 Events

| Event | Payload (conceptual) |
|-------|----------------------|
| `tools-progress` | binary name, percent, status text |
| `download-progress` | jobId, percent, speed, ETA, status line |
| `download-queue` | full job list snapshot |
| `download-done` | output path |
| `download-error` | mapped message + raw log |

Never log cookie file contents. Never send cookies anywhere except as argv/env to the local yt-dlp process.

---

## 5. First launch (setup)

1. Open Get.
2. Call `tools_status`. If yt-dlp, ffmpeg, or QuickJS is missing → **Setup** screen.
3. Fetch latest assets from official releases (pin exact repos in Rust):
   - `yt-dlp/yt-dlp` — standalone binary (`yt-dlp_linux`, `yt-dlp_linux_aarch64`, `yt-dlp_macos`, `yt-dlp.exe`, `yt-dlp_arm64.exe`), verified with the release `SHA2-512SUMS`
   - ffmpeg from `yt-dlp/FFmpeg-Builds` (GPL static) on Linux and Windows, verified with the asset digest and `checksums.sha256`. That repo has no macOS builds; macOS uses the release zip from `ffmpeg.martin-riedl.de` (redirect URL plus the sibling `.sha256` file)
   - QuickJS-ng `qjs` from `quickjs-ng/quickjs`, verified with the GitHub asset digest. If that platform has no `qjs` binary, fall back to the official Deno zip (still local, still checksummed)
4. Verify **SHA512** (or SHA256 if that is what the release publishes) against the upstream checksum file. **Fail closed** on mismatch.
5. Make binaries executable (Unix). Store under `…/get/bin/`.
6. Continue to Main.

After setup, the app is offline-capable except when the user updates tools or yt-dlp fetches a video.

---

## 6. Supported URLs (v1)

Client-side allowlist before calling yt-dlp. Unknown hosts fail fast:

> Get v1 only handles YouTube, Facebook, Instagram, Dailymotion.

| Site | Host patterns (non-exhaustive) |
|------|--------------------------------|
| YouTube | `youtube.com`, `www.youtube.com`, `m.youtube.com`, `youtu.be`, `music.youtube.com` |
| Facebook | `facebook.com`, `www.facebook.com`, `fb.watch`, `m.facebook.com` |
| Instagram | `instagram.com`, `www.instagram.com` |
| Dailymotion | `dailymotion.com`, `www.dailymotion.com`, `dai.ly` |

Playlists, `/shorts` playlists, and channel URLs: reject or treat as a single video if yt-dlp would otherwise pull a list. Always pass `--no-playlist`.

---

## 7. Download flow

1. User pastes URL. Validate host (section 6).
2. `probe_url` with the flags in section 8.
3. UI shows title, duration, uploader, thumbnail URL returned by yt-dlp (no extra scraping).
4. Format groups:
   - **Best (merge)** — `bv*+ba/b` (requires ffmpeg)
   - **Best single file** — `b[ext=mp4]/b`
   - Discrete heights **360 / 720 / 1080** when present
   - **Audio** — `ba/b` (m4a, or mp3 via ffmpeg)
5. User picks save folder (remember last).
6. `enqueue_download` immediately after the user confirms. Do **not** keep a stale format list around; Instagram/Facebook CDN URLs expire.
7. Progress: percent, speed, ETA. Cancel always available.
8. Success: “Show in folder.” Failure: mapped error (section 9) plus collapsible technical log.

If merge is selected and ffmpeg is missing, offer **single file (lower quality)** instead of crashing.

---

## 8. yt-dlp flags (v1)

Always:

```
--js-runtimes quickjs:<abs-path>
--ffmpeg-location <abs-dir>
--no-playlist
--no-mtime
--restrict-filenames
--no-warnings
-o <template>
```

Probe: `-J --no-download` (plus always-flags).

Download:

```
-f <selector>
--merge-output-format mp4    # when merging
--embed-metadata
--newline
```

Output template:

```
%(title)s [%(id)s].%(ext)s
```

Optional:

```
--cookies <file>
--cookies-from-browser firefox
--impersonate chrome-99       # Facebook retry only, after a parse / “no video” failure
--update-to nightly           # settings toggle for Update
```

`--impersonate` needs a yt-dlp build with `curl_cffi`. If impersonation is unavailable, skip the retry and surface the original error.

---

## 9. Error mapping

| Cause | User-facing message |
|-------|---------------------|
| nsig / no JS runtime | YouTube needs the JS tool. Re-run setup or Update. |
| HTTP 403 / PO token | YouTube blocked this format. Try Update yt-dlp, or add cookies. |
| Sign in to confirm you’re not a bot | YouTube wants a login. Add cookies.txt from a browser that can play this. |
| Facebook “No video found” / login wall | This post may be private. Add cookies, or confirm it opens logged out. |
| Instagram login / private | This post may be private. Add cookies from a logged-in browser. |
| ffmpeg missing on merge | ffmpeg is missing. Use “single file” or re-run setup. |
| Unsupported URL | Get v1 only handles YouTube, Facebook, Instagram, Dailymotion. |
| Checksum mismatch | Download corrupted. Check the network and retry. |
| Stale yt-dlp / extractor | Update yt-dlp, then retry. Site extractors change often. |

Always keep **Show technical log**. Do not ask users to paste cookies into issues.

---

## 10. UI

One window, about **900×640**. Dark-first, system fonts, one accent. No accounts, no marketing chrome.

### 10.1 Setup

First run (or missing tools): “Downloading tools…” with per-binary progress (yt-dlp, ffmpeg, QuickJS).

### 10.2 Main

- URL field + **Analyze**
- Site chip after validation
- Result card: thumbnail, title, duration
- Format radios (section 7)
- Save to: path + **Browse**
- Cookies: Off / Firefox / cookies.txt
- **Download** / **Cancel**
- Status line; collapsible full log

### 10.3 Footer / settings

- yt-dlp version · **Update** · GitHub link
- Default folder, stable vs nightly, cookies path

---

## 11. Settings (local JSON)

Stored in app data, e.g. `…/get/settings.json`:

```json
{
  "saveDir": "",
  "cookiesMode": "off",
  "cookiesPath": "",
  "ytdlpChannel": "stable",
  "lastUrl": ""
}
```

`cookiesMode`: `off` | `firefox` | `file`.  
`ytdlpChannel`: `stable` | `nightly`.

Do not store cookie values in this file — only a path and a mode.

---

## 12. Repository layout

```
Get/
  README.md
  LICENSE                 # MIT
  THIRD_PARTY.md
  docs/SPEC.md            # this file
  package.json
  src/                    # React
    App.tsx
    screens/Setup.tsx
    screens/Main.tsx
    lib/tauri.ts
  src-tauri/
    tauri.conf.json
    Cargo.toml
    capabilities/
    src/
      main.rs
      commands/
        tools.rs
        probe.rs
        download.rs
        settings.rs
      ytdlp.rs            # argv builders
      process.rs          # spawn / kill / parse
  .github/workflows/release.yml
```

---

## 13. CI and releases

GitHub Actions on tag `v*`:

| Runner | Artifacts |
|--------|-----------|
| `windows-latest` | `.msi` + `.exe` |
| `macos-latest` | `.dmg` (Apple Silicon; Intel if feasible) |
| `ubuntu-22.04` | `.AppImage` + `.deb` |

Attach artifacts to the GitHub Release with `SHA256SUMS`.

README documents:

- Unsigned binaries
- Windows SmartScreen
- macOS Gatekeeper (right-click → Open)
- How to verify checksums
- Linux WebKitGTK (`webkit2gtk` on Debian/Ubuntu)

**Get itself** is not auto-updated in v1. **yt-dlp** is updated inside the app.

---

## 14. Implementation order

1. Scaffold Tauri 2 + React in this repo.
2. Rust: app-data paths, settings JSON, process spawn/kill.
3. `install_tools` + Setup screen (yt-dlp, then ffmpeg, then qjs).
4. `probe_url` + Main analyze/result UI.
5. `enqueue_download` + progress + cancel + folder picker.
6. Cookies options + Facebook impersonation retry.
7. Error mapping + Update yt-dlp.
8. README, LICENSE, THIRD_PARTY, `.gitignore`.
9. GitHub Actions workflow (even before the first tag).
10. Manual test: one public URL per site on Linux (this environment); Windows/macOS via CI later.

---

## 15. Test matrix (v1)

Use **public** videos only in automated or documented tests. Never commit cookies.

| Site | Case | Expect |
|------|------|--------|
| YouTube | Public watch URL | Title + formats; Best merge → MP4 |
| YouTube | Audio only | m4a or mp3 |
| Dailymotion | Public video | File saves |
| Facebook | Public video (logged-out in a private window) | Probe + download or mapped “private” error |
| Instagram | Public reel/post | Probe + download or mapped login error |
| Any | Playlist URL | Rejected via `--no-playlist` / UI |
| Any | Unsupported host | Fast client error |
| Tools | Corrupt download | Checksum failure, retry |

Cancel must stop the child process; no leftover yt-dlp after Cancel.

---

## 16. Risks (accepted)

- YouTube PO tokens / SABR will keep moving. v1 mitigates with fresh yt-dlp + QuickJS, not a custom PO plugin.
- Facebook/Instagram public extraction is flaky. Cookies are the escape hatch, not a guarantee.
- Linux WebKitGTK must be installed for Tauri.
- Unsigned apps will be blocked by OS reputation systems until someone pays for signing (out of v1).

---

## 17. Success for v1

A stranger can install Get from GitHub, wait for tools to download, paste a public YouTube URL, pick 720p, and get an MP4 in their Downloads folder — with no account, no server, and the repository public under MIT.
