# Get

Get is an open-source desktop app that downloads video from YouTube, Facebook, Instagram, and Dailymotion. It runs on Windows, macOS, and Linux.

Downloads happen on your computer. Get has no server. The app installs [yt-dlp](https://github.com/yt-dlp/yt-dlp), ffmpeg, and a JavaScript runtime into its local data folder, then asks yt-dlp to save the file you picked.

## Before you use it

YouTube, Meta, and Dailymotion have their own terms. Those terms still apply. Use Get for media you have the right to save.

Extractors break when a site changes. Use **Update yt-dlp** in the app before reporting a failure.

A `cookies.txt` file or Firefox cookie access stays on this machine. Do not send cookies to anyone, and do not paste them into a GitHub issue.

Release builds are unsigned. Windows SmartScreen and macOS Gatekeeper will warn until you bypass the prompt. Check the `SHA256SUMS` file on the release before you open the app.

## What v1 does

- One public video URL at a time
- YouTube, Dailymotion, public Facebook, public Instagram
- Best merged MP4, a few resolutions, a single file, or audio
- Optional Firefox cookies, or a Netscape `cookies.txt` file

Playlists, channels, and batch queues are not in v1.

## Develop

Requirements: Node.js 22, Rust stable, and the Tauri Linux packages on Linux.

Ubuntu / Debian:

```bash
sudo apt install libwebkit2gtk-4.1-dev build-essential curl wget file \
  libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev patchelf
```

```bash
npm install
npm run tauri dev
```

The build plan is in [docs/SPEC.md](docs/SPEC.md).

## License

MIT for this repository. yt-dlp and ffmpeg have their own licenses. See [THIRD_PARTY.md](THIRD_PARTY.md).
