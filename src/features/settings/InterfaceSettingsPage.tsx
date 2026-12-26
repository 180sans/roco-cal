import { saveConfigPatch } from "../../services/configSaves";
import { desktopApi } from "../../services/desktopApi";
import { type PickerConfigs, type BurstEffectItem } from "../../services/desktopTypes";
import { useState, useMemo, useEffect, useRef, type PointerEvent as ReactPointerEvent } from "react";
import { flushSync } from "react-dom";
import { getCurrentWindow, LogicalSize } from "@tauri-apps/api/window";
import { type UiTokenValues, uiTokenValues, UI_TOKEN_SECTIONS, UI_TOKEN_DEFAULTS, UI_TOKEN_FIELDS } from "./uiTokens";
import { savedPluginVisibility, PLUGIN_VISIBILITY_GROUPS, PLUGIN_ACTION_ITEMS, savedPluginActionOrder, savedPluginBonusOrder, type PluginBonusId } from "../plugin/layout";
import { trackPointerMovement } from "../../shared/pointerTracking";
import { asError } from "../../shared/errors";
import { BurstPanelPage } from "./BurstPanelPage";
import { NumberInput } from "../../components/common/Controls";
import { PLUGIN_SHORTCUTS, SHORTCUT_KEYS, SHORTCUT_MODIFIERS, savedPluginShortcuts, savedShortcutButtons, validatePluginShortcuts } from "../../shared/pluginShortcuts";
import { UPDATE_MANIFEST_URL } from "../../services/updaterConfig";
import { BUFF_FIELDS, savedPinnedBuffFields, type BuffFieldKey } from "../battle/TeamBuffPanel";

function InterfaceSettingsPage({
  configs,
  onConfigsChanged,
  onPreviewValues,
  onCheckForUpdates,
  burstEffects,
}: {
  configs: PickerConfigs;
  onConfigsChanged: (configs: PickerConfigs) => void;
  onPreviewValues: (values: UiTokenValues | null) => void;
  onCheckForUpdates: () => void;
  burstEffects: BurstEffectItem[];
}) {
  const [values, setValues] = useState(() => uiTokenValues(configs));
  const [pluginVisibility, setPluginVisibility] = useState(() => savedPluginVisibility(configs));
  const [message, setMessage] = useState("");
  const [saving, setSaving] = useState(false);
  const [shortcuts, setShortcuts] = useState(() => savedPluginShortcuts(configs));
  const [shortcutButtons, setShortcutButtons] = useState(() => savedShortcutButtons(configs));
  const [actionOrder, setActionOrder] = useState(() => savedPluginActionOrder(configs));
  const [bonusOrder, setBonusOrder] = useState(() => ({ left: savedPluginBonusOrder(configs, "left"), right: savedPluginBonusOrder(configs, "right") }));
  const [pinnedBuffFields, setPinnedBuffFields] = useState<BuffFieldKey[]>(() => savedPinnedBuffFields(configs));
  const [checkUpdatesOnStartup, setCheckUpdatesOnStartup] = useState(() => configs.network?.check_updates_on_startup !== false);
  const [draggingAction, setDraggingAction] = useState<string | null>(null);
  const stopActionDragRef = useRef<(() => void) | null>(null);
  const [configIndex, setConfigIndex] = useState<"team" | "preset" | "burst" | "plugin" | "shortcuts" | "network">("team");
  const [sectionTitle, setSectionTitle] = useState(() => UI_TOKEN_SECTIONS[0]?.title || "");
  const visibleSections = useMemo(
    () => UI_TOKEN_SECTIONS.filter((section) => configIndex === "preset" ? section.title.startsWith("精灵保存：") : configIndex === "team" ? !section.title.startsWith("精灵保存：") : false),
    [configIndex],
  );
  const activeSection = visibleSections.find((section) => section.title === sectionTitle) || visibleSections[0];
  useEffect(() => {
    setValues(uiTokenValues(configs));
    setPluginVisibility(savedPluginVisibility(configs));
    setShortcuts(savedPluginShortcuts(configs));
    setShortcutButtons(savedShortcutButtons(configs));
    setActionOrder(savedPluginActionOrder(configs));
    setBonusOrder({ left: savedPluginBonusOrder(configs, "left"), right: savedPluginBonusOrder(configs, "right") });
    setPinnedBuffFields(savedPinnedBuffFields(configs));
    setCheckUpdatesOnStartup(configs.network?.check_updates_on_startup !== false);
  }, [configs]);
  useEffect(() => () => { stopActionDragRef.current?.(); }, []);

  function startActionDrag(event: ReactPointerEvent<HTMLButtonElement>, id: string, order: string[], onReorder: (next: string[]) => void) {
    if (event.button !== 0) return;
    const list = event.currentTarget.closest(".plugin-action-order");
    if (!list) return;
    event.preventDefault();
    stopActionDragRef.current?.();
    const row = event.currentTarget.closest<HTMLElement>("[data-plugin-action-id]");
    if (!row) return;
    const start = row.getBoundingClientRect();
    const pointerId = event.pointerId;
    const pointerX = event.clientX;
    const pointerY = event.clientY;
    const preview = row.cloneNode(true) as HTMLElement;
    preview.classList.remove("dragging");
    preview.classList.add("plugin-action-drag-preview");
    preview.setAttribute("aria-hidden", "true");
    preview.setAttribute("inert", "");
    Object.assign(preview.style, { left: `${start.left}px`, top: `${start.top}px`, width: `${start.width}px`, height: `${start.height}px` });
    document.body.append(preview);
    let currentOrder = [...order];
    const animations = new Map<HTMLElement, Animation>();
    setDraggingAction(id);
    stopActionDragRef.current = trackPointerMovement((moveEvent) => {
      if (moveEvent.pointerId !== pointerId) return;
      preview.style.transform = `translate(${moveEvent.clientX - pointerX}px, ${moveEvent.clientY - pointerY}px)`;
      const listBounds = list.getBoundingClientRect();
      // Use layout positions for hit testing so the sliding animation cannot trigger a reorder back.
      const rows = Array.from(list.querySelectorAll<HTMLElement>("[data-plugin-action-id]"));
      const target = rows.find((candidate) => {
        const top = listBounds.top + candidate.offsetTop;
        return moveEvent.clientX >= listBounds.left && moveEvent.clientX <= listBounds.right && moveEvent.clientY >= top && moveEvent.clientY <= top + candidate.offsetHeight;
      });
      const targetId = target?.dataset.pluginActionId;
      if (!target || !targetId || targetId === id) return;
      const from = currentOrder.indexOf(id);
      const to = currentOrder.indexOf(targetId);
      const middle = listBounds.top + target.offsetTop + target.offsetHeight / 2;
      if (from < 0 || to < 0 || (from < to ? moveEvent.clientY < middle : moveEvent.clientY > middle)) return;
      const before = new Map(rows.map((element) => [element, element.getBoundingClientRect()]));
      const next = [...currentOrder];
      next.splice(from, 1);
      next.splice(to, 0, id);
      currentOrder = next;
      flushSync(() => { onReorder(next); setMessage(""); });
      rows.forEach((element) => {
        animations.get(element)?.cancel();
        const previous = before.get(element)!;
        const bounds = element.getBoundingClientRect();
        if (previous.top === bounds.top) return;
        animations.set(element, element.animate([
          { transform: `translateY(${previous.top - bounds.top}px)` },
          { transform: "translateY(0)" },
        ], { duration: 180, easing: "ease-out" }));
      });
    }, () => {
      if (row.isConnected) {
        const bounds = list.getBoundingClientRect();
        const animation = preview.animate([
          { transform: preview.style.transform || "translate(0, 0)", opacity: 1 },
          { transform: `translate(${bounds.left + row.offsetLeft - start.left}px, ${bounds.top + row.offsetTop - start.top}px)`, opacity: 0 },
        ], { duration: 160, easing: "ease-out" });
        void animation.finished.then(() => preview.remove(), () => preview.remove());
      } else preview.remove();
      setDraggingAction(null);
      stopActionDragRef.current = null;
    }, true);
  }

  function moveOrderItem(order: string[], id: string, direction: number, onReorder: (next: string[]) => void) {
    const from = order.indexOf(id);
    const to = from + direction;
    if (from < 0 || to < 0 || to >= order.length) return;
    const next = [...order];
    [next[from], next[to]] = [next[to], next[from]];
    onReorder(next);
    setMessage("");
  }

  function orderHandle(id: string, label: string, order: string[], onReorder: (next: string[]) => void) {
    return <button type="button" className="compact-button plugin-action-drag-handle" aria-label={`拖动排序：${label}`} title="拖动调整顺序" onPointerDown={(event) => startActionDrag(event, id, order, onReorder)} onKeyDown={(event) => {
      if (event.key !== "ArrowUp" && event.key !== "ArrowDown") return;
      event.preventDefault();
      moveOrderItem(order, id, event.key === "ArrowUp" ? -1 : 1, onReorder);
    }}>⠿</button>;
  }

  async function save() {
    if (saving) return;
    setSaving(true);
    try {
      if (configIndex === "shortcuts") {
        const error = validatePluginShortcuts(shortcuts);
        if (error) { setMessage(error); return; }
        const previous = savedPluginShortcuts(configs);
        await desktopApi.configurePluginShortcuts(shortcuts);
        try {
          await saveConfigPatch("team_layout", { shortcuts }, onConfigsChanged);
        } catch (error) {
          await desktopApi.configurePluginShortcuts(previous);
          throw error;
        }
        setMessage("快捷键已保存并生效");
        return;
      }
      if (configIndex === "plugin") {
        await saveConfigPatch("team_layout", { plugin_visibility: pluginVisibility, shortcut_buttons: shortcutButtons, plugin_action_order: actionOrder, plugin_bonus_order: bonusOrder, buff_pinned_fields: pinnedBuffFields }, onConfigsChanged);
        setMessage("插件模式显示配置已保存");
        return;
      }
      await saveConfigPatch("ui_tokens", values, onConfigsChanged,
        { beforePublish: () => getCurrentWindow().setSize(new LogicalSize(values["window-width"], values["window-height"])) });
      onPreviewValues(null);
      setMessage("配置已保存");
    } catch (err) {
      setMessage(`保存失败：${asError(err)}`);
    } finally {
      setSaving(false);
    }
  }

  function updateValue(key: keyof typeof UI_TOKEN_DEFAULTS, value: number) {
    const field = UI_TOKEN_FIELDS.find((item) => item.key === key);
    const nextValue = Number.isFinite(value)
      ? Math.min(field?.max ?? value, Math.max(field?.min ?? value, value))
      : values[key];
    const nextValues = { ...values, [key]: nextValue };
    setValues(nextValues);
    setMessage("");
    onPreviewValues(nextValues);
  }

  async function changeStartupUpdateCheck(enabled: boolean) {
    if (saving) return;
    const previous = checkUpdatesOnStartup;
    setCheckUpdatesOnStartup(enabled);
    setSaving(true);
    setMessage("");
    try {
      await saveConfigPatch("network", { check_updates_on_startup: enabled }, onConfigsChanged);
      setMessage(enabled ? "已开启：正在检查新版本" : "已关闭：不会请求更新网络");
      if (enabled) onCheckForUpdates();
    } catch (err) {
      setCheckUpdatesOnStartup(previous);
      setMessage(`保存失败：${asError(err)}`);
    } finally {
      setSaving(false);
    }
  }

  function switchConfigIndex(nextIndex: typeof configIndex) {
    const nextSections = UI_TOKEN_SECTIONS.filter((section) => nextIndex === "preset" ? section.title.startsWith("精灵保存：") : nextIndex === "team" ? !section.title.startsWith("精灵保存：") : false);
    setConfigIndex(nextIndex);
    setSectionTitle(nextSections[0]?.title || "");
  }

  async function openConfigDirectory() {
    try {
      await desktopApi.openConfigDirectory();
      setMessage("");
    } catch (err) {
      setMessage(`打开配置目录失败：${asError(err)}`);
    }
  }

  return (
    <section className={`settings-page ${configIndex === "burst" ? "burst-settings-page" : ""}`}>
      <header className="settings-header">
        <h2>界面配置</h2>
        <div className="header-actions">
          <button className="compact-button" onClick={() => void openConfigDirectory()}>打开配置目录</button>
          {configIndex !== "burst" && configIndex !== "network" ? <button className="compact-button" disabled={saving} onClick={() => void save()}>保存配置</button> : null}
        </div>
      </header>
      <nav className="settings-config-index" aria-label="配置位置">
        <button className={configIndex === "team" ? "active" : ""} onClick={() => switchConfigIndex("team")}>队伍面板</button>
        <button className={configIndex === "preset" ? "active" : ""} onClick={() => switchConfigIndex("preset")}>精灵保存</button>
        <button className={configIndex === "burst" ? "active" : ""} onClick={() => switchConfigIndex("burst")}>雷暴面板</button>
        <button className={configIndex === "plugin" ? "active" : ""} onClick={() => switchConfigIndex("plugin")}>插件模式</button>
        <button className={configIndex === "shortcuts" ? "active" : ""} onClick={() => switchConfigIndex("shortcuts")}>快捷键</button>
        <button className={configIndex === "network" ? "active" : ""} onClick={() => switchConfigIndex("network")}>网络</button>
      </nav>
      {configIndex === "team" || configIndex === "preset" ? <nav className="settings-section-index" aria-label="配置分区">
        <span className="settings-section-index-label">分区</span>
        <div className="settings-section-index-list">
          {visibleSections.map((section) => (
            <button
              key={section.title}
              className={section.title === activeSection?.title ? "active" : ""}
              onClick={() => setSectionTitle(section.title)}
            >
              {section.title.replace("精灵保存：", "")}
            </button>
          ))}
        </div>
      </nav> : null}
      {configIndex === "shortcuts" ? <div className="plugin-visibility-settings">
        <p>设置主键和组合键后点击“保存配置”立即生效。主键选择“未绑定”可停用该快捷键。</p>
        <section className="settings-token-section">
          <div className="settings-token-section-header"><h3>插件快捷键</h3><button className="compact-button" onClick={() => setShortcuts(savedPluginShortcuts({}))}>恢复默认</button></div>
          {PLUGIN_SHORTCUTS.map((item) => {
            const parts = (shortcuts[item.id] || "").split("+");
            const key = parts.pop() || "";
            const modifiers = parts.join("+");
            return <div className="shortcut-setting-row" key={item.id}><span>{item.label}</span>
              <select aria-label={`${item.label}组合键`} value={modifiers} onChange={(event) => { setShortcuts((current) => ({ ...current, [item.id]: key ? [event.target.value, key].filter(Boolean).join("+") : "" })); setMessage(""); }}>{SHORTCUT_MODIFIERS.map((value) => <option key={value} value={value}>{value || "无组合键"}</option>)}</select>
              <select aria-label={`${item.label}主键`} value={key} onChange={(event) => { setShortcuts((current) => ({ ...current, [item.id]: event.target.value ? [modifiers || (!/^F\d+$/.test(event.target.value) ? "Ctrl" : ""), event.target.value].filter(Boolean).join("+") : "" })); setMessage(""); }}>{SHORTCUT_KEYS.map((value) => <option key={value} value={value}>{value || "未绑定"}</option>)}</select>
            </div>;
          })}
        </section>
      </div> : configIndex === "plugin" ? <div className="plugin-visibility-settings">
        <p>勾选需要显示的框，点击“保存配置”生效。</p>
        <section className="settings-token-section">
          <h3>固定显示</h3>
          {["我方队伍框", "敌方队伍框", "我方萌化框", "敌方萌化框", "我方特性框", "敌方特性框", "总控框"].map((label) => <label className="plugin-visibility-option" key={label}><input type="checkbox" checked disabled /><span>{label}（不能关闭）</span></label>)}
        </section>
        <section className="settings-token-section">
          <h3>Buff 框常驻显示</h3>
          <p>勾选在 buff 框收起时也始终显示的 buff，点击“保存配置”生效。</p>
          {BUFF_FIELDS.map((field) => <label className="plugin-visibility-option" key={field.key}>
            <input type="checkbox" checked={pinnedBuffFields.includes(field.key)} onChange={(event) => {
              const checked = event.target.checked;
              setPinnedBuffFields((current) => checked ? [...current, field.key] : current.filter((key) => key !== field.key));
              setMessage("");
            }} />
            <span>{field.label}</span>
          </label>)}
        </section>
        {PLUGIN_VISIBILITY_GROUPS.map((group) => {
          const side = group.items[0][0] === "left-other" ? "left" : group.items[0][0] === "right-other" ? "right" : null;
          const order = side ? bonusOrder[side].map((id) => `${side}-${id}`) : [];
          const reorder = (next: string[]) => {
            if (side) setBonusOrder((current) => ({ ...current, [side]: next.map((id) => id.slice(side.length + 1) as PluginBonusId) }));
          };
          const visibilityOption = (key: string, label: string) => <label className="plugin-visibility-option" key={key}>
            <input type="checkbox" checked={pluginVisibility[key]} onChange={(event) => { setPluginVisibility((current) => ({ ...current, [key]: event.target.checked })); setMessage(""); }} />
            <span>{label}</span>
          </label>;
          return <section className="settings-token-section" key={group.title}>
            <h3>{group.title}</h3>
            {side ? <>
              {visibilityOption(group.items[0][0], group.items[0][1])}
              <p>拖动左侧手柄调整全量模式中的排列顺序，框内宽度不足时自动换行，点击“保存配置”生效。</p>
              <div className="plugin-action-order">
                {order.map((id) => {
                  const label = group.items.find(([key]) => key === id)![1];
                  return <div className={`plugin-action-order-row${draggingAction === id ? " dragging" : ""}`} data-plugin-action-id={id} key={id}>
                    {orderHandle(id, label, order, reorder)}
                    {visibilityOption(id, label)}
                  </div>;
                })}
              </div>
            </> : group.items.map(([key, label]) => visibilityOption(key, label))}
          </section>;
        })}
        <section className="settings-token-section">
          <h3>总控框</h3>
          <p>勾选需要显示的按钮，拖动左侧手柄调整全量模式中的排列顺序，点击“保存配置”生效。buff应用内按“Buff 选项、应用、反向”排列，框内宽度不足时自动换行。</p>
          <div className="plugin-action-order">
            {actionOrder.map((id) => {
              const item = PLUGIN_ACTION_ITEMS.find((item) => item.id === id)!;
              const fixed = id === "action-reset";
              const action = id.startsWith("action-");
              return <div className={`plugin-action-order-row${draggingAction === id ? " dragging" : ""}`} data-plugin-action-id={id} key={id}>
                {orderHandle(id, item.label, actionOrder, setActionOrder)}
                <label className="plugin-visibility-option"><input type="checkbox" checked={fixed || (action ? pluginVisibility[id] : shortcutButtons[id])} disabled={fixed} onChange={(event) => {
                  const checked = event.target.checked;
                  if (action) setPluginVisibility((current) => ({ ...current, [id]: checked }));
                  else setShortcutButtons((current) => ({ ...current, [id]: checked }));
                  setMessage("");
                }} /><span>{item.label}{fixed ? "（不能关闭）" : ""}</span></label>
              </div>;
            })}
          </div>
        </section>
      </div> : configIndex === "network" ? <div className="plugin-visibility-settings">
        <section className="settings-token-section">
          <h3>自动更新</h3>
          <label className="plugin-visibility-option">
            <input type="checkbox" checked={checkUpdatesOnStartup} disabled={saving} onChange={(event) => void changeStartupUpdateCheck(event.target.checked)} />
            <span>启动时检查新版本</span>
          </label>
          <p className="save-message">正式安装版启动时只检查一次；从关闭切换为开启时会立即检查一次。关闭后完全不请求更新网络，源码开发模式也不会检查。</p>
          <p className="save-message">此开关修改后立即保存，不需要点击“保存配置”。</p>
        </section>
        <section className="settings-token-section">
          <h3>更新请求地址</h3>
          <code className="settings-update-url">{UPDATE_MANIFEST_URL}</code>
        </section>
      </div> : configIndex === "burst" ? (
        <BurstPanelPage effects={burstEffects} configs={configs} onConfigsChanged={onConfigsChanged} />
      ) : <div className="settings-sections">
        {activeSection ? (
          <section className="settings-token-section" key={activeSection.title}>
            <div className="settings-token-section-header">
              <h3>{activeSection.title}</h3>
              {configIndex === "team" ? (
                <button
                  className="compact-button"
                  onClick={() => {
                    const nextValues = { ...values };
                    activeSection.fields.forEach(({ key }) => {
                      nextValues[key] = UI_TOKEN_DEFAULTS[key];
                    });
                    setValues(nextValues);
                    setMessage("");
                    onPreviewValues(nextValues);
                  }}
                >
                  恢复默认
                </button>
              ) : null}
            </div>
            <div className="font-settings-grid">
              {activeSection.fields.map(({ key, label, min, max }) => (
                <label key={key}>
                  <span>{label}</span>
                  <NumberInput value={values[key]} min={min} max={max} deferValidation onChange={(value) => updateValue(key, value)} />
                </label>
              ))}
            </div>
          </section>
        ) : null}
      </div>}
      {message ? <p className="save-message">{message}</p> : null}
    </section>
  );
}

export { InterfaceSettingsPage };
