// The control API's types as they arrive from the app's commands: a mirror of
// packages/rust/control/src/lib.rs, which is the source of truth.

export type AudioSource = "tap" | "synthetic" | "off";
export type Route = "adb" | "usb_network" | "wifi";

export interface Settings {
  audio: AudioSource;
  play_on_mac: boolean;
  adb: boolean;
  usb_network: boolean;
  usb_port: number;
  ncm_interface: string | null;
  /** The telemetry cache's cap on disk in MB; 0 keeps only the live window in memory. */
  telemetry_cache_mb: number;
  /** Serve paired headsets over Wi-Fi, on UDP `wifi_port`. */
  wifi: boolean;
  wifi_port: number;
  /** On Linux, the GPU that converts movies: a render node or its maker; null lets openloopd pick. */
  gpu?: string | null;
}

export interface Headset {
  serial: string | null;
  adb_state: string | null;
  model: string | null;
  tunnelled: boolean;
  usb_network_interface: string | null;
  linked: boolean;
}

export interface Profile {
  name: string;
  eye_size: [number, number];
  refresh_rate: number;
  refresh_rates: number[];
  interaction_profile: string;
  supports_hevc: boolean;
  audio_sample_rate: number;
  audio_channels: number;
}

export interface Link {
  route: Route;
  since_ms: number;
  greeted: boolean;
  tracking: boolean;
  synced: boolean;
  profile: Profile | null;
  video_size: [number, number] | null;
}

export interface AppSession {
  id: number;
  app: string;
  engine: string;
  pid: number | null;
  foreground: boolean;
  phase: string;
  /** The registered app this session is a run of, if any. */
  app_id: string | null;
}

export type Permission =
  | { state: "granted" }
  | { state: "blocked"; reason: string }
  | { state: "unknown" };

export interface Audio {
  source: AudioSource;
  play_on_mac: boolean;
  permission: Permission;
  notes: string[];
}

export type Launch =
  | { kind: "bundle"; path: string; args: string[] }
  | {
      kind: "command";
      program: string;
      args: string[];
      cwd: string | null;
      env: [string, string][];
    };

export interface RegisteredApp {
  id: string;
  name: string;
  launch: Launch;
  icon: string | null;
  openloop_runtime: boolean;
}

export interface AppEntry {
  app: RegisteredApp;
  running: boolean;
  pid: number | null;
  started_ms: number | null;
  in_front: boolean;
  last_error: string | null;
}

export interface Status {
  protocol: number;
  version: string;
  pid: number;
  started_ms: number;
  running: Settings;
  saved: Settings;
  headsets: Headset[];
  link: Link | null;
  sessions: AppSession[];
  audio: Audio;
  adb_available: boolean;
  apps: AppEntry[];
}

export type SeriesGroup = "link" | "video" | "audio" | "tracking" | "headset";

export interface SeriesInfo {
  id: string;
  name: string;
  unit: string;
  group: SeriesGroup;
  track: string;
}

export interface TrackInfo {
  id: string;
  /** 0 for a track sampled whenever its source reports. */
  rate_hz: number;
}

/** src-tauri/src/control.rs's `Catalog`. */
export interface Catalog {
  tracks: TrackInfo[];
  series: SeriesInfo[];
}

export interface TrackData {
  track: string;
  t_ms: number[];
  series: { id: string; values: (number | null)[] }[];
}

export interface TelemetryData {
  /** The next request's `since`. */
  seq: number;
  /** Rows after `since` are missing: replace what is held rather than append. */
  gap: boolean;
  tracks: TrackData[];
}

export interface TelemetryUsage {
  dir: string;
  bytes: number;
  chunks: number;
  oldest_ms: number | null;
  newest_ms: number | null;
  cap_mb: number;
  live_window_s: number;
  live_oldest_ms: number | null;
}

export type ExportFormat = "csv" | "json";

/** src-tauri/src/control.rs's `Written`. */
export interface Written {
  path: string;
  bytes: number;
}

/** src-tauri/src/pick.rs's `Save`. */
export type Save = "csv" | "json" | "report";

/** src-tauri/src/control.rs's `Icon`. */
export interface Icon {
  size: number;
  url: string;
}

/** src-tauri/src/pick.rs's `Pick`. */
export type Pick = "bundle" | "program" | "folder" | "image";

/** src-tauri/src/control.rs's `CallError`. */
export type CallError =
  | { kind: "not_running"; socket: string }
  | { kind: "timed_out" }
  | { kind: "failed"; message: string };
