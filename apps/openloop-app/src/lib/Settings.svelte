<script lang="ts">
  import { getVersion } from "@tauri-apps/api/app";
  import appIcon from "../../src-tauri/icons/128x128.png";
  import { CRATES, MODEL_CREDIT, NOTICES, PACKAGES, type Component } from "./notices";
  import Section from "./Section.svelte";
  import { appearance } from "./theme.svelte";
  import ThemeSwitch from "./ThemeSwitch.svelte";

  let { daemonVersion }: { daemonVersion: string | null } = $props();

  let version = $state("");
  getVersion()
    .then((v) => (version = v))
    .catch(() => (version = ""));
</script>

<Section id="settings" title="Settings">
  <h2 class="heading">Appearance</h2>
  <div class="group appearance">
    <ThemeSwitch labels />
    <p class="secondary small">
      {appearance.theme === "system" ? "Follows this Mac’s appearance." : `Always ${appearance.theme}, whatever this Mac uses.`}
    </p>
  </div>

  <h2 class="heading">About</h2>
  <div class="group about">
    <img src={appIcon} alt="" width="48" height="48" />
    <div>
      <h3>OpenLoop</h3>
      <p class="secondary selectable">
        {version ? `Version ${version}` : "Version unknown"}{daemonVersion ? ` · openloopd ${daemonVersion}` : ""}
      </p>
      <p class="secondary">Licensed under the MIT licence or the Apache License 2.0, at your option.</p>
    </div>
  </div>

  <h2 class="heading">Credits</h2>
  <div class="group">
    <div class="credit">
      <h3>3D headset</h3>
      <p class="selectable">{MODEL_CREDIT}</p>
      <p class="secondary small">Simplified and recompressed for this app.</p>
    </div>
    <div class="credit">
      <h3>Icons</h3>
      <p class="selectable">
        Lucide (https://lucide.dev), ISC licence; the icons Lucide takes from Feather, MIT licence.
      </p>
    </div>
    <div class="credit">
      <h3>Fonts</h3>
      <p>The system’s own; the app bundles none.</p>
    </div>
  </div>

  <h2 class="heading">Open-source components</h2>
  <p class="secondary lead">
    Each is used under the licence shown. The full texts are in THIRD_PARTY_NOTICES.md, below and in
    OpenLoop’s source.
  </p>
  <div class="group">
    {@render list("In the window (npm)", PACKAGES, true)}
    {@render list("In the app (Rust crates)", CRATES, false)}
    <details>
      <summary>THIRD_PARTY_NOTICES.md</summary>
      <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
      <pre class="selectable" tabindex="0">{NOTICES}</pre>
    </details>
  </div>
</Section>

{#snippet list(title: string, components: Component[], open: boolean)}
  <details {open}>
    <summary>{title} <span class="secondary">· {components.length}</span></summary>
    <ul>
      {#each components as c (`${c.name}@${c.version}`)}
        <li>
          <span class="name selectable">{c.name} <span class="secondary">{c.version}</span></span>
          <span class="url secondary selectable">{c.url}</span>
          <span class="badge">{c.licence}</span>
        </li>
      {/each}
    </ul>
  </details>
{/snippet}

<style>
  .heading {
    margin: 22px 2px 8px;
    font-size: 13px;
    font-weight: 600;
    color: var(--secondary);
  }

  .heading:first-of-type {
    margin-top: 0;
  }

  .appearance {
    padding: 10px 12px;
  }

  .appearance p {
    margin-top: 6px;
    border-top: 0;
  }

  .lead {
    margin: -2px 2px 8px;
  }

  h3 {
    font-size: 13px;
    font-weight: 600;
  }

  .about {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 14px;
  }

  .about > * + * {
    border-top: 0;
  }

  .about img {
    border-radius: 11px;
  }

  .credit {
    padding: 10px 12px;
  }

  .credit p {
    margin-top: 2px;
    overflow-wrap: anywhere;
  }

  summary {
    padding: 9px 12px;
    font-weight: 500;
  }

  details[open] summary {
    border-bottom: 1px solid var(--separator);
  }

  ul {
    margin: 0;
    padding: 4px 0;
    list-style: none;
  }

  li {
    display: grid;
    grid-template-columns: minmax(150px, 1fr) minmax(0, 1.6fr) auto;
    align-items: center;
    gap: 10px;
    padding: 3px 12px;
    font-size: 12px;
  }

  .url {
    font-size: 11px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  pre {
    margin: 0;
    padding: 10px 12px;
    max-height: 420px;
    overflow: auto;
    font-size: 11px;
    line-height: 1.5;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
</style>
