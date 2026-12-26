#include "bot.hpp"

#include <algorithm>
#include <cctype>
#include <cmath>
#include <limits>
#include <optional>
#include <string>
#include <string_view>
#include <unordered_map>
#include <unordered_set>
#include <utility>
#include <vector>

namespace bot {
namespace {

struct ActRef {
    const Value* v = nullptr;
    Str id, kind, unit, type, category, target;
    int x = -1, y = -1;
};

std::vector<ActRef> collect_actions(const Ctx& c) {
    std::vector<ActRef> out;
    out.reserve(c.v["actions"].array().size());
    for (const auto& a : c.v["actions"].array()) {
        ActRef r;
        r.v = &a;
        r.id = a["id"].string();
        r.kind = a["kind"].string();
        r.unit = a["unit"].string();
        r.type = a["type"].string();
        r.category = a["category"].string();
        r.target = a["target"].string();
        r.x = int(a["x"].integer(-1));
        r.y = int(a["y"].integer(-1));
        if (!r.id.empty() && !r.kind.empty() && r.kind != "wait") out.push_back(r);
    }
    return out;
}

bool ieq(Str a, Str b) {
    if (a.size() != b.size()) return false;
    for (std::size_t i = 0; i < a.size(); ++i) {
        const unsigned char x = static_cast<unsigned char>(a[i]);
        const unsigned char y = static_cast<unsigned char>(b[i]);
        if (std::tolower(x) != std::tolower(y)) return false;
    }
    return true;
}

const ActRef* find_action(const std::vector<ActRef>& acts, Str kind, Str unit, Str target) {
    for (const auto& a : acts) {
        if (a.kind != kind) continue;
        if (!unit.empty() && a.unit != unit) continue;
        if (!target.empty() && a.target != target) continue;
        return &a;
    }
    return nullptr;
}

const ActRef* find_cell_action(const std::vector<ActRef>& acts, Str kind, Str unit, int x, int y) {
    for (const auto& a : acts) {
        if (a.kind != kind) continue;
        if (!unit.empty() && a.unit != unit) continue;
        if (a.x == x && a.y == y) return &a;
    }
    return nullptr;
}

bool has_capture_candidate(const std::vector<ActRef>& acts, Str target) {
    for (const auto& a : acts)
        if (a.kind == "capture" && a.target == target) return true;
    return false;
}

struct RawUnit {
    bool has_ammo = false;
    int ammo = -1;
    bool has_reloading = false;
    bool reloading = false;
    bool has_cargo = false;
    int cargo = -1;
    std::string mode;
    std::string target;
};

std::unordered_map<std::string, RawUnit> collect_raw_units(const Ctx& c) {
    std::unordered_map<std::string, RawUnit> out;
    for (const auto& j : c.v["units"].array()) {
        const Str id = j["id"].string();
        if (id.empty()) continue;
        RawUnit r;
        if (j["ammo"].is_number()) {
            r.has_ammo = true;
            r.ammo = int(j["ammo"].integer());
        }
        if (j["reloading"].is_boolean()) {
            r.has_reloading = true;
            r.reloading = j["reloading"].boolean();
        }
        if (j["cargo"].is_number()) {
            r.has_cargo = true;
            r.cargo = int(j["cargo"].integer());
        }
        if (j["mode"].is_string()) r.mode = std::string(j["mode"].string());
        if (j["target"].is_string()) r.target = std::string(j["target"].string());
        out.emplace(std::string(id), std::move(r));
    }
    return out;
}

struct MinerMemo {
    Pos last{-1, -1};
    int lastFrame = -100000;
    int lastCargo = -999;
    bool haveCargo = false;
    int sameSteps = 0;
    int lastOrder = -100000;
    Pos evacTarget{-1, -1};
    int evacUntil = -100000;
    Pos lastEvac{-1, -1};
};

struct EngMemo {
    int lastOrder = -100000;
    Pos lastTarget{-1, -1};
    std::string targetId;
};

struct AirMemo {
    std::string target;
    int lastOrder = -100000;
};

struct RepairMemo {
    int lastHp = -1;
    int lastFrame = -100000;
    int lastOrder = -100000;
    int damagedSince = -1;
};

struct ToolMemo {
    std::string target;
    int lastOrder = -100000;
    int lastHp = -1;
};

struct EnemyMemo {
    Pos p{-1, -1};
    std::string type;
    int frame = -100000;
};

struct ChronoMemo {
    bool active = false;
    Pos source{-1, -1};
    Pos dest{-1, -1};
    int frame = -100000;
    int ticks = 0;
};

struct SupportMemo {
    int lastTick = -1;
    std::unordered_map<std::string, MinerMemo> miners;
    std::unordered_map<std::string, EngMemo> engineers;
    std::unordered_map<std::string, AirMemo> aircraft;
    std::unordered_map<int, RepairMemo> repairs;
    std::unordered_map<std::string, ToolMemo> tools;
    std::vector<EnemyMemo> enemyBuildings;
    std::unordered_map<int, int> gemSeen;
    ChronoMemo chrono;
};

SupportMemo& memo() {
    static SupportMemo m;
    return m;
}

bool is_useful_neutral(Str t) {
    return one_of(t, {"CAOILD", "CAPOWR", "CAOUTP", "CAAIRP", "CAMACH",
                      "CATHOSP", "CAHOSP", "CASLAB"});
}

bool is_known_capturable(Str t) {
    return one_of(t, {"CAOILD", "CAPOWR", "CAOUTP", "CAAIRP", "CAMACH", "CATHOSP",
                      "CAHOSP", "CASLAB", "GACNST", "GAPOWR", "GAPILE", "GAREFN",
                      "GAWEAP", "GAAIRC", "GADEPT", "GATECH", "GAYARD", "GAROBO",
                      "GASPYSAT", "AMRADR", "NACNST", "NAPOWR", "NAHAND", "NAREFN",
                      "NAWEAP", "NARADR", "NATECH", "NADEPT", "NANRCT", "NAPSIS",
                      "NAPSYB", "YACNST", "YAPOWR", "YABRCK", "YAWEAP", "YATECH",
                      "YADEPT", "YACOMD"});
}

bool is_superweapon_building(Str t) {
    return one_of(t, {"GACSPH", "GAWEAT", "NAIRON", "NAMISL", "YAPPET", "YAGNTC"});
}

bool is_critical_building(Str t) {
    return one_of(t, {"GACNST", "NACNST", "YACNST", "GAWEAP", "NAWEAP", "YAWEAP",
                      "GAREFN", "NAREFN", "YAREFN", "GAPILE", "NAHAND", "YABRCK",
                      "GAPOWR", "NAPOWR", "YAPOWR", "NANRCT", "GAYARD", "GAAIRC",
                      "AMRADR", "GATECH", "GACSPH", "GAWEAT", "GTGCAN"});
}

int power_surplus(const Ctx& c) {
    const Value& e = c.v["economy"];
    if (!e.is_object()) return c.power;
    return int(e["powerOutput"].integer(0) - e["powerDrain"].integer(0));
}

int capture_base_value(const Ctx& c, Str ty, bool neutral_side) {
    const int surplus = power_surplus(c);
    if (ty == "CAOILD") return neutral_side ? 930 : 870;
    if (ty == "CAPOWR") return neutral_side ? (surplus < 130 ? 920 : 840) : 850;
    if (ty == "NANRCT") return 940;
    if (ty == "CAOUTP") return c.count("GADEPT") == 0 ? 850 : 760;
    if (ty == "CAAIRP") return 810;
    if (ty == "CASLAB") return 800;
    if (ty == "CAMACH") return 760;
    if (ty == "CATHOSP" || ty == "CAHOSP") return 730;
    if (ty == "GACNST" || ty == "NACNST" || ty == "YACNST" || ty == "YACOMD" ||
        ty == "GATECH" || ty == "NATECH" || ty == "YATECH")
        return 900;
    if (ty == "GAAIRC" || ty == "AMRADR" || ty == "NARADR" || ty == "NAPSIS" ||
        ty == "NAPSYB" || ty == "GASPYSAT")
        return 870;
    if (ty == "GAREFN" || ty == "NAREFN" || ty == "GAWEAP" || ty == "NAWEAP" ||
        ty == "YAWEAP" || ty == "GAPILE" || ty == "NAHAND" || ty == "YABRCK")
        return 860;
    if (ty == "GAPOWR" || ty == "NAPOWR" || ty == "YAPOWR") return 840;
    if (ty == "GADEPT" || ty == "NADEPT" || ty == "YADEPT" || ty == "GAROBO") return 820;
    return neutral_side ? 750 : 670;
}

double seg_dist(Pos a, Pos b, Pos p) {
    const double dx = double(b.x - a.x);
    const double dy = double(b.y - a.y);
    const double len2 = dx * dx + dy * dy;
    if (len2 <= 1e-9) return dist(a, p);
    double t = ((p.x - a.x) * dx + (p.y - a.y) * dy) / len2;
    t = std::clamp(t, 0.0, 1.0);
    const double px = a.x + t * dx;
    const double py = a.y + t * dy;
    return std::hypot(p.x - px, p.y - py);
}

double own_strength_at(const Ctx& c, Pos p, double r) {
    double s = 0.;
    for (const auto& u : c.units)
        if (dist(u.p, p) <= r) s += strength(u);
    for (const auto& b : c.buildings)
        if (dist(b.p, p) <= r && is_armed_building(b.type)) s += strength(b);
    return s;
}

double enemy_strength_at(const Ctx& c, Pos p, double r) {
    double s = 0.;
    for (const auto& e : c.enemies)
        if (dist(e.p, p) <= r) s += strength(e);
    return s;
}

bool path_under_fire(const Ctx& c, Pos from, Pos to) {
    if (from == to) return true;
    for (const auto& e : c.enemies) {
        if (!is_combat(e)) continue;
        double th = strength(e);
        if (th <= 0.05) continue;
        if (is_building(e)) th *= 1.8;
        const double r = is_building(e) ? 11.0 : 6.5;
        if (seg_dist(from, to, e.p) > r) continue;
        const double own = own_strength_at(c, e.p, 8.0);
        if (th > own * 0.85 + 0.30) return false;
    }
    return true;
}

bool enemy_engineer_near(const Ctx& c, Pos p, double r) {
    for (const auto& e : c.enemies)
        if (is_engineer(e.type) && dist(e.p, p) <= r) return true;
    return false;
}

bool enemy_near_neutral(const Ctx& c, Pos p, double r) {
    for (const auto& o : c.neutrals)
        if (dist(o.p, p) <= r) return true;
    return false;
}

Pos approach_for(const Nav& n, Pos goal, Pos from, Move m, int radius = 5) {
    Pos s = n.snap(goal, from, m, radius, false);
    if (s.valid() && s != goal && n.interior(s) && !n.blocked(s) &&
        n.traversable(s, m, false))
        return s;
    s = n.snap(goal, from, m, radius, true);
    if (s.valid() && s != goal && n.interior(s) && !n.blocked(s) &&
        n.traversable(s, m, true))
        return s;
    Pos best{-1, -1};
    int bestScore = std::numeric_limits<int>::max();
    for (int r = 1; r <= radius + 2; ++r) {
        for (int dy = -r; dy <= r; ++dy) {
            for (int dx = -r; dx <= r; ++dx) {
                if (std::max(std::abs(dx), std::abs(dy)) != r) continue;
                const Pos q{goal.x + dx, goal.y + dy};
                if (!q.valid() || !n.interior(q) || n.blocked(q)) continue;
                if (!n.traversable(q, m, false) && !n.traversable(q, m, true)) continue;
                const int score = cheb(q, from) * 3 + cheb(q, goal);
                if (score < bestScore) {
                    bestScore = score;
                    best = q;
                }
            }
        }
        if (best.valid()) return best;
    }
    return best;
}

bool should_issue_move(const Ctx& c, EngMemo& m, const Obj& u, Pos dest) {
    if (u.moving) {
        if (u.dest.valid() && cheb(u.dest, dest) <= 3) return false;
        if (m.lastTarget.valid() && cheb(m.lastTarget, dest) <= 1 &&
            c.frame - m.lastOrder < 240)
            return false;
        return true;
    }
    if (m.lastTarget.valid() && cheb(m.lastTarget, dest) <= 1 &&
        c.frame - m.lastOrder < 96)
        return false;
    return true;
}

bool issue_advance(Book& b, const Ctx& c, const Nav& n, const Obj& u, Pos dest,
                   int priority, EngMemo* memo_ptr = nullptr) {
    if (!dest.valid() || !n.interior(dest)) return false;
    EngMemo local;
    EngMemo& m = memo_ptr ? *memo_ptr : local;
    if (!should_issue_move(c, m, u, dest)) {
        if (!m.lastTarget.valid()) m.lastTarget = dest;
        return false;
    }
    if (!u.has("march") && !u.has("move")) return false;
    if (!u.has("march") && !n.sampled(dest)) return false;
    if (u.has("march") && !(c.explored || n.sampled(dest))) return false;
    b.march(u, dest, false, priority);
    m.lastOrder = c.frame;
    m.lastTarget = dest;
    return true;
}

const Obj* own_building(const Ctx& c, Str id) {
    const Obj* o = c.own(id);
    if (o && is_building(*o)) return o;
    for (const auto& b : c.buildings)
        if (b.id == id) return &b;
    return nullptr;
}

bool is_aa_type(Str t) {
    return one_of(t, {"NASAM", "NAFLAK", "YAGGUN", "FLAKT", "YTNK", "AEGIS", "NAFLAK"});
}

int aa_threat_count(const Ctx& c, Pos p, double r) {
    int n = 0;
    for (const auto& e : c.enemies) {
        if (dist(e.p, p) > r) continue;
        if (is_aa_type(e.type)) {
            ++n;
        } else if (is_building(e) && is_armed_building(e.type) &&
                   !one_of(e.type, {"GAPILL", "GTGCAN", "ATESLA", "TESLA", "YAPSYT",
                                    "NALASR", "NATBNK", "NABNKR"})) {
            ++n;
        } else if (is_air(e) && is_combat(e)) {
            ++n;
        }
    }
    return n;
}

double lightning_building_weight(Str t) {
    if (is_superweapon_building(t)) return 1.9;
    if (t == "GACNST" || t == "NACNST" || t == "YACNST" || t == "YACOMD") return 1.6;
    if (t == "GAREFN" || t == "NAREFN" || t == "GAWEAP" || t == "NAWEAP" ||
        t == "YAWEAP" || t == "GAPILE" || t == "NAHAND" || t == "YABRCK")
        return 1.5;
    if (t == "GATECH" || t == "NATECH" || t == "YATECH" || t == "GAAIRC" ||
        t == "AMRADR" || t == "NARADR" || t == "NAPSIS" || t == "NAPSYB" ||
        t == "GASPYSAT")
        return 1.3;
    if (t == "GAPOWR" || t == "NAPOWR" || t == "YAPOWR" || t == "NANRCT") return 1.1;
    if (is_armed_building(t)) return 0.9;
    return 0.8;
}

double lightning_unit_weight(const Obj& e) {
    if (is_building(e)) return 0.0;
    if (is_engineer(e.type)) return 0.15;
    if (is_miner(e.type)) return 0.55;
    if (is_ship(e) && is_combat(e)) return 0.75;
    if (is_air(e) && is_combat(e)) return 0.5;
    if (is_combat(e)) return e.category == "infantry" ? 0.28 : 0.72;
    return 0.1;
}

bool sw_cell_authorized(const Ctx& c, Str type, Str* exact = nullptr) {
    for (const auto& sw : c.v["superweapons"].array()) {
        if (sw["type"].string() != type) continue;
        if (!ieq(sw["target"].string(), "cell")) return false;
        if (exact) *exact = sw["type"].string();
        return true;
    }
    return false;
}

void update_enemy_memory(SupportMemo& m, const Ctx& c) {
    const int now = c.frame;
    for (const auto& e : c.enemies) {
        if (!is_building(e)) continue;
        bool found = false;
        for (auto& rec : m.enemyBuildings) {
            if (rec.type == e.type && cheb(rec.p, e.p) <= 1) {
                rec.p = e.p;
                rec.frame = now;
                found = true;
                break;
            }
        }
        if (!found) m.enemyBuildings.push_back({e.p, std::string(e.type), now});
    }
    m.enemyBuildings.erase(
        std::remove_if(m.enemyBuildings.begin(), m.enemyBuildings.end(),
                       [&](const EnemyMemo& r) {
                           if (now - r.frame > 5400) return true;
                           for (const auto& b : c.buildings)
                               if (cheb(b.p, r.p) <= 1) return true;
                           return false;
                       }),
        m.enemyBuildings.end());
    if (m.enemyBuildings.size() > 64)
        m.enemyBuildings.erase(m.enemyBuildings.begin(),
                               m.enemyBuildings.begin() + (m.enemyBuildings.size() - 64));
}

double memory_decay(int ageFrames) {
    if (ageFrames <= 1800) return 1.0;
    return std::max(0.0, 1.0 - double(ageFrames - 1800) / 3600.0);
}

double memory_building_weight(const EnemyMemo& r, int now) {
    return lightning_building_weight(r.type) * memory_decay(now - r.frame);
}

Pos best_lightning_cell(const Ctx& c, const Nav& n, const std::vector<EnemyMemo>& mem,
                        double& bestScore) {
    bestScore = -1e9;
    Pos best{-1, -1};
    std::vector<Pos> centers;
    centers.reserve(c.enemies.size() + mem.size() + 1);
    for (const auto& e : c.enemies)
        if (lightning_unit_weight(e) >= 0.25 || is_building(e)) centers.push_back(e.p);
    for (const auto& r : mem) centers.push_back(r.p);
    if (c.enemyBase.valid()) centers.push_back(c.enemyBase);
    std::vector<Pos> used;
    for (const Pos center : centers) {
        if (!center.valid()) continue;
        if (!(n.sampled(center) || (c.explored && n.interior(center)))) continue;
        bool dup = false;
        for (const Pos u : used)
            if (cheb(u, center) <= 1) {
                dup = true;
                break;
            }
        if (dup) continue;
        used.push_back(center);
        if (used.size() > 96) break;
        const double radius = 5.5;
        double enemySum = 0.;
        for (const auto& e : c.enemies) {
            if (dist(e.p, center) > radius) continue;
            if (is_building(e))
                enemySum += lightning_building_weight(e.type) *
                            (0.55 + 0.45 * std::clamp(e.hp, 5, 100) / 100.);
            else
                enemySum += lightning_unit_weight(e);
        }
        for (const auto& r : mem) {
            if (r.frame == c.frame) continue;
            if (dist(r.p, center) > radius) continue;
            enemySum += memory_building_weight(r, c.frame);
        }
        if (enemySum <= 0.) continue;
        bool hitsOwnBuilding = false;
        for (const auto& b : c.buildings)
            if (dist(b.p, center) <= 5.0) hitsOwnBuilding = true;
        if (hitsOwnBuilding) continue;
        double ownPenalty = 0.;
        for (const auto& u : c.units) {
            if (dist(u.p, center) > 5.5) continue;
            ownPenalty += is_mcv(u.type) ? 2.5 : 0.7;
        }
        if (ownPenalty > enemySum * 0.35) continue;
        const double score = enemySum - ownPenalty;
        if (score > bestScore) {
            bestScore = score;
            best = center;
        }
    }
    return best;
}

struct ChronoChoice {
    bool ok = false;
    bool defensive = false;
    Pos source{-1, -1};
    Pos dest{-1, -1};
};

ChronoChoice choose_chrono(const Ctx& c, const Nav& n, const std::vector<EnemyMemo>& mem) {
    std::vector<const Obj*> ground;
    for (const auto& u : c.units) {
        if (is_air(u) || is_ship(u) || u.category != "vehicle") continue;
        if (!is_combat(u)) continue;
        if (mobility(u) == Move::Water) continue;
        ground.push_back(&u);
    }
    if (ground.size() < 2) return {};
    Pos source{-1, -1};
    double bestCluster = 0.;
    int bestCount = 0;
    for (const auto* g : ground) {
        // Stock chronoshift is lethal to organic passengers outside a vehicle.
        bool organic = false;
        for (const auto& u : c.units) {
            if (u.category == "infantry" && cheb(g->p, u.p) <= 2) { organic = true; break; }
        }
        if (organic) continue;
        double s = 0.;
        int count = 0;
        for (const auto* h : ground) {
            if (cheb(g->p, h->p) <= 1) {
                s += std::max(0.35, strength(*h));
                ++count;
            }
        }
        if (count >= 2 && s > bestCluster) {
            bestCluster = s;
            bestCount = count;
            source = g->p;
        }
    }
    if (!source.valid()) return {};
    const bool homeThreat = c.enemyNear > 0.55 || enemy_strength_at(c, c.home, 13.0) > 0.55;
    if (homeThreat && cheb(source, c.home) > 12) {
        Pos dest = approach_for(n, c.home, source, Move::Land, 8);
        if (!dest.valid()) return {};
        if (cheb(dest, source) < 8) return {};
        return {true, true, source, dest};
    }
    if (homeThreat) return {};
    if (bestCount < 3) return {};
    if (int(ground.size()) - bestCount < 1) return {};
    Pos goal{-1, -1};
    double bestW = 0.;
    std::vector<Pos> centers;
    for (const auto& r : mem)
        if (c.frame - r.frame <= 3600) centers.push_back(r.p);
    for (const auto& e : c.enemies)
        if (is_building(e)) centers.push_back(e.p);
    if (c.enemyBase.valid()) centers.push_back(c.enemyBase);
    for (const Pos center : centers) {
        if (!center.valid() || !n.interior(center)) continue;
        double w = 0.;
        for (const auto& r : mem) {
            if (c.frame - r.frame > 3600) continue;
            if (dist(r.p, center) <= 7.0) w += memory_building_weight(r, c.frame);
        }
        for (const auto& e : c.enemies)
            if (is_building(e) && dist(e.p, center) <= 7.0)
                w += lightning_building_weight(e.type) *
                     (0.5 + 0.5 * std::clamp(e.hp, 5, 100) / 100.);
        if (w > bestW) {
            bestW = w;
            goal = center;
        }
    }
    if (!goal.valid() || bestW < 0.85) return {};
    bool has_vehicle = false;
    for (const auto* g : ground)
        if (cheb(g->p, source) <= 1 && mobility(*g) == Move::Land) has_vehicle = true;
    Pos dest = approach_for(n, goal, source, has_vehicle ? Move::Land : Move::Foot, 7);
    if (!dest.valid()) return {};
    if (cheb(dest, source) < 10) return {};
    return {true, false, source, dest};
}

void handle_superweapons(const Ctx& c, const Nav& n, Book& b, SupportMemo& m) {
    struct Choice {
        bool valid = false;
        Str type;
        Pos p{-1, -1};
        int prio = 0;
        bool start_chrono = false;
        ChronoMemo plan;
    } best;

    Str exact;
    const bool warp_ok = sw_cell_authorized(c, "ChronoWarpSpecial", &exact);
    if (warp_ok) {
        Pos dest{-1, -1};
        if (m.chrono.active && c.frame - m.chrono.frame <= 1200 &&
            m.chrono.dest.valid() && n.interior(m.chrono.dest))
            dest = m.chrono.dest;
        if (dest.valid() && (n.sampled(dest) || (c.explored && n.interior(dest)))) {
            best.valid = true;
            best.type = exact;
            best.p = dest;
            best.prio = 990;
        }
    }

    Str sphere_exact;
    const bool sphere_ok = sw_cell_authorized(c, "ChronoSphereSpecial", &sphere_exact);
    if (sphere_ok && !m.chrono.active) {
        const ChronoChoice ch = choose_chrono(c, n, m.enemyBuildings);
        if (ch.ok) {
            const int prio = ch.defensive ? 950 : 850;
            if (!best.valid || prio > best.prio) {
                best.valid = true;
                best.type = sphere_exact;
                best.p = ch.source;
                best.prio = prio;
                best.start_chrono = true;
                best.plan.active = true;
                best.plan.source = ch.source;
                best.plan.dest = ch.dest;
                best.plan.frame = c.frame;
                best.plan.ticks = 0;
            }
        }
    }

    Str storm_exact;
    const bool storm_ok = sw_cell_authorized(c, "LightningStormSpecial", &storm_exact);
    if (storm_ok && (best.valid == false || best.prio < 940)) {
        double score = -1e9;
        const Pos cell = best_lightning_cell(c, n, m.enemyBuildings, score);
        if (cell.valid() && score >= 1.25 &&
            (n.sampled(cell) || (c.explored && n.interior(cell)))) {
            int prio = 780;
            if (score >= 5.0) prio = 940;
            else if (score >= 3.0) prio = 890;
            else if (score >= 1.8) prio = 830;
            if (!best.valid || prio > best.prio) {
                best.valid = true;
                best.type = storm_exact;
                best.p = cell;
                best.prio = prio;
                best.start_chrono = false;
            }
        }
    }

    if (best.valid && best.p.valid()) {
        b.superweapon(best.type, best.p, best.prio);
        if (best.start_chrono) {
            m.chrono = best.plan;
        } else if (m.chrono.active && m.chrono.dest.valid() &&
                   best.p == m.chrono.dest && ieq(best.type, "ChronoWarpSpecial")) {
            m.chrono = ChronoMemo{};
        }
    }
}

bool active_capture_mission(const Obj& u) {
    return one_of(u.mission, {"Capture", "Capturing", "Sabotage", "Infiltrate"});
}

bool capturable_type(Str t) {
    return is_useful_neutral(t) || is_known_capturable(t);
}

void update_gem_memory(SupportMemo& m, const Ctx& c) {
    for (const auto& t : c.v["terrain"].array()) {
        if (!t["ore"].is_number()) continue;
        const Pos p = pos(t);
        if (!p.valid()) continue;
        const int key = p.x * 512 + p.y;
        if (t["gems"].boolean(false) && t["ore"].integer(0) > 0)
            m.gemSeen[key] = c.frame;
        else
            m.gemSeen.erase(key);
    }
}

bool is_gem_cell(const SupportMemo& m, const Ctx& c, Pos p) {
    if (!p.valid()) return false;
    const auto it = m.gemSeen.find(p.x * 512 + p.y);
    return it != m.gemSeen.end() && c.frame - it->second <= 2400;
}

int octile_cost(Pos a, Pos b) {
    const int dx = std::abs(a.x - b.x), dy = std::abs(a.y - b.y);
    return 10 * std::max(dx, dy) + 4 * std::min(dx, dy);
}

bool route_not_absurd(int rc, Pos a, Pos b) {
    if (rc < 0) return false;
    return rc <= octile_cost(a, b) * 2 + 140;
}

bool evac_crosses_rush(const Ctx& c, Pos from, Pos to) {
    const double dx = double(to.x - from.x), dy = double(to.y - from.y);
    const double len2 = dx * dx + dy * dy;
    for (const auto& e : c.enemies) {
        if (!is_combat(e) || strength(e) <= 0.05) continue;
        const double r = is_building(e) ? (is_armed_building(e.type) ? 11.0 : 8.0) : 5.5;
        if (len2 <= 1e-9) {
            if (seg_dist(from, to, e.p) <= r) return true;
            continue;
        }
        double t = ((e.p.x - from.x) * dx + (e.p.y - from.y) * dy) / len2;
        if (t < 0.15) continue;
        t = std::clamp(t, 0.0, 1.0);
        const double px = from.x + t * dx, py = from.y + t * dy;
        if (std::hypot(e.p.x - px, e.p.y - py) <= r) return true;
    }
    return false;
}

Pos find_base_shelter(const Ctx& c, const Nav& n, const Obj& u, Pos threat) {
    const Move m = mobility(u);
    Pos base = c.home.valid() ? c.home : (c.rally.valid() ? c.rally : n.center());
    if (!base.valid()) return {-1, -1};
    const Obj* ref = nullptr;
    double bestRef = 1e9;
    for (const auto& bld : c.buildings) {
        if (bld.constructing || !one_of(bld.type, {"GAREFN", "NAREFN", "YAREFN"})) continue;
        const double db = dist(bld.p, base);
        if (db <= 20.0 && db < bestRef) {
            bestRef = db;
            ref = &bld;
        }
    }
    const Pos anchor = ref ? ref->p : base;
    struct Cand { double score; Pos p; };
    std::vector<Cand> cands;
    cands.reserve(81);
    for (int dy = -8; dy <= 8; ++dy) {
        for (int dx = -8; dx <= 8; ++dx) {
            const Pos q{anchor.x + dx, anchor.y + dy};
            if (!q.valid() || q == u.p || !n.interior(q) || n.blocked(q) || n.occupied(q))
                continue;
            if (cheb(q, base) > 16) continue;
            if (!n.traversable(q, m, false) && !n.traversable(q, m, true)) continue;
            bool unsafe = false;
            for (const auto& e : c.enemies) {
                if (!is_combat(e)) continue;
                const double safeR = is_building(e) ? 14.0 : 9.5;
                if (dist(e.p, q) < safeR || e.p == q) {
                    unsafe = true;
                    break;
                }
            }
            if (unsafe || dist(q, threat) < 10.0) continue;
            double score = dist(u.p, q) * 2.0 + dist(q, anchor) +
                           std::max(0.0, 14.0 - dist(q, threat)) * 0.6;
            cands.push_back({score, q});
        }
    }
    std::sort(cands.begin(), cands.end(),
              [](const Cand& a, const Cand& b) { return a.score < b.score; });
    const int limit = std::min<int>(16, int(cands.size()));
    for (int i = 0; i < limit; ++i) {
        const Pos q = cands[i].p;
        const int rc = n.route(u.p, q, m);
        if (!route_not_absurd(rc, u.p, q)) continue;
        if (evac_crosses_rush(c, u.p, q)) continue;
        return q;
    }
    return {-1, -1};
}

struct DeliveryGoal {
    Pos dest{-1, -1};
    const Obj* ref = nullptr;
};

DeliveryGoal best_delivery_goal(const Ctx& c, const Nav& n, const Obj& u) {
    DeliveryGoal best;
    const Move m = mobility(u);
    double bestScore = 1e18;
    for (const auto& bld : c.buildings) {
        if (bld.constructing || !one_of(bld.type, {"GAREFN", "NAREFN", "YAREFN"})) continue;
        const Pos ap = approach_for(n, bld.p, u.p, m, 6);
        if (!ap.valid() || !n.interior(ap) || n.blocked(ap)) continue;
        const int rc = n.route(u.p, ap, m);
        if (!route_not_absurd(rc, u.p, ap)) continue;
        if (!path_under_fire(c, u.p, ap)) continue;
        if (evac_crosses_rush(c, u.p, ap)) continue;
        const double en = enemy_strength_at(c, ap, 8.0);
        const double own = own_strength_at(c, ap, 8.0);
        if (en > 0.2 && own < en * 0.95 + 0.20) continue;
        const double score = rc + dist(ap, bld.p) * 10.0 + en * 600.0 + own * 2.0;
        if (score < bestScore) {
            bestScore = score;
            best.dest = ap;
            best.ref = &bld;
        }
    }
    return best;
}

Pos best_reachable_ore(const Ctx& c, const Nav& n, const Obj& u, const SupportMemo& m) {
    struct Cand { double score; Pos p; };
    std::vector<Cand> cands;
    const Move mv = mobility(u);
    for (Pos o : n.ore_cells()) {
        if (!o.valid() || !n.interior(o) || n.blocked(o)) continue;
        const int ore = n.ore(o);
        if (ore <= 0) continue;
        const double d = dist(u.p, o);
        if (d > 58.0) continue;
        const double en = enemy_strength_at(c, o, 8.0);
        const double own = own_strength_at(c, o, 8.0);
        if (en > 0.2 && own < en * 1.05 + 0.25) continue;
        double sc = 80.0 - d * 1.8 + std::min(ore, 3000) * 0.045;
        if (is_gem_cell(m, c, o)) sc += c.mode == Mode::Battle ? 75.0 : 45.0;
        cands.push_back({sc, o});
    }
    std::sort(cands.begin(), cands.end(),
              [](const Cand& a, const Cand& b) { return a.score > b.score; });
    const int limit = std::min<int>(14, int(cands.size()));
    for (int i = 0; i < limit; ++i) {
        const Pos o = cands[i].p;
        if (!n.traversable(o, mv, false) && !n.traversable(o, mv, true)) continue;
        const int rc = n.route(u.p, o, mv);
        if (!route_not_absurd(rc, u.p, o)) continue;
        if (!path_under_fire(c, u.p, o)) continue;
        if (evac_crosses_rush(c, u.p, o)) continue;
        return o;
    }
    return {-1, -1};
}

} // namespace

void support(const Ctx& c, const Nav& n, Book& b) {
    SupportMemo& M = memo();
    if (c.tick == 0 || c.frame == 0 || c.tick < M.lastTick) M = SupportMemo{};
    M.lastTick = c.tick;
    update_gem_memory(M, c);

    const std::vector<ActRef> acts = collect_actions(c);
    const auto raw = collect_raw_units(c);
    update_enemy_memory(M, c);

    if (M.chrono.active) {
        Str exact;
        if (sw_cell_authorized(c, "ChronoWarpSpecial", &exact)) {
            M.chrono.ticks = 0;
        } else {
            ++M.chrono.ticks;
            if (c.frame - M.chrono.frame > 900 || M.chrono.ticks > 6)
                M.chrono = ChronoMemo{};
        }
    }

    struct CapTarget {
        const Obj* o = nullptr;
        bool neutral = false;
        int base = 0;
    };
    std::vector<CapTarget> targets;
    for (const auto& o : c.neutrals) {
        if (o.constructing) continue;
        if (!is_useful_neutral(o.type) && !has_capture_candidate(acts, o.id)) continue;
        int v = capture_base_value(c, o.type, true);
        if (is_useful_neutral(o.type) && enemy_engineer_near(c, o.p, 10.0)) v += 25;
        targets.push_back({&o, true, std::min(940, v)});
        if (targets.size() >= 28) break;
    }
    for (const auto& e : c.enemies) {
        if (!is_building(e) || e.constructing) continue;
        const bool known = is_known_capturable(e.type);
        if (!known && !has_capture_candidate(acts, e.id)) continue;
        int v = capture_base_value(c, e.type, false);
        if (dist(e.p, c.home) <= 18.0) v += 35;
        targets.push_back({&e, false, std::min(940, v)});
        if (targets.size() >= 48) break;
    }

    std::vector<const Obj*> engineers;
    for (const auto& u : c.units)
        if (is_engineer(u.type)) engineers.push_back(&u);
    if (engineers.size() > 10) engineers.resize(10);

    std::unordered_map<std::string, std::vector<const ActRef*>> captureActs;
    for (const auto& a : acts) {
        if (a.kind == "capture" && !a.unit.empty())
            captureActs[std::string(a.unit)].push_back(&a);
    }

    std::vector<char> eng_committed(engineers.size(), 0);
    std::unordered_map<std::string, std::string> targetClaims;
    for (std::size_t i = 0; i < engineers.size(); ++i) {
        const Obj& u = *engineers[i];
        EngMemo& em = M.engineers[std::string(u.id)];
        std::string rawTarget;
        auto rit = raw.find(std::string(u.id));
        if (rit != raw.end()) rawTarget = rit->second.target;
        if (active_capture_mission(u) && em.targetId.empty() && !rawTarget.empty())
            em.targetId = rawTarget;
        if (one_of(u.mission, {"Enter", "Board", "Load"})) {
            eng_committed[i] = 1;
            continue;
        }
        if (c.mode == Mode::Wealth && !rawTarget.empty()) {
            const Obj* ot = c.own(rawTarget);
            if (ot && one_of(ot->type, {"LCRF", "SHAD"})) {
                eng_committed[i] = 1;
                continue;
            }
        }
        bool staleCleared = false;
        if (!em.targetId.empty()) {
            const Obj* nt = c.neutral(em.targetId);
            const Obj* ot = nt ? nt : c.enemy(em.targetId);
            bool valid = ot && is_building(*ot) && !ot->constructing && capturable_type(ot->type);
            if (valid) {
                const Move mv = mobility(u);
                const Pos ap = approach_for(n, ot->p, u.p, mv, 5);
                const int rc = ap.valid() ? n.route(u.p, ap, mv) : -1;
                if (!ap.valid() || !route_not_absurd(rc, u.p, ap)) {
                    valid = false;
                } else {
                    const double own = own_strength_at(c, ot->p, 9.0);
                    const double en = enemy_strength_at(c, ot->p, 9.0);
                    if (en > 0.2) {
                        if (nt) {
                            if (en > own * 0.9 + 0.35) valid = false;
                        } else if (own < en * 1.15 + 0.35) {
                            valid = false;
                        }
                    }
                    if (valid && cheb(u.p, ot->p) > 4 && !path_under_fire(c, u.p, ot->p))
                        valid = false;
                }
            }
            if (!valid) {
                em.targetId.clear();
                staleCleared = true;
            } else if (active_capture_mission(u) || u.moving) {
                eng_committed[i] = 1;
                targetClaims.try_emplace(em.targetId, std::string(u.id));
                continue;
            }
        }
        if (active_capture_mission(u) && !staleCleared) eng_committed[i] = 1;
    }

    struct CapPair {
        int score = 0;
        int eng = -1;
        int tgt = -1;
        bool immediate = false;
        const ActRef* act = nullptr;
        Pos approach{-1, -1};
    };
    std::vector<CapPair> pairs;
    if (!engineers.empty() && !targets.empty()) {
        for (int i = 0; i < int(engineers.size()); ++i) {
            if (eng_committed[i]) continue;
            const Obj& u = *engineers[i];
            const Move m = mobility(u);
            const ActRef* immediateForUnit = nullptr;
            auto it = captureActs.find(std::string(u.id));
            for (int j = 0; j < int(targets.size()); ++j) {
                const Obj& t = *targets[j].o;
                if (!t.id.empty() && !t.constructing) {
                    auto claim = targetClaims.find(std::string(t.id));
                    if (claim != targetClaims.end() && claim->second != u.id) continue;
                }
                const ActRef* immediate = nullptr;
                if (immediateForUnit && immediateForUnit->target == t.id)
                    immediate = immediateForUnit;
                else if (it != captureActs.end()) {
                    for (const ActRef* ca : it->second) {
                        if (ca->target == t.id) {
                            immediate = ca;
                            immediateForUnit = ca;
                            break;
                        }
                    }
                }
                if (!immediate) {
                    if (targets[j].neutral && !is_useful_neutral(t.type)) continue;
                    if (!is_known_capturable(t.type)) continue;
                    if (!is_useful_neutral(t.type) && targets[j].neutral) continue;
                }
                int score = targets[j].base;
                Pos approach = t.p;
                if (immediate) {
                    const int gap = cheb(u.p, t.p);
                    const int rc = n.route(u.p, t.p, m);
                    if (rc < 0) continue;
                    if (gap > 4 &&
                        (!route_not_absurd(rc, u.p, t.p) || !path_under_fire(c, u.p, t.p)))
                        continue;
                if (c.mode == Mode::Wealth && gap > 5 &&
                    rc > octile_cost(u.p, t.p) + 55)
                        continue;
                    score += 100 - std::min(210, gap * 5);
                } else {
                    approach = approach_for(n, t.p, u.p, m, 5);
                    if (!approach.valid() || !n.interior(approach)) continue;
                    const int rc = n.route(u.p, approach, m);
                    if (rc < 0 || rc > 2400 || !route_not_absurd(rc, u.p, approach)) continue;
                    if (!path_under_fire(c, u.p, approach)) continue;
                    const double own = own_strength_at(c, t.p, 9.0);
                    const double en = enemy_strength_at(c, t.p, 9.0);
                    if (en > 0.2) {
                        if (targets[j].neutral) {
                            if (en > own * 0.9 + 0.35) continue;
                        } else {
                            if (own < en * 1.15 + 0.35) continue;
                        }
                    }
                    score -= std::min(280, rc / 2);
                    score -= int(dist(u.p, t.p) * 1.2);
                    if (approach == u.p) score += 60;
                }
                if (score <= 0) continue;
                pairs.push_back({score, i, j, immediate != nullptr, immediate, approach});
            }
        }
    }
    std::stable_sort(pairs.begin(), pairs.end(),
                     [](const CapPair& a, const CapPair& b) { return a.score > b.score; });
    std::vector<char> eng_used(engineers.size(), 0);
    std::vector<char> tgt_used(targets.size(), 0);
    for (std::size_t i = 0; i < eng_committed.size(); ++i)
        if (eng_committed[i]) eng_used[i] = 1;
    for (const auto& p : pairs) {
        if (eng_used[p.eng] || tgt_used[p.tgt]) continue;
        const Obj& u = *engineers[p.eng];
        const CapTarget& t = targets[p.tgt];
        const std::string tid(t.o->id);
        auto claim = targetClaims.find(tid);
        if (claim != targetClaims.end() && claim->second != u.id) continue;
        EngMemo& em = M.engineers[std::string(u.id)];
        if (p.immediate && p.act) {
            if (em.lastTarget.valid() && cheb(em.lastTarget, t.o->p) <= 1 &&
                c.frame - em.lastOrder < (u.moving ? 360 : 144)) {
                eng_used[p.eng] = 1;
                tgt_used[p.tgt] = 1;
                continue;
            }
            if (active_capture_mission(u) && em.targetId == tid) {
                eng_used[p.eng] = 1;
                tgt_used[p.tgt] = 1;
                continue;
            }
            b.add(*p.act->v, std::min(945, t.base + 65));
            em.lastOrder = c.frame;
            em.lastTarget = t.o->p;
            em.targetId = tid;
            targetClaims[tid] = std::string(u.id);
            eng_used[p.eng] = 1;
            tgt_used[p.tgt] = 1;
        } else {
            if (c.mode == Mode::Wealth) {
                bool nearShip = false;
                for (const auto& s : c.units) {
                    if (s.type == "LCRF" && cheb(s.p, u.p) <= 5) {
                        nearShip = true;
                        break;
                    }
                }
                if (nearShip) {
                    eng_used[p.eng] = 1;
                    continue;
                }
            }
            const int prio = std::clamp(t.base - 200, 500, 720);
            if (issue_advance(b, c, n, u, p.approach, prio, &em)) {
                em.targetId = tid;
                targetClaims[tid] = std::string(u.id);
                eng_used[p.eng] = 1;
                tgt_used[p.tgt] = 1;
            } else if (em.lastTarget.valid() && cheb(em.lastTarget, p.approach) <= 1) {
                em.targetId = tid;
                targetClaims[tid] = std::string(u.id);
                eng_used[p.eng] = 1;
                tgt_used[p.tgt] = 1;
            }
        }
    }

    std::unordered_set<std::string> repair_targets_used;
    for (std::size_t i = 0; i < engineers.size(); ++i) {
        if (eng_used[i]) continue;
        const Obj& u = *engineers[i];
        EngMemo& em = M.engineers[std::string(u.id)];
        const ActRef* best_repair = nullptr;
        const Obj* best_bld = nullptr;
        int best_repair_prio = 0;
        for (const auto& a : acts) {
            if (a.kind != "engineer_repair" || a.unit != u.id) continue;
            if (repair_targets_used.contains(std::string(a.target))) continue;
            const Obj* bld = own_building(c, a.target);
            if (!bld || bld->hp >= 100) continue;
            const bool critical = is_critical_building(bld->type);
            if (!critical && bld->hp > 45) continue;
            const int prio = std::min(900, 640 + (100 - std::clamp(bld->hp, 0, 100)) * 2 +
                                               (critical ? 70 : 0));
            if (prio > best_repair_prio) {
                best_repair_prio = prio;
                best_repair = &a;
                best_bld = bld;
            }
        }
        if (best_repair && best_bld) {
            b.add(*best_repair->v, best_repair_prio);
            repair_targets_used.insert(std::string(best_bld->id));
            em.lastOrder = c.frame;
            em.lastTarget = best_bld->p;
            continue;
        }
        const Obj* urgent = nullptr;
        for (const auto& bld : c.buildings) {
            if (bld.constructing || bld.hp > 35) continue;
            if (!is_critical_building(bld.type)) continue;
            if (repair_targets_used.contains(std::string(bld.id))) continue;
            if (!urgent || bld.hp < urgent->hp) urgent = &bld;
        }
        if (urgent && dist(u.p, urgent->p) <= 28.0) {
            Pos ap = approach_for(n, urgent->p, u.p, mobility(u), 4);
            if (ap.valid() && n.route(u.p, ap, mobility(u)) >= 0 &&
                path_under_fire(c, u.p, ap) &&
                issue_advance(b, c, n, u, ap, 650, &em)) {
                repair_targets_used.insert(std::string(urgent->id));
            }
        }
    }

    for (const auto& bld : c.buildings) {
        if (bld.constructing) continue;
        const bool critical = is_critical_building(bld.type);
        const bool defense = is_armed_building(bld.type);
        if (!critical && !defense) continue;
        const int key = bld.p.x * 512 + bld.p.y;
        RepairMemo& rm = M.repairs[key];
        if (bld.hp >= 100) {
            rm.lastHp = bld.hp;
            rm.lastFrame = c.frame;
            rm.damagedSince = -1;
            continue;
        }
        if (rm.lastHp < 0 || rm.lastHp >= 100 || bld.hp > rm.lastHp)
            rm.damagedSince = c.frame;
        if (rm.damagedSince < 0) rm.damagedSince = c.frame;
        const int minHp = critical ? 90 : 58;
        const bool worth = bld.hp <= minHp;
        const int fullCost = std::max(80, c.price(bld.type, 1000) * 15 / 100);
        int reserve = critical ? 120 : 420;
        if (critical && bld.hp <= 25) reserve = 40;
        const bool healing = rm.lastHp >= 0 && bld.hp > rm.lastHp;
        const ActRef* act = find_action(acts, "repair", bld.id, "");
        if (!act) act = find_action(acts, "repair", "", bld.id);
        if (worth && act && c.cash >= fullCost + reserve && !healing &&
            rm.damagedSince >= 0 && c.frame - rm.damagedSince >= 16 &&
            c.frame - rm.lastOrder > 300) {
            const int prio = critical ? (bld.hp <= 35 ? 860 : 760) : 640;
            b.add(*act->v, prio);
            rm.lastOrder = c.frame;
        }
        rm.lastHp = bld.hp;
        rm.lastFrame = c.frame;
    }

    for (const auto& u : c.units) {
        auto rit = raw.find(std::string(u.id));
        if (rit == raw.end() || rit->second.mode != "repair") continue;
        const ActRef* best = nullptr;
        const Obj* best_tgt = nullptr;
        int best_hp = 1000;
        for (const auto& a : acts) {
            if (a.kind != "repair_vehicle" || a.unit != u.id) continue;
            const Obj* tgt = c.own(a.target);
            if (!tgt || is_building(*tgt) || tgt->hp >= 88) continue;
            if (tgt->hp < best_hp) {
                best_hp = tgt->hp;
                best = &a;
                best_tgt = tgt;
            }
        }
        if (!best || !best_tgt) continue;
        ToolMemo& tm = M.tools[std::string(u.id)];
        const std::string tid(best_tgt->id);
        if (tm.target == tid) {
            const bool healed = tm.lastHp >= 0 && best_tgt->hp > tm.lastHp;
            tm.lastHp = best_tgt->hp;
            if (healed || c.frame - tm.lastOrder < 120) continue;
        } else {
            tm.target = tid;
            tm.lastHp = best_tgt->hp;
        }
        int prio = 680;
        if (is_miner(best_tgt->type) || is_mcv(best_tgt->type)) prio = 760;
        else if (best_tgt->hp <= 35) prio = 740;
        b.add(*best->v, prio);
        tm.lastOrder = c.frame;
    }

    for (const auto& u : c.units) {
        if (!is_miner(u.type)) continue;
        RawUnit info;
        auto rit = raw.find(std::string(u.id));
        if (rit != raw.end()) info = rit->second;
        const bool hasCargo = info.has_cargo;
        const int cargo = info.cargo;
        const bool loaded = hasCargo && cargo > 0;
        MinerMemo& mm = M.miners[std::string(u.id)];
        const bool samePos = mm.lastFrame >= 0 && mm.last == u.p;
        const bool cargoKnownBefore = mm.haveCargo;
        const bool cargoChanged = hasCargo && cargoKnownBefore && mm.lastCargo != cargo;
        if (!u.moving && samePos && !cargoChanged) ++mm.sameSteps;
        else mm.sameSteps = 0;
        mm.last = u.p;
        mm.lastFrame = c.frame;
        if (hasCargo) {
            mm.lastCargo = cargo;
            mm.haveCargo = true;
        }

        const Obj* threat = nullptr;
        double threatDist = 1e9;
        for (const auto& e : c.enemies) {
            if (!is_combat(e)) continue;
            const double es = strength(e);
            if (es < 0.12) continue;
            const double d = dist(e.p, u.p);
            const double reach = is_building(e)
                ? (one_of(e.type, {"GTGCAN", "ATESLA", "TESLA", "NALASR"}) ? 14.0 : 11.0)
                : 10.5;
            if (d > reach) continue;
            const double localOwn = own_strength_at(c, u.p, 7.5);
            const double pressure = es * (is_building(e) ? 1.8 : 1.0);
            if (d > 6.0 && pressure <= localOwn * 0.75 + 0.20) continue;
            if (d < threatDist) {
                threatDist = d;
                threat = &e;
            }
        }
        if (threat) {
            if (mm.evacUntil > c.frame && mm.evacTarget.valid() &&
                (u.moving || c.frame - mm.lastOrder < 60))
                continue;
            const Pos shelter = find_base_shelter(c, n, u, threat->p);
            if (shelter.valid() && shelter != u.p) {
                if (c.frame - mm.lastOrder >= 30 || mm.lastEvac != shelter) {
                    b.march(u, shelter, false, 900);
                    mm.lastOrder = c.frame;
                    mm.sameSteps = 0;
                    mm.evacTarget = shelter;
                    mm.lastEvac = shelter;
                    mm.evacUntil = c.frame + 120;
                }
            } else {
                mm.evacUntil = c.frame + 16;
            }
            continue;
        }
        if (u.moving) continue;

        const Str mi = u.mission;
        const bool knownMission = !mi.empty();
        const bool explicitIdle = !knownMission || one_of(mi, {"None", "Guard", "Area_Guard", "AreaGuard"});
        const bool idleMission = knownMission &&
            !one_of(mi, {"Harvest", "Unload", "Return", "Enter", "Move", "MoveToObject",
                         "Attack", "AttackMove", "Guard", "Area_Guard", "AreaGuard"});
        bool suspicious = false;
        if (explicitIdle || idleMission) {
            if (mm.sameSteps >= 2) suspicious = true;
        } else if (mi == "Harvest") {
            if (hasCargo) {
                if (cargoKnownBefore && !cargoChanged && mm.sameSteps >= 12) suspicious = true;
            } else if (mm.sameSteps >= 36) {
                suspicious = true;
            }
        } else if (mi == "Unload" || mi == "Return" || mi == "Enter") {
            if (hasCargo && cargo <= 0 && mm.sameSteps >= 6) suspicious = true;
            else if (hasCargo && cargo > 0 && mm.sameSteps >= 16) suspicious = true;
            else if (!hasCargo && mm.sameSteps >= 18) suspicious = true;
        } else if (!knownMission) {
            if (mm.sameSteps >= 12) suspicious = true;
        }
        if (!suspicious) continue;
        if (c.frame - mm.lastOrder < 64) continue;

        const int basePrio = explicitIdle ? 880 : 810;
        const int stuckPrio = std::min(930, basePrio + (c.cash < 800 ? 20 : 0));
        if (loaded) {
            const DeliveryGoal dg = best_delivery_goal(c, n, u);
            if (dg.dest.valid() && dg.dest != u.p) {
                b.march(u, dg.dest, false, std::min(930, stuckPrio + 15));
                mm.lastOrder = c.frame;
                mm.sameSteps = 0;
                mm.lastCargo = hasCargo ? cargo : -999;
                mm.haveCargo = hasCargo;
                continue;
            }
            continue;
        }

        const Move mv = mobility(u);
        const ActRef* best = nullptr;
        double best_score = -1e9;
        for (const auto& a : acts) {
            if (a.kind != "harvest" || a.unit != u.id) continue;
            const Pos cell{a.x, a.y};
            if (!cell.valid() || !n.interior(cell) || n.blocked(cell)) continue;
            const int rc = n.route(u.p, cell, mv);
            if (rc < 0 || rc > 900 || !route_not_absurd(rc, u.p, cell)) continue;
            if (!path_under_fire(c, u.p, cell)) continue;
            const double en = enemy_strength_at(c, cell, 8.0);
            if (en > 0.2 && own_strength_at(c, cell, 8.0) < en * 1.05 + 0.25) continue;
            double sc = 70. - dist(u.p, cell) * 1.4;
            const int ore = n.ore(cell);
            if (ore > 0) sc += std::min(ore, 3000) * 0.05;
            else sc -= 25.;
            if (is_gem_cell(M, c, cell))
                sc += c.mode == Mode::Battle ? 75.0 : 45.0;
            sc -= en * 12.0;
            if (sc > best_score) {
                best_score = sc;
                best = &a;
            }
        }
        if (best) {
            b.add(*best->v, stuckPrio);
            mm.lastOrder = c.frame;
            mm.sameSteps = 0;
            mm.lastCargo = hasCargo ? cargo : -999;
            mm.haveCargo = hasCargo;
            continue;
        }
        const Pos goal = best_reachable_ore(c, n, u, M);
        if (goal.valid() && goal != u.p) {
            b.march(u, goal, false, stuckPrio);
            mm.lastOrder = c.frame;
            mm.sameSteps = 0;
            mm.lastCargo = hasCargo ? cargo : -999;
            mm.haveCargo = hasCargo;
        }
    }

    std::unordered_set<std::string> spy_targets_used;
    for (const auto& u : c.units) {
        if (u.type != "SPY") continue;
        EngMemo& sm = M.engineers[std::string(u.id)];
        const ActRef* best = nullptr;
        int best_prio = 0;
        for (const auto& a : acts) {
            if (a.kind != "infiltrate" || a.unit != u.id) continue;
            if (spy_targets_used.contains(std::string(a.target))) continue;
            const Obj* t = c.enemy(a.target);
            if (!t || !is_building(*t)) continue;
            int prio = 650;
            if (is_superweapon_building(t->type)) prio = 840;
            else if (one_of(t->type, {"GATECH", "NATECH", "YATECH"})) prio = 800;
            else if (one_of(t->type, {"GAAIRC", "AMRADR", "NARADR", "NAPSIS", "NAPSYB"})) prio = 760;
            else if (one_of(t->type, {"GAPOWR", "NAPOWR", "YAPOWR", "NANRCT"})) prio = 740;
            else if (one_of(t->type, {"GAREFN", "NAREFN", "GAWEAP", "NAWEAP", "YAWEAP"})) prio = 720;
            if (prio > best_prio) {
                best_prio = prio;
                best = &a;
            }
        }
        if (best) {
            b.add(*best->v, best_prio);
            spy_targets_used.insert(std::string(best->target));
            sm.lastOrder = c.frame;
            continue;
        }
        if (u.moving || c.frame - sm.lastOrder < 96) continue;
        const Obj* target = nullptr;
        int bestv = 0;
        for (const auto& e : c.enemies) {
            if (!is_building(e)) continue;
            int v = 500;
            if (is_superweapon_building(e.type)) v = 850;
            else if (one_of(e.type, {"GATECH", "NATECH", "YATECH"})) v = 760;
            else if (one_of(e.type, {"GAAIRC", "AMRADR", "NARADR"})) v = 700;
            else if (one_of(e.type, {"GAPOWR", "NAPOWR", "YAPOWR", "NANRCT"})) v = 650;
            else if (one_of(e.type, {"GAREFN", "NAREFN", "GAWEAP", "NAWEAP", "YAWEAP"})) v = 620;
            if (v > bestv) {
                bestv = v;
                target = &e;
            }
        }
        if (!target) continue;
        Pos ap = approach_for(n, target->p, u.p, mobility(u), 5);
        if (!ap.valid() || n.route(u.p, ap, mobility(u)) < 0 ||
            !path_under_fire(c, u.p, ap))
            continue;
        issue_advance(b, c, n, u, ap, 480, &sm);
    }

    std::unordered_map<Str, int> committedAirDamage;
    for (const auto& u : c.units) {
        if (u.type != "ORCA" && u.type != "BEAG") continue;
        RawUnit info;
        auto rit = raw.find(std::string(u.id));
        if (rit != raw.end()) info = rit->second;
        if (info.has_ammo && info.ammo <= 0) continue;
        if (info.has_reloading && info.reloading) continue;
        if (u.hp <= 20) continue;
        AirMemo& am = M.aircraft[std::string(u.id)];
        if (!am.target.empty() && c.enemy(am.target)) {
            if (c.frame - am.lastOrder < 48 ||
                    (c.frame - am.lastOrder < 320 && (u.mission == "Attack" || u.moving))) {
                const auto* t = c.enemy(am.target);
                committedAirDamage[t->id] += u.type == "BEAG" ? 200 : 150;
                continue;
            }
        }
        const ActRef* best_act = nullptr;
        const Obj* best_tgt = nullptr;
        double best_score = -1e9;
        for (const auto& e : c.enemies) {
            if (is_air(e)) continue; // Harrier/Eagle carry an air-to-ground missile.
            const ActRef* act = find_action(acts, "attack", u.id, e.id);
            if (!act) {
                for (const auto& a : acts) {
                    if (a.kind != "force_attack" || a.unit != u.id) continue;
                    if (a.target == e.id || (a.target.empty() && a.x == e.p.x && a.y == e.p.y)) {
                        act = &a;
                        break;
                    }
                }
            }
            if (!act) continue;
            double sc = 170.;
            if (is_engineer(e.type)) {
                sc += 360.;
                if (dist(e.p, c.home) <= 18.0 || enemy_near_neutral(c, e.p, 10.0)) sc += 180.;
            } else if (is_miner(e.type)) {
                sc += 220.;
            } else if (is_building(e)) {
                if (is_superweapon_building(e.type)) sc += 360.;
                else if (one_of(e.type, {"GACNST", "NACNST", "YACNST"})) sc += 300.;
                else if (one_of(e.type, {"GATECH", "NATECH", "YATECH", "GAAIRC", "AMRADR", "NARADR"})) sc += 230.;
                else if (one_of(e.type, {"GAREFN", "NAREFN", "GAWEAP", "NAWEAP", "YAWEAP",
                                         "GAPILE", "NAHAND", "YABRCK"}))
                    sc += 200.;
                else if (is_armed_building(e.type)) sc += 120.;
                else sc += 80.;
            } else if (is_ship(e) && is_combat(e)) {
                sc += 140.;
            } else if (e.category == "infantry") {
                sc += 60.;
            } else {
                sc += 110.;
            }
            if (e.hp <= 30) sc += 180.;
            else if (e.hp <= 55) sc += 100.;
            else if (e.hp <= 75) sc += 30.;
            if (u.type == "BEAG" && e.hp <= 60) sc += 55.;
            if (is_combat(e) && dist(e.p, c.home) <= 18.0) sc += 90.;
            if (c.mode == Mode::Battle && one_of(e.type, {"HTNK", "TNKD", "DESO", "SREF", "DLPH", "YURI"})) {
                for (const auto& m : c.units) {
                    if (!is_miner(m.type) || d2(m.p,e.p) > 144) continue;
                    sc += 220.;
                    break;
                }
            }
            const int hpGuess = (is_building(e) || is_miner(e.type) || is_mcv(e.type)) ? 1000 :
                e.category == "infantry" ? 130 : is_ship(e) ? 560 : 410;
            if (auto old = committedAirDamage.find(e.id); old != committedAirDamage.end()) {
                if (old->second >= hpGuess * std::max(5, e.hp) / 100) sc -= 330.;
                else sc += std::min(old->second / 5, 65);
            }
            const int aa = aa_threat_count(c, e.p, 8.0);
            if (aa >= 1) sc -= aa * 165.;
            if (aa >= 3) continue;
            if (aa >= 2 && !(is_building(e) && is_superweapon_building(e.type)) && e.hp > 35)
                continue;
            sc -= dist(u.p, e.p) * 1.25;
            if (sc > best_score) {
                best_score = sc;
                best_act = act;
                best_tgt = &e;
            }
        }
        if (!best_act || !best_tgt || best_score <= 120.0) continue;
        int prio = 680;
        if (best_score >= 620.0) prio = 880;
        else if (best_score >= 430.0) prio = 800;
        else if (best_score >= 310.0) prio = 740;
        b.add(*best_act->v, prio);
        committedAirDamage[best_tgt->id] += u.type == "BEAG" ? 200 : 150;
        am.target = std::string(best_tgt->id);
        am.lastOrder = c.frame;
    }

    handle_superweapons(c, n, b, M);
}

} // namespace bot
