import { type PickerConfigs, type UnitState } from "../../services/desktopTypes";
import { useState, useRef, type PointerEvent as ReactPointerEvent } from "react";
import { usePopupPlacement, PluginResizeEdges } from "../plugin/PluginPanels";
import { panelState } from "../plugin/layout";
import { RefreshButton } from "../../components/common/ActionButtons";
import { FieldLabel, NumberInput } from "../../components/common/Controls";
import { useExternalIcons } from "../../services/externalIcons";

type BuffFieldKey =
  | "phys_atk_buff"
  | "mag_atk_buff"
  | "phys_def_buff"
  | "mag_def_buff"
  | "power_multiplier"
  | "light_power_buff"
  | "power_bonus"
  | "combo_plus"
  | "combo_mul"
  | "usage_time_plus"
  | "freeze_stacks";

type BuffField = {
  key: BuffFieldKey;
  /** 输入框前的完整标签。 */
  label: string;
  /** 收起态摘要里的短标签。 */
  short: string;
  suffix: string;
  min: number;
  max: number;
  step?: number;
  /** 默认值，非默认即视为生效。连击倍是增量 buff，默认值为 0。 */
  base?: number;
  labelClassName?: string;
  inputClassName?: string;
};

const BUFF_GROUPS: Array<{ title: string; fields: BuffField[] }> = [
  { title: "攻击", fields: [
    { key: "phys_atk_buff", label: "物攻%", short: "物攻", suffix: "%", min: -990, max: 990, step: 10 },
    { key: "mag_atk_buff", label: "魔攻%", short: "魔攻", suffix: "%", min: -990, max: 990, step: 10 },
  ] },
  { title: "防御", fields: [
    { key: "phys_def_buff", label: "物防%", short: "物防", suffix: "%", min: -990, max: 990, step: 10 },
    { key: "mag_def_buff", label: "魔防%", short: "魔防", suffix: "%", min: -990, max: 990, step: 10 },
  ] },
  { title: "威力", fields: [
    { key: "power_multiplier", label: "威力%", short: "威%", suffix: "%", min: -100, max: 1000, step: 10 },
    { key: "power_bonus", label: "威力+", short: "威+", suffix: "", min: -500, max: 500, step: 10 },
    { key: "light_power_buff", label: "光威%", short: "光威", suffix: "%", min: 0, max: 1000, step: 10, labelClassName: "buff-light-power-label" },
    { key: "usage_time_plus", label: "使用+", short: "使用", suffix: "", min: 0, max: 20, labelClassName: "buff-usage-label", inputClassName: "buff-usage-input" },
  ] },
  { title: "连击", fields: [
    { key: "combo_plus", label: "连击+", short: "连+", suffix: "", min: -20, max: 20 },
    { key: "combo_mul", label: "连击倍", short: "连倍", suffix: "", min: 0, max: 10, base: 0 },
  ] },
  { title: "状态", fields: [
    { key: "freeze_stacks", label: "冻结", short: "冻结", suffix: "层", min: 0, max: 20 },
  ] },
];

const BUFF_FIELDS = BUFF_GROUPS.flatMap((group) => group.fields);

const BUFF_RESET = Object.fromEntries(BUFF_FIELDS.map((field) => [field.key, field.base ?? 0])) as Record<BuffFieldKey, number>;

const DEFAULT_PINNED_BUFF_FIELDS: BuffFieldKey[] = [
  "phys_atk_buff",
  "mag_atk_buff",
  "phys_def_buff",
  "mag_def_buff",
];

function savedPinnedBuffFields(configs: PickerConfigs): BuffFieldKey[] {
  const saved = configs.team_layout?.buff_pinned_fields;
  if (!Array.isArray(saved)) return [...DEFAULT_PINNED_BUFF_FIELDS];
  const validKeys = new Set(BUFF_FIELDS.map((field) => field.key));
  return [...new Set(saved.filter((key): key is BuffFieldKey => typeof key === "string" && validKeys.has(key as BuffFieldKey)))];
}

function buffSummaryValue(field: BuffField, value: number) {
  const display = field.suffix === "%" || field.key === "power_bonus" ? value / 10 : value;
  return Number(display.toFixed(2)).toString();
}

function buffIconSource(label: string, icons: Record<string, string>) {
  return icons[label] || icons[label.replace(/[%+]+$/, "")];
}

function BuffFieldLabel({ field, iconSrc }: { field: BuffField; iconSrc?: string }) {
  const [failedSrc, setFailedSrc] = useState<string | null>(null);
  if (!iconSrc || failedSrc === iconSrc) return <FieldLabel className={field.labelClassName}>{field.label}</FieldLabel>;
  return (
    <FieldLabel className={field.labelClassName}>
      <img className="buff-field-icon" src={iconSrc} alt={field.label} title={field.label} draggable={false} onError={() => setFailedSrc(iconSrc)} />
    </FieldLabel>
  );
}

function TeamBuffPanel({
  title,
  className = "",
  value,
  onChange,
  expanded: expandedProp,
  onExpandedChange,
  onMove,
  pinnedFields = [],
}: {
  title: string;
  className?: string;
  value: UnitState;
  onChange: (partial: Partial<UnitState>) => void;
  expanded?: boolean;
  onExpandedChange?: (expanded: boolean) => void;
  onMove?: (delta: { x: number; y: number }) => void;
  pinnedFields?: BuffFieldKey[];
}) {
  const [localExpanded, setLocalExpanded] = useState(false);
  const suppressSummaryClickRef = useRef(false);
  const panelRef = useRef<HTMLDivElement | null>(null);
  const popupRef = useRef<HTMLDivElement | null>(null);
  const buffIcons = useExternalIcons().groups.buffs;
  const expanded = expandedProp ?? localExpanded;
  const setExpanded = (next: boolean) => (expandedProp === undefined ? setLocalExpanded(next) : onExpandedChange?.(next));
  const isActive = (field: BuffField) => value[field.key] !== (field.base ?? 0);
  const activeBuffs = BUFF_FIELDS.filter(isActive);
  const pinnedSet = new Set(pinnedFields);
  const summaryBuffs = BUFF_FIELDS.filter((field) => isActive(field) && !pinnedSet.has(field.key));
  const pinnedFieldDefs = BUFF_FIELDS.filter((field) => pinnedSet.has(field.key));
  const unpinnedGroups = BUFF_GROUPS
    .map((group) => ({ title: group.title, fields: group.fields.filter((field) => !pinnedSet.has(field.key)) }))
    .filter((group) => group.fields.length > 0);
  const popupPlacement = usePopupPlacement(Boolean(expanded), panelRef, popupRef);

  function startSummaryInteraction(event: ReactPointerEvent<HTMLElement>) {
    if (!onMove || (event.target as HTMLElement).closest("button")) return;
    event.stopPropagation();
    const startX = event.clientX;
    const startY = event.clientY;
    const panelBounds = event.currentTarget.closest<HTMLElement>(".team-buff-panel")?.getBoundingClientRect();
    let moved = false;
    const move = (moveEvent: PointerEvent) => {
      const rawDelta = { x: moveEvent.clientX - startX, y: moveEvent.clientY - startY };
      const delta = panelBounds ? {
        x: Math.min(Math.max(-panelBounds.left, rawDelta.x), window.innerWidth - panelBounds.right),
        y: Math.min(Math.max(-panelBounds.top, rawDelta.y), window.innerHeight - panelBounds.bottom),
      } : rawDelta;
      if (!moved && Math.hypot(delta.x, delta.y) < 4) return;
      moved = true;
      suppressSummaryClickRef.current = true;
      moveEvent.preventDefault();
      onMove(delta);
    };
    const stop = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", stop);
      window.removeEventListener("pointercancel", stop);
      if (!moved) suppressSummaryClickRef.current = false;
      window.setTimeout(() => { suppressSummaryClickRef.current = false; }, 0);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", stop);
    window.addEventListener("pointercancel", stop);
  }

  function renderField(field: BuffField) {
    return (
      <div className={`buff-field${isActive(field) ? " is-active" : ""}`} key={field.key}>
        <BuffFieldLabel field={field} iconSrc={buffIconSource(field.label, buffIcons)} />
        <NumberInput
          className={field.inputClassName}
          value={value[field.key]}
          min={field.min}
          max={field.max}
          step={field.step}
          onChange={(next) => onChange({ [field.key]: next } as Partial<UnitState>)}
        />
      </div>
    );
  }

  return (
    <div ref={panelRef} className={`team-buff-panel ${className}`.trim()} data-panel-state={panelState(activeBuffs.length > 0)} data-expanded={expanded ? "true" : undefined} data-popup-flip={popupPlacement.up ? "up" : undefined} data-popup-side={popupPlacement.left ? "left" : undefined} data-overlay-control data-plugin-resizable>
      <PluginResizeEdges />
      <details className="team-buff-details" open={expanded}>
        <summary onPointerDown={startSummaryInteraction} onClick={(event) => {
          event.preventDefault();
          if (suppressSummaryClickRef.current || (event.target as HTMLElement).closest("button")) return;
          setExpanded(!expanded);
        }}>
          <span className="team-buff-summary-title">
          <span>{title === "buff" ? "B" : title}</span>
          </span>
        <RefreshButton
          className="compact-button buff-reset-button"
          onClick={(event) => {
            event.preventDefault();
            onChange(BUFF_RESET);
          }}
        />
        </summary>
      </details>
      {pinnedFieldDefs.length ? <div className="buff-grid team-buff-pinned">{pinnedFieldDefs.map(renderField)}</div> : null}
      <div className="buff-summary-values">
        {summaryBuffs.map((field) => <span key={field.key}>{field.short}{buffSummaryValue(field, value[field.key])}</span>)}
      </div>
      {expanded ? (
        <div ref={popupRef} className="buff-grid team-buff-grid">
          {unpinnedGroups.map((group) => (
            <div className="buff-group" key={group.title}>
              <div className="buff-group-fields">
                {group.fields.map(renderField)}
              </div>
            </div>
          ))}
        </div>
      ) : null}
    </div>
  );
}

export { TeamBuffPanel, BUFF_FIELDS, DEFAULT_PINNED_BUFF_FIELDS, savedPinnedBuffFields, type BuffFieldKey };
