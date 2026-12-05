export type AppFailure = {
  message: string;
  log: string;
  cancelled: boolean;
};

export function asError(error: unknown): AppFailure {
  if (error && typeof error === "object") {
    const record = error as { message?: unknown; log?: unknown; cancelled?: unknown };
    if (typeof record.message === "string") {
      return {
        message: record.message,
        log: typeof record.log === "string" ? record.log : "",
        cancelled: record.cancelled === true,
      };
    }
  }
  const raw = error instanceof Error ? error.message : String(error);
  try {
    const parsed = JSON.parse(raw) as { message?: unknown; log?: unknown; cancelled?: unknown };
    if (typeof parsed.message === "string") {
      return {
        message: parsed.message,
        log: typeof parsed.log === "string" ? parsed.log : raw,
        cancelled: parsed.cancelled === true,
      };
    }
  } catch {
    /* The runtime already gave us a plain message. */
  }
  return { message: raw, log: raw, cancelled: false };
}
