import { diagnostic, startFrontendDiagnostics } from "./services/diagnostics";
import { useLatestRequest } from "./services/useLatestRequest";
import { useState, type PointerEvent as ReactPointerEvent, useCallback, useEffect, useMemo, useRef } from "react";
import { type AppState } from "./services/desktopTypes";
import { getVersion } from "@tauri-apps/api/app";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { desktopApi } from "./services/desktopApi";
import { listen } from "@tauri-apps/api/event";
import { check, type Update } from "@tauri-apps/plugin-updater";
import { openUrl } from "@tauri-apps/plugin-opener";
import { WEATHER_OPTIONS } from "./domain/constants";
import { type UiTokenValues, uiTokenStyleFromValues, uiTokenStyle } from "./features/settings/uiTokens";
import { asError } from "./shared/errors";
import { normalizePetIconName, MegaPetIconContext } from "./components/common/EntityLabel";
import { UpdateNoteText } from "./components/common/UpdateNoteText";
import { TeamBattlePage } from "./features/battle/TeamBattlePage";
import { PresetManagerPage } from "./features/presets/PresetManagerPage";
import { InterfaceSettingsPage } from "./features/settings/InterfaceSettingsPage";
import { fetchUpdateManifest, getUpdateManifestInfo, isTrustedUpdateDownloadUrl, type UpdateManifestInfo } from "./services/updaterConfig";
import updateHistoryData from "./update-history.json";

function App() {
  useEffect(startFrontendDiagnostics, []);
  const appRequests = useLatestRequest();
  const [tab, setTab] = useState<"team" | "presets" | "settings">("team");
  const [appVersion, setAppVersion] = useState("");
  const [versionHistoryOpen, setVersionHistoryOpen] = useState(false);
  const [weather, setWeather] = useState<(typeof WEATHER_OPTIONS)[number]["value"]>("none");
  const [data, setData] = useState<AppState | null>(null);
  const [error, setError] = useState("");
  const [previewUiTokens, setPreviewUiTokens] = useState<UiTokenValues | null>(null);
  const [overlayAttached, setOverlayAttached] = useState(false);
  const [teamDisplayMode, setTeamDisplayMode] = useState<"normal" | "plugin">("plugin");
  const [fullscreenEnabled, setFullscreenEnabled] = useState(false);
  const [availableUpdate, setAvailableUpdate] = useState<Update | null>(null);
  const [latestRelease, setLatestRelease] = useState<UpdateManifestInfo | null>(null);
  const [updateDialogOpen, setUpdateDialogOpen] = useState(false);
  const [checkingForUpdate, setCheckingForUpdate] = useState(false);
  const [installingUpdate, setInstallingUpdate] = useState(false);
  const [updateProgress, setUpdateProgress] = useState<number | null>(null);
  const [updateError, setUpdateError] = useState("");
  const updateCheckInFlight = useRef(false);
  const startupUpdateCheckHandled = useRef(false);

  useEffect(() => {
    void getVersion()
      .then(setAppVersion)
      .catch((err) => diagnostic("app.version_read_failed", { error: String(err).slice(0, 2000) }));
  }, []);

  const checkForUpdate = useCallback(async (manual = false) => {
    if (import.meta.env.DEV) {
      if (manual) {
        setLatestRelease(null);
        setUpdateError("当前是源码开发模式，不参与在线更新。正式安装版可以检测、下载并安装更新。");
        setUpdateDialogOpen(true);
      }
      return;
    }
    if (updateCheckInFlight.current) {
      if (manual) {
        setUpdateError("正在检测新版本，请稍候。");
        setUpdateDialogOpen(true);
      }
      return;
    }
    updateCheckInFlight.current = true;
    if (manual) {
      setCheckingForUpdate(true);
      setLatestRelease(null);
      setUpdateError("");
      setUpdateProgress(null);
      setAvailableUpdate((current) => {
        if (current) void current.close().catch(() => undefined);
        return null;
      });
      setUpdateDialogOpen(true);
    }
    try {
      if (manual) setLatestRelease(getUpdateManifestInfo(await fetchUpdateManifest()));
      const update = await check();
      if (!update) return;
      if (!manual) setLatestRelease(getUpdateManifestInfo(update.rawJson));
      setInstallingUpdate(false);
      setUpdateProgress(null);
      setUpdateError("");
      setAvailableUpdate((current) => {
        if (current && current !== update) void current.close().catch(() => undefined);
        return update;
      });
      setUpdateDialogOpen(true);
    } catch (err) {
      diagnostic("updater.check_failed", { error: String(err).slice(0, 2000) });
      if (manual) {
        setUpdateError(asError(err));
        setUpdateDialogOpen(true);
      }
    } finally {
      updateCheckInFlight.current = false;
      if (manual) setCheckingForUpdate(false);
    }
  }, []);

  function manualCheckForUpdate() {
    if (data?.configs.network?.check_updates_on_startup === false) {
      setLatestRelease(null);
      setUpdateError("更新网络已关闭。请先到“界面配置 → 网络”开启“启动时检查新版本”。");
      setUpdateDialogOpen(true);
      return;
    }
    void checkForUpdate(true);
  }

  async function openUpdateDownload() {
    const url = latestRelease?.downloadUrl;
    if (!url) return;
    if (!isTrustedUpdateDownloadUrl(url)) {
      setUpdateError("下载地址不是可信的 GitHub Release 地址，已阻止打开。");
      return;
    }
    try {
      await openUrl(url);
    } catch (err) {
      setUpdateError(`打开下载地址失败：${asError(err)}`);
    }
  }

  async function installUpdate() {
    if (!availableUpdate || installingUpdate) return;
    setInstallingUpdate(true);
    setUpdateError("");
    setUpdateProgress(null);
    let contentLength = 0;
    let downloaded = 0;
    try {
      await availableUpdate.downloadAndInstall((event) => {
        if (event.event === "Started") {
          contentLength = event.data.contentLength ?? 0;
          downloaded = 0;
          setUpdateProgress(contentLength > 0 ? 0 : null);
        } else if (event.event === "Progress") {
          downloaded += event.data.chunkLength;
          if (contentLength > 0) setUpdateProgress(Math.min(100, Math.round(downloaded / contentLength * 100)));
        } else {
          setUpdateProgress(100);
        }
      });
      setInstallingUpdate(false);
    } catch (err) {
      setInstallingUpdate(false);
      setUpdateError(asError(err));
      diagnostic("updater.install_failed", { error: String(err).slice(0, 2000) });
    }
  }

  function dismissUpdate() {
    if (installingUpdate || checkingForUpdate) return;
    const current = availableUpdate;
    setAvailableUpdate(null);
    setLatestRelease(null);
    setUpdateDialogOpen(false);
    setUpdateProgress(null);
    setUpdateError("");
    if (current) void current.close().catch(() => undefined);
  }

  async function toggleFullscreen() {
    try {
      // Detachment can restore native fullscreen state; query it instead of a stale toggle.
      const next = !await getCurrentWindow().isFullscreen();
      await getCurrentWindow().setFullscreen(next);
      setFullscreenEnabled(next);
    } catch (err) {
      setError(asError(err));
    }
  }

  function dragWindow(event: ReactPointerEvent<HTMLElement>) {
    if ((event.target as HTMLElement).closest("button, input, select, textarea, a")) return;
    void getCurrentWindow().startDragging().catch((err) => setError(asError(err)));
  }

  async function load() {
    const request = appRequests.start();
    setError("");
    try {
      const nextData = await desktopApi.appState();
      if (!request.isCurrent()) return;
      setData(nextData);
      setTeamDisplayMode(nextData.configs.team_layout?.display_mode === "normal" ? "normal" : "plugin");
      setPreviewUiTokens(null);
    } catch (err) {
      if (!request.isCurrent()) return;
      setError(asError(err));
    }
  }

  useEffect(() => {
    void load();
  }, []);

  useEffect(() => {
    if (!data || startupUpdateCheckHandled.current) return;
    startupUpdateCheckHandled.current = true;
    if (data.configs.network?.check_updates_on_startup !== false) void checkForUpdate();
  }, [data, checkForUpdate]);

  useEffect(() => {
    document.documentElement.classList.toggle("overlay-attached", overlayAttached);
    return () => document.documentElement.classList.remove("overlay-attached");
  }, [overlayAttached]);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    void listen<boolean>("overlay-attachment-change", ({ payload }) => setOverlayAttached(payload))
      .then((stop) => { unlisten = stop; })
      .catch((err) => setError(asError(err)));
    return () => unlisten?.();
  }, []);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "F11") return;
      event.preventDefault();
      void toggleFullscreen();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [fullscreenEnabled]);

  const teamConfigs = data && previewUiTokens
    ? { ...data.configs, ui_tokens: { ...(data.configs.ui_tokens || {}), ...previewUiTokens } }
    : data?.configs;
  const megaPetIcons = useMemo(() => new Set((data?.pets || [])
    .filter((pet) => pet.evolutionStage === "mega")
    .flatMap((pet) => [pet.label, `${pet.id}${pet.name}`, pet.name].map(normalizePetIconName))), [data?.pets]);
  const currentVersionHistory = updateHistoryData.versions.find((entry) => entry.version === appVersion);
  const historicalVersionHistory = updateHistoryData.versions.filter((entry) => entry.version !== appVersion);
  const updateDownloadUrl = latestRelease?.downloadUrl || "";
  const updateNotes = latestRelease?.notes || [];
  const latestVersion = latestRelease?.version || availableUpdate?.version || "";
  const runningVersion = availableUpdate?.currentVersion || appVersion;

  return (
    <MegaPetIconContext.Provider value={megaPetIcons}>
    <main className={`${tab === "presets" ? "app-shell preset-shell" : "app-shell"}${overlayAttached ? " overlay-attached" : ""}`} style={data ? (previewUiTokens ? uiTokenStyleFromValues(previewUiTokens) : uiTokenStyle(data.configs)) : undefined}>
      <header className="app-header overlay-header" onPointerDown={dragWindow}>
        <div className="app-header-left">
          <button className="app-version-button" title="查看版本更新记录" onClick={() => setVersionHistoryOpen(true)}>v{appVersion || "…"}</button>
          <button
            className="app-version-button app-update-check-button"
            disabled={checkingForUpdate}
            title={data?.configs.network?.check_updates_on_startup === false ? "更新网络已关闭" : "检测最新版本和更新内容"}
            onClick={manualCheckForUpdate}
          >
            {checkingForUpdate ? "检测中…" : "检测新版本"}
          </button>
          {tab === "team" && teamDisplayMode !== "plugin" ? <section className="weather-panel">
              <label>
                <span className="ui-field-title">天气</span>
                <select value={weather} onChange={(event) => setWeather(event.target.value as (typeof WEATHER_OPTIONS)[number]["value"])}>
                  {WEATHER_OPTIONS.map((option) => <option key={option.value} value={option.value}>{option.label}</option>)}
                </select>
              </label>
            </section>
          : null}
        </div>
        <nav className="tabs">
          <button className={tab === "team" ? "active" : ""} onClick={() => setTab("team")}>队伍面板</button>
          <button className={tab === "presets" ? "active" : ""} onClick={() => setTab("presets")}>精灵保存</button>
          <button className={tab === "settings" ? "active" : ""} onClick={() => setTab("settings")}>界面配置</button>
          <button onClick={() => void load()}>刷新</button>
        </nav>
      </header>
      {error ? <div className="error-banner">{error}</div> : null}
      {data ? (
        <>
          <div className="battle-view" hidden={tab !== "team"}>
            <TeamBattlePage
              presets={data.presets}
              pets={data.pets}
              elements={data.elements}
              configs={teamConfigs || data.configs}
              burstEffects={data.burstEffects}
              weather={weather}
              onWeatherChange={setWeather}
              onPresetsChanged={(presets) => setData((current) => current ? { ...current, presets } : current)}
              onConfigsChanged={(configs) => setData((current) => current ? { ...current, configs } : current)}
              onOverlayAttachmentChange={setOverlayAttached}
              onDisplayModeChange={setTeamDisplayMode}
            />
          </div>
          <div className="battle-view" hidden={tab !== "presets"}>
            <PresetManagerPage
              presets={data.presets}
              pets={data.pets}
              elements={data.elements}
              configs={data.configs}
              onPresetsChanged={(presets) => setData((current) => current ? { ...current, presets } : current)}
              onConfigsChanged={(configs) => setData((current) => current ? { ...current, configs } : current)}
            />
          </div>
          <div className="battle-view" hidden={tab !== "settings"}>
            <InterfaceSettingsPage configs={data.configs} onConfigsChanged={(configs) => setData((current) => current ? { ...current, configs } : current)} onPreviewValues={setPreviewUiTokens} onCheckForUpdates={() => { void checkForUpdate(); }} burstEffects={data.burstEffects} />
          </div>
        </>
      ) : (
        <section className="loading-panel">正在读取 Python 核心和 JSON 数据...</section>
      )}
    </main>
    {updateDialogOpen ? (
      <div data-overlay-control className="modal-backdrop update-backdrop" onMouseDown={(event) => { if (event.target === event.currentTarget) dismissUpdate(); }}>
        <section className="team-code-modal update-modal" role="dialog" aria-modal="true" aria-labelledby="update-modal-title">
          <header>
            <h2 id="update-modal-title">{checkingForUpdate ? "正在检测新版本" : availableUpdate ? "发现新版本" : "版本公告"}</h2>
            <button className="compact-button" disabled={installingUpdate || checkingForUpdate} onClick={dismissUpdate}>关闭</button>
          </header>
          <p className="update-version">
            当前版本 v{runningVersion || "…"}{latestVersion ? ` → 最新版本 v${latestVersion}` : ""}
          </p>
          {latestRelease?.publishedAt ? <p className="update-pub-date">发布时间：{latestRelease.publishedAt}</p> : null}
          {!checkingForUpdate && latestRelease && !availableUpdate && !updateError ? <p className="update-current-status">当前已是最新版本。</p> : null}
          {latestRelease ? <p className="update-download-url"><strong>下载地址</strong><span>{updateDownloadUrl || "latest.json 未提供 Windows 更新包地址。"}</span></p> : null}
          {updateNotes.length ? (
            <div className="update-notes"><ul>{updateNotes.map((note, index) => <li key={index}><UpdateNoteText text={note} /></li>)}</ul></div>
          ) : availableUpdate?.body?.trim() ? (
            <div className="update-notes"><UpdateNoteText text={availableUpdate.body.trim()} /></div>
          ) : checkingForUpdate ? null : (
            <div className="update-notes">本次更新暂无说明。</div>
          )}
          {installingUpdate ? (
            <div className="update-progress-area">
              <p>{updateProgress === 100 ? "下载完成，正在启动安装程序…" : updateProgress === null ? "正在下载更新…" : `正在下载更新… ${updateProgress}%`}</p>
              <div className="update-progress-track"><span style={{ width: `${updateProgress ?? 8}%` }} /></div>
            </div>
          ) : null}
          {updateError ? <p className="error-text">更新提示：{updateError}</p> : null}
          <div className="team-code-actions">
            {availableUpdate && !checkingForUpdate ? <button className="compact-button" disabled={installingUpdate} onClick={() => void installUpdate()}>{installingUpdate ? "正在更新…" : "下载并安装"}</button> : null}
            {updateDownloadUrl && !checkingForUpdate ? <button className="compact-button" disabled={installingUpdate} onClick={() => void openUpdateDownload()}>{availableUpdate ? "手动下载安装包" : "重新下载安装包"}</button> : null}
            <button className="compact-button" disabled={installingUpdate || checkingForUpdate} onClick={dismissUpdate}>关闭</button>
          </div>
        </section>
      </div>
    ) : null}
    {versionHistoryOpen ? (
      <div data-overlay-control className="modal-backdrop update-backdrop version-history-backdrop" onMouseDown={(event) => { if (event.target === event.currentTarget) setVersionHistoryOpen(false); }}>
        <section className="team-code-modal version-history-modal" role="dialog" aria-modal="true" aria-labelledby="version-history-title">
          <header>
            <h2 id="version-history-title">版本更新记录</h2>
            <button className="compact-button" onClick={() => setVersionHistoryOpen(false)}>关闭</button>
          </header>
          <p className="update-version">当前运行版本 v{appVersion || "…"}</p>
          <section className="version-history-section version-history-current">
            <h3>当前版本更新内容</h3>
            {currentVersionHistory ? <ul>{currentVersionHistory.notes.map((note, index) => <li key={index}><UpdateNoteText text={note} /></li>)}</ul> : <p>当前版本暂无更新说明。</p>}
          </section>
          <section className="version-history-section">
            <h3>历史版本</h3>
            {historicalVersionHistory.length ? <div className="version-history-list">
              {historicalVersionHistory.map((entry) => <article className="version-history-entry" key={entry.version}>
                <h4>v{entry.version}</h4>
                <ul>{entry.notes.map((note, index) => <li key={index}><UpdateNoteText text={note} /></li>)}</ul>
              </article>)}
            </div> : <p>暂无历史版本记录。</p>}
          </section>
        </section>
      </div>
    ) : null}
    </MegaPetIconContext.Provider>
  );
}

export default App;
