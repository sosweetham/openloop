<script lang="ts">
  // The scene inside PoseCanvas: the headset and each controller on a patch of the stage floor,
  // each turned by its newest orientation. Each is drawn in its own third of the canvas by its own
  // camera, from the same place behind and above it, so all three are seen alike and left is
  // left. It renders on demand: a frame when an orientation, the colours or the size change.
  import { useTask, useThrelte } from "@threlte/core";
  import { onDestroy } from "svelte";
  import {
    CanvasTexture,
    DirectionalLight,
    Group,
    Mesh,
    MeshBasicMaterial,
    PerspectiveCamera,
    PlaneGeometry,
    PMREMGenerator,
    type WebGLRenderer,
  } from "three";
  import { RoomEnvironment } from "three/examples/jsm/environments/RoomEnvironment.js";
  import { loadModel, tokenColor } from "./gltf";
  import { modelUrl } from "./model";
  import { cutParts, type Body, type Part } from "./poseParts";
  import type { Orientations } from "./pose";

  let { orientations, dark }: { orientations: Orientations; dark: boolean } = $props();

  const BODIES: Body[] = ["head", "left", "right"];
  /** How far above the floor each part's centre floats. */
  const HEIGHT = 0.62;
  /** Far enough apart that no camera sees another part. */
  const APART = 40;
  const FLOOR = 1.7;
  const FOV = 30;
  /** Where each camera looks from: behind its part, off to the right, and above. */
  const AZIMUTH = (50 * Math.PI) / 180;
  const ELEVATION = (22 * Math.PI) / 180;
  const DIMMED = 0.3;

  const { renderer, scene, size, invalidate, renderStage } = useThrelte();

  const pmrem = new PMREMGenerator(renderer as WebGLRenderer);
  const room = new RoomEnvironment();
  const environment = pmrem.fromScene(room, 0.04).texture;
  scene.environment = environment;
  room.dispose();

  const sun = new DirectionalLight(0xffffff, 1.2);
  sun.position.set(2, 5, 4);
  scene.add(sun);

  /** A texture drawn once on a 2D canvas, white on transparent, tinted by its material. */
  function drawn(px: number, draw: (g: CanvasRenderingContext2D, px: number) => void): CanvasTexture {
    const canvas = document.createElement("canvas");
    canvas.width = canvas.height = px;
    draw(canvas.getContext("2d")!, px);
    const texture = new CanvasTexture(canvas);
    texture.anisotropy = 4;
    return texture;
  }

  // The floor: a grid fading out from under the part, and a mark at its forward (-Z) edge. The
  // canvas's top is -Z once the plane lies down.
  const floorTexture = drawn(512, (g, px) => {
    const cells = 8;
    g.strokeStyle = "white";
    g.lineWidth = 2;
    for (let i = 0; i <= cells; i++) {
      const at = Math.round((i / cells) * (px - 2)) + 1;
      g.beginPath();
      g.moveTo(at, 0);
      g.lineTo(at, px);
      g.moveTo(0, at);
      g.lineTo(px, at);
      g.stroke();
    }
    g.fillStyle = "white";
    g.beginPath();
    g.moveTo(px / 2, px * 0.15);
    g.lineTo(px / 2 - px * 0.03, px * 0.2);
    g.lineTo(px / 2 + px * 0.03, px * 0.2);
    g.closePath();
    g.fill();
    // Fade to nothing at the edge.
    g.globalCompositeOperation = "destination-in";
    const fade = g.createRadialGradient(px / 2, px / 2, px * 0.2, px / 2, px / 2, px / 2);
    fade.addColorStop(0, "rgba(0,0,0,1)");
    fade.addColorStop(1, "rgba(0,0,0,0)");
    g.fillStyle = fade;
    g.fillRect(0, 0, px, px);
  });
  const shadowTexture = drawn(64, (g, px) => {
    const fill = g.createRadialGradient(px / 2, px / 2, 0, px / 2, px / 2, px / 2);
    fill.addColorStop(0, "rgba(0,0,0,0.45)");
    fill.addColorStop(1, "rgba(0,0,0,0)");
    g.fillStyle = fill;
    g.fillRect(0, 0, px, px);
  });
  const floorMaterial = new MeshBasicMaterial({ map: floorTexture, transparent: true, depthWrite: false });
  const shadowMaterial = new MeshBasicMaterial({ map: shadowTexture, transparent: true, depthWrite: false });
  const floorGeometry = new PlaneGeometry(FLOOR, FLOOR);
  const shadowGeometry = new PlaneGeometry(0.9, 0.9);

  const slots = BODIES.map((_, i) => {
    const slot = new Group();
    slot.position.x = i * APART;
    for (const [geometry, material, y] of [
      [floorGeometry, floorMaterial, 0],
      [shadowGeometry, shadowMaterial, 0.001],
    ] as const) {
      const plane = new Mesh(geometry, material);
      plane.rotation.x = -Math.PI / 2;
      plane.position.y = y;
      plane.renderOrder = -1;
      slot.add(plane);
    }
    scene.add(slot);
    return slot;
  });

  const cameras = slots.map(() => new PerspectiveCamera(FOV, 1, 0.1, 20));

  let parts = $state<Record<Body, Part> | null>(null);

  if (modelUrl) {
    loadModel(modelUrl)
      .then((source) => {
        const cut = cutParts(source);
        if (!cut) throw new Error("the model has no controllers");
        BODIES.forEach((body, i) => {
          cut[body].pivot.position.y = HEIGHT;
          slots[i].add(cut[body].pivot);
        });
        parts = cut;
      })
      .catch((e) => console.warn("The pose view's model did not load.", e));
  }

  // Each camera as near as its third lets it be while a part, turned any way, still fits.
  $effect(() => {
    const { width, height } = $size;
    const aspect = width > 0 && height > 0 ? width / 3 / height : 1;
    const tan = Math.tan(((FOV / 2) * Math.PI) / 180);
    const distance = Math.max(1.6 / (2 * tan), 1.5 / (2 * tan * aspect));
    const target = HEIGHT * 0.72;
    cameras.forEach((camera, i) => {
      camera.aspect = aspect;
      camera.updateProjectionMatrix();
      const flat = Math.cos(ELEVATION) * distance;
      camera.position.set(
        slots[i].position.x + Math.sin(AZIMUTH) * flat,
        target + Math.sin(ELEVATION) * distance,
        Math.cos(AZIMUTH) * flat,
      );
      camera.lookAt(slots[i].position.x, target, 0);
    });
    invalidate();
  });

  $effect(() => {
    void dark;
    floorMaterial.color = tokenColor("--secondary");
    floorMaterial.opacity = dark ? 0.55 : 0.4;
    shadowMaterial.opacity = dark ? 1 : 0.7;
    scene.environmentIntensity = dark ? 0.8 : 1;
    invalidate();
  });

  $effect(() => {
    if (!parts) return;
    for (const body of BODIES) {
      const part = parts[body];
      const q = orientations[body];
      if (q) part.pivot.quaternion.set(q[0], q[1], q[2], q[3]).normalize();
      else part.pivot.quaternion.identity();
      for (const m of part.materials) {
        const own = (m.userData.own ??= { transparent: m.transparent, opacity: m.opacity });
        const transparent = own.transparent || !q;
        if (m.transparent !== transparent) m.needsUpdate = true;
        m.transparent = transparent;
        m.opacity = own.opacity * (q ? 1 : DIMMED);
      }
    }
    invalidate();
  });

  // Threlte's own render draws one camera; this one draws each third, when a frame is due.
  useTask(
    () => {
      const r = renderer as WebGLRenderer;
      const { width, height } = size.current;
      r.setScissorTest(true);
      cameras.forEach((camera, i) => {
        const left = Math.round((i * width) / 3);
        const right = Math.round(((i + 1) * width) / 3);
        r.setViewport(left, 0, right - left, height);
        r.setScissor(left, 0, right - left, height);
        r.render(scene, camera);
      });
      r.setScissorTest(false);
    },
    { stage: renderStage, autoInvalidate: false },
  );

  onDestroy(() => {
    scene.remove(sun, ...slots);
    for (const disposable of [floorGeometry, shadowGeometry, floorMaterial, shadowMaterial, floorTexture, shadowTexture]) {
      disposable.dispose();
    }
    if (parts) for (const body of BODIES) for (const m of parts[body].materials) m.dispose();
    environment.dispose();
    pmrem.dispose();
    scene.environment = null;
  });
</script>
