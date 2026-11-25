<script lang="ts">
  import { tick } from "svelte";
  import { api, asCallError, describeError } from "./api";
  import Section from "./Section.svelte";

  const LINES = 200;

  // Reloads whenever a different openloopd answers.
  let { pid }: { pid: number | null } = $props();
  const running = $derived(pid !== null);
  let lines: string[] = $state([]);
  let error = $state("");
  let loading = $state(false);
  let pre: HTMLPreElement | undefined = $state();

  async function refresh() {
    loading = true;
    try {
      lines = await api.log(LINES);
      error = "";
      await tick();
      if (pre) pre.scrollTop = pre.scrollHeight;
    } catch (e) {
      error = describeError(asCallError(e));
    } finally {
      loading = false;
    }
  }

  $effect(() => {
    if (pid !== null) refresh();
  });
</script>

<Section id="log" title="Log" subtitle="openloopd’s log, newest last">
  {#snippet actions()}
    <button onclick={refresh} disabled={loading || !running}>Refresh</button>
  {/snippet}
  <div class="group">
    {#if error}
      <p class="note error" role="alert">{error}</p>
    {:else if lines.length === 0}
      <p class="note secondary">{running ? "Nothing logged yet." : "openloopd is not running."}</p>
    {:else}
      <!-- Keyboard users scroll the log, so it takes focus. -->
      <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
      <pre bind:this={pre} tabindex="0" aria-label="openloopd log, newest last">{lines.join("\n")}</pre>
    {/if}
  </div>
</Section>

<style>
  pre {
    margin: 0;
    padding: 8px 12px;
    max-height: calc(100vh - 190px);
    overflow: auto;
    font-size: 11px;
    line-height: 1.5;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
</style>
