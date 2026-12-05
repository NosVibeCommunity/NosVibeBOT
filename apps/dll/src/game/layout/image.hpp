#pragma once

#include <cstdint>
#include <filesystem>
#include <optional>
#include <vector>

namespace nosvibebot::game::layout {

using Address = std::uintptr_t;

/// A read-only snapshot of a game executable, addressed the way the running game is.
///
/// It can be taken from the process the DLL is loaded into, or from an executable on
/// disk — which is what lets the layout be validated without starting the game.
class Image final {
public:
    struct Section {
        Address address;
        bool executable;
        std::vector<std::uint8_t> bytes;
    };

    /// The main module of the current process.
    static Image of_current_process();

    /// A 32-bit executable on disk. Throws std::runtime_error if it cannot be read as one.
    static Image from_file(const std::filesystem::path& path);

    const std::vector<Section>& sections() const { return sections_; }

    /// True if `address` lies inside one of the sections.
    bool contains(Address address) const;

    /// Reads from the snapshot; empty if the bytes are not part of it.
    std::optional<std::uint32_t> read_u32(Address address) const;

private:
    std::vector<Section> sections_;
};

}  // namespace nosvibebot::game::layout
