<script lang="ts" module>
  export type Tone = "green" | "orange" | "red" | "accent" | "usb" | "neutral";

  /** What a page's row says beside its name: a state as a dot, or how many of something. */
  export type Indicator = { kind: "dot"; tone: Tone; label: string } | { kind: "count"; value: number; label: string };
</script>

<script lang="ts">
  import PanelLeftClose from "@lucide/svelte/icons/panel-left-close";
  import PanelLeftOpen from "@lucide/svelte/icons/panel-left-open";
  import RotateCw from "@lucide/svelte/icons/rotate-cw";
  import appIcon from "../../src-tauri/icons/128x128.png";
  import { PAGES, SETTINGS, type Page } from "./nav";

  let {
    page,
    indicators,
    daemon,
    collapsed,
    overlay,
    restartPending,
    onnavigate,
    ontoggle,
    onrestart,
  }: {
    page: Page;
    indicators: Partial<Record<Page, Indicator>>;
    daemon: { tone: Tone; text: string };
    /** An icon rail rather than the open column. */
    collapsed: boolean;
    /** Opened over the page in a narrow window, rather than beside it. */
    overlay: boolean;
    restartPending: boolean;
    onnavigate: (page: Page) => void;
    ontoggle: () => void;
    onrestart: () => void;
  } = $props();

  let list = $state<HTMLUListElement>();


  // The rows are one stop for Tab; the arrows move between them, as in a list the system draws.
  function onkeydown(event: KeyboardEvent) {
    const buttons = [...(list?.querySelectorAll<HTMLButtonElement>("button") ?? [])];
    const at = buttons.indexOf(document.activeElement as HTMLButtonElement);
    const to =
      event.key === "ArrowDown"
        ? (at + 1) % buttons.length
        : event.key === "ArrowUp"
          ? (at - 1 + buttons.length) % buttons.length
          : event.key === "Home"
            ? 0
            : event.key === "End"
              ? buttons.length - 1
              : null;
    if (to === null || at === -1) return;
    event.preventDefault();
    buttons[to].focus();
  }

  function describe(indicator: Indicator | undefined): string {
    return indicator ? `, ${indicator.label}` : "";
  }
</script>

<aside class:collapsed class:overlay aria-label="OpenLoop">
  <div class="head">
    <img class="mark" src={appIcon} alt="" width="26" height="26" />
    {#if !collapsed}
      <span class="name">OpenLoop</span>
    {/if}
    <button
      class="toggle"
      aria-expanded={!collapsed}
      aria-label={collapsed ? "Show page names" : "Hide page names"}
      title={`${collapsed ? "Show page names" : "Hide page names"} (⌃⌘S)`}
      onclick={ontoggle}
    >
      {#if collapsed}<PanelLeftOpen size={17} />{:else}<PanelLeftClose size={17} />{/if}
    </button>
  </div>

  <nav aria-label="Pages">
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <ul bind:this={list} {onkeydown}>
      {#each PAGES as item, i (item.id)}
        {@const indicator = indicators[item.id]}
        {@const active = item.id === page}
        <li>
          <button
            class="item"
            class:active
            aria-current={active ? "page" : undefined}
            aria-label={collapsed ? `${item.label}${describe(indicator)}` : undefined}
            title={collapsed ? `${item.label} (⌘${i + 1})` : `⌘${i + 1}`}
            tabindex={active ? 0 : -1}
            onclick={() => onnavigate(item.id)}
          >
            <span class="icon">
              <item.icon size={17} strokeWidth={1.75} />
              {#if collapsed && indicator}
                <span
                  class="corner {indicator.kind === 'dot' ? indicator.tone : 'count'}"
                  aria-hidden="true"
                >
                  {#if indicator.kind === "count"}{indicator.value > 9 ? "9+" : indicator.value}{/if}
                </span>
              {/if}
            </span>
            {#if !collapsed}
              <span class="label">{item.label}</span>
              {#if indicator?.kind === "dot"}
                <span class="dot {indicator.tone}" title={indicator.label}></span>
                <span class="visually-hidden">{indicator.label}</span>
              {:else if indicator?.kind === "count"}
                <span class="count" title={indicator.label}>{indicator.value}</span>
                <span class="visually-hidden">{indicator.label}</span>
              {/if}
            {/if}
          </button>
        </li>
      {/each}
    </ul>
  </nav>

  <div class="foot">
    <button
      class="item"
      class:active={page === SETTINGS.id}
      aria-current={page === SETTINGS.id ? "page" : undefined}
      aria-label={collapsed ? SETTINGS.label : undefined}
      title={collapsed ? `${SETTINGS.label} (⌘,)` : "⌘,"}
      onclick={() => onnavigate(SETTINGS.id)}
    >
      <span class="icon"><SETTINGS.icon size={17} strokeWidth={1.75} /></span>
      {#if !collapsed}
        <span class="label">{SETTINGS.label}</span>
      {/if}
    </button>
    {#if restartPending}
      <button
        class="restart"
        aria-label={collapsed ? "Restart openloopd to apply saved settings" : undefined}
        title="Restart openloopd to apply saved settings"
        onclick={onrestart}
      >
        <RotateCw size={15} />
        {#if !collapsed}<span>Restart to apply</span>{/if}
      </button>
    {/if}
    <div class="status">
      <div class="daemon" title={daemon.text}>
        <span class="dot {daemon.tone}" aria-hidden="true"></span>
        {#if collapsed}
          <span class="visually-hidden">{daemon.text}</span>
        {:else}
          <span class="daemon-text">{daemon.text}</span>
        {/if}
      </div>
    </div>
  </div>
</aside>

<style>
  aside {
    display: flex;
    flex-direction: column;
    gap: 10px;
    width: 212px;
    height: 100%;
    padding: 12px 10px;
    background: var(--sidebar);
    border-right: 1px solid var(--separator);
    overflow: hidden auto;
  }

  aside.collapsed {
    width: 56px;
    padding: 12px 8px;
    align-items: center;
  }

  aside.overlay {
    position: absolute;
    inset: 0 auto 0 0;
    z-index: 20;
    box-shadow: 0 12px 40px oklch(0 0 0 / 0.22);
  }

  .head {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 32px;
    padding: 0 2px 0 4px;
  }

  .collapsed .head {
    flex-direction: column;
    padding: 0;
  }

  .mark {
    flex: none;
    border-radius: 6px;
  }

  .name {
    flex: 1;
    font-size: 14px;
    font-weight: 600;
    letter-spacing: -0.01em;
  }

  button {
    background: none;
    border-radius: 7px;
  }

  button:hover:not(:disabled) {
    filter: none;
    background: var(--control);
  }

  .toggle {
    display: grid;
    place-items: center;
    width: 30px;
    height: 30px;
    padding: 0;
    color: var(--secondary);
  }

  .toggle:hover {
    color: var(--text);
  }

  nav ul {
    margin: 0;
    padding: 0;
    list-style: none;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }

  .item {
    display: flex;
    align-items: center;
    gap: 9px;
    width: 100%;
    min-height: 32px;
    padding: 0 9px;
    color: color-mix(in oklab, var(--text) 78%, transparent);
    text-align: left;
  }

  .collapsed .item {
    width: 38px;
    justify-content: center;
    padding: 0;
  }

  .item:hover {
    color: var(--text);
  }

  .item.active,
  .item.active:hover {
    background: var(--nav-active);
    color: var(--accent);
    font-weight: 500;
  }

  .icon {
    position: relative;
    display: grid;
    place-items: center;
  }

  .label {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .dot {
    flex: none;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--secondary);
  }

  .count {
    min-width: 18px;
    padding: 0 5px;
    border-radius: 999px;
    background: var(--control);
    color: var(--secondary);
    font-size: 11px;
    font-weight: 500;
    font-variant-numeric: tabular-nums;
    text-align: center;
  }

  .active .count {
    background: var(--tint-accent);
    color: var(--accent);
  }

  .corner {
    position: absolute;
    top: -3px;
    right: -5px;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    box-shadow: 0 0 0 2px var(--sidebar);
  }

  .corner.count {
    top: -6px;
    right: -9px;
    width: auto;
    min-width: 14px;
    height: 14px;
    padding: 0 3px;
    font-size: 9px;
    line-height: 14px;
    background: var(--accent);
    color: var(--on-accent);
  }

  .green {
    background: var(--green);
  }

  .orange {
    background: var(--orange);
  }

  .red {
    background: var(--red);
  }

  .accent {
    background: var(--link-adb);
  }

  .usb {
    background: var(--link-usb);
  }

  .neutral {
    background: color-mix(in oklab, var(--secondary) 60%, transparent);
  }

  .foot {
    margin-top: auto;
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 8px 0 0;
    border-top: 1px solid var(--separator);
    width: 100%;
  }

  .collapsed .foot {
    align-items: center;
    padding: 8px 0 0;
  }

  .restart {
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 5px 8px;
    background: var(--tint-orange);
    color: var(--orange);
    font-weight: 500;
  }

  .restart:hover:not(:disabled) {
    background: var(--tint-orange);
    filter: brightness(0.97);
  }

  .collapsed .restart {
    padding: 7px;
  }

  .status {
    display: flex;
    flex-wrap: wrap-reverse;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    min-width: 0;
  }

  .daemon {
    flex: 1 0 auto;
    max-width: 100%;
    display: flex;
    align-items: center;
    gap: 7px;
    min-height: 20px;
    padding: 0 9px;
    color: var(--secondary);
    font-size: 12px;
  }

  .daemon-text {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
