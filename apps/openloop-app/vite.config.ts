import { svelte } from "@sveltejs/vite-plugin-svelte";
import { defineConfig } from "vite";

// Tauri's devUrl (src-tauri/tauri.conf.json) expects this port.
export default defineConfig({
  plugins: [svelte()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: "127.0.0.1",
    watch: { ignored: ["**/src-tauri/**"] },
    // The Settings page reads the repository's notices file (src/lib/notices.ts).
    fs: { allow: [".", "../../THIRD_PARTY_NOTICES.md"] },
  },
  // The dev server finds a dependency imported only by a lazily loaded module (the 3D headset)
  // when it first loads, bundles its dependencies again and reloads the window; a page open in
  // between can end up on two copies of Svelte and draw nothing. Bundled up front instead.
  optimizeDeps: {
    include: [
      "@threlte/core",
      "three",
      "three/examples/jsm/controls/OrbitControls.js",
      "three/examples/jsm/environments/RoomEnvironment.js",
      "three/examples/jsm/libs/meshopt_decoder.module.js",
      "three/examples/jsm/loaders/GLTFLoader.js",
      "layercake",
    ],
  },
  build: {
    target: "safari16",
    // three.js, in the chunk the 3D headset loads on first use.
    chunkSizeWarningLimit: 900,
  },
});
