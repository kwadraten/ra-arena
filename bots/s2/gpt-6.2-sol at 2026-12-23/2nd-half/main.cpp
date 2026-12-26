#include "bot.hpp"

#include <charconv>
#include <climits>
#include <tuple>
#include <unordered_set>

namespace bot {
namespace {

std::vector<Obj> objects(const Value& rows) {
    std::vector<Obj> result;
    result.reserve(rows.array().size());
    for (const auto& j : rows.array()) {
        const Pos p = pos(j);
        const auto id = j["id"].string();
        if (id.empty() || !p.valid()) continue;
        result.push_back({
            &j, id, j["type"].string(), j["category"].string(), j["mission"].string(),
            j["owner"].string(), p, {int(j["destinationX"].integer(-1)),
            int(j["destinationY"].integer(-1))}, int(j["health"].integer(100)),
            int(j["veterancy"].integer(0)), j["deployed"].boolean(), j["moving"].boolean(),
            j["online"].boolean(true), j["underConstruction"].boolean()
        });
    }
    return result;
}

int fallback_price(Str t) {
    if (one_of(t, {"GAREFN", "GAWEAP", "GATECH", "GTGCAN", "CARRIER", "BFRT"})) return 2000;
    if (one_of(t, {"GAPOWR"})) return 800;
    if (one_of(t, {"GAPILE", "ENGINEER", "GAPILL", "DLPH"})) return 500;
    if (one_of(t, {"GAYARD", "GAAIRC", "DEST", "GHOST", "NASAM", "MGTK", "SHAD"})) return 1000;
    if (one_of(t, {"MTNK"})) return 700;
    if (t == "LCRF") return 900;
    if (one_of(t, {"GGI"})) return 400;
    if (one_of(t, {"E1", "ADOG"})) return 200;
    if (one_of(t, {"SREF", "AEGIS", "ORCA", "BEAG"})) return 1200;
    if (one_of(t, {"FV", "ROBO", "GAROBO"})) return 600;
    if (one_of(t, {"CMIN"})) return 1400;
    if (one_of(t, {"TANY", "CLEG"})) return 1500;
    if (one_of(t, {"GAWEAT"})) return 5000;
    if (one_of(t, {"GACSPH"})) return 2500;
    if (one_of(t, {"AMCV"})) return 3000;
    return 650;
}

bool is_yard(Str t) { return one_of(t, {"GACNST", "NACNST", "YACNST"}); }
template <typename Map> const typename Map::mapped_type* lookup(const Map& m, Str k) {
    const auto i = m.find(k);
    return i == m.end() ? nullptr : &i->second;
}

} // namespace

bool Obj::has(Str cap) const {
    if (!j) return false;
    for (const auto& a : (*j)["capabilities"].array()) if (a.string() == cap) return true;
    return false;
}
bool is_mcv(Str t) { return one_of(t, {"AMCV", "SMCV", "PCV"}); }
bool is_miner(Str t) { return one_of(t, {"CMIN", "HARV", "SMIN", "SLAV"}); }
bool is_engineer(Str t) { return one_of(t, {"ENGINEER", "SENGINEER", "YENGINEER"}); }
bool is_building(const Obj& u) { return u.category == "building" || u.category == "defense"; }
bool is_air(const Obj& u) {
    return u.category == "aircraft" || one_of(u.type, {"ORCA", "BEAG", "ZEP", "SHAD", "DISK",
           "JUMPJET", "HORNET", "ASW", "PDPLANE", "SPYP", "V3ROCKET", "DMISL", "CMISL"}) ||
           (u.type == "SCHP" && !u.deployed);
}
bool is_ship(const Obj& u) {
    return u.category == "naval" || one_of(u.type, {"DEST", "AEGIS", "DLPH", "CARRIER", "HYD",
                                                  "SUB", "DRED", "BSUB", "SAPC", "LCRF", "YHVR"});
}
bool is_armed_building(Str t) {
    return one_of(t, {"GTGCAN", "ATESLA", "TESLA", "NALASR", "GAPILL", "YAGGUN", "NATBNK",
                      "NABNKR", "YAPSYT", "NASAM", "NAFLAK"});
}
bool is_combat(const Obj& u) {
    if (is_building(u)) return is_armed_building(u.type);
    if (u.type.empty() || is_mcv(u.type) || is_miner(u.type) || is_engineer(u.type)) return false;
    return !one_of(u.type, {"LCRF", "SAPC", "YHVR", "SHAD", "SPY", "UFO", "PDPLANE", "SPYP",
                            "HORNET", "ASW", "V3ROCKET", "DMISL", "CMISL", "CAOS"})
           && !(u.type == "FV" && u.j && (*u.j)["mode"].string() == "repair");
}
Move mobility(const Obj& u) {
    if (is_air(u)) return Move::Air;
    if (one_of(u.type, {"GHOST", "TANY", "SEAL", "ROBO", "LCRF", "SAPC", "YHVR"}))
        return Move::Amphibious;
    if (is_ship(u)) return Move::Water;
    if (u.category == "infantry") return Move::Foot;
    return Move::Land;
}

double strength(const Obj& u) {
    if (!is_combat(u)) return 0.;
    const auto t = u.type;
    double s = 0.75;
    if (one_of(t, {"HTNK", "TNKD"})) s = 1.5;
    else if (one_of(t, {"MTNK", "LTNK", "ROBO"})) s = 1.;
    else if (t == "MGTK") s = 1.6;
    else if (one_of(t, {"APOC", "MIND", "BFRT"})) s = 2.5;
    else if (one_of(t, {"TELE", "YURI", "YURIPR", "YAPSYT"})) s = 1.55;
    else if (one_of(t, {"SREF", "V3"})) s = 1.25;
    else if (one_of(t, {"GTGCAN"})) s = 3.7;
    else if (one_of(t, {"ATESLA", "TESLA"})) s = 2.1;
    else if (one_of(t, {"NASAM", "NAFLAK", "AEGIS"})) s = 0.3;
    else if (one_of(t, {"DEST", "SUB", "DLPH"})) s = 1.25;
    else if (one_of(t, {"DRED", "BSUB", "CARRIER"})) s = 2.3;
    else if (one_of(t, {"FV", "HTK", "TRIF"}))
        s = t == "FV" && u.j && (*u.j)["occupants"].integer() > 0 ? 1.18 : 0.65;
    else if (one_of(t, {"DESO", "TANY", "GHOST", "BORIS"})) s = 0.95;
    else if (one_of(t, {"DOG", "ADOG"})) s = 0.22;
    else if (one_of(t, {"GGI", "SHK"})) s = 0.56;
    else if (u.category == "infantry") s = 0.28;
    if (!u.online || u.constructing) s *= 0.3;
    return s * (0.25 + 0.75 * std::clamp(u.hp, 5, 100) / 100.) * (1 + 0.17 * u.veteran);
}

Ctx::Ctx(const Value& view, const ra_arena::MatchCache& cache)
    : v(view), rules(cache), units(objects(v["units"])), buildings(objects(v["buildings"])),
      enemies(objects(v["enemies"])), neutrals(objects(v["neutralBuildings"])) {
    frame = int(v["frame"].integer());
    tick = int(v["tick"].integer());
    limit = std::clamp(int(v["maxOrdersPerStep"].integer(1)), 1, 128);
    cash = std::max(0, int(v["economy"]["credits"].integer()));
    power = int(v["economy"]["powerOutput"].integer() - v["economy"]["powerDrain"].integer());
    super = rules.options()["superWeapons"].boolean(true);
    explored = v["exploredTerrain"].is_array();
    rally = {int(v["rally"][0].integer(-1)), int(v["rally"][1].integer(-1))};
    const Str m = rules.info()["mode"]["id"].string();
    const auto& mapInfo = rules.info()["map"];
    const Str map = mapInfo["name"].string();
    if (m == "meatgrind" || (m.empty() && one_of(map, {"TOUROFEGYPT.MAP", "TourOfEgypt.MAP"})))
        mode = Mode::Meat;
    else if (m == "navalwar" || (m.empty() && one_of(map, {"XTsunami.MAP", "XTSUNAMI.MAP"})))
        mode = Mode::Naval;
    else if (m == "megawealth" || (m.empty() && map == "XMP10S4.MAP"))
        mode = Mode::Wealth;
    // The unconfigured rally is identical across rooms. In rx-ry coordinates,
    // the midpoint of the stock diamond is a stronger scouting/assembly bias.
    if (mapInfo["coordinates"].string() == "rx-ry" && (!rally.valid() || rally == Pos{93, 106})) {
        const auto w = mapInfo["width"].integer(), h = mapInfo["height"].integer();
        if (w >= 16 && w <= 256 && h >= 16 && h <= 256) {
            const int mid = int((w + h) / 2);
            rally = {mid, mid};
        }
    }

    own_.reserve(units.size() + buildings.size());
    hostile_.reserve(enemies.size());
    neutral_.reserve(neutrals.size());
    for (const auto& b : buildings) {
        own_.emplace(b.id, &b);
        ++counts_[b.type];
        if (!home.valid() && is_yard(b.type)) home = b.p;
    }
    for (const auto& u : units) {
        own_.emplace(u.id, &u);
        ++counts_[u.type];
        if (!home.valid() && is_mcv(u.type)) home = u.p;
        ourForce += strength(u);
    }
    if (!home.valid() && !buildings.empty()) home = buildings.front().p;
    if (!home.valid()) home = units.empty() ? rally : units.front().p;

    double bScore = -1e9;
    for (const auto& e : enemies) {
        hostile_.emplace(e.id, &e);
        const double s = strength(e);
        enemyForce += s;
        if (!is_building(e) && cheb(e.p, home) <= 29) enemyNear += s;
        if (is_air(e) && is_combat(e)) ++enemyAir;
        if (is_ship(e) && is_combat(e)) ++enemyShips;
        const auto t = e.type;
        if ((!is_building(e) && !is_mcv(t)) || t.starts_with("CA")) continue;
        double score = is_yard(t) ? 100. : (is_mcv(t) ? 85. : 20.);
        if (t.ends_with("WEAP") || t.ends_with("YARD") || t.ends_with("REFN")) score += 9;
        if (is_armed_building(t)) score -= 8;
        score -= 0.13 * dist(e.p, home);
        if (score > bScore) { bScore = score; enemyBase = e.p; }
    }
    for (const auto& n : neutrals) neutral_.emplace(n.id, &n);
    for (const auto& pl : v["players"].array()) {
        if (!pl["own"].boolean() && !pl["defeated"].boolean()) enemyCountry = pl["country"].string();
    }

    available = cash;
    for (const auto& p : v["production"].array()) {
        const Str t = p["type"].string();
        if (t.empty()) continue;
        const int q = std::clamp(int(p["queued"].integer()), 0, 128);
        pending_[t] += q + 1;
        if (p["state"].string() != "ready") {
            const int old = std::clamp(int(p["progress"].integer()), 0, 100);
            available -= (100 - old) * price(t, fallback_price(t)) / 100;
        }
    }
    available = std::max(available, 0);
    for (const auto& a : v["actions"].array()) {
        if (a["kind"].string() == "produce") offers_.try_emplace(a["type"].string(), &a);
    }
}

int Ctx::count(Str type) const { const auto p = lookup(counts_, type); return p ? *p : 0; }
int Ctx::pending(Str type) const { const auto p = lookup(pending_, type); return p ? *p : 0; }
bool Ctx::busy(Str cat) const {
    for (const auto& p : v["production"].array()) {
        if (p["category"].string() == cat && !p["type"].string().empty()) return true;
    }
    return false;
}
int Ctx::price(Str type, int fallback) const {
    const auto* r = rules.type(type);
    return r ? std::max(0, int((*r)["price"].integer(fallback))) : fallback;
}
const Obj* Ctx::own(Str id) const { const auto p = lookup(own_, id); return p ? *p : nullptr; }
const Obj* Ctx::enemy(Str id) const { const auto p = lookup(hostile_, id); return p ? *p : nullptr; }
const Obj* Ctx::neutral(Str id) const { const auto p = lookup(neutral_, id); return p ? *p : nullptr; }
const Value* Ctx::offer(Str type) const { const auto p = lookup(offers_, type); return p ? *p : nullptr; }

Book::Book(const Ctx& c, const Nav& n) : c_(c), n_(n) {
    all_.reserve(std::min<std::size_t>(c.units.size() + c.buildings.size() + 32, 512));
}
void Book::add(const Value& a, int priority, int cost) {
    const auto id = a["id"].string(), kind = a["kind"].string(), actor = a["unit"].string();
    if (id.empty() || kind.empty() || kind == "wait" || (!actor.empty() && !c_.own(actor))) return;
    const bool factory = one_of(kind, {"produce", "hold", "resume", "cancel", "place"});
    const Str lane = factory ? a["category"].string() : Str{};
    if (factory && lane.empty()) return;
    if (kind == "produce" && cost == 0) cost = c_.price(a["type"].string(), fallback_price(a["type"].string()));
    const Str channel = kind == "detonate" ? a["target"].string() : actor;
    all_.push_back({std::string(id), channel, lane, kind, pos(a), priority, std::max(0, cost)});
}
void Book::produce(Str type, int priority, int cost) {
    if (const auto* a = c_.offer(type)) add(*a, priority, cost);
}
void Book::march(const Obj& u, Pos p, bool attack, int priority) {
    if (attack && (u.has("attack_march") || u.has("attack_move"))) {
        cell(u, u.has("attack_march") ? "attack_march" : "attack_move", p, priority);
    } else {
        cell(u, u.has("march") ? "march" : "move", p, priority);
    }
}
void Book::cell(const Obj& u, Str verb, Pos p, int priority) {
    const Obj* actor = c_.own(u.id);
    if (!actor || !p.valid() || !actor->has(verb)) return;
    const bool sample = n_.live_sample(p);
    if (!sample && (!c_.explored || !n_.interior(p))) return;
    if (one_of(verb, {"march", "attack_march", "move", "attack_move"}) && !n_.goal_ok(p)) return;
    std::string id;
    if (verb == "march" && (c_.explored || sample)) id = rq::march(c_.tick, u.id, p.x, p.y);
    else if (verb == "attack_march" && (c_.explored || sample)) id = rq::attack_march(c_.tick, u.id, p.x, p.y);
    else if (verb == "move" && sample) id = rq::move(c_.tick, u.id, p.x, p.y);
    else if (verb == "attack_move" && sample) id = rq::attack_move(c_.tick, u.id, p.x, p.y);
    else if (verb == "guard_cell" && sample) id = rq::guard_cell(c_.tick, u.id, p.x, p.y);
    else if (verb == "set_rally" && sample) id = rq::set_rally(c_.tick, u.id, p.x, p.y);
    if (id.size() > 96 || id.empty()) return;
    all_.push_back({std::move(id), actor->id, {}, verb, p, priority, 0});
}
void Book::target(const Obj& u, Str verb, const Obj& t, int priority) {
    const Obj* actor = c_.own(u.id);
    if (!actor || u.id == t.id || !actor->has(verb)) return;
    const Obj* same = c_.own(t.id);
    const Obj* enemy = c_.enemy(t.id);
    const Obj* neutral = c_.neutral(t.id);
    std::string id;
    if (verb == "move_target" && (same || enemy || neutral)) id = rq::move_target(c_.tick, u.id, t.id);
    else if (verb == "attack_move_target" && enemy) id = rq::attack_move_target(c_.tick, u.id, t.id);
    else if (verb == "guard_target" && same) id = rq::guard_target(c_.tick, u.id, t.id);
    else if (verb == "garrison" && ((same && is_building(*same)) || (neutral && is_building(*neutral))))
        id = rq::garrison(c_.tick, u.id, t.id);
    else if (verb == "plant_c4" && enemy && is_building(*enemy)) id = rq::plant_c4(c_.tick, u.id, t.id);
    else if (verb == "board" && same && same->j && (*same->j)["capacity"].integer() > 0)
        id = rq::board(c_.tick, u.id, t.id);
    else if (verb == "enter" && same && is_building(*same)) id = rq::enter(c_.tick, u.id, t.id);
    if (id.size() > 96 || id.empty()) return;
    all_.push_back({std::move(id), actor->id, {}, verb, t.p, priority, 0});
}
void Book::self(const Obj& u, Str verb, int priority) {
    const Obj* actor = c_.own(u.id);
    if (!actor || !actor->has(verb)) return;
    std::string id;
    if (verb == "stop") id = rq::stop(c_.tick, u.id);
    else if (verb == "guard") id = rq::guard(c_.tick, u.id);
    else if (verb == "scatter") id = rq::scatter(c_.tick, u.id);
    else if (verb == "power_toggle") id = rq::power_toggle(c_.tick, u.id);
    else if (verb == "primary_factory") id = rq::primary_factory(c_.tick, u.id);
    if (id.size() > 96 || id.empty()) return;
    all_.push_back({std::move(id), actor->id, {}, verb, {}, priority, 0});
}

void Book::keep(const Obj& u, int priority) {
    if (const auto* actor = c_.own(u.id)) all_.push_back({{}, actor->id, {}, "keep", {}, priority, 0});
}
void Book::superweapon(Str type, Pos p, int priority) {
    for (const auto& sw : c_.v["superweapons"].array()) {
        if (sw["type"].string() != type) continue;
        std::string id;
        const auto mode = sw["target"].string();
        if (mode == "none" && !p.valid()) id = rq::superweapon(c_.tick, type);
        else if (mode == "cell" && p.valid() && (n_.sampled(p) || (c_.explored && n_.interior(p))))
            id = rq::superweapon(c_.tick, type, p.x, p.y);
        if (!id.empty() && id.size() <= 96) all_.push_back({std::move(id), {}, "@sw", "superweapon", p, priority, 0});
        return;
    }
}
std::vector<std::string> Book::finish() {
    std::stable_sort(all_.begin(), all_.end(), [](const Proposal& a, const Proposal& b) { return a.score > b.score; });
    std::unordered_set<Str> actors, lanes;
    std::vector<Pos> placed, walls;
    std::vector<std::string> out;
    out.reserve(std::min<std::size_t>(c_.limit, all_.size()));
    actors.reserve(out.capacity());
    int cash = c_.cash;
    for (auto& a : all_) {
        if (out.size() == std::size_t(c_.limit)) break;
        if (a.cost > cash || (!a.lane.empty() && lanes.contains(a.lane)) ||
                (!a.actor.empty() && actors.contains(a.actor))) continue;
        if (a.kind == "keep") {
            actors.insert(a.actor);
            continue;
        }
        if (a.kind == "place") {
            if (std::any_of(placed.begin(), placed.end(), [&](Pos p) { return cheb(a.p, p) < 4; })) continue;
            placed.push_back(a.p);
        }
        if (a.kind == "sell_wall") {
            if (std::find(walls.begin(), walls.end(), a.p) != walls.end()) continue;
            walls.push_back(a.p);
        }
        cash -= a.cost;
        if (!a.actor.empty()) actors.insert(a.actor);
        if (!a.lane.empty()) lanes.insert(a.lane);
        out.push_back(std::move(a.id));
    }
    return out;
}

namespace {
struct Game {
    ra_arena::MatchCache rules;
    Nav nav;
    Pos lastBase;
    int lastSeen = -100000;
    int lastTick = -1;
    std::vector<std::string> issued;

    void recover(const Ctx& c) {
        for (const auto& r : c.v["orderResults"].array()) {
            if (r["tick"].integer(-2) != lastTick || r["reason"].string() != "engine_validation") continue;
            const auto ix = r["index"].integer(-1);
            if (ix < 0 || std::size_t(ix) >= issued.size()) continue;
            const Str s = issued[std::size_t(ix)];
            if (!s.starts_with("r:")) continue;
            const auto a = s.find(':', 2), z = s.rfind(':');
            if (a == Str::npos || z == Str::npos || z <= a) continue;
            const auto b = s.find(':', a + 1), y = s.rfind(':', z - 1);
            if (b == Str::npos || y == Str::npos || y <= b) continue;
            if (!one_of(s.substr(a+1, b-a-1), {"march", "attack_march", "move", "attack_move"})) continue;
            Pos p;
            const auto px = std::from_chars(s.data()+y+1, s.data()+z, p.x);
            const auto py = std::from_chars(s.data()+z+1, s.data()+s.size(), p.y);
            if (px.ec == std::errc{} && py.ec == std::errc{} && p.valid())
                nav.avoid_goal(p, c.frame + 5400);
        }
    }

    std::vector<std::string> operator()(const Value& view) {
        Ctx c(view, rules);
        if (c.enemyBase.valid()) {
            lastBase = c.enemyBase;
            lastSeen = c.frame;
        } else if (c.frame - lastSeen < 6000) c.enemyBase = lastBase;
        nav.update(c);
        recover(c);
        Book book(c, nav);
        economy(c, nav, book);
        if (c.mode == Mode::Wealth) {
            airlift(c, nav, book);
            if (c.frame >= 5700) landing(c, nav, book);
        }
        mechanize(c, nav, book);
        support(c, nav, book);
        raids(c, nav, book);
        coast(c, nav, book);
        fortress(c, nav, book);
        tactics(c, nav, book);
        auto orders = book.finish();
        issued = orders;
        lastTick = c.tick;
        return orders;
    }
};
} // namespace
} // namespace bot

int main() {
    bot::Game game;
    return ra_arena::run(game, {.name = "mistral-2", .version = "2.0.0", .cache = &game.rules});
}
