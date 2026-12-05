//! A page of its own, under Plugins in the sidebar (`cargo xtask plugin new <id> --page`
//! copies this folder). It lists the characters in the game and tells the page every
//! second, while the page is open. See docs/PLUGINS.md.

use std::time::Duration;

use nosvibebot_plugin_api::{Call, Host, Plugin, Result, Value, async_trait, bail, json, tokio};
use serde::Serialize;

pub fn plugin() -> impl Plugin {
    Template
}

struct Template;

/// A character in the game, as the page lists it.
#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct InGame {
    client_id: String,
    name: String,
    level: u8,
    map: String,
}

fn in_game(host: &Host) -> Vec<InGame> {
    let clients = host.clients().into_iter();
    let playing = clients.filter_map(|client| Some((client.id, client.game?)));
    playing.map(|(client_id, game)| InGame { client_id, name: game.player.name, level: game.player.level, map: game.map.name }).collect()
}

#[async_trait]
impl Plugin for Template {
    /// Runs once, for as long as the plugin is on.
    async fn run(&self, host: Host) -> Result<()> {
        loop {
            // Nothing to do until somebody opens the page.
            host.listening(true).await;
            loop {
                host.emit(in_game(&host))?;
                tokio::select! {
                    () = tokio::time::sleep(Duration::from_secs(1)) => {}
                    () = host.listening(false) => break,
                }
            }
        }
    }

    /// What `ui/index.tsx` asks with `plugin.call(...)`.
    async fn call(&self, call: Call) -> Result<Value> {
        match call.method.as_str() {
            "characters" => Ok(json!(in_game(&call.host))),
            other => bail!("this plugin has no method `{other}`"),
        }
    }
}

#[cfg(test)]
mod tests {
    use nosvibebot_plugin_api::testkit::{FakeHost, client};

    use super::*;

    #[tokio::test]
    async fn it_tells_the_page_who_is_in_the_game_while_it_is_open() {
        let fake = FakeHost::new();
        fake.add_client(client("c", 7, "Hero"));
        let host = fake.host();
        let running = tokio::spawn(async move { Template.run(host).await });

        fake.set_listening(None, true);
        tokio::time::timeout(Duration::from_secs(5), async {
            while fake.emitted().is_empty() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("the page was told");
        assert_eq!(fake.emitted()[0].1, json!([{ "clientId": "c", "name": "Hero", "level": 50, "map": "NosVille" }]));
        running.abort();
    }
}
