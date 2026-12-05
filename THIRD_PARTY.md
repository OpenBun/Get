# Third-party software

Get's own source is MIT. See `LICENSE`.

These programs are downloaded onto the user's computer at first launch. They are not compiled into Get, and their licenses are not the MIT license.

| Tool | Source | License |
|------|--------|---------|
| yt-dlp | https://github.com/yt-dlp/yt-dlp | Unlicense |
| ffmpeg (Linux, Windows) | https://github.com/yt-dlp/FFmpeg-Builds | GPL (static builds). Get starts ffmpeg as a separate process. |
| ffmpeg (macOS) | https://ffmpeg.martin-riedl.de/ | The build's own license. `yt-dlp/FFmpeg-Builds` does not publish macOS binaries. Get checks the sibling `.sha256` file before installing. |
| QuickJS-ng | https://github.com/quickjs-ng/quickjs | MIT |
| Deno (fallback if QuickJS has no binary for the platform) | https://github.com/denoland/deno | MIT |

Cookies and video files stay on the machine. Get does not upload them.
