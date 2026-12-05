#include <atomic>

#include "game/layout/layout.hpp"

namespace nosvibebot::game::layout {
namespace {

const Values kNothingLoaded{};
std::atomic<const Values*> installed{&kNothingLoaded};
thread_local const Values* scoped = nullptr;

}  // namespace

const Values& current() {
    if (scoped != nullptr) return *scoped;
    return *installed.load(std::memory_order_acquire);
}

void install(const Values* values) {
    installed.store(values != nullptr ? values : &kNothingLoaded, std::memory_order_release);
}

ValuesScope::ValuesScope(const Values& values) : previous_(scoped) {
    scoped = &values;
}

ValuesScope::~ValuesScope() {
    scoped = previous_;
}

}  // namespace nosvibebot::game::layout
