// The Settings page's credits, read from THIRD_PARTY_NOTICES.md when the window is built, so the
// page and the notices file cannot disagree. A heading or table this parser relies on going
// missing fails the build rather than shipping an empty list.
import notices from "../../../../THIRD_PARTY_NOTICES.md?raw";

export const NOTICES: string = notices;

export interface Component {
  name: string;
  version: string;
  licence: string;
  url: string;
}

/** The rows of the first table after the line starting `marker`, header and rule dropped. */
function tableAfter(marker: string): string[][] {
  const lines = notices.split("\n");
  const at = lines.findIndex((line) => line.startsWith(marker));
  const start = lines.findIndex((line, i) => i > at && line.startsWith("|"));
  if (at === -1 || start === -1) throw new Error(`THIRD_PARTY_NOTICES.md has no table after "${marker}"`);
  const rows: string[][] = [];
  for (let i = start + 2; i < lines.length && lines[i].startsWith("|"); i++) {
    rows.push(lines[i].split("|").slice(1, -1).map((cell) => cell.trim()));
  }
  return rows;
}

/** npm packages bundled into the window. */
export const PACKAGES: Component[] = tableAfter("The app's window also runs JavaScript").map(
  ([name, version, , licence]) => ({
    name,
    version,
    licence,
    url: `https://www.npmjs.com/package/${name}/v/${version}`,
  }),
);

/** Rust crates linked into the app. */
export const CRATES: Component[] = tableAfter("### The desktop app (OpenLoop.app)").map(
  ([name, version, , licence]) => ({ name, version, licence, url: `https://crates.io/crates/${name}/${version}` }),
);

/** The 3D model's credit, word for word as its licence asks. */
export const MODEL_CREDIT: string = (() => {
  const line = notices.split("\n").find((l) => l.startsWith("> This work is based on"));
  if (!line) throw new Error("THIRD_PARTY_NOTICES.md has no credit for the 3D model");
  return line.slice(2).trim();
})();
