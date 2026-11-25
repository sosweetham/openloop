<script lang="ts" module>
  let loading: Promise<typeof import("./HeadsetCanvas.svelte")> | null = null;

  function loadCanvas() {
    loading ??= import("./HeadsetCanvas.svelte");
    return loading;
  }
</script>

<script lang="ts">
  // The headset in 3D: dim when unlinked, lit in the link's colour when linked, breathing while it
  // tracks with clocks synced. It renders on demand and idles only while it is on screen, the
  // window is visible and motion is not reduced; drag to turn it.
  import Glasses from "@lucide/svelte/icons/glasses";
  import { MediaQuery } from "svelte/reactivity";
  import { hasWebGL, modelUrl, type ModelState } from "./model";
  import { appearance } from "./theme.svelte";

  let {
    model,
    label,
    size = "card",
  }: {
    model: ModelState;
    /** What the picture shows, for anything reading the page aloud. */
    label: string;
    size?: "hero" | "card";
  } = $props();

  const reduced = new MediaQuery("(prefers-reduced-motion: reduce)");

  const webgl = modelUrl !== null && hasWebGL();
  const canvas = webgl ? loadCanvas() : null;
  let frame = $state<HTMLDivElement>();
  let onScreen = $state(false);
  let pageShown = $state(document.visibilityState === "visible");

  $effect(() => {
    if (!frame) return;
    const observer = new IntersectionObserver(([entry]) => (onScreen = entry.isIntersecting));
    observer.observe(frame);
    return () => observer.disconnect();
  });

  $effect(() => {
    const update = () => (pageShown = document.visibilityState === "visible");
    document.addEventListener("visibilitychange", update);
    return () => document.removeEventListener("visibilitychange", update);
  });

  const animate = $derived(onScreen && pageShown && !reduced.current);
</script>

<div
  class="model {size} {model.link}"
  class:live={model.live}
  bind:this={frame}
  role="img"
  aria-label={label}
>
  {#if webgl}
    <!-- Mounted while on screen only: a canvas scrolled away gives its GPU context back. -->
    {#if onScreen && canvas}
      {#await canvas then { default: HeadsetCanvas }}
        <HeadsetCanvas {model} {animate} dark={appearance.dark} />
      {/await}
    {/if}
  {:else}
    <div class="fallback" aria-hidden="true"><Glasses size={size === "hero" ? 96 : 40} strokeWidth={1.25} /></div>
  {/if}
</div>

<style>
  .model {
    --glow: transparent;
    position: relative;
    width: 100%;
    cursor: grab;
  }

  .adb {
    --glow: var(--link-adb);
  }

  .usb_network {
    --glow: var(--link-usb);
  }

  /* The link's colour as a halo behind the headset, and its shadow on the floor: CSS, so neither
     costs the GPU a frame. */
  .model::before,
  .model::after {
    content: "";
    position: absolute;
    border-radius: 50%;
    pointer-events: none;
  }

  .model::before {
    inset: 4% 12%;
    background: radial-gradient(closest-side, color-mix(in oklab, var(--glow) 42%, transparent), transparent);
  }

  .model::after {
    left: 28%;
    right: 28%;
    bottom: 13%;
    height: 9%;
    background: radial-gradient(closest-side, oklch(0 0 0 / 0.2), transparent);
    z-index: -1;
  }

  .model {
    isolation: isolate;
  }

  /* Unlinked, the headset sits back: a compositor filter, so it costs no extra frame. */
  .none :global(canvas) {
    opacity: 0.78;
    filter: grayscale(0.5);
  }

  .live::before {
    animation: breathe 3.2s ease-in-out infinite;
  }

  @keyframes breathe {
    50% {
      opacity: 0.45;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .live::before {
      animation: none;
    }
  }

  .model:active {
    cursor: grabbing;
  }

  .hero {
    height: 300px;
  }

  .card {
    height: 150px;
  }

  .fallback {
    display: grid;
    place-items: center;
    height: 100%;
    color: var(--secondary);
  }

  .adb .fallback,
  .usb_network .fallback {
    color: var(--glow);
  }
</style>
