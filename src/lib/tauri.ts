import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type ToolInfo = {
  id: string;
  name: string;
  installed: boolean;
  version: string | null;
};

export type ToolsStatus = {
  ready: boolean;
  ytdlpVersion: string | null;
  tools: ToolInfo[];
};

export type ToolsProgress = {
  name: string;
  percent: number | null;
  status: string;
};

export type FormatOption = {
  id: string;
  label: string;
  detail: string;
  needsFfmpeg: boolean;
};

export type Probe = {
  site: string;
  id: string;
  title: string;
  uploader: string | null;
  duration: number | null;
  thumbnail: string | null;
  formats: FormatOption[];
  ffmpegPresent: boolean;
};

export type Settings = {
  saveDir: string;
  cookiesMode: "off" | "firefox" | "file";
  cookiesPath: string;
  ytdlpChannel: "stable" | "nightly";
  lastUrl: string;
};

export type DownloadJob = {
  id: string;
  url: string;
  formatId: string;
  title: string;
  status: "queued" | "running" | "done" | "failed" | "cancelled" | string;
  percent: number | null;
  speed: string | null;
  eta: string | null;
  path: string | null;
  error: string | null;
};

export type DownloadProgress = {
  jobId: string;
  percent: number | null;
  speed: string | null;
  eta: string | null;
  status: string;
  line: string;
};

export function toolsStatus(): Promise<ToolsStatus> {
  return invoke("tools_status");
}

export function installTools(force: boolean): Promise<ToolsStatus> {
  return invoke("install_tools", { force });
}

export function getSettings(): Promise<Settings> {
  return invoke("get_settings");
}

export function setSettings(settings: Settings): Promise<Settings> {
  return invoke("set_settings", { settings });
}

export function probeUrl(url: string): Promise<Probe> {
  return invoke("probe_url", { url });
}

export function enqueueDownload(
  url: string,
  formatId: string,
  title: string,
): Promise<DownloadJob> {
  return invoke("enqueue_download", { url, formatId, title });
}

export function listDownloads(): Promise<DownloadJob[]> {
  return invoke("list_downloads");
}

export function cancelDownload(jobId: string): Promise<void> {
  return invoke("cancel_download", { jobId });
}

export function updateYtDlp(): Promise<string> {
  return invoke("update_ytdlp");
}

export function onToolsProgress(
  handler: (progress: ToolsProgress) => void,
): Promise<UnlistenFn> {
  return listen<ToolsProgress>("tools-progress", (event) => handler(event.payload));
}

export function onDownloadProgress(
  handler: (progress: DownloadProgress) => void,
): Promise<UnlistenFn> {
  return listen<DownloadProgress>("download-progress", (event) => handler(event.payload));
}

export function onDownloadQueue(
  handler: (jobs: DownloadJob[]) => void,
): Promise<UnlistenFn> {
  return listen<DownloadJob[]>("download-queue", (event) => handler(event.payload));
}
