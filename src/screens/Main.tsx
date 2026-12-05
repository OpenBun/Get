import { useEffect, useState, type FormEvent } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { asError } from "../lib/errors";
import {
  cancelDownload,
  getSettings,
  onDownloadProgress,
  probeUrl,
  setSettings,
  startDownload,
  updateYtDlp,
  type DownloadProgress,
  type Probe,
  type Settings,
  type ToolsStatus,
} from "../lib/tauri";

type Props = {
  status: ToolsStatus;
  onReinstall: () => void;
  onToolsChanged: () => void;
};

export function Main({ status, onReinstall, onToolsChanged }: Props) {
  const [settings, setLocalSettings] = useState<Settings | null>(null);
  const [url, setUrl] = useState("");
  const [probe, setProbe] = useState<Probe | null>(null);
  const [formatId, setFormatId] = useState("single");
  const [phase, setPhase] = useState<"idle" | "probing" | "downloading">("idle");
  const [progress, setProgress] = useState<DownloadProgress | null>(null);
  const [savedPath, setSavedPath] = useState<string | null>(null);
  const [message, setMessage] = useState("");
  const [log, setLog] = useState("");
  const [lines, setLines] = useState<string[]>([]);
  const [updating, setUpdating] = useState(false);
  const [ytdlpVersion, setYtdlpVersion] = useState(status.ytdlpVersion);

  useEffect(() => {
    let stop: (() => void) | undefined;
    let cancelled = false;
    onDownloadProgress((next) => {
      setProgress(next);
      setLines((current) => [...current.slice(-80), next.line]);
    }).then((unlisten) => {
      if (cancelled) unlisten();
      else stop = unlisten;
    });
    return () => {
      cancelled = true;
      stop?.();
    };
  }, []);

  useEffect(() => {
    getSettings()
      .then((loaded) => {
        setLocalSettings(loaded);
        if (loaded.lastUrl) setUrl(loaded.lastUrl);
      })
      .catch((caught) => setMessage(asError(caught).message));
  }, []);

  async function persist(next: Settings) {
    const saved = await setSettings(next);
    setLocalSettings(saved);
    return saved;
  }

  async function analyze(event: FormEvent) {
    event.preventDefault();
    if (!settings || phase === "downloading") return;
    setPhase("probing");
    setMessage("");
    setLog("");
    setProbe(null);
    setSavedPath(null);
    setProgress(null);
    setLines([]);
    try {
      await persist({ ...settings, lastUrl: url.trim() });
      const result = await probeUrl(url.trim());
      setProbe(result);
      const preferred = result.formats.find((format) => format.id === "h720")
        ?? result.formats.find((format) => format.id === "merge")
        ?? result.formats[0];
      setFormatId(preferred?.id ?? "single");
    } catch (caught) {
      const failure = asError(caught);
      setMessage(failure.message);
      setLog(failure.log);
    } finally {
      setPhase("idle");
    }
  }

  async function download() {
    if (!settings || !probe) return;
    setPhase("downloading");
    setMessage("");
    setLog("");
    setSavedPath(null);
    setProgress(null);
    setLines([]);
    try {
      await persist(settings);
      const result = await startDownload(url.trim(), formatId);
      setSavedPath(result.path ?? result.folder);
      setMessage("Saved.");
    } catch (caught) {
      const failure = asError(caught);
      if (!failure.cancelled) {
        setMessage(failure.message);
        setLog(failure.log);
      } else {
        setMessage("Download cancelled.");
      }
    } finally {
      setPhase("idle");
    }
  }

  async function chooseFolder() {
    if (!settings) return;
    const picked = await open({ directory: true, multiple: false, title: "Save videos to" });
    if (typeof picked === "string") {
      await persist({ ...settings, saveDir: picked });
    }
  }

  async function chooseCookies() {
    if (!settings) return;
    const picked = await open({
      directory: false,
      multiple: false,
      title: "cookies.txt",
      filters: [{ name: "Cookies", extensions: ["txt"] }],
    });
    if (typeof picked === "string") {
      await persist({ ...settings, cookiesMode: "file", cookiesPath: picked });
    }
  }

  async function update() {
    if (!settings) return;
    setUpdating(true);
    setMessage("");
    try {
      await persist(settings);
      const version = await updateYtDlp();
      setYtdlpVersion(version);
      setMessage(`yt-dlp is ${version}.`);
      onToolsChanged();
    } catch (caught) {
      const failure = asError(caught);
      setMessage(failure.message);
      setLog(failure.log);
    } finally {
      setUpdating(false);
    }
  }

  const busy = phase !== "idle";
  const percent = progress?.percent;

  return (
    <main className="screen">
      <header className="top">
        <div>
          <p className="mark">Get</p>
          <p className="lede">YouTube, Facebook, Instagram, and Dailymotion. On this computer only.</p>
        </div>
      </header>

      <form className="url-row" onSubmit={(event) => void analyze(event)}>
        <label className="sr" htmlFor="video-url">
          Video URL
        </label>
        <input
          id="video-url"
          value={url}
          onChange={(event) => setUrl(event.target.value)}
          placeholder="https://"
          spellCheck={false}
          autoCapitalize="off"
          disabled={phase === "downloading"}
        />
        <button type="submit" disabled={busy || url.trim() === ""}>
          {phase === "probing" ? "Looking…" : "Analyze"}
        </button>
      </form>

      {probe ? (
        <section className="panel result">
          <div className="result-head">
            {probe.thumbnail ? (
              <img
                src={probe.thumbnail}
                alt=""
                onError={(event) => {
                  event.currentTarget.hidden = true;
                }}
              />
            ) : (
              <div className="thumb-fallback" />
            )}
            <div>
              <p className="chip">{probe.site}</p>
              <h1>{probe.title}</h1>
              <p className="muted">
                {[probe.uploader, clock(probe.duration)].filter(Boolean).join(" · ")}
              </p>
            </div>
          </div>
          <fieldset disabled={phase === "downloading"}>
            <legend className="sr">Format</legend>
            {probe.formats.map((format) => (
              <label key={format.id} className={format.id === formatId ? "choice on" : "choice"}>
                <input
                  type="radio"
                  name="format"
                  value={format.id}
                  checked={formatId === format.id}
                  onChange={() => setFormatId(format.id)}
                />
                <span>
                  <strong>{format.label}</strong>
                  <small>{format.detail}</small>
                </span>
              </label>
            ))}
          </fieldset>
        </section>
      ) : null}

      <section className="panel stack">
        <div className="field">
          <span>Save to</span>
          <div className="split">
            <code>{settings?.saveDir || "…"}</code>
            <button type="button" onClick={() => void chooseFolder()} disabled={busy || !settings}>
              Browse
            </button>
          </div>
        </div>
        <div className="field">
          <span>Cookies</span>
          <div className="segment" role="group" aria-label="Cookies">
            {(
              [
                ["off", "Off"],
                ["firefox", "Firefox"],
                ["file", "File"],
              ] as const
            ).map(([mode, label]) => (
              <button
                key={mode}
                type="button"
                aria-pressed={settings?.cookiesMode === mode}
                disabled={!settings || phase === "downloading"}
                onClick={() => settings && void persist({ ...settings, cookiesMode: mode })}
              >
                {label}
              </button>
            ))}
          </div>
          {settings?.cookiesMode === "file" ? (
            <div className="split">
              <code>{settings.cookiesPath || "No file chosen"}</code>
              <button type="button" onClick={() => void chooseCookies()} disabled={phase === "downloading"}>
                Choose
              </button>
            </div>
          ) : null}
          {settings?.cookiesMode === "firefox" ? (
            <p className="hint">Uses the Firefox profile on this computer. Chrome cookies are not read.</p>
          ) : null}
        </div>
      </section>

      <div className="actions">
        {phase === "downloading" ? (
          <button type="button" className="ghost" onClick={() => void cancelDownload()}>
            Cancel
          </button>
        ) : (
          <button type="button" onClick={() => void download()} disabled={!probe || busy}>
            Download
          </button>
        )}
        {savedPath ? (
          <button type="button" className="ghost" onClick={() => void revealItemInDir(savedPath)}>
            Show in folder
          </button>
        ) : null}
      </div>

      {phase === "downloading" || percent != null ? (
        <div className="bar progress" aria-valuemin={0} aria-valuemax={100} aria-valuenow={percent ?? undefined}>
          <span style={{ width: `${percent ?? 8}%` }} />
        </div>
      ) : null}
      {progress && phase === "downloading" ? (
        <p className="status">
          {[
            percent != null ? `${percent.toFixed(1)}%` : null,
            progress.speed,
            progress.eta ? `ETA ${progress.eta}` : null,
          ]
            .filter(Boolean)
            .join(" · ") || progress.status}
        </p>
      ) : null}
      {message ? <p className={message === "Saved." ? "ok" : "error"}>{message}</p> : null}
      {log || lines.length > 0 ? (
        <details className="log">
          <summary>Technical log</summary>
          <pre>{log || lines.join("\n")}</pre>
        </details>
      ) : null}

      <footer className="foot">
        <span>yt-dlp {ytdlpVersion ?? "not installed"}</span>
        <label className="check">
          <input
            type="checkbox"
            checked={settings?.ytdlpChannel === "nightly"}
            disabled={!settings || updating || phase === "downloading"}
            onChange={(event) =>
              settings &&
              void persist({
                ...settings,
                ytdlpChannel: event.target.checked ? "nightly" : "stable",
              })
            }
          />
          Nightly
        </label>
        <button type="button" className="text" onClick={() => void update()} disabled={updating || busy}>
          {updating ? "Updating…" : "Update yt-dlp"}
        </button>
        <button type="button" className="text" onClick={onReinstall} disabled={busy}>
          Reinstall tools
        </button>
      </footer>
    </main>
  );
}

function clock(seconds: number | null): string {
  if (seconds == null || !Number.isFinite(seconds)) return "";
  const total = Math.round(seconds);
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const rest = total % 60;
  const pad = (value: number) => String(value).padStart(2, "0");
  if (hours > 0) return `${hours}:${pad(minutes)}:${pad(rest)}`;
  return `${minutes}:${pad(rest)}`;
}
