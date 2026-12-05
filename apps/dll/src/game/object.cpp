#include "game/object.hpp"

#include <algorithm>

#include "game/layout/layout.hpp"

namespace nosvibebot::game {
namespace {

using memory::Address;

Gauge percent_gauge(std::optional<std::uint8_t> percent) {
    Gauge gauge;
    gauge.percent = std::min<std::uint8_t>(percent.value_or(0), 100);
    return gauge;
}

}  // namespace

std::optional<std::uint32_t> read_id(Address object) {
    return memory::read(object, layout::map_object::kId);
}

Position read_position(Address object) {
    return {clamp_to<std::uint16_t>(memory::read(object, layout::map_object::kX)),
            clamp_to<std::uint16_t>(memory::read(object, layout::map_object::kY))};
}

Body read_body(Address object) {
    namespace fields = layout::moving_object;
    Body body;
    body.position = read_position(object);
    body.direction = memory::read(object, fields::kDirection).value_or(0);
    body.speed = memory::read(object, fields::kSpeed).value_or(0);
    body.hp = percent_gauge(memory::read(object, fields::kHpPercent));
    body.mp = percent_gauge(memory::read(object, fields::kMpPercent));
    body.level = memory::read(object, fields::kLevel).value_or(0);
    body.hero_level = memory::read(object, fields::kHeroLevel).value_or(0);
    return body;
}

}  // namespace nosvibebot::game
