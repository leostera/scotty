import { bindings, defineConfig } from "cf/config";

declare const process: { readonly env: Record<string, string | undefined> };

export default defineConfig(({ mode }) => {
  const local = mode === "development";
  const accountId = process.env.CLOUDFLARE_ACCOUNT_ID?.trim();
  return {
    ...(accountId ? { accountId } : {}),
    worker: {
      name: "scotty-apps",
      entrypoint: "./src/worker/index.ts",
      compatibilityDate: "2026-12-08",
      compatibilityFlags: ["nodejs_compat"],
      workersDev: false,
      previewUrls: false,
      domains: local ? [] : ["scotty-apps.lostera.me.cloudflare.dev"],
      assets: {
        notFoundHandling: "single-page-application",
        runWorkerFirst: ["/api/*", "/ws/*"],
      },
      observability: {
        enabled: true,
        headSamplingRate: 0.05,
        logs: { enabled: true, headSamplingRate: 0.05, invocationLogs: true, persist: true },
      },
      env: {
        CHAT_APP: bindings.worker({ worker: "chat-app" }),
        DOC_STORE_APP: bindings.worker({ worker: "doc-store-app" }),
        AUCTION_APP: bindings.worker({ worker: "auction-app" }),
        JOB_QUEUE_APP: bindings.worker({ worker: "job-queue-app" }),
        TWO_PHASE_APP: bindings.worker({ worker: "two-phase-app" }),
      },
    },
  };
});
