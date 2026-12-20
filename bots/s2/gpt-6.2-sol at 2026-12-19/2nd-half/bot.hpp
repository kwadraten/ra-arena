#pragma once

#include "ra_arena_bot.hpp"

#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>
#include <string>
#include <string_view>
#include <unordered_map>
#include <utility>
#include <vector>

namespace citadel {

using Text = std::string_view;
using ra_arena::Value;
using ra_arena::MatchCache;

struct Cell {
    int x = -1, y = -1;
    constexpr bool valid() const { return static_cast<unsigned>(x) < 512 && static_cast<unsigned>(y) < 512; }
    bool operator==(const Cell&) const = default;
};

inline int dist(Cell a, Cell b) {
    return a.valid() && b.valid() ? std::max(std::abs(a.x-b.x), std::abs(a.y-b.y)) : 1024;
}
inline int d2(Cell a, Cell b) {
    if (!a.valid() || !b.valid()) return 1048576;
    const int x = a.x-b.x, y = a.y-b.y;
    return x*x+y*y;
}
inline Cell between(Cell a, Cell b, double fraction) {
    if (!a.valid() || !b.valid()) return a.valid() ? a : b;
    return {int(std::lround(a.x+(b.x-a.x)*fraction)), int(std::lround(a.y+(b.y-a.y)*fraction))};
}

enum class Mode { Battle, Meat, Naval, Wealth };
enum class Domain { Land, Water, Amphibious, Air };

struct Memory {
    Cell position, issuedFrom, destination;
    int birth = 0, lastMoved = 0, issued = -100000;
    int hp = 100, lastHurt = -100000;
    int cargo = -1, lastLoaded = -100000;
    bool deployed = false;
    int deployedAt = -100000;
    std::string order, targetType;
};

struct Object {
    Text id, type, category, mode, owner;
    Cell p;
    int hp = 100, cargo = -1, occupants = -1, capacity = -1, veterancy = 0;
    int track = -1;
    const Value* raw = nullptr;
    bool can(Text capability) const;
};

struct Action {
    Text id, kind, type, category, actor, target;
    Cell p;
};

struct Production {
    Text type, category, state;
    int progress = 0, queued = 0;
};

struct Map {
    static constexpr int side = 512, size = side * side;
    std::array<std::int8_t, size> kinds{};
    std::array<std::uint8_t, size> visibility{};
    std::array<std::uint8_t, size> dynamic{};
    std::array<std::uint16_t, size> groundGroups{}, waterGroups{};
    int minX = 511, minY = 511, maxX = 0, maxY = 0;
    int minSum = 1023, maxSum = -1, minDiff = 512, maxDiff = -512;
    int known = 0, width = 0, height = 0;
    bool hasExplored = false, centralOrders = false;
    std::vector<Cell> ore, gems;
    std::vector<Cell> frontier;
    Map();
    void update(const Value& view, int frame);
    int kind(Cell p) const { return p.valid() ? kinds[p.y*side+p.x] : -1; }
    bool visible(Cell p) const { return p.valid() && visibility[p.y*side+p.x]; }
    bool sampled(Cell p) const { return p.valid() && (dynamic[p.y*side+p.x]&1); }
    bool blocked(Cell p) const { return p.valid() && (dynamic[p.y*side+p.x]&6); }
    bool occupied(Cell p) const { return p.valid() && (dynamic[p.y*side+p.x]&32); }
    bool isGem(Cell p) const { return p.valid() && (dynamic[p.y*side+p.x]&16); }
    bool contains(Cell p) const;
    bool interior(Cell p) const;
    bool passable(Cell, Domain) const;
    int component(Cell, Domain, int snap = 2) const;
    bool connected(Cell, Cell, Domain) const; // false only with known conflicting components
    Cell nearby(Cell desired, Domain, int radius, Cell from = {}) const;
    Cell explore(Cell from, Cell goal, Domain, int salt = 0) const;
    Cell probe(Cell from, Cell goal, Domain, Cell previous, int salt, bool wide = false) const;
};

struct State {
    struct Track {
        std::string type;
        Memory mem;
        int seen = -100000;
    };
    Map map;
    Cell home, enemyBase, enemyContact;
    int enemySeen = -100000, contactSeen = -100000;
    Cell portWater, portApproach;
    int portFailures = 0, portFailureFrame = -100000, portBuildCount = 0, portRelocateFrame = -100000;
    int portGap = 1024, portSurveyFrame = -100000;
    bool portMoved = false;
    Cell escapeHome;
    int escapeAt = -100000;
    Cell ferryObjective;
    int boardedAt = -100000, unloadedAt = -100000, engineersAtBoard = 0;
    int landPushUntil = -100000;
    int navalPushUntil = -100000;
    int subEvidence=0, siegeEvidence=0, subEvidenceAt=-100000, siegeEvidenceAt=-100000;
    std::vector<Track> tracks;
    void bind(std::vector<Object>& units, std::vector<Object>& buildings, int frame);
};

struct World {
    struct Danger { Cell p; float land,water,air; };
    const Value& view;
    const MatchCache& rules;
    State& state;
    const Map& map;
    Mode mode = Mode::Battle;
    int frame = 0, tick = 0, credits = 0, powerOutput = 0, powerDrain = 0, power = 0, maxOrders = 1;
    Cell rally, home, enemyBase;
    bool enemyBaseKnown = false, superweapons = true, underAttack = false;
    Text enemyCountry;
    float landThreat = 0, airThreat = 0, navalThreat = 0;
    std::vector<Object> units, buildings, enemies, neutrals;
    std::vector<Danger> danger;
    std::vector<Action> actions;
    std::vector<Production> production;
    std::unordered_map<Text, const Object*> byId;
    std::unordered_map<Text, const Action*> offers;
    std::unordered_multimap<Text, const Action*> actorActions;

    World(const Value&, const MatchCache&, State&);
    const Object* object(Text id) const;
    const Action* offer(Text type) const;
    const Production* lane(Text category) const;
    const Memory& memory(const Object&) const;
    int count(Text type) const;
    int enemyCount(Text type) const;
    int queued(Text type) const;
    int price(Text type) const;
    bool has(Text type) const { return count(type) > 0; }
    float threat(Cell p, int radius, Domain target = Domain::Land) const;
};

bool isMcv(Text);
bool isHarvester(Text);
bool isEngineer(Text);
bool isBuilding(const Object&);
bool isAir(const Object&);
bool isShip(const Object&);
bool isCombat(const Object&);
Domain domain(const Object&);
float strength(const Object&, Domain target = Domain::Land);
Cell footprint(Text type);
int buildingDistance(Cell p,const Object& b);
Cell approachBuilding(const World&,const Object& actor,const Object& b);

class Orders {
    struct Proposal {
        const Object* actor = nullptr;
        Text id, kind, category, target, targetType;
        Cell p;
        int priority = 0, cost = 0;
        bool weapon = false;
    };
    const World& w_;
    std::vector<Proposal> proposals_;
    bool fresh(const Object&, Text kind, Cell p, Text targetType, int cooldown) const;
public:
    explicit Orders(const World& w) : w_(w) { proposals_.reserve(192); }
    // Returns whether an eligible proposal was added. Arbiter selects nonconflicting
    // highest-priority orders, debits accepted costs and records their intent.
    bool candidate(const Action&, int priority, int cost = 0, int cooldown = 0);
    bool cell(const Object&, Text kind, Cell, int priority, int cooldown = 0);
    bool target(const Object&, Text kind, const Object&, int priority, int cooldown = 0);
    bool self(const Object&, Text kind, int priority, int cooldown = 0);
    bool attack(const Object&, const Object&, int priority, int cooldown = 0);
    bool march(const Object&, Cell, int priority, bool aggressive = true, int cooldown = 0);
    bool super(Text type, Cell, int priority);
    std::vector<std::string> finish();
};

// Suggested scales: 960 emergency or placement, 860 core construction or
// decisive close-range tactics, 760 production/capture/fire, 650 maneuver,
// 540 exploration. Request only capabilities from the current observation.
void economy(const World&, Orders&);
bool landOpening(const World&, Orders&);
bool closeGroundStart(const World&);
bool wealthOpening(const World&, Orders&);
bool wealthFerry(const World&, Orders&, const Object& ferry, Cell harbor);
void base(const World&, Orders&);
void ground(const World&, Orders&);
void fleet(const World&, Orders&);

} // namespace citadel
