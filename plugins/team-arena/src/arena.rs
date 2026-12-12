//! Packet parser for Arena of Talents (`map 2006` lobby, `map 2015` match).

pub const ARENA_LOBBY_MAP_ID: u32 = 2006;
pub const ARENA_MATCH_MAP_ID: u32 = 2015;
pub const TEI_KEN_VNUM: u16 = 2108;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArenaEvent {
    /// `qnai #arena^0^1 ...` -> confirm Time Circle teleport to map 2006.
    EnterArenaConfirm(String),
    /// `npc_req 2 <npcId> 9618` -> Tei Ken dialog opened.
    TeiKenDialog(u32),
    /// `sayi 1 -1 10 2071 ...` -> queued for Arena of Talents.
    Registered,
    /// `sayi 1 <selfId> 10 2073 4 <remaining> ...` -> entries left today.
    RemainingEntries(u32),
    /// `ta_fc <slot> <selfId>` -> called into the combat ring.
    CalledToRing,
    /// `ta_f ...` / `ta_sv ...` -> match finished.
    MatchFinished,
}

pub fn parse_packet(text: &str, self_id: u32) -> Option<ArenaEvent> {
    let words: Vec<&str> = text.trim().split_whitespace().collect();
    let opcode = *words.first()?;

    match opcode {
        "qnai" => {
            let cmd = *words.get(1)?;
            if cmd.starts_with("#arena^") { Some(ArenaEvent::EnterArenaConfirm(cmd.to_owned())) } else { None }
        }
        "npc_req" => {
            if words.len() >= 4 && words[1] == "2" && words[3] == "9618" {
                let npc_id = words[2].parse().ok()?;
                Some(ArenaEvent::TeiKenDialog(npc_id))
            } else {
                None
            }
        }
        "sayi" => {
            if words.len() < 5 || words[1] != "1" {
                return None;
            }
            if words[4] == "2071" {
                return Some(ArenaEvent::Registered);
            }
            if words.len() >= 7 && words[4] == "2073" && words[2].parse::<u32>().ok() == Some(self_id) {
                let remaining = words[6].parse().ok()?;
                return Some(ArenaEvent::RemainingEntries(remaining));
            }
            None
        }
        "ta_fc" => {
            if words.len() >= 3 && words[2].parse::<u32>().ok() == Some(self_id) {
                Some(ArenaEvent::CalledToRing)
            } else {
                None
            }
        }
        "ta_f" | "ta_sv" => {
            if opcode == "ta_sv" && words.get(1) == Some(&"0") {
                return None;
            }
            Some(ArenaEvent::MatchFinished)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_time_circle_and_tei_ken_registration() {
        assert_eq!(parse_packet("qnai #arena^0^1 716 4 500 0", 7732), Some(ArenaEvent::EnterArenaConfirm("#arena^0^1".into())));
        assert_eq!(parse_packet("npc_req 2 54136 9618", 7732), Some(ArenaEvent::TeiKenDialog(54136)));
        assert_eq!(parse_packet("sayi 1 -1 10 2071 0 0 0 0 0", 7732), Some(ArenaEvent::Registered));
        assert_eq!(parse_packet("sayi 1 7732 10 2073 4 4 0 0 0", 7732), Some(ArenaEvent::RemainingEntries(4)));
        assert_eq!(parse_packet("sayi 1 9999 10 2073 4 4 0 0 0", 7732), None);
    }

    #[test]
    fn parses_match_events() {
        assert_eq!(parse_packet("ta_fc 0 7732", 7732), Some(ArenaEvent::CalledToRing));
        assert_eq!(parse_packet("ta_fc 0 3860", 7732), None);
        assert_eq!(parse_packet("ta_sv 0", 7732), None);
        assert_eq!(parse_packet("ta_sv 1", 7732), Some(ArenaEvent::MatchFinished));
        assert_eq!(parse_packet("ta_f 0 1 2 0 0 4 3 3 2", 7732), Some(ArenaEvent::MatchFinished));
    }
}
