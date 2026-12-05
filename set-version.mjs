import { open, readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.dirname(fileURLToPath(import.meta.url));

async function readText(relativePath) {
  return readFile(path.join(root, relativePath), "utf8");
}

async function writeText(relativePath, content) {
  await writeFile(path.join(root, relativePath), content, "utf8");
}

async function assertWritable(relativePath) {
  try {
    const handle = await open(path.join(root, relativePath), "r+");
    await handle.close();
  } catch (error) {
    if (["EACCES", "EBUSY", "EPERM"].includes(error.code)) {
      throw new Error(`无法写入 ${relativePath}。请先关闭正在运行的 tauri dev / cargo 进程，再重试。`);
    }
    throw error;
  }
}

async function readJson(relativePath) {
  const content = await readText(relativePath);
  return { content, data: JSON.parse(content) };
}

function formatJson(content, data) {
  const eol = content.includes("\r\n") ? "\r\n" : "\n";
  return JSON.stringify(data, null, 2).replace(/\n/g, eol) + eol;
}

async function main() {
  const requestedVersion = process.argv[2];
  const historyFile = await readJson("src/update-history.json");
  const historyEntries = historyFile.data.versions;

  if (!Array.isArray(historyEntries) || historyEntries.length === 0) {
    throw new Error("src/update-history.json 中没有 versions 更新记录。");
  }

  const nextVersion = requestedVersion || historyEntries[0]?.version;
  if (!nextVersion) {
    throw new Error("没有找到要同步的版本号。用法: npm run version:set -- 0.5.4");
  }

  if (!/^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?(?:\+[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?$/.test(nextVersion)) {
    throw new Error(`版本号格式不正确: ${nextVersion}\n请使用 SemVer，例如 0.5.4 或 0.6.0-beta.1`);
  }

  const historyEntry = historyEntries.find((entry) => entry?.version === nextVersion);
  if (!historyEntry) {
    throw new Error(`src/update-history.json 中没有 ${nextVersion} 的更新记录。请先添加该版本和 notes，再运行同步。`);
  }

  const notes = Array.isArray(historyEntry.notes)
    ? historyEntry.notes.filter((note) => typeof note === "string" && note.trim()).map((note) => note.trim())
    : [];
  if (notes.length === 0) {
    throw new Error(`src/update-history.json 中 ${nextVersion} 的 notes 不能为空。`);
  }

  const writes = [];
  const changedFiles = [];

  const packageFile = await readJson("package.json");
  if (packageFile.data.version !== nextVersion) {
    packageFile.data.version = nextVersion;
    writes.push(["package.json", formatJson(packageFile.content, packageFile.data)]);
    changedFiles.push("package.json");
  }

  const lockFile = await readJson("package-lock.json");
  const npmLockVersionNeedsUpdate =
    lockFile.data.version !== nextVersion ||
    lockFile.data.packages?.[""]?.version !== nextVersion;
  if (npmLockVersionNeedsUpdate) {
    lockFile.data.version = nextVersion;
    if (lockFile.data.packages?.[""]) {
      lockFile.data.packages[""].version = nextVersion;
    }
    writes.push(["package-lock.json", formatJson(lockFile.content, lockFile.data)]);
    changedFiles.push("package-lock.json");
  }

  const cargoPath = "src-tauri/Cargo.toml";
  const cargoContent = await readText(cargoPath);
  const cargoVersionPattern = /(\[package\][\s\S]*?^version\s*=\s*")([^"]+)(")/m;
  const cargoVersionMatch = cargoContent.match(cargoVersionPattern);
  if (!cargoVersionMatch) {
    throw new Error("没有在 src-tauri/Cargo.toml 的 [package] 中找到 version");
  }
  if (cargoVersionMatch[2] !== nextVersion) {
    writes.push([
      cargoPath,
      cargoContent.replace(cargoVersionPattern, `$1${nextVersion}$3`),
    ]);
    changedFiles.push(cargoPath);
  }

  const cargoLockPath = "src-tauri/Cargo.lock";
  const cargoLockContent = await readText(cargoLockPath);
  const cargoLockVersionPattern = /(\[\[package\]\]\r?\nname = "rocodatebase"\r?\nversion = ")([^"]+)(")/;
  const cargoLockVersionMatch = cargoLockContent.match(cargoLockVersionPattern);
  if (!cargoLockVersionMatch) {
    throw new Error("没有在 src-tauri/Cargo.lock 中找到 rocodatebase 的 version");
  }
  if (cargoLockVersionMatch[2] !== nextVersion) {
    writes.push([
      cargoLockPath,
      cargoLockContent.replace(cargoLockVersionPattern, `$1${nextVersion}$3`),
    ]);
    changedFiles.push(cargoLockPath);
  }

  const latestFile = await readJson("updates/latest.json");
  const notesText = notes.join("\n");
  const latestNeedsUpdate =
    latestFile.data.version !== nextVersion ||
    latestFile.data.notes !== notesText ||
    JSON.stringify(latestFile.data.notes_list) !== JSON.stringify(notes);
  if (latestNeedsUpdate) {
    latestFile.data.version = nextVersion;
    latestFile.data.notes = notesText;
    latestFile.data.notes_list = notes;
    writes.push(["updates/latest.json", formatJson(latestFile.content, latestFile.data)]);
    changedFiles.push("updates/latest.json");
  }

  if (writes.length === 0) {
    console.log(`版本号和更新说明已经是 ${nextVersion}，无需修改。`);
    return;
  }

  for (const relativePath of changedFiles) {
    await assertWritable(relativePath);
  }

  for (const [relativePath, content] of writes) {
    await writeText(relativePath, content);
  }

  console.log(`已同步版本号和更新说明为 ${nextVersion}:`);
  for (const file of changedFiles) {
    console.log(`- ${file}`);
  }
  console.log("");
  console.log("更新说明来源: src/update-history.json");
  console.log("发布前还需将 updates/latest.json 的 signature、url、pub_date 更新为本次构建内容。");
}

main().catch((error) => {
  console.error(error instanceof Error ? error.message : String(error));
  process.exit(1);
});
