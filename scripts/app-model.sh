#!/usr/bin/env bash
# The desktop app's 3D headset (apps/openloop-app/src/assets/models/quest3.glb), made from
# "Oculus Quest 3" by AVILOV (CC BY 4.0, see THIRD_PARTY_NOTICES.md), which Sketchfab serves only
# to a signed-in account:
#   scripts/app-model.sh <download.zip | model.gltf | model.glb> [options]
#     --triangles <n>      keep at most about n triangles (default 40000)
#     --texture-size <px>  largest texture side (default 1024)
#     --no-controllers     drop the Touch Plus controllers (the nodes drawn with their material)
#     --drop <regex>       drop nodes whose node, mesh or material names match, case-insensitive
#     --list               print the model's node names and triangle count, and write nothing
# Writes a meshopt-compressed .glb with WebP textures. The model is not committed by this script.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
app="$root/apps/openloop-app"
out="$app/src/assets/models/quest3.glb"

input=""
triangles=40000
texture_size=1024
drop=""
list=false
while [[ $# -gt 0 ]]; do
  case "$1" in
    --triangles) triangles="$2"; shift 2 ;;
    --texture-size) texture_size="$2"; shift 2 ;;
    --no-controllers) drop="${drop:-^wire_056035148$}"; shift ;;
    --drop) drop="$2"; shift 2 ;;
    --list) list=true; shift ;;
    -h|--help) sed -n '2,12p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    -*) echo "unknown option: $1" >&2; exit 2 ;;
    *) input="$1"; shift ;;
  esac
done
if [[ -z "$input" || ! -f "$input" ]]; then
  sed -n '2,12p' "$0" | sed 's/^# \{0,1\}//' >&2
  exit 2
fi
input="$(cd "$(dirname "$input")" && pwd)/$(basename "$input")"

cd "$app"
if [[ ! -d node_modules ]]; then
  pnpm install --frozen-lockfile
fi
gltf=(pnpm exec gltf-transform)

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

# A Sketchfab download is a zip of scene.gltf, scene.bin and textures/.
case "$input" in
  *.zip)
    unzip -q "$input" -d "$work/unpacked"
    source="$(find "$work/unpacked" \( -name '*.gltf' -o -name '*.glb' \) -print | head -n 1)"
    [[ -n "$source" ]] || { echo "no .gltf or .glb in $input" >&2; exit 1; }
    ;;
  *) source="$input" ;;
esac

"${gltf[@]}" copy "$source" "$work/packed.glb" >/dev/null

# Node names, triangle counts and dropping nodes go through the glTF Transform API.
model() {
  node --input-type=module - "$@" <<'EOF'
import { NodeIO } from "@gltf-transform/core";
import { ALL_EXTENSIONS } from "@gltf-transform/extensions";
import { prune } from "@gltf-transform/functions";
import { MeshoptDecoder, MeshoptEncoder } from "meshoptimizer";
const [action, file, arg] = process.argv.slice(2);
await MeshoptDecoder.ready;
await MeshoptEncoder.ready;
const io = new NodeIO()
  .registerExtensions(ALL_EXTENSIONS)
  .registerDependencies({ "meshopt.decoder": MeshoptDecoder, "meshopt.encoder": MeshoptEncoder });
const doc = await io.read(file);
const root = doc.getRoot();
const triangles = () =>
  root.listMeshes().reduce((sum, mesh) => sum + mesh.listPrimitives().reduce((n, p) => {
    const count = p.getIndices()?.getCount() ?? p.getAttribute("POSITION")?.getCount() ?? 0;
    return n + (p.getMode() === 4 ? Math.floor(count / 3) : 0);
  }, 0), 0);
if (action === "count") console.log(triangles());
if (action === "list") {
  for (const node of root.listNodes()) {
    const materials = node.getMesh()?.listPrimitives().map((p) => p.getMaterial()?.getName()).join(", ");
    console.log(`${node.getName() || "(unnamed)"}${materials ? `  [${materials}]` : ""}`);
  }
  console.log(`${triangles()} triangles`);
}
if (action === "drop") {
  const pattern = new RegExp(arg, "i");
  const names = (n) => [n.getName(), n.getMesh()?.getName() ?? "",
    ...(n.getMesh()?.listPrimitives().map((p) => p.getMaterial()?.getName() ?? "") ?? [])];
  const gone = root.listNodes().filter((n) => names(n).some((name) => pattern.test(name)));
  for (const node of gone) node.dispose();
  await doc.transform(prune());
  await io.write(file, doc);
  console.log(`dropped ${gone.length} nodes matching /${arg}/i`);
}
EOF
}

if $list; then
  model list "$work/packed.glb"
  exit 0
fi

if [[ -n "$drop" ]]; then
  model drop "$work/packed.glb" "$drop"
fi

before="$(model count "$work/packed.glb")"
echo "$before triangles in"

# Simplify toward the budget, letting the error grow until it is met.
"${gltf[@]}" weld "$work/packed.glb" "$work/step.glb" >/dev/null
for error in 0.001 0.005 0.01 0.03 0.08; do
  count="$(model count "$work/step.glb")"
  (( count <= triangles )) && break
  ratio="$(node -e "console.log(Math.max(0.01, $triangles / $count * 0.95).toFixed(4))")"
  "${gltf[@]}" simplify "$work/step.glb" "$work/step.glb" --ratio "$ratio" --error "$error" >/dev/null
done

"${gltf[@]}" optimize "$work/step.glb" "$work/out.glb" \
  --compress meshopt \
  --texture-compress webp \
  --texture-size "$texture_size" \
  --simplify false >/dev/null

mkdir -p "$(dirname "$out")"
cp "$work/out.glb" "$out"
after="$(model count "$out")"
echo "$after triangles, $(( $(stat -f %z "$out") / 1024 )) KiB: ${out#"$root"/}"
