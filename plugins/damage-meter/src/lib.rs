//! A damage meter: how much damage each character on the map deals, from the hits the server
//! tells everyone on it about (`meter.rs`). The page picks the game client it looks through,
//! and turns its meter on and off; only while it is on are the packets of that client
//! captured.

mod meter;

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use base64::{Engine, engine::general_purpose::STANDARD};
use meter::{Event, Look, Meter, Snapshot, read};
use nosvibebot_plugin_api::{
    Call, Character, Host, Plugin, Result, Value, async_trait, bail,
    game::{ClientInfo, ClientStatus, packets::PacketDirection},
    gamefiles::ImageRef,
    json,
    tokio::{self, sync::watch},
};
use serde::Deserialize;

/// How often the page is told the counts, at most.
const TELL_EVERY: Duration = Duration::from_millis(500);
/// How often the map is looked at to learn who is who, at most.
const LOOK_EVERY: Duration = Duration::from_secs(2);
/// How often it is looked at anyway, while the meter counts: names change when Settings hide them.
const REFRESH_EVERY: Duration = Duration::from_secs(10);
/// How often the page is told the game clients, while it is open.
const CLIENTS_EVERY: Duration = Duration::from_secs(2);

pub fn plugin() -> impl Plugin {
    DamageMeter::default()
}

#[derive(Default)]
struct DamageMeter {
    /// By game client.
    clients: Arc<Mutex<HashMap<String, Slot>>>,
}

/// The meter of one game client, and whether it is on.
struct Slot {
    meter: Meter,
    on: watch::Sender<bool>,
}

/// The game clients the page can look through: those with a character in the game and
/// NosVibeBOT's DLL in them, which tells the hits.
fn playing(host: &Host) -> Vec<ClientInfo> {
    host.clients().into_iter().filter(|client| client.game.is_some() && client.status == ClientStatus::Connected).collect()
}

/// Stops the meter's clock when counting ends, however it ends: the character leaving the
/// game (its attachment is dropped) counts no time until it is back.
struct Pause<'a> {
    meter: &'a DamageMeter,
    character: &'a Character,
}

impl Drop for Pause<'_> {
    fn drop(&mut self) {
        // Only its own meter: another character of the client may have one already, which
        // this one does not replace.
        let mut clients = self.meter.clients.lock().unwrap();
        if let Some(slot) = clients.get_mut(self.character.client_id())
            && slot.meter.character_id() == self.character.id()
        {
            slot.meter.switch(false);
        }
    }
}

#[derive(Deserialize)]
struct Switch {
    on: bool,
}

impl DamageMeter {
    /// Does something with the meter of a character's client: a new one if another
    /// character played there before.
    fn with<T>(&self, character: &Character, f: impl FnOnce(&mut Slot) -> T) -> T {
        let mut clients = self.clients.lock().unwrap();
        let new = || Meter::new(character.id(), character.name(), character.game().map(|game| Look::of(&game.player)));
        let slot = clients.entry(character.client_id().to_owned()).or_insert_with(|| Slot { meter: new(), on: watch::Sender::new(false) });
        if slot.meter.character_id() != character.id() {
            slot.meter = new();
            slot.meter.switch(*slot.on.borrow());
        }
        f(slot)
    }

    fn snapshot(&self, character: &Character) -> Snapshot {
        self.with(character, |slot| slot.meter.snapshot())
    }

    /// Learns who is who from what stands on the map.
    async fn look(&self, character: &Character, looked: &mut Option<Instant>) {
        *looked = Some(Instant::now());
        match character.entities().await {
            Ok(entities) => self.with(character, |slot| {
                slot.meter.learn(&entities);
                // Its own look too: a specialist changes the portrait.
                if let Some(game) = character.game() {
                    slot.meter.see(&game.player);
                }
            }),
            Err(e) => character.host().warn(format!("cannot see who is on the map of {}: {e:#}", character.name())),
        }
    }

    /// Counts for as long as the meter is on.
    async fn count(&self, character: &Character, on: &mut watch::Receiver<bool>) -> Result<bool> {
        let mut packets = character.packets()?;
        self.with(character, |slot| slot.meter.switch(true));
        let _pause = Pause { meter: self, character };
        let mut looked = None;
        self.look(character, &mut looked).await;
        let due = |looked: Option<Instant>| looked.is_none_or(|at| at.elapsed() >= LOOK_EVERY);
        let mut tell = tokio::time::interval(TELL_EVERY);
        let mut changed = true;
        loop {
            tokio::select! {
                batch = packets.next() => {
                    // The client is gone.
                    let Some(batch) = batch else { return Ok(false) };
                    let from_server = batch.packets.iter().filter(|packet| packet.direction == PacketDirection::Received && !packet.injected);
                    let events: Vec<Event> = from_server.filter_map(|packet| read(&packet.text)).collect();
                    if events.is_empty() {
                        continue;
                    }
                    if self.with(character, |slot| slot.meter.strangers(&events)) && due(looked) {
                        self.look(character, &mut looked).await;
                    }
                    self.with(character, |slot| events.into_iter().for_each(|event| slot.meter.take(event)));
                    changed = true;
                }
                _ = tell.tick() => {
                    if changed {
                        character.emit(self.snapshot(character))?;
                        changed = false;
                    }
                    let stale = looked.is_none_or(|at| at.elapsed() >= REFRESH_EVERY);
                    if stale || (self.with(character, |slot| slot.meter.has_unknown()) && due(looked)) {
                        self.look(character, &mut looked).await;
                        changed = true;
                    }
                }
                switched = on.changed() => {
                    switched?;
                    if !*on.borrow() {
                        return Ok(true);
                    }
                }
            }
        }
    }
}

/// The picture of a portrait icon, as a `data:` URL the page can show; `null` if the game
/// files have none.
async fn portrait(call: &Call) -> Result<Value> {
    #[derive(Deserialize)]
    struct Asked {
        icon: u16,
    }
    let Asked { icon } = serde_json::from_value(call.params.clone())?;
    let client_id = call.character()?.client_id().to_owned();
    let png = call.host.image(&client_id, ImageRef::Icon { id: u32::from(icon) }).await?;
    Ok(json!(png.map(|png| format!("data:image/png;base64,{}", STANDARD.encode(png)))))
}

#[async_trait]
impl Plugin for DamageMeter {
    /// Tells the page which game clients it can look through, while it is open.
    async fn run(&self, host: Host) -> Result<()> {
        loop {
            host.listening(true).await;
            loop {
                host.emit(playing(&host))?;
                tokio::select! {
                    () = tokio::time::sleep(CLIENTS_EVERY) => {}
                    () = host.listening(false) => break,
                }
            }
        }
    }

    /// Counts what the character sees while its client's meter is on.
    async fn attach(&self, character: Character) -> Result<()> {
        let mut on = self.with(&character, |slot| slot.on.subscribe());
        loop {
            on.wait_for(|on| *on).await?;
            if !self.count(&character, &mut on).await? {
                return Ok(());
            }
            character.emit(self.snapshot(&character))?;
        }
    }

    /// What the page asks, about the client it looks through.
    async fn call(&self, call: Call) -> Result<Value> {
        match call.method.as_str() {
            "clients" => return Ok(json!(playing(&call.host))),
            "portrait" => return portrait(&call).await,
            _ => {}
        }
        let character = call.character()?;
        let snapshot = match call.method.as_str() {
            "meter" => {
                // While it does not count, the names are learned when the page looks: they
                // change when Settings hide them.
                if !self.with(character, |slot| *slot.on.borrow()) {
                    self.look(character, &mut None).await;
                }
                self.snapshot(character)
            }
            "switch" => {
                let Switch { on } = serde_json::from_value(call.params.clone())?;
                self.with(character, |slot| {
                    slot.meter.switch(on);
                    slot.on.send_replace(on);
                    slot.meter.snapshot()
                })
            }
            "reset" => self.with(character, |slot| {
                slot.meter.reset();
                slot.meter.snapshot()
            }),
            other => bail!("the damage meter has no method `{other}`"),
        };
        Ok(json!(snapshot))
    }
}

#[cfg(test)]
mod tests {
    use nosvibebot_plugin_api::{
        PacketBatch,
        game::{
            Entity, Gauge, Npc, Position,
            packets::{Packet, PacketDirection},
        },
        testkit::{FakeHost, client},
    };

    use super::*;

    fn received(seq: u64, text: &str) -> Packet {
        Packet { seq, time: 0, direction: PacketDirection::Received, text: text.into(), blocked: false, injected: false }
    }

    async fn ask(meter: &DamageMeter, host: &Host, method: &str, params: Value) -> Value {
        let call = Call { host: host.clone(), character: host.character("c"), method: method.into(), params };
        meter.call(call).await.unwrap()
    }

    /// Waits until the fake host has seen something.
    async fn until(what: impl Fn() -> bool) {
        tokio::time::timeout(Duration::from_secs(5), async {
            while !what() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("it came");
    }

    #[tokio::test]
    async fn it_counts_the_hits_of_the_map_only_while_it_is_on() {
        let fake = FakeHost::new();
        fake.add_client(client("c", 7, "Hero"));
        // A pet of the character, out before the meter was turned on.
        fake.set_entities("c", vec![Entity::Npc(pet(900, 7))]);
        let host = fake.host();
        let meter = Arc::new(DamageMeter::default());
        let attached = {
            let (meter, character) = (meter.clone(), fake.character("c"));
            tokio::spawn(async move { meter.attach(character).await })
        };

        let clients = ask(&meter, &host, "clients", Value::Null).await;
        assert_eq!(clients.as_array().unwrap().iter().map(|client| client["id"].as_str().unwrap()).collect::<Vec<_>>(), ["c"]);
        // Off: nothing is captured.
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(fake.capturing("c"), 0);

        ask(&meter, &host, "switch", json!({ "on": true })).await;
        until(|| fake.capturing("c") > 0).await;
        let batch = PacketBatch {
            packets: vec![
                received(1, "su 1 7 3 1 220 4 11 4211 0 0 1 90 1000 0 0"),
                received(2, "su 2 900 3 1 0 0 0 0 0 0 0 0 250 0 0"),
                received(3, "in 1 Other - 42 30 40 2"),
                received(4, "su 1 42 3 2 220 4 11 4211 0 0 1 90 3000 3 0"),
            ],
            dropped: 0,
        };
        fake.pass_packets("c", batch);
        // The meter tells the page as soon as it is on, before it has counted anything: what
        // is waited for is a snapshot with both of them in it.
        until(|| fake.emitted().iter().any(|(_, shown)| shown["rows"].as_array().is_some_and(|rows| rows.len() == 2))).await;

        let shown = ask(&meter, &host, "meter", Value::Null).await;
        assert_eq!(shown["on"], true);
        let rows = shown["rows"].as_array().unwrap();
        assert_eq!(rows.iter().map(|row| row["name"].as_str().unwrap()).collect::<Vec<_>>(), ["Other", "Hero"]);
        assert_eq!(
            (rows[1]["damage"].as_u64(), rows[1]["companionDamage"].as_u64(), rows[1]["kills"].as_u64()),
            (Some(1000), Some(250), Some(1))
        );
        assert_eq!(rows[0]["criticals"], 1);

        ask(&meter, &host, "switch", json!({ "on": false })).await;
        until(|| fake.capturing("c") == 0).await;
        let reset = ask(&meter, &host, "reset", Value::Null).await;
        assert_eq!(reset["rows"], json!([]));
        attached.abort();
    }

    fn pet(id: u32, owner: u32) -> Npc {
        let gauge = Gauge { percent: 100, current: None, max: None };
        Npc {
            id,
            vnum: 317,
            name: "Pet".into(),
            level: 1,
            hero_level: 0,
            race: 0,
            icon: 0,
            hp: gauge,
            mp: gauge,
            position: Position { x: 10, y: 10 },
            direction: 0,
            speed: 10,
            owner_id: Some(owner),
            is_partner: false,
            is_pet: true,
        }
    }
}
