import type { VercelRequest, VercelResponse } from "@vercel/node";

/**
 * "Queue tunnel": the phone has no public address, so instead of a third-party
 * tunnel it asks this relay for work. MCP calls are parked in a Turso table,
 * the phone long-polls /api/poll to pick them up, answers them through
 * /api/respond, and the waiting /api/mcp/<key> request returns the answer.
 */

interface TursoCell {
  type: string;
  value?: string | null;
}

interface TursoResult {
  rows?: TursoCell[][];
  affected_row_count?: number;
}

type Arg = { type: "text"; value: string } | { type: "integer"; value: string };

export interface QueuedRequest {
  id: string;
  method: string;
  query: string;
  headers: Record<string, string>;
  body: string;
}

export interface QueuedResponse {
  status: number;
  headers: Record<string, string>;
  body: string;
}

const text = (value: string): Arg => ({ type: "text", value });
const int = (value: number): Arg => ({ type: "integer", value: String(Math.trunc(value)) });

const SCHEMA = [
  `CREATE TABLE IF NOT EXISTS q_req (
     id TEXT PRIMARY KEY,
     key TEXT NOT NULL,
     created INTEGER NOT NULL,
     payload TEXT NOT NULL,
     taken INTEGER NOT NULL DEFAULT 0
   )`,
  `CREATE INDEX IF NOT EXISTS q_req_key ON q_req (key, taken, created)`,
  `CREATE TABLE IF NOT EXISTS q_res (
     id TEXT PRIMARY KEY,
     created INTEGER NOT NULL,
     payload TEXT NOT NULL
   )`,
  `CREATE TABLE IF NOT EXISTS q_dev (
     key TEXT PRIMARY KEY,
     seen INTEGER NOT NULL
   )`,
];

const PHONE_SEEN_WINDOW_MS = 60_000;
const POLL_HOLD_MS = 25_000;
const POLL_STEP_MS = 400;
const ANSWER_WAIT_MS = 50_000;
const ANSWER_STEP_MS = 300;
const ROW_MAX_AGE_MS = 5 * 60_000;

const globalForQueue = globalThis as typeof globalThis & {
  __rustudioQueueSchemaReady?: boolean;
};

function tursoConfig(): { url: string; token: string } | null {
  const rawUrl = (
    process.env.TURSO_DATABASE_URL ||
    process.env.TURSO_URL ||
    process.env.LIBSQL_URL
  )?.trim();
  const token = (
    process.env.TURSO_AUTH_TOKEN ||
    process.env.TURSO_TOKEN ||
    process.env.LIBSQL_AUTH_TOKEN
  )?.trim();
  if (!rawUrl || !token) return null;
  const base = rawUrl.replace(/^(libsql|turso):\/\//i, "https://").replace(/\/+$/, "");
  return { url: `${base}/v2/pipeline`, token };
}

export function queueConfigured(): boolean {
  return tursoConfig() !== null;
}

async function run(statements: Array<{ sql: string; args?: Arg[] }>): Promise<TursoResult[]> {
  const cfg = tursoConfig();
  if (!cfg) throw new Error("Turso is not configured on this relay");

  const requests: Array<Record<string, unknown>> = [];
  if (!globalForQueue.__rustudioQueueSchemaReady) {
    for (const sql of SCHEMA) requests.push({ type: "execute", stmt: { sql } });
  }
  const offset = requests.length;
  for (const s of statements) {
    requests.push({
      type: "execute",
      stmt: s.args && s.args.length > 0 ? { sql: s.sql, args: s.args } : { sql: s.sql },
    });
  }
  requests.push({ type: "close" });

  const response = await fetch(cfg.url, {
    method: "POST",
    headers: { Authorization: `Bearer ${cfg.token}`, "Content-Type": "application/json" },
    body: JSON.stringify({ requests }),
  });
  if (!response.ok) {
    const detail = await response.text().catch(() => "");
    throw new Error(`Turso HTTP ${response.status}: ${detail.slice(0, 160)}`);
  }
  const data = (await response.json()) as {
    results?: Array<{
      type: string;
      response?: { result?: TursoResult };
      error?: { message?: string };
    }>;
  };
  const results = data.results ?? [];
  for (const step of results) {
    if (step.type === "error") {
      throw new Error(`Turso query failed: ${step.error?.message ?? "unknown error"}`);
    }
  }
  globalForQueue.__rustudioQueueSchemaReady = true;
  return statements.map((_, i) => results[offset + i]?.response?.result ?? {});
}

function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function cell(result: TursoResult, row: number, col: number): string | null {
  const v = result.rows?.[row]?.[col];
  return v && typeof v.value === "string" ? v.value : null;
}

export function validateRequestId(id: unknown): id is string {
  return typeof id === "string" && /^[a-f0-9]{16,64}$/.test(id);
}

export function newRequestId(): string {
  let out = "";
  for (let i = 0; i < 32; i++) out += Math.floor(Math.random() * 16).toString(16);
  return out;
}

/** Marks the phone as present (it polls at least every ~25s). */
export async function touchPhone(key: string): Promise<void> {
  await run([
    {
      sql: "INSERT INTO q_dev (key, seen) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET seen = excluded.seen",
      args: [text(key), int(Date.now())],
    },
  ]);
}

/** True when the phone for this key is polling, so MCP calls should be queued. */
export async function phoneIsPolling(key: string): Promise<boolean> {
  if (!queueConfigured()) return false;
  try {
    const [r] = await run([{ sql: "SELECT seen FROM q_dev WHERE key = ?", args: [text(key)] }]);
    const seen = Number(cell(r, 0, 0));
    return Number.isFinite(seen) && Date.now() - seen < PHONE_SEEN_WINDOW_MS;
  } catch {
    return false;
  }
}

async function takePending(key: string): Promise<QueuedRequest[]> {
  const [list] = await run([
    {
      sql: "SELECT id, payload FROM q_req WHERE key = ? AND taken = 0 ORDER BY created LIMIT 10",
      args: [text(key)],
    },
  ]);
  const out: QueuedRequest[] = [];
  const rows = list.rows ?? [];
  for (let i = 0; i < rows.length; i++) {
    const id = cell(list, i, 0);
    const payload = cell(list, i, 1);
    if (!id || !payload) continue;
    const [claim] = await run([
      { sql: "UPDATE q_req SET taken = 1 WHERE id = ? AND taken = 0", args: [text(id)] },
    ]);
    if ((claim.affected_row_count ?? 0) < 1) continue;
    try {
      const parsed = JSON.parse(payload) as Omit<QueuedRequest, "id">;
      out.push({ ...parsed, id });
    } catch {
      // A corrupt row is dropped.
    }
  }
  return out;
}

async function cleanup(): Promise<void> {
  const cutoff = Date.now() - ROW_MAX_AGE_MS;
  await run([
    { sql: "DELETE FROM q_req WHERE created < ?", args: [int(cutoff)] },
    { sql: "DELETE FROM q_res WHERE created < ?", args: [int(cutoff)] },
  ]);
}

/** Phone side: waits up to ~25s for queued MCP calls. */
export async function pollForRequests(key: string): Promise<QueuedRequest[]> {
  const deadline = Date.now() + POLL_HOLD_MS;
  let lastTouch = 0;
  let first = true;
  while (Date.now() < deadline) {
    if (Date.now() - lastTouch > 8_000) {
      await touchPhone(key);
      lastTouch = Date.now();
    }
    const pending = await takePending(key);
    if (pending.length > 0) return pending;
    if (first) {
      first = false;
      cleanup().catch(() => undefined);
    }
    await sleep(POLL_STEP_MS);
  }
  return [];
}

/** Phone side: stores the answer for a queued call. */
export async function storeResponse(id: string, response: QueuedResponse): Promise<void> {
  await run([
    {
      sql: "INSERT OR REPLACE INTO q_res (id, created, payload) VALUES (?, ?, ?)",
      args: [text(id), int(Date.now()), text(JSON.stringify(response))],
    },
  ]);
}

function headerValue(value: string | string[] | undefined): string | undefined {
  if (!value) return undefined;
  return Array.isArray(value) ? value.join(", ") : value;
}

/** Claude side: parks the MCP call, waits for the phone's answer, and relays it. */
export async function relayThroughQueue(
  req: VercelRequest,
  res: VercelResponse,
  key: string,
  rawBody: Buffer | undefined,
  rpcId: string | number | null
): Promise<void> {
  if (req.method === "GET") {
    // Streamable HTTP lets a server decline the optional notification stream.
    res.setHeader("Allow", "POST, DELETE");
    res.status(405).end();
    return;
  }

  const headers: Record<string, string> = {};
  for (const name of ["content-type", "accept", "mcp-session-id", "last-event-id", "mcp-protocol-version"]) {
    const v = headerValue(req.headers[name]);
    if (v) headers[name] = v;
  }
  const incomingAuth = headerValue(req.headers.authorization);
  if (incomingAuth) headers["authorization"] = incomingAuth;

  const id = newRequestId();
  const payload: Omit<QueuedRequest, "id"> = {
    method: req.method ?? "POST",
    query: "",
    headers,
    body: rawBody ? rawBody.toString("utf8") : "",
  };

  try {
    await run([
      {
        sql: "INSERT INTO q_req (id, key, created, payload, taken) VALUES (?, ?, ?, ?, 0)",
        args: [text(id), text(key), int(Date.now()), text(JSON.stringify(payload))],
      },
    ]);

    const deadline = Date.now() + ANSWER_WAIT_MS;
    while (Date.now() < deadline) {
      const [r] = await run([{ sql: "SELECT payload FROM q_res WHERE id = ?", args: [text(id)] }]);
      const found = cell(r, 0, 0);
      if (found) {
        await run([{ sql: "DELETE FROM q_res WHERE id = ?", args: [text(id)] }]).catch(() => undefined);
        const answer = JSON.parse(found) as QueuedResponse;
        for (const [name, value] of Object.entries(answer.headers ?? {})) {
          if (value) res.setHeader(name, value);
        }
        res.status(answer.status >= 100 && answer.status < 600 ? answer.status : 502);
        res.end(answer.body ?? "");
        return;
      }
      await sleep(ANSWER_STEP_MS);
    }
    await run([{ sql: "DELETE FROM q_req WHERE id = ? AND taken = 0", args: [text(id)] }]).catch(
      () => undefined
    );
    res.status(504).json({
      jsonrpc: "2.0",
      id: rpcId,
      error: {
        code: -32002,
        message:
          "Rustudio did not answer in time. Keep Rustudio open on your phone with the MCP bridge ON.",
      },
    });
  } catch (err) {
    const detail = err instanceof Error ? err.message : "queue error";
    if (!res.headersSent) {
      res.status(502).json({
        jsonrpc: "2.0",
        id: rpcId,
        error: { code: -32003, message: `MCP relay queue error: ${detail}` },
      });
    }
  }
}
