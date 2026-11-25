import type { AppEntry, AppSession, Launch, RegisteredApp } from "./types";

export const MAX_ID_LENGTH = 64;

/** openloop_control::valid_app_id: 1 to 64 of a-z, 0-9 and `-`, not starting with `-`. */
export function validAppId(id: string): boolean {
  return id.length >= 1 && id.length <= MAX_ID_LENGTH && !id.startsWith("-") && /^[a-z0-9-]+$/.test(id);
}

/** An id made from a name: "Hello XR (Metal)" → "hello-xr-metal". */
export function slug(name: string): string {
  return name
    .normalize("NFKD")
    .replace(/[̀-ͯ]/g, "")
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+/, "")
    .slice(0, MAX_ID_LENGTH)
    .replace(/-+$/, "");
}

/** The last part of a path, without a bundle's `.app`. */
export function baseName(path: string): string {
  const last = path.replace(/\/+$/, "").split("/").pop() ?? path;
  return last.replace(/\.app$/i, "");
}

/** `value` as a POSIX shell would need it written, for showing a command line. */
export function shellQuote(value: string): string {
  if (value !== "" && /^[\w@%+=:,./-]+$/.test(value)) return value;
  return `'${value.replace(/'/g, `'\\''`)}'`;
}

export function commandLine(launch: Launch): string {
  const program = launch.kind === "bundle" ? launch.path : launch.program;
  return [program, ...launch.args].map(shellQuote).join(" ");
}

/** One argument per line; blank lines are dropped, everything else is kept as typed. */
export function parseArgs(text: string): string[] {
  return text.split("\n").filter((line) => line.trim() !== "");
}

/** What the icon cache keys on: a changed registration fetches the icon again. */
export function iconKey(app: RegisteredApp): string {
  return JSON.stringify([app.id, app.launch, app.icon]);
}

/** The running OpenXR sessions no app in `apps` accounts for. */
export function unlisted(sessions: AppSession[], apps: AppEntry[]): AppSession[] {
  return sessions.filter((s) => s.app_id === null || !apps.some((e) => e.app.id === s.app_id));
}

/** How many apps run: the library's, by openloopd or by a session of theirs, and those outside it. */
export function runningCount(sessions: AppSession[], apps: AppEntry[]): number {
  const listed = apps.filter((e) => e.running || sessions.some((s) => s.app_id === e.app.id)).length;
  return listed + unlisted(sessions, apps).length;
}
