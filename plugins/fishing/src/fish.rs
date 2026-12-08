//! Packet parser and helpers for Fishing SP automation.
//!
//! Packet meanings follow the MIT-licensed `FishBot-v2` reference:
//! - `guri 6 1 <selfId> 30` -> normal fish bite
//! - `guri 6 1 <selfId> 31` -> legendary fish bite
//! - `guri 6 1 <selfId> 0`  -> fishing cycle ended, ready to cast again
//! - `say 1 <selfId> 10 fish data ...` -> fish result message, ready to cast again
//! - `sayi 1 <selfId> <type> 2497 ...` -> out of bait
//! - `sr <castId>` / `eff 1 <selfId> 8` -> skill cooldown updates
//! - `c_map <...> 1` / `tp 1 <selfId> ...` -> safety stop on map change or teleport

pub const THROW_ROD_CAST_ID: u16 = 1;
pub const REEL_IN_CAST_ID: u16 = 2;

pub const MAKE_BAIT_CAST_ID: u16 = 3;
pub const EXP_BUFF_CAST_ID: u16 = 8;
pub const FISH_LINE_CAST_ID: u16 = 9;
pub const PRO_BAIT_CAST_ID: u16 = 10;

pub const MAKE_BAIT_VNUM: u32 = 967;
pub const BAIT_ITEM_VNUM: u32 = 2614;
pub const EXP_BUFF_VNUM: u32 = 1007;
pub const FISH_LINE_VNUM: u32 = 1008;
pub const PRO_BAIT_VNUM: u32 = 1009;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FishEvent {
    Bite { legendary: bool },
    CycleEnded,
    FishData,
    OutOfBait,
    SkillReady(u16),
    CooldownsReset,
    MapChanged,
    Teleported,
}

pub fn parse_packet(text: &str, self_id: u32) -> Option<FishEvent> {
    let words: Vec<&str> = text.trim().split(' ').collect();
    let opcode = *words.first()?;

    match opcode {
        "guri" => {
            if words.len() < 5 || words[1] != "6" || words[2] != "1" {
                return None;
            }
            if words[3].parse::<u32>().ok()? != self_id {
                return None;
            }
            match words[4] {
                "30" => Some(FishEvent::Bite { legendary: false }),
                "31" => Some(FishEvent::Bite { legendary: true }),
                "0" => Some(FishEvent::CycleEnded),
                _ => None,
            }
        }
        "say" => {
            if words.len() < 6 || words[1] != "1" {
                return None;
            }
            if words[2].parse::<u32>().ok()? != self_id {
                return None;
            }
            if words[3] == "10" && words[4] == "fish" && words[5] == "data" { Some(FishEvent::FishData) } else { None }
        }
        "sayi" => {
            if words.len() < 5 || words[1] != "1" {
                return None;
            }
            if words[2].parse::<u32>().ok()? != self_id {
                return None;
            }
            if words[4] == "2497" { Some(FishEvent::OutOfBait) } else { None }
        }
        "sr" => {
            let cast_id = words.get(1)?.parse::<u16>().ok()?;
            Some(FishEvent::SkillReady(cast_id))
        }
        "eff" => {
            if words.len() >= 4 && words[1] == "1" && words[2].parse::<u32>().ok() == Some(self_id) && words[3] == "8" {
                Some(FishEvent::CooldownsReset)
            } else {
                None
            }
        }
        "c_map" => {
            if words.len() >= 4 && words[3] == "1" {
                Some(FishEvent::MapChanged)
            } else {
                None
            }
        }
        "tp" => {
            if words.len() >= 6 && words[1] == "1" && words[2].parse::<u32>().ok() == Some(self_id) {
                Some(FishEvent::Teleported)
            } else {
                None
            }
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_bites_and_cycle_end_for_self_only() {
        assert_eq!(parse_packet("guri 6 1 7 30", 7), Some(FishEvent::Bite { legendary: false }));
        assert_eq!(parse_packet("guri 6 1 7 31", 7), Some(FishEvent::Bite { legendary: true }));
        assert_eq!(parse_packet("guri 6 1 7 0", 7), Some(FishEvent::CycleEnded));
        assert_eq!(parse_packet("guri 6 1 99 30", 7), None);
    }

    #[test]
    fn parses_fish_data_and_out_of_bait() {
        assert_eq!(parse_packet("say 1 7 10 fish data 12", 7), Some(FishEvent::FishData));
        assert_eq!(parse_packet("sayi 1 7 12 2497 0 0 0", 7), Some(FishEvent::OutOfBait));
        assert_eq!(parse_packet("sayi 1 8 12 2497 0 0 0", 7), None);
    }

    #[test]
    fn parses_cooldown_and_safety_packets() {
        assert_eq!(parse_packet("sr 3", 7), Some(FishEvent::SkillReady(3)));
        assert_eq!(parse_packet("eff 1 7 8", 7), Some(FishEvent::CooldownsReset));
        assert_eq!(parse_packet("c_map 0 1 1", 7), Some(FishEvent::MapChanged));
        assert_eq!(parse_packet("c_map 0 1 0", 7), None);
        assert_eq!(parse_packet("tp 1 7 25 40 0", 7), Some(FishEvent::Teleported));
        assert_eq!(parse_packet("tp 1 99 25 40 0", 7), None);
    }
}
