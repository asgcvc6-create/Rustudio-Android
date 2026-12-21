import type { VercelRequest, VercelResponse } from "@vercel/node";
import { pollForRequests, queueConfigured } from "../lib/queue";
import { setCorsHeaders, validateKey } from "../lib/store";

/** The phone long-polls here for MCP calls that Claude has queued. */
export default async function handler(req: VercelRequest, res: VercelResponse): Promise<void> {
  setCorsHeaders(res);
  if (req.method === "OPTIONS") {
    res.status(204).end();
    return;
  }
  if (req.method !== "GET" && req.method !== "POST") {
    res.status(405).json({ ok: false, error: "Use GET." });
    return;
  }
  const rawKey = Array.isArray(req.query.key) ? req.query.key[0] : req.query.key;
  const keyCheck = validateKey(rawKey);
  if (!keyCheck.ok) {
    res.status(400).json({ ok: false, error: keyCheck.error });
    return;
  }
  if (!queueConfigured()) {
    res.status(501).json({
      ok: false,
      error:
        "Queue tunnel needs TURSO_DATABASE_URL and TURSO_AUTH_TOKEN in this relay's Vercel environment variables.",
    });
    return;
  }
  try {
    const requests = await pollForRequests(keyCheck.key);
    res.status(200).json({ ok: true, requests });
  } catch (err) {
    const message = err instanceof Error ? err.message : "poll failed";
    res.status(500).json({ ok: false, error: message });
  }
}
