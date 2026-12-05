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

export type DownloadResult = {
  path: string | null;
  folder: string;
};

export type DownloadProgress = {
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

export function startDownload(url: string, formatId: string): Promise<DownloadResult> {
  return invoke("start_download", { url, formatId });
}

export function cancelDownload(): Promise<void> {
  return invoke("cancel_download");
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
