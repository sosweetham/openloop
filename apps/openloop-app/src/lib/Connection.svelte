<script lang="ts">
  import Section from "./Section.svelte";
  import Toggle from "./Toggle.svelte";
  import type { Settings } from "./types";

  const DEFAULT_PORT = 47800;

  let {
    settings,
    onapply,
  }: { settings: Settings; onapply: (change: Partial<Settings>) => void } = $props();

  let portError = $state("");

  function setPort(input: HTMLInputElement) {
    const text = input.value.trim();
    const port = text === "" ? DEFAULT_PORT : Number(text);
    if (!Number.isInteger(port) || port < 0 || port > 65535) {
      portError = "A port is a whole number from 0 to 65535.";
      return;
    }
    portError = "";
    if (port !== settings.usb_port) onapply({ usb_port: port });
  }

  function setInterface(input: HTMLInputElement) {
    const name = input.value.trim();
    const next = name === "" ? null : name;
    if (next !== settings.ncm_interface) onapply({ ncm_interface: next });
  }
</script>

<Section id="connection" title="Connection" subtitle="How headsets reach this Mac">
  <div class="group">
    <Toggle
      label="adb"
      hint="Keep adb reverse up on every headset, for developer-mode headsets."
      checked={settings.adb}
      onchange={(adb) => onapply({ adb })}
    />
    <Toggle
      label="USB networking"
      hint="Listen on the headset's own USB network once it is allowed in the headset."
      checked={settings.usb_network}
      onchange={(usb_network) => onapply({ usb_network })}
    />
    {#if !settings.adb && !settings.usb_network}
      <p class="note warning" role="note">With both off, no headset can reach this Mac.</p>
    {/if}
    <details>
      <summary>Advanced</summary>
      <div class="row">
        <label for="usb-port">
          Port
          <span class="hint" id="usb-port-hint">The headset's port, {DEFAULT_PORT} unless you test.</span>
        </label>
        <input
          id="usb-port"
          type="number"
          min="0"
          max="65535"
          value={settings.usb_port}
          aria-describedby="usb-port-hint"
          aria-invalid={portError !== ""}
          onchange={(e) => setPort(e.currentTarget)}
        />
      </div>
      {#if portError}<p class="note error" role="alert">{portError}</p>{/if}
      <div class="row stacked">
        <label for="ncm-interface">USB network interface</label>
        <input
          id="ncm-interface"
          type="text"
          placeholder="Automatic"
          spellcheck="false"
          autocapitalize="off"
          autocomplete="off"
          value={settings.ncm_interface ?? ""}
          aria-describedby="ncm-warning"
          onchange={(e) => setInterface(e.currentTarget)}
        />
      </div>
      <p class="note warning" id="ncm-warning">
        Only ever the headset's own USB network. Never Wi-Fi, Ethernet or any other shared network:
        the headset protocol has no authentication, so anyone on that network could connect.
      </p>
    </details>
  </div>
</Section>

<style>
  details {
    border-top: 1px solid var(--separator);
  }

  summary {
    padding: 8px 12px;
    color: var(--secondary);
  }

  details[open] summary {
    border-bottom: 1px solid var(--separator);
  }

  details .note,
  details .row + .row {
    border-top: 1px solid var(--separator);
  }

  input[type="number"] {
    width: 86px;
    text-align: right;
  }

  .stacked input {
    width: 150px;
  }
</style>
