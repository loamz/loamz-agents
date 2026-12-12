// Writes the licence texts of the libraries and fonts in the console into the built folder, so they are served with it.
import { execFileSync } from "node:child_process";
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const listed = JSON.parse(execFileSync("pnpm", ["licenses", "list", "--prod", "--json"], { encoding: "utf8" }));
const packages = Object.values(listed)
  .flat()
  .sort((a, b) => a.name.localeCompare(b.name));

const entries = packages.flatMap(({ name, license, paths }) =>
  paths.map((path) => {
    const files = readdirSync(path).filter((file) => /^(licen[cs]e|copying|notice)/i.test(file));
    const text = files.map((file) => readFileSync(join(path, file), "utf8").trim()).join("\n\n");
    return `${"=".repeat(80)}\n${name} (${license})\n\n${text}`;
  }),
);

writeFileSync("out/THIRD-PARTY-NOTICES.txt", `Third-party software in the Loamz Agents console.\n\n${entries.join("\n\n")}\n`);
