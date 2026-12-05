//! What a plugin says about itself in its `plugin.toml`: its name and where it stands in
//! the sidebar. Its id is the name of its folder.

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

/// The `plugin.toml` of a plugin, with the id of its folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    /// The name of its folder, of its route in the UI and of its data folder: small
    /// letters, digits and dashes. Not written in `plugin.toml`: the folder says it.
    #[serde(skip_deserializing)]
    pub id: String,
    pub name: String,
    /// One sentence, shown where the player turns it on.
    pub description: String,
    /// Who made it, shown with it. Optional.
    #[serde(default)]
    pub authors: Vec<String>,
    /// The node of the sidebar's tree it stands under; `utility` if it says none.
    #[serde(default)]
    pub category: Category,
    /// Whether it is on until the player turns it off; on if it says nothing.
    #[serde(default = "on")]
    pub default_enabled: bool,
}

fn on() -> bool {
    true
}

/// The node of the sidebar's tree a plugin stands under. A fixed list: it is what keeps
/// the tree tidy as plugins come.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub enum Category {
    Combat,
    Farming,
    #[default]
    Utility,
    Developer,
}

impl Manifest {
    /// Reads the `plugin.toml` of the plugin in the folder `id`.
    pub fn parse(id: &str, toml: &str) -> Result<Self> {
        ensure!(is_id(id), "`{id}` cannot be the id of a plugin: small letters, digits and dashes, starting with a letter");
        let mut manifest: Self = toml::from_str(toml).with_context(|| format!("plugins/{id}/plugin.toml"))?;
        manifest.id = id.to_owned();
        ensure!(!manifest.name.trim().is_empty(), "plugins/{id}/plugin.toml: `name` is empty");
        ensure!(!manifest.description.trim().is_empty(), "plugins/{id}/plugin.toml: `description` is empty");
        Ok(manifest)
    }
}

/// Whether a word can be the id of a plugin.
pub fn is_id(id: &str) -> bool {
    let mut letters = id.chars();
    letters.next().is_some_and(|first| first.is_ascii_lowercase())
        && letters.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && !id.ends_with('-')
        && id.len() <= 40
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOGGER: &str = r#"
        name = "Packet logger"
        description = "Shows the packets of a character."
        authors = ["@someone"]
        category = "developer"
        default_enabled = false
    "#;

    #[test]
    fn a_manifest_is_read_as_it_is_written() {
        let manifest = Manifest::parse("packet-logger", LOGGER).unwrap();
        assert_eq!(manifest.id, "packet-logger");
        assert_eq!(manifest.authors, ["@someone"]);
        assert_eq!(manifest.category, Category::Developer);
        assert!(!manifest.default_enabled);
    }

    #[test]
    fn a_name_and_a_description_are_all_a_manifest_needs() {
        let manifest = Manifest::parse("p", "name = \"P\"\ndescription = \"Does p.\"").unwrap();
        assert_eq!((manifest.category, manifest.default_enabled), (Category::Utility, true));
        assert!(manifest.authors.is_empty());
    }

    #[test]
    fn what_is_wrong_with_a_manifest_is_said() {
        let wrong = |id: &str, from: &str, to: &str| format!("{:#}", Manifest::parse(id, &LOGGER.replace(from, to)).unwrap_err());
        assert!(wrong("Packet Logger", "", "").contains("cannot be the id"));
        assert!(wrong("p", "\"developer\"", "\"cheats\"").contains("plugins/p/plugin.toml"));
        assert!(wrong("p", "\"Packet logger\"", "\" \"").contains("`name`"));
        // A field it does not know is a typo, or one that was taken out: said, not ignored.
        assert!(wrong("p", "default_enabled", "defualt_enabled").contains("unknown field"));
        assert!(wrong("p", "default_enabled = false", "id = \"p\"").contains("unknown field"));
    }

    #[test]
    fn an_id_is_a_word_for_a_folder_and_a_route() {
        assert!(is_id("log-viewer") && is_id("a1"));
        for bad in ["", "Log", "1a", "a_b", "a-", "a b", "../x"] {
            assert!(!is_id(bad), "{bad}");
        }
    }
}
