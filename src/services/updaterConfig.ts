const TRUSTED_UPDATE_DOWNLOAD_PREFIX = "/180sans/roco-cal/releases/download/";

export function isTrustedUpdateDownloadUrl(value: string) {
  try {
    const url = new URL(value);
    return (
      url.protocol === "https:" &&
      url.hostname === "github.com" &&
      url.port === "" &&
      url.username === "" &&
      url.password === "" &&
      url.pathname.startsWith(TRUSTED_UPDATE_DOWNLOAD_PREFIX) &&
      url.pathname.length > TRUSTED_UPDATE_DOWNLOAD_PREFIX.length
    );
  } catch {
    return false;
  }
}

export const UPDATE_MANIFEST_URL = "https://raw.githubusercontent.com/180sans/roco-cal/main/updates/latest.json";
export const WINDOWS_UPDATE_PLATFORM = "windows-x86_64";

export type UpdateManifestInfo = {
  version: string;
  notes: string[];
  publishedAt: string;
  downloadUrl: string;
};

function noteLines(value: unknown): string[] {
  if (Array.isArray(value)) {
    return value.flatMap((item) => typeof item === "string" ? noteLines(item) : []);
  }
  if (typeof value !== "string") return [];
  return value
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter(Boolean);
}

export function getUpdateNotes(rawJson: Record<string, unknown>) {
  // The native updater only accepts `notes` as a string. `notes_list` keeps
  // published manifests compatible while still allowing itemized notes.
  const notesList = noteLines(rawJson.notes_list);
  return notesList.length ? notesList : noteLines(rawJson.notes);
}

export function getUpdateDownloadUrl(rawJson: Record<string, unknown>) {
  const platforms = rawJson.platforms;
  if (!platforms || typeof platforms !== "object" || Array.isArray(platforms)) return "";

  const platform = (platforms as Record<string, unknown>)[WINDOWS_UPDATE_PLATFORM];
  if (!platform || typeof platform !== "object" || Array.isArray(platform)) return "";

  const url = (platform as Record<string, unknown>).url;
  return typeof url === "string" ? url : "";
}

export function getUpdateManifestInfo(rawJson: Record<string, unknown>): UpdateManifestInfo {
  return {
    version: typeof rawJson.version === "string" ? rawJson.version : "",
    notes: getUpdateNotes(rawJson),
    publishedAt: typeof rawJson.pub_date === "string" ? rawJson.pub_date : "",
    downloadUrl: getUpdateDownloadUrl(rawJson),
  };
}

export async function fetchUpdateManifest() {
  const response = await fetch(UPDATE_MANIFEST_URL, {
    cache: "no-store",
    headers: { Accept: "application/json" },
  });
  if (!response.ok) throw new Error(`更新信息请求失败：HTTP ${response.status}`);

  const rawJson: unknown = await response.json();
  if (!rawJson || typeof rawJson !== "object" || Array.isArray(rawJson)) {
    throw new Error("更新信息格式无效。");
  }
  return rawJson as Record<string, unknown>;
}
