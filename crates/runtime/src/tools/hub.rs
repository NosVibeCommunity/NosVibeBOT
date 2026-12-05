//! Who is connected to the tool API and what each tool subscribed to; hands every event to
//! the subscriptions that want it.

use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

use nosvibebot_configs::bot::BotStatus;
use nosvibebot_game::{
    ClientInfo, Entity, EntityChanges,
    packets::{Packet, PacketDirection},
};
use nosvibebot_tool_api::{self as wire, Event, Permission};
use serde::Serialize;
use serde_json::{Value, json};
use tokio::sync::{Notify, mpsc};

use crate::runtime::Interest;

/// How many messages may wait for a slow tool before its events are thrown away.
pub const OUTBOX: usize = 8192;

/// What a subscription is about, with what it narrows it down to.
#[derive(Debug, Clone)]
pub enum Topic {
    /// The packets of a client: those of one direction, or with one of some headers, if asked.
    Packets { direction: Option<PacketDirection>, headers: Option<HashSet<String>> },
    /// What stands on a client's map: all of it once, then what changes.
    Entities,
    /// The list of game clients, whenever anything in it changes.
    Clients,
    /// What a client's bot is doing.
    Bot,
}

impl Topic {
    /// The topic it is, as the API names it.
    pub fn wire(&self) -> wire::Topic {
        match self {
            Self::Packets { .. } => wire::Topic::Packets,
            Self::Entities => wire::Topic::Entities,
            Self::Clients => wire::Topic::Clients,
            Self::Bot => wire::Topic::Bot,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Subscription {
    pub topic: Topic,
    /// The client it is about; every client when absent.
    pub client: Option<String>,
}

impl Subscription {
    fn covers(&self, client_id: &str) -> bool {
        self.client.as_deref().is_none_or(|client| client == client_id)
    }
}

/// A subscription of a tool, with what it has the game clients do for it.
struct Held {
    subscription: Subscription,
    /// Keeps the packets captured, or the maps watched, for as long as the tool is subscribed.
    _interest: Option<Interest>,
    /// For `clients`: the list as this subscription last saw it. A change its tool cannot
    /// see is not told.
    clients: Option<String>,
}

/// What a connection is let do: which tool it is, and what the player allowed it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Granted {
    /// The id of the tool.
    pub tool: String,
    pub permissions: Vec<Permission>,
    /// The page it shows inside the window, if it registered one.
    pub page: Option<Page>,
}

/// A page a tool shows inside the window (docs/EMBEDDING.md): where it is, and the
/// process that served it when the tool registered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    /// `http://127.0.0.1:<port>/…`.
    pub url: String,
    pub port: u16,
    /// The process of the tool's connection, which listened on the port then.
    pub pid: u32,
    /// When it was registered, counted from the first page NosVibeBOT was told of: the page a
    /// tool shows is the one it registered last.
    pub registered: u64,
}

/// The end of a connection whose tool the player took back: once it is, nothing more is
/// sent on it, and it is not let in again.
#[derive(Default)]
pub struct Closing {
    revoked: AtomicBool,
    /// Wakes the connection's task, which then closes it.
    pub notify: Notify,
}

impl Closing {
    /// Whether the player took back what the tool of the connection was allowed.
    pub fn revoked(&self) -> bool {
        self.revoked.load(Ordering::SeqCst)
    }
}

struct Connection {
    outbox: mpsc::Sender<String>,
    closing: Arc<Closing>,
    /// None until the tool registered, and again once the player took back what it was allowed.
    granted: Option<Granted>,
    subscriptions: HashMap<u64, Held>,
    /// Events thrown away because the tool did not keep up; told with the next one that fits.
    lost: u64,
}

#[derive(Default)]
pub struct ToolHub {
    connections: Mutex<HashMap<u64, Connection>>,
    next_id: AtomicU64,
}

impl ToolHub {
    /// Registers a connected tool; its messages go to `outbox`. Returns its id.
    pub fn connect(&self, outbox: mpsc::Sender<String>) -> u64 {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed) + 1;
        let connection = Connection { outbox, closing: Arc::default(), granted: None, subscriptions: HashMap::new(), lost: 0 };
        self.connections.lock().unwrap().insert(id, connection);
        id
    }

    pub fn disconnect(&self, connection: u64) {
        // Dropped after the lock: what it held (an `Interest`) has locks of its own.
        let gone = self.connections.lock().unwrap().remove(&connection);
        drop(gone);
    }

    /// What tells a connection that it is to close; none if it is gone.
    pub fn closing(&self, connection: u64) -> Option<Arc<Closing>> {
        Some(self.connections.lock().unwrap().get(&connection)?.closing.clone())
    }

    pub fn is_connected(&self, connection: u64) -> bool {
        self.connections.lock().unwrap().contains_key(&connection)
    }

    /// Lets a connection do what its tool was allowed. False if it is gone, registered
    /// already, or taken back: a connection is one tool, once.
    pub fn grant(&self, connection: u64, granted: Granted) -> bool {
        let mut connections = self.connections.lock().unwrap();
        match connections.get_mut(&connection) {
            Some(connection) if connection.granted.is_none() && !connection.closing.revoked() => {
                connection.granted = Some(granted);
                true
            }
            _ => false,
        }
    }

    /// What a connection is let do; none if it did not register.
    pub fn granted(&self, connection: u64) -> Option<Granted> {
        self.connections.lock().unwrap().get(&connection)?.granted.clone()
    }

    /// Takes back what the connections of a tool were let do, ends what they subscribed
    /// to, and closes them: nothing more reaches them, not even what was on its way.
    pub fn revoke(&self, tool: &str) {
        let mut ended = Vec::new();
        let mut connections = self.connections.lock().unwrap();
        for connection in connections.values_mut() {
            if connection.granted.as_ref().is_some_and(|granted| granted.tool == tool) {
                connection.granted = None;
                // Dropped after the lock: what they held (an `Interest`) has locks of its own.
                ended.push(std::mem::take(&mut connection.subscriptions));
                connection.closing.revoked.store(true, Ordering::SeqCst);
                connection.closing.notify.notify_one();
            }
        }
        drop(connections);
        drop(ended);
    }

    /// The ids of the tools that are connected and registered right now.
    pub fn registered(&self) -> HashSet<String> {
        let connections = self.connections.lock().unwrap();
        connections.values().filter_map(|connection| Some(connection.granted.as_ref()?.tool.clone())).collect()
    }

    /// The page a tool shows right now, and the connection it is of: that of its
    /// connection that registered last, of those that registered one.
    pub fn page(&self, tool: &str) -> Option<(u64, Page)> {
        let connections = self.connections.lock().unwrap();
        let mut showing: Vec<_> = connections
            .iter()
            .filter_map(|(id, connection)| {
                connection.granted.as_ref().filter(|granted| granted.tool == tool)?.page.clone().map(|page| (*id, page))
            })
            .collect();
        showing.sort_by_key(|(_, page)| page.registered);
        showing.pop()
    }

    /// Adds a subscription of a connection, with the interest that goes with it; returns
    /// its id, unique among all subscriptions. None if the connection is gone, or no longer
    /// let do what `granted` let it when the subscription was checked: what the player took
    /// back in the meantime is not added after it.
    pub fn subscribe(&self, connection: u64, granted: &Granted, subscription: Subscription, interest: Option<Interest>) -> Option<u64> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed) + 1;
        let mut connections = self.connections.lock().unwrap();
        let connection = connections.get_mut(&connection).filter(|connection| connection.granted.as_ref() == Some(granted))?;
        connection.subscriptions.insert(id, Held { subscription, _interest: interest, clients: None });
        Some(id)
    }

    /// Ends a subscription of a connection; false if it has none with that id.
    pub fn unsubscribe(&self, connection: u64, subscription: u64) -> bool {
        let ended =
            self.connections.lock().unwrap().get_mut(&connection).and_then(|connection| connection.subscriptions.remove(&subscription));
        // Dropped after the lock: what it held (an `Interest`) has locks of its own.
        ended.is_some()
    }

    /// The subscriptions of a connection, by id.
    pub fn subscriptions(&self, connection: u64) -> Vec<(u64, Subscription)> {
        let connections = self.connections.lock().unwrap();
        let Some(connection) = connections.get(&connection) else { return Vec::new() };
        let mut list: Vec<_> = connection.subscriptions.iter().map(|(id, held)| (*id, held.subscription.clone())).collect();
        list.sort_by_key(|(id, _)| *id);
        list
    }

    pub fn packets(&self, client_id: &str, packets: &[Packet]) {
        for packet in packets {
            let header = packet.text.split_whitespace().next().unwrap_or("");
            self.publish(Some(client_id), &packet, |topic| match topic {
                Topic::Packets { direction, headers } => {
                    direction.is_none_or(|direction| direction == packet.direction)
                        && headers.as_ref().is_none_or(|headers| headers.contains(header))
                }
                _ => false,
            });
        }
    }

    /// Everything on a client's map.
    pub fn entities(&self, client_id: &str, entities: &[Entity]) {
        self.publish(Some(client_id), &all_event(entities), |topic| matches!(topic, Topic::Entities));
    }

    /// What changed on a client's map since the last report.
    pub fn entity_changes(&self, client_id: &str, changes: &EntityChanges) {
        self.publish(Some(client_id), &changes_event(changes), |topic| matches!(topic, Topic::Entities));
    }

    /// The list of clients, to each tool as much of it as it may see (`for_tool`).
    pub fn clients(&self, clients: &[ClientInfo]) {
        let mut connections = self.connections.lock().unwrap();
        for connection in connections.values_mut() {
            let Some(granted) = &connection.granted else { continue };
            if !connection.subscriptions.values().any(|held| matches!(held.subscription.topic, Topic::Clients)) {
                continue;
            }
            let seen = for_tool(clients, &granted.permissions);
            let Ok(text) = serde_json::to_string(&seen) else { continue };
            // What changed may be what this tool does not see: then it is told nothing.
            let mut matching: Vec<u64> = connection
                .subscriptions
                .iter_mut()
                .filter(|(_, held)| matches!(held.subscription.topic, Topic::Clients) && held.clients.as_ref() != Some(&text))
                .map(|(id, held)| {
                    held.clients = Some(text.clone());
                    *id
                })
                .collect();
            matching.sort_unstable();
            for id in matching {
                let event = Event::new(id, wire::Topic::Clients, None, &seen, connection.lost);
                let Ok(text) = serde_json::to_string(&event) else { continue };
                match connection.outbox.try_send(text) {
                    Ok(()) => connection.lost = 0,
                    Err(_) => connection.lost += 1,
                }
            }
        }
    }

    pub fn bot(&self, client_id: &str, status: &BotStatus) {
        self.publish(Some(client_id), status, |topic| matches!(topic, Topic::Bot));
    }

    /// Sends one event to every subscription whose topic `wants` it and that covers the
    /// client (an event about no client in particular goes to all of them).
    fn publish<T: Serialize>(&self, client: Option<&str>, data: &T, wants: impl Fn(&Topic) -> bool) {
        let mut connections = self.connections.lock().unwrap();
        for connection in connections.values_mut() {
            let mut matching: Vec<_> = connection
                .subscriptions
                .iter()
                .map(|(id, held)| (id, &held.subscription))
                .filter(|(_, sub)| wants(&sub.topic) && client.is_none_or(|client| sub.covers(client)))
                .collect();
            matching.sort_by_key(|(id, _)| **id);
            for (id, sub) in matching {
                let event = Event::new(*id, sub.topic.wire(), client, data, connection.lost);
                let Ok(text) = serde_json::to_string(&event) else { continue };
                match connection.outbox.try_send(text) {
                    Ok(()) => connection.lost = 0,
                    Err(_) => connection.lost += 1,
                }
            }
        }
    }

    /// Sends the list of clients to one new subscription of `clients`, as its tool may see it.
    pub fn first_clients(&self, connection: u64, subscription: u64, clients: &[ClientInfo]) {
        let mut connections = self.connections.lock().unwrap();
        let Some(conn) = connections.get_mut(&connection) else { return };
        let Some(granted) = &conn.granted else { return };
        let seen = for_tool(clients, &granted.permissions);
        // This subscription's own: the others of the connection may not have seen it yet.
        let Some(held) = conn.subscriptions.get_mut(&subscription) else { return };
        held.clients = serde_json::to_string(&seen).ok();
        let event = Event::new(subscription, wire::Topic::Clients, None, &seen, 0);
        if let Ok(text) = serde_json::to_string(&event) {
            let _ = conn.outbox.try_send(text);
        }
    }
}

/// The game clients as a tool with these permissions sees them. Which clients run, and
/// what state they are in, takes no permission; the character and its map take
/// `game.read`, what the bot does `bot.read`, the packets dropped `packets.block`.
pub fn for_tool(clients: &[ClientInfo], permissions: &[Permission]) -> Vec<ClientInfo> {
    clients
        .iter()
        .map(|client| {
            let mut client = client.clone();
            if !permissions.contains(&Permission::GameRead) {
                client.game = None;
            }
            if !permissions.contains(&Permission::BotRead) {
                client.bot_running = false;
            }
            if !permissions.contains(&Permission::PacketsBlock) {
                client.blocked_packets.clear();
            }
            client
        })
        .collect()
}

/// What an event of `entities` carries when it tells the whole map.
pub(super) fn all_event(entities: &[Entity]) -> Value {
    json!({ "kind": "all", "entities": entities })
}

/// What an event of `entities` carries when it tells what changed on the map.
pub(super) fn changes_event(changes: &EntityChanges) -> Value {
    let mut data = serde_json::to_value(changes).unwrap_or(Value::Null);
    if let Value::Object(fields) = &mut data {
        fields.insert("kind".into(), "changes".into());
    }
    data
}
