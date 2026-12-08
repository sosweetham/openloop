<script lang="ts">
  import { listen } from "@tauri-apps/api/event";
  import { onMount, tick } from "svelte";
  import { MediaQuery } from "svelte/reactivity";
  import { api, asCallError, describeError } from "./lib/api";
  import Audio from "./lib/Audio.svelte";
  import Confirm from "./lib/Confirm.svelte";
  import Connection from "./lib/Connection.svelte";
  import Daemon from "./lib/Daemon.svelte";
  import { routeName, sameSettings } from "./lib/format";
  import Headsets from "./lib/Headsets.svelte";
  import Library from "./lib/Library.svelte";
  import { runningCount } from "./lib/library";
  import Log from "./lib/Log.svelte";
  import { ALL_PAGES, PAGES, type Page, saveCollapsed, savedCollapsed, savedPage, savePage } from "./lib/nav";
  import Overview from "./lib/Overview.svelte";
  import RestartBanner from "./lib/RestartBanner.svelte";
  import Section from "./lib/Section.svelte";
  import SettingsPage from "./lib/Settings.svelte";
  import Telemetry from "./lib/Telemetry.svelte";
  import Sidebar, { type Indicator, type Tone } from "./lib/Sidebar.svelte";
  import type { CallError, Settings, Status } from "./lib/types";

  const POLL_MS = 1000;
  // How long a restart may keep the socket closed before "not running" is believed.
  const RESTART_GRACE_MS = 15_000;

  let status = $state<Status | null>(null);
  let error = $state<CallError | null>(null);
  let now = $state(Date.now());
  let confirmRestart = $state(false);
  let restartingSince = $state<number | null>(null);
  let restartStartedMs: number | null = null;

  // What the window shows while an apply is in flight, so a poll cannot flip a control back.
  let pending = $state<Settings | null>(null);
  let restartNeeded = $state(false);
  let applyError = $state("");

  const settings = $derived(pending ?? status?.saved ?? null);
  const restartPending = $derived(
    status !== null && (restartNeeded || !sameSettings(status.saved, status.running)),
  );
  const restarting = $derived(restartingSince !== null && status === null);

  let page = $state<Page>(savedPage());
  let content = $state<HTMLElement>();
  // Below this width the sidebar stands as an icon rail, and opens over the page when asked.
  const narrow = new MediaQuery("(max-width: 759px)");
  let pinnedCollapsed = $state(savedCollapsed());
  let narrowOpen = $state(false);
  const collapsed = $derived(narrow.current ? !narrowOpen : pinnedCollapsed);
  const overlay = $derived(narrow.current && narrowOpen);

  async function navigate(to: Page) {
    page = to;
    savePage(to);
    narrowOpen = false;
    if (content) content.scrollTop = 0;
    await tick();
    document.getElementById(`${to}-title`)?.focus({ preventScroll: true });
  }

  function toggleSidebar() {
    if (narrow.current) {
      narrowOpen = !narrowOpen;
    } else {
      pinnedCollapsed = !pinnedCollapsed;
      saveCollapsed(pinnedCollapsed);
    }
  }

  function onkeydown(event: KeyboardEvent) {
    if (event.key === "Escape" && overlay) {
      narrowOpen = false;
      return;
    }
    // ⌃⌘S shows and hides the sidebar, as in the system's own apps.
    if (event.metaKey && event.ctrlKey && !event.altKey && event.key.toLowerCase() === "s") {
      event.preventDefault();
      toggleSidebar();
      return;
    }
    if (!event.metaKey || event.altKey || event.ctrlKey || event.shiftKey) return;
    const target = event.key === "," ? ALL_PAGES.at(-1) : PAGES[Number(event.key) - 1];
    if (target && !document.querySelector("dialog[open]")) {
      event.preventDefault();
      navigate(target.id);
    }
  }

  const daemon = $derived.by((): { tone: Tone; text: string } => {
    if (restarting) return { tone: "orange", text: "openloopd is restarting" };
    if (status) return { tone: "green", text: `openloopd ${status.version}` };
    if (error?.kind === "not_running") return { tone: "red", text: "openloopd is not running" };
    if (error) return { tone: "orange", text: "openloopd does not answer" };
    return { tone: "neutral", text: "Looking for openloopd…" };
  });

  const indicators = $derived.by(() => {
    const found: Partial<Record<Page, Indicator>> = {
      overview: { kind: "dot", tone: daemon.tone, label: daemon.text },
    };
    if (!status) return found;
    const link = status.link;
    if (link) {
      found.headsets = {
        kind: "dot",
        tone: link.route === "adb" ? "accent" : "usb",
        label: `Linked over ${routeName(link.route)}`,
      };
    } else if (status.headsets.some((h) => h.adb_state === "unauthorized" || h.adb_state === "offline")) {
      found.headsets = { kind: "dot", tone: "orange", label: "A headset needs attention" };
    } else if (status.headsets.length > 0) {
      found.headsets = { kind: "dot", tone: "neutral", label: "Not linked" };
    }
    const running = runningCount(status.sessions, status.apps);
    if (running > 0) found.library = { kind: "count", value: running, label: `${running} running` };
    const { saved, running: live } = status;
    const pendingTone = { kind: "dot", tone: "orange", label: "Restart to apply" } as const;
    if (
      saved.adb !== live.adb ||
      saved.usb_network !== live.usb_network ||
      saved.usb_port !== live.usb_port ||
      (saved.ncm_interface ?? null) !== (live.ncm_interface ?? null) ||
      saved.wifi !== live.wifi ||
      saved.wifi_port !== live.wifi_port
    )
      found.connection = pendingTone;
    if (saved.audio !== live.audio || saved.play_on_mac !== live.play_on_mac) found.audio = pendingTone;
    return found;
  });

  const pageLabel = $derived(ALL_PAGES.find((p) => p.id === page)?.label ?? "");

  let polling = false;
  async function poll() {
    if (polling) return;
    polling = true;
    try {
      const next = await api.status();
      if (restartingSince !== null && next.started_ms !== restartStartedMs) {
        restartingSince = null;
        restartNeeded = false;
      }
      status = next;
      error = null;
    } catch (e) {
      status = null;
      error = asCallError(e);
    } finally {
      polling = false;
      now = Date.now();
      if (restartingSince !== null && now - restartingSince > RESTART_GRACE_MS) {
        restartingSince = null;
      }
    }
  }

  async function apply(change: Partial<Settings>) {
    if (!settings) return;
    const next = { ...settings, ...change };
    pending = next;
    applyError = "";
    try {
      restartNeeded = (await api.apply(next)) || restartNeeded;
      await poll();
    } catch (e) {
      applyError = `Not saved: ${describeError(asCallError(e))}`;
    } finally {
      pending = null;
    }
  }

  async function restart() {
    restartingSince = Date.now();
    restartStartedMs = status?.started_ms ?? null;
    try {
      await api.restart();
    } catch (e) {
      restartingSince = null;
      applyError = `Could not restart: ${describeError(asCallError(e))}`;
    }
  }

  onMount(() => {
    poll();
    const timer = setInterval(poll, POLL_MS);
    const unlisten = listen("ask-restart", () => (confirmRestart = true));
    return () => {
      clearInterval(timer);
      unlisten.then((stop) => stop());
    };
  });
</script>

<svelte:window {onkeydown} />

<div class="shell" class:narrow={narrow.current}>
  {#if overlay}
    <button class="scrim" aria-label="Close the sidebar" tabindex="-1" onclick={() => (narrowOpen = false)}></button>
  {/if}
  <div class="side" class:collapsed>
    <Sidebar
      {page}
      {indicators}
      {daemon}
      {collapsed}
      {overlay}
      {restartPending}
      onnavigate={navigate}
      ontoggle={toggleSidebar}
      onrestart={() => (confirmRestart = true)}
    />
  </div>

  <main bind:this={content}>
    <div class="page" class:wide={page === "telemetry"}>
      {#if restartPending && !restarting}
        <RestartBanner onrestart={() => (confirmRestart = true)} />
      {/if}
      {#if applyError}
        <p class="apply-error" role="alert">{applyError}</p>
      {/if}

      {#if page === "overview"}
        <Overview {status} {error} {restarting} {now} onnavigate={navigate} />
      {:else if page === "log"}
        <Log pid={status?.pid ?? null} />
      {:else if page === "settings"}
        <SettingsPage daemonVersion={status?.version ?? null} />
      {:else if page === "telemetry" && (status || restarting || error?.kind === "timed_out")}
        <Telemetry {settings} onapply={apply} />
      {:else if status && settings}
        {#if page === "headsets"}
          <Headsets {status} {now} />
        {:else if page === "library"}
          <Library apps={status.apps} sessions={status.sessions} {now} onchanged={poll} />
        {:else if page === "connection"}
          <Connection {settings} onapply={apply} />
        {:else if page === "audio"}
          <Audio {settings} audio={status.audio} onapply={apply} onchanged={poll} />
        {/if}
      {:else}
        <Section id={page} title={pageLabel}>
          <Daemon {status} {error} {restarting} {now} />
        </Section>
      {/if}
    </div>
  </main>
</div>

<Confirm
  bind:open={confirmRestart}
  title="Restart openloopd?"
  message="The headset's link drops for a moment and any app streaming to it pauses until it is back."
  confirmLabel="Restart"
  onconfirm={restart}
/>

<style>
  .shell {
    position: relative;
    display: flex;
    height: 100%;
  }

  .side {
    flex: none;
    height: 100%;
  }

  /* The rail keeps its room while the open column lies over the page. */
  .narrow .side {
    width: 56px;
  }

  .scrim {
    position: absolute;
    inset: 0;
    z-index: 10;
    padding: 0;
    border-radius: 0;
    background: oklch(0 0 0 / 0.18);
  }

  .scrim:hover:not(:disabled) {
    filter: none;
  }

  main {
    flex: 1;
    min-width: 0;
    height: 100%;
    overflow: auto;
    background: var(--bg);
  }

  .page {
    max-width: 760px;
    margin: 0 auto;
    padding: 22px 28px 32px;
  }

  /* Charts sit two or three abreast. */
  .page.wide {
    max-width: 1120px;
  }

  .apply-error {
    margin-bottom: 12px;
    color: var(--red);
  }
</style>
