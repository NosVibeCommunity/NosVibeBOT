#include "game/names.hpp"

#include <algorithm>
#include <array>
#include <charconv>
#include <vector>

namespace nosvibebot::game {
namespace {

/// The words of a packet, split at each space as the server joined them.
std::vector<std::string> split(std::string_view text, char separator) {
    std::vector<std::string> parts;
    std::size_t start = 0;
    while (true) {
        const std::size_t end = text.find(separator, start);
        parts.emplace_back(text.substr(start, end == std::string_view::npos ? std::string_view::npos : end - start));
        if (end == std::string_view::npos) return parts;
        start = end + 1;
    }
}

std::string join(const std::vector<std::string>& parts, char separator) {
    std::string text;
    for (std::size_t i = 0; i < parts.size(); ++i) {
        if (i > 0) text += separator;
        text += parts[i];
    }
    return text;
}

std::optional<std::uint32_t> id_of(std::string_view word) {
    std::uint32_t id = 0;
    const auto [end, error] = std::from_chars(word.data(), word.data() + word.size(), id);
    if (error != std::errc() || end != word.data() + word.size()) return std::nullopt;
    return id;
}

/// Whether a word is a character's name, and not what a packet has where it has none.
bool is_name(std::string_view word) {
    return !word.empty() && word != "-" && word != "0";
}

// The sounds made-up names are built from.
constexpr std::array<std::string_view, 22> kOnsets = {"b",  "d",  "f",  "g",  "h",  "k",  "l",  "m",  "n",  "p",  "r",
                                                      "s",  "t",  "v",  "z",  "br", "dr", "kr", "th", "sh", "ch", "gr"};
constexpr std::array<std::string_view, 9> kVowels = {"a", "e", "i", "o", "u", "ai", "ei", "ou", "ia"};
constexpr std::array<std::string_view, 8> kCodas = {"", "", "", "n", "r", "s", "l", "th"};

}  // namespace

void Names::configure(NameSettings settings) {
    settings_ = std::move(settings);
    // What was learned of the names before is for the names as they were.
    shown_.clear();
}

std::string Names::made_up(std::uint32_t seed, std::string_view real) {
    // FNV-1a over the seed and the name, then xorshift for each choice.
    std::uint32_t state = 2166136261u;
    const auto mix = [&](unsigned char byte) {
        state ^= byte;
        state *= 16777619u;
    };
    for (int shift = 0; shift < 32; shift += 8) mix(static_cast<unsigned char>(seed >> shift));
    for (const char c : real) mix(static_cast<unsigned char>(c));
    if (state == 0) state = 1;
    const auto next = [&](std::size_t count) {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        return static_cast<std::size_t>(state % count);
    };

    std::string name;
    const std::size_t syllables = 2 + next(2);
    for (std::size_t i = 0; i < syllables; ++i) {
        name += kOnsets[next(kOnsets.size())];
        name += kVowels[next(kVowels.size())];
        if (i + 1 == syllables) name += kCodas[next(kCodas.size())];
    }
    name[0] = static_cast<char>(name[0] - 'a' + 'A');
    return name;
}

void Names::remember(std::string_view real, const std::string& shown) {
    shown_[std::string(real)] = shown;
    real_[shown] = std::string(real);
}

std::string Names::shown(std::optional<std::uint32_t> id, std::string_view real) {
    if (!settings_.enabled || !is_name(real)) return std::string(real);
    if (id) real_by_id_[*id] = std::string(real);
    if (id) {
        if (const auto chosen = settings_.chosen.find(*id); chosen != settings_.chosen.end()) {
            remember(real, chosen->second);
            return chosen->second;
        }
    }
    // A packet without the id: the name the character was given by one with it.
    if (const auto known = shown_.find(std::string(real)); known != shown_.end()) return known->second;
    // Never the name chosen for another character: a whisper would not know whose it is.
    const auto chosen = [&](const std::string& name) {
        return std::any_of(settings_.chosen.begin(), settings_.chosen.end(),
                           [&](const auto& entry) { return entry.second == name; });
    };
    std::string name = made_up(settings_.seed, real);
    for (std::uint32_t salt = 1; chosen(name); ++salt) name = made_up(settings_.seed + salt, real);
    remember(real, name);
    return name;
}

std::string Names::real(std::uint32_t id, std::string_view name) const {
    const auto known = real_by_id_.find(id);
    return known != real_by_id_.end() ? known->second : real(name);
}

std::string Names::real(std::string_view name) const {
    const auto known = real_.find(std::string(name));
    return known != real_.end() ? known->second : std::string(name);
}

std::optional<std::string> Names::received(std::string_view packet) {
    if (!settings_.enabled) return std::nullopt;
    // Some packets come with the line break that ended them; it stays where it was.
    const std::size_t end = packet.find_last_not_of("\r\n");
    if (end == std::string_view::npos) return std::nullopt;
    // Most packets name nobody: they are left alone before they are taken apart.
    static constexpr std::string_view kNaming[] = {"in",    "c_info", "spk",   "tit",   "tc_info",
                                                   "clist", "pinit",  "finit", "blinit"};
    const std::string_view first = packet.substr(0, std::min(packet.find(' '), end + 1));
    if (std::find(std::begin(kNaming), std::end(kNaming), first) == std::end(kNaming)) return std::nullopt;
    const std::string_view line_break = packet.substr(end + 1);
    auto words = split(packet.substr(0, end + 1), ' ');
    const std::string& header = words[0];
    bool changed = false;

    const auto rename = [&](std::string& name, std::optional<std::uint32_t> id) {
        std::string shown = this->shown(id, name);
        if (shown == name) return;
        name = std::move(shown);
        changed = true;
    };
    // A list of `a|b|c` entries, from the word at `from`; `entry` renames in one of them.
    const auto each_entry = [&](std::size_t from, auto entry) {
        for (std::size_t i = from; i < words.size(); ++i) {
            auto fields = split(words[i], '|');
            const bool before = changed;
            changed = false;
            entry(fields);
            if (changed) words[i] = join(fields, '|');
            changed = changed || before;
        }
    };

    // Where each packet has names, as the server emulator Morkhan builds them.
    if (header == "in" && words.size() > 4 && words[1] == "1") {
        rename(words[2], id_of(words[4]));  // in 1 <name> - <id> ...
    } else if (header == "c_info" && words.size() > 6) {
        rename(words[1], id_of(words[6]));  // c_info <name> - <group> <family id> <family> <id> ...
    } else if (header == "spk" && words.size() > 4) {
        rename(words[4], id_of(words[2]));  // spk <type> <id> <kind> <name> <message>
    } else if ((header == "tit" || header == "tc_info" || header == "clist") && words.size() > 2) {
        rename(words[2], std::nullopt);  // tit <title> <name>, tc_info <level> <name>, clist <x> <slot> <name>
    } else if (header == "pinit") {
        // pinit <count> <type|id|slot|level|name|...>...: characters are of type 1.
        each_entry(2, [&](std::vector<std::string>& fields) {
            if (fields.size() > 4 && fields[0] == "1") rename(fields[4], id_of(fields[1]));
        });
    } else if (header == "finit") {
        each_entry(1, [&](std::vector<std::string>& fields) {  // finit <id|relation|online|name>...
            if (fields.size() > 3) rename(fields[3], id_of(fields[0]));
        });
    } else if (header == "blinit") {
        each_entry(1, [&](std::vector<std::string>& fields) {  // blinit <id|name>...
            if (fields.size() > 1) rename(fields[1], id_of(fields[0]));
        });
    }
    if (!changed) return std::nullopt;
    return join(words, ' ') + std::string(line_break);
}

std::optional<std::string> Names::sent(std::string_view packet) const {
    // A whisper: `/<name> <message>`.
    if (!settings_.enabled || packet.size() < 2 || packet[0] != '/') return std::nullopt;
    const std::size_t end = packet.find(' ');
    const std::string_view name = packet.substr(1, end == std::string_view::npos ? std::string_view::npos : end - 1);
    const auto known = real_.find(std::string(name));
    if (known == real_.end() || known->second == name) return std::nullopt;
    return "/" + known->second + std::string(end == std::string_view::npos ? std::string_view() : packet.substr(end));
}

}  // namespace nosvibebot::game
