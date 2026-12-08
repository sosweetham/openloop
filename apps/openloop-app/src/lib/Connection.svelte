<script lang="ts">
  import Section from "./Section.svelte";
  import Toggle from "./Toggle.svelte";
  import type { Settings } from "./types";

  const DEFAULT_PORT = 47800;
  const DEFAULT_WIFI_PORT = 47801;

  let {
    settings,
    onapply,
  }: { settings: Settings; onapply: (change: Partial<Settings>) => void } = $props();

  type PortKey = "usb_port" | "wifi_port";

  let portErrors = $state<Record<PortKey, boolean>>({ usb_port: false, wifi_port: false });

  function setPort(input: HTMLInputElement, key: PortKey, fallback: number) {
    const text = input.value.trim();
    const port = text === "" ? fallback : Number(text);
    portErrors[key] = !Number.isInteger(port) || port < 0 || port > 65535;
    if (!portErrors[key] && port !== settings[key]) onapply({ [key]: port });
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
    <Toggle
      label="Wi-Fi"
      hint="Serve paired headsets on the local network, encrypted. A headset is paired as it links up over USB, or with openloopd wifi pair."
      checked={settings.wifi}
      onchange={(wifi) => onapply({ wifi })}
    />
    {#if !settings.adb && !settings.usb_network && !settings.wifi}
      <p class="note warning" role="note">With all three off, no headset can reach this Mac.</p>
    {:else if settings.usb_port !== DEFAULT_PORT}
      <p class="note warning" role="note">
        On any port but {DEFAULT_PORT}, openloopd is a test instance: it leaves adb and Wi-Fi off,
        and USB networking too unless an interface is named below.
      </p>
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
          aria-invalid={portErrors.usb_port}
          onchange={(e) => setPort(e.currentTarget, "usb_port", DEFAULT_PORT)}
        />
      </div>
      <div class="row">
        <label for="wifi-port">
          Wi-Fi port
          <span class="hint" id="wifi-port-hint">UDP, {DEFAULT_WIFI_PORT} unless it is taken; a firewall must let it in.</span>
        </label>
        <input
          id="wifi-port"
          type="number"
          min="0"
          max="65535"
          value={settings.wifi_port}
          aria-describedby="wifi-port-hint"
          aria-invalid={portErrors.wifi_port}
          onchange={(e) => setPort(e.currentTarget, "wifi_port", DEFAULT_WIFI_PORT)}
        />
      </div>
      {#if portErrors.usb_port || portErrors.wifi_port}
        <p class="note error" role="alert">A port is a whole number from 0 to 65535.</p>
      {/if}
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
        a USB link has no authentication, so anyone on that network could connect. Wi-Fi has its
        own switch above, which serves only paired headsets.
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
