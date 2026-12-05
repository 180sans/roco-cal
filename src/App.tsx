import { diagnostic, startFrontendDiagnostics } from "./services/diagnostics";
import { useLatestRequest } from "./services/useLatestRequest";
import { useState, type PointerEvent as ReactPointerEvent, useCallback, useEffect, useMemo, useRef } from "react";
import { type AppState } from "./services/desktopTypes";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { desktopApi } from "./services/desktopApi";
import { listen } from "@tauri-apps/api/event";
import { check, type Update } from "@tauri-apps/plugin-updater";
import { WEATHER_OPTIONS } from "./domain/constants";
import { type UiTokenValues, uiTokenStyleFromValues, uiTokenStyle } from "./features/settings/uiTokens";
import { asError } from "./shared/errors";
import { normalizePetIconName, MegaPetIconContext } from "./components/common/EntityLabel";
import { TeamBattlePage } from "./features/battle/TeamBattlePage";
import { PresetManagerPage } from "./features/presets/PresetManagerPage";
import { InterfaceSettingsPage } from "./features/settings/InterfaceSettingsPage";

function App() {
  useEffect(startFrontendDiagnostics, []);
  const appRequests = useLatestRequest();
  const [tab, setTab] = useState<"team" | "presets" | "settings">("team");
  const [weather, setWeather] = useState<(typeof WEATHER_OPTIONS)[number]["value"]>("none");
  const [data, setData] = useState<AppState | null>(null);
  const [error, setError] = useState("");
  const [previewUiTokens, setPreviewUiTokens] = useState<UiTokenValues | null>(null);
  const [overlayAttached, setOverlayAttached] = useState(false);
  const [teamDisplayMode, setTeamDisplayMode] = useState<"normal" | "plugin">("plugin");
  const [fullscreenEnabled, setFullscreenEnabled] = useState(false);
  const [availableUpdate, setAvailableUpdate] = useState<Update | null>(null);
  const [installingUpdate, setInstallingUpdate] = useState(false);
  const [updateProgress, setUpdateProgress] = useState<number | null>(null);
  const [updateError, setUpdateError] = useState("");
  const updateCheckInFlight = useRef(false);
  const startupUpdateCheckHandled = useRef(false);

  const checkForUpdate = useCallback(async () => {
    if (import.meta.env.DEV || updateCheckInFlight.current) return;
    updateCheckInFlight.current = true;
    try {
      const update = await check();
      if (!update) return;
      setInstallingUpdate(false);
      setUpdateProgress(null);
      setUpdateError("");
      setAvailableUpdate((current) => {
        if (current && current !== update) void current.close().catch(() => undefined);
        return update;
      });
    } catch (err) {
      diagnostic("updater.check_failed", { error: String(err).slice(0, 2000) });
    } finally {
      updateCheckInFlight.current = false;
    }
  }, []);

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
    if (installingUpdate) return;
    const current = availableUpdate;
    setAvailableUpdate(null);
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

  return (
    <MegaPetIconContext.Provider value={megaPetIcons}>
    <main className={`${tab === "presets" ? "app-shell preset-shell" : "app-shell"}${overlayAttached ? " overlay-attached" : ""}`} style={data ? (previewUiTokens ? uiTokenStyleFromValues(previewUiTokens) : uiTokenStyle(data.configs)) : undefined}>
      <header className="app-header overlay-header" onPointerDown={dragWindow}>
        <nav className="tabs">
          <button className={tab === "team" ? "active" : ""} onClick={() => setTab("team")}>队伍面板</button>
          <button className={tab === "presets" ? "active" : ""} onClick={() => setTab("presets")}>精灵保存</button>
          <button className={tab === "settings" ? "active" : ""} onClick={() => setTab("settings")}>界面配置</button>
          <button onClick={() => void load()}>刷新</button>
        </nav>
        {tab === "team" && teamDisplayMode !== "plugin" ? <section className="weather-panel">
            <label>
              <span className="ui-field-title">天气</span>
              <select value={weather} onChange={(event) => setWeather(event.target.value as (typeof WEATHER_OPTIONS)[number]["value"])}>
                {WEATHER_OPTIONS.map((option) => <option key={option.value} value={option.value}>{option.label}</option>)}
              </select>
            </label>
          </section>
        : null}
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
    {availableUpdate ? (
      <div data-overlay-control className="modal-backdrop update-backdrop" onMouseDown={(event) => { if (event.target === event.currentTarget) dismissUpdate(); }}>
        <section className="team-code-modal update-modal" role="dialog" aria-modal="true" aria-labelledby="update-modal-title">
          <header>
            <h2 id="update-modal-title">发现新版本</h2>
            <button className="compact-button" disabled={installingUpdate} onClick={dismissUpdate}>稍后</button>
          </header>
          <p className="update-version">当前版本 {availableUpdate.currentVersion} → 新版本 {availableUpdate.version}</p>
          <div className="update-notes">{availableUpdate.body?.trim() || "本次更新暂无说明。"}</div>
          {installingUpdate ? (
            <div className="update-progress-area">
              <p>{updateProgress === 100 ? "下载完成，正在启动安装程序…" : updateProgress === null ? "正在下载更新…" : `正在下载更新… ${updateProgress}%`}</p>
              <div className="update-progress-track"><span style={{ width: `${updateProgress ?? 8}%` }} /></div>
            </div>
          ) : null}
          {updateError ? <p className="error-text">更新失败：{updateError}</p> : null}
          <div className="team-code-actions">
            <button className="compact-button" disabled={installingUpdate} onClick={() => void installUpdate()}>{installingUpdate ? "正在更新…" : "下载并安装"}</button>
            <button className="compact-button" disabled={installingUpdate} onClick={dismissUpdate}>稍后</button>
          </div>
        </section>
      </div>
    ) : null}
    </MegaPetIconContext.Provider>
  );
}

export default App;
