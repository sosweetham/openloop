<script lang="ts">
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import Daemon from "./Daemon.svelte";
  import { clockTime, duration, hz, routeName, size } from "./format";
  import HeadsetModel from "./HeadsetModel.svelte";
  import { runningCount } from "./library";
  import { statusModel } from "./model";
  import type { Page } from "./nav";
  import Section from "./Section.svelte";
  import type { CallError, Status } from "./types";

  let {
    status,
    error,
    restarting,
    now,
    onnavigate,
  }: {
    status: Status | null;
    error: CallError | null;
    restarting: boolean;
    now: number;
    onnavigate: (page: Page) => void;
  } = $props();

  const link = $derived(status?.link ?? null);
  const model = $derived(statusModel(status));
  const headsetName = $derived(link?.profile?.name ?? status?.headsets.find((h) => h.linked)?.model ?? "Headset");

  const headline = $derived.by(() => {
    if (!status) return "No openloopd, no headset";
    if (link) return `${headsetName} is linked over ${routeName(link.route)}`;
    if (status.headsets.length > 0) return `${status.headsets.length === 1 ? "A headset is" : "Headsets are"} here, not linked`;
    return "No headset linked";
  });

  const unauthorized = $derived(status?.headsets.some((h) => h.adb_state === "unauthorized") ?? false);

  const sourceNames = { tap: "App in front", synthetic: "Test tone", off: "Off" } as const;

  const tiles = $derived(
    status
      ? [
          {
            page: "headsets" as Page,
            label: "Headsets",
            value: String(status.headsets.length || (link ? 1 : 0)),
            detail: unauthorized ? "One waits for USB debugging" : link ? "One linked" : "None linked",
          },
          {
            page: "library" as Page,
            label: "Library",
            value: String(status.apps.length),
            detail: (() => {
              const running = runningCount(status.sessions, status.apps);
              const front = status.sessions.find((s) => s.foreground)?.app;
              if (running === 0) return status.apps.length === 1 ? "app" : "apps";
              return front ? `${running} running, ${front} in front` : `${running} running`;
            })(),
          },
          {
            page: "audio" as Page,
            label: "Audio",
            value: sourceNames[status.saved.audio],
            detail: status.audio.permission.state === "granted" ? "Recording allowed" : "Recording not allowed",
          },
        ]
      : [],
  );
</script>

<Section id="overview" title="Overview">
  <Daemon {status} {error} {restarting} {now} />

  <article class="hero">
    <HeadsetModel {model} size="hero" label={headline} />
    <div class="caption">
      <h2>{headline}</h2>
      {#if link}
        <p class="secondary">
          For {duration(now - link.since_ms)}, since {clockTime(link.since_ms)}
          {#if link.profile}
            · {size(link.profile.eye_size)} per eye at {hz(link.profile.refresh_rate)}{/if}
        </p>
        <div class="badges">
          {#if !link.greeted}<span class="badge orange">Waiting for hello</span>{/if}
          <span class="badge {link.tracking ? 'green' : 'orange'}">{link.tracking ? "Tracking" : "No tracking"}</span>
          <span class="badge {link.synced ? 'green' : 'orange'}">{link.synced ? "Clocks synced" : "Syncing clocks"}</span>
          <span class="badge">{link.video_size ? `Streaming ${size(link.video_size)}` : "Not streaming"}</span>
        </div>
      {:else if status && unauthorized}
        <p class="secondary">Put the headset on and accept the “Allow USB debugging” prompt.</p>
      {:else if status}
        <p class="secondary">Plug the Quest into this Mac with a USB-C cable that carries data.</p>
      {:else}
        <p class="secondary">openloopd owns the headset; start it to link one.</p>
      {/if}
    </div>
  </article>

  {#if tiles.length > 0}
    <div class="tiles">
      {#each tiles as tile (tile.page)}
        <button class="tile" onclick={() => onnavigate(tile.page)}>
          <span class="tile-label secondary">{tile.label}<ChevronRight size={13} /></span>
          <span class="tile-value">{tile.value}</span>
          <span class="tile-detail secondary small">{tile.detail}</span>
        </button>
      {/each}
    </div>
  {/if}
</Section>

<style>
  .hero,
  .tile {
    background: var(--group);
    border-radius: var(--radius);
    box-shadow:
      0 0 0 1px var(--separator),
      var(--shadow);
  }

  .hero {
    margin-top: 14px;
    overflow: hidden;
  }

  .caption {
    padding: 0 18px 16px;
    text-align: center;
  }

  .caption h2 {
    font-size: 16px;
    font-weight: 600;
    letter-spacing: -0.01em;
  }

  .caption p {
    margin-top: 3px;
  }

  .badges {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 4px;
    margin-top: 9px;
  }

  .tiles {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(150px, 1fr));
    gap: 10px;
    margin-top: 14px;
  }

  .tile {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 2px;
    padding: 11px 13px 12px;
    text-align: left;
    border-radius: var(--radius);
  }

  .tile:hover:not(:disabled) {
    filter: none;
    background: color-mix(in oklab, var(--group) 92%, var(--text));
  }

  .tile-label {
    display: flex;
    align-items: center;
    gap: 2px;
    font-size: 12px;
  }

  .tile-value {
    font-size: 19px;
    font-weight: 600;
    letter-spacing: -0.01em;
    font-variant-numeric: tabular-nums;
  }

  .tile-detail {
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
