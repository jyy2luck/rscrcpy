import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { cp, mkdir, mkdtemp, readFile, readdir, rename, rm, writeFile } from "node:fs/promises";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { Data, Format, NtExecutable, NtExecutableResource, Resource } from "resedit";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const cache = join(root, "src-tauri/target/tool-downloads");
const version = "v4.1";
const releaseUrl = `https://github.com/Genymobile/scrcpy/releases/download/${version}`;
const sourceUrl = `https://raw.githubusercontent.com/Genymobile/scrcpy/${version}/app/data`;
const releases = {
  "mac-arm64": [`scrcpy-macos-aarch64-${version}.tar.gz`, "20fd47c9014dd5e0fa77091f3cb7adbda8445a360c4584aeaa0150b5b3988ff3"],
  "mac-x64": [`scrcpy-macos-x86_64-${version}.tar.gz`, "ee2a7223bc8dbdc4f482db1134bcf441178dafb833492b71ca4c22090c58ce72"],
  "linux-x64": [`scrcpy-linux-x86_64-${version}.tar.gz`, "ad56ae8bfeedf41e824945c11dbf55fcb092b3e615b9b486f48a50e30d389635"],
  win: [`scrcpy-win64-${version}.zip`, "5b12172b3264b2889f4583ee64752ce832e29bc8b1089dca81093459697165db"],
};

function sha256(data) {
  return createHash("sha256").update(data).digest("hex");
}

async function download(name, expectedHash, work, baseUrl = releaseUrl) {
  const path = join(cache, name);
  const cached = await readFile(path).catch(error => {
    if (error.code !== "ENOENT") throw error;
  });
  if (cached && sha256(cached) === expectedHash) return path;

  console.log(`正在下载 ${name}…`);
  const response = await fetch(`${baseUrl}/${name}`, { signal: AbortSignal.timeout(300_000) });
  assert(response.ok, `下载 ${name} 失败（HTTP ${response.status}）。`);
  const data = Buffer.from(await response.arrayBuffer());
  assert.equal(sha256(data), expectedHash, `${name} 的 SHA-256 校验失败。`);
  const temporary = join(work, name);
  await writeFile(temporary, data);
  await rename(temporary, path);
  return path;
}

async function extractRelease(platform, work) {
  const [name, hash] = releases[platform];
  const archive = await download(name, hash, work);
  // GNU tar on Linux handles the tarballs, while Windows and macOS tar also handle ZIP.
  if (process.platform === "linux" && platform === "win") {
    execFileSync("unzip", ["-q", archive, "-d", work]);
  } else {
    execFileSync("tar", ["-xf", archive, "-C", work]);
  }
  return join(work, name.replace(/\.(zip|tar\.gz)$/, ""));
}

async function prepareLinuxArm64(tools, work) {
  // shortcut: use the native host's tools until upstream publishes Linux ARM64 archives.
  assert(process.platform === "linux" && process.arch === "arm64", "Linux ARM64 工具需要在 Linux ARM64 构建机上准备。");
  const output = execFileSync("scrcpy", ["--version"], { encoding: "utf8" });
  assert.equal(output.split(/\s+/)[1], version.slice(1), `Linux ARM64 需要在 PATH 上安装 scrcpy ${version.slice(1)}。`);
  for (const tool of ["adb", "scrcpy"]) {
    const source = execFileSync("sh", ["-c", 'command -v "$1"', "sh", tool], { encoding: "utf8" }).trim();
    await cp(source, join(tools, tool), { dereference: true });
  }
  const server = await download(`scrcpy-server-${version}`, "deacb991ed2509715160ffdc7907e47b4160eb30d1566217e9047fd5b8850cae", work);
  const disconnected = await download("disconnected.png", "e394873cd3e2cc3ab0cca6212b10ed2a8a0fad11a05675c8a9fa6f26f3ae12c0", work, sourceUrl);
  await cp(server, join(tools, "scrcpy-server"));
  await cp(disconnected, join(tools, "disconnected.png"));
}

function assertWindowsLayout(binary) {
  binary = Uint8Array.from(binary).buffer;
  const offset = Format.ImageDosHeader.from(binary).newHeaderAddress;
  const header = Format.ImageNtHeaders.from(binary, offset);
  const optional = header.optionalHeader;
  const table = offset + header.getSectionHeaderOffset();
  const sections = Format.ImageSectionHeaderArray.from(binary, header.fileHeader.numberOfSections, table);
  assert(table + sections.length * Format.ImageSectionHeaderArray.itemSize <= optional.sizeOfHeaders);
  const align = size => Math.ceil(size / optional.sectionAlignment) * optional.sectionAlignment;
  let address = align(optional.sizeOfHeaders);
  for (const section of sections) {
    assert.equal(section.virtualAddress, address, `${section.name} 的虚拟地址不连续或节表顺序错误。`);
    address += align(Math.max(section.virtualSize, section.sizeOfRawData));
    if (section.sizeOfRawData) {
      assert.equal(section.pointerToRawData % optional.fileAlignment, 0);
      assert.equal(section.sizeOfRawData % optional.fileAlignment, 0);
      assert(section.pointerToRawData >= optional.sizeOfHeaders);
      assert(section.pointerToRawData + section.sizeOfRawData <= binary.byteLength);
    }
  }
  assert.equal(optional.sizeOfImage, address, "PE 映像大小与节表不符。");
}

function readWindowsResources(executable) {
  const sections = executable.getAllSections();
  const index = sections.indexOf(executable.getSectionByEntry(Format.ImageDirectoryEntry.Resource));
  assert(index >= 0, "Windows scrcpy 缺少资源节。");
  // resedit cannot parse resources followed by MinGW debug sections.
  const following = sections.splice(index + 1);
  try { return NtExecutableResource.from(executable); }
  finally { sections.push(...following); }
}

function replaceWindowsIcon(binary, icon) {
  const source = Buffer.from(binary);
  const header = Format.ImageNtHeaders.from(source, Format.ImageDosHeader.from(source).newHeaderAddress).fileHeader;
  const symbols = { count: header.numberOfSymbols, offset: header.pointerToSymbolTable };
  // The resource editor rejects COFF symbols; restore their overlay offset after writing.
  header.numberOfSymbols = 0;
  const executable = NtExecutable.from(source);
  const resources = readWindowsResources(executable);
  const groups = Resource.IconGroupEntry.fromEntries(resources.entries);
  assert(groups.length, "Windows scrcpy 缺少图标资源。");
  const icons = Data.IconFile.from(icon).icons.map(item => item.data);
  for (const group of groups)
    Resource.IconGroupEntry.replaceIconsForResource(resources.entries, group.id, group.lang, icons);
  // Keep the old address range mapped: Windows rejects gaps between PE sections.
  const padding = executable.getSectionByEntry(Format.ImageDirectoryEntry.Resource);
  executable.setSectionByEntry(Format.ImageDirectoryEntry.Resource, null);
  padding.info.name = ".rpad";
  padding.data = new ArrayBuffer(padding.info.sizeOfRawData);
  executable.getAllSections().push(padding);
  executable.getAllSections().sort((a, b) => a.info.virtualAddress - b.info.virtualAddress);
  resources.outputResource(executable);
  const length = executable.generate().byteLength;
  const updated = executable.newHeader.fileHeader;
  updated.numberOfSymbols = symbols.count;
  if (symbols.offset) updated.pointerToSymbolTable = symbols.offset + length - source.length;
  const result = Buffer.from(executable.generate());
  assertWindowsLayout(result);
  return result;
}

export function platformDirectory(platform, arch) {
  const name = { darwin: "mac", linux: "linux", win32: "win" }[platform];
  if (!name || !["x64", "arm64"].includes(arch)) {
    throw new Error(`不支持的平台：${platform}/${arch}`);
  }
  if (platform === "win32" && arch !== "x64") {
    throw new Error("需要选择 Windows x64 构建目标。");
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

async function selfTest(work) {
  assert.equal(platformDirectory("darwin", "arm64"), "mac-arm64");
  assert.equal(platformDirectory("linux", "x64"), "linux-x64");
  assert.equal(platformDirectory("linux", "arm64"), "linux-arm64");
  assert.equal(platformDirectory("win32", "x64"), "win");
  assert.throws(() => platformDirectory("win32", "arm64"));
  assert.throws(() => platformDirectory("freebsd", "x64"));
  assert.equal(targetDirectory("x86_64-pc-windows-msvc"), "win");
  assert.equal(targetDirectory("aarch64-apple-darwin"), "mac-arm64");
  assert.equal(targetDirectory("x86_64-unknown-linux-gnu"), "linux-x64");
  assert.equal(targetDirectory("aarch64-unknown-linux-gnu"), "linux-arm64");
  assert.throws(() => targetDirectory("aarch64-pc-windows-msvc"));
  assert.throws(() => targetDirectory("x86_64-unknown-freebsd"));
  const original = await readFile(join(await extractRelease("win", work), "scrcpy.exe"));
  const icon = await readFile(join(root, "src-tauri/icons/mirror.ico"));
  const branded = replaceWindowsIcon(original, icon);
  assertWindowsLayout(original);
  assertWindowsLayout(branded);
  const malformed = Uint8Array.from(branded).buffer;
  const offset = Format.ImageDosHeader.from(malformed).newHeaderAddress;
  const header = Format.ImageNtHeaders.from(malformed, offset);
  const sections = Format.ImageSectionHeaderArray.from(malformed, header.fileHeader.numberOfSections, offset + header.getSectionHeaderOffset());
  const first = sections.get(0), second = sections.get(1);
  sections.set(0, { ...first, virtualAddress: first.virtualAddress + header.optionalHeader.sectionAlignment });
  assert.throws(() => assertWindowsLayout(Buffer.from(malformed)), /虚拟地址/);
  sections.set(0, second);
  sections.set(1, first);
  assert.throws(() => assertWindowsLayout(Buffer.from(malformed)), /虚拟地址/);
  const parse = binary => {
    const copy = Buffer.from(binary);
    Format.ImageNtHeaders.from(copy, Format.ImageDosHeader.from(copy).newHeaderAddress).fileHeader.numberOfSymbols = 0;
    return NtExecutable.from(copy);
  };
  const before = parse(original), after = parse(branded);
  const codeSections = executable => executable.getAllSections().filter(s => ![".rsrc", ".rpad"].includes(s.info.name)).map(s => ({ name: s.info.name, address: s.info.virtualAddress, data: s.data }));
  assert.deepEqual(codeSections(after), codeSections(before), "图标替换不能改变代码、导入或其他节。");
  assert.equal(after.newHeader.optionalHeader.addressOfEntryPoint, before.newHeader.optionalHeader.addressOfEntryPoint);
  const resources = readWindowsResources(after).entries;
  const expected = Data.IconFile.from(icon).icons.map(item => item.data);
  const pixels = icons => icons.map(item => ({ width: item.width || 256, height: item.height || 256, data: item.bin }));
  for (const group of Resource.IconGroupEntry.fromEntries(resources))
    assert.deepEqual(pixels(group.getIconItemsFromEntries(resources)), pixels(expected));
  const oldHeader = Format.ImageNtHeaders.from(original, Format.ImageDosHeader.from(original).newHeaderAddress).fileHeader;
  const newHeader = Format.ImageNtHeaders.from(branded, Format.ImageDosHeader.from(branded).newHeaderAddress).fileHeader;
  assert.equal(newHeader.numberOfSymbols, oldHeader.numberOfSymbols);
  assert.deepEqual(branded.subarray(newHeader.pointerToSymbolTable), original.subarray(oldHeader.pointerToSymbolTable));
  const otherResources = executable => readWindowsResources(executable).entries.filter(e => e.type !== 3 && e.type !== 14);
  assert.deepEqual(otherResources(after), otherResources(before));
  const padding = after.getAllSections().find(s => s.info.name === ".rpad");
  const oldResource = before.getSectionByEntry(Format.ImageDirectoryEntry.Resource);
  assert.equal(padding.info.virtualAddress, oldResource.info.virtualAddress);
  assert.equal(padding.info.virtualSize, oldResource.info.virtualSize);
  assert(new Uint8Array(padding.data).every(byte => byte === 0));
  console.log("工具平台与 Windows 内嵌图标检查通过：PE 节表连续，图标匹配，代码、其他资源和调试符号不变。");
}

async function prepareTools(work) {
  const platform = process.env.TAURI_ENV_TARGET_TRIPLE
    ? targetDirectory(process.env.TAURI_ENV_TARGET_TRIPLE)
    : platformDirectory(process.platform, process.arch);
  const destination = join(root, "src-tauri/resources/tools");
  const tools = join(work, "tools");
  await mkdir(tools);
  if (platform === "linux-arm64") {
    await prepareLinuxArm64(tools, work);
  } else {
    const source = await extractRelease(platform, work);
    const suffix = platform === "win" ? ".exe" : "";
    const required = [`adb${suffix}`, `scrcpy${suffix}`, "scrcpy-server", "disconnected.png"];
    const support = (await readdir(source)).filter(name => /\.dll$|^LICENSE(\.txt)?$/i.test(name));
    for (const name of [...required, ...support]) {
      await cp(join(source, name), join(tools, name));
    }
  }
  await cp(join(root, "src-tauri/icons/mirror.png"), join(tools, "scrcpy.png"));
  if (platform === "win") {
    const path = join(tools, "scrcpy.exe");
    const binary = await readFile(path);
    const icon = await readFile(join(root, "src-tauri/icons/mirror.ico"));
    await writeFile(path, replaceWindowsIcon(binary, icon));
  }
  if (process.platform === "darwin" && platform.startsWith("mac-")) {
    execFileSync("bash", [join(root, "scripts/prepare-mirror-macos.sh")], { stdio: "inherit" });
  }
  await mkdir(dirname(destination), { recursive: true });
  await rm(destination, { recursive: true, force: true });
  await rename(tools, destination);
  console.log(`已准备 ${platform} 的 adb / scrcpy 工具。`);
}

await mkdir(cache, { recursive: true });
const work = await mkdtemp(join(cache, "prepare-"));
try {
  if (process.argv.includes("--self-test")) await selfTest(work);
  else await prepareTools(work);
} finally {
  await rm(work, { recursive: true, force: true });
}
