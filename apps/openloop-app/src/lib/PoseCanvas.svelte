<script lang="ts">
  // The 3D half of PoseView, loaded on first use so three.js stays out of the window's first
  // script.
  import { Canvas } from "@threlte/core";
  import { NeutralToneMapping, WebGLRenderer } from "three";
  import PoseScene from "./PoseScene.svelte";
  import type { Orientations } from "./pose";

  let { orientations, dark }: { orientations: Orientations; dark: boolean } = $props();
</script>

<Canvas
  renderMode="on-demand"
  autoRender={false}
  dpr={[1, 2]}
  toneMapping={NeutralToneMapping}
  createRenderer={(canvas) => new WebGLRenderer({ canvas, alpha: true, antialias: true, powerPreference: "low-power" })}
>
  <PoseScene {orientations} {dark} />
</Canvas>
