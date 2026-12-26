#include "bot.hpp"

#include <algorithm>
#include <cmath>
#include <string>
#include <unordered_map>
#include <vector>

namespace bot {
namespace {

constexpr double kStandMin = 8.5;
constexpr double kStandMax = 10.0;
constexpr double kOpenTopRange = 2.0;
constexpr double kOpenTopDamage = 1.2;

struct Rally {
    int frame = -100000;
    Pos goal{-1, -1};
    int tries = 0;
};
struct Memo {
    int lastTick = -1, lastFrame = -1, lastPrune = -100000;
    std::unordered_map<std::string, std::pair<int, std::string>> board;
    std::unordered_map<std::string, Rally> rally;
};
Memo& memo() {
    static Memo m;
    return m;
}
Pos clamp_pos(Pos p) {
    return {std::clamp(p.x, 0, 511), std::clamp(p.y, 0, 511)};
}
bool own_ggi(const Obj& u) {
    return u.type == "GGI" && u.online && !u.constructing && u.has("board");
}
bool tank(const Obj& e) {
    if (!e.online || is_building(e) || is_air(e) || is_ship(e) || !is_combat(e)) return false;
    if (is_mcv(e.type) || is_miner(e.type) || is_engineer(e.type)) return false;
    return one_of(e.type, {"HTNK", "MTNK", "LTNK", "APOC", "MGTK", "TNKD"}) ||
           (e.category == "vehicle" && mobility(e) == Move::Land);
}
bool hostile(const Obj& e) {
    return e.online && (is_combat(e) || is_engineer(e.type) || e.type == "DRON");
}
double threat_reach(const Obj& e) {
    if (e.type == "GTGCAN") return 15.0;
    if (is_building(e)) return 8.0;
    if (is_air(e)) return 9.0;
    if (e.type == "GGI") return 8.0;
    return e.category == "infantry" ? 6.0 : 6.5;
}
double effective_range(const Ctx& c) {
    double r = 8.0;
    if (const auto* rr = c.rules.type("GGI")) {
        const double v = (*rr)["secondaryRange"].integer(0) / 256.0;
        if (v > 1.0 && v < 25.0) r = v;
    }
    return std::clamp(r + kOpenTopRange, 6.0, 14.0);
}
double primary_range(const Ctx& c) {
    if (const auto* r = c.rules.type("BFRT")) {
        const double v = (*r)["primaryRange"].integer(0) / 256.0;
        if (v > 1.0 && v < 25.0) return v;
    }
    return 5.5;
}
int load_and_cap(const Obj& b, int& cap) {
    cap = 5;
    if (!b.j) return 0;
    const int c = int((*b.j)["capacity"].integer(0));
    if (c > 0) cap = std::min(c, 5);
    if ((*b.j)["passengers"].is_array())
        return std::min(int((*b.j)["passengers"].array().size()), cap);
    return std::clamp(int((*b.j)["occupants"].integer(0)), 0, cap);
}
double own_strength(const Ctx& c, Pos p, const Obj* self, int passengers) {
    double s = 0.0;
    for (const auto& u : c.units)
        if (&u != self && dist(u.p, p) <= 11.0) s += strength(u);
    if (self) s += strength(*self) + 0.45 * kOpenTopDamage * passengers;
    for (const auto& b : c.buildings)
        if (is_armed_building(b.type) && dist(b.p, p) <= 13.0) s += strength(b);
    return s;
}
double enemy_strength(const Ctx& c, Pos p, double r = 11.5) {
    double s = 0.0;
    for (const auto& e : c.enemies)
        if (hostile(e) && dist(e.p, p) <= r) s += strength(e);
    return s;
}
bool calm_cover(const Ctx& c, Pos p) {
    for (const auto& e : c.enemies)
        if (hostile(e) && dist(e.p, p) <= (is_air(e) ? 16.0 : 14.0)) return false;
    auto anchor = [&](Pos a) { return a.valid() && dist(a, p) <= 22.0; };
    if (anchor(c.home) || anchor(c.rally)) return true;
    for (const auto& b : c.buildings)
        if (dist(b.p, p) <= (is_armed_building(b.type) ? 16.0 : 11.0)) return true;
    for (const auto& u : c.units)
        if (is_combat(u) && dist(u.p, p) <= 8.0) return true;
    return false;
}
bool same_land(const Nav& nav, const Obj& g, const Obj& b) {
    if (mobility(g) != Move::Foot || mobility(b) != Move::Land) return false;
    if (!nav.traversable(g.p, Move::Foot) || !nav.traversable(b.p, Move::Land)) return false;
    return nav.route(g.p, b.p, Move::Foot) >= 0 && nav.route(b.p, g.p, Move::Land) >= 0;
}
bool good_cell(const Nav& nav, const Obj& u, Pos q) {
    if (!q.valid() || !nav.goal_ok(q) || nav.blocked(q) || nav.occupied(q) || !nav.interior(q))
        return false;
    const Move m = mobility(u);
    if (!nav.traversable(q, m, false) && !nav.traversable(q, m, true)) return false;
    return nav.route(u.p, q, m) >= 0;
}
bool immediate_threat(const Ctx& c, Pos p) {
    for (const auto& e : c.enemies)
        if (hostile(e) && dist(p, e.p) <= threat_reach(e) + 0.75) return true;
    return false;
}
bool safe_spot(const Ctx& c, Pos p, const Obj* self, int passengers, bool strict) {
    const double own = own_strength(c, p, self, passengers);
    const double foe = enemy_strength(c, p);
    if (foe > own * (strict ? 1.05 : 1.25) + (strict ? 0.5 : 1.2)) return false;
    for (const auto& e : c.enemies)
        if (e.type == "GTGCAN" && hostile(e) && dist(p, e.p) <= 15.5 && own < 5.0) return false;
    return true;
}
int unit_speed(const Ctx& c, Str t, int fallback) {
    if (const auto* r = c.rules.type(t)) {
        const int s = int((*r)["speed"].integer(0));
        if (s > 0) return s;
    }
    return fallback;
}
bool slower_unit(const Ctx& c, const Obj& u, const Obj& b) {
    if (&u == &b || u.type == "BFRT" || is_building(u) || is_air(u) || is_ship(u) || !u.online)
        return false;
    return unit_speed(c, u.type, mobility(u) == Move::Foot ? 3 : 5) < unit_speed(c, "HTNK", 6);
}
Pos shield_anchor(const Ctx& c, const Obj& b, const Obj& rh) {
    if (dist(rh.p, b.p) > 16.0) return {};
    const Obj* ward = nullptr;
    double best = 1e9;
    for (const auto& u : c.units) {
        if (!slower_unit(c, u, b)) continue;
        const double dr = dist(rh.p, u.p);
        if (dr <= kStandMin || dr > 15.0 || dist(u.p, b.p) > 15.0) continue;
        if (one_of(u.mission, {"Board", "Enter", "Load"})) continue;
        const double score = dr + 0.35 * dist(u.p, b.p);
        if (score < best) { best = score; ward = &u; }
    }
    if (!ward) return {};
    const double dx = ward->p.x - rh.p.x, dy = ward->p.y - rh.p.y;
    const double len = std::max(1.0, std::sqrt(dx * dx + dy * dy));
    return {int(std::lround(rh.p.x + dx * (kStandMin + 0.7) / len)),
            int(std::lround(rh.p.y + dy * (kStandMin + 0.7) / len))};
}
Pos evade_goal(const Ctx& c, const Nav& nav, const Obj& b, const Obj& threat, int passengers) {
    const double cur = std::max(0.1, dist(b.p, threat.p));
    const double base = std::atan2(double(b.p.y - threat.p.y), double(b.p.x - threat.p.x));
    Pos best{-1, -1};
    double top = -1e9;
    for (int k = -2; k <= 2; ++k) {
        const double a = base + k * 0.38;
        for (double r : {4.0, 6.0}) {
            const Pos raw = clamp_pos({int(std::lround(b.p.x + std::cos(a) * r)),
                                       int(std::lround(b.p.y + std::sin(a) * r))});
            const Pos q = nav.snap(raw, b.p, Move::Land, 2, true);
            if (!q.valid() || cheb(q, b.p) < 2 || !good_cell(nav, b, q)) continue;
            const double nd = dist(q, threat.p);
            if (nd <= cur + 0.6) continue;
            const double foe = enemy_strength(c, q);
            const double own = own_strength(c, q, &b, passengers);
            if (foe > own * 1.35 + 1.5 && nd < cur + 1.6) continue;
            double score = (nd - cur) * 2.2 - 0.08 * dist(q, b.p) - std::max(0.0, foe - own) * 1.4;
            if (c.home.valid()) score -= 0.045 * dist(q, c.home);
            if (score > top) { top = score; best = q; }
        }
    }
    return best;
}
Pos approach_cell(const Ctx& c, const Nav& nav, const Obj& b, Pos raw, const Obj& tn,
                  int passengers) {
    for (int rad : {2, 5}) {
        const Pos q = nav.snap(clamp_pos(raw), b.p, Move::Land, rad, true);
        if (!q.valid() || cheb(q, b.p) < 1 || !good_cell(nav, b, q)) continue;
        const double d = dist(q, tn.p);
        if (d < kStandMin || d > kStandMax + 0.3) continue;
        if (!safe_spot(c, q, &b, passengers, true)) continue;
        return q;
    }
    return {};
}
bool in_fire_zone(const Ctx& c, Pos p, double r) {
    for (const auto& e : c.enemies)
        if (e.online && (is_combat(e) || is_armed_building(e.type)) && dist(p, e.p) <= r) return true;
    return false;
}
const Obj* nearest_tank(const Ctx& c, Pos p, double& d) {
    const Obj* best = nullptr;
    d = 1e9;
    for (const auto& e : c.enemies) {
        if (!tank(e)) continue;
        const double x = dist(p, e.p);
        if (x < d) { d = x; best = &e; }
    }
    return best;
}
void add_board(const Ctx& c, Book& book, const Obj& g, const Obj& b, int prio) {
    for (const auto& a : c.v["actions"].array()) {
        if (a["kind"].string() != "board" || a["unit"].string() != g.id ||
            a["target"].string() != b.id) continue;
        book.add(a, prio);
        return;
    }
    book.target(g, "board", b, prio);
}

} // namespace

void fortress(const Ctx& c, const Nav& nav, Book& book) {
    if (c.mode != Mode::Battle) return;
    Memo& m = memo();
    if (c.tick < m.lastTick || c.frame < m.lastFrame || (c.frame == 0 && m.lastFrame > 0))
        m = Memo{};
    m.lastTick = c.tick; m.lastFrame = c.frame;
    for (auto it = m.board.begin(); it != m.board.end();)
        it = (!c.own(it->first) || c.frame - it->second.first > 240) ? m.board.erase(it) : std::next(it);
    if (c.frame - m.lastPrune >= 600) {
        for (auto it = m.rally.begin(); it != m.rally.end();)
            it = (!c.own(it->first) || c.frame - it->second.frame > 1200)
                ? m.rally.erase(it) : std::next(it);
        m.lastPrune = c.frame;
    }

    std::vector<const Obj*> ggi;
    for (const auto& u : c.units)
        if (u.type == "GGI" && u.online && !u.constructing) ggi.push_back(&u);
    std::vector<std::pair<const Obj*, int>> bfrts;
    int onboardTotal = 0;
    for (const auto& u : c.units) {
        if (u.type != "BFRT" || !u.online || u.constructing) continue;
        int cap = 5;
        const int on = load_and_cap(u, cap);
        bfrts.push_back({&u, on});
        onboardTotal += on;
    }
    if (bfrts.empty()) return;
    const int reserve = int(ggi.size()) + onboardTotal >= 6 ? 2 : 1;
    int freeFoot = 0;
    for (const auto* g : ggi)
        if (!m.board.contains(std::string(g->id))) ++freeFoot;
    const bool enoughGgi = int(ggi.size()) + onboardTotal >= 4;
    const double eff = effective_range(c);
    int boardIssued = 0, ralliesIssued = 0;

    for (const auto& [bp, onboard] : bfrts) {
        const Obj& b = *bp;
        int cap = 5;
        const int on = load_and_cap(b, cap);
        int pending = 0;
        for (const auto& kv : m.board)
            if (kv.second.second == b.id) ++pending;
        bool needLoad = enoughGgi && on + pending < cap && freeFoot > reserve;
        bool nearBoard = false, movingNear = false;
        const bool calmB = calm_cover(c, b.p);
        if (needLoad && calmB) {
            const Obj* pick = nullptr;
            double bestD = 1e9;
            for (const auto* g : ggi) {
                if (!own_ggi(*g) || g->deployed || g->moving || m.board.contains(std::string(g->id)))
                    continue;
                if (one_of(g->mission, {"Board", "Enter", "Load"})) continue;
                const double d = dist(g->p, b.p);
                if (d > 10.0 || d >= bestD || !calm_cover(c, g->p)) continue;
                if (!same_land(nav, *g, b) || nav.route(g->p, b.p, Move::Foot) > 170) continue;
                bestD = d; pick = g;
            }
            if (pick) {
                nearBoard = true;
                if (!b.moving && boardIssued == 0) {
                    add_board(c, book, *pick, b, 650);
                    m.board[std::string(pick->id)] = {c.frame, std::string(b.id)};
                    --freeFoot;
                    ++boardIssued;
                }
            }
            movingNear = nearBoard || pending > 0;
            if (b.moving && movingNear) {
                book.self(b, "stop", 840);
                needLoad = false;
            } else if (!b.moving && movingNear) {
                book.keep(b, 820);
                needLoad = false;
            } else if (!b.moving && on + pending < 3 && !pending && ralliesIssued == 0) {
                const Obj* target = nullptr;
                double bestD = 1e9;
                for (const auto* g : ggi) {
                    if (!own_ggi(*g) || g->deployed || g->moving || m.board.contains(std::string(g->id)))
                        continue;
                    if (one_of(g->mission, {"Board", "Enter", "Load"}) || !calm_cover(c, g->p))
                        continue;
                    const double d = dist(g->p, b.p);
                    if (d < 10.5 || d > 22.0 || d >= bestD || !same_land(nav, *g, b)) continue;
                    bestD = d; target = g;
                }
                if (target) {
                    Pos raw = nav.snap(target->p, b.p, Move::Land, 4, false);
                    if (!raw.valid()) raw = nav.snap(target->p, b.p, Move::Land, 7, true);
                    if (raw.valid() && calm_cover(c, raw) && good_cell(nav, b, raw) &&
                        nav.route(b.p, raw, Move::Land) <= 200 &&
                        nav.route(target->p, raw, Move::Foot) >= 0) {
                        Rally& r = m.rally[std::string(b.id)];
                        if (cheb(r.goal, raw) > 6) r = {c.frame, raw, 0};
                        if (r.tries < 2 && c.frame - r.frame >= (r.tries == 0 ? 0 : 96)) {
                            book.march(b, raw, false, 800);
                            r.frame = c.frame; r.goal = raw; ++r.tries; ++ralliesIssued;
                        }
                    }
                }
            }
        }
        if (!calmB && needLoad) {
            const bool active = m.rally.contains(std::string(b.id)) && b.moving && b.dest.valid() &&
                cheb(b.dest, m.rally[std::string(b.id)].goal) <= 4;
            if (active) book.keep(b, 795);
        } else if (needLoad && b.moving && !nearBoard && pending == 0) {
            const bool active = m.rally.contains(std::string(b.id)) && b.dest.valid() &&
                cheb(b.dest, m.rally[std::string(b.id)].goal) <= 4;
            if (active) book.keep(b, 795);
        }

        bool moved = false, kept = false;
        if (on > 0) {
            double td = 1e9;
            const Obj* tn = nearest_tank(c, b.p, td);
            bool immediate = immediate_threat(c, b.p);
            if (tn) {
                if (td < kStandMin) immediate = true;
                Pos shield{};
                double shieldScore = 1e9;
                for (const auto& e : c.enemies) {
                    if (!e.online || e.type != "HTNK") continue;
                    const Pos a = shield_anchor(c, b, e);
                    if (!a.valid()) continue;
                    const double s = dist(a, b.p);
                    if (s < shieldScore) { shieldScore = s; shield = a; }
                }
                if (immediate || td < kStandMin) {
                    const Pos q = evade_goal(c, nav, b, *tn, on);
                    if (q.valid()) { book.march(b, q, false, 970); moved = true; }
                } else if (td > kStandMax) {
                    const double foe = enemy_strength(c, b.p, 12.0);
                    const double own = own_strength(c, b.p, &b, on);
                    if (foe <= own * 1.15 + 0.8) {
                        const double dx = b.p.x - tn->p.x, dy = b.p.y - tn->p.y;
                        const Pos raw = shield.valid() ? shield : clamp_pos({
                            int(std::lround(tn->p.x + dx * 9.3 / td)),
                            int(std::lround(tn->p.y + dy * 9.3 / td))});
                        const Pos q = approach_cell(c, nav, b, raw, *tn, on);
                        if (q.valid()) { book.march(b, q, false, 930); moved = true; }
                    } else {
                        const Pos q = evade_goal(c, nav, b, *tn, on);
                        if (q.valid()) { book.march(b, q, false, 940); moved = true; }
                    }
                } else {
                    if (shield.valid() && dist(shield, b.p) > 2.5) {
                        const Pos q = approach_cell(c, nav, b, shield, *tn, on);
                        if (q.valid()) { book.march(b, q, false, 930); moved = true; }
                    }
                    const double foe = enemy_strength(c, b.p, 12.0);
                    const double own = own_strength(c, b.p, &b, on);
                    if (!moved && foe > own * 1.35 + 1.3) {
                        const Pos q = evade_goal(c, nav, b, *tn, on);
                        if (q.valid() && dist(q, tn->p) > td + 0.5) {
                            book.march(b, q, false, 945); moved = true;
                        }
                    }
                    if (!moved && in_fire_zone(c, b.p, eff)) {
                        book.keep(b, 980); kept = true;
                    }
                }
            } else if (in_fire_zone(c, b.p, eff) && !immediate) {
                book.keep(b, 980); kept = true;
            }
        }

        const Value* atk = nullptr;
        const double pr = primary_range(c);
        for (const auto& a : c.v["actions"].array()) {
            const Str kind = a["kind"].string();
            if (a["unit"].string() != b.id || (kind != "attack" && kind != "force_attack")) continue;
            const Obj* e = c.enemy(a["target"].string());
            if (!e || is_air(*e) || (!is_combat(*e) && !is_building(*e))) continue;
            if (dist(b.p, e->p) > pr + 0.25) continue;
            if (!atk || kind == "attack") atk = &a;
        }
        if (atk && !moved && !kept) {
            const double foe = enemy_strength(c, b.p, 10.0);
            const double own = own_strength(c, b.p, &b, on);
            if (foe <= own * 1.15 + 0.8) book.add(*atk, 860);
        }
    }
}

} // namespace bot
