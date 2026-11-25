<script lang="ts">
  import { clockTime, duration, hz, routeName, size } from "./format";
  import HeadsetModel from "./HeadsetModel.svelte";
  import { modelState } from "./model";
  import Section from "./Section.svelte";
  import type { Headset, Link, Status } from "./types";

  let { status, now }: { status: Status; now: number } = $props();

  // A link whose headset is missing from the list still gets a card.
  const cards: Headset[] = $derived.by(() => {
    if (!status.link || status.headsets.some((h) => h.linked)) return status.headsets;
    const orphan: Headset = {
      serial: null,
      adb_state: null,
      model: status.link.profile?.name ?? null,
      tunnelled: false,
      usb_network_interface: null,
      linked: true,
    };
    return [orphan, ...status.headsets];
  });

  function adb(state: string | null): { text: string; tone: string; help?: string } {
    switch (state) {
      case null:
        return { text: "Not seen", tone: "" };
      case "device":
        return { text: "Authorized", tone: "green" };
      case "unauthorized":
        return {
          text: "Unauthorized",
          tone: "orange",
          help: "Put the headset on and accept the “Allow USB debugging” prompt. Tick “Always allow from this computer” so it does not ask again.",
        };
      case "offline":
        return {
          text: "Offline",
          tone: "orange",
          help: "adb lost the headset. Unplug the cable and plug it back in.",
        };
      default:
        return { text: state, tone: "orange" };
    }
  }

  function yesNo(value: boolean, yes: string, no: string) {
    return { text: value ? yes : no, tone: value ? "green" : "orange" };
  }
</script>

<Section id="headsets" title="Headsets">
  {#if cards.length === 0}
    <div class="group empty">
      <h3>No headset</h3>
      <ul class="secondary">
        <li>Plug the Quest into this Mac with a USB-C cable that carries data.</li>
        <li>For adb, turn on developer mode and accept the USB debugging prompt in the headset.</li>
        <li>For USB networking, open OpenLoop in the headset and allow USB networking when it asks.</li>
      </ul>
      {#if status.saved.adb && !status.adb_available}
        <p class="note warning">
          adb's server does not answer. Install Android platform-tools, or turn adb off under
          Connection.
        </p>
      {/if}
    </div>
  {/if}
  {#each cards as headset, i (headset.serial ?? `headset-${i}`)}
    {@const state = adb(headset.adb_state)}
    {@const link = headset.linked ? status.link : null}
    <article class="group card" aria-label={headset.model ?? "Headset"}>
      <div class="top">
        <div class="figure">
          <HeadsetModel
            model={modelState(link)}
            label={`${headset.model ?? "Headset"}, ${link ? `linked over ${routeName(link.route)}` : "not linked"}`}
          />
        </div>
        <div class="title">
          <h3>{headset.model ?? "Unknown headset"}</h3>
          {#if link}
            <span class="badge {link.route === 'adb' ? 'accent' : 'usb'}">Linked over {routeName(link.route)}</span>
          {:else}
            <span class="badge">Not linked</span>
          {/if}
        </div>
      </div>
      {#if headset.serial}
        <div class="row">
          <span>Serial</span><span class="value selectable">{headset.serial}</span>
        </div>
      {/if}
      <div class="row">
        <span>adb</span><span class="badge {state.tone}">{state.text}</span>
      </div>
      {#if state.help}
        <p class="note warning" role="note">{state.help}</p>
      {/if}
      <div class="row">
        <span>adb tunnel</span>
        <span class="value">{headset.tunnelled ? "adb reverse in place" : "None"}</span>
      </div>
      <div class="row">
        <span>USB network</span>
        <span class="value selectable">{headset.usb_network_interface ?? "Not up"}</span>
      </div>
      {#if link}
        {@render linkRows(link)}
      {/if}
    </article>
  {/each}
</Section>

{#snippet linkRows(link: Link)}
  {@const tracking = yesNo(link.tracking, "Tracking", "No tracking")}
  {@const synced = yesNo(link.synced, "Clocks synced", "Syncing clocks")}
  <div class="row">
    <span>Linked</span>
    <span class="value">{duration(now - link.since_ms)}, since {clockTime(link.since_ms)}</span>
  </div>
  <div class="row">
    <span>Link</span>
    <span class="badges">
      {#if !link.greeted}
        <span class="badge orange">Waiting for hello</span>
      {/if}
      <span class="badge {tracking.tone}">{tracking.text}</span>
      <span class="badge {synced.tone}">{synced.text}</span>
    </span>
  </div>
  {#if link.profile}
    {@const p = link.profile}
    <div class="row">
      <span>Display</span>
      <span class="value">{size(p.eye_size)} per eye</span>
    </div>
    <div class="row">
      <span>Refresh rate</span>
      <span class="value">
        {hz(p.refresh_rate)}
        {#if p.refresh_rates.length > 1}
          <span class="small">(offers {p.refresh_rates.map(hz).join(", ")})</span>
        {/if}
      </span>
    </div>
    <div class="row">
      <span>HEVC</span><span class="value">{p.supports_hevc ? "Supported" : "Not supported"}</span>
    </div>
    <div class="row">
      <span>Audio</span>
      <span class="value">
        {p.audio_sample_rate / 1000} kHz, {p.audio_channels === 1
          ? "mono"
          : p.audio_channels === 2
            ? "stereo"
            : `${p.audio_channels} channels`}
      </span>
    </div>
  {/if}
  <div class="row">
    <span>Video</span>
    <span class="value">{link.video_size ? `${size(link.video_size)} per eye` : "Not streaming"}</span>
  </div>
{/snippet}

<style>
  .card + .card {
    margin-top: 14px;
  }

  .top {
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 4px 12px 4px 4px;
  }

  .figure {
    flex: none;
    width: 240px;
  }

  .title {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 6px;
  }

  .title h3 {
    font-size: 15px;
    font-weight: 600;
  }

  .badges {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: 4px;
  }

  .empty {
    padding: 12px;
  }

  .empty > * {
    border-top: 0;
  }

  .empty h3 {
    font-size: 13px;
    font-weight: 600;
  }

  .empty ul {
    margin: 6px 0 0;
    padding-left: 18px;
  }

  .empty li + li {
    margin-top: 3px;
  }

  .empty .note {
    padding: 8px 0 0;
  }
</style>
