<script lang="ts">
  import { api, asCallError, describeError } from "./api";
  import Section from "./Section.svelte";
  import Toggle from "./Toggle.svelte";
  import type { Audio, AudioSource, Settings } from "./types";

  let {
    settings,
    audio,
    onapply,
    onchanged,
  }: {
    settings: Settings;
    audio: Audio;
    onapply: (change: Partial<Settings>) => void;
    onchanged: () => void;
  } = $props();

  const sources: { value: AudioSource; label: string; help: string }[] = [
    {
      value: "tap",
      label: "App in front",
      help: "The sound of the OpenXR app in front plays in the headset, captured with a Core Audio tap.",
    },
    { value: "synthetic", label: "Test tone", help: "A 440 Hz tone plays in the headset for every app." },
    { value: "off", label: "Off", help: "Sound stays on this Mac." },
  ];
  const selected = $derived(sources.find((s) => s.value === settings.audio) ?? sources[0]);

  type Outcome = { ok: boolean; text: string };
  let busy = $state<"permission" | "check" | null>(null);
  let outcome = $state<Outcome | null>(null);

  async function run(which: "permission" | "check") {
    busy = which;
    outcome = null;
    try {
      const text = await (which === "permission" ? api.audioPermission() : api.audioCheck());
      outcome = { ok: true, text };
    } catch (e) {
      const error = asCallError(e);
      outcome = {
        ok: false,
        text:
          error.kind === "timed_out" && which === "permission"
            ? "Answer the System Audio Recording prompt on this Mac; the state here follows."
            : describeError(error),
      };
    } finally {
      busy = null;
      onchanged();
    }
  }

  const permission = $derived.by(() => {
    switch (audio.permission.state) {
      case "granted":
        return { text: "Allowed", tone: "green", detail: "" };
      case "blocked":
        return { text: "Blocked", tone: "red", detail: audio.permission.reason };
      case "unknown":
        return { text: "Not asked yet", tone: "orange", detail: "" };
    }
  });
</script>

<Section id="audio" title="Audio" subtitle="What the headset plays">
  <div class="group">
    <div class="source">
      <div class="segmented" role="radiogroup" aria-label="Sound in the headset">
        {#each sources as source (source.value)}
          <label class:checked={settings.audio === source.value}>
            <input
              type="radio"
              name="audio-source"
              value={source.value}
              checked={settings.audio === source.value}
              onchange={() => onapply({ audio: source.value })}
            />
            {source.label}
          </label>
        {/each}
      </div>
      <p class="secondary small" aria-live="polite">{selected.help}</p>
    </div>
    <Toggle
      label="Also play on this Mac"
      hint={settings.audio === "tap"
        ? "Otherwise the app is silent on the Mac while the headset plays it."
        : "Only with “App in front”."}
      checked={settings.play_on_mac}
      disabled={settings.audio !== "tap"}
      onchange={(play_on_mac) => onapply({ play_on_mac })}
    />
    <div class="row">
      <span>
        System Audio Recording
        {#if permission.detail}<span class="hint selectable">{permission.detail}</span>{/if}
      </span>
      <span class="badge {permission.tone}">{permission.text}</span>
    </div>
    <div class="row buttons">
      <button
        class:primary={audio.permission.state === "unknown"}
        disabled={busy !== null || audio.permission.state === "granted"}
        onclick={() => run("permission")}
      >
        {busy === "permission" ? "Asking…" : "Ask for permission"}
      </button>
      <button disabled={busy !== null} onclick={() => run("check")}>
        {busy === "check" ? "Checking…" : "Run audio check"}
      </button>
    </div>
    {#if outcome}
      <p class="note" class:error={!outcome.ok} role="status">{outcome.text}</p>
    {/if}
    {#if audio.notes.length > 0}
      <div class="notes">
        <h3 class="secondary small">Recent</h3>
        <ul class="selectable">
          {#each audio.notes.slice(-5) as note, i (i)}
            <li>{note}</li>
          {/each}
        </ul>
      </div>
    {/if}
  </div>
</Section>

<style>
  .source {
    padding: 10px 12px;
  }

  .segmented {
    display: flex;
    padding: 2px;
    border-radius: 7px;
    background: var(--control);
    margin-bottom: 6px;
  }

  .segmented label {
    flex: 1;
    text-align: center;
    padding: 3px 6px;
    border-radius: 5px;
    position: relative;
  }

  .segmented label.checked {
    background: var(--control-active);
    box-shadow: 0 1px 2px rgb(0 0 0 / 0.15);
    font-weight: 500;
  }

  .segmented input {
    position: absolute;
    opacity: 0;
    inset: 0;
    margin: 0;
  }

  .segmented label:has(input:focus-visible) {
    outline: 3px solid color-mix(in srgb, var(--accent) 55%, transparent);
  }

  .buttons {
    justify-content: flex-end;
  }

  .notes {
    padding: 8px 12px;
  }

  .notes h3 {
    font-weight: 500;
    margin-bottom: 2px;
  }

  .notes ul {
    margin: 0;
    padding: 0;
    list-style: none;
    font-family: var(--mono);
    font-size: 11px;
  }
</style>
