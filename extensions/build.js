// Turns each extension's main.ts into the main.js that Lamhix runs and brings along.
// `--check` only says whether they are up to date, so that what is reviewed (main.ts) is
// what people get.
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { build } from "esbuild";

const check = process.argv.includes("--check");
let stale = 0;
for (const { name: id } of readdirSync(".", { withFileTypes: true }).filter((e) => e.isDirectory())) {
  if (!existsSync(`${id}/main.ts`)) continue;
  const { outputFiles } = await build({
    entryPoints: [`${id}/main.ts`],
    bundle: true,
    format: "esm",
    target: "es2023",
    charset: "utf8",
    banner: { js: "// Made from main.ts by `npm run build`: change that one." },
    write: false,
  });
  const made = outputFiles[0].text;
  const file = `${id}/main.js`;
  const old = existsSync(file) ? readFileSync(file, "utf8").replaceAll("\r\n", "\n") : "";
  if (old === made) continue;
  stale++;
  console.log(check ? `${file} is not what main.ts makes: run npm run build` : `made ${file}`);
  if (!check) writeFileSync(file, made);
}
if (check && stale) process.exit(1);
