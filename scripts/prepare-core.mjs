import { createHash } from "node:crypto";
import { execFileSync } from "node:child_process";
import { chmodSync, mkdirSync, mkdtempSync, readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { gunzipSync } from "node:zlib";

// Digests of the compressed assets published by MetaCubeX/mihomo.
const version = "v1.19.36";
const targets = {
  "x86_64-apple-darwin": ["darwin-amd64-v1", "727873a0c8d978bee015dfd2c14d89dac65b8b8e64b4e9af269566d50800d527"],
  "aarch64-apple-darwin": ["darwin-arm64", "49ef7ee8877093f645c1c3b233af7846411591fca2c02c95e9626ae558536acb"],
  "x86_64-pc-windows-msvc": ["windows-amd64-v1", "a8d1ed596cf647bcc6075a4b277c75b5a11335e4c8d894efc3d663c412f99da1"],
  "aarch64-pc-windows-msvc": ["windows-arm64", "814bfafc43d5d5ddc51b7cf9d8c97f8a083a84b8ba9aab1a002d6ca4a69a96ed"],
  "x86_64-unknown-linux-gnu": ["linux-amd64-v1", "5777e4707c64d3b49767509e052783345353d676df04652c50ac4795526f2f0d"],
  "aarch64-unknown-linux-gnu": ["linux-arm64", "8ded8c0519e8c10cecdc0e41f1317e798c47947f7337c91a562600ab3ce60925"],
};
targets["x86_64-pc-windows-gnu"] = targets["x86_64-pc-windows-msvc"];
const target = process.argv[2] || process.env.TAURI_ENV_TARGET_TRIPLE ||
  execFileSync("rustc", ["-vV"], { encoding: "utf8" }).match(/^host: (.+)$/m)?.[1].trim();
if (!Object.hasOwn(targets, target)) throw new Error("暂不支持的目标平台 " + target);
const [platform, digest] = targets[target];
const windows = platform.startsWith("windows");
const archive = "mihomo-" + platform + "-" + version + (windows ? ".zip" : ".gz");
const dir = fileURLToPath(new URL("../src-tauri/binaries/", import.meta.url));
mkdirSync(dir, { recursive: true });
const tmp = mkdtempSync(join(dir, ".prepare-"));
const cached = join(dir, archive);
const sha256 = data => createHash("sha256").update(data).digest("hex");
try {
  let data;
  try { data = readFileSync(cached); } catch (error) { if (error.code !== "ENOENT") throw error; }
  if (!data || sha256(data) !== digest) {
    const url = "https://github.com/MetaCubeX/mihomo/releases/download/" + version + "/" + archive;
    execFileSync("curl", ["-fLsS", "--proto", "=https", "--retry", "2", "--max-time", "180", "-o", join(tmp, archive), url], { stdio: "inherit" });
    data = readFileSync(join(tmp, archive));
    if (sha256(data) !== digest) throw new Error("Mihomo SHA-256 校验失败");
    renameSync(join(tmp, archive), cached);
  }
  const binary = windows ? execFileSync(process.platform === "win32" ? "tar" : "unzip", process.platform === "win32" ? ["-xOf", cached, "*.exe"] : ["-p", cached, "*.exe"], { maxBuffer: 128 << 20 }) : gunzipSync(data);
  if (windows && binary.toString("ascii", 0, 2) !== "MZ") throw new Error("无效的 Windows 内核");
  const output = join(dir, "mihomo-" + target + (windows ? ".exe" : ""));
  writeFileSync(join(tmp, "mihomo"), binary);
  chmodSync(join(tmp, "mihomo"), 0o755);
  renameSync(join(tmp, "mihomo"), output);
  console.log("Mihomo", version, target);
} finally {
  rmSync(tmp, { recursive: true, force: true });
}
