<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { api, asCallError, describeError } from "./api";
  import { baseName, MAX_ID_LENGTH, parseArgs, slug, validAppId } from "./library";
  import Toggle from "./Toggle.svelte";
  import type { Pick, RegisteredApp } from "./types";

  // Mounted once per opening: the fields start from `editing`, from `draft` (a new app filled in
  // from a running one), or empty.
  let {
    editing,
    draft = null,
    takenIds,
    onclose,
    onsaved,
  }: {
    editing: RegisteredApp | null;
    draft?: RegisteredApp | null;
    takenIds: string[];
    onclose: () => void;
    onsaved: (message: string) => void;
  } = $props();

  type Kind = "bundle" | "command";
  type EnvRow = { key: string; value: string };

  const start = untrack(() => editing ?? draft);
  const launch = start?.launch;
  let kind = $state<Kind>(launch?.kind ?? "bundle");
  let path = $state(launch ? (launch.kind === "bundle" ? launch.path : launch.program) : "");
  let argsText = $state(launch ? launch.args.join("\n") : "");
  let cwd = $state(launch?.kind === "command" ? (launch.cwd ?? "") : "");
  let env = $state<EnvRow[]>(
    launch?.kind === "command" ? launch.env.map(([key, value]) => ({ key, value })) : [],
  );
  let icon = $state(start?.icon ?? "");
  let name = $state(start?.name ?? "");
  let id = $state(start?.id ?? "");
  let openloopRuntime = $state(start?.openloop_runtime ?? true);
  // Until a person types into them, the name follows the path and the id follows the name.
  let nameTyped = start !== null;
  let idTyped = start !== null;

  let saving = $state(false);
  let saveError = $state("");
  let tried = $state(false);
  let dialog: HTMLDialogElement;
  let pathInput: HTMLInputElement;

  const kinds: { value: Kind; label: string }[] = [
    { value: "bundle", label: "App bundle" },
    { value: "command", label: "Program or script" },
  ];

  const problems = $derived.by(() => {
    const found: Record<string, string> = {};
    const p = path.trim();
    if (p === "") found.path = kind === "bundle" ? "Choose the app." : "Choose the program or script.";
    else if (!p.startsWith("/")) found.path = "Give the full path, starting with /.";
    else if (kind === "bundle" && !/\.app\/?$/i.test(p)) found.path = "An app bundle's name ends in .app.";
    if (kind === "command" && cwd.trim() !== "" && !cwd.trim().startsWith("/"))
      found.cwd = "Give the full path, starting with /.";
    if (icon.trim() !== "" && !icon.trim().startsWith("/")) found.icon = "Give the full path, starting with /.";
    if (name.trim() === "") found.name = "Give it a name.";
    if (!validAppId(id))
      found.id = `1 to ${MAX_ID_LENGTH} lowercase letters, digits and dashes, not starting with a dash.`;
    else if (!editing && takenIds.includes(id)) found.id = "Another app already has this id.";
    if (kind === "command") {
      const keys = env.map((row) => row.key.trim());
      const bad = keys.findIndex((k) => k === "" || k.includes("=") || /\s/.test(k));
      if (bad !== -1) found.env = "A variable's name is not empty and has no spaces or =.";
      else if (new Set(keys).size !== keys.length) found.env = "Each variable is set once.";
    }
    return found;
  });
  const shown = $derived(tried ? problems : {});

  function setPath(next: string) {
    path = next;
    if (!nameTyped && next.trim() !== "") setName(baseName(next.trim()), false);
  }

  function setName(next: string, typed: boolean) {
    name = next;
    nameTyped ||= typed;
    if (!idTyped && !editing) id = slug(next);
  }

  async function choose(pick: Pick, current: string, set: (value: string) => void) {
    saveError = "";
    try {
      const chosen = await api.pickPath(pick, current.trim() || null);
      if (chosen !== null) set(chosen);
    } catch (e) {
      saveError = `Could not open the panel: ${describeError(asCallError(e))}`;
    }
  }

  function registration(): RegisteredApp {
    const args = parseArgs(argsText);
    return {
      id,
      name: name.trim(),
      launch:
        kind === "bundle"
          ? { kind, path: path.trim(), args }
          : {
              kind,
              program: path.trim(),
              args,
              cwd: cwd.trim() || null,
              env: env.map((row) => [row.key.trim(), row.value]),
            },
      icon: icon.trim() || null,
      openloop_runtime: openloopRuntime,
    };
  }

  async function save(event: SubmitEvent) {
    event.preventDefault();
    tried = true;
    if (Object.keys(problems).length > 0) return;
    saving = true;
    saveError = "";
    try {
      onsaved(await api.registerApp(registration()));
      dialog.close();
    } catch (e) {
      saveError = `Not saved: ${describeError(asCallError(e))}`;
    } finally {
      saving = false;
    }
  }

  // showModal would focus the first radio, which reads as if it were the one chosen.
  onMount(() => {
    dialog.showModal();
    pathInput.focus();
  });
</script>

<dialog bind:this={dialog} aria-labelledby="app-form-title" {onclose}>
  <form novalidate onsubmit={save}>
    <h3 id="app-form-title">{editing ? `Edit ${editing.name}` : draft ? `Add ${draft.name}` : "Add an app"}</h3>

    <div class="segmented" role="radiogroup" aria-label="What starts it">
      {#each kinds as option (option.value)}
        <label class:checked={kind === option.value}>
          <input type="radio" name="app-kind" value={option.value} bind:group={kind} />
          {option.label}
        </label>
      {/each}
    </div>

    <div class="field">
      <label for="app-path">{kind === "bundle" ? "App" : "Program or script"}</label>
      <div class="pick">
        <input
          bind:this={pathInput}
          id="app-path"
          type="text"
          spellcheck="false"
          autocomplete="off"
          placeholder={kind === "bundle" ? "/Applications/Example.app" : "/path/to/program"}
          value={path}
          aria-invalid={shown.path !== undefined}
          oninput={(e) => setPath(e.currentTarget.value)}
        />
        <button type="button" onclick={() => choose(kind === "bundle" ? "bundle" : "program", path, setPath)}>
          Choose…
        </button>
      </div>
      {#if shown.path}<p class="problem">{shown.path}</p>{/if}
    </div>

    <div class="field">
      <label for="app-args">Arguments</label>
      <textarea
        id="app-args"
        rows="3"
        spellcheck="false"
        autocomplete="off"
        placeholder="None"
        aria-describedby="app-args-hint"
        bind:value={argsText}
      ></textarea>
      <p class="hint" id="app-args-hint">One argument per line, exactly as it is passed: no quotes needed.</p>
    </div>

    {#if kind === "command"}
      <div class="field">
        <label for="app-cwd">Working folder</label>
        <div class="pick">
          <input
            id="app-cwd"
            type="text"
            spellcheck="false"
            autocomplete="off"
            placeholder="The program's own folder"
            bind:value={cwd}
            aria-invalid={shown.cwd !== undefined}
          />
          <button type="button" onclick={() => choose("folder", cwd || path, (v) => (cwd = v))}>Choose…</button>
        </div>
        {#if shown.cwd}<p class="problem">{shown.cwd}</p>{/if}
      </div>

      <fieldset class="field">
        <legend>Environment variables</legend>
        {#each env as row, i (i)}
          <div class="env">
            <input
              type="text"
              class="mono"
              spellcheck="false"
              autocomplete="off"
              placeholder="NAME"
              aria-label="Variable {i + 1} name"
              bind:value={row.key}
            />
            <span class="secondary" aria-hidden="true">=</span>
            <input
              type="text"
              class="mono"
              spellcheck="false"
              autocomplete="off"
              placeholder="value"
              aria-label="Variable {i + 1} value"
              bind:value={row.value}
            />
            <button
              type="button"
              class="remove"
              aria-label="Remove variable {row.key || i + 1}"
              onclick={() => env.splice(i, 1)}>×</button
            >
          </div>
        {/each}
        <div>
          <button type="button" onclick={() => env.push({ key: "", value: "" })}>Add variable</button>
        </div>
        {#if shown.env}<p class="problem">{shown.env}</p>{/if}
        <p class="hint">Added to openloopd's environment when it starts the program.</p>
      </fieldset>
    {/if}

    <div class="field">
      <label for="app-icon">Icon</label>
      <div class="pick">
        <input
          id="app-icon"
          type="text"
          spellcheck="false"
          autocomplete="off"
          placeholder={kind === "bundle" ? "The app's own icon" : "None"}
          bind:value={icon}
          aria-invalid={shown.icon !== undefined}
        />
        <button type="button" onclick={() => choose("image", icon || path, (v) => (icon = v))}>Choose…</button>
      </div>
      {#if shown.icon}<p class="problem">{shown.icon}</p>{:else}<p class="hint">PNG, JPEG or ICNS.</p>{/if}
    </div>

    <div class="field">
      <label for="app-name">Name</label>
      <input
        id="app-name"
        type="text"
        autocomplete="off"
        placeholder="As the headset shows it"
        value={name}
        aria-invalid={shown.name !== undefined}
        oninput={(e) => setName(e.currentTarget.value, true)}
      />
      {#if shown.name}<p class="problem">{shown.name}</p>{/if}
    </div>

    <div class="field">
      <label for="app-id">Id</label>
      <input
        id="app-id"
        type="text"
        class="mono"
        spellcheck="false"
        autocapitalize="off"
        autocomplete="off"
        maxlength={MAX_ID_LENGTH}
        readonly={editing !== null}
        value={id}
        aria-invalid={shown.id !== undefined}
        aria-describedby="app-id-hint"
        oninput={(e) => {
          id = e.currentTarget.value;
          idTyped = true;
        }}
      />
      {#if shown.id}
        <p class="problem">{shown.id}</p>
      {:else}
        <p class="hint" id="app-id-hint">
          {editing ? "An app's id cannot change." : "Its name in openloopd's requests; made from the name."}
        </p>
      {/if}
    </div>

    <div class="group runtime">
      <Toggle
        label="Use OpenLoop as the OpenXR runtime"
        hint="Starts it with OpenLoop as its runtime, whichever runtime this Mac has active."
        checked={openloopRuntime}
        onchange={(on) => (openloopRuntime = on)}
      />
    </div>

    {#if saveError}<p class="problem" role="alert">{saveError}</p>{/if}

    <div class="buttons">
      <button type="button" onclick={() => dialog.close()}>Cancel</button>
      <button type="submit" class="primary" disabled={saving}>
        {saving ? "Saving…" : editing ? "Save" : "Add"}
      </button>
    </div>
  </form>
</dialog>

<style>
  dialog {
    width: min(440px, calc(100vw - 32px));
    max-height: calc(100vh - 32px);
    overflow: auto;
    border: 0;
    border-radius: 12px;
    padding: 18px;
    background: var(--group);
    color: var(--text);
    box-shadow:
      0 0 0 0.5px var(--separator),
      0 16px 40px rgb(0 0 0 / 0.3);
  }

  dialog::backdrop {
    background: rgb(0 0 0 / 0.2);
  }

  h3 {
    font-size: 13px;
    font-weight: 600;
    margin-bottom: 12px;
  }

  .segmented {
    display: flex;
    padding: 2px;
    border-radius: 7px;
    background: var(--control);
    margin-bottom: 12px;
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

  .field {
    display: flex;
    flex-direction: column;
    gap: 4px;
    margin: 0 0 12px;
    padding: 0;
    border: 0;
    min-width: 0;
  }

  .field > label,
  legend {
    font-weight: 500;
    padding: 0;
  }

  legend {
    margin-bottom: 4px;
  }

  .pick,
  .env {
    display: flex;
    gap: 6px;
    align-items: center;
  }

  .pick input,
  .env input {
    flex: 1;
    min-width: 0;
  }

  .env .remove {
    flex: none;
    width: 24px;
    padding: 4px 0;
  }

  .field input,
  textarea {
    width: 100%;
  }

  textarea {
    font: 12px/1.45 var(--mono);
    color: var(--text);
    background: var(--group);
    border: 1px solid var(--separator);
    border-radius: 6px;
    padding: 4px 7px;
    resize: vertical;
  }

  textarea:focus-visible {
    outline: 3px solid color-mix(in srgb, var(--accent) 55%, transparent);
    outline-offset: 1px;
  }

  .mono {
    font-family: var(--mono);
    font-size: 12px;
  }

  input[readonly] {
    color: var(--secondary);
    background: var(--control);
  }

  input[aria-invalid="true"] {
    border-color: var(--red);
  }

  .hint {
    color: var(--secondary);
    font-size: 11px;
  }

  .problem {
    color: var(--red);
    font-size: 11px;
  }

  .runtime {
    margin-bottom: 12px;
  }

  .buttons {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 16px;
  }
</style>
