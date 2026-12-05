//! Something that works in the background, with a settings panel on the Plugins page
//! (`cargo xtask plugin new <id> --background` copies this folder). It warns in the log when
//! the HP of a character falls below a level the player sets. See docs/PLUGINS.md.

use std::{sync::Mutex, time::Duration};

use nosvibebot_plugin_api::{Call, Character, Host, Plugin, Result, Value, async_trait, bail, ensure, json, tokio};
use serde::{Deserialize, Serialize};

pub fn plugin() -> impl Plugin {
    Template { settings: Mutex::default() }
}

struct Template {
    /// What the player set, read when the plugin starts and changed from its panel.
    settings: Mutex<Settings>,
}

/// What is kept for the whole plugin: `plugins/<id>/settings.json`.
#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(default)]
struct Settings {
    /// Below this, in percent, the plugin warns.
    low_hp: u8,
}

impl Default for Settings {
    fn default() -> Self {
        Self { low_hp: 30 }
    }
}

#[async_trait]
impl Plugin for Template {
    /// Runs once, when the plugin is turned on.
    async fn run(&self, host: Host) -> Result<()> {
        *self.settings.lock().unwrap() = host.settings()?;
        Ok(())
    }

    /// Runs for each character in the game, until it leaves or the plugin is turned off.
    async fn attach(&self, character: Character) -> Result<()> {
        let mut warned = false;
        loop {
            let low_hp = self.settings.lock().unwrap().low_hp;
            if let Some(game) = character.game() {
                let low = game.player.hp.percent < low_hp;
                if low && !warned {
                    character.host().warn(format!("{} is down to {}% HP", character.name(), game.player.hp.percent));
                }
                warned = low;
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    }

    /// What `ui/index.tsx` asks with `plugin.call(...)`.
    async fn call(&self, call: Call) -> Result<Value> {
        match call.method.as_str() {
            "settings" => Ok(json!(*self.settings.lock().unwrap())),
            "save" => {
                let settings: Settings = call.params()?;
                // What the UI sends is checked here too: a panel is not the only way to call.
                ensure!((1..=100).contains(&settings.low_hp), "warn below 1 to 100% HP, not {}%", settings.low_hp);
                call.host.save_settings(&settings)?;
                *self.settings.lock().unwrap() = settings;
                Ok(Value::Null)
            }
            other => bail!("this plugin has no method `{other}`"),
        }
    }
}

#[cfg(test)]
mod tests {
    use nosvibebot_plugin_api::{
        LogLevel,
        testkit::{FakeHost, client},
    };

    use super::*;

    #[tokio::test]
    async fn it_warns_once_when_a_character_is_low() {
        let fake = FakeHost::new();
        let mut hurt = client("c", 7, "Hero");
        hurt.game.as_mut().unwrap().player.hp.percent = 10;
        fake.add_client(hurt);
        let character = fake.character("c");
        let watching = tokio::spawn(async move { plugin().attach(character).await });

        tokio::time::timeout(Duration::from_secs(5), async {
            while fake.logged().is_empty() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("it warned");
        assert_eq!(fake.logged(), [(LogLevel::Warn, "Hero is down to 10% HP".to_owned())]);
        watching.abort();
    }

    #[tokio::test]
    async fn what_the_player_sets_is_kept() {
        let fake = FakeHost::new();
        let call = |method: &str, params: Value| Call { host: fake.host(), character: None, method: method.into(), params };
        let first = plugin();
        first.call(call("save", json!({ "low_hp": 50 }))).await.unwrap();

        // The next time it is turned on, it starts with it.
        let again = plugin();
        again.run(fake.host()).await.unwrap();
        assert_eq!(again.call(call("settings", Value::Null)).await.unwrap(), json!({ "low_hp": 50 }));

        // A level no HP is below, or that every HP is, is not kept.
        for wrong in [0, 101] {
            assert!(again.call(call("save", json!({ "low_hp": wrong }))).await.is_err(), "{wrong}");
        }
        assert_eq!(again.call(call("settings", Value::Null)).await.unwrap(), json!({ "low_hp": 50 }));
    }
}
