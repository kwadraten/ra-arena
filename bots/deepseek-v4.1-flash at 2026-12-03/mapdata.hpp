// mapdata.hpp -- static map knowledge for the four ranked maps.
//
// Coordinates are VERA cell coordinates (the same system as BotView x/y).
// Generated offline from the retail map archives and self-play traces;
// nothing is read from disk at runtime.
#pragma once

namespace rhino {
namespace mapdata {

struct Pt { short x; short y; };

struct MapDef {
    const char* name;
    const Pt* starts;   // multiplayer start waypoints, index == startWaypoint
    int nstarts;
    const Pt* deploy;   // preferred deploy spot per start (0,0 = unknown)
    const Pt* ore;      // resource-field centres (for refinery placement)
    int nore;
};

static const Pt kIceStarts[] = {
    {39, 82}, {88, 34}, {151, 119}, {87, 157}, {50, 121}, {119, 152}, {146, 76}, {120, 83}, 
};
static const Pt kIceDeploy[] = {
    {83, 75}, {90, 74}, {111, 103}, {97, 122}, {69, 92}, {103, 130}, {111, 103}, {117, 80}, 
};
static const Pt kIceOre[] = {
    {55, 89}, {85, 56}, {92, 89}, {123, 46}, {57, 59}, {107, 170}, {123, 96}, {160, 81}, {142, 131}, 
    {91, 130}, {103, 29}, {92, 118}, {62, 135}, {74, 145}, {132, 143}, {44, 72}, {27, 92}, 
    {163, 106}, 
};
static const MapDef kIce = {"ice", kIceStarts, 8, kIceDeploy, kIceOre, 18};

static const Pt kHailStarts[] = {
    {79, 109}, {89, 61}, 
};
static const Pt kHailDeploy[] = {
    {78, 108}, {88, 60}, 
};
static const Pt kHailOre[] = {
    {79, 61}, {89, 109}, {84, 149}, {83, 20}, {84, 85}, {118, 110}, {50, 60}, {138, 83}, {26, 84}, 
    {118, 61}, {50, 109}, {71, 37}, {97, 133}, {72, 133}, {96, 37}, {50, 85}, {118, 85}, 
};
static const MapDef kHail = {"hail-mary", kHailStarts, 2, kHailDeploy, kHailOre, 17};

static const Pt kEgyptStarts[] = {
    {22, 72}, {41, 91}, {62, 111}, {72, 22}, {91, 41}, {111, 61}, 
};
static const Pt kEgyptDeploy[] = {
    {21, 71}, {40, 90}, {61, 110}, {71, 21}, {90, 40}, {110, 60}, 
};
static const Pt kEgyptOre[] = {
    {76, 76}, {56, 51}, {29, 83}, {83, 28}, {102, 47}, {48, 104}, {95, 76}, {78, 91}, {37, 50}, 
    {61, 70}, {73, 54}, {51, 32}, {42, 67}, {68, 39}, {94, 63}, {63, 90}, 
};
static const MapDef kEgypt = {"egypt", kEgyptStarts, 6, kEgyptDeploy, kEgyptOre, 16};

static const Pt kDuneStarts[] = {
    {56, 81}, {82, 54}, 
};
static const Pt kDuneDeploy[] = {
    {55, 80}, {81, 53}, 
};
static const Pt kDuneOre[] = {
    {67, 33}, {34, 66}, {57, 56}, {40, 55}, {92, 60}, {56, 40}, {61, 91}, 
};
static const MapDef kDune = {"dune", kDuneStarts, 2, kDuneDeploy, kDuneOre, 7};

static const MapDef* const kMaps[] = {&kIce, &kHail, &kEgypt, &kDune};
static const int kMapCount = 4;

inline const MapDef* identify(int x, int y) {
    for (int i = 0; i < kMapCount; ++i) {
        const MapDef* m = kMaps[i];
        for (int j = 0; j < m->nstarts; ++j) {
            const int dx = m->starts[j].x - x;
            const int dy = m->starts[j].y - y;
            if (dx * dx + dy * dy <= 25) return m;
        }
    }
    return nullptr;
}

inline int start_index(const MapDef* m, int x, int y) {
    if (!m) return -1;
    int best = -1, bestd = 1 << 30;
    for (int j = 0; j < m->nstarts; ++j) {
        const int dx = m->starts[j].x - x;
        const int dy = m->starts[j].y - y;
        const int d = dx * dx + dy * dy;
        if (d < bestd) { bestd = d; best = j; }
    }
    return best;
}

}  // namespace mapdata
}  // namespace rhino
