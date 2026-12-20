#include "bot.hpp"

int main() {
    ra_arena::MatchCache cache;
    kb::BotState state;
    auto callback = [&](const ra_arena::Value& view,
                        const ra_arena::TerrainGrid& grid) -> std::vector<std::string> {
        kb::update_intel(state, view, grid, cache);
        kb::OrderBook book;
        book.cap = std::clamp<int>(
            static_cast<int>(view["maxOrdersPerStep"].integer(128)), 1, 128);
        kb::run_macro(state, book, view, cache);
        kb::run_combat(state, book, view);
        return book.orders;
    };
    ra_arena::Options opts;
    opts.name = "koreabot";
    opts.version = "1.0.0";
    opts.cache = &cache;
    opts.match_info = true;
    opts.binary_visuals = true;
    return ra_arena::run(callback, opts);
}
