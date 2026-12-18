#include "util.h"

#include <cmath>

namespace volk {

// ---------------- classification ----------------

bool is_power(SV t)        { return ends_with(t, "POWR"); }
bool is_refinery(SV t)     { return ends_with(t, "REFN"); }
bool is_construction(SV t) { return ends_with(t, "CNST"); }
bool is_war_factory(SV t)  { return ends_with(t, "WEAP"); }
bool is_radar(SV t) {
    return ends_with(t, "AIRC") || ends_with(t, "ADR") || t == "NAPSIS";
}
bool is_lab(SV t)          { return ends_with(t, "TECH"); }
bool is_repair_depot(SV t) { return ends_with(t, "DEPT") || ends_with(t, "GRND"); }
bool is_barracks(SV t) {
    return ends_with(t, "PILE") || ends_with(t, "HAND") || t == "YABRCK";
}
bool is_harvester(SV t) { return t == "CMIN" || t == "HARV" || t == "SMIN"; }
bool is_mcv(SV t)       { return t == "AMCV" || t == "SMCV" || t == "PCV"; }
bool is_dog(SV t)       { return t == "DOG" || t == "ADOG"; }
bool is_engineer(SV t)  { return t == "ENGINEER" || t == "SENGINEER"; }
bool is_tesla(SV t)     { return t == "TESLA" || t == "TTNK"; }

bool is_defense(SV t) {
    // Soviet: FLAK cannon, sentry gun, tesla coil, walls/bunkers; allied equivalents.
    return t == "NAFLAK" || t == "NALASR" || t == "TESLA" || t == "NABNKR" ||
           t == "NAWALL" || t == "GAPILL" || t == "NASAM" || t == "GAWALL" ||
           t == "ATESLA" || t == "GTGCAN";
}

bool is_antiair(SV t) {
    return t == "HTK" || t == "IFV" || t == "FV" || t == "FLAKT" ||
           t == "NAFLAK" || t == "MIND" || t == "DISK";
}

bool is_combat_vehicle(SV t) {
    if (is_mcv(t) || is_harvester(t)) return false;
    // Everything produced from a war factory that isn't pure support is combat.
    static const std::unordered_set<std::string_view> support = {
        "AMCV", "SMCV", "PCV", "HARV", "CMIN", "SMIN", "DTRUCK", "HTK"};
    // HTK (flak track) is lightly armed; still treat as combat for grouping.
    return support.count(t) == 0 || t == "HTK";
}

bool is_infantry(SV category, SV) { return category == "infantry"; }

// ---------------- Brain helpers ----------------

int Brain::count_building(bool (*pred)(SV)) const {
    int n = 0;
    for (const auto& b : buildings) if (pred(b.type)) ++n;
    return n;
}
int Brain::count_unit_type(SV type) const {
    int n = 0;
    for (const auto& u : units) if (u.type == type) ++n;
    return n;
}
int Brain::count_units(bool (*pred)(SV)) const {
    int n = 0;
    for (const auto& u : units) if (pred(u.type)) ++n;
    return n;
}
bool Brain::building_present_or_queued(bool (*pred)(SV)) const {
    for (const auto& b : buildings) if (pred(b.type)) return true;
    for (const auto& p : prod) if (pred(p.type)) return true;
    return false;
}
bool Brain::type_in_production(SV type) const {
    for (const auto& p : prod) if (p.type == type) return true;
    return false;
}
const Act* Brain::find_action(SV kind) const {
    for (const auto& a : actions) if (a.kind == kind) return &a;
    return nullptr;
}
std::vector<const Act*> Brain::actions_of(SV kind) const {
    std::vector<const Act*> out;
    for (const auto& a : actions) if (a.kind == kind) out.push_back(&a);
    return out;
}
const Act* Brain::find_produce(SV category, SV type) const {
    for (const auto& a : actions)
        if (a.kind == "produce" && a.category == category &&
            (type.empty() || a.type == type))
            return &a;
    return nullptr;
}
const Obj* Brain::unit_by_id(SV id) const {
    for (const auto& u : units) if (u.id == id) return &u;
    return nullptr;
}
const Obj* Brain::building_by_id(SV id) const {
    for (const auto& b : buildings) if (b.id == id) return &b;
    return nullptr;
}

// ---------------- parsing ----------------

static Obj parse_obj(const Value& v) {
    Obj o;
    o.id = std::string(v["id"].string());
    o.type = std::string(v["type"].string());
    o.category = std::string(v["category"].string());
    o.mode = std::string(v["mode"].string());
    o.owner = std::string(v["owner"].string());
    o.x = static_cast<int>(v["x"].integer());
    o.y = static_cast<int>(v["y"].integer());
    o.health = static_cast<int>(v["health"].integer(-1));
    o.cargo = static_cast<int>(v["cargo"].integer(-1));
    o.occupants = static_cast<int>(v["occupants"].integer(-1));
    o.capacity = static_cast<int>(v["capacity"].integer(-1));
    o.veterancy = static_cast<int>(v["veterancy"].integer(0));
    for (const auto& c : v["capabilities"].array())
        o.caps.emplace_back(c.string());
    return o;
}

void parse_view(Brain& b, const Value& view) {
    b.tick = view["tick"].integer();
    b.frame = view["frame"].integer();
    b.max_orders = static_cast<int>(view["maxOrdersPerStep"].integer(128));
    b.rally[0] = static_cast<int>(view["rally"][0].integer());
    b.rally[1] = static_cast<int>(view["rally"][1].integer());

    b.units.clear();
    for (const auto& v : view["units"].array()) b.units.push_back(parse_obj(v));
    b.buildings.clear();
    for (const auto& v : view["buildings"].array()) b.buildings.push_back(parse_obj(v));
    b.enemies.clear();
    for (const auto& v : view["enemies"].array()) b.enemies.push_back(parse_obj(v));
    b.neutrals.clear();
    for (const auto& v : view["neutralBuildings"].array()) b.neutrals.push_back(parse_obj(v));

    b.prod.clear();
    for (const auto& v : view["production"].array()) {
        ProdItem p;
        p.category = std::string(v["category"].string());
        p.type = std::string(v["type"].string());
        p.state = std::string(v["state"].string());
        p.progress = static_cast<int>(v["progress"].integer());
        p.queued = static_cast<int>(v["queued"].integer());
        b.prod.push_back(std::move(p));
    }

    b.actions.clear();
    for (const auto& v : view["actions"].array()) {
        Act a;
        a.id = std::string(v["id"].string());
        a.kind = std::string(v["kind"].string());
        a.unit = std::string(v["unit"].string());
        a.type = std::string(v["type"].string());
        a.category = std::string(v["category"].string());
        a.target = std::string(v["target"].string());
        a.x = static_cast<int>(v["x"].integer(-1));
        a.y = static_cast<int>(v["y"].integer(-1));
        b.actions.push_back(std::move(a));
    }

    const Value& eco = view["economy"];
    b.have_economy = !eco.is_null();
    if (b.have_economy) {
        b.credits = eco["credits"].integer();
        b.power_out = eco["powerOutput"].integer();
        b.power_drain = eco["powerDrain"].integer();
    }

    // remember ore cells and live terrain samples
    for (const auto& tile : view["terrain"].array()) {
        const int x = static_cast<int>(tile["x"].integer());
        const int y = static_cast<int>(tile["y"].integer());
        const long long key = static_cast<long long>(y) * kMapSize + x;
        b.terrain_kinds[key] = static_cast<int>(tile["kind"].integer());
        if (tile["kind"].integer() == 5) {
            const int gems = tile["gems"].boolean(false) ? 1 : 0;
            b.ore_cells[key] = gems;
        }
    }

    // Accumulate the persistent explored-map knowledge (never re-fogs).
    const Value& et = view["exploredTerrain"];
    if (et.is_array() && !et.array().empty()) {
        b.explored_available = true;
        for (const auto& row : et.array()) {
            const int ry = static_cast<int>(row["y"].integer());
            const int rx = static_cast<int>(row["x"].integer());
            const SV cells = row["cells"].string();
            for (std::size_t i = 0; i < cells.size(); ++i) {
                const ra_arena::ExploredCell ec =
                    ra_arena::decode_explored_cell(cells[i]);
                if (ec.kind >= 0)
                    b.terrain_kinds[static_cast<long long>(ry) * kMapSize +
                                    (rx + i)] = ec.kind;
            }
        }
    }
}

// ---------------- request strings ----------------

std::string req_move(long long t, SV actor, int x, int y) {
    return "r:" + std::to_string(t) + ":move:" + std::string(actor) + ":" +
           std::to_string(x) + ":" + std::to_string(y);
}
std::string req_attack_move(long long t, SV actor, int x, int y) {
    return "r:" + std::to_string(t) + ":attack_move:" + std::string(actor) +
           ":" + std::to_string(x) + ":" + std::to_string(y);
}
std::string req_march(long long t, SV actor, int x, int y) {
    return "r:" + std::to_string(t) + ":march:" + std::string(actor) + ":" +
           std::to_string(x) + ":" + std::to_string(y);
}
std::string req_attack_march(long long t, SV actor, int x, int y) {
    return "r:" + std::to_string(t) + ":attack_march:" + std::string(actor) +
           ":" + std::to_string(x) + ":" + std::to_string(y);
}
std::string req_guard(long long t, SV actor, int x, int y) {
    return "r:" + std::to_string(t) + ":guard_cell:" + std::string(actor) +
           ":" + std::to_string(x) + ":" + std::to_string(y);
}
std::string req_stop(long long t, SV actor) {
    return "r:" + std::to_string(t) + ":stop:" + std::string(actor);
}
std::string req_simple(long long t, SV kind, SV actor) {
    return "r:" + std::to_string(t) + ":" + std::string(kind) + ":" +
           std::string(actor);
}

// ---------------- OrderBook ----------------

bool OrderBook::add_id(std::string id) {
    if (id.empty() || static_cast<int>(orders_.size()) >= cap_) return false;
    orders_.push_back(std::move(id));
    return true;
}
bool OrderBook::add_action(const Act& a) {
    if (static_cast<int>(orders_.size()) >= cap_) return false;
    if (!a.unit.empty() && used_actors_.count(a.unit)) return false;
    if (!a.unit.empty()) used_actors_.insert(a.unit);
    orders_.push_back(a.id);
    return true;
}
bool OrderBook::add_action_target(const Act& a) {
    if (static_cast<int>(orders_.size()) >= cap_) return false;
    if (!a.target.empty() && used_actors_.count(a.target)) return false;
    if (!a.target.empty()) used_actors_.insert(a.target);
    orders_.push_back(a.id);
    return true;
}
bool OrderBook::add_lane(const Act& a, const std::string& lane) {
    if (static_cast<int>(orders_.size()) >= cap_) return false;
    if (used_lanes_.count(lane)) return false;
    used_lanes_.insert(lane);
    if (!a.unit.empty()) used_actors_.insert(a.unit);
    orders_.push_back(a.id);
    return true;
}

}  // namespace volk
