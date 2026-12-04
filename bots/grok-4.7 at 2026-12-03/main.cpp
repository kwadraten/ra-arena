// scorpion: Iraq (side 6) ladder bot for RA Arena / Yuri's Revenge.
//
// Short-game win condition is destroying every enemy building while keeping
// at least one of our own. The loop is: deploy the MCV, grow power and ore
// income, place off the ore field, then push Rhinos (with a few Desolators,
// flak tracks and V3s) at the enemy base. One order per actor and one
// production-control order per category, never more than maxOrdersPerStep.

#include "ra_arena_bot.hpp"

#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

namespace {

using ra_arena::Value;

constexpr int kMap = 512;

// ---------------------------------------------------------------------------
// Small helpers
// ---------------------------------------------------------------------------

bool ends_with(std::string_view s, std::string_view suffix) {
    return s.size() >= suffix.size() && s.substr(s.size() - suffix.size()) == suffix;
}

bool contains(std::string_view s, std::string_view needle) {
    return s.find(needle) != std::string_view::npos;
}

int dist2(int ax, int ay, int bx, int by) {
    const long long dx = static_cast<long long>(ax) - bx;
    const long long dy = static_cast<long long>(ay) - by;
    const long long d = dx * dx + dy * dy;
    return d > 2'000'000'000LL ? 2'000'000'000 : static_cast<int>(d);
}

int chebyshev(int ax, int ay, int bx, int by) {
    return std::max(std::abs(ax - bx), std::abs(ay - by));
}

int clamp_cell(int v) {
    if (v < 0) return 0;
    if (v > 511) return 511;
    return v;
}

bool has_cap(const Value& obj, std::string_view cap) {
    for (const Value& c : obj["capabilities"].array())
        if (c.string() == cap) return true;
    return false;
}

// ---------------------------------------------------------------------------
// Soviet / Iraq type predicates. Produce candidates are authoritative;
// these only rank types the engine already offered.
// ---------------------------------------------------------------------------

bool is_power(std::string_view t) { return ends_with(t, "POWR"); }
bool is_refinery(std::string_view t) { return ends_with(t, "REFN"); }
bool is_barracks(std::string_view t) { return ends_with(t, "HAND") || ends_with(t, "PILE") || t == "YABRCK"; }
bool is_war_factory(std::string_view t) { return ends_with(t, "WEAP"); }
bool is_radar(std::string_view t) { return ends_with(t, "ADR") || ends_with(t, "AIRC") || t == "NAPSIS"; }
bool is_battle_lab(std::string_view t) { return ends_with(t, "TECH"); }
bool is_depot(std::string_view t) { return ends_with(t, "DEPT"); }
bool is_iron(std::string_view t) { return contains(t, "IRON"); }
bool is_nuke(std::string_view t) { return contains(t, "MISL") || contains(t, "NUKE"); }
bool is_tesla(std::string_view t) { return contains(t, "TSLA") || contains(t, "TESLA") || t == "NALASR"; }
bool is_flak(std::string_view t) { return contains(t, "FLAK"); }
bool is_conyard(std::string_view t) { return ends_with(t, "CNST"); }
bool is_wall(std::string_view t) { return contains(t, "WALL"); }
bool is_harvester(std::string_view t) { return t == "HARV" || t == "CMIN" || t == "SMIN"; }
bool is_mcv(std::string_view t) { return t == "SMCV" || t == "AMCV" || t == "PCV"; }
bool is_engineer(std::string_view t) { return t == "ENGINEER" || t == "SENGINEER"; }
bool is_dog(std::string_view t) { return t == "DOG" || t == "ADOG"; }
bool is_deso(std::string_view t) { return t == "DESO"; }
bool is_conscript(std::string_view t) { return t == "E2" || t == "E1" || t == "INIT"; }
bool is_flak_trooper(std::string_view t) { return t == "FLAKT"; }
bool is_shock(std::string_view t) { return t == "SHK"; }
bool is_rhino(std::string_view t) { return t == "HTNK"; }
bool is_flak_track(std::string_view t) { return t == "HTK"; }
bool is_apoc(std::string_view t) { return t == "APOC"; }
bool is_v3(std::string_view t) { return t == "V3"; }
bool is_kirov(std::string_view t) { return t == "ZEP"; }
bool is_terror(std::string_view t) { return t == "DRON"; }

bool is_support_infantry(std::string_view t) {
    return is_engineer(t) || t == "SPY";
}

bool is_combat_unit(std::string_view type, std::string_view category) {
    if (category == "building") return false;
    if (is_harvester(type) || is_mcv(type) || is_support_infantry(type)) return false;
    return category == "infantry" || category == "vehicle" || category == "aircraft" || category == "naval";
}

// Classic YR prices, used only as a cash gate. The engine still rejects a
// produce we cannot afford; skipping luxury items keeps the queue moving.
int price_of(std::string_view t) {
    if (is_power(t)) return 800;
    if (is_refinery(t)) return 2000;
    if (is_barracks(t)) return 500;
    if (is_war_factory(t)) return 2000;
    if (is_radar(t)) return 1000;
    if (is_tesla(t)) return 1000;
    if (is_flak(t) && !is_flak_trooper(t) && !is_flak_track(t)) return 1000;
    if (is_battle_lab(t)) return 2000;
    if (is_depot(t)) return 800;
    if (is_iron(t)) return 2500;
    if (is_nuke(t)) return 5000;
    if (is_harvester(t)) return 1400;
    if (is_conscript(t)) return 100;
    if (is_dog(t)) return 200;
    if (is_flak_trooper(t)) return 300;
    if (is_engineer(t)) return 500;
    if (is_deso(t)) return 600;
    if (is_shock(t)) return 600;
    if (is_flak_track(t)) return 600;
    if (is_rhino(t)) return 900;
    if (is_v3(t)) return 800;
    if (is_apoc(t)) return 1750;
    if (is_kirov(t)) return 2000;
    if (is_mcv(t)) return 3000;
    return 800;
}

// Placement footprint in cells (anchor is the top-left of the foundation).
int footprint(std::string_view t) {
    if (is_conyard(t) || is_refinery(t) || is_war_factory(t) || is_barracks(t) ||
        is_battle_lab(t) || is_nuke(t) || is_iron(t) || is_depot(t))
        return 4;
    if (is_radar(t) || is_power(t)) return 2;
    return 1;  // tesla, flak, and anything else small
}

// ---------------------------------------------------------------------------
// Persistent memory. Aliases die every tick; identity is type + cell.
// ---------------------------------------------------------------------------

enum class MapId { Unknown, Ice, Hail, Egypt, Dune };

struct Cell {
    int x = 0;
    int y = 0;
};

struct SeenEnemy {
    std::string type;
    std::string category;
    int x = 0;
    int y = 0;
    int health = 100;
    int seen = 0;
};

struct Track {
    std::string type;
    int x = 0;
    int y = 0;
    int tx = -1;
    int ty = -1;
    int last_order = -100000;
    int stuck = 0;
    int cargo = -1;
    int born_x = -1;
    int born_y = -1;
};

struct Bot {
    bool booted = false;
    MapId map = MapId::Unknown;
    int rally_x = 0;
    int rally_y = 0;
    int base_x = -1;
    int base_y = -1;
    int enemy_x = -1;
    int enemy_y = -1;
    bool enemy_seen = false;
    int tick = 0;
    int credits_seen = 10000;

    // 0 unknown, 1 not ore, 2 ore, 3 gems. Updated only from visible samples.
    std::array<uint8_t, kMap * kMap> ground{};
    std::vector<Cell> ore;
    std::vector<SeenEnemy> memory;
    std::vector<Track> tracks;

    int rally_set_for = -1;  // war-factory count when rally was last issued
    // Tanks present on the first observation. unitCount 10 starts with four
    // Rhinos, which already meets tanklike >= 4, so the push used to fire
    // the step NAWEAP completed (ice: r:384:attack_march:u2:146:76).
    int crate_tanks = -1;
    // Steps since deploy was last offered, while the yard still does not
    // exist. A move during that window cancels the unfold (full-ice-3 round
    // 2). Past a few steps the cell is not going to unfold, so walk on.
    int deploy_hold = 0;
    // Far side of the first ore field the MCV sees. The near edge is where
    // the MCV entered, and the refinery has to sit past the ore, so the walk
    // continues across the field. full-ice-5 round 1 stopped at (39, 74),
    // one cell from ore (40, 74), with the whole foundation still in fog.
    int ore_far_x = -1;
    int ore_far_y = -1;
    // Stand cell of a fully visible 4x4 of buildable ground (kind 0 or 7),
    // chosen once the ore field has been crossed. A kind-0-only pad is not
    // deployable: (35, 78) and (141, 71) were clear and never offered deploy.
    int pad_x = -1;
    int pad_y = -1;
    // Highest alive tank count this match. The second refinery waits for a
    // full army, but deaths drop the live count back under the threshold
    // and the refinery never starts (egypt-9: 10 Rhinos, still one refinery,
    // credits stuck near 0 while the next Rhino paused at 80).
    int tanks_peak = 0;
    // Rocketeers duck out of sight between passes. hail-21 saw JUMPJET at
    // step 703, lost them by 850, and the barracks then trained an engineer
    // the step the second refinery finished. Remember air until a flak
    // track exists to answer the next pass.
    bool air_seen = false;
    // Last step a non-building enemy sat inside the approach ring. hail-38
    // held 43 Rhinos on the yard through the timeout because no enemy
    // building was ever visible, so the push never started. A one-step gap
    // in that ring is how hail-10 marched six Rhinos into the next wave.
    // hail-39 admitted attack_march to (79, 109) at step 5161. One Grizzly
    // entered the ring at 5166 and the stage recall dragged every tank
    // back. Once the column has left, it keeps going until a building is
    // in sight or the yard itself is touched.
    bool push_latched = false;
};

Bot& bot() {
    static Bot b;
    return b;
}

uint8_t& ground_at(int x, int y) {
    return bot().ground[y * kMap + x];
}

// ---------------------------------------------------------------------------
// Order book. Duplicate actors and production lanes are dropped here so a
// bug cannot forfeit the seat.
// ---------------------------------------------------------------------------

struct Book {
    std::vector<std::string> orders;
    std::vector<std::string> used_actor;
    std::vector<std::string> used_lane;
    long long cap = 32;
    bool super_used = false;

    bool actor_used(std::string_view id) const {
        for (const std::string& s : used_actor)
            if (s == id) return true;
        return false;
    }
    bool lane_used(std::string_view lane) const {
        for (const std::string& s : used_lane)
            if (s == lane) return true;
        return false;
    }

    bool push_id(std::string id, std::string_view actor, std::string_view lane) {
        if (id.empty() || id == "wait") return false;
        if (static_cast<long long>(orders.size()) >= cap) return false;
        if (!actor.empty() && actor_used(actor)) return false;
        if (!lane.empty() && lane_used(lane)) return false;
        if (!actor.empty()) used_actor.emplace_back(actor);
        if (!lane.empty()) used_lane.emplace_back(lane);
        orders.push_back(std::move(id));
        return true;
    }

    bool push_action(const Value& act, const char* actor_field = "unit", const char* lane_field = nullptr) {
        std::string actor;
        if (actor_field) actor = std::string(act[actor_field].string());
        std::string lane;
        if (lane_field) lane = std::string(act[lane_field].string());
        return push_id(std::string(act["id"].string()), actor, lane);
    }

    bool push_request(std::string req, std::string_view actor, std::string_view lane) {
        return push_id(std::move(req), actor, lane);
    }
};

std::string req_cell(std::string_view kind, std::string_view actor, int x, int y) {
    return "r:" + std::to_string(bot().tick) + ":" + std::string(kind) + ":" +
           std::string(actor) + ":" + std::to_string(clamp_cell(x)) + ":" + std::to_string(clamp_cell(y));
}

// move / attack_move / set_rally require a cell that is visible this step.
// march / attack_march may enter fog.
bool cell_visible(const Value& view, int x, int y) {
    if (x < 0 || y < 0 || x >= kMap || y >= kMap) return false;
    return ra_arena::explored_cell_at(view, x, y).visible;
}

// Enumerated move / attack_move cells are the only destinations the engine
// accepts for those kinds. A visible cell that is occupied or off the unit's
// leash is still rejected.
const Value* nearest_enumerated(const Value& view, std::string_view unit, std::string_view kind,
                                int gx, int gy) {
    const Value* best = nullptr;
    int best_d = 2'000'000'000;
    for (const Value& act : view["actions"].array()) {
        if (act["kind"].string() != kind) continue;
        if (act["unit"].string() != unit) continue;
        const int ax = static_cast<int>(act["x"].integer(-1));
        const int ay = static_cast<int>(act["y"].integer(-1));
        if (ax < 0 || ay < 0) continue;
        const int d = chebyshev(ax, ay, gx, gy);
        if (d < best_d) {
            best_d = d;
            best = &act;
        }
    }
    return best;
}

// Enumerated move onto the dock lip. The lip is adjacent to the refinery but
// outside its footprint. A full harvester that merely gets within one cell of
// that lip does not dump; it has to be ordered onto the lip itself.
const Value* step_toward(const Value& view, std::string_view unit, int gx, int gy,
                         int ax, int ay, int fp) {
    const Value* best = nullptr;
    int best_s = 2'000'000'000;
    for (const Value& act : view["actions"].array()) {
        if (act["kind"].string() != "move") continue;
        if (act["unit"].string() != unit) continue;
        const int x = static_cast<int>(act["x"].integer(-1));
        const int y = static_cast<int>(act["y"].integer(-1));
        if (x < 0 || y < 0) continue;
        if (x >= ax && x < ax + fp && y >= ay && y < ay + fp) continue;
        const int d = chebyshev(x, y, gx, gy);
        const int s = d * 10 + std::abs(x - gx) + std::abs(y - gy);
        if (s < best_s) {
            best_s = s;
            best = &act;
        }
    }
    return best;
}

const Value* enter_refinery(const Value& view, std::string_view unit, std::string_view refinery) {
    for (const Value& act : view["actions"].array()) {
        if (act["kind"].string() != "enter") continue;
        if (act["unit"].string() != unit) continue;
        if (!refinery.empty() && act["target"].string() != refinery) continue;
        return &act;
    }
    return nullptr;
}

std::string req_target(std::string_view kind, std::string_view actor, std::string_view target) {
    return "r:" + std::to_string(bot().tick) + ":" + std::string(kind) + ":" +
           std::string(actor) + ":" + std::string(target);
}

// stop / scatter / guard take `actor 0 0`. A trailing target is a rejected r:.
std::string req_actor(std::string_view kind, std::string_view actor) {
    return "r:" + std::to_string(bot().tick) + ":" + std::string(kind) + ":" +
           std::string(actor);
}

std::string req_super(std::string_view type, int x, int y) {
    return "r:" + std::to_string(bot().tick) + ":superweapon:" + std::string(type) + ":" +
           std::to_string(clamp_cell(x)) + ":" + std::to_string(clamp_cell(y));
}

// ---------------------------------------------------------------------------
// Map, base, ore, enemy memory
// ---------------------------------------------------------------------------

MapId infer_map(int rx, int ry) {
    // Rallies from docs/evaluation.md. Ice's rally sits far from both spawns.
    if (chebyshev(rx, ry, 100, 100) <= 6) return MapId::Ice;
    if (chebyshev(rx, ry, 84, 85) <= 6) return MapId::Hail;
    if (chebyshev(rx, ry, 66, 66) <= 6) return MapId::Egypt;
    if (chebyshev(rx, ry, 69, 68) <= 6) return MapId::Dune;
    return MapId::Unknown;
}

void predict_enemy(int bx, int by) {
    Bot& b = bot();
    // Reflect the base through the public rally. On ice the rally is the
    // map centre, which is the same reflection as the two published spawns.
    b.enemy_x = clamp_cell(2 * b.rally_x - bx);
    b.enemy_y = clamp_cell(2 * b.rally_y - by);
    if (b.map == MapId::Ice) {
        // Spawns (39,82) and (146,76). Pick the one farther from us.
        const int d0 = dist2(bx, by, 39, 82);
        const int d1 = dist2(bx, by, 146, 76);
        if (d1 > d0) {
            b.enemy_x = 146;
            b.enemy_y = 76;
        } else {
            b.enemy_x = 39;
            b.enemy_y = 82;
        }
    }
}

void note_base(int x, int y) {
    Bot& b = bot();
    if (b.base_x < 0 || dist2(x, y, b.base_x, b.base_y) > 12 * 12) {
        b.base_x = x;
        b.base_y = y;
        if (!b.enemy_seen) predict_enemy(x, y);
    } else {
        b.base_x = (b.base_x * 3 + x) / 4;
        b.base_y = (b.base_y * 3 + y) / 4;
    }
}

void ingest_terrain(const Value& view) {
    Bot& b = bot();
    std::vector<Cell> drop;
    for (const Value& t : view["terrain"].array()) {
        const int x = static_cast<int>(t["x"].integer(-1));
        const int y = static_cast<int>(t["y"].integer(-1));
        if (x < 0 || y < 0 || x >= kMap || y >= kMap) continue;
        const int kind = static_cast<int>(t["kind"].integer(-1));
        const bool gems = t["gems"].boolean(false);
        uint8_t& g = ground_at(x, y);
        if (kind == 5) {
            const uint8_t next = gems ? 3 : 2;
            if (g < 2) b.ore.push_back({x, y});
            g = next;
        } else if (g >= 2) {
            g = 1;
            drop.push_back({x, y});
        } else if (g == 0) {
            g = 1;
        }
    }
    if (!drop.empty() && !b.ore.empty()) {
        std::vector<Cell> kept;
        kept.reserve(b.ore.size());
        for (const Cell& c : b.ore) {
            bool gone = false;
            for (const Cell& d : drop)
                if (d.x == c.x && d.y == c.y) { gone = true; break; }
            if (!gone) kept.push_back(c);
        }
        b.ore.swap(kept);
    }
    if (b.ore.size() > 4000) {
        // Keep the ore nearest the base; far samples are re-learned by scouts.
        const int bx = b.base_x < 0 ? b.rally_x : b.base_x;
        const int by = b.base_y < 0 ? b.rally_y : b.base_y;
        std::nth_element(b.ore.begin(), b.ore.begin() + 2000, b.ore.end(),
                         [&](const Cell& a, const Cell& c) {
                             return dist2(a.x, a.y, bx, by) < dist2(c.x, c.y, bx, by);
                         });
        b.ore.resize(2000);
    }
}

bool cell_is_ore(int x, int y) {
    if (x < 0 || y < 0 || x >= kMap || y >= kMap) return false;
    return ground_at(x, y) >= 2;
}

void remember_enemy(const Value& e) {
    Bot& b = bot();
    const int x = static_cast<int>(e["x"].integer(-1));
    const int y = static_cast<int>(e["y"].integer(-1));
    if (x < 0 || y < 0) return;
    const std::string type{e["type"].string()};
    const std::string category{e["category"].string()};
    const int health = static_cast<int>(e["health"].integer(100));
    if (category != "building") return;
    for (SeenEnemy& m : b.memory) {
        if (chebyshev(m.x, m.y, x, y) <= 1 && m.type == type) {
            m.x = x;
            m.y = y;
            m.health = health;
            m.seen = b.tick;
            return;
        }
    }
    b.memory.push_back({type, category, x, y, health, b.tick});
    // Only a building relocates the stage. hail-4 pointed it at the nearest
    // Grizzly, which stepped inside 36 cells and back out, and the Rhinos
    // walked to distance 37 chasing that point.
    b.enemy_seen = true;
    b.enemy_x = x;
    b.enemy_y = y;
}

void refresh_enemy_goal(const Value& view) {
    Bot& b = bot();
    const auto& enemies = view["enemies"].array();
    int sx = 0, sy = 0, n = 0;
    int best = -1;
    for (const Value& e : enemies) {
        if (e["category"].string() != "building") continue;
        const int x = static_cast<int>(e["x"].integer(-1));
        const int y = static_cast<int>(e["y"].integer(-1));
        if (x < 0) continue;
        // hail-49's column of 18 marched on CAFRMB (100, 93) from step 4200
        // to 4740. That fake structure scores 100, same as a real building,
        // and it sat 13 cells in front of the base, so the tanks stopped on
        // the Grizzly line and died without a shot at GAAIRC (81, 100). A
        // structure that produces nothing does not move the march point.
        const auto type = e["type"].string();
        int score = 0;
        if (is_conyard(type)) score = 1000;
        else if (is_war_factory(type) || is_refinery(type)) score = 500;
        else if (is_power(type) || is_barracks(type) || is_radar(type)) score = 250;
        if (score == 0) continue;
        sx += x;
        sy += y;
        ++n;
        if (score > best) {
            best = score;
            b.enemy_x = x;
            b.enemy_y = y;
            b.enemy_seen = true;
        }
    }
    if (n >= 3) {
        b.enemy_x = sx / n;
        b.enemy_y = sy / n;
        b.enemy_seen = true;
    }
    // A remembered building is gone when its anchor is in this tick's terrain
    // sample and no enemy building still occupies it.
    std::vector<char> sampled(kMap * kMap, 0);
    bool any_sample = false;
    for (const Value& t : view["terrain"].array()) {
        const int x = static_cast<int>(t["x"].integer(-1));
        const int y = static_cast<int>(t["y"].integer(-1));
        if (x < 0 || y < 0 || x >= kMap || y >= kMap) continue;
        sampled[y * kMap + x] = 1;
        any_sample = true;
    }
    if (!b.memory.empty()) {
        std::vector<SeenEnemy> kept;
        kept.reserve(b.memory.size());
        for (const SeenEnemy& m : b.memory) {
            bool still = false;
            for (const Value& e : enemies) {
                if (e["category"].string() != "building") continue;
                if (chebyshev(static_cast<int>(e["x"].integer(-1)),
                              static_cast<int>(e["y"].integer(-1)), m.x, m.y) <= 1) {
                    still = true;
                    break;
                }
            }
            const bool visible_empty = any_sample && m.x >= 0 && m.y >= 0 && m.x < kMap && m.y < kMap &&
                                       sampled[m.y * kMap + m.x] && !still;
            if (!visible_empty && b.tick - m.seen < 900) kept.push_back(m);
        }
        b.memory.swap(kept);
    }
}

Cell nearest_ore(int x, int y) {
    const Bot& b = bot();
    Cell best{-1, -1};
    int best_d = 2'000'000'000;
    for (const Cell& c : b.ore) {
        const int d = dist2(x, y, c.x, c.y);
        if (d < best_d) {
            best_d = d;
            best = c;
        }
    }
    return best;
}

// ---------------------------------------------------------------------------
// Counts
// ---------------------------------------------------------------------------

struct Census {
    int power = 0;
    int refinery = 0;
    int barracks = 0;
    int war = 0;
    int radar = 0;
    int lab = 0;
    int depot = 0;
    int tesla = 0;
    int flak_cannon = 0;
    int iron = 0;
    int nuke = 0;
    int conyard = 0;
    int harvester = 0;
    int conscript = 0;
    int dog = 0;
    int deso = 0;
    int engineer = 0;
    int flakt = 0;
    int shock = 0;
    int rhino = 0;
    int flak_track = 0;
    int apoc = 0;
    int v3 = 0;
    int kirov = 0;
    int combat = 0;
    int combat_vehicle = 0;
    int enemy_infantry = 0;
    int enemy_vehicle = 0;
    int enemy_aircraft = 0;
    int enemy_building = 0;
    int enemy_near_base = 0;
    bool enemy_engineer = false;
    bool enemy_air = false;
};

int count_owned(const std::vector<Value>& items, bool (*pred)(std::string_view)) {
    int n = 0;
    for (const Value& it : items)
        if (pred(it["type"].string())) ++n;
    return n;
}

bool queued_kind(const std::vector<Value>& prod, bool (*pred)(std::string_view)) {
    for (const Value& p : prod)
        if (pred(p["type"].string())) return true;
    return false;
}

// YR keeps one item in progress plus extras. queued == 2 is full; another
// produce is still listed and the engine rejects it.
bool queue_full(const std::vector<Value>& prod, std::string_view type) {
    for (const Value& p : prod) {
        if (p["type"].string() != type) continue;
        return 1 + static_cast<int>(p["queued"].integer(0)) >= 3;
    }
    return false;
}

bool queue_open(const std::vector<Value>& prod, std::string_view type) {
    return !queue_full(prod, type);
}

Census census(const Value& view) {
    Census c;
    const auto& buildings = view["buildings"].array();
    const auto& units = view["units"].array();
    c.power = count_owned(buildings, is_power);
    c.refinery = count_owned(buildings, is_refinery);
    c.barracks = count_owned(buildings, is_barracks);
    c.war = count_owned(buildings, is_war_factory);
    c.radar = count_owned(buildings, is_radar);
    c.lab = count_owned(buildings, is_battle_lab);
    c.depot = count_owned(buildings, is_depot);
    c.tesla = count_owned(buildings, is_tesla);
    c.flak_cannon = count_owned(buildings, [](std::string_view t) {
        return is_flak(t) && !is_flak_trooper(t) && !is_flak_track(t);
    });
    c.iron = count_owned(buildings, is_iron);
    c.nuke = count_owned(buildings, is_nuke);
    c.conyard = count_owned(buildings, is_conyard);
    for (const Value& u : units) {
        const auto type = u["type"].string();
        const auto cat = u["category"].string();
        if (is_harvester(type)) ++c.harvester;
        else if (is_conscript(type)) ++c.conscript;
        else if (is_dog(type)) ++c.dog;
        else if (is_deso(type)) ++c.deso;
        else if (is_engineer(type)) ++c.engineer;
        else if (is_flak_trooper(type)) ++c.flakt;
        else if (is_shock(type)) ++c.shock;
        else if (is_rhino(type)) ++c.rhino;
        else if (is_flak_track(type)) ++c.flak_track;
        else if (is_apoc(type)) ++c.apoc;
        else if (is_v3(type)) ++c.v3;
        else if (is_kirov(type)) ++c.kirov;
        if (is_combat_unit(type, cat)) {
            ++c.combat;
            if (cat == "vehicle") ++c.combat_vehicle;
        }
    }
    // Queued units count toward the cap so we do not stack the same type.
    const auto& prod = view["production"].array();
    auto add_q = [&](bool (*pred)(std::string_view), int& slot) {
        for (const Value& p : prod)
            if (pred(p["type"].string())) slot += 1 + static_cast<int>(p["queued"].integer(0));
    };
    add_q(is_harvester, c.harvester);
    add_q(is_conscript, c.conscript);
    add_q(is_dog, c.dog);
    add_q(is_deso, c.deso);
    add_q(is_engineer, c.engineer);
    add_q(is_flak_trooper, c.flakt);
    add_q(is_shock, c.shock);
    add_q(is_rhino, c.rhino);
    add_q(is_flak_track, c.flak_track);
    add_q(is_apoc, c.apoc);
    add_q(is_v3, c.v3);
    add_q(is_kirov, c.kirov);
    const int bx = bot().base_x;
    const int by = bot().base_y;
    for (const Value& e : view["enemies"].array()) {
        const auto cat = e["category"].string();
        const auto type = e["type"].string();
        // Rocketeers fly but the observation lists them as infantry.
        // hail-20's whole round-2 trace has zero category "aircraft", so
        // enemy_air stayed false and the flak track was never queued.
        const bool flying = cat == "aircraft" || type == "JUMPJET" || type == "ORCA" ||
                            type == "SHAD" || type == "ZEP" || type == "HORNET";
        if (flying) {
            ++c.enemy_aircraft;
            c.enemy_air = true;
        }
        if (cat == "infantry") {
            ++c.enemy_infantry;
            if (is_engineer(type)) c.enemy_engineer = true;
        } else if (cat == "vehicle") ++c.enemy_vehicle;
        else if (cat == "building") ++c.enemy_building;
        // Euclidean 18 treated a Grizzly 12 cells down the road as a base
        // threat. hail-16 then issued attack at that tank, and the Rhinos
        // walked from the yard edge (y 64) out to y 74 to reach it. They
        // died there. Only a unit already on the base footprint is close
        // enough to pull the line off the stage.
        if (bx >= 0 && cat != "building" &&
            chebyshev(static_cast<int>(e["x"].integer(0)), static_cast<int>(e["y"].integer(0)), bx, by) <= 8)
            ++c.enemy_near_base;
    }
    return c;
}

// ---------------------------------------------------------------------------
// Production
// ---------------------------------------------------------------------------

int push_threshold(const Census& c) {
    switch (bot().map) {
        case MapId::Hail: return 6;
        case MapId::Dune: return 7;
        case MapId::Egypt: return 10;
        case MapId::Ice: return c.refinery >= 2 ? 12 : 16;
        default: return 8;
    }
}

int refinery_cap(const Census& c) {
    if (bot().map == MapId::Ice) return bot().credits_seen >= 15000 ? 3 : 2;
    if (bot().credits_seen >= 18000 && c.combat_vehicle >= 6) return 3;
    return 2;
}

int harvester_cap(const Census& c) {
    int cap = std::max(1, c.refinery * 2);
    if (cap > 6) cap = 6;
    if (bot().credits_seen <= 6000 && c.war == 0) cap = std::min(cap, 1);
    // The second refinery and a third miner eat the first Rhino. Hold two
    // harvesters until one tank is on the field and income is real.
    if (c.combat_vehicle == 0) cap = std::min(cap, 2);
    return cap;
}

// Low-power reaction: cancel a building that has barely started so the
// conyard can queue a plant. Progress is 0-100.
void cancel_low_power(Book& book, const std::vector<Value>& actions, const std::vector<Value>& prod) {
    for (const Value& p : prod) {
        if (p["category"].string() != "building") continue;
        if (p["state"].string() != "building") continue;
        if (is_power(p["type"].string())) continue;
        if (p["progress"].integer(100) > 20) continue;
        for (const Value& act : actions) {
            if (act["kind"].string() != "cancel") continue;
            if (act["category"].string() != "building") continue;
            if (act["type"].string() == p["type"].string()) {
                book.push_action(act, nullptr, "category");
                return;
            }
        }
    }
}

bool afford(int credits, std::string_view type, int slack) {
    return credits + slack >= price_of(type);
}

void produce(Book& book, const Value& view, const Census& c, bool low_power) {
    const auto& actions = view["actions"].array();
    const auto& prod = view["production"].array();
    const int credits = static_cast<int>(view["economy"]["credits"].integer(bot().credits_seen));

    if (low_power && !queued_kind(prod, is_power))
        cancel_low_power(book, actions, prod);

    // A radar that started the step air or a Grizzly reached the yard drains
    // 1000 and pauses beside the replacement tank. hail-31 offered
    // a1020_0 cancel NARADR from progress 33 through the pause at 92, and
    // this branch required state "building", so the cancel was never
    // issued. The same pause held SENGINEER at 94 and HARV at 61. Drop a
    // paused luxury item, and drop a radar that has not finished once a
    // unit is on the base.
    auto cancel_type = [&](std::string_view category, std::string_view type) {
        if (book.lane_used(category)) return false;
        for (const Value& act : actions) {
            if (act["kind"].string() != "cancel") continue;
            if (act["category"].string() != category) continue;
            if (act["type"].string() != type) continue;
            return book.push_action(act, nullptr, "category");
        }
        return false;
    };
    const bool yard_contact = c.enemy_air || c.enemy_near_base > 0;
    for (const Value& p : prod) {
        const auto cat = p["category"].string();
        const auto type = p["type"].string();
        const auto state = p["state"].string();
        if (state != "building" && state != "paused") continue;
        const bool luxury = is_radar(type) || is_engineer(type) || is_dog(type) ||
                            type == "E2" || type == "E1";
        const bool paused_extra = state == "paused" && (luxury || is_harvester(type));
        const bool radar_under_fire = yard_contact && is_radar(type) &&
                                      p["progress"].integer(100) < 100;
        if (!paused_extra && !radar_under_fire) continue;
        if (cancel_type(cat, type)) break;
    }

    auto emit_produce = [&](std::string_view category, std::string_view type) {
        if (book.lane_used(category)) return false;
        for (const Value& act : actions) {
            if (act["kind"].string() != "produce") continue;
            if (act["category"].string() != category) continue;
            if (act["type"].string() != type) continue;
            return book.push_action(act, nullptr, "category");
        }
        return false;
    };

    // Building lane. One structure at a time, in dependency order.
    if (!book.lane_used("building")) {
        std::string_view want;
        bool (*pred)(std::string_view) = nullptr;
        const int refs = c.refinery + (queued_kind(prod, is_refinery) ? 1 : 0);
        const int powers = c.power + (queued_kind(prod, is_power) ? 1 : 0);
        if ((low_power || powers == 0) && !queued_kind(prod, is_power)) {
            want = "power";
            pred = is_power;
        } else if (refs == 0 && !queued_kind(prod, is_refinery)) {
            want = "ref";
            pred = is_refinery;
        } else if (c.barracks == 0 && !queued_kind(prod, is_barracks)) {
            want = "bar";
            pred = is_barracks;
        } else if (powers < 2 && c.barracks > 0 && !queued_kind(prod, is_power)) {
            want = "power2";
            pred = is_power;
        } else if (c.war == 0 && !queued_kind(prod, is_war_factory)) {
            want = "war";
            pred = is_war_factory;
        } else if (refs < refinery_cap(c) && !queued_kind(prod, is_refinery) &&
                   c.war > 0 && bot().tanks_peak >= push_threshold(c) &&
                   credits >= price_of("NAREFN")) {
            // Ahead of the lab. egypt-14 round 2 had 2349 credits and ten
            // Rhinos, and the lab took the 2000 before the refinery could.
            // Round 1 did queue the refinery, then a flak cannon dropped the
            // bank to 22 and it paused at 51 until the tanks were gone.
            want = "ref2";
            pred = is_refinery;
        } else if (c.radar == 0 && !queued_kind(prod, is_radar) && c.war > 0 &&
                   c.refinery >= refinery_cap(c) &&
                   credits >= price_of("NARADR") + price_of("HTNK") &&
                   !c.enemy_air && !bot().air_seen && c.enemy_near_base == 0) {
            // hail-2 round 2 and dune-2 round 2 built radar, two coils and a
            // second harvester at two Rhinos. The next tank paused at 57-66
            // on 0-5 credits. hail-4 waited for six Rhinos, then radar (1000)
            // and a coil (1000) spent the bank the second refinery needed.
            // hail-21 finished the second refinery at step 1000 and the
            // radar branch was still ahead of it, so NARADR started at 1050
            // beside an engineer and a harvester. All three paused and the
            // replacement Rhino never started. Radar waits until both
            // refineries are up and the yard is quiet.
            want = "radar";
            pred = is_radar;
        } else if (c.lab == 0 && !queued_kind(prod, is_battle_lab) && c.radar > 0 &&
                   c.refinery >= refinery_cap(c) && credits >= price_of("NATECH") + price_of("HTNK")) {
            // egypt-16 round 2 held for 2875 steps with two refineries and
            // eleven Rhinos, and never started the lab: the quiet-base check
            // was never true while Apocalypses walked up. Rhinos do not trade
            // with those. The spare 900 keeps a replacement tank in the pipe.
            // egypt-15 round 2 had the second refinery and eight Rhinos at
            // home, then started the lab while ten enemies were inside 20
            // cells. It paused at 50 on 8 credits, the factory built nothing
            // for that stretch, and the eight tanks died on the doorstep.
            // egypt-5 held the tanks at the stage, then NATECH (2000) paused
            // at 92 on 14 credits and the next Rhino paused at 85 on 4.
            // Alive tanks stayed at 2-5 until the wave. Pay the army first.
            want = "lab";
            pred = is_battle_lab;
        } else if (c.lab > 0 && c.iron == 0 && powers < 4 && !queued_kind(prod, is_power) &&
                   credits >= 800) {
            // Fourth plant before the curtain. Three plants sit at 450 and
            // NAIRON's 200 drain blacks out every special.
            want = "power4";
            pred = is_power;
        } else if (c.depot == 0 && !queued_kind(prod, is_depot) && c.lab > 0 && c.apoc > 0 &&
                   credits >= 1500) {
            // egypt-19 crossed 1750 three times with APOC in the vehicle
            // list, and the depot took the money at progress 31 before the
            // factory queued one. The depot repairs tanks; it can wait until
            // an Apocalypse exists to repair.
            want = "depot";
            pred = is_depot;
        } else if (c.war < 2 && c.combat_vehicle >= 8 && credits >= 5000 && !queued_kind(prod, is_war_factory)) {
            want = "war2";
            pred = is_war_factory;
        }
        (void)want;
        if (pred) {
            for (const Value& act : actions) {
                if (act["kind"].string() != "produce") continue;
                if (act["category"].string() != "building") continue;
                const auto type = act["type"].string();
                if (!pred(type)) continue;
                if (is_wall(type)) continue;
                const int slack = (pred == is_power || pred == is_refinery || pred == is_barracks) ? 200 : 0;
                if (!afford(credits, type, slack) && !(pred == is_power && low_power)) continue;
                if (book.push_action(act, nullptr, "category")) break;
            }
        }
    }

    // Defense lane is independent of the conyard queue.
    if (!book.lane_used("defense") && c.power > 0 && c.barracks > 0 && !low_power) {
        const int tesla_want = (bot().map == MapId::Hail || bot().map == MapId::Dune) ? 2 : 1;
        const int flak_want = c.enemy_air ? 2 : 0;
        bool (*pred)(std::string_view) = nullptr;
        // NAIRON and NAMISL are defense produces, not conyard buildings.
        // They only appear in the list when the match enabled superweapons.
        // One coil first so the base is not bare, then the curtain.
        // The curtain drains 200. egypt-sw-2 placed it at 450/305 and the
        // special list went empty until a fourth plant came online.
        const int powers = c.power + (queued_kind(prod, is_power) ? 1 : 0);
        const bool iron_power = powers >= 4;
        if (c.tesla < 1 && !queued_kind(prod, is_tesla) && credits >= 1500 &&
            c.refinery >= refinery_cap(c))
            pred = is_tesla;
        else if (c.lab > 0 && c.iron == 0 && !queued_kind(prod, is_iron) &&
                 credits >= 2500 && c.combat_vehicle >= 2 && iron_power)
            pred = is_iron;
        else if (c.iron > 0 && c.nuke == 0 && !queued_kind(prod, is_nuke) && credits >= 5000)
            pred = is_nuke;
        else if (c.tesla < tesla_want && !queued_kind(prod, is_tesla) && credits >= 1500 &&
                 c.refinery >= refinery_cap(c))
            pred = is_tesla;
        else if (c.flak_cannon < flak_want && credits >= 900 + price_of("HTNK") &&
                 c.combat_vehicle >= 4 && c.refinery >= refinery_cap(c))
            pred = [](std::string_view t) { return is_flak(t) && !is_flak_trooper(t) && !is_flak_track(t); };
        if (pred) {
            for (const Value& act : actions) {
                if (act["kind"].string() != "produce") continue;
                if (act["category"].string() != "defense") continue;
                if (!pred(act["type"].string())) continue;
                book.push_action(act, nullptr, "category");
                break;
            }
        }
    }

    // A structure already on the conyard (lab, iron, refinery) is paid from
    // the same bank. Queuing a Rhino beside it paused NATECH at 42 for the
    // rest of a 4-minute game (dune-sw-rich-2). Harvesters still queue: the
    // next dump is what finishes the building.
    const bool structure_building = [&] {
        for (const Value& p : prod) {
            const auto cat = p["category"].string();
            const auto type = p["type"].string();
            // Iron and the silo are defense produces, but they drain the same
            // bank. A Rhino queued beside them pauses the curtain the way
            // Rhinos paused NATECH at progress 42.
            if (cat != "building" && !(cat == "defense" && (is_iron(type) || is_nuke(type)))) continue;
            if (p["state"].string() == "queued" || p["state"].string() == "ready") continue;
            if (type.empty()) continue;
            return true;
        }
        return false;
    }();

    // Vehicles. One extra harvester, then Rhinos. Do not fill the queue with
    // tanks while the bank cannot finish them: a queued Rhino blocks the next
    // harvester even after credits return.
    if (!book.lane_used("vehicle") && c.war > 0 && !low_power) {
        std::string_view want;
        const int hcap = harvester_cap(c);
        // One vehicle in the pipe. An extra queued tank keeps building after
        // the bank hits zero and blocks the next harvester.
        const bool pipe_busy = [&] {
            for (const Value& p : prod) {
                if (p["category"].string() != "vehicle") continue;
                if (p["state"].string() == "queued") continue;
                if (p["type"].string().empty()) continue;
                return true;
            }
            return false;
        }();
        // The first miner is enough until a Rhino exists. A second harvester
        // queued beside radar and a coil left the war factory idle at 0 credits.
        // After the curtain, both Rhinos were dead and the factory spent the
        // rest of the match on miners (egypt-sw-4), so the shield had nothing
        // to cover. Replace tanks before filling the miner cap.
        // Queued vehicles are folded into c.rhino. hail-6 had five Rhinos on
        // the field and a sixth at progress 79; tanklike was already 6, the
        // floor branch went false, and the fallback queued the next one at
        // 900 credits. It paused at 87. Count the field only.
        // Rhinos only, matching the push gate. A V3 in this count let
        // hail-51 read 18 tanks at 17 Rhinos and spend the next dump.
        const int tanklike = [&] {
            int n = 0;
            for (const Value& u : view["units"].array()) {
                if (is_rhino(u["type"].string())) ++n;
            }
            return n;
        }();
        // Two harvesters on one refinery, then tanks until the push can
        // leave. Filling the miner cap first left two Rhinos on the field
        // for the whole match (egypt, dune, hail, ice: max HTNK 2-5).
        const int tank_floor = push_threshold(c);
        // hail-50 queued a V3 at 15 Rhinos. It finished at step 1700, the
        // field crossed the push line, and the surplus died before the
        // eighteenth Rhino existed. The column is 18 Rhinos on the field;
        // nothing else takes the pipe until they are there.
        const int column = 18;
        // Also hold the factory once the lab is up and no Apocalypse exists
        // yet. egypt-18 finished the lab with 1370 credits, short of 1750,
        // and the next Rhino took the dump. The Apocalypse was never queued.
        // Refill a hole even while the second refinery is unpaid. hail-10
        // banked from six Rhinos down to one (steps 855-883) because banking
        // was already true and both HTNK branches require !banking. The
        // prepaid check still stops a tank the ore dump cannot finish.
        const bool hole = tanklike < tank_floor;
        const bool banking = !hole && ((bot().tanks_peak >= tank_floor && c.refinery < refinery_cap(c)) ||
                                       (c.lab > 0 && c.apoc < 1));
        if (c.refinery > 0 && c.harvester < 1)
            want = "HARV";
        else if (!pipe_busy && c.enemy_air && c.flak_track < 1 && c.rhino >= 2 &&
                 tanklike >= 2 && credits >= price_of("HTK"))
            // Rocketeers arrive while the second refinery is on the pad.
            // hail-19 and hail-20 blanked the factory for that whole build,
            // then the harvester-cap branch bought HARV (1400) ahead of HTK
            // (600). The line died to JUMPJET with no flak track in the
            // seen set. One flak track, paid in full, before the pad is
            // frozen and before any extra miner.
            want = "HTK";
        else if (structure_building) want = {};
        else if (!pipe_busy && tanklike < 2 && c.harvester >= 1)
            want = "HTNK";
        else if (c.refinery > 0 && c.harvester < std::min(hcap, 2) &&
                 bot().tanks_peak >= tank_floor && tanklike >= tank_floor &&
                 !c.enemy_air && !bot().air_seen)
            // dune-2 round 2 queued this harvester at two Rhinos. It paused
            // at 68 beside an engineer, and the yard died at step 880 with
            // those two tanks. hail-2 round 2 did the same at progress 83.
            // hail-30 queued it the step the Rocketeers left sight, paused
            // at 61, and the replacement Rhino never started.
            want = "HARV";
        else if (!pipe_busy && tanklike < tank_floor && !banking &&
                 (bot().tanks_peak < tank_floor || credits >= price_of("HTNK")))
            // Once the army has been full, stop spending every ore dump on
            // the next Rhino. egypt-11 hit 10 tanks with 30-522 credits and
            // never again reached 2000, so the second refinery could not
            // start. Bank the dumps until it can.
            // hail-5 queued the seventh Rhino at 900 credits. A conscript
            // took 100, the tank paused at 87, and the army never got back
            // to six. After the floor has been reached once, pay the whole
            // tank up front.
            want = "HTNK";
        else if (c.refinery > 0 && c.harvester < hcap && c.combat_vehicle > 0 &&
                 tanklike >= tank_floor && !c.enemy_air && !bot().air_seen)
            want = "HARV";
        else if (!pipe_busy && c.enemy_air && c.flak_track < 2 && c.rhino >= 2 &&
                 tanklike >= 2 && credits >= price_of("HTK"))
            // A second track only after the line is already covered. The
            // first one is queued above, even while a structure is building.
            want = "HTK";
        else if (!pipe_busy && c.flak_track < 1 && c.rhino >= 2 && !banking &&
                 c.refinery >= refinery_cap(c) && tanklike >= tank_floor)
            // egypt-12: the tenth Rhino completed with 22 credits, then the
            // factory bought HTK (600) and V3 (800) and the bank fell back
            // under 2000. Nothing but replacement Rhinos until the second
            // refinery is paid for. hail-3 still bought HTK the step the
            // sixth Rhino finished, at 900 credits, and it paused at 92.
            want = "HTK";
        else if (!pipe_busy && c.lab > 0 && c.apoc < 3 && credits >= 1750 &&
                 c.refinery >= refinery_cap(c))
            // banking stays true until the first Apocalypse exists, so the
            // old `&& !banking` here could never pass (egypt-20: 3470 credits,
            // APOC offered, nothing queued). The refinery check is the one
            // that still has to hold.
            // egypt-17 built the lab at step 1973 and then kept queuing
            // Rhinos: apoc was capped at rhino/4, and the banking guard was
            // still tied to the refinery count. Apocalypses walked through
            // the Rhino line. Prefer them once the army and the refineries
            // are both up.
            want = "APOC";
        else if (!pipe_busy && c.rhino >= 6 && c.v3 < 2 && credits >= 1200 && !banking &&
                 tanklike >= column)
            want = "V3";
        else if (!pipe_busy && !banking && !structure_building &&
                 (bot().tanks_peak < tank_floor || credits >= price_of("HTNK") + 100))
            // The floor check above goes false the moment one Rhino dies
            // (tanklike includes the one already in the pipe), and this
            // fallback then queued the next HTNK at 81 progress (egypt-13
            // step 1250, 275 credits). hail-7: banking was already true at
            // six Rhinos, so the priced floor branch never ran and this
            // fallback queued HTNK at 900. After the floor, pay the whole
            // tank first. While the second refinery is unpaid,
            // the factory builds nothing. The same freeze applies to any
            // structure already on the pad: egypt-15's lab paused at 50 and
            // the replacement Rhino could not start.
            want = "HTNK";
        if (!want.empty() && afford(credits, want, want == "HARV" ? 200 : 0))
            emit_produce("vehicle", want);
    }

    // Infantry. One engineer and a thin screen before the war factory; the
    // rest of the bank stays for the factory and the first extra harvester.
    if (!book.lane_used("infantry") && c.barracks > 0 && !low_power) {
        std::string_view want;
        // Barracks queue completions keep debiting after the order is issued.
        // Until a Rhino exists, keep a single conscript in the pipe so the
        // war factory and the first extra harvester can be paid.
        // hail-11 finished the second refinery at 700 credits with three
        // Rhinos left. The barracks then queued E2, SENGINEER and DOG on
        // three straight steps. The dog paused at 51 on 0 credits, and the
        // replacement Rhino paused at 94. While the tank line is short,
        // the barracks trains nothing.
        const int tank_floor = push_threshold(c);
        // Rhinos only. hail-51 had 17 Rhinos and one V3 at step 1828; this
        // count read 18, the barracks opened, and the push left one short.
        int field_tanks = 0;
        for (const Value& u : view["units"].array()) {
            if (is_rhino(u["type"].string())) ++field_tanks;
        }
        // hail-13 reached six Rhinos with 1400 credits, then trained five
        // conscripts down to 400. The second refinery needs 2000 and never
        // started. Until that refinery is paid for, the screen stays the
        // single conscript trained before the factory.
        const bool saving = c.refinery < refinery_cap(c);
        // Radar, the engineer and the dog drain the bank the step the second
        // refinery finishes. hail-19 queued NARADR + SENGINEER + HARV at
        // 1232 credits while two Rocketeers were on the yard, and all three
        // paused at 8 credits. A replacement Rhino never started. Stay broke
        // while air is visible or the yard itself is in contact.
        const bool contact_home = c.enemy_air || bot().air_seen || c.enemy_near_base > 0;
        const bool broke = c.war == 0 || c.combat_vehicle == 0 || credits < 500 ||
                           structure_building || field_tanks < 18 || saving ||
                           contact_home;
        const int early_cap = broke ? 1 : 6;
        const bool oil = !view["neutralBuildings"].array().empty();
        const int reserve = c.war == 0 ? 2200 : (c.harvester < harvester_cap(c) ? 1500 : 0);
        const bool inf_pipe = [&] {
            for (const Value& p : prod) {
                if (p["category"].string() != "infantry") continue;
                if (p["state"].string() == "queued") return true;
                if (!p["type"].string().empty() && p["state"].string() != "ready") return true;
            }
            return false;
        }();
        // Desolators and flak troopers queued beside the second Rhino froze
        // the bank: egypt round 1 sat at 10 credits with HTNK paused at 87
        // and DESO paused at 59 until the base died. Tanks replace losses;
        // infantry stays a screen of conscripts, one dog, and one engineer.
        if (broke && inf_pipe) want = {};
        else if (c.engineer < 1 && oil && credits >= 500 && !broke &&
                 c.refinery >= refinery_cap(c))
            // dune-2 round 2 trained SENGINEER beside the second harvester
            // while only two Rhinos existed. hail-3 trained it the step the
            // sixth Rhino finished, and it paused at 85 on 0 credits.
            want = "SENGINEER";
        else if (c.dog < (c.enemy_engineer || c.enemy_infantry >= 4 ? 2 : 1) && c.conscript >= 2 &&
                 credits >= 300 && !broke && c.refinery >= refinery_cap(c))
            want = "DOG";
        else if (c.conscript < early_cap && credits - 100 >= reserve && credits >= 400) want = "E2";
        else if (c.flakt < (c.enemy_air ? 2 : 0) && credits >= 2500 && c.combat_vehicle >= 4)
            want = "FLAKT";
        else if (!broke && c.conscript < early_cap + 2 && credits >= 2500 && c.combat_vehicle >= 4)
            want = "E2";
        if (!want.empty() && queue_open(prod, want) && !(broke && inf_pipe)) {
            if (!emit_produce("infantry", want) && want != "E2" && !broke &&
                queue_open(prod, "E2") && credits - 100 >= reserve)
                emit_produce("infantry", "E2");
        }
    }

    if (!book.lane_used("aircraft") && c.lab > 0 && !low_power && c.kirov < 2 &&
        credits >= 4000 && c.combat_vehicle >= 6 && queue_open(prod, "ZEP")) {
        emit_produce("aircraft", "ZEP");
    }
}

// ---------------------------------------------------------------------------
// Placement. Candidates are engine-validated cells; we only rank them.
// ---------------------------------------------------------------------------

int place_score(const Value& act, const Census& c) {
    const auto type = act["type"].string();
    const int x = static_cast<int>(act["x"].integer(-1));
    const int y = static_cast<int>(act["y"].integer(-1));
    if (x < 0 || y < 0) return -1'000'000;
    const int fp = footprint(type);
    int ore_cells = 0;
    for (int dy = 0; dy < fp; ++dy)
        for (int dx = 0; dx < fp; ++dx)
            if (cell_is_ore(x + dx, y + dy)) ++ore_cells;
    const int bx = bot().base_x < 0 ? x : bot().base_x;
    const int by = bot().base_y < 0 ? y : bot().base_y;
    const int ex = bot().enemy_x < 0 ? bot().rally_x : bot().enemy_x;
    const int ey = bot().enemy_y < 0 ? bot().rally_y : bot().enemy_y;
    const int db = chebyshev(x, y, bx, by);
    const int de = chebyshev(x, y, ex, ey);
    const int db0 = chebyshev(bx, by, ex, ey);
    // Positive when this cell is closer to the enemy than the conyard is.
    const int forward = db0 - de;

    int score = 1000 - ore_cells * 400;
    if (is_refinery(type)) {
        const Cell ore = nearest_ore(x, y);
        const int d_ore = ore.x < 0 ? 40 : chebyshev(x, y, ore.x, ore.y);
        score += 600 - d_ore * 25;
        score -= std::abs(db - 6) * 8;
        if (forward > 8) score -= forward * 6;  // keep the refinery behind the line
    } else if (is_power(type) || is_radar(type) || is_battle_lab(type) || is_nuke(type) || is_iron(type)) {
        score += -forward * 4;
        score -= std::abs(db - 5) * 6;
    } else if (is_tesla(type) || (is_flak(type) && !is_flak_trooper(type))) {
        score += forward * 6;
        const int want = (bot().map == MapId::Hail) ? 7 : 9;
        score -= std::abs(db - want) * 10;
        // Spread defenses rather than stacking them.
        score += c.tesla * 3;
    } else if (is_war_factory(type) || is_barracks(type) || is_depot(type)) {
        score -= std::abs(db - 5) * 8;
        if (forward < -6) score -= 30;
    } else {
        score -= std::abs(db - 4) * 5;
    }
    // Slight deterministic jitter so two equal cells do not flicker.
    score -= (x * 3 + y) % 7;
    return score;
}

void place_buildings(Book& book, const std::vector<Value>& actions, const Census& c) {
    std::vector<const Value*> best_of_type;
    std::vector<std::string> seen_type;
    for (const Value& act : actions) {
        if (act["kind"].string() != "place") continue;
        const std::string type{act["type"].string()};
        if (is_wall(type)) continue;
        bool seen = false;
        for (const std::string& s : seen_type)
            if (s == type) { seen = true; break; }
        if (seen) continue;
        const Value* best = nullptr;
        int best_s = -1'000'000;
        for (const Value& other : actions) {
            if (other["kind"].string() != "place") continue;
            if (other["type"].string() != type) continue;
            const int s = place_score(other, c);
            if (s > best_s) {
                best_s = s;
                best = &other;
            }
        }
        if (best && best_s > -100000) {
            seen_type.push_back(type);
            best_of_type.push_back(best);
        }
    }
    // Place the most important ready structure first. One per type.
    std::sort(best_of_type.begin(), best_of_type.end(), [](const Value* a, const Value* b) {
        auto rank = [](std::string_view t) {
            if (is_power(t)) return 0;
            if (is_refinery(t)) return 1;
            if (is_barracks(t)) return 2;
            if (is_war_factory(t)) return 3;
            if (is_tesla(t)) return 4;
            if (is_radar(t)) return 5;
            return 6;
        };
        return rank(a->operator[]("type").string()) < rank(b->operator[]("type").string());
    });
    int placed = 0;
    for (const Value* act : best_of_type) {
        if (placed >= 3) break;
        if (book.push_action(*act, nullptr, nullptr)) ++placed;
    }
}

// ---------------------------------------------------------------------------
// Unit tracking. Reissuing march every tick makes units stutter.
// ---------------------------------------------------------------------------

Track* find_track(std::string_view type, int x, int y) {
    Track* best = nullptr;
    int best_d = 8 * 8;
    for (Track& t : bot().tracks) {
        if (t.type != type) continue;
        const int d = dist2(t.x, t.y, x, y);
        if (d < best_d) {
            best_d = d;
            best = &t;
        }
    }
    return best;
}

void sync_tracks(const std::vector<Value>& units) {
    std::vector<Track> next;
    next.reserve(units.size());
    std::vector<char> used(bot().tracks.size(), 0);
    for (const Value& u : units) {
        const int x = static_cast<int>(u["x"].integer(0));
        const int y = static_cast<int>(u["y"].integer(0));
        const std::string type{u["type"].string()};
        int best = -1;
        int best_d = 10 * 10;
        for (size_t i = 0; i < bot().tracks.size(); ++i) {
            if (used[i]) continue;
            if (bot().tracks[i].type != type) continue;
            const int d = dist2(bot().tracks[i].x, bot().tracks[i].y, x, y);
            if (d < best_d) {
                best_d = d;
                best = static_cast<int>(i);
            }
        }
        Track t;
        t.type = type;
        t.x = x;
        t.y = y;
        t.cargo = static_cast<int>(u["cargo"].integer(-1));
        t.born_x = x;
        t.born_y = y;
        if (best >= 0) {
            used[best] = 1;
            const Track& old = bot().tracks[best];
            t.born_x = old.born_x;
            t.born_y = old.born_y;
            t.tx = old.tx;
            t.ty = old.ty;
            t.last_order = old.last_order;
            const bool moved = dist2(old.x, old.y, x, y) >= 1;
            const bool cargo_changed = t.cargo != old.cargo && old.cargo >= 0 && t.cargo >= 0;
            // A fresh order that does not move the unit still counts as stuck.
            // Harvesters were clearing this by re-marching the same dock.
            if (!moved && !cargo_changed) t.stuck = old.stuck + 1;
            else t.stuck = 0;
        }
        next.push_back(std::move(t));
    }
    bot().tracks.swap(next);
}

void mark_order(std::string_view type, int x, int y, int tx, int ty) {
    if (Track* t = find_track(type, x, y)) {
        t->tx = tx;
        t->ty = ty;
        t->last_order = bot().tick;
        t->stuck = 0;
    }
}

bool recently_ordered(std::string_view type, int x, int y, int tx, int ty, int window) {
    const Track* t = find_track(type, x, y);
    if (!t) return false;
    if (t->stuck >= 4) return false;
    if (bot().tick - t->last_order > window) return false;
    if (t->tx < 0) return false;
    return chebyshev(t->tx, t->ty, tx, ty) <= 12;
}

// ---------------------------------------------------------------------------
// Combat target scoring
// ---------------------------------------------------------------------------

int target_score(const Value& e, int ux, int uy) {
    const auto type = e["type"].string();
    const auto cat = e["category"].string();
    const int x = static_cast<int>(e["x"].integer(0));
    const int y = static_cast<int>(e["y"].integer(0));
    const int health = static_cast<int>(e["health"].integer(100));
    int score = 40;
    if (cat == "building") {
        if (is_conyard(type)) score = 1000;
        else if (is_war_factory(type) || is_refinery(type)) score = 460;
        else if (is_power(type)) score = 280;
        else if (is_barracks(type) || is_radar(type) || is_battle_lab(type)) score = 240;
        else if (is_tesla(type) || is_flak(type)) score = 220;
        else score = 160;
    } else if (is_harvester(type)) score = 200;
    else if (is_mcv(type)) score = 180;
    else if (cat == "aircraft") score = 140;
    else if (cat == "vehicle") score = 90;
    else if (cat == "infantry") score = is_engineer(type) ? 70 : 35;
    score += (100 - health) / 5;
    const int d = chebyshev(ux, uy, x, y);
    score -= d;
    if (bot().base_x >= 0 && cat != "building" &&
        dist2(x, y, bot().base_x, bot().base_y) <= 16 * 16)
        score += 80;
    return score;
}

const Value* enemy_by_id(const std::vector<Value>& enemies, std::string_view id) {
    for (const Value& e : enemies)
        if (e["id"].string() == id) return &e;
    return nullptr;
}

// Issue at most one order for this combat unit.
bool order_combat(Book& book, const Value& unit, const Value& view, const Census& c,
                  bool pushing, bool garrison) {
    const auto id = unit["id"].string();
    if (book.actor_used(id)) return false;
    const auto type = unit["type"].string();
    const auto cat = unit["category"].string();
    const int x = static_cast<int>(unit["x"].integer(0));
    const int y = static_cast<int>(unit["y"].integer(0));
    const int health = static_cast<int>(unit["health"].integer(100));
    const auto& actions = view["actions"].array();
    const auto& enemies = view["enemies"].array();

    // Hurt vehicles fall back to the depot only when the base is quiet.
    if (cat == "vehicle" && health <= 25 && c.depot > 0 && c.enemy_near_base == 0 &&
        has_cap(unit, "move")) {
        const int hx = bot().base_x < 0 ? x : bot().base_x;
        const int hy = bot().base_y < 0 ? y : bot().base_y;
        if (chebyshev(x, y, hx, hy) > 6 && !recently_ordered(type, x, y, hx, hy, 12)) {
            if (const Value* act = nearest_enumerated(view, id, "move", hx, hy)) {
                if (book.push_action(*act)) {
                    mark_order(type, x, y, hx, hy);
                    return true;
                }
            }
        }
    }

    // Prefer an enumerated attack whose target scores well. Focus fire by
    // letting every unit pick the global best target it can actually shoot.
    const Value* global = nullptr;
    int global_s = -1'000'000;
    for (const Value& e : enemies) {
        const int s = target_score(e, x, y);
        if (s > global_s) {
            global_s = s;
            global = &e;
        }
    }
    const Value* chosen_act = nullptr;
    int chosen_s = -1'000'000;
    for (const Value& act : actions) {
        if (act["kind"].string() != "attack") continue;
        if (act["unit"].string() != id) continue;
        const Value* e = enemy_by_id(enemies, act["target"].string());
        if (!e) continue;
        int s = target_score(*e, x, y);
        if (global && e->operator[]("id").string() == global->operator[]("id").string()) s += 25;
        if (s > chosen_s) {
            chosen_s = s;
            chosen_act = &act;
        }
    }
    const bool contact = chosen_act && chosen_s >= 20;
    // attack, attack_move_target, and guard all walk onto a target.
    // hail-20's enumerated attack sent a Rhino from y 64 onto a Grizzly at
    // (82, 68). hail-29 admitted r:748:guard:u17 and the flak track followed
    // the Rocketeer from the yard out to (100, 74), where it died. While
    // staging, issue no fire order at all. The weapon still acquires on
    // its own, and the stage recall below brings a unit back once it
    // leaves the leash. Pushing still uses the enumerated attack.
    // A garrison tank shares the push flag and must not take this shot.
    // hail-40's oldest eight walked from the yard to (82, 93) behind the
    // column, because this branch returned before the stage leash.
    // hail-42's column fired 912 shots at Grizzlies and stalled on the road.
    // hail-43 ignored the Grizzlies and still died: the closest tank sat at
    // chebyshev 4 of GAREFN from step 4100 to 4150, shooting, while the rest
    // stacked up behind it and never reached the building. An enumerated
    // attack holds the tank where it stands. Take it only once the tank is
    // already inside the weapon; anything farther keeps the attack_march.
    if (contact && pushing && !garrison && chosen_s >= 60) {
        const Value* te = enemy_by_id(enemies, (*chosen_act)["target"].string());
        if (te && te->operator[]("category").string() == "building") {
            const int td = chebyshev(x, y, static_cast<int>((*te)["x"].integer(x)),
                                     static_cast<int>((*te)["y"].integer(y)));
            if (td <= 2 && book.push_action(*chosen_act)) {
                mark_order(type, x, y, static_cast<int>((*te)["x"].integer(x)),
                           static_cast<int>((*te)["y"].integer(y)));
                return true;
            }
        }
    }
    // Dogs stay home and bite engineers. Desolators walk with the army but
    // should not be the first unit through a tesla.
    if (is_dog(type)) {
        if (contact && book.push_action(*chosen_act)) return true;
        return false;
    }

    if (!pushing || garrison) {
        // Stage in front of the base, toward the enemy, until the army is large.
        // A garrison tank stays on this leash even while the rest push.
        // hail-10 sent every Rhino at the mirrored spawn the step the ring
        // went quiet, and the next wave killed them on the road.
        const int bx = bot().base_x < 0 ? x : bot().base_x;
        const int by = bot().base_y < 0 ? y : bot().base_y;
        const int ex = bot().enemy_x < 0 ? bot().rally_x : bot().enemy_x;
        const int ey = bot().enemy_y < 0 ? bot().rally_y : bot().enemy_y;
        // 14 put the rally on the enemy's approach and the tanks chased
        // single targets out to distance 30 (egypt-3, six Rhinos dead by
        // step 770, yard lost at 1191). Sit on the base edge instead.
        // 6 still stood in Grizzly range. hail-15 held six Rhinos at
        // (83-90, 70-78), about 12 cells from the yard, and the wave killed
        // five of them between steps 815 and 853. The refineries died in
        // the same pass. A point 2 cells out stays inside the base footprint.
        const int stage_d = 2;
        const double len = std::hypot(static_cast<double>(ex - bx), static_cast<double>(ey - by));
        int sx = bx;
        int sy = by;
        if (len > 1.0) {
            sx = clamp_cell(bx + static_cast<int>(std::lround((ex - bx) * stage_d / len)));
            sy = clamp_cell(by + static_cast<int>(std::lround((ey - by) * stage_d / len)));
        }
        // The north edge does not cover the factory. hail-32 parked every
        // tank at (86-88, 62-64); an ORCA at (98, 64) killed NAWEAP (93, 59)
        // by step 1320 and the barracks followed. hail-33's cover move had
        // no recall and u18 walked to (101, 72). The first flak track stands
        // on the factory cell. Anything past that post is ordered back.
        if (is_flak_track(type)) {
            // An order on the delivery step cancels the engine's exit walk.
            // hail-28 buried u17 that way. Wait until the cell is this
            // track's alone and has already been seen.
            int stacked = 0;
            for (const Value& u : view["units"].array()) {
                if (u["id"].string() == id) continue;
                if (static_cast<int>(u["x"].integer(-1)) == x &&
                    static_cast<int>(u["y"].integer(-1)) == y)
                    ++stacked;
            }
            // An order on the delivery cell cancels the engine's exit walk
            // (hail-28). Distance from the factory anchor is not that cell:
            // hail-35 left u17 unordered at (91, 57) because that cell is
            // also two steps from the anchor. Wait only while the track is
            // still on the cell it was born on.
            const Track* born = find_track(type, x, y);
            const bool on_birth = born && x == born->born_x && y == born->born_y;
            if (stacked > 0 || on_birth) return false;
            int post_x = -1, post_y = -1;
            int flak_rank = 0;
            for (const Value& u : view["units"].array()) {
                if (!is_flak_track(u["type"].string())) continue;
                if (u["id"].string() == id) break;
                ++flak_rank;
            }
            if (flak_rank == 0) {
                for (const Value& bld : view["buildings"].array()) {
                    if (!is_war_factory(bld["type"].string())) continue;
                    // The anchor is the northwest corner of a 4x4. hail-36
                    // left u17 at (91, 57), two cells from that corner, and
                    // a leash of 2 called it posted. The ORCA that kills the
                    // factory sits at the southeast corner. Stand one cell
                    // south of the footprint.
                    post_x = static_cast<int>(bld["x"].integer(-1)) + 2;
                    post_y = static_cast<int>(bld["y"].integer(-1)) + 4;
                    break;
                }
            }
            const int px = post_x >= 0 ? post_x : sx;
            const int py = post_y >= 0 ? post_y : sy;
            if (chebyshev(x, y, px, py) <= 1) return false;
            if (recently_ordered(type, x, y, px, py, 4)) return false;
            if (const Value* act = nearest_enumerated(view, id, "move", px, py)) {
                const int ax = static_cast<int>((*act)["x"].integer(px));
                const int ay = static_cast<int>((*act)["y"].integer(py));
                if (chebyshev(ax, ay, px, py) < chebyshev(x, y, px, py) && book.push_action(*act)) {
                    mark_order(type, x, y, px, py);
                    return true;
                }
            }
            return false;
        }
        const int home_leash = 6;
        if (chebyshev(x, y, sx, sy) <= home_leash) return false;
        // The factory delivers onto one cell. hail-28: u10 and u17 sat at
        // (95, 60) for the whole match under admitted attack_march, move
        // (90, 65), and scatter. u11 and u18, born onto that same cell and
        // given no order on the birth step, walked one cell on their own
        // and then took a move. An order on the delivery step cancels the
        // engine's exit walk. Leave the cell alone until this unit is the
        // only one on it and has already been seen there.
        int stacked = 0;
        for (const Value& u : view["units"].array()) {
            if (u["id"].string() == id) continue;
            if (static_cast<int>(u["x"].integer(-1)) == x &&
                static_cast<int>(u["y"].integer(-1)) == y)
                ++stacked;
        }
        const Track* here = find_track(type, x, y);
        const bool fresh_cell = !here || here->last_order < 0;
        if (stacked > 0 || fresh_cell) return false;
        // Still on the delivery cell after a quiet step. attack_march at
        // the stage point sits inside the conyard and was admitted for u10
        // from step 266 without the tank ever leaving (hail-27). A short
        // enumerated move is the order that walks a unit already off the
        // exit animation. Closest-to-stage from (95, 60) is (90, 65); hail-23
        // admitted that and the cell did not change, so require one step.
        bool on_exit = false;
        for (const Value& bld : view["buildings"].array()) {
            if (!is_war_factory(bld["type"].string())) continue;
            const int fx = static_cast<int>(bld["x"].integer(-1));
            const int fy = static_cast<int>(bld["y"].integer(-1));
            if (chebyshev(x, y, fx, fy) <= 2) on_exit = true;
        }
        if (on_exit || is_flak_track(type)) {
            if (recently_ordered(type, x, y, sx, sy, 4)) return false;
            if (const Value* act = nearest_enumerated(view, id, "move", x, y)) {
                const int ax = static_cast<int>((*act)["x"].integer(x));
                const int ay = static_cast<int>((*act)["y"].integer(y));
                if (chebyshev(ax, ay, x, y) <= 3 && book.push_action(*act)) {
                    mark_order(type, x, y, ax, ay);
                    return true;
                }
            }
            return false;
        }
        // A tank that chased a shot sits 20 cells out. The old 18-step gap
        // re-issued the chase before the recall (hail-12 u13, ordered home
        // at step 518 and dead at 527). Recall as soon as the tank is
        // outside the stage; only throttle units that are already close.
        const int recall_gap = chebyshev(x, y, sx, sy) > 10 ? 2 : 18;
        if (recently_ordered(type, x, y, sx, sy, recall_gap)) return false;
        if (has_cap(unit, "attack_march")) {
            if (book.push_request(req_cell("attack_march", id, sx, sy), id, {})) {
                mark_order(type, x, y, sx, sy);
                return true;
            }
        }
        if (has_cap(unit, "march") && !has_cap(unit, "attack_move")) {
            if (book.push_request(req_cell("march", id, sx, sy), id, {})) {
                mark_order(type, x, y, sx, sy);
                return true;
            }
        }
        const char* kind = has_cap(unit, "attack_move") ? "attack_move" : (has_cap(unit, "move") ? "move" : nullptr);
        if (!kind) return false;
        if (const Value* act = nearest_enumerated(view, id, kind, sx, sy)) {
            if (book.push_action(*act)) {
                mark_order(type, x, y, sx, sy);
                return true;
            }
        }
        return false;
    }

    const int gx = bot().enemy_x < 0 ? bot().rally_x : bot().enemy_x;
    const int gy = bot().enemy_y < 0 ? bot().rally_y : bot().enemy_y;
    // hail-45 ordered u86 and u88 to (79, 102) on the step they appeared at
    // (95, 60). Both were still there at step 5850. An attack_march on the
    // delivery cell cancels the engine's exit walk, same as the opening
    // stall. A pusher still on its birth cell takes the short move first.
    {
        const Track* born = find_track(type, x, y);
        const bool on_birth = born && born->born_x == x && born->born_y == y;
        if (on_birth) {
            if (const Value* act = nearest_enumerated(view, id, "move", gx, gy)) {
                const int ax = static_cast<int>((*act)["x"].integer(x));
                const int ay = static_cast<int>((*act)["y"].integer(y));
                if (chebyshev(ax, ay, x, y) <= 3 && book.push_action(*act)) {
                    mark_order(type, x, y, ax, ay);
                    return true;
                }
            }
            return false;
        }
    }
    if (recently_ordered(type, x, y, gx, gy, 24) && chebyshev(x, y, gx, gy) > 8) return false;
    if (has_cap(unit, "attack_march")) {
        if (book.push_request(req_cell("attack_march", id, gx, gy), id, {})) {
            mark_order(type, x, y, gx, gy);
            return true;
        }
    }
    if (has_cap(unit, "attack_move")) {
        if (const Value* act = nearest_enumerated(view, id, "attack_move", gx, gy)) {
            if (book.push_action(*act)) {
                mark_order(type, x, y, gx, gy);
                return true;
            }
        }
    }
    if (contact && book.push_action(*chosen_act)) return true;
    return false;
}

// ---------------------------------------------------------------------------
// Harvesters, engineers, base micro
// ---------------------------------------------------------------------------

bool order_harvester(Book& book, const Value& unit, const Value& view) {
    const auto id = unit["id"].string();
    if (book.actor_used(id)) return false;
    const int x = static_cast<int>(unit["x"].integer(0));
    const int y = static_cast<int>(unit["y"].integer(0));
    const int cargo = static_cast<int>(unit["cargo"].integer(0));
    const auto type = unit["type"].string();
    const auto& actions = view["actions"].array();

    // The factory delivers onto one cell. hail-37: u16 sat at (95, 60) with
    // cargo 0 from step 1200 through the wipe, and credits froze at 237.
    // An order on the birth step cancels the engine's exit walk (the same
    // stall that pinned u10). Leave the cell alone until this unit is the
    // only one on it and has already been seen off that cell.
    {
        int stacked = 0;
        for (const Value& u : view["units"].array()) {
            if (u["id"].string() == id) continue;
            if (static_cast<int>(u["x"].integer(-1)) == x &&
                static_cast<int>(u["y"].integer(-1)) == y)
                ++stacked;
        }
        const Track* born = find_track(type, x, y);
        const bool on_birth = !born || (x == born->born_x && y == born->born_y);
        if (stacked > 0 || on_birth) return false;
        bool on_exit = false;
        int fx = -1, fy = -1;
        for (const Value& bld : view["buildings"].array()) {
            if (!is_war_factory(bld["type"].string())) continue;
            fx = static_cast<int>(bld["x"].integer(-1));
            fy = static_cast<int>(bld["y"].integer(-1));
            if (chebyshev(x, y, fx, fy) <= 2) on_exit = true;
            break;
        }
        if (on_exit && cargo < 14) {
            // Still beside the footprint after the quiet step. A march to
            // ore was admitted for this cell in hail-36 and the harvester
            // did not leave. One enumerated step toward the nearest ore,
            // and only if that step is closer than where it stands.
            const Cell ore = nearest_ore(x, y);
            const int gx = ore.x >= 0 ? ore.x : bot().base_x;
            const int gy = ore.y >= 0 ? ore.y : bot().base_y;
            if (recently_ordered(type, x, y, gx, gy, 4)) return false;
            if (const Value* act = nearest_enumerated(view, id, "move", gx, gy)) {
                const int ax = static_cast<int>((*act)["x"].integer(x));
                const int ay = static_cast<int>((*act)["y"].integer(y));
                if (chebyshev(ax, ay, gx, gy) < chebyshev(x, y, gx, gy) &&
                    book.push_action(*act)) {
                    mark_order(type, x, y, gx, gy);
                    return true;
                }
            }
            return false;
        }
    }

    // Threat: an enemy combatant in contact. Range 8 made a dog on the
    // approach path abort every gather (dune-sw-2, cargo stuck at 12).
    // A dog has to be on top of the miner; vehicles and infantry at 4.
    bool threatened = false;
    for (const Value& e : view["enemies"].array()) {
        if (e["category"].string() == "building") continue;
        if (is_harvester(e["type"].string())) continue;
        const auto et = e["type"].string();
        const int reach = (et == "DOG" || et == "ADOG") ? 1 : 4;
        const int d = dist2(x, y, static_cast<int>(e["x"].integer(0)), static_cast<int>(e["y"].integer(0)));
        if (d <= reach * reach) {
            threatened = true;
            break;
        }
    }

    int rx = bot().base_x;
    int ry = bot().base_y;
    int best_ref = 2'000'000'000;
    for (const Value& bld : view["buildings"].array()) {
        if (!is_refinery(bld["type"].string())) continue;
        const int d = dist2(x, y, static_cast<int>(bld["x"].integer(0)), static_cast<int>(bld["y"].integer(0)));
        if (d < best_ref) {
            best_ref = d;
            rx = static_cast<int>(bld["x"].integer(0));
            ry = static_cast<int>(bld["y"].integer(0));
        }
    }

    // VERA cargo is ore bales, not the classic 20-unit hopper. A harvester
    // that is still on ore keeps being offered harvest until about 40 bales,
    // and it only drives home once we stop reissuing harvest. 14 is a full
    // profitable load. A move cancels that return, threatened or not
    // (dune-sw-1: step_toward retargeted every decision and cargo stayed 40).
    // A full harvester gets no order unless the engine lists enter.
    const bool full = cargo >= 14;
    if (full || threatened) {
        std::string ref_id;
        for (const Value& bld : view["buildings"].array()) {
            if (!is_refinery(bld["type"].string())) continue;
            if (static_cast<int>(bld["x"].integer(-1)) != rx) continue;
            if (static_cast<int>(bld["y"].integer(-1)) != ry) continue;
            ref_id = std::string(bld["id"].string());
            break;
        }
        if (const Value* enter = enter_refinery(view, id, ref_id)) {
            if (book.push_action(*enter)) {
                mark_order(type, x, y, rx, ry);
                return true;
            }
        }
        if (full) return false;
        // Not full and under fire: one step toward the refinery face.
        // Never onto the foundation. A full hopper must not reach this.
        if (threatened && has_cap(unit, "move") && rx >= 0) {
            int fp = 4;
            for (const Value& bld : view["buildings"].array()) {
                if (!is_refinery(bld["type"].string())) continue;
                if (static_cast<int>(bld["x"].integer(-1)) != rx) continue;
                if (static_cast<int>(bld["y"].integer(-1)) != ry) continue;
                fp = footprint(bld["type"].string());
                break;
            }
            if (const Value* act = step_toward(view, id, rx - 1, ry + fp / 2, rx, ry, fp)) {
                const int ax = static_cast<int>((*act)["x"].integer(-1));
                const int ay = static_cast<int>((*act)["y"].integer(-1));
                if ((ax != x || ay != y) && book.push_action(*act)) {
                    mark_order(type, x, y, ax, ay);
                    return true;
                }
            }
        }
        return false;
    }

    // Already standing on ore: a new harvest onto a neighbor cancels the
    // gather timer. Hail did this for four minutes and cargo stayed 0.
    // Sit until cargo rises, or until the same cell has been dead long enough
    // that the ore is gone. Dune filled under "no order" the same way.
    const Track* here = find_track(type, x, y);
    const bool on_ore = cell_is_ore(x, y);
    if (on_ore && here && here->cargo >= 0 && cargo > here->cargo) return false;
    if (on_ore && here && here->stuck < 24 && cargo == here->cargo) return false;

    // Prefer an enumerated harvest. Own cell first; a neighbor only when the
    // cell under the unit has already failed to pay.
    const Value* harvest = nullptr;
    int harvest_key = 2'000'000'000;
    for (const Value& act : actions) {
        if (act["kind"].string() != "harvest") continue;
        if (act["unit"].string() != id) continue;
        const int hx = static_cast<int>(act["x"].integer(-1));
        const int hy = static_cast<int>(act["y"].integer(-1));
        if (on_ore && (hx != x || hy != y) && here && here->stuck < 24) continue;
        int key = dist2(x, y, hx, hy);
        if (hx == x && hy == y) key -= 1000;
        if (cell_is_ore(hx, hy) && ground_at(hx, hy) == 3) key -= 20;
        if (key < harvest_key) {
            harvest_key = key;
            harvest = &act;
        }
    }
    if (harvest && !recently_ordered(type, x, y,
                                     static_cast<int>((*harvest)["x"].integer(0)),
                                     static_cast<int>((*harvest)["y"].integer(0)), 8)) {
        if (book.push_action(*harvest)) {
            mark_order(type, x, y, static_cast<int>((*harvest)["x"].integer(0)),
                       static_cast<int>((*harvest)["y"].integer(0)));
            return true;
        }
    }
    if (harvest) return false;
    if (on_ore) return false;

    const Cell ore = nearest_ore(x, y);
    if (ore.x >= 0 && chebyshev(x, y, ore.x, ore.y) > 2) {
        if (recently_ordered(type, x, y, ore.x, ore.y, 12)) return false;
        if (has_cap(unit, "march")) {
            if (book.push_request(req_cell("march", id, ore.x, ore.y), id, {})) {
                mark_order(type, x, y, ore.x, ore.y);
                return true;
            }
        } else if (const Value* act = nearest_enumerated(view, id, "move", ore.x, ore.y)) {
            if (book.push_action(*act)) {
                mark_order(type, x, y, ore.x, ore.y);
                return true;
            }
        }
    }
    return false;
}

bool order_engineer(Book& book, const Value& unit, const Value& view) {
    const auto id = unit["id"].string();
    if (book.actor_used(id)) return false;
    const int x = static_cast<int>(unit["x"].integer(0));
    const int y = static_cast<int>(unit["y"].integer(0));
    const auto& actions = view["actions"].array();

    auto enemy_near = [&](int cx, int cy, int r) {
        for (const Value& e : view["enemies"].array()) {
            if (e["category"].string() == "building") continue;
            if (dist2(cx, cy, static_cast<int>(e["x"].integer(0)), static_cast<int>(e["y"].integer(0))) <= r * r)
                return true;
        }
        return false;
    };

    const Value* capture = nullptr;
    int capture_s = -1'000'000;
    for (const Value& act : actions) {
        if (act["kind"].string() != "capture") continue;
        if (act["unit"].string() != id) continue;
        const Value* n = nullptr;
        for (const Value& bld : view["neutralBuildings"].array())
            if (bld["id"].string() == act["target"].string()) n = &bld;
        if (!n) continue;
        const int nx = static_cast<int>(n->operator[]("x").integer(0));
        const int ny = static_cast<int>(n->operator[]("y").integer(0));
        if (enemy_near(nx, ny, 6)) continue;
        int s = 100 - chebyshev(x, y, nx, ny);
        const auto nt = n->operator[]("type").string();
        if (contains(nt, "OILD") || contains(nt, "OIL")) s += 80;
        else if (contains(nt, "MACH") || contains(nt, "HOSP")) s += 30;
        if (s > capture_s) {
            capture_s = s;
            capture = &act;
        }
    }
    if (capture && book.push_action(*capture)) return true;

    // Walk toward the closest safe neutral if no capture candidate is in range.
    const Value* neutral = nullptr;
    int nd = 2'000'000'000;
    for (const Value& bld : view["neutralBuildings"].array()) {
        const int nx = static_cast<int>(bld["x"].integer(0));
        const int ny = static_cast<int>(bld["y"].integer(0));
        if (enemy_near(nx, ny, 6)) continue;
        const int d = dist2(x, y, nx, ny);
        int bonus = 0;
        const auto nt = bld["type"].string();
        if (contains(nt, "OILD") || contains(nt, "OIL")) bonus = 30 * 30;
        if (d - bonus < nd) {
            nd = d - bonus;
            neutral = &bld;
        }
    }
    if (neutral && has_cap(unit, "move")) {
        const int nx = static_cast<int>(neutral->operator[]("x").integer(0));
        const int ny = static_cast<int>(neutral->operator[]("y").integer(0));
        if (chebyshev(x, y, nx, ny) > 2 && !recently_ordered(unit["type"].string(), x, y, nx, ny, 12)) {
            if (has_cap(unit, "march")) {
                if (book.push_request(req_cell("march", id, nx, ny), id, {})) {
                    mark_order(unit["type"].string(), x, y, nx, ny);
                    return true;
                }
            } else if (const Value* act = nearest_enumerated(view, id, "move", nx, ny)) {
                if (book.push_action(*act)) {
                    mark_order(unit["type"].string(), x, y, nx, ny);
                    return true;
                }
            }
        }
    }
    return false;
}

void repair_buildings(Book& book, const Value& view) {
    const int credits = static_cast<int>(view["economy"]["credits"].integer(0));
    if (credits < 400) return;
    for (const Value& bld : view["buildings"].array()) {
        if (bld["health"].integer(100) >= 80) continue;
        if (bld["mode"].string() == "repair") continue;
        const auto id = bld["id"].string();
        for (const Value& act : view["actions"].array()) {
            if (act["kind"].string() != "repair") continue;
            if (act["unit"].string() != id) continue;
            book.push_action(act);
            break;
        }
    }
}

void set_rally(Book& book, const Value& view) {
    const int wars = count_owned(view["buildings"].array(), is_war_factory);
    if (wars <= 0) return;
    // Re-issue while two units share the factory exit. The first rally of
    // this match already pointed at the conyard, and a new distance only
    // applies to the next game unless the stuck cell forces a reset.
    // Re-issue only while two units share the factory exit. A parked army
    // stacks on the stage cells all match, and hail-39 treated that as the
    // exit: set_rally fired on 790 steps, one of them the step the column
    // tried to leave. The exit is the cell the factory delivers onto.
    if (wars == bot().rally_set_for) {
        int fx = -1, fy = -1;
        for (const Value& bld : view["buildings"].array()) {
            if (!is_war_factory(bld["type"].string())) continue;
            fx = static_cast<int>(bld["x"].integer(-1));
            fy = static_cast<int>(bld["y"].integer(-1));
            break;
        }
        int exit_stack = 0;
        if (fx >= 0) {
            for (const Value& a : view["units"].array()) {
                const int ax = static_cast<int>(a["x"].integer(-1));
                const int ay = static_cast<int>(a["y"].integer(-1));
                if (chebyshev(ax, ay, fx, fy) > 2) continue;
                int share = 0;
                for (const Value& b : view["units"].array())
                    if (static_cast<int>(b["x"].integer(-2)) == ax &&
                        static_cast<int>(b["y"].integer(-2)) == ay)
                        ++share;
                if (share > exit_stack) exit_stack = share;
            }
        }
        if (exit_stack < 2) return;
    }
    const int bx = bot().base_x;
    const int by = bot().base_y;
    if (bx < 0) return;
    const int ex = bot().enemy_x < 0 ? bot().rally_x : bot().enemy_x;
    const int ey = bot().enemy_y < 0 ? bot().rally_y : bot().enemy_y;
    const double len = std::hypot(static_cast<double>(ex - bx), static_cast<double>(ey - by));
    int sx = bx;
    int sy = by;
    if (len > 1.0) {
        // 8 landed the rally on the conyard itself. hail-21 through hail-26
        // delivered every vehicle onto (95, 60), the factory exit, and the
        // first flak track stayed buried under a Rhino and a harvester for
        // the rest of the match. Three cells out is open ground on hail.
        sx = clamp_cell(bx + static_cast<int>(std::lround((ex - bx) * 3.0 / len)));
        sy = clamp_cell(by + static_cast<int>(std::lround((ey - by) * 3.0 / len)));
    }
    // Rally must be a visible empty cell, not the footprint of a building.
    if (!cell_visible(view, sx, sy)) {
        bool found = false;
        for (int step = 8; step >= 1 && !found; --step) {
            const int vx = clamp_cell(bx + (sx - bx) * step / 8);
            const int vy = clamp_cell(by + (sy - by) * step / 8);
            if (!cell_visible(view, vx, vy)) continue;
            sx = vx;
            sy = vy;
            found = true;
        }
        if (!found) return;
    }
    for (const Value& bld : view["buildings"].array()) {
        if (!is_war_factory(bld["type"].string())) continue;
        if (!has_cap(bld, "set_rally")) continue;
        const auto id = bld["id"].string();
        if (book.push_request(req_cell("set_rally", id, sx, sy), id, {})) {
            bot().rally_set_for = wars;
            return;
        }
    }
}

void fire_superweapons(Book& book, const Value& view, const Census& c) {
    if (book.super_used) return;
    if (static_cast<long long>(book.orders.size()) >= book.cap) return;
    const auto& supers = view["superweapons"].array();
    if (supers.empty()) return;
    const int out = static_cast<int>(view["economy"]["powerOutput"].integer(0));
    const int drain = static_cast<int>(view["economy"]["powerDrain"].integer(0));
    if (out < drain + 50) return;

    // ForceShieldSpecial is the Soviet radar shield. egypt-sw-5 fired it at
    // the tank centroid (50, 79), a visible cell with a Rhino standing on it,
    // and the engine rejected the order (engine_validation) and forfeited.
    // The shield protects buildings. Aim at a visible owned building cell,
    // preferring the war factory and the conyard. No such cell means no shot.
    int sx = -1, sy = -1, srank = -1;
    for (const Value& bld : view["buildings"].array()) {
        const auto type = bld["type"].string();
        const int x = static_cast<int>(bld["x"].integer(-1));
        const int y = static_cast<int>(bld["y"].integer(-1));
        if (x < 0 || y < 0 || !cell_visible(view, x, y)) continue;
        int rank = 1;
        if (is_war_factory(type)) rank = 5;
        else if (is_conyard(type)) rank = 4;
        else if (is_iron(type) || is_nuke(type)) rank = 3;
        else if (is_refinery(type) || is_power(type)) rank = 2;
        if (rank > srank) {
            srank = rank;
            sx = x;
            sy = y;
        }
    }
    int nx = 0, ny = 0, nn = 0, nscore = 0;
    for (const Value& e : view["enemies"].array()) {
        if (e["category"].string() != "building") continue;
        const int x = static_cast<int>(e["x"].integer(0));
        const int y = static_cast<int>(e["y"].integer(0));
        int w = 1;
        if (is_conyard(e["type"].string())) w = 6;
        else if (is_war_factory(e["type"].string()) || is_refinery(e["type"].string())) w = 3;
        nx += x * w;
        ny += y * w;
        nscore += w;
        ++nn;
    }

    for (const Value& sw : supers) {
        const auto type = sw["type"].string();
        const auto mode = sw["target"].string();
        // ForceShieldSpecial is the radar shield and only accepts a building
        // cell. A real iron-curtain id has never been listed; keep matching
        // it, and aim that one at the same owned building until one appears.
        const bool shield = contains(type, "Force") || contains(type, "Shield");
        const bool curtain = contains(type, "Iron") || contains(type, "IRON") || contains(type, "Curtain") ||
                             shield;
        const bool nuke = contains(type, "Nuke") || contains(type, "NUKE") || contains(type, "Misl");
        const bool spy = contains(type, "Spy");
        if (spy) continue;
        if (mode == "none") {
            if (book.push_request("r:" + std::to_string(bot().tick) + ":superweapon:" + std::string(type), {}, {})) {
                book.super_used = true;
                return;
            }
        }
        if (mode != "cell") continue;
        if (curtain && sx >= 0) {
            if (book.push_request(req_super(type, sx, sy), {}, {})) {
                book.super_used = true;
                return;
            }
        }
        if (nuke && nn >= 2 && nscore >= 4 && c.combat >= 4 &&
            cell_visible(view, nx / nscore, ny / nscore)) {
            if (book.push_request(req_super(type, nx / nscore, ny / nscore), {}, {})) {
                book.super_used = true;
                return;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Opening units (unitCount 10) before the MCV deploys. They used to
// attack_march the enemy spawn on tick 0 (ice: r:0:attack_march:u2:146:76).
// That order sticks: the same Rhino sat on the stage point until the factory
// finished, then resumed the march and died at the enemy spawn. Hold still
// until a conyard exists; order_combat stages them after that.
bool order_scout(Book& book, const Value& unit, const Value& view) {
    (void)book;
    (void)unit;
    (void)view;
    return false;
}

// ---------------------------------------------------------------------------
// Decision
// ---------------------------------------------------------------------------

std::vector<std::string> decide(const Value& view, const ra_arena::TerrainGrid& ground_now) {
    Bot& b = bot();
    b.tick = static_cast<int>(view["tick"].integer(0));
    if (!view["rally"].array().empty()) {
        b.rally_x = static_cast<int>(view["rally"][0].integer(b.rally_x));
        b.rally_y = static_cast<int>(view["rally"][1].integer(b.rally_y));
    }
    if (!b.booted) {
        b.map = infer_map(b.rally_x, b.rally_y);
        b.booted = true;
    }
    if (!view["economy"].is_null())
        b.credits_seen = static_cast<int>(view["economy"]["credits"].integer(b.credits_seen));

    ingest_terrain(view);
    for (const Value& e : view["enemies"].array()) remember_enemy(e);
    refresh_enemy_goal(view);

    // Base anchor: conyard, else MCV, else the average of our buildings.
    int ax = -1, ay = -1, an = 0;
    for (const Value& bld : view["buildings"].array()) {
        if (!is_conyard(bld["type"].string())) continue;
        ax = static_cast<int>(bld["x"].integer(0));
        ay = static_cast<int>(bld["y"].integer(0));
        an = 1;
        break;
    }
    if (an == 0) {
        for (const Value& u : view["units"].array()) {
            if (!is_mcv(u["type"].string())) continue;
            ax = static_cast<int>(u["x"].integer(0));
            ay = static_cast<int>(u["y"].integer(0));
            an = 1;
            break;
        }
    }
    if (an == 0) {
        long long sx = 0, sy = 0;
        for (const Value& bld : view["buildings"].array()) {
            sx += bld["x"].integer(0);
            sy += bld["y"].integer(0);
            ++an;
        }
        if (an > 0) {
            ax = static_cast<int>(sx / an);
            ay = static_cast<int>(sy / an);
        }
    }
    if (an > 0) note_base(ax, ay);

    sync_tracks(view["units"].array());

    Book book;
    book.cap = view["maxOrdersPerStep"].integer(32);
    if (book.cap < 1) book.cap = 1;
    if (book.cap > 64) book.cap = 64;

    const Census c = census(view);
    if (c.enemy_air) bot().air_seen = true;
    if (c.flak_track > 0) bot().air_seen = false;
    // Production reads tanks_peak in this same step. The sixth Rhino used to
    // finish on the observation, and the peak was still 5 because the bump
    // sat after produce (hail-9 step 609: six field HTNKs, credits 900, the
    // next tank queued and paused at 87).
    {
        int alive_now = 0;
        for (const Value& u : view["units"].array()) {
            const auto type = u["type"].string();
            if (is_rhino(type) || is_apoc(type) || is_v3(type)) ++alive_now;
        }
        if (b.crate_tanks < 0) b.crate_tanks = alive_now;
        if (alive_now > b.tanks_peak) b.tanks_peak = alive_now;
    }
    const auto& actions = view["actions"].array();
    const int power_out = static_cast<int>(view["economy"]["powerOutput"].integer(0));
    const int power_drain = static_cast<int>(view["economy"]["powerDrain"].integer(0));
    const bool low_power = !view["economy"].is_null() && power_out < power_drain + 80;

    // 1. Deploy the MCV. Redeploy is legal but short game punishes a moving yard.
    // unitCount 0 on ice spawns the MCV on kind-7 ice with a 5-cell sight, so
    // the foundation is not fully visible and deploy is absent (full-ice-1
    // sat at (39, 82) answering wait). The same cell deploys once the 4x4 is
    // in sight: smoke ice with unitCount 10 sees 196 cells and deploys there,
    // and full-ice-3 offered deploy at (36, 79) and (144, 74). A kind-0 pad
    // is not that test. (35, 78) and (141, 71) were fully visible kind 0 and
    // never offered deploy.
    // An admitted deploy takes a few steps to unfold. A move on the next step
    // cancels it (full-ice-3 round 2). Hold still while deploy is offered,
    // and also for a few steps after it drops, so the unfold can finish.
    // The yard that did finish (round 1, anchor (34, 77)) then built a
    // refinery that never received a place cell: vision stayed at 65 terrain
    // cells and never reached the ore. With unitCount 10 that ore sits about
    // six cells north of (39, 82) and the refinery lands on it. Walk toward
    // visible ore before unfolding, using enumerated moves only.
    if (c.conyard == 0) {
        bool offered = false;
        for (const Value& act : actions) {
            if (act["kind"].string() != "deploy") continue;
            if (book.push_action(act)) offered = true;
        }
        if (offered) {
            b.deploy_hold = 1;
        } else if (b.deploy_hold > 0 && b.deploy_hold < 6) {
            // Deploy was offered on an earlier step and then dropped while
            // the MCV was ordered to stay. Keep staying; the yard appears a
            // few steps later (full-ice-3 round 1: last deploy at step 26,
            // yard at step 32).
            ++b.deploy_hold;
        } else {
            b.deploy_hold = 0;
            for (const Value& u : view["units"].array()) {
                if (!is_mcv(u["type"].string())) continue;
                const auto uid = u["id"].string();
                const int ux = static_cast<int>(u["x"].integer(-1));
                const int uy = static_cast<int>(u["y"].integer(-1));
                if (ux < 0 || uy < 0) continue;

                // No ore in sight yet (unitCount 0 ice step 0 sees kinds 0
                // and 7 only). Step toward the map rally; the field ahead
                // comes into view within a couple of cells.
                int gx = b.rally_x;
                int gy = b.rally_y;
                bool crossed = false;
                if (!b.ore.empty()) {
                    int near_d = 2'000'000'000;
                    int nx = b.ore[0].x, ny = b.ore[0].y;
                    int fx = nx, fy = ny, far_d = -1;
                    for (const Cell& ore : b.ore) {
                        const int d = chebyshev(ore.x, ore.y, ux, uy);
                        if (d < near_d) { near_d = d; nx = ore.x; ny = ore.y; }
                        const int depth = (ore.x - ux) * (nx - ux) + (ore.y - uy) * (ny - uy);
                        if (depth > far_d) { far_d = depth; fx = ore.x; fy = ore.y; }
                    }
                    if (b.ore_far_x < 0) {
                        // Two cells past the far ore, so the yard's 4x4 can
                        // sit on clear ground beside the field rather than
                        // on it. A refinery on ore is refused.
                        const int vx = fx - ux;
                        const int vy = fy - uy;
                        const int mag = std::max(std::abs(vx), std::abs(vy));
                        if (mag > 0) {
                            b.ore_far_x = clamp_cell(fx + (vx * 2) / mag);
                            b.ore_far_y = clamp_cell(fy + (vy * 2) / mag);
                        } else {
                            b.ore_far_x = fx;
                            b.ore_far_y = fy;
                        }
                    }
                    gx = b.ore_far_x;
                    gy = b.ore_far_y;
                    crossed = chebyshev(ux, uy, gx, gy) <= 2;
                }

                // Once the field is crossed, stand on a 4x4 the engine is sampling
                // live as clear ground (kind 0 or 7) that touches remembered
                // ore. Explored terrain hides the ore overlay, so a fully
                // visible explored pad can still be ore: full-ice-6 round 1
                // stood at (38, 75), explored said {0, 7}, and two of those
                // cells were live kind 5. Deploy was never offered.
                // A pad the MCV reaches without a deploy offer is abandoned
                // after a few steps, which is why the search runs again
                // whenever the MCV is not already standing on it.
                if (crossed && !(ux == b.pad_x && uy == b.pad_y)) {
                    b.pad_x = -1;
                    b.pad_y = -1;
                    int best_s = 2'000'000'000;
                    for (int y = std::max(1, uy - 16); y <= std::min(kMap - 3, uy + 16); ++y) {
                        for (int x = std::max(1, ux - 16); x <= std::min(kMap - 3, ux + 16); ++x) {
                            bool clear = true;
                            int touch = 99;
                            for (int dy = 0; dy < 4 && clear; ++dy) {
                                for (int dx = 0; dx < 4; ++dx) {
                                    const int cx = x - 1 + dx;
                                    const int cy = y - 1 + dy;
                                    const int kind = ground_now.kind_at(cx, cy);
                                    if (kind != 0 && kind != 7) {
                                        clear = false;
                                        break;
                                    }
                                    if (cell_is_ore(cx, cy)) {
                                        clear = false;
                                        break;
                                    }
                                    for (const Cell& ore : b.ore)
                                        touch = std::min(touch, chebyshev(cx, cy, ore.x, ore.y));
                                }
                            }
                            // touch 0 is the foundation sitting on ore. One
                            // cell of separation is the closest a refinery
                            // can be and still have a harvester path.
                            if (!clear || touch < 1 || touch > 2) continue;
                            const int s = chebyshev(x, y, ux, uy) * 10 + touch;
                            if (s < best_s) {
                                best_s = s;
                                b.pad_x = x;
                                b.pad_y = y;
                            }
                        }
                    }
                }
                if (b.pad_x >= 0) {
                    gx = b.pad_x;
                    gy = b.pad_y;
                }
                if (ux == gx && uy == gy) continue;

                const int here = chebyshev(ux, uy, gx, gy);
                // Prefer a step that reduces chebyshev. Ice waypoint 0 offers
                // only cells that increase it (full-ice-4 round 1: (39, 82)
                // toward rally (100, 100), moves (34,82) (39,77) (36,82)
                // (39,79) (36,79) (38,81)), and requiring a decrease left the
                // MCV there until it died. Among steps that do not help,
                // take the one aimed most nearly at the goal.
                const Value* best = nullptr;
                int best_d = here;
                const Value* least = nullptr;
                int least_s = 2'000'000'000;
                for (const Value& act : actions) {
                    if (act["kind"].string() != "move") continue;
                    if (act["unit"].string() != uid) continue;
                    const int x = static_cast<int>(act["x"].integer(-1));
                    const int y = static_cast<int>(act["y"].integer(-1));
                    if (x < 0 || y < 0) continue;
                    const int d = chebyshev(x, y, gx, gy);
                    if (d < best_d) {
                        best_d = d;
                        best = &act;
                    }
                    const int s = d * 4 + std::abs(x - gx) + std::abs(y - gy);
                    if (s < least_s) {
                        least_s = s;
                        least = &act;
                    }
                }
                if (!best) best = least;
                if (best) book.push_action(*best);
            }
        }
    }

    // 2. Place ready buildings before queuing more, so a finished building
    //    does not stall the conyard.
    place_buildings(book, actions, c);

    // 3. Repair anything under 80% once we can afford the wrench.
    repair_buildings(book, view);

    // 4. Production.
    produce(book, view, c, low_power);

    // 5. Rally the war factory once, toward the enemy.
    set_rally(book, view);

    // Harvesters used to come before the army so a full book still mined.
    // hail-41 step 4160 had tanks four cells from GAREFN with attack
    // offered, and the reply was empty: four harvesters, the engineer and
    // the repairs had already taken every slot. The army is ordered first
    // now, in the block below. Harvesters keep whatever room is left.

    // 7. Garrison conscripts into a neutral building that still has room.
    for (const Value& act : actions) {
        if (act["kind"].string() != "garrison") continue;
        const auto uid = act["unit"].string();
        bool conscript = false;
        for (const Value& u : view["units"].array())
            if (u["id"].string() == uid && is_conscript(u["type"].string())) conscript = true;
        if (!conscript) continue;
        bool room = false;
        for (const Value& n : view["neutralBuildings"].array()) {
            if (n["id"].string() != act["target"].string()) continue;
            const int cap = static_cast<int>(n["capacity"].integer(0));
            const int occ = static_cast<int>(n["occupants"].integer(0));
            if (cap > 0 && occ < cap) room = true;
        }
        if (room) book.push_action(act);
    }

    // 8. Army. Defend if the base is under pressure; otherwise stage, then push.
    // Crate armies (unitCount 10) used to attack_march the enemy yard before
    // NAWEAP existed. They died by step 120 and the engineer captured the
    // conyard at NAWEAP progress 74 (dune-sw-3). Hold them on the stage point
    // until the factory is up; enemy_near_base still makes them shoot.
    const bool under_attack = c.enemy_near_base > 0;
    // Infantry used to fill push_threshold on their own. Two Rhinos plus a
    // conscript blob marched to the enemy yard and died at (82, 53) before
    // ForceShieldSpecial charged (egypt-sw-4). Tanks stay on the stage point
    // until four of them exist.
    // A unitCount-10 crate already holds four Rhinos, so tanklike >= 4 is
    // true before the factory builds anything. ice-sw-poor-2 then marched
    // them to the enemy spawn the step NAWEAP appeared. Require one tank
    // the factory itself produced before that push.
    // Census folds queued vehicles in, so an Apocalypse at progress 0
    // counted as that extra tank (egypt-rich-crate-1, step 363) and the
    // crate army left while the new tank was still inside the factory.
    // V3 counts as a tank in the census, and hail-50 spent the dump that
    // would have made the eighteenth Rhino on one. It finished at step 1700
    // with 15 Rhinos on the field; the field crossed 16, the surplus walked
    // north, and the count fell to 9 before a column ever existed. The push
    // waits on Rhinos.
    int alive_tanks = 0;
    for (const Value& u : view["units"].array()) {
        if (is_rhino(u["type"].string())) ++alive_tanks;
    }
    // crate_tanks and tanks_peak are recorded before produce().
    const bool tanks_ready =
        b.crate_tanks >= 4 ? alive_tanks > b.crate_tanks : alive_tanks >= 4;
    // Conscripts used to fill the count. egypt-2 round 1 had three Rhinos
    // and six conscripts, combat crossed 10, and attack_march sent the
    // tanks to (91, 41). They died one at a time by step 630 and the yard
    // followed. The number that has to be large is the tank count.
    // egypt-8 both rounds reached 10 Rhinos on the stage, then this flag
    // sent them at the enemy spawn. By step 1300 they were 44 cells out
    // and the yard fell to the wave that was already at distance 4.
    // Stay until that wave is gone. Enemies sitting on their own spawn
    // (about 50 cells away on Egypt) do not count.
    int enemy_buildings = 0;
    for (const Value& e : view["enemies"].array()) {
        if (e["category"].string() == "building") ++enemy_buildings;
    }
    // hail-38 sat at 43 Rhinos through step 5906. Stardust's buildings never
    // entered vision (closest unit was a Grizzly 16 cells north), so the
    // old "building we can see" gate never opened and the match timed out.
    // The predicted base is the rally mirror. It becomes the goal only
    // after the approach ring has been empty for 80 steps, and only the
    // Rhinos past the first eight leave. Eight stayed home in hail-37 and
    // still lost the yard; that garrison does not march.
    // hail-44 killed GAPILE and left GAREFN at 40, then the latch released
    // at 8 tanks. By step 5900 eighteen Rhinos were home and the reply was
    // wait. Stardust's Grizzlies sit at distance 24-35 for the rest of the
    // match, so the 36-cell ring never records 80 quiet steps and a second
    // column never starts. Once a building has been seen, the next column
    // leaves on its own count. The first push still waits for the empty
    // ring, so a wave on the road cannot pull the opening army out.
    // hail-47's opening army left at 15 tanks, met the Grizzly line one cell
    // past the ring, and died before a building was visible. hail-48 then
    // waited for a building and sat at 43 Rhinos through the timeout, with
    // the enemy base never in sight. A column of 18 is large enough to walk
    // into that line; anything smaller stays home until a building shows.
    const bool push_ready = (b.push_latched || alive_tanks >= 18 ||
                            (enemy_buildings > 0 && alive_tanks >= 14)) &&
                            !under_attack &&
                            alive_tanks >= push_threshold(c) &&
                            tanks_ready && c.conyard > 0 && c.war > 0;
    if (push_ready) b.push_latched = true;
    // hail-40 latched at step 4044 and the whole army, garrison included,
    // walked into the base and died by 4215. The yard was untouched, so
    // the latch never released and the replacements marched into the same
    // guns. Drop it once the column is gone; a later quiet window can
    // start another push.
    // hail-43 latched at 30 tanks, lost the column by 4160, and then sat at
    // 8 through 16 tanks until the clock. "< 8" never fired, so every Rhino
    // past the oldest eight was still a pusher and died on the road one at
    // a time. A push that is back down to its garrison is over. The next one
    // waits for a column, not for the 36-cell ring, which covers the road in
    // front of stardust's base and never goes quiet.
    if (under_attack || c.conyard == 0 || c.war == 0 || alive_tanks <= 8)
        b.push_latched = false;
    const bool pushing = b.push_latched;
    const int garrison_keep = 8;

    std::vector<const Value*> fighters;
    for (const Value& u : view["units"].array()) {
        if (!is_combat_unit(u["type"].string(), u["category"].string())) continue;
        if (is_dog(u["type"].string()) && !under_attack) continue;
        fighters.push_back(&u);
    }
    std::sort(fighters.begin(), fighters.end(), [](const Value* a, const Value* b) {
        auto rank = [](std::string_view t) {
            if (is_apoc(t) || is_rhino(t)) return 0;
            if (is_deso(t) || is_shock(t)) return 1;
            if (is_v3(t) || is_kirov(t)) return 2;
            if (is_flak_track(t) || is_flak_trooper(t)) return 3;
            return 4;
        };
        const int ra = rank(a->operator[]("type").string());
        const int rb = rank(b->operator[]("type").string());
        if (ra != rb) return ra < rb;
        return a->operator[]("id").string() < b->operator[]("id").string();
    });
    // Oldest eight Rhinos. Ids are "u" plus a counter, and "u10" sorts
    // before "u9", so the number decides. A rank that followed vector
    // order would hand the leash to a different tank every step.
    std::vector<std::pair<long long, std::string>> rhino_ids;
    for (const Value* u : fighters) {
        if (!is_rhino((*u)["type"].string())) continue;
        const std::string id{(*u)["id"].string()};
        long long n = 0;
        for (char ch : id)
            if (ch >= '0' && ch <= '9') n = n * 10 + (ch - '0');
        rhino_ids.emplace_back(n, id);
    }
    std::sort(rhino_ids.begin(), rhino_ids.end());
    if (static_cast<int>(rhino_ids.size()) > garrison_keep)
        rhino_ids.resize(garrison_keep);
    for (const Value* u : fighters) {
        if (static_cast<long long>(book.orders.size()) >= book.cap) break;
        if (c.war == 0 && c.conyard == 0) {
            order_scout(book, *u, view);
            continue;
        }
        // Flak tracks stay on the factory post. The oldest eight Rhinos
        // stay on the yard. Later Rhinos and the V3s take the push.
        const auto ft = (*u)["type"].string();
        const auto fid = (*u)["id"].string();
        bool stay = !pushing || is_flak_track(ft);
        if (pushing && is_rhino(ft)) {
            stay = false;
            for (const auto& g : rhino_ids)
                if (g.second == fid) stay = true;
        }
        order_combat(book, *u, view, c, pushing, stay);
    }

    // Economy after the army. A tank in range of a building has to get its
    // attack out before a harvester spends the last slot.
    for (const Value& u : view["units"].array()) {
        if (static_cast<long long>(book.orders.size()) >= book.cap) break;
        if (is_harvester(u["type"].string())) order_harvester(book, u, view);
    }
    for (const Value& u : view["units"].array()) {
        if (static_cast<long long>(book.orders.size()) >= book.cap) break;
        if (is_engineer(u["type"].string())) order_engineer(book, u, view);
    }

    // 9. Superweapons last: they consume a slot but never a unit.
    // Two tanks is enough to learn the special id. Four never survived to
    // the charge window in a 4-minute game (egypt-sw-3 ended on 0 Rhinos).
    if (c.combat_vehicle >= 2) fire_superweapons(book, view, c);

    return book.orders;
}

}  // namespace

int main() {
    return ra_arena::run(decide, {"scorpion", "1.0.0"});
}
