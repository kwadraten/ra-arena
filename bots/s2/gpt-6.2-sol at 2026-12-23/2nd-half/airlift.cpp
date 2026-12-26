#include "bot.hpp"

#include <algorithm>
#include <climits>
#include <string>
#include <vector>

namespace bot {
namespace {

constexpr int kPrio = 950, kDesired = 4;
struct Gate { std::string id; int frame = -100000; Pos goal{-1, -1}; std::string target; };

struct Memo {
    int tick = -1, frame = -1, salt = 0;
    bool hadShad = false, delivered = false, launched = false;
    int lastShadTry = -100000, lastEngTry = -100000;
    int lastUnload = -100000, lastShipOrder = -100000, lastProgress = -100000;
    int lastOnboard = -1, waitStart = -1, atGoal = -100000, goalFrame = -100000;
    std::string shipId;
    Pos goal{-1, -1}, anchor{-1, -1}, lastShipPos{-1, -1};
    std::vector<Pos> oils, recent;
    std::vector<Gate> gates;
};

int occupancy(const Obj& u, int& cap, int& used) {
    cap = used = -1;
    if (!u.j) return -1;
    const Value& j = *u.j;
    int o = j["occupants"].is_number() ? int(j["occupants"].integer(-1)) : -1;
    if (o < 0 && j["passengers"].is_array()) o = int(j["passengers"].array().size());
    cap = j["capacity"].is_number() ? int(j["capacity"].integer(-1)) : -1;
    used = j["passengerSizeUsed"].is_number() ? int(j["passengerSizeUsed"].integer(o)) : o;
    return o;
}

bool gated(Memo& M, Str id, int frame, Pos goal, Str target) {
    Gate* g = nullptr;
    for (auto& x : M.gates) if (x.id == id) { g = &x; break; }
    if (!g) { M.gates.push_back(Gate{std::string(id), -100000, {-1, -1}, {}}); g = &M.gates.back(); }
    const bool same = g->target == target && (target.empty() ? cheb(g->goal, goal) <= 2 : true);
    if (frame - g->frame < 140 && same) return true;
    g->frame = frame; g->goal = goal; g->target = std::string(target);
    return false;
}

bool safeLand(const Nav& nav, Pos p) {
    if (!p.valid() || !nav.goal_ok(p) || !nav.interior(p)) return false;
    if (nav.occupied(p) || nav.blocked(p)) return false;
    if (!nav.sampled(p) && !nav.live_sample(p)) return false;
    return nav.traversable(p, Move::Foot, false) && nav.traversable(p, Move::Land, false);
}

bool enemyClose(const Ctx& c, Pos p) {
    for (const auto& e : c.enemies) {
        if (!is_combat(e)) continue;
        const int r = is_building(e) ? (e.type == "GTGCAN" ? 18 : 10) :
                      (is_air(e) || is_ship(e)) ? 10 : 7;
        if (cheb(e.p, p) <= r) return true;
    }
    return false;
}

bool recent(const Memo& M, Pos p) {
    for (Pos q : M.recent) if (cheb(p, q) <= 2) return true;
    return false;
}
void remember(Memo& M, Pos p) {
    if (!p.valid()) return;
    M.recent.push_back(p);
    if (M.recent.size() > 4) M.recent.erase(M.recent.begin());
}

Pos findLand(const Ctx& c, const Nav& nav, const Memo& M, Pos anchor, Pos from, int radius) {
    if (!anchor.valid()) return {-1, -1};
    Pos best{-1, -1};
    long long top = LLONG_MAX;
    for (int dy = -radius; dy <= radius; ++dy) {
        for (int dx = -radius; dx <= radius; ++dx) {
            const Pos p{anchor.x + dx, anchor.y + dy};
            const int r = std::max(std::abs(dx), std::abs(dy));
            if (!safeLand(nav, p) || enemyClose(c, p) || recent(M, p)) continue;
            if (c.home.valid()) {
                const int xx = std::abs(p.x-c.home.x), yy = std::abs(p.y-c.home.y);
                const int octile = 10*std::max(xx,yy) + 4*std::min(xx,yy);
                if (octile <= 245) continue;
                const int reach = nav.route(c.home, p, Move::Foot);
                if (reach >= 0 && reach <= octile + 30) continue;
            }
            const long long s = 1000LL * r + 2LL * cheb(p, from) +
                ((static_cast<unsigned>(p.x * 131 + p.y * 17 + M.salt * 29)) & 31u);
            if (s < top) { top = s; best = p; }
        }
    }
    return best;
}

void updateOils(const Ctx& c, Memo& M) {
    auto drop = [&](Pos p) {
        M.oils.erase(std::remove_if(M.oils.begin(), M.oils.end(),
            [&](Pos q) { return cheb(q, p) <= 2; }), M.oils.end());
    };
    for (const auto& b : c.buildings) if (b.type == "CAOILD") drop(b.p);
    for (const auto& e : c.enemies) if (e.type == "CAOILD") drop(e.p);
    for (const auto& n : c.neutrals) {
        if (n.type != "CAOILD" || n.constructing) continue;
        bool have = false;
        for (Pos q : M.oils) if (cheb(q, n.p) <= 2) { have = true; break; }
        if (!have && M.oils.size() < 24) M.oils.push_back(n.p);
    }
}

Pos oilCluster(const Memo& M, Pos center, Pos from) {
    Pos best{-1, -1};
    long long top = LLONG_MIN;
    for (Pos o : M.oils) {
        int cnt = 0, sx = 0, sy = 0;
        for (Pos q : M.oils)
            if (cheb(o, q) <= 10) { ++cnt; sx += q.x; sy += q.y; }
        const Pos c{sx / cnt, sy / cnt};
        const long long s = 1000LL * cnt - 8LL * cheb(c, center) - 2LL * cheb(c, from);
        if (s > top) { top = s; best = c; }
    }
    return best;
}

Pos approachPoint(const Nav& nav, const Memo& M, Pos center, Pos from) {
    if (!center.valid()) return {-1, -1};
    for (int k = 0; k < 9; ++k) {
        const Pos c{center.x + (k % 3 - 1) * 4, center.y + (k / 3 - 1) * 4};
        const Pos q = nav.snap(c, from, Move::Air, 8, true);
        if (q.valid() && nav.goal_ok(q) && !recent(M, q)) return q;
    }
    return {-1, -1};
}

Memo& memo() { static Memo m; return m; }

} // namespace

void airlift(const Ctx& c, const Nav& nav, Book& book) {
    if (c.mode != Mode::Wealth) return;
    Memo& M = memo();
    if (c.tick == 0 || c.frame == 0 || c.tick < M.tick || c.frame < M.frame) M = Memo{};
    M.tick = c.tick; M.frame = c.frame;
    updateOils(c, M);

    const Obj* ship = nullptr;
    for (const auto& u : c.units) if (u.type == "SHAD") { ship = &u; break; }
    int onboard = 0, cap = -1, used = -1;
    if (ship) {
        const int o = occupancy(*ship, cap, used);
        onboard = std::max(0, o);
        if (M.shipId != std::string(ship->id)) {
            M.shipId.assign(ship->id); M.lastOnboard = o; M.launched = false;
            M.waitStart = -1; M.goal = M.anchor = {-1, -1};
            M.lastShipPos = ship->p; M.lastProgress = c.frame;
        } else if (o >= 0 && M.lastOnboard > 0 && onboard == 0) {
            M.delivered = true; M.launched = false; M.goal = {-1, -1}; M.recent.clear();
        }
        if (o >= 0) M.lastOnboard = onboard;
    }
    if (M.delivered) {
        if (!ship || ship->hp < 40 || c.frame >= 14000) return;
        const Value* shot = nullptr;
        double best = -1e9;
        for (const auto& a : c.v["actions"].array()) {
            if (a["kind"].string() != "attack" || a["unit"].string() != ship->id) continue;
            const Obj* e = c.enemy(a["target"].string());
            if (!e || is_air(*e) || e->category != "infantry" || d2(ship->p,e->p) > 42) continue;
            const double s = (is_engineer(e->type) ? 120. : 80.) - dist(ship->p,e->p)*3. - e->hp * 0.2;
            if (s > best) { best = s; shot = &a; }
        }
        if (shot && ship->j && (*ship->j)["target"].string() != (*shot)["target"].string() &&
                c.frame - M.lastShipOrder >= 64) {
            book.add(*shot, 911);
            M.lastShipOrder = c.frame;
        } else if (!shot && c.frame - M.lastShipOrder >= 240 && !ship->moving &&
                (!ship->j || (*ship->j)["target"].string().empty())) {
            const Pos ct = oilCluster(M, nav.center(), ship->p);
            if (ct.valid() && !enemyClose(c,ct) && cheb(ct,ship->p) > 4 && cheb(ct,ship->p) <= 16) {
                const Pos g = nav.snap(ct,ship->p,Move::Air,5,true);
                if (g.valid()) { book.march(*ship,g,false,626); M.lastShipOrder = c.frame; }
            }
        }
        return;
    }

    const bool shadKnown = c.count("SHAD") > 0 || c.pending("SHAD") > 0;
    if (shadKnown) M.hadShad = true;
    const int shadPrice = c.price("SHAD", 1000), engPrice = c.price("ENGINEER", 500);
    const int budget = std::max(0, std::min(c.cash, c.available));
    const bool needShad = !M.hadShad;
    if (needShad && c.offer("SHAD") && budget >= shadPrice + 100 && c.frame - M.lastShadTry >= 16) {
        book.produce("SHAD", 955, shadPrice); M.lastShadTry = c.frame;
    }
    const bool korea = c.enemyCountry == "Alliance" || c.enemyCountry == "Korean";
    const Str escortType = korea ? "GGI" : "E1";
    const int planned = c.count("ENGINEER") + onboard + c.pending("ENGINEER");
    if (planned < 3 && c.offer("ENGINEER") && c.frame - M.lastEngTry >= 16) {
        const int reserve = needShad ? shadPrice : 0;
        if (budget >= engPrice + reserve + 100) {
            book.produce("ENGINEER", 950, engPrice); M.lastEngTry = c.frame;
        }
    } else if (planned >= 3 && c.count(escortType) == 0 && !c.pending(escortType) &&
               !M.launched && c.frame <= 3070 && budget >= (korea ? 900 : 650)) {
        book.produce(escortType, 929, c.price(escortType, korea ? 400 : 200));
    }

    const Obj* yard = nullptr;
    for (const auto& b : c.buildings)
        if (b.type == "GAWEAP" && (!yard || (!b.constructing && yard->constructing))) yard = &b;
    const Pos base = yard ? yard->p : (c.home.valid() ? c.home : c.rally);
    if (!ship) {
        if (M.hadShad && c.pending("SHAD") == 0) return;
        if (!yard) return;
        for (const auto& u : c.units) {
            if (!is_engineer(u.type) || !u.has("march") ||
                one_of(u.mission, {"Enter", "Board", "Load"})) continue;
            const Pos stage = nav.snap(base, u.p, Move::Foot, 12, false);
            if (!stage.valid() || cheb(u.p, stage) <= 2 || gated(M, u.id, c.frame, stage, "")) continue;
            book.march(u, stage, false, 720);
        }
        return;
    }

    if (!M.lastShipPos.valid() || cheb(ship->p, M.lastShipPos) >= 1) {
        M.lastShipPos = ship->p; M.lastProgress = c.frame;
    }
    const bool nearYard = base.valid() && cheb(ship->p, base) <= 26;
    if (!M.launched && onboard < kDesired) {
        int room = kDesired - onboard;
        if (cap > 0 && used >= 0) room = std::min(room, std::max(0, cap - used));
        std::vector<const Obj*> eng;
        for (const auto& u : c.units)
            if ((is_engineer(u.type) || (u.type == escortType && !u.deployed)) && u.has("board")) eng.push_back(&u);
        std::sort(eng.begin(), eng.end(), [&](const Obj* a, const Obj* b) {
            if (is_engineer(a->type) != is_engineer(b->type)) return is_engineer(a->type);
            return d2(a->p, ship->p) < d2(b->p, ship->p);
        });
        for (const Obj* e : eng) {
            if (!is_engineer(e->type) && onboard < 2) continue;
            if (one_of(e->mission, {"Enter", "Board", "Load"})) continue;
            const int d = cheb(e->p, ship->p);
            if (nearYard && !ship->moving && d <= 4 && room > 0) {
                if (gated(M, e->id, c.frame, ship->p, ship->id)) continue;
                bool issued = false;
                for (const auto& a : c.v["actions"].array()) {
                    if (a["kind"].string() == "board" && a["unit"].string() == e->id &&
                        a["target"].string() == ship->id) {
                        book.add(a, kPrio); issued = true; break;
                    }
                }
                if (!issued) { book.target(*e, "board", *ship, kPrio); issued = true; }
                if (issued) --room;
            } else if (d > 4 && nearYard) {
                const Pos stage = nav.snap(ship->p, e->p, Move::Foot, 10, false);
                if (!stage.valid() || cheb(e->p, stage) <= 2 || gated(M, e->id, c.frame, stage, "")) continue;
                book.march(*e, stage, false, 720);
            }
        }
    }

    if (!M.launched && onboard > 0 && M.waitStart < 0) M.waitStart = c.frame;
    if (onboard == 0) M.waitStart = -1;
    if (!M.launched) {
        const int fieldEng = c.count("ENGINEER"), pendingEng = c.pending("ENGINEER");
        const bool more = pendingEng > 0 || fieldEng > 0 || c.pending(escortType) > 0 || c.count(escortType) > 0 ||
            (c.offer("ENGINEER") && fieldEng + onboard + pendingEng < 3);
        const int waited = M.waitStart >= 0 ? c.frame - M.waitStart : 0;
        bool ready = false;
        if (onboard >= kDesired) ready = true;
        else if (onboard >= 3) ready = !more || waited >= 220;
        else if (onboard > 0) ready = !more ? waited >= 120 : waited >= 440;
        if (!ready) return;
        M.launched = true;
    }
    if (onboard <= 0) return;
    if (ship->mission == "Unload" && c.frame - M.lastUnload < 180) return;

    const Pos center = nav.center();
    Pos anchor = oilCluster(M, center, ship->p);
    if (!anchor.valid()) anchor = center;
    if (M.goal.valid() && M.anchor.valid() && anchor.valid() && cheb(anchor, M.anchor) > 10)
        M.goal = M.anchor = {-1, -1};
    if (!M.goal.valid()) {
        Pos g = findLand(c, nav, M, anchor, ship->p, 26), chosen = anchor;
        if (!g.valid()) { g = findLand(c, nav, M, center, ship->p, 28); chosen = center; }
        if (!g.valid()) { g = approachPoint(nav, M, center, ship->p); chosen = center; }
        if (!g.valid()) return;
        M.goal = g; M.anchor = chosen; M.goalFrame = c.frame; M.atGoal = -100000;
        M.lastShipPos = ship->p; M.lastProgress = c.frame;
    }

    const bool atGoal = cheb(ship->p, M.goal) <= 2;
    const Value* unload = nullptr;
    if (atGoal && safeLand(nav, ship->p) && cheb(ship->p, c.home) >= 20) {
        for (const auto& a : c.v["actions"].array())
            if (a["kind"].string() == "unload" && a["unit"].string() == ship->id) { unload = &a; break; }
    }
    if (atGoal && unload) {
        M.atGoal = -100000;
        if (c.frame - M.lastUnload < 60) return;
        book.add(*unload, kPrio); M.lastUnload = c.frame;
        return;
    }
    if (atGoal) {
        if (M.atGoal < 0) M.atGoal = c.frame;
        if (ship->p != M.goal && !ship->moving && safeLand(nav, M.goal) && c.frame - M.lastShipOrder >= 64) {
            book.march(*ship, M.goal, false, 914);
            M.lastShipOrder = c.frame;
        }
        if (c.frame - M.atGoal >= 144 && !ship->moving) {
            remember(M, M.goal); M.goal = M.anchor = {-1, -1}; ++M.salt; M.atGoal = -100000;
        }
        return;
    }
    M.atGoal = -100000;
    if (c.frame - std::max(M.goalFrame, M.lastProgress) > 480) {
        remember(M, M.goal); M.goal = M.anchor = {-1, -1}; ++M.salt; return;
    }
    if (ship->moving && ship->dest.valid() && cheb(ship->dest, M.goal) <= 2) return;
    if (c.frame - M.lastShipOrder < 24) return;
    book.march(*ship, M.goal, false, 900);
    M.lastShipOrder = c.frame;
}

} // namespace bot
