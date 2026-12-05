#pragma once

// Searches an executable image for code and classes, so nothing has to be hard-coded as
// an address that the next game update would move.

#include <cstddef>
#include <string_view>
#include <vector>

#include "game/layout/image.hpp"

namespace nosvibebot::game::layout {

/// True if `pattern` is hex bytes separated by spaces, with `??` for bytes that may vary,
/// e.g. "A1 ?? ?? ?? ?? 8B 00", and has at least one byte that does not vary.
bool is_valid_pattern(std::string_view pattern);

/// Number of bytes of a valid pattern.
std::size_t pattern_length(std::string_view pattern);

/// Every place `pattern` occurs in the image's executable sections. A malformed pattern
/// matches nothing.
std::vector<Address> find_code(const Image& image, std::string_view pattern);

/// The VMT of every Delphi class called `name` in the image.
std::vector<Address> find_classes(const Image& image, std::string_view name);

/// Size of an instance of the class with this VMT; 0 if it cannot be read.
std::uint32_t instance_size(const Image& image, Address vmt);

}  // namespace nosvibebot::game::layout
