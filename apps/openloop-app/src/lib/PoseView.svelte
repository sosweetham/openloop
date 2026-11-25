<script lang="ts" module>
  let loading: Promise<typeof import("./PoseCanvas.svelte")> | null = null;

  function loadCanvas() {
    loading ??= import("./PoseCanvas.svelte");
    return loading;
  }
</script>

<script lang="ts">
  // The headset and each controller turned as they are now, above the stage floor: the newest
  // orientation in the feed, drawn when it changes. The canvas is mounted only while it is on
  // screen, and draws nothing while the feed is paused or the window hidden, as nothing changes.
  import type { Feed } from "./feed.svelte";
  import { hasWebGL, modelUrl } from "./model";
  import { newestOrientations, unlessSame, type Orientations } from "./pose";
  import { appearance } from "./theme.svelte";

  let { feed }: { feed: Feed } = $props();

  const bodies = [
    { id: "head", label: "Headset" },
    { id: "left", label: "Left controller" },
    { id: "right", label: "Right controller" },
  ] as const;

  const webgl = modelUrl !== null && hasWebGL();
  const canvas = webgl ? loadCanvas() : null;
  let frame = $state<HTMLDivElement>();
  let onScreen = $state(false);

  $effect(() => {
    if (!frame) return;
    const observer = new IntersectionObserver(([entry]) => (onScreen = entry.isIntersecting));
    observer.observe(frame);
    return () => observer.disconnect();
  });

  let shown: Orientations = { head: null, left: null, right: null };
  const orientations = $derived((shown = unlessSame(shown, newestOrientations(feed))));
</script>

{#if webgl}
  <div class="view" bind:this={frame} role="img" aria-label="The headset and controllers, turned as they are now">
    {#if onScreen && canvas}
      {#await canvas then { default: PoseCanvas }}
        <PoseCanvas {orientations} dark={appearance.dark} />
      {/await}
    {/if}
    <div class="labels" aria-hidden="true">
      {#each bodies as body (body.id)}
        <span class:missing={!orientations[body.id]}>
          {body.label}
          {#if !orientations[body.id]}<em>No pose data</em>{/if}
        </span>
      {/each}
    </div>
  </div>
{/if}

<style>
  .view {
    position: relative;
    height: 230px;
  }

  .view :global(canvas) {
    display: block;
  }

  .labels {
    position: absolute;
    inset: auto 0 8px;
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    pointer-events: none;
  }

  .labels span {
    display: flex;
    flex-direction: column;
    align-items: center;
    font-size: 11px;
    font-weight: 600;
    color: var(--text);
  }

  .labels em {
    font-style: normal;
    font-weight: 400;
    color: var(--secondary);
  }

  .missing {
    color: var(--secondary);
  }
</style>
