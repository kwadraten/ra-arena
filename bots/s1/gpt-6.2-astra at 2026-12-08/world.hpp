#pragma once

#include "ra_arena_bot.hpp"
#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>
#include <limits>
#include <string>
#include <string_view>
#include <unordered_map>
#include <unordered_set>
#include <vector>

namespace kestrel {
using ra_arena::Value;
using Text = std::string_view;

struct Cell {
    int x = -1;
    int y = -1;
    bool operator==(const Cell&) const = default;
    bool valid() const { return x >= 0 && y >= 0 && x < 512 && y < 512; }
    int key() const { return y * 512 + x; }
};

inline Cell pos(const Value& v) {
    return {int(v["x"].integer(-1)), int(v["y"].integer(-1))};
}

inline double distance(Cell a, Cell b) {
    int dx = a.x - b.x, dy = a.y - b.y;
    return std::sqrt(double(dx * dx + dy * dy));
}

inline bool one_of(Text t, std::initializer_list<Text> types) {
    return std::find(types.begin(), types.end(), t) != types.end();
}

inline bool mcv(Text t) { return one_of(t, {"AMCV","SMCV","PCV"}); }
inline bool miner(Text t) { return one_of(t, {"HARV","CMIN","SMIN"}); }
inline bool engineer(Text t) { return one_of(t, {"ENGINEER","SENGINEER","YENGINEER"}); }
inline bool seal(Text t) { return t == "GHOST" || t == "TANY"; }
inline bool antiair(Text t) {
    return one_of(t, {"NASAM","NAFLAK","YAGGUN","FV","HTK","FLAKT","GGI","YTNK","GATT","AEGIS","APOC","BFRT","SEAWOLF"});
}
inline bool turret(Text t) {
    return one_of(t, {"ATESLA","TESLA","GTGCAN","GAPILL","NALASR","YAGGUN","YAPSYT","NABNKR","NATBNK","NASAM","NAFLAK"});
}
inline bool super_building(Text t) {
    return one_of(t, {"NAMISL","GAWEAT","YAPPET","NANRCT","GAWETH","GAWEATHER","NAIRON","GACSPH","YAGNTC"});
}
inline bool tech_neutral(Text t) {
    return one_of(t, {"CAOILD","CAAIRP","CAMACH","CAHOSP","CAPOWR","CASLAB","CAOUTP"});
}

struct Object {
    const Value* raw;
    Text id, type, cat;
    Cell p;
    int hp, cargo;
    explicit Object(const Value& v) : raw(&v), id(v["id"].string()), type(v["type"].string()),
        cat(v["category"].string()), p(pos(v)), hp(int(v["health"].integer(100))),
        cargo(int(v["cargo"].integer(-1))) {}
    bool cap(Text kind) const {
        for (const auto& x : (*raw)["capabilities"].array())
            if (x.string() == kind) return true;
        return false;
    }
};

struct Action {
    Text id, kind, actor, type, lane, target;
    Cell p;
    explicit Action(const Value& a) : id(a["id"].string()), kind(a["kind"].string()),
        actor(a["unit"].string()), type(a["type"].string()), lane(a["category"].string()),
        target(a["target"].string()), p(pos(a)) {}
};

struct World {
    const Value& view;
    const ra_arena::TerrainGrid& grid;
    int tick, limit, credits, power, drain;
    Cell rally;
    std::vector<Object> units, buildings, enemies, neutral;
    std::vector<Action> actions;
    std::unordered_map<Text, int> count;
    std::unordered_map<Text, const Object*> targets;
    std::unordered_map<Text, std::vector<const Action*>> by_actor;
    std::unordered_map<Text, std::vector<const Action*>> by_kind;
    std::unordered_map<Text, const Action*> products;
    std::unordered_set<Text> busy;
    std::vector<Cell> ore, gems;
    explicit World(const Value& v, const ra_arena::TerrainGrid& g) : view(v), grid(g),
        tick(int(v["tick"].integer())), limit(int(v["maxOrdersPerStep"].integer(1))),
        credits(int(v["economy"]["credits"].integer(5000))),
        power(int(v["economy"]["powerOutput"].integer(200))),
        drain(int(v["economy"]["powerDrain"].integer())),
        rally{int(v["rally"][0].integer()),int(v["rally"][1].integer())} {
        for (auto& u : v["units"].array()) units.emplace_back(u);
        for (auto& b : v["buildings"].array()) buildings.emplace_back(b);
        std::unordered_set<Text> opponents;
        for (auto& p : v["players"].array())
            if (!p["own"].boolean()) opponents.insert(p["name"].string());
        for (auto& e : v["enemies"].array()) {
            auto owner = e["owner"].string();
            if (opponents.empty() || owner.empty() || opponents.count(owner))
                enemies.emplace_back(e);
        }
        for (auto& b : v["neutralBuildings"].array()) neutral.emplace_back(b);
        for (auto& e : enemies) targets.emplace(e.id, &e);
        for (auto& b : neutral) targets.emplace(b.id, &b);
        for (auto& u : units) ++count[u.type];
        for (auto& b : buildings) ++count[b.type];
        for (auto& q : v["production"].array()) busy.insert(q["category"].string());
        for (auto& a : v["actions"].array()) actions.emplace_back(a);
        for (auto& a : actions) {
            by_kind[a.kind].push_back(&a);
            if (!a.actor.empty()) by_actor[a.actor].push_back(&a);
            if (a.kind == "produce") products.emplace(a.type, &a);
        }
        for (auto k : g.samples()) {
            Cell c{int(k % 512), int(k / 512)};
            if (g.kind_at(c.x,c.y) != 5) continue;
            (g.gems_at(c.x,c.y) == 1 ? gems : ore).push_back(c);
        }
    }
    int n(Text t) const {
        const auto it = count.find(t);
        return it == count.end() ? 0 : it->second;
    }
    const Object* target(Text id) const {
        const auto it = targets.find(id);
        return it == targets.end() ? nullptr : it->second;
    }
    bool visible(Cell c) const {
        return ra_arena::explored_cell_at(view,c.x,c.y).visible || grid.present(c.x,c.y);
    }
};

// The command history stores intent and positions. All emitted IDs and capabilities
// are resolved from the current observation.
struct Track {
    Cell last_pos, goal;
    int seen = -1, moved = -1, changed = -10000, cargo = -1;
    int landed = -1, last_toggle = -100, hp = 100, wounded = -100;
    bool airborne = false, entrenched = false;
    Cell foxhole;
    std::string command, target;
    bool same(Text cmd, Text dst, Cell at) const {
        if (command != cmd) return false;
        if (!dst.empty()) return target == dst;
        return goal == at;
    }
};

struct Proposed {
    double priority;
    std::string order;
    Text actor, lane, command, target;
    Cell goal;
    Track* track;
};

struct Orders {
    World& w;
    std::vector<Proposed> proposals;
    explicit Orders(World& world) : w(world) {}
    void action(const Action& a, double priority, Track* t = nullptr, int interval = 0) {
        if (t && t->same(a.kind,a.target,a.p) && w.tick - t->changed < interval) return;
        Text lane = one_of(a.kind, {"produce","hold","resume","cancel","place"}) ? a.lane : Text{};
        proposals.push_back({priority,std::string(a.id),a.actor,lane,a.kind,a.target,a.p,t});
    }
    void cell(const Object& u, Text cmd, Cell to, double priority, Track& t, int interval) {
        if (!to.valid() || !u.cap(cmd) || (t.same(cmd,{},to) && w.tick - t.changed < interval)) return;
        std::string order = "r:" + std::to_string(w.tick) + ":" + std::string(cmd) + ":" +
            std::string(u.id) + ":" + std::to_string(to.x) + ":" + std::to_string(to.y);
        proposals.push_back({priority,std::move(order),u.id,{},cmd,{},to,&t});
    }
    std::vector<std::string> finish() {
        std::stable_sort(proposals.begin(), proposals.end(),
            [](const auto& a, const auto& b) { return a.priority > b.priority; });
        std::unordered_set<Text> actors, lanes;
        std::vector<std::string> result;
        for (const auto& p : proposals) {
            if (int(result.size()) >= w.limit) break;
            if (!p.actor.empty() && actors.count(p.actor)) continue;
            if (!p.lane.empty() && lanes.count(p.lane)) continue;
            if (!p.actor.empty()) actors.insert(p.actor);
            if (!p.lane.empty()) lanes.insert(p.lane);
            result.push_back(p.order);
            if (auto* t = p.track) {
                t->command = p.command;
                t->target = p.target;
                t->goal = p.goal;
                t->changed = w.tick;
                if (p.command=="deploy") {
                    t->last_toggle=w.tick;
                    t->entrenched=!t->entrenched;
                    t->foxhole=t->last_pos;
                }
            }
        }
        return result;
    }
};

inline double building_value(Text t) {
    if (t.ends_with("CNST")) return 111;
    if (super_building(t)) return 92;
    if (t.ends_with("WEAP")) return 89;
    if (t.ends_with("REFN") || t == "YAREFN") return 84;
    if (t == "GTGCAN" || t == "YAPSYT") return 87;
    if (t == "CAOILD") return 77;
    if (t.ends_with("TECH")) return 74;
    if (one_of(t, {"GAAIRC","AMRADR","GAPILE","NAHAND","YABRCK","NASAM","ATESLA","TESLA"})) return 72;
    if (t.ends_with("POWR")) return 66;
    if (t == "GAWALL" || t == "NAWALL" || t == "GAFWLL" || t == "GASPOT") return 6;
    return 58;
}

} // namespace kestrel
