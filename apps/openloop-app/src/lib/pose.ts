// The newest orientation of the head and each controller in the Telemetry page's feed, for the
// pose view. Quaternions in OpenXR's stage space (+Y up, -Z forward), as openloopd records them.
import type { Feed } from "./feed.svelte";

export type Quat = [number, number, number, number];

export interface Orientations {
  head: Quat | null;
  left: Quat | null;
  right: Quat | null;
}

/** The poses the view reads: the ones the Pose charts draw. */
export const ORIENTATION_SERIES = {
  head: "head",
  left: "left.grip",
  right: "right.grip",
} as const;

export const ORIENTATION_IDS = Object.values(ORIENTATION_SERIES).flatMap((b) => ["qx", "qy", "qz", "qw"].map((f) => `${b}.${f}`));

/** A pose older than this, next to the newest row of any track, is not being tracked. */
const STALE_MS = 1000;

export function newestOrientations(feed: Feed): Orientations {
  void feed.version;
  const none: Orientations = { head: null, left: null, right: null };
  const ring = feed.ring("poses");
  if (!ring || ring.length === 0) return none;
  const i = ring.length - 1;
  if (feed.newest - ring.time(i) > STALE_MS) return none;
  const slot = ring.at(i);
  const read = (body: string): Quat | null => {
    const q = ["qx", "qy", "qz", "qw"].map((f) => ring.columns.get(`${body}.${f}`)?.[slot] ?? NaN) as Quat;
    return q.every(Number.isFinite) && q.some((v) => v !== 0) ? q : null;
  };
  return {
    head: read(ORIENTATION_SERIES.head),
    left: read(ORIENTATION_SERIES.left),
    right: read(ORIENTATION_SERIES.right),
  };
}

/** `next`, or `previous` when nothing in it changed, so a still pose draws no new frame. */
export function unlessSame(previous: Orientations, next: Orientations): Orientations {
  const same = (a: Quat | null, b: Quat | null) => a === b || (a !== null && b !== null && a.every((v, i) => v === b[i]));
  return same(previous.head, next.head) && same(previous.left, next.left) && same(previous.right, next.right) ? previous : next;
}
