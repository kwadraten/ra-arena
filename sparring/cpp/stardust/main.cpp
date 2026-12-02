#include "ra_cleanup.hpp"
#include "ra_doctrine.hpp"
#include "ra_opening.hpp"
#include "ra_field.hpp"
#include "ra_knowledge.hpp"
#include "ra_deployment.hpp"
#include "ground.hpp"

#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>
#include <functional>
#include <limits>
#include <optional>
#include <queue>
#include <string>
#include <string_view>
#include <unordered_map>
#include <unordered_set>
#include <vector>

namespace stardust {
using namespace ra_sparring;

constexpr int side = 512;
constexpr int area = side * side;
constexpr std::array<Point, 4> steps{{{0, -1}, {-1, 0}, {1, 0}, {0, 1}}};

bool inside(Point p) { return p.x >= 0 && p.y >= 0 && p.x < side && p.y < side; }
int cell(Point p) { return p.y * side + p.x; }
Point add(Point p, Point q) { return {p.x + q.x, p.y + q.y}; }
double distance(Point p, Point q) { return std::sqrt(static_cast<double>(dist2(p, q))); }
Point toward(Point from, Point to, double cells) {
    const double length = distance(from, to);
    if (length <= cells) return to;
    return {from.x + static_cast<int>(std::round((to.x - from.x) * cells / length)),
            from.y + static_cast<int>(std::round((to.y - from.y) * cells / length))};
}

enum Domain { Ground, Air, Water, Static };
enum Intent { Advance, Rally, Retreat, Screen, Line, Scout };

struct Fighter {
    const Value* row;
    Point p;
    Domain domain;
    int cls;
    double health;
    double capacity;
    double value;
    double range;
    double stride;
    double volley;
    std::array<int, 4> vs;
    SV role;
    SV type;
    bool pad = false;
    bool torpedoOnly = false;
    bool amphibious = false;
    int waterPart = -1;
    int padIdx = -1;
    int rawHp = 300;
    int cost = 700;
    Armor armor = Armor::Light;
    const GroundRules* weapon = nullptr;

    bool armed() const { return range > 0 && *std::max_element(vs.begin(), vs.end()) > 0; }
    SV id() const { return text(*row, "id"); }
};

struct Board {
    std::vector<std::uint8_t> ground = std::vector<std::uint8_t>(area);
    std::vector<std::uint8_t> traffic = std::vector<std::uint8_t>(area);
    std::vector<int> visited = std::vector<int>(area, -1);
    std::unordered_set<int> ownWalls;
    std::optional<Waterways> waterways;
    std::vector<Point> shoreline;
    std::vector<Point> oreCells;
    mutable std::vector<int> bfsSeen = std::vector<int>(area, 0);
    mutable std::vector<int> bfsParent = std::vector<int>(area, -1);
    mutable int bfsGen = 0;
    int tick = 0;
    int frame = 0;
    int lastOreTick = -1000;

    void observe(const Value& view) {
        std::fill(ground.begin(), ground.end(), std::uint8_t{0});
        std::fill(traffic.begin(), traffic.end(), std::uint8_t{0});
        ownWalls.clear();
        shoreline.clear();
        oreCells.clear();
        tick = num(view, "tick");
        frame = num(view, "frame", tick * 16);
        for (const auto& t : view["terrain"].array()) {
            const Point p = point(t);
            if (!inside(p)) continue;
            const int kind = num(t, "kind", -1), at = cell(p);
            const auto overlay = text(t, "overlay");
            const bool bridge = overlay.starts_with("BRIDGE") || overlay.starts_with("BRIDG");
            ground[at] = bridge ? 1 : kind == 2 ? 2 : kind == 4 ? 5 :
                kind == 3 || kind == 8 || !text(t, "object").empty() ? 3 :
                kind == 5 || kind == 7 ? 4 : 1;
            if (kind == 5) oreCells.push_back(p);
            if (kind == 6 || (kind == 2 && !bridge)) shoreline.push_back(p);
            visited[at] = tick;
        }
        if (!oreCells.empty()) lastOreTick = tick;
        waterways.emplace(view["terrain"]);
        for (const auto& action : view["actions"].array())
            if (text(action, "kind") == "sell_wall" && inside(point(action))) ownWalls.insert(cell(point(action)));
        for (auto lane : {"buildings", "neutralBuildings", "enemies", "units"}) {
            for (const auto& row : view[lane].array()) {
                const Point p = point(row);
                if (!inside(p)) continue;
                auto& occ = traffic[cell(p)];
                if (text(row, "category") == "building" || SV(lane) == "buildings" || SV(lane) == "neutralBuildings") occ = 255;
                else if (occ < 12) ++occ;
            }
        }
    }

    bool is_water(Point p) const {
        return inside(p) && ground[cell(p)] == 2;
    }

    int water_region_near(Point p) const {
        if (!waterways || !inside(p)) return -1;
        if (const int r = waterways->region(p); r >= 0) return r;
        for (auto [dx, dy] : steps) {
            const Point q = add(p, {dx, dy});
            if (const int r = waterways->region(q); r >= 0) return r;
        }
        return -1;
    }

    bool pass(Point p, Domain d, int waterPart = -1, bool amphibious = false) const {
        if (!inside(p)) return false;
        const auto kind = ground[cell(p)];
        if (d == Air) return kind != 0;
        if (!kind || traffic[cell(p)] == 255) return false;
        if (amphibious) return kind == 1 || kind == 2 || kind == 4;
        if (d == Water) {
            if (kind != 2) return false;
            if (waterPart >= 0 && waterways) {
                const int r = waterways->region(p);
                return r < 0 || r == waterPart;
            }
            return true;
        }
        return kind == 1 || kind == 4;
    }

    // This is a movement penalty, not an assumption that shells are blocked by cliffs.
    double separation(Point a, Point b, Domain d, int waterPart = -1, bool amphibious = false) const {
        if (d == Air || d == Static) return 0.;
        const int dx = b.x - a.x, dy = b.y - a.y;
        const int count = std::max(std::abs(dx), std::abs(dy));
        for (int i = 1; i < count; ++i) {
            const Point p{a.x + dx * i / count, a.y + dy * i / count};
            if (!pass(p, d, waterPart, amphibious) && ground[cell(p)] != 0) return 4.;
        }
        return 0.;
    }

    // Exact cell-level BFS on observed water in `waterPart` (<=4096 cells) so ships
    // navigate cleanly around peninsulas and islands without full-map A*.
    Point water_waypoint(Point from, Point goal, int waterPart) const {
        if (waterPart < 0 || !waterways || dist2(from, goal) <= 81) return goal;
        Point goalWater = goal;
        int bestGoalD2 = std::numeric_limits<int>::max();
        for (Point p : shoreline) {
            if (!is_water(p) || waterways->region(p) != waterPart) continue;
            const int d = dist2(p, goal);
            if (d < bestGoalD2) { bestGoalD2 = d; goalWater = p; }
        }
        if (bestGoalD2 == std::numeric_limits<int>::max() || dist2(from, goalWater) <= 64) return goalWater;

        const int startCell = cell(from);
        const int goalCell = cell(goalWater);
        if (++bfsGen == std::numeric_limits<int>::max()) {
            std::fill(bfsSeen.begin(), bfsSeen.end(), 0);
            bfsGen = 1;
        }
        std::queue<int> q;
        q.push(goalCell);
        bfsSeen[goalCell] = bfsGen;
        bfsParent[goalCell] = goalCell;
        bool found = false;
        while (!q.empty()) {
            const int cur = q.front();
            q.pop();
            if (cur == startCell) { found = true; break; }
            const Point cp{cur % side, cur / side};
            for (auto [dx, dy] : steps) {
                const Point np = add(cp, {dx, dy});
                if (!inside(np)) continue;
                const int nc = cell(np);
                if (bfsSeen[nc] == bfsGen) continue;
                if (nc != startCell && (!is_water(np) || waterways->region(np) != waterPart)) continue;
                bfsSeen[nc] = bfsGen;
                bfsParent[nc] = cur;
                q.push(nc);
            }
        }
        if (!found) return goalWater;
        int step = startCell;
        for (int i = 0; i < 7 && bfsParent[step] != step; ++i) {
            step = bfsParent[step];
        }
        return {step % side, step / side};
    }

    double prospect(Point p) const {
        double out = 0.;
        for (auto [dx, dy] : steps) {
            const Point q = add(p, {dx * 4, dy * 4});
            if (!inside(q)) continue;
            const int age = visited[cell(q)];
            out += age < 0 ? 1. : tick - age > 26 ? .35 : 0.;
        }
        return out;
    }
};

Fighter read_fighter(const Value& row, const Board& board, bool deployed = false) {
    const auto type = text(row, "type"), cat = text(row, "category");
    const bool isBldg = (cat == "building");
    const auto& f = isBldg ? building_facts(type) : facts(type);
    const int cls = static_cast<int>(target_class(type, cat));
    const Domain domain = isBldg ? Static : cls == 3 ? Air : cat == "naval" ? Water : Ground;
    const auto* rules = ground_rules(type, deployed);
    const int rawHp = rules ? rules->strength : f.maxHp > 0 ? f.maxHp : domain == Static ? 600 : cls == 0 ? 125 : 300;
    const double capacity = rawHp / 300.0;
    const double value = f.cost > 0 ? std::clamp(f.cost / 700.0, .22, 2.8) : .65;
    const double stride = domain == Static || deployed ? 0. : rules ? rules->speed * .225 :
        f.speed == "fast" ? 1.9 : f.speed == "slow" ? .9 : 1.35;
    const bool repairing = text(row, "mode") == "repair";
    const auto p = point(row);
    auto vs = (isBldg && !f.isBuilding) ? std::array<int, 4>{} : f.vs;
    if (type == "GGI" && !deployed) vs = {1, 0, 1, 0};
    if (one_of(type, {"E1", "E2", "INIT"})) vs[1] = 1;
    double range = rules ? rules->range : f.range;
    const Armor armor = rules ? rules->armor : isBldg ? Armor::Building :
        cls == 0 ? Armor::None : f.armorClass == "heavy" ? Armor::Heavy :
        f.armorClass == "medium" ? Armor::Medium : Armor::Light;
    if (isBldg && range <= 0. && *std::max_element(vs.begin(), vs.end()) > 0) range = 5.0; // GAPILL in ra_knowledge.hpp omits range
    const bool torpedoOnly = (type == "SUB") ||
        (domain == Water && f.vs[0] == 0 && f.vs[2] == 0 && f.vs[3] == 0 && f.vs[1] > 0);
    const bool amphibious = domain != Air && domain != Static && one_of(type, {"LCRF", "SAPC", "YHVR"});
    const int waterPart = (domain == Water || amphibious) ? board.water_region_near(p) : -1;
    return {&row, p, domain, cls, std::clamp(num(row, "health", 100), 5, 100) / 100.0,
        capacity, value, repairing ? 0. : std::clamp(range, 0., 26.), stride,
        .18 + .10 * std::sqrt(value), vs,
        f.role, type, f.pad, torpedoOnly, amphibious, waterPart, -1, rawHp, f.cost > 0 ? f.cost : 600, armor, rules};
}

double fire(const Fighter& a, int cls) {
    const int tier = a.vs[cls];
    return a.range <= 0 || tier <= 0 ? 0. : a.volley * (tier == 1 ? .86 : 1.28);
}

// Enforce domain-accurate weapon rules: torpedoes never strike shore/land, and naval hulls
// only engage within connected water reach.
double fire_at(const Board& board, const Fighter& a, const Fighter& b, bool requireReachable = true) {
    const double base = fire(a, b.cls);
    if (base <= 0.) return 0.;
    if (a.torpedoOnly && b.domain != Water && !(b.amphibious && board.is_water(b.p))) return 0.;
    if (a.domain == Water && b.domain != Air) {
        if (b.domain == Water) {
            if (a.waterPart >= 0 && b.waterPart >= 0 && a.waterPart != b.waterPart) return 0.;
        } else if (requireReachable && a.waterPart >= 0 && board.waterways) {
            const double d = distance(a.p, b.p);
            if (d > a.range + 0.5 && !board.waterways->reaches(a.waterPart, b.p, static_cast<int>(std::ceil(a.range))))
                return 0.;
        }
    }
    if (a.weapon && a.weapon->damage > 0 && a.weapon->warhead != Warhead::Approximate) {
        return a.weapon->damage * 40.0 / (a.weapon->reload * 300.0) *
            armor_multiplier(a.weapon->warhead, b.armor);
    }
    return base;
}

struct Group {
    Point anchor;
    Point center;
    Domain domain;
    int waterPart = -1;
    bool padWing = false;
    std::vector<int> members;
};

std::vector<Group> squad(const std::vector<Fighter>& own) {
    std::vector<Group> groups;
    for (int i = 0; i < static_cast<int>(own.size()); ++i) {
        const auto& a = own[i];
        if (a.domain == Static || !a.armed() || one_of(a.role, {"mcv", "miner", "economy", "transport"}) ||
            (a.domain == Ground && (line_infantry(a.type) || one_of(a.type, {"DOG", "ADOG", "BRUTE", "DRON"})))) continue;
        Group* best = nullptr;
        int limit = a.pad ? 256 : a.domain == Water ? 196 : a.domain == Air ? 144 : 82;
        for (auto& g : groups) {
            if (g.domain != a.domain || g.padWing != a.pad) continue;
            if (a.domain == Water && g.waterPart >= 0 && a.waterPart >= 0 && g.waterPart != a.waterPart) continue;
            const int d = dist2(g.anchor, a.p);
            if (a.domain == Ground || d < limit) { limit = d; best = &g; }
        }
        if (!best) groups.push_back({a.p, a.p, a.domain, a.waterPart, a.pad, {i}});
        else {
            if (best->waterPart < 0) best->waterPart = a.waterPart;
            best->members.push_back(i);
        }
    }
    for (auto& g : groups) {
        Point sum{};
        for (int i : g.members) sum = add(sum, own[i].p);
        const int n = static_cast<int>(g.members.size());
        g.center = {sum.x / n, sum.y / n};
    }
    return groups;
}

using Roster = std::vector<const Fighter*>;

Roster nearby(const std::vector<Fighter>& input, Point around, int radius, bool armedOnly,
              std::optional<Domain> ownDomain = std::nullopt, int waterPart = -1) {
    Roster result;
    for (const auto& f : input) {
        if (armedOnly && !f.armed()) continue;
        if (dist2(around, f.p) > radius * radius) continue;
        if (ownDomain) {
            if (*ownDomain == Water && f.domain != Water && f.domain != Static && f.domain != Air) continue;
            if (*ownDomain == Water && f.domain == Water && waterPart >= 0 && f.waterPart >= 0 && f.waterPart != waterPart) continue;
            if (*ownDomain == Air && f.domain != Air && !(f.domain == Static && f.vs[3] > 0)) continue;
        }
        result.push_back(&f);
    }
    const auto nearer = [=](const Fighter* a, const Fighter* b) { return dist2(around, a->p) < dist2(around, b->p); };
    std::stable_sort(result.begin(), result.end(), nearer);
    // Keep the simulation budget fixed even with huge contact lists.
    if (result.size() > 28) result.resize(28);
    return result;
}

struct Outcome { double friendlyLoss{}, enemyLoss{}, balance{}; };

// Simultaneous pulses: choose by ETA, effective volley and remaining enemy HP;
// committed damage makes focus cheap without assigning the entire squad to an overkill.
Outcome exchange(const Board& board, const Roster& own, const Roster& foe, bool advance, int firingLanes = 28) {
    constexpr int limit = 56;
    std::array<const Fighter*, limit> actors{};
    std::array<double, limit> hp{}, initial{}, x{}, y{};
    std::array<bool, limit> struck{};
    std::array<std::array<double, limit>, limit> detour{};
    int n = 0;
    for (const auto* a : own) if (n < limit) actors[n++] = a;
    const int split = n;
    for (const auto* a : foe) if (n < limit) actors[n++] = a;
    for (int i = 0; i < n; ++i) {
        const auto& a = *actors[i];
        hp[i] = initial[i] = a.capacity * a.health;
        x[i] = a.p.x; y[i] = a.p.y;
        for (int j = i < split ? split : 0; j < (i < split ? n : split); ++j) {
            if (a.domain == Water && actors[j]->domain != Water) detour[i][j] = 0.;
            else detour[i][j] = board.separation(a.p, actors[j]->p, a.domain, a.waterPart, a.amphibious);
        }
    }
    for (int pulse = 0; pulse < 7; ++pulse) {
        std::array<double, limit> hit{}, dx{}, dy{};
        int front = 0;
        for (int i = 0; i < n; ++i) {
            const auto& a = *actors[i];
            if (hp[i] <= 0. || !a.armed()) continue;
            if (a.pad && struck[i]) continue; // Pad aircraft deliver one payload per sortie.
            int target = -1;
            double high = -1e9, gap = 0., damage = 0.;
            for (int j = i < split ? split : 0; j < (i < split ? n : split); ++j) {
                if (hp[j] <= 0.) continue;
                const auto& b = *actors[j];
                double power = fire_at(board, a, b, true);
                if (power <= 0.) continue;
                if (a.pad) power *= 1.8;
                const double xx = x[j] - x[i], yy = y[j] - y[i];
                const double d = std::sqrt(xx * xx + yy * yy);
                const double reach = a.range + .35;
                if (d > reach && a.stride == 0.) continue;
                const double delay = std::max(0., d - reach + (d > reach ? detour[i][j] : 0.));
                const double score = 3.6 * power - .45 * delay + .38 * (1. - hp[j] / b.capacity)
                    + (b.armed() ? .25 : 0.) - (hit[j] >= hp[j] ? 2. : 0.);
                if (score > high) { high = score; target = j; gap = d; damage = power; }
            }
            if (target < 0) continue;
            if (gap <= a.range + .35 || a.pad) {
                // The roster starts nearest the encounter. Rear tanks still
                // advance in the simulation while the front ranks fire.
                if (i < split && a.domain == Ground && a.range < 8. && ++front > firingLanes) continue;
                hit[target] += damage;
                if (a.pad) struck[i] = true;
            } else if ((advance || i >= split) && a.stride > 0.) {
                const double speed = a.stride / (1. + .24 * detour[i][target]);
                const double step = std::min(speed, gap - a.range);
                dx[i] = step * (x[target] - x[i]) / gap;
                dy[i] = step * (y[target] - y[i]) / gap;
            }
        }
        for (int i = 0; i < n; ++i) {
            hp[i] = std::max(0., hp[i] - hit[i]);
            x[i] += dx[i]; y[i] += dy[i];
        }
    }
    Outcome out;
    for (int i = 0; i < n; ++i) {
        const auto& f = *actors[i];
        const auto lost = f.value * (initial[i] - hp[i]) / f.capacity;
        if (i < split) out.friendlyLoss += lost;
        else out.enemyLoss += lost;
        if (f.armed()) out.balance += (i < split ? 1. : -1.) * f.value * hp[i] / f.capacity;
    }
    return out;
}

struct MemoryMark { Point p; Domain domain; int until; };

struct RememberedAA {
    Point p;
    double range;
    double power;
    int seenTick;
};

struct SiteIntel {
    enum Owner { Neutral, Own, Enemy };
    Point p;
    std::string type;
    Owner owner = Neutral;
    int seenTick = 0;
    int cooldownUntil = -1000;
};

struct EnemyBuildingIntel {
    Point p;
    std::string type;
    int seenTick = 0;
    int killVal = 10;
};

struct PadState {
    std::string type;
    Point p;
    int lastStrikeTick = -1000;
    int lastStrikeFrame = -10000;
    int cooldownFrames = 150;
    int cooldownTicks = 10;
    bool seen = false;
};

struct InflightStrike {
    Point p;
    double dmg = 0.;
    int untilFrame = 0;
    int untilTick = 0;
};

struct LiftMission {
    Point target{};
    int activeUntilTick = -1000;
    int boardedUntilTick = -1000;
    bool loaded = false;
};

struct SquadContext {
    int enemyArmor = 0;
    int enemyInfantry = 0;
    int enemyAir = 0;
    int enemyAA = 0;
    int enemyShips = 0;
    int enemyPowerPlants = 0;
    int enemyPoweredDefs = 0;
    int ownGround = 0;
    int ownAA = 0;
    int ownAir = 0;
    int ownPadAir = 0;
    int ownJumpjets = 0;
    int ownShips = 0;
    int ownFerry = 0;
    int ownEngineers = 0;
    int ownedOils = 0;
    int safeLocalOils = 0;
    int safeRemoteOils = 0;
    int shoreDist = 0;
    bool oilOnly = false;
    bool islandSite = false;
    bool invasion = false;
    bool korea = false;
    bool france = false;
    int airLosses = 0;
    int airKills = 0;
    int garrisonSlots = 0;
    Point line{};
    Point frontAxis{};
    std::vector<Point> safeOils;
    std::vector<Point> deployedDesos;
};

struct Tactics {
    struct CommandMemory {
        TargetLock target;
        int sent = -100;
        int stalled = 0;
        Point last{};
        Point goal{};
        Point failed{-1, -1};
        int retry = -100;
        bool moving = false;
        Intent intent = Advance;
        std::optional<Point> post;
        Point postLine{};
    };
    Board board;
    Field field;
    std::unordered_map<std::string, CommandMemory> commands;
    std::vector<MemoryMark> withdrawals;
    std::unordered_map<int, RememberedAA> rememberedAA;
    std::unordered_map<int, SiteIntel> sites;
    std::unordered_map<int, EnemyBuildingIntel> enemyBuildings;
    std::vector<PadState> padStates;
    std::vector<InflightStrike> inflight;
    LiftMission lift;
    SquadContext ctx;
    int lastTick = -1;
    int lastFrame = -1;
    int prevPadCount = 0;
    struct Entry { Point target; int deadline; };
    std::unordered_map<std::string, Entry> entries;
    std::unordered_map<int, int> blockedPosts;
    Point staging{};
    Point stagingHome{};
    bool hasStaging = false;
    bool usedYard = false;
    std::optional<Point> pushGoal;
    int regroupUntil = 0;
    int clearGoalSince = -1;
    Point airSyncTarget{};
    int airSyncUntilFrame = -1000;

    double danger(Point p, const Fighter& a, const Roster& foes) const {
        double total = 0.;
        for (const auto* e : foes) {
            const double power = fire(*e, a.cls);
            if (power <= 0. || dist2(p, e->p) > 484) continue;
            const double margin = e->range + (e->domain == Static ? 1. : 2.5) - distance(p, e->p);
            if (margin > 0.) total += power * (std::min(margin, 5.) + .5) * std::sqrt(e->health);
        }
        if (a.domain == Air) {
            for (const auto& [k, aa] : rememberedAA) {
                (void)k;
                if (dist2(p, aa.p) > 484) continue;
                bool visibleNow = false;
                for (const auto* e : foes) if (cell(e->p) == cell(aa.p)) { visibleNow = true; break; }
                if (visibleNow) continue;
                const double margin = aa.range + 1.5 - distance(p, aa.p);
                if (margin > 0.) total += aa.power * (std::min(margin, 5.) + .5);
            }
        }
        return total;
    }

    double air_corridor_wear(Point from, Point to, const Roster& foes) const {
        const double dx = static_cast<double>(to.x - from.x);
        const double dy = static_cast<double>(to.y - from.y);
        const double len2 = std::max(1.0, dx * dx + dy * dy);
        double wear = 0.;
        auto addBubble = [&](Point p, double range, double power, bool mobile, double health) {
            const double t = std::clamp(((p.x - from.x) * dx + (p.y - from.y) * dy) / len2, 0., 1.);
            const double cx = from.x + t * dx, cy = from.y + t * dy;
            const double d2Route = (p.x - cx) * (p.x - cx) + (p.y - cy) * (p.y - cy);
            const double d2Target = dist2(p, to);
            const double rRoute = range + 1.5;
            const double rTarget = range + (mobile ? 4.0 : 2.0);
            if (d2Route <= rRoute * rRoute || (mobile && d2Target <= rTarget * rTarget)) {
                wear += power * (mobile ? 90.0 : 190.0) * std::sqrt(health);
            }
        };
        for (const auto* e : foes) {
            const double pwr = fire(*e, 3);
            if (pwr <= 0.) continue;
            addBubble(e->p, e->range, pwr, e->domain != Static, e->health);
        }
        for (const auto& [k, aa] : rememberedAA) {
            (void)k;
            bool visibleNow = false;
            for (const auto* e : foes) if (cell(e->p) == cell(aa.p)) { visibleNow = true; break; }
            if (!visibleNow) addBubble(aa.p, aa.range, aa.power, false, 1.0);
        }
        return wear;
    }

    bool segment_exposed(Point from, Point to, int targetCls, const Roster& foes) const {
        const double dx = static_cast<double>(to.x - from.x);
        const double dy = static_cast<double>(to.y - from.y);
        const double len2 = std::max(1.0, dx * dx + dy * dy);
        for (const auto* e : foes) {
            const double power = fire(*e, targetCls);
            const bool crusher = (targetCls == 0 && e->domain == Ground && e->cls == 1 && e->role != "miner");
            if (power <= 0. && !crusher) continue;
            const double r = (power > 0. ? std::max(2.0, e->range) : 1.5) + 1.2;
            const double t = std::clamp(((e->p.x - from.x) * dx + (e->p.y - from.y) * dy) / len2, 0., 1.);
            const double cx = from.x + t * dx, cy = from.y + t * dy;
            if ((e->p.x - cx) * (e->p.x - cx) + (e->p.y - cy) * (e->p.y - cy) <= r * r) return true;
        }
        return false;
    }

    // Bounded costed flood on witnessed cells; intentionally never issue an unseen destination.
    Point route(const Fighter& a, Point goal, Intent style, const Roster& foes, const std::vector<Point>& committed) const {
        constexpr int radius = 9, width = 2 * radius + 1, count = width * width;
        constexpr int root = radius * width + radius;
        std::array<double, count> cost, threats;
        cost.fill(std::numeric_limits<double>::infinity());
        threats.fill(-1.);
        auto decode = [&](int pos) { return add(a.p, {pos % width - radius, pos / width - radius}); };
        auto exposure = [&](int pos) {
            if (threats[pos] < 0.) threats[pos] = danger(decode(pos), a, foes);
            return threats[pos];
        };
        using Entry = std::pair<double, int>;
        std::priority_queue<Entry, std::vector<Entry>, std::greater<>> queue;
        cost[root] = 0.; queue.emplace(0., root);
        Point best = a.p;
        double bestScore = -std::numeric_limits<double>::infinity();
        const bool holdStandoff = (style == Line) || (a.domain == Water && !board.is_water(goal));
        const double wanted = holdStandoff ? std::max(a.domain == Water ? 2. : 3., a.range - .45) : 0.;
        const double original = std::abs(distance(a.p, goal) - wanted);
        double avoid = style == Retreat ? 2.9 : style == Scout ? 1.7 : style == Advance ? .40 : 1.2;
        if (a.domain == Air) {
            avoid = style == Retreat ? 4.2 : style == Scout ? 2.8 : (a.type == "ZEP" ? 1.3 : 2.3);
        }
        while (!queue.empty()) {
            const auto [spent, pos] = queue.top(); queue.pop();
            if (spent != cost[pos]) continue;
            const Point p = decode(pos);
            const double gap = std::abs(distance(p, goal) - wanted);
            if (pos == root || spent <= 18.) {
                double score = (original - gap) * (style == Retreat ? .52 : style == Scout ? .25 : 1.15)
                    - avoid * exposure(pos) - spent * .19;
                if (style == Scout) {
                    score += 2.35 * board.prospect(p);
                }
                if (a.domain != Air) {
                    score -= .40 * board.traffic[cell(p)];
                    for (Point q : committed) if (dist2(p, q) <= 2) score -= 1.2;
                }
                if (pos != root) score -= .45;
                if (score > bestScore) { bestScore = score; best = p; }
            }
            if (spent > 17.) continue;
            for (auto [dx, dy] : steps) {
                const int nx = pos % width + dx, ny = pos / width + dy;
                if (nx < 0 || nx >= width || ny < 0 || ny >= width) continue;
                const int next = ny * width + nx;
                const Point q = decode(next);
                if (!board.pass(q, a.domain, a.waterPart, a.amphibious)) continue;
                const double rough = a.domain == Air ? 0. : .16 * board.traffic[cell(q)] + (board.ground[cell(q)] == 4 ? .38 : 0.);
                const double total = spent + 1. + rough + .26 * avoid * exposure(next);
                if (total < cost[next]) { cost[next] = total; queue.emplace(total, next); }
            }
        }
        return best;
    }

    const Fighter* target(const Fighter& a, const Roster& enemies, const std::vector<Fighter>& foe,
                          const std::vector<double>& allocated, Point strategic, double leash,
                          const CommandMemory& memory) const {
        const Fighter* result = nullptr;
        double high = -1.e9;
        for (const auto* b : enemies) {
            const double power = fire_at(board, a, *b, true);
            if (power <= 0.) continue;
            const double gap = distance(a.p, b->p);
            if (gap > leash + (memory.target.matches(*b->row) ? 1.5 : 0.) ||
                (board.tick < memory.retry && dist2(memory.failed, b->p) <= 4 && gap > a.range + 1.)) continue;
            const auto used = allocated[static_cast<std::size_t>(b - foe.data())];
            const double hp = b->capacity * b->health;
            const double travel = std::max(0., gap - a.range);
            const double defend = fire_at(board, *b, a, false) > 0. ? 1.15 : b->armed() ? .55 : 0.;
            const double focus = used >= hp ? -1.25 : used > 0. ? .85 : 0.;
            double airPenalty = 0.;
            if (a.domain == Air && travel > 0.5) {
                const double wear = air_corridor_wear(a.p, b->p, enemies);
                if (wear >= a.rawHp * a.health * 0.90) continue;
                airPenalty = 0.015 * wear;
            }
            const double shoreBonus = (a.domain == Water && b->domain == Water) ? 0.45 : 0.;
            const double score = (memory.target.matches(*b->row) ? 3.8 : 0.) + 4.1 * power + 1.7 * (1. - b->health) + defend + focus + shoreBonus - .49 * travel
                - .045 * distance(b->p, strategic) - airPenalty
                - (travel > 1. && a.domain != Water ? .26 * board.separation(a.p, b->p, a.domain, a.waterPart, a.amphibious) : 0.);
            if (score > high) { high = score; result = b; }
        }
        return result;
    }

    bool navigate(const Value& view, Orders& orders, const Fighter& a, Point aim, Intent mode,
                  const Roster& threats, std::vector<Point>& claimed, bool detour = false) const {
        Point waypoint = aim;
        if (a.domain == Water && a.waterPart >= 0 && !a.amphibious) {
            waypoint = board.water_waypoint(a.p, aim, a.waterPart);
        }
        const bool quiet = mode == Retreat || mode == Scout || !a.armed();
        const auto domain = a.domain == Air ? Travel::Air : a.amphibious ? Travel::Amphibious :
            a.domain == Water ? Travel::Water : Travel::Land;
        if (!detour && (mode == Scout || (mode == Advance && danger(a.p, a, threats) < .2)) &&
            (has_cap(*a.row, "march") || has_cap(*a.row, "attack_march"))) {
            const Point end = field.destination(a.p, aim, domain, a.domain == Water && !board.is_water(aim) ? 3 : 0);
            if (dist2(a.p, end) >= 16 &&
                ((!quiet && orders.march(true, *a.row, end)) || orders.march(false, *a.row, end))) {
                claimed.push_back(end);
                return true;
            }
        }
        auto at = route(a, waypoint, mode, threats, claimed);
        const double objectiveGap = distance(a.p, aim);
        if (mode == Advance && a.domain == Ground && fire(a, 2) > 0. &&
            objectiveGap - distance(at, aim) < 2. && board.separation(a.p, aim, Ground) > 0.) {
            const Value* breach = nullptr;
            double best = 0.;
            for (const auto& action : view["actions"].array()) {
                if (text(action, "kind") != "force_attack" || text(action, "unit") != a.id() ||
                    !text(action, "target").empty()) continue;
                const Point wall = point(action);
                if (!inside(wall) || board.ground[cell(wall)] != 5 || board.ownWalls.contains(cell(wall))) continue;
                const double gap = distance(a.p, wall), beyond = distance(wall, aim);
                if (gap > a.range + .45 || gap + beyond > objectiveGap + 1.5 ||
                    beyond >= objectiveGap || board.separation(a.p, wall, Ground) > 0.) continue;
                const double score = objectiveGap - beyond - .35 * gap;
                if (score > best) { best = score; breach = &action; }
            }
            if (breach && orders.offer(*breach)) return true;
        }
        const bool march = mode == Advance || mode == Scout;
        const bool noFire = std::none_of(threats.begin(), threats.end(), [](const Fighter* e) { return e->armed(); });
        if (march && (detour || (at == a.p && noFire))) {
            const Point around = field.waypoint(a.p, aim, domain);
            if (around != a.p && (detour || danger(around, a, threats) <= danger(a.p, a, threats) + .2)) at = around;
        }
        if (at == a.p) return false;
        if ((!quiet && orders.request("attack_move", *a.row, at)) || orders.request("move", *a.row, at)) {
            claimed.push_back(at);
            return true;
        }
        return false;
    }

    void observe(const Value& view, const ra_arena::TerrainGrid& grid, const Deployment& deployment,
                 std::vector<Fighter>& own, std::vector<Fighter>& foe) {
        const int tick = num(view, "tick");
        const int frame = num(view, "frame", tick * 16);
        if (lastTick >= 0 && tick < lastTick) {
            *this = Tactics{};
        }
        lastTick = tick;
        lastFrame = frame;
        board.observe(view);
        field.observe(view, &grid);
        std::unordered_set<std::string> living;
        for (const auto& row : view["units"].array()) {
            const std::string id(text(row, "id"));
            living.insert(id);
            auto& mem = commands[id];
            mem.stalled = mem.moving && mem.last == point(row) ? mem.stalled + 1 : 0;
            mem.last = point(row);
            if (mem.stalled >= 15) {
                mem.failed = mem.goal;
                mem.retry = tick + 90;
                mem.stalled = 0;
                mem.target = {};
                mem.moving = false;
            }
        }
        std::erase_if(commands, [&](const auto& row) { return !living.contains(row.first); });

        own.clear();
        foe.clear();
        for (const auto& row : view["units"].array()) if (inside(point(row)))
            own.push_back(read_fighter(row, board, deployment.stationed(text(row, "id"))));
        for (const auto& row : view["buildings"].array()) if (inside(point(row))) own.push_back(read_fighter(row, board));
        for (const auto& row : view["enemies"].array()) if (inside(point(row))) foe.push_back(read_fighter(row, board));

        // Update spatial intel (never storing stale entity aliases).
        std::unordered_set<int> visibleSites;
        auto recordSite = [&](const Value& row, SiteIntel::Owner owner) {
            const Point p = point(row);
            const SV t = text(row, "type");
            if (!inside(p) || !one_of(t, {"CAOILD", "CAAIRP"})) return;
            const int k = cell(p);
            visibleSites.insert(k);
            auto it = sites.find(k);
            if (it == sites.end()) sites.emplace(k, SiteIntel{p, std::string(t), owner, tick, -1000});
            else { it->second.owner = owner; it->second.seenTick = tick; it->second.type = std::string(t); }
        };
        for (const auto& row : view["neutralBuildings"].array()) recordSite(row, SiteIntel::Neutral);
        for (const auto& row : view["buildings"].array()) recordSite(row, SiteIntel::Own);
        for (const auto& row : view["enemies"].array()) recordSite(row, SiteIntel::Enemy);
        std::erase_if(sites, [&](const auto& kv) {
            return (board.ground[kv.first] != 0 && !visibleSites.contains(kv.first)) || (tick - kv.second.seenTick > 400);
        });

        for (const auto& e : foe) {
            if (e.domain != Static) continue;
            const int k = cell(e.p);
            const double aaPwr = fire(e, 3);
            if (aaPwr > 0.) rememberedAA[k] = {e.p, e.range, aaPwr, tick};
            enemyBuildings[k] = {e.p, std::string(e.type), tick, std::max(8, kill_value(e.type))};
        }
        std::erase_if(rememberedAA, [&](const auto& kv) {
            if (tick - kv.second.seenTick > 240) return true;
            if (board.ground[kv.first] == 0) return false;
            for (const auto& e : foe) if (cell(e.p) == kv.first) return false;
            return true;
        });
        std::erase_if(enemyBuildings, [&](const auto& kv) {
            for (const auto& e : foe) if (e.domain == Static && cell(e.p) == kv.first) return false;
            if (board.ground[kv.first] != 0) return true;
            for (SV lane : {"buildings", "neutralBuildings"})
                for (const auto& b : view[lane].array()) if (cell(point(b)) == kv.first) return true;
            return false;
        });

        // Match pad aircraft across ticks by type + position, assigning each unit a unique padIdx.
        for (auto& st : padStates) st.seen = false;
        std::vector<PadState> nextPadStates;
        int curPadCount = 0;
        for (auto& a : own) {
            if (!a.pad) continue;
            ++curPadCount;
            int bestIdx = -1;
            int bestD2 = 18 * 18 + 1;
            for (int i = 0; i < static_cast<int>(padStates.size()); ++i) {
                if (padStates[i].seen || padStates[i].type != a.type) continue;
                const int d = dist2(padStates[i].p, a.p);
                if (d < bestD2) { bestD2 = d; bestIdx = i; }
            }
            a.padIdx = static_cast<int>(nextPadStates.size());
            if (bestIdx >= 0) {
                padStates[bestIdx].seen = true;
                padStates[bestIdx].p = a.p;
                nextPadStates.push_back(padStates[bestIdx]);
            } else {
                nextPadStates.push_back({std::string(a.type), a.p, -1000, -10000, 150, 10, true});
            }
        }
        int vanished = 0;
        for (const auto& st : padStates) if (!st.seen) ++vanished;
        if (vanished > 0 && prevPadCount > curPadCount) ctx.airLosses += vanished;
        prevPadCount = curPadCount;
        padStates = std::move(nextPadStates);

        std::erase_if(inflight, [&](const auto& inf) {
            return (frame > inf.untilFrame && tick > inf.untilTick) || (frame == inf.untilFrame && tick > inf.untilTick);
        });
        std::erase_if(withdrawals, [&](const auto& m) { return m.until < tick; });

        // Refresh SquadContext for macro production decisions.
        const auto& family = opening_family(view);
        const Point home = base_position(view, family);
        const int prevKills = ctx.airKills, prevLosses = ctx.airLosses;
        ctx = {};
        ctx.airKills = prevKills;
        ctx.airLosses = prevLosses;
        for (const auto& player : view["players"].array()) {
            if (!player["own"].boolean()) continue;
            const SV country = text(player, "country");
            if (one_of(country, {"Alliance", "Korea", "Korean"})) ctx.korea = true;
            if (one_of(country, {"French", "France"})) ctx.france = true;
        }
        for (const auto& act : view["actions"].array()) {
            if (text(act, "kind") != "produce") continue;
            const SV pt = text(act, "type");
            if (pt == "BEAG") ctx.korea = true;
            else if (pt == "GTGCAN") ctx.france = true;
        }
        for (const auto& e : foe) {
            if (e.domain == Static) {
                const auto& bf = building_facts(e.type);
                if (fire(e, 3) > 0.) ++ctx.enemyAA;
                if (shipyard(e.type)) ++ctx.enemyShips;
                if (bf.kind == "power") ++ctx.enemyPowerPlants;
                if (bf.kind == "defense" && bf.powered) ++ctx.enemyPoweredDefs;
            } else if (e.domain == Air) {
                ++ctx.enemyAir;
            } else if (e.domain == Water) {
                ++ctx.enemyShips;
            } else if (!one_of(e.role, {"miner", "agent", "spy", "mcv"})) {
                if (e.cls == 1) ++ctx.enemyArmor;
                else if (e.cls == 0) ++ctx.enemyInfantry;
                if (fire(e, 3) > 0.) ++ctx.enemyAA;
            }
            if (e.armed() && dist2(e.p, home) <= 18 * 18) ctx.invasion = true;
        }
        // Remembered static AA still counts against air commitment when fogged.
        for (const auto& [k, aa] : rememberedAA) {
            (void)k;
            bool visibleNow = false;
            for (const auto& e : foe) if (e.domain == Static && cell(e.p) == cell(aa.p)) { visibleNow = true; break; }
            if (!visibleNow) ++ctx.enemyAA;
        }
        for (const auto& a : own) {
            if (a.domain == Static) {
                if (a.type == "CAOILD" || a.type == "CAAIRP") ++ctx.ownedOils;
                if (a.type == "GTGCAN") ctx.france = true;
                continue;
            }
            if (a.type == "BEAG") ctx.korea = true;
            if (a.type == "JUMPJET") ++ctx.ownJumpjets;
            if (a.type == "DESO" && deployment.stationed(a.id())) ctx.deployedDesos.push_back(a.p);
            if (is_engineer(a.type)) ++ctx.ownEngineers;
            if (a.role == "transport") ++ctx.ownFerry;
            if (a.domain == Water) ++ctx.ownShips;
            if (a.domain == Air) { ++ctx.ownAir; if (a.pad) ++ctx.ownPadAir; }
            if (a.domain == Ground && a.armed()) ++ctx.ownGround;
            if (a.armed() && a.vs[3] > 0) ++ctx.ownAA;
        }
        Roster foeRoster;
        foeRoster.reserve(foe.size());
        for (const auto& e : foe) foeRoster.push_back(&e);
        const int launchPart = board.waterways ? board.waterways->launch_region(home) : -1;
        for (const auto& [k, site] : sites) {
            (void)k;
            if (site.owner == SiteIntel::Own || tick < site.cooldownUntil) continue;
            const bool guarded = std::any_of(foeRoster.begin(), foeRoster.end(), [&](const Fighter* e) {
                return fire(*e, 0) > 0. && dist2(e->p, site.p) <= (e->range + 3.) * (e->range + 3.);
            });
            if (guarded) continue;
            const int d2 = dist2(home, site.p);
            if (d2 <= 36 * 36 && board.separation(home, site.p, Ground) == 0.) {
                ++ctx.safeLocalOils;
                ctx.safeOils.push_back(site.p);
            } else {
                ++ctx.safeRemoteOils;
                if (launchPart >= 0 && board.waterways->reaches(launchPart, site.p, 10)) ctx.islandSite = true;
            }
        }
        if (launchPart >= 0 && board.waterways) {
            for (const auto& [k, eb] : enemyBuildings) {
                (void)k;
                if (shipyard(eb.type)) continue;
                if (board.waterways->reaches(launchPart, eb.p, 20)) {
                    const int d = board.waterways->reaches(launchPart, eb.p, 8) ? 8 : 20;
                    ctx.shoreDist = ctx.shoreDist == 0 ? d : std::min(ctx.shoreDist, d);
                }
            }
        }
        ctx.oilOnly = board.oreCells.empty() && (tick - board.lastOreTick > 45) &&
            (ctx.ownedOils + ctx.safeLocalOils > 0) && count_type(view["units"], family.miner) == 0;
    }

    int find_pad_state(Point p, SV type) const {
        for (int i = 0; i < static_cast<int>(padStates.size()); ++i) {
            if (padStates[i].type == type && padStates[i].p == p) return i;
        }
        return -1;
    }

    bool pad_ready(int idx) const {
        if (idx < 0 || idx >= static_cast<int>(padStates.size())) return true;
        const auto& st = padStates[idx];
        if (st.lastStrikeTick < 0) return true;
        if (board.frame > st.lastStrikeFrame) return (board.frame - st.lastStrikeFrame) >= st.cooldownFrames;
        return (board.tick - st.lastStrikeTick) >= st.cooldownTicks;
    }

    double inflight_damage_at(Point p) const {
        double sum = 0.;
        for (const auto& inf : inflight) if (inf.p == p) sum += inf.dmg;
        return sum;
    }

    void plan_pad_wing(const Value& view, Orders& orders, const Group& g, const std::vector<Fighter>& own,
                       const std::vector<Fighter>& foe, Point home, int stop) {
        std::vector<int> readyIdx;
        for (int idx : g.members) {
            const auto& a = own[idx];
            if (orders.busy(a.id())) continue;
            if (pad_ready(a.padIdx)) readyIdx.push_back(idx);
        }
        if (readyIdx.empty()) return;

        // Index attack offers per ready plane.
        std::unordered_map<SV, std::vector<const Value*>> attacks;
        std::unordered_map<SV, int> enemyById;
        for (int j = 0; j < static_cast<int>(foe.size()); ++j) enemyById.emplace(foe[j].id(), j);
        for (const auto& act : view["actions"].array()) {
            if (text(act, "kind") == "attack") attacks[text(act, "unit")].push_back(&act);
        }

        Roster allFoes;
        allFoes.reserve(foe.size());
        for (const auto& e : foe) allFoes.push_back(&e);

        struct TargetCand {
            int enemyIdx;
            double score;
            double effHp;
        };
        std::vector<TargetCand> candidates;
        for (int j = 0; j < static_cast<int>(foe.size()); ++j) {
            const auto& e = foe[j];
            const double effHp = std::max(0., static_cast<double>(e.rawHp) * e.health - inflight_damage_at(e.p));
            if (effHp <= 0.) continue;
            bool hasOffer = false;
            for (int idx : readyIdx) {
                auto it = attacks.find(own[idx].id());
                if (it == attacks.end()) continue;
                for (const auto* act : it->second) {
                    if (text(*act, "target") == e.id() && fire_at(board, own[idx], e, false) > 0.) {
                        hasOffer = true;
                        break;
                    }
                }
                if (hasOffer) break;
            }
            if (!hasOffer) continue;
            double val = e.domain == Static ? std::max(8., static_cast<double>(kill_value(e.type))) * 3.0 + e.cost / 120.0
                : e.cost / 100.0;
            if (e.domain == Static) {
                const auto& bf = building_facts(e.type);
                if (one_of(e.type, {"GAAIRC", "AMRADR", "NARADR", "NAPSIS"})) val += 28.;
                else if (bf.kind == "conyard" || e.type == "GTGCAN") val += 32.;
                else if (bf.kind == "refinery" || e.type == "CAOILD") val += ctx.korea ? 28. : 16.;
                else if (bf.kind == "power" && (ctx.enemyPoweredDefs >= 1 || ctx.enemyPowerPlants <= 3))
                    val += ctx.korea ? 36. : 22.;
            } else {
                if (one_of(e.type, {"TNKD", "TTNK"})) val += 34.;
                else if (e.role == "artillery") val += 24.;
                else if (e.role == "miner" || e.role == "mcv") val += ctx.korea ? 34. : 20.;
            }
            if (fire(e, 3) > 0.) val += 8.;
            if (dist2(e.p, home) <= 28 * 28) val += 25.;
            if (ctx.ownJumpjets > 0) {
                for (const auto& ally : own) {
                    if (ally.type == "JUMPJET" && dist2(ally.p, e.p) <= 12 * 12) { val += 14.; break; }
                }
            }
            val -= 0.15 * distance(home, e.p);
            if (val > 4.) candidates.push_back({j, val, effHp});
        }
        std::stable_sort(candidates.begin(), candidates.end(), [](const auto& a, const auto& b) {
            return a.score > b.score;
        });

        std::unordered_set<int> usedPlanes;
        for (std::size_t ci = 0; ci < candidates.size() && ci < 16 && orders.size() < stop; ++ci) {
            const auto& c = candidates[ci];
            const auto& e = foe[c.enemyIdx];
            struct OfferPair { int ownIdx; const Value* act; double hit; };
            std::vector<OfferPair> pool;
            for (int idx : readyIdx) {
                if (usedPlanes.contains(idx) || orders.busy(own[idx].id())) continue;
                auto it = attacks.find(own[idx].id());
                if (it == attacks.end()) continue;
                for (const auto* act : it->second) {
                    if (text(*act, "target") == e.id()) {
                        const double hit = own[idx].type == "BEAG" ? 200. : 150.;
                        pool.push_back({idx, act, hit});
                        break;
                    }
                }
            }
            if (pool.empty()) continue;
            std::stable_sort(pool.begin(), pool.end(), [&](const auto& a, const auto& b) {
                if (a.hit != b.hit) return a.hit > b.hit;
                return own[a.ownIdx].health > own[b.ownIdx].health;
            });

            std::vector<OfferPair> pkg;
            double dmg = 0.;
            double minHp = 1e9;
            for (const auto& p : pool) {
                if (dmg >= c.effHp || pkg.size() >= 4) break;
                pkg.push_back(p);
                dmg += p.hit;
                minHp = std::min(minHp, own[p.ownIdx].rawHp * own[p.ownIdx].health);
            }
            const bool canKill = dmg >= c.effHp;
            const double wear = air_corridor_wear(own[pkg.front().ownIdx].p, e.p, allFoes);
            const bool zeroAA = wear <= 1.0;
            const bool urgentDef = dist2(e.p, home) <= 24 * 24;
            // Under AA, hold singletons until a 2+ plane wing is ready unless defending or securing a clean 1-shot kill.
            if (!zeroAA && !urgentDef && pkg.size() < 2 && g.members.size() >= 2 && !canKill) continue;
            const bool worthwhile = zeroAA || canKill || (pkg.size() >= 2 && c.score >= 48. && dmg >= c.effHp * 0.55);
            if (!worthwhile) continue;
            if (!zeroAA) {
                const double riskCost = (wear / std::max(50., minHp)) * 1200. * static_cast<double>(pkg.size());
                const double gain = c.score * 38.;
                if (wear >= minHp * 0.85 || gain <= riskCost * 1.15) continue;
            }
            bool launched = false;
            double committedDamage = 0.;
            for (const auto& p : pkg) {
                if (orders.size() >= stop) break;
                if (!orders.offer(*p.act)) continue;
                launched = true;
                committedDamage += p.hit;
                usedPlanes.insert(p.ownIdx);
                const auto& u = own[p.ownIdx];
                const double dist = distance(u.p, e.p);
                const int cdFrames = 150 + std::min(500, static_cast<int>(dist * 5.0));
                const int cdTicks = std::max(1, (cdFrames + 15) / 16);
                if (u.padIdx >= 0 && u.padIdx < static_cast<int>(padStates.size())) {
                    padStates[u.padIdx].lastStrikeTick = board.tick;
                    padStates[u.padIdx].lastStrikeFrame = board.frame;
                    padStates[u.padIdx].cooldownFrames = cdFrames;
                    padStates[u.padIdx].cooldownTicks = cdTicks;
                }
                inflight.push_back({e.p, p.hit, board.frame + cdFrames, board.tick + cdTicks});
            }
            if (launched) {
                if (committedDamage >= c.effHp) ++ctx.airKills;
                airSyncTarget = e.p;
                airSyncUntilFrame = board.frame + 160;
            }
        }
        // Leave unassigned / re-arming pad aircraft parked for engine-managed reload.
        for (int idx : readyIdx) {
            const auto& a = own[idx];
            auto& mem = commands.at(std::string(a.id()));
            if (orders.size() >= stop || orders.busy(a.id()) || board.tick - mem.sent < 16) continue;
            Point goal = a.p;
            double low = 1e9;
            for (const auto& [key, site] : enemyBuildings) {
                (void)key;
                if (site.seenTick == board.tick) continue;
                const double score = distance(a.p, site.p) + .08 * air_corridor_wear(a.p, site.p, allFoes);
                if (score < low) { low = score; goal = site.p; }
            }
            if (goal == a.p && foe.empty()) goal = field.sweep(a.p, Travel::Air, a.id()).value_or(a.p);
            const Point wp = field.waypoint(a.p, goal, Travel::Air);
            if (orders.march(false, *a.row, field.destination(a.p, goal, Travel::Air)) ||
                (wp != a.p && orders.request("move", *a.row, wp))) {
                mem.sent = board.tick;
                break;
            }
        }
    }

    void plan_engineers_and_lifts(const Value& view, Orders& orders, const std::vector<Fighter>& own,
                                  const std::vector<Fighter>& foe, Point home, int stop) {
        if (orders.size() >= stop) return;
        Roster foeRoster;
        foeRoster.reserve(foe.size());
        for (const auto& e : foe) foeRoster.push_back(&e);

        std::vector<int> engineers, transports;
        for (int i = 0; i < static_cast<int>(own.size()); ++i) {
            if (own[i].domain == Static) continue;
            if (is_engineer(own[i].type)) engineers.push_back(i);
            else if (own[i].role == "transport") transports.push_back(i);
        }
        if (engineers.empty() && transports.empty()) return;

        std::unordered_map<SV, std::vector<const Value*>> captures, boards;
        std::unordered_map<SV, const Value*> unloads;
        for (const auto& act : view["actions"].array()) {
            const auto k = text(act, "kind");
            if (k == "capture") captures[text(act, "unit")].push_back(&act);
            else if (k == "board") boards[text(act, "unit")].push_back(&act);
            else if (k == "unload") unloads[text(act, "unit")] = &act;
        }
        std::unordered_map<SV, Point> capturablePos;
        std::unordered_map<SV, double> capturableVal;
        for (const auto& nb : view["neutralBuildings"].array()) {
            const SV id = text(nb, "id"), t = text(nb, "type");
            double v = site_value(t);
            if (v <= 0.) v = 18.;
            capturablePos[id] = point(nb);
            capturableVal[id] = v + 14.;
        }
        for (const auto& e : foe) {
            if (e.domain != Static) continue;
            const auto& bf = building_facts(e.type);
            double v = site_value(e.type);
            if (v <= 0.) v = capture_value(bf.kind);
            if (v > 0.) {
                capturablePos[e.id()] = e.p;
                capturableVal[e.id()] = v;
            }
        }

        std::unordered_set<int> claimedTargets;
        std::vector<Point> claimedMoves;

        // 1) Doorstep captures: commit when engineer already has a close legal capture offer.
        for (int idx : engineers) {
            if (orders.size() >= stop) break;
            const auto& eng = own[idx];
            if (orders.busy(eng.id()) || field.inside_producer(eng.p)) continue;
            const auto it = captures.find(eng.id());
            if (it == captures.end()) continue;
            const Value* bestAct = nullptr;
            double bestScore = -1e9;
            Point bestPt{};
            for (const auto* act : it->second) {
                const SV tid = text(*act, "target");
                const auto pit = capturablePos.find(tid);
                if (pit == capturablePos.end() || claimedTargets.contains(cell(pit->second))) continue;
                const double d = distance(eng.p, pit->second);
                if (d > 6.5) continue;
                const double risk = danger(pit->second, eng, foeRoster);
                if (risk > 1.2 && d > 3.0) continue;
                const double s = capturableVal[tid] - d * 1.5 - risk * 10.;
                if (s > bestScore) { bestScore = s; bestAct = act; bestPt = pit->second; }
            }
            if (bestAct && orders.offer(*bestAct)) {
                claimedTargets.insert(cell(bestPt));
            }
        }

        // 2) Amphibious / air lift for island or distant oil opportunities.
        for (int tidx : transports) {
            if (orders.size() >= stop) break;
            const auto& tr = own[tidx];
            if (orders.busy(tr.id())) continue;
            const auto unloadIt = unloads.find(tr.id());
            const bool loaded = (unloadIt != unloads.end()) || (num(*tr.row, "cargo") > 0) ||
                (lift.loaded && board.tick <= lift.boardedUntilTick);

            auto bestSafeSite = [&](Point origin, bool preferIsland) -> std::optional<Point> {
                std::optional<Point> best;
                double high = -1e9;
                for (const auto& [k, site] : sites) {
                    if (site.owner == SiteIntel::Own || board.tick < site.cooldownUntil || claimedTargets.contains(k)) continue;
                    const double risk = danger(site.p, tr, foeRoster);
                    if (risk >= 0.45) continue;
                    if (tr.domain != Air && tr.waterPart >= 0 && board.waterways &&
                        !board.waterways->reaches(tr.waterPart, site.p, 10) &&
                        board.separation(origin, site.p, Ground) > 0.) continue;
                    const double d = distance(origin, site.p);
                    const double val = (site.type == "CAAIRP" ? 50. : 42.) +
                        (preferIsland && board.separation(home, site.p, Ground) > 0. ? 18. : 0.) - 0.65 * d;
                    if (val > high) { high = val; best = site.p; }
                }
                return best;
            };

            if (loaded) {
                const auto goal = bestSafeSite(tr.p, true);
                if (!goal) {
                    if (dist2(tr.p, home) > 36) navigate(view, orders, tr, home, Retreat, foeRoster, claimedMoves);
                    continue;
                }
                if (unloadIt != unloads.end() && dist2(tr.p, *goal) <= 25 &&
                    !segment_exposed(tr.p, *goal, 0, foeRoster) && orders.offer(*unloadIt->second)) {
                    lift.loaded = false;
                    claimedTargets.insert(cell(*goal));
                    continue;
                }
                navigate(view, orders, tr, *goal, tr.domain == Air ? Scout : Advance, foeRoster, claimedMoves);
                continue;
            }

            // Empty transport: find a free engineer + island/distant safe site.
            const auto goal = bestSafeSite(tr.p, true);
            if (!goal) continue;
            int bestEng = -1;
            const Value* boardOffer = nullptr;
            int bestED2 = std::numeric_limits<int>::max();
            for (int eidx : engineers) {
                const auto& eng = own[eidx];
                if (orders.busy(eng.id()) || field.inside_producer(eng.p)) continue;
                const bool waterGap = board.separation(eng.p, *goal, Ground) > 0.;
                if (!waterGap && dist2(eng.p, *goal) <= 16 * 16) continue;
                if (segment_exposed(eng.p, tr.p, 0, foeRoster)) continue;
                const Value* bAct = nullptr;
                if (auto bit = boards.find(eng.id()); bit != boards.end()) {
                    for (const auto* act : bit->second) {
                        if (text(*act, "target") == tr.id()) { bAct = act; break; }
                    }
                }
                const int d2 = dist2(eng.p, tr.p);
                if (bAct || d2 <= 12 * 12) {
                    if (d2 < bestED2) { bestED2 = d2; bestEng = eidx; boardOffer = bAct; }
                }
            }
            if (bestEng >= 0) {
                const auto& eng = own[bestEng];
                if (boardOffer && orders.offer(*boardOffer)) {
                    lift = {*goal, board.tick + 40, board.tick + 12, true};
                    claimedTargets.insert(cell(*goal));
                } else {
                    if (dist2(eng.p, tr.p) > 4) navigate(view, orders, eng, tr.p, Scout, foeRoster, claimedMoves);
                    if (orders.size() < stop && dist2(tr.p, eng.p) > 9) {
                        navigate(view, orders, tr, eng.p, Scout, foeRoster, claimedMoves);
                    }
                }
            }
        }

        // 3) Walking engineers: retreat from danger, else move/capture safest uncaptured site.
        for (int idx : engineers) {
            if (orders.size() >= stop) break;
            const auto& eng = own[idx];
            if (orders.busy(eng.id()) || field.inside_producer(eng.p)) continue;
            auto& mem = commands.at(std::string(eng.id()));
            if (board.tick - mem.sent < 9) continue;
            if (danger(eng.p, eng, foeRoster) > 0.25) {
                if (navigate(view, orders, eng, home, Retreat, foeRoster, claimedMoves)) mem.sent = board.tick;
                continue;
            }
            std::optional<Point> targetPt;
            const Value* capOffer = nullptr;
            double bestScore = -1e9;

            // Check remembered neutral/enemy sites first.
            for (const auto& [k, site] : sites) {
                if (site.owner == SiteIntel::Own || board.tick < site.cooldownUntil || claimedTargets.contains(k)) continue;
                if (danger(site.p, eng, foeRoster) > 0.35 || segment_exposed(eng.p, site.p, 0, foeRoster)) continue;
                const double d = distance(eng.p, site.p);
                if (board.separation(eng.p, site.p, Ground) > 0. && d > 18.) continue;
                const double val = (site.type == "CAAIRP" ? 50. : 42.) + (site.owner == SiteIntel::Neutral ? 18. : 6.) - 0.7 * d;
                if (val > bestScore) {
                    bestScore = val;
                    targetPt = site.p;
                    capOffer = nullptr;
                    if (auto it = captures.find(eng.id()); it != captures.end()) {
                        for (const auto* act : it->second) {
                            const auto pit = capturablePos.find(text(*act, "target"));
                            if (pit != capturablePos.end() && dist2(pit->second, site.p) <= 4) { capOffer = act; break; }
                        }
                    }
                }
            }
            // Also check live enemy building capture offers when safe.
            if (auto it = captures.find(eng.id()); it != captures.end()) {
                for (const auto* act : it->second) {
                    const SV tid = text(*act, "target");
                    const auto pit = capturablePos.find(tid);
                    if (pit == capturablePos.end() || claimedTargets.contains(cell(pit->second))) continue;
                    if (danger(pit->second, eng, foeRoster) > 0.35 || segment_exposed(eng.p, pit->second, 0, foeRoster)) continue;
                    const double d = distance(eng.p, pit->second);
                    const double val = capturableVal[tid] - 0.7 * d;
                    if (val > bestScore) { bestScore = val; targetPt = pit->second; capOffer = act; }
                }
            }

            if (!targetPt) continue;
            claimedTargets.insert(cell(*targetPt));
            if (capOffer && (dist2(eng.p, *targetPt) <= 144 || board.separation(eng.p, *targetPt, Ground) == 0.)) {
                if (orders.offer(*capOffer)) { mem.sent = board.tick; continue; }
            }
            if (navigate(view, orders, eng, *targetPt, Scout, foeRoster, claimedMoves)) mem.sent = board.tick;
        }
    }

    void prepare_line(const Value& view, const std::vector<Fighter>& foe, Point home) {
        ctx.frontAxis = rally(view);
        const Fighter* threat = nullptr;
        for (const auto& e : foe) {
            if (e.domain == Air || e.domain == Water || !e.armed()) continue;
            if (!threat || dist2(home, e.p) < dist2(home, threat->p)) threat = &e;
        }
        if (threat && dist2(home, threat->p) < 22 * 22) ctx.frontAxis = threat->p;
        const bool hasYard = count_type(view["buildings"], opening_family(view).yard) > 0;
        if (!hasStaging || (hasYard && !usedYard) || dist2(home, stagingHome) > 16 ||
            (!field.visible(staging) && field.visible(home))) {
            Point approach = field.open_post(toward(home, ctx.frontAxis, 8.), home);
            for (Point choke : field.necks(home)) {
                if (dist2(home, choke) > 18 * 18 || dist2(choke, ctx.frontAxis) >= dist2(home, ctx.frontAxis)) continue;
                const Point rear = field.open_post(toward(choke, home, 3.), home);
                if (dist2(rear, ctx.frontAxis) < dist2(approach, ctx.frontAxis)) approach = rear;
            }
            staging = approach;
            stagingHome = home;
            hasStaging = true;
            usedYard = hasYard;
        }
        ctx.line = staging;
        ctx.garrisonSlots = 0;
        for (const auto* rows : {&view["neutralBuildings"], &view["buildings"]}) {
            for (const auto& b : rows->array()) {
                if (dist2(point(b), staging) <= 20 * 20 && num(b, "health", 100) >= 50 &&
                    dist2(point(b), ctx.frontAxis) < dist2(home, ctx.frontAxis) + 64)
                    ctx.garrisonSlots += std::max(0, std::min(3, num(b, "capacity")) - num(b, "occupants"));
            }
        }
    }

    void plan_ground_support(const Value& view, Orders& orders, const std::vector<Fighter>& own,
                             const std::vector<Fighter>& foe, Point home, int stop) {
        for (auto it = entries.begin(); it != entries.end();) {
            if (board.frame >= it->second.deadline) {
                if (commands.contains(it->first)) blockedPosts[cell(it->second.target)] = board.frame + 180;
                it = entries.erase(it);
            } else if (!commands.contains(it->first)) {
                it = entries.erase(it);
            } else {
                orders.reserve(it->first);
                ++it;
            }
        }
        std::erase_if(blockedPosts, [&](const auto& kv) { return kv.second <= board.frame; });
        if (ctx.invasion && !pushGoal) {
            for (const auto& post : view["buildings"].array()) {
                if (orders.size() >= stop) return;
                const Point at = point(post);
                if (text(post, "type") != "NATBNK" || num(post, "health", 100) < 55 ||
                    blockedPosts.contains(cell(at))) continue;
                const Fighter* tank = nullptr;
                for (const auto& a : own) {
                    if (!one_of(a.type, {"LTNK", "YTNK"}) || orders.busy(a.id()) ||
                        dist2(a.p, at) > 8 * 8 || !has_cap(*a.row, "enter")) continue;
                    if (!tank || dist2(a.p, at) < dist2(tank->p, at)) tank = &a;
                }
                if (tank && orders.request("enter", *tank->row, text(post, "id"))) {
                    entries.emplace(std::string(tank->id()), Entry{at, board.frame + 260});
                    blockedPosts[cell(at)] = board.frame + 650;
                }
            }
        }
        auto near = nearby(foe, ctx.line, 24, true);
        std::vector<Point> posts;
        int slot = 0;
        int scouts = 0;
        for (const auto& a : own) {
            if (orders.size() >= stop) return;
            if (a.domain != Ground || orders.busy(a.id()) || field.inside_producer(a.p)) continue;
            const bool scout = one_of(a.type, {"DOG", "ADOG", "BRUTE"});
            const bool drone = a.type == "DRON";
            if (!scout && !drone && !line_infantry(a.type)) continue;
            auto& mem = commands.at(std::string(a.id()));
            if (board.tick - mem.sent < 6) continue;

            if (drone) {
                const Fighter* prey = nullptr;
                double best = 0.;
                for (const auto& e : foe) {
                    if (e.domain != Ground || e.cls != 1 || e.type == "DRON" || dist2(a.p, e.p) > 26 * 26) continue;
                    const double score = (e.role == "miner" ? 45. : 30.) - distance(a.p, e.p) -
                        9. * danger(e.p, a, near);
                    if (score > best) { best = score; prey = &e; }
                }
                if (prey && (!mem.target.matches(*prey->row) || board.tick - mem.sent >= 24) &&
                    orders.attack(*a.row, prey->id())) {
                    mem.target.remember(*prey->row);
                    mem.sent = board.tick;
                    continue;
                }
                if (prey) continue;
            }

            if (has_cap(*a.row, "garrison")) {
                const Value* site = nullptr;
                double best = 0.;
                for (const auto* rows : {&view["neutralBuildings"], &view["buildings"]}) {
                    for (const auto& b : rows->array()) {
                        const Point at = point(b);
                        if (num(b, "capacity") < 1 || num(b, "health", 100) < 50 ||
                            dist2(at, ctx.line) > 20 * 20 || dist2(a.p, at) > 24 * 24 ||
                            blockedPosts.contains(cell(at))) continue;
                        const auto pending = std::count_if(entries.begin(), entries.end(),
                            [&](const auto& entry) { return entry.second.target == at; });
                        const int capLimit = text(b, "type") == "NABNKR" ? 4 : 3;
                        if (pending + num(b, "occupants") >= std::min(capLimit, num(b, "capacity"))) continue;
                        const double score = 35. - distance(a.p, at) - .6 * distance(ctx.line, at) -
                            .35 * distance(ctx.frontAxis, at) + (text(b, "type") == "NABNKR" ? 8. : 0.);
                        if (score > best && !segment_exposed(a.p, at, a.cls, near)) { best = score; site = &b; }
                    }
                }
                if (site && orders.request("garrison", *a.row, text(*site, "id"))) {
                    entries.emplace(std::string(a.id()), Entry{point(*site), board.frame + 540});
                    mem.sent = board.tick;
                    continue;
                }
            }

            if (scout && scouts++ == 0 && !ctx.invasion) {
                auto probe = field.sweep(a.p, Travel::Land, a.id(), true);
                if (!probe) probe = field.hole_probe(a.p);
                if (probe && (mem.intent != Scout || dist2(mem.goal, *probe) > 9 || mem.stalled > 2) &&
                    navigate(view, orders, a, *probe, Scout, near, posts)) {
                    mem.intent = Scout;
                    mem.goal = *probe;
                    mem.moving = true;
                    mem.sent = board.tick;
                }
                if (probe) continue;
            }

            // Keep friendly infantry clear of active deployed Desolators so shared Deployment
            // does not undeploy them due to its 10-cell friendly-fire guard.
            if (a.type != "DESO" && !ctx.deployedDesos.empty()) {
                bool nearRad = false;
                for (Point dp : ctx.deployedDesos) {
                    if (dist2(a.p, dp) <= 11 * 11) { nearRad = true; break; }
                }
                if (nearRad) {
                    const Point safeBack = field.open_post(toward(ctx.line, home, 6.), home);
                    if (navigate(view, orders, a, safeBack, Retreat, near, posts)) {
                        mem.intent = Retreat;
                        mem.goal = safeBack;
                        mem.moving = true;
                        mem.sent = board.tick;
                        continue;
                    }
                }
            }

            const Point line = pushGoal && !ctx.invasion && dist2(ctx.line, *pushGoal) <= 24 * 24
                ? field.open_post(toward(ctx.line, *pushGoal, 4.), ctx.line) : ctx.line;
            Point post{};
            if (a.type == "DESO") {
                // Stage Desolator forward of the infantry line so shared Deployment can trigger rad field
                // cleanly outside friendly infantry/miner 10-cell safety radius.
                Point forwardAnchor = field.open_post(toward(line, ctx.frontAxis, 6.), line);
                const bool enemyInfNear = std::any_of(near.begin(), near.end(), [&](const Fighter* e) {
                    return e->cls == 0 && dist2(a.p, e->p) <= 13 * 13;
                });
                const auto clearOfAllies = [&](Point p) {
                    return std::none_of(own.begin(), own.end(), [&](const Fighter& ally) {
                        return &ally != &a && ally.domain != Static && dist2(p, ally.p) <= 105 &&
                            (ally.cls == 0 || one_of(ally.role, {"miner", "mcv"}));
                    });
                };
                if (enemyInfNear && !clearOfAllies(forwardAnchor)) {
                    const Point extended = field.open_post(toward(line, ctx.frontAxis, 10.), forwardAnchor);
                    if (clearOfAllies(extended) && danger(extended, a, near) < 1.8) forwardAnchor = extended;
                }
                if (!mem.post || mem.postLine != forwardAnchor || !field.pass(*mem.post, Travel::Land)) {
                    mem.post = forwardAnchor;
                    mem.postLine = forwardAnchor;
                }
                post = *mem.post;
                posts.push_back(post);
            } else {
                const int depth = one_of(a.type, {"GGI", "FLAKT", "SNIPE", "VIRUS", "YURI", "YURIPR"}) ? 3 :
                    (a.type == "E2" && !ctx.deployedDesos.empty()) ? 5 : 0;
                if (!mem.post || mem.postLine != line || !field.pass(*mem.post, Travel::Land)) {
                    mem.post = field.formation_post(line, ctx.frontAxis, a.p, slot, depth, posts);
                    mem.postLine = line;
                } else {
                    posts.push_back(*mem.post);
                }
                post = *mem.post;
            }
            ++slot;
            const Fighter* shot = nullptr;
            for (const auto* e : near) {
                if (fire_at(board, a, *e) > 0 && distance(a.p, e->p) <= a.range &&
                    (!shot || dist2(a.p, e->p) < dist2(a.p, shot->p))) shot = e;
            }
            if (shot && (!mem.target.matches(*shot->row) || board.tick - mem.sent >= 25) &&
                orders.attack(*a.row, shot->id())) {
                mem.target.remember(*shot->row);
                mem.sent = board.tick;
                mem.moving = false;
                continue;
            }
            if (shot) continue;
            if (dist2(a.p, post) <= 9 || post == a.p) {
                if ((mem.moving || mem.intent != Screen) && orders.request("guard", *a.row)) {
                    mem.intent = Screen;
                    mem.moving = false;
                    mem.sent = board.tick;
                }
            } else if ((!mem.moving || dist2(mem.goal, post) > 9 || mem.stalled > 3) &&
                navigate(view, orders, a, post, Rally, near, posts)) {
                mem.intent = Rally;
                mem.goal = post;
                mem.moving = true;
                mem.sent = board.tick;
            }
        }
    }

    void plan(const Value& view, Orders& orders, int allowance,
              const std::vector<Fighter>& own, const std::vector<Fighter>& foe) {
        if (allowance <= 0 || view["units"].array().empty()) return;
        const int stop = orders.size() + allowance;

        const auto& family = opening_family(view);
        Point home = base_position(view, family);
        std::vector<Point> homeAssets;
        for (const auto& b : view["buildings"].array()) {
            if (!inside(point(b))) continue;
            const SV bt = text(b, "type");
            if (bt == family.yard) home = point(b);
            if (one_of(bt, {family.yard, family.refinery, family.factory, "CAOILD"}) || shipyard(bt))
                homeAssets.push_back(point(b));
        }
        if (homeAssets.empty()) homeAssets.push_back(home);
        else if (count_type(view["buildings"], family.yard) == 0 &&
                 count_type(view["buildings"], family.factory) == 0 &&
                 count_type(view["buildings"], family.refinery) == 0) {
            home = homeAssets.front();
        }

        const Fighter* invasion = nullptr;
        int limit = 18 * 18;
        for (const auto& e : foe) {
            if (!e.armed() && e.role != "agent") continue;
            int minAssetD2 = dist2(home, e.p);
            for (Point asset : homeAssets) minAssetD2 = std::min(minAssetD2, dist2(asset, e.p));
            if (minAssetD2 < limit) { invasion = &e; limit = minAssetD2; }
        }

        // Run engineer/oil capture and amphibious lift before general squad movement.
        plan_engineers_and_lifts(view, orders, own, foe, home, stop);
        plan_ground_support(view, orders, own, foe, home, stop);
        if (orders.size() >= stop) return;

        auto groups = squad(own);
        if (groups.empty()) return;

        std::stable_sort(groups.begin(), groups.end(), [&](const Group& a, const Group& b) {
            if (invasion) return dist2(a.center, invasion->p) < dist2(b.center, invasion->p);
            return a.members.size() > b.members.size();
        });
        std::vector<Point> claimed;
        std::vector<double> allocated(foe.size());

        const bool cleanup = board.frame >= 6500 && !invasion &&
            std::none_of(foe.begin(), foe.end(), [](const Fighter& e) { return e.domain != Static && e.armed(); });
        for (std::size_t gi = 0; gi < groups.size() && orders.size() < stop; ++gi) {
            auto& g = groups[gi];
            std::sort(g.members.begin(), g.members.end(), [&](int a, int b) { return own[a].id() < own[b].id(); });
            if (g.padWing) {
                plan_pad_wing(view, orders, g, own, foe, home, stop);
                continue;
            }

            const auto near = nearby(foe, g.center, g.domain == Water ? 30 : 26, false);
            const auto friendly = nearby(own, g.center, 15, true, g.domain, g.waterPart);
            const bool dangerNear = std::any_of(near.begin(), near.end(), [&](const auto* e) {
                return e->armed() && dist2(e->p, g.center) <= 18 * 18;
            });
            Intent mode = Advance;
            Point objective = g.center;
            std::optional<Point> secondProbe;

            // Keep a ground screen near the home approach while a main force pushes.
            const bool reserve = g.domain == Ground && groups.size() >= 2 && g.members.size() <= 3 &&
                dist2(g.center, home) <= 17 * 17 && &g != &groups.front();
            const bool defending = invasion && (gi == 0 || reserve || dist2(g.center, invasion->p) <= 23 * 23);

            auto groupCanHit = [&](const Fighter& e) {
                return std::any_of(g.members.begin(), g.members.end(), [&](int i) {
                    return fire_at(board, own[i], e, true) > 0.;
                });
            };

            const auto& lead = commands.at(std::string(own[g.members.front()].id()));
            const bool airSyncNow = g.domain == Air && board.frame <= airSyncUntilFrame;
            const Fighter* contact = nullptr;
            double contactScore = -1e9;
            for (const auto& e : foe) {
                if (!groupCanHit(e) || (board.tick < lead.retry && dist2(lead.failed, e.p) <= 16 &&
                    dist2(g.center, e.p) > 81)) continue;
                double s = -distance(e.p, g.center) + (lead.target.matches(*e.row) ? 4. : 0.);
                if (g.domain == Air) {
                    const double wear = air_corridor_wear(g.center, e.p, near);
                    const double leadHp = own[g.members.front()].rawHp * own[g.members.front()].health;
                    if (wear >= leadHp * 0.90) continue;
                    s -= 0.06 * wear;
                    if (airSyncNow && dist2(e.p, airSyncTarget) <= 10 * 10) s += 16.0;
                    if (e.domain == Static) {
                        const auto& bf = building_facts(e.type);
                        if (bf.kind == "power" && (ctx.enemyPoweredDefs >= 1 || ctx.enemyPowerPlants <= 3))
                            s += ctx.korea ? 18.0 : 10.0;
                        else if (bf.kind == "refinery" || e.type == "CAOILD" ||
                                 one_of(e.type, {"GAAIRC", "AMRADR", "GTGCAN"}))
                            s += ctx.korea ? 14.0 : 8.0;
                    } else if (e.role == "miner" || e.role == "artillery") {
                        s += ctx.korea ? 15.0 : 9.0;
                    }
                } else if (g.domain == Water && e.domain == Water) {
                    s += 12.0; // Prioritize sea control within connected basin.
                }
                if (s > contactScore) { contactScore = s; contact = &e; }
            }

            if (defending && groupCanHit(*invasion)) {
                objective = invasion->p;
            } else if (contact) {
                objective = contact->p;
                // Persistent air restraint: stage small rocketeer flights instead of diving into AA alone
                // unless synchronized with an active BEAG strike or targeting an AA-free opening.
                if (g.domain == Air && !defending && g.members.size() < 3 && !airSyncNow) {
                    const double targetWear = air_corridor_wear(g.center, contact->p, near);
                    if (targetWear > 35.0) {
                        objective = toward(home, ctx.frontAxis, 6.0);
                        mode = Screen;
                    }
                }
            } else {
                double bestMem = -1e9;
                const auto travel = g.domain == Air ? Travel::Air : g.domain == Water ? Travel::Water : Travel::Land;
                for (const auto& [key, site] : enemyBuildings) {
                    (void)key;
                    if (board.tick < lead.retry && dist2(lead.failed, site.p) <= 16) continue;
                    if (g.domain == Water && (g.waterPart < 0 || !board.waterways ||
                        !board.waterways->reaches(g.waterPart, site.p, 20))) continue;
                    if (!std::any_of(g.members.begin(), g.members.end(), [&](int i) { return fire(own[i], 2) > 0.; })) break;
                    const double rank = site.killVal - .65 * distance(g.center, site.p) -
                        (g.domain == Air ? .05 * air_corridor_wear(g.center, site.p, near) : 0.);
                    if (rank > bestMem) { bestMem = rank; objective = site.p; }
                }
                if (objective == g.center && (invasion || (!cleanup && reserve && dangerNear))) {
                    objective = invasion ? invasion->p : home;
                    if (g.domain == Ground) objective = field.open_post(objective, g.center);
                    mode = Screen;
                } else if (objective == g.center && (g.domain != Ground ||
                           count_type(view["buildings"], family.yard) == 0)) {
                    const bool ready = std::any_of(g.members.begin(), g.members.end(), [&](int i) {
                        const auto& a = own[i];
                        return !orders.busy(a.id()) && board.tick - commands.at(std::string(a.id())).sent >= 6;
                    });
                    if (ready) {
                        objective = field.sweep(g.center, travel, own[g.members.front()].id()).value_or(g.center);
                        if (g.members.size() >= 4) {
                            const auto& flank = own[g.members.back()];
                            secondProbe = field.sweep(flank.p, travel, std::string(flank.id()) + "/flank");
                        }
                    }
                    mode = Scout;
                }
            }

            if (g.domain == Ground && count_type(view["buildings"], family.yard) > 0) {
                const int assembled = static_cast<int>(std::count_if(g.members.begin(), g.members.end(), [&](int i) {
                    return dist2(own[i].p, ctx.line) <= 13 * 13 && own[i].role != "artillery";
                }));
                const bool relieved = !invasion && board.frame >= regroupUntil;
                const bool ready = assembled >= 4 || (board.frame >= 7500 && assembled >= 3) ||
                    (cleanup && contact && !contact->armed() && assembled >= 2);
                if (pushGoal && (invasion || g.members.size() <= 1)) {
                    pushGoal.reset();
                    regroupUntil = board.frame + 220;
                }
                if (pushGoal && dist2(g.center, *pushGoal) <= 49 && !dangerNear) {
                    if (clearGoalSince < 0) clearGoalSince = board.frame;
                    if (board.frame - clearGoalSince >= 180) pushGoal.reset();
                } else {
                    clearGoalSince = -1;
                }
                if (!pushGoal && relieved && ready) {
                    if (objective != g.center && mode != Scout) pushGoal = objective;
                    else if (ctx.frontAxis != ctx.line) {
                        const Point advance = field.destination(ctx.line, ctx.frontAxis, Travel::Land);
                        if (dist2(advance, ctx.line) > 16) pushGoal = advance;
                        else if (contact) pushGoal = contact->p;
                    }
                }
                if (pushGoal) {
                    objective = *pushGoal;
                    mode = Advance;
                } else {
                    objective = invasion && dist2(ctx.line, invasion->p) > 16 * 16
                        ? field.open_post(toward(home, invasion->p, 7.), home) : ctx.line;
                    mode = Screen;
                }
            }

            if (dangerNear) {
                int firingLanes = 28;
                if (g.domain == Ground && objective != g.center) {
                    const int dx = objective.x - g.center.x, dy = objective.y - g.center.y;
                    const int steps = std::max(std::abs(dx), std::abs(dy));
                    for (int i = 0; i <= std::min(steps, 10); ++i) {
                        const Point cell{g.center.x + dx * i / steps, g.center.y + dy * i / steps};
                        const int width = field.width_at(cell);
                        if (width > 0 && width <= 3) firingLanes = std::min(firingLanes, width + 1);
                    }
                }
                const Outcome push = exchange(board, friendly, near, true, firingLanes);
                const Outcome hold = exchange(board, friendly, near, false);
                const double trade = push.enemyLoss - push.friendlyLoss;
                const bool recentlyBacked = std::any_of(withdrawals.begin(), withdrawals.end(), [&](const auto& m) {
                    return m.domain == g.domain && dist2(g.center, m.p) <= 14 * 14;
                });
                const bool losing = push.friendlyLoss > .20 && trade < (recentlyBacked ? .02 : -.13)
                    && (push.balance < .9 || push.friendlyLoss > 1.45 * push.enemyLoss);
                if (mode != Screen && losing && (!cleanup || push.friendlyLoss > 2.0) && (!defending || trade < -.40 || (push.balance < -1.5 && push.friendlyLoss > 1.8 * push.enemyLoss))) {
                    mode = Retreat;
                    if (g.domain == Ground && pushGoal) {
                        pushGoal.reset();
                        regroupUntil = board.frame + 280;
                    }
                    objective = home;
                    if (g.domain == Water && g.waterPart >= 0) {
                        // Retreat into safe water away from near threat, never onto land.
                        for (const auto& b : own) {
                            if (b.domain == Static && shipyard(b.type) &&
                                board.waterways && board.waterways->reaches(g.waterPart, b.p, 6)) {
                                objective = b.p;
                                break;
                            }
                        }
                    }
                    if (dist2(objective, g.center) < 12 * 12 && !near.empty())
                        objective = {std::clamp(2 * g.center.x - near.front()->p.x, 0, side - 1),
                                     std::clamp(2 * g.center.y - near.front()->p.y, 0, side - 1)};
                    if (!recentlyBacked) withdrawals.push_back({g.center, g.domain, board.tick + 6});
                } else if (!defending && contact && hold.enemyLoss - hold.friendlyLoss >
                    trade + (commands.at(std::string(own[g.members.front()].id())).intent == Line ? .08 : .32) &&
                    hold.enemyLoss > .20) {
                    mode = Line;
                    objective = contact->p;
                }
            }

            const Point front = g.domain == Ground && mode == Advance && g.members.size() >= 3 &&
                dist2(g.center, objective) >= 100
                ? (has_cap(*own[g.members.front()].row, "march")
                    ? field.destination(g.center, objective, Travel::Land, 4)
                    : field.waypoint(g.center, objective, Travel::Land, 4)) : g.center;
            std::vector<Point> formation;
            int slot = 0;
            for (int i : g.members) {
                const int memberSlot = slot++;
                if (orders.size() >= stop) break;
                const auto& a = own[i];
                if (orders.busy(a.id()) || (g.domain == Ground && field.inside_producer(a.p))) continue;
                auto& mem = commands.at(std::string(a.id()));
                const double incoming = danger(a.p, a, near);
                const double retreatHp = a.domain == Air ? .38 : .30;
                const double retreatThreat = a.domain == Air ? .45 : .63;
                const int elapsed = board.tick - mem.sent;
                if (mode == Retreat || (a.health <= retreatHp && incoming >= retreatThreat)) {
                    const Point back = mode == Retreat ? objective : home;
                    if (elapsed >= (mem.intent == Retreat ? 6 : 2) &&
                        navigate(view, orders, a, back, Retreat, near, claimed)) {
                        mem.sent = board.tick;
                        mem.intent = Retreat;
                        mem.goal = back;
                        mem.moving = true;
                    }
                    continue;
                }
                const auto* aim = target(a, near, foe, allocated, objective,
                    mode == Screen || mode == Rally || mode == Line ? a.range + .45 : a.range + (defending ? 7. : 4.), mem);
                if (aim) {
                    const double gap = distance(a.p, aim->p);
                    const bool same = mem.target.matches(*aim->row);
                    const bool lined = a.domain != Ground || board.separation(a.p, aim->p, Ground) == 0.;
                    if ((gap <= a.range + .75 || (lined && mem.stalled < 4))) {
                        if (same && elapsed < (mem.moving ? 9 : 28)) {
                            allocated[static_cast<std::size_t>(aim - foe.data())] += fire_at(board, a, *aim, true);
                            mem.target.remember(*aim->row);
                            continue;
                        }
                        if (elapsed >= 5 && ((gap > a.range + 1.5 &&
                            orders.request("attack_move_target", *a.row, aim->id())) || orders.attack(*a.row, aim->id()))) {
                            allocated[static_cast<std::size_t>(aim - foe.data())] += fire_at(board, a, *aim, true);
                            mem.target.remember(*aim->row);
                            mem.goal = aim->p;
                            mem.sent = board.tick;
                            mem.moving = gap > a.range + 1.5;
                            mem.intent = mode;
                            continue;
                        }
                    }
                }
                if (elapsed < 6) continue;
                const bool flank = secondProbe && mode == Scout && i % 3 == g.members.back() % 3;
                Point goal = aim ? aim->p : flank ? *secondProbe : objective;
                Intent orderMode = mode;
                if (!aim && g.domain == Ground && (mode == Screen || mode == Rally) && g.members.size() > 1) {
                    const Point axis = contact ? contact->p : invasion ? invasion->p : rally(view);
                    goal = field.formation_post(objective, axis, a.p, memberSlot, a.role == "artillery" ? 3 : 0, formation);
                }
                if (!aim && front != g.center)
                    goal = field.formation_post(front, objective, a.p, memberSlot, a.role == "artillery" ? 4 : 0, formation);
                if (a.domain == Ground && (mode == Screen || mode == Line || mode == Rally) && field.clearance(a.p) < 4) {
                    const Point open = field.open_post(a.p, a.p);
                    if (open != a.p) { goal = open; orderMode = Advance; }
                }
                if (mode == Screen && dist2(a.p, goal) <= 9) {
                    if ((mem.intent != Screen || mem.moving) && orders.request("guard", *a.row)) {
                        mem.sent = board.tick;
                        mem.intent = mode;
                        mem.moving = false;
                    }
                } else if (goal != a.p &&
                    !(mem.moving && dist2(mem.goal, goal) <= 9 && mem.stalled <= 2 && elapsed < 25 &&
                      (has_cap(*a.row, "march") || has_cap(*a.row, "attack_march"))) &&
                    navigate(view, orders, a, goal, orderMode, near, claimed, mem.stalled >= 4)) {
                    mem.sent = board.tick;
                    mem.goal = goal;
                    mem.moving = true;
                    mem.intent = mode;
                }
            }
        }
    }
};

struct Economy {
    int lastMcvMove = -100;

    void plan(const Value& view, Orders& orders, const ArmsPlan& arms, const SquadContext& ctx, const Board& board, const Field& field) {
        if (!orders.remaining()) return;
        const auto& f = opening_family(view);
        const auto& buildings = view["buildings"];
        const auto& own = view["units"];
        const auto& actions = view["actions"].array();
        const auto& eco = view["economy"];
        const int credits = num(eco, "credits", 10000);
        const int frame = num(view, "frame");
        const int tick = num(view, "tick");

        const int yards = count_type(buildings, f.yard);
        const int refs = count_type(buildings, f.refinery);
        const int factories = count_type(buildings, f.factory);
        const int barracks = count_type(buildings, f.barracks);
        const int miners = count_type(own, f.miner);
        const int docks = count_type(buildings, "GAYARD") + count_type(buildings, "NAYARD") + count_type(buildings, "YAYARD");

        if (!yards) {
            bool deployed = false;
            for (const auto& a : actions) {
                if (text(a, "kind") == "deploy" && text(a, "type") == f.mcv && orders.offer(a)) { deployed = true; break; }
            }
            if (!deployed && tick - lastMcvMove >= 8) {
                if (const auto* move = mcv_reposition(view, f.mcv); move && orders.offer(*move)) lastMcvMove = tick;
            }
        }

        // Repair badly damaged key buildings when affordable.
        if (credits >= 400 && orders.remaining()) {
            const Value* repairAct = nullptr;
            int worstHp = 70;
            for (const auto& a : actions) {
                if (text(a, "kind") != "repair") continue;
                const auto* b = object(buildings, text(a, "unit"));
                if (!b) continue;
                const SV bt = text(*b, "type");
                if (!one_of(bt, {f.yard, f.factory, f.refinery, f.barracks, "GAYARD", "NAYARD", "YAYARD"})) continue;
                const int hp = num(*b, "health", 100);
                if (hp < worstHp) { worstHp = hp; repairAct = &a; }
            }
            if (repairAct) orders.offer(*repairAct);
        }

        const Point home = base_position(view, f);
        auto count_build = [&](SV t) { return count_type(buildings, t); };
        const bool established = refs && factories && count_build(f.power);
        const bool oilNeed = ctx.safeLocalOils > 0 && ctx.ownedOils < 2;
        const int powerMargin = num(eco, "powerOutput") - num(eco, "powerDrain");
        const bool soviet = f.yard == "NACNST", yuri = f.yard == "YACNST";
        const SV aa = soviet ? "NAFLAK" : yuri ? "YAGGUN" : "NASAM";
        const SV outpost = soviet ? "NALASR" : yuri ? "NATBNK" : "GAPILL";
        const SV tower = soviet ? "TESLA" : yuri ? "YAPSYT" : "ATESLA";
        const bool france = ctx.france;
        const bool holdLine = ctx.enemyArmor >= 2 || ctx.invasion;
        const bool cannonPlan = france && established && (holdLine || credits >= 3400);
        const int neededPower = ctx.enemyAir > 0 && !count_build(aa) ? 65 :
            cannonPlan && !count_build("GTGCAN") ? 115 :
            holdLine && !count_build(tower) ? 95 : 20;
        const bool lowPower = powerMargin < neededPower;

        std::unordered_set<SV> queuedLanes;
        for (const auto& p : view["production"].array())
            if (num(p, "queued") >= 1 || one_of(text(p, "state"), {"ready", "paused", "queued"}))
                queuedLanes.insert(text(p, "category"));
        for (SV lane : {"building", "defense", "vehicle", "infantry", "aircraft", "naval"}) {
            if (!orders.remaining()) break;
            const Value* best = nullptr;
            int high = 0;
            for (const auto& a : actions) {
                if (text(a, "category") != lane) continue;
                const SV t = text(a, "type"), k = text(a, "kind");
                int score = 0;
                if (k == "place") {
                    const auto spacing = field.placement(a);
                    if (!spacing) continue;
                    const Point p = point(a);
                    const int d2 = dist2(home, p);
                    score = 5000 - std::min(std::abs(d2 - 55), 4000) - 2 * *spacing;
                    if (d2 < 9) score -= 1500;
                    if (shipyard(t)) score += 45 * arms.dock_placement(p);
                    if (lane == "defense") {
                        const Point anchor = t == aa ? home : ctx.line;
                        score = 5000 - 9 * dist2(p, anchor) - 3 * *spacing;
                        if (t == outpost || t == "GTGCAN" || t == tower)
                            score -= 3 * dist2(p, toward(ctx.line, ctx.frontAxis, 5.));
                    }
                    if (t == f.refinery && !board.oreCells.empty()) {
                        int nearestOre = 900;
                        for (Point ore : board.oreCells) nearestOre = std::min(nearestOre, dist2(p, ore));
                        score += std::max(0, 260 - nearestOre);
                    }
                } else if (k == "resume") {
                    if (credits >= 150) score = 95;
                } else if (k == "produce" && !queuedLanes.contains(lane)) {
                    const int combined = arms.production(a, established);
                    const auto& info = facts(t);
                    if (lane == "building") {
                        if (t == f.power && (count_build(t) == 0 || lowPower)) score = 820;
                        else if (oilNeed && !barracks && t == f.barracks) score = 810;
                        else if (t == f.refinery && refs == 0 && !ctx.oilOnly) score = 780;
                        else if (t == f.barracks && !barracks) score = 740;
                        else if (t == f.factory && factories < 1) score = 710;
                        else if (t == f.refinery && refs < 2 && !ctx.oilOnly && credits >= 2400 && frame < 15000 &&
                                 (!oilNeed || count_type(own, f.tank) >= 3)) score = 560;
                        else if (combined) {
                            score = 435 + combined + (ctx.islandSite ? 8 : 0);
                        } else if ((t == f.radar || (f.radar == "GAAIRC" && t == "AMRADR")) && !count_build(t) &&
                                   !count_build(f.radar) && !count_build("AMRADR") &&
                                   credits >= (holdLine || france ? 1550 : 2400)) score = holdLine || france ? 585 : 430;
                        else if (t == f.tech && !count_build(t) && credits >= 4300) score = 380;
                        else if (t == f.factory && factories < 3 && credits >= 5100) score = 325;
                        else if (t == f.depot && !count_build(t) && credits >= 4500) score = 250;
                    } else if (lane == "defense") {
                        const bool usefulAirCover = ctx.enemyAir > 0 && t == aa &&
                            count_build(t) < std::min(3, 1 + ctx.enemyAir / 3);
                        const bool usefulGroundCover = t == outpost && ctx.invasion && ctx.enemyInfantry > 0 &&
                            count_build(t) < 2 && (!yuri || ctx.ownGround >= 2);
                        const bool usefulTower = (!cannonPlan && t == tower && holdLine &&
                            count_build(t) < 1) || (t == "GTGCAN" && (cannonPlan || holdLine) && count_build(t) < 1);
                        const auto& defense = building_facts(t);
                        if (powerMargin + defense.power >= 0 && credits >= defense.cost + (ctx.invasion ? 0 : 400)) {
                            if (usefulAirCover) score = 545;
                            else if (usefulTower) score = 525;
                            else if (usefulGroundCover) score = 455;
                            else if (soviet && t == "NABNKR" && ctx.invasion && count_build(t) == 0 && ctx.ownGround >= 4)
                                score = 375;
                        }
                    } else if (lane == "vehicle") {
                        if (t == f.mcv && !yards && !count_type(own, t)) score = 900;
                        else if (t == f.miner && !ctx.oilOnly && refs && miners < std::min(5, refs + 1) &&
                                 (miners < 1 || credits >= 2100)) score = 530;
                        else if (t == f.aa && ctx.enemyAir && count_type(own, t) * 2 < ctx.enemyAir + 2) score = 525;
                        else if (t == "DRON" && (ctx.enemyArmor > 0 || (established && credits >= 4000)) &&
                                 count_type(own, t) < (ctx.enemyArmor >= 4 ? 2 : 1) && credits >= 750) score = 490;
                        else if (one_of(t, {"TNKD", "TTNK", "MIND", "TELE"}) && ctx.enemyArmor >= 2 &&
                                 count_type(own, t) < 3 && credits >= info.cost + 450) score = 475;
                        else if (t == "CAOS" && ctx.enemyArmor + ctx.enemyInfantry >= 5 && !count_type(own, t) &&
                                 credits >= 2100) score = 440;
                        else if (t == "MGTK" && ctx.enemyArmor >= 3 && count_type(own, t) < 3 && credits >= 2000) score = 430;
                        else if (t == f.heavy && credits >= 2650 && count_type(own, t) < 6) score = 405;
                        else if (t == f.artillery && credits >= 1950 && count_type(own, f.tank) >= 4 && count_type(own, t) < 4) score = 395;
                        else if (combined) {
                            // Persistent vehicle-lane flyers (SCHP, DISK): respect air attrition.
                            if (!(ctx.airLosses >= 3 && ctx.airLosses > ctx.airKills + 1 && !view["enemies"].array().empty()))
                                score = 385 + combined + (ctx.enemyAA == 0 ? 12 : 0);
                        } else if (t == f.tank) score = 385;
                        else if (t == f.aa) score = 100;
                    } else if (lane == "naval") {
                        if (one_of(t, {"LCRF", "SAPC", "YHVR"}) && docks > 0 && ctx.islandSite &&
                            ctx.ownFerry == 0 && !ctx.invasion && credits >= 1500) {
                            score = 420;
                        } else if (combined) {
                            int bonus = 0;
                            if (ctx.enemyAir > 0 && info.vs[3] > 0) bonus += 24;
                            if (ctx.enemyShips > 0 && info.vs[1] > 0) bonus += 18;
                            if (ctx.shoreDist > 8 && info.range >= 18.) bonus += 20;
                            else if (ctx.shoreDist > 0 && ctx.shoreDist <= 8 && t == "DEST") bonus += 18;
                            score = 390 + combined + bonus;
                        }
                    } else if (lane == "aircraft") {
                        if (combined) {
                            const bool bleeding = ctx.airLosses >= 3 && ctx.airLosses > ctx.airKills + 1 &&
                                !view["enemies"].array().empty();
                            if (!bleeding) {
                                int bonus = 0;
                                if (ctx.enemyArmor >= 2 && info.vs[1] >= 2) bonus += 20;
                                if (ctx.enemyAA == 0 && ctx.ownAir < 4) bonus += 12;
                                score = 390 + combined + bonus;
                            }
                        }
                    } else if (lane == "infantry") {
                        const int engWant = std::min(3, ctx.safeLocalOils + (ctx.islandSite && ctx.ownFerry > 0 ? 1 : 0));
                        if (is_engineer(t) && ctx.ownEngineers < engWant && credits >= 500 &&
                            (!ctx.invasion || ctx.ownedOils == 0)) {
                            score = ctx.ownedOils == 0 ? 370 : 280;
                        } else if (combined) {
                            score = 210 + combined;
                        } else if (one_of(t, {"SNIPE", "VIRUS"}) && ctx.enemyInfantry >= 3 &&
                                   count_type(own, t) < 2 && credits >= info.cost + 400) {
                            score = 255;
                        } else if (t == "DESO" && ctx.enemyInfantry >= 3 && !count_type(own, t) && credits >= 1000) {
                            score = 255;
                        } else if (one_of(t, {"YURI", "YURIPR", "SHK"}) && ctx.enemyArmor >= 2 &&
                                   count_type(own, t) < 2 && credits >= info.cost + 400) {
                            score = 245;
                        } else if ((t == "GGI" && ctx.enemyArmor >= 2 ||
                                    one_of(t, {"GGI", "FLAKT"}) && ctx.enemyAir > 0) && count_type(own, t) < 4) {
                            score = 220;
                        } else if (one_of(t, {"DOG", "ADOG", "BRUTE"}) && established && !ctx.invasion &&
                                   !count_type(own, t) && credits >= info.cost + 800) {
                            score = 185;
                        } else if (t == f.rifle && ctx.garrisonSlots > count_type(own, t) && credits >= 550) {
                            score = 190;
                        } else if (t == f.rifle && (credits > 2400 || !factories || ctx.invasion) &&
                                   count_type(own, t) < (ctx.invasion ? 10 : 6)) {
                            score = 150;
                        }
                    } else if (combined) {
                        score = 160 + combined;
                    }
                }
                if (score > high || (score == high && score > 0 && best && text(a, "id") < text(*best, "id"))) {
                    best = &a; high = score;
                }
            }
            if (best) orders.offer(*best);
        }
    }
};

class Policy {
    Tactics tactics_;
    Economy economy_;
    Deployment deployment_;
    Cleanup cleanup_;
    Veterans veterans_;
    CountryDoctrines doctrines_{Doctrine::Korea};

public:
    std::vector<std::string> step(const Value& view, const ra_arena::TerrainGrid& grid) {
        Orders orders(view, &grid);
        veterans_.plan(view, orders);
        cleanup_.plan(view, orders);
        if (doctrines_.plan(view, grid, orders)) return orders.take();
        const int capacity = orders.remaining();
        const auto& family = opening_family(view);
        const bool established = count_type(view["buildings"], family.yard) && count_type(view["buildings"], family.refinery);
        const bool tacticalFirst = established && capacity <= 5 && num(view, "tick") % 4 < 2;
        const ArmsPlan arms(view, base_position(view, family));

        std::vector<Fighter> own, foe;
        deployment_.plan(view, orders, grid);
        tactics_.observe(view, grid, deployment_, own, foe);
        tactics_.prepare_line(view, foe, base_position(view, family));

        if (tacticalFirst) {
            tactics_.plan(view, orders, std::max(1, capacity / 2), own, foe);
        }
        economy_.plan(view, orders, arms, tactics_.ctx, tactics_.board, tactics_.field);
        tactics_.field.rally_producer(view, orders);
        if (!tacticalFirst && orders.remaining() > 0) {
            tactics_.plan(view, orders, orders.remaining(), own, foe);
        }
        return orders.take();
    }
};

} // namespace stardust

int main() {
    stardust::Policy policy;
    return ra_arena::run([&](const ra_arena::Value& view, const ra_arena::TerrainGrid& grid) {
        return policy.step(view, grid);
    }, {.name = "Stardust", .version = "0.1.0", .binary_map_knowledge = true});
}
