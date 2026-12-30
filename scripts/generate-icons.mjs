import { execFileSync } from "node:child_process";
import { copyFileSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";

const cli = createRequire(import.meta.url).resolve("@tauri-apps/cli/tauri.js");
const svg = readFileSync("public/mark.svg", "utf8");
const symbol = svg.match(/<g id="monogram">[\s\S]*?<\/g>/)?.[0];
if (!symbol || !svg.includes('viewBox="0 0 128 128"')) {
  throw new Error("Expected a 128-unit mark with a monogram group");
}

// Allow room around the tile for the macOS Dock. Windows uses the full canvas.
const mac = svg
  .replace('viewBox="0 0 128 128"', 'viewBox="-11 -11 150 150"')
  .replace("</defs>", `<filter id="shadow" color-interpolation-filters="sRGB">
    <feDropShadow dx="0" dy="2" stdDeviation="2" flood-opacity=".26"/>
  </filter></defs>`)
  .replace('<path id="tile"', '<path id="tile" filter="url(#shadow)"');

// macOS tints the alpha mask. Center the bare K in a 22 pt menu bar image at 2x.
const template = `<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="12 9 110 110">
  ${symbol.replaceAll(/ fill="url\(#[\w-]+\)"/g, "")}
</svg>`;

const temp = mkdtempSync(join(tmpdir(), "kashton-icons-"));
function render(name, source, ...options) {
  const input = join(temp, name + ".svg");
  const output = join(temp, name);
  writeFileSync(input, source);
  execFileSync(process.execPath, [cli, "icon", input, "-o", output, ...options], { stdio: "pipe" });
  return output;
}

try {
  const desktop = render("desktop", svg);
  const dock = render("dock", mac);
  const tray = render("tray", template, "--png", "44");
  for (const name of readdirSync(desktop)) {
    if (/\.(png|ico)$/.test(name)) copyFileSync(join(desktop, name), join("src-tauri/icons", name));
  }
  copyFileSync(join(dock, "icon.icns"), "src-tauri/icons/icon.icns");
  copyFileSync(join(tray, "44x44.png"), "src-tauri/icons/tray-template.png");
  console.log("Generated Kashton desktop and tray icons.");
} finally {
  rmSync(temp, { recursive: true, force: true });
}
