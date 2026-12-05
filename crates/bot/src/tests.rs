//! What the bots play: the configs of the library the loadout of their character names, as
//! the library holds them now.

use std::{
    path::PathBuf,
    sync::atomic::{AtomicU32, Ordering},
};

use nosvibebot_configs::config::PacketsConfig;
use serde_json::json;

use super::*;

const SKILLS: &str = "6f1c0c1e-0000-4000-8000-00000000000a";
const OTHER_SKILLS: &str = "6f1c0c1e-0000-4000-8000-00000000000b";
const PACKETS: &str = "6f1c0c1e-0000-4000-8000-00000000000c";
const MACRO: &str = "6f1c0c1e-0000-4000-8000-00000000000d";
const OTHER_PACKETS: &str = "6f1c0c1e-0000-4000-8000-00000000000e";

/// A data directory of its own, gone when the test is over.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let name = format!("nosvibebot-bots-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        Self(std::env::temp_dir().join(name))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn bots(folder: &Folder) -> (Arc<Library>, Bots) {
    let library = Arc::new(Library::open(folder.0.clone()));
    (library.clone(), Bots::new(library))
}

/// A skills config that casts these skills.
fn skills(id: &str, vnums: &[u32]) -> Config {
    let rules: Vec<_> = vnums.iter().map(|vnum| json!({ "vnum": vnum, "name": "Skill", "icon": 0, "enabled": true })).collect();
    serde_json::from_value(json!({ "id": id, "name": "Skills", "kind": "skills", "config": { "rules": rules } })).unwrap()
}

fn packets(headers: &[&str]) -> Config {
    let blocked: Vec<_> = headers.iter().map(|header| json!({ "direction": "received", "header": header })).collect();
    serde_json::from_value(json!({ "id": PACKETS, "name": "Packets", "kind": "packets", "config": { "blocked": blocked } })).unwrap()
}

fn cast(bots: &Bots, client_id: &str) -> Vec<u32> {
    bots.own_config(client_id).unwrap().skills.iter().map(|rule| rule.vnum).collect()
}

fn blocked(packets: &Option<PacketsConfig>) -> Vec<&str> {
    packets.iter().flat_map(|packets| &packets.blocked).map(|rule| rule.header.as_str()).collect()
}

#[test]
fn a_character_plays_the_configs_its_loadout_names() {
    let folder = Folder::new();
    let (library, bots) = bots(&folder);
    library.put(&[skills(SKILLS, &[240, 245])]).unwrap();

    let loadout = Loadout { skills: Some(SKILLS.into()), ..Loadout::default() };
    let (described, kept) = bots.equip("c", 7, loadout.clone());
    kept.unwrap();
    assert_eq!(described.loadout, loadout);
    assert_eq!(cast(&bots, "c"), [240, 245]);
    // It is the character's from now on, whichever client it logs in with.
    assert_eq!(library.loadout(7), loadout);
    assert_eq!(bots.describe("another client", 7).loadout, loadout);
    // And nobody else's.
    assert_eq!(bots.describe("c", 8).loadout, Loadout::default());
    assert!(cast(&bots, "c").is_empty());
}

#[test]
fn an_edit_reaches_the_bots_that_play_the_config() {
    let folder = Folder::new();
    let (library, bots) = bots(&folder);
    library.put(&[skills(SKILLS, &[240]), skills(OTHER_SKILLS, &[1])]).unwrap();
    let _ = bots.equip("plays it", 7, Loadout { skills: Some(SKILLS.into()), ..Loadout::default() });
    let _ = bots.equip("plays another", 8, Loadout { skills: Some(OTHER_SKILLS.into()), ..Loadout::default() });
    // What a running bot follows: it is told whenever what it plays changes.
    let mut followed = bots.bots.lock().unwrap().get("plays it").unwrap().config.subscribe();
    followed.mark_unchanged();

    let edited = skills(SKILLS, &[240, 245, 250]);
    library.put(std::slice::from_ref(&edited)).unwrap();
    let users = bots.update(&[edited]);

    assert_eq!(users, ["plays it"]);
    assert_eq!(cast(&bots, "plays it"), [240, 245, 250]);
    assert!(followed.has_changed().unwrap());
    assert_eq!(followed.borrow_and_update().skills.len(), 3);
    assert_eq!(cast(&bots, "plays another"), [1]);

    // An edit that changes nothing of what the bot plays does not wake it.
    let renamed = Config { name: "Renamed".into(), ..skills(SKILLS, &[240, 245, 250]) };
    library.put(std::slice::from_ref(&renamed)).unwrap();
    bots.update(&[renamed]);
    assert!(!followed.has_changed().unwrap());
}

#[test]
fn a_config_that_is_gone_counts_as_not_chosen() {
    let folder = Folder::new();
    let (library, bots) = bots(&folder);
    library.put(&[skills(SKILLS, &[240])]).unwrap();
    let loadout = Loadout { skills: Some(SKILLS.into()), combat: Some("never was".into()), ..Loadout::default() };
    let _ = bots.equip("c", 7, loadout.clone());
    assert_eq!(cast(&bots, "c"), [240]);

    library.remove(&[SKILLS.into()]).unwrap();
    assert_eq!(bots.forget(&[SKILLS.into()]).len(), 1);
    assert!(cast(&bots, "c").is_empty());
    // The loadout still names it: a config with that id that comes back is played again.
    assert_eq!(bots.describe("c", 7).loadout, loadout);
    library.put(&[skills(SKILLS, &[245])]).unwrap();
    bots.update(&[skills(SKILLS, &[245])]);
    assert_eq!(cast(&bots, "c"), [245]);
}

#[test]
fn what_a_loadout_says_about_packets_follows_every_change() {
    let folder = Folder::new();
    let (library, bots) = bots(&folder);
    library.put(&[packets(&["eff"])]).unwrap();

    // Without a packets config the bot says nothing about packets: the player's own rules stay.
    let (described, _) = bots.equip("c", 7, Loadout::default());
    assert!(described.packets.is_none());

    let (described, _) = bots.equip("c", 7, Loadout { packets: Some(PACKETS.into()), ..Loadout::default() });
    assert_eq!(blocked(&described.packets), ["eff"]);

    library.put(&[packets(&["eff", "su"])]).unwrap();
    assert_eq!(bots.update(&[packets(&["eff", "su"])]), ["c"]);
    assert_eq!(blocked(&bots.packets("c")), ["eff", "su"]);
    assert_eq!(bots.character_packets("c").map(|(character, _)| character), Some(7));

    // Whoever asks last is told what is current, whichever change it asks after: a save
    // followed by another loadout leaves the other loadout's rules, not the saved ones.
    library.put(&[Config { id: OTHER_PACKETS.into(), ..packets(&["in"]) }]).unwrap();
    let _ = bots.equip("c", 7, Loadout { packets: Some(OTHER_PACKETS.into()), ..Loadout::default() });
    assert!(bots.update(&[packets(&["eff"])]).is_empty(), "nothing plays the first config any more");
    assert_eq!(blocked(&bots.packets("c")), ["in"]);
    assert!(bots.packets("another client").is_none());

    // Once the config is gone, so is what it said.
    library.remove(&[OTHER_PACKETS.into()]).unwrap();
    assert_eq!(bots.forget(&[OTHER_PACKETS.into()]), ["c"]);
    assert!(bots.packets("c").is_none());
}

#[test]
fn the_macros_at_hand_are_those_of_the_loadout_that_the_library_holds() {
    let folder = Folder::new();
    let (library, bots) = bots(&folder);
    let body = json!({ "api": 1, "trigger": { "type": "manual" }, "characters": [] });
    let a_macro: Config = serde_json::from_value(json!({ "id": MACRO, "name": "Sell", "kind": "macro", "config": body })).unwrap();
    library.put(std::slice::from_ref(&a_macro)).unwrap();

    let _ = bots.equip("c", 7, Loadout { macros: vec![MACRO.into(), "gone".into()], ..Loadout::default() });
    assert_eq!(bots.macros("c").iter().map(|config| config.id.as_str()).collect::<Vec<_>>(), [MACRO]);
    // A macro a route names need not be at hand: the library has it.
    assert_eq!(bots.stored_config(MACRO).unwrap().name, "Sell");
    assert!(bots.macros("nobody").is_empty());
}
