//! A tab on every character's page (`cargo xtask plugin new <id> --tab` copies this
//! folder). It counts how often its tab greeted each character, to show the three things
//! most plugins do: run for a character, keep something for it, and answer its own UI.
//! See docs/PLUGINS.md.

use nosvibebot_plugin_api::{Call, Character, Plugin, Result, Value, async_trait, bail, json};
use serde::{Deserialize, Serialize};

pub fn plugin() -> impl Plugin {
    Template
}

struct Template;

/// What is kept for a character: `plugins/<id>/characters/<character id>.json`.
#[derive(Default, Serialize, Deserialize)]
struct Kept {
    #[serde(default)]
    greetings: u32,
}

#[async_trait]
impl Plugin for Template {
    /// Runs for each character in the game, until it returns or the character leaves.
    async fn attach(&self, character: Character) -> Result<()> {
        character.host().info(format!("{} is in the game", character.name()));
        Ok(())
    }

    /// What `ui/index.tsx` asks with `plugin.call(...)`.
    async fn call(&self, call: Call) -> Result<Value> {
        let character = call.character()?;
        match call.method.as_str() {
            "greet" => {
                let mut kept: Kept = character.settings()?;
                kept.greetings += 1;
                character.save_settings(&kept)?;
                Ok(json!({ "text": format!("Hello, {}!", character.name()), "greetings": kept.greetings }))
            }
            other => bail!("this plugin has no method `{other}`"),
        }
    }
}

#[cfg(test)]
mod tests {
    use nosvibebot_plugin_api::testkit::{FakeHost, client};

    use super::*;

    #[tokio::test]
    async fn it_counts_the_greetings_of_each_character() {
        let fake = FakeHost::new();
        fake.add_client(client("c", 7, "Hero"));
        let host = fake.host();
        let greet =
            || Template.call(Call { host: host.clone(), character: host.character("c"), method: "greet".into(), params: Value::Null });

        assert_eq!(greet().await.unwrap(), json!({ "text": "Hello, Hero!", "greetings": 1 }));
        assert_eq!(greet().await.unwrap()["greetings"], 2);
    }
}
