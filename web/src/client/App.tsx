import { Badge, Button, Surface, Tabs, Text } from "@cloudflare/kumo";
import {
  ChatCircleDotsIcon,
  CheckCircleIcon,
  CloudIcon,
  CodeIcon,
  CubeIcon,
  DatabaseIcon,
  GavelIcon,
  GitBranchIcon,
  MoonIcon,
  QueueIcon,
  ShieldCheckIcon,
  SunIcon,
} from "@phosphor-icons/react";
import { useEffect, useState } from "react";
import type { AppCatalogEntry } from "../worker/index";
import {
  AuctionPanel,
  ChatPanel,
  DocStorePanel,
  JobQueuePanel,
  TwoPhasePanel,
} from "./components/AppPanels";

interface StdlibEntry {
  name: string;
  service: string;
  code: string;
}

interface CatalogResponse {
  apps: AppCatalogEntry[];
  stdlib: StdlibEntry[];
  accessEmail: string | null;
}

function appIcon(id: AppCatalogEntry["id"]) {
  switch (id) {
    case "chat":
      return <ChatCircleDotsIcon size={18} />;
    case "doc-store":
      return <DatabaseIcon size={18} />;
    case "auction":
      return <GavelIcon size={18} />;
    case "job-queue":
      return <QueueIcon size={18} />;
    case "two-phase":
      return <GitBranchIcon size={18} />;
  }
}

export function App() {
  const [catalog, setCatalog] = useState<CatalogResponse | null>(null);
  const [selectedId, setSelectedId] = useState<AppCatalogEntry["id"]>("doc-store");
  const [activeTab, setActiveTab] = useState("live");
  const [selectedStdlib, setSelectedStdlib] = useState("lib/cloudflare/r2.spock");
  const [dark, setDark] = useState(false);

  useEffect(() => {
    document.documentElement.setAttribute("data-mode", dark ? "dark" : "light");
  }, [dark]);

  useEffect(() => {
    fetch("/api/catalog")
      .then((r) => r.json() as Promise<CatalogResponse>)
      .then((d) => setCatalog(d))
      .catch(() => {});
  }, []);

  const currentApp = catalog?.apps.find((a) => a.id === selectedId) ?? catalog?.apps[0] ?? null;
  const currentStdlib =
    catalog?.stdlib.find((s) => s.name === selectedStdlib) ?? catalog?.stdlib[0] ?? null;

  return (
    <div className="min-h-screen bg-kumo-base text-kumo-default">
      {/* Top Bar */}
      <header className="sticky top-0 z-20 border-b border-kumo-hairline bg-kumo-base/95 backdrop-blur">
        <div className="mx-auto flex max-w-7xl items-center justify-between gap-4 px-4 py-3">
          <div className="flex items-center gap-3">
            <div className="flex h-9 w-9 items-center justify-center rounded-lg bg-kumo-brand text-white">
              <CloudIcon size={20} weight="fill" />
            </div>
            <div>
              <div className="flex items-center gap-2">
                <Text variant="heading">Scotty Apps</Text>
                <Badge variant="orange">Cloudflare Edge Actors</Badge>
              </div>
              <Text variant="secondary">
                Pure Spock formal specs compiled to SQLite Durable Objects, R2, KV, Queues & Alarms
              </Text>
            </div>
          </div>

          <div className="flex items-center gap-2">
            <Badge variant="success">
              <span className="inline-flex items-center gap-1">
                <ShieldCheckIcon size={13} weight="fill" />
                {catalog?.accessEmail ?? "Access Protected"}
              </span>
            </Badge>
            <Button
              size="sm"
              shape="square"
              variant="ghost"
              onClick={() => setDark((d) => !d)}
              aria-label="Toggle theme"
            >
              {dark ? <SunIcon size={16} /> : <MoonIcon size={16} />}
            </Button>
          </div>
        </div>
      </header>

      {/* Body */}
      <div className="mx-auto grid max-w-7xl gap-6 px-4 py-6 lg:grid-cols-[270px_1fr]">
        {/* Left Navigation */}
        <aside className="space-y-4">
          <Surface className="rounded-xl border border-kumo-hairline p-3">
            <div className="mb-2 px-2">
              <Text variant="secondary">Live Deployed Workers</Text>
            </div>
            <nav className="space-y-1">
              {(catalog?.apps ?? []).map((app) => {
                const active = app.id === selectedId;
                return (
                  <button
                    key={app.id}
                    type="button"
                    onClick={() => {
                      setSelectedId(app.id);
                      setActiveTab("live");
                    }}
                    className={`w-full rounded-lg border px-3 py-2.5 text-left transition ${
                      active
                        ? "border-kumo-brand bg-kumo-tint text-kumo-default"
                        : "border-transparent hover:bg-kumo-recessed text-kumo-default"
                    }`}
                  >
                    <div className="flex items-center justify-between gap-2">
                      <span className="inline-flex items-center gap-2 text-sm font-medium">
                        {appIcon(app.id)}
                        {app.name}
                      </span>
                      <Badge variant={app.transport === "ws" ? "info" : "purple"}>
                        {app.transport.toUpperCase()}
                      </Badge>
                    </div>
                    <div className="mt-1.5 flex flex-wrap gap-1">
                      {app.primitives.map((p) => (
                        <span
                          key={p}
                          className="rounded bg-kumo-recessed px-1.5 py-0.5 text-[11px] text-kumo-subtle"
                        >
                          {p}
                        </span>
                      ))}
                    </div>
                  </button>
                );
              })}
            </nav>
          </Surface>

          <Surface className="rounded-xl border border-kumo-hairline p-4 space-y-2.5">
            <div className="flex items-center gap-2">
              <CubeIcon size={16} />
              <Text variant="heading">How it runs</Text>
            </div>
            <Text variant="secondary">
              Each panel talks over internal Cloudflare Service Bindings directly to the real
              Scotty-compiled Worker & SQLite Durable Object deployed on{" "}
              <code className="font-mono text-xs">*.lostera.me.cloudflare.dev</code>.
            </Text>
          </Surface>
        </aside>

        {/* Main Stage */}
        <main className="min-w-0 space-y-4">
          {currentApp && (
            <>
              <Surface className="rounded-xl border border-kumo-hairline p-5">
                <div className="flex flex-wrap items-start justify-between gap-4">
                  <div className="space-y-1">
                    <div className="flex flex-wrap items-center gap-2">
                      <Text variant="heading" size="lg">
                        {currentApp.name}
                      </Text>
                      <Badge variant="neutral">{currentApp.worker}</Badge>
                    </div>
                    <Text variant="secondary">{currentApp.tagline}</Text>
                  </div>
                  <div className="flex flex-wrap gap-1.5">
                    {currentApp.primitives.map((p) => (
                      <Badge key={p} variant="teal-subtle">
                        {p}
                      </Badge>
                    ))}
                  </div>
                </div>

                <div className="mt-4 flex flex-wrap items-center gap-2 border-t border-kumo-hairline pt-3">
                  <span className="inline-flex items-center gap-1 text-xs font-medium text-kumo-subtle">
                    <CheckCircleIcon size={14} weight="fill" className="text-emerald-600" />
                    Spock Verified:
                  </span>
                  {currentApp.models.map((m) => (
                    <Badge key={m.name} variant="secondary">
                      {m.name} ({m.states})
                    </Badge>
                  ))}
                  {currentApp.invariants.map((inv) => (
                    <Badge key={inv} variant="outline">
                      inv: {inv}
                    </Badge>
                  ))}
                </div>
              </Surface>

              <Tabs
                variant="segmented"
                value={activeTab}
                onValueChange={(v) => setActiveTab(v)}
                tabs={[
                  { value: "live", label: "Live Interactive" },
                  { value: "spock", label: "Pure .spock Spec" },
                  { value: "scotty", label: ".scotty Realization" },
                  { value: "stdlib", label: "lib/cloudflare/*.spock" },
                ]}
              />

              {activeTab === "live" && (
                <div>
                  {currentApp.id === "chat" && <ChatPanel />}
                  {currentApp.id === "doc-store" && <DocStorePanel />}
                  {currentApp.id === "auction" && <AuctionPanel />}
                  {currentApp.id === "job-queue" && <JobQueuePanel />}
                  {currentApp.id === "two-phase" && <TwoPhasePanel />}
                </div>
              )}

              {activeTab === "spock" && (
                <Surface className="rounded-xl border border-kumo-hairline p-4">
                  <div className="mb-3 flex items-center justify-between">
                    <div className="flex items-center gap-2">
                      <CodeIcon size={16} />
                      <Text variant="heading">examples/{currentApp.id.replace("-", "_")}.spock</Text>
                    </div>
                    <Badge variant="success">100% Standard Spock</Badge>
                  </div>
                  <pre className="code-view overflow-x-auto rounded-lg border border-kumo-hairline bg-kumo-recessed p-4 text-kumo-default">
                    {currentApp.spock}
                  </pre>
                </Surface>
              )}

              {activeTab === "scotty" && (
                <Surface className="rounded-xl border border-kumo-hairline p-4">
                  <div className="mb-3 flex items-center justify-between">
                    <div className="flex items-center gap-2">
                      <CodeIcon size={16} />
                      <Text variant="heading">
                        examples/{currentApp.id.replace("-", "_")}.scotty
                      </Text>
                    </div>
                    <Badge variant="orange">Cloudflare Realization</Badge>
                  </div>
                  <pre className="code-view overflow-x-auto rounded-lg border border-kumo-hairline bg-kumo-recessed p-4 text-kumo-default">
                    {currentApp.scotty}
                  </pre>
                </Surface>
              )}

              {activeTab === "stdlib" && (
                <Surface className="space-y-4 rounded-xl border border-kumo-hairline p-4">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <Text variant="heading">Cloudflare Standard Spock Library</Text>
                    <div className="flex flex-wrap gap-1.5">
                      {(catalog?.stdlib ?? []).map((s) => (
                        <Button
                          key={s.name}
                          size="xs"
                          variant={selectedStdlib === s.name ? "primary" : "secondary"}
                          onClick={() => setSelectedStdlib(s.name)}
                        >
                          {s.service}
                        </Button>
                      ))}
                    </div>
                  </div>
                  {currentStdlib && (
                    <pre className="code-view overflow-x-auto rounded-lg border border-kumo-hairline bg-kumo-recessed p-4 text-kumo-default">
                      {currentStdlib.code}
                    </pre>
                  )}
                </Surface>
              )}
            </>
          )}
        </main>
      </div>
    </div>
  );
}
