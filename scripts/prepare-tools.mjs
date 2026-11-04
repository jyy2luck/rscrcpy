import assert from "node:assert/strict";
import { cp, mkdir, readdir, rm, stat } from "node:fs/promises";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

export function platformDirectory(platform, arch) {
  const name = { darwin: "mac", linux: "linux", win32: "win" }[platform];
  if (!name || !["x64", "arm64"].includes(arch)) {
    throw new Error(`不支持的平台：${platform}/${arch}`);
  }
  if (platform === "win32" && arch !== "x64") {
    throw new Error("参考仓库只提供 Windows x64 工具，请使用 x64 构建环境。");
  }
  return platform === "win32" ? name : `${name}-${arch}`;
}

export function targetDirectory(target) {
  const arch = { x86_64: "x64", aarch64: "arm64" }[target.split("-")[0]];
  const platform = target.includes("-windows-") ? "win32"
    : target.endsWith("-apple-darwin") ? "darwin"
    : target.includes("-linux-") ? "linux" : "";
  return platformDirectory(platform, arch);
}

if (process.argv.includes("--self-test")) {
  assert.equal(platformDirectory("darwin", "arm64"), "mac-arm64");
  assert.equal(platformDirectory("linux", "x64"), "linux-x64");
  assert.equal(platformDirectory("win32", "x64"), "win");
  assert.throws(() => platformDirectory("win32", "arm64"));
  assert.throws(() => platformDirectory("freebsd", "x64"));
  assert.equal(targetDirectory("x86_64-pc-windows-msvc"), "win");
  assert.equal(targetDirectory("aarch64-apple-darwin"), "mac-arm64");
  assert.equal(targetDirectory("x86_64-unknown-linux-gnu"), "linux-x64");
  assert.throws(() => targetDirectory("aarch64-pc-windows-msvc"));
  assert.throws(() => targetDirectory("x86_64-unknown-freebsd"));
  console.log("工具平台映射检查通过。");
} else {
  const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
  const extra = join(root, "../escrcpy/desktop/electron/resources/extra");
  const platform = process.env.TAURI_ENV_TARGET_TRIPLE
    ? targetDirectory(process.env.TAURI_ENV_TARGET_TRIPLE)
    : platformDirectory(process.platform, process.arch);
  const source = join(extra, platform, "scrcpy");
  const destination = join(root, "src-tauri/resources/tools");
  const files = (await readdir(source)).filter(
    (name) => !/^fastboot(?:\.exe)?$/.test(name),
  );
  const executable = platform === "win" ? ".exe" : "";
  for (const required of [`adb${executable}`, `scrcpy${executable}`]) {
    assert(
      (await stat(join(source, required))).isFile(),
      `缺少工具：${required}`,
    );
  }
  await rm(destination, { recursive: true, force: true });
  await mkdir(destination, { recursive: true });
  for (const file of files)
    await cp(join(source, file), join(destination, file));
  for (const file of ["scrcpy-server", "scrcpy.png", "disconnected.png"]) {
    await cp(join(extra, "common/scrcpy", file), join(destination, file));
  }
  console.log(`已准备 ${platform} 的 adb / scrcpy 工具。`);
}
