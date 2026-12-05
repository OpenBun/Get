import { useEffect, useState } from "react";
import { asError } from "./lib/errors";
import { toolsStatus, type ToolsStatus } from "./lib/tauri";
import { Main } from "./screens/Main";
import { Setup } from "./screens/Setup";

type Screen = "loading" | "setup" | "main";

export function App() {
  const [screen, setScreen] = useState<Screen>("loading");
  const [status, setStatus] = useState<ToolsStatus | null>(null);
  const [force, setForce] = useState(false);
  const [bootError, setBootError] = useState("");

  async function refresh() {
    const next = await toolsStatus();
    setStatus(next);
    setScreen(next.ready ? "main" : "setup");
    setForce(false);
  }

  useEffect(() => {
    refresh().catch((caught) => {
      setBootError(asError(caught).message);
      setScreen("setup");
    });
  }, []);

  if (screen === "loading") {
    return (
      <main className="screen">
        <p className="mark">Get</p>
        <p className="muted">Checking local tools…</p>
      </main>
    );
  }

  if (screen === "setup" || !status?.ready) {
    return (
      <>
        {bootError ? <p className="error banner">{bootError}</p> : null}
        <Setup
          force={force}
          onReady={() => {
            refresh().catch((caught) => setBootError(asError(caught).message));
          }}
        />
      </>
    );
  }

  return (
    <Main
      status={status}
      onReinstall={() => {
        setForce(true);
        setScreen("setup");
      }}
      onToolsChanged={() => {
        toolsStatus()
          .then(setStatus)
          .catch(() => undefined);
      }}
    />
  );
}
