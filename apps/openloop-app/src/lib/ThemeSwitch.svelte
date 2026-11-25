<script lang="ts">
  // System, Light or Dark, as a row of icons: on the Settings page with their names, and in the
  // sidebar's foot on its own.
  import Monitor from "@lucide/svelte/icons/monitor";
  import Moon from "@lucide/svelte/icons/moon";
  import Sun from "@lucide/svelte/icons/sun";
  import type { Component } from "svelte";
  import { appearance, type Theme } from "./theme.svelte";

  let { labels = false }: { labels?: boolean } = $props();
  const name = $props.id();

  const themes: { value: Theme; label: string; icon: Component }[] = [
    { value: "system", label: "System", icon: Monitor },
    { value: "light", label: "Light", icon: Sun },
    { value: "dark", label: "Dark", icon: Moon },
  ];
</script>

<div class="switch" class:labels role="radiogroup" aria-label="Appearance">
  {#each themes as option (option.value)}
    <label class:checked={appearance.theme === option.value} title={option.label}>
      <input
        type="radio"
        {name}
        value={option.value}
        aria-label={option.label}
        checked={appearance.theme === option.value}
        onchange={() => (appearance.theme = option.value)}
      />
      <option.icon size={labels ? 15 : 14} strokeWidth={1.75} aria-hidden="true" />
      {#if labels}<span aria-hidden="true">{option.label}</span>{/if}
    </label>
  {/each}
</div>

<style>
  .switch {
    display: inline-flex;
    padding: 2px;
    border-radius: 7px;
    background: var(--control);
  }

  label {
    position: relative;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    min-width: 26px;
    height: 22px;
    padding: 0 5px;
    border-radius: 5px;
    color: var(--secondary);
  }

  .labels label {
    min-width: 92px;
    height: 26px;
    padding: 0 10px;
  }

  label:hover {
    color: var(--text);
  }

  label.checked {
    background: var(--control-active);
    box-shadow: 0 1px 2px rgb(0 0 0 / 0.15);
    color: var(--text);
    font-weight: 500;
  }

  input {
    position: absolute;
    inset: 0;
    margin: 0;
    opacity: 0;
  }

  label:has(input:focus-visible) {
    outline: 3px solid color-mix(in srgb, var(--accent) 55%, transparent);
  }
</style>
