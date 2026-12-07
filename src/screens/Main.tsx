import { useEffect, useState, type FormEvent } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { asError } from "../lib/errors";
import {
  cancelDownload,
  enqueueDownload,
  getSettings,
  listDownloads,
  onDownloadProgress,
  onDownloadQueue,
  probeUrl,
  setSettings,
  updateYtDlp,
  type DownloadJob,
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
  const [phase, setPhase] = useState<"idle" | "probing">("idle");
  const [progress, setProgress] = useState<DownloadProgress | null>(null);
  const [jobs, setJobs] = useState<DownloadJob[]>([]);
  const [message, setMessage] = useState("");
  const [log, setLog] = useState("");
  const [lines, setLines] = useState<string[]>([]);
  const [updating, setUpdating] = useState(false);
  const [ytdlpVersion, setYtdlpVersion] = useState(status.ytdlpVersion);

  useEffect(() => {
    const stops: Array<() => void> = [];
    let cancelled = false;
    onDownloadProgress((next) => {
      setProgress((prev) =>
        prev?.jobId === next.jobId
          ? {
              ...next,
              percent: next.percent ?? prev.percent ?? null,
              speed: next.speed ?? prev.speed ?? null,
              eta: next.eta ?? prev.eta ?? null,
            }
          : next,
      );
      setJobs((current) =>
        current.map((job) =>
          job.id === next.jobId
            ? {
                ...job,
                percent: next.percent ?? job.percent,
                speed: next.speed ?? job.speed,
                eta: next.eta ?? job.eta,
              }
            : job,
        ),
      );
      setLines((current) => [...current.slice(-80), next.line]);
    }).then((unlisten) => {
      if (cancelled) unlisten();
      else stops.push(unlisten);
    });
    onDownloadQueue((next) => setJobs(next)).then((unlisten) => {
      if (cancelled) unlisten();
      else stops.push(unlisten);
    });
    listDownloads()
      .then((loaded) => {
        if (!cancelled) setJobs(loaded);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
      for (const stop of stops) stop();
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
    if (!settings || phase === "probing") return;
    setPhase("probing");
    setMessage("");
    setLog("");
    setProbe(null);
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
    setMessage("");
    setLog("");
    setLines([]);
    try {
      await persist(settings);
      await enqueueDownload(url.trim(), formatId, probe.title);
      setMessage("Added to queue.");
      setUrl("");
      setProbe(null);
    } catch (caught) {
      const failure = asError(caught);
      setMessage(failure.message);
      setLog(failure.log);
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

  const probing = phase === "probing";
  const active = jobs.find((job) => job.status === "running") ?? null;
  const percent = active
    ? (progress?.jobId === active.id ? progress.percent : null) ?? active.percent
    : null;
  const activeProgress = progress?.jobId === active?.id ? progress : null;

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
          disabled={probing}
        />
        <button type="submit" disabled={probing || url.trim() === ""}>
          {probing ? "Looking…" : "Analyze"}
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
          <fieldset disabled={probing}>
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
            <button type="button" onClick={() => void chooseFolder()} disabled={probing || !settings}>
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
                disabled={!settings || probing}
                onClick={() => settings && void persist({ ...settings, cookiesMode: mode })}
              >
                {label}
              </button>
            ))}
          </div>
          {settings?.cookiesMode === "file" ? (
            <div className="split">
              <code>{settings.cookiesPath || "No file chosen"}</code>
              <button type="button" onClick={() => void chooseCookies()} disabled={probing}>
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
        <button type="button" onClick={() => void download()} disabled={!probe || probing}>
          Download
        </button>
      </div>

      {active ? (
        <div className="progress-block">
          <div
            className="bar progress"
            role="progressbar"
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={percent ?? undefined}
            aria-label="Download progress"
          >
            <span style={{ width: `${Math.min(100, Math.max(0, percent ?? 0))}%` }} />
          </div>
          <p className="status">
            {[
              percent != null ? `${percent.toFixed(1)}%` : "Starting…",
              activeProgress?.speed ?? active.speed,
              (activeProgress?.eta ?? active.eta) ? `ETA ${activeProgress?.eta ?? active.eta}` : null,
              active.title,
            ]
              .filter(Boolean)
              .join(" · ")}
          </p>
        </div>
      ) : null}

      {jobs.length > 0 ? (
        <section className="panel stack downloads">
          <h2 className="section-title">Downloads</h2>
          <ul className="job-list">
            {[...jobs].reverse().map((job) => (
              <li key={job.id} className="job-row">
                <div className="job-main">
                  <strong>{job.title}</strong>
                  <span className="muted">{jobLabel(job)}</span>
                </div>
                <div className="job-actions">
                  {job.status === "queued" || job.status === "running" ? (
                    <button type="button" className="ghost" onClick={() => void cancelDownload(job.id)}>
                      Cancel
                    </button>
                  ) : null}
                  {job.status === "done" && job.path ? (
                    <button type="button" className="ghost" onClick={() => void revealItemInDir(job.path!)}>
                      Show in folder
                    </button>
                  ) : null}
                </div>
              </li>
            ))}
          </ul>
        </section>
      ) : null}

      {message ? (
        <p className={message === "Added to queue." || message.startsWith("yt-dlp is") ? "ok" : "error"}>
          {message}
        </p>
      ) : null}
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
            disabled={!settings || updating}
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
        <button type="button" className="text" onClick={() => void update()} disabled={updating || probing}>
          {updating ? "Updating…" : "Update yt-dlp"}
        </button>
        <button type="button" className="text" onClick={onReinstall} disabled={probing}>
          Reinstall tools
        </button>
      </footer>
    </main>
  );
}

function jobLabel(job: DownloadJob): string {
  if (job.status === "queued") return "Queued";
  if (job.status === "running") {
    return job.percent != null ? `${job.percent.toFixed(1)}%` : "Downloading…";
  }
  if (job.status === "done") return "Saved";
  if (job.status === "cancelled") return "Cancelled";
  if (job.status === "failed") return job.error || "Failed";
  return job.status;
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
