// Static knowledge: rules IDs, approximate costs/power/strength, ladder spawn points.
#pragma once

#include <string_view>
#include <string>
#include <unordered_map>

namespace pol {

struct TypeInfo {
    std::string_view id;
    int cost = 0;
    int power = 0;            // positive = produces
    int hp = 100;
    double vs_ground = 1.0;   // relative value vs vehicles/buildings
    double vs_inf = 1.0;
    double vs_air = 0.0;
    int range = 5;
    int speed = 1;
    bool building = false;
    int w = 1, h = 1;
    bool harvester = false;
    bool mcv = false;
    bool defense = false;
    bool airborne = false;
};

inline const TypeInfo* type_info(std::string_view id) {
    static const std::unordered_map<std::string_view, TypeInfo> T = {
        // ---- Soviet structures
        {"NACNST", {"NACNST", 3000, 0, 1000, 0, 0, 0, 0, 0, true, 3, 3}},
        {"NAPOWR", {"NAPOWR", 600, 150, 700, 0, 0, 0, 0, 0, true, 2, 2}},
        {"NANRCT", {"NANRCT", 1000, 2000, 900, 0, 0, 0, 0, 0, true, 3, 3}},
        {"NAREFN", {"NAREFN", 2000, -50, 900, 0, 0, 0, 0, 0, true, 3, 3}},
        {"NAHAND", {"NAHAND", 500, -10, 600, 0, 0, 0, 0, 0, true, 2, 2}},
        {"NAWEAP", {"NAWEAP", 2000, -25, 1000, 0, 0, 0, 0, 0, true, 4, 3}},
        {"NARADR", {"NARADR", 1000, -50, 800, 0, 0, 0, 0, 0, true, 2, 2}},
        {"NATECH", {"NATECH", 2000, -100, 900, 0, 0, 0, 0, 0, true, 3, 2}},
        {"NADEPT", {"NADEPT", 800, -30, 800, 0, 0, 0, 0, 0, true, 3, 3}},
        {"ATESLA", {"ATESLA", 1500, -150, 400, 3.0, 2.0, 1.5, 8, 0, true, 1, 1, false, false, true}},
        {"NABNKR", {"NABNKR", 500, 0, 600, 0.5, 1.5, 0, 5, 0, true, 1, 1, false, false, true}},
        {"NAFLAK", {"NAFLAK", 1000, -50, 400, 0.2, 2.0, 2.5, 7, 0, true, 1, 1, false, false, true}},
        {"TESLA", {"TESLA", 1500, -150, 400, 3.0, 2.0, 1.5, 8, 0, true, 1, 1, false, false, true}},
        {"NALASR", {"NALASR", 1500, -100, 400, 2.0, 1.5, 2.0, 8, 0, true, 1, 1, false, false, true}},
        {"NAINDP", {"NAINDP", 2000, -200, 900, 0, 0, 0, 0, 0, true, 3, 3}},
        {"NAMISK", {"NAMISK", 5000, -1000, 1000, 0, 0, 0, 0, 0, true, 3, 3}},
        {"NAWALL", {"NAWALL", 100, 0, 300, 0, 0, 0, 0, 0, true, 1, 1}},
        // ---- Soviet units
        {"E2", {"E2", 100, 0, 125, 0.4, 0.9, 0, 4, 1}},
        {"DOG", {"DOG", 200, 0, 100, 0.0, 2.0, 0, 3, 2}},
        {"SHK", {"SHK", 500, 0, 200, 1.3, 1.0, 1.2, 4, 1}},
        {"DESO", {"DESO", 600, 0, 150, 0.3, 3.0, 0, 5, 1}},
        {"FLAKT", {"FLAKT", 300, 0, 100, 0.1, 1.5, 2.0, 6, 1}},
        {"SENGINEER", {"SENGINEER", 500, 0, 100, 0, 0, 0, 0, 1}},
        {"HTK", {"HTK", 600, 0, 200, 0.3, 2.0, 2.5, 6, 3}},
        {"IVAN", {"IVAN", 1500, 0, 100, 1.0, 1.0, 0, 4, 1}},
        {"BORIS", {"BORIS", 1500, 0, 125, 1.2, 1.5, 0, 6, 1}},
        {"ENGINEER", {"ENGINEER", 500, 0, 100, 0, 0, 0, 0, 1}},
        {"HTNK", {"HTNK", 900, 0, 400, 1.4, 0.6, 0, 5, 2}},
        {"APOC", {"APOC", 1750, 0, 800, 2.6, 1.0, 1.5, 6, 1}},
        {"V3RL", {"V3RL", 800, 0, 150, 1.5, 0.5, 0, 14, 1}},
        {"V3", {"V3", 800, 0, 150, 1.5, 0.5, 0, 14, 1}},
        {"DRON", {"DRON", 500, 0, 100, 0.5, 0.2, 0, 3, 4}},
        {"TTNK", {"TTNK", 1200, 0, 300, 1.3, 1.3, 1.3, 6, 3}},
        {"HARV", {"HARV", 1400, 0, 1000, 0.2, 0.2, 0, 4, 2, false, 1, 1, true}},
        {"SMCV", {"SMCV", 3000, 0, 1000, 0, 0, 0, 0, 2, false, 1, 1, false, true}},
        {"ZEP", {"ZEP", 2000, 0, 1000, 3.0, 2.0, 0, 5, 1, false, 1, 1, false, false, false, true}},
        {"SCHP", {"SCHP", 1000, 0, 200, 1.5, 1.0, 0, 7, 2}},
        {"SAPC", {"SAPC", 800, 0, 300, 0.1, 0.2, 0, 0, 2}},
        {"TRACK", {"TRACK", 600, 0, 200, 0.3, 1.5, 2.0, 6, 3}},
        {"NABNKR2", {"NABNKR2", 500, 0, 600, 0.3, 1.5, 0, 5, 0, true, 1, 1, false, false, true}},
        {"DTRUCK", {"DTRUCK", 1500, 0, 300, 0, 0, 0, 0, 2}},
        // ---- Allied units (enemy evaluation)
        {"E1", {"E1", 200, 0, 125, 0.6, 0.8, 0.8, 5, 1}},
        {"GGI", {"GGI", 400, 0, 125, 1.2, 0.5, 1.5, 6, 1}},
        {"ADOG", {"ADOG", 200, 0, 100, 0, 2, 0, 3, 2}},
        {"SNIPE", {"SNIPE", 600, 0, 100, 0.1, 3, 0, 7, 1}},
        {"TANY", {"TANY", 1000, 0, 125, 1.5, 2, 0, 5, 1}},
        {"JUMPJET", {"JUMPJET", 600, 0, 125, 0.8, 0.8, 1.0, 5, 3}},
        {"CLEG", {"CLEG", 1500, 0, 125, 1.5, 0.3, 0, 5, 1}},
        {"SPY", {"SPY", 500, 0, 100, 0, 0, 0, 0, 1}},
        {"MTNK", {"MTNK", 700, 0, 300, 0.9, 0.4, 0, 5, 3}},
        {"FV", {"FV", 600, 0, 200, 0.6, 1.0, 2.0, 6, 3}},
        {"SREF", {"SREF", 1200, 0, 200, 2.2, 0.4, 0, 9, 2}},
        {"MGTK", {"MGTK", 1000, 0, 200, 1.4, 0.8, 0, 6, 2}},
        {"CMIN", {"CMIN", 1400, 0, 1000, 0, 0, 0, 0, 2, false, 1, 1, true}},
        {"AMCV", {"AMCV", 3000, 0, 1000, 0, 0, 0, 0, 2, false, 1, 1, false, true}},
        {"ORCA", {"ORCA", 1200, 0, 200, 1.5, 0.8, 0, 5, 4, false, 1, 1, false, false, false, true}},
        {"BEAG", {"BEAG", 1200, 0, 200, 2.0, 0.8, 0, 5, 4, false, 1, 1, false, false, false, true}},
        {"DRON", {"DRON", 600, 0, 200, 0.7, 0.5, 0, 5, 3}},
        // ---- Yuri units
        {"INIT", {"INIT", 200, 0, 100, 0.8, 0.9, 0, 5, 1}},
        {"BRUTE", {"BRUTE", 500, 0, 300, 0.8, 2.0, 0, 1, 2}},
        {"LTNK", {"LTNK", 700, 0, 250, 0.8, 0.8, 0, 5, 3}},
        {"YTNK", {"YTNK", 700, 0, 250, 0.6, 1.5, 2.0, 5, 3}},
        {"MIND", {"MIND", 1750, 0, 400, 1.5, 1.5, 0, 6, 2}},
        {"DISK", {"DISK", 1750, 0, 400, 2.0, 1.5, 1.5, 6, 3, false, 1, 1, false, false, false, true}},
        {"YURI", {"YURI", 1200, 0, 100, 1.5, 2, 0, 6, 1}},
        {"VIRUS", {"VIRUS", 600, 0, 100, 0.2, 3, 0, 7, 1}},
        {"SMIN", {"SMIN", 1400, 0, 1000, 0.2, 0.2, 0, 4, 2, false, 1, 1, true}},
        {"PCV", {"PCV", 3000, 0, 1000, 0, 0, 0, 0, 2, false, 1, 1, false, true}},
        {"BSUB", {"BSUB", 2000, 0, 600, 1.5, 0.5, 0, 7, 2}},
        // ---- Enemy structures (targets)
        {"GACNST", {"GACNST", 3000, 0, 1000, 0, 0, 0, 0, 0, true, 3, 3}},
        {"YACNST", {"YACNST", 3000, 0, 1000, 0, 0, 0, 0, 0, true, 3, 3}},
        {"GAREFN", {"GAREFN", 2000, 0, 900, 0, 0, 0, 0, 0, true, 4, 3}},
        {"YAREFN", {"YAREFN", 2000, 0, 900, 0, 0, 0, 0, 0, true, 4, 3}},
        {"GAWEAP", {"GAWEAP", 2000, 0, 1000, 0, 0, 0, 0, 0, true, 4, 3}},
        {"YAWEAP", {"YAWEAP", 2000, 0, 1000, 0, 0, 0, 0, 0, true, 4, 3}},
        {"GAPOWR", {"GAPOWR", 800, 0, 700, 0, 0, 0, 0, 0, true, 2, 2}},
        {"GAPWR", {"GAPWR", 800, 0, 700, 0, 0, 0, 0, 0, true, 2, 2}},
        {"YAPOWR", {"YAPOWR", 600, 0, 700, 0, 0, 0, 0, 0, true, 2, 2}},
        {"GAPILE", {"GAPILE", 500, 0, 600, 0, 0, 0, 0, 0, true, 2, 2}},
        {"YABRCK", {"YABRCK", 500, 0, 600, 0, 0, 0, 0, 0, true, 2, 2}},
        {"GAAIRC", {"GAAIRC", 1000, 0, 800, 0, 0, 0, 0, 0, true, 2, 2}},
        {"GATECH", {"GATECH", 2000, 0, 900, 0, 0, 0, 0, 0, true, 3, 2}},
        {"YATECH", {"YATECH", 2000, 0, 900, 0, 0, 0, 0, 0, true, 3, 2}},
        {"GADEPT", {"GADEPT", 800, 0, 800, 0, 0, 0, 0, 0, true, 3, 3}},
        {"GAPILL", {"GAPILL", 500, 0, 400, 0.5, 1.5, 0, 5, 0, true, 1, 1, false, false, true}},
        {"NASAM", {"NASAM", 1000, 0, 400, 0, 0, 2.5, 8, 0, true, 2, 1, false, false, true}},
        {"GTGCAN", {"GTGCAN", 2000, 0, 600, 3.0, 1.5, 0, 9, 0, true, 2, 2, false, false, true}},
        {"GAGAP", {"GAGAP", 1000, 0, 600, 0, 0, 0, 0, 0, true, 1, 1}},
        {"CAOILD", {"CAOILD", 0, 0, 600, 0, 0, 0, 0, 0, true, 1, 1}},
        {"YAGGUN", {"YAGGUN", 1000, 0, 400, 0.4, 2.0, 2.5, 7, 0, true, 1, 1, false, false, true}},
        {"YAPSYT", {"YAPSYT", 1500, 0, 600, 2.0, 2.0, 0, 7, 0, true, 1, 1, false, false, true}},
    };
    auto it = T.find(id);
    return it == T.end() ? nullptr : &it->second;
}

inline bool is_mcv(std::string_view t) { return t == "SMCV" || t == "AMCV" || t == "PCV"; }
inline bool is_harvester(std::string_view t) { return t == "HARV" || t == "CMIN" || t == "SMIN"; }
inline bool is_conyard(std::string_view t) { return t == "NACNST" || t == "GACNST" || t == "YACNST"; }

// Known 1v1 spawn pairs of the four ladder maps (public evaluation doc).
struct SpawnInfo { int x, y; const char* map; int ex, ey; };
inline constexpr SpawnInfo kSpawns[] = {
    {39, 82, "ice", 146, 76}, {146, 76, "ice", 39, 82},
    {79, 109, "hail-mary", 89, 61}, {89, 61, "hail-mary", 79, 109},
    {41, 91, "egypt", 91, 41}, {91, 41, "egypt", 41, 91},
    {56, 81, "dune", 82, 54}, {82, 54, "dune", 56, 81},
};

inline bool is_infiltrator(std::string_view t) { return t == "ENGINEER" || t == "SENGINEER" || t == "SPY" || t == "TANY" || t == "BORIS" || t == "IVAN" || t == "SEAL"; }

}  // namespace pol
