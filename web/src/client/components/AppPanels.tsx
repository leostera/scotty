import { Badge, Banner, Button, Empty, Input, Surface, Text } from "@cloudflare/kumo";
import {
  AlarmIcon,
  ArrowsClockwiseIcon,
  CheckCircleIcon,
  CloudArrowUpIcon,
  DatabaseIcon,
  GavelIcon,
  GitBranchIcon,
  PaperPlaneTiltIcon,
  PlayIcon,
  QueueIcon,
  ShieldWarningIcon,
  SignOutIcon,
  TrashIcon,
  UserPlusIcon,
  WarningCircleIcon,
} from "@phosphor-icons/react";
import { useState } from "react";
import { type EventEntry, useActorSocket } from "../lib/useActorSocket";

function ScopeBar({
  label,
  value,
  onApply,
  status,
  done,
  onRefresh,
}: {
  label: string;
  value: string;
  onApply: (next: string) => void;
  status: "connecting" | "open" | "closed" | "error";
  done?: boolean;
  onRefresh?: () => void;
}) {
  const [draft, setDraft] = useState(value);
  const badgeVariant =
    status === "open" ? "success" : status === "connecting" ? "warning" : status === "error" ? "error" : "secondary";

  return (
    <div className="flex flex-wrap items-end justify-between gap-3 border-b border-kumo-hairline pb-4">
      <form
        className="flex flex-wrap items-end gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          const trimmed = draft.trim();
          if (trimmed) onApply(trimmed);
        }}
      >
        <Input
          label={label}
          size="sm"
          value={draft}
          onChange={(e) => setDraft(e.target.value)}
          placeholder="e.g. demo-1"
          className="w-44"
        />
        <Button type="submit" size="sm" variant="secondary">
          Switch DO
        </Button>
      </form>

      <div className="flex items-center gap-2">
        <Badge variant={badgeVariant}>WS: {status}</Badge>
        {done !== undefined && (
          <Badge variant={done ? "purple" : "neutral"}>{done ? "done = true" : "active"}</Badge>
        )}
        {onRefresh && (
          <Button size="sm" variant="ghost" onClick={onRefresh} aria-label="Refresh state">
            <ArrowsClockwiseIcon size={15} />
          </Button>
        )}
      </div>
    </div>
  );
}

function GuardBanner({ error }: { error: { status?: number; message: string } | null }) {
  if (!error) return null;
  return (
    <Banner
      icon={<ShieldWarningIcon size={18} weight="fill" />}
      variant={error.status === 409 ? "alert" : "error"}
      title={error.status === 409 ? "Spock require guard rejected (HTTP 409)" : `Error ${error.status ?? ""}`}
      description={error.message}
    />
  );
}

function EventLogCard({ events, onClear }: { events: EventEntry[]; onClear: () => void }) {
  return (
    <Surface className="rounded-xl border border-kumo-hairline p-4">
      <div className="mb-3 flex items-center justify-between">
        <Text variant="heading">Live Event Stream</Text>
        <Button size="xs" variant="ghost" onClick={onClear}>
          Clear
        </Button>
      </div>
      {events.length === 0 ? (
        <Text variant="secondary">Waiting for Durable Object events...</Text>
      ) : (
        <div className="max-h-60 space-y-1.5 overflow-y-auto pr-1 font-mono text-xs">
          {events.map((ev) => (
            <div
              key={ev.id}
              className="flex items-start justify-between gap-2 rounded-md border border-kumo-hairline bg-kumo-recessed px-2.5 py-1.5"
            >
              <div className="flex items-center gap-2 min-w-0">
                <Badge
                  variant={
                    ev.kind === "error"
                      ? "error"
                      : ev.kind === "event"
                        ? "info"
                        : ev.kind === "ack"
                          ? "success"
                          : "secondary"
                  }
                >
                  {ev.kind}
                </Badge>
                <span className="truncate text-kumo-default">{ev.title}</span>
              </div>
              <span className="shrink-0 text-kumo-subtle">{ev.ts}</span>
            </div>
          ))}
        </div>
      )}
    </Surface>
  );
}

/* ============================================================================
 * 1. CHAT ROOM (DO SQLite + Hibernatable WS)
 * ========================================================================== */

interface ChatState {
  members?: string[];
  messages?: (string | [string, string] | { sender?: string; user?: string; text?: string; msg?: string })[];
}

export function ChatPanel() {
  const [roomId, setRoomId] = useState("lobby");
  const [user, setUser] = useState("ada");
  const [msg, setMsg] = useState("");
  const sock = useActorSocket<ChatState>(`/ws/proxy/chat/rooms/${encodeURIComponent(roomId)}/ws`);

  const members = sock.state?.members ?? [];
  const messages = sock.state?.messages ?? [];

  return (
    <div className="space-y-4">
      <ScopeBar
        label="Room ID (DO instance)"
        value={roomId}
        onApply={setRoomId}
        status={sock.status}
        done={sock.done}
        onRefresh={sock.refreshState}
      />
      <GuardBanner error={sock.lastError} />

      <div className="grid gap-4 lg:grid-cols-3">
        <Surface className="space-y-4 rounded-xl border border-kumo-hairline p-4">
          <Text variant="heading">Actor Controls</Text>
          <Input
            label="User"
            size="sm"
            value={user}
            onChange={(e) => setUser(e.target.value)}
            placeholder="ada"
          />
          <div className="flex flex-wrap gap-2">
            <Button
              size="sm"
              variant="primary"
              onClick={() => sock.sendAction({ action: "join", user: user.trim() })}
            >
              <UserPlusIcon size={15} /> Join
            </Button>
            <Button
              size="sm"
              variant="secondary"
              onClick={() => sock.sendAction({ action: "leave", user: user.trim() })}
            >
              <SignOutIcon size={15} /> Leave
            </Button>
            <Button
              size="sm"
              variant="secondary-destructive"
              onClick={() => sock.sendAction({ action: "kick", user: user.trim() })}
            >
              Kick
            </Button>
          </div>

          <form
            className="space-y-2 border-t border-kumo-hairline pt-3"
            onSubmit={(e) => {
              e.preventDefault();
              if (!msg.trim()) return;
              sock.sendAction({ action: "post", user: user.trim(), text: msg.trim() });
              setMsg("");
            }}
          >
            <Input
              label="Post message"
              size="sm"
              value={msg}
              onChange={(e) => setMsg(e.target.value)}
              placeholder="Hello Cloudflare edge..."
            />
            <div className="flex flex-wrap gap-2">
              <Button type="submit" size="sm" variant="primary">
                <PaperPlaneTiltIcon size={15} /> Send
              </Button>
              <Button
                type="button"
                size="sm"
                variant="outline"
                onClick={() => sock.sendAction({ action: "post", user: "unjoined-ghost", text: "sneak" })}
              >
                Test 409 Guard
              </Button>
            </div>
          </form>

          <div className="border-t border-kumo-hairline pt-3">
            <div className="mb-2 flex items-center justify-between">
              <Text variant="secondary">Members ({members.length})</Text>
            </div>
            <div className="flex flex-wrap gap-1.5">
              {members.length === 0 ? (
                <Text variant="secondary">No members joined</Text>
              ) : (
                members.map((m) => (
                  <Badge key={m} variant="teal">
                    {m}
                  </Badge>
                ))
              )}
            </div>
          </div>
        </Surface>

        <Surface className="flex flex-col rounded-xl border border-kumo-hairline p-4 lg:col-span-2">
          <div className="mb-3 flex items-center justify-between">
            <Text variant="heading">Room Messages</Text>
            <Badge variant="neutral">{messages.length} / 100 bounded</Badge>
          </div>
          <div className="flex-1 space-y-2 overflow-y-auto max-h-80">
            {messages.length === 0 ? (
              <Empty
                title="No messages yet"
                description="Join as a user above, then post a message — or click 'Test 409 Guard' to watch Spock reject an unjoined sender."
              />
            ) : (
              messages.map((m, idx) => (
                <div
                  key={idx}
                  className="rounded-lg border border-kumo-hairline bg-kumo-recessed px-3 py-2 text-sm"
                >
                  {Array.isArray(m) ? (
                    <div className="flex items-baseline gap-2">
                      <Badge variant="primary">{String(m[0] ?? "user")}</Badge>
                      <span>{String(m[1] ?? "")}</span>
                    </div>
                  ) : typeof m === "string" ? (
                    <span>{m}</span>
                  ) : (
                    <div className="flex items-baseline gap-2">
                      <Badge variant="primary">{String(m.user ?? m.sender ?? "msg")}</Badge>
                      <span>{String(m.text ?? m.msg ?? JSON.stringify(m))}</span>
                    </div>
                  )}
                </div>
              ))
            )}
          </div>
        </Surface>
      </div>

      <EventLogCard events={sock.events} onClear={sock.clearEvents} />
    </div>
  );
}

/* ============================================================================
 * 2. DOCUMENT STORE (DO SQLite + real R2 + real KV + WS)
 * ========================================================================== */

interface DocStoreState {
  blobs?: { objects?: Record<string, string> };
  index?: { committed?: Record<string, string>; cached?: Record<string, string> };
}

export function DocStorePanel() {
  const [storeId, setStoreId] = useState("workbench");
  const [docId, setDocId] = useState("spec-1");
  const [body, setBody] = useState("hello from Cloudflare R2 + KV");
  const sock = useActorSocket<DocStoreState>(
    `/ws/proxy/doc-store/stores/${encodeURIComponent(storeId)}/ws`,
  );

  const r2Objects = sock.state?.blobs?.objects ?? {};
  const kvCommitted = sock.state?.index?.committed ?? {};
  const kvCached = sock.state?.index?.cached ?? {};
  const allKeys = Array.from(
    new Set([...Object.keys(r2Objects), ...Object.keys(kvCommitted), ...Object.keys(kvCached)]),
  );

  return (
    <div className="space-y-4">
      <ScopeBar
        label="Store ID (DO + R2/KV prefix)"
        value={storeId}
        onApply={setStoreId}
        status={sock.status}
        done={sock.done}
        onRefresh={sock.refreshState}
      />
      <GuardBanner error={sock.lastError} />

      <Surface className="rounded-xl border border-kumo-hairline p-4">
        <div className="grid gap-3 md:grid-cols-3">
          <Input
            label="Document ID"
            size="sm"
            value={docId}
            onChange={(e) => setDocId(e.target.value)}
            placeholder="doc-1"
          />
          <Input
            label="Blob Body (stored in real R2)"
            size="sm"
            value={body}
            onChange={(e) => setBody(e.target.value)}
            placeholder="Document payload..."
          />
          <div className="flex flex-wrap items-end gap-2">
            <Button
              size="sm"
              variant="primary"
              onClick={() => sock.sendAction({ action: "upload", id: docId.trim(), body })}
            >
              <CloudArrowUpIcon size={15} /> Upload
            </Button>
            <Button
              size="sm"
              variant="secondary"
              onClick={() => sock.sendAction({ action: "sync_cache", id: docId.trim() })}
            >
              <ArrowsClockwiseIcon size={15} /> Sync KV
            </Button>
            <Button
              size="sm"
              variant="secondary-destructive"
              onClick={() => sock.sendAction({ action: "remove", id: docId.trim() })}
            >
              <TrashIcon size={15} /> Remove
            </Button>
          </div>
        </div>
      </Surface>

      <div className="grid gap-4 md:grid-cols-3">
        <Surface className="rounded-xl border border-kumo-hairline p-4">
          <div className="mb-3 flex items-center justify-between">
            <div className="flex items-center gap-2">
              <DatabaseIcon size={16} />
              <Text variant="heading">R2 Blobs</Text>
            </div>
            <Badge variant="info">Strong</Badge>
          </div>
          {Object.keys(r2Objects).length === 0 ? (
            <Text variant="secondary">No R2 objects</Text>
          ) : (
            <div className="space-y-2 font-mono text-xs">
              {Object.entries(r2Objects).map(([k, v]) => (
                <div key={k} className="rounded-lg border border-kumo-hairline bg-kumo-recessed p-2.5">
                  <div className="font-semibold text-kumo-default">{k}</div>
                  <div className="mt-0.5 break-all text-kumo-subtle">{String(v)}</div>
                </div>
              ))}
            </div>
          )}
        </Surface>

        <Surface className="rounded-xl border border-kumo-hairline p-4">
          <div className="mb-3 flex items-center justify-between">
            <Text variant="heading">KV Committed</Text>
            <Badge variant="success">Write Target</Badge>
          </div>
          {Object.keys(kvCommitted).length === 0 ? (
            <Text variant="secondary">Empty</Text>
          ) : (
            <div className="space-y-2 font-mono text-xs">
              {Object.entries(kvCommitted).map(([k, v]) => (
                <div
                  key={k}
                  className="flex items-center justify-between rounded-lg border border-kumo-hairline bg-kumo-recessed p-2.5"
                >
                  <span>{k}</span>
                  <Badge variant={v === "Stored" ? "success" : "secondary"}>{String(v)}</Badge>
                </div>
              ))}
            </div>
          )}
        </Surface>

        <Surface className="rounded-xl border border-kumo-hairline p-4">
          <div className="mb-3 flex items-center justify-between">
            <Text variant="heading">KV Edge Cache</Text>
            <Badge variant="warning">Eventual</Badge>
          </div>
          {allKeys.length === 0 ? (
            <Text variant="secondary">Empty</Text>
          ) : (
            <div className="space-y-2 font-mono text-xs">
              {allKeys.map((k) => {
                const cached = kvCached[k];
                const committed = kvCommitted[k];
                const stale = cached !== committed;
                return (
                  <div
                    key={k}
                    className="flex items-center justify-between rounded-lg border border-kumo-hairline bg-kumo-recessed p-2.5"
                  >
                    <div>
                      <div className="font-semibold">{k}</div>
                      <div className="text-kumo-subtle">{cached ?? "(stale miss)"}</div>
                    </div>
                    {stale ? (
                      <Button
                        size="xs"
                        variant="outline"
                        onClick={() => sock.sendAction({ action: "sync_cache", id: k })}
                      >
                        Sync
                      </Button>
                    ) : (
                      <Badge variant="success">fresh</Badge>
                    )}
                  </div>
                );
              })}
            </div>
          )}
        </Surface>
      </div>

      <EventLogCard events={sock.events} onClear={sock.clearEvents} />
    </div>
  );
}

/* ============================================================================
 * 3. LIVE AUCTION (DO SQLite + DO Alarm + Hibernatable WS)
 * ========================================================================== */

interface AuctionState {
  status?: string;
  highest_bid?: number;
  has_winner?: boolean;
  winner?: string | { $tag?: string; args?: string[] };
  timer?: { scheduled?: boolean; fired?: number };
}

function formatOption(opt: AuctionState["winner"]): string {
  if (!opt || opt === "None") return "None";
  if (typeof opt === "string") return opt;
  if (opt.$tag === "Some" && Array.isArray(opt.args)) return String(opt.args[0] ?? "None");
  return JSON.stringify(opt);
}

export function AuctionPanel() {
  const [auctionId, setAuctionId] = useState("lot-42");
  const [bidder, setBidder] = useState("ada");
  const [amount, setAmount] = useState("10");
  const sock = useActorSocket<AuctionState>(
    `/ws/proxy/auction/auctions/${encodeURIComponent(auctionId)}/ws`,
  );

  const highest = sock.state?.highest_bid ?? 0;
  const statusStr = sock.state?.status ?? "Open";
  const winnerStr = formatOption(sock.state?.winner);
  const alarmScheduled = sock.state?.timer?.scheduled ?? false;

  return (
    <div className="space-y-4">
      <ScopeBar
        label="Auction ID (DO instance)"
        value={auctionId}
        onApply={setAuctionId}
        status={sock.status}
        done={sock.done}
        onRefresh={sock.refreshState}
      />
      <GuardBanner error={sock.lastError} />

      <div className="grid gap-4 md:grid-cols-3">
        <Surface className="rounded-xl border border-kumo-hairline p-4">
          <Text variant="secondary">Highest Bid</Text>
          <div className="mt-1 flex items-baseline gap-2">
            <span className="text-3xl font-semibold tracking-tight">${highest}</span>
            <Text variant="secondary">/ $1000 max</Text>
          </div>
          <div className="mt-2">
            <Badge variant={statusStr === "Open" ? "success" : "purple"}>{statusStr}</Badge>
          </div>
        </Surface>

        <Surface className="rounded-xl border border-kumo-hairline p-4">
          <Text variant="secondary">Leading Bidder</Text>
          <div className="mt-1 text-2xl font-semibold">{winnerStr}</div>
          <div className="mt-2">
            <Text variant="secondary">Invariant: winner implies bid &gt; 0</Text>
          </div>
        </Surface>

        <Surface className="rounded-xl border border-kumo-hairline p-4">
          <Text variant="secondary">DO Alarm Timer</Text>
          <div className="mt-1 flex items-center gap-2 text-lg font-semibold">
            <AlarmIcon size={20} />
            {alarmScheduled ? "Scheduled" : "Cleared"}
          </div>
          <div className="mt-2">
            <Badge variant={alarmScheduled ? "orange" : "secondary"}>
              fired: {sock.state?.timer?.fired ?? 0}
            </Badge>
          </div>
        </Surface>
      </div>

      <Surface className="rounded-xl border border-kumo-hairline p-4">
        <div className="flex flex-wrap items-end gap-3">
          <Input
            label="Bidder"
            size="sm"
            value={bidder}
            onChange={(e) => setBidder(e.target.value)}
            className="w-36"
          />
          <Input
            label="Bid Amount (MIN_INCREMENT = 10)"
            size="sm"
            value={amount}
            onChange={(e) => setAmount(e.target.value)}
            className="w-48"
          />
          <Button
            size="sm"
            variant="primary"
            onClick={() => sock.sendAction({ action: "bid", bidder: bidder.trim(), amount })}
          >
            <GavelIcon size={15} /> Place Bid
          </Button>
          <Button
            size="sm"
            variant="outline"
            onClick={() =>
              sock.sendAction({ action: "bid", bidder: bidder.trim(), amount: String(highest + 5) })
            }
          >
            Bid +$5 (409 guard)
          </Button>
          <Button
            size="sm"
            variant="secondary"
            onClick={() =>
              sock.sendAction({ action: "bid", bidder: bidder.trim(), amount: String(highest + 10) })
            }
          >
            Quick +$10
          </Button>
          <Button
            size="sm"
            variant="secondary-destructive"
            onClick={() => sock.sendAction({ action: "close" })}
          >
            Close Auction
          </Button>
        </div>
      </Surface>

      <EventLogCard events={sock.events} onClear={sock.clearEvents} />
    </div>
  );
}

/* ============================================================================
 * 4. JOB QUEUE (DO SQLite + real Cloudflare Queue + real R2 + WS)
 * ========================================================================== */

interface JobQueueState {
  jobs?: { pending?: string[]; delivered?: string[] };
  results?: { objects?: Record<string, string> };
  processed?: string[];
}

export function JobQueuePanel() {
  const [workspaceId, setWorkspaceId] = useState("pipeline-1");
  const [jobId, setJobId] = useState("job-1");
  const [output, setOutput] = useState("rendered-report.pdf");
  const sock = useActorSocket<JobQueueState>(
    `/ws/proxy/job-queue/workspaces/${encodeURIComponent(workspaceId)}/ws`,
  );

  const pending = sock.state?.jobs?.pending ?? [];
  const delivered = sock.state?.jobs?.delivered ?? [];
  const processed = sock.state?.processed ?? [];
  const results = sock.state?.results?.objects ?? {};

  return (
    <div className="space-y-4">
      <ScopeBar
        label="Workspace ID (DO + Queue + R2)"
        value={workspaceId}
        onApply={setWorkspaceId}
        status={sock.status}
        done={sock.done}
        onRefresh={sock.refreshState}
      />
      <GuardBanner error={sock.lastError} />

      <Surface className="rounded-xl border border-kumo-hairline p-4">
        <div className="grid gap-3 md:grid-cols-3">
          <Input
            label="Job ID"
            size="sm"
            value={jobId}
            onChange={(e) => setJobId(e.target.value)}
            placeholder="job-1"
          />
          <Input
            label="R2 Output Artifact"
            size="sm"
            value={output}
            onChange={(e) => setOutput(e.target.value)}
            placeholder="rendered-pdf"
          />
          <div className="flex flex-wrap items-end gap-2">
            <Button
              size="sm"
              variant="primary"
              onClick={() => sock.sendAction({ action: "submit", job: jobId.trim() })}
            >
              <QueueIcon size={15} /> Submit
            </Button>
            <Button
              size="sm"
              variant="secondary"
              onClick={() => sock.sendAction({ action: "complete", job: jobId.trim(), output })}
            >
              <CheckCircleIcon size={15} /> Complete
            </Button>
            <Button
              size="sm"
              variant="outline"
              onClick={() => sock.sendAction({ action: "queue_redeliver", job: jobId.trim() })}
            >
              <WarningCircleIcon size={15} /> Redeliver
            </Button>
          </div>
        </div>
      </Surface>

      <div className="grid gap-4 md:grid-cols-3">
        <Surface className="rounded-xl border border-kumo-hairline p-4">
          <div className="mb-2 flex items-center justify-between">
            <Text variant="heading">Queue Pending</Text>
            <Badge variant="orange">{pending.length}</Badge>
          </div>
          <div className="flex flex-wrap gap-1.5">
            {pending.length === 0 ? (
              <Text variant="secondary">No pending jobs</Text>
            ) : (
              pending.map((j, i) => (
                <Badge key={`${j}-${i}`} variant="orange">
                  {j}
                </Badge>
              ))
            )}
          </div>
          <div className="mt-4 border-t border-kumo-hairline pt-3">
            <Text variant="secondary">Delivered ({delivered.length})</Text>
            <div className="mt-1.5 flex flex-wrap gap-1.5">
              {delivered.map((j, i) => (
                <Badge key={`${j}-${i}`} variant="secondary">
                  {j}
                </Badge>
              ))}
            </div>
          </div>
        </Surface>

        <Surface className="rounded-xl border border-kumo-hairline p-4">
          <div className="mb-2 flex items-center justify-between">
            <Text variant="heading">Processed Set</Text>
            <Badge variant="success">{processed.length}</Badge>
          </div>
          <div className="flex flex-wrap gap-1.5">
            {processed.length === 0 ? (
              <Text variant="secondary">None processed yet</Text>
            ) : (
              processed.map((j) => (
                <Badge key={j} variant="success">
                  {j}
                </Badge>
              ))
            )}
          </div>
        </Surface>

        <Surface className="rounded-xl border border-kumo-hairline p-4">
          <div className="mb-2 flex items-center justify-between">
            <Text variant="heading">R2 Result Objects</Text>
            <Badge variant="info">{Object.keys(results).length}</Badge>
          </div>
          {Object.keys(results).length === 0 ? (
            <Text variant="secondary">No R2 artifacts yet</Text>
          ) : (
            <div className="space-y-1.5 font-mono text-xs">
              {Object.entries(results).map(([k, v]) => (
                <div key={k} className="rounded-md border border-kumo-hairline bg-kumo-recessed p-2">
                  <div className="font-semibold">{k}</div>
                  <div className="text-kumo-subtle">{String(v)}</div>
                </div>
              ))}
            </div>
          )}
        </Surface>
      </div>

      <EventLogCard events={sock.events} onClear={sock.clearEvents} />
    </div>
  );
}

/* ============================================================================
 * 5. TWO-PHASE COMMIT (Multi-DO Consensus: TM <-> ResourceManager Pool)
 * ========================================================================== */

interface DoSnapshot {
  actor: string;
  state: Record<string, unknown>;
  done: boolean;
  inbox: number;
  outbox: number;
  trace: { actor: string; id: string | null; kind: string; state: Record<string, unknown> }[];
}

interface TwoPhaseResponse {
  scopeId: string;
  tm: DoSnapshot;
  rms: Record<string, DoSnapshot>;
}

export function TwoPhasePanel() {
  const [txId, setTxId] = useState(`tx-${Math.floor(Date.now() / 1000) % 10000}`);
  const [rmsInput, setRmsInput] = useState("r1,r2,r3");
  const [busy, setBusy] = useState(false);
  const [data, setData] = useState<TwoPhaseResponse | null>(null);
  const [error, setError] = useState<string | null>(null);

  async function fetchState(id: string) {
    const res = await fetch(`/api/proxy/two-phase/tx/${encodeURIComponent(id)}`);
    if (!res.ok) {
      const txt = await res.text();
      throw new Error(`HTTP ${res.status}: ${txt}`);
    }
    const json = (await res.json()) as TwoPhaseResponse;
    setData(json);
  }

  async function startTx() {
    setBusy(true);
    setError(null);
    try {
      const rms = rmsInput
        .split(",")
        .map((s) => s.trim())
        .filter(Boolean);
      const res = await fetch(`/api/proxy/two-phase/tx/${encodeURIComponent(txId.trim())}/start`, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ rms }),
      });
      if (!res.ok) {
        const txt = await res.text();
        throw new Error(`HTTP ${res.status}: ${txt}`);
      }
      await fetchState(txId.trim());
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="space-y-4">
      <Surface className="rounded-xl border border-kumo-hairline p-4">
        <div className="flex flex-wrap items-end gap-3">
          <Input
            label="Transaction ID (Multi-DO Scope)"
            size="sm"
            value={txId}
            onChange={(e) => setTxId(e.target.value)}
            className="w-44"
          />
          <Input
            label="ResourceManager DO Pool (comma-separated)"
            size="sm"
            value={rmsInput}
            onChange={(e) => setRmsInput(e.target.value)}
            className="w-56"
          />
          <Button size="sm" variant="primary" loading={busy} onClick={startTx}>
            <PlayIcon size={15} /> Start 2PC Consensus
          </Button>
          <Button
            size="sm"
            variant="secondary"
            disabled={busy}
            onClick={() => {
              setError(null);
              fetchState(txId.trim()).catch((e) => setError(String(e)));
            }}
          >
            <ArrowsClockwiseIcon size={15} /> Inspect State
          </Button>
          <Button
            size="sm"
            variant="ghost"
            onClick={() => setTxId(`tx-${Math.floor(Math.random() * 90000) + 10000}`)}
          >
            New TX ID
          </Button>
        </div>
      </Surface>

      {error && (
        <Banner
          variant="error"
          icon={<ShieldWarningIcon size={18} weight="fill" />}
          title="Transaction request failed"
          description={error}
        />
      )}

      {!data ? (
        <Surface className="rounded-xl border border-kumo-hairline p-6">
          <Empty
            title="Ready to orchestrate real Cloudflare Durable Objects"
            description="Click 'Start 2PC Consensus' to spawn 1 TM Durable Object + N ResourceManager Durable Objects on Cloudflare's edge and watch them execute Spock's Two-Phase Commit protocol."
          />
        </Surface>
      ) : (
        <div className="space-y-4">
          <Surface className="rounded-xl border border-kumo-hairline p-4">
            <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
              <div className="flex items-center gap-2">
                <GitBranchIcon size={18} />
                <Text variant="heading">Coordinator DO · TM ({data.scopeId})</Text>
              </div>
              <div className="flex items-center gap-2">
                <Badge variant={data.tm.state.phase === "Committed" ? "success" : "warning"}>
                  {String(data.tm.state.phase)}
                </Badge>
                <Badge variant="neutral">inbox: {data.tm.inbox}</Badge>
                <Badge variant="neutral">outbox: {data.tm.outbox}</Badge>
                <Badge variant={data.tm.done ? "purple" : "secondary"}>
                  {data.tm.done ? "done" : "running"}
                </Badge>
              </div>
            </div>

            <div className="space-y-1.5 font-mono text-xs">
              {data.tm.trace.map((step, idx) => (
                <div
                  key={idx}
                  className="flex flex-wrap items-center justify-between gap-2 rounded-md border border-kumo-hairline bg-kumo-recessed px-3 py-1.5"
                >
                  <div className="flex items-center gap-2">
                    <Badge variant={step.kind.startsWith("auto:") ? "success" : "info"}>
                      {step.kind}
                    </Badge>
                    <span>{JSON.stringify(step.state)}</span>
                  </div>
                  <span className="text-kumo-subtle">step #{idx + 1}</span>
                </div>
              ))}
            </div>
          </Surface>

          <div className="grid gap-4 md:grid-cols-3">
            {Object.entries(data.rms).map(([id, rm]) => (
              <Surface key={id} className="rounded-xl border border-kumo-hairline p-4">
                <div className="mb-2 flex items-center justify-between">
                  <Text variant="heading">RM DO · {id}</Text>
                  <Badge variant={rm.state.phase === "RMCommitted" ? "success" : "warning"}>
                    {String(rm.state.phase)}
                  </Badge>
                </div>
                <div className="mb-3 flex gap-1.5">
                  <Badge variant="neutral">inbox: {rm.inbox}</Badge>
                  <Badge variant="neutral">outbox: {rm.outbox}</Badge>
                  {rm.done && <Badge variant="purple">done</Badge>}
                </div>
                <div className="space-y-1 font-mono text-xs">
                  {rm.trace.map((step, idx) => (
                    <div
                      key={idx}
                      className="rounded border border-kumo-hairline bg-kumo-recessed px-2 py-1"
                    >
                      <span className="font-semibold">{step.kind}</span> →{" "}
                      <span className="text-kumo-subtle">{String(step.state.phase)}</span>
                    </div>
                  ))}
                </div>
              </Surface>
            ))}
          </div>
        </div>
      )}
    </div>
  );
}
