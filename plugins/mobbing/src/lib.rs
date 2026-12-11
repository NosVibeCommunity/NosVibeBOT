//! A farming session viewed through one character's client.

#![forbid(unsafe_code)]

mod consumables;
mod session;
mod stats;

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
    time::Duration,
};

use base64::{Engine, engine::general_purpose::STANDARD};
use consumables::{Consumable, ITEMS};
use nosvibebot_plugin_api::{
    Call, Character, Context, Host, Plugin, Result, Value, async_trait, bail,
    game::{ClientInfo, ClientStatus},
    gamefiles::{CatalogKind, ImageRef},
    json,
    tokio::{self, sync::watch},
};
use serde::Deserialize;
use session::{Session, SnapshotView};

const REFRESH: Duration = Duration::from_secs(2);
const ENTITY_TIMEOUT: Duration = Duration::from_millis(750);

pub fn plugin() -> impl Plugin {
    Mobbing::default()
}

type Key = (String, u32);

#[derive(Default)]
struct Mobbing {
    sessions: Mutex<HashMap<Key, Arc<Slot>>>,
}

#[derive(Default)]
struct Slot {
    session: Mutex<Session>,
    revision: watch::Sender<u64>,
}

/// Drops the session when the character leaves, even when the host aborts its task.
struct Attachment<'a> {
    mobbing: &'a Mobbing,
    key: Key,
    slot: Arc<Slot>,
}

impl Drop for Attachment<'_> {
    fn drop(&mut self) {
        let mut sessions = self.mobbing.sessions.lock().unwrap();
        if sessions.get(&self.key).is_some_and(|slot| Arc::ptr_eq(slot, &self.slot)) {
            sessions.remove(&self.key);
        }
    }
}

fn playing(host: &Host) -> Vec<ClientInfo> {
    host.clients().into_iter().filter(|client| client.game.is_some() && client.status == ClientStatus::Connected).collect()
}

impl Mobbing {
    fn slot(&self, key: &Key) -> Arc<Slot> {
        self.sessions.lock().unwrap().entry(key.clone()).or_default().clone()
    }
}

impl Slot {
    async fn count(&self, character: &Character, revision: u64) -> Result<()> {
        let mut packets = character.packets()?;
        if let Ok(Ok(bags)) = tokio::time::timeout(ENTITY_TIMEOUT, character.inventory()).await {
            let mut session = self.session.lock().unwrap();
            if *self.revision.borrow() == revision {
                session.seed_bags(bags);
            }
        }
        let mut refresh = tokio::time::interval(REFRESH);
        refresh.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                biased;
                _ = refresh.tick() => {
                    let before = character.game().context("The character left the game.")?;
                    let entities = tokio::time::timeout(ENTITY_TIMEOUT, character.entities()).await;
                    let after = character.game().context("The character left the game.")?;
                    let mut session = self.session.lock().unwrap();
                    if *self.revision.borrow() == revision {
                        session.observe(&after);
                        if let Ok(Ok(entities)) = entities
                            && before.map.id == after.map.id
                        {
                            session.learn(entities);
                        }
                    }
                }
                batch = packets.next() => {
                    let batch = batch.context("The packet stream stopped. Resume the session to reconnect.")?;
                    let game = character.game().context("The character left the game.")?;
                    let renew = {
                        let mut session = self.session.lock().unwrap();
                        if *self.revision.borrow() != revision {
                            continue;
                        }
                        session.observe(&game);
                        if game.player.hp.percent == 0 {
                            session.renewal.disarm();
                        }
                        session.take(character.id(), batch)
                    };
                    for (key, previous) in renew {
                        if let Some(item) = ITEMS.iter().find(|item| item.item == key)
                            && let Err(error) = self.renew(character, item, previous).await
                        {
                            character.host().warn(format!("Could not renew consumable {previous}: {error:#}"));
                        }
                    }
                }
            }
        }
    }

    async fn renew(&self, character: &Character, item: &Consumable, previous: u32) -> Result<()> {
        let bags = character.inventory().await?;
        let vnum = bags
            .iter()
            .flat_map(|bag| &bag.items)
            .filter(|stack| stack.quantity > 0 && item.contains(stack.vnum))
            .min_by_key(|stack| (stack.vnum != previous, stack.vnum != item.item))
            .map(|stack| stack.vnum);
        let enabled = self.session.lock().unwrap().renewal.can_renew(item);
        if let Some(vnum) = vnum
            && character.game().is_some_and(|game| game.player.hp.percent > 0)
            && enabled
        {
            character.use_item(vnum).await?;
        }
        Ok(())
    }
}

#[async_trait]
impl Plugin for Mobbing {
    async fn run(&self, host: Host) -> Result<()> {
        loop {
            host.listening(true).await;
            loop {
                host.emit(playing(&host))?;
                tokio::select! {
                    () = tokio::time::sleep(REFRESH) => {}
                    () = host.listening(false) => break,
                }
            }
        }
    }

    async fn attach(&self, character: Character) -> Result<()> {
        let key = (character.client_id().to_owned(), character.id());
        let attachment = Attachment { mobbing: self, slot: self.slot(&key), key };
        let slot = &attachment.slot;
        {
            let mut session = slot.session.lock().unwrap();
            session.renewal.configure(character.settings()?);
        }
        let mut changes = slot.revision.subscribe();
        loop {
            let revision = *changes.borrow_and_update();
            let background = {
                let session = slot.session.lock().unwrap();
                session.running() || !session.renewal.enabled.is_empty()
            };
            if !background {
                tokio::select! {
                    biased;
                    changed = changes.changed() => { changed?; continue; }
                    () = character.listening(true) => {}
                }
            }
            let result = tokio::select! {
                biased;
                changed = changes.changed() => { changed?; continue; }
                () = character.listening(false), if !background => continue,
                result = slot.count(&character, revision) => result
            };
            if let Err(error) = result {
                {
                    let mut session = slot.session.lock().unwrap();
                    if *slot.revision.borrow() == revision {
                        session.interrupted(error.to_string());
                        session.renewal.disarm();
                    }
                }
                tokio::select! {
                    changed = changes.changed() => changed?,
                    () = tokio::time::sleep(REFRESH) => {}
                }
            }
        }
    }

    async fn call(&self, call: Call) -> Result<Value> {
        if call.method == "clients" {
            return Ok(json!(playing(&call.host)));
        }
        let character = call.character()?;
        if matches!(call.method.as_str(), "monster" | "item") {
            let vnum: u32 = call.params()?;
            let kind = if call.method == "monster" { CatalogKind::Monster } else { CatalogKind::Item };
            let found = call.host.search(character.client_id(), kind, vnum.to_string()).await?;
            return Ok(json!(found.into_iter().find(|entry| entry.vnum == vnum)));
        }
        if call.method == "icon" {
            #[derive(Deserialize)]
            struct Asked {
                icon: u16,
            }
            let asked: Asked = call.params()?;
            let png = call.host.image(character.client_id(), ImageRef::Icon { id: u32::from(asked.icon) }).await?;
            return Ok(json!(png.map(|png| format!("data:image/png;base64,{}", STANDARD.encode(png)))));
        }
        let slot = self.slot(&(character.client_id().to_owned(), character.id()));
        let mut session = slot.session.lock().unwrap();
        match call.method.as_str() {
            "consumables" => return Ok(json!({ "items": ITEMS, "enabled": session.renewal.enabled })),
            "set-consumable" => {
                #[derive(Deserialize)]
                struct Toggle {
                    item: u32,
                    enabled: bool,
                }
                let Toggle { item, enabled } = call.params()?;
                if !ITEMS.iter().any(|entry| entry.item == item) {
                    bail!("Unknown Mobbing consumable");
                }
                let mut selected: HashSet<u32> = session.renewal.enabled.clone();
                if enabled {
                    selected.insert(item);
                } else {
                    selected.remove(&item);
                }
                character.save_settings(&selected)?;
                session.renewal.configure(selected);
                slot.revision.send_modify(|value| *value += 1);
                return Ok(json!(session.renewal.enabled));
            }
            "snapshot" => {
                let view = call.params::<Option<SnapshotView>>()?.unwrap_or_default();
                return Ok(json!(session.snapshot_view(*slot.revision.borrow(), view)));
            }
            "clear-contribution" => {
                session.clear_contribution();
                return Ok(json!(session.snapshot(*slot.revision.borrow())));
            }
            "start" => session.start(&character.game().context("The character left the game.")?),
            "pause" => session.pause(),
            "reset" => session.reset(&character.game().context("The character left the game.")?),
            other => bail!("Mobbing has no method `{other}`"),
        }
        slot.revision.send_modify(|value| *value += 1);
        Ok(json!(session.snapshot(*slot.revision.borrow())))
    }
}

#[cfg(test)]
mod tests {
    use nosvibebot_plugin_api::{
        PacketBatch,
        game::packets::{Packet, PacketDirection},
        testkit::{FakeHost, client},
    };

    use super::*;

    fn batch(lines: &[&str]) -> PacketBatch {
        PacketBatch {
            packets: lines
                .iter()
                .enumerate()
                .map(|(seq, text)| Packet {
                    seq: seq as u64,
                    time: 0,
                    direction: PacketDirection::Received,
                    text: (*text).to_owned(),
                    blocked: false,
                    injected: false,
                })
                .collect(),
            dropped: 0,
        }
    }

    async fn until(mut condition: impl FnMut() -> bool) {
        tokio::time::timeout(Duration::from_secs(2), async {
            while !condition() {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
        .await
        .expect("the session reached the expected state");
    }

    #[tokio::test(start_paused = true)]
    async fn the_page_records_a_session_and_pausing_releases_capture() {
        let host = FakeHost::new();
        host.add_client(client("c", 7, "Hero"));
        let plugin = Arc::new(Mobbing::default());
        let worker = plugin.clone();
        let character = host.character("c");
        let task = tokio::spawn(async move { worker.attach(character).await });
        let ask_with = |method: &str, params| {
            plugin.call(Call { host: host.host(), character: Some(host.character("c")), method: method.to_owned(), params })
        };
        let ask = |method: &str| ask_with(method, Value::Null);
        assert_eq!(host.capturing("c"), 0);
        assert_eq!(ask("start").await.unwrap()["running"], true);
        until(|| host.capturing("c") == 1).await;

        assert_eq!(
            host.pass_packets(
                "c",
                batch(&[
                    "in 1 Other - 9 10 10 2",
                    "in 2 317 900 10 10 2 100 100 0 0 1 7 3 -1",
                    "su 1 9 3 21 220 4 11 4211 0 0 1 82 120 0 0",
                    "su 2 900 3 21 220 4 11 4211 0 0 0 0 180 3 0",
                    "su 2 900 3 21 220 4 11 4211 0 0 0 0 180 3 0",
                ])
            ),
            1
        );
        let slot = plugin.slot(&("c".into(), 7));
        until(|| json!(slot.session.lock().unwrap().snapshot(0))["kills"] == 1).await;
        let paused = ask("pause").await.unwrap();
        assert_eq!(paused["kills"], 1);
        assert_eq!(
            paused["monsters"][0]["rows"],
            json!([{ "id": 7, "name": "Hero", "damage": 180 }, { "id": 9, "name": "Other", "damage": 120 }])
        );
        assert_eq!(ask_with("snapshot", json!("stats")).await.unwrap()["monsters"], json!([]));
        assert_eq!(ask_with("snapshot", json!("contribution")).await.unwrap()["monsters"], paused["monsters"]);
        until(|| host.capturing("c") == 0).await;
        tokio::time::advance(Duration::from_secs(5)).await;
        assert_eq!(ask("snapshot").await.unwrap()["elapsedMs"], paused["elapsedMs"]);

        assert_eq!(ask("start").await.unwrap()["kills"], 1);
        until(|| host.capturing("c") == 1).await;
        let reset = ask("reset").await.unwrap();
        assert_eq!(reset["kills"], 0);
        assert_eq!(reset["running"], true);
        assert_eq!(reset["monsters"][0]["id"], 21);
        let cleared = ask("clear-contribution").await.unwrap();
        assert_eq!(cleared["monsters"], json!([]));
        assert_eq!(cleared["kills"], reset["kills"]);
        assert_eq!(cleared["running"], true);
        assert!(cleared["revision"].as_u64() > reset["revision"].as_u64());
        task.abort();
        assert!(task.await.unwrap_err().is_cancelled());
        assert!(plugin.sessions.lock().unwrap().is_empty());
        assert_eq!(host.capturing("c"), 0);
    }

    #[test]
    fn clearing_contribution_keeps_stats_and_allows_new_hits() {
        let game = client("c", 7, "Hero").game.unwrap();
        let mut session = Session::default();
        session.start(&game);
        let kill = "su 1 7 3 21 220 4 11 4211 0 0 0 0 180 3 0";
        session.take(7, batch(&[kill]));
        session.clear_contribution();
        let cleared = json!(session.snapshot(0));
        assert_eq!(cleared["monsters"], json!([]));
        assert_eq!(cleared["kills"], 1);
        session.take(7, batch(&[kill, "su 1 7 3 22 220 4 11 4211 0 0 1 82 120 0 0"]));
        let updated = json!(session.snapshot(0));
        assert_eq!(updated["monsters"].as_array().unwrap().len(), 1);
        assert_eq!(updated["monsters"][0]["id"], 22);
        assert_eq!(updated["kills"], 1);
    }

    #[tokio::test(start_paused = true)]
    async fn monster_ids_are_scoped_to_their_map_and_life_and_expire_after_death() {
        let mut game = client("c", 7, "Hero").game.unwrap();
        let mut session = Session::default();
        session.start(&game);
        let hit = "su 1 7 3 21 220 4 11 4211 0 0 0 0 180 3 0 0 1600";
        session.take(7, batch(&[hit, "in 3 566 21 1 2", hit]));
        let monster = &json!(session.snapshot(0))["monsters"][0];
        assert_eq!(monster["rows"][0]["damage"], 180);
        assert_eq!(monster["maxHp"], 1600);
        assert_eq!(monster["defeated"], true);
        tokio::time::advance(Duration::from_millis(14_999)).await;
        assert_eq!(json!(session.snapshot(0))["monsters"][0]["id"], 21);
        tokio::time::advance(Duration::from_millis(1)).await;
        assert_eq!(json!(session.snapshot(0))["monsters"], json!([]));
        session.take(7, batch(&["in 3 566 21 1 2"]));
        game.map.id += 1;
        session.observe(&game);
        let snapshot = json!(session.snapshot(0));
        assert_eq!(snapshot["monsters"], json!([]));
        assert_eq!(snapshot["kills"], 2);
    }

    #[test]
    fn stats_count_xp_rollovers_pickups_and_confirmed_item_use() {
        let mut session = Session::default();
        session.start(&client("c", 7, "Hero").game.unwrap());
        session.take(
            7,
            batch(&[
                "lev 80 950 10 5 1000 100 0 0 100 15 500 0",
                "lev 81 30 10 10 1200 100 0 0 125 15 500 0",
                "drop 1011 200 11 14 2 0 -1",
                "get 1 9 200 0",
                "drop 1011 201 11 14 3 0 7",
                "get 1 7 201 0",
                "get 1 7 201 0",
                "ivn 1 2.1011.4.0",
            ]),
        );
        let mut use_item = batch(&["u_i 1 7 1 2 0 0", "ivn 1 2.1011.3.0", "ivn 1 2.1011.2.0"]);
        use_item.packets[0].direction = PacketDirection::Sent;
        session.take(7, use_item);
        let snapshot = json!(session.snapshot(0));
        assert_eq!(snapshot["stats"]["xp"][0]["gained"], 80);
        assert_eq!(snapshot["stats"]["xp"][1]["gained"], 5);
        assert_eq!(snapshot["stats"]["xp"][2]["gained"], 25);
        assert_eq!(
            snapshot["stats"]["items"][0],
            json!({
                "vnum": 1011, "name": null, "dropped": 5, "pickedUp": 3, "used": 1
            })
        );
    }
    #[test]
    fn rows_require_damage_and_kills_use_the_confirmed_group() {
        let mut session = Session::default();
        session.start(&client("c", 7, "Hero").game.unwrap());
        session.take(
            7,
            batch(&[
                "pinit 2 1|7|1|50|Hero 1|9|2|50|Friend",
                "in 3 566 21 1 2",
                "in 3 566 22 1 2",
                "in 3 566 23 1 2",
                "in 3 566 24 1 2",
                "su 1 7 3 21 220 4 11 4211 0 0 0 0 180 3 0 0 1600",
                "su 1 9 3 22 220 4 11 4211 0 0 0 0 180 3 0 0 1600",
                "su 1 8 3 23 220 4 11 4211 0 0 0 0 180 3 0 0 1600",
            ]),
        );
        let snapshot = json!(session.snapshot(0));
        assert_eq!(snapshot["monsters"].as_array().unwrap().len(), 3);
        let kills = &snapshot["killedMonsters"][0];
        assert_eq!(kills["vnum"], 566);
        assert_eq!(kills["own"], 1);
        assert_eq!(kills["total"], 2);
    }

    #[test]
    fn duplicate_drop_during_pause_keeps_its_pickup_eligible() {
        let game = client("c", 7, "Hero").game.unwrap();
        let mut session = Session::default();
        session.start(&game);
        let drop = "drop 1011 200 11 14 2 0 -1";
        session.take(7, batch(&[drop]));
        session.pause();
        session.take(7, batch(&[drop]));
        session.start(&game);
        session.take(7, batch(&["get 1 7 200 0"]));
        let snapshot = json!(session.snapshot(0));
        assert_eq!(snapshot["stats"]["items"][0]["dropped"], 2);
        assert_eq!(snapshot["stats"]["items"][0]["pickedUp"], 2);
    }

    #[test]
    fn a_confirmed_meal_replaces_the_previous_one_even_if_disabled() {
        let mut renewal = consumables::Renewal::default();
        renewal.configure(HashSet::from([2596]));
        renewal.used(2596);
        assert!(renewal.take("bf 1 7 0.874.100 0.867.100", 7).is_empty());
        renewal.used(2594);
        assert!(renewal.take("bf 1 7 0.867.100 0.874.100", 7).is_empty());
        assert!(renewal.take("bf 1 7 0.874.0 0.867.0", 7).is_empty());
    }

    #[test]
    fn limited_potions_renew_only_after_a_local_buff_removal() {
        let mut renewal = consumables::Renewal::default();
        renewal.configure(HashSet::from([1246]));
        assert!(renewal.take("bf 1 7 0.116.100", 7).is_empty());
        assert!(renewal.take("bf 1 7 0.116.0", 7).is_empty());
        renewal.used(9020);
        assert!(renewal.take("bf 1 7 0.116.100", 7).is_empty());
        assert!(renewal.take("bf 1 9 0.116.0", 7).is_empty());
        assert_eq!(renewal.take("bf 1 7 0.116.0", 7), [(1246, 9020)]);
        assert!(renewal.take("bf 1 7 0.116.0", 7).is_empty());
    }
}
