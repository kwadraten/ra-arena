// irontide -- RA Arena C++20 bot, Iraq (side 6).
// Macro: deploy MCV, Soviet build order, Rhino/Flak/Desolator army.
// Combat: focus-fire visible enemies, deathball attack-march to enemy base,
// scouts reveal the map. See README.md.

#include "ra_arena_bot.hpp"

#include <algorithm>
#include <cmath>
#include <cstdint>
#include <string>
#include <string_view>
#include <unordered_map>
#include <unordered_set>
#include <vector>

namespace {

using ra_arena::Value;

// ---------------------------------------------------------------------------
// Type helpers
// ---------------------------------------------------------------------------
bool ends_with(std::string_view s, std::string_view x) {
    return s.size() >= x.size() && s.substr(s.size() - x.size()) == x;
}
bool is_power(std::string_view t) { return ends_with(t, "POWR"); }
bool is_refinery(std::string_view t) { return ends_with(t, "REFN"); }
bool is_barracks(std::string_view t) { return ends_with(t, "PILE") || ends_with(t, "HAND") || t == "YABRCK"; }
bool is_war(std::string_view t) { return ends_with(t, "WEAP"); }
bool is_radar(std::string_view t) { return ends_with(t, "AIRC") || ends_with(t, "ADR") || t == "NAPSIS"; }
bool is_tech(std::string_view t) { return ends_with(t, "TECH"); }
bool is_harv(std::string_view t) { return t == "CMIN" || t == "HARV" || t == "SMIN"; }
bool is_mcv(std::string_view t) { return t == "AMCV" || t == "SMCV" || t == "PCV"; }
bool is_engineer(std::string_view t) { return t == "ENGINEER" || t == "SENGINEER"; }
bool is_dog(std::string_view t) { return t == "DOG" || t == "ADOG"; }

// ---------------------------------------------------------------------------
// Persistent state
// ---------------------------------------------------------------------------
struct State {
    int spawn_x = -1, spawn_y = -1;
    int rally_x = 100, rally_y = 100;
    int enemy_base_x = -1, enemy_base_y = -1;
    long long enemy_base_tick = -100000;
    int enemy_contact_x = -1, enemy_contact_y = -1;
    long long enemy_contact_tick = -100000;
    int mcv_last_x = -1, mcv_last_y = -1, mcv_still = 0, mcv_spiral = 0;
    bool deployed = false;
    long long tick = 0;
    // exploration targets visited (coarse 8x8 sectors)
    std::unordered_set<int> visited_sector;
    int scout_target_x = -1, scout_target_y = -1;
    std::unordered_map<std::string, long long> harv_order_tick;
    int scout_wp = 0;
    long long scout_set_tick = -100000;
};
State S;

// ---------------------------------------------------------------------------
// Order book: enforce per-unit / per-lane / step caps
// ---------------------------------------------------------------------------
struct Book {
    std::vector<std::string> orders;
    std::unordered_set<std::string> used_unit, used_lane;
    long long cap = 128;
    bool push(const Value& a, const char* uf = "unit", const char* lf = nullptr) {
        if ((long long)orders.size() >= cap) return false;
        std::string un = uf ? std::string(a[uf].string()) : "";
        std::string ln = lf ? std::string(a[lf].string()) : "";
        if (!un.empty() && used_unit.count(un)) return false;
        if (!ln.empty() && used_lane.count(ln)) return false;
        std::string id(a["id"].string());
        if (id.empty()) return false;
        orders.push_back(std::move(id));
        if (!un.empty()) used_unit.insert(un);
        if (!ln.empty()) used_lane.insert(ln);
        return true;
    }
    bool push_raw(const std::string& id, const std::string& unit) {
        if ((long long)orders.size() >= cap) return false;
        if (!unit.empty() && used_unit.count(unit)) return false;
        orders.push_back(id);
        if (!unit.empty()) used_unit.insert(unit);
        return true;
    }
};

int count_kind(const std::vector<Value>& b, bool (*p)(std::string_view)) {
    int n = 0; for (const auto& x : b) if (p(x["type"].string())) ++n; return n;
}
bool queued_kind(const std::vector<Value>& pr, bool (*p)(std::string_view)) {
    for (const auto& x : pr) if (p(x["type"].string())) return true; return false;
}
int queued_count(const std::vector<Value>& pr, std::string_view type) {
    int n = 0; for (const auto& x : pr) if (x["type"].string() == type) n += 1 + (int)x["queued"].integer(0);
    return n;
}

// ---------------------------------------------------------------------------
// Building choice: lean aggressive build, expand only after army is up.
// Returns desired building type, gated on affordability in the caller.
// ---------------------------------------------------------------------------
int building_cost(std::string_view t) {
    if (is_power(t)) return 600;
    if (is_refinery(t)) return 2000;
    if (is_barracks(t)) return 500;
    if (is_war(t)) return 2000;
    if (is_radar(t)) return 1000;
    if (is_tech(t)) return 2000;
    return 2000;
}
std::string choose_building(const std::vector<Value>& buildings,
                            const std::vector<Value>& prod, const Value& eco,
                            int army, long long credits) {
    long long out = eco["powerOutput"].integer(0), drain = eco["powerDrain"].integer(0);
    bool low = !eco.is_null() && out < drain + 30;
    auto has = [&](bool (*p)(std::string_view)) { return count_kind(buildings, p) > 0; };
    auto queued = [&](bool (*p)(std::string_view)) { return queued_kind(prod, p); };
    auto cnt = [&](bool (*p)(std::string_view)) { return count_kind(buildings, p); };
    if (low && !queued(is_power)) return "NAPOWR";
    // core tech tree: power -> refinery (free harvester) -> barracks -> war factory.
    if (!has(is_refinery) && !queued(is_refinery)) return "NAREFN";
    if (!has(is_barracks) && !queued(is_barracks)) return "NAHAND";
    if (!has(is_war) && !queued(is_war)) return "NAWEAP";
    // expansion is army-first: a second war factory (tank output) before a second
    // refinery, and only when credits are spare so unit production never starves.
    if (army >= 3 && credits > 3400 && cnt(is_war) < 2 && !queued(is_war)) return "NAWEAP";
    if (army >= 5 && credits > 4200 && cnt(is_refinery) < 2 && !queued(is_refinery)) return "NAREFN";
    if (army >= 5 && credits > 3000 && !has(is_radar) && !queued(is_radar)) return "NARADR";
    if (low && !queued(is_power)) return "NAPOWR";
    return "";
}

// ---------------------------------------------------------------------------
// Unit production
// ---------------------------------------------------------------------------
int unit_cost(std::string_view t) {
    if (t == "HARV") return 1400;
    if (t == "HTNK") return 900;
    if (t == "HTK") return 700;
    if (t == "V3") return 800;
    if (t == "DRON") return 500;
    if (t == "APOC") return 1750;
    if (t == "E2") return 100;
    if (t == "SHK") return 500;
    if (t == "DESO") return 600;
    if (t == "FLAKT") return 300;
    if (t == "DOG") return 200;
    if (t == "IVAN") return 600;
    if (is_engineer(t)) return 500;
    return 1000;
}

void produce_units(const Value& view, Book& bk) {
    const auto& actions = view["actions"].array();
    const auto& units = view["units"].array();
    const auto& buildings = view["buildings"].array();
    const auto& prod = view["production"].array();
    long long credits = view["economy"]["credits"].integer(0);
    bool have_radar = count_kind(buildings, is_radar) > 0;
    bool have_refn = count_kind(buildings, is_refinery) > 0;

    int harv = 0, rhino = 0, flak = 0, deso = 0, flakt = 0, dog = 0, scout = 0;
    for (const auto& u : units) {
        auto t = u["type"].string();
        if (is_harv(t)) ++harv;
        else if (t == "HTNK") ++rhino;
        else if (t == "HTK") ++flak;
        else if (t == "DESO") ++deso;
        else if (t == "FLAKT") ++flakt;
        else if (is_dog(t)) ++dog;
        if (is_dog(t) || t == "DRON") ++scout;
    }

    // vehicle lane
    if (!bk.used_lane.count("vehicle")) {
        std::string want;
        if (have_refn && harv < 2) want = "HARV";
        else if (flak < (rhino + 2) / 3) want = "HTK";
        else want = "HTNK";
        // fall back if desired type not offered
        auto offered = [&](std::string_view t) {
            for (const auto& a : actions)
                if (a["kind"].string() == "produce" && a["category"].string() == "vehicle" && a["type"].string() == t)
                    return true;
            return false;
        };
        if (!offered(want)) {
            if (want == "HTK" && offered("HTNK")) want = "HTNK";
            else if (want == "HARV" && offered("HTNK")) want = "HTNK";
            else want = "";
        }
        if (!want.empty() && queued_count(prod, want) < 2 && credits >= unit_cost(want) + 50) {
            for (const auto& a : actions)
                if (a["kind"].string() == "produce" && a["type"].string() == want) {
                    bk.push(a, nullptr, "category"); break;
                }
        }
    }
    // infantry lane: one scout dog, early flak troopers for rush defence, then
    // desolators once radar is up and credits are healthy. Cheap E2 conscripts
    // form the bulk of the army (cost-effective mass); fall back to them when
    // the desired infantry is not offered.
    if (!bk.used_lane.count("infantry")) {
        std::string want;
        if (dog < 1) want = "DOG";
        else if (flakt < 4 && credits > 400) want = "FLAKT";
        else if (have_radar && deso < 2 && credits > 1400) want = "DESO";
        auto offered = [&](std::string_view t) {
            for (const auto& a : actions)
                if (a["kind"].string() == "produce" && a["category"].string() == "infantry" && a["type"].string() == t)
                    return true;
            return false;
        };
        if (!want.empty() && !offered(want)) {
            if (want == "DOG" && offered("E2")) want = "E2";
            else if (want == "FLAKT" && offered("E2")) want = "E2";
            else want = "";
        }
        if (!want.empty() && queued_count(prod, want) < 1 && credits >= unit_cost(want) + 100) {
            for (const auto& a : actions)
                if (a["kind"].string() == "produce" && a["type"].string() == want) {
                    bk.push(a, nullptr, "category"); break;
                }
        }
    }
}

// ---------------------------------------------------------------------------
// Combat target value
// ---------------------------------------------------------------------------
int target_value(std::string_view t, std::string_view cat) {
    if (is_mcv(t)) return 1200;
    if (is_harv(t)) return 1100;
    if (is_engineer(t)) return 900;
    // kill the enemy's fighting units before its buildings: a live enemy army
    // attrits our push, while buildings alone cannot shoot back.
    if (t == "HTNK" || t == "MTNK" || t == "APOC" || t == "LTNK" || t == "YTNK") return 760;
    if (t == "HTK" || t == "FV") return 720;
    if (t == "DESO" || t == "SHK" || t == "YURI" || t == "MIND") return 740;
    if (cat == "vehicle") return 700;
    if (cat == "aircraft") return 750;
    if (cat == "infantry") return 620;
    if (cat == "building") {
        if (ends_with(t, "CNST")) return 700;
        if (is_war(t) || is_refinery(t) || is_barracks(t)) return 640;
        if (is_power(t)) return 560;
        return 480;
    }
    return 500;
}

// ---------------------------------------------------------------------------
// Main decision
// ---------------------------------------------------------------------------
// march / attack_march endpoints must be a cell present in this step's terrain
// samples; an off-sample endpoint is an invalid_action forfeit. Snap any desired
// target to the nearest sampled cell so requests stay legal even when exploring.
std::pair<int, int> snap_to_terrain(const Value& view, int tx, int ty) {
    long long best = (1LL << 60); int rx = tx, ry = ty;
    for (const auto& c : view["terrain"].array()) {
        int x = (int)c["x"].integer(), y = (int)c["y"].integer();
        long long dx = x - tx, dy = y - ty, d = dx * dx + dy * dy;
        if (d < best) { best = d; rx = x; ry = y; }
        if (d == 0) break;
    }
    return {rx, ry};
}

// A raw `r:<tick>:<kind>:<actor>` request is only legal when <kind> appears in
// the actor's capabilities this step. Newly produced / initializing units may
// omit capabilities entirely; requesting a march for them forfeits the step.
bool has_cap(const Value& u, const char* kind) {
    for (const auto& c : u["capabilities"].array())
        if (c.string() == kind) return true;
    return false;
}

std::vector<std::string> decide(const Value& view) {
    Book bk;
    bk.cap = view["maxOrdersPerStep"].integer(128);
    if (bk.cap < 1) bk.cap = 1;
    S.tick = view["tick"].integer();
    const auto& actions = view["actions"].array();
    const auto& units = view["units"].array();
    const auto& buildings = view["buildings"].array();
    const auto& enemies = view["enemies"].array();
    const auto& prod = view["production"].array();
    const auto& eco = view["economy"];
    S.rally_x = (int)view["rally"][0].integer(100);
    S.rally_y = (int)view["rally"][1].integer(100);

    // base center
    int bx = 0, by = 0, nb = 0;
    for (const auto& b : buildings) { bx += (int)b["x"].integer(); by += (int)b["y"].integer(); ++nb; }
    if (nb) { bx /= nb; by /= nb; }

    // record spawn + enemy intel
    std::string mcv; int mx = 0, my = 0; const Value* mcv_u = nullptr;
    for (const auto& u : units) {
        if (is_mcv(u["type"].string())) { mcv = std::string(u["id"].string()); mx = (int)u["x"].integer(); my = (int)u["y"].integer(); mcv_u = &u; }
    }
    if (S.spawn_x < 0 && !mcv.empty()) { S.spawn_x = mx; S.spawn_y = my; }
    for (const auto& e : enemies) {
        int ex = (int)e["x"].integer(), ey = (int)e["y"].integer();
        if (e["category"].string() == "building") {
            S.enemy_base_x = ex; S.enemy_base_y = ey; S.enemy_base_tick = S.tick;
        } else {
            S.enemy_contact_x = ex; S.enemy_contact_y = ey; S.enemy_contact_tick = S.tick;
        }
    }

    // 1. MCV deploy / march (only the MCV, once)
    bool dep = false;
    if (!S.deployed) {
        for (const auto& a : actions)
            if (a["kind"].string() == "deploy" && is_mcv(a["type"].string())) {
                bk.push(a); dep = true; S.deployed = true; break;
            }
    }
    if (!dep && !mcv.empty() && !S.deployed) {
        if (mx == S.mcv_last_x && my == S.mcv_last_y) ++S.mcv_still; else { S.mcv_still = 0; S.mcv_last_x = mx; S.mcv_last_y = my; }
        int tx = S.rally_x, ty = S.rally_y;
        if (S.mcv_still > 25) {
            S.mcv_still = 0; ++S.mcv_spiral;
            static const int dx[] = {8, -8, 0, 0, 12, -12, 8, -8};
            static const int dy[] = {0, 0, 8, -8, 8, -8, -12, 12};
            int i = S.mcv_spiral % 8; tx += dx[i]; ty += dy[i];
        }
        if (mcv_u && has_cap(*mcv_u, "march"))
            bk.push_raw("r:" + std::to_string(S.tick) + ":march:" + mcv + ":" + std::to_string(tx) + ":" + std::to_string(ty), mcv);
    }

    // 2. place ready building (single, nearest base center)
    {
        const Value* best = nullptr; long long bd = (1LL << 60);
        for (const auto& a : actions) if (a["kind"].string() == "place") {
            long long dx = a["x"].integer() - bx, dy = a["y"].integer() - by, d = dx * dx + dy * dy;
            if (d < bd) { bd = d; best = &a; }
        }
        if (best) bk.push(*best, nullptr, nullptr);
    }

    // 3. building production (affordability-gated)
    {
        int army_early = 0;
        for (const auto& u : units) {
            auto t = u["type"].string();
            if (!is_harv(t) && !is_mcv(t) && !is_engineer(t) && !is_dog(t)) ++army_early;
        }
        long long credits = eco["credits"].integer(0);
        std::string want = choose_building(buildings, prod, eco, army_early, credits);
        if (!want.empty() && credits >= building_cost(want) + 200) {
            for (const auto& a : actions)
                if (a["kind"].string() == "produce" && a["category"].string() == "building" && a["type"].string() == want) {
                    bk.push(a, nullptr, "category"); break;
                }
        }
    }

    // 4. unit production
    produce_units(view, bk);

    // 5. harvesters: let them complete mining trips. Re-ordering every step
    // makes them oscillate between adjacent ore cells and never fill cargo.
    {
        std::unordered_map<std::string, int> cargo;
        for (const auto& u : units)
            if (is_harv(u["type"].string())) cargo[std::string(u["id"].string())] = (int)u["cargo"].integer(0);
        for (const auto& a : actions) {
            if (a["kind"].string() != "harvest") continue;
            std::string un(a["unit"].string());
            if (un.empty() || bk.used_unit.count(un)) continue;
            if (cargo.count(un) && cargo[un] > 0) continue;  // loaded: let it return
            auto it = S.harv_order_tick.find(un);
            if (it != S.harv_order_tick.end() && S.tick - it->second < 45) continue;
            if (bk.push(a)) S.harv_order_tick[un] = S.tick;
        }
    }

    // --- combat ---
    // objective selection
    int obj_x = S.rally_x, obj_y = S.rally_y;
    bool have_enemy_base = (S.tick - S.enemy_base_tick) < 900 && S.enemy_base_x >= 0;
    bool have_contact = (S.tick - S.enemy_contact_tick) < 300 && S.enemy_contact_x >= 0;
    if (have_enemy_base) { obj_x = S.enemy_base_x; obj_y = S.enemy_base_y; }
    else if (have_contact) { obj_x = S.enemy_contact_x; obj_y = S.enemy_contact_y; }
    else if (S.spawn_x >= 0) { obj_x = 2 * S.rally_x - S.spawn_x; obj_y = 2 * S.rally_y - S.spawn_y; }

    // count army + detect base threat
    int army = 0; bool base_threat = false;
    int threat_x = 0, threat_y = 0;
    for (const auto& u : units) {
        auto t = u["type"].string();
        if (is_harv(t) || is_mcv(t) || is_engineer(t) || is_dog(t)) continue;
        ++army;
    }
    for (const auto& e : enemies) {
        if (e["category"].string() == "building") continue;
        int ex = (int)e["x"].integer(), ey = (int)e["y"].integer();
        long long dx = ex - bx, dy = ey - by;
        if (nb && dx * dx + dy * dy < 18 * 18) { base_threat = true; threat_x = ex; threat_y = ey; }
    }
    bool attack_mode = have_enemy_base || base_threat || army >= 14;
    if (base_threat) { obj_x = threat_x; obj_y = threat_y; }

    // staging point: base offset toward objective
    int stx = bx, sty = by;
    if (nb) {
        int dx = obj_x - bx, dy = obj_y - by;
        int len = std::max(1, (int)std::sqrt((double)(dx * dx + dy * dy)));
        stx = bx + dx * 4 / len; sty = by + dy * 4 / len;
    }
    // snap march targets to sampled terrain cells (off-sample endpoint = forfeit)
    auto [ox, oy] = snap_to_terrain(view, obj_x, obj_y);
    auto [sxx, syy] = snap_to_terrain(view, stx, sty);
    auto [bxx, byy] = snap_to_terrain(view, bx, by);

    // per-unit combat orders
    // gather best attack candidate per unit
    std::unordered_map<std::string, const Value*> best_attack;
    std::unordered_map<std::string, int> best_score;
    for (const auto& a : actions) {
        if (a["kind"].string() != "attack") continue;
        std::string un(a["unit"].string());
        // find target value
        std::string tgt(a["target"].string());
        int val = 350, hp = 100;
        for (const auto& e : enemies) if (e["id"].string() == tgt) {
            val = target_value(e["type"].string(), e["category"].string());
            hp = (int)e["health"].integer(100);
            break;
        }
        int score = val * 4 - hp;  // prefer high value, low hp
        auto it = best_score.find(un);
        if (it == best_score.end() || score > it->second) { best_score[un] = score; best_attack[un] = &a; }
    }

    for (const auto& u : units) {
        auto t = u["type"].string();
        std::string id(u["id"].string());
        if (is_harv(t) || is_mcv(t) || is_engineer(t)) continue;
        if (bk.used_unit.count(id)) continue;
        bool is_scout = is_dog(t) || t == "DRON";
        // attack visible enemy if possible
        auto it = best_attack.find(id);
        if (it != best_attack.end()) { bk.push(*it->second); continue; }
        // Only march units that actually advertise attack_march this step;
        // a request for a unit lacking the capability forfeits the whole step.
        if (!has_cap(u, "attack_march")) continue;
        if (is_scout) {
            // sweep the map to locate the enemy base; converge once found.
            int sx, sy;
            if (have_enemy_base) { sx = ox; sy = oy; }
            else {
                if (S.tick - S.scout_set_tick > 80) { S.scout_wp = (S.scout_wp + 1) % 8; S.scout_set_tick = S.tick; }
                static const int sdx[] = {55, -55, 0, 0, 55, -55, 55, -55};
                static const int sdy[] = {0, 0, 55, -55, 55, -55, -55, 55};
                auto [wx, wy] = snap_to_terrain(view, S.rally_x + sdx[S.scout_wp], S.rally_y + sdy[S.scout_wp]);
                sx = wx; sy = wy;
            }
            bk.push_raw("r:" + std::to_string(S.tick) + ":attack_march:" + id + ":" + std::to_string(sx) + ":" + std::to_string(sy), id);
            continue;
        }
        // pull badly damaged units back to base to preserve the army
        int hp = (int)u["health"].integer(100);
        if (hp < 25 && !base_threat && nb) {
            bk.push_raw("r:" + std::to_string(S.tick) + ":attack_march:" + id + ":" + std::to_string(bxx) + ":" + std::to_string(byy), id);
            continue;
        }
        if (attack_mode) {
            bk.push_raw("r:" + std::to_string(S.tick) + ":attack_march:" + id + ":" + std::to_string(ox) + ":" + std::to_string(oy), id);
        } else {
            // stage near base (attack_march is lenient about landing cells, but the
            // endpoint must still be a sampled terrain cell)
            bk.push_raw("r:" + std::to_string(S.tick) + ":attack_march:" + id + ":" + std::to_string(sxx) + ":" + std::to_string(syy), id);
        }
    }

    return bk.orders;
}

}  // namespace

int main() {
    return ra_arena::run(decide, {"irontide", "1.0.0"});
}