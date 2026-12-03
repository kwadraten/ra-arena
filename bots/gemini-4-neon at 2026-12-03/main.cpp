#include "ra_arena_bot.hpp"

#include "combat.hpp"
#include "common.hpp"
#include "economy.hpp"
#include "world.hpp"

#include <string>
#include <vector>

int main() {
    overmind::WorldState world;
    overmind::EconomyAI economy;
    overmind::CombatAI combat;

    ra_arena::Options opts;
    opts.name = "overmind";
    opts.version = "1.0.0";
    opts.binary_map_knowledge = true;

    return ra_arena::run(
        [&](const ra_arena::Value& view, const ra_arena::TerrainGrid& grid) {
            world.update(view, grid);
            overmind::OrderBook book(world.max_orders, world.tick);
            economy.step(world, book);
            combat.step(world, book);
            return book.take();
        },
        opts);
}
