// The first visit downloads index.html's script and what it preloads. This fails the build when that grows past its budget,
// so a new heavy import is noticed when it is made, not months later.
import { readFile } from "node:fs/promises";
import { gzipSync } from "node:zlib";

const BUDGET_KB = Number(process.env.FIRST_LOAD_KB ?? 0);
const dist = new URL("../out/", import.meta.url);
const html = await readFile(new URL("index.html", dist), "utf8");
const files = [...html.matchAll(/<(?:script[^>]+src|link[^>]+rel="modulepreload"[^>]+href)="\/?([^"]+\.js)"/g)].map((m) => m[1]);
if (!files.length) throw new Error("index.html names no scripts");
let total = 0;
for (const file of files) total += gzipSync(await readFile(new URL(file, dist))).length;
const kb = total / 1024;
console.log(`first load: ${kb.toFixed(1)} KB gzip of JavaScript in ${files.length} files (budget ${BUDGET_KB} KB)`);
if (!(BUDGET_KB > 0) || kb > BUDGET_KB) process.exit(1);
