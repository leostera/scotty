// Scotty Durable Objects Runtime + Deterministic Simulator (RFD0001).
// Zero external dependencies: runs identically on Cloudflare Workers (DO SQLite)
// and locally in Node/Bun for `scotty sim`.

export class RequireError extends Error {
  constructor(msg = "require guard failed") {
    super(msg);
    this.name = "RequireError";
  }
}

export function __eq(a, b) {
  if (a === b) return true;
  if (a == null || b == null) return false;
  if (typeof a !== typeof b) return false;
  if (Array.isArray(a)) {
    if (!Array.isArray(b) || a.length !== b.length) return false;
    for (let i = 0; i < a.length; i++) {
      if (!__eq(a[i], b[i])) return false;
    }
    return true;
  }
  if (typeof a === "object") {
    const ka = Object.keys(a).sort();
    const kb = Object.keys(b).sort();
    if (ka.length !== kb.length) return false;
    for (let i = 0; i < ka.length; i++) {
      if (ka[i] !== kb[i] || !__eq(a[ka[i]], b[kb[i]])) return false;
    }
    return true;
  }
  return false;
}

export function __canon(v) {
  if (v === null || typeof v !== "object") return JSON.stringify(v);
  if (Array.isArray(v)) return "[" + v.map(__canon).join(",") + "]";
  const keys = Object.keys(v).sort();
  return "{" + keys.map((k) => JSON.stringify(k) + ":" + __canon(v[k])).join(",") + "}";
}

export function __set(items) {
  const seen = new Map();
  for (const item of items) {
    seen.set(__canon(item), item);
  }
  return [...seen.entries()].sort((a, b) => (a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : 0)).map((e) => e[1]);
}

export function __setHas(set, item) {
  const k = __canon(item);
  for (const x of set) {
    if (__canon(x) === k) return true;
  }
  return false;
}

export function __setUnion(a, b) {
  return __set([...a, ...b]);
}

export function __setDiff(a, b) {
  const drop = new Set(b.map(__canon));
  return a.filter((x) => !drop.has(__canon(x)));
}

export function __setInter(a, b) {
  const keep = new Set(b.map(__canon));
  return a.filter((x) => keep.has(__canon(x)));
}

export function __in(lhs, rhs) {
  if (Array.isArray(rhs)) return __setHas(rhs, lhs);
  if (rhs && typeof rhs === "object") return Object.prototype.hasOwnProperty.call(rhs, String(lhs));
  return false;
}

export function __tag(tag, args) {
  return args.length === 0 ? tag : { $tag: tag, args };
}

export function __msgTag(msg) {
  if (typeof msg === "string") return msg;
  if (msg && typeof msg === "object" && typeof msg.$tag === "string") return msg.$tag;
  return null;
}

export function __msgArgs(msg) {
  if (msg && typeof msg === "object" && Array.isArray(msg.args)) return msg.args;
  return [];
}

// ---------------------------------------------------------------------------
// Cloudflare Standard Library (`use cloudflare::*`) Runtime & Effect Helpers
// ---------------------------------------------------------------------------

export function __cfR2Empty() {
  return { objects: {} };
}
export function __cfR2Has(r2, k) {
  return Object.prototype.hasOwnProperty.call(r2.objects || {}, String(k));
}
export function __cfR2Put(r2, k, v, stepCtx, binding) {
  if (stepCtx && binding) stepCtx.cfEffect("r2", binding, "put", [String(k), v]);
  return { objects: { ...(r2.objects || {}), [String(k)]: v } };
}
export function __cfR2PutIfAbsent(r2, k, v, stepCtx, binding) {
  if (__cfR2Has(r2, k)) return r2;
  if (stepCtx && binding) stepCtx.cfEffect("r2", binding, "put_if_absent", [String(k), v]);
  return { objects: { ...(r2.objects || {}), [String(k)]: v } };
}
export function __cfR2Delete(r2, k, stepCtx, binding) {
  if (stepCtx && binding) stepCtx.cfEffect("r2", binding, "delete", [String(k)]);
  const next = { ...(r2.objects || {}) };
  delete next[String(k)];
  return { objects: next };
}

export function __cfKVEmpty() {
  return { committed: {}, cached: {} };
}
export function __cfKVHasCommitted(kv, k) {
  return Object.prototype.hasOwnProperty.call(kv.committed || {}, String(k));
}
export function __cfKVHasCached(kv, k) {
  return Object.prototype.hasOwnProperty.call(kv.cached || {}, String(k));
}
export function __cfKVPut(kv, k, v, stepCtx, binding) {
  if (stepCtx && binding) stepCtx.cfEffect("kv", binding, "put", [String(k), v]);
  return {
    committed: { ...(kv.committed || {}), [String(k)]: v },
    cached: { ...(kv.cached || {}) },
  };
}
export function __cfKVDelete(kv, k, stepCtx, binding) {
  if (stepCtx && binding) stepCtx.cfEffect("kv", binding, "delete", [String(k)]);
  const nextCommitted = { ...(kv.committed || {}) };
  delete nextCommitted[String(k)];
  return { committed: nextCommitted, cached: { ...(kv.cached || {}) } };
}
export function __cfKVSyncKey(kv, k) {
  const nextCached = { ...(kv.cached || {}) };
  if (__cfKVHasCommitted(kv, k)) {
    nextCached[String(k)] = kv.committed[String(k)];
  } else {
    delete nextCached[String(k)];
  }
  return { committed: { ...(kv.committed || {}) }, cached: nextCached };
}
export function __cfKVEvictCache(kv, k) {
  const nextCached = { ...(kv.cached || {}) };
  delete nextCached[String(k)];
  return { committed: { ...(kv.committed || {}) }, cached: nextCached };
}

export function __cfQueueEmpty() {
  return { pending: [], delivered: [] };
}
export function __cfQueueEnqueue(q, m, stepCtx, binding) {
  if (stepCtx && binding) stepCtx.cfEffect("queue", binding, "send", [m]);
  return { pending: __setUnion(q.pending || [], [m]), delivered: q.delivered || [] };
}
export function __cfQueueHasPending(q, m) {
  return __setHas(q.pending || [], m);
}
export function __cfQueueMarkDelivered(q, m) {
  return {
    pending: __setDiff(q.pending || [], [m]),
    delivered: __setUnion(q.delivered || [], [m]),
  };
}
export function __cfQueueRedeliver(q, m) {
  if (!__setHas(q.delivered || [], m)) return q;
  return { pending: __setUnion(q.pending || [], [m]), delivered: q.delivered || [] };
}

export function __cfAlarmEmpty() {
  return { scheduled: false, fired: 0 };
}
export function __cfAlarmIsScheduled(a) {
  return Boolean(a && a.scheduled);
}
export function __cfAlarmSet(a, stepCtx, binding) {
  if (stepCtx && binding) stepCtx.cfEffect("alarm", binding, "set", []);
  return { scheduled: true, fired: (a && a.fired) || 0 };
}
export function __cfAlarmCancel(a, stepCtx, binding) {
  if (stepCtx && binding) stepCtx.cfEffect("alarm", binding, "cancel", []);
  return { scheduled: false, fired: (a && a.fired) || 0 };
}
export function __cfAlarmFire(a) {
  return { scheduled: false, fired: ((a && a.fired) || 0) + 1 };
}

export function __cfD1Empty() {
  return { rows: {} };
}
export function __cfD1Has(d1, k) {
  return Object.prototype.hasOwnProperty.call(d1.rows || {}, String(k));
}
export function __cfD1Upsert(d1, k, v, stepCtx, binding) {
  if (stepCtx && binding) stepCtx.cfEffect("d1", binding, "upsert", [String(k), v]);
  return { rows: { ...(d1.rows || {}), [String(k)]: v } };
}
export function __cfD1Delete(d1, k, stepCtx, binding) {
  if (stepCtx && binding) stepCtx.cfEffect("d1", binding, "delete", [String(k)]);
  const next = { ...(d1.rows || {}) };
  delete next[String(k)];
  return { rows: next };
}

/**
 * Adapter around Cloudflare DO SQLite (`ctx.storage.sql`) or SimSql.
 */
class SqlStore {
  constructor(storage) {
    this.storage = storage;
    this.sql = storage.sql;
    this.initialized = false;
  }

  ensureSchema() {
    if (this.initialized) return;
    this.sql.exec(`
      CREATE TABLE IF NOT EXISTS _scotty_kv (
        key TEXT PRIMARY KEY,
        val TEXT NOT NULL
      );
      CREATE TABLE IF NOT EXISTS _scotty_inbox (
        seq INTEGER PRIMARY KEY AUTOINCREMENT,
        msg_id TEXT NOT NULL,
        msg TEXT NOT NULL
      );
      CREATE TABLE IF NOT EXISTS _scotty_outbox (
        seq INTEGER PRIMARY KEY AUTOINCREMENT,
        msg_id TEXT NOT NULL,
        target_field TEXT NOT NULL,
        target_key TEXT,
        msg TEXT NOT NULL
      );
      CREATE TABLE IF NOT EXISTS _scotty_seen (
        key TEXT PRIMARY KEY
      );
      CREATE TABLE IF NOT EXISTS _scotty_trace (
        seq INTEGER PRIMARY KEY AUTOINCREMENT,
        entry TEXT NOT NULL
      );
    `);
    this.initialized = true;
  }

  getKv(key) {
    this.ensureSchema();
    const rows = [...this.sql.exec("SELECT val FROM _scotty_kv WHERE key = ?", key)];
    return rows.length > 0 ? JSON.parse(rows[0].val) : null;
  }

  setKv(key, val) {
    this.ensureSchema();
    this.sql.exec(
      "INSERT OR REPLACE INTO _scotty_kv (key, val) VALUES (?, ?)",
      key,
      JSON.stringify(val),
    );
  }

  hasSeen(key) {
    this.ensureSchema();
    const rows = [...this.sql.exec("SELECT key FROM _scotty_seen WHERE key = ?", key)];
    return rows.length > 0;
  }

  markSeen(key) {
    this.ensureSchema();
    this.sql.exec("INSERT OR IGNORE INTO _scotty_seen (key) VALUES (?)", key);
  }

  inboxList() {
    this.ensureSchema();
    return [...this.sql.exec("SELECT seq, msg_id, msg FROM _scotty_inbox ORDER BY seq ASC")].map(
      (r) => ({ seq: r.seq, msgId: r.msg_id, msg: JSON.parse(r.msg) }),
    );
  }

  inboxPush(msgId, msg) {
    this.ensureSchema();
    this.sql.exec(
      "INSERT INTO _scotty_inbox (msg_id, msg) VALUES (?, ?)",
      msgId,
      JSON.stringify(msg),
    );
  }

  inboxRemove(seq) {
    this.ensureSchema();
    this.sql.exec("DELETE FROM _scotty_inbox WHERE seq = ?", seq);
  }

  inboxClear() {
    this.ensureSchema();
    this.sql.exec("DELETE FROM _scotty_inbox");
  }

  outboxList() {
    this.ensureSchema();
    return [
      ...this.sql.exec(
        "SELECT seq, msg_id, target_field, target_key, msg FROM _scotty_outbox ORDER BY seq ASC",
      ),
    ].map((r) => ({
      seq: r.seq,
      msgId: r.msg_id,
      targetField: r.target_field,
      targetKey: r.target_key,
      msg: JSON.parse(r.msg),
    }));
  }

  outboxPush(msgId, targetField, targetKey, msg) {
    this.ensureSchema();
    this.sql.exec(
      "INSERT INTO _scotty_outbox (msg_id, target_field, target_key, msg) VALUES (?, ?, ?, ?)",
      msgId,
      targetField,
      targetKey ?? null,
      JSON.stringify(msg),
    );
  }

  outboxRemove(seq) {
    this.ensureSchema();
    this.sql.exec("DELETE FROM _scotty_outbox WHERE seq = ?", seq);
  }

  appendTrace(entry) {
    this.ensureSchema();
    this.sql.exec("INSERT INTO _scotty_trace (entry) VALUES (?)", JSON.stringify(entry));
  }

  traceList() {
    this.ensureSchema();
    return [...this.sql.exec("SELECT entry FROM _scotty_trace ORDER BY seq ASC")].map((r) =>
      JSON.parse(r.entry),
    );
  }
}

/**
 * Base class for every compiled Spock actor Durable Object.
 */
export class ScottyDurableObject {
  constructor(ctx, env, spec) {
    this.ctx = ctx;
    this.env = env;
    this.spec = spec;
    this.store = new SqlStore(ctx.storage);
    this._volatileState = null;
    this._ephemeralInbox = [];
    this._ephemeralSeq = 1;
    this._msgCounter = 0;
  }

  _meta() {
    return this.store.getKv("meta") || { scopeId: "default", actorId: null, domains: {} };
  }

  _setMeta(meta) {
    this.store.setKv("meta", meta);
  }

  _loadState() {
    if (this.spec.stateStorage === "volatile") {
      if (this._volatileState === null) {
        this._volatileState = this.spec.init();
      }
      return this._volatileState;
    }
    let state = this.store.getKv("state");
    if (state === null) {
      state = this.spec.init();
      this.store.setKv("state", state);
    }
    return state;
  }

  _saveState(nextState) {
    if (this.spec.stateStorage === "volatile") {
      this._volatileState = nextState;
      return;
    }
    this.store.setKv("state", nextState);
  }

  _inboxList() {
    if (this.spec.mailbox.durability === "Ephemeral") {
      return [...this._ephemeralInbox];
    }
    return this.store.inboxList();
  }

  _inboxPush(msgId, msg) {
    if (this.spec.mailbox.durability === "Ephemeral") {
      this._ephemeralInbox.push({ seq: this._ephemeralSeq++, msgId, msg });
      return;
    }
    this.store.inboxPush(msgId, msg);
  }

  _inboxRemove(seq) {
    if (this.spec.mailbox.durability === "Ephemeral") {
      this._ephemeralInbox = this._ephemeralInbox.filter((m) => m.seq !== seq);
      return;
    }
    this.store.inboxRemove(seq);
  }

  _inboxClear() {
    if (this.spec.mailbox.durability === "Ephemeral") {
      this._ephemeralInbox = [];
      return;
    }
    this.store.inboxClear();
  }

  _isDone(state) {
    return this.spec.done ? Boolean(this.spec.done(state)) : false;
  }

  _makeStepCtx(meta) {
    const sends = [];
    return {
      actorId: meta.actorId,
      scopeId: meta.scopeId,
      domains: meta.domains || {},
      send: (targetField, targetKey, msg) => {
        sends.push({ targetField, targetKey: targetKey ?? null, msg });
      },
      sendAll: (idType, targetField, msg) => {
        const members = (meta.domains && meta.domains[idType]) || [];
        for (const m of members) {
          sends.push({ targetField, targetKey: m, msg });
        }
      },
      cfEffect: (service, binding, op, args) => {
        sends.push({
          targetField: `__cf:${service}:${binding}`,
          targetKey: null,
          msg: { op, args },
        });
      },
      sends,
    };
  }

  _commitTransition(kind, prevState, nextState, sends, consumedInboxSeq, msgId) {
    const run = () => {
      this._saveState(nextState);
      if (consumedInboxSeq != null) {
        this._inboxRemove(consumedInboxSeq);
      }
      if (msgId && this.spec.mailbox.multiplicity === "Deduplicated") {
        this.store.markSeen(`id:${msgId}`);
      }
      if (this.spec.mailbox.durability === "Ephemeral" && this._isDone(nextState)) {
        this._inboxClear();
      }
      for (const s of sends) {
        const outId = `${this._meta().scopeId}:${this.spec.actorName}:${this._meta().actorId ?? "singleton"}:${Date.now()}:${++this._msgCounter}`;
        this.store.outboxPush(outId, s.targetField, s.targetKey, s.msg);
      }
      this.store.appendTrace({
        actor: this.spec.actorName,
        id: this._meta().actorId,
        kind,
        state: nextState,
      });
    };

    if (typeof this.ctx.storage.transactionSync === "function") {
      this.ctx.storage.transactionSync(run);
    } else {
      run();
    }
  }

  async configure({ scopeId, actorId, domains }) {
    const cur = this._meta();
    const nextMeta = {
      scopeId: scopeId ?? cur.scopeId,
      actorId: actorId !== undefined ? actorId : cur.actorId,
      domains: { ...(cur.domains || {}), ...(domains || {}) },
    };
    this._setMeta(nextMeta);
    this._loadState();

    // Schedule any configured timeout alarms if not already done.
    if (this.spec.timeouts && this.spec.timeouts.length > 0 && !this._isDone(this._loadState())) {
      const earliest = Math.min(...this.spec.timeouts.map((t) => t.durationMs));
      if (typeof this.ctx.storage.setAlarm === "function") {
        await this.ctx.storage.setAlarm(Date.now() + earliest);
      }
    }
    return { ok: true, state: this._loadState(), meta: nextMeta };
  }

  async getState() {
    const state = this._loadState();
    return {
      actor: this.spec.actorName,
      state,
      done: this._isDone(state),
      domains: this._meta().domains || {},
      inbox: this._inboxList().length,
      outbox: this.store.outboxList().length,
      trace: this.store.traceList(),
    };
  }

  async invokeAction(actionName, args = []) {
    const fn = this.spec.actions && this.spec.actions[actionName];
    if (!fn) {
      return { ok: false, status: 404, error: `unknown action ${actionName}` };
    }
    const paramTypes = (this.spec.actionParamTypes && this.spec.actionParamTypes[actionName]) || [];
    const coercedArgs = args.map((val, idx) => {
      if (paramTypes[idx] === "Int" || paramTypes[idx] === "Nat") {
        const n = Number(val);
        return Number.isFinite(n) ? Math.trunc(n) : val;
      }
      return val;
    });
    const prevState = this._loadState();
    if (this._isDone(prevState)) {
      return { ok: false, status: 409, error: "actor already done", state: prevState };
    }
    const meta = this._meta();
    const stepCtx = this._makeStepCtx(meta);
    let nextState;
    try {
      nextState = fn(prevState, coercedArgs, stepCtx);
    } catch (err) {
      if (err instanceof RequireError) {
        return { ok: false, status: 409, error: err.message, state: prevState };
      }
      throw err;
    }
    this._commitTransition(`action:${actionName}`, prevState, nextState, stepCtx.sends, null, null);
    await this._runAfterHook(actionName, nextState, coercedArgs);
    await this._postCommit();
    const finalState = this._loadState();
    const finalDone = this._isDone(finalState);
    if (this.spec.broadcasts && this.spec.broadcasts.includes(actionName)) {
      this.broadcast({
        type: "event",
        actor: this.spec.actorName,
        action: actionName,
        args: coercedArgs,
        state: finalState,
        done: finalDone,
      });
    }
    return { ok: true, status: 200, state: finalState, done: finalDone };
  }

  _getOpenWebSockets() {
    if (typeof this.ctx.getWebSockets === "function") {
      return this.ctx.getWebSockets();
    }
    return [];
  }

  broadcast(payload) {
    const text = typeof payload === "string" ? payload : JSON.stringify(payload);
    for (const ws of this._getOpenWebSockets()) {
      try {
        ws.send(text);
      } catch {
        // Ignore sockets closed between hibernation turns.
      }
    }
  }

  async handleWebSocket(request) {
    const upgrade = request.headers.get("Upgrade") || request.headers.get("upgrade");
    if (!upgrade || upgrade.toLowerCase() !== "websocket") {
      return new Response("Expected Upgrade: websocket", { status: 426 });
    }
    const PairCtor = globalThis.WebSocketPair || this.env.__SCOTTY_SIM_WS_PAIR;
    if (!PairCtor) {
      return new Response("WebSocketPair unavailable in this runtime", { status: 501 });
    }
    const pair = new PairCtor();
    const [client, server] = Object.values(pair);
    if (typeof this.ctx.acceptWebSocket === "function") {
      this.ctx.acceptWebSocket(server);
    } else if (typeof server.accept === "function") {
      server.accept();
    }
    const state = this._loadState();
    server.send(
      JSON.stringify({
        type: "snapshot",
        actor: this.spec.actorName,
        state,
        done: this._isDone(state),
      }),
    );
    return new Response(null, { status: 101, webSocket: client });
  }

  async webSocketMessage(ws, rawMessage) {
    let data;
    try {
      const text = typeof rawMessage === "string" ? rawMessage : new TextDecoder().decode(rawMessage);
      data = JSON.parse(text);
    } catch {
      ws.send(JSON.stringify({ type: "error", status: 400, error: "invalid JSON message" }));
      return;
    }

    const action = data.action || data.type;
    if (!action || typeof action !== "string") {
      ws.send(JSON.stringify({ type: "error", status: 400, error: "missing `action` field" }));
      return;
    }
    if (action === "state" || action === "snapshot") {
      const state = this._loadState();
      ws.send(JSON.stringify({ type: "snapshot", actor: this.spec.actorName, state, done: this._isDone(state) }));
      return;
    }

    let args;
    if (Array.isArray(data.args)) {
      args = data.args;
    } else {
      const paramNames = (this.spec.actionParams && this.spec.actionParams[action]) || [];
      args = paramNames.map((p) => data[p]);
    }

    const res = await this.invokeAction(action, args);
    if (res.ok) {
      ws.send(JSON.stringify({ type: "ack", action, ok: true, state: res.state, done: res.done }));
    } else {
      ws.send(JSON.stringify({ type: "error", action, status: res.status || 409, error: res.error }));
    }
  }

  async webSocketClose(ws, code, reason) {
    try {
      ws.close(code || 1000, reason || "closed");
    } catch {
      // Already closed.
    }
  }

  async webSocketError(ws) {
    try {
      ws.close(1011, "websocket error");
    } catch {
      // Already closed.
    }
  }

  async deliver(msgId, msg) {
    const { multiplicity, cap } = this.spec.mailbox;
    if (multiplicity === "Deduplicated") {
      const payloadKey = `msg:${__canon(msg)}`;
      if ((msgId && this.store.hasSeen(`id:${msgId}`)) || this.store.hasSeen(payloadKey)) {
        return { ok: true, deduplicated: true, state: this._loadState() };
      }
      this.store.markSeen(payloadKey);
    }
    const inbox = this._inboxList();
    if (cap != null && inbox.length >= cap) {
      return { ok: false, status: 429, error: "mailbox capacity reached" };
    }
    this._inboxPush(msgId || `anon:${++this._msgCounter}`, msg);
    await this.drainInbox();
    return { ok: true, state: this._loadState(), done: this._isDone(this._loadState()) };
  }

  async drainInbox() {
    let progressed = true;
    while (progressed) {
      progressed = false;
      const prevState = this._loadState();
      if (this._isDone(prevState)) break;
      const inbox = this._inboxList();
      if (inbox.length === 0) break;

      const meta = this._meta();
      const ordering = this.spec.mailbox.ordering;
      const candidates = ordering === "Ordered" ? [inbox[0]] : inbox;

      for (const item of candidates) {
        const res = this._tryReceiveOne(prevState, item.msg, meta);
        if (res) {
          this._commitTransition(
            `recv:${__msgTag(item.msg)}`,
            prevState,
            res.nextState,
            res.sends,
            item.seq,
            item.msgId,
          );
          progressed = true;
          await this._postCommit();
          break;
        }
        if (ordering === "Ordered") break;
      }
    }
  }

  _tryReceiveOne(state, msg, meta) {
    const handlers = this.spec.receiveHandlers || [];
    const tag = __msgTag(msg);
    const args = __msgArgs(msg);
    for (const h of handlers) {
      if (h.guard && !h.guard(state, meta)) continue;
      for (const arm of h.arms) {
        if (arm.tag !== tag) continue;
        const stepCtx = this._makeStepCtx(meta);
        try {
          const nextState = arm.exec(state, args, stepCtx);
          if (nextState !== undefined) {
            return { nextState, sends: stepCtx.sends };
          }
        } catch (err) {
          if (err instanceof RequireError) continue;
          throw err;
        }
      }
    }
    return null;
  }

  async stepLocal(input = {}, forcedBranch = null) {
    const prevState = this._loadState();
    if (this._isDone(prevState)) {
      return { ok: false, reason: "done", state: prevState };
    }
    const meta = this._meta();
    const groups = this.spec.localBranches || [];
    for (const g of groups) {
      if (g.guard && !g.guard(prevState, meta)) continue;
      if (g.branches.length === 0) continue;

      let idx = forcedBranch;
      if (idx == null && typeof this.spec.decide === "function") {
        idx = await this.spec.decide({
          id: meta.actorId,
          scopeId: meta.scopeId,
          state: prevState,
          input,
          branchCount: g.branches.length,
        });
      }
      if (idx == null || idx < 0 || idx >= g.branches.length) {
        idx = 0;
      }

      const stepCtx = this._makeStepCtx(meta);
      try {
        const nextState = g.branches[idx](prevState, stepCtx);
        this._commitTransition(`local:${idx}`, prevState, nextState, stepCtx.sends, null, null);
        await this._postCommit();
        return { ok: true, branch: idx, state: this._loadState(), done: this._isDone(this._loadState()) };
      } catch (err) {
        if (err instanceof RequireError) {
          return { ok: false, reason: "require_failed", state: prevState };
        }
        throw err;
      }
    }
    return { ok: false, reason: "no_enabled_local_branch", state: prevState };
  }

  async _runAfterHook(actionName, state, args) {
    const hook = this.spec.afterHooks && this.spec.afterHooks[actionName];
    if (typeof hook === "function") {
      await hook({ id: this._meta().actorId, scopeId: this._meta().scopeId, state, args, env: this.env });
    }
  }

  async _postCommit() {
    // 1. Run `auto <action>` rules until fixed point.
    if (this.spec.autos && this.spec.autos.length > 0) {
      let fired = true;
      while (fired) {
        fired = false;
        const cur = this._loadState();
        if (this._isDone(cur)) break;
        for (const actionName of this.spec.autos) {
          const fn = this.spec.actions[actionName];
          if (!fn) continue;
          const meta = this._meta();
          const stepCtx = this._makeStepCtx(meta);
          try {
            const nextState = fn(cur, [], stepCtx);
            this._commitTransition(`auto:${actionName}`, cur, nextState, stepCtx.sends, null, null);
            await this._runAfterHook(actionName, nextState, []);
            fired = true;
            break;
          } catch (err) {
            if (err instanceof RequireError) continue;
            throw err;
          }
        }
      }
    }

    // 2. Drain any parked inbox messages newly enabled by the state transition.
    if (!this._isDone(this._loadState()) && this._inboxList().length > 0) {
      // Avoid infinite recursion: drainInbox calls _postCommit only on progress.
      const prevState = this._loadState();
      const meta = this._meta();
      const inbox = this._inboxList();
      const candidates = this.spec.mailbox.ordering === "Ordered" ? [inbox[0]] : inbox;
      for (const item of candidates) {
        const res = this._tryReceiveOne(prevState, item.msg, meta);
        if (res) {
          this._commitTransition(
            `recv:${__msgTag(item.msg)}`,
            prevState,
            res.nextState,
            res.sends,
            item.seq,
            item.msgId,
          );
          await this._postCommit();
          break;
        }
        if (this.spec.mailbox.ordering === "Ordered") break;
      }
    }

    // 3. Flush transactional outbox unless simulator controls delivery explicitly.
    if (!this.env.__SCOTTY_SIM_MANUAL_FLUSH) {
      await this.flushOutbox();
    }
  }

  async _execCfEffect(service, binding, op, args, scopeId) {
    if (service === "alarm") {
      if (op === "set" && typeof this.ctx.storage.setAlarm === "function") {
        const ms =
          this.spec.timeouts && this.spec.timeouts.length > 0
            ? Math.min(...this.spec.timeouts.map((t) => t.durationMs))
            : 60_000;
        await this.ctx.storage.setAlarm(Date.now() + ms);
      } else if (op === "cancel" && typeof this.ctx.storage.deleteAlarm === "function") {
        await this.ctx.storage.deleteAlarm();
      }
      return true;
    }
    const target = this.env[binding];
    if (!target) return true;
    const scopedKey = (k) => `${scopeId}/${String(k)}`;
    if (service === "r2") {
      if (op === "put") {
        await target.put(scopedKey(args[0]), JSON.stringify(args[1]));
      } else if (op === "put_if_absent") {
        await target.put(scopedKey(args[0]), JSON.stringify(args[1]), {
          onlyIf: { etagDoesNotMatch: "*" },
        });
      } else if (op === "delete") {
        await target.delete(scopedKey(args[0]));
      }
      return true;
    }
    if (service === "kv") {
      if (op === "put") {
        await target.put(scopedKey(args[0]), JSON.stringify(args[1]));
      } else if (op === "delete") {
        await target.delete(scopedKey(args[0]));
      }
      return true;
    }
    if (service === "queue") {
      if (op === "send") {
        await target.send({ scopeId, msg: args[0] });
      }
      return true;
    }
    if (service === "d1") {
      if (op === "upsert" && typeof target.prepare === "function") {
        await target
          .prepare("CREATE TABLE IF NOT EXISTS _scotty_d1 (k TEXT PRIMARY KEY, v TEXT NOT NULL)")
          .run();
        await target
          .prepare("INSERT OR REPLACE INTO _scotty_d1 (k, v) VALUES (?, ?)")
          .bind(scopedKey(args[0]), JSON.stringify(args[1]))
          .run();
      } else if (op === "delete" && typeof target.prepare === "function") {
        await target.prepare("DELETE FROM _scotty_d1 WHERE k = ?").bind(scopedKey(args[0])).run();
      }
      return true;
    }
    return true;
  }

  async flushOutbox() {
    const items = this.store.outboxList();
    const meta = this._meta();
    for (const item of items) {
      if (typeof item.targetField === "string" && item.targetField.startsWith("__cf:")) {
        const [, service, binding] = item.targetField.split(":");
        try {
          await this._execCfEffect(service, binding, item.msg.op, item.msg.args || [], meta.scopeId);
          this.store.outboxRemove(item.seq);
        } catch {
          if (typeof this.ctx.storage.setAlarm === "function") {
            await this.ctx.storage.setAlarm(Date.now() + 1000);
          }
        }
        continue;
      }
      const targetSpec = this.spec.topology[item.targetField];
      if (!targetSpec) continue;
      const ns = this.env[targetSpec.doBinding];
      if (!ns) continue;
      const doName =
        item.targetKey != null ? `${meta.scopeId}:${item.targetKey}` : `${meta.scopeId}`;
      const stub = ns.get(ns.idFromName(doName));
      const resp = await stub.fetch("http://do/__scotty/deliver", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          msgId: item.msgId,
          msg: item.msg,
          scopeId: meta.scopeId,
          actorId: item.targetKey,
          domains: meta.domains,
        }),
      });
      if (resp.ok) {
        this.store.outboxRemove(item.seq);
      } else if (typeof this.ctx.storage.setAlarm === "function") {
        await this.ctx.storage.setAlarm(Date.now() + 1000);
      }
    }
  }

  async alarm() {
    // 1. Retry pending outbox deliveries.
    await this.flushOutbox();
    // 2. Fire configured timeout actions if still not done.
    const cur = this._loadState();
    if (!this._isDone(cur) && this.spec.timeouts) {
      for (const t of this.spec.timeouts) {
        await this.invokeAction(t.action, []);
      }
    }
  }

  async fetch(request) {
    const url = new URL(request.url);
    const scopeHeader = request.headers.get("x-scotty-scope-id");
    if (scopeHeader && this._meta().scopeId !== scopeHeader) {
      const cur = this._meta();
      this._setMeta({ ...cur, scopeId: scopeHeader });
    }
    const body = request.method === "POST" ? await request.json().catch(() => ({})) : {};

    if (url.pathname === "/__scotty/configure") {
      return Response.json(await this.configure(body));
    }
    if (url.pathname === "/__scotty/state") {
      return Response.json(await this.getState());
    }
    if (url.pathname === "/__scotty/deliver") {
      if (body.scopeId || body.domains) {
        await this.configure({
          scopeId: body.scopeId,
          actorId: body.actorId,
          domains: body.domains,
        });
      }
      const res = await this.deliver(body.msgId, body.msg);
      return Response.json(res, { status: res.ok ? 200 : res.status || 409 });
    }
    if (url.pathname === "/__scotty/action") {
      const res = await this.invokeAction(body.action, body.args || []);
      return Response.json(res, { status: res.ok ? 200 : res.status || 409 });
    }
    if (url.pathname === "/__scotty/step") {
      const res = await this.stepLocal(body.input || {}, body.branch ?? null);
      return Response.json(res, { status: res.ok ? 200 : 409 });
    }
    if (url.pathname === "/__scotty/ws") {
      return this.handleWebSocket(request);
    }
    return new Response("Not Found", { status: 404 });
  }
}

// ---------------------------------------------------------------------------
// Deterministic In-Memory Cloudflare DO Simulator (`ScottySim`)
// ---------------------------------------------------------------------------

class Mulberry32 {
  constructor(seed) {
    this.a = seed >>> 0;
  }
  next() {
    let t = (this.a += 0x6d2b79f5);
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  }
  int(max) {
    return max <= 1 ? 0 : Math.floor(this.next() * max);
  }
}

/**
 * Minimal SQLite-compatible table engine backing `_scotty_*` queries inside `ScottySim`.
 */
class SimSql {
  constructor() {
    this.kv = new Map();
    this.inbox = [];
    this.outbox = [];
    this.seen = new Set();
    this.trace = [];
    this.inboxSeq = 1;
    this.outboxSeq = 1;
  }

  snapshot() {
    return {
      kv: new Map(this.kv),
      inbox: this.inbox.map((r) => ({ ...r })),
      outbox: this.outbox.map((r) => ({ ...r })),
      seen: new Set(this.seen),
      trace: [...this.trace],
      inboxSeq: this.inboxSeq,
      outboxSeq: this.outboxSeq,
    };
  }

  restore(snap) {
    this.kv = snap.kv;
    this.inbox = snap.inbox;
    this.outbox = snap.outbox;
    this.seen = snap.seen;
    this.trace = snap.trace;
    this.inboxSeq = snap.inboxSeq;
    this.outboxSeq = snap.outboxSeq;
  }

  exec(query, ...params) {
    const q = query.trim().replace(/\s+/g, " ");
    if (q.startsWith("CREATE TABLE")) return [];
    if (q.startsWith("SELECT val FROM _scotty_kv")) {
      return this.kv.has(params[0]) ? [{ val: this.kv.get(params[0]) }] : [];
    }
    if (q.startsWith("INSERT OR REPLACE INTO _scotty_kv")) {
      this.kv.set(params[0], params[1]);
      return [];
    }
    if (q.startsWith("SELECT key FROM _scotty_seen")) {
      return this.seen.has(params[0]) ? [{ key: params[0] }] : [];
    }
    if (q.startsWith("INSERT OR IGNORE INTO _scotty_seen")) {
      this.seen.add(params[0]);
      return [];
    }
    if (q.startsWith("SELECT seq, msg_id, msg FROM _scotty_inbox")) {
      return this.inbox.map((r) => ({ ...r }));
    }
    if (q.startsWith("INSERT INTO _scotty_inbox")) {
      this.inbox.push({ seq: this.inboxSeq++, msg_id: params[0], msg: params[1] });
      return [];
    }
    if (q.startsWith("DELETE FROM _scotty_inbox WHERE seq")) {
      this.inbox = this.inbox.filter((r) => r.seq !== params[0]);
      return [];
    }
    if (q.startsWith("DELETE FROM _scotty_inbox")) {
      this.inbox = [];
      return [];
    }
    if (q.startsWith("SELECT seq, msg_id, target_field, target_key, msg FROM _scotty_outbox")) {
      return this.outbox.map((r) => ({ ...r }));
    }
    if (q.startsWith("INSERT INTO _scotty_outbox")) {
      this.outbox.push({
        seq: this.outboxSeq++,
        msg_id: params[0],
        target_field: params[1],
        target_key: params[2],
        msg: params[3],
      });
      return [];
    }
    if (q.startsWith("DELETE FROM _scotty_outbox WHERE seq")) {
      this.outbox = this.outbox.filter((r) => r.seq !== params[0]);
      return [];
    }
    if (q.startsWith("INSERT INTO _scotty_trace")) {
      this.trace.push(params[0]);
      return [];
    }
    if (q.startsWith("SELECT entry FROM _scotty_trace")) {
      return this.trace.map((entry) => ({ entry }));
    }
    throw new Error(`SimSql unsupported query: ${q}`);
  }
}

class SimStorage {
  constructor() {
    this.sql = new SimSql();
    this.alarmAt = null;
    this.websockets = new Set();
  }

  transactionSync(fn) {
    const snap = this.sql.snapshot();
    try {
      return fn();
    } catch (err) {
      this.sql.restore(snap);
      throw err;
    }
  }

  async setAlarm(ts) {
    this.alarmAt = ts;
  }

  async deleteAlarm() {
    this.alarmAt = null;
  }
}

class SimWebSocket {
  constructor(peer = null) {
    this.peer = peer;
    this.closed = false;
    this.received = [];
    this._onMessage = null;
    this._onClose = null;
  }
  send(data) {
    if (this.closed || !this.peer || this.peer.closed) return;
    this.peer.received.push(data);
    if (this.peer._onMessage) {
      this.peer._onMessage(data);
    }
  }
  close(code = 1000, reason = "") {
    if (this.closed) return;
    this.closed = true;
    if (this._onClose) this._onClose(code, reason);
    if (this.peer && !this.peer.closed) {
      this.peer.closed = true;
      if (this.peer._onClose) this.peer._onClose(code, reason);
    }
  }
}

class SimWebSocketPair {
  constructor() {
    const client = new SimWebSocket();
    const server = new SimWebSocket(client);
    client.peer = server;
    this[0] = client;
    this[1] = server;
  }
}

export class ScottySim {
  constructor({ classes, topology, invariants, domainSamples, cfBindings = [], faults = {}, seed = 1, manualFlush = true, bypassAccess = true }) {
    this.classes = classes;
    this.topology = topology;
    this.invariants = invariants;
    this.domainSamples = domainSamples;
    this.cfBindings = cfBindings;
    this.faults = faults;
    this.manualFlush = manualFlush;
    this.bypassAccess = bypassAccess;
    this.rng = new Mulberry32(seed);
    this.seed = seed;
    this.storages = new Map();
    this.instances = new Map();
    this.cfState = { r2: {}, kv: {}, queue: {}, d1: {} };
    this.network = []; // in-flight packets for fault injection
    this.env = this._makeEnv();
  }

  _makeEnv() {
    const sim = this;
    const env = {
      __SCOTTY_SIM_MANUAL_FLUSH: this.manualFlush,
      __SCOTTY_BYPASS_ACCESS: this.bypassAccess,
      __SCOTTY_SIM_WS_PAIR: SimWebSocketPair,
    };
    for (const b of this.cfBindings) {
      if (b.service === "r2") {
        const store = (this.cfState.r2[b.envBinding] = new Map());
        env[b.envBinding] = {
          async put(k, v, opts) {
            if (opts?.onlyIf?.etagDoesNotMatch === "*" && store.has(k)) return null;
            store.set(k, v);
            return { key: k };
          },
          async get(k) {
            return store.has(k) ? { text: async () => store.get(k), json: async () => JSON.parse(store.get(k)) } : null;
          },
          async delete(k) {
            store.delete(k);
          },
        };
      } else if (b.service === "kv") {
        const store = (this.cfState.kv[b.envBinding] = new Map());
        env[b.envBinding] = {
          async put(k, v) { store.set(k, v); },
          async get(k) { return store.has(k) ? store.get(k) : null; },
          async delete(k) { store.delete(k); },
        };
      } else if (b.service === "queue") {
        const list = (this.cfState.queue[b.envBinding] = []);
        env[b.envBinding] = {
          async send(msg) { list.push(msg); },
        };
      } else if (b.service === "d1") {
        const store = (this.cfState.d1[b.envBinding] = new Map());
        env[b.envBinding] = {
          prepare(sql) {
            let bound = [];
            return {
              bind(...args) { bound = args; return this; },
              async run() {
                if (sql.includes("INSERT OR REPLACE")) store.set(bound[0], bound[1]);
                else if (sql.includes("DELETE")) store.delete(bound[0]);
                return { success: true };
              },
            };
          },
        };
      }
    }
    for (const [binding, ActorClass] of Object.entries(this.classes)) {
      env[binding] = {
        idFromName(name) {
          return `${binding}::${name}`;
        },
        get(id) {
          return {
            async fetch(url, init = {}) {
              const inst = sim._getInstance(binding, ActorClass, id);
              return inst.fetch(new Request(url, init));
            },
          };
        },
      };
    }
    return env;
  }

  _getInstance(binding, ActorClass, id) {
    if (!this.storages.has(id)) {
      this.storages.set(id, new SimStorage());
    }
    const storage = this.storages.get(id);
    if (!this.instances.has(id)) {
      const sim = this;
      const ctx = {
        id,
        storage,
        acceptWebSocket(serverWs) {
          storage.websockets.add(serverWs);
          serverWs._onClose = () => {
            storage.websockets.delete(serverWs);
          };
        },
        getWebSockets() {
          return [...storage.websockets].filter((ws) => !ws.closed);
        },
      };
      this.instances.set(id, new ActorClass(ctx, this.env));
    }
    return this.instances.get(id);
  }

  /**
   * Connect a simulated Hibernatable WebSocket client to a DO instance.
   * Survives `sim.evict(id)` just like Cloudflare Durable Object WebSocket Hibernation!
   */
  async connectWs(scopeId, fieldName, memberKey = null) {
    const spec = this.topology[fieldName];
    if (!spec) throw new Error(`unknown topology field ${fieldName}`);
    const ActorClass = this.classes[spec.doBinding];
    const id =
      memberKey != null
        ? `${spec.doBinding}::${scopeId}:${memberKey}`
        : `${spec.doBinding}::${scopeId}`;
    const inst = this._getInstance(spec.doBinding, ActorClass, id);
    const pair = new SimWebSocketPair();
    const [client, server] = [pair[0], pair[1]];
    inst.ctx.acceptWebSocket(server);
    const state = inst._loadState();
    server.send(
      JSON.stringify({
        type: "snapshot",
        actor: inst.spec.actorName,
        state,
        done: inst._isDone(state),
      }),
    );

    const sim = this;
    return {
      received: client.received,
      messages() {
        return client.received.map((s) => JSON.parse(s));
      },
      async sendJson(obj) {
        // Re-acquire live instance (wakes DO if evicted — true hibernation semantics!).
        const live = sim._getInstance(spec.doBinding, ActorClass, id);
        await live.webSocketMessage(server, JSON.stringify(obj));
      },
      async close() {
        const live = sim._getInstance(spec.doBinding, ActorClass, id);
        await live.webSocketClose(server, 1000, "client close");
      },
    };
  }

  /** Simulate a Cloudflare Durable Object eviction/restart (drops JS heap, keeps SQLite). */
  evict(id) {
    this.instances.delete(id);
  }

  async _collectTopologyState(scopeId) {
    const globalState = {};
    for (const [field, spec] of Object.entries(this.topology)) {
      const ActorClass = this.classes[spec.doBinding];
      if (spec.kind === "singleton") {
        const id = `${spec.doBinding}::${scopeId}`;
        const inst = this._getInstance(spec.doBinding, ActorClass, id);
        globalState[field] = inst._loadState();
      } else {
        const map = {};
        const members = this.domainSamples[spec.idType] || [];
        for (const m of members) {
          const id = `${spec.doBinding}::${scopeId}:${m}`;
          const inst = this._getInstance(spec.doBinding, ActorClass, id);
          map[m] = inst._loadState();
        }
        globalState[field] = map;
      }
    }
    return globalState;
  }

  async _checkInvariants(scopeId, stepNum) {
    const state = await this._collectTopologyState(scopeId);
    for (const [invName, invFn] of Object.entries(this.invariants)) {
      const ok = invFn(state, this.domainSamples);
      if (!ok) {
        return { ok: false, invariant: invName, step: stepNum, state };
      }
    }
    return { ok: true };
  }

  async run({ scopeId = "sim-tx", maxSteps = 80 } = {}) {
    const actorIds = [];
    for (const [field, spec] of Object.entries(this.topology)) {
      const ActorClass = this.classes[spec.doBinding];
      if (spec.kind === "singleton") {
        const id = `${spec.doBinding}::${scopeId}`;
        const inst = this._getInstance(spec.doBinding, ActorClass, id);
        await inst.configure({ scopeId, actorId: null, domains: this.domainSamples });
        actorIds.push({ id, field, spec, actorId: null });
      } else {
        const members = this.domainSamples[spec.idType] || [];
        for (const m of members) {
          const id = `${spec.doBinding}::${scopeId}:${m}`;
          const inst = this._getInstance(spec.doBinding, ActorClass, id);
          await inst.configure({ scopeId, actorId: m, domains: this.domainSamples });
          actorIds.push({ id, field, spec, actorId: m });
        }
      }
    }

    let check = await this._checkInvariants(scopeId, 0);
    if (!check.ok) return { ...check, seed: this.seed, steps: 0 };

    let steps = 0;
    let evictions = 0;
    let delivered = 0;
    let dropped = 0;
    let duplicated = 0;

    for (let step = 1; step <= maxSteps; step++) {
      steps = step;

      // Harvest newly emitted outbox messages into simulated network.
      for (const a of actorIds) {
        const ActorClass = this.classes[a.spec.doBinding];
        const inst = this._getInstance(a.spec.doBinding, ActorClass, a.id);
        for (const out of inst.store.outboxList()) {
          if (typeof out.targetField === "string" && out.targetField.startsWith("__cf:")) {
            const [, service, binding] = out.targetField.split(":");
            await inst._execCfEffect(service, binding, out.msg.op, out.msg.args || [], scopeId);
            inst.store.outboxRemove(out.seq);
            continue;
          }
          this.network.push({
            fromId: a.id,
            outSeq: out.seq,
            msgId: out.msgId,
            targetField: out.targetField,
            targetKey: out.targetKey,
            msg: out.msg,
          });
          inst.store.outboxRemove(out.seq);
        }
      }

      // Optional DO eviction fault.
      if (this.faults.crash && this.rng.next() < 0.15) {
        const victim = actorIds[this.rng.int(actorIds.length)];
        this.evict(victim.id);
        evictions++;
      }

      // Decide whether to deliver a network packet or step an actor locally / via action.
      const doNet = this.network.length > 0 && this.rng.next() < 0.55;
      if (doNet) {
        const idx = this.faults.reorder ? this.rng.int(this.network.length) : 0;
        const pkt = this.network[idx];

        if (this.faults.drop && this.rng.next() < 0.15) {
          this.network.splice(idx, 1);
          dropped++;
        } else {
          if (this.faults.duplicate && this.rng.next() < 0.2) {
            duplicated++;
          } else {
            this.network.splice(idx, 1);
          }
          const targetSpec = this.topology[pkt.targetField];
          if (targetSpec) {
            const TargetClass = this.classes[targetSpec.doBinding];
            const targetId =
              pkt.targetKey != null
                ? `${targetSpec.doBinding}::${scopeId}:${pkt.targetKey}`
                : `${targetSpec.doBinding}::${scopeId}`;
            const targetInst = this._getInstance(targetSpec.doBinding, TargetClass, targetId);
            await targetInst.deliver(pkt.msgId, pkt.msg);
            delivered++;
          }
        }
      } else {
        const chosen = actorIds[this.rng.int(actorIds.length)];
        const ActorClass = this.classes[chosen.spec.doBinding];
        const inst = this._getInstance(chosen.spec.doBinding, ActorClass, chosen.id);
        const groups = inst.spec.localBranches || [];
        const hasLocal = groups.some((g) => !g.guard || g.guard(inst._loadState(), inst._meta()));
        const actionNames = Object.keys(inst.spec.actions || {});

        if (hasLocal && (actionNames.length === 0 || this.rng.next() < 0.7)) {
          const activeGroup = groups.find((g) => !g.guard || g.guard(inst._loadState(), inst._meta()));
          const branch = this.rng.int(activeGroup.branches.length);
          await inst.stepLocal({}, branch);
        } else if (actionNames.length > 0) {
          const act = actionNames[this.rng.int(actionNames.length)];
          const paramTypes = (inst.spec.actionParamTypes && inst.spec.actionParamTypes[act]) || [];
          const args = paramTypes.map((ty) => {
            if (ty === "Int" || ty === "Nat") {
              return (this.rng.int(5) + 1) * 10;
            }
            const vals = this.domainSamples[ty] || ["u1"];
            return vals[this.rng.int(vals.length)];
          });
          await inst.invokeAction(act, args);
        }
      }

      check = await this._checkInvariants(scopeId, step);
      if (!check.ok) return { ...check, seed: this.seed, steps };
    }

    const finalState = await this._collectTopologyState(scopeId);
    return {
      ok: true,
      seed: this.seed,
      steps,
      evictions,
      delivered,
      dropped,
      duplicated,
      finalState,
    };
  }
}
