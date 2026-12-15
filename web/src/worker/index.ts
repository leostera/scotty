import { Hono } from "hono";

import auctionScotty from "../../../examples/auction.scotty?raw";
import auctionSpock from "../../../examples/auction.spock?raw";
import chatScotty from "../../../examples/chat.scotty?raw";
import chatSpock from "../../../examples/chat.spock?raw";
import docStoreScotty from "../../../examples/doc_store.scotty?raw";
import docStoreSpock from "../../../examples/doc_store.spock?raw";
import jobQueueScotty from "../../../examples/job_queue.scotty?raw";
import jobQueueSpock from "../../../examples/job_queue.spock?raw";
import twoPhaseScotty from "../../../examples/two_phase.scotty?raw";
import twoPhaseSpock from "../../../examples/two_phase.spock?raw";

import alarmStdlib from "../../../lib/cloudflare/alarm.spock?raw";
import d1Stdlib from "../../../lib/cloudflare/d1.spock?raw";
import kvStdlib from "../../../lib/cloudflare/kv.spock?raw";
import queueStdlib from "../../../lib/cloudflare/queue.spock?raw";
import r2Stdlib from "../../../lib/cloudflare/r2.spock?raw";

interface Fetcher {
  fetch(input: RequestInfo | URL, init?: RequestInit): Promise<Response>;
}

interface Env {
  CHAT_APP: Fetcher;
  DOC_STORE_APP: Fetcher;
  AUCTION_APP: Fetcher;
  JOB_QUEUE_APP: Fetcher;
  TWO_PHASE_APP: Fetcher;
}

export interface AppCatalogEntry {
  id: "chat" | "doc-store" | "auction" | "job-queue" | "two-phase";
  name: string;
  tagline: string;
  worker: string;
  domain: string;
  transport: "ws" | "http";
  primitives: string[];
  models: { name: string; states: string; note: string }[];
  invariants: string[];
  spock: string;
  scotty: string;
}

const CATALOG: AppCatalogEntry[] = [
  {
    id: "chat",
    name: "Chat Room",
    tagline: "Bounded real-time room on SQLite Durable Objects + Hibernatable WebSockets",
    worker: "chat-app",
    domain: "scotty-chat.lostera.me.cloudflare.dev",
    transport: "ws",
    primitives: ["DO SQLite", "Hibernatable WS"],
    models: [{ name: "chat_bounded", states: "verified", note: "messages stay <= MAX_MESSAGES" }],
    invariants: ["messages_bounded"],
    spock: chatSpock,
    scotty: chatScotty,
  },
  {
    id: "doc-store",
    name: "Document Store",
    tagline: "Strongly consistent R2 blobs paired with eventually consistent KV metadata",
    worker: "doc-store-app",
    domain: "scotty-doc-store.lostera.me.cloudflare.dev",
    transport: "ws",
    primitives: ["DO SQLite", "R2 Bucket", "Workers KV", "Hibernatable WS"],
    models: [
      { name: "safe", states: "49 states", note: "every Stored index entry has a blob in R2" },
      {
        name: "kv_eventual_consistency_lag",
        states: "2 states (expected fail)",
        note: "proves cached KV lags behind committed writes until sync_cache",
      },
    ],
    invariants: ["stored_has_blob"],
    spock: docStoreSpock,
    scotty: docStoreScotty,
  },
  {
    id: "auction",
    name: "Live Auction",
    tagline: "Monotonic bidding guarded by Spock require clauses + DO Alarm closing timer",
    worker: "auction-app",
    domain: "scotty-auction.lostera.me.cloudflare.dev",
    transport: "ws",
    primitives: ["DO SQLite", "DO Alarm", "Hibernatable WS"],
    models: [
      { name: "fair_auction", states: "14 states", note: "bids stay in bounds & winner implies bid > 0" },
    ],
    invariants: ["bid_in_bounds", "winner_implies_positive_bid"],
    spock: auctionSpock,
    scotty: auctionScotty,
  },
  {
    id: "job-queue",
    name: "Idempotent Job Queue",
    tagline: "At-least-once Cloudflare Queue producer + idempotent R2 result store",
    worker: "job-queue-app",
    domain: "scotty-job-queue.lostera.me.cloudflare.dev",
    transport: "ws",
    primitives: ["DO SQLite", "Cloudflare Queue", "R2 Bucket", "Hibernatable WS"],
    models: [
      {
        name: "idempotent_queue",
        states: "16 states",
        note: "safe under duplicate queue_redeliver",
      },
    ],
    invariants: ["processed_has_r2_output"],
    spock: jobQueueSpock,
    scotty: jobQueueScotty,
  },
  {
    id: "two-phase",
    name: "Two-Phase Commit",
    tagline: "Multi-DO consensus: TM coordinator orchestrating N ResourceManager DOs",
    worker: "two-phase-app",
    domain: "scotty-two-phase.lostera.me.cloudflare.dev",
    transport: "http",
    primitives: ["Multi-DO SQLite", "Transactional Outbox", "Auto-Commit", "JS Hook"],
    models: [
      { name: "ideal", states: "verified", note: "no faults" },
      { name: "durable_object", states: "verified", note: "DO network fault model" },
      { name: "lossy_net", states: "50-seed DO-DST", note: "drop + duplicate + reorder + crash" },
    ],
    invariants: ["consistent"],
    spock: twoPhaseSpock,
    scotty: twoPhaseScotty,
  },
];

const STDLIB = [
  { name: "lib/cloudflare/r2.spock", service: "R2", code: r2Stdlib },
  { name: "lib/cloudflare/kv.spock", service: "KV", code: kvStdlib },
  { name: "lib/cloudflare/queue.spock", service: "Queue", code: queueStdlib },
  { name: "lib/cloudflare/alarm.spock", service: "Alarm", code: alarmStdlib },
  { name: "lib/cloudflare/d1.spock", service: "D1", code: d1Stdlib },
];

function bindingFor(env: Env, appId: string): Fetcher | null {
  switch (appId) {
    case "chat":
      return env.CHAT_APP;
    case "doc-store":
      return env.DOC_STORE_APP;
    case "auction":
      return env.AUCTION_APP;
    case "job-queue":
      return env.JOB_QUEUE_APP;
    case "two-phase":
      return env.TWO_PHASE_APP;
    default:
      return null;
  }
}

const app = new Hono<{ Bindings: Env }>();

app.get("/api/health", (c) => {
  return c.json({
    ok: true,
    service: "scotty-apps",
    accessEmail: c.req.header("Cf-Access-Authenticated-User-Email") ?? null,
    hasAccessJwt: Boolean(c.req.header("Cf-Access-Jwt-Assertion")),
  });
});

app.get("/api/catalog", (c) => {
  return c.json({
    apps: CATALOG,
    stdlib: STDLIB,
    accessEmail: c.req.header("Cf-Access-Authenticated-User-Email") ?? null,
  });
});

app.all("/api/proxy/:app/*", async (c) => {
  const appId = c.req.param("app");
  const target = bindingFor(c.env, appId);
  if (!target) {
    return c.json({ error: `unknown app: ${appId}` }, 404);
  }
  const incomingUrl = new URL(c.req.url);
  const prefix = `/api/proxy/${appId}`;
  const forwardPath = incomingUrl.pathname.slice(prefix.length) || "/";
  const forwardUrl = new URL(forwardPath + incomingUrl.search, "https://internal.scotty");

  const headers = new Headers(c.req.raw.headers);
  headers.delete("host");
  const init: RequestInit = {
    method: c.req.method,
    headers,
  };
  if (c.req.method !== "GET" && c.req.method !== "HEAD") {
    init.body = await c.req.raw.arrayBuffer();
  }
  return target.fetch(new Request(forwardUrl.toString(), init));
});

app.get("/ws/proxy/:app/*", async (c) => {
  const appId = c.req.param("app");
  const target = bindingFor(c.env, appId);
  if (!target) {
    return c.json({ error: `unknown app: ${appId}` }, 404);
  }
  const incomingUrl = new URL(c.req.url);
  const prefix = `/ws/proxy/${appId}`;
  const forwardPath = incomingUrl.pathname.slice(prefix.length) || "/";
  const forwardUrl = new URL(forwardPath + incomingUrl.search, "https://internal.scotty");

  const headers = new Headers(c.req.raw.headers);
  headers.delete("host");
  return target.fetch(new Request(forwardUrl.toString(), { method: "GET", headers }));
});

export default app;
