<script lang="ts">
  // The 3D half of HeadsetModel, loaded on first use so three.js stays out of the window's first
  // script.
  import { Canvas } from "@threlte/core";
  import { NeutralToneMapping, WebGLRenderer } from "three";
  import HeadsetScene from "./HeadsetScene.svelte";
  import type { ModelState } from "./model";

  let { model, animate, dark }: { model: ModelState; animate: boolean; dark: boolean } = $props();
</script>

<Canvas
  renderMode="on-demand"
  dpr={[1, 2]}
  toneMapping={NeutralToneMapping}
  createRenderer={(canvas) => new WebGLRenderer({ canvas, alpha: true, antialias: true, powerPreference: "low-power" })}
>
  <HeadsetScene {model} {animate} {dark} />
</Canvas>
