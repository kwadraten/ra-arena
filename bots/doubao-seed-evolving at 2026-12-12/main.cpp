// volk — a Soviet Russia (side 8) RA Arena C++20 bot.
//
// Pipeline per 16-frame decision:
//   1. parse the BotView into the persistent Brain (util.cpp)
//   2. macro: MCV deploy -> placement -> build order -> unit production
//   3. harvester handling
//   4. combat: intel, scouting, target selection, attack waves, base defense
// All orders go through one OrderBook that enforces per-step protocol limits.

#include "combat.h"
#include "macro.h"
#include "util.h"

namespace {

// Validate a parameterized r: request against this step's observation.
// Engine-enumerated action ids are trusted; r: strings are our own.
bool safe_request(const volk::Brain& b, const std::string& r) {
    if (r.size() < 4 || r[0] != 'r' || r[1] != ':') return true;
    // r:<tick>:<kind>:<actor>[:<x>:<y>|:<target>]
    std::vector<std::string> parts;
    for (std::size_t i = 0, j = 0;; ++j) {
        if (j == r.size() || r[j] == ':') {
            parts.emplace_back(r.substr(i, j - i));
            i = j + 1;
            if (j == r.size()) break;
        }
    }
    if (parts.size() < 4) return false;
    if (std::stoll(parts[1]) != b.tick) return false;
    const std::string& kind = parts[2];
    const std::string& actor = parts[3];

    static const std::unordered_set<std::string> cell_kinds = {
        "move", "march", "attack_move", "attack_march", "guard_cell"};
    if (cell_kinds.count(kind)) {
        if (parts.size() != 6) return false;
        const volk::Obj* u = b.unit_by_id(actor);
        if (!u) return false;
        if (!u->has_cap(kind)) return false;
        const int x = std::stoi(parts[4]);
        const int y = std::stoi(parts[5]);
        if (x < 0 || y < 0 || x >= 512 || y >= 512) return false;
        // march may enter fog on an explored cell; plain moves need visibility.
        if (kind == "move" || kind == "guard_cell") {
            bool visible = false;
            for (const auto& a : b.actions)
                if (a.unit == actor && a.x == x && a.y == y) { visible = true; break; }
            if (!visible) return false;
        } else if (!b.is_explored(x, y)) {
            return false;
        }
        return true;
    }
    if (kind == "stop" || kind == "guard" || kind == "scatter") {
        const volk::Obj* u = b.unit_by_id(actor);
        return u && u->has_cap(kind);
    }
    return false;  // unknown request kind: never gamble
}

std::vector<std::string> decide(const ra_arena::Value& view) {
    static volk::Brain brain;
    volk::parse_view(brain, view);

    volk::OrderBook book(brain.max_orders);

    volk::run_macro(brain, book);
    volk::run_harvesters(brain, book);
    volk::run_combat(brain, book);

    std::vector<std::string> out;
    out.reserve(book.orders().size());
    for (const std::string& o : book.orders()) {
        if (o[0] == 'r' && !safe_request(brain, o)) continue;
        out.push_back(o);
        if (static_cast<int>(out.size()) >= brain.max_orders) break;
    }
    return out;
}

}  // namespace

int main() {
    return ra_arena::run(decide, ra_arena::Options{"volk", "1.0.0"});
}
