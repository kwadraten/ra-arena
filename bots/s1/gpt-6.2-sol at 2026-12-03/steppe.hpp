#pragma once

#include "terrain.hpp"

namespace steppe {

enum class Mission { none, march, scout, fire, retreat, capture, garrison, mine, deploy };

struct Track {
    std::string type;
    Cell pos, goal;
    std::string targetType;
    int hp = 100, veterancy = 0;
    int serial = 0, born = 0, issued = -1000, moved = 0, detours = 0;
    Mission mission = Mission::none;

    void order(Mission next, Cell destination, int tick, string_view target = {}) {
        mission = next;
        goal = destination;
        issued = tick;
        targetType = target;
    }
};

struct Situation {
    Cell home, staging, front, goal, threat, enemyBase, airThreat, jammedFactory;
    float army = 0, localArmy = 0, localEnemy = 0, fieldEnemy = 0, readyArmy = 0;
    int hostileArmor = 0, hostileFoot = 0, hostileAir = 0, forts = 0, heavyForts = 0;
    int tanks = 0, miners = 0, refineries = 0, ore = 0, gems = 0;
    const Entity* alternateFactory = nullptr;
    const Entity* blockedReserve = nullptr;
    bool emergency = false, advancing = false;
};

float strength(const Entity& u);
float shotRange(const Entity& u);
float hitPoints(const Entity& u);
float damage(const Entity& actor, const Entity& target);

class Bot {
public:
    std::vector<std::string> decide(const Value& view, const ra_arena::TerrainGrid& grid);

private:
    Terrain map;
    Cell spawn, enemyEstimate, enemyMemory, exploration;
    int initialCredits = 10000, serial = 0, lastExplore = -1000, lastEnemyBase = -1000;
    int attackUntil = -1, lastCapture = -1000, blockedYardSince = -1, lastPrimaryChange = -1000;
    bool initialArmy = false, launched = false;
    std::vector<Track> tracks;
    std::unordered_map<int, int> visits;
    std::unordered_map<int, int> failedPlacement;
    std::unordered_map<int, int> deploymentAttempts;
    std::vector<Cell> nearbyOre;

    void trackUnits(const Step& s);
    Situation assess(const Step& s);
    Cell explore(const Step& s, Cell front, Cell bias);
    void deploy(const Step& s, const Situation& f, Orders& out);
    void economy(const Step& s, const Situation& f, Orders& out);
    void support(const Step& s, const Situation& f, Orders& out);
    void superweapons(const Step& s, const Situation& f, Orders& out) const;
    void combat(const Step& s, const Situation& f, Orders& out);
    void place(const Step& s, const Situation& f, Orders& out);
    void buildings(const Step& s, const Situation& f, Orders& out) const;
    void train(const Step& s, const Situation& f, Orders& out) const;
    bool march(const Step& s, Orders& out, const Entity& u, Track& t, Cell goal,
               Mission mission, bool fighting, int refresh = 32) const;
};

} // namespace steppe
