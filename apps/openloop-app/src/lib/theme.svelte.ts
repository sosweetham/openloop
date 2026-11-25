// Light, dark or the system's choice, chosen on the Settings page. The choice is kept in
// localStorage and put on <html> as data-theme by the inline script in index.html before the first
// paint; this module keeps it, and the native window's appearance, in step after that.
import { getCurrentWindow } from "@tauri-apps/api/window";
import { MediaQuery } from "svelte/reactivity";

export type Theme = "system" | "light" | "dark";

// index.html reads the same key.
const KEY = "openloop.theme";

function saved(): Theme {
  try {
    const value = localStorage.getItem(KEY);
    return value === "light" || value === "dark" ? value : "system";
  } catch {
    return "system";
  }
}

const systemDark = new MediaQuery("(prefers-color-scheme: dark)");

class Appearance {
  #theme = $state<Theme>(saved());
  /** Whether the window is dark now, whichever way that was decided. */
  dark = $derived(this.#theme === "system" ? systemDark.current : this.#theme === "dark");

  get theme(): Theme {
    return this.#theme;
  }

  set theme(theme: Theme) {
    this.#theme = theme;
    try {
      if (theme === "system") localStorage.removeItem(KEY);
      else localStorage.setItem(KEY, theme);
    } catch {
      // Not remembered; it holds until the window closes.
    }
    this.apply();
  }

  /** Puts the choice on <html> and on the window's title bar and controls. */
  apply() {
    const theme = this.#theme;
    if (theme === "system") delete document.documentElement.dataset.theme;
    else document.documentElement.dataset.theme = theme;
    getCurrentWindow()
      .setTheme(theme === "system" ? null : theme)
      .catch(() => {});
  }
}

export const appearance = new Appearance();
