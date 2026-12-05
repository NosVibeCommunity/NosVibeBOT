#pragma once

// Making the character do things: walking, casting skills, using items, and ordering its
// pets and partner around.
//
// Every action runs the routine the game itself runs when the player clicks or presses a
// key, on the game's thread, so the game stays in charge: it finds the way, walks the
// character into range, shows what happens and sends the packets. Nothing here writes to
// the game's memory or builds a packet.

#include <cstdint>
#include <optional>

#include "game/client.hpp"
#include "game/entities.hpp"

namespace nosvibebot::game {

/// Names an entity on the map.
struct EntityRef {
    EntityType type;
    std::uint32_t id;
};

/// All of these throw Error(kUnavailable) when the action cannot be taken right now: no
/// character is in the game, the game is busy, or what the action is about is gone.
class Actions final {
public:
    explicit Actions(GameClient& game) : game_(game) {}

    /// Walks the character to a cell, as a click on the ground does. False if the game
    /// found no way there.
    bool walk(Position cell);

    /// Ends the walk where the character is and drops the attack it was about to make.
    void stop();

    /// Casts a skill, as its key does. With a `target`, casts it on that entity whatever
    /// the game's own target is; `select` first makes it the game's target, as a click on
    /// it does, which shows its frame and makes the server report its HP. The game walks
    /// the character into range first if it has to.
    void use_skill(std::uint16_t cast_id, std::optional<EntityRef> target, bool select);

    /// Uses one item `vnum` from the main or etc bag, as its key does. The game uses it on its
    /// target, or on the character without one; a `target` first becomes the game's target,
    /// as a click on it does.
    void use_item(std::uint32_t vnum, std::optional<EntityRef> target = std::nullopt);

    /// Picks up the item lying on the map with this id, as a click on it does: the game walks
    /// within reach and asks the server for it. Fails with `unavailable` if the game declines
    /// (the character sits, or there is no way there).
    void pick_up(std::uint32_t item_id);

    /// Walks up to the NPC with this id and asks the server for what it offers, as a click on
    /// it does: a dialog for most, the gathering for a collectable such as a plant.
    void collect(std::uint32_t npc_id);

    /// Makes an entity the game's target, as a click on it does.
    void target(EntityRef entity);

    /// Sits the character down or makes it stand up, as the rest key does; with `rest`, only
    /// if it does not already. The pets and the partner follow suit.
    void rest(std::optional<bool> rest);

    /// Sends every pet and partner to a cell. Returns how many of them found a way.
    std::uint32_t walk_companions(Position cell);

    /// Orders every pet and partner to attack an entity. Returns how many were ordered.
    std::uint32_t attack_with_companions(EntityRef target);

private:
    GameClient& game_;
};

}  // namespace nosvibebot::game
