// core.hpp - basic types, observation model and order book for the redhammer bot.
#pragma once

#include "ra_arena_bot.hpp"
#include "gen_types.hpp"
#include "gen_maps.hpp"

#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <functional>
#include <map>
#include <set>
#include <string>
#include <string_view>
#include <unordered_map>
#include <unordered_set>
#include <utility>
#include <vector>

namespace rh {

using ra_arena::Value;

// ---------------------------------------------------------------------------
// Geometry
// ---------------------------------------------------------------------------
struct P {
    int x = 0, y = 0;
    bool operator==(const P& o) const { return x == o.x && y == o.y; }
    bool operator!=(const P& o) const { return !(*this == o); }
};
inline int d2(P a, P b) { return (a.x - b.x) * (a.x - b.x) + (a.y - b.y) * (a.y - b.y); }
inline double dist(P a, P b) { return std::sqrt(static_cast<double>(d2(a, b))); }
inline int cheb(P a, P b) { return std::max(std::abs(a.x - b.x), std::abs(a.y - b.y)); }
inline bool in_grid(int x, int y) { return x >= 0 && y >= 0 && x < 512 && y < 512; }
inline int cell_index(int x, int y) { return y * 512 + x; }

// ---------------------------------------------------------------------------
// Type info (generated table)
// ---------------------------------------------------------------------------
struct TypeDB {
    std::unordered_map<std::string, const gen::TypeRow*> by_id;
    TypeDB() {
        for (int i = 0; i < gen::kTypeCount; ++i) by_id.emplace(gen::kTypes[i].id, &gen::kTypes[i]);
    }
    const gen::TypeRow* get(const std::string& id) const {
        auto it = by_id.find(id);
        return it == by_id.end() ? nullptr : it->second;
    }
};
inline const TypeDB& types() {
    static const TypeDB db;
    return db;
}

// ---------------------------------------------------------------------------
// Capabilities bitmask
// ---------------------------------------------------------------------------
enum Cap : uint32_t {
    C_STOP = 1u << 0, C_SCATTER = 1u << 1, C_GUARD = 1u << 2, C_GUARD_CELL = 1u << 3,
    C_GUARD_TARGET = 1u << 4, C_MOVE = 1u << 5, C_ATTACK_MOVE = 1u << 6, C_MARCH = 1u << 7,
    C_ATTACK_MARCH = 1u << 8, C_MOVE_TARGET = 1u << 9, C_ATTACK_MOVE_TARGET = 1u << 10,
    C_ENTER = 1u << 11, C_RECYCLE = 1u << 12, C_GARRISON = 1u << 13, C_SET_RALLY = 1u << 14,
    C_UNLOAD = 1u << 15, C_PRIMARY = 1u << 16, C_DEPLOY = 1u << 17, C_BOARD = 1u << 18,
    C_CAPTURE = 1u << 19, C_FORCE_ATTACK = 1u << 20,
};
inline uint32_t cap_of(std::string_view s) {
    static const std::pair<const char*, uint32_t> table[] = {
        {"stop", C_STOP}, {"scatter", C_SCATTER}, {"guard", C_GUARD}, {"guard_cell", C_GUARD_CELL},
        {"guard_target", C_GUARD_TARGET}, {"move", C_MOVE}, {"attack_move", C_ATTACK_MOVE},
        {"march", C_MARCH}, {"attack_march", C_ATTACK_MARCH}, {"move_target", C_MOVE_TARGET},
        {"attack_move_target", C_ATTACK_MOVE_TARGET}, {"enter", C_ENTER}, {"recycle", C_RECYCLE},
        {"garrison", C_GARRISON}, {"set_rally", C_SET_RALLY}, {"unload", C_UNLOAD},
        {"primary_factory", C_PRIMARY}, {"deploy", C_DEPLOY}, {"board", C_BOARD},
        {"capture", C_CAPTURE}, {"force_attack", C_FORCE_ATTACK},
    };
    for (const auto& [n, c] : table)
        if (s == n) return c;
    return 0;
}

// ---------------------------------------------------------------------------
// Observation model (copied out of the JSON tree once per step)
// ---------------------------------------------------------------------------
struct Obj {
    std::string id, type, cat, mode, owner;
    P p;
    int hp = 100;             // percent (5% quantized)
    uint32_t caps = 0;
    int cargo = -1, occupants = -1, capacity = -1, vet = 0;
    const gen::TypeRow* ti = nullptr;
    bool has(uint32_t c) const { return (caps & c) != 0; }
    bool is_air() const { return ti && (ti->flags & gen::F_AIR); }
    bool is_building() const { return cat == "building" || (ti && ti->kind == 3); }
    bool is_infantry() const { return cat == "infantry" || (ti && ti->kind == 0); }
    int cost() const { return ti ? ti->cost : 500; }
    int maxhp() const { return ti && ti->hp > 0 ? ti->hp : 300; }
    double cur_hp() const { return maxhp() * hp / 100.0; }
    P center() const {
        if (ti && ti->kind == 3) return P{p.x + ti->fw / 2, p.y + ti->fh / 2};
        return p;
    }
};

struct Act {
    std::string id, kind, unit, type, cat, target;
    int x = -1, y = -1;
};

struct ProdItem {
    std::string cat, type, state;
    int progress = 0, queued = 0;
};

struct TerrainSample {
    uint8_t kind = 0;
    bool blocked = false;   // object/overlay present
    bool gems = false;
};

struct View {
    long tick = 0, frame = 0;
    int max_orders = 1;
    bool has_eco = false;
    int credits = 0, pow_out = 0, pow_drain = 0;
    P rally;
    std::vector<Obj> units, buildings, enemies, neutrals, allies;
    std::vector<Act> acts;
    std::vector<ProdItem> prod;
    std::vector<std::pair<std::string, std::string>> sws;  // type, target-mode
    std::unordered_map<int, TerrainSample> terrain;           // visible samples this step
    struct ExpRow { int y, x; std::string cells; };
    std::vector<ExpRow> explored;
    std::string own_country;
    std::vector<std::string> enemy_countries;
};

inline Obj parse_obj(const Value& v) {
    Obj o;
    o.id = std::string(v["id"].string());
    o.type = std::string(v["type"].string());
    o.cat = std::string(v["category"].string());
    o.mode = std::string(v["mode"].string());
    o.owner = std::string(v["owner"].string());
    o.p = P{static_cast<int>(v["x"].integer(0)), static_cast<int>(v["y"].integer(0))};
    o.hp = static_cast<int>(v["health"].integer(100));
    for (const auto& c : v["capabilities"].array()) o.caps |= cap_of(c.string());
    o.cargo = static_cast<int>(v["cargo"].integer(-1));
    o.occupants = static_cast<int>(v["occupants"].integer(-1));
    o.capacity = static_cast<int>(v["capacity"].integer(-1));
    o.vet = static_cast<int>(v["veterancy"].integer(0));
    o.ti = types().get(o.type);
    return o;
}

inline void parse_view(const Value& v, View& out) {
    out.tick = v["tick"].integer(0);
    out.frame = v["frame"].integer(0);
    out.max_orders = static_cast<int>(v["maxOrdersPerStep"].integer(1));
    const Value& eco = v["economy"];
    out.has_eco = eco.is_object();
    out.credits = static_cast<int>(eco["credits"].integer(0));
    out.pow_out = static_cast<int>(eco["powerOutput"].integer(0));
    out.pow_drain = static_cast<int>(eco["powerDrain"].integer(0));
    const auto& r = v["rally"].array();
    if (r.size() >= 2) out.rally = P{static_cast<int>(r[0].integer(0)), static_cast<int>(r[1].integer(0))};
    for (const auto& u : v["units"].array()) out.units.push_back(parse_obj(u));
    for (const auto& u : v["buildings"].array()) out.buildings.push_back(parse_obj(u));
    for (const auto& u : v["enemies"].array()) out.enemies.push_back(parse_obj(u));
    for (const auto& u : v["neutralBuildings"].array()) out.neutrals.push_back(parse_obj(u));
    for (const auto& u : v["allies"].array()) out.allies.push_back(parse_obj(u));
    const auto& acts = v["actions"].array();
    out.acts.reserve(acts.size());
    for (const auto& a : acts) {
        Act x;
        x.id = std::string(a["id"].string());
        x.kind = std::string(a["kind"].string());
        x.unit = std::string(a["unit"].string());
        x.type = std::string(a["type"].string());
        x.cat = std::string(a["category"].string());
        x.target = std::string(a["target"].string());
        x.x = static_cast<int>(a["x"].integer(-1));
        x.y = static_cast<int>(a["y"].integer(-1));
        out.acts.push_back(std::move(x));
    }
    for (const auto& p : v["production"].array()) {
        ProdItem it;
        it.cat = std::string(p["category"].string());
        it.type = std::string(p["type"].string());
        it.state = std::string(p["state"].string());
        it.progress = static_cast<int>(p["progress"].integer(0));
        it.queued = static_cast<int>(p["queued"].integer(0));
        out.prod.push_back(std::move(it));
    }
    for (const auto& s : v["superweapons"].array())
        out.sws.emplace_back(std::string(s["type"].string()), std::string(s["target"].string()));
    for (const auto& t : v["terrain"].array()) {
        int x = static_cast<int>(t["x"].integer(-1)), y = static_cast<int>(t["y"].integer(-1));
        if (!in_grid(x, y)) continue;
        TerrainSample s;
        s.kind = static_cast<uint8_t>(t["kind"].integer(0));
        s.blocked = !t["object"].is_null() || !t["overlay"].is_null();
        s.gems = t["gems"].boolean(false);
        out.terrain[cell_index(x, y)] = s;
    }
    for (const auto& row : v["exploredTerrain"].array()) {
        View::ExpRow r;
        r.y = static_cast<int>(row["y"].integer(-1));
        r.x = static_cast<int>(row["x"].integer(-1));
        r.cells = std::string(row["cells"].string());
        out.explored.push_back(std::move(r));
    }
    for (const auto& pl : v["players"].array()) {
        if (pl["own"].boolean(false)) out.own_country = std::string(pl["country"].string());
        else out.enemy_countries.emplace_back(pl["country"].string());
    }
}

// ---------------------------------------------------------------------------
// Terrain kinds (RA2 LandType)
// ---------------------------------------------------------------------------
enum Land : uint8_t { L_CLEAR = 0, L_ROAD = 1, L_WATER = 2, L_ROCK = 3, L_WALL = 4, L_ORE = 5, L_BEACH = 6,
                      L_ROUGH = 7, L_ICE = 8, L_RAIL = 9, L_TUNNEL = 10, L_WEEDS = 11, L_UNKNOWN = 255 };
inline bool land_passable(uint8_t k) {
    return k == L_CLEAR || k == L_ROAD || k == L_ORE || k == L_BEACH || k == L_ROUGH || k == L_ICE ||
           k == L_RAIL || k == L_WEEDS;
}

// ---------------------------------------------------------------------------
// Order book: enforces per-step legality constraints.
// ---------------------------------------------------------------------------
struct OrderBook {
    int cap = 1;
    long tick = 0;
    struct Entry { std::string s; int prio; };
    std::vector<Entry> entries;
    std::unordered_set<std::string> actors;
    std::set<std::string> lanes;
    bool sw_used = false;

    bool actor_free(const std::string& a) const { return a.empty() || !actors.count(a); }
    bool lane_free(const std::string& l) const { return l.empty() || !lanes.count(l); }

    // Candidate action by id. actor/lane may be empty.
    bool add(const std::string& id, const std::string& actor, const std::string& lane, int prio) {
        if (id.empty() || id == "wait") return false;
        if (!actor_free(actor) || !lane_free(lane)) return false;
        entries.push_back({id, prio});
        if (!actor.empty()) actors.insert(actor);
        if (!lane.empty()) lanes.insert(lane);
        return true;
    }
    bool req_xy(const std::string& kind, const std::string& actor, P c, int prio) {
        if (!actor_free(actor) || !in_grid(c.x, c.y)) return false;
        std::string s = "r:" + std::to_string(tick) + ":" + kind + ":" + actor + ":" + std::to_string(c.x) + ":" +
                        std::to_string(c.y);
        entries.push_back({s, prio});
        actors.insert(actor);
        return true;
    }
    bool req_target(const std::string& kind, const std::string& actor, const std::string& target, int prio) {
        if (!actor_free(actor) || target.empty()) return false;
        std::string s = "r:" + std::to_string(tick) + ":" + kind + ":" + actor + ":" + target;
        entries.push_back({s, prio});
        actors.insert(actor);
        return true;
    }
    bool req_plain(const std::string& kind, const std::string& actor, int prio) {
        if (!actor_free(actor)) return false;
        entries.push_back({"r:" + std::to_string(tick) + ":" + kind + ":" + actor, prio});
        actors.insert(actor);
        return true;
    }
    std::vector<std::string> finalize() {
        std::stable_sort(entries.begin(), entries.end(), [](const Entry& a, const Entry& b) { return a.prio > b.prio; });
        std::vector<std::string> out;
        size_t bytes = 0;
        for (auto& e : entries) {
            if (static_cast<int>(out.size()) >= cap) break;
            if (bytes + e.s.size() + 4 > 12000) break;
            bytes += e.s.size() + 4;
            out.push_back(e.s);
        }
        return out;
    }
};

}  // namespace rh
