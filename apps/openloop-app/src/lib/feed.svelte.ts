// The Telemetry page's copy of openloopd's live window: one ring per track, columnar, filled by
// polling `Telemetry { since }` (docs/ARCHITECTURE.md § Telemetry). The rings are plain typed
// arrays, written in place; `version` is the one reactive value, bumped after each poll, so the
// charts recompute once per poll and never per row.
import { api } from "./api";
import type { Catalog, SeriesInfo, TelemetryData } from "./types";

/** The longest window the page shows: openloopd's whole live window. */
export const MAX_WINDOW_S = 600;
/** openloopd's `MAX_POINTS`: a poll never thins what it has not sent before. */
const MAX_POINTS = 20_000;
/** Rows a second when the catalog gives a track no rate (the headset's own reports). */
const REPORTED_HZ = 1;

/** A track's rows, oldest first, in a ring of fixed capacity. */
export class Ring {
  readonly capacity: number;
  readonly t: Float64Array;
  readonly columns = new Map<string, Float32Array>();
  /** Where the oldest row sits. */
  start = 0;
  length = 0;

  constructor(capacity: number, ids: string[]) {
    this.capacity = capacity;
    this.t = new Float64Array(capacity);
    for (const id of ids) this.columns.set(id, new Float32Array(capacity));
  }

  /** The slot of the `i`th row, oldest first. */
  at(i: number): number {
    const slot = this.start + i;
    return slot >= this.capacity ? slot - this.capacity : slot;
  }

  time(i: number): number {
    return this.t[this.at(i)];
  }

  /** The first row at or after `ms`. */
  lowerBound(ms: number): number {
    let lo = 0;
    let hi = this.length;
    while (lo < hi) {
      const mid = (lo + hi) >> 1;
      if (this.time(mid) < ms) lo = mid + 1;
      else hi = mid;
    }
    return lo;
  }

  clear() {
    this.start = 0;
    this.length = 0;
  }

  append(t_ms: number[], series: { id: string; values: (number | null)[] }[]) {
    const incoming = series.map((s) => [this.columns.get(s.id), s.values] as const);
    for (let r = 0; r < t_ms.length; r++) {
      let slot: number;
      if (this.length < this.capacity) {
        slot = this.at(this.length);
        this.length++;
      } else {
        slot = this.start;
        this.start = this.at(1);
      }
      this.t[slot] = t_ms[r];
      for (const column of this.columns.values()) column[slot] = NaN;
      for (const [column, values] of incoming) {
        if (column) column[slot] = values[r] ?? NaN;
      }
    }
  }

  /** The newest time, or NaN while empty. */
  newest(): number {
    return this.length > 0 ? this.time(this.length - 1) : NaN;
  }
}

export class Feed {
  /** Bumped after every change to the rings. */
  version = $state(0);
  catalog = $state<Catalog | null>(null);
  error = $state("");
  /** The newest row of any track, Unix ms: where a live chart's window ends. */
  newest = $state(NaN);

  rings = new Map<string, Ring>();
  private since: number | null = null;
  /** Bumped by `reset`, so a poll in flight across one is dropped. */
  private epoch = 0;
  private wanted: string[];
  private rowsPerSecond = 0;

  constructor(wanted: string[]) {
    this.wanted = wanted;
  }

  info(id: string): SeriesInfo | undefined {
    return this.catalog?.series.find((s) => s.id === id);
  }

  ring(track: string): Ring | undefined {
    return this.rings.get(track);
  }

  /** Reads the catalog and makes a ring per track for the series this page draws. */
  async start() {
    const catalog = await api.telemetryCatalog();
    const wanted = new Set(this.wanted);
    this.rings.clear();
    this.rowsPerSecond = 0;
    for (const track of catalog.tracks) {
      const ids = catalog.series.filter((s) => s.track === track.id && wanted.has(s.id)).map((s) => s.id);
      const hz = track.rate_hz > 0 ? track.rate_hz : REPORTED_HZ;
      this.rowsPerSecond += hz;
      // A little over the window, as reports drift and rates are approximate.
      this.rings.set(track.id, new Ring(Math.ceil(MAX_WINDOW_S * hz * 1.1) + 16, ids));
    }
    this.wanted = catalog.series.filter((s) => wanted.has(s.id)).map((s) => s.id);
    this.catalog = catalog;
  }

  /** Drops what is held; the next poll reads back as far as `seconds`. */
  reset() {
    this.epoch++;
    this.since = null;
    for (const ring of this.rings.values()) ring.clear();
    this.newest = NaN;
    this.version++;
  }

  /**
   * One poll. The first after a reset asks where the sequence is, then reads back about
   * `seconds` of rows: rows of all tracks share one sequence, so their rates say how far back
   * that is.
   */
  async poll(seconds: number) {
    if (!this.catalog) await this.start();
    const epoch = this.epoch;
    let since = this.since;
    let replace = false;
    if (since === null) {
      const head = await api.telemetry(null, this.wanted, 1);
      since = Math.max(0, head.seq - Math.ceil(seconds * this.rowsPerSecond * 1.15));
      replace = true;
    }
    const data = await api.telemetry(since, this.wanted, MAX_POINTS);
    if (epoch !== this.epoch) return;
    // A sequence that went back is another run of openloopd.
    if (data.gap || data.seq < since) replace = true;
    this.take(data, replace);
    this.error = "";
  }

  private take(data: TelemetryData, replace: boolean) {
    if (replace) for (const ring of this.rings.values()) ring.clear();
    let newest = replace ? NaN : this.newest;
    for (const track of data.tracks) {
      const ring = this.rings.get(track.track);
      if (!ring || track.t_ms.length === 0) continue;
      ring.append(track.t_ms, track.series);
      const last = ring.newest();
      if (!(newest >= last)) newest = last;
    }
    this.since = data.seq;
    this.newest = newest;
    this.version++;
  }
}

/** The moment under the pointer, shared so every chart marks it; `chart` shows the tooltip. */
export class Hover {
  t = $state<number | null>(null);
  chart = $state<string | null>(null);
}

/** How far apart rows of `track` may be before a line breaks: a few sample periods. */
export function gapMs(catalog: Catalog, track: string): number {
  const hz = catalog.tracks.find((t) => t.id === track)?.rate_hz ?? 0;
  return hz > 0 ? 3500 / hz : 2500;
}
