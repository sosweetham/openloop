<script lang="ts">
  // Live charts of openloopd's telemetry (docs/ARCHITECTURE.md § Telemetry), polled while the
  // page and the window show, and what openloopd keeps of it.
  import Pause from "@lucide/svelte/icons/pause";
  import Play from "@lucide/svelte/icons/play";
  import { onMount, untrack } from "svelte";
  import { asCallError, describeError } from "./api";
  import Chart, { type Line } from "./Chart.svelte";
  import { clockTime, routeName, telemetryRoute } from "./format";
  import { ORIENTATION_IDS } from "./pose";
  import PoseReadout from "./PoseReadout.svelte";
  import PoseView from "./PoseView.svelte";
  import Section from "./Section.svelte";
  import { Feed, Hover, MAX_WINDOW_S } from "./feed.svelte";
  import TelemetryStorage from "./TelemetryStorage.svelte";
  import type { Settings } from "./types";

  const POLL_MS = 250;
  const MBIT = 8 / 1e6;

  let {
    settings,
    onapply,
  }: { settings: Settings | null; onapply: (change: Partial<Settings>) => void } = $props();

  interface ChartSpec {
    title: string;
    unit: string;
    lines: Line[];
    area?: boolean;
    yMin?: number | null;
    yMax?: number;
    digits?: number;
  }

  interface Panel {
    id: string;
    title: string;
    charts: ChartSpec[];
  }

  const angles = (body: string): Line[] => [
    { id: `${body}.yaw`, label: "Yaw" },
    { id: `${body}.pitch`, label: "Pitch" },
    { id: `${body}.roll`, label: "Roll" },
  ];

  const panels: Panel[] = [
    {
      id: "link",
      title: "Link",
      charts: [
        {
          title: "Round trip",
          unit: "ms",
          lines: [
            { id: "link.rtt_ms", label: "Latest ping" },
            { id: "link.rtt_best_ms", label: "Best (clock mapping)" },
          ],
        },
        {
          title: "Throughput",
          unit: "Mbit/s",
          lines: [
            { id: "link.tx_video_bps", label: "Video sent", scale: MBIT },
            { id: "link.tx_audio_bps", label: "Audio sent", scale: MBIT },
            { id: "link.rx_bps", label: "Received", scale: MBIT },
            { id: "link.tx_urgent_bps", label: "Control sent", scale: MBIT },
          ],
        },
        {
          title: "Waiting for the link",
          unit: "ms",
          lines: [
            { id: "link.wait_max_ms", label: "Longest wait" },
            { id: "link.write_max_ms", label: "Longest write" },
          ],
        },
      ],
    },
    {
      id: "video",
      title: "Video",
      charts: [
        {
          title: "Frame rate",
          unit: "fps",
          lines: [
            { id: "video.submitted_fps", label: "Submitted" },
            { id: "video.sent_fps", label: "Sent" },
            { id: "headset.displayed_fps", label: "Displayed" },
          ],
        },
        {
          title: "Frames lost",
          unit: "/s",
          lines: [
            { id: "video.dropped_fps", label: "Dropped" },
            { id: "headset.late_fps", label: "Late" },
            { id: "headset.missed_fps", label: "Missed display" },
          ],
        },
        { title: "Bitrate", unit: "Mbit/s", lines: [{ id: "video.bitrate_mbps", label: "Bitrate" }], area: true },
        {
          title: "Frame timing",
          unit: "ms",
          lines: [
            { id: "video.start_to_encoded_ms", label: "Start → encoded" },
            { id: "headset.decode_ms", label: "Decode" },
            { id: "headset.lateness_ms", label: "Lateness" },
          ],
        },
      ],
    },
    {
      id: "headset",
      title: "Headset",
      charts: [
        {
          title: "Battery",
          unit: "%",
          lines: [{ id: "headset.battery_percent", label: "Battery" }],
          area: true,
          yMax: 100,
          digits: 0,
        },
        { title: "Render rate", unit: "fps", lines: [{ id: "headset.render_fps", label: "Display frames" }], area: true },
        {
          title: "Display period",
          unit: "ms",
          lines: [
            { id: "headset.display_period_ms", label: "Predicted" },
            { id: "headset.frame_interval_ms", label: "Measured" },
          ],
          yMin: null,
        },
        {
          title: "Audio output",
          unit: "ms",
          lines: [{ id: "headset.audio_buffered_ms", label: "Buffered" }],
          area: true,
        },
        {
          title: "Audio underruns",
          unit: "/s",
          lines: [{ id: "headset.audio_underruns_ps", label: "Underruns" }],
          area: true,
        },
      ],
    },
    {
      id: "audio",
      title: "Audio",
      charts: [
        {
          title: "Packets",
          unit: "/s",
          lines: [
            { id: "audio.packets_ps", label: "Sent" },
            { id: "headset.audio_packets_ps", label: "Played" },
          ],
        },
        {
          title: "Dropouts",
          unit: "/s",
          lines: [
            { id: "headset.audio_dropouts_ps", label: "Dropouts" },
            { id: "headset.audio_late_ps", label: "Late" },
            { id: "headset.audio_lost_ps", label: "Lost" },
          ],
        },
      ],
    },
    {
      id: "tracking",
      title: "Tracking",
      charts: [
        { title: "Tracking rate", unit: "Hz", lines: [{ id: "tracking.rate_hz", label: "Samples" }], area: true },
        {
          title: "Sample timing",
          unit: "ms",
          lines: [
            { id: "tracking.age_ms", label: "Age" },
            { id: "tracking.lead_ms", label: "Lead" },
          ],
        },
      ],
    },
    {
      id: "pose",
      title: "Pose",
      charts: [
        { title: "Head", unit: "°", lines: angles("head"), yMin: null, digits: 1 },
        { title: "Left controller", unit: "°", lines: angles("left.grip"), yMin: null, digits: 1 },
        { title: "Right controller", unit: "°", lines: angles("right.grip"), yMin: null, digits: 1 },
      ],
    },
  ];

  const READOUT = [
    ...["head", "left.grip", "right.grip"].flatMap((b) => ["x", "y", "z"].map((f) => `${b}.${f}`)),
    ...["left", "right"].flatMap((h) => ["active", "trigger", "squeeze", "stick_x", "stick_y"].map((f) => `${h}.${f}`)),
  ];
  const BADGES = ["link.up", "link.route", "headset.charging", "headset.thermal_status"];
  const wanted = [...new Set([...panels.flatMap((p) => p.charts.flatMap((c) => c.lines.map((l) => l.id))), ...READOUT, ...ORIENTATION_IDS, ...BADGES])];

  const feed = new Feed(wanted);
  const hover = new Hover();

  const windows = [
    { s: 30, label: "30 s" },
    { s: 120, label: "2 min" },
    { s: MAX_WINDOW_S, label: "10 min" },
  ];
  let windowS = $state(120);
  let paused = $state(false);
  let visible = $state(document.visibilityState === "visible");

  const t1 = $derived(Number.isFinite(feed.newest) ? feed.newest : Date.now());
  const t0 = $derived(t1 - windowS * 1000);

  function setWindow(s: number) {
    // A longer window reads back what is not held yet; a shorter one only looks at less.
    if (s > windowS && !paused) feed.reset();
    windowS = s;
  }

  onMount(() => {
    const update = () => (visible = document.visibilityState === "visible");
    document.addEventListener("visibilitychange", update);
    return () => document.removeEventListener("visibilitychange", update);
  });

  // One poll at a time, every POLL_MS while the page shows, live, in a visible window.
  $effect(() => {
    if (paused || !visible) return;
    const seconds = windowS;
    let stopped = false;
    let timer: ReturnType<typeof setTimeout>;
    const tick = async () => {
      const started = performance.now();
      try {
        await feed.poll(seconds);
      } catch (e) {
        feed.error = describeError(asCallError(e));
      }
      if (!stopped) timer = setTimeout(tick, Math.max(0, POLL_MS - (performance.now() - started)));
    };
    untrack(tick);
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  });

  function latest(track: string, id: string): number {
    void feed.version;
    const ring = feed.ring(track);
    if (!ring || ring.length === 0) return NaN;
    return ring.columns.get(id)?.[ring.at(ring.length - 1)] ?? NaN;
  }

  const THERMAL = ["Cool", "Warm", "Moderate", "Severe", "Critical", "Emergency", "Shutting down"];

  const badges = $derived.by(() => {
    void feed.version;
    const up = latest("scalars", "link.up") === 1;
    const route = telemetryRoute(latest("scalars", "link.route"));
    const charging = latest("headset", "headset.charging");
    const thermal = latest("headset", "headset.thermal_status");
    return {
      link: up
        ? {
            text: route ? `Linked over ${routeName(route)}` : "Linked",
            tone: route === null || route === "adb" ? "accent" : "usb",
          }
        : { text: "Not linked", tone: "" },
      charging: Number.isFinite(charging) ? (charging === 1 ? "Charging" : "On battery") : null,
      thermal: Number.isFinite(thermal) ? { text: THERMAL[thermal] ?? `Thermal ${thermal}`, tone: thermal >= 3 ? "red" : thermal >= 2 ? "orange" : "" } : null,
    };
  });

  // The page scrolls inside <main>; scrollIntoView would also scroll the window's own root.
  function jump(id: string) {
    const target = document.getElementById(`panel-${id}`);
    const main = target?.closest("main");
    if (!target || !main) return;
    const top = target.getBoundingClientRect().top - main.getBoundingClientRect().top + main.scrollTop - 12;
    const reduce = matchMedia("(prefers-reduced-motion: reduce)").matches;
    main.scrollTo({ top, behavior: reduce ? "auto" : "smooth" });
  }
</script>

<Section id="telemetry" title="Telemetry" subtitle={paused ? `Paused at ${clockTime(t1, true)}` : "Live from openloopd, newest on the right"}>
  {#snippet actions()}
    <div class="segmented" role="radiogroup" aria-label="Time window">
      {#each windows as w (w.s)}
        <label class:checked={windowS === w.s}>
          <input type="radio" name="telemetry-window" checked={windowS === w.s} onchange={() => setWindow(w.s)} />
          {w.label}
        </label>
      {/each}
    </div>
    <button class="pause" aria-pressed={paused} onclick={() => (paused = !paused)}>
      {#if paused}<Play size={14} aria-hidden="true" />Resume{:else}<Pause size={14} aria-hidden="true" />Pause{/if}
    </button>
  {/snippet}

  <nav class="jump" aria-label="Panels">
    {#each panels as p (p.id)}<button onclick={() => jump(p.id)}>{p.title}</button>{/each}
    <button onclick={() => jump("data")}>Data</button>
  </nav>

  {#if feed.error}<p class="note error banner" role="alert">{feed.error}</p>{/if}

  {#each panels as panel (panel.id)}
    <div class="heading" id="panel-{panel.id}">
      <h2>{panel.title}</h2>
      {#if panel.id === "link"}
        <span class="badge {badges.link.tone}">{badges.link.text}</span>
      {:else if panel.id === "headset"}
        {#if badges.charging}<span class="badge" class:green={badges.charging === "Charging"}>{badges.charging}</span>{/if}
        {#if badges.thermal}<span class="badge {badges.thermal.tone}">{badges.thermal.text}</span>{/if}
      {/if}
    </div>
    <div class="group charts">
      {#each panel.charts as chart (chart.title)}
        <Chart {feed} {hover} {t0} {t1} live={!paused} {...chart} />
      {/each}
    </div>
    {#if panel.id === "pose"}
      <div class="group readout">
        <PoseView {feed} />
        <PoseReadout {feed} />
      </div>
    {/if}
  {/each}

  <div class="heading" id="panel-data">
    <h2>Data</h2>
  </div>
  <TelemetryStorage {settings} {onapply} oncleared={() => feed.reset()} />
</Section>

<style>
  .jump {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
    margin: -4px 0 4px;
  }

  .jump button {
    padding: 2px 9px;
    font-size: 12px;
    color: var(--secondary);
    background: none;
  }

  .jump button:hover:not(:disabled) {
    background: var(--control);
    color: var(--text);
    filter: none;
  }

  .banner {
    margin: 8px 0;
    padding: 0 2px;
  }

  .heading {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 20px 2px 8px;
  }

  h2 {
    font-size: 13px;
    font-weight: 600;
    color: var(--secondary);
    margin-right: auto;
  }

  .charts {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(300px, 1fr));
    overflow: hidden;
  }

  /* A hairline right of and below every chart; the group's clipping hides the outer ones. */
  .charts > :global(*) {
    box-shadow:
      1px 0 0 var(--separator),
      0 1px 0 var(--separator);
  }

  .group.charts > :global(* + *) {
    border-top: 0;
  }

  .readout {
    margin-top: 10px;
  }

  .pause {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-width: 84px;
    justify-content: center;
  }

  .segmented {
    display: inline-flex;
    padding: 2px;
    border-radius: 7px;
    background: var(--control);
  }

  .segmented label {
    position: relative;
    padding: 2px 9px;
    border-radius: 5px;
    color: var(--secondary);
    white-space: nowrap;
  }

  .segmented label.checked {
    background: var(--control-active);
    box-shadow: 0 1px 2px rgb(0 0 0 / 0.15);
    color: var(--text);
    font-weight: 500;
  }

  .segmented input {
    position: absolute;
    inset: 0;
    margin: 0;
    opacity: 0;
  }

  .segmented label:has(input:focus-visible) {
    outline: 3px solid color-mix(in srgb, var(--accent) 55%, transparent);
  }
</style>
