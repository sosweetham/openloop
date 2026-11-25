<script lang="ts">
  import { SvelteMap } from "svelte/reactivity";
  import { api, asCallError, describeError } from "./api";
  import AppForm from "./AppForm.svelte";
  import Confirm from "./Confirm.svelte";
  import { clockTime, duration } from "./format";
  import { commandLine, iconKey, unlisted } from "./library";
  import Section from "./Section.svelte";
  import type { AppEntry, AppSession, RegisteredApp } from "./types";

  let {
    apps,
    sessions,
    now,
    onchanged,
  }: {
    apps: AppEntry[];
    /** The OpenXR apps running on this Mac, in the library or not. */
    sessions: AppSession[];
    now: number;
    onchanged: () => void;
  } = $props();

  type Act = "launch" | "front" | "stop" | "remove";

  // By registration: a changed app fetches its icon again. null: openloopd has none for it.
  const icons = new SvelteMap<string, string | null>();
  const fetching = new Set<string>();
  const busy = new SvelteMap<string, Act>();
  const errors = new SvelteMap<string, string>();

  let form = $state<{ editing: RegisteredApp | null; draft: RegisteredApp | null } | null>(null);
  let removing = $state<RegisteredApp | null>(null);
  let confirmOpen = $state(false);
  let message = $state("");
  let drafting = $state<number | null>(null);
  let draftError = $state<{ session: number; text: string } | null>(null);

  const outside = $derived(
    unlisted(sessions, apps).sort((a, b) => Number(b.foreground) - Number(a.foreground)),
  );

  $effect(() => {
    for (const { app } of apps) {
      const key = iconKey(app);
      if (icons.has(key) || fetching.has(key)) continue;
      fetching.add(key);
      api
        .appIcon(app.id)
        .then((icon) => icons.set(key, icon.url))
        .catch(() => icons.set(key, null))
        .finally(() => fetching.delete(key));
    }
  });

  const MESSAGE_MS = 5000;
  let messageTimer: ReturnType<typeof setTimeout> | undefined;

  function say(text: string) {
    message = text;
    clearTimeout(messageTimer);
    messageTimer = setTimeout(() => (message = ""), MESSAGE_MS);
  }

  async function act(id: string, kind: Act, action: () => Promise<string>) {
    busy.set(id, kind);
    errors.delete(id);
    try {
      say(await action());
    } catch (e) {
      errors.set(id, describeError(asCallError(e)));
    } finally {
      busy.delete(id);
      onchanged();
    }
  }

  // A running app outside the library is busy and fails under a key of its own.
  const sessionKey = (session: AppSession) => `session-${session.id}`;

  // Opens the Add form filled in from the running process, for the person to check.
  async function addRunning(session: AppSession) {
    drafting = session.id;
    draftError = null;
    try {
      form = { editing: null, draft: await api.draftApp(session.id) };
    } catch (e) {
      draftError = { session: session.id, text: describeError(asCallError(e)) };
    } finally {
      drafting = null;
    }
  }

  function askRemove(app: RegisteredApp) {
    removing = app;
    confirmOpen = true;
  }

  function summary(app: RegisteredApp): string {
    return app.launch.kind === "bundle" && app.launch.args.length === 0 ? app.launch.path : commandLine(app.launch);
  }

  function initial(name: string): string {
    return [...name.trim()][0]?.toUpperCase() ?? "?";
  }

  function sessionState(session: AppSession | undefined): string {
    return session ? `OpenXR session ${session.phase}` : "No OpenXR session yet";
  }
</script>

<Section id="library" title="Library" subtitle="Apps the headset can start on this Mac, and those running now">
  {#snippet actions()}
    <button onclick={() => (form = { editing: null, draft: null })}>Add app</button>
  {/snippet}

  {#if outside.length > 0}
    <h2 class="heading" id="library-outside">Running, not in library</h2>
    <div class="group" role="group" aria-labelledby="library-outside">
      {#each outside as session (session.id)}
        <article class="app" aria-label={session.app}>
          <span class="icon placeholder" aria-hidden="true">{initial(session.app)}</span>
          <div class="body">
            <div class="title">
              <h3>{session.app}</h3>
              <span class="badge green">Running</span>
              {#if session.foreground}
                <span class="badge accent">In front</span>
              {/if}
            </div>
            <p class="secondary small selectable">
              {session.engine}{session.pid !== null ? ` · pid ${session.pid}` : ""} · {sessionState(session)}
            </p>
            {#if draftError?.session === session.id}
              <p class="problem selectable" role="alert">{draftError.text}</p>
            {/if}
            {#if errors.has(sessionKey(session))}
              <p class="problem selectable" role="alert">{errors.get(sessionKey(session))}</p>
            {/if}
            {#if session.pid !== null}
              {@const doing = busy.get(sessionKey(session))}
              <div class="buttons">
                <button disabled={drafting !== null} onclick={() => addRunning(session)}>
                  {drafting === session.id ? "Reading…" : "Add to library"}
                </button>
                <button disabled={doing !== undefined} onclick={() => act(sessionKey(session), "stop", () => api.stopSession(session.id))}>
                  {doing === "stop" ? "Stopping…" : "Stop"}
                </button>
              </div>
            {/if}
          </div>
        </article>
      {/each}
    </div>
    <h2 class="heading">In library</h2>
  {/if}

  <div class="group">
    {#each apps as entry (entry.app.id)}
      {@const app = entry.app}
      {@const icon = icons.get(iconKey(app))}
      {@const error = errors.get(app.id)}
      {@const doing = busy.get(app.id)}
      {@const session = sessions.find((s) => s.app_id === app.id)}
      {@const active = entry.running || session !== undefined}
      {@const inFront = entry.in_front || sessions.some((s) => s.app_id === app.id && s.foreground)}
      {@const pid = entry.pid ?? session?.pid ?? null}
      <article class="app" aria-label={app.name}>
        {#if icon}
          <img class="icon" src={icon} alt="" />
        {:else}
          <span class="icon placeholder" aria-hidden="true">{initial(app.name)}</span>
        {/if}
        <div class="body">
          <div class="title">
            <h3>{app.name}</h3>
            {#if active}
              <span class="badge green">Running</span>
            {/if}
            {#if inFront}
              <span class="badge accent">In front</span>
            {/if}
          </div>
          <p class="summary selectable" title={summary(app)}>
            <span class="kind">{app.launch.kind === "bundle" ? "App" : "Command"}</span>
            {summary(app)}
          </p>
          {#if active}
            <p class="secondary small selectable">
              {#if pid !== null}pid {pid} ·{/if}
              {#if entry.running && entry.started_ms !== null}
                up {duration(now - entry.started_ms)}, since {clockTime(entry.started_ms)} ·
              {:else if !entry.running}
                started outside OpenLoop ·
              {/if}
              {sessionState(session)}
            </p>
          {/if}
          {#if !app.openloop_runtime}
            <p class="secondary small">Starts with this Mac's active OpenXR runtime</p>
          {/if}
          {#if entry.last_error && !active}
            <p class="problem selectable">{entry.last_error}</p>
          {/if}
          {#if error}
            <p class="problem selectable" role="alert">{error}</p>
          {/if}
          <div class="buttons">
            <button disabled={doing !== undefined} onclick={() => (form = { editing: app, draft: null })}>Edit</button>
            <button
              disabled={doing !== undefined || entry.running}
              title={entry.running ? "Stop it before removing it" : undefined}
              onclick={() => askRemove(app)}
            >
              Remove
            </button>
            {#if entry.running}
              {#if !inFront}
                <button
                  disabled={doing !== undefined}
                  onclick={() => act(app.id, "front", () => api.launchApp(app.id))}
                >
                  {doing === "front" ? "Bringing to front…" : "Bring to front"}
                </button>
              {/if}
              <button disabled={doing !== undefined} onclick={() => act(app.id, "stop", () => api.stopApp(app.id))}>
                {doing === "stop" ? "Stopping…" : "Stop"}
              </button>
            {:else if active}
              {#if session?.pid != null}
                <button
                  disabled={doing !== undefined}
                  onclick={() => act(app.id, "stop", () => api.stopSession(session.id))}
                >
                  {doing === "stop" ? "Stopping…" : "Stop"}
                </button>
              {/if}
            {:else}
              <button
                class="primary"
                disabled={doing !== undefined}
                onclick={() => act(app.id, "launch", () => api.launchApp(app.id))}
              >
                {doing === "launch" ? "Launching…" : "Launch"}
              </button>
            {/if}
          </div>
        </div>
      </article>
    {:else}
      <div class="empty">
        <h3>No apps yet</h3>
        <p class="secondary">
          Choose Add app above to register the OpenXR apps and games you play. They appear in OpenLoop in
          the headset, so you can start them from there without touching the Mac, or from here.
        </p>
      </div>
    {/each}
  </div>
  {#if message}
    <p class="message secondary small" role="status">{message}</p>
  {/if}
</Section>

{#if form}
  <AppForm
    editing={form.editing}
    draft={form.draft}
    takenIds={apps.map((e) => e.app.id)}
    onclose={() => (form = null)}
    onsaved={(text) => {
      say(text);
      onchanged();
    }}
  />
{/if}

<Confirm
  bind:open={confirmOpen}
  title={`Remove ${removing?.name ?? "the app"}?`}
  message="It leaves the library here and in the headset. The app itself stays on this Mac."
  confirmLabel="Remove"
  onconfirm={() => {
    const app = removing;
    if (app) act(app.id, "remove", () => api.removeApp(app.id));
  }}
/>

<style>
  .heading {
    margin: 0 2px 8px;
    font-size: 13px;
    font-weight: 600;
    color: var(--secondary);
  }

  .group + .heading {
    margin-top: 20px;
  }

  .app {
    display: flex;
    gap: 10px;
    padding: 10px 12px;
  }

  .icon {
    flex: none;
    width: 40px;
    height: 40px;
    border-radius: 9px;
    object-fit: cover;
  }

  .placeholder {
    display: grid;
    place-items: center;
    background: var(--control);
    color: var(--secondary);
    font-size: 17px;
    font-weight: 600;
  }

  .body {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .title {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 4px 6px;
  }

  .title h3 {
    font-size: 13px;
    font-weight: 600;
    margin-right: 2px;
  }

  .summary {
    font-family: var(--mono);
    font-size: 11px;
    color: var(--secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .kind {
    font-family: -apple-system, BlinkMacSystemFont, system-ui, sans-serif;
    font-weight: 500;
    margin-right: 3px;
  }

  .problem {
    color: var(--red);
    font-size: 12px;
    overflow-wrap: anywhere;
  }

  .buttons {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    flex-wrap: wrap;
    gap: 6px;
    margin-top: 6px;
  }

  .empty {
    padding: 12px;
  }

  .empty h3 {
    font-size: 13px;
    font-weight: 600;
    margin-bottom: 4px;
  }

  .message {
    margin: 6px 4px 0;
  }
</style>
