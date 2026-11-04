import assert from "node:assert/strict";
import { cp, mkdir, readFile, readdir, rm, stat, writeFile } from "node:fs/promises";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { Data, Format, NtExecutable, NtExecutableResource, Resource } from "resedit";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const extra = join(root, "../escrcpy/desktop/electron/resources/extra");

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
  const original = await readFile(join(extra, "win/scrcpy/scrcpy.exe"));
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
} else {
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
  for (const file of ["scrcpy-server", "disconnected.png"]) {
    await cp(join(extra, "common/scrcpy", file), join(destination, file));
  }
  await cp(join(root, "src-tauri/icons/mirror.png"), join(destination, "scrcpy.png"));
  if (platform === "win") {
    const binary = await readFile(join(destination, "scrcpy.exe"));
    const icon = await readFile(join(root, "src-tauri/icons/mirror.ico"));
    await writeFile(join(destination, "scrcpy.exe"), replaceWindowsIcon(binary, icon));
  }
  console.log(`已准备 ${platform} 的 adb / scrcpy 工具。`);
}
