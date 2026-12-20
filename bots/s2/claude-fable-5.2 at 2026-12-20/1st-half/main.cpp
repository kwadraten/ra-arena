// fable8: RA Arena season 2 bot (Russia). Dispatches to one strategy module per game mode.
#include "core.hpp"
#include "mode_generic.hpp"
#include "mode_battle.hpp"
#include "mode_meat.hpp"
#include "mode_naval.hpp"
#include "mode_mw.hpp"

int main() {
    static ra_arena::MatchCache cache;
    static core::Game g;
    return ra_arena::run([&](const ra_arena::Value& view) -> std::vector<std::string> {
        core::Orders o;
        try {
            core::View v = core::parse_view(view);
            core::update(g, v, cache);
            o.cap = std::min(v.maxOrders, 120);
            o.tick = v.tick;
            if (g.mode == "battle") battle::run(g, v, o);
            else if (g.mode == "meatgrind") meat::run(g, v, o);
            else if (g.mode == "navalwar") naval::run(g, v, o);
            else if (g.mode == "megawealth") mw::run(g, v, o);
            else generic::run(g, v, o);
        } catch (...) {
        }
        // Reply size guard (limit 16 KiB).
        size_t bytes = 64;
        std::vector<std::string> out;
        for (std::string& s : o.out) {
            if (s.empty() || s == "wait" || s.size() > 96) continue;
            if (bytes + s.size() + 4 > 15000 || (int)out.size() >= o.cap) break;
            bytes += s.size() + 4;
            out.push_back(std::move(s));
        }
        return out;
    }, {.name = "fable8", .version = "1.0.0", .cache = &cache});
}
