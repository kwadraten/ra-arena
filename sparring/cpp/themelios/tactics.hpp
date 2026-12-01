#ifndef RA_THEMELIOS_TACTICS_HPP
#define RA_THEMELIOS_TACTICS_HPP

#include "ra_opening.hpp"
#include "ra_knowledge.hpp"

#include <array>
#include <cmath>
#include <cstdint>
#include <type_traits>
#include <optional>
#include <unordered_map>

namespace themelios {
struct Tactics {
    void plan(const ra_arena::Value& view, ra_sparring::Orders& orders);

private:
    using Value = ra_arena::Value;
    using Orders = ra_sparring::Orders;
    using Point = ra_sparring::Point;
    using SV = ra_sparring::SV;
    using Facts = std::remove_cvref_t<decltype(ra_sparring::facts(SV{}))>;
    enum Class { inf, arm, bld, air };
    enum class Phase { muster, engage, withdraw };
    static constexpr int never = -1000000;
    static constexpr int side = 64;
    static constexpr int sectors = side * side;

    struct Site { std::string owner, type; Point at; int seen; };
    struct Recent { int at; int tag; };
    struct Mission {
        std::string owner;
        Point at{};
        Phase phase = Phase::muster;
        int until = never;
        double peak = 0;
    } mission_;
    std::unordered_map<int, Site> sites_;
    std::unordered_map<std::string, int> retry_;
    // Observation aliases are ephemeral, including friendly aliases. Debounce
    // by type + origin cell + intent, never by actor, action, or target alias.
    std::unordered_map<std::uint64_t, Recent> recent_;
    std::array<int, sectors> seen_{}, tried_{};
    int lastFrame_ = never, lastHostile_ = never, airUntil_ = never;
    bool started_ = false;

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
        int sector = -1;
    };
    struct Shot { std::size_t enemy; const Value* action; double score, damage; };
    struct Turn;

    static bool valid(Point p) { return p.x >= 0 && p.x < 512 && p.y >= 0 && p.y < 512; }
    static int cell(Point p) { return p.y * 512 + p.x; }
    static int sector(Point p) { return (p.y / 8) * side + p.x / 8; }
    static Point center(int s) { return {(s % side) * 8 + 4, (s / side) * 8 + 4}; }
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
    static std::uint64_t origin(const Actor& a) {
        return (static_cast<std::uint64_t>(std::hash<SV>{}(a.type)) << 18) | static_cast<unsigned>(cell(a.at));
    }
};

inline Tactics::Class Tactics::targetClass(SV type, SV category) {
    using ra_sparring::one_of;
    if (category == "aircraft" || one_of(type, {"JUMPJET", "COSMO", "DISK", "ZEP", "SCHP", "SHAD", "HIND"})) return air;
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
    int frame;
    Point home, rally, centroid;
    std::vector<Actor> own, defenders, enemy, neutral;
    std::vector<std::size_t> army, miners;
    std::unordered_map<SV, std::size_t> ownIndex, enemyIndex, neutralIndex;
    std::unordered_map<SV, bool> defeated;
    std::unordered_map<int, int> terrain;
    std::unordered_set<int> occupied;
    std::vector<std::vector<const Value*>> actions;
    std::array<std::vector<std::size_t>, 4> raids;
    std::vector<const Actor*> protectedAssets;
    std::vector<bool> stationed;
    std::vector<double> enemyValue;
    std::vector<Bid> bids;
    bool crisis = false, lastStand = false, cleanup = false;
    double armyPower = 0, homePower = 0;
    int homeContacts = 0;

    Turn(Tactics& memory, const Value& v, Orders& o)
        : m(memory), view(v), orders(o), frame(ra_sparring::num(v, "frame", ra_sparring::num(v, "tick"))),
          home(ra_sparring::rally(v)), rally(home), centroid(home) {}

    void observe();
    void perimeter();
    void front();
    void objectives();
    void dispatch();
    void fire();
    void emit();
    void search(bool late);
    bool ready(const Actor& a, int tag, int cooldown) const;
    bool emitMove(const Actor& a, const Bid& bid);
    Point cover(Point at) const;
    double threat(Point at, Class cls, double buffer) const;
    std::optional<Point> legalProgress(const Actor& a, Point goal) const;
};

inline void Tactics::Turn::observe() {
    using namespace ra_sparring;
    if (!m.started_ || frame < m.lastFrame_) {
        m.started_ = true;
        m.seen_.fill(never); m.tried_.fill(never);
        m.sites_.clear(); m.retry_.clear(); m.recent_.clear(); m.mission_ = {};
        m.lastHostile_ = m.airUntil_ = never;
    }
    m.lastFrame_ = frame;
    std::erase_if(m.recent_, [&](const auto& row) { return frame - row.second.at > 650; });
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
    actions.resize(own.size()); stationed.resize(own.size());
    std::int64_t x = 0, y = 0;
    for (std::size_t i = 0; i < own.size(); ++i) {
        const auto& a = own[i]; ownIndex.emplace(a.id, i);
        if (a.f.role == "miner") miners.push_back(i);
        if (combat(a)) { army.push_back(i); x += a.at.x; y += a.at.y; armyPower += a.power; }
        m.seen_[sector(a.at)] = frame;
    }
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
        m.seen_[sector(p)] = frame;
    }
    if (!enemy.empty()) m.lastHostile_ = frame;
    for (std::size_t i = 0; i < enemy.size(); ++i) {
        const auto& e = enemy[i]; enemyIndex.emplace(e.id, i);
        if (e.cls == bld) {
            occupied.insert(cell(e.at));
            m.sites_.insert_or_assign(cell(e.at), Site{std::string(e.owner), std::string(e.type), e.at, frame});
        }
        if (e.cls == air && e.power > 0) m.airUntil_ = frame + 240;
    }
    for (const auto& a : defenders) { m.seen_[sector(a.at)] = frame; m.sites_.erase(cell(a.at)); occupied.insert(cell(a.at)); }
    for (const auto& a : neutral) { m.sites_.erase(cell(a.at)); occupied.insert(cell(a.at)); }
    std::erase_if(m.sites_, [&](const auto& row) {
        const auto& s = row.second;
        return isDefeated(s.owner) || frame - s.seen > 3800 || (frame - s.seen > 32 && terrain.contains(row.first));
    });
    struct Infrastructure { int power = 0, poweredDefenses = 0; std::unordered_map<SV, int> byType; };
    std::unordered_map<SV, Infrastructure> infrastructure;
    for (const auto& [key, s] : m.sites_) {
        (void)key;
        if (s.owner.empty() || frame - s.seen > 2400) continue;
        auto& entry = infrastructure[s.owner];
        const auto& facts = building_facts(s.type);
        if (facts.role == "power") ++entry.power;
        if (facts.role == "defense" && facts.powered) ++entry.poweredDefenses;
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
    double far = 15;
    const bool low = num(view["economy"], "powerOutput") < num(view["economy"], "powerDrain");
    for (const auto& a : defenders) {
        if (dist(home, a.at) > 18 || std::max(effect(a, arm), effect(a, inf)) <= 0) continue;
        if (low && !one_of(a.type, {"GAPILL", "NALASR", "YAGGUN"})) continue;
        const double d = dist(a.at, at);
        if (d < far) { far = d; best = &a; }
    }
    return best ? offset(best->at, home, 3) : home;
}

inline void Tactics::Turn::perimeter() {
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
                    const auto behind = cover(target->at);
                    if (behind != home && dist(behind, target->at) <= a.f.range + 2.5) goal = behind;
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
        if (!owner.empty() && m.retry_.contains(key)) return;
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
    if (mission.until != never && frame >= mission.until) {
        if (!mission.owner.empty()) m.retry_.insert_or_assign(mission.owner, frame + 480);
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
    cleanup = frame >= 8000 && (m.sites_.empty() || (active && active->mobile));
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
        if (combat(e)) enemyPower += e.power;
    }
    for (auto i : army) if (!stationed[i]) {
        for (auto c : {inf, arm, bld, air}) if (classes[c] && effect(own[i], c) > 0) { capable += own[i].power; break; }
    }
    const Point old = mission.at;
    mission.at = active->at;
    if (mission.phase == Phase::engage && (crisis || readyPower < mission.peak * .52 || capable < enemyPower * .70) && !lastStand) {
        mission.phase = Phase::withdraw;
        mission.until = frame + 360;
    } else if (mission.phase == Phase::engage) {
        mission.peak = std::max(mission.peak, readyPower);
        if (active->visible && old != mission.at && !m.sites_.contains(cell(old)) && terrain.contains(cell(old))) mission.until = frame + 2800;
    } else if (mission.phase == Phase::muster && !crisis &&
               (lastStand || (capable >= (cleanup ? 0.3 : 3.2) && capable >= enemyPower * (cleanup ? .95 : 1.28)))) {
        mission.phase = Phase::engage;
        mission.peak = readyPower;
        mission.until = frame + 2800;
    }
}

inline void Tactics::Turn::objectives() {
    using namespace ra_sparring;
    if (crisis) return;
    // Only current capture offers; proposals are ranked by the durable site
    // location and present risk, not by previously remembered site aliases.
    std::vector<Bid> claims;
    for (std::size_t i = 0; i < own.size(); ++i) {
        const auto& a = own[i];
        if (!one_of(a.type, {"ENGINEER", "SENGINEER", "YENGINEER"}) || orders.busy(a.id)) continue;
        for (const auto* p : actions[i]) {
            if (text(*p, "kind") != "capture") continue;
            const auto id = text(*p, "target");
            const Actor* site = nullptr;
            if (const auto n = neutralIndex.find(id); n != neutralIndex.end()) site = &neutral[n->second];
            else if (const auto e = enemyIndex.find(id); e != enemyIndex.end()) site = &enemy[e->second];
            if (!site || site->cls != bld) continue;
            const bool economic = one_of(site->type, {"CAOILD", "CAAIRP"});
            if (!economic && !yard(site->type) && !producer(site->type)) continue;
            const double risk = threat(site->at, inf, 4);
            if (risk >= 2.35) continue;
            const auto d = dist(a.at, site->at);
            claims.push_back({i, 88 + (economic ? 8. : 1.) - d * .6 - risk * 10,
                              site->at, 400000 + cell(site->at), false, p});
        }
    }
    std::stable_sort(claims.begin(), claims.end(), [](const Bid& a, const Bid& b) { return a.score > b.score; });
    std::unordered_set<int> sites;
    for (const auto& bid : claims) if (!stationed[bid.actor] && sites.insert(cell(bid.goal)).second) {
        stationed[bid.actor] = true;
        bids.push_back(bid);
    }
    if (army.size() < 5) return;
    // A small infantry escort may hold a threatened oil/airport or an owned
    // forward barracks. Never feed an independent armor army into that post.
    int posts = 0;
    for (const auto& post : defenders) {
        if (posts >= 2 || dist(home, post.at) <= 14 ||
            !one_of(post.type, {"CAOILD", "CAAIRP", "GAPILE", "NAHAND", "YABRCK"})) continue;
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
    std::int64_t sx = 0, sy = 0;
    int slow = 0;
    for (auto i : army) {
        const auto& a = own[i];
        if (!stationed[i] && (a.cls == inf || a.f.role == "artillery")) { sx += a.at.x; sy += a.at.y; ++slow; }
    }
    const Point slowCenter = slow >= 2 ? Point{static_cast<int>(sx / slow), static_cast<int>(sy / slow)} : centroid;
    const bool engage = mission.phase == Phase::engage && mission.until != never && !crisis;
    const Point staging = offset(home, mission.until != never ? mission.at : rally, homeContacts ? 4. : 9.);
    for (auto i : army) {
        const auto& a = own[i];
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
            if (mission.until != never && dist(a.at, staging) > 6)
                bids.push_back({i, 31. + std::min(12., dist(a.at, staging) * .3), staging, 202, true});
            continue;
        }
        const Actor* target = nullptr;
        double high = -1e9;
        for (std::size_t j = 0; j < enemy.size(); ++j) {
            const auto& e = enemy[j];
            if (effect(a, e.cls) <= 0 || dist(mission.at, e.at) > 18 ||
                (!mission.owner.empty() && mission.owner != e.owner && dist(a.at, e.at) > 8)) continue;
            const auto score = enemyValue[j] + effect(a, e.cls) * 6 - dist(a.at, e.at) * 1.1
                + (100 - e.hp) * .20 + (combat(e) && dist(centroid, e.at) < 13 ? 7. : 0.);
            if (score > high) { high = score; target = &e; }
        }
        // An AA specialist cannot make progress on a ground-only objective.
        if (!target && effect(a, bld) <= 0 && effect(a, arm) <= 0 && effect(a, inf) <= 0) continue;
        Point goal = target ? offset(target->at, a.at, std::max(1., a.f.range - .8)) : mission.at;
        if (target && dist(a.at, target->at) <= a.f.range + .3) continue;
        if (!cleanup && a.cls != air && a.cls != inf && slow >= 2 &&
            dist(a.at, slowCenter) > 9 && dist(a.at, mission.at) + 8 < dist(slowCenter, mission.at)) {
            if (damageRisk < .1) continue; // let the infantry/siege wave catch up
            goal = slowCenter;
        }
        const auto distance = dist(a.at, goal);
        if (distance > 2.0) bids.push_back({i, 54 + std::min(20., distance * .26) + (a.f.role == "artillery" ? 4 : 0),
                                           goal, 203, true});
    }
    if (!crisis && homeContacts == 0 && (!engage || (enemy.empty() && m.sites_.empty()))) search(frame >= 6500 && (enemy.empty() || cleanup));
}

inline bool Tactics::Turn::ready(const Actor& a, int tag, int cooldown) const {
    const auto it = m.recent_.find(origin(a));
    return it == m.recent_.end() || it->second.tag != tag || frame - it->second.at >= cooldown;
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
            const double damage = std::clamp(10 * eff + a.power * 2.6 - (e.cls == bld ? 6. : 0.), 5., 34.);
            const double score = 108 + .65 * enemyValue[j] + 13 * eff - 1.45 * d
                + .32 * (100 - e.hp) + (isRaid[j] ? (crisis ? 35. : 16.) : 0.)
                + (e.cls == bld && effect(e, a.cls) > 0 ? 13. + e.f.range : 0.);
            shots[i].push_back({j, p, score, damage});
            support[j] += damage;
        }
        if (!shots[i].empty()) shooters.push_back(i);
    }
    const auto rank = [&](const Shot& s) {
        const auto left = std::max(1, enemy[s.enemy].hp) - allocated[s.enemy];
        return s.score + std::min(17., support[s.enemy] * .18) + (left > 0 && left <= s.damage ? 20 : 0)
            + (allocated[s.enemy] > 0 ? 11. : 0.) - (left <= 0 ? 85 : 0);
    };
    const auto bestOf = [&](std::size_t i) -> const Shot& {
        return *std::max_element(shots[i].begin(), shots[i].end(), [&](const Shot& a, const Shot& b) { return rank(a) < rank(b); });
    };
    std::stable_sort(shooters.begin(), shooters.end(), [&](auto a, auto b) {
        return rank(bestOf(a)) > rank(bestOf(b));
    });
    for (auto i : shooters) {
        if (!orders.remaining()) break;
        const auto& a = own[i];
        const Shot* best = nullptr;
        double high = -1e9;
        for (const auto& s : shots[i]) {
            const auto& e = enemy[s.enemy];
            const int tag = 800000 + cell(e.at);
            if (!ready(a, tag, 44)) continue;
            const double value = rank(s);
            if (value > high) { high = value; best = &s; }
        }
        if (!best || high < 92 || !orders.offer(*best->action)) continue;
        allocated[best->enemy] += best->damage;
        m.recent_.insert_or_assign(origin(a), Recent{frame, 800000 + cell(enemy[best->enemy].at)});
    }
}

inline void Tactics::Turn::search(bool late) {
    using namespace ra_sparring;
    if (late && frame - m.lastHostile_ < 180 && !enemy.empty()) return;
    std::vector<std::size_t> scouts;
    for (auto i : army) {
        const auto& a = own[i];
        if (stationed[i] || orders.busy(a.id) || a.hp <= 30 || a.category == "naval" ||
            threat(a.at, a.cls, 2) > 0 || one_of(a.type, {"ORCA", "BEAG", "BPLN", "DUST"})) continue;
        if (late || a.f.role == "flanker" || one_of(a.type, {"FV", "JUMPJET"}) ||
            (frame >= 960 && enemy.empty() && army.size() >= 3)) scouts.push_back(i);
    }
    const auto score = [&](std::size_t i) {
        const auto& a = own[i];
        return (a.cls == air ? 26. : a.f.role == "flanker" ? 19. : a.type == "FV" ? 11. : 0.) + a.hp * .045;
    };
    std::stable_sort(scouts.begin(), scouts.end(), [&](auto a, auto b) { return score(a) > score(b); });
    const auto limit = std::min<std::size_t>(scouts.size(), late ? 3 : 1);
    std::unordered_set<int> claimed;
    for (std::size_t n = 0; n < limit; ++n) {
        const auto i = scouts[n];
        const auto& a = own[i];
        if (!ready(a, 300, late ? 120 : 180)) continue;
        std::optional<Point> goal;
        int key = -1;
        double high = -1e9;
        const auto consider = [&](int s, Point p, double priority) {
            if (claimed.contains(s) || frame - m.tried_[s] < 550 || dist(a.at, p) < 5) return;
            const auto d = dist(a.at, p);
            const auto v = priority - d * .70 - std::min(15., dist(rally, p) * .14);
            if (v > high || (v == high && s < key)) { goal = p; high = v; key = s; }
        };
        // Use stale known sites, then unvisited frontier sectors bordering a
        // surveyed sector. Eventually revisit old sectors to find mobile MCVs.
        for (const auto& row : m.sites_) {
            const auto& s = row.second;
            if (frame - s.seen >= 360) consider(sector(s.at), s.at, yard(s.type) || producer(s.type) ? 108 : 91);
        }
        for (int s = 0; s < sectors; ++s) {
            if (m.seen_[s] == never) {
                const int x = s % side, y = s / side;
                if ((x > 0 && m.seen_[s-1] != never) || (x + 1 < side && m.seen_[s+1] != never) ||
                    (y > 0 && m.seen_[s-side] != never) || (y + 1 < side && m.seen_[s+side] != never)) consider(s, center(s), 86);
            } else if (late && frame - m.seen_[s] >= 500) {
                consider(s, center(s), 59 + std::min(23., (frame - m.seen_[s]) / 95.));
            }
        }
        if (goal) {
            claimed.insert(key);
            bids.push_back({i, late ? 76. : 44., *goal, 300, late, nullptr, key});
        }
    }
}

inline std::optional<Tactics::Point> Tactics::Turn::legalProgress(const Actor& a, Point goal) const {
    if (!valid(goal)) return {};
    // VERA land kinds 2/3/4 are water/rock/wall; 7 is rough, not a wall.
    const auto passable = [&](int kind) { return a.cls == air || (kind != 2 && kind != 3 && kind != 4); };
    if (const auto t = terrain.find(cell(goal)); t != terrain.end() && goal != a.at && passable(t->second) &&
        !occupied.contains(t->first)) return goal;
    const auto start = dist(a.at, goal);
    double high = 1.1;
    std::optional<Point> best;
    // Request coordinates must be visible now. Step toward an unseen objective
    // through observed tiles; do not issue a speculative r: token into shroud.
    for (const auto& [key, kind] : terrain) {
        if (!passable(kind) || occupied.contains(key)) continue;
        const Point p{key % 512, key / 512};
        const auto from = ra_sparring::dist2(a.at, p);
        if (from < 9 || from > 26 * 26) continue;
        const double gain = start - dist(p, goal) - (from > 16 * 16 ? 2.5 : 0.);
        if (gain > high || (gain == high && best && key < cell(*best))) { high = gain; best = p; }
    }
    return best;
}

inline bool Tactics::Turn::emitMove(const Actor& a, const Bid& bid) {
    using namespace ra_sparring;
    const auto goal = legalProgress(a, bid.goal);
    if (goal && has_cap(*a.row, "attack_move") && bid.march && orders.request("attack_move", *a.row, *goal)) return true;
    if (goal && has_cap(*a.row, "move") && orders.request("move", *a.row, *goal)) return true;
    const Value* best = nullptr;
    const auto start = dist(a.at, bid.goal);
    double high = 1.1;
    for (const auto* p : actions[bid.actor]) {
        const auto k = text(*p, "kind");
        if ((k != "move" && !(bid.march && k == "attack_move")) || !text(*p, "target").empty() ||
            !(*p)["x"].is_number() || !(*p)["y"].is_number()) continue;
        const auto target = point(*p);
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
        if (orders.busy(a.id) || !ready(a, b.tag, b.sector >= 0 ? 160 : b.action ? 240 : 90)) return;
        if (b.action ? orders.offer(*b.action) : emitMove(a, b)) {
            m.recent_.insert_or_assign(origin(a), Recent{frame, b.tag});
            if (b.sector >= 0) m.tried_[b.sector] = frame;
        }
    };
    for (const auto& b : bids) if (orders.remaining() && b.score >= 135) submit(b); // rescue first
    if (orders.remaining()) fire();
    for (const auto& b : bids) {
        if (!orders.remaining()) break;
        if (b.score < 135) submit(b);
    }
}

inline void Tactics::plan(const ra_arena::Value& view, ra_sparring::Orders& orders) {
    if (!orders.remaining()) return;
    Turn t(*this, view, orders);
    t.observe();
    if (t.own.empty()) return;
    t.perimeter();
    t.objectives();
    t.front();
    t.dispatch();
    t.emit();
}
} // namespace themelios
#endif
