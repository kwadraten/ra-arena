#pragma once

#include "ra_arena_bot.hpp"

#include <algorithm>
#include <array>
#include <cstddef>
#include <cstdlib>
#include <initializer_list>
#include <string>
#include <string_view>
#include <unordered_map>
#include <unordered_set>
#include <utility>
#include <vector>

namespace steppe {

using ra_arena::Value;
using std::string_view;

struct Cell {
    int x = -1, y = -1;
    bool valid() const { return x >= 0 && y >= 0 && x < 512 && y < 512; }
    friend bool operator==(Cell, Cell) = default;
};

inline Cell position(const Value& v) {
    return {static_cast<int>(v["x"].integer(-1)), static_cast<int>(v["y"].integer(-1))};
}

inline float distance(Cell a, Cell b) {
    const int dx = std::abs(a.x - b.x);
    const int dy = std::abs(a.y - b.y);
    return static_cast<float>(std::max(dx, dy)) + 0.41f * static_cast<float>(std::min(dx, dy));
}

inline Cell toward(Cell a, Cell b, float fraction) {
    return {a.x + static_cast<int>(static_cast<float>(b.x - a.x) * fraction),
            a.y + static_cast<int>(static_cast<float>(b.y - a.y) * fraction)};
}

inline bool oneOf(string_view type, std::initializer_list<string_view> types) {
    return std::find(types.begin(), types.end(), type) != types.end();
}

inline bool miner(string_view type) { return oneOf(type, {"CMIN", "HARV", "SMIN", "YAREFN"}); }
inline bool yard(string_view type) { return oneOf(type, {"GACNST", "NACNST", "YACNST"}); }
inline bool mcv(string_view type) { return oneOf(type, {"AMCV", "SMCV", "PCV"}); }
inline bool engineer(string_view type) { return oneOf(type, {"ENGINEER", "SENGINEER", "YENGINEER"}); }
inline bool dog(string_view type) { return type == "DOG" || type == "ADOG"; }
inline bool superStructure(string_view type) {
    return oneOf(type, {"NAMISL", "NAIRON", "GACSPH", "GAWEAT", "YAGNTC", "YAPPET"});
}
inline bool staticWeapon(string_view type) {
    return oneOf(type, {"GTGCAN", "ATESLA", "TESLA", "NALASR", "NAFTWR", "GAPILL",
                        "YAGGUN", "YAPSYT", "NABNKR", "GAHAG", "GAGUN", "NAFLAK"});
}

struct Entity {
    string_view id, type, category;
    Cell pos;
    int hp = 100, veterancy = 0, cargo = 0, capacity = 0, occupants = 0;
    const Value* raw = nullptr;

    explicit Entity(const Value& v)
        : id(v["id"].string()), type(v["type"].string()), category(v["category"].string()), pos(position(v)),
          hp(static_cast<int>(v["health"].integer(100))),
          veterancy(static_cast<int>(v["veterancy"].integer())), cargo(static_cast<int>(v["cargo"].integer())),
          capacity(static_cast<int>(v["capacity"].integer())), occupants(static_cast<int>(v["occupants"].integer())),
          raw(&v) {}

    bool can(string_view command) const {
        for (const Value& cap : (*raw)["capabilities"].array()) {
            if (cap.string() == command) return true;
        }
        return false;
    }

    bool building() const { return category == "building"; }
    bool infantry() const { return category == "infantry"; }
    bool air() const {
        return category == "aircraft" || oneOf(type, {"ZEP", "DISK", "JUMPJET", "ROCK", "SHAD",
                        "HORNET", "BEAG", "ORCA", "PDPLANE", "BPLN"});
    }
    bool fighting() const {
        return !building() && !miner(type) && !mcv(type) && !engineer(type) &&
            !oneOf(type, {"SLAV", "SPY", "SPYP", "BPLN", "PDPLANE", "TRUCKA", "TRUCKB", "SAPC", "LCRF",
                          "V3ROCKET", "DMISL", "CMISL", "ASW", "HORNET"});
    }
};

struct Action {
    string_view id, kind, actor, target, type, lane;
    Cell pos;

    Action(const Value& v, string_view k)
        : id(v["id"].string()), kind(k), actor(v["unit"].string()), target(v["target"].string()),
          type(v["type"].string()), lane(v["category"].string()), pos(position(v)) {}
};

struct Product {
    string_view lane, type, state;
    int progress = 0;
};

struct Step {
    int tick, credits, power, limit;
    Cell rally;
    const Value& view;
    const ra_arena::TerrainGrid& grid;
    std::vector<Entity> units, buildings, foes, neutral;
    std::vector<Action> actions;
    std::vector<Product> production;
    std::unordered_map<string_view, int> count, enemyIndex;
    std::unordered_map<string_view, std::vector<std::size_t>> actorActions;
    std::unordered_map<string_view, std::size_t> builds;
    std::vector<std::size_t> placements;

    Step(const Value& v, const ra_arena::TerrainGrid& g)
        : tick(static_cast<int>(v["tick"].integer())), credits(static_cast<int>(v["economy"]["credits"].integer(10000))),
          power(static_cast<int>(v["economy"]["powerOutput"].integer() - v["economy"]["powerDrain"].integer())),
          limit(static_cast<int>(v["maxOrdersPerStep"].integer(1))),
          rally{static_cast<int>(v["rally"][0].integer(-1)), static_cast<int>(v["rally"][1].integer(-1))},
          view(v), grid(g) {
        load(v["units"], units);
        load(v["buildings"], buildings);
        load(v["enemies"], foes);
        load(v["neutralBuildings"], neutral);
        for (const Entity& u : units) ++count[u.type];
        for (const Entity& b : buildings) ++count[b.type];
        if (v["economy"].is_null()) {
            power = 150 * have("NAPOWR") + 2000 * have("NANRCT") - 50 * have("NAREFN") -
                10 * have("NAHAND") - 25 * have("NAWEAP") - 50 * have("NARADR") - 100 * have("NATECH");
        }
        for (std::size_t i = 0; i < foes.size(); ++i) enemyIndex.emplace(foes[i].id, static_cast<int>(i));
        for (const Value& p : v["production"].array()) {
            production.push_back({p["category"].string(), p["type"].string(), p["state"].string(),
                                  static_cast<int>(p["progress"].integer())});
        }
        actions.reserve(v["actions"].size());
        for (const Value& a : v["actions"].array()) {
            const string_view kind = a["kind"].string();
            if (!oneOf(kind, {"produce", "place", "resume", "cancel", "deploy", "attack", "capture",
                              "engineer_repair", "repair", "sell", "harvest", "move", "attack_move",
                              "garrison", "superweapon"})) continue;
            const std::size_t index = actions.size();
            const Action& act = actions.emplace_back(a, kind);
            if (!act.actor.empty()) actorActions[act.actor].push_back(index);
            if (kind == "produce") builds.emplace(act.type, index);
            if (kind == "place") placements.push_back(index);
        }
    }

    static void load(const Value& input, std::vector<Entity>& out) {
        out.reserve(input.size());
        for (const Value& v : input.array()) out.emplace_back(v);
    }

    int have(string_view type) const {
        const auto it = count.find(type);
        return it == count.end() ? 0 : it->second;
    }
    const std::vector<std::size_t>& forActor(string_view id) const {
        static const std::vector<std::size_t> empty;
        const auto it = actorActions.find(id);
        return it == actorActions.end() ? empty : it->second;
    }
    const Action* offer(string_view type) const {
        const auto it = builds.find(type);
        return it == builds.end() ? nullptr : &actions[it->second];
    }
    const Product* active(string_view lane) const {
        for (const Product& p : production) if (p.lane == lane && p.state != "queued") return &p;
        return nullptr;
    }
};

class Orders {
public:
    explicit Orders(const Step& s) : step(s), prefix("r:" + std::to_string(s.tick) + ':') {
        commands.reserve(static_cast<std::size_t>(s.limit));
    }

    bool add(const Action& a) {
        if (a.id.empty() || full() || used(a.actor)) return false;
        const bool usesLane = oneOf(a.kind, {"produce", "cancel", "hold", "resume", "place"});
        if (usesLane && lanes.contains(a.lane)) return false;
        if (a.kind == "place" && placed) return false;
        if (a.kind == "superweapon" && fired) return false;
        record(a.id, a.actor);
        if (usesLane) lanes.insert(a.lane);
        if (a.kind == "place") placed = true;
        if (a.kind == "superweapon") fired = true;
        return true;
    }

    bool request(string_view kind, const Entity& actor, string_view argument) {
        if (full() || used(actor.id) || !actor.can(kind)) return false;
        std::string cmd = prefix;
        cmd.append(kind).append(":").append(actor.id);
        if (!argument.empty()) cmd.append(":").append(argument);
        record(cmd, actor.id);
        return true;
    }

    bool request(string_view kind, const Entity& actor, Cell target) {
        if (!target.valid()) return false;
        return request(kind, actor, std::to_string(target.x) + ':' + std::to_string(target.y));
    }

    bool superweapon(string_view type, Cell target) {
        if (!target.valid() || type.empty() || fired || full()) return false;
        std::string cmd = prefix + "superweapon:";
        cmd.append(type).append(":").append(std::to_string(target.x)).append(":").append(std::to_string(target.y));
        record(cmd, {});
        fired = true;
        return true;
    }

    bool used(string_view actor) const { return !actor.empty() && actors.contains(actor); }
    bool full() const { return commands.size() >= static_cast<std::size_t>(step.limit); }
    bool laneUsed(string_view lane) const { return lanes.contains(lane); }
    std::vector<std::string> take() { return std::move(commands); }

private:
    const Step& step;
    std::string prefix;
    std::vector<std::string> commands;
    std::unordered_set<string_view> actors, lanes;
    bool placed = false, fired = false;

    void record(string_view id, string_view actor) {
        commands.emplace_back(id);
        if (!actor.empty()) actors.insert(actor);
    }
};

} // namespace steppe
