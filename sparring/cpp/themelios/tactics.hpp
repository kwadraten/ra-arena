#ifndef RA_THEMELIOS_TACTICS_HPP
#define RA_THEMELIOS_TACTICS_HPP

#include "ra_deployment.hpp"
#include "specialists.hpp"

#include <array>
#include <cmath>
#include <cstdint>
#include <type_traits>
#include <optional>
#include <unordered_map>

namespace themelios {
struct Tactics {
    MacroHints prepare_hints(const ra_arena::Value& view, const ra_sparring::ArmsPlan& arms);
    void plan(const ra_arena::Value& view, ra_sparring::Orders& orders, ra_sparring::Field& field,
              const ra_sparring::Deployment* deployment = nullptr);

private:
    using Value = ra_arena::Value;
    using Orders = ra_sparring::Orders;
    using Point = ra_sparring::Point;
    using SV = ra_sparring::SV;
    using Facts = std::remove_cvref_t<decltype(ra_sparring::facts(SV{}))>;
    enum Class { inf, arm, bld, air };
    enum class Phase { muster, engage, withdraw };
    static constexpr int never = -1000000;
    using Site = KnownSite;
    struct Recent {
        int at = never;
        int tag = 0;
        ra_sparring::TargetLock target;
        Point last{}, goal{}, failed{-1, -1};
        int stalled = 0, retry = never;
        bool moving = false;
    };
    struct Mission {
        std::string owner;
        Point at{};
        Phase phase = Phase::muster;
        int until = never;
        double peak = 0;
        double closest = 1e9;
        int gatherDeadline = never;
    } mission_;
    std::unordered_map<int, Site> sites_;
    std::unordered_map<std::string, int> retry_;
    std::unordered_map<std::string, Recent> recent_;
    std::unordered_map<int, int> siteRetry_;
    int lastFrame_ = never, airUntil_ = never;
    bool started_ = false;
    Aerospace aerospace_;
    Specialists specialists_;

    struct Actor {
        const Value* row;
        SV id, type, owner, category;
        Point at;
        Facts f;
        Class cls;
        int hp;
        double power;
    };
    struct Bid {
        std::size_t actor;
        double score;
        Point goal;
        int tag;
        bool march = false;
        const Value* action = nullptr;
        const Value* target = nullptr;
    };
    struct Shot { std::size_t enemy; const Value* action; double score, damage; };
    struct Turn;

    static bool valid(Point p) { return p.x >= 0 && p.x < 512 && p.y >= 0 && p.y < 512; }
    static int cell(Point p) { return p.y * 512 + p.x; }
    static double dist(Point a, Point b) { return std::sqrt(ra_sparring::dist2(a, b)); }
    static Point offset(Point to, Point from, double amount) {
        const auto d = dist(to, from);
        if (d < 0.1) return to;
        return {std::clamp(static_cast<int>(std::lround(to.x + (from.x - to.x) * amount / d)), 0, 511),
                std::clamp(static_cast<int>(std::lround(to.y + (from.y - to.y) * amount / d)), 0, 511)};
    }
    static Class targetClass(SV type, SV category);
    static bool yard(SV type);
    static bool producer(SV type);
    static double asset(SV type, Class cls, const Facts& f);
    static double effect(const Actor& a, Class cls) {
        return ra_sparring::text(*a.row, "mode") == "repair" ? 0.0 : static_cast<double>(a.f.vs[cls]);
    }
    static bool combat(const Actor& a);
    static Actor actor(const Value& row);

};

inline Tactics::Class Tactics::targetClass(SV type, SV category) {
    using ra_sparring::one_of;
    if (category == "aircraft" || one_of(type, {"ORCA", "BEAG", "JUMPJET", "COSMO", "DISK", "ZEP", "SCHP", "SHAD", "HIND"})) return air;
    if (category == "infantry") return inf;
    if (category == "building" || category == "defense") return bld;
    return arm;
}
inline bool Tactics::yard(SV t) { return ra_sparring::one_of(t, {"GACNST", "NACNST", "YACNST"}); }
inline bool Tactics::producer(SV t) {
    return ra_sparring::one_of(t, {"GAWEAP", "NAWEAP", "YAWEAP", "GAPILE", "NAHAND", "YABRCK",
                                  "GAAIRC", "AMRADR", "GAYARD", "NAYARD", "YAYARD"});
}
inline double Tactics::asset(SV t, Class cls, const Facts& f) {
    using ra_sparring::one_of;
    if (yard(t)) return 51;
    if (producer(t)) return one_of(t, {"GAWEAP", "NAWEAP", "YAWEAP"}) ? 39 : 26;
    if (one_of(t, {"GATECH", "NATECH", "YATECH", "GAGAP"})) return 28;
    if (one_of(t, {"YURI", "YURIPR", "MIND", "SREF", "ZEP", "DISK", "DTRUCK", "V3"})) return 32;
    if (f.role == "miner" || f.role == "mcv") return 25;
    return std::clamp(static_cast<double>(f.cost) / 85, 8.0, cls == bld ? 23.0 : 24.0);
}
inline bool Tactics::combat(const Actor& a) {
    if (ra_sparring::one_of(a.f.role, {"miner", "mcv", "agent", "economy", "spy", "medic"})) return false;
    return std::max({effect(a, inf), effect(a, arm), effect(a, bld), effect(a, air)}) > 0;
}
inline Tactics::Actor Tactics::actor(const Value& row) {
    using namespace ra_sparring;
    const auto type = text(row, "type"), category = text(row, "category");
    const auto cls = targetClass(type, category);
    const auto& info = cls == bld ? building_facts(type) : facts(type);
    Actor a{&row, text(row, "id"), type, text(row, "owner"), category, point(row), info, cls,
            std::clamp(num(row, "health", 100), 0, 100), 0};
    const auto best = std::max({effect(a, inf), effect(a, arm), effect(a, bld), effect(a, air)});
    if (best > 0) {
        double base = std::clamp(static_cast<double>(a.f.cost) / 550, .3, 3.6);
        if (cls == bld) base = 1.2 + .09 * a.f.range;
        else if (a.f.role == "miner") base = .35;
        else if (a.f.role == "flanker") base = .45;
        else if (a.f.role == "aa") base *= .8;
        a.power = base * (.30 + .007 * a.hp);
    }
    return a;
}

struct Tactics::Turn {
    Tactics& m;
    const Value& view;
    Orders& orders;
    ra_sparring::Field& field;
    const ra_sparring::Deployment* deployment = nullptr;
    int frame;
    Point home, rally, centroid;
    ra_sparring::Waterways water;
    std::vector<Actor> own, defenders, enemy, neutral;
    std::vector<std::size_t> army, miners;
    std::unordered_map<SV, std::size_t> ownIndex, enemyIndex, neutralIndex;
    std::unordered_map<SV, bool> defeated;
    std::unordered_map<int, int> terrain;
    std::unordered_map<SV, int> enemyBldgCounts;
    int totalPowerPlants = 0, totalPoweredDefenses = 0;
    std::vector<std::vector<const Value*>> actions;
    std::array<std::vector<std::size_t>, 4> raids;
    std::vector<const Actor*> protectedAssets;
    std::vector<Point> desoZones;
    std::vector<bool> stationed, firing;
    std::vector<double> enemyValue;
    std::vector<Bid> bids;
    bool crisis = false, lastStand = false, cleanup = false;
    double armyPower = 0, homePower = 0;
    int homeContacts = 0;

    Turn(Tactics& memory, const Value& v, Orders& o, ra_sparring::Field& board,
         const ra_sparring::Deployment* dep = nullptr)
        : m(memory), view(v), orders(o), field(board), deployment(dep),
          frame(ra_sparring::num(v, "frame", ra_sparring::num(v, "tick"))),
          home(ra_sparring::rally(v)), rally(home), centroid(home), water(v["terrain"]) {}

    void observe();
    void assessPerimeter();
    void layerSpecialists();
    void dispatchPerimeter();
    void front();
    void objectives();
    void dispatch();
    void fire();
    void emit();
    void search(bool late);
    bool nearDesoZone(Point p, int radius2 = 110) const {
        return std::any_of(desoZones.begin(), desoZones.end(), [&](Point z) {
            return ra_sparring::dist2(p, z) <= radius2;
        });
    }
    Recent& recent(const Actor& a) { return m.recent_.at(std::string(a.id)); }
    bool ready(const Actor& a, int tag, int cooldown) const;
    bool emitMove(const Actor& a, const Bid& bid);
    Point cover(Point at) const;
    double threat(Point at, Class cls, double buffer) const;
};

inline void Tactics::Turn::observe() {
    using namespace ra_sparring;
    if (!m.started_ || frame < m.lastFrame_) {
        m.started_ = true;
        m.sites_.clear(); m.retry_.clear(); m.recent_.clear(); m.mission_ = {};
        m.siteRetry_.clear();
        m.airUntil_ = never;
        m.aerospace_ = Aerospace{};
        m.specialists_ = Specialists{};
    }
    m.lastFrame_ = frame;
    std::erase_if(m.siteRetry_, [&](const auto& row) { return frame >= row.second; });
    std::erase_if(m.retry_, [&](const auto& row) { return frame >= row.second; });
    const auto collect = [](const Value& rows, std::vector<Actor>& out) {
        for (const auto& row : rows.array()) {
            auto a = actor(row);
            if (!a.id.empty() && valid(a.at)) out.push_back(a);
        }
    };
    collect(view["units"], own); collect(view["buildings"], defenders);
    collect(view["enemies"], enemy); collect(view["neutralBuildings"], neutral);
    for (const auto& p : view["players"].array()) {
        if (const auto name = text(p, "name"); !name.empty()) defeated.emplace(name, p["defeated"].boolean());
    }
    const auto isDefeated = [&](SV owner) {
        const auto i = defeated.find(owner);
        return i != defeated.end() && i->second;
    };
    std::erase_if(enemy, [&](const Actor& a) { return isDefeated(a.owner); });
    const auto& family = opening_family(view);
    const Actor* anchor = nullptr;
    for (const auto& a : defenders) {
        if (!anchor || a.type == family.yard || (!yard(anchor->type) && (yard(a.type) || producer(a.type)))) anchor = &a;
        if (a.type == family.yard) break;
    }
    const bool hasYard = anchor && yard(anchor->type);
    const auto mcv = std::find_if(own.begin(), own.end(), [](const Actor& a) { return a.f.role == "mcv"; });
    lastStand = !hasYard && mcv == own.end() &&
        std::none_of(defenders.begin(), defenders.end(), [](const Actor& a) { return producer(a.type); });
    if (anchor) home = anchor->at;
    else if (mcv != own.end()) home = mcv->at;
    else if (!own.empty()) home = own.front().at;
    actions.resize(own.size()); stationed.resize(own.size()); firing.resize(own.size());
    std::int64_t x = 0, y = 0;
    for (std::size_t i = 0; i < own.size(); ++i) {
        auto& a = own[i]; ownIndex.emplace(a.id, i);
        if (const auto gf = m.specialists_.gunner_override(a.id)) {
            a.f.range = gf->range;
            a.f.vs = gf->vs;
        }
        if (a.f.role == "miner") miners.push_back(i);
        if (combat(a) && a.cls != air && a.category != "naval" && !field.inside_producer(a.at)) {
            army.push_back(i); x += a.at.x; y += a.at.y; armyPower += a.power;
        }
        auto& r = m.recent_[std::string(a.id)];
        r.stalled = r.moving && r.last == a.at ? r.stalled + 1 : 0;
        r.last = a.at;
        if (r.stalled >= 16) {
            r.failed = r.goal;
            r.retry = frame + 1500;
            r.stalled = 0;
            r.moving = false;
            r.target = {};
        }
    }
    std::erase_if(m.recent_, [&](const auto& row) { return !ownIndex.contains(row.first); });
    centroid = army.empty() ? home : Point{static_cast<int>(x / army.size()), static_cast<int>(y / army.size())};
    for (std::size_t i = 0; i < neutral.size(); ++i) neutralIndex.emplace(neutral[i].id, i);
    for (const auto& a : view["actions"].array()) {
        const auto it = ownIndex.find(text(a, "unit"));
        if (it != ownIndex.end()) actions[it->second].push_back(&a);
    }
    for (const auto& tile : view["terrain"].array()) {
        const Point p = point(tile);
        if (!valid(p)) continue;
        terrain.emplace(cell(p), num(tile, "kind"));
    }
    std::unordered_set<int> liveBuildings;
    for (std::size_t i = 0; i < enemy.size(); ++i) {
        const auto& e = enemy[i]; enemyIndex.emplace(e.id, i);
        if (e.cls == bld) {
            liveBuildings.insert(cell(e.at));
            m.sites_.insert_or_assign(cell(e.at), Site{std::string(e.owner), std::string(e.type), e.at, frame});
        }
        if (e.cls == air && e.power > 0) m.airUntil_ = frame + 240;
    }
    for (const auto& a : defenders) m.sites_.erase(cell(a.at));
    for (const auto& a : neutral) m.sites_.erase(cell(a.at));
    std::erase_if(m.sites_, [&](const auto& row) {
        return !liveBuildings.contains(row.first) && terrain.contains(row.first);
    });
    struct Infrastructure { int power = 0, poweredDefenses = 0; std::unordered_map<SV, int> byType; };
    std::unordered_map<SV, Infrastructure> infrastructure;
    for (const auto& [key, s] : m.sites_) {
        (void)key;
        if (frame - s.seen > 2400) continue;
        const auto& bFacts = building_facts(s.type);
        if (bFacts.role == "power") ++totalPowerPlants;
        if (bFacts.role == "defense" && bFacts.powered) ++totalPoweredDefenses;
        ++enemyBldgCounts[s.type];
        if (s.owner.empty()) continue;
        auto& entry = infrastructure[s.owner];
        if (bFacts.role == "power") ++entry.power;
        if (bFacts.role == "defense" && bFacts.powered) ++entry.poweredDefenses;
        ++entry.byType[s.type];
    }
    for (const auto& e : enemy) {
        double value = asset(e.type, e.cls, e.f);
        if (e.cls == bld) if (const auto i = infrastructure.find(e.owner); i != infrastructure.end()) {
            const auto& entry = i->second;
            if (e.f.role == "power" && entry.power <= 3 && entry.poweredDefenses >= 2)
                value = 43 + 3 * std::min(5, entry.poweredDefenses) - 2 * entry.power;
            else if (producer(e.type)) {
                if (const auto count = entry.byType.find(e.type); count != entry.byType.end() && count->second == 1) value += 12;
            }
        }
        enemyValue.push_back(value);
    }
}

inline double Tactics::Turn::threat(Point at, Class cls, double buffer) const {
    double result = 0;
    for (const auto& e : enemy) {
        const auto eff = effect(e, cls);
        if (e.power <= 0 || eff <= 0) continue;
        const auto reach = std::max(1., static_cast<double>(e.f.range)) + buffer;
        if (ra_sparring::dist2(at, e.at) <= reach * reach) result += e.power * (.4 + .45 * eff);
    }
    return result;
}

inline Tactics::Point Tactics::Turn::cover(Point at) const {
    using namespace ra_sparring;
    const Actor* best = nullptr;
    double bestRank = 1e9;
    const bool low = num(view["economy"], "powerOutput") < num(view["economy"], "powerDrain");
    for (const auto& a : defenders) {
        if (dist(home, a.at) > 24 || std::max(effect(a, arm), effect(a, inf)) <= 0) continue;
        if (low && !one_of(a.type, {"GAPILL", "NALASR", "YAGGUN"})) continue;
        const double d = dist(a.at, at);
        if (d >= 18.0) continue;
        const double rank = d - (a.type == "GTGCAN" ? 5.5 : 0.0);
        if (rank < bestRank) { bestRank = rank; best = &a; }
    }
    return best ? offset(best->at, home, best->type == "GTGCAN" ? 4.0 : 3.0) : home;
}

inline void Tactics::Turn::layerSpecialists() {
    using namespace ra_sparring;
    desoZones.clear();
    for (const auto& a : own) {
        if (a.type == "DESO" && deployment && deployment->stationed(a.id)) {
            desoZones.push_back(a.at);
        }
    }

    Point frontAxis = m.mission_.until != never ? m.mission_.at : rally;
    double nearestEnemy = 1e9;
    for (const auto& [_, s] : m.sites_) {
        const double d = dist(home, s.at);
        if (d < nearestEnemy) { nearestEnemy = d; frontAxis = s.at; }
    }
    for (const auto& e : enemy) {
        if (e.cls == air) continue;
        const double d = dist(home, e.at);
        if (d < nearestEnemy) { nearestEnemy = d; frontAxis = e.at; }
    }

    std::vector<Point> necks = field.necks(home, 26);
    std::stable_sort(necks.begin(), necks.end(), [&](Point a, Point b) {
        double ra = dist(a, frontAxis), rb = dist(b, frontAxis);
        for (int c : {inf, arm}) for (auto idx : raids[c]) {
            ra = std::min(ra, dist(a, enemy[idx].at) * 0.7);
            rb = std::min(rb, dist(b, enemy[idx].at) * 0.7);
        }
        return ra < rb;
    });

    // 1. Desolator narrow-route placement and spacing (shared Deployment handles toggling).
    // Deployment marks DESO unsafe if any friendly infantry (including another DESO), miner, or MCV
    // is within dist2 <= 100, so every DESO post stays > 10.5 cells clear of other DESOs and miners.
    std::vector<std::size_t> desos;
    for (auto i : army) {
        const auto& a = own[i];
        if (a.type != "DESO" || stationed[i] || orders.busy(a.id)) continue;
        if (deployment && deployment->stationed(a.id)) continue;
        desos.push_back(i);
    }
    std::sort(desos.begin(), desos.end(), [&](auto a, auto b) { return own[a].id < own[b].id; });

    auto score_deso_cell = [&](Point p, Point anchor, SV selfId) -> double {
        if (!field.visible(p) || !field.pass(p, Travel::Land)) return -1e9;
        if (nearDesoZone(p, 115)) return -1e9;
        double sc = 50.0 - dist(p, anchor) * 5.0;
        const int w = field.width_at(p);
        if (w >= 1 && w <= 3) sc += 24.0;
        else if (w == 4) sc += 10.0;
        if (field.screened(p, frontAxis)) sc += 10.0;
        bool nearEco = false, nearInf = false;
        for (const auto& ally : own) {
            if (ally.id == selfId) continue;
            const int d2 = dist2(p, ally.at);
            if (d2 > 105) continue;
            if (one_of(ally.f.role, {"miner", "mcv"})) nearEco = true;
            else if (ally.cls == inf) nearInf = true;
        }
        sc += nearEco ? -65.0 : 32.0;
        sc += nearInf ? -22.0 : 16.0;
        sc -= field.hazard(p, Travel::Land) * 0.2;
        sc -= threat(p, inf, 1.0) * 16.0;
        return sc;
    };

    const bool engaging = m.mission_.phase == Phase::engage && m.mission_.until != never && !crisis;
    int flankIdx = 0;
    for (auto i : desos) {
        const auto& a = own[i];
        if (a.hp <= 35 && dist(a.at, home) > 9 && threat(a.at, a.cls, 2.0) > 0.1 && !lastStand) {
            stationed[i] = true;
            bids.push_back({i, 138.0 + (35 - a.hp) * 0.35, cover(a.at), 200});
            continue;
        }
        std::optional<Point> chosen;
        double bestScore = -1e8;
        // Prefer distinct uncovered narrow necks near home first.
        for (Point neck : necks) {
            if (nearDesoZone(neck, 100)) continue;
            for (int push = 0; push <= 3; push += 3) {
                const Point center = push == 0 ? neck : offset(neck, frontAxis, static_cast<double>(push));
                for (int dy = -3; dy <= 3; ++dy) for (int dx = -3; dx <= 3; ++dx) {
                    const Point cand{center.x + dx, center.y + dy};
                    if (cand != a.at && field.occupied(cand)) continue;
                    const double sc = score_deso_cell(cand, neck, a.id);
                    if (sc > bestScore) { bestScore = sc; chosen = cand; }
                }
            }
        }
        // Open map or extra DESO: take a spaced flank/outer screen clear of friendly infantry.
        if (!chosen) {
            const Point base = engaging ? centroid : home;
            const double dx = static_cast<double>(frontAxis.x - base.x);
            const double dy = static_cast<double>(frontAxis.y - base.y);
            const double len = std::max(1.0, std::hypot(dx, dy));
            const int side = (flankIdx++ % 2 == 0) ? 1 : -1;
            const Point anchor{
                std::clamp(static_cast<int>(std::lround(base.x + (dx / len) * 12.0 - (dy / len) * 6.0 * side)), 1, 510),
                std::clamp(static_cast<int>(std::lround(base.y + (dy / len) * 12.0 + (dx / len) * 6.0 * side)), 1, 510)};
            for (int dyOff = -4; dyOff <= 4; ++dyOff) for (int dxOff = -4; dxOff <= 4; ++dxOff) {
                const Point cand{anchor.x + dxOff, anchor.y + dyOff};
                if (cand != a.at && field.occupied(cand)) continue;
                const double sc = score_deso_cell(cand, anchor, a.id);
                if (sc > bestScore) { bestScore = sc; chosen = cand; }
            }
        }
        if (!chosen) continue;
        stationed[i] = true;
        desoZones.push_back(*chosen);
        if (dist(a.at, *chosen) > 2.0) {
            bids.push_back({i, crisis ? 104.0 : 88.0, *chosen, 260, false});
        }
    }

    // 2. France GTGCAN forward GGI screen (shared Deployment handles GGI deploy/retract).
    if (!crisis) {
        std::vector<Point> cannons;
        for (const auto& d : defenders) if (d.type == "GTGCAN") cannons.push_back(d.at);
        if (!cannons.empty()) {
            std::vector<std::size_t> ggis;
            for (auto i : army) {
                const auto& a = own[i];
                if (a.type != "GGI" || stationed[i] || orders.busy(a.id)) continue;
                if (deployment && deployment->stationed(a.id)) continue;
                ggis.push_back(i);
            }
            std::sort(ggis.begin(), ggis.end(), [&](auto a, auto b) { return own[a].id < own[b].id; });
            const std::size_t screenCap = std::min<std::size_t>({std::size_t{2}, cannons.size(), ggis.size()});
            for (std::size_t k = 0; k < screenCap; ++k) {
                const auto i = ggis[k];
                const auto& a = own[i];
                const Point cPos = cannons[k % cannons.size()];
                const Point aim = !necks.empty() ? necks.front() : frontAxis;
                const Point nominal = offset(cPos, aim, 3.5);
                const Point post = field.open_post(nominal, cPos);
                if (nearDesoZone(post, 110)) continue;
                stationed[i] = true;
                if (dist(a.at, post) > 2.5) {
                    bids.push_back({i, 74.0, post, 260, true});
                }
            }
        }
    }
}

inline void Tactics::Turn::assessPerimeter() {
    using namespace ra_sparring;
    for (const auto& a : defenders) if (dist(home, a.at) <= 20 && (yard(a.type) || producer(a.type) || a.f.role == "refinery")) protectedAssets.push_back(&a);
    for (auto i : miners) protectedAssets.push_back(&own[i]);
    for (std::size_t i = 0; i < enemy.size(); ++i) {
        const auto& e = enemy[i];
        const auto d = dist(home, e.at);
        const bool intruder = e.f.role == "agent" && d <= 11;
        if ((!combat(e) || e.power <= 0) && !intruder) continue;
        bool raid = d <= (e.cls == bld ? e.f.range + 5.0 : 15.0);
        bool direct = d <= 10 && (effect(e, bld) > 0 || intruder);
        for (const auto* asset : protectedAssets) {
            const auto ad = dist(asset->at, e.at);
            const bool capture = intruder && asset->cls == bld;
            if (!capture && effect(e, asset->cls) <= 0) continue;
            raid |= ad <= std::max(8., e.f.range + 4.0);
            direct |= ad <= std::max(4., e.f.range + 1.5) && (asset->hp <= 65 || yard(asset->type) || capture);
        }
        if (raid) { raids[e.cls].push_back(i); homePower += e.power; ++homeContacts; }
        crisis |= raid && direct;
    }
    crisis |= homePower >= 3.3 || homeContacts >= 3;
}

inline void Tactics::Turn::dispatchPerimeter() {
    using namespace ra_sparring;
    if (!homeContacts && frame >= m.airUntil_) return;
    for (int c : {air, arm, bld, inf}) {
        if (raids[c].empty() && (c != air || frame >= m.airUntil_)) continue;
        std::size_t lead = enemy.size();
        double urgency = -1e9;
        for (auto i : raids[c]) {
            const auto& e = enemy[i];
            double u = 6 * e.power - dist(home, e.at) + (100 - e.hp) * .08;
            for (const auto* a : protectedAssets) {
                if (effect(e, a->cls) > 0 || e.f.role == "agent")
                    u = std::max(u, 6 * e.power + (yard(a->type) ? 6 : 0) - dist(a->at, e.at));
            }
            if (u > urgency) { urgency = u; lead = i; }
        }
        const Actor* target = lead < enemy.size() ? &enemy[lead] : nullptr;
        Point outerPost = home;
        if (target && c != air && !crisis) {
            const double gap = dist(home, target->at);
            for (int d = static_cast<int>(std::min(17., gap - 1.)); d >= 5; --d) {
                const Point mouth = offset(home, target->at, d);
                const int width = field.width_at(mouth);
                if (width == 0 || width > 3 || !field.pass(mouth, Travel::Land)) continue;
                const Point inside = offset(mouth, home, 3.);
                const Point post = field.open_post(inside, home);
                if (field.clearance(post) == 4 && dist(home, post) < d && dist(post, mouth) <= 5.) {
                    outerPost = post;
                    break;
                }
            }
        }
        const int count = target ? std::min(crisis ? 10 : 4, 1 + static_cast<int>(raids[c].size()) + (crisis ? 2 : 0)) : 1;
        for (int n = 0; n < count; ++n) {
            std::size_t best = own.size();
            double high = -1e9;
            for (auto i : army) {
                const auto& a = own[i];
                if (stationed[i] || orders.busy(a.id) || effect(a, static_cast<Class>(c)) <= 0) continue;
                if (target && a.category == "naval" && target->cls != air && target->category != "naval" && target->cls != bld) continue;
                const double rank = 9 * effect(a, static_cast<Class>(c)) + .7 * a.f.range + a.hp * .05
                                  - dist(a.at, target ? target->at : home);
                if (rank > high) { high = rank; best = i; }
            }
            if (best == own.size()) break;
            stationed[best] = true;
            const auto& a = own[best];
            Point goal = home;
            if (target) {
                goal = offset(target->at, home, std::max(1., a.f.range - 1.0));
                if (c != air && !crisis) {
                    const auto behind = outerPost != home ? outerPost : cover(target->at);
                    if (behind != home && dist(behind, target->at) <= a.f.range + 2.5) goal = behind;
                    if (a.cls == inf && a.type != "DESO" && nearDesoZone(goal, 105)) goal = cover(home);
                }
            }
            if (dist(a.at, goal) > 3 && (!target || dist(a.at, target->at) > a.f.range + .5))
                bids.push_back({best, target ? (crisis ? 110. : 86.) + high * .25 : 47., goal, 100 + c, true});
        }
    }
}

inline void Tactics::Turn::front() {
    auto& mission = m.mission_;
    struct Candidate { SV owner; Point at; double score; bool visible; bool mobile; };
    std::optional<Candidate> best, active;
    const auto consider = [&](SV owner, SV type, Point at, bool visible, bool mobile, double freshness) {
        const auto key = std::string(owner);
        if ((!owner.empty() && m.retry_.contains(key)) || m.siteRetry_.contains(cell(at))) return;
        double local = 0, regionalAssets = 0;
        for (const auto& e : enemy) {
            const auto d = ra_sparring::dist2(at, e.at);
            if (d <= 196 && combat(e)) local += e.power;
            if (d <= 324 && e.cls == bld && (owner.empty() || owner == e.owner)) regionalAssets += producer(e.type) ? 2 : 1;
        }
        const double score = (mobile ? -12. : yard(type) ? 27. : producer(type) ? 22. : 13.) + freshness
            + std::min(16., regionalAssets * 2) - dist(centroid, at) * .55 - local * 2.1
            - (mission.phase == Phase::engage && ra_sparring::dist2(mission.at, at) < 100 ? -11. : 0.);
        const Candidate c{owner, at, score, visible, mobile};
        const auto better = [&](const std::optional<Candidate>& other) {
            return !other || score > other->score || (score == other->score && cell(at) < cell(other->at));
        };
        if (better(best)) best = c;
        const bool matches = !mission.owner.empty() ? owner == mission.owner : ra_sparring::dist2(at, mission.at) <= 324;
        if (mission.until != never && matches && better(active)) active = c;
    };
    cleanup = frame >= 6500 && !crisis && std::none_of(enemy.begin(), enemy.end(), [](const Actor& a) {
        return a.cls != bld && combat(a);
    });
    if (mission.phase == Phase::engage && mission.until != never && cleanup) {
        const double gap = dist(centroid, mission.at);
        if (gap + 2.0 < mission.closest) {
            mission.closest = gap;
            mission.until = std::max(mission.until, frame + 1800);
        }
    }
    if (mission.until != never && frame >= mission.until) {
        if (cleanup) m.siteRetry_.insert_or_assign(cell(mission.at), frame + 1100);
        else if (!mission.owner.empty()) m.retry_.insert_or_assign(mission.owner, frame + 480);
        mission = {};
    }
    for (const auto& row : m.sites_) {
        const auto& s = row.second;
        consider(s.owner, s.type, s.at, s.seen == frame, false, 11. - std::min(10., (frame - s.seen) / 240.));
    }
    if (m.sites_.empty() || mission.phase == Phase::engage) {
        for (const auto& e : enemy) if (e.cls != bld) consider(e.owner, e.type, e.at, true, true, 9.);
    }
    if (mission.until != never && !active) mission = {};
    if (mission.until == never && best) {
        mission = {std::string(best->owner), best->at, Phase::muster, frame + 3800, 0};
        active = best;
    }
    if (!active) return;
    const double readyPower = std::max(0., armyPower - [&] {
        double power = 0;
        for (auto i : army) if (stationed[i]) power += own[i].power;
        return power;
    }());
    double capable = 0, enemyPower = 0;
    std::array<bool, 4> classes{};
    if (!active->mobile) classes[bld] = true;
    for (const auto& e : enemy) if (dist(active->at, e.at) <= 14) {
        classes[e.cls] = true;
        if (combat(e)) enemyPower += e.power * (cleanup && e.cls == bld ? .25 : 1.);
    }
    for (auto i : army) if (!stationed[i]) {
        for (auto c : {inf, arm, bld, air}) if (classes[c] && effect(own[i], c) > 0) { capable += own[i].power; break; }
    }
    const Point old = mission.at;
    mission.at = active->at;
    if (old != mission.at) mission.closest = dist(centroid, mission.at);
    if (mission.phase == Phase::engage && (crisis || (!cleanup && (readyPower < mission.peak * .52 || capable < enemyPower * .70))) && !lastStand) {
        mission.phase = Phase::withdraw;
        mission.until = frame + 360;
    } else if (mission.phase == Phase::engage) {
        mission.peak = std::max(mission.peak, readyPower);
        if (active->visible && old != mission.at && !m.sites_.contains(cell(old)) && terrain.contains(cell(old))) mission.until = frame + 2800;
    } else if (mission.phase == Phase::muster && !crisis &&
               (lastStand || (capable >= (cleanup ? 0.3 : 3.2) && capable >= enemyPower * (cleanup ? .95 : 1.28)))) {
        const auto staged = std::count_if(army.begin(), army.end(), [&](std::size_t i) {
            return !stationed[i] && dist(own[i].at, centroid) <= 9.;
        });
        if (!cleanup && !lastStand && staged * 3 < static_cast<std::ptrdiff_t>(army.size()) * 2) {
            if (mission.gatherDeadline == never) mission.gatherDeadline = frame + 240;
            if (frame < mission.gatherDeadline) return;
        }
        mission.phase = Phase::engage;
        mission.peak = readyPower;
        mission.closest = dist(centroid, mission.at);
        mission.until = frame + 2800;
    }
}

inline void Tactics::Turn::objectives() {
    using namespace ra_sparring;
    if (crisis || army.size() < 5) return;
    // A small infantry escort may hold a threatened oil/airport or an owned
    // forward barracks. Never feed an independent armor army into that post.
    int posts = 0;
    for (const auto& post : defenders) {
        if (posts >= 2 || dist(home, post.at) <= 14 ||
            !one_of(post.type, {"CAOILD", "CAAIRP", "GAPILE", "NAHAND", "YABRCK"})) continue;
        if (nearDesoZone(post.at, 110)) continue;
        const auto risk = threat(post.at, inf, 7);
        if (risk < .1 || risk > 3.5) continue;
        std::size_t best = own.size();
        double high = -1e9;
        for (auto i : army) {
            const auto& a = own[i];
            if (stationed[i] || a.cls != inf || a.f.role == "flanker" || orders.busy(a.id)) continue;
            const auto score = 2 * std::max(effect(a, arm), effect(a, inf)) - dist(a.at, post.at);
            if (score > high) { high = score; best = i; }
        }
        if (best == own.size()) continue;
        stationed[best] = true;
        ++posts;
        if (dist(own[best].at, post.at) > 5) bids.push_back({best, 67, offset(post.at, home, 3), 250, true});
    }
}

inline void Tactics::Turn::dispatch() {
    using namespace ra_sparring;
    const auto& mission = m.mission_;
    const bool engage = mission.phase == Phase::engage && mission.until != never && !crisis;
    const Point focus = mission.until != never ? mission.at : rally;
    Point staging = offset(home, focus, homeContacts ? 6. : 11.);
    if (const auto& necks = field.necks(home, 24); !necks.empty()) {
        Point bestNeck = necks.front();
        double bestD = dist(bestNeck, focus);
        for (Point n : necks) if (const double d = dist(n, focus); d < bestD) { bestD = d; bestNeck = n; }
        staging = offset(bestNeck, home, 4.5);
    }
    std::vector<std::size_t> column = army;
    std::sort(column.begin(), column.end(), [&](auto a, auto b) { return own[a].id < own[b].id; });
    std::vector<Point> posts;
    int frontSlot = 0, rearSlot = 0;
    for (auto i : column) {
        const auto& a = own[i];
        const bool support = one_of(a.f.role, {"artillery", "aa"});
        const int slot = support ? rearSlot++ : frontSlot++;
        if (orders.busy(a.id) || stationed[i] || a.category == "naval") continue;
        const auto damageRisk = threat(a.at, a.cls, 2);
        if (a.hp <= 35 && dist(a.at, home) > 9 && damageRisk > .1 && !lastStand && (!crisis || a.f.cost >= 650)) {
            bids.push_back({i, 138 + (35 - a.hp) * .35, cover(a.at), 200});
            continue;
        }
        if (crisis || mission.phase == Phase::withdraw) {
            const auto goal = cover(a.at);
            if (dist(a.at, goal) > 7) bids.push_back({i, crisis ? 83. : 99., goal, 201, crisis});
            continue;
        }
        if (!engage) {
            Point post = field.formation_post(staging, focus, a.at, slot, support ? 5 : 0, posts);
            if (a.cls == inf && a.type != "DESO" && nearDesoZone(post, 110)) {
                post = field.open_post(offset(home, post, std::max(3.0, dist(home, post) - 6.0)), home);
            }
            if (mission.until != never && (dist(a.at, post) > 2 || field.clearance(a.at) < 3))
                bids.push_back({i, 31. + std::min(12., dist(a.at, post) * .3), post, 202, true});
            continue;
        }
        const Actor* target = nullptr;
        double high = -1e9;
        for (std::size_t j = 0; j < enemy.size(); ++j) {
            const auto& e = enemy[j];
            if (effect(a, e.cls) <= 0 || dist(mission.at, e.at) > 18 ||
                (!mission.owner.empty() && mission.owner != e.owner && dist(a.at, e.at) > 8)) continue;
            const auto score = enemyValue[j] + effect(a, e.cls) * 6 - dist(a.at, e.at) * 1.1
                + (recent(a).target.matches(*e.row) ? 22. : 0.) + (100 - e.hp) * .20 + (combat(e) && dist(centroid, e.at) < 13 ? 7. : 0.);
            if (score > high) { high = score; target = &e; }
        }
        // An AA specialist cannot make progress on a ground-only objective.
        if (!target && effect(a, bld) <= 0 && effect(a, arm) <= 0 && effect(a, inf) <= 0) continue;
        Point goal = target ? offset(target->at, a.at, std::max(1., a.f.range - .8)) : mission.at;
        if (target && dist(a.at, target->at) <= a.f.range + .3) continue;
        if (target && dist(centroid, target->at) < 15 && damageRisk < .1 && army.size() >= 3) {
            const Point line = offset(target->at, centroid, std::max(3., a.f.range - 1.));
            goal = field.formation_post(line, target->at, a.at, slot, support ? 2 : 0, posts);
        }
        const auto& r = recent(a);
        if (frame < r.retry && dist(r.failed, goal) < 8) continue;
        const auto distance = dist(a.at, goal);
        if (distance > 2.0) bids.push_back({i, 54 + std::min(20., distance * .26) + (a.f.role == "artillery" ? 4 : 0),
                                           goal, 203, true, nullptr, target ? target->row : nullptr});
    }
    if (!crisis && homeContacts == 0) search(frame >= 6500 && (!engage || cleanup));
}

inline bool Tactics::Turn::ready(const Actor& a, int tag, int cooldown) const {
    const auto& r = m.recent_.at(std::string(a.id));
    return frame - r.at >= (r.tag == tag ? cooldown : std::min(75, cooldown));
}

inline void Tactics::Turn::fire() {
    using namespace ra_sparring;
    std::vector<std::vector<Shot>> shots(own.size());
    std::vector<std::size_t> shooters;
    std::vector<double> allocated(enemy.size(), 0), support(enemy.size(), 0);
    std::vector<bool> isRaid(enemy.size());
    for (const auto& group : raids) for (auto i : group) isRaid[i] = true;
    for (auto i : army) {
        const auto& a = own[i];
        if (orders.busy(a.id) || (a.hp <= 35 && !lastStand && dist(home, a.at) > 9 &&
            (!crisis || a.f.cost >= 650) && threat(a.at, a.cls, 2) > .1)) continue;
        for (const auto* p : actions[i]) {
            if (text(*p, "kind") != "attack") continue;
            const auto it = enemyIndex.find(text(*p, "target"));
            if (it == enemyIndex.end()) continue;
            const auto j = it->second;
            const auto& e = enemy[j];
            const double eff = effect(a, e.cls), d = dist(a.at, e.at);
            if (eff <= 0 || d > std::max(1., static_cast<double>(a.f.range)) + (e.cls == bld ? 2.25 : 1.25)) continue;
            if (m.mission_.phase == Phase::withdraw && !isRaid[j] && dist(home, a.at) > 14 &&
                dist(home, e.at) > dist(home, a.at) && e.hp > 22) continue;
            const int maxHp = std::max(100, ra_sparring::hp(e.type));
            const double damage = std::clamp((8 * eff + a.power * 5.) * 100. / maxHp, 3., 50.);
            const double score = 108 + .65 * enemyValue[j] + 13 * eff - 1.45 * d
                + .32 * (100 - e.hp) + (isRaid[j] ? (crisis ? 35. : 16.) : 0.)
                + (e.cls == bld && effect(e, a.cls) > 0 ? 13. + e.f.range : 0.)
                + (a.f.role == "artillery" && field.screened(a.at, e.at) ? 10. : 0.)
                + (a.f.role == "artillery" && e.cls == bld && num(*e.row, "occupants") > 0
                    ? 12. + 4. * num(*e.row, "occupants") : 0.)
                + (recent(a).target.matches(*e.row) ? 27. : 0.);
            shots[i].push_back({j, p, score, damage});
            support[j] += damage;
        }
        if (!shots[i].empty()) shooters.push_back(i);
    }
    const auto rank = [&](const Shot& s) {
        const auto left = std::max(1, enemy[s.enemy].hp) - allocated[s.enemy];
        return s.score + std::min(17., support[s.enemy] * .18) + (left > 0 && left <= s.damage ? 20 : 0)
            + (allocated[s.enemy] > 0 ? 8. : 0.) - (left <= 0 ? 12 : 0);
    };
    const auto bestOf = [&](std::size_t i) -> const Shot& {
        return *std::max_element(shots[i].begin(), shots[i].end(), [&](const Shot& a, const Shot& b) { return rank(a) < rank(b); });
    };
    std::sort(shooters.begin(), shooters.end(), [&](auto a, auto b) {
        const double av = rank(bestOf(a)), bv = rank(bestOf(b));
        return av == bv ? own[a].id < own[b].id : av > bv;
    });
    for (auto i : shooters) {
        const auto& a = own[i];
        auto& r = recent(a);
        const auto& best = bestOf(i);
        const auto& e = enemy[best.enemy];
        const bool same = r.target.matches(*e.row);
        firing[i] = true;
        if (same && r.tag == 800000 && frame - r.at < 400) {
            allocated[best.enemy] += best.damage;
            r.target.remember(*e.row);
            continue;
        }
        if (!orders.remaining() || !ready(a, 800000, same ? 400 : 100) || !orders.offer(*best.action)) continue;
        allocated[best.enemy] += best.damage;
        r.at = frame;
        r.tag = 800000;
        r.target.remember(*e.row);
        r.moving = false;
    }
}

inline void Tactics::Turn::search(bool late) {
    using namespace ra_sparring;
    const auto& mission = m.mission_;
    const bool active = mission.phase == Phase::engage && mission.until != never;
    int scouts = 0;
    const int limit = late ? (active ? 4 : 10) : std::min(2, static_cast<int>(army.size()) / 5);
    if (!limit) return;
    auto patrol = army;
    std::stable_sort(patrol.begin(), patrol.end(), [&](std::size_t a, std::size_t b) {
        const auto rank = [&](std::size_t i) {
            const auto& unit = own[i];
            return 4 * (recent(unit).tag == 300) + 2 * (unit.f.speed == "fast") + (unit.f.role == "flanker");
        };
        return rank(a) > rank(b);
    });
    for (auto i : patrol) {
        const auto& a = own[i];
        const auto& r = recent(a);
        if (scouts >= limit || stationed[i] || orders.busy(a.id) || threat(a.at, a.cls, 1) > 0 ||
            !ready(a, 300, late ? 110 : 160)) continue;
        if ((!late && one_of(a.f.role, {"artillery", "aa"})) || (active && late && r.retry <= frame)) continue;
        auto goal = !late && scouts == 0 ? field.hole_probe(a.at) : std::nullopt;
        if (!goal) goal = field.sweep(a.at, Travel::Land, a.id, !late);
        if (goal) {
            bids.push_back({i, late ? 80. : 76., *goal, 300, late});
            ++scouts;
        }
    }
}

inline bool Tactics::Turn::emitMove(const Actor& a, const Bid& bid) {
    using namespace ra_sparring;
    const auto domain = a.cls == air ? Travel::Air : Travel::Land;
    if (bid.tag == 202 || bid.tag == 203 || bid.tag == 260 || bid.tag == 300) {
        const auto& r = recent(a);
        if (r.stalled < 4 && has_cap(*a.row, "march")) {
            const Point end = bid.tag == 300 ? field.safe_destination(a.at, bid.goal, domain, 0, 0) :
                field.destination(a.at, bid.goal, domain);
            if ((bid.march && orders.march(true, *a.row, end)) || orders.march(false, *a.row, end)) return true;
        }
    }
    const Point waypoint = field.waypoint(a.at, bid.goal, domain);
    if (waypoint != a.at && ((bid.march && orders.request("attack_move", *a.row, waypoint)) ||
        orders.request("move", *a.row, waypoint))) return true;
    const Value* best = nullptr;
    const auto start = dist(a.at, bid.goal);
    double high = 1.1;
    for (const auto* p : actions[bid.actor]) {
        const auto k = text(*p, "kind");
        if ((k != "move" && !(bid.march && k == "attack_move")) || !text(*p, "target").empty() ||
            !(*p)["x"].is_number() || !(*p)["y"].is_number()) continue;
        const auto target = point(*p);
        if (field.visible(target) && (!field.pass(target, a.cls == air ? Travel::Air : Travel::Land) || field.occupied(target))) continue;
        const double rank = start - dist(target, bid.goal) + (k == "attack_move" ? .6 : 0.);
        if (rank > high) { high = rank; best = p; }
    }
    return best && orders.offer(*best);
}

inline void Tactics::Turn::emit() {
    using namespace ra_sparring;
    std::stable_sort(bids.begin(), bids.end(), [](const Bid& a, const Bid& b) { return a.score > b.score; });
    const auto submit = [&](const Bid& b) {
        auto& a = own[b.actor];
        if (orders.busy(a.id) || (b.score < 135 && firing[b.actor]) ||
            !ready(a, b.tag, b.tag == 300 ? 110 : b.action ? 240 : 95)) return;
        const auto& last = recent(a);
        if (!b.action && b.score < 135 && last.moving && last.goal == b.goal && last.stalled == 0 &&
            frame - last.at < 360 && has_cap(*a.row, "march")) return;
        if (b.action ? orders.offer(*b.action) : emitMove(a, b)) {
            auto& r = recent(a);
            r.at = frame;
            r.tag = b.tag;
            r.goal = b.goal;
            r.moving = !b.action;
            if (b.target) r.target.remember(*b.target);
        }
    };
    for (const auto& b : bids) if (orders.remaining() && b.score >= 135) submit(b); // rescue first
    if (orders.remaining()) fire();
    for (const auto& b : bids) {
        if (!orders.remaining()) break;
        if (b.score < 135) submit(b);
    }
}

inline MacroHints Tactics::prepare_hints(const ra_arena::Value& view, const ra_sparring::ArmsPlan& arms) {
    using namespace ra_sparring;
    (void)arms;
    MacroHints hints;
    const int frame = num(view, "frame", num(view, "tick"));
    if (!started_ || frame < lastFrame_) {
        aerospace_ = Aerospace{};
        specialists_ = Specialists{};
    }
    const Point home = base_position(view, opening_family(view));
    const Waterways water(view["terrain"]);
    int invaded = 0;
    for (const auto& e : view["enemies"].array()) {
        if (text(e, "category") != "building" && dist(home, point(e)) < 24.0) ++invaded;
    }
    aerospace_.fill_hints(view, home, water, sites_, invaded, hints);
    specialists_.fill_hints(view, home, water, sites_, hints);
    return hints;
}

inline void Tactics::plan(const ra_arena::Value& view, ra_sparring::Orders& orders, ra_sparring::Field& field,
                          const ra_sparring::Deployment* deployment) {
    if (!orders.remaining()) return;
    Turn t(*this, view, orders, field, deployment);
    t.observe();
    if (t.own.empty() && t.defenders.empty()) return;
    t.assessPerimeter();
    specialists_.execute_urgent(view, orders, t.home, t.water, sites_, t.ownIndex, t.stationed, t.crisis, t.lastStand);
    for (auto& a : t.own) {
        if (const auto gf = specialists_.gunner_override(a.id)) {
            a.f.range = gf->range;
            a.f.vs = gf->vs;
        }
    }
    if (orders.remaining()) {
        aerospace_.execute(view, orders, t.home, t.water, sites_, t.enemyBldgCounts,
                           t.totalPoweredDefenses, t.totalPowerPlants, t.homeContacts, t.crisis, t.lastStand, field);
    }
    if (!orders.remaining()) return;
    t.layerSpecialists();
    t.dispatchPerimeter();
    t.objectives();
    t.front();
    t.dispatch();
    t.emit();
    if (orders.remaining()) {
        specialists_.execute_support(view, orders, t.home, sites_, t.ownIndex, t.stationed, t.crisis, t.lastStand);
    }
}
} // namespace themelios
#endif
