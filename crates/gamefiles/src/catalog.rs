//! Every kind of monster, item and skill the game knows, with names in one language, read
//! from `Item.dat`, `monster.dat` and `Skill.dat` in `NSgtdData.NOS` and their name tables in
//! `NSlangData_<code>.NOS`. See taletool's `docs/formats/nsgtd.md`.
//!
//! The data files name things by keys such as `zts3e`; the language file of each language
//! maps them to text, in that language's code page.

use std::{collections::HashMap, path::Path};

use encoding_rs::Encoding;

use crate::{Error, Result, text};

/// The data archive, which holds `Item.dat` and `monster.dat`.
pub const DATA: &str = "NSgtdData.NOS";

/// Where the faces of the monsters start in the icon archive: a monster's face is this
/// plus its look. Verified in the client: see `monster::kFaceIconBase` in the DLL's layout.
const FACE_ICON_BASE: u16 = 8000;
/// The boss bit of the first number of a monster's `ETC` row; see `monster_data::kBossBit`.
const BOSS_BIT: u32 = 0x4000_0000;

/// A kind of monster.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonsterKind {
    pub vnum: u32,
    pub name: String,
    /// Its face in the icon archive; 0 if the data gives it no look.
    pub icon: u16,
    pub level: u16,
    pub is_boss: bool,
}

/// A kind of item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemKind {
    pub vnum: u32,
    pub name: String,
    /// Its icon in the icon archive, as the inventory shows it.
    pub icon: u16,
}

/// A kind of skill.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillKind {
    pub vnum: u32,
    pub name: String,
    /// Its icon in the icon archive: the first number of its `EFFECT` row, which the skill
    /// bar shows; 0 if it has none.
    pub icon: u16,
}

/// The monsters, items and skills of one game installation, named in one language.
#[derive(Debug, Default)]
pub struct Catalog {
    /// The code of the language the names are in, such as `UK`.
    pub language: String,
    pub monsters: Vec<MonsterKind>,
    pub items: Vec<ItemKind>,
    pub skills: Vec<SkillKind>,
}

/// How many results a search returns at most.
pub const SEARCH_LIMIT: usize = 50;

impl Catalog {
    /// Reads the catalog from the `data_dir` of an installation, with the names of the
    /// language `language` (the code in `NSlangData_<code>.NOS`).
    pub fn read(data_dir: &Path, language: &str) -> Result<Self> {
        let data = text::read_records(&data_dir.join(DATA), |name| matches!(name, "Item.dat" | "monster.dat" | "Skill.dat"))?;
        let record = |wanted: &str| data.iter().find(|(name, _)| name == wanted).map(|(_, payload)| payload.as_slice());
        let missing = |reason| Error::Malformed { path: data_dir.join(DATA), reason };
        let item_rows = text::dat_rows(record("Item.dat").ok_or_else(|| missing("no Item.dat"))?);
        let monster_rows = text::dat_rows(record("monster.dat").ok_or_else(|| missing("no monster.dat"))?);
        // Older installations may lack it; then no skills are known.
        let skill_rows = record("Skill.dat").map(text::dat_rows).unwrap_or_default();

        let lang_path = data_dir.join(format!("NSlangData_{language}.NOS"));
        let lang = text::read_records(&lang_path, |name| {
            name.ends_with("_Item.txt") || name.ends_with("_monster.txt") || name.ends_with("_Skill.txt")
        })?;
        let encoding = encoding_of(language);
        let names_in = |suffix: &str| {
            lang.iter().find(|(name, _)| name.ends_with(suffix)).map(|(_, payload)| names(payload, encoding)).unwrap_or_default()
        };

        Ok(Self {
            language: language.to_owned(),
            monsters: monsters(&monster_rows, &names_in("_monster.txt")),
            items: items(&item_rows, &names_in("_Item.txt")),
            skills: skills(&skill_rows, &names_in("_Skill.txt")),
        })
    }

    /// The monsters whose name contains `query` (ignoring case), or whose vnum it is; the
    /// closest matches first, at most `SEARCH_LIMIT`.
    pub fn search_monsters(&self, query: &str) -> Vec<&MonsterKind> {
        search(&self.monsters, query, |monster| (monster.vnum, &monster.name))
    }

    /// The items whose name contains `query` (ignoring case), or whose vnum it is.
    pub fn search_items(&self, query: &str) -> Vec<&ItemKind> {
        search(&self.items, query, |item| (item.vnum, &item.name))
    }

    /// The skills whose name contains `query` (ignoring case), or whose vnum it is.
    pub fn search_skills(&self, query: &str) -> Vec<&SkillKind> {
        search(&self.skills, query, |skill| (skill.vnum, &skill.name))
    }
}

/// Ranks: the vnum itself, then names equal to the query, names starting with it, and names
/// containing it; among equals, shorter names (the plain kind before its variants), then vnums.
fn search<'a, T>(kinds: &'a [T], query: &str, key: impl Fn(&T) -> (u32, &String)) -> Vec<&'a T> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return Vec::new();
    }
    let vnum = query.parse::<u32>().ok();
    let mut found: Vec<((u8, usize, u32), &T)> = kinds
        .iter()
        .filter_map(|kind| {
            let (kind_vnum, name) = key(kind);
            let name = name.to_lowercase();
            let rank = if Some(kind_vnum) == vnum {
                0
            } else if name == query {
                1
            } else if name.starts_with(&query) {
                2
            } else if name.contains(&query) {
                3
            } else {
                return None;
            };
            Some(((rank, name.chars().count(), kind_vnum), kind))
        })
        .collect();
    found.sort_by_key(|(order, _)| *order);
    found.into_iter().take(SEARCH_LIMIT).map(|(_, kind)| kind).collect()
}

/// The code page a language's files are written in; taletool's `docs/formats/text.md`.
fn encoding_of(language: &str) -> &'static Encoding {
    match language {
        "CZ" | "PL" => encoding_rs::WINDOWS_1250,
        "RU" => encoding_rs::WINDOWS_1251,
        "TR" => encoding_rs::WINDOWS_1254,
        "CN" => encoding_rs::GBK,
        "TW" | "HK" => encoding_rs::BIG5,
        "JP" => encoding_rs::SHIFT_JIS,
        "KR" => encoding_rs::EUC_KR,
        _ => encoding_rs::WINDOWS_1252,
    }
}

/// A language table: `key<TAB>text` rows; `[n]` in a text is a line break.
fn names(payload: &[u8], encoding: &'static Encoding) -> HashMap<String, String> {
    text::dat_rows(payload)
        .iter()
        .filter_map(|row| {
            let (text, _, _) = encoding.decode(row);
            let (key, value) = text.split_once('\t')?;
            let value = value.replace("[n]", " ");
            Some((key.trim().to_owned(), value.trim().to_owned()))
        })
        .collect()
}

/// The tokens of a data row: split at tabs (or at spaces in a row without tabs), trimmed.
fn tokens(row: &[u8]) -> Vec<&str> {
    let row = std::str::from_utf8(row).unwrap_or("").trim();
    if row.contains('\t') { row.split('\t').map(str::trim).collect() } else { row.split_whitespace().collect() }
}

fn number(tokens: &[&str], index: usize) -> Option<i64> {
    tokens.get(index)?.parse().ok()
}

/// The text a name key stands for; the key itself if the language has none.
fn name_of(names: &HashMap<String, String>, key: &str) -> String {
    names.get(key).cloned().unwrap_or_else(|| key.to_owned())
}

/// Rows the parsers need. Rows that are not data (descriptions, comments) are skipped by tag.
fn monsters(rows: &[Vec<u8>], names: &HashMap<String, String>) -> Vec<MonsterKind> {
    let mut monsters: Vec<MonsterKind> = Vec::new();
    for row in rows {
        let tokens = tokens(row);
        let Some(&tag) = tokens.first() else { continue };
        if tag == "VNUM" {
            let Some(vnum) = number(&tokens, 1).and_then(|vnum| u32::try_from(vnum).ok()) else { continue };
            monsters.push(MonsterKind { vnum, name: String::new(), icon: 0, level: 0, is_boss: false });
            continue;
        }
        let Some(monster) = monsters.last_mut() else { continue };
        match tag {
            "NAME" => monster.name = tokens.get(1).map(|key| name_of(names, key)).unwrap_or_default(),
            "LEVEL" => monster.level = number(&tokens, 1).and_then(|level| u16::try_from(level).ok()).unwrap_or(0),
            // The first number is the look the monster is drawn with.
            "SETTING" => {
                let look = number(&tokens, 1).and_then(|look| u16::try_from(look).ok());
                monster.icon = look.and_then(|look| FACE_ICON_BASE.checked_add(look)).unwrap_or(0);
            }
            "ETC" => monster.is_boss = number(&tokens, 1).is_some_and(|flags| flags as u32 & BOSS_BIT != 0),
            _ => {}
        }
    }
    monsters
}

fn items(rows: &[Vec<u8>], names: &HashMap<String, String>) -> Vec<ItemKind> {
    let mut items: Vec<ItemKind> = Vec::new();
    for row in rows {
        let tokens = tokens(row);
        let Some(&tag) = tokens.first() else { continue };
        if tag == "VNUM" {
            let Some(vnum) = number(&tokens, 1).and_then(|vnum| u32::try_from(vnum).ok()) else { continue };
            items.push(ItemKind { vnum, name: String::new(), icon: 0 });
            continue;
        }
        let Some(item) = items.last_mut() else { continue };
        match tag {
            "NAME" => item.name = tokens.get(1).map(|key| name_of(names, key)).unwrap_or_default(),
            // Inventory tab, type, subtype, equipment slot, icon, morph.
            "INDEX" => item.icon = number(&tokens, 5).and_then(|icon| u16::try_from(icon).ok()).unwrap_or(0),
            _ => {}
        }
    }
    items
}

fn skills(rows: &[Vec<u8>], names: &HashMap<String, String>) -> Vec<SkillKind> {
    let mut skills: Vec<SkillKind> = Vec::new();
    for row in rows {
        let tokens = tokens(row);
        let Some(&tag) = tokens.first() else { continue };
        if tag == "VNUM" {
            let Some(vnum) = number(&tokens, 1).and_then(|vnum| u32::try_from(vnum).ok()) else { continue };
            skills.push(SkillKind { vnum, name: String::new(), icon: 0 });
            continue;
        }
        let Some(skill) = skills.last_mut() else { continue };
        match tag {
            "NAME" => skill.name = tokens.get(1).map(|key| name_of(names, key)).unwrap_or_default(),
            "EFFECT" => skill.icon = number(&tokens, 1).and_then(|icon| u16::try_from(icon).ok()).unwrap_or(0),
            _ => {}
        }
    }
    skills
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(text: &str) -> Vec<Vec<u8>> {
        text.lines().map(|line| line.as_bytes().to_vec()).collect()
    }

    #[test]
    fn reads_monsters_and_items() {
        let names = HashMap::from([("zts1e".to_owned(), "Fox".to_owned()), ("zts3e".to_owned(), "Wooden Stick".to_owned())]);
        let monsters = monsters(
            &rows("\tVNUM\t1\n\tNAME\tzts1e\n\tLEVEL\t3\n\tSETTING\t12\t0\n\tETC\t1073741824\t0\n#===\n\tVNUM\t2\n\tNAME\tzts9e"),
            &names,
        );
        assert_eq!(monsters[0], MonsterKind { vnum: 1, name: "Fox".into(), icon: 8012, level: 3, is_boss: true });
        assert_eq!(monsters[1].name, "zts9e");

        let items = items(&rows("\tVNUM\t1\t70\n\tNAME\tzts3e\n\tINDEX\t0\t0\t0\t0\t17\t0\n\tLINEDESC\t1\nzts4e\n\tEND"), &names);
        assert_eq!(items, [ItemKind { vnum: 1, name: "Wooden Stick".into(), icon: 17 }]);

        let skills =
            skills(&rows("\tVNUM\t1\n\tNAME\tzts1e\n\tEFFECT\t5001\t0\t14\n#===\n\tVNUM\t6\n\tNAME\tzts9e\n\tEFFECT\t-1\t0"), &names);
        assert_eq!(skills, [SkillKind { vnum: 1, name: "Fox".into(), icon: 5001 }, SkillKind { vnum: 6, name: "zts9e".into(), icon: 0 }]);
    }

    #[test]
    fn ranks_closer_matches_first() {
        let item = |vnum, name: &str| ItemKind { vnum, name: name.into(), icon: 0 };
        let catalog = Catalog {
            items: vec![item(1, "Big Wooden Stick"), item(2, "Wooden Stick"), item(3, "Stick"), item(40, "Axe")],
            ..Catalog::default()
        };
        let vnums = |query| catalog.search_items(query).iter().map(|item| item.vnum).collect::<Vec<_>>();
        assert_eq!(vnums("stick"), [3, 2, 1]);
        assert_eq!(vnums("3"), [3]);
        assert!(vnums(" ").is_empty());
    }
}
