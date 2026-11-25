<script lang="ts">
  // The telemetry openloopd keeps: what is on disk, the cap, and writing it out or deleting it.
  import Download from "@lucide/svelte/icons/download";
  import FileArchive from "@lucide/svelte/icons/file-archive";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import { onMount } from "svelte";
  import { api, asCallError, describeError } from "./api";
  import Confirm from "./Confirm.svelte";
  import { bytes, dateTime, duration, fileDate } from "./format";
  import type { ExportFormat, Settings, TelemetryUsage, Written } from "./types";

  const USAGE_MS = 5000;
  const MAX_MB = 100_000;
  /** The steps − and + move between. */
  const STEPS = [0, 50, 100, 200, 500, 1000, 2000, 5000, 10_000, 50_000, 100_000];

  let {
    settings,
    onapply,
    oncleared,
  }: {
    settings: Settings | null;
    onapply: (change: Partial<Settings>) => void;
    /** The live window was emptied too. */
    oncleared: () => void;
  } = $props();

  let usage = $state<TelemetryUsage | null>(null);
  let usageError = $state("");
  let capError = $state("");

  type Range = "live" | "hour" | "all";
  let range = $state<Range>("live");
  let format = $state<ExportFormat>("csv");
  let busy = $state<"export" | "report" | "clear" | null>(null);
  let result = $state<{ ok: boolean; text: string; written?: Written } | null>(null);
  let confirmClear = $state(false);

  const ranges: { value: Range; label: string }[] = [
    { value: "live", label: "Last 10 minutes" },
    { value: "hour", label: "Last hour" },
    { value: "all", label: "Everything kept" },
  ];

  async function refresh() {
    try {
      usage = await api.telemetryUsage();
      usageError = "";
    } catch (e) {
      usageError = describeError(asCallError(e));
    }
  }

  onMount(() => {
    refresh();
    const timer = setInterval(() => {
      if (document.visibilityState === "visible") refresh();
    }, USAGE_MS);
    return () => clearInterval(timer);
  });

  function setCap(mb: number) {
    if (!Number.isInteger(mb) || mb < 0 || mb > MAX_MB) {
      capError = `A whole number of megabytes from 0 to ${MAX_MB.toLocaleString()}.`;
      return;
    }
    capError = "";
    if (settings && mb !== settings.telemetry_cache_mb) {
      onapply({ telemetry_cache_mb: mb });
      setTimeout(refresh, 300);
    }
  }

  function step(direction: 1 | -1) {
    const current = settings?.telemetry_cache_mb ?? 0;
    const next =
      direction > 0 ? STEPS.find((s) => s > current) : [...STEPS].reverse().find((s) => s < current);
    if (next !== undefined) setCap(next);
  }

  function fromMs(): number | null {
    const now = Date.now();
    if (range === "live") return now - (usage?.live_window_s ?? 600) * 1000;
    if (range === "hour") return now - 3600_000;
    return null;
  }

  async function write(kind: "export" | "report") {
    result = null;
    let path: string | null;
    try {
      path = await api.savePath(kind === "report" ? "report" : format, fileDate(Date.now()));
    } catch (e) {
      result = { ok: false, text: `Could not show the save panel: ${String(e)}` };
      return;
    }
    if (!path) return;
    busy = kind;
    try {
      const written =
        kind === "report" ? await api.telemetryDump(fromMs(), path) : await api.telemetryExport(fromMs(), format, path);
      result = {
        ok: true,
        text: kind === "report" ? `Saved a ${bytes(written.bytes)} bug report to` : `Exported ${bytes(written.bytes)} to`,
        written,
      };
    } catch (e) {
      result = { ok: false, text: describeError(asCallError(e)) };
    } finally {
      busy = null;
    }
  }

  async function clear() {
    busy = "clear";
    result = null;
    try {
      result = { ok: true, text: await api.telemetryClear() };
      oncleared();
      await refresh();
    } catch (e) {
      result = { ok: false, text: describeError(asCallError(e)) };
    } finally {
      busy = null;
    }
  }

  const span = $derived(
    usage?.oldest_ms != null && usage.newest_ms != null ? usage.newest_ms - usage.oldest_ms : null,
  );
</script>

<div class="group">
  <div class="row">
    <span>On disk</span>
    <span class="value selectable">
      {#if usage}
        {usage.bytes === 0 ? "Nothing" : `${bytes(usage.bytes)} in ${usage.chunks} ${usage.chunks === 1 ? "chunk" : "chunks"}`}
      {:else}
        {usageError || "…"}
      {/if}
    </span>
  </div>
  {#if usage && usage.oldest_ms != null && usage.newest_ms != null}
    <div class="row">
      <span>Covers</span>
      <span class="value">
        {dateTime(usage.oldest_ms)} – {dateTime(usage.newest_ms)}{span !== null ? ` · ${duration(span)}` : ""}
      </span>
    </div>
  {/if}
  {#if usage}
    <div class="row">
      <span>In memory</span>
      <span class="value">
        The last {duration(usage.live_window_s * 1000)}{usage.live_oldest_ms != null ? `, since ${dateTime(usage.live_oldest_ms)}` : ""}
      </span>
    </div>
    <div class="row">
      <span>Folder</span>
      <span class="value path selectable">{usage.dir}</span>
    </div>
  {/if}
  <div class="row">
    <label for="cache-cap">
      Keep on disk
      <span class="hint" id="cache-cap-hint">
        {settings?.telemetry_cache_mb === 0
          ? "Nothing is written to disk: only the last 10 minutes, in memory."
          : "The oldest telemetry goes first. 0 keeps it in memory only. Applies at once."}
      </span>
    </label>
    <div class="stepper">
      <button
        aria-label="Less"
        disabled={!settings || settings.telemetry_cache_mb <= 0}
        onclick={() => step(-1)}>−</button
      >
      <input
        id="cache-cap"
        type="number"
        min="0"
        max={MAX_MB}
        step="50"
        value={settings?.telemetry_cache_mb ?? ""}
        disabled={!settings}
        aria-describedby="cache-cap-hint"
        aria-invalid={capError !== ""}
        onchange={(e) => setCap(Number(e.currentTarget.value.trim() || "0"))}
      />
      <span class="secondary">MB</span>
      <button
        aria-label="More"
        disabled={!settings || settings.telemetry_cache_mb >= MAX_MB}
        onclick={() => step(1)}>+</button
      >
    </div>
  </div>
  {#if capError}<p class="note error" role="alert">{capError}</p>{/if}
</div>

<div class="group out">
  <div class="row">
    <label for="export-range">Time range</label>
    <select id="export-range" bind:value={range}>
      {#each ranges as r (r.value)}<option value={r.value}>{r.label}</option>{/each}
    </select>
  </div>
  <div class="row">
    <span>
      Export telemetry
      <span class="hint">Every series, a row per sample, for a spreadsheet or a script.</span>
    </span>
    <div class="acts">
      <div class="segmented" role="radiogroup" aria-label="Format">
        {#each ["csv", "json"] as const as f (f)}
          <label class:checked={format === f}>
            <input type="radio" name="export-format" value={f} bind:group={format} />
            {f.toUpperCase()}
          </label>
        {/each}
      </div>
      <button onclick={() => write("export")} disabled={busy !== null}>
        <Download size={14} aria-hidden="true" />{busy === "export" ? "Exporting…" : "Export…"}
      </button>
    </div>
  </div>
  <div class="row">
    <span>
      Bug report
      <span class="hint">openloopd's log, the session reports, the status, the settings and this telemetry, in one .tar.gz.</span>
    </span>
    <button onclick={() => write("report")} disabled={busy !== null}>
      <FileArchive size={14} aria-hidden="true" />{busy === "report" ? "Saving…" : "Save bug report…"}
    </button>
  </div>
  <div class="row">
    <span>
      Delete cached telemetry
      <span class="hint">Everything on disk and in memory. The charts start again from now.</span>
    </span>
    <button class="danger" onclick={() => (confirmClear = true)} disabled={busy !== null}>
      <Trash2 size={14} aria-hidden="true" />{busy === "clear" ? "Deleting…" : "Delete…"}
    </button>
  </div>
  {#if result}
    <p class="note" class:error={!result.ok} role={result.ok ? "status" : "alert"}>
      {result.text}
      {#if result.written}<span class="selectable path">{result.written.path}</span>{/if}
    </p>
  {/if}
</div>

<Confirm
  bind:open={confirmClear}
  title="Delete cached telemetry?"
  message={`Deletes ${usage && usage.bytes > 0 ? bytes(usage.bytes) : "everything"} on disk and the last 10 minutes in memory. It cannot be undone; export first to keep a copy.`}
  confirmLabel="Delete"
  destructive
  onconfirm={clear}
/>

<style>
  .out {
    margin-top: 12px;
  }

  .row > span:first-child,
  .row > label {
    min-width: 0;
  }

  .path {
    font-family: var(--mono);
    font-size: 11px;
    overflow-wrap: anywhere;
  }

  .note .path {
    display: block;
    margin-top: 2px;
  }

  .stepper {
    display: flex;
    align-items: center;
    gap: 6px;
    flex: none;
  }

  .stepper button {
    width: 24px;
    padding: 2px 0;
  }

  .stepper input {
    width: 84px;
    text-align: right;
  }

  /* − and + step between sizes that make sense; the field's own arrows would step by 50. */
  .stepper input::-webkit-inner-spin-button,
  .stepper input::-webkit-outer-spin-button {
    -webkit-appearance: none;
    margin: 0;
  }

  .acts {
    display: flex;
    align-items: center;
    gap: 8px;
    flex: none;
  }

  button {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    flex: none;
    white-space: nowrap;
  }

  button.danger {
    color: var(--red);
  }

  select {
    font: inherit;
    color: var(--text);
    background: var(--control);
    border: 0;
    border-radius: 6px;
    padding: 3px 6px;
  }

  .segmented {
    display: inline-flex;
    padding: 2px;
    border-radius: 7px;
    background: var(--control);
  }

  .segmented label {
    position: relative;
    padding: 1px 9px;
    border-radius: 5px;
    color: var(--secondary);
    font-size: 12px;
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
