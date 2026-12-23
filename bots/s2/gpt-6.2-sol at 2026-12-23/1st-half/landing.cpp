#include "bot.hpp"

#include <climits>
#include <cstdint>
#include <numeric>
#include <vector>

namespace bot {
namespace {

constexpr int kSide = 512;
constexpr int kCells = kSide * kSide;
inline int cellId(Pos p) { return p.y * kSide + p.x; }

struct Scratch {
    std::array<std::uint32_t, kCells> seen{};
    std::array<std::int16_t, kCells> dist{};
    std::vector<int> q;
    std::uint32_t tag = 0;
    Scratch() { q.reserve(16000); }
    std::uint32_t next() {
        if (++tag == 0) { seen.fill(0); tag = 1; }
        return tag;
    }
};
Scratch& scratch() { static Scratch s; return s; }

bool nearTag(const Scratch& sc, std::uint32_t tag, Pos p, int r) {
    if (!tag) return false;
    for (int dy = -r; dy <= r; ++dy) {
        for (int dx = -r; dx <= r; ++dx) {
            Pos q{p.x + dx, p.y + dy};
            if (q.valid() && sc.seen[cellId(q)] == tag) return true;
        }
    }
    return false;
}

std::uint32_t floodFoot(const Nav& nav, Pos seed, Scratch& sc) {
    if (!seed.valid()) return 0;
    Pos s = nav.snap(seed, seed, Move::Foot, 10, false);
    if (!s.valid() || !nav.traversable(s, Move::Foot, false)) return 0;
    std::uint32_t tag = sc.next();
    sc.q.clear();
    sc.q.push_back(cellId(s));
    sc.seen[cellId(s)] = tag;
    sc.dist[cellId(s)] = 0;
    static const int dx[4] = {1, -1, 0, 0};
    static const int dy[4] = {0, 0, 1, -1};
    for (std::size_t h = 0; h < sc.q.size() && sc.q.size() < 14000; ++h) {
        int cur = sc.q[h];
        Pos p{cur & 511, cur >> 9};
        for (int i = 0; i < 4; ++i) {
            Pos n{p.x + dx[i], p.y + dy[i]};
            if (!n.valid()) continue;
            int ni = cellId(n);
            if (sc.seen[ni] == tag) continue;
            if (!nav.traversable(n, Move::Foot, false)) continue;
            sc.seen[ni] = tag;
            sc.dist[ni] = static_cast<std::int16_t>(sc.dist[cur] + 1);
            sc.q.push_back(ni);
        }
    }
    return tag;
}

bool unsafePoint(const Ctx& c, Pos p, bool shipSpot) {
    for (const auto& e : c.enemies) {
        int d = cheb(e.p, p);
        if (is_ship(e)) {
            if (is_combat(e)) {
                if (d < (shipSpot ? 20 : 18)) return true;
            } else if (d < 9) return true;
        } else if (is_building(e) && is_armed_building(e.type)) {
            int r = e.type == "GTGCAN" ? 26 : (shipSpot ? 15 : 16);
            if (d < r) return true;
        } else if (is_air(e) && is_combat(e)) {
            if (d < (shipSpot ? 16 : 13)) return true;
        } else if (!is_building(e) && is_combat(e)) {
            if (d < (shipSpot ? 6 : 8)) return true;
        }
    }
    return false;
}

bool pathSafe(const Ctx& c, Pos a, Pos b) {
    int steps = std::clamp(cheb(a, b) / 8, 2, 12);
    for (int i = 1; i < steps; ++i) {
        Pos q{a.x + (b.x - a.x) * i / steps, a.y + (b.y - a.y) * i / steps};
        if (unsafePoint(c, q, true)) return false;
    }
    return !unsafePoint(c, b, true);
}

bool shipThreatened(const Ctx& c, Pos p) {
    for (const auto& e : c.enemies) {
        int d = cheb(e.p, p);
        if (is_ship(e) && is_combat(e) && d < 16) return true;
        if (is_building(e) && is_armed_building(e.type) && d < (e.type == "GTGCAN" ? 24 : 13)) return true;
        if (is_air(e) && is_combat(e) && d < 12) return true;
        if (!is_building(e) && !is_ship(e) && !is_air(e) && is_combat(e) && d < 6) return true;
    }
    return false;
}

Pos knownFallback(const Nav& nav, Pos goal, Pos from) {
    for (int i = 1; i <= 20; ++i) {
        Pos p = blend(goal, from, i * 5);
        if (p.valid() && nav.sampled(p) && nav.traversable(p, Move::Amphibious, false) &&
            nav.route(from, p, Move::Amphibious) >= 0) return p;
    }
    return {-1, -1};
}

bool issueMove(const Ctx& c, const Nav& nav, Book& book, const Obj& ship, Pos goal, int prio) {
    if (!goal.valid()) return false;
    Pos target = goal;
    if (!nav.sampled(target) && (!ship.has("march") || !c.explored)) {
        target = knownFallback(nav, target, ship.p);
        if (!target.valid()) return false;
    }
    if (!nav.sampled(target) && !nav.interior(target)) return false;
    if (!nav.sampled(target) && (!ship.has("march") || !c.explored)) return false;
    if (nav.route(ship.p, target, Move::Amphibious) < 0) {
        Pos snapped = nav.snap(target, ship.p, Move::Amphibious, 8, false);
        if (!snapped.valid() || nav.route(ship.p, snapped, Move::Amphibious) < 0) return false;
        target = snapped;
    }
    if (ship.dest.valid() && cheb(ship.dest, target) <= 2 &&
        !ship.mission.empty() && ship.mission != "None") return true;
    if (ship.p == target) return true;
    book.march(ship, target, false, prio);
    return true;
}

Pos homeAnchor(const Ctx& c, const Nav& nav, Pos from) {
    Pos home = c.home.valid() ? c.home : c.rally;
    if (!home.valid()) home = nav.center();
    if (!home.valid()) return {-1, -1};
    for (int r : {24, 32, 16}) {
        Pos p = nav.snap(home, from, Move::Water, r, false);
        if (p.valid() && nav.route(from, p, Move::Amphibious) >= 0 && !unsafePoint(c, p, true)) return p;
    }
    Pos p = nav.snap(home, from, Move::Amphibious, 18, false);
    if (p.valid() && nav.route(from, p, Move::Amphibious) >= 0 && !unsafePoint(c, p, true)) return p;
    return {-1, -1};
}

Pos rendezvous(const Nav& nav, Pos shipPos, Pos engPos) {
    Pos best{-1, -1};
    long long bestScore = LLONG_MAX;
    for (int r = 1; r <= 5; ++r) {
        for (int dy = -r; dy <= r; ++dy) {
            for (int dx = -r; dx <= r; ++dx) {
                if (std::max(std::abs(dx), std::abs(dy)) != r) continue;
                Pos q{engPos.x + dx, engPos.y + dy};
                if (!q.valid() || !nav.traversable(q, Move::Amphibious, false)) continue;
                int rc = nav.route(shipPos, q, Move::Amphibious);
                if (rc < 0) continue;
                bool foot = nav.traversable(q, Move::Foot, false);
                long long score = (foot ? 0LL : 1000000LL) + d2(q, engPos) * 100LL + rc;
                if (score < bestScore) { bestScore = score; best = q; }
            }
        }
    }
    return best;
}

int findBeach(const Ctx& c, const Nav& nav, Pos oilFoot, Pos shipPos, Scratch& sc, Pos& out) {
    if (!nav.traversable(oilFoot, Move::Foot, false)) return INT_MAX;
    std::uint32_t tag = sc.next();
    sc.q.clear();
    sc.q.push_back(cellId(oilFoot));
    sc.seen[cellId(oilFoot)] = tag;
    sc.dist[cellId(oilFoot)] = 0;
    static const int dx4[4] = {1, -1, 0, 0};
    static const int dy4[4] = {0, 0, 1, -1};
    int bestScore = INT_MAX;
    out = {-1, -1};
    for (std::size_t h = 0; h < sc.q.size() && sc.q.size() < 7000; ++h) {
        int cur = sc.q[h];
        Pos p{cur & 511, cur >> 9};
        int d = sc.dist[cur];
        bool coastal = false;
        for (int dy = -1; dy <= 1 && !coastal; ++dy) {
            for (int dx = -1; dx <= 1; ++dx) {
                if (!dx && !dy) continue;
                Pos n{p.x + dx, p.y + dy};
                if (n.valid() && nav.traversable(n, Move::Amphibious, false) &&
                    !nav.traversable(n, Move::Foot, false)) { coastal = true; break; }
            }
        }
        if (coastal && nav.traversable(p, Move::Amphibious, false) &&
            !unsafePoint(c, p, true) && !unsafePoint(c, p, false) && pathSafe(c, shipPos, p)) {
            int rc = nav.route(shipPos, p, Move::Amphibious);
            if (rc >= 0) {
                int score = rc * 2 + d * 4;
                if (score < bestScore) { bestScore = score; out = p; }
            }
        }
        for (int i = 0; i < 4; ++i) {
            Pos n{p.x + dx4[i], p.y + dy4[i]};
            if (!n.valid()) continue;
            int ni = cellId(n);
            if (sc.seen[ni] == tag) continue;
            if (!nav.traversable(n, Move::Foot, false)) continue;
            sc.seen[ni] = tag;
            sc.dist[ni] = static_cast<std::int16_t>(d + 1);
            sc.q.push_back(ni);
        }
    }
    return bestScore;
}

} // namespace

void landing(const Ctx& c, const Nav& nav, Book& book) {
    if (c.mode != Mode::Wealth) return;
    Scratch& sc = scratch();
    bool haveYard = false, haveBarracks = false;
    for (const auto& b : c.buildings) {
        if (b.constructing) continue;
        if (b.type == "GAYARD") haveYard = true;
        if (b.type == "GAPILE") haveBarracks = true;
    }
    const Obj* ship = nullptr;
    int escorts = 0;
    for (const auto& u : c.units) {
        if (u.type == "LCRF" && !ship) ship = &u;
        else if (is_ship(u) && is_combat(u)) ++escorts;
    }
    int shipPending = c.pending("LCRF");
    int onboard = 0, capacity = -1, used = 0;
    if (ship && ship->j) {
        onboard = int((*ship->j)["occupants"].integer(-1));
        if (onboard < 0 && (*ship->j)["passengers"].is_array())
            onboard = int((*ship->j)["passengers"].array().size());
        if (onboard < 0) onboard = 0;
        capacity = int((*ship->j)["capacity"].integer(-1));
        used = int((*ship->j)["passengerSizeUsed"].integer(-1));
        if (used < 0) used = onboard;
    }
    Pos home = c.home.valid() ? c.home : c.rally;
    std::uint32_t homeTag = floodFoot(nav, home, sc);
    struct Oil { Pos pos; Pos foot; };
    std::vector<Oil> oils;
    for (const auto& n : c.neutrals) {
        if (n.type != "CAOILD") continue;
        Pos foot = nav.snap(n.p, n.p, Move::Foot, 6, false);
        if (!foot.valid()) continue;
        bool atHome = homeTag ? (nearTag(sc, homeTag, n.p, 3) || nearTag(sc, homeTag, foot, 2)) : false;
        if (!atHome) oils.push_back({n.p, foot});
    }
    std::vector<const Obj*> homeEng;
    std::vector<Pos> remoteEng;
    for (const auto& u : c.units) {
        if (!is_engineer(u.type)) continue;
        bool onHome = homeTag ? nearTag(sc, homeTag, u.p, 2) : cheb(u.p, home) <= 25;
        if (onHome) homeEng.push_back(&u);
        else remoteEng.push_back(u.p);
    }
    int desired = oils.size() >= 2 ? 3 : 2;
    if (capacity > 0) desired = std::min(desired, capacity);
    desired = std::clamp(desired, 1, 3);
    if (haveYard) {
        bool committedEscort = escorts > 0 || c.pending("DEST") > 0 || c.pending("AEGIS") > 0;
        bool safe = c.enemyNear <= 0.5;
        if (safe && c.enemyAir > 0) safe = false;
        for (const auto& e : c.enemies) {
            if (is_ship(e) && is_combat(e) && cheb(e.p, home) <= 45) safe = false;
            if (is_building(e) && is_armed_building(e.type) && cheb(e.p, home) <= 26) safe = false;
        }
        bool wantLcrf = !ship && shipPending == 0 && (committedEscort || safe);
        int pendingEng = c.pending("ENGINEER");
        bool wantEng = haveBarracks && remoteEng.empty() &&
                       int(homeEng.size()) + onboard + pendingEng < desired;
        int budget = std::max(0, std::min(c.cash, c.available) - 250);
        int lcPrice = c.price("LCRF", 900), enPrice = c.price("ENGINEER", 500);
        if (wantEng && budget >= enPrice) {
            book.produce("ENGINEER", 710);
            budget -= enPrice;
        }
        if (wantLcrf && budget >= lcPrice) book.produce("LCRF", 700);
    }
    if (!ship) return;
    if (shipThreatened(c, ship->p)) {
        Pos anchor = homeAnchor(c, nav, ship->p);
        if (anchor.valid()) issueMove(c, nav, book, *ship, anchor, 900);
        else book.self(*ship, "stop", 900);
        return;
    }
    bool homeSide = homeTag ? nearTag(sc, homeTag, ship->p, 8) : cheb(ship->p, home) <= 30;
    std::vector<const Obj*> idle;
    bool entering = false;
    for (const auto* e : homeEng) {
        if (e->mission == "Enter") { entering = true; continue; }
        if (one_of(e->mission, {"Capture", "Sabotage", "Infiltrate"})) continue;
        idle.push_back(e);
    }
    std::sort(idle.begin(), idle.end(), [&](const Obj* a, const Obj* b) {
        return d2(a->p, ship->p) < d2(b->p, ship->p);
    });
    if (onboard <= 0 && !homeSide) {
        Pos anchor = homeAnchor(c, nav, ship->p);
        if (anchor.valid()) issueMove(c, nav, book, *ship, anchor, 640);
        return;
    }
    if (homeSide && onboard < desired && (!idle.empty() || entering)) {
        int needed = desired - onboard;
        bool hasSpace = capacity <= 0 || used < capacity;
        bool issued = false;
        if (!ship->moving && hasSpace && !unsafePoint(c, ship->p, true)) {
            for (const auto* e : idle) {
                if (needed <= 0) break;
                if (cheb(e->p, ship->p) > 4) continue;
                if (!e->has("board")) continue;
                book.target(*e, "board", *ship, 690);
                --needed;
                issued = true;
            }
        }
        if (issued || idle.empty()) return;
        for (int pass = 0; pass < 2; ++pass) {
            Pos best{-1, -1};
            long long bestScore = LLONG_MAX;
            for (const auto* e : idle) {
                Pos q = rendezvous(nav, ship->p, e->p);
                if (!q.valid() || nav.route(ship->p, q, Move::Amphibious) < 0) continue;
                bool foot = nav.traversable(q, Move::Foot, false);
                long long score = (pass == 0 ? (foot ? 0 : 1) : 0) * 1000000LL +
                                  nav.route(ship->p, q, Move::Amphibious);
                if (score < bestScore) { bestScore = score; best = q; }
            }
            if (best.valid()) { issueMove(c, nav, book, *ship, best, 660); return; }
        }
        return;
    }
    if (onboard <= 0) return;
    Pos bestBeach{-1, -1};
    int bestScore = INT_MAX;
    std::vector<int> order(oils.size());
    std::iota(order.begin(), order.end(), 0);
    std::sort(order.begin(), order.end(), [&](int a, int b) {
        return d2(oils[a].pos, ship->p) < d2(oils[b].pos, ship->p);
    });
    int tried = 0;
    for (int idx : order) {
        if (tried++ >= 4) break;
        const Oil& oil = oils[idx];
        bool assigned = false;
        for (Pos rp : remoteEng) {
            const int dx = std::abs(rp.x - oil.foot.x), dy = std::abs(rp.y - oil.foot.y);
            const int octile = 10 * std::max(dx, dy) + 4 * std::min(dx, dy);
            const int rc = nav.route(rp, oil.foot, Move::Foot);
            if (rc >= 0 && rc <= octile + 42) {
                assigned = true; break;
            }
        }
        if (assigned || unsafePoint(c, oil.pos, false)) continue;
        Pos b{-1, -1};
        int score = findBeach(c, nav, oil.foot, ship->p, sc, b);
        if (b.valid() && score < bestScore) { bestScore = score; bestBeach = b; }
    }
    if (bestBeach.valid()) {
        if (cheb(ship->p, bestBeach) <= 2) {
            if (ship->mission == "Unload") return;
            for (const auto& a : c.v["actions"].array()) {
                if (a["kind"].string() == "unload" && a["unit"].string() == ship->id) {
                    book.add(a, 830);
                    return;
                }
            }
            if (ship->p != bestBeach) issueMove(c, nav, book, *ship, bestBeach, 660);
            return;
        }
        issueMove(c, nav, book, *ship, bestBeach, 660);
        return;
    }
    const Pos center = nav.center();
    if (!center.valid() || cheb(ship->p, center) <= 5) return;
    Pos goal = nav.scout(ship->p, Move::Amphibious, center, (c.tick / 4) & 7);
    if (!goal.valid() || nav.route(ship->p, goal, Move::Amphibious) < 0) goal = center;
    if (!goal.valid() || unsafePoint(c, goal, true) || !pathSafe(c, ship->p, goal)) return;
    issueMove(c, nav, book, *ship, goal, 580);
}

} // namespace bot
