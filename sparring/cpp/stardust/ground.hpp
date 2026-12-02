#ifndef RA_STARDUST_GROUND_HPP
#define RA_STARDUST_GROUND_HPP

#include "ra_shared.hpp"

namespace stardust {
using ra_sparring::SV;
using ra_sparring::one_of;

enum class Armor { None, Flak, Plate, Light, Medium, Heavy, Building };
enum class Warhead { Approximate, SmallArms, DeployedRifle, Cannon, GuardMissile, Electric, Sniper, HighExplosive };

struct GroundRules {
    SV type;
    int speed;
    int strength;
    Armor armor;
    double range;
    double damage;
    int reload;
    Warhead warhead;
};

// Stock YR rules for the common land units. Units with unusual weapons or
// secondary targets retain the shared weapon profile for those engagements.
inline const GroundRules* ground_rules(SV type, bool deployed = false) {
    static constexpr GroundRules deployedRifle{"E1", 0, 125, Armor::None, 5, 25, 15, Warhead::DeployedRifle};
    static constexpr GroundRules deployedGuardian{"GGI", 0, 100, Armor::None, 8, 40, 40, Warhead::GuardMissile};
    static constexpr GroundRules deployedDesolator{"DESO", 0, 150, Armor::Plate, 7, 80, 40, Warhead::Approximate};
    if (deployed && type == "E1") return &deployedRifle;
    if (deployed && type == "GGI") return &deployedGuardian;
    if (deployed && type == "DESO") return &deployedDesolator;
    static constexpr GroundRules rules[] = {
        {"E1", 4, 125, Armor::None, 4, 15, 20, Warhead::SmallArms},
        {"E2", 4, 125, Armor::Flak, 4, 15, 25, Warhead::SmallArms},
        {"INIT", 4, 100, Armor::None, 4.5, 25, 15, Warhead::Approximate},
        {"GGI", 3, 100, Armor::None, 4, 15, 20, Warhead::SmallArms},
        {"SNIPE", 4, 125, Armor::None, 14, 125, 150, Warhead::Sniper},
        {"FLAKT", 4, 100, Armor::None, 5, 20, 20, Warhead::Approximate},
        {"DESO", 4, 150, Armor::Plate, 6, 125, 50, Warhead::Approximate},
        {"SHK", 4, 130, Armor::Plate, 3, 50, 60, Warhead::Approximate},
        {"DOG", 8, 100, Armor::None, 1.5, 30, 30, Warhead::Approximate},
        {"ADOG", 8, 100, Armor::None, 1.5, 30, 30, Warhead::Approximate},
        {"FV", 10, 200, Armor::Light, 6, 50, 50, Warhead::HighExplosive},
        {"MTNK", 7, 300, Armor::Heavy, 5, 65, 60, Warhead::Cannon},
        {"HTNK", 6, 400, Armor::Heavy, 5.75, 90, 65, Warhead::Cannon},
        {"LTNK", 7, 300, Armor::Heavy, 5, 65, 60, Warhead::Cannon},
        {"TNKD", 5, 400, Armor::Heavy, 5, 150, 70, Warhead::Approximate},
        {"TTNK", 6, 300, Armor::Heavy, 4, 135, 75, Warhead::Electric},
        {"YTNK", 6, 210, Armor::Light, 6, 25, 16, Warhead::Approximate},
        {"DRON", 10, 100, Armor::Light, 1.83, 50, 60, Warhead::Approximate},
        {"HARV", 4, 1000, Armor::Medium, 5.5, 0, 1, Warhead::Approximate},
        {"CMIN", 4, 1000, Armor::Medium, 0, 0, 1, Warhead::Approximate},
        {"V3", 4, 150, Armor::Light, 18, 0, 1, Warhead::Approximate},
        {"SREF", 4, 150, Armor::Light, 10, 0, 1, Warhead::Approximate},
        {"SCHD", 0, 225, Armor::Light, 12, 110, 90, Warhead::HighExplosive},
        {"MGTK", 7, 200, Armor::Light, 7, 100, 70, Warhead::Approximate},
        {"TESLA", 0, 600, Armor::Building, 7, 200, 80, Warhead::Electric},
        {"GTGCAN", 0, 900, Armor::Building, 15, 150, 120, Warhead::Approximate},
        {"GAPILL", 0, 400, Armor::Building, 5.5, 50, 26, Warhead::SmallArms},
        {"NALASR", 0, 400, Armor::Building, 5.5, 50, 26, Warhead::SmallArms},
    };
    for (const auto& row : rules) if (row.type == type) return &row;
    return nullptr;
}

inline double armor_multiplier(Warhead warhead, Armor armor) {
    constexpr double modifiers[][7] = {
        {1, 1, 1, 1, 1, 1, 1},
        {1, .8, .8, .5, .25, .25, .5},
        {1, 1, 1, .6, .4, .4, .5},
        {.25, .15, .15, .75, 1, 1, .45},
        {.2, .2, .2, 1, .5, 1, .1},
        {1, 1, 1, .85, 1, 1, .5},
        {2, 1, 1, .01, .01, .01, .01},
        {1, 1, 1, .7, .7, .35, .4},
    };
    return modifiers[static_cast<int>(warhead)][static_cast<int>(armor)];
}

inline bool line_infantry(SV type) {
    return one_of(type, {"E1", "E2", "INIT", "GGI", "FLAKT", "DESO", "SHK", "SNIPE", "VIRUS", "YURI", "YURIPR"});
}

} // namespace stardust
#endif
