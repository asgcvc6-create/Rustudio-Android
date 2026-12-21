import type { VercelRequest, VercelResponse } from "@vercel/node";
import { queueConfigured, storeResponse, validateRequestId, type QueuedResponse } from "../lib/queue";
import { setCorsHeaders, validateKey } from "../lib/store";

interface RespondBody {
  key?: unknown;
  id?: unknown;
  status?: unknown;
  headers?: unknown;
  body?: unknown;
}

function parseBody(req: VercelRequest): RespondBody {
  if (!req.body) return {};
  if (typeof req.body === "string") {
    try {
      return JSON.parse(req.body) as RespondBody;
    } catch {
      return {};
    }
  }
  return typeof req.body === "object" ? (req.body as RespondBody) : {};
}

/** The phone posts the answer to a queued MCP call here. */
export default async function handler(req: VercelRequest, res: VercelResponse): Promise<void> {
  setCorsHeaders(res);
  if (req.method === "OPTIONS") {
    res.status(204).end();
    return;
  }
  if (req.method !== "POST") {
    res.status(405).json({ ok: false, error: "Use POST." });
    return;
  }
  if (!queueConfigured()) {
    res.status(501).json({ ok: false, error: "Turso is not configured on this relay." });
    return;
  }
  const body = parseBody(req);
  const keyCheck = validateKey(body.key);
  if (!keyCheck.ok) {
    res.status(400).json({ ok: false, error: keyCheck.error });
    return;
  }
  if (!validateRequestId(body.id)) {
    res.status(400).json({ ok: false, error: "invalid request id" });
    return;
  }
  const status = typeof body.status === "number" ? body.status : 502;
  const headers: Record<string, string> = {};
  if (body.headers && typeof body.headers === "object") {
    for (const [name, value] of Object.entries(body.headers as Record<string, unknown>)) {
      if (typeof value === "string" && /^[A-Za-z0-9-]{1,64}$/.test(name)) headers[name] = value;
    }
  }
  const answer: QueuedResponse = {
    status,
    headers,
    body: typeof body.body === "string" ? body.body : "",
  };
  try {
    await storeResponse(body.id, answer);
    res.status(200).json({ ok: true });
  } catch (err) {
    const message = err instanceof Error ? err.message : "store failed";
    res.status(500).json({ ok: false, error: message });
  }
}
