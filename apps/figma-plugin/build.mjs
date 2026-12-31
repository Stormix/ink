// Figma loads one script and one page, so the page carries its own script.
import { build } from "esbuild";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";

const file = (path) => fileURLToPath(new URL(path, import.meta.url));
const options = { bundle: true, format: "iife", target: "es2017", logLevel: "warning" };

await mkdir(file("dist"), { recursive: true });
await build({ ...options, entryPoints: [file("src/main.ts")], outfile: file("dist/main.js") });
const ui = await build({ ...options, entryPoints: [file("src/ui.ts")], write: false });
const page = await readFile(file("src/ui.html"), "utf8");
const script = ui.outputFiles[0].text.replaceAll("</script", "<\\/script");
await writeFile(file("dist/ui.html"), page.replace("<!-- script -->", () => `<script>${script}</script>`));
