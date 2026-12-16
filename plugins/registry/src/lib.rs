//! Every plugin compiled into NosVibeBOT, in the order of their ids.
//!
//! Written by `cargo xtask sync-plugins` from the folders of plugins/: do not edit.

#![forbid(unsafe_code)]

use nosvibebot_plugin_api::Registered;

/// The plugins, each with the id of its folder and its `plugin.toml`.
// Laid out by `cargo xtask sync-plugins`, whose check compares it to what it writes.
#[rustfmt::skip]
pub fn all() -> Vec<Registered> {
    vec![
        Registered::new("damage-meter", include_str!("../../damage-meter/plugin.toml"), nosvibebot_plugin_damage_meter::plugin),
        Registered::new("event-timers", include_str!("../../event-timers/plugin.toml"), nosvibebot_plugin_event_timers::plugin),
    ]
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_plugin_has_a_manifest_of_its_own() {
        let ids: Vec<String> = super::all().into_iter().map(|plugin| plugin.manifest.id).collect();
        assert_eq!(ids, ["damage-meter", "event-timers"]);
    }
}
