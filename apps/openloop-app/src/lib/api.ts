import { invoke } from "@tauri-apps/api/core";
import type {
  CallError,
  Catalog,
  ExportFormat,
  Icon,
  Pick,
  RegisteredApp,
  Save,
  Settings,
  Status,
  TelemetryData,
  TelemetryUsage,
  Written,
} from "./types";

export const api = {
  status: () => invoke<Status>("status"),
  apply: (settings: Settings) => invoke<boolean>("apply", { settings }),
  restart: () => invoke<string>("restart"),
  log: (lines: number) => invoke<string[]>("log", { lines }),
  audioPermission: () => invoke<string>("audio_permission"),
  audioCheck: () => invoke<string>("audio_check"),
  registerApp: (app: RegisteredApp) => invoke<string>("register_app", { app }),
  removeApp: (id: string) => invoke<string>("remove_app", { id }),
  launchApp: (id: string) => invoke<string>("launch_app", { id }),
  stopApp: (id: string) => invoke<string>("stop_app", { id }),
  stopSession: (session: number) => invoke<string>("stop_session", { session }),
  appIcon: (id: string) => invoke<Icon>("app_icon", { id }),
  draftApp: (session: number) => invoke<RegisteredApp>("draft_app", { session }),
  /** The chosen path, or null when the panel was cancelled. */
  pickPath: (pick: Pick, from: string | null) => invoke<string | null>("pick_path", { pick, from }),
  /** The chosen path, or null when the panel was cancelled; `date` dates the suggested name. */
  savePath: (save: Save, date: string) => invoke<string | null>("save_path", { save, date }),
  telemetryCatalog: () => invoke<Catalog>("telemetry_catalog"),
  telemetry: (since: number | null, series: string[] | null, maxPoints: number) =>
    invoke<TelemetryData>("telemetry", { since, series, maxPoints }),
  telemetryUsage: () => invoke<TelemetryUsage>("telemetry_usage"),
  telemetryExport: (fromMs: number | null, format: ExportFormat, path: string) =>
    invoke<Written>("telemetry_export", { fromMs, toMs: null, format, path, series: null }),
  telemetryDump: (fromMs: number | null, path: string) =>
    invoke<Written>("telemetry_dump", { fromMs, toMs: null, path }),
  telemetryClear: () => invoke<string>("telemetry_clear"),
};

export function asCallError(e: unknown): CallError {
  if (typeof e === "object" && e !== null && "kind" in e) return e as CallError;
  return { kind: "failed", message: String(e) };
}

export function describeError(e: CallError): string {
  switch (e.kind) {
    case "not_running":
      return "openloopd is not running.";
    case "timed_out":
      return "openloopd did not answer in time.";
    case "failed":
      return e.message;
  }
}
