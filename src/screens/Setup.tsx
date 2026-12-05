import { useEffect, useState } from "react";
import { asError } from "../lib/errors";
import { installTools, onToolsProgress, type ToolsProgress } from "../lib/tauri";

type Row = {
  id: string;
  label: string;
  status: string;
  percent: number | null;
};

const INITIAL: Row[] = [
  { id: "yt-dlp", label: "yt-dlp", status: "Waiting", percent: null },
  { id: "ffmpeg", label: "ffmpeg", status: "Waiting", percent: null },
  { id: "js", label: "JavaScript runtime", status: "Waiting", percent: null },
];

type Props = {
  force: boolean;
  onReady: () => void;
};

export function Setup({ force, onReady }: Props) {
  const [rows, setRows] = useState<Row[]>(INITIAL);
  const [error, setError] = useState("");
  const [log, setLog] = useState("");
  const [running, setRunning] = useState(false);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let cancelled = false;
    onToolsProgress((progress: ToolsProgress) => {
      setRows((current) =>
        current.map((row) =>
          row.id === progress.name
            ? { ...row, status: progress.status, percent: progress.percent }
            : row,
        ),
      );
    }).then((stop) => {
      if (cancelled) stop();
      else unlisten = stop;
    });
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, []);

  useEffect(() => {
    void run(force);
    // The first visit should start on its own. Retry passes force explicitly.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  async function run(reinstall: boolean) {
    setRunning(true);
    setError("");
    setLog("");
    setRows(INITIAL);
    try {
      const status = await installTools(reinstall);
      if (status.ready) onReady();
      else setError("Setup finished, but a tool is still missing.");
    } catch (caught) {
      const failure = asError(caught);
      setError(failure.message);
      setLog(failure.log);
    } finally {
      setRunning(false);
    }
  }

  return (
    <main className="screen">
      <header className="top">
        <p className="mark">Get</p>
        <p className="lede">
          The first launch downloads yt-dlp, ffmpeg, and a small JavaScript tool onto this computer.
          Video files are saved here. Nothing is uploaded.
        </p>
      </header>
      <section className="panel" aria-busy={running}>
        <ul className="tools">
          {rows.map((row) => (
            <ToolRow key={row.id} row={row} />
          ))}
        </ul>
        {error ? <p className="error">{error}</p> : null}
        {log && log !== error ? (
          <details className="log">
            <summary>Technical log</summary>
            <pre>{log}</pre>
          </details>
        ) : null}
        <div className="actions">
          <button type="button" onClick={() => void run(force)} disabled={running}>
            {running ? "Installing…" : error ? "Retry" : "Install tools"}
          </button>
        </div>
      </section>
    </main>
  );
}

function ToolRow({ row }: { row: Row }) {
  const width = row.percent == null ? (row.status.startsWith("Downloading") ? 12 : 0) : row.percent;
  return (
    <li>
      <div className="tool-line">
        <span>{labelFor(row)}</span>
        <span className="muted">{row.status}</span>
      </div>
      <div className="bar" aria-hidden="true">
        <span style={{ width: `${Math.max(0, Math.min(100, width))}%` }} />
      </div>
    </li>
  );
}

function labelFor(row: Row): string {
  if (row.id === "js") return "JavaScript runtime";
  return row.label;
}
