import { useState } from "react";
import { createPortal } from "react-dom";
import {
  BUFF_STATE_FIELDS,
  type BuffEffect,
  type BuffOption,
  type BuffStateField,
  type BuffTarget,
} from "../../services/desktopTypes";
import { NumberInput } from "../../components/common/Controls";

const TARGET_LABELS: Record<BuffTarget, string> = {
  self: "自身",
  opponent: "对手",
  both: "双方",
};

const FIELD_META: Record<BuffStateField, { label: string; min: number; max: number; step: number }> = {
  phys_atk_buff: { label: "物攻%", min: -99, max: 99, step: 1 },
  mag_atk_buff: { label: "魔攻%", min: -99, max: 99, step: 1 },
  phys_def_buff: { label: "物防%", min: -99, max: 99, step: 1 },
  mag_def_buff: { label: "魔防%", min: -99, max: 99, step: 1 },
  speed_buff: { label: "速度%", min: -99, max: 99, step: 1 },
  power_multiplier: { label: "威力%", min: -10, max: 100, step: 1 },
  light_power_buff: { label: "光威%", min: 0, max: 100, step: 1 },
  power_bonus: { label: "威力+", min: -500, max: 500, step: 10 },
  combo_plus: { label: "连击+", min: -20, max: 20, step: 1 },
  combo_mul: { label: "连击倍", min: 0, max: 10, step: 1 },
};

export const DRAGON_MARK_OPTION: BuffOption = {
  label: "龙噬印记",
  effects: [
    { target: "self", field: "phys_atk_buff", value: 40 },
    { target: "self", field: "mag_atk_buff", value: 40 },
  ],
};

function newBuffOption(index: number): BuffOption {
  return {
    label: `Buff ${index + 1}`,
    effects: [{ target: "self", field: "phys_atk_buff", value: 0 }],
  };
}

function BuffOptionsEditor({ options, onChange }: { options: BuffOption[]; onChange: (options: BuffOption[]) => void }) {
  function patchOption(index: number, next: BuffOption) {
    onChange(options.map((option, optionIndex) => optionIndex === index ? next : option));
  }

  function patchEffect(optionIndex: number, effectIndex: number, partial: Partial<BuffEffect>) {
    const option = options[optionIndex];
    patchOption(optionIndex, {
      ...option,
      effects: option.effects.map((effect, index) => index === effectIndex ? { ...effect, ...partial } : effect),
    });
  }

  function removeEffect(optionIndex: number, effectIndex: number) {
    const option = options[optionIndex];
    patchOption(optionIndex, {
      ...option,
      effects: option.effects.filter((_, index) => index !== effectIndex),
    });
  }

  function addEffect(optionIndex: number) {
    const option = options[optionIndex];
    patchOption(optionIndex, {
      ...option,
      effects: [...option.effects, { target: "self", field: "phys_atk_buff", value: 0 }],
    });
  }

  return (
    <div className="preset-buff-option-list">
      {options.map((option, optionIndex) => (
        <div className="preset-buff-option" key={optionIndex}>
          <div className="preset-buff-option-head">
            <input
              className="preset-buff-name-input"
              value={option.label}
              aria-label="Buff 名称"
              placeholder="Buff 名称"
              onChange={(event) => patchOption(optionIndex, { ...option, label: event.target.value })}
            />
            <button className="compact-button preset-buff-remove-button" type="button" onClick={() => onChange(options.filter((_, index) => index !== optionIndex))}>删除</button>
          </div>
          <div className="preset-buff-effect-list">
            {option.effects.map((effect, effectIndex) => {
              const meta = FIELD_META[effect.field];
              return (
                <div className="preset-buff-effect-row" key={effectIndex}>
                  <select
                    className="preset-buff-target-select"
                    aria-label="应用目标"
                    value={effect.target}
                    onChange={(event) => patchEffect(optionIndex, effectIndex, { target: event.target.value as BuffTarget })}
                  >
                    {(Object.keys(TARGET_LABELS) as BuffTarget[]).map((target) => <option key={target} value={target}>{TARGET_LABELS[target]}</option>)}
                  </select>
                  <select
                    className="preset-buff-field-select"
                    aria-label="Buff 字段"
                    value={effect.field}
                    onChange={(event) => patchEffect(optionIndex, effectIndex, { field: event.target.value as BuffStateField })}
                  >
                    {BUFF_STATE_FIELDS.map((field) => <option key={field} value={field}>{FIELD_META[field].label}</option>)}
                  </select>
                  <NumberInput
                    className="preset-buff-number-input"
                    value={effect.value}
                    min={meta.min}
                    max={meta.max}
                    step={meta.step}
                    onChange={(value) => patchEffect(optionIndex, effectIndex, { value })}
                  />
                  <button className="compact-button preset-buff-remove-effect" type="button" aria-label="删除效果" onClick={() => removeEffect(optionIndex, effectIndex)}>×</button>
                </div>
              );
            })}
          </div>
          <button className="compact-button preset-buff-add-button" type="button" onClick={() => addEffect(optionIndex)}>+ 效果</button>
        </div>
      ))}
      <button className="compact-button preset-buff-add-button" type="button" onClick={() => onChange([...options, newBuffOption(options.length)])}>+ Buff</button>
    </div>
  );
}

function PresetBuffEditor({
  originalOptions,
  originalLoading,
  petOptions,
  groupOptions,
  groupName,
  onPetOptionsChange,
  onGroupOptionsChange,
}: {
  originalOptions: BuffOption[];
  originalLoading: boolean;
  petOptions: BuffOption[];
  groupOptions: BuffOption[];
  groupName: string;
  onPetOptionsChange: (options: BuffOption[]) => void;
  onGroupOptionsChange: (options: BuffOption[]) => void;
}) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <button className="compact-button preset-buff-open-button" type="button" onClick={() => setOpen(true)}>Buff 设置</button>
      {open ? createPortal(
        <div
          className="preset-buff-backdrop"
          onMouseDown={(event) => {
            if (event.target === event.currentTarget) setOpen(false);
          }}
        >
          <section className="preset-buff-modal" role="dialog" aria-modal="true" aria-labelledby="preset-buff-title">
            <header className="preset-buff-modal-head">
              <div>
                <h2 id="preset-buff-title">Buff 信息</h2>
              </div>
              <button className="compact-button preset-buff-close" type="button" aria-label="关闭" onClick={() => setOpen(false)}>×</button>
            </header>
            <div className="preset-buff-content">
              <section className="preset-buff-block">
                <div className="preset-buff-block-head">
                  <strong>原有技能 Buff</strong>
                  {originalLoading ? <span>加载中…</span> : null}
                </div>
                <div className="preset-buff-readonly-list">
                  {originalOptions.map((option, index) => <div className="preset-buff-readonly-option" key={`${option.label}-${index}`}>{option.label}</div>)}
                </div>
              </section>
              <section className="preset-buff-block">
                <div className="preset-buff-block-head">
                  <strong>当前精灵自定义 Buff</strong>
                </div>
                <BuffOptionsEditor options={petOptions} onChange={onPetOptionsChange} />
              </section>
              <section className="preset-buff-block">
                <div className="preset-buff-block-head">
                  <strong>当前队伍 Buff</strong>
                  <span>{groupName}</span>
                </div>
                <BuffOptionsEditor options={groupOptions} onChange={onGroupOptionsChange} />
              </section>
            </div>
          </section>
        </div>,
        document.body,
      ) : null}
    </>
  );
}

export { PresetBuffEditor };
