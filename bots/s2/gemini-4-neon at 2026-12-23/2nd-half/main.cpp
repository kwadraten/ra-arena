#include "bot_state.hpp"

#include <exception>

int main() {
    using namespace valkyrie;

    ra_arena::MatchCache cache;
    BotState state;

    ra_arena::Options opts;
    opts.name = "valkyrie";
    opts.version = "2.1.0";
    opts.cache = &cache;
    opts.match_info = true;
    // Keep JSON mode (do NOT enable binary_view) so we receive full tactical fields:
    // weaponReady, targetInRange, canFireAtTarget, deployed, online, terrain.passable, terrain.ore, orderResults.
    // JSON parse time in C++20 is ~1-3ms per step vs 600ms CPU budget.

    return ra_arena::run(
        [&](const Value& view, const TerrainGrid& grid) -> std::vector<std::string> {
            try {
                update_intel(state, view, grid, cache);

                OrderBook book;
                book.cap = std::clamp(state.max_orders, 1, 128);

                // 1. Economy, MCV deploy, building placement, repair, production queues
                run_economy_and_production(state, book);

                // 2. Superweapons (Weather Storm, Force Shield, etc.)
                run_superweapons(state, book);

                // 3. Air force (Korea Black Eagles, Rocketeers), Naval fleet, Hover tanks, Transports
                run_air_and_naval(state, book);

                // 4. Engineers (oil capture), Scouts, Garrisoning, Harvesters, Ground combat waves & micro
                run_ground_combat_and_support(state, book);

                return book.orders;
            } catch (...) {
                // Never crash or throw out of decide(); wait safely if anything unexpected happens.
                return {};
            }
        },
        opts);
}
