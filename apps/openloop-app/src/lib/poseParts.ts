// The headset model cut into what the pose view turns: the headset, and each Touch Plus
// controller. The model draws both controllers as one mesh in one material, lying side by side,
// so that mesh's triangles are parted by which side of the gap between them they fall on.
import {
  Box3,
  BufferGeometry,
  Euler,
  Group,
  Mesh,
  Quaternion,
  Vector3,
  type Material,
  type Object3D,
} from "three";

/** The controllers' material in the Sketchfab model (scripts/app-model.sh --no-controllers). */
const CONTROLLER_MATERIAL = "wire_056035148";

export type Body = "head" | "left" | "right";

/**
 * The turn from the model's axes to each body's identity pose in OpenXR's (+Y up, -Z forward).
 * The model faces +Z: the headset looks along it, and each controller lies with its handle along
 * it and its face up, as its grip pose's identity has it (OpenXR's standard grip pose: -Z runs
 * through the closed hand from little finger to thumb).
 */
const REST = new Euler(0, Math.PI, 0);

/** Each part's largest side, in scene units. */
const SIZE: Record<Body, number> = { head: 1, left: 0.72, right: 0.72 };

export interface Part {
  /** Turned by the body's orientation; its origin is the part's centre. */
  pivot: Group;
  /** The part's own materials, so dimming one part leaves the others. */
  materials: Material[];
}

/** The model's three parts, or null when it has no controllers to cut. */
export function cutParts(source: Object3D): Record<Body, Part> | null {
  const copy = source.clone(true);
  copy.updateMatrixWorld(true);
  const meshes: Mesh[] = [];
  copy.traverse((o) => {
    if (o instanceof Mesh) meshes.push(o);
  });
  const isController = (m: Mesh) => (Array.isArray(m.material) ? m.material : [m.material]).some((x) => x.name === CONTROLLER_MATERIAL);
  const controllers = meshes.filter(isController);
  if (controllers.length === 0) return null;

  const head = meshes.filter((m) => !isController(m)).map((m) => placed(m, m.geometry));
  const [left, right] = halves(controllers);
  return { head: assemble("head", head), left: assemble("left", left), right: assemble("right", right) };
}

/** A copy of `mesh` drawing `geometry`, at the mesh's place in the model. */
function placed(mesh: Mesh, geometry: BufferGeometry): Mesh {
  const material = Array.isArray(mesh.material) ? mesh.material.map((m) => m.clone()) : mesh.material.clone();
  const out = new Mesh(geometry, material);
  mesh.matrixWorld.decompose(out.position, out.quaternion, out.scale);
  return out;
}

/**
 * The controllers' triangles parted at the middle of their span in x, as [left, right]. The model
 * faces +Z, so the right hand's lies at -x.
 */
function halves(controllers: Mesh[]): [Mesh[], Mesh[]] {
  const box = new Box3();
  for (const m of controllers) box.expandByObject(m);
  const middle = (box.min.x + box.max.x) / 2;
  const left: Mesh[] = [];
  const right: Mesh[] = [];
  const v = new Vector3();
  for (const mesh of controllers) {
    const geometry = mesh.geometry;
    const position = geometry.getAttribute("position");
    const index = geometry.getIndex();
    const count = index ? index.count : position.count;
    const vertex = (i: number) => (index ? index.getX(i) : i);
    const sides: [number[], number[]] = [[], []];
    for (let t = 0; t + 2 < count; t += 3) {
      let x = 0;
      for (let k = 0; k < 3; k++) x += v.fromBufferAttribute(position, vertex(t + k)).applyMatrix4(mesh.matrixWorld).x;
      const side = sides[x / 3 < middle ? 1 : 0];
      side.push(vertex(t), vertex(t + 1), vertex(t + 2));
    }
    sides.forEach((indices, s) => {
      if (indices.length === 0) return;
      const part = new BufferGeometry();
      for (const [name, attribute] of Object.entries(geometry.attributes)) part.setAttribute(name, attribute);
      part.setIndex(indices);
      (s === 0 ? left : right).push(placed(mesh, part));
    });
  }
  return [left, right];
}

/** The part's meshes about their own centre, sized and turned to the body's identity pose. */
function assemble(body: Body, meshes: Mesh[]): Part {
  const rest = new Group();
  rest.quaternion.setFromEuler(REST);
  const centred = new Group();
  for (const m of meshes) centred.add(m);
  rest.add(centred);
  rest.updateMatrixWorld(true);

  const box = usedBounds(meshes, rest);
  const size = box.getSize(new Vector3());
  const scale = SIZE[body] / Math.max(size.x, size.y, size.z);
  const centre = box.getCenter(new Vector3());
  // The centre is in rest's parent frame; undo the turn to shift the meshes inside it.
  centred.position.copy(centre.applyQuaternion(rest.quaternion.clone().invert()).negate());

  const pivot = new Group();
  pivot.scale.setScalar(scale);
  pivot.add(rest);
  const materials = meshes.flatMap((m) => (Array.isArray(m.material) ? m.material : [m.material]));
  return { pivot, materials };
}

/** The bounds of the vertices the meshes draw, in `frame`'s parent's axes. */
function usedBounds(meshes: Mesh[], frame: Object3D): Box3 {
  const box = new Box3();
  const v = new Vector3();
  const turn = new Quaternion().copy(frame.quaternion);
  for (const mesh of meshes) {
    mesh.updateMatrix();
    const position = mesh.geometry.getAttribute("position");
    const index = mesh.geometry.getIndex();
    const count = index ? index.count : position.count;
    for (let i = 0; i < count; i++) {
      v.fromBufferAttribute(position, index ? index.getX(i) : i).applyMatrix4(mesh.matrix).applyQuaternion(turn);
      box.expandByPoint(v);
    }
  }
  return box;
}
