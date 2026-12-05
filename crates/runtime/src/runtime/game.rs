//! What is asked of the character of one client: what it carries and can do, and its packets.

use anyhow::{Result, ensure};
use nosvibebot_game::{
    Bag,
    packets::{PacketDirection, PacketRule},
};
use nosvibebot_link::{Owner, api};

use super::{LOADOUT, Runtime, check_rules};
use crate::views::SkillsView;

impl Runtime {
    /// What the character of a connected client carries.
    pub async fn inventory(&self, client_id: &str) -> Result<Vec<Bag>> {
        Ok(self.session(client_id)?.call::<api::inventory::Get>(()).await?)
    }

    /// The skills of the character of a connected client, and which of them are cooling
    /// down, with those of the pets and the partner that follow it.
    pub async fn skills(&self, client_id: &str) -> Result<SkillsView> {
        let session = self.session(client_id)?;
        let skills = session.call::<api::skills::List>(()).await?;
        // No pet or partner out, or a game that cannot tell: the character's skills still count.
        let companions = session.call::<api::companions::List>(()).await.unwrap_or_default();
        Ok(SkillsView { skills, companions })
    }

    /// Replaces the rules by which the player has a client's packets dropped: these are
    /// in force then, in place of what the packets config of the character said, until
    /// its loadout or that config changes. The rules in force are part of the client list
    /// (`ClientInfo::blocked_packets`); they end with the DLL session.
    pub async fn block_packets(&self, client_id: &str, rules: Vec<PacketRule>) -> Result<()> {
        let session = self.session(client_id)?;
        // In turn with what follows a loadout: whichever comes last is what is in force.
        let _one_at_a_time = self.packet_sync.lock().await;
        check_rules(&rules)?;
        // As one change: both are so, or neither.
        let told = session.block_packets_of(vec![(Owner::PLAYER, rules), (LOADOUT, Vec::new())]).await;
        self.publish(&mut self.state.lock().unwrap());
        Ok(told?)
    }

    /// The rules by which the player has a client's packets dropped for its session, apart
    /// from what a packets config drops: what the Packets tab of the window lists as the
    /// session's own. A tool's rules (`block_packets`) are among them.
    pub fn session_packets(&self, client_id: &str) -> Result<Vec<PacketRule>> {
        Ok(self.session(client_id)?.blocked_packets(&Owner::PLAYER))
    }

    /// Adds rules to those by which the player has a client's packets dropped for its
    /// session, and takes others away, and leaves every other rule as it is. The change is
    /// made to the rules as they are when it is made, not as somebody last saw them: what a
    /// tool put there meanwhile stays. Unlike `block_packets`, what a packets config drops
    /// stays as it is too, also on the login screen, where the config of the character that
    /// was last in the game is still in force. Answers the rules that are the session's now.
    pub async fn change_session_packets(&self, client_id: &str, block: Vec<PacketRule>, unblock: &[PacketRule]) -> Result<Vec<PacketRule>> {
        let session = self.session(client_id)?;
        check_rules(&block)?;
        // In turn with the tools' changes and with what follows a loadout.
        let _one_at_a_time = self.packet_sync.lock().await;
        let rules = changed(session.blocked_packets(&Owner::PLAYER), block, unblock);
        let told = session.block_packets(&Owner::PLAYER, rules).await;
        self.publish(&mut self.state.lock().unwrap());
        told?;
        Ok(session.blocked_packets(&Owner::PLAYER))
    }

    /// Adds a packet to a client's traffic: `Sent` sends it to the server as if the game
    /// had built it, `Received` makes the game handle it as if the server had sent it.
    pub async fn send_packet(&self, client_id: &str, direction: PacketDirection, text: String) -> Result<()> {
        ensure!(!text.trim().is_empty(), "the packet is empty");
        Ok(self.session(client_id)?.inject_packet(direction, text).await?)
    }
}

/// Rules with some taken away and others added, each once, in the order they came.
fn changed(mut rules: Vec<PacketRule>, block: Vec<PacketRule>, unblock: &[PacketRule]) -> Vec<PacketRule> {
    rules.retain(|rule| !unblock.contains(rule));
    for rule in block {
        if !rules.contains(&rule) {
            rules.push(rule);
        }
    }
    rules
}

#[cfg(test)]
mod tests {
    use nosvibebot_game::packets::{PacketDirection, PacketRule};

    use super::changed;

    fn rule(direction: PacketDirection, header: &str) -> PacketRule {
        PacketRule { direction, header: header.into() }
    }

    #[test]
    fn a_change_keeps_what_it_does_not_name() {
        let (spk, mv, say) =
            (rule(PacketDirection::Received, "spk"), rule(PacketDirection::Received, "mv"), rule(PacketDirection::Sent, "say"));
        // `spk` is a tool's, which the window did not know of: adding `mv` keeps it.
        assert_eq!(changed(vec![spk.clone()], vec![mv.clone()], &[]), [spk.clone(), mv.clone()]);
        assert_eq!(changed(vec![spk.clone(), mv.clone()], vec![], std::slice::from_ref(&mv)), std::slice::from_ref(&spk));
        // A rule that is there already is there once; one received is not one sent.
        assert_eq!(changed(vec![spk.clone()], vec![spk.clone(), say.clone()], &[]), [spk.clone(), say.clone()]);
        assert_eq!(changed(vec![say.clone()], vec![], &[rule(PacketDirection::Received, "say")]), [say]);
    }
}
