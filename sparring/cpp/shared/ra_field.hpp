#ifndef RA_SPARRING_FIELD_HPP
#define RA_SPARRING_FIELD_HPP

#include "ra_knowledge.hpp"
#include "ra_shared.hpp"

#include <array>
#include <cmath>
#include <limits>
#include <optional>
#include <queue>
#include <unordered_map>

namespace ra_sparring {

inline constexpr int field_side = 512;
inline constexpr int field_area = field_side * field_side;
inline constexpr std::array<Point, 4> field_steps{{{1, 0}, {0, 1}, {-1, 0}, {0, -1}}};
inline bool field_valid(Point p) { return p.x >= 0 && p.y >= 0 && p.x < field_side && p.y < field_side; }
inline int field_key(Point p) { return p.y * field_side + p.x; }
inline Point field_point(int k) { return {k % field_side, k / field_side}; }
inline Point shifted(Point p, Point d) { return {p.x + d.x, p.y + d.y}; }
inline int field_sector(Point p) { return (p.y / 8) * 64 + p.x / 8; }
inline bool bridge_cell(const Value& tile) { return text(tile, "overlay").starts_with("BRIDG"); }
inline bool land_kind(int kind, bool bridge, SV object) {
    return (kind != 2 || bridge) && kind != 3 && kind != 4 && kind != 8 && kind != 10 && object.empty();
}
inline bool land_cell(const Value& tile) {
    return land_kind(num(tile, "kind"), bridge_cell(tile), text(tile, "object"));
}

struct Foundation {
    Point at;
    int w, h;
    bool contains(Point p) const {
        return p.x >= at.x && p.x < at.x + w && p.y >= at.y && p.y < at.y + h;
    }
};

// Retail foundations used by the three factions. An unknown scenario structure
// still reserves its reported anchor.
inline Foundation foundation(Point at, SV type) {
    if (one_of(type, {"GACNST", "NACNST", "YACNST", "NANRCT", "GAYARD", "NAYARD", "YAYARD"})) return {at, 4, 4};
    if (one_of(type, {"GAWEAP", "NAWEAP", "YAWEAP"})) return {at, 5, 3};
    if (one_of(type, {"GAREFN", "NAREFN", "NADEPT"})) return {at, 4, 3};
    if (one_of(type, {"NATECH", "GADEPT", "YADEPT", "YAGRND", "CAAIRP", "GAOREP", "NAINDP"})) return {at, 3, 3};
    if (one_of(type, {"NAPOWR", "GAPILE", "GAAIRC", "AMRADR", "GATECH", "YATECH"})) return {at, 3, 2};
    if (type == "YABRCK") return {at, 2, 3};
    if (one_of(type, {"GAPOWR", "YAPOWR", "YAREFN", "NAHAND", "NARADR", "NAPSIS", "CATIME",
                      "GTGCAN", "NABNKR", "NATBNK", "CAOILD", "GAGAP", "GAROBO"})) return {at, 2, 2};
    return {at, 1, 1};
}

inline bool vehicle_factory(SV type) { return one_of(type, {"GAWEAP", "NAWEAP", "YAWEAP"}); }
inline bool ground_producer(SV type) {
    return vehicle_factory(type) || one_of(type, {"GAPILE", "NAHAND", "YABRCK"});
}
inline bool ground_exit(SV type) {
    return ground_producer(type) || one_of(type, {"GAREFN", "NAREFN", "YAREFN"});
}

struct TargetLock {
    std::string id, type, owner;
    Point at{};

    bool matches(const Value& row) const {
        if (id.empty()) return false;
        if (id == text(row, "id")) return true;
        return type == text(row, "type") && owner == text(row, "owner") &&
            dist2(at, point(row)) <= (text(row, "category") == "building" ? 0 : 9);
    }
    void remember(const Value& row) {
        id = text(row, "id");
        type = text(row, "type");
        owner = text(row, "owner");
        at = point(row);
    }
};

enum class Travel { Land, Air, Water, Amphibious };

class Field {
    enum Tile : unsigned char { Unknown, Open, Bridge, Sea, Blocked, Ore };
    struct Sector {
        int attempted = -10000;
    };
    struct SurveyLeg {
        Point goal;
        int bestGap;
        int progressTick;
        int usedTick;
    };
    struct Sample { Point point{}; int score = -1; };
    // Persistent map memory: a cell keeps its last witnessed topology, resource
    // flavor and sighting tick until it is witnessed again. Fog and the
    // per-step sample cap never erase anything.
    std::vector<Tile> tiles_ = std::vector<Tile>(field_area);
    std::vector<unsigned char> resource_ = std::vector<unsigned char>(field_area);
    std::vector<int> visible_ = std::vector<int>(field_area, -1);
    std::vector<unsigned char> blocked_ = std::vector<unsigned char>(field_area);
    std::vector<int> occupied_ = std::vector<int>(field_area, -1);
    std::array<Sector, 4096> sectors_{};
    std::vector<Sample> samples_ = std::vector<Sample>(4 * 4096);
    std::vector<Sample> landFrontiers_ = std::vector<Sample>(4096);
    std::array<bool, 4096> dirty_{};
    int cursor_ = 0;
    std::vector<Foundation> exits_;
    std::vector<Foundation> factories_;
    std::unordered_map<std::string, SurveyLeg> surveys_;
    std::unordered_set<std::string> rallied_;
    mutable std::vector<int> marks_ = std::vector<int>(field_area);
    mutable std::vector<int> cost_ = std::vector<int>(field_area);
    mutable std::vector<int> parent_ = std::vector<int>(field_area);
    mutable int generation_ = 0;
    mutable int searchBudget_ = 0;
    int tick_ = -1;
    Point mapCenter_{};
    // Remembered static threats: armed defenses and garrisoned buildings, kept
    // until the cell is witnessed without them.
    struct Hotspot { Point at; double range; int ground; int air; int seen; };
    std::unordered_map<int, Hotspot> hot_;
    std::unordered_map<int, int> holes_;  // low-confidence unsampled cells inside the sampled area
    int sampleCount_ = 0;
    bool exploreMap_ = false;
    mutable std::vector<Point> necks_;
    mutable Point neckHome_{-1, -1};
    mutable int neckTick_ = -1000;
    mutable std::vector<Point> ore_;
    mutable Point oreHome_{-1, -1};
    mutable int oreRadius_ = 0;
    mutable int oreTick_ = -1000;
    std::vector<unsigned char> tree_ = std::vector<unsigned char>(field_area);

    void note_hot(const Value& row, Point p) {
        const auto& bf = building_facts(text(row, "type"));
        const int occupants = num(row, "occupants");
        const int ground = (bf.kind == "defense" ? 30 * std::max(bf.vs[0], bf.vs[1]) : 0) + 25 * occupants;
        const int air = 55 * bf.vs[3];
        if (ground <= 0 && air <= 0) return;
        const double range = std::max(bf.range > 0 ? bf.range : 5., occupants ? 6. : 0.);
        hot_[field_key(p)] = {p, range, ground, air, tick_};
    }

    // Unsampled cells beside our own units whose neighbours were sampled this
    // step. Only meaningful while the step was not truncated at 4096 samples.
    void find_holes(const Value& view) {
        if (sampleCount_ >= 4096) { holes_.clear(); return; }
        std::erase_if(holes_, [&](const auto& row) { return visible_[row.first] == tick_; });
        int seen = 0;
        for (const auto& u : view["units"].array()) {
            if (++seen > 40 || holes_.size() >= 24) break;
            if (text(u, "category") == "aircraft") continue;
            const Point c = point(u);
            for (int y = -5; y <= 5; ++y) for (int x = -5; x <= 5; ++x) {
                const Point p{c.x + x, c.y + y};
                if (!field_valid(p) || visible_[field_key(p)] == tick_) continue;
                const int around = static_cast<int>(std::count_if(field_steps.begin(), field_steps.end(), [&](Point d) {
                    const Point q = shifted(p, d);
                    return field_valid(q) && visible_[field_key(q)] == tick_;
                }));
                if (around >= 3) holes_.try_emplace(field_key(p), tick_);
            }
        }
    }

    bool open_terrain(Point p) const {
        if (!field_valid(p)) return false;
        const auto t = tiles_[field_key(p)];
        return t == Open || t == Bridge || t == Ore;
    }

    // Cross-section of the terrain corridor through p as {short side, long
    // side}. Any fog cell on the ends makes it {0, 0}: absence is not a wall.
    std::pair<int, int> section(Point p) const {
        if (!open_terrain(p)) return {0, 0};
        std::array<int, 2> len{1, 1};
        for (int axis = 0; axis < 2; ++axis) for (int s = -1; s <= 1; s += 2) {
            for (int i = 1; i <= 8; ++i) {
                const Point q{p.x + (axis ? 0 : s * i), p.y + (axis ? s * i : 0)};
                if (!field_valid(q)) break;
                if (tiles_[field_key(q)] == Unknown) return {0, 0};
                if (!open_terrain(q)) break;
                ++len[axis];
            }
        }
        return {std::min(len[0], len[1]), std::max(len[0], len[1])};
    }

    // A witnessed cell replaces its remembered topology, resource and
    // building footprint, so a re-observation clears stale dynamic values.
    void learn(Point p, int kind, bool bridge, SV object, int gems) {
        if (!field_valid(p) || kind < 0) return;
        const int k = field_key(p);
        tiles_[k] = bridge ? Bridge : kind == 2 ? Sea : !land_kind(kind, bridge, object) ? Blocked :
            kind == 5 ? Ore : Open;
        resource_[k] = kind == 5 ? (gems > 0 ? 2 : 1) : 0;
        tree_[k] = !object.empty();
        blocked_[k] = 0;
        visible_[k] = tick_;
        dirty_[field_sector(p)] = true;
    }

    // Keep a representative per sector and domain. New fog edges take
    // precedence over stale interior cells in the same sector.
    void refresh_sector(int s) {
        std::array<Sample, 4> best;
        Sample landFrontier;
        const int x0 = (s % 64) * 8, y0 = (s / 64) * 8;
        for (int y = y0; y < y0 + 8; ++y) for (int x = x0; x < x0 + 8; ++x) {
            const Point p{x, y};
            const int k = field_key(p);
            if (tiles_[k] == Unknown) continue;
            const int age = std::min(132, tick_ - visible_[k]);
            const auto fog = std::count_if(field_steps.begin(), field_steps.end(), [&](Point d) {
                const Point q = shifted(p, d);
                return field_valid(q) && tiles_[field_key(q)] == Unknown;
            });
            const int edge = 14 - (std::abs(2 * (x % 8) - 7) + std::abs(2 * (y % 8) - 7));
            const int score = age + (fog ? 144 : 0) + static_cast<int>(fog) * 15 + edge;
            const int frontierScore = static_cast<int>(fog) * 15 + edge;
            if (fog && visible(p) && !occupied(p) && pass(p, Travel::Land) && frontierScore > landFrontier.score)
                landFrontier = {p, frontierScore};
            for (auto domain : {Travel::Land, Travel::Air, Travel::Water, Travel::Amphibious}) {
                const int i = static_cast<int>(domain);
                if (score > best[i].score && pass(p, domain) && (domain == Travel::Air || !occupied(p)))
                    best[i] = {p, score};
            }
        }
        for (int i = 0; i < 4; ++i) samples_[i * 4096 + s] = best[i];
        landFrontiers_[s] = landFrontier;
    }

public:
    // `grid` is the SDK sample set of this step; without it the JSON array is
    // used. Both paths feed the same persistent memory.
    void observe(const Value& view, const ra_arena::TerrainGrid* grid = nullptr) {
        const int tick = num(view, "tick");
        if (tick < tick_) *this = Field{};
        tick_ = tick;
        exploreMap_ = view["exploredTerrain"].is_array();
        searchBudget_ = 18000;
        exits_.clear();
        factories_.clear();
        mapCenter_ = rally(view);
        std::erase_if(surveys_, [&](const auto& row) { return tick - row.second.usedTick > 60; });
        if (grid) {
            for (const std::uint32_t at : grid->samples()) {
                const Point p{static_cast<int>(at % field_side), static_cast<int>(at / field_side)};
                const int kind = grid->kind_at(p.x, p.y);
                if (kind >= 0)
                    learn(p, kind, grid->overlay_at(p.x, p.y).starts_with("BRIDG"), grid->object_at(p.x, p.y),
                          grid->gems_at(p.x, p.y));
            }
        } else {
            for (const auto& t : view["terrain"].array()) {
                const auto& gems = t["gems"];
                learn(point(t), num(t, "kind", -1), bridge_cell(t), text(t, "object"),
                      gems.is_boolean() ? gems.boolean() : -1);
            }
        }
        for (const auto& row : view["exploredTerrain"].array()) {
            Point p = point(row);
            for (char cell : text(row, "cells")) {
                const int kind = ra_arena::decode_explored_cell(cell).kind;
                if (kind >= 0 && field_valid(p) && tiles_[field_key(p)] == Unknown) {
                    tiles_[field_key(p)] = kind == 2 ? Sea : land_kind(kind, false, {}) ? Open : Blocked;
                    dirty_[field_sector(p)] = true;
                }
                ++p.x;
            }
        }
        for (SV field : {"buildings", "neutralBuildings", "enemies", "units", "allies"}) {
            for (const auto& row : view[field].array()) {
                const Point p = point(row);
                if (!field_valid(p)) continue;
                if (text(row, "category") != "building" && field != "buildings" && field != "neutralBuildings") {
                    if (one_of(field, {"units", "allies"}) && text(row, "category") != "aircraft") occupied_[field_key(p)] = tick;
                    continue;
                }
                const auto f = foundation(p, text(row, "type"));
                for (int y = p.y; y < p.y + f.h; ++y)
                    for (int x = p.x; x < p.x + f.w; ++x)
                        if (field_valid({x, y})) blocked_[field_key({x, y})] = 1;
                dirty_[field_sector(p)] = true;
                if (field == "enemies") note_hot(row, p);
                if (field == "buildings") {
                    if (ground_exit(text(row, "type"))) exits_.push_back(f);
                    if (ground_producer(text(row, "type"))) factories_.push_back(f);
                }
            }
        }
        for (auto it = hot_.begin(); it != hot_.end();) {
            const bool gone = it->second.seen != tick_ && (visible_[it->first] == tick_ || tick_ - it->second.seen > 4000);
            it = gone ? hot_.erase(it) : std::next(it);
        }
        sampleCount_ = grid ? static_cast<int>(grid->samples().size()) : static_cast<int>(view["terrain"].size());
        find_holes(view);
        // Sector representatives are refreshed incrementally: sectors touched
        // this step first (bounded), then a rotating slice so ages and fog
        // edges stay current without a full-map pass.
        int work = 0;
        for (int s = 0; s < 4096 && work < 192; ++s) {
            if (!dirty_[s]) continue;
            dirty_[s] = false;
            refresh_sector(s);
            ++work;
        }
        for (int n = 0; n < 48; ++n, cursor_ = (cursor_ + 1) % 4096) refresh_sector(cursor_);
    }

    bool visible(Point p) const { return field_valid(p) && visible_[field_key(p)] == tick_; }
    bool known(Point p) const { return field_valid(p) && tiles_[field_key(p)] != Unknown; }
    // 0 none, 1 ore, 2 gems: the last witnessed resource of the cell.
    int resource(Point p) const { return field_valid(p) ? resource_[field_key(p)] : 0; }
    // Tick of the last sighting, or -1 when the cell was never witnessed.
    int last_seen(Point p) const { return field_valid(p) ? visible_[field_key(p)] : -1; }
    // Short side of the corridor cross-section at p (0 when unknown or closed).
    int width_at(Point p) const { return section(p).first; }

    // Witnessed narrow corridors near home, nearest the narrowest first. Fog
    // on either end disqualifies a cell, so an unseen opening is never a wall.
    const std::vector<Point>& necks(Point home, int radius = 22) const {
        if (home == neckHome_ && tick_ - neckTick_ < 24) return necks_;
        neckHome_ = home;
        neckTick_ = tick_;
        necks_.clear();
        std::vector<std::pair<int, Point>> raw;
        for (int y = -radius; y <= radius; ++y) for (int x = -radius; x <= radius; ++x) {
            const Point p{home.x + x, home.y + y};
            const int d2 = x * x + y * y;
            if (d2 < 25 || d2 > radius * radius) continue;
            const auto [narrow, wide] = section(p);
            if (narrow >= 1 && narrow <= 3 && wide >= 6) raw.emplace_back(narrow * 1000 + d2, p);
        }
        std::sort(raw.begin(), raw.end(), [](const auto& a, const auto& b) { return a.first < b.first; });
        for (const auto& [_, p] : raw) {
            if (necks_.size() >= 6) break;
            if (std::none_of(necks_.begin(), necks_.end(), [&](Point q) { return dist2(p, q) <= 36; }))
                necks_.push_back(p);
        }
        return necks_;
    }

    // Last witnessed ore or gem cells around a center, refreshed every 8 ticks.
    const std::vector<Point>& ore_near(Point center, int radius) const {
        if (center == oreHome_ && radius == oreRadius_ && tick_ - oreTick_ < 8) return ore_;
        oreHome_ = center;
        oreRadius_ = radius;
        oreTick_ = tick_;
        ore_.clear();
        for (int y = -radius; y <= radius; ++y) for (int x = -radius; x <= radius; ++x) {
            const Point p{center.x + x, center.y + y};
            if (x * x + y * y <= radius * radius && resource(p)) ore_.push_back(p);
        }
        return ore_;
    }

    // Static threat remembered at p: ground and air weights of defenses and
    // garrisoned buildings whose reach covers the cell.
    int hazard(Point p, Travel domain) const {
        const bool air = domain == Travel::Air;
        int total = 0;
        for (const auto& [_, h] : hot_) {
            const double reach = h.range + 2.;
            if (static_cast<double>(dist2(p, h.at)) <= reach * reach) total += air ? h.air : h.ground;
        }
        return total;
    }
    int route_hazard(Point from, Point to, Travel domain) const {
        const int steps = std::max(1, std::max(std::abs(to.x - from.x), std::abs(to.y - from.y)) / 3);
        int total = 0;
        for (int i = 0; i <= steps; ++i)
            total += hazard({from.x + (to.x - from.x) * i / steps, from.y + (to.y - from.y) * i / steps}, domain);
        return total;
    }

    // Like destination(), but moves a hazardous endpoint to a witnessed cell
    // with less remembered threat. The goal itself stays the caller's choice.
    Point safe_destination(Point from, Point goal, Travel domain, int standoff = 0, int tolerance = 60) const {
        const Point first = destination(from, goal, domain, standoff);
        const int here = hazard(first, domain);
        if (here <= tolerance) return first;
        Point best = first;
        int low = here * 4;
        for (int y = -8; y <= 8; ++y) for (int x = -8; x <= 8; ++x) {
            const Point p{first.x + x, first.y + y};
            if (!visible(p) || !pass(p, domain) || (domain != Travel::Air && occupied(p))) continue;
            const int h = hazard(p, domain);
            if (h >= here) continue;
            const int score = h * 4 + dist2(p, goal) / 4 + dist2(from, p) / 16;
            if (score < low) { low = score; best = p; }
        }
        return best;
    }

    // A legal side step when the straight leg crosses remembered fire: a
    // witnessed waypoint near one of two flank offsets, else the goal approach.
    Point detour(Point from, Point goal, Travel domain, int standoff = 0) const {
        const Point direct = destination(from, goal, domain, standoff);
        const int base = route_hazard(from, goal, domain);
        if (base <= 60) return direct;
        const double dx = goal.x - from.x, dy = goal.y - from.y, len = std::max(1., std::hypot(dx, dy));
        Point best = direct;
        int low = base;
        for (int side : {-1, 1}) for (int off : {8, 14}) {
            const Point mid{static_cast<int>(std::lround((from.x + goal.x) / 2. - dy / len * off * side)),
                            static_cast<int>(std::lround((from.y + goal.y) / 2. + dx / len * off * side))};
            const Point via = destination(from, mid, domain);
            if (via == from) continue;
            const int cost = route_hazard(from, via, domain) + route_hazard(via, goal, domain) + 6 * off;
            if (cost < low) { low = cost; best = via; }
        }
        return best;
    }

    // Low-confidence scouting candidate: a witnessed cell beside an unsampled
    // hole near our own units. It asserts nothing about what the hole is.
    std::optional<Point> hole_probe(Point from) const {
        std::optional<Point> best;
        int low = std::numeric_limits<int>::max();
        for (const auto& [k, _] : holes_) {
            const Point hole = field_point(k);
            for (Point d : field_steps) {
                const Point p = shifted(hole, d);
                if (!visible(p) || !pass(p, Travel::Land) || occupied(p) || dist2(p, from) < 9) continue;
                const int cost = dist2(p, from);
                if (cost < low) { low = cost; best = p; }
            }
        }
        return best;
    }

    // Known blocking terrain between two cells (cliffs, rocks, trees; not water).
    bool screened(Point a, Point b) const {
        const int steps = std::max(std::abs(b.x - a.x), std::abs(b.y - a.y));
        int blocked = 0;
        for (int i = 2; i < steps - 1; ++i) {
            const Point p{a.x + (b.x - a.x) * i / steps, a.y + (b.y - a.y) * i / steps};
            blocked += field_valid(p) && tiles_[field_key(p)] == Blocked;
        }
        return blocked >= 2;
    }
    // Trees beside a cell (remembered), used to sit a unit against a tree line.
    int tree_edge(Point p) const {
        int total = 0;
        for (int y = -2; y <= 2; ++y) for (int x = -2; x <= 2; ++x) {
            const Point q{p.x + x, p.y + y};
            total += field_valid(q) && tree_[field_key(q)];
        }
        return total;
    }
    // True when a ground structure footprint would shrink an ore lane to
    // fewer than three open cells on a side facing remembered resource.
    bool lane_cut(Foundation f) const {
        bool ore = false;
        for (int y = f.at.y - 3; y < f.at.y + f.h + 3 && !ore; ++y)
            for (int x = f.at.x - 3; x < f.at.x + f.w + 3; ++x)
                if (resource({x, y})) { ore = true; break; }
        if (!ore) return false;
        const Point mid{f.at.x + f.w / 2, f.at.y + f.h / 2};
        for (int side = 0; side < 4; ++side) {
            const Point d = field_steps[side];
            Point edge{mid.x + (d.x > 0 ? f.w / 2 + 1 : d.x < 0 ? -(f.w - f.w / 2) : 0),
                       mid.y + (d.y > 0 ? f.h / 2 + 1 : d.y < 0 ? -(f.h - f.h / 2) : 0)};
            int gap = 0;
            while (gap < 4 && pass(edge, Travel::Land)) { ++gap; edge = shifted(edge, d); }
            const Point probe{mid.x + d.x * (f.w / 2 + 3), mid.y + d.y * (f.h / 2 + 3)};
            bool facing = false;
            for (int y = -2; y <= 2 && !facing; ++y) for (int x = -2; x <= 2; ++x)
                if (resource({probe.x + x, probe.y + y})) { facing = true; break; }
            if (facing && gap >= 1 && gap <= 2) return true;
        }
        return false;
    }

    bool inside_producer(Point p) const {
        return std::any_of(factories_.begin(), factories_.end(), [&](Foundation f) { return f.contains(p); });
    }
    bool occupied(Point p) const { return field_valid(p) && occupied_[field_key(p)] == tick_; }
    bool pass(Point p, Travel domain) const {
        if (!field_valid(p)) return false;
        const int k = field_key(p);
        const auto t = tiles_[k];
        if (domain == Travel::Air) return t != Unknown;
        if (blocked_[k]) return false;
        if (t == Sea) return domain == Travel::Water || domain == Travel::Amphibious;
        return domain != Travel::Water && (t == Open || t == Bridge || t == Ore);
    }

    int clearance(Point p) const {
        if (!pass(p, Travel::Land) || tiles_[field_key(p)] == Bridge) return 0;
        return static_cast<int>(std::count_if(field_steps.begin(), field_steps.end(), [&](Point d) {
            return pass(shifted(p, d), Travel::Land);
        }));
    }

    Point open_post(Point at, Point from) const {
        Point best = at;
        int low = std::numeric_limits<int>::max();
        for (int y = -5; y <= 5; ++y) for (int x = -5; x <= 5; ++x) {
            const Point p{at.x + x, at.y + y};
            if (!visible(p) || clearance(p) < 4 || (p != from && occupied(p))) continue;
            const int score = 5 * (x*x + y*y) + dist2(p, from) / 8 - 7 * clearance(p);
            if (score < low) { low = score; best = p; }
        }
        return best;
    }

    // Spread both ranks on usable terrain. Where the line is narrow, units
    // keep moving toward the common objective instead of holding a slot there.
    Point formation_post(Point center, Point toward, Point from, int ordinal, int rear,
                         std::vector<Point>& claimed) const {
        const double dx = toward.x - center.x, dy = toward.y - center.y;
        const double length = std::hypot(dx, dy);
        const double ux = length > 0 ? dx / length : 1., uy = length > 0 ? dy / length : 0.;
        const int lateral = 2 * (ordinal % 5 - 2);
        const int depth = rear + 3 * (ordinal / 5);
        const Point nominal{center.x + static_cast<int>(std::lround(-uy * lateral - ux * depth)),
                            center.y + static_cast<int>(std::lround(ux * lateral - uy * depth))};
        Point best = center;
        int score = std::numeric_limits<int>::max();
        for (int y = -2; y <= 2; ++y) for (int x = -2; x <= 2; ++x) {
            const Point p{nominal.x + x, nominal.y + y};
            if (!visible(p) || clearance(p) != 4 || (p != from && occupied(p)) ||
                std::any_of(claimed.begin(), claimed.end(), [&](Point q) { return dist2(p, q) < 4; })) continue;
            const int rank = 12 * (x*x + y*y) + dist2(p, from) / 12;
            if (rank < score) { score = rank; best = p; }
        }
        if (score != std::numeric_limits<int>::max()) claimed.push_back(best);
        return best;
    }

    // A fog frontier is approached from a witnessed cell. Outside-map cells
    // and cells of the wrong movement domain never become destinations.
    std::optional<Point> sweep(Point from, Travel domain, SV actor, bool recon = false) {
        const std::string key(actor);
        if (auto it = surveys_.find(key); it != surveys_.end()) {
            auto& leg = it->second;
            const int gap = dist2(from, leg.goal);
            if (gap + 4 < leg.bestGap) {
                leg.bestGap = gap;
                leg.progressTick = tick_;
            }
            leg.usedTick = tick_;
            if (gap > 4 && tick_ - leg.progressTick < 32 && pass(leg.goal, domain)) return leg.goal;
            sectors_[field_sector(leg.goal)].attempted = tick_;
            surveys_.erase(it);
        }
        std::unordered_set<int> reserved;
        for (const auto& [_, leg] : surveys_) if (tick_ - leg.usedTick < 16) reserved.insert(field_sector(leg.goal));

        std::optional<Point> best;
        int high = std::numeric_limits<int>::min();
        const auto* lane = recon && domain == Travel::Land ? landFrontiers_.data() :
            samples_.data() + static_cast<int>(domain) * 4096;
        for (int s = 0; s < 4096; ++s) {
            if (lane[s].score < 0) continue;
            const Point p = lane[s].point;
            const int d = dist2(p, from);
            if (d < (recon ? 16 : 9) || (recon && d > 24 * 24)) continue;
            const int sect = field_sector(p);
            const int revisit = tick_ - sectors_[sect].attempted;
            if (revisit < 46 || reserved.contains(sect)) continue;
            const int age = std::min(132, tick_ - visible_[field_key(p)]);
            const bool frontier = std::any_of(field_steps.begin(), field_steps.end(), [&](Point dir) {
                const Point q = shifted(p, dir);
                return field_valid(q) && tiles_[field_key(q)] == Unknown;
            });
            if (recon && (!frontier || !visible(p))) continue;
            const double travel = std::sqrt(d);
            const double travelCost = recon ? 2. * std::abs(travel - 12.) : travel;
            const int score = std::min(155, revisit) + age + (frontier ? 175 : 0) + (visible(p) ? 48 : 0)
                - static_cast<int>(travelCost + std::sqrt(dist2(p, mapCenter_)));
            if (score > high) {
                high = score;
                best = p;
            }
        }
        if (best) surveys_.emplace(key, SurveyLeg{*best, dist2(from, *best), tick_, tick_});
        return best;
    }

    // Prefer a visible strategic destination and let VERA execute the path.
    // A missing or obstructed endpoint still gets a witnessed approach.
    Point destination(Point from, Point goal, Travel domain, int standoff = 0) const {
        const auto usable = [&](Point p) {
            return (visible(p) || exploreMap_) && pass(p, domain) && (domain == Travel::Air || !occupied(p));
        };
        if (!standoff && usable(goal)) return goal;
        Point best = from;
        int low = std::numeric_limits<int>::max();
        const int radius = std::max(2, standoff + 1);
        for (int dy = -radius; dy <= radius; ++dy) for (int dx = -radius; dx <= radius; ++dx) {
            const Point p{goal.x + dx, goal.y + dy};
            if (p == from || !usable(p)) continue;
            const int score = 25 * std::abs(dx*dx + dy*dy - standoff*standoff) + dist2(from, p) / 12;
            if (score < low) { low = score; best = p; }
        }
        return best != from ? best : waypoint(from, goal, domain, standoff);
    }

    Point waypoint(Point from, Point goal, Travel domain, int standoff = 0) const {
        if (!field_valid(from) || !field_valid(goal) || from == goal) return from;
        const int dx = goal.x - from.x, dy = goal.y - from.y;
        const int steps = std::max(std::abs(dx), std::abs(dy));
        const auto usable = [&](Point p) { return (visible(p) || exploreMap_) && pass(p, domain) && (domain == Travel::Air || !occupied(p)); };
        Point direct = from;
        for (int i = 1; i <= std::min(10, steps); ++i) {
            const Point p{from.x + dx*i/steps, from.y + dy*i/steps};
            if (!pass(p, domain)) {
                if (field_valid(p) && tiles_[field_key(p)] == Unknown && direct != from) return direct;
                break;
            }
            if (usable(p)) direct = p;
            if (i == std::min(10, steps) || (standoff && dist2(p, goal) <= standoff*standoff)) {
                if (direct != from) return direct;
                break;
            }
        }
        if (domain == Travel::Air || searchBudget_ <= 0) return direct;

        // A* over witnessed terrain. When the objective lies outside the
        // connected component, use the closest reached cell as the approach.
        using Entry = std::pair<int, int>;
        std::priority_queue<Entry, std::vector<Entry>, std::greater<>> queue;
        const int start = field_key(from);
        const int gen = ++generation_;
        const int limit = std::min(3400, searchBudget_);
        const auto heuristic = [&](Point p) {
            return std::max(0, std::abs(goal.x - p.x) + std::abs(goal.y - p.y) - standoff) * 10;
        };
        marks_[start] = gen;
        cost_[start] = 0;
        queue.emplace(heuristic(from), start);
        int best = start, closest = dist2(from, goal);
        for (int n = 0; n < limit && !queue.empty(); ++n) {
            --searchBudget_;
            const auto [score, k] = queue.top();
            queue.pop();
            const Point p = field_point(k);
            if (score != cost_[k] + heuristic(p)) continue;
            const int d = dist2(p, goal);
            if (d < closest) { best = k; closest = d; }
            if (d <= standoff * standoff) break;
            for (Point dir : field_steps) {
                const Point q = shifted(p, dir);
                if (!pass(q, domain)) continue;
                const int next = field_key(q);
                const int cost = cost_[k] + 10 + 5 * occupied(q);
                if (marks_[next] == gen && cost_[next] <= cost) continue;
                marks_[next] = gen;
                cost_[next] = cost;
                parent_[next] = k;
                queue.emplace(cost + heuristic(q), next);
            }
        }
        std::vector<int> path;
        for (int k = best; k != start; k = parent_[k]) path.push_back(k);
        Point next = from;
        int walked = 0;
        for (auto it = path.rbegin(); it != path.rend() && walked++ < 9; ++it) {
            const Point p = field_point(*it);
            if (!visible(p)) break;
            if (usable(p)) next = p;
        }
        return next;
    }

    // Compare the connected boundary of a local patch before and after the
    // foundation is filled. Short side passages and operating aprons count
    // even when a long detour around the base would still be possible.
    std::optional<int> placement(const Value& action) const {
        const auto type = text(action, "type");
        const Point at = point(action);
        const auto f = foundation(at, type);
        const bool dock = one_of(type, {"GAYARD", "NAYARD", "YAYARD"});
        for (int y = -1; y <= f.h; ++y) for (int x = -1; x <= f.w; ++x) {
            const Point p{at.x + x, at.y + y};
            if (field_valid(p) && tiles_[field_key(p)] == Bridge) return {};
        }
        if (dock) return 0;
        const auto apron = [](Foundation b, Point p) {
            return (p.x >= b.at.x && p.x < b.at.x + b.w && p.y >= b.at.y + b.h && p.y < b.at.y + b.h + 2) ||
                (p.y >= b.at.y && p.y < b.at.y + b.h && p.x >= b.at.x + b.w && p.x < b.at.x + b.w + 2);
        };
        for (const auto& exit : exits_) {
            for (int y = 0; y < f.h; ++y) for (int x = 0; x < f.w; ++x)
                if (apron(exit, {at.x + x, at.y + y})) return {};
        }

        constexpr int width = 11, margin = 3;
        const int w = f.w + 2 * margin, h = f.h + 2 * margin;
        std::array<bool, width * width> open{}, covered{}, boundary{};
        int blockedSides = 0, exits = 0;
        for (int y = 0; y < h; ++y) for (int x = 0; x < w; ++x) {
            const Point p{at.x + x - margin, at.y + y - margin};
            const int k = y * width + x;
            covered[k] = f.contains(p);
            open[k] = pass(p, Travel::Land);
            boundary[k] = x == 0 || y == 0 || x == w - 1 || y == h - 1;
            if (apron(f, p)) exits += open[k];
            if (!covered[k] && x >= margin - 1 && x <= margin + f.w && y >= margin - 1 && y <= margin + f.h)
                blockedSides += !open[k];
        }
        if (ground_exit(type) && exits == 0 && visible(at)) return {};
        const int vehicleExitPenalty = vehicle_factory(type) && !pass({at.x + f.w, at.y + 1}, Travel::Land) ? 180 : 0;
        const auto components = [&](bool after) {
            std::array<int, width * width> labels{};
            int label = 0;
            std::array<int, width * width> queue{};
            for (int k = 0; k < width * h; ++k) {
                if (!open[k] || labels[k] || (after && covered[k])) continue;
                int first = 0, last = 0;
                queue[last++] = k;
                labels[k] = ++label;
                while (first < last) {
                    const int cur = queue[first++];
                    for (Point d : field_steps) {
                        const int x = cur % width + d.x, y = cur / width + d.y;
                        if (x < 0 || x >= w || y < 0 || y >= h) continue;
                        const int v = y * width + x;
                        if (!open[v] || labels[v] || (after && covered[v])) continue;
                        labels[v] = label;
                        queue[last++] = v;
                    }
                }
            }
            return labels;
        };
        const auto before = components(false), after = components(true);
        std::array<int, width * width + 1> links{};
        for (int k = 0; k < width * h; ++k) if (boundary[k] && before[k] && after[k]) {
            if (links[before[k]] && links[before[k]] != after[k]) return {};
            links[before[k]] = after[k];
        }
        return vehicleExitPenalty + 8 * blockedSides + (ground_exit(type) ? 14 * std::max(0, 9 - exits) : 0) +
            (lane_cut(f) ? 150 : 0);
    }

    void rally_producer(const Value& view, Orders& orders) {
        for (const auto& b : view["buildings"].array()) {
            const std::string id(text(b, "id"));
            if (!ground_producer(text(b, "type")) || rallied_.contains(id) || !has_cap(b, "set_rally")) continue;
            const auto f = foundation(point(b), text(b, "type"));
            const Point exit = vehicle_factory(text(b, "type")) ? Point{f.at.x + f.w + 4, f.at.y + 1} :
                Point{f.at.x + f.w / 2, f.at.y + f.h + 5};
            const Point post = open_post(exit, f.at);
            if (visible(post) && clearance(post) == 4 && orders.request("set_rally", b, post)) {
                rallied_.insert(id);
                return;
            }
        }
    }
};

} // namespace ra_sparring
#endif
