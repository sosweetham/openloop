<script lang="ts">
  // The newest pose of the head and each controller, and each hand's input, as numbers.
  import { reading } from "./chart";
  import type { Feed } from "./feed.svelte";

  /** A pose older than this, next to the newest row of any track, is not being tracked. */
  const STALE_MS = 1000;

  let { feed }: { feed: Feed } = $props();

  const bodies = [
    { id: "head", label: "Head", hand: null },
    { id: "left.grip", label: "Left controller", hand: "left" },
    { id: "right.grip", label: "Right controller", hand: "right" },
  ] as const;

  const latest = $derived.by(() => {
    void feed.version;
    const ring = feed.ring("poses");
    if (!ring || ring.length === 0) return null;
    const i = ring.length - 1;
    if (feed.newest - ring.time(i) > STALE_MS) return null;
    const slot = ring.at(i);
    return (id: string) => ring.columns.get(id)?.[slot] ?? NaN;
  });

  const pct = (v: number) => `${Math.round(Math.max(0, Math.min(1, Number.isFinite(v) ? v : 0)) * 100)}%`;
</script>

<div class="readout" aria-live="off">
  {#each bodies as body (body.id)}
    {@const at = latest}
    <section aria-label={body.label}>
      <h4>{body.label}</h4>
      {#if !at || (body.hand && at(`${body.hand}.active`) !== 1)}
        <p class="secondary small">Not tracked</p>
      {:else}
        <dl>
          <dt>Position</dt>
          <dd>
            {#each ["x", "y", "z"] as axis (axis)}
              <span><i>{axis}</i>{reading(at(`${body.id}.${axis}`), 3)}</span>
            {/each}
            <span class="unit">metres</span>
          </dd>
          <dt>Orientation</dt>
          <dd>
            {#each [["yaw", "yaw"], ["pitch", "pitch"], ["roll", "roll"]] as [field, name] (field)}
              <span><i>{name}</i>{reading(at(`${body.id}.${field}`), 1)}°</span>
            {/each}
          </dd>
          {#if body.hand}
            {@const trigger = at(`${body.hand}.trigger`)}
            {@const squeeze = at(`${body.hand}.squeeze`)}
            {@const sx = at(`${body.hand}.stick_x`)}
            {@const sy = at(`${body.hand}.stick_y`)}
            <dt>Input</dt>
            <dd class="input">
              <span class="meter" title="Trigger {reading(trigger, 2)}">
                <i>trigger</i>
                <span class="bar"><span style:width={pct(trigger)}></span></span>
                <b>{reading(trigger, 2)}</b>
              </span>
              <span class="meter" title="Grip {reading(squeeze, 2)}">
                <i>grip</i>
                <span class="bar"><span style:width={pct(squeeze)}></span></span>
                <b>{reading(squeeze, 2)}</b>
              </span>
              <span class="stick" title="Thumbstick {reading(sx, 2)}, {reading(sy, 2)}">
                <i>stick</i>
                <svg viewBox="-1.2 -1.2 2.4 2.4" width="26" height="26" aria-hidden="true">
                  <circle r="1" class="ring" />
                  <circle cx={Number.isFinite(sx) ? sx : 0} cy={Number.isFinite(sy) ? -sy : 0} r="0.28" class="knob" />
                </svg>
                <b>{reading(sx, 2)}, {reading(sy, 2)}</b>
              </span>
            </dd>
          {/if}
        </dl>
      {/if}
    </section>
  {/each}
</div>

<style>
  .readout {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(210px, 1fr));
  }

  section {
    padding: 10px 12px;
    min-width: 0;
  }

  h4 {
    margin: 0 0 6px;
    font-size: 12px;
    font-weight: 600;
  }

  dl {
    display: grid;
    gap: 1px;
    margin: 0;
    font-size: 11px;
    font-variant-numeric: tabular-nums;
  }

  dt {
    color: var(--secondary);
    font-size: 10px;
    margin-top: 4px;
  }

  dd {
    display: flex;
    flex-wrap: wrap;
    gap: 2px 10px;
    margin: 0;
  }

  i {
    font-style: normal;
    color: var(--secondary);
    margin-right: 3px;
  }

  .unit {
    color: var(--secondary);
  }

  .input {
    flex-direction: column;
    gap: 4px;
  }

  .meter,
  .stick {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .meter i,
  .stick i {
    width: 36px;
  }

  .bar {
    position: relative;
    flex: 1;
    max-width: 90px;
    height: 5px;
    border-radius: 3px;
    background: var(--control);
    overflow: hidden;
  }

  .bar span {
    position: absolute;
    inset: 0 auto 0 0;
    background: var(--series-1);
    border-radius: 3px;
  }

  b {
    font-weight: 500;
  }

  .ring {
    fill: none;
    stroke: var(--separator);
    stroke-width: 0.12;
  }

  .knob {
    fill: var(--series-1);
  }
</style>
