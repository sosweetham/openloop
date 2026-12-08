import type { Route, Settings } from "./types";

export function duration(ms: number): string {
  const s = Math.max(0, Math.floor(ms / 1000));
  const d = Math.floor(s / 86400);
  const h = Math.floor((s % 86400) / 3600);
  const m = Math.floor((s % 3600) / 60);
  if (d > 0) return `${d} d ${h} h`;
  if (h > 0) return `${h} h ${m} min`;
  if (m > 0) return `${m} min`;
  return `${s} s`;
}

export function clockTime(ms: number, seconds = false): string {
  return new Date(ms).toLocaleTimeString([], {
    hour: "2-digit",
    minute: "2-digit",
    second: seconds ? "2-digit" : undefined,
  });
}

export function size([w, h]: [number, number]): string {
  return `${w} × ${h}`;
}

export function hz(rate: number): string {
  return `${Number.isInteger(rate) ? rate : rate.toFixed(1)} Hz`;
}

export function routeName(route: Route): string {
  return { adb: "adb", usb_network: "USB networking", wifi: "Wi-Fi" }[route];
}

/** The route a `link.route` telemetry value encodes, as openloopd's catalog numbers them. */
export function telemetryRoute(code: number): Route | null {
  return ({ 1: "adb", 2: "usb_network", 3: "wifi" } as const)[code] ?? null;
}

export function sameSettings(a: Settings, b: Settings): boolean {
  return (
    a.audio === b.audio &&
    a.play_on_mac === b.play_on_mac &&
    a.adb === b.adb &&
    a.usb_network === b.usb_network &&
    a.usb_port === b.usb_port &&
    (a.ncm_interface ?? null) === (b.ncm_interface ?? null) &&
    a.telemetry_cache_mb === b.telemetry_cache_mb &&
    a.wifi === b.wifi &&
    a.wifi_port === b.wifi_port &&
    (a.gpu ?? null) === (b.gpu ?? null)
  );
}

/** A size on disk in decimal units, as Finder shows them. */
export function bytes(n: number): string {
  if (n < 1000) return `${n} bytes`;
  const units = ["KB", "MB", "GB", "TB"];
  let value = n / 1000;
  let unit = 0;
  while (value >= 1000 && unit < units.length - 1) {
    value /= 1000;
    unit++;
  }
  return `${value < 10 ? value.toFixed(1) : Math.round(value)} ${units[unit]}`;
}

/** The local date as YYYY-MM-DD, for a file's name. */
export function fileDate(ms: number): string {
  const d = new Date(ms);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

/** A moment as the date and time, for when data on disk begins and ends. */
export function dateTime(ms: number): string {
  return new Date(ms).toLocaleString([], {
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
}
