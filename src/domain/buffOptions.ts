import {
  BUFF_STATE_FIELDS,
  type BuffEffect,
  type BuffOption,
  type BuffTarget,
  type PickerConfigs,
} from "../services/desktopTypes";

const BUFF_TARGETS: BuffTarget[] = ["self", "opponent", "both"];
const BUFF_FIELDS = new Set<string>(BUFF_STATE_FIELDS);

function isRecord(value: unknown): value is Record<string, unknown> {
  return Boolean(value) && typeof value === "object" && !Array.isArray(value);
}

function normalizeEffect(value: unknown): BuffEffect | null {
  if (!isRecord(value)) return null;
  if (!BUFF_TARGETS.includes(value.target as BuffTarget)) return null;
  if (!BUFF_FIELDS.has(String(value.field))) return null;
  const effectValue = Number(value.value);
  if (!Number.isFinite(effectValue)) return null;
  return {
    target: value.target as BuffTarget,
    field: value.field as BuffEffect["field"],
    value: effectValue,
  };
}

function normalizeBuffOptionList(value: unknown): BuffOption[] {
  if (!Array.isArray(value)) return [];
  return value.flatMap((item, index) => {
    if (!isRecord(item) || !Array.isArray(item.effects)) return [];
    const effects = item.effects.map(normalizeEffect).filter((effect): effect is BuffEffect => effect !== null);
    if (!effects.length) return [];
    const label = typeof item.label === "string" && item.label.trim()
      ? item.label.trim()
      : `Buff 选项 ${index + 1}`;
    return [{ label, effects }];
  });
}

function savedPresetGroupBuffs(configs: PickerConfigs): Record<string, BuffOption[]> {
  const value = configs.team_layout?.preset_group_buffs;
  if (!isRecord(value)) return {};
  return Object.fromEntries(
    Object.entries(value).map(([groupName, options]) => [groupName, normalizeBuffOptionList(options)]),
  );
}

function presetGroupBuffOptions(configs: PickerConfigs, groupName: string): BuffOption[] {
  if (!groupName) return [];
  return savedPresetGroupBuffs(configs)[groupName] || [];
}

export { normalizeBuffOptionList, presetGroupBuffOptions, savedPresetGroupBuffs };
