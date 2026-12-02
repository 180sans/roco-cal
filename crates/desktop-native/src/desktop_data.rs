//! Desktop data operations. Battle formulas and trait runtime stay in Python.
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

pub type Result<T> = std::result::Result<T, String>;

/// User sections override one level; nested objects are replaced, not deep-merged.
pub fn merge_config_sections(defaults: &mut Value, user: &Map<String, Value>) {
    for (key, value) in user {
        if let (Some(target), Some(values)) = (defaults[key].as_object_mut(), value.as_object()) {
            target.extend(values.clone());
        } else {
            defaults[key] = value.clone();
        }
    }
}

#[cfg(test)]
mod config_merge_tests {
    use super::*;

    #[test]
    fn preserves_defaults_and_unknown_keys() {
        let mut defaults = json!({"replay": {"a": 1, "b": 2}, "unknown": true});
        merge_config_sections(&mut defaults, json!({"replay": {"b": 3, "extra": 4}}).as_object().unwrap());
        assert_eq!(defaults, json!({"replay": {"a": 1, "b": 3, "extra": 4}, "unknown": true}));
    }

    #[test]
    fn replaces_nested_objects_without_deep_merge() {
        let mut defaults = json!({"ui_tokens": {"nested": {"x": 1}}});
        merge_config_sections(&mut defaults, json!({"ui_tokens": {"nested": {"y": 2}}}).as_object().unwrap());
        assert_eq!(defaults, json!({"ui_tokens": {"nested": {"y": 2}}}));
    }

    #[test]
    fn preserves_scalar_and_null_overrides() {
        let mut defaults = json!({"scalar": 1, "section": {"a": 1}});
        merge_config_sections(&mut defaults, json!({"scalar": {"b": false}, "section": null, "new": 0}).as_object().unwrap());
        assert_eq!(defaults, json!({"scalar": {"b": false}, "section": null, "new": 0}));
    }
}

#[cfg(test)]
mod forbidden_skill_tests {
    use super::*;

    #[test]
    fn removes_forbidden_skills_and_pet_references() {
        let mut skills = vec![
            json!({"name":"花火","forbiddance":true}),
            json!({"name":"抓挠"}),
        ];
        let mut pets = vec![json!({
            "name":"测试精灵",
            "skills":[{"skill_name":"花火"},{"skill_name":"抓挠"}]
        })];

        remove_forbidden_skills(&mut skills, &mut pets);

        assert_eq!(skills, vec![json!({"name":"抓挠"})]);
        assert_eq!(pets[0]["skills"], json!([{"skill_name":"抓挠"}]));
    }
}

pub fn text(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}
pub fn truth(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}
fn remove_forbidden_skills(skills: &mut Vec<Value>, pets: &mut [Value]) {
    let forbidden: BTreeSet<String> = skills
        .iter()
        .filter(|skill| truth(&skill["forbiddance"]))
        .map(|skill| text(&skill["name"]).to_owned())
        .collect();
    skills.retain(|skill| !truth(&skill["forbiddance"]));
    for pet in pets {
        if let Some(pet_skills) = pet.get_mut("skills").and_then(Value::as_array_mut) {
            pet_skills.retain(|skill| !forbidden.contains(text(&skill["skill_name"])));
        }
    }
}
fn array(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or(&[])
}

fn trigger_affects_power(option: &Value) -> bool {
    fn numeric(value: &Value) -> Option<f64> {
        match value {
            Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
            Value::Number(n) => n.as_f64(),
            Value::String(s) => {
                let s = s.trim();
                if let Some(percent) = s.strip_suffix('%') {
                    percent.trim().parse::<f64>().ok().map(|n| n / 100.0)
                } else {
                    s.parse::<f64>().ok()
                }
            }
            _ => None,
        }
    }
    let table = array(&option["skill_power_by_count"]);
    if let Some(first) = table.first() {
        return table
            .iter()
            .skip(1)
            .any(|value| numeric(value) != numeric(first));
    }
    // OCR power cannot identify combo, usage, cost or damage-only stacks.
    [
        ("skill_power_plus", 0.0),
        ("skill_power_mul", 1.0),
        ("power_multiplier", 0.0),
        ("power_multiplier_plus", 0.0),
        ("power_multiplier_mul", 1.0),
        ("mini_advantage_plus", 0.0),
        ("mini_advantage_mul", 1.0),
    ]
    .iter()
    .any(|(key, identity)| numeric(&option[*key]).is_some_and(|value| value != *identity))
}
fn integer(v: &Value) -> i64 {
    v.as_i64()
        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
        .unwrap_or(0)
}
fn string_default(v: &Value, fallback: &str) -> String {
    if truth(v) {
        text(v).trim().to_owned()
    } else {
        fallback.to_owned()
    }
}
fn label(p: &Value) -> String {
    format!("{}{}", text(&p["id"]), text(&p["name"]))
}
fn load(path: &Path, fallback: Value) -> Result<Value> {
    if !path.exists() {
        return Ok(fallback);
    }
    let source = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(source.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("{}: {e}", path.display()))
}
fn save(path: &Path, value: &Value) -> Result<()> {
    std::fs::create_dir_all(path.parent().ok_or("Invalid data path")?)
        .map_err(|e| e.to_string())?;
    std::fs::write(
        path,
        serde_json::to_string_pretty(value).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}
fn json_files(path: &Path) -> Result<Vec<PathBuf>> {
    if !path.exists() {
        return Ok(vec![]);
    }
    let mut files = std::fs::read_dir(path)
        .map_err(|e| format!("{}: {e}", path.display()))?
        .map(|e| e.map(|e| e.path()).map_err(|e| e.to_string()))
        .collect::<Result<Vec<_>>>()?;
    files.retain(|p| {
        p.is_file()
            && p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("json"))
    });
    files.sort_by(|a, b| a.file_name().cmp(&b.file_name()));
    Ok(files)
}
fn trait_files(path: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    if !path.exists() {
        return Ok(());
    }
    for entry in std::fs::read_dir(path).map_err(|e| e.to_string())? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.is_dir() {
            trait_files(&path, out)?;
        } else if path.extension().is_some_and(|s| s == "json") {
            out.push(path);
        }
    }
    Ok(())
}

pub struct DesktopData {
    pub root: PathBuf,
    pub user: PathBuf,
    pets: Vec<Value>,
    skills: Vec<Value>,
    traits: Vec<Value>,
    loaded: bool,
}

// Resolve against the raw records before updating the cache so every caller
// (skill picker, summaries and team-code matching) sees the inherited skills.
fn inherit_mega_skills(pets: &mut [Value]) -> Result<()> {
    let updates = {
        let by_label: BTreeMap<_, _> = pets.iter().map(|p| (label(p), p)).collect();
        let mut updates = vec![];
        for (index, pet) in pets.iter().enumerate() {
            if text(&pet["evolution"]["stage"]) != "mega" {
                continue;
            }
            let mut current = pet;
            let mut visited = BTreeSet::new();
            while text(&current["evolution"]["stage"]) == "mega" {
                let current_label = label(current);
                if !visited.insert(current_label.clone()) {
                    return Err(format!("首领技能继承存在循环：{current_label}"));
                }
                let previous = array(&current["evolution"]["prev"]);
                if previous.len() != 1 || !previous[0].is_string() {
                    return Err(format!("首领技能继承需要唯一原形态：{current_label}"));
                }
                let base = text(&previous[0]);
                current = by_label
                    .get(base)
                    .copied()
                    .ok_or_else(|| format!("首领技能继承找不到原形态：{current_label} → {base}"))?;
            }
            let skills = current
                .get("skills")
                .filter(|v| v.is_array())
                .ok_or_else(|| format!("首领技能继承的原形态技能组无效：{}", label(current)))?;
            updates.push((index, skills.clone()));
        }
        updates
    };
    for (index, skills) in updates {
        pets[index]["skills"] = skills;
    }
    Ok(())
}

#[cfg(test)]
mod mega_skill_tests {
    use super::*;

    #[test]
    fn branches_inherit_full_entries_and_keep_their_own_form() {
        let mut pets = vec![
            json!({"id":"004","name":"原形态","skills":[{"skill_name":"斩断","unlock_condition":"技能石"}]}),
            json!({"id":"004","name":"同编号异形","skills":[{"skill_name":"异形技能"}]}),
            json!({"id":"004","name":"首领甲","atk":134,"特性":"首领特性","evolution":{"stage":"mega","prev":["004原形态"]},"skills":[{"skill_name":"旧错误技能"}]}),
            json!({"id":"004","name":"首领乙","evolution":{"stage":"mega","prev":["004原形态"]}}),
        ];
        let original_base = pets[0].clone();
        let other_form = pets[1].clone();
        inherit_mega_skills(&mut pets).unwrap();
        assert_eq!(pets[0], original_base);
        assert_eq!(pets[1], other_form);
        assert_eq!(pets[2]["skills"], original_base["skills"]);
        assert_eq!(pets[3]["skills"], original_base["skills"]);
        assert_eq!(pets[2]["atk"], 134);
        assert_eq!(pets[2]["特性"], "首领特性");
        pets[2]["skills"][0]["skill_name"] = json!("修改副本");
        assert_eq!(pets[0], original_base);
        assert_eq!(pets[3]["skills"], original_base["skills"]);
    }

    #[test]
    fn follows_inheritance_chain_without_using_stale_skills() {
        let mut pets = vec![
            json!({"id":"004","name":"原形态","skills":[{"skill_name":"新技能"}]}),
            json!({"id":"004","name":"首领甲","evolution":{"stage":"mega","prev":["004原形态"]},"skills":[{"skill_name":"旧技能"}]}),
            json!({"id":"004","name":"首领乙","evolution":{"stage":"mega","prev":["004首领甲"]}}),
        ];
        inherit_mega_skills(&mut pets).unwrap();
        assert_eq!(pets[1]["skills"], pets[0]["skills"]);
        assert_eq!(pets[2]["skills"], pets[0]["skills"]);
    }

    #[test]
    fn invalid_sources_fail_before_changing_any_pet() {
        for previous in [
            json!([]),
            json!(["004不存在"]),
            json!(["004原形态", "004其他"]),
        ] {
            let mut pets = vec![
                json!({"id":"004","name":"原形态","skills":[]}),
                json!({"id":"004","name":"首领甲","evolution":{"stage":"mega","prev":["004原形态"]}}),
                json!({"id":"004","name":"首领乙","evolution":{"stage":"mega","prev":previous}}),
            ];
            let original = pets.clone();
            assert!(inherit_mega_skills(&mut pets).is_err());
            assert_eq!(pets, original);
        }
    }

    #[test]
    fn rejects_cycles() {
        let mut pets = vec![
            json!({"id":"004","name":"首领甲","evolution":{"stage":"mega","prev":["004首领乙"]}}),
            json!({"id":"004","name":"首领乙","evolution":{"stage":"mega","prev":["004首领甲"]}}),
        ];
        assert!(inherit_mega_skills(&mut pets).unwrap_err().contains("循环"));
    }
}

impl DesktopData {
    pub fn new(root: PathBuf, user: PathBuf) -> Self {
        Self {
            root,
            user,
            pets: vec![],
            skills: vec![],
            traits: vec![],
            loaded: false,
        }
    }
    fn data(&self) -> PathBuf {
        self.root.join("data")
    }
    fn ensure_loaded(&mut self) -> Result<()> {
        if self.loaded {
            return Ok(());
        }
        let mut traits = vec![];
        trait_files(&self.data().join("pets_trait_json"), &mut traits)?;
        let traits: Vec<_> = traits
            .iter()
            .filter_map(|p| load(p, Value::Null).ok())
            .filter(|v| v["特性"].is_object())
            .collect();
        let mut pets = vec![];
        for path in json_files(&self.data().join("pets_w_skill_json"))? {
            if let Ok(mut p) = load(&path, Value::Null) {
                if !p.is_object() {
                    continue;
                }
                if !p["特性"].is_object() {
                    let name = text(&p["特性"]).trim();
                    if let Some(t) = traits.iter().find(|t| text(&t["特性"]["名称"]) == name) {
                        p["特性"] = t["特性"].clone();
                    }
                }
                pets.push(p);
            }
        }
        inherit_mega_skills(&mut pets)?;
        let mut skills = vec![];
        for path in json_files(&self.data().join("skills_database"))? {
            let data = load(&path, json!([]))?;
            if let Some(items) = data.as_array() {
                skills.extend(items.iter().cloned());
            } else if data.is_object() {
                skills.push(data);
            }
        }
        remove_forbidden_skills(&mut skills, &mut pets);
        self.pets = pets;
        self.skills = skills;
        self.traits = traits;
        self.loaded = true;
        Ok(())
    }
    fn find(&self, query: &str) -> Option<&Value> {
        self.pets
            .iter()
            .find(|p| label(p) == query)
            .or_else(|| self.pets.iter().find(|p| text(&p["name"]) == query))
            .or_else(|| {
                self.pets.iter().find(|p| match &p["other_name"] {
                    Value::Object(o) => o.iter().any(|(k, v)| k == query || text(v) == query),
                    Value::Array(a) => a.iter().any(|v| text(v) == query),
                    _ => false,
                })
            })
    }
    fn final_form(&self, p: &Value) -> bool {
        if text(&p["evolution"]["stage"]) == "mega" {
            return false;
        }
        array(&p["evolution"]["next"])
            .iter()
            .filter(|n| truth(n))
            .all(|n| {
                // SpiritFinder's evolution fallback also accepts an obsolete numeric prefix.
                let q = text(n);
                let next = self
                    .find(q)
                    .or_else(|| self.find(q.trim_start_matches(|c: char| c.is_ascii_digit())));
                next.is_none_or(|p| text(&p["evolution"]["stage"]) == "mega")
            })
    }
    fn pet_summary(&self, p: &Value) -> Value {
        let t = &p["特性"];
        let name = if t.is_object() {
            text(&t["名称"])
        } else {
            text(t)
        };
        let mut result = json!({"id":p.get("id").unwrap_or(&json!("")), "name":p.get("name").unwrap_or(&json!("")), "label":label(p),
            "elements":p.get("elements").unwrap_or(&json!([])), "race":p["种族资质"],
            "traitName":name,"traitEffect":text(&t["效果"]),"evolutionStage":p["evolution"].get("stage").unwrap_or(&json!("")),
            "nextForms":p["evolution"].get("next").unwrap_or(&json!([])),"prevForms":p["evolution"].get("prev").unwrap_or(&json!([])),"evolutionChain":p["evolution"].get("chain").unwrap_or(&json!([])),
            "skillCount":array(&p["skills"]).len(),"isFinal":self.final_form(p)});
        for key in ["hp", "atk", "mag", "def", "res", "spd"] {
            result[key] = p[key].clone();
        }
        result
    }
    fn sorted_pets(&self, desc: bool) -> Vec<&Value> {
        let mut pets: Vec<_> = self
            .pets
            .iter()
            .filter(|p| !text(&p["name"]).is_empty())
            .collect();
        pets.sort_by_key(|p| {
            (
                text(&p["id"]).parse::<i64>().unwrap_or(1_000_000_000),
                text(&p["name"]),
            )
        });
        if desc {
            pets.reverse();
        }
        pets
    }
    fn presets(&self) -> Result<Value> {
        let path = self.user.join("presets.json");
        let mut p = load(&path, load(&self.data().join("presets.json"), json!({}))?)?;
        if !path.exists() {
            let o = p.as_object_mut().ok_or("Invalid presets")?;
            o.entry("attackers").or_insert(json!({}));
            o.entry("defenders").or_insert(json!({}));
        }
        Ok(p)
    }
    fn preset_groups(&self, presets: &Value) -> Value {
        let mut groups = vec![];
        if let Some(p) = presets.as_object() {
            for (group, items) in p {
                let Some(items) = items.as_object() else {
                    continue;
                };
                let items: Vec<_> = items.iter().map(|(key,v)| {
                    let mut item = json!({"key":key,"name":v.get("name").unwrap_or(&json!(key)),"id":v.get("id").unwrap_or(&json!("")),
                        "skills":v.get("skills").unwrap_or(&json!([])),"trait_triggered":truth(&v["trait_triggered"]),
                        "trait_stacks":integer(&v["trait_stacks"]),"trait_choices":v.get("trait_choices").unwrap_or(&json!({})),
                        "devolution":integer(&v["devolution"]),"mega":truth(&v["mega"]),"skillCount":array(&v["skills"]).len()});
                    for k in ["iv","personality_bouns","personality_down","bloodline","trait_override_query","mega_form"] { item[k] = v[k].clone(); }
                    item
                }).collect();
                groups.push(json!({"name":group,"items":items}));
            }
        }
        json!(groups)
    }
    fn configs(&self) -> Result<Value> {
        let mut defaults = load(&self.data().join("configs.json"), json!({}))?;
        let user = load(&self.user.join("configs.json"), json!({}))?;
        merge_config_sections(&mut defaults, user.as_object().ok_or("Invalid configs")?);
        Ok(defaults)
    }
    fn summary(&self) -> Result<Value> {
        let presets = self.presets()?;
        let teams = load(
            &self.user.join("teams.json"),
            load(&self.data().join("teams.json"), json!({}))?,
        )?;
        Ok(json!({"dataDir":self.data(),"userDataDir":self.user,
            "petCount":json_files(&self.data().join("pets_w_skill_json"))?.len(),
            "skillFileCount":json_files(&self.data().join("skills_database"))?.len(),
            "presetGroups":presets.as_object().into_iter().flatten().map(|(k,v)| json!({"name":k,"count":v.as_object().map_or(0,Map::len)})).collect::<Vec<_>>(),
            "teamCount":teams.as_object().map_or(0,Map::len)}))
    }
    fn burst_effects(&self) -> Result<Value> {
        let mut items = vec![];
        for s in array(&load(
            &self.data().join("skills_database/电系.json"),
            json!([]),
        )?) {
            if text(&s["name"]) == "雷暴"
                || !options(&s["triggered"])
                    .iter()
                    .any(|o| text(&o["mode"]) == "burst")
            {
                continue;
            }
            items.push(json!({"id":format!("skill:{}",text(&s["name"])),"kind":"skill","name":text(&s["name"]),
                "cost":s["cost"],"element":text(&s["element"]),"type":text(&s["type"]),"skill_power":s["skill_power"],"description":text(&s["description"])}));
        }
        if !items.iter().any(|item| text(&item["id"]) == "skill:天旋地转") {
            let skill = self.skills.iter().find(|skill| text(&skill["name"]) == "天旋地转");
            items.push(json!({"id":"skill:天旋地转","kind":"skill","name":"天旋地转",
                "cost":skill.map(|skill| &skill["cost"]),"element":skill.map_or("", |skill| text(&skill["element"])),
                "type":skill.map_or("", |skill| text(&skill["type"])),"skill_power":skill.map(|skill| &skill["skill_power"]),
                "description":"迸发：技能威力+30。"}));
        }
        for name in ["生物电", "电流刺激"] {
            let t = self
                .traits
                .iter()
                .find(|t| text(&t["特性"]["名称"]) == name);
            items.push(json!({"id":format!("trait:{name}"),"kind":"trait","name":t.map_or(name, |t| text(&t["特性"]["名称"])),"description":t.map_or("", |t| text(&t["特性"]["效果"]))}));
        }
        items.push(json!({"id":"mark:蓄电印记","kind":"mark","name":"蓄电印记","description":"迸发：本次威力+10。"}));
        Ok(json!({"items":items}))
    }
    pub fn dispatch(&mut self, command: &str, payload: &Value) -> Result<Value> {
        match command {
            "summary" => return self.summary(),
            "presets" => return Ok(json!({"groups":self.preset_groups(&self.presets()?)})),
            "manage-preset" => return self.manage_preset(payload),
            "save-picker-config" => {
                let section = text(&payload["section"]).trim();
                if ![
                    "pet_picker",
                    "trait_picker",
                    "skill_picker",
                    "ui_tokens",
                    "burst_panel",
                    "team_layout",
                    "replay",
                ]
                .contains(&section)
                {
                    return Err(format!("未知配置段: {section}"));
                }
                let mut configs = self.configs()?;
                if configs.get(section).is_none() {
                    configs[section] = json!({});
                }
                if let Some(values) = payload["values"].as_object() {
                    configs[section]
                        .as_object_mut()
                        .ok_or("Invalid config section")?
                        .extend(values.clone());
                }
                save(&self.user.join("configs.json"), &configs)?;
                return Ok(json!({"configs":configs,"section":section}));
            }
            _ => (),
        }
        self.ensure_loaded()?;
        match command {
            "app-state" => {
                let pets: Vec<_> = self
                    .sorted_pets(false)
                    .iter()
                    .map(|p| self.pet_summary(p))
                    .collect();
                let elements: BTreeSet<_> = self
                    .pets
                    .iter()
                    .flat_map(|p| array(&p["elements"]).iter().filter_map(Value::as_str))
                    .collect();
                Ok(
                    json!({"summary":self.summary()?,"presets":self.preset_groups(&self.presets()?),"pets":pets,"elements":elements,"configs":self.configs()?,"burstEffects":self.burst_effects()?["items"]}),
                )
            }
            "list-pets" | "list-traits" => {
                let query = text(&payload["query"]).trim().to_lowercase();
                let element = text(&payload["element"]);
                let mut items = vec![];
                let limit = if command == "list-traits" {
                    500
                } else {
                    let n = integer(&payload["limit"]);
                    if n == 0 {
                        300
                    } else {
                        n.max(1) as usize
                    }
                };
                for p in self.sorted_pets(truth(&payload["sortDesc"])) {
                    let t = &p["特性"];
                    let name = if t.is_object() {
                        text(&t["名称"])
                    } else {
                        text(t).trim()
                    };
                    let searchable = if command == "list-traits" {
                        format!(
                            "{} {} {} {}",
                            text(&p["id"]),
                            text(&p["name"]),
                            name,
                            text(&t["效果"])
                        )
                    } else {
                        format!("{} {} {}", text(&p["id"]), text(&p["name"]), label(p))
                    };
                    if command == "list-traits" && name.is_empty() {
                        continue;
                    }
                    if !query.is_empty() && !searchable.to_lowercase().contains(&query) {
                        continue;
                    }
                    if !element.is_empty()
                        && !array(&p["elements"]).iter().any(|e| text(e) == element)
                    {
                        continue;
                    }
                    if truth(&payload["finalOnly"]) && !self.final_form(p) {
                        continue;
                    }
                    items.push(self.pet_summary(p));
                    if items.len() >= limit {
                        break;
                    }
                }
                Ok(json!({"items":items}))
            }
            "list-skills" => {
                let query = text(&payload["query"]).trim().to_lowercase();
                let element = text(&payload["element"]);
                let mut by_pet = vec![];
                if let Some(p) = self.find(text(&payload["petQuery"]).trim()) {
                    for s in array(&p["skills"]) {
                        let name = text(&s["skill_name"]);
                        if !query.is_empty() && !name.to_lowercase().contains(&query) {
                            continue;
                        }
                        by_pet.push(json!({"name":name,"unlock":s.get("unlock_condition").unwrap_or(&json!("")),"detail":self.skills.iter().find(|s| text(&s["name"])==name)}));
                    }
                }
                let all: Vec<_> = self
                    .skills
                    .iter()
                    .filter(|s| {
                        (query.is_empty() || text(&s["name"]).to_lowercase().contains(&query))
                            && (element.is_empty() || text(&s["element"]) == element)
                    })
                    .collect();
                Ok(json!({"petSkills":by_pet,"allSkills":all}))
            }
            "list-buff-skills" => {
                let pet_query = text(&payload["petQuery"]).trim();
                let pet_names: std::collections::HashSet<String> = self
                    .find(pet_query)
                    .map(|pet| array(&pet["skills"]).iter().map(|skill| text(&skill["skill_name"]).to_owned()).collect())
                    .unwrap_or_default();
                let mut items = vec![];
                for skill in &self.skills {
                    let name = text(&skill["name"]);
                    if name.is_empty() { continue; }
                    let options = buff_options(skill)?;
                    if options.is_empty() { continue; }
                    items.push(json!({
                        "name": name,
                        "options": options,
                        "currentPet": pet_names.contains(name),
                        "element": skill.get("element").unwrap_or(&json!("")),
                        "type": skill.get("type").unwrap_or(&json!("")),
                        "description": text(&skill["description"]),
                    }));
                }
                items.sort_by_key(|item| (!truth(&item["currentPet"]), text(&item["name"]).to_owned()));
                Ok(json!({"items": items}))
            }
            "list-burst-effects" => self.burst_effects(),
            "save-preset" => self.save_preset(payload),
            "import-team-code" => self.import_team_code(payload),
            "apply-skill-buffs" | "skill-trigger-info" => self.skill_info(command, payload),
            _ => Err(format!("Unknown native desktop command: {command}")),
        }
    }
    fn save_preset(&self, payload: &Value) -> Result<Value> {
        let group = string_default(&payload["groupName"], "attackers");
        let state = &payload["state"];
        let mut presets = self.presets()?;
        if presets.get(&group).is_none() {
            presets[&group] = json!({});
        }
        let p = self
            .find(text(&state["name"]).trim())
            .ok_or_else(|| format!("未找到精灵: {}", text(&state["name"])))?;
        let key = text(&payload["presetKey"]).trim();
        let requested = text(&payload["presetName"]).trim();
        let name = if !requested.is_empty() {
            requested.to_owned()
        } else if presets[&group].get(key).is_some() {
            key.to_owned()
        } else {
            label(p)
        };
        if payload.get("overwrite").is_some_and(|v| !truth(v))
            && presets[&group].get(&name).is_some()
        {
            return Err(name);
        }
        let mut data = json!({"id":p["id"],"name":p["name"],"skills":array(&state["skills"]).iter().map(|s|if truth(s){s.clone()}else{json!("")}).collect::<Vec<_>>(),
            "bloodline":if text(&state["bloodline"]).trim().is_empty(){Value::Null}else{json!(text(&state["bloodline"]).trim())},
            "trait_triggered":truth(&state["trait_triggered"]),"trait_stacks":integer(&state["trait_stacks"]).max(0),
            "trait_choices":if truth(&state["trait_choices"]){state["trait_choices"].clone()}else{json!({})},
            "devolution":integer(&state["devolution"]).max(0),"mega":truth(&state["mega"]),"mega_form":if truth(&state["mega_form"]){state["mega_form"].clone()}else{Value::Null}});
        for k in [
            "iv",
            "personality_bouns",
            "personality_down",
            "trait_override_query",
        ] {
            data[k] = state[k].clone();
        }
        let items = presets[&group]
            .as_object_mut()
            .ok_or("Invalid preset group")?;
        if key != name && items.contains_key(key) {
            let mut replaced = Map::new();
            for (k, v) in items.iter() {
                if k == key {
                    replaced.insert(name.clone(), data.clone());
                } else if k != &name {
                    replaced.insert(k.clone(), v.clone());
                }
            }
            *items = replaced;
        } else {
            items.insert(name.clone(), data.clone());
        }
        save(&self.user.join("presets.json"), &presets)?;
        Ok(json!({"presets":self.preset_groups(&presets),"presetName":name,"preset":data}))
    }
    fn manage_preset(&self, payload: &Value) -> Result<Value> {
        let action = text(&payload["action"]).trim();
        let group = text(&payload["groupName"]).trim();
        let key = text(&payload["presetKey"]).trim();
        let target = text(&payload["targetGroup"]).trim();
        let target_name = text(&payload["targetName"]).trim();
        let mut presets = self.presets()?;
        let mut result_group = group.to_owned();
        let mut result_name = key.to_owned();
        match action {
            "create_group" => {
                if group.is_empty() {
                    return Err("分组名不能为空".into());
                }
                if presets.get(group).is_none() {
                    presets[group] = json!({});
                }
                result_name.clear();
            }
            "delete_group" => {
                if group.is_empty() || !presets[group].is_object() {
                    return Err("未找到来源分组".into());
                }
                presets.as_object_mut().unwrap().shift_remove(group);
                result_group = presets
                    .as_object()
                    .unwrap()
                    .iter()
                    .find(|(_, v)| v.is_object())
                    .map_or("", |(k, _)| k)
                    .to_owned();
                result_name.clear();
            }
            "delete_preset" | "copy_preset" | "move_preset" => {
                if group.is_empty() || !presets[group].is_object() {
                    return Err("未找到来源分组".into());
                }
                if key.is_empty() || presets[group].get(key).is_none() {
                    return Err("未找到精灵预设".into());
                }
                if action == "delete_preset" {
                    presets[group].as_object_mut().unwrap().shift_remove(key);
                } else {
                    if target.is_empty() {
                        return Err("目标分组不能为空".into());
                    }
                    let data = presets[group][key].clone();
                    if !presets[target].is_object() {
                        presets[target] = json!({});
                    }
                    let base = if target_name.is_empty() {
                        key
                    } else {
                        target_name
                    };
                    let mut name = base.to_owned();
                    let mut i = 2;
                    while presets[target].get(&name).is_some() {
                        name = format!("{base} 副本{i}");
                        i += 1;
                    }
                    presets[target][&name] = data;
                    if action == "move_preset" {
                        presets[group].as_object_mut().unwrap().shift_remove(key);
                    }
                    result_group = target.into();
                    result_name = name;
                }
            }
            _ => return Err(format!("未知预设操作: {action}")),
        }
        save(&self.user.join("presets.json"), &presets)?;
        Ok(
            json!({"presets":self.preset_groups(&presets),"groupName":result_group,"presetName":result_name}),
        )
    }
}

fn options(v: &Value) -> Vec<&Value> {
    if v.is_object() {
        vec![v]
    } else {
        array(v).iter().filter(|v| v.is_object()).collect()
    }
}

const BUFF_FIELDS: &[&str] = &[
    "phys_atk_buff",
    "mag_atk_buff",
    "phys_def_buff",
    "mag_def_buff",
    "speed_buff",
    "power_multiplier",
    "light_power_buff",
    "power_bonus",
    "combo_plus",
    "combo_mul",
];
fn buff_effect(effect: &Value) -> Result<Option<Value>> {
    if !effect.is_object() {
        return Ok(None);
    }
    let target = effect.get("target").map_or("self", text).trim();
    let field = text(&effect["field"]).trim();
    if !["self", "opponent", "both"].contains(&target)
        || !BUFF_FIELDS.contains(&field)
        || effect["value"].is_null()
    {
        return Ok(None);
    }
    let raw = &effect["value"];
    let value = if let Some(s) = raw.as_str() {
        let s = s.trim();
        if s.is_empty() {
            return Ok(None);
        }
        if let Some(s) = s.strip_suffix('%') {
            let n = s.parse::<f64>().map_err(|e| e.to_string())?;
            if field == "combo_mul" {
                1.0 + n / 100.0
            } else {
                n
            }
        } else {
            s.parse::<f64>().map_err(|e| e.to_string())?
        }
    } else if let Some(b) = raw.as_bool() {
        if b {
            1.0
        } else {
            0.0
        }
    } else {
        raw.as_f64().ok_or("Invalid buff value")?
    };
    if field == "combo_mul" && value <= 0.0 {
        return Ok(None);
    }
    Ok(Some(json!({"target":target,"field":field,"value":value})))
}
fn buff_label(effects: &[Value]) -> String {
    effects
        .iter()
        .map(|e| {
            let target = match text(&e["target"]) {
                "self" => "自己",
                "opponent" => "敌方",
                _ => "双方",
            };
            let n = e["value"].as_f64().unwrap_or(0.0);
            let field = text(&e["field"]);
            if field == "combo_mul" {
                format!("{target}连击倍{n}")
            } else {
                let (label, suffix) = match field {
                    "phys_atk_buff" => ("物攻", "%"),
                    "mag_atk_buff" => ("魔攻", "%"),
                    "phys_def_buff" => ("物防", "%"),
                    "mag_def_buff" => ("魔防", "%"),
                    "speed_buff" => ("速度", ""),
                    "power_multiplier" => ("威力", "%"),
                    "light_power_buff" => ("光威", "%"),
                    "power_bonus" => ("威力", ""),
                    _ => ("连击", ""),
                };
                format!("{target}{label}{n:+}{suffix}")
            }
        })
        .collect::<Vec<_>>()
        .join(" / ")
}
fn buff_options(skill: &Value) -> Result<Vec<Value>> {
    let normalize = |effects: &Value| -> Result<Vec<Value>> {
        array(effects)
            .iter()
            .map(buff_effect)
            .collect::<Result<Vec<_>>>()
            .map(|v| v.into_iter().flatten().collect())
    };
    let mut out = vec![];
    if skill.get("buff_options").is_some() {
        for o in array(&skill["buff_options"]) {
            let effects = normalize(&o["effects"])?;
            if effects.is_empty() {
                continue;
            }
            out.push(json!({"label":buff_label(&effects),"effects":effects}));
        }
    } else {
        let effects = normalize(&skill["buff_effects"])?;
        if !effects.is_empty() {
            out.push(json!({"label":buff_label(&effects),"effects":effects}));
        }
    }
    Ok(out)
}
impl DesktopData {
    fn skill_info(&self, command: &str, payload: &Value) -> Result<Value> {
        let name = if truth(&payload["skill_name"]) {
            text(&payload["skill_name"])
        } else {
            text(&payload["skillName"])
        }
        .trim();
        let skill = self
            .skills
            .iter()
            .rev()
            .find(|s| text(&s["name"]) == name)
            .unwrap_or(&Value::Null);
        if command == "apply-skill-buffs" {
            if name.is_empty() {
                return Err("未选择技能".into());
            }
            if skill.is_null() {
                return Err(format!("未找到技能: {name}"));
            }
            let options = buff_options(skill)?;
            return Ok(
                json!({"skill_name":name,"combo_count":1,"effects":options.first().map(|o|&o["effects"]).unwrap_or(&json!([])),"options":options}),
            );
        }
        let trigger_label = |o: &Value, exclude: &[&str]| -> String {
            o.as_object()
                .and_then(|o| o.keys().find(|k| !exclude.contains(&k.as_str())))
                .map(|k| {
                    match k.as_str() {
                        "skill_power_plus" => "威力",
                        "power_multiplier" => "威力%",
                        "combo_plus" => "连击",
                        "combo_mul" => "连击倍",
                        _ => k,
                    }
                    .to_owned()
                })
                .unwrap_or("叠加".into())
        };
        let mut stackable = vec![];
        let mut usage = vec![];
        // Enumerate the original list, including non-object entries, to preserve indexes.
        let opts = if skill["triggered"].is_object() {
            vec![&skill["triggered"]]
        } else {
            array(&skill["triggered"]).iter().collect()
        };
        for (i, o) in opts.iter().enumerate() {
            if !o.is_object() {
                continue;
            }
            if truth(&o["multiple"]) || truth(&o["skill_power_by_count"]) {
                let label = if truth(&o["label"]) {
                    text(&o["label"]).to_owned()
                } else {
                    trigger_label(
                        o,
                        &[
                            "multiple",
                            "condition",
                            "override",
                            "mode",
                            "context",
                            "skill_power_by_count",
                            "label",
                        ],
                    )
                };
                stackable.push(json!({"index":i,"label":label,"max":if array(&o["skill_power_by_count"]).is_empty(){99}else{array(&o["skill_power_by_count"]).len()-1},"affects_power":trigger_affects_power(o)}));
            }
            if text(&o["mode"]) == "usage" {
                usage.push(json!({"index":i,"label":trigger_label(o,&["multiple","condition","override","mode"])}));
            }
        }
        Ok(
            json!({"skill_name":name,"description":text(&skill["description"]),"element":text(&skill["element"]),"has_damage": (["skill_power","power","damage"].iter().any(|k|skill.get(k).is_some())),
            "has_buff":!buff_options(skill)?.is_empty(),"stackable":stackable,"usage_mode_options":usage}),
        )
    }
}

fn base_name(name: &str) -> &str {
    name.trim()
        .split(['（', '(', '【', '['])
        .next()
        .unwrap_or("")
        .trim()
}
fn strip_id(name: &str) -> &str {
    let n = name.trim();
    let stripped = n.trim_start_matches(|c: char| c.is_ascii_digit()).trim();
    if stripped.is_empty() {
        n
    } else {
        stripped
    }
}
// difflib.SequenceMatcher's matching-block ratio, preserving its leftmost tie rule.
fn sequence_ratio(a: &str, b: &str) -> f64 {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    if a.is_empty() && b.is_empty() {
        return 1.0;
    }
    let mut queue = vec![(0, a.len(), 0, b.len())];
    let mut matched = 0;
    while let Some((alo, ahi, blo, bhi)) = queue.pop() {
        let mut best = (alo, blo, 0);
        let mut prev = vec![0; b.len() + 1];
        for i in alo..ahi {
            let mut next = vec![0; b.len() + 1];
            for j in blo..bhi {
                if a[i] == b[j] {
                    let k = prev[j] + 1;
                    next[j + 1] = k;
                    if k > best.2 {
                        best = (i + 1 - k, j + 1 - k, k);
                    }
                }
            }
            prev = next;
        }
        let (i, j, k) = best;
        if k == 0 {
            continue;
        }
        matched += k;
        if alo < i && blo < j {
            queue.push((alo, i, blo, j));
        }
        if i + k < ahi && j + k < bhi {
            queue.push((i + k, ahi, j + k, bhi));
        }
    }
    2.0 * matched as f64 / (a.len() + b.len()) as f64
}
const STATS: [&str; 6] = ["hp", "atk", "mag", "def", "res", "spd"];
const STAT_LABELS: [&str; 6] = ["生命", "物攻", "魔攻", "物防", "魔防", "速度"];
fn personality(
    nature: &str,
    correction: &[&str],
) -> (Option<&'static str>, Option<&'static str>, Vec<String>) {
    // Nature rows exclude the row's own stat and follow the game's original code table.
    let rows = [
        ("a", "hp", "atk"),
        ("c", "hp", "mag"),
        ("b", "hp", "def"),
        ("d", "hp", "res"),
        ("e", "hp", "spd"),
        ("F", "atk", "hp"),
        ("C", "atk", "mag"),
        ("B", "atk", "def"),
        ("D", "atk", "res"),
        ("E", "atk", "spd"),
        ("K", "def", "hp"),
        ("G", "def", "atk"),
        ("H", "def", "mag"),
        ("I", "def", "res"),
        ("J", "def", "spd"),
        ("Z", "spd", "hp"),
        ("V", "spd", "atk"),
        ("X", "spd", "mag"),
        ("W", "spd", "def"),
        ("Y", "spd", "res"),
        ("P", "mag", "hp"),
        ("L", "mag", "atk"),
        ("M", "mag", "def"),
        ("N", "mag", "res"),
        ("O", "mag", "spd"),
        ("U", "res", "hp"),
        ("Q", "res", "atk"),
        ("S", "res", "mag"),
        ("R", "res", "def"),
        ("T", "res", "spd"),
    ];
    let Some((_, orig_plus, orig_minus)) = rows.iter().find(|r| r.0 == nature) else {
        return (
            None,
            None,
            vec![format!("未识别的性格字母“{nature}”，性格按未指定处理")],
        );
    };
    let (mut plus, mut minus) = (*orig_plus, *orig_minus);
    let mut applied = vec![];
    let mut notes = vec![];
    for (i, c) in correction.iter().take(2).enumerate() {
        if let Some(j) = ["B", "C", "D", "E", "F", "G"].iter().position(|v| v == c) {
            if i == 0 {
                plus = STATS[j]
            } else {
                minus = STATS[j]
            };
            applied.push(format!(
                "{}{}",
                if i == 0 { "正面→" } else { "负面→" },
                STAT_LABELS[j]
            ));
        }
    }
    if !applied.is_empty() {
        notes.push(format!("性格修正：{}", applied.join("、")));
    }
    if plus == minus {
        notes.push("性格修正后正负属性相同，已忽略修正".into());
        plus = orig_plus;
        minus = orig_minus;
    }
    (Some(plus), Some(minus), notes)
}
// Only forms explicitly identified in team-code-forms.txt are recorded here. Unknown codes
// continue through the existing name/skill lookup rather than guessing a form.
fn team_code_form(code: &str) -> Option<&'static str> {
    Some(match code {
        "1p" => "220海枝枝（翠绿纶布）",
        "1n" => "220海枝枝（杏黄百合）",
        "1m" => "220海枝枝（碧蓝珊瑚）",
        "1o" => "220海枝枝（洋红沙丁）",
        "2N" => "167皇家狮鹫（高山地的样子）",
        "w5" => "167皇家狮鹫（崖间地的样子）",
        "zV" => "020岚鸟（春天的样子）",
        "zW" => "020岚鸟（夏天的样子）",
        "vd" => "020岚鸟",
        "zX" => "020岚鸟（秋天的样子）",
        "wk" => "026石冠王蜥",
        "2u" => "026石冠王蜥（球球尾巴的样子）",
        "xC" => "034化蝶（平常的样子）",
        "2O" => "034化蝶（幽冥眼的样子）",
        "2Q" => "034化蝶（奇丽花的样子）",
        "2P" => "034化蝶（喵喵的样子）",
        "0E" => "078千棘盔",
        "2V" => "078千棘盔（磨损的样子）",
        "zg" => "046卡瓦重（雪山附近的样子）",
        "vi" => "046卡瓦重（草地附近的样子）",
        "ze" => "046卡瓦重（火山附近的样子）",
        "zf" => "046卡瓦重（沙地附近的样子）",
        "22" => "173嗜波螺",
        "25" => "173嗜波螺（被污染的样子）",
        "1v" => "058梦悠悠（穿旧睡衣的样子）",
        "1x" => "058梦悠悠（穿星星睡衣的样子）",
        "0x" => "120风滚暮虫（金黄的样子）",
        "2q" => "120风滚暮虫（枯叶的样子）",
        "x6" => "081星光狮（星光能量的样子）",
        "1z" => "081星光狮（月光能量的样子）",
        "3_" => "238月亮砣（上弦的样子）",
        "4B" => "238月亮砣（下弦的样子）",
        "3S" => "260乌拉塔（极昼的样子）",
        "3V" => "260乌拉塔（极夜的样子）",
        "2A" => "279遁地鼠（储水时的样子）",
        "vO" => "279遁地鼠（枯水期的样子）",
        "6f" => "361加油蟹（单只海葵的样子）",
        "5M" => "361加油蟹（两只海葵的样子）",
        "vL" => "065蹦蹦花（海神球形态）",
        "zn" => "065蹦蹦花（彩玉球形态）",
        "zo" => "065蹦蹦花（短毛球形态）",
        "zp" => "065蹦蹦花（象牙球形态）",
        "1N" => "056幽冥眼（睁眼的样子）",
        "2a" => "056幽冥眼（闭眼的样子）",
        "3f" => "189棋骑士（白子）",
        "3k" => "189棋骑士（黑子）",
        "3i" => "191棋祈督（白子）",
        "3n" => "191棋祈督（黑子）",
        "3h" => "190棋齐垒（白子）",
        "3m" => "190棋齐垒（黑子）",
        "3l" => "192棋绮后（黑子）",
        "3g" => "192棋绮后（白子）",
        "vE" => "011鸭吉吉（蓬松的样子）",
        "vc" => "011鸭吉吉（紧实的样子）",
        "15" => "040晶石蜗（星彩榴石的样子）",
        "17" => "040晶石蜗（蓝锥矿的样子）",
        "2e" => "040晶石蜗（烧蓝黄金的样子）",
        "zs" => "040晶石蜗（西瓜碧玺的样子）",
        "14" => "040晶石蜗（莲花刚玉的样子）",
        "16" => "040晶石蜗（火山琉璃的样子）",
        "2E" => "236圣代甜甜（蓝莓巧克力口味）",
        "2F" => "236圣代甜甜（蓝莓草莓口味）",
        "2G" => "236圣代甜甜（蓝莓抹茶口味）",
        "2H" => "236圣代甜甜（杨桃巧克力口味）",
        "2I" => "236圣代甜甜（杨桃草莓口味）",
        "2J" => "236圣代甜甜（杨桃抹茶口味）",
        "w2" => "236圣代甜甜（樱桃巧克力口味）",
        "2C" => "236圣代甜甜（樱桃草莓口味）",
        "2D" => "236圣代甜甜（樱桃抹茶口味）",
        "7e" => "478阿瓦鲨（柠檬鲨的样子）",
        "7f" => "478阿瓦鲨（虎纹鲨的样子）",
        _ => return None,
    })
}

fn team_code_pet_ids(code: &str) -> Vec<&str> {
    // The first member follows the team header; subsequent members follow ~. In both
    // positions the two characters immediately before ~~~ identify the pet.
    Regex::new(r"([A-Za-z0-9_-]{2})~~~")
        .unwrap()
        .captures_iter(code)
        .map(|capture| capture.get(1).unwrap().as_str())
        .collect()
}

type TeamCodeEntry = (String, String, Vec<String>);

fn match_team_code_presets(
    entries: &[TeamCodeEntry],
    pet_codes: &[&str],
    original: &Map<String, Value>,
) -> Vec<Option<String>> {
    let mut pairs = vec![];
    for (i, (name, _, skills)) in entries.iter().take(6).enumerate() {
        let known_form = pet_codes.get(i).and_then(|code| team_code_form(code));
        let incoming: BTreeSet<_> = skills.iter().map(String::as_str).collect();
        for (j, (key, preset)) in original.iter().enumerate() {
            let old_name = strip_id(text(&preset["name"]));
            if base_name(old_name) != base_name(strip_id(name)) {
                continue;
            }
            if known_form.is_some_and(|form| strip_id(form) != old_name) {
                continue;
            }
            let old_skills: BTreeSet<_> = array(&preset["skills"])
                .iter().map(text).filter(|s| !s.is_empty()).collect();
            let score = (
                incoming == old_skills,
                incoming.intersection(&old_skills).count(),
                std::cmp::Reverse(i.abs_diff(j)),
            );
            pairs.push((score, i, key.clone()));
        }
    }
    // Reserve unchanged members first, so a changed duplicate cannot consume
    // another member's preset. Each old preset may be used only once.
    pairs.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut matches = vec![None; entries.len().min(6)];
    let mut used = BTreeSet::new();
    for (_, i, key) in pairs {
        if matches[i].is_none() && used.insert(key.clone()) {
            matches[i] = Some(key);
        }
    }
    matches
}

impl DesktopData {
    fn team_candidates(&self, query: &str) -> Vec<&Value> {
        let normalized = query.trim();
        let stripped = strip_id(normalized);
        let base = base_name(stripped);
        let alias = |p: &Value, q: &str| match &p["other_name"] {
            Value::Object(o) => o.iter().any(|(k, v)| k == q || text(v) == q),
            Value::Array(a) => a.iter().any(|v| text(v) == q),
            _ => false,
        };
        let mut candidates: Vec<_> = self
            .pets
            .iter()
            .filter(|p| {
                label(p) == normalized
                    || label(p) == stripped
                    || text(&p["name"]) == stripped
                    || alias(p, stripped)
                    || (base != stripped && (text(&p["name"]) == base || alias(p, base)))
                    || (!base.is_empty() && base_name(text(&p["name"])) == base)
            })
            .collect();
        if candidates.is_empty() && !base.is_empty() {
            candidates = self
                .pets
                .iter()
                .filter(|p| {
                    let n = base_name(text(&p["name"]));
                    base.contains(n) || n.contains(base)
                })
                .collect();
        }
        if candidates.is_empty() && !base.is_empty() {
            let names: BTreeSet<_> = self
                .pets
                .iter()
                .map(|p| text(&p["name"]))
                .filter(|s| !s.is_empty())
                .collect();
            let mut scored: Vec<_> = names
                .iter()
                .map(|n| (sequence_ratio(base, base_name(n)), *n))
                .collect();
            scored.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(b.1)));
            for (score, name) in scored.into_iter().take(5) {
                if score >= 0.5 {
                    candidates.extend(self.pets.iter().filter(|p| text(&p["name"]) == name));
                }
            }
        }
        candidates.sort_by_key(|p| format!("{}.json", label(p)));
        candidates
    }
    fn import_team_code(&self, payload: &Value) -> Result<Value> {
        let mode = string_default(&payload["mode"], "create");
        if !["create", "overwrite"].contains(&mode.as_str()) {
            return Err(format!("未知的导入方式: {mode}"));
        }
        let group = text(&payload["groupName"]).trim();
        if group.is_empty() {
            return Err("分组名不能为空".into());
        }
        let re = Regex::new(r"^([^：:]+)[：:]([^、{}]*)、?\s*\{([^}]*)\}").unwrap();
        let mut code = "";
        let mut entries = vec![];
        for raw in text(&payload["text"]).lines() {
            let line = raw.trim().trim_start_matches('#').trim();
            if line.is_empty() {
                continue;
            }
            if line.contains("~~~") {
                if line.chars().count() > code.chars().count() {
                    code = line;
                }
                continue;
            }
            if let Some(c) = re.captures(line) {
                entries.push((
                    c[1].trim().to_owned(),
                    c[2].trim().to_owned(),
                    c[3].split(['、', ',', '，'])
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                        .collect::<Vec<_>>(),
                ));
            }
        }
        if code.is_empty() {
            return Err("没有找到阵容码，请粘贴游戏里复制的完整内容".into());
        }
        if entries.is_empty() {
            return Err("没有找到精灵说明行（形如 # 音速犬：首领血脉、{灼伤、热身}）".into());
        }
        let records: Vec<_> = code.split("~~~").skip(1).collect();
        if records.len() != entries.len() {
            return Err(format!(
                "阵容码与精灵说明数量不一致：码内 {} 只，说明行 {} 只",
                records.len(),
                entries.len()
            ));
        }
        let correction_re = Regex::new(r"F((?:[A-G]~)+)$").unwrap();
        let corrections: Vec<_> = correction_re
            .captures(code)
            .map(|c| {
                c.get(1)
                    .unwrap()
                    .as_str()
                    .split('~')
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        let mut presets = self.presets()?;
        if mode == "overwrite" && presets.get(group).is_none() {
            return Err(format!("未找到当前分组: {group}"));
        }
        let mut report = vec![];
        if entries.len() > 6 {
            report.push(format!(
                "阵容码内有 {} 只精灵，超过队伍上限，已只取前 6 只",
                entries.len()
            ));
        }
        let mut items = Map::new();
        let pet_codes = team_code_pet_ids(code);
        let original = presets[group].as_object().cloned().unwrap_or_default();
        let previous = match_team_code_presets(&entries, &pet_codes, &original);
        for (i, ((name, blood, skills), record)) in entries.iter().zip(records).take(6).enumerate()
        {
            let candidates = self.team_candidates(name);
            let known_form = pet_codes.get(i).and_then(|code| team_code_form(code));
            let coded_pet = known_form.and_then(|form| candidates.iter().copied().find(|p| label(p) == form));
            let previous_key = previous[i].as_ref();
            let previous_preset = previous_key.and_then(|key| original.get(key));
            let previous_pet = previous_preset.and_then(|preset| candidates.iter().copied().find(|p| {
                strip_id(text(&preset["name"])) == text(&p["name"])
                    && (preset["id"].is_null() || preset["id"] == p["id"])
            }));
            let owned = |p: &Value| {
                array(&p["skills"])
                    .iter()
                    .map(|s| text(&s["skill_name"]).to_owned())
                    .collect::<BTreeSet<_>>()
            };
            let matched: Vec<_> = candidates
                .iter()
                .copied()
                .filter(|p| skills.iter().all(|s| owned(p).contains(s)))
                .collect();
            let Some(p) = coded_pet.or(previous_pet).or_else(|| matched.first().copied()).or_else(|| candidates.first().copied()) else {
                report.push(format!("{name}：精灵库中没有找到，已跳过"));
                continue;
            };
            let parts: Vec<_> = record.split('~').collect();
            let nature = parts.get(1).copied().unwrap_or("");
            let corr: Vec<_> = corrections.iter().skip(i * 2).take(2).copied().collect();
            let (plus, minus, notes) = personality(nature, &corr);
            let mut iv = json!({"hp":0,"atk":0,"mag":0,"def":0,"res":0,"spd":0});
            let chars: Vec<_> = parts.get(2).unwrap_or(&"").chars().collect();
            for pair in chars.chunks(2) {
                if pair.len() < 2 || !['B', '0'].contains(&pair[0]) {
                    break;
                }
                let Some(j) = ['P', 'Q', 'R', 'S', 'T', 'U']
                    .iter()
                    .position(|c| *c == pair[1])
                else {
                    break;
                };
                if pair[0] != '0' {
                    iv[STATS[j]] = json!(10);
                }
            }
            let mut lines = vec![format!("{name} → {}", label(p))];
            let n = candidates.len();
            let m = matched.len();
            if coded_pet.is_some() {
                lines.push("阵容码已确定形态".into());
                if previous_pet.is_some() {
                    lines.push("已匹配原预设，保留其他设置".into());
                }
            } else if previous_pet.is_some() {
                lines.push("已匹配原预设，保留形态及其他设置".into());
            } else if n > 1 {
                lines.push(if m == 1 {
                    format!("候选形态 {n} 个，技能表唯一确定这个形态")
                } else if m > 1 {
                    format!(
                        "候选形态 {n} 个，其中 {m} 个的技能表都符合，已取第一个（请自行确认形态）"
                    )
                } else {
                    format!("候选形态 {n} 个，技能表都对不上，已取第一个（请自行确认形态）")
                });
            }
            let owned = owned(p);
            let missing: Vec<_> = skills
                .iter()
                .filter(|s| !owned.contains(*s))
                .cloned()
                .collect();
            if !missing.is_empty() {
                lines.push(format!("技能不在该精灵技能表里：{}", missing.join("、")));
            }
            if let (Some(plus), Some(minus)) = (plus, minus) {
                lines.push(format!(
                    "性格：加{}、减{}",
                    STAT_LABELS[STATS.iter().position(|s| *s == plus).unwrap()],
                    STAT_LABELS[STATS.iter().position(|s| *s == minus).unwrap()]
                ));
            }
            lines.extend(notes);
            report.push(lines.join("｜"));
            let pet_name = if text(&p["name"]).is_empty() {
                name.as_str()
            } else {
                text(&p["name"])
            };
            let mut key = previous_key.cloned().unwrap_or_else(|| pet_name.to_owned());
            let mut suffix = 2;
            while items.contains_key(&key) {
                key = format!("{pet_name} {suffix}");
                suffix += 1;
            }
            let mut imported = json!({"id":p["id"],"name":pet_name,"iv":iv,"personality_bouns":plus,"personality_down":minus,"skills":skills,"bloodline":if blood.is_empty(){Value::Null}else{json!(blood)},
                "trait_override_query":null,"trait_triggered":false,"trait_stacks":0,"trait_choices":{},"devolution":0,"mega":false,"mega_form":null});
            if let Some(previous) = previous_preset.filter(|_| previous_pet.is_some()) {
                let mut preserved = previous.clone();
                for field in ["id", "name", "iv", "personality_bouns", "personality_down", "skills", "bloodline"] {
                    preserved[field] = imported[field].clone();
                }
                imported = preserved;
            }
            items.insert(key, imported);
        }
        if items.is_empty() {
            return Err("没有可导入的精灵，请检查阵容码内容".into());
        }
        presets[group] = Value::Object(items);
        save(&self.user.join("presets.json"), &presets)?;
        Ok(json!({"presets":self.preset_groups(&presets),"groupName":group,"report":report}))
    }
}

#[cfg(test)]
mod team_code_tests {
    use super::*;

    #[test]
    fn imports_all_71_annotated_forms_from_reference_teams() {
        let fixture = Fixture::new();
        let reference = include_str!("../../../scripts/fixtures/team-code-forms.txt");
        let entry_re = Regex::new(r"^#\s*([^：:]+)[：:][^{}]*\{([^}]*)\}").unwrap();
        let mut entries = vec![];
        let mut expected = vec![];
        let mut annotated_count = 0;
        let mut species = BTreeSet::new();
        for line in reference.lines().map(str::trim) {
            if let Some(capture) = entry_re.captures(line) {
                let annotation = line.rsplit_once('#').map(|(_, tail)| tail.trim())
                    .filter(|tail| tail.chars().next().is_some_and(|c| c.is_ascii_digit()));
                let name = annotation.map(strip_id).unwrap_or(capture[1].trim()).to_owned();
                let id = annotation.map(|label| &label[..3]).unwrap_or("999");
                entries.push(json!({"id":id,"name":name,"skills":capture[2].split('、').map(|skill| json!({"skill_name":skill})).collect::<Vec<_>>()}));
                expected.push(annotation.map(str::to_owned));
            }
            if !line.starts_with("B~") || !line.contains("~~~") { continue; }
            assert_eq!(team_code_pet_ids(line).len(), entries.len());
            let mut data = DesktopData::new(fixture.0.join("resources"), fixture.0.join("user"));
            data.pets = entries.clone();
            // Make every form of a species own every skill in this reference
            // team: skill matching alone can no longer identify the form.
            let all_skills: Vec<_> = entries.iter().flat_map(|pet| array(&pet["skills"]).iter().cloned()).collect();
            for pet in &mut data.pets { pet["skills"] = json!(all_skills); }
            let comments = entries.iter().map(|pet| format!("# {}：血脉、{{技能}}", base_name(text(&pet["name"]))))
                .collect::<Vec<_>>().join("\n");
            data.import_team_code(&json!({"mode":"create","groupName":"参考分组","text":format!("{comments}\n{line}")})).unwrap();
            let saved = data.presets().unwrap();
            let items: Vec<_> = saved["参考分组"].as_object().unwrap().values().collect();
            assert_eq!(items.len(), expected.len());
            for (actual, annotation) in items.iter().zip(&expected) {
                if let Some(annotation) = annotation {
                    assert_eq!(label(actual), *annotation);
                    annotated_count += 1;
                    species.insert(base_name(strip_id(annotation)).to_owned());
                }
            }
            entries.clear();
            expected.clear();
        }
        assert_eq!(annotated_count, 71);
        assert_eq!(species.len(), 25);
    }

    #[test]
    fn extracts_first_and_later_pet_codes_without_confusing_header_or_trailer() {
        let codes = team_code_pet_ids("B~GzV~~~N~C~BQBPBUayBM~bRns~bRqq~a0bQ~zW~~~N~D~BQBPBUbRoe~ayGq~ayBM~a2y0~ZZC~BA~A~");
        assert_eq!(codes, ["zV", "zW"]);
        assert_eq!(team_code_form(codes[0]), Some("020岚鸟（春天的样子）"));
        assert_eq!(team_code_form("??"), None);
        assert_eq!(team_code_form("yg"), None, "unannotated forms must not be guessed");
    }

    #[test]
    fn matches_unchanged_duplicate_before_member_with_changed_skills() {
        let original = json!({
            "先前的第一只": {"name":"岚鸟（秋天的样子）","skills":["风起","扇风"]},
            "先前的第二只": {"name":"岚鸟（春天的样子）","skills":["风起","闪击"]}
        });
        let entries = vec![
            ("岚鸟".into(), "".into(), vec!["风起".into(), "新技能".into()]),
            ("岚鸟".into(), "".into(), vec!["风起".into(), "扇风".into()]),
        ];
        assert_eq!(match_team_code_presets(&entries, &["??", "??"], original.as_object().unwrap()),
            [Some("先前的第二只".into()), Some("先前的第一只".into())]);
        let known = match_team_code_presets(&entries, &["zX", "zV"], original.as_object().unwrap());
        assert_eq!(known, [Some("先前的第一只".into()), Some("先前的第二只".into())]);
        let replacement = vec![("海枝枝".into(), "".into(), vec!["风起".into()])];
        assert_eq!(match_team_code_presets(&replacement, &["1p"], original.as_object().unwrap()), [None]);
    }

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!("roco-team-code-{}-{}", std::process::id(),
                std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }

    #[test]
    fn overwrite_preserves_custom_settings_and_unknown_form_while_updating_encoded_fields() {
        let fixture = Fixture::new();
        let mut data = DesktopData::new(fixture.0.join("resources"), fixture.0.join("user"));
        data.pets = vec![
            json!({"id":"020","name":"岚鸟（春天的样子）","skills":[{"skill_name":"旧技能"},{"skill_name":"新技能"}]}),
            json!({"id":"020","name":"岚鸟（秋天的样子）","skills":[{"skill_name":"旧技能"},{"skill_name":"新技能"}]})
        ];
        let original = json!({"id":"020","name":"岚鸟（秋天的样子）","skills":["旧技能"],
            "iv":{"hp":10},"personality_bouns":"hp","personality_down":"spd","bloodline":"旧血脉",
            "trait_override_query":"指定特性","trait_triggered":true,"trait_stacks":3,"trait_choices":{"choice":2},
            "devolution":2,"mega":true,"mega_form":"指定萌化","extra":"保留"});
        for mode in ["overwrite", "create"] {
            save(&data.user.join("presets.json"), &json!({"分组":{"自定义名字":original},"其他组":{"原样":original}})).unwrap();
            data.import_team_code(&json!({"mode":mode,"groupName":"分组",
                "text":"# 岚鸟：翼系血脉、{新技能}\nB~G??~~~N~c~BSBPBTbRq0~bRpk~a5R4~bRrm~ZZC~BA~A~"})).unwrap();
            let saved = data.presets().unwrap();
            let result = &saved["分组"]["自定义名字"];
            assert_eq!(saved["分组"].as_object().unwrap().len(), 1);
            for field in ["id","name","trait_override_query","trait_triggered","trait_stacks","trait_choices","devolution","mega","mega_form","extra"] {
                assert_eq!(result[field], original[field], "{mode}: {field}");
            }
            assert_eq!(result["skills"], json!(["新技能"]));
            assert_eq!(result["bloodline"], "翼系血脉");
            assert_eq!(result["iv"], json!({"hp":10,"atk":0,"mag":0,"def":10,"res":10,"spd":0}));
            assert_eq!(result["personality_bouns"], "hp");
            assert_eq!(result["personality_down"], "mag");
            assert_eq!(saved["其他组"]["原样"], original);
        }
    }

    #[test]
    fn collected_code_overrides_ambiguous_skills_and_does_not_inherit_a_different_form() {
        let fixture = Fixture::new();
        let mut data = DesktopData::new(fixture.0.join("resources"), fixture.0.join("user"));
        data.pets = vec![
            json!({"id":"020","name":"岚鸟（春天的样子）","skills":[{"skill_name":"技能"}]}),
            json!({"id":"020","name":"岚鸟（秋天的样子）","skills":[{"skill_name":"技能"}]})
        ];
        save(&data.user.join("presets.json"), &json!({"分组":{"春天":{"id":"020","name":"岚鸟（春天的样子）","skills":["技能"],"trait_stacks":5}}})).unwrap();
        data.import_team_code(&json!({"mode":"overwrite","groupName":"分组",
            "text":"# 岚鸟：翼系血脉、{技能}\nB~GzX~~~N~c~BSBPBTbRq0~bRpk~a5R4~bRrm~ZZC~BA~A~"})).unwrap();
        let saved = data.presets().unwrap();
        let items = saved["分组"].as_object().unwrap();
        assert_eq!(items.len(), 1);
        let result = items.values().next().unwrap();
        assert_eq!(result["name"], "岚鸟（秋天的样子）");
        assert_eq!(result["trait_stacks"], 0);
    }
}
