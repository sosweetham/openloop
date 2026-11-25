<script lang="ts" module>
  /** A series on a chart: its id in openloopd's catalog, a short name, and a factor for its unit. */
  export interface Line {
    id: string;
    label: string;
    scale?: number;
  }
</script>

<script lang="ts">
  import { Html, LayerCake, Svg, type LayerCakeContext } from "layercake";
  import { clockTime } from "./format";
  import { minus, nearest, reading, stats, trace, type Source, type Stats } from "./chart";
  import { gapMs, type Feed, type Hover } from "./feed.svelte";

  const HEIGHT = 120;
  const PADDING = { top: 16, right: 10, bottom: 18, left: 40 };

  let {
    feed,
    title,
    unit,
    lines,
    t0,
    t1,
    live,
    hover,
    area = false,
    yMin = 0,
    yMax,
    digits,
  }: {
    feed: Feed;
    title: string;
    unit: string;
    lines: Line[];
    t0: number;
    t1: number;
    /** The window ends now, rather than where it was paused. */
    live: boolean;
    hover: Hover;
    /** Filled under a single line. */
    area?: boolean;
    /** A value the scale always includes; null to fit the data alone. */
    yMin?: number | null;
    /** A fixed top, for a percentage. */
    yMax?: number;
    digits?: number;
  } = $props();

  const id = $props.id();
  let hidden = $state<Set<string>>(new Set());

  type Drawn = Line & { slot: number; source: Source | null };
  const drawn: Drawn[] = $derived.by(() => {
    const catalog = feed.catalog;
    return lines.map((line, slot) => {
      const info = catalog?.series.find((s: { id: string }) => s.id === line.id);
      const ring = info ? feed.ring(info.track) : undefined;
      const column = ring?.columns.get(line.id);
      const source =
        catalog && info && ring && column
          ? { ring, column, gapMs: gapMs(catalog, info.track), scale: line.scale ?? 1 }
          : null;
      return { ...line, slot, source };
    });
  });

  const view = $derived.by(() => {
    void feed.version;
    const all: (Stats | null)[] = drawn.map((d) => (d.source ? stats(d.source, t0, t1) : null));
    let lo = yMin ?? Infinity;
    let hi = -Infinity;
    for (let i = 0; i < drawn.length; i++) {
      const s = all[i];
      if (!s || s.count === 0 || hidden.has(drawn[i].id)) continue;
      lo = Math.min(lo, s.min);
      hi = Math.max(hi, s.max);
    }
    if (yMax !== undefined) hi = yMax;
    if (!Number.isFinite(lo) || !Number.isFinite(hi)) [lo, hi] = [0, 1];
    if (hi - lo < 1e-6) [lo, hi] = lo === 0 ? [0, 1] : [lo - Math.abs(lo) * 0.1, hi + Math.abs(hi) * 0.1];
    return { stats: all, domain: [lo, hi] as [number, number], empty: all.every((s) => !s || s.count === 0) };
  });

  const single = $derived(lines.length === 1);
  const filled = $derived(area && single);

  function paths(k: LayerCakeContext) {
    void feed.version;
    const x = k.xScale as (t: number) => number;
    const y = k.yScale as (v: number) => number;
    const bucketMs = (t1 - t0) / Math.max(1, k.width);
    const base = y(Math.max(k.yDomain[0], Math.min(0, k.yDomain[1])));
    return drawn
      .filter((d) => d.source && !hidden.has(d.id))
      .map((d) => ({ ...d, trace: trace(d.source!, t0, t1, bucketMs, x, y, filled ? base : null) }));
  }

  /** A tick's value with as many decimals as the step between ticks needs. */
  function tickLabel(v: number, ticks: number[]): string {
    const step = ticks.length > 1 ? Math.abs(ticks[1] - ticks[0]) : 1;
    return minus(v.toFixed(Math.max(0, Math.min(3, -Math.floor(Math.log10(step) + 1e-9)))));
  }

  function xTicks(): { t: number; label: string }[] {
    const span = (t1 - t0) / 1000;
    const step = span <= 40 ? 10 : span <= 150 ? 30 : 180;
    const ticks = [];
    for (let s = 0; s <= span + 0.001; s += step) {
      ticks.push({ t: t1 - s * 1000, label: s === 0 ? (live ? "now" : clockTime(t1, true)) : `−${s < 60 ? `${s} s` : `${s / 60} min`}` });
    }
    return ticks;
  }

  function track(event: PointerEvent, k: LayerCakeContext) {
    const [px] = k.pointer(event);
    if (!Number.isFinite(px) || px < 0 || px > k.width) return leave();
    hover.t = (k.xScale as unknown as { invert: (px: number) => number }).invert(px);
    hover.chart = id;
  }

  function leave() {
    if (hover.chart === id) {
      hover.t = null;
      hover.chart = null;
    }
  }

  function toggle(line: string) {
    const next = new Set(hidden);
    if (next.has(line)) next.delete(line);
    else if (next.size < lines.length - 1) next.add(line);
    hidden = next;
  }

  const withUnit = (v: number) =>
    Number.isFinite(v) && unit ? `${reading(v, digits)}${unit === "°" ? "" : " "}${unit}` : reading(v, digits);
</script>

<figure class="chart" aria-labelledby="{id}-title">
  <header>
    <h3 id="{id}-title">{title}</h3>
    {#if single}
      {@const s = view.stats[0]}
      <p class="now">
        <span class="value">{reading(s?.latest ?? NaN, digits)}</span>
        {#if unit}<span class="unit">{unit}</span>{/if}
      </p>
    {/if}
  </header>

  <div class="plot" style:height="{HEIGHT}px">
    {#if view.empty}
      <p class="empty secondary">{feed.catalog ? "No data in this window" : "Loading…"}</p>
    {/if}
    <LayerCake padding={PADDING} xDomain={[t0, t1]} yDomain={view.domain} yNice={4} data={[]}>
      {#snippet children(k)}
        {@const drawnPaths = paths(k)}
        {@const yTicks = (k.yScale as unknown as { ticks: (n: number) => number[] }).ticks(3)}
        <Svg label="{title}, {unit}">
          <g class="grid" aria-hidden="true">
            {#each yTicks as tick (tick)}
              {@const py = k.yScale(tick)}
              <line x1="0" x2={k.width} y1={py} y2={py} />
              <text x="-6" y={py} dy="0.32em" text-anchor="end">{tickLabel(tick, yTicks)}</text>
            {/each}
            {#if unit}<text class="unit" x={-PADDING.left} y={-9}>{unit === "°" ? "degrees" : unit}</text>{/if}
            {#each xTicks() as tick (tick.t)}
              {@const px = k.xScale(tick.t)}
              <text x={px} y={k.height + 13} text-anchor={tick.t === t1 ? "end" : px < 12 ? "start" : "middle"}>{tick.label}</text>
            {/each}
          </g>
          {#each drawnPaths as d (d.id)}
            {#if filled}
              <path class="area" d={d.trace.area} style:fill="var(--series-{d.slot + 1})" />
            {/if}
            <path
              class="line"
              class:dashed={d.slot === 3}
              d={d.trace.line}
              style:stroke="var(--series-{d.slot + 1})"
            />
          {/each}
          {#if hover.t !== null && hover.t >= t0 && hover.t <= t1}
            {@const px = k.xScale(hover.t)}
            <line class="rule" x1={px} x2={px} y1="0" y2={k.height} />
            {#each drawnPaths as d (d.id)}
              {@const near = nearest(d.source!, hover.t)}
              {#if Number.isFinite(near.v)}
                <circle class="dot" cx={k.xScale(near.t)} cy={k.yScale(near.v)} r="3.5" style:fill="var(--series-{d.slot + 1})" />
              {/if}
            {/each}
          {/if}
        </Svg>
        <Html>
          <div class="capture" role="presentation" onpointermove={(e) => track(e, k)} onpointerleave={leave}></div>
          {#if hover.chart === id && hover.t !== null}
            {@const px = k.xScale(hover.t)}
            <div class="tooltip" class:left={px > k.width / 2} style:left="{px}px" role="status">
              <p class="time">{clockTime(hover.t, true)}</p>
              {#each drawnPaths as d (d.id)}
                <p>
                  <span class="swatch" class:dashed={d.slot === 3} style:--color="var(--series-{d.slot + 1})"></span>
                  {#if !single}<span class="name">{d.label}</span>{/if}
                  <span class="v">{withUnit(nearest(d.source!, hover.t).v)}</span>
                </p>
              {/each}
            </div>
          {/if}
        </Html>
      {/snippet}
    </LayerCake>
  </div>

  {#if single}
    {@const s = view.stats[0]}
    <p class="summary secondary">
      min <b>{reading(s?.min ?? NaN, digits)}</b> · avg <b>{reading(s?.mean ?? NaN, digits)}</b> · max
      <b>{reading(s?.max ?? NaN, digits)}</b>
    </p>
  {:else}
    <table class="legend">
      <thead>
        <tr>
          <th scope="col"><span class="visually-hidden">Series</span></th>
          <th scope="col">now</th>
          <th scope="col">min</th>
          <th scope="col">avg</th>
          <th scope="col">max</th>
        </tr>
      </thead>
      <tbody>
        {#each drawn as d, i (d.id)}
          {@const s = view.stats[i]}
          <tr class:off={hidden.has(d.id)}>
            <th scope="row">
              <button
                class="toggle"
                aria-pressed={!hidden.has(d.id)}
                title={hidden.has(d.id) ? `Show ${d.label}` : `Hide ${d.label}`}
                onclick={() => toggle(d.id)}
              >
                <span class="swatch" class:dashed={d.slot === 3} style:--color="var(--series-{d.slot + 1})"></span>
                {d.label}
              </button>
            </th>
            <td class="strong">{reading(s?.latest ?? NaN, digits)}</td>
            <td>{reading(s?.min ?? NaN, digits)}</td>
            <td>{reading(s?.mean ?? NaN, digits)}</td>
            <td>{reading(s?.max ?? NaN, digits)}</td>
          </tr>
        {/each}
      </tbody>
    </table>
  {/if}
</figure>

<style>
  .chart {
    margin: 0;
    padding: 10px 12px 9px;
    min-width: 0;
  }

  header {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 8px;
    margin-bottom: 4px;
  }

  h3 {
    font-size: 12px;
    font-weight: 600;
  }

  .now {
    white-space: nowrap;
    font-variant-numeric: tabular-nums;
  }

  .now .value {
    font-size: 17px;
    font-weight: 600;
    letter-spacing: -0.01em;
  }

  .now .unit,
  .summary {
    color: var(--secondary);
    font-size: 11px;
  }

  .now .unit {
    margin-left: 3px;
  }

  .plot {
    position: relative;
  }

  .empty {
    position: absolute;
    inset: 16px 0 18px 40px;
    display: grid;
    place-items: center;
    font-size: 11px;
  }

  .grid line {
    stroke: var(--separator);
    stroke-width: 1;
  }

  .grid text {
    fill: var(--secondary);
    font-size: 10px;
    font-variant-numeric: tabular-nums;
  }

  .grid .unit {
    font-size: 10px;
    font-weight: 500;
  }

  .line {
    fill: none;
    stroke-width: 1.5;
    stroke-linejoin: round;
    stroke-linecap: round;
  }

  .line.dashed {
    stroke-dasharray: 5 3;
  }

  .area {
    opacity: 0.13;
    stroke: none;
  }

  .rule {
    stroke: var(--secondary);
    stroke-width: 1;
    stroke-dasharray: 2 2;
  }

  .dot {
    stroke: var(--group);
    stroke-width: 2;
  }

  .capture {
    position: absolute;
    inset: 0;
  }

  .tooltip {
    position: absolute;
    top: 0;
    transform: translateX(10px);
    z-index: 2;
    min-width: 96px;
    padding: 5px 8px;
    border-radius: 7px;
    background: var(--group);
    box-shadow:
      0 0 0 1px var(--separator),
      0 6px 18px oklch(0 0 0 / 0.16);
    font-size: 11px;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
    pointer-events: none;
  }

  .tooltip.left {
    transform: translateX(calc(-100% - 10px));
  }

  .tooltip p {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .tooltip .time {
    color: var(--secondary);
    margin-bottom: 2px;
  }

  .tooltip .name {
    flex: 1;
    color: var(--secondary);
  }

  .tooltip .v {
    margin-left: auto;
    font-weight: 600;
  }

  .swatch {
    flex: none;
    display: inline-block;
    width: 12px;
    height: 0;
    border-top: 2px solid var(--color);
    vertical-align: middle;
  }

  .swatch.dashed {
    border-top-style: dashed;
  }

  .summary {
    margin-top: 2px;
    font-variant-numeric: tabular-nums;
  }

  .summary b {
    color: var(--text);
    font-weight: 500;
  }

  .legend {
    width: 100%;
    margin-top: 4px;
    border-collapse: collapse;
    font-size: 11px;
    font-variant-numeric: tabular-nums;
  }

  .legend thead th {
    color: var(--secondary);
    font-weight: 400;
    text-align: right;
    padding: 0 0 1px 8px;
  }

  .legend th[scope="row"] {
    text-align: left;
    font-weight: 400;
  }

  .legend td {
    text-align: right;
    padding-left: 8px;
    color: var(--secondary);
    white-space: nowrap;
  }

  .legend td.strong {
    color: var(--text);
    font-weight: 600;
  }

  .toggle {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 1px 4px;
    margin-left: -4px;
    background: none;
    border-radius: 4px;
    text-align: left;
  }

  .toggle:hover:not(:disabled) {
    background: var(--control);
    filter: none;
  }

  tr.off .toggle {
    color: var(--secondary);
  }

  tr.off .swatch {
    opacity: 0.35;
  }

  tr.off td {
    opacity: 0.5;
  }
</style>
