// What a telemetry chart reads out of a ring: its statistics over the window, its line thinned
// to the pixels it has, and the value nearest a moment. No arrays are made per poll: each walks
// the ring in place.
import type { Ring } from "./feed.svelte";

/** One series as a chart draws it. */
export interface Source {
  ring: Ring;
  column: Float32Array;
  /** Rows further apart than this break the line, as a missing value does. */
  gapMs: number;
  /** Multiplies each value: bytes/s to Mbit/s, say. */
  scale: number;
}

export interface Stats {
  /** The newest value in the window, NaN when the newest row has none. */
  latest: number;
  min: number;
  max: number;
  mean: number;
  count: number;
}

export function stats(source: Source, t0: number, t1: number): Stats {
  const { ring, column, scale } = source;
  const from = ring.lowerBound(t0);
  const to = ring.lowerBound(t1 + 1);
  let min = Infinity;
  let max = -Infinity;
  let sum = 0;
  let count = 0;
  for (let i = from; i < to; i++) {
    const v = column[ring.at(i)];
    if (Number.isNaN(v)) continue;
    if (v < min) min = v;
    if (v > max) max = v;
    sum += v;
    count++;
  }
  const latest = to > from ? column[ring.at(to - 1)] * scale : NaN;
  if (count === 0) return { latest, min: NaN, max: NaN, mean: NaN, count };
  // A negative scale would swap them; no chart uses one.
  return { latest, min: min * scale, max: max * scale, mean: (sum / count) * scale, count };
}

export interface Trace {
  line: string;
  /** The line closed down to `base`, for a filled chart; empty unless asked for. */
  area: string;
}

/**
 * The series from `t0` to `t1` as SVG path data, at most two points (the lowest and highest)
 * per `bucketMs`, so a spike narrower than a pixel still shows. Missing values and gaps in time
 * break the line.
 */
export function trace(
  source: Source,
  t0: number,
  t1: number,
  bucketMs: number,
  x: (t: number) => number,
  y: (v: number) => number,
  base: number | null,
): Trace {
  const { ring, column, gapMs, scale } = source;
  // One row either side, so the line runs to the chart's edges.
  const from = Math.max(0, ring.lowerBound(t0) - 1);
  const to = Math.min(ring.length, ring.lowerBound(t1 + 1) + 1);
  let line = "";
  let area = "";
  let segment = "";
  let firstX = 0;
  let lastX = 0;
  let previousT = NaN;
  let bucket = NaN;
  // The bucket's lowest and highest rows, as [time, value].
  let loT = 0;
  let loV = 0;
  let hiT = 0;
  let hiV = 0;
  let filled = false;

  const point = (t: number, v: number) => {
    const px = x(t);
    const py = y(v * scale);
    if (segment === "") {
      segment = `M${px.toFixed(1)},${py.toFixed(1)}`;
      firstX = px;
    } else {
      segment += `L${px.toFixed(1)},${py.toFixed(1)}`;
    }
    lastX = px;
  };
  const flushBucket = () => {
    if (!filled) return;
    if (loT === hiT) point(loT, loV);
    else if (loT < hiT) {
      point(loT, loV);
      point(hiT, hiV);
    } else {
      point(hiT, hiV);
      point(loT, loV);
    }
    filled = false;
  };
  const endSegment = () => {
    flushBucket();
    if (segment === "") return;
    line += segment;
    if (base !== null) {
      area += `${segment}L${lastX.toFixed(1)},${base.toFixed(1)}L${firstX.toFixed(1)},${base.toFixed(1)}Z`;
    }
    segment = "";
  };

  for (let i = from; i < to; i++) {
    const slot = ring.at(i);
    const t = ring.t[slot];
    const v = column[slot];
    if (Number.isNaN(v) || t - previousT > gapMs) endSegment();
    previousT = t;
    if (Number.isNaN(v)) continue;
    const b = Math.floor((t - t0) / bucketMs);
    if (b !== bucket) {
      flushBucket();
      bucket = b;
    }
    if (!filled) {
      loT = hiT = t;
      loV = hiV = v;
      filled = true;
    } else if (v < loV) {
      loT = t;
      loV = v;
    } else if (v > hiV) {
      hiT = t;
      hiV = v;
    }
  }
  endSegment();
  return { line, area };
}

/** The value nearest `t` within the series' gap, else NaN; and the row's time. */
export function nearest(source: Source, t: number): { t: number; v: number } {
  const { ring, column, gapMs, scale } = source;
  const i = ring.lowerBound(t);
  let best = -1;
  let distance = Infinity;
  for (const j of [i - 1, i]) {
    if (j < 0 || j >= ring.length) continue;
    const d = Math.abs(ring.time(j) - t);
    if (d < distance) {
      distance = d;
      best = j;
    }
  }
  if (best < 0 || distance > gapMs / 2) return { t, v: NaN };
  return { t: ring.time(best), v: column[ring.at(best)] * scale };
}

/** A reading for people: fewer decimals as the number grows. */
export function reading(v: number, digits?: number): string {
  if (!Number.isFinite(v)) return "—";
  return minus(v.toFixed(digits ?? decimals(Math.abs(v))));
}

function decimals(a: number): number {
  if (a === 0 || a >= 100) return 0;
  if (a >= 10) return 1;
  if (a >= 0.1) return 2;
  return 3;
}

/** A typographic minus, as wide as a digit, so signed columns line up. */
export function minus(text: string): string {
  return text.startsWith("-") ? `−${text.slice(1)}` : text;
}
