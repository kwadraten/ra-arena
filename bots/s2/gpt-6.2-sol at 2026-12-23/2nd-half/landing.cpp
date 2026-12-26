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

constexpr int kRecentCap = 6;
constexpr int kOilCap = 32;

struct LandingMemo {
    int tick = -1, frame = -1;
    std::vector<Pos> oils;
    std::string shipId;
    int lastOnboard = -1;
    int waitStart = -1;
    Pos targetOil{-1, -1};
    Pos targetGoal{-1, -1};
    bool goalIsBeach = false;
    int targetFrame = -100000;
    Pos lastShipPos{-1, -1};
    int lastProgressFrame = -100000;
    int lastMoveFrame = -100000;
    int targetStuck = 0;
    int targetExplore = 0;
    int exploreSalt = 0;
    std::array<Pos, kRecentCap> recentOils{};
    std::array<Pos, kRecentCap> recentBeaches{};
    int recentOilIdx = 0, recentBeachIdx = 0;
};

LandingMemo& landingMemo() { static LandingMemo m; return m; }

bool isRecent(const std::array<Pos, kRecentCap>& a, Pos p, int r) {
    if (!p.valid()) return false;
    for (Pos q : a) if (q.valid() && cheb(p, q) <= r) return true;
    return false;
}

void rememberRecent(std::array<Pos, kRecentCap>& a, int& idx, Pos p) {
    if (!p.valid()) return;
    a[idx % kRecentCap] = p;
    ++idx;
}

void resetShipMemo(LandingMemo& m, Str id) {
    m.shipId = std::string(id);
    m.lastOnboard = -1;
    m.waitStart = -1;
    m.targetOil = {-1, -1};
    m.targetGoal = {-1, -1};
    m.goalIsBeach = false;
    m.targetFrame = -100000;
    m.lastShipPos = {-1, -1};
    m.lastProgressFrame = -100000;
    m.lastMoveFrame = -100000;
    m.targetStuck = 0;
    m.targetExplore = 0;
    m.exploreSalt = 0;
}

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
    if (!p.valid()) return true;
    for (const auto& e : c.enemies) {
        int d = cheb(e.p, p);
        if (is_ship(e)) {
            if (is_combat(e)) {
                if (d < (shipSpot ? 12 : 10)) return true;
            }
        } else if (is_building(e) && is_armed_building(e.type)) {
            if (one_of(e.type, {"NASAM", "NAFLAK"})) continue;
            int r = e.type == "GTGCAN" ? (shipSpot ? 19 : 17) : (shipSpot ? 9 : 8);
            if (d < r) return true;
        } else if (is_air(e) && is_combat(e)) {
            if (d < (shipSpot ? 10 : 7)) return true;
        } else if (!is_building(e) && is_combat(e)) {
            if (d < (shipSpot ? 6 : 7)) return true;
        }
    }
    return false;
}

bool pathSafe(const Ctx& c, Pos a, Pos b) {
    if (!a.valid() || !b.valid()) return false;
    int steps = std::clamp(cheb(a, b) / 6, 3, 16);
    for (int i = 1; i < steps; ++i) {
        Pos q{a.x + (b.x - a.x) * i / steps, a.y + (b.y - a.y) * i / steps};
        if (unsafePoint(c, q, true)) return false;
    }
    return !unsafePoint(c, b, true);
}

bool shipThreatened(const Ctx& c, Pos p) {
    for (const auto& e : c.enemies) {
        int d = cheb(e.p, p);
        if (is_ship(e) && is_combat(e) && d < 10) return true;
        if (is_building(e) && is_armed_building(e.type) && !one_of(e.type, {"NASAM", "NAFLAK"}) &&
                d < (e.type == "GTGCAN" ? 17 : 8)) return true;
        if (is_air(e) && is_combat(e) && d < 8) return true;
        if (!is_building(e) && !is_ship(e) && !is_air(e) && is_combat(e) && d < 5) return true;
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
    if (ship.dest.valid() && cheb(ship.dest, target) <= 2 && ship.moving &&
        !ship.mission.empty() && ship.mission != "None") return true;
    if (ship.p == target) return true;
    book.march(ship, target, false, prio);
    return true;
}

Pos homeAnchor(const Ctx& c, const Nav& nav, Pos from) {
    Pos home = c.home.valid() ? c.home : c.rally;
    if (!home.valid()) home = nav.center();
    if (!home.valid()) return {-1, -1};
    for (int r : {24, 32, 16, 40}) {
        Pos p = nav.snap(home, from, Move::Water, r, false);
        if (p.valid() && nav.route(from, p, Move::Amphibious) >= 0 &&
            !unsafePoint(c, p, true) && !shipThreatened(c, p)) return p;
    }
    Pos p = nav.snap(home, from, Move::Amphibious, 18, false);
    if (p.valid() && nav.route(from, p, Move::Amphibious) >= 0 &&
        !unsafePoint(c, p, true) && !shipThreatened(c, p)) return p;
    return {-1, -1};
}

Pos evadeAnchor(const Ctx& c, const Nav& nav, Pos shipPos) {
    Pos threat{-1, -1};
    int bestReach = INT_MAX;
    for (const auto& e : c.enemies) {
        if (!is_combat(e) && !(is_building(e) && is_armed_building(e.type))) continue;
        int reach = is_building(e) ? (e.type == "GTGCAN" ? 30 : 20) :
                    is_air(e) ? 24 : is_ship(e) ? 26 : 12;
        int d = cheb(e.p, shipPos);
        if (d > reach) continue;
        if (d < bestReach) { bestReach = d; threat = e.p; }
    }
    Pos best{-1, -1};
    long long bestScore = LLONG_MAX;
    auto consider = [&](Pos q) {
        if (!q.valid() || !nav.goal_ok(q)) return;
        if (!nav.traversable(q, Move::Amphibious, false)) return;
        int rc = nav.route(shipPos, q, Move::Amphibious);
        if (rc < 0 || q == shipPos) return;
        int clear = threat.valid() ? cheb(q, threat) : 100;
        if (threat.valid() && clear <= bestReach + 2) return;
        int danger = unsafePoint(c, q, true) ? 800 : 0;
        int cover = 0;
        for (const auto& u : c.units)
            if (one_of(u.type, {"DEST", "AEGIS", "GGI"}) && d2(q, u.p) <= 81) cover += 72;
        for (const auto& b : c.buildings)
            if (b.type == "NASAM" && b.online && d2(q, b.p) <= 100) cover += 100;
        long long score = 2LL * rc + std::max(0, 24 - clear) * 22LL + cheb(q, shipPos) * 2LL + danger - cover;
        if (score < bestScore) { bestScore = score; best = q; }
    };
    consider(homeAnchor(c, nav, shipPos));
    static const int dx[8] = {1, 1, 0, -1, -1, -1, 0, 1};
    static const int dy[8] = {0, 1, 1, 1, 0, -1, -1, -1};
    for (int r : {8, 14, 20, 28}) {
        for (int k = 0; k < 8; ++k) {
            Pos q{shipPos.x + dx[k] * r, shipPos.y + dy[k] * r};
            consider(q);
        }
    }
    if (best.valid()) return best;
    return homeAnchor(c, nav, shipPos);
}

Pos rendezvous(const Nav& nav, Pos shipPos, Pos engPos) {
    Pos best{-1, -1};
    long long bestScore = LLONG_MAX;
    for (int r = 1; r <= 6; ++r) {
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

int findBeach(const Ctx& c, const Nav& nav, Pos oilFoot, Pos shipPos, Scratch& sc, Pos& out,
              const std::array<Pos, kRecentCap>& recent, int salt) {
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
    for (std::size_t h = 0; h < sc.q.size() && sc.q.size() < 12000; ++h) {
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
                int score = rc * 2 + d * 4 + int((static_cast<unsigned>(cellId(p)) + salt * 17u) & 7u);
                if (isRecent(recent, p, 4)) score += 2600;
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

Pos exploreNearOil(const Ctx& c, const Nav& nav, Scratch& sc, Pos oil, Pos shipPos,
                   const std::array<Pos, kRecentCap>& recent, int salt) {
    if (!oil.valid() || !shipPos.valid()) return {-1, -1};
    Pos foot = nav.snap(oil, oil, Move::Foot, 10, false);
    if (foot.valid() && nav.traversable(foot, Move::Foot, false)) {
        std::uint32_t tag = sc.next();
        sc.q.clear();
        sc.q.push_back(cellId(foot));
        sc.seen[cellId(foot)] = tag;
        sc.dist[cellId(foot)] = 0;
        static const int dx8[8] = {1, 1, 0, -1, -1, -1, 0, 1};
        static const int dy8[8] = {0, 1, 1, 1, 0, -1, -1, -1};
        Pos best{-1, -1};
        long long bestScore = LLONG_MAX;
        int checks = 0;
        for (std::size_t h = 0; h < sc.q.size() && sc.q.size() < 3000 && checks < 180; ++h) {
            int cur = sc.q[h];
            Pos p{cur & 511, cur >> 9};
            int d = sc.dist[cur];
            for (int k = 0; k < 8; ++k) {
                Pos n{p.x + dx8[k], p.y + dy8[k]};
                if (!n.valid()) continue;
                int ni = cellId(n);
                if (!nav.sampled(n) && nav.goal_ok(n) && nav.interior(n) &&
                    nav.traversable(n, Move::Amphibious, true) &&
                    cheb(n, shipPos) >= 2 && !isRecent(recent, n, 4)) {
                    if (++checks > 180) break;
                    int rc = nav.route(shipPos, n, Move::Amphibious);
                    if (rc >= 0 && !unsafePoint(c, n, true) && pathSafe(c, shipPos, n)) {
                        long long score = 2LL * rc + 5LL * d +
                            static_cast<unsigned>(cellId(n) + salt * 13) % 11u;
                        if (score < bestScore) { bestScore = score; best = n; }
                    }
                }
                if (sc.seen[ni] == tag) continue;
                if (!nav.traversable(n, Move::Foot, false)) continue;
                sc.seen[ni] = tag;
                sc.dist[ni] = static_cast<std::int16_t>(d + 1);
                sc.q.push_back(ni);
            }
        }
        if (best.valid()) return best;
    }
    Pos scout = nav.scout(shipPos, Move::Amphibious, oil, salt);
    if (scout.valid() && nav.goal_ok(scout) && cheb(scout, shipPos) >= 2 &&
        !isRecent(recent, scout, 4) &&
        nav.route(shipPos, scout, Move::Amphibious) >= 0 &&
        !unsafePoint(c, scout, true) && pathSafe(c, shipPos, scout))
        return scout;
    static const int dx[8] = {1, 1, 0, -1, -1, -1, 0, 1};
    static const int dy[8] = {0, 1, 1, 1, 0, -1, -1, -1};
    static const int radii[5] = {4, 8, 12, 16, 22};
    Pos best{-1, -1};
    long long bestScore = LLONG_MAX;
    for (int ri = 0; ri < 5; ++ri) {
        int rot = (salt + ri * 3) & 7;
        for (int k = 0; k < 8; ++k) {
            int dir = (k + rot) & 7;
            Pos q{oil.x + dx[dir] * radii[ri], oil.y + dy[dir] * radii[ri]};
            if (!q.valid() || !nav.goal_ok(q) || cheb(q, shipPos) < 2) continue;
            if (!nav.traversable(q, Move::Water, true)) continue;
            int rc = nav.route(shipPos, q, Move::Amphibious);
            if (rc < 0) continue;
            if (unsafePoint(c, q, true) || !pathSafe(c, shipPos, q)) continue;
            long long score = 2LL * rc + 5LL * cheb(q, oil);
            if (!nav.traversable(q, Move::Water, false)) score += 90;
            if (!nav.sampled(q)) score -= 350;
            if (isRecent(recent, q, 4)) score += 4500;
            score += static_cast<unsigned>(cellId(q) + salt * 19) & 15u;
            if (score < bestScore) { bestScore = score; best = q; }
        }
    }
    return best;
}

int findBeachAny(const Ctx& c, const Nav& nav, Pos shipPos, Pos home, Pos bias,
                 Pos& out, const std::array<Pos, kRecentCap>& recent, int salt) {
    out = {-1, -1};
    if (!shipPos.valid()) return INT_MAX;
    static const int dx8[8] = {1, 1, 0, -1, -1, -1, 0, 1};
    static const int dy8[8] = {0, 1, 1, 1, 0, -1, -1, -1};
    Pos anchors[3] = {bias.valid() ? bias : nav.center(), shipPos, nav.center()};
    int bestScore = INT_MAX;
    for (int ai = 0; ai < 3; ++ai) {
        Pos anchor = anchors[ai];
        if (!anchor.valid()) continue;
        const int radius = ai == 0 ? 40 : 32;
        for (int dy = -radius; dy <= radius; dy += 2) {
            for (int dx = -radius; dx <= radius; dx += 2) {
                Pos p{anchor.x + dx, anchor.y + dy};
                if (!p.valid() || !nav.goal_ok(p)) continue;
                if (!nav.traversable(p, Move::Foot, false)) continue;
                if (home.valid() && cheb(p, home) <= 30) continue;
                if (!nav.traversable(p, Move::Amphibious, false)) continue;
                bool coastal = false;
                for (int k = 0; k < 8 && !coastal; ++k) {
                    Pos n{p.x + dx8[k], p.y + dy8[k]};
                    if (n.valid() && nav.traversable(n, Move::Amphibious, false) &&
                        !nav.traversable(n, Move::Foot, false)) coastal = true;
                }
                if (!coastal) continue;
                if (unsafePoint(c, p, true) || unsafePoint(c, p, false)) continue;
                int rc = nav.route(shipPos, p, Move::Amphibious);
                if (rc < 0 || !pathSafe(c, shipPos, p)) continue;
                int score = rc * 2 + cheb(p, bias.valid() ? bias : p) * 2 +
                            int((static_cast<unsigned>(cellId(p)) + salt * 17u) & 7u);
                if (isRecent(recent, p, 4)) score += 2600;
                if (score < bestScore) { bestScore = score; out = p; }
            }
        }
    }
    return bestScore;
}

} // namespace

void landing(const Ctx& c, const Nav& nav, Book& book) {
    if (c.mode != Mode::Wealth) return;
    LandingMemo& M = landingMemo();
    if (c.tick == 0 || c.frame == 0 || c.tick < M.tick || c.frame < M.frame) M = LandingMemo{};
    M.tick = c.tick;
    M.frame = c.frame;

    for (const auto& n : c.neutrals) {
        if (n.type != "CAOILD") continue;
        bool known = false;
        for (Pos q : M.oils) if (cheb(q, n.p) <= 1) { known = true; break; }
        if (!known && M.oils.size() < kOilCap) M.oils.push_back(n.p);
    }

    Scratch& sc = scratch();
    const bool haveYard = c.count("GAYARD") > 0;
    const bool haveBarracks = c.count("GAPILE") > 0;
    const Obj* ship = nullptr;
    for (const auto& u : c.units) {
        if (u.type == "LCRF" && !ship) ship = &u;
    }
    const int shipPending = c.pending("LCRF");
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

    std::vector<const Obj*> homeEng;
    std::vector<Pos> remoteEng;
    for (const auto& u : c.units) {
        if (!is_engineer(u.type)) continue;
        bool onHome = homeTag ? nearTag(sc, homeTag, u.p, 2) : cheb(u.p, home) <= 25;
        if (onHome) homeEng.push_back(&u);
        else remoteEng.push_back(u.p);
    }
    const int desired = capacity > 0 ? std::clamp(std::min(3, capacity), 1, 3) : 3;

    struct Oil { Pos pos; Pos foot; };
    std::vector<Oil> oils;
    oils.reserve(M.oils.size());
    for (Pos op : M.oils) {
        Pos foot = nav.snap(op, op, Move::Foot, 10, false);
        bool atHome = homeTag ?
            (nearTag(sc, homeTag, op, 3) || (foot.valid() && nearTag(sc, homeTag, foot, 2))) :
            (cheb(op, home) <= 28);
        if (atHome) continue;
        bool taken = false;
        for (const auto& b : c.buildings)
            if (cheb(b.p, op) <= 2) { taken = true; break; }
        if (!taken) for (const auto& e : c.enemies)
            if (is_building(e) && cheb(e.p, op) <= 2) { taken = true; break; }
        if (taken) continue;
        if (foot.valid()) {
            bool assigned = false;
            for (Pos rp : remoteEng) {
                const int dx = std::abs(rp.x - foot.x), dy = std::abs(rp.y - foot.y);
                const int octile = 10 * std::max(dx, dy) + 4 * std::min(dx, dy);
                const int rc = nav.route(rp, foot, Move::Foot);
                if (rc >= 0 && rc <= octile + 42) { assigned = true; break; }
            }
            if (assigned) continue;
        }
        oils.push_back({op, foot});
        if (oils.size() >= 16) break;
    }

    const int lcPrice = c.price("LCRF", 900), enPrice = c.price("ENGINEER", 500);
    const int budget = std::max(0, std::min(c.cash, c.available) - 200);
    bool ferrySafe = c.enemyNear <= 0.8;
    if (ferrySafe) {
        for (const auto& e : c.enemies) {
            const int d = cheb(e.p, home);
            if (is_ship(e) && is_combat(e) && d <= 42) { ferrySafe = false; break; }
            if (is_building(e) && is_armed_building(e.type) && d <= 26) { ferrySafe = false; break; }
            if (is_air(e) && is_combat(e) && d <= 32) { ferrySafe = false; break; }
            if (!is_building(e) && !is_ship(e) && !is_air(e) && is_combat(e) && d <= 20) {
                ferrySafe = false;
                break;
            }
        }
    }
    bool shipAtHome = false;
    if (ship) shipAtHome = homeTag ? nearTag(sc, homeTag, ship->p, 8) : cheb(ship->p, home) <= 30;
    const int pendingEng = c.pending("ENGINEER");
    const int totalEng = c.count("ENGINEER");
    const int crewPool = int(homeEng.size()) + onboard + pendingEng;
    const bool crewNeed = crewPool < desired;
    const bool moreCrewAllowed = remoteEng.empty() ||
        (shipAtHome && totalEng + pendingEng < 6 && !oils.empty());
    const bool crewWanted = haveBarracks && crewNeed && moreCrewAllowed && ferrySafe;
    const bool crewBuildable = crewWanted && budget >= enPrice && c.offer("ENGINEER") != nullptr;
    if (haveYard && !ship && shipPending == 0 && ferrySafe && budget >= lcPrice)
        book.produce("LCRF", 935, lcPrice);
    if (crewBuildable) book.produce("ENGINEER", 915, enPrice);

    bool oilContested = false;
    if (!oils.empty() || !remoteEng.empty()) {
        for (const auto& e : c.enemies) {
            if (!(is_combat(e) || is_engineer(e.type))) continue;
            for (const auto& o : oils)
                if (cheb(e.p, o.pos) <= 12) { oilContested = true; break; }
            if (!oilContested)
                for (Pos rp : remoteEng)
                    if (cheb(e.p, rp) <= 12) { oilContested = true; break; }
            if (!oilContested)
                for (Pos op : M.oils)
                    if (cheb(e.p, op) <= 12) { oilContested = true; break; }
            if (oilContested) break;
        }
    }
    const int supportCount = c.count("GGI") + c.count("E1");
    if (oilContested && ferrySafe && haveBarracks && supportCount < 2 && budget >= 250) {
        const int ggiPrice = c.price("GGI", 400);
        const int e1Price = c.price("E1", 200);
        if (c.count("GGI") < 2 && ggiPrice <= budget && c.offer("GGI"))
            book.produce("GGI", 850, ggiPrice);
        else if (c.count("E1") < 2 && e1Price <= budget && c.offer("E1"))
            book.produce("E1", 845, e1Price);
    }
    if (!ship) return;

    if (M.shipId != std::string(ship->id)) resetShipMemo(M, ship->id);
    if (M.lastOnboard > 0 && onboard == 0) {
        if (M.targetOil.valid()) rememberRecent(M.recentOils, M.recentOilIdx, M.targetOil);
        if (M.targetGoal.valid()) rememberRecent(M.recentBeaches, M.recentBeachIdx, M.targetGoal);
        M.targetOil = {-1, -1};
        M.targetGoal = {-1, -1};
        M.goalIsBeach = false;
        M.targetFrame = c.frame;
        M.targetStuck = 0;
        M.targetExplore = 0;
        M.waitStart = -1;
        ++M.exploreSalt;
    }
    if (!M.lastShipPos.valid() || cheb(ship->p, M.lastShipPos) >= 2) {
        M.lastShipPos = ship->p;
        M.lastProgressFrame = c.frame;
    }
    if (onboard != M.lastOnboard) {
        M.lastOnboard = onboard;
        M.waitStart = -1;
    }
    if (!shipAtHome || onboard <= 0) M.waitStart = -1;
    else if (M.waitStart < 0) M.waitStart = c.frame;
    const int waited = M.waitStart >= 0 ? c.frame - M.waitStart : 0;

    if (shipThreatened(c, ship->p)) {
        Pos anchor = evadeAnchor(c, nav, ship->p);
        if (anchor.valid()) {
            if (issueMove(c, nav, book, *ship, anchor, 970)) {
                M.lastMoveFrame = c.frame;
                M.targetGoal = {-1, -1};
                M.goalIsBeach = false;
            }
        } else book.self(*ship, "stop", 970);
        return;
    }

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
    if (idle.size() > 8) idle.resize(8);

    if (onboard <= 0 && !shipAtHome) {
        Pos anchor = homeAnchor(c, nav, ship->p);
        if (anchor.valid() && issueMove(c, nav, book, *ship, anchor, 660))
            M.lastMoveFrame = c.frame;
        return;
    }

    const int minCrew = std::min(desired, capacity == 1 ? 1 : 2);
    bool launch = onboard > 0 && !shipAtHome;
    if (onboard > 0 && shipAtHome) {
        if (onboard >= desired) launch = true;
        else if (onboard >= minCrew) {
            bool thirdComing = pendingEng > 0 || entering || !idle.empty() || crewBuildable;
            launch = !thirdComing || waited >= (c.frame < 4900 ? 320 : 580);
        } else {
            bool moreComing = pendingEng > 0 || entering || !idle.empty() || crewBuildable;
            if (capacity == 1 || desired <= 1) launch = true;
            else if (!haveBarracks && pendingEng == 0 && idle.empty()) launch = true;
            else launch = !moreComing || waited >= 940;
        }
    }

    if (shipAtHome && onboard < desired && !launch) {
        const bool hasSpace = capacity <= 0 || used < capacity || onboard < capacity;
        bool issued = false;
        if (!ship->moving && hasSpace && !unsafePoint(c, ship->p, true)) {
            int needed = desired - onboard;
            for (const auto* e : idle) {
                if (needed <= 0) break;
                if (cheb(e->p, ship->p) > 4) continue;
                if (!e->has("board")) continue;
                book.target(*e, "board", *ship, 950);
                --needed;
                issued = true;
            }
        }
        if (issued) return;
        if (!idle.empty()) {
            for (const auto* e : idle) {
                Pos q = rendezvous(nav, ship->p, e->p);
                if (!q.valid() || nav.route(ship->p, q, Move::Amphibious) < 0) continue;
                if (unsafePoint(c, q, true) || !pathSafe(c, ship->p, q)) continue;
                if (issueMove(c, nav, book, *ship, q, 730)) M.lastMoveFrame = c.frame;
                break;
            }
        }
        return;
    }
    if (onboard <= 0) return;

    auto goalUsable = [&](Pos q, bool /*beach*/) {
        if (!q.valid() || !nav.goal_ok(q)) return false;
        if (unsafePoint(c, q, true)) return false;
        if (nav.route(ship->p, q, Move::Amphibious) < 0) return false;
        if (!pathSafe(c, ship->p, q)) return false;
        return true;
    };

    if (M.targetGoal.valid() && cheb(ship->p, M.targetGoal) > 2) {
        int limit = M.goalIsBeach ? 480 : 360;
        if (c.frame - std::max(M.targetFrame, M.lastProgressFrame) > limit) {
            rememberRecent(M.recentBeaches, M.recentBeachIdx, M.targetGoal);
            M.targetGoal = {-1, -1};
            M.goalIsBeach = false;
            ++M.targetStuck;
            ++M.targetExplore;
            M.targetFrame = c.frame;
            if (M.targetStuck >= 2) {
                if (M.targetOil.valid()) rememberRecent(M.recentOils, M.recentOilIdx, M.targetOil);
                M.targetOil = {-1, -1};
                M.targetStuck = 0;
                M.targetExplore = 0;
            }
            ++M.exploreSalt;
        }
    }

    const Oil* cur = nullptr;
    if (M.targetOil.valid()) {
        for (const auto& o : oils)
            if (cheb(o.pos, M.targetOil) <= 1) { cur = &o; break; }
        if (!cur) {
            M.targetOil = {-1, -1};
            M.targetGoal = {-1, -1};
            M.goalIsBeach = false;
            M.targetStuck = 0;
        }
    }

    Pos goal{-1, -1};
    bool goalIsBeach = false;
    if (cur) {
        if (M.goalIsBeach && M.targetGoal.valid() && goalUsable(M.targetGoal, true)) {
            goal = M.targetGoal;
            goalIsBeach = true;
        } else {
            Pos beach{-1, -1};
            int bs = INT_MAX;
            if (cur->foot.valid() && nav.traversable(cur->foot, Move::Foot, false))
                bs = findBeach(c, nav, cur->foot, ship->p, sc, beach, M.recentBeaches, M.exploreSalt);
            if (beach.valid() && bs < INT_MAX && goalUsable(beach, true)) {
                M.targetGoal = beach;
                M.goalIsBeach = true;
                M.targetFrame = c.frame;
                M.targetStuck = 0;
                goal = beach;
                goalIsBeach = true;
            } else if (!M.goalIsBeach && M.targetExplore >= 3) {
                rememberRecent(M.recentOils, M.recentOilIdx, cur->pos);
                M.targetOil = {-1, -1};
                M.targetGoal = {-1, -1};
                M.goalIsBeach = false;
                M.targetStuck = 0;
                M.targetExplore = 0;
                ++M.exploreSalt;
                cur = nullptr;
            } else if (!M.goalIsBeach && M.targetGoal.valid() &&
                       cheb(ship->p, M.targetGoal) > 1 && goalUsable(M.targetGoal, false)) {
                goal = M.targetGoal;
                goalIsBeach = false;
            } else {
                Pos eg = exploreNearOil(c, nav, sc, cur->pos, ship->p, M.recentBeaches, M.exploreSalt);
                if (eg.valid() && goalUsable(eg, false)) {
                    M.targetGoal = eg;
                    M.goalIsBeach = false;
                    M.targetFrame = c.frame;
                    M.targetStuck = 0;
                    goal = eg;
                    goalIsBeach = false;
                } else {
                    rememberRecent(M.recentOils, M.recentOilIdx, cur->pos);
                    M.targetOil = {-1, -1};
                    M.targetGoal = {-1, -1};
                    M.goalIsBeach = false;
                    M.targetStuck = 0;
                    M.targetExplore = 0;
                    ++M.exploreSalt;
                    cur = nullptr;
                }
            }
        }
    }

    if (!cur && !oils.empty()) {
        Pos bestGoal{-1, -1};
        Pos bestOil{-1, -1};
        bool bestBeach = false;
        long long bestScore = LLONG_MAX;
        int tried = 0;
        for (const auto& o : oils) {
            if (++tried > 10) break;
            if (isRecent(M.recentOils, o.pos, 4)) continue;
            Pos beach{-1, -1};
            int bs = INT_MAX;
            if (o.foot.valid() && nav.traversable(o.foot, Move::Foot, false))
                bs = findBeach(c, nav, o.foot, ship->p, sc, beach, M.recentBeaches, M.exploreSalt);
            if (beach.valid() && bs < INT_MAX && goalUsable(beach, true)) {
                long long score = bs;
                if (score < bestScore) {
                    bestScore = score;
                    bestGoal = beach;
                    bestOil = o.pos;
                    bestBeach = true;
                }
                continue;
            }
            Pos eg = exploreNearOil(c, nav, sc, o.pos, ship->p, M.recentBeaches, M.exploreSalt + tried);
            if (eg.valid() && goalUsable(eg, false)) {
                int rc = nav.route(ship->p, eg, Move::Amphibious);
                long long score = 16000LL + std::max(0, rc) * 2LL +
                                  cheb(eg, o.pos) * 5LL;
                if (score < bestScore) {
                    bestScore = score;
                    bestGoal = eg;
                    bestOil = o.pos;
                    bestBeach = false;
                }
            }
        }
        if (bestGoal.valid()) {
            M.targetOil = bestOil;
            M.targetGoal = bestGoal;
            M.goalIsBeach = bestBeach;
            M.targetFrame = c.frame;
            M.targetStuck = 0;
            M.targetExplore = 0;
            goal = bestGoal;
            goalIsBeach = bestBeach;
        }
    }

    if (!goal.valid()) {
        if (M.targetGoal.valid() && !M.goalIsBeach && cheb(ship->p, M.targetGoal) <= 1) {
            rememberRecent(M.recentBeaches, M.recentBeachIdx, M.targetGoal);
            M.targetGoal = {-1, -1};
            M.goalIsBeach = false;
            ++M.exploreSalt;
        }
        if (M.targetGoal.valid() && goalUsable(M.targetGoal, M.goalIsBeach) &&
            (M.goalIsBeach || cheb(ship->p, M.targetGoal) > 1)) {
            goal = M.targetGoal;
            goalIsBeach = M.goalIsBeach;
        } else {
            Pos center = nav.center();
            Pos beach{-1, -1};
            if (center.valid() && findBeachAny(c, nav, ship->p, home, center, beach,
                                               M.recentBeaches, M.exploreSalt) < INT_MAX &&
                goalUsable(beach, true)) {
                M.targetOil = {-1, -1};
                M.targetGoal = beach;
                M.goalIsBeach = true;
                M.targetFrame = c.frame;
                M.targetStuck = 0;
                goal = beach;
                goalIsBeach = true;
            }
        }
    }
    if (!goal.valid()) {
        Pos bias = nav.center();
        Pos found{-1, -1};
        if (bias.valid() && c.frame <= 5300 && c.count("CAOILD") == 0 && cheb(ship->p, bias) >= 13) {
            const Pos head = nav.snap(blend(ship->p, bias, 72), ship->p, Move::Amphibious, 6, true);
            if (head.valid() && !isRecent(M.recentBeaches, head, 4) && goalUsable(head, false)) found = head;
        }
        for (int k = 0; k < 5 && !found.valid(); ++k) {
            Pos s = nav.scout(ship->p, Move::Amphibious, bias, M.exploreSalt + k * 3);
            if (!s.valid() || !nav.goal_ok(s) || cheb(s, ship->p) < 2) continue;
            if (nav.route(ship->p, s, Move::Amphibious) < 0) continue;
            if (unsafePoint(c, s, true) || !pathSafe(c, ship->p, s)) continue;
            if (isRecent(M.recentBeaches, s, 4)) continue;
            found = s;
        }
        if (!found.valid()) {
            for (int k = 0; k < 3 && !found.valid(); ++k) {
                Pos s = nav.water_sidestep(ship->p, nav.center(), M.exploreSalt + k * 5);
                if (!s.valid() || !nav.goal_ok(s) || cheb(s, ship->p) < 2) continue;
                if (!nav.traversable(s, Move::Water, false)) continue;
                if (nav.route(ship->p, s, Move::Amphibious) < 0) continue;
                if (unsafePoint(c, s, true) || !pathSafe(c, ship->p, s)) continue;
                found = s;
            }
        }
        if (found.valid()) {
            M.targetGoal = found;
            M.goalIsBeach = false;
            M.targetFrame = c.frame;
            M.exploreSalt += 4;
            goal = found;
            goalIsBeach = false;
        }
    }
    if (!goal.valid()) return;

    if (goalIsBeach) {
        if (cheb(ship->p, goal) <= 2) {
            if (ship->mission == "Unload") return;
            for (const auto& a : c.v["actions"].array()) {
                if (a["kind"].string() == "unload" && a["unit"].string() == ship->id) {
                    book.add(a, 940);
                    return;
                }
            }
            if (ship->p != goal && issueMove(c, nav, book, *ship, goal, 750))
                M.lastMoveFrame = c.frame;
            return;
        }
        if (!issueMove(c, nav, book, *ship, goal, 750)) {
            rememberRecent(M.recentBeaches, M.recentBeachIdx, goal);
            M.targetGoal = {-1, -1};
            M.goalIsBeach = false;
            M.targetFrame = c.frame;
            return;
        }
        M.lastMoveFrame = c.frame;
        return;
    }

    if (cheb(ship->p, goal) <= 1) {
        rememberRecent(M.recentBeaches, M.recentBeachIdx, goal);
        M.targetGoal = {-1, -1};
        M.goalIsBeach = false;
        M.targetFrame = c.frame;
        ++M.targetExplore;
        ++M.exploreSalt;
        return;
    }
    if (!issueMove(c, nav, book, *ship, goal, 630)) {
        M.targetGoal = {-1, -1};
        M.goalIsBeach = false;
        M.targetFrame = c.frame;
        ++M.targetExplore;
        ++M.exploreSalt;
        return;
    }
    M.lastMoveFrame = c.frame;
}

} // namespace bot
