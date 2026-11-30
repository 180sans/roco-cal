import time
from typing import Any

from . import unit_args


COMMAND_TIMING: dict[str, float] = {}


def trait_info(payload: dict[str, Any]) -> dict[str, Any]:
    from core.trait_finder import find_trait
    from core.trait_runtime import resolve_trait_runtime

    trait_data = find_trait(
        (payload.get("query") or "").strip(),
        mega=bool(payload.get("mega", False)),
        mega_target_query=(payload.get("megaForm") or "").strip() or None,
    )
    runtime = resolve_trait_runtime(
        trait_data,
        triggered=bool(payload.get("triggered", False)),
        stacks=int(payload.get("stacks", 0) or 0),
        choices=payload.get("choices"),
    )
    return {"trait": trait_data, "runtime": runtime}


def calculate_battle(payload: dict[str, Any]) -> dict[str, Any]:
    from core.damresult import battle_damage, get_personality_bonus_for_attr, parse_personality

    attacker = payload.get("attacker") or {}
    defender = payload.get("defender") or {}
    weather = payload.get("weather") or "none"
    return {"results": battle_damage(**unit_args._attacker_args(attacker), **unit_args._defender_args(defender), weather=weather)}


def calculate_quick_skills(payload: dict[str, Any]) -> dict[str, Any]:
    """Calculate every damaging skill in the supplied card order.

    This deliberately does not consult ``current_skill``.  Ctrl+J is a batch
    action, so status skills are ignored and each attack skill gets its own
    explicit damage calculation (including all of its resolved conditions).
    """
    from core.damresult import battle_damage
    from core.skill_finder import skill_dataset

    attacker = payload.get("attacker") or {}
    defender = payload.get("defender") or {}
    weather = payload.get("weather") or "none"
    skills = payload.get("skills") or attacker.get("skills") or []
    if not isinstance(skills, list):
        skills = []

    handler_started = time.perf_counter()
    seen: set[str] = set()
    items = []
    started = time.perf_counter()
    defender_args = unit_args._defender_args(defender)
    COMMAND_TIMING["defender_args_ms"] = COMMAND_TIMING.get("defender_args_ms", 0.0) + (time.perf_counter() - started) * 1000
    for raw_name in skills:
        skill_name = str(raw_name or "").strip()
        if not skill_name or skill_name in seen:
            continue
        seen.add(skill_name)
        started = time.perf_counter()
        skill_data = skill_dataset.find_skill(skill_name)
        COMMAND_TIMING["skill_lookup_ms"] = COMMAND_TIMING.get("skill_lookup_ms", 0.0) + (time.perf_counter() - started) * 1000
        if not isinstance(skill_data, dict) or skill_data.get("type") not in {"物攻", "魔攻"}:
            continue
        started = time.perf_counter()
        attacker_args = unit_args._attacker_args({**attacker, "current_skill": skill_name})
        COMMAND_TIMING["attacker_args_ms"] = COMMAND_TIMING.get("attacker_args_ms", 0.0) + (time.perf_counter() - started) * 1000
        started = time.perf_counter()
        results = battle_damage(
            **attacker_args,
            **defender_args,
            weather=weather,
            powers_only=bool(payload.get("powers_only", False)),
        )
        COMMAND_TIMING["battle_damage_ms"] = COMMAND_TIMING.get("battle_damage_ms", 0.0) + (time.perf_counter() - started) * 1000
        COMMAND_TIMING["battle_damage_calls"] = COMMAND_TIMING.get("battle_damage_calls", 0.0) + 1
        items.append({
            "skillName": skill_name,
            # 技能卡显示的是计算后的威力，不是技能数据库里的原始威力。
            "displayPower": results[0].get("effective_power") if results else None,
            "results": results,
        })
    COMMAND_TIMING["quick_skill_requests"] = COMMAND_TIMING.get("quick_skill_requests", 0.0) + 1
    COMMAND_TIMING["quick_skill_handler_ms"] = COMMAND_TIMING.get("quick_skill_handler_ms", 0.0) + (time.perf_counter() - handler_started) * 1000
    return {"items": items}


def calculate_quick_skills_batch(payload: dict[str, Any]) -> dict[str, Any]:
    """Reuse one interpreter for stack trials; preserve each calculation verbatim."""
    requests = payload.get("requests")
    if not isinstance(requests, list):
        raise ValueError("Quick skill requests must be a list")
    started = time.perf_counter()
    items = [calculate_quick_skills(request) for request in requests]
    COMMAND_TIMING["batch_requests"] = float(len(requests))
    COMMAND_TIMING["batch_handler_ms"] = (time.perf_counter() - started) * 1000
    return {"items": items}


def trait_power_candidates(payload: dict[str, Any]) -> dict[str, Any]:
    """Prepare layer-dependent displayed powers before starting trait-alignment OCR."""
    from core.damresult import battle_damage
    from core.skill_finder import skill_dataset

    attacker = payload.get("attacker") or {}
    defender = payload.get("defender") or {}
    started = time.perf_counter()
    runtime = unit_args._unit_trait_runtime({**attacker, "trait_stacks": 1})
    COMMAND_TIMING["trait_runtime_ms"] = (time.perf_counter() - started) * 1000
    if not runtime.get("stackable"):
        raise ValueError("当前特性没有可修正的叠层，无法进行特性对齐")

    if runtime.get("alignment_source") == "self_health":
        from core.calshuxing import calc_attr
        from core.damresult import resolve_personality_candidates
        from core.find_pets import pets_dataset

        mega_form = (attacker.get("mega_form") or "").strip()
        pet = pets_dataset.find(
            mega_form or attacker.get("name", ""),
            devolution=int(attacker.get("devolution", 0) or 0),
            mega=bool(attacker.get("mega", False)) and not mega_form,
        )
        if not pet:
            raise ValueError("未找到当前我方精灵，无法校对等级")
        hp_iv = (attacker.get("iv") or {}).get("hp")
        talents = [hp_iv] if hp_iv is not None else range(11)
        personalities = resolve_personality_candidates(attacker.get("personality_bouns"), attacker.get("personality_down"), "hp")
        minimum = max(1, min(99, int(payload.get("min_stacks", 1))))
        maximum = max(1, min(99, int(payload.get("max_stacks", 99))))
        if minimum > maximum:
            raise ValueError("等级搜索范围无效")
        candidates = [{
            "stacks": level,
            "powers": [[], [], [], []],
            "hpValues": sorted({calc_attr("hp", pet["hp"], talent, level=level, personality_bonus=nature)
                                for talent in talents for nature in personalities}),
        } for level in range(minimum, maximum + 1)]
        return {"traitName": runtime.get("name"), "alignmentSource": "self_health", "candidates": candidates,
                "affectedSkills": [], "nonStackingSkills": []}

    # 保留技能槽索引，不能跳过状态技能后把 OCR 威力对应到其他技能上。
    skill_names = (attacker.get("skills") or [])[:4]
    attack_skills = []
    non_stacking_skills = []
    started = time.perf_counter()
    for index, name in enumerate(skill_names):
        skill = skill_dataset.find_skill(name) if name else None
        if isinstance(skill, dict) and skill.get("type") in {"物攻", "魔攻"}:
            attack_skills.append((index, name))
            triggered = skill.get("triggered")
            options = [triggered] if isinstance(triggered, dict) else triggered if isinstance(triggered, list) else []
            if not any(isinstance(option, dict) and (option.get("multiple") or option.get("skill_power_by_count")) for option in options):
                non_stacking_skills.append(index)
    COMMAND_TIMING["trait_skill_lookup_ms"] = (time.perf_counter() - started) * 1000
    if not attack_skills:
        raise ValueError("我方当前技能中没有可用于特性对齐的攻击技能")

    started = time.perf_counter()
    defender_args = unit_args._defender_args(defender)
    COMMAND_TIMING["trait_defender_args_ms"] = (time.perf_counter() - started) * 1000
    min_stacks = max(0, min(99, int(payload.get("min_stacks", 0))))
    max_stacks = max(0, min(99, int(payload.get("max_stacks", 99))))
    if min_stacks > max_stacks:
        raise ValueError("特性层数搜索范围无效")
    candidates = []
    attacker_args_ms = 0.0
    battle_damage_ms = 0.0
    battle_damage_calls = 0
    # 与特性层数输入框一致，只穷举指定范围；技能叠层、buff、触发选择均保持原值。
    for stacks in range(min_stacks, max_stacks + 1):
        powers = [[] for _ in range(4)]
        for index, name in attack_skills:
            started = time.perf_counter()
            attacker_args = unit_args._attacker_args({**attacker, "current_skill": name, "trait_stacks": stacks})
            attacker_args_ms += (time.perf_counter() - started) * 1000
            started = time.perf_counter()
            results = battle_damage(
                **attacker_args,
                **defender_args,
                weather=payload.get("weather") or "none",
                powers_only=True,
            )
            battle_damage_ms += (time.perf_counter() - started) * 1000
            battle_damage_calls += 1
            powers[index] = sorted({
                int(item["effective_power"])
                for item in results
                if isinstance(item.get("effective_power"), (int, float))
            })
        candidates.append({"stacks": stacks, "powers": powers})
    COMMAND_TIMING["trait_attacker_args_ms"] = attacker_args_ms
    COMMAND_TIMING["trait_battle_damage_ms"] = battle_damage_ms
    COMMAND_TIMING["trait_battle_damage_calls"] = float(battle_damage_calls)
    COMMAND_TIMING["trait_candidate_count"] = float(len(candidates))
    COMMAND_TIMING["trait_total_ms"] = (
        COMMAND_TIMING.get("trait_runtime_ms", 0.0)
        + COMMAND_TIMING.get("trait_skill_lookup_ms", 0.0)
        + COMMAND_TIMING.get("trait_defender_args_ms", 0.0)
        + attacker_args_ms
        + battle_damage_ms
    )

    # 比较实际计算结果，覆盖技能属性转换、对方防御增减、逐次威力等间接影响。
    # 单纯增加连击/伤害、速度等不会改变显示威力，不能拿来反推特性层数。
    affected = [index for index, _ in attack_skills if any(
        candidate["powers"][index] != candidates[0]["powers"][index]
        for candidate in candidates[1:]
    )]
    if min_stacks == 0 and not affected:
        raise ValueError("当前特性叠层不影响所携技能的显示威力，无法进行特性对齐")
    return {"traitName": runtime.get("name") or "当前特性", "candidates": candidates, "affectedSkills": affected, "nonStackingSkills": non_stacking_skills}


def calculate_enemy_attack_skills(payload: dict[str, Any]) -> dict[str, Any]:
    """Return every damage branch and stack trial for the Ctrl+K table."""
    from itertools import product

    from core.damresult import battle_damage, get_personality_bonus_for_attr, parse_personality
    from core.find_pets import pets_dataset
    from core.skill_finder import resolve_skill, skill_dataset

    attacker = payload.get("attacker") or {}
    defender = payload.get("defender") or {}
    target_hp = float(payload.get("target_hp") or 0)
    weather = payload.get("weather") or "none"
    selected_skill = str(payload.get("skill_name") or "").strip()

    defender_args = unit_args._defender_args(defender)
    suffix_order = ["++", "+", ""]
    max_hp = 0

    def suffix_for_result(label: str, skill_type: str) -> str:
        if label.startswith("加") and "天分加性格" in label:
            return "++"
        if label.startswith("加") and "天分" in label:
            return "+"
        if label.startswith("减"):
            return "-"
        if label.startswith("正常"):
            return ""
        # A configured personality without a built-in scenario label is returned as「指定攻击」.
        if label.startswith("指定"):
            attr_name = "atk" if skill_type == "物攻" else "mag"
            iv = ((attacker.get("iv") or {}).get(attr_name))
            personality = parse_personality(attacker.get("personality_bouns"), attacker.get("personality_down"))
            personality_value = get_personality_bonus_for_attr(personality, attr_name)
            if personality_value is not None and personality_value < 0:
                return "-"
            if iv is not None and iv > 0:
                return "++" if personality_value and personality_value > 0 else "+"
            return ""
        return ""

    def stack_dimensions(skill_data: dict[str, Any]) -> list[tuple[int, int]]:
        triggered = skill_data.get("triggered")
        options = [triggered] if isinstance(triggered, dict) else triggered if isinstance(triggered, list) else []
        return [
            (index, len(option["skill_power_by_count"]) - 1 if isinstance(option.get("skill_power_by_count"), list) and option["skill_power_by_count"] else 10)
            for index, option in enumerate(options)
            if isinstance(option, dict) and (bool(option.get("multiple")) or bool(option.get("skill_power_by_count")))
        ]

    def stack_vectors(dimensions: list[tuple[int, int]]) -> list[list[int]]:
        if not dimensions:
            return [[]]
        vectors = []
        for counts in product(*(range(maximum + 1) for _, maximum in dimensions)):
            values = [0] * (dimensions[-1][0] + 1)
            for (index, _), count in zip(dimensions, counts):
                values[index] = count
            vectors.append(values)
        vectors.sort(key=lambda values: (sum(values), max(values, default=0), values))
        return vectors

    def cell_for_result(item: dict[str, Any], stacks: list[int]):
        combo = item.get("combo") or 1
        usage_count = item.get("usage_time") or 1
        extra_damage = (item.get("starfall") or {}).get("damage", 0)
        usage_results = item.get("usage_results") or [{
            "effective_power": item.get("effective_power"),
            "combo": combo,
            "damage": (item.get("damage", 0) - extra_damage) / usage_count,
        }] * usage_count
        hit_segments = [{
            "power": usage.get("effective_power"),
            "combo": usage.get("combo") or 1,
            "damage": usage.get("damage", 0) / (usage.get("combo") or 1),
        } for usage in usage_results]
        return {
            "skillPower": item.get("effective_power"),
            "damage": item.get("damage"),
            "combo": combo,
            "hitSegments": hit_segments,
            "totalSkillPower": sum(segment["power"] * segment["combo"] for segment in hit_segments if segment["power"] is not None),
            "extraDamage": extra_damage,
            "stacks": sum(stacks),
            "stackValues": stacks,
        }

    # Ctrl+K 按敌方精灵原形态取技能库，不随萌化或退化改变。
    attacker_pet = pets_dataset.find(attacker.get("name") or "")
    library_names: list[str] = []
    if isinstance(attacker_pet, dict):
        for entry in attacker_pet.get("skills") or []:
            raw_skill = entry.get("skill_name") if isinstance(entry, dict) else entry
            name = str(raw_skill or "").strip()
            if name:
                library_names.append(name)
    if not library_names:
        library_names = [str(raw_name or "").strip() for raw_name in attacker.get("skills") or []]
    if selected_skill:
        library_names = [selected_skill]

    profiles: dict[str, list[dict[str, Any]]] = {"物攻": [], "魔攻": []}
    seen = set()
    for raw_name in library_names:
        skill_name = str(raw_name or "").strip()
        if not skill_name or skill_name in seen:
            continue
        seen.add(skill_name)
        skill_data = skill_dataset.find_skill(skill_name)
        if not isinstance(skill_data, dict) or skill_data.get("type") not in {"物攻", "魔攻"}:
            continue
        dimensions = stack_dimensions(skill_data)
        attacker_args = unit_args._attacker_args({**attacker, "current_skill": skill_name})
        branches: dict[int, dict[str, Any]] = {}
        for stacks in stack_vectors(dimensions):
            multiple = stacks if dimensions else attacker_args.get("multiple", 0)
            # Stack trials (including discrete energy-count tables such as 魔能爆)
            # must resolve against this trial's count, never a cached/base case.
            cases = resolve_skill(
                skill_data, multiple=multiple, usage_mode_choice=attacker_args.get("usage_mode_choice"),
            ) if dimensions else skill_data.get("resolved_cases") or resolve_skill(
                skill_data, multiple=multiple, usage_mode_choice=attacker_args.get("usage_mode_choice"),
            )
            # Stable case IDs keep a stacking base branch separate from real trigger branches.
            resolved = []
            for index, case in enumerate(cases):
                # Some attack skills only gain power when a trigger applies (for
                # example, a skill_power_plus branch with no base power). The
                # untriggered case has no damage to calculate, and passing it to
                # battle_damage raises "必须提供 skill_power 或 hp" for the
                # entire Ctrl+K request. Keep any calculable trigger branches.
                if case.get("skill_power") is None:
                    continue
                if index not in branches:
                    branches[index] = {
                        "skillName": skill_name,
                        "caseLabel": (case.get("case_label") or case.get("trigger_label") or ("非触发情况" if index == 0 else "触发情况")) if len(cases) > 1 else case.get("case_label") or case.get("trigger_label") or "",
                        "triggered": bool(case.get("is_triggered") or case.get("trigger_label") or index > 0),
                        "description": skill_data.get("description") or "",
                        "element": skill_data.get("element") or "普通",
                        "stackable": bool(dimensions),
                        "columns": [{"label": suffix, "candidates": []} for suffix in suffix_order],
                    }
                resolved.append({**case, "case_label": str(index)})
            if not resolved:
                continue
            results = battle_damage(
                **{**attacker_args, "multiple": multiple}, **defender_args, weather=weather,
                skill_data_override={**skill_data, "resolved_cases": resolved},
            )
            for item in results:
                max_hp = max(max_hp, *(float(hp.get("hp") or 0) for hp in item.get("hp_results") or [{}]))
                suffix = suffix_for_result(item.get("atk_label", ""), skill_data["type"])
                if suffix not in suffix_order:
                    continue
                branch = branches[int(item["case_label"])]
                branch["columns"][suffix_order.index(suffix)]["candidates"].append(cell_for_result(item, stacks))
        for branch in branches.values():
            if any(column["candidates"] for column in branch["columns"]):
                profiles[skill_data["type"]].append(branch)

    groups = []
    for attack_type in ("物攻", "魔攻"):
        skills = profiles[attack_type]
        if not skills:
            continue
        skills.sort(key=lambda skill: (-max(
            (cell["totalSkillPower"] for column in skill["columns"] for cell in column["candidates"] if cell["stacks"] == 0), default=0,
        ), skill["skillName"], skill["caseLabel"]))
        groups.append({"attackType": attack_type, "skills": skills})
    return {"targetHp": target_hp, "maxHp": max_hp, "groups": groups}


def calculate_watch_advantages(payload: dict[str, Any]) -> dict[str, float]:
    """Resolve current defending form and reuse the battle type chart."""
    from core.ele_advantage import Type, TypeChart
    from core.find_pets import pets_dataset

    defender = payload.get("defender") or {}
    mega_form = (defender.get("mega_form") or "").strip()
    pet = pets_dataset.find(
        mega_form or defender.get("name", ""),
        devolution=int(defender.get("devolution", 0) or 0),
        mega=bool(defender.get("mega", False)) and not mega_form,
    )
    if not pet:
        raise ValueError("未找到当前我方精灵，无法计算克制技能")
    return {element.name: TypeChart.calc([element.name], pet["elements"]) for element in Type}


def calculate_willpower(payload: dict[str, Any]) -> dict[str, Any]:
    """Calculate only distinct relation/STAB cases, then reuse them for all 18 elements."""
    from core.will_power import WILLPOWER_ELEMENTS, willpower_skill_cases
    from core.calshuxing import calc_attr
    from core.damresult import battle_damage, parse_personality, get_personality_bonus_for_attr
    from core.ele_advantage import TypeChart
    from core.find_pets import pets_dataset
    from core.trait_runtime import trait_level

    attacker = payload.get("attacker") or {}
    defender = payload.get("defender") or {}
    weather = payload.get("weather") or "none"
    allowed_elements = WILLPOWER_ELEMENTS
    bloodline = (attacker.get("bloodline") or "").strip()
    if payload.get("restrict_to_bloodline") and bloodline:
        allowed_elements = tuple(element for element in WILLPOWER_ELEMENTS if bloodline == f"{element}系血脉")
        if not allowed_elements:
            raise ValueError(f"{bloodline}无法使用愿力")
    attacker_data = pets_dataset.find(attacker.get("name"), devolution=attacker.get("devolution", 0), mega=attacker.get("mega", False))
    defender_data = pets_dataset.find(defender.get("name"), devolution=defender.get("devolution", 0), mega=defender.get("mega", False))
    attacker_args = unit_args._attacker_args(attacker)
    personality = parse_personality(attacker.get("personality_bouns"), attacker.get("personality_down"))
    iv = attacker.get("iv") or {}
    trait_effects = (attacker_args.get("attacker_trait_runtime") or {}).get("resolved_effects", [])

    def final_attack_value(attribute: str, buff_key: str) -> float:
        value = calc_attr(attribute, attacker_data[attribute], iv.get(attribute) or 0, level=trait_level(attacker_args.get("attacker_trait_runtime")), personality_bonus=get_personality_bonus_for_attr(personality, attribute))
        # Passive/self trait stat buffs contribute to the type decision before damage is calculated.
        trait_buff = sum(
            float(effect.get("value", 0) or 0)
            for effect in trait_effects
            if isinstance(effect, dict)
            and effect.get("kind") == "stat_buff"
            and attribute in effect.get("stats", [])
            and effect.get("target") in {"self", "all", "attacker"}
        )
        return value * (1 + (attacker.get(buff_key, 0) or 0) / 100 + trait_buff)

    # Compare final offensive values. Equal values intentionally select magic.
    atk = final_attack_value("atk", "phys_atk_buff")
    mag = final_attack_value("mag", "mag_atk_buff")
    attack_type = "atk" if atk > mag else "mag"
    cases = willpower_skill_cases(attack_type)
    cache: dict[tuple[float, bool, bool], list[dict[str, Any]]] = {}
    elements = []
    for element in allowed_elements:
        advantage = TypeChart.calc([element], defender_data["elements"])
        has_stab = element in attacker_data["elements"]
        key = (advantage, has_stab, element == "光" and bool(attacker.get("light_power_buff")))
        if key not in cache:
            skill_data = {"name": "愿力", "effect": "攻击", "resolved_cases": [{**case, "element": element} for case in cases]}
            cache[key] = battle_damage(**attacker_args, **unit_args._defender_args(defender), weather=weather, skill_data_override=skill_data)
        elements.append({"element": element, "advantage": advantage, "has_stab": has_stab, "results": cache[key]})
    return {"attack_type": attack_type, "elements": elements}


def calculate_required_power(payload: dict[str, Any]) -> dict[str, Any]:
    from core.damresult import battle_required_power
    from core.find_pets import pets_dataset

    # 判死由当前防御方攻击当前攻击方；输入的是我方（当前攻击方）的血量。
    target = payload.get("attacker") or {}
    killer = payload.get("defender") or {}
    target_hp = float(payload.get("target_hp") or 0)
    weather = payload.get("weather") or "none"
    killer_args = unit_args._attacker_args(killer)
    # 判死表固定枚举敌方物攻/魔攻的四种天分与性格档位，不使用其当前指定值。
    killer_args["attacker_iv"] = {**(killer_args.get("attacker_iv") or {}), "atk": None, "mag": None}
    killer_args["attacker_personality_bouns"] = None
    killer_args["attacker_personality_down"] = None
    target_args = unit_args._defender_args(target)
    killer_data = pets_dataset.find(killer_args["attacker_name"], devolution=killer_args["attacker_devolution"], mega=killer_args["attacker_mega"])
    element = (killer_data.get("elements") or ["普通"])[0]
    rows = []
    for attack_type, label in (("物攻", "物攻"), ("魔攻", "魔攻")):
        skill_data = {"name": f"判死{label}", "effect": "攻击", "resolved_cases": [{"case_label": "判死", "is_triggered": False, "skill_power": 1, "type": attack_type, "element": element}]}
        results = battle_required_power(target_hp, **killer_args, **target_args, weather=weather, skill_data_override=skill_data)
        for result in results:
            rows.append({"attack_type": label, "attacker_label": result["atk_label"], "required_power": result["required_power"]})
    return {"target_hp": target_hp, "rows": rows}


def calculate_compact_required_power(payload: dict[str, Any]) -> dict[str, Any]:
    import math

    from core.damresult import (
        battle_damage,
        calculate_damage,
        generate_atk_scenarios,
        generate_def_scenarios,
        generate_hp_scenarios,
        parse_personality,
        resolve_personality_candidates,
    )
    from core.calshuxing import calc_attr
    from core.find_pets import pets_dataset

    attacker = payload.get("attacker") or {}
    defender = payload.get("defender") or {}
    health_percent = max(1, min(100, int(round(float(payload.get("health_percent") or 100)))))
    weather = payload.get("weather") or "none"
    base_attacker_args = unit_args._attacker_args(attacker)
    base_defender_args = unit_args._defender_args(defender)
    attacker_data = pets_dataset.find(
        base_attacker_args["attacker_name"],
        devolution=base_attacker_args["attacker_devolution"],
        mega=base_attacker_args["attacker_mega"],
    )
    element = (attacker_data.get("elements") or ["普通"])[0]

    attacker_iv = base_attacker_args.get("attacker_iv") or {}
    attacker_personality = parse_personality(
        base_attacker_args.get("attacker_personality_bouns"),
        base_attacker_args.get("attacker_personality_down"),
    )
    has_attack_talent = any(attacker_iv.get(stat) is not None for stat in ("atk", "mag"))
    if not has_attack_talent and not attacker_personality:
        return {
            "health_percent": health_percent,
            "hp_labels": ["加生命天分加性格", "加生命天分"],
            "rows": [],
            "warning": "警告：我方未配置物攻/魔攻天分和性格，无法计算击杀威力",
        }
    defender_iv = base_defender_args.get("defender_iv") or {}
    hp_candidates = resolve_personality_candidates(
        base_defender_args.get("defender_personality_bouns"),
        base_defender_args.get("defender_personality_down"),
        "hp",
    )
    active_hp_labels = {
        scenario["hp_label"]
        for scenario in generate_hp_scenarios(defender_iv.get("hp"), hp_candidates)
    }

    def configured_attacker_args() -> dict[str, Any]:
        args = dict(base_attacker_args)
        iv = dict(args.get("attacker_iv") or {})
        args["attacker_iv"] = iv
        args["attacker_trait_runtime"] = None
        args["attacker_mark_state"] = {}
        args["attacker_phys_atk_buff"] = 0
        args["attacker_mag_atk_buff"] = 0
        args["power_multiplier"] = None
        args["light_power_multiplier"] = 0
        args["power_bonus"] = 0
        args["combo_plus"] = 0
        args["combo_mul"] = 1
        args["usage_time_plus"] = 0
        return args

    probe_defender_args = dict(base_defender_args)
    probe_defender_iv = dict(probe_defender_args.get("defender_iv") or {})
    probe_defender_iv["hp"] = None
    probe_defender_args["defender_iv"] = probe_defender_iv
    probe_defender_args["defender_personality_bouns"] = None
    probe_defender_args["defender_personality_down"] = None
    probe_defender_args["defender_trait_runtime"] = None
    probe_defender_args["defender_phys_def_buff"] = 0
    probe_defender_args["defender_mag_def_buff"] = 0
    probe_defender_args["defender_starfall_mark_stacks"] = 0
    probe_skill = {
        "name": "精简计算生命探测",
        "effect": "攻击",
        "resolved_cases": [{"case_label": "探测", "is_triggered": False, "skill_power": 1, "type": "物攻", "element": element}],
    }
    hp_probe = battle_damage(
        **configured_attacker_args(),
        **probe_defender_args,
        weather=weather,
        skill_data_override=probe_skill,
    )
    hp_results = hp_probe[0]["hp_results"] if hp_probe else []
    hp_scenarios = []
    seen_hp = set()
    for item in hp_results:
        hp = int(item["hp"])
        if hp in seen_hp:
            continue
        seen_hp.add(hp)
        hp_scenarios.append({"label": item["hp_label"], "hp": hp})
    if len(hp_scenarios) < 2:
        raise ValueError("无法生成两种敌方血量场景")

    def hp_interval(max_hp: int) -> tuple[int, int]:
        low = max(1, math.floor((health_percent - 1) * max_hp / 100) + 1)
        high = max(low, math.floor(health_percent * max_hp / 100))
        return low, high

    defender_data = pets_dataset.find(
        base_defender_args["defender_name"],
        devolution=base_defender_args["defender_devolution"],
        mega=base_defender_args["defender_mega"],
    )
    if not defender_data:
        raise ValueError("未找到敌方精灵，无法计算击杀威力")

    def raw_required_power(atk: int, defense: int, target_hp: int) -> int:
        result = calculate_damage(
            atk=atk,
            defense=defense,
            hp=target_hp,
            power_multiplier=None,
            power_bonus=0,
            atk_buff=0,
            enemy_def_buff=0,
            damage_reductions=None,
            type_bonus=0,
            advantage=1,
            combo=1,
            usage_time=1,
            atk_lv=60,
        )
        return int(result["required_skill_power_ceil"])

    rows = []
    defense_scenarios = (("防御+", 10, False), ("防御", 0, False), ("防御-", 0, True))
    attack_scenarios = (("物攻", "atk", "def"), ("魔攻", "mag", "res"))
    for defense_label, defense_iv, defense_down in defense_scenarios:
        row: dict[str, Any] = {"defense_label": defense_label, "physical": [None, None], "magical": [None, None]}
        for attack_type, attack_attribute, defense_attribute in attack_scenarios:
            stat_label = "防御" if defense_attribute == "def" else "魔抗"
            expected_def_label = f"减{stat_label}性格" if defense_down else f"加{stat_label}天分" if defense_iv else f"正常{stat_label}"
            defense_iv_value = defender_iv.get(defense_attribute)
            defense_candidates = resolve_personality_candidates(
                base_defender_args.get("defender_personality_bouns"),
                base_defender_args.get("defender_personality_down"),
                defense_attribute,
            )
            defense_scenario = next(
                (
                    scenario
                    for scenario in generate_def_scenarios(defense_iv_value, defense_candidates, defense_attribute)
                    if scenario["def_label"] == expected_def_label
                ),
                None,
            )
            if defense_scenario is None:
                continue
            attack_candidates = resolve_personality_candidates(
                base_attacker_args.get("attacker_personality_bouns"),
                base_attacker_args.get("attacker_personality_down"),
                attack_attribute,
            )
            attack_scenarios = generate_atk_scenarios(
                attacker_iv.get(attack_attribute),
                attack_candidates,
                attack_attribute,
            )
            attack_values = [
                calc_attr(
                    attr_name=attack_attribute,
                    race_value=attacker_data[attack_attribute],
                    iv=scenario["atk_iv"],
                    level=60,
                    personality_bonus=scenario["atk_personality"],
                )
                for scenario in attack_scenarios
            ]
            if not attack_values:
                continue
            defense = calc_attr(
                attr_name=defense_attribute,
                race_value=defender_data[defense_attribute],
                iv=defense_scenario["def_iv"],
                level=60,
                star=5,
                personality_bonus=defense_scenario["def_personality"],
            )
            bounds: list[dict[str, int] | None] = []
            for hp_scenario in hp_scenarios[:2]:
                if hp_scenario["label"] not in active_hp_labels:
                    bounds.append(None)
                    continue
                low_hp, high_hp = hp_interval(hp_scenario["hp"])
                bounds.append({
                    "min": min(raw_required_power(atk, defense, low_hp) for atk in attack_values),
                    "max": max(raw_required_power(atk, defense, high_hp) for atk in attack_values),
                })
            row["physical" if attack_type == "物攻" else "magical"] = bounds
        rows.append(row)

    return {
        "health_percent": health_percent,
        "hp_labels": [scenario["label"] for scenario in hp_scenarios[:2]],
        "rows": rows,
        "warning": None,
    }


def calculate_compact_death_power(payload: dict[str, Any]) -> dict[str, Any]:
    from core.calshuxing import calc_attr
    from core.damresult import (
        calculate_damage,
        generate_atk_scenarios,
        generate_def_scenarios,
        parse_personality,
        resolve_personality_candidates,
    )
    from core.find_pets import pets_dataset

    target = payload.get("attacker") or {}
    killer = payload.get("defender") or {}
    recognized_hp = int(payload.get("target_hp") or 0)

    target_args = unit_args._defender_args(target)
    attacker_args = unit_args._attacker_args(killer)
    attacker_args.update({
        "attacker_phys_atk_buff": 0,
        "attacker_mag_atk_buff": 0,
        "attacker_trait_runtime": None,
        "attacker_mark_state": {},
        "power_multiplier": None,
        "light_power_multiplier": 0,
        "power_bonus": 0,
        "combo_plus": 0,
        "combo_mul": 1,
        "usage_time_plus": 0,
    })
    target_args.update({
        "defender_trait_runtime": None,
        "defender_phys_def_buff": 0,
        "defender_mag_def_buff": 0,
        "defender_starfall_mark_stacks": 0,
    })
    target_iv = dict(target_args.get("defender_iv") or {})

    for stat in ("hp", "def", "res"):
        if target_iv.get(stat) is None:
            target_iv[stat] = 0
    target_args["defender_iv"] = target_iv

    target_personality = parse_personality(
        target_args.get("defender_personality_bouns"),
        target_args.get("defender_personality_down"),
    )
    used_stats = set(target_personality)
    if not any(value > 0 for value in target_personality.values()):
        target_personality["spd"] = 0.2
        used_stats.add("spd")
    if not any(value < 0 for value in target_personality.values()):
        marker = next(stat for stat in ("spd", "atk", "mag") if stat not in used_stats)
        target_personality[marker] = -0.1
    positive = next(((stat, value) for stat, value in target_personality.items() if value > 0), None)
    negative = next(((stat, value) for stat, value in target_personality.items() if value < 0), None)
    target_args["defender_personality_bouns"] = f"{positive[0]}:{positive[1]}" if positive else None
    target_args["defender_personality_down"] = f"{negative[0]}:{abs(negative[1])}" if negative else None

    target_data = pets_dataset.find(
        target_args["defender_name"],
        devolution=target_args["defender_devolution"],
        mega=target_args["defender_mega"],
    )
    if not target_data:
        raise ValueError("未找到我方精灵，无法计算判死威力")
    max_hp = int(calc_attr(
        attr_name="hp",
        race_value=target_data["hp"],
        iv=target_iv["hp"],
        level=60,
        star=5,
        personality_bonus=target_personality.get("hp", 0),
    ))
    target_hp = recognized_hp if recognized_hp > 0 else max_hp
    health_source = "recognized" if recognized_hp > 0 else "maximum"

    killer_data = pets_dataset.find(
        attacker_args["attacker_name"],
        devolution=attacker_args["attacker_devolution"],
        mega=attacker_args["attacker_mega"],
    )
    if not killer_data:
        raise ValueError("未找到敌方精灵，无法计算判死威力")

    def required_powers(attack_stat: str, defense_stat: str) -> list[dict[str, Any]]:
        attack_candidates = resolve_personality_candidates(
            attacker_args.get("attacker_personality_bouns"),
            attacker_args.get("attacker_personality_down"),
            attack_stat,
        )
        defense_candidates = resolve_personality_candidates(
            target_args.get("defender_personality_bouns"),
            target_args.get("defender_personality_down"),
            defense_stat,
        )
        attack_scenarios = generate_atk_scenarios(
            (attacker_args.get("attacker_iv") or {}).get(attack_stat),
            attack_candidates,
            attack_stat,
        )
        defense_scenarios = generate_def_scenarios(
            target_iv.get(defense_stat),
            defense_candidates,
            defense_stat,
        )
        if not attack_scenarios or len(defense_scenarios) != 1:
            raise ValueError("没有可用的攻击与防御场景")
        defense_scenario = defense_scenarios[0]
        defense = calc_attr(
            attr_name=defense_stat,
            race_value=target_data[defense_stat],
            iv=defense_scenario["def_iv"],
            level=60,
            star=5,
            personality_bonus=defense_scenario["def_personality"],
        )
        labels = {
            f"加{('攻击' if attack_stat == 'atk' else '魔攻')}天分加性格": "攻击++",
            f"加{('攻击' if attack_stat == 'atk' else '魔攻')}天分": "攻击+",
            f"正常{('攻击' if attack_stat == 'atk' else '魔攻')}": "攻击",
        }
        by_label = {}
        for scenario in attack_scenarios:
            atk = calc_attr(
                attr_name=attack_stat,
                race_value=killer_data[attack_stat],
                iv=scenario["atk_iv"],
                level=60,
                personality_bonus=scenario["atk_personality"],
            )
            result = calculate_damage(
                atk=atk,
                defense=defense,
                hp=target_hp,
                power_multiplier=None,
                power_bonus=0,
                atk_buff=0,
                enemy_def_buff=0,
                damage_reductions=None,
                type_bonus=0,
                advantage=1,
                combo=1,
                usage_time=1,
                atk_lv=60,
            )
            label = labels.get(scenario["atk_label"], scenario["atk_label"])
            by_label[label] = int(result["required_skill_power_ceil"])
        return [
            {"attack_label": label, "required_power": by_label[label]}
            for label in ("攻击++", "攻击+", "攻击")
            if label in by_label
        ]

    return {
        "target_hp": target_hp,
        "max_hp": max_hp,
        "health_source": health_source,
        "physical": required_powers("atk", "def"),
        "magical": required_powers("mag", "res"),
    }
