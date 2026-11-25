// The headset model's one parse, and the page's colour tokens as three.js reads colour: shared by
// the 3D headset and the pose view, and imported only by their lazily loaded halves.
import { Color, SRGBColorSpace, type Object3D } from "three";
import { GLTFLoader } from "three/examples/jsm/loaders/GLTFLoader.js";
import { MeshoptDecoder } from "three/examples/jsm/libs/meshopt_decoder.module.js";

let loaded: Promise<Object3D> | null = null;

/** The model's scene, parsed once; each canvas draws a clone that shares its buffers. */
export function loadModel(url: string): Promise<Object3D> {
  loaded ??= new GLTFLoader()
    .setMeshoptDecoder(MeshoptDecoder)
    .loadAsync(url)
    .then((gltf) => gltf.scene);
  return loaded;
}

/** A token's colour, in whatever syntax the stylesheet wrote it. */
export function tokenColor(name: string): Color {
  const css = getComputedStyle(document.documentElement).getPropertyValue(name).trim();
  const probe = document.createElement("canvas").getContext("2d", { willReadFrequently: true });
  if (!probe || !css) return new Color(0x888888);
  probe.fillStyle = css;
  probe.fillRect(0, 0, 1, 1);
  const [r, g, b] = probe.getImageData(0, 0, 1, 1).data;
  return new Color().setRGB(r / 255, g / 255, b / 255, SRGBColorSpace);
}
