import { useCallback, useEffect, useRef, useState } from "react";

export interface EventEntry {
  id: number;
  ts: string;
  kind: "snapshot" | "event" | "ack" | "error" | "info";
  title: string;
  detail?: unknown;
  status?: number;
}

export interface ActorSocketState<TState = Record<string, unknown>> {
  status: "connecting" | "open" | "closed" | "error";
  actor: string | null;
  state: TState | null;
  done: boolean;
  events: EventEntry[];
  lastError: { status?: number; message: string } | null;
  sendAction: (payload: Record<string, unknown>) => void;
  refreshState: () => void;
  clearEvents: () => void;
}

function nowTime() {
  const d = new Date();
  return d.toLocaleTimeString([], { hour12: false, hour: "2-digit", minute: "2-digit", second: "2-digit" });
}

export function useActorSocket<TState = Record<string, unknown>>(
  wsPath: string | null,
): ActorSocketState<TState> {
  const [status, setStatus] = useState<"connecting" | "open" | "closed" | "error">("closed");
  const [actor, setActor] = useState<string | null>(null);
  const [state, setState] = useState<TState | null>(null);
  const [done, setDone] = useState(false);
  const [events, setEvents] = useState<EventEntry[]>([]);
  const [lastError, setLastError] = useState<{ status?: number; message: string } | null>(null);
  const wsRef = useRef<WebSocket | null>(null);
  const nextId = useRef(1);

  const pushEvent = useCallback((entry: Omit<EventEntry, "id" | "ts">) => {
    setEvents((prev) => [{ ...entry, id: nextId.current++, ts: nowTime() }, ...prev].slice(0, 60));
  }, []);

  useEffect(() => {
    if (!wsPath) {
      setStatus("closed");
      return;
    }

    setStatus("connecting");
    setLastError(null);
    setState(null);
    setDone(false);

    const proto = window.location.protocol === "https:" ? "wss:" : "ws:";
    const url = `${proto}//${window.location.host}${wsPath}`;
    const ws = new WebSocket(url);
    wsRef.current = ws;

    ws.onopen = () => {
      setStatus("open");
      pushEvent({ kind: "info", title: `Connected ${wsPath}` });
    };

    ws.onmessage = (ev) => {
      try {
        const msg = JSON.parse(String(ev.data)) as Record<string, unknown>;
        if (msg.type === "snapshot") {
          setActor(String(msg.actor ?? ""));
          setState((msg.state as TState) ?? null);
          setDone(Boolean(msg.done));
          pushEvent({ kind: "snapshot", title: `snapshot (${String(msg.actor ?? "actor")})`, detail: msg.state });
        } else if (msg.type === "event") {
          setActor(String(msg.actor ?? ""));
          setState((msg.state as TState) ?? null);
          setDone(Boolean(msg.done));
          const args = Array.isArray(msg.args) ? msg.args.map((a) => JSON.stringify(a)).join(", ") : "";
          pushEvent({
            kind: "event",
            title: `${String(msg.action)}(${args})`,
            detail: msg.state,
          });
        } else if (msg.type === "ack") {
          setLastError(null);
          if (msg.state !== undefined) setState(msg.state as TState);
          if (msg.done !== undefined) setDone(Boolean(msg.done));
          pushEvent({ kind: "ack", title: `200 ok · ${String(msg.action ?? "action")}` });
        } else if (msg.type === "error") {
          const code = typeof msg.status === "number" ? msg.status : 400;
          const text = String(msg.error ?? "request rejected");
          setLastError({ status: code, message: text });
          pushEvent({ kind: "error", status: code, title: `${code} · ${text}` });
        }
      } catch {
        pushEvent({ kind: "info", title: String(ev.data) });
      }
    };

    ws.onerror = () => {
      setStatus("error");
      setLastError({ message: "WebSocket connection error" });
      pushEvent({ kind: "error", title: "WebSocket error" });
    };

    ws.onclose = (ev) => {
      setStatus("closed");
      pushEvent({ kind: "info", title: `Disconnected (code ${ev.code})` });
    };

    return () => {
      ws.close();
      wsRef.current = null;
    };
  }, [wsPath, pushEvent]);

  const sendAction = useCallback((payload: Record<string, unknown>) => {
    const ws = wsRef.current;
    if (!ws || ws.readyState !== WebSocket.OPEN) {
      setLastError({ message: "Socket not connected" });
      return;
    }
    ws.send(JSON.stringify(payload));
  }, []);

  const refreshState = useCallback(() => {
    sendAction({ type: "state" });
  }, [sendAction]);

  const clearEvents = useCallback(() => setEvents([]), []);

  return { status, actor, state, done, events, lastError, sendAction, refreshState, clearEvents };
}
