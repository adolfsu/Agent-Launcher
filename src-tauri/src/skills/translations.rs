use super::{catalog_lock, discovery::source_key, models::SkillItem, paths::Layout, scanner};
use crate::storage;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::PathBuf,
};

// A skill can move between libraries or return to a previously translated revision.
// Keep each translation under the case-folded folder ID and the corresponding source text.
type Translations = BTreeMap<String, BTreeMap<String, String>>;

fn store_path() -> PathBuf {
    storage::config_path().with_file_name("skill-translations.json")
}

fn read_translations() -> Result<Translations, String> {
    let path = store_path();
    let error = |message: String| format!("读取译文文件 {} 失败（{message}）", path.display());
    match fs::File::open(&path) {
        Ok(file) => serde_json::from_reader(file).map_err(|e| error(e.to_string())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Translations::new()),
        Err(e) => Err(error(e.to_string())),
    }
}

fn is_han(c: char) -> bool {
    matches!(c, '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' |
        '\u{20000}'..='\u{2fa1f}' | '\u{30000}'..='\u{323af}')
}

fn is_chinese(text: &str) -> bool {
    let han = text.chars().filter(|c| is_han(*c)).count();
    if han == 0 {
        return false;
    }
    // A technical Chinese description can contain many product names. An English
    // sentence mentioning just one Chinese search term still needs translating.
    let words = text
        .split(|c: char| !c.is_ascii_alphabetic())
        .filter(|w| !w.is_empty())
        .count();
    han * 2 >= words
        && !text
            .chars()
            .any(|c| matches!(c, '\u{3041}'..='\u{30ff}' | '\u{ac00}'..='\u{d7a3}'))
}

#[derive(Serialize)]
#[serde(tag = "translation_status", rename_all = "snake_case")]
pub enum DescriptionTranslation {
    Original,
    Pending,
    Outdated,
    Translated { description_zh: String },
    Unavailable,
}

impl DescriptionTranslation {
    fn lookup(store: &Translations, id: &str, description: &str, live: &BTreeSet<String>) -> Self {
        if description.is_empty() || is_chinese(description) {
            return Self::Original;
        }
        let Some(revisions) = store.get(id) else {
            return Self::Pending;
        };
        match revisions.get(&source_key(description)) {
            Some(zh) if !zh.trim().is_empty() => Self::Translated {
                description_zh: zh.clone(),
            },
            _ if revisions.keys().any(|old| !live.contains(old)) => Self::Outdated,
            _ => Self::Pending,
        }
    }
}

#[derive(Serialize)]
pub struct LibrarySkill {
    #[serde(flatten)]
    pub skill: SkillItem,
    #[serde(flatten)]
    pub translation: DescriptionTranslation,
}

#[derive(Serialize)]
pub struct SkillLibrary {
    pub skills: Vec<LibrarySkill>,
    pub translation_error: Option<String>,
}

pub fn scan_library() -> Result<SkillLibrary, String> {
    let skills = scanner::scan_skills()?;
    let store = read_translations();
    let mut live = BTreeMap::<String, BTreeSet<String>>::new();
    for skill in &skills {
        live.entry(skill.id.to_lowercase())
            .or_default()
            .insert(source_key(&skill.description));
    }
    let skills = skills
        .into_iter()
        .map(|skill| {
            let key = skill.id.to_lowercase();
            let translation = match &store {
                Ok(store) => {
                    DescriptionTranslation::lookup(store, &key, &skill.description, &live[&key])
                }
                Err(_) => DescriptionTranslation::Unavailable,
            };
            LibrarySkill { skill, translation }
        })
        .collect();
    Ok(SkillLibrary {
        skills,
        translation_error: store.err(),
    })
}

#[derive(Deserialize)]
struct TranslationBatch {
    version: u32,
    skills: Vec<Value>,
}

fn parse_batch(text: &str) -> Result<TranslationBatch, String> {
    let text = text.trim().trim_start_matches('\u{feff}').trim_start();
    let mut lines = text.lines();
    let fenced;
    let json = if !text.starts_with('{')
        && lines.any(|line| {
            let line = line.trim();
            line == "```" || line.eq_ignore_ascii_case("```json")
        }) {
        fenced = lines
            .take_while(|line| line.trim() != "```")
            .collect::<Vec<_>>()
            .join("\n");
        fenced.as_str()
    } else {
        text
    };
    let batch: TranslationBatch = serde_json::from_str(json)
        .map_err(|e| format!("请检查粘贴的 JSON，保留 version 和 skills 字段（{e}）"))?;
    if batch.version != 1 {
        return Err(format!(
            "译文格式版本 {} 无法识别，请使用复制出的 version 1 格式。",
            batch.version
        ));
    }
    if batch.skills.is_empty() {
        return Err("skills 列表为空，请粘贴包含译文的 JSON。".into());
    }
    Ok(batch)
}

#[derive(Default, Serialize)]
pub struct ImportResult {
    pub imported: usize,
    pub already_translated: usize,
    pub issues: Vec<String>,
}

pub fn import_translations(text: &str) -> Result<ImportResult, String> {
    let batch = parse_batch(text)?;
    let layout = Layout::for_user()?;
    let _guard = catalog_lock()?;
    let mut store = read_translations()?;
    // Resolve IDs from the current catalog, never from paths in the pasted JSON.
    let mut sources = BTreeMap::<String, BTreeSet<String>>::new();
    for skill in scanner::discover(&layout, false)? {
        sources
            .entry(skill.id.to_lowercase())
            .or_default()
            .insert(source_key(&skill.description));
    }
    let mut result = ImportResult::default();
    for (index, row) in batch.skills.iter().enumerate() {
        let field = |key: &str| row.get(key).and_then(Value::as_str).unwrap_or("");
        let id = field("id");
        if id.is_empty() {
            result
                .issues
                .push(format!("第 {} 条缺少技能 ID", index + 1));
            continue;
        }
        let key = id.to_lowercase();
        let Some(current) = sources.get(&key) else {
            result.issues.push(format!("{id}：当前技能库找不到这个 ID"));
            continue;
        };
        let source = source_key(field("description"));
        if source.is_empty() || !current.contains(&source) {
            result
                .issues
                .push(format!("{id}：原文与当前介绍不匹配，请重新复制待翻译内容"));
            continue;
        }
        match DescriptionTranslation::lookup(&store, &key, &source, current) {
            DescriptionTranslation::Translated { .. } | DescriptionTranslation::Original => {
                result.already_translated += 1;
            }
            _ => {
                let zh = field("description_zh").trim();
                if !zh.chars().any(is_han) || source == source_key(zh) {
                    result
                        .issues
                        .push(format!("{id}：请在 description_zh 填入中文介绍"));
                    continue;
                }
                store.entry(key).or_default().insert(source, zh.into());
                result.imported += 1;
            }
        }
    }
    if result.imported > 0 {
        storage::write_json(&store_path(), &store)
            .map_err(|e| format!("保存本机技能译文失败（{e}）"))?;
    }
    Ok(result)
}
