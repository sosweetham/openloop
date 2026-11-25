<script lang="ts">
  // The scene inside HeadsetModel's canvas. It renders on demand: a frame is drawn when the state,
  // the colours or the camera change, and the idle motion asks for at most IDLE_FPS of them.
  import { T, useTask, useThrelte } from "@threlte/core";
  import { OrbitControls } from "three/examples/jsm/controls/OrbitControls.js";
  import { onDestroy } from "svelte";
  import { Box3, Group, PerspectiveCamera, PMREMGenerator, Vector3, type Object3D, type WebGLRenderer } from "three";
  import { RoomEnvironment } from "three/examples/jsm/environments/RoomEnvironment.js";
  import { loadModel, tokenColor } from "./gltf";
  import { glowToken, modelUrl, type ModelState } from "./model";

  let {
    model,
    animate,
    dark,
  }: {
    model: ModelState;
    /** Idle motion and the pulse; false when motion is reduced or nothing shows the canvas. */
    animate: boolean;
    dark: boolean;
  } = $props();

  const IDLE_FPS = 24;
  const WIDTH = 1.9;
  const BASE_YAW = -0.62;

  const { renderer, scene, dom, invalidate } = useThrelte();

  const pmrem = new PMREMGenerator(renderer as WebGLRenderer);
  const room = new RoomEnvironment();
  const environment = pmrem.fromScene(room, 0.04).texture;
  scene.environment = environment;
  room.dispose();

  const float = new Group();
  float.rotation.y = BASE_YAW;

  let real = $state<Object3D | null>(null);

  if (modelUrl) {
    loadModel(modelUrl)
      .then((source) => {
        const copy = source.clone(true);
        const box = new Box3().setFromObject(copy);
        const size = box.getSize(new Vector3());
        const centre = box.getCenter(new Vector3());
        const scale = WIDTH / Math.max(size.x, size.y, size.z);
        copy.scale.setScalar(scale);
        copy.position.copy(centre.multiplyScalar(-scale));
        const holder = new Group();
        holder.add(copy);
        real = holder;
        invalidate();
      })
      .catch((e) => console.warn("The headset model did not load.", e));
  }

  const linked = $derived(model.link !== "none");

  const glow = $derived.by(() => {
    void dark;
    return tokenColor(glowToken(model.link));
  });

  // The link's colour breathes in the rim light; the halo behind is HeadsetModel's CSS.
  let pulse = $state(1);

  $effect(() => {
    scene.environmentIntensity = (linked ? 0.9 : 0.55) * (dark ? 0.85 : 1);
    void glow;
    void pulse;
    invalidate();
  });

  $effect(() => {
    if (!animate) {
      pulse = 1;
      float.position.y = 0;
      invalidate();
    }
  });

  let elapsed = 0;
  let since = 0;
  useTask(
    (delta) => {
      const step = Math.min(delta, 0.1);
      elapsed += step;
      since += step;
      if (since < 1 / IDLE_FPS) return;
      since = 0;
      float.rotation.y = BASE_YAW + Math.sin(elapsed * 0.32) * 0.42;
      float.position.y = Math.sin(elapsed * 0.9) * 0.035;
      pulse = model.live ? 0.8 + 0.2 * Math.sin(elapsed * 2.4) : 1;
      invalidate();
    },
    { autoInvalidate: false, running: () => animate },
  );

  // Dragging turns the headset; damping eases it to rest, a frame per change.
  const camera = new PerspectiveCamera(30, 1, 0.1, 50);
  camera.position.set(0, 0.8, 3.7);
  const controls = new OrbitControls(camera, dom);
  controls.enableZoom = false;
  controls.enablePan = false;
  controls.enableDamping = true;
  controls.dampingFactor = 0.12;
  controls.rotateSpeed = 0.7;
  controls.minPolarAngle = Math.PI * 0.25;
  controls.maxPolarAngle = Math.PI * 0.62;
  controls.addEventListener("change", invalidate);
  let settling = $state(false);
  controls.addEventListener("start", () => (settling = true));
  controls.addEventListener("end", () => setTimeout(() => (settling = false), 1000));
  useTask(() => controls.update(), { autoInvalidate: false, running: () => settling });

  onDestroy(() => {
    controls.dispose();
    environment.dispose();
    pmrem.dispose();
    scene.environment = null;
  });
</script>

<T is={camera} makeDefault />

<T.AmbientLight intensity={linked ? 0.55 : 0.4} />
<T.DirectionalLight position={[3, 4, 5]} intensity={linked ? 1.5 : 1.1} />
<T.DirectionalLight position={[-3, 1.5, -4]} color={glow} intensity={linked ? 2.4 * pulse : 0.5} />

<T is={float} dispose={false}>
  {#if real}
    <T is={real} dispose={false} />
  {/if}
</T>
