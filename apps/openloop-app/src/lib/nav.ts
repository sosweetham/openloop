import Activity from "@lucide/svelte/icons/activity";
import Cable from "@lucide/svelte/icons/cable";
import Glasses from "@lucide/svelte/icons/glasses";
import LayoutDashboard from "@lucide/svelte/icons/layout-dashboard";
import Library from "@lucide/svelte/icons/library";
import ScrollText from "@lucide/svelte/icons/scroll-text";
import SettingsIcon from "@lucide/svelte/icons/settings";
import Volume2 from "@lucide/svelte/icons/volume-2";
import type { Component } from "svelte";

export type Page =
  | "overview"
  | "headsets"
  | "library"
  | "connection"
  | "audio"
  | "log"
  | "telemetry"
  | "settings";

export interface PageItem {
  id: Page;
  label: string;
  icon: Component;
}

/** The pages down the sidebar, ⌘1 to ⌘7 in this order. */
export const PAGES: PageItem[] = [
  { id: "overview", label: "Overview", icon: LayoutDashboard },
  { id: "headsets", label: "Headsets", icon: Glasses },
  { id: "library", label: "Library", icon: Library },
  { id: "connection", label: "Connection", icon: Cable },
  { id: "audio", label: "Audio", icon: Volume2 },
  { id: "log", label: "Log", icon: ScrollText },
  { id: "telemetry", label: "Telemetry", icon: Activity },
];

/** At the sidebar's foot, ⌘, as on every Mac. */
export const SETTINGS: PageItem = { id: "settings", label: "Settings", icon: SettingsIcon };

export const ALL_PAGES: PageItem[] = [...PAGES, SETTINGS];

const PAGE_KEY = "openloop.page";
const COLLAPSED_KEY = "openloop.sidebar-collapsed";

// Storage can be missing or refuse (a private webview, a full disk); the window works without it.
function read(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

function write(key: string, value: string) {
  try {
    localStorage.setItem(key, value);
  } catch {
    // Not remembered; nothing else depends on it.
  }
}

export function savedPage(): Page {
  const page = read(PAGE_KEY);
  return ALL_PAGES.find((p) => p.id === page)?.id ?? "overview";
}

export function savePage(page: Page) {
  write(PAGE_KEY, page);
}

export function savedCollapsed(): boolean {
  return read(COLLAPSED_KEY) === "true";
}

export function saveCollapsed(collapsed: boolean) {
  write(COLLAPSED_KEY, String(collapsed));
}
