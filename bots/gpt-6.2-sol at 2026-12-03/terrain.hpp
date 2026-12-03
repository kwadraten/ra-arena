#pragma once

#include "arena.hpp"

#include <cstdint>
#include <limits>

namespace steppe {

inline Cell foundation(string_view type) {
    if (yard(type)) return {4, 3};
    if (type.ends_with("WEAP")) return {5, 3};
    if (type.ends_with("REFN")) return {3, 4};
    if (oneOf(type, {"NATECH", "NADEPT", "NAMISL", "NAIRON", "NANRCT", "NAINDP"})) return {3, 3};
    if (oneOf(type, {"NAPOWR", "NARADR", "NAHAND", "NABNKR", "GTGCAN", "CAOILD"}) || type.starts_with("CA")) return {2, 2};
    return {1, 1};
}

class Terrain {
public:
    static constexpr int width = 512;
    static constexpr int area = width * width;

    Terrain() : cells(area) {}

    void update(const Step& s) {
        tick = s.tick;
        for (const Value& row : s.view["exploredTerrain"].array()) {
            Cell p = position(row);
            for (char code : row["cells"].string()) {
                const auto decoded = ra_arena::decode_explored_cell(code);
                if (decoded.kind >= 0 && p.valid()) {
                    Tile& tile = at(p);
                    seen(p, tile, decoded.kind);
                    if (decoded.visible) tile.visible = tick;
                }
                ++p.x;
            }
        }
        for (std::uint32_t i : s.grid.samples()) {
            const Cell p{static_cast<int>(i % width), static_cast<int>(i / width)};
            Tile& tile = cells[i];
            seen(p, tile, s.grid.kind_at(p.x, p.y));
            tile.visible = tile.sample = tick;
            tile.gems = s.grid.gems_at(p.x, p.y) == 1;
            const auto overlay = s.grid.overlay_at(p.x, p.y);
            tile.obstacle = !s.grid.object_at(p.x, p.y).empty() ||
                oneOf(overlay, {"ROCK1", "ROCK2", "ROCK3", "ROCK4", "ROCK5", "GAWALL", "NAWALL", "GAFWLL"});
        }
        for (const Entity& b : s.buildings) block(b);
        for (const Entity& e : s.foes) if (e.building()) block(e);
        for (const Entity& b : s.neutral) block(b);
    }

    bool known(Cell p) const { return p.valid() && at(p).kind >= 0; }
    int kind(Cell p) const { return p.valid() ? at(p).kind : -1; }
    bool visible(Cell p) const { return p.valid() && at(p).visible == tick; }
    bool sampled(Cell p) const { return p.valid() && at(p).sample == tick; }
    bool ore(Cell p) const { return known(p) && at(p).kind == 5; }
    bool gems(Cell p) const { return ore(p) && at(p).gems; }
    bool occupied(Cell p) const { return p.valid() && at(p).occupied == tick; }
    bool passable(Cell p) const {
        if (!known(p)) return false;
        const Tile& t = at(p);
        return t.kind != 2 && t.kind != 3 && t.kind != 4 && t.kind != 11 &&
            !t.obstacle && t.occupied != tick;
    }

    Cell nearest(Cell desired, int radius, bool needSample = false) const {
        Cell best;
        float cost = std::numeric_limits<float>::max();
        for (int dy = -radius; dy <= radius; ++dy) {
            for (int dx = -radius; dx <= radius; ++dx) {
                const Cell p{desired.x + dx, desired.y + dy};
                if (!passable(p) || (needSample && !sampled(p))) continue;
                const float score = distance(desired, p);
                if (score < cost) { best = p; cost = score; }
            }
        }
        return best;
    }

    const std::vector<Cell>& revealed() const { return explored; }

private:
    struct Tile {
        int visible = -1, sample = -1, occupied = -1;
        std::int8_t kind = -1;
        bool obstacle = false, gems = false;
    };

    int tick = 0;
    std::vector<Tile> cells;
    std::vector<Cell> explored;

    Tile& at(Cell p) { return cells[static_cast<std::size_t>(p.y * width + p.x)]; }
    const Tile& at(Cell p) const { return cells[static_cast<std::size_t>(p.y * width + p.x)]; }
    void seen(Cell p, Tile& t, int kind) {
        if (t.kind < 0) explored.push_back(p);
        t.kind = static_cast<std::int8_t>(kind);
    }
    void block(const Entity& b) {
        const Cell size = foundation(b.type);
        for (int dy = 0; dy < size.y; ++dy) {
            for (int dx = 0; dx < size.x; ++dx) {
                const Cell p{b.pos.x + dx, b.pos.y + dy};
                if (p.valid()) at(p).occupied = tick;
            }
        }
    }
};

} // namespace steppe
