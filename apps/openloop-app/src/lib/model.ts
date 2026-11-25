import type { Link, Route, Status } from "./types";

// scripts/app-model.sh writes the optimized model here. It is not in the repository, so a checkout
// without it still builds: the glob is empty and the window shows a plain headset icon instead.
const bundled = import.meta.glob<string>("../assets/models/quest3.glb", {
  eager: true,
  query: "?url",
  import: "default",
});

/** The optimized headset model's URL, when one was added before the build. */
export const modelUrl: string | null = Object.values(bundled)[0] ?? null;

/** How a headset is reached, as the model shows it. */
export type ModelLink = "none" | Route;

export interface ModelState {
  link: ModelLink;
  /** Tracking and clocks synced: the model breathes. */
  live: boolean;
}

export function modelState(link: Link | null): ModelState {
  if (!link) return { link: "none", live: false };
  return { link: link.route, live: link.tracking && link.synced };
}

export function statusModel(status: Status | null): ModelState {
  return modelState(status?.link ?? null);
}

/** The token the link's colour is drawn in. */
export function glowToken(link: ModelLink): string {
  return link === "none" ? "--secondary" : link === "adb" ? "--link-adb" : "--link-usb";
}

let webgl: boolean | null = null;

/** Whether the webview can draw WebGL 2; asked once, and the probe's context is given back. */
export function hasWebGL(): boolean {
  if (webgl !== null) return webgl;
  try {
    const gl = document.createElement("canvas").getContext("webgl2");
    webgl = gl !== null;
    gl?.getExtension("WEBGL_lose_context")?.loseContext();
  } catch {
    webgl = false;
  }
  return webgl;
}
