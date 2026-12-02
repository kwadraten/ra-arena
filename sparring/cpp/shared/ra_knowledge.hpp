// =============================================================================
// ra_knowledge.hpp — static rules.md knowledge for RA Arena C++ sparring bots.
//
// Rules facts are derived from retail Yuri's Revenge rulesmd.ini and the
// former local Iron bot's estimates. Historical line numbers below refer to
// the archived bot's knowledge table, not to an active source dependency.
//
// Shared contract (do not break):
//   namespace ra_sparring {
//       struct Facts { double range; int cost; std::string_view role;
//                      std::array<int,4> vs; /* inf, arm, bld, air */ ... };
//       const Facts& facts(std::string_view type);
//   }
//   vs element order is FIXED: [0]=infantry [1]=armor/vehicle [2]=building
//   [3]=air. Values: 2 = strong, 1 = normal, 0 = useless (rough Verses tier).
//
// Unknown types: facts()/naval_facts()/building_facts() never fail — they
// return documented defaults (unknown_facts / unknown_naval_facts /
// unknown_building_facts). Call find()/find_building() when the distinction
// matters; is_known()/is_known_building() are the cheap predicates.
// =============================================================================
#pragma once

#include <algorithm>
#include <array>
#include <cstddef>
#include <string_view>
#include <unordered_map>

namespace ra_sparring {

// ---------------------------------------------------------------------------
// Facts — one row of the static unit/building knowledge table.
// Unit fields mirror Lua `u()/inf()/veh()` (knowledge.lua L69-89);
// building fields mirror `b()` (L186-194). A single struct serves both so the
// required contract stays exactly `facts(std::string_view) -> const Facts&`.
// ---------------------------------------------------------------------------
struct Facts {
    // ---- required contract fields ----
    double range = 0.0;            // rough weapon range in cells; 0 = melee/none
    int cost = 0;                  // build cost in credits
    std::string_view role;         // brawler|flanker|aa|artillery|medic|agent|
                                   // transport|aircraft|economy|miner|spy|
                                   // special|mcv ; for buildings: their kind
    std::array<int, 4> vs{0, 0, 0, 0}; // {inf, arm, bld, air}: 2/1/0 tiers
    // ---- unit extensions ----
    std::string_view speed;        // "fast"|"med"|"slow" ("" when unset)
    int maxHp = 0;                 // retail Strength (Lua K.maxHp, L335-365)
    bool infantry = false;
    bool crushable = true;         // u() default; veh() forces false
    bool crusher = false;          // can crush infantry
    bool moveFire = false;         // can fire while moving
    bool pad = false;              // helipad aircraft, must re-arm
    bool naval = false;            // entry lives in the naval table
    std::string_view armorClass;   // rules armor class when Lua specifies one
    // ---- building extensions ----
    bool isBuilding = false;
    int power = 0;                 // + produces, - consumes
    std::string_view kind;         // power|refinery|production|tech|defense|
                                   // radar|repair|economy|dock|support|conyard
    int armor = 0;                 // wood|steel|concrete-ish tier 1..3
    int retention = 0;             // sell-value tier from K.retention (L181-182)
    bool powered = false;          // Lua `powered` flag, only where specified
};

// ---------------------------------------------------------------------------
// Target class for vs[] indexing (Lua L33-36: classes/flying/targetClass).
// ---------------------------------------------------------------------------
enum class Target : int { Inf = 0, Arm = 1, Bld = 2, Air = 3 };

// ---------------------------------------------------------------------------
// Documented defaults for unknown types.
//   unknown_facts():        generic vehicle-like brawler — cost 800 (the
//                           patientScore fallback), vs {1,1,1,0} (u() default),
//                           role "brawler" (roleOf fallback), range 5 / "med"
//                           as neutral mid-tier picks.
//   unknown_naval_facts():  same brawler default, naval = true.
//   unknown_building_facts(): kind "other", armor 2 (b() default), retention
//                           10 (retention.other), unarmed.
// ---------------------------------------------------------------------------
inline const Facts& unknown_facts() {
    static const Facts f{.range = 5, .cost = 800, .role = "brawler",
                         .vs = {1, 1, 1, 0}, .speed = "med",
                         .crushable = false};
    return f;
}
inline const Facts& unknown_naval_facts() {
    static const Facts f{.range = 5, .cost = 800, .role = "brawler",
                         .vs = {1, 1, 1, 0}, .speed = "med",
                         .crushable = false, .naval = true};
    return f;
}
inline const Facts& unknown_building_facts() {
    static const Facts f{.role = "other", .crushable = false, .isBuilding = true,
                         .kind = "other", .armor = 2, .retention = 10};
    return f;
}

namespace detail {

// Lua u()/inf()/veh() spec builders (L69-89). Every table literal is fully
// explicit — no hidden defaults — so each line reads like the Lua source.
constexpr Facts mk(std::string_view role, int cost, Facts s) noexcept {
    s.role = role;
    s.cost = cost;
    return s;
}
constexpr Facts inf(std::string_view role, int cost, Facts s) noexcept {
    s = mk(role, cost, s);
    s.infantry = true;
    return s;
}
constexpr Facts veh(std::string_view role, int cost, Facts s) noexcept {
    s = mk(role, cost, s);
    s.crushable = false;
    s.infantry = false;
    return s;
}
constexpr Facts bldg(int cost, int power, std::string_view kind, int armor,
                     Facts s) noexcept {
    s.cost = cost;
    s.power = power;
    s.kind = kind;
    s.role = kind;      // buildings expose kind through `role`
    s.armor = armor;
    s.isBuilding = true;
    s.crushable = false;
    return s;
}

} // namespace detail

// ===========================================================================
// Land/air units — Lua K.units (L91-161) plus engineer aliases (L30, L164).
// maxHp merged from K.maxHp (L335-365) so one lookup gives cost/role/hp.
// ===========================================================================
inline const std::unordered_map<std::string_view, Facts>& unit_table() {
    static const std::unordered_map<std::string_view, Facts> t = {
        // ================= Allied infantry (L93-107) =================
        {"ADOG", detail::inf("flanker", 200,
            Facts{.range = 1, .vs = {2, 0, 0, 0}, .speed = "fast", .maxHp = 100,
                  .crushable = false})},
        {"E1", detail::inf("brawler", 200,
            Facts{.range = 4, .vs = {1, 0, 1, 0}, .speed = "med", .maxHp = 125})},
        // GGI range is the DEPLOYED missile range (8, retail MissileLauncher):
        // contacts carry no deploy state, and the deployed form is the one that
        // dictates tank engagement rules. 40 dmg @ 100% vs heavy, ROF 40 means
        // a deployed GGI out-damages AND outranges a grizzly — tanks must never
        // trade inside that zone of control.
        {"GGI", detail::inf("brawler", 400,
            Facts{.range = 8, .vs = {1, 2, 1, 2}, .speed = "slow", .maxHp = 130})},
        {"ENGINEER", detail::inf("agent", 500,
            Facts{.range = 0, .vs = {0, 0, 0, 0}, .speed = "med", .maxHp = 75})},
        {"SNIPE", detail::inf("artillery", 600,                     // Britain
            Facts{.range = 14, .vs = {2, 0, 0, 0}, .speed = "slow", .maxHp = 125})},
        {"SPY", detail::inf("spy", 1000,
            Facts{.range = 0, .vs = {0, 0, 0, 0}, .speed = "med", .maxHp = 100})},
        {"JUMPJET", detail::inf("aircraft", 600,
            Facts{.range = 5, .vs = {2, 1, 1, 1}, .speed = "fast", .maxHp = 125})},
        {"CLEG", detail::inf("special", 1500,
            Facts{.range = 5, .vs = {1, 2, 1, 0}, .speed = "fast", .maxHp = 125,
                  .crushable = false})},
        {"TANY", detail::inf("special", 1500,
            Facts{.range = 6, .vs = {2, 0, 2, 0}, .speed = "med", .maxHp = 125,
                  .crushable = false})},
        {"GHOST", detail::inf("special", 1000,                      // navy seal (YR id)
            Facts{.range = 5, .vs = {2, 0, 2, 0}, .speed = "med", .maxHp = 125,
                  .crushable = false})},
        // ================= Soviet infantry (L109-116) =================
        {"DOG", detail::inf("flanker", 200,
            Facts{.range = 1, .vs = {2, 0, 0, 0}, .speed = "fast", .maxHp = 100,
                  .crushable = false})},
        {"E2", detail::inf("brawler", 100,
            Facts{.range = 4, .vs = {1, 0, 1, 0}, .speed = "med", .maxHp = 125})},
        {"FLAKT", detail::inf("aa", 300,
            Facts{.range = 5, .vs = {1, 0, 0, 1}, .speed = "med", .maxHp = 100})},
        {"TERROR", detail::inf("special", 200,                      // Cuba terrorist
            Facts{.range = 1, .vs = {2, 1, 0, 0}, .speed = "fast", .maxHp = 100})},
        {"DESO", detail::inf("special", 600,                        // Iraq
            Facts{.range = 6, .vs = {2, 1, 0, 0}, .speed = "med", .maxHp = 150,
                  .crushable = false})},
        {"IVAN", detail::inf("special", 600,                        // crazy ivan
            Facts{.range = 1, .vs = {1, 1, 1, 0}, .speed = "med", .maxHp = 125})},
        {"SHK", detail::inf("special", 500,                         // shock trooper
            Facts{.range = 5, .vs = {1, 2, 0, 0}, .speed = "med", .maxHp = 230,
                  .crushable = false})},
        {"BORIS", detail::inf("special", 1500,
            Facts{.range = 7, .vs = {2, 1, 2, 0}, .speed = "med", .maxHp = 150,
                  .crushable = false})},
        // ================= Yuri infantry (L118-123) =================
        {"INIT", detail::inf("brawler", 200,
            Facts{.range = 5, .vs = {1, 0, 1, 0}, .speed = "med", .maxHp = 125})},
        {"BRUTE", detail::inf("flanker", 500,
            Facts{.range = 1, .vs = {1, 1, 0, 0}, .speed = "fast", .maxHp = 300,
                  .crushable = false})},
        {"VIRUS", detail::inf("artillery", 700,
            Facts{.range = 11, .vs = {2, 0, 0, 0}, .speed = "slow", .maxHp = 100})},
        {"YURI", detail::inf("special", 800,                        // yuri clone
            Facts{.range = 7, .vs = {2, 1, 0, 0}, .speed = "med", .maxHp = 100,
                  .crushable = false})},
        {"YURIPR", detail::inf("special", 1500,                     // yuri prime
            Facts{.range = 7, .vs = {2, 2, 2, 0}, .speed = "med", .maxHp = 200,
                  .crushable = false})},
        {"SLAV", detail::inf("economy", 10,                         // slave miner worker
            Facts{.range = 1, .vs = {0, 0, 0, 0}, .speed = "slow", .maxHp = 125})},
        // ================= Allied vehicles (L125-132) =================
        {"AMCV", detail::veh("mcv", 3000,
            Facts{.range = 0, .vs = {1, 1, 1, 0}, .speed = "slow", .maxHp = 1000})},
        {"CMIN", detail::veh("miner", 1400,     // unarmed; only a contact/crush threat
            Facts{.range = 0, .vs = {0, 0, 0, 0}, .speed = "med", .maxHp = 1000,
                  .crusher = true, .armorClass = "medium"})},
        {"FV", detail::veh("aa", 600,
            Facts{.range = 6, .vs = {1, 0, 0, 2}, .speed = "fast", .maxHp = 200,
                  .moveFire = true})},
        {"MTNK", detail::veh("brawler", 700,                        // grizzly
            Facts{.range = 5, .vs = {1, 2, 1, 0}, .speed = "med", .maxHp = 300,
                  .crusher = true})},
        {"MGTK", detail::veh("brawler", 1000,                       // mirage
            Facts{.range = 7, .vs = {1, 2, 1, 0}, .speed = "med", .maxHp = 200,
                  .crusher = true})},
        {"SREF", detail::veh("artillery", 1200,                     // prism tank
            Facts{.range = 10, .vs = {1, 1, 2, 0}, .speed = "slow", .maxHp = 150})},
        {"BFRT", detail::veh("brawler", 2000,                       // battle fortress
            Facts{.range = 5, .vs = {1, 2, 1, 0}, .speed = "slow", .maxHp = 600,
                  .crusher = true, .moveFire = true})},
        {"TNKD", detail::veh("brawler", 900,     // Germany tank destroyer
            Facts{.range = 5, .vs = {1, 2, 0, 0}, .speed = "slow", .maxHp = 400,
                  .crusher = true})},
        // ================= Soviet vehicles (L134-142) =================
        {"SMCV", detail::veh("mcv", 3000,
            Facts{.range = 0, .vs = {1, 1, 1, 0}, .speed = "slow", .maxHp = 1000})},
        {"HARV", detail::veh("miner", 1400,                         // war miner, armed
            Facts{.range = 5.5, .vs = {1, 1, 0, 0}, .speed = "slow", .maxHp = 1000,
                  .crusher = true})},
        {"HTK", detail::veh("aa", 500,
            Facts{.range = 5, .vs = {1, 0, 0, 2}, .speed = "fast", .maxHp = 180,
                  .crusher = true, .moveFire = true})},
        {"HTNK", detail::veh("brawler", 900,                        // rhino
            Facts{.range = 5.75, .vs = {1, 2, 1, 0}, .speed = "med", .maxHp = 400,
                  .crusher = true})},
        {"TTNK", detail::veh("brawler", 1200,    // Russia tesla tank
            Facts{.range = 4, .vs = {1, 2, 1, 0}, .speed = "med", .maxHp = 300,
                  .crusher = true})},
        {"DRON", detail::veh("flanker", 500,     // terror drone, uncrushable
            Facts{.range = 2, .vs = {0, 2, 0, 0}, .speed = "fast", .maxHp = 100})},
        {"V3", detail::veh("artillery", 800,
            Facts{.range = 18, .vs = {0, 1, 2, 0}, .speed = "slow", .maxHp = 150})},
        {"APOC", detail::veh("brawler", 1750,
            Facts{.range = 5.75, .vs = {1, 2, 2, 1}, .speed = "slow", .maxHp = 800,
                  .crusher = true})},
        {"DTRUCK", detail::veh("special", 1500,                     // Libya demo truck
            Facts{.range = 1, .vs = {1, 1, 2, 0}, .speed = "med", .maxHp = 150})},
        // ================= Yuri vehicles (L144-150) =================
        {"PCV", detail::veh("mcv", 3000,        // yuri MCV (retail id!)
            Facts{.range = 0, .vs = {1, 1, 1, 0}, .speed = "slow", .maxHp = 1000})},
        {"SMIN", detail::veh("miner", 1750,                         // slave miner
            Facts{.range = 5.5, .vs = {1, 1, 0, 0}, .speed = "slow", .maxHp = 2000,
                  .crusher = true})},
        {"LTNK", detail::veh("brawler", 700,                        // lasher
            Facts{.range = 5, .vs = {1, 2, 1, 0}, .speed = "med", .maxHp = 300,
                  .crusher = true})},
        {"YTNK", detail::veh("aa", 600,                             // gattling tank
            Facts{.range = 6, .vs = {2, 1, 0, 2}, .speed = "med", .maxHp = 300,
                  .moveFire = true})},
        {"TELE", detail::veh("artillery", 1000,                     // magnetron
            Facts{.range = 12, .vs = {0, 1, 2, 0}, .speed = "slow", .maxHp = 150})},
        {"MIND", detail::veh("special", 1750,                       // mastermind
            Facts{.range = 6, .vs = {2, 2, 0, 0}, .speed = "slow", .maxHp = 600,
                  .crusher = true})},
        {"CAOS", detail::veh("flanker", 1000,                       // chaos drone
            Facts{.range = 3, .vs = {1, 1, 0, 0}, .speed = "fast", .maxHp = 130})},
        // ================= Aircraft (produced) (L152-160) =================
        {"ORCA", detail::veh("aircraft", 1200,                      // harrier
            Facts{.range = 6, .vs = {0, 2, 1, 0}, .speed = "fast", .maxHp = 150,
                  .pad = true})},
        {"BEAG", detail::veh("aircraft", 1200,    // black eagle, Korea
            Facts{.range = 6, .vs = {0, 2, 1, 0}, .speed = "fast", .maxHp = 200,
                  .pad = true})},
        {"SHAD", detail::veh("transport", 1000,                     // nighthawk
            Facts{.range = 6, .vs = {1, 0, 0, 0}, .speed = "fast", .maxHp = 175})},
        {"SCHP", detail::veh("artillery", 1100,                     // siege chopper
            Facts{.range = 6, .vs = {1, 1, 1, 0}, .speed = "fast", .maxHp = 225})},
        {"ZEP", detail::veh("aircraft", 2000,                       // kirov
            Facts{.range = 1.5, .vs = {1, 1, 2, 0}, .speed = "slow", .maxHp = 2000})},
        {"DISK", detail::veh("aircraft", 1750,                      // floating disc
            Facts{.range = 7, .vs = {1, 1, 1, 0}, .speed = "fast", .maxHp = 600})},
        {"LCRF", detail::veh("transport", 900,
            Facts{.range = 0, .vs = {0, 0, 0, 0}, .speed = "fast", .maxHp = 300})},
        {"SAPC", detail::veh("transport", 900,
            Facts{.range = 0, .vs = {0, 0, 0, 0}, .speed = "fast", .maxHp = 300})},
        {"YHVR", detail::veh("transport", 900,
            Facts{.range = 0, .vs = {0, 0, 0, 0}, .speed = "fast", .maxHp = 300})},
        // ---- engineer aliases (L30, L164): same rules as ENGINEER ----
        {"SENGINEER", detail::inf("agent", 500,
            Facts{.range = 0, .vs = {0, 0, 0, 0}, .speed = "med", .maxHp = 75})},
        {"YENGINEER", detail::inf("agent", 500,
            Facts{.range = 0, .vs = {0, 0, 0, 0}, .speed = "med", .maxHp = 75})},
    };
    return t;
}

// ===========================================================================
// Naval units — Lua K.navalUnits (L166-176). Planned separately from the land
// army; last-stand spending still needs hull prices and weapon roles.
// ===========================================================================
inline const std::unordered_map<std::string_view, Facts>& naval_table() {
    static const std::unordered_map<std::string_view, Facts> t = {
        {"DEST", detail::veh("brawler", 1000,
            Facts{.range = 8, .vs = {1, 1, 1, 0}, .maxHp = 600, .naval = true})},
        {"CARRIER", detail::veh("artillery", 2000,
            Facts{.range = 25, .vs = {1, 2, 2, 0}, .naval = true})},
        {"DRED", detail::veh("artillery", 2000,
            Facts{.range = 25, .vs = {1, 2, 2, 0}, .maxHp = 800, .naval = true})},
        {"BSUB", detail::veh("artillery", 2000,
            Facts{.range = 20, .vs = {1, 2, 2, 0}, .naval = true})},
        {"SUB", detail::veh("brawler", 1000,
            Facts{.range = 7, .vs = {0, 2, 0, 0}, .naval = true})},
        {"AEGIS", detail::veh("aa", 1200,
            Facts{.range = 12, .vs = {0, 0, 0, 2}, .maxHp = 800, .naval = true})},
        {"HYD", detail::veh("aa", 600,
            Facts{.range = 6, .vs = {1, 1, 0, 1}, .maxHp = 400, .naval = true})},
    };
    return t;
}

// ===========================================================================
// Buildings — Lua K.bldgs (L196-243). retention resolved from K.retention
// (L181-182) at table-build time, armor tier default 2 as in b() (L192).
// ===========================================================================
inline int retention_of(std::string_view kind);

inline const std::unordered_map<std::string_view, Facts>& building_table() {
    static const auto t = [] {
        std::unordered_map<std::string_view, Facts> m = {
            // ---- Naval yards (L197) ----
            {"GAYARD", detail::bldg(1000, -25, "dock", 2, Facts{})},
            {"NAYARD", detail::bldg(1000, -20, "dock", 2, Facts{})},
            {"YAYARD", detail::bldg(1000, -25, "dock", 2, Facts{})},
            // ---- Allied (L199-214) ----
            {"GACNST", detail::bldg(3000, 0, "conyard", 3,
                Facts{.maxHp = 1000})},
            {"GAPOWR", detail::bldg(800, 200, "power", 1,
                Facts{.maxHp = 750})},
            {"GAREFN", detail::bldg(2000, -50, "refinery", 2,
                Facts{.maxHp = 1000})},
            {"GAPILE", detail::bldg(500, -10, "production", 1,
                Facts{.maxHp = 500})},
            {"GAWEAP", detail::bldg(2000, -25, "production", 2,
                Facts{.maxHp = 1000})},
            {"GAAIRC", detail::bldg(1000, -50, "radar", 1,
                Facts{.maxHp = 600})},
            {"GATECH", detail::bldg(2000, -100, "tech", 1,
                Facts{.maxHp = 500})},
            {"GADEPT", detail::bldg(800, -25, "repair", 2,
                Facts{.maxHp = 1200})},
            {"GAOREP", detail::bldg(2500, -200, "economy", 2,
                Facts{.maxHp = 900})},
            {"GAPILL", detail::bldg(500, 0, "defense", 1,
                Facts{.vs = {2, 0, 0, 0}, .maxHp = 400})},              // powered=false in Lua
            {"ATESLA", detail::bldg(1500, -75, "defense", 2,            // prism tower
                Facts{.range = 8, .vs = {0, 2, 0, 0}, .maxHp = 600, .powered = true})},
            {"GTGCAN", detail::bldg(2000, -100, "defense", 2,           // grand cannon, France
                Facts{.range = 15, .vs = {0, 2, 2, 0}, .maxHp = 900, .powered = true})},
            {"NASAM", detail::bldg(1000, -50, "defense", 1,             // patriot missiles (retail id!)
                Facts{.range = 12, .vs = {0, 0, 0, 2}, .maxHp = 900, .powered = true})},
            {"GAGAP", detail::bldg(1500, -100, "support", 1,
                Facts{.maxHp = 900})},
            {"GAROBO", detail::bldg(600, -100, "support", 1,            // robot control center
                Facts{.maxHp = 600, .powered = true})},
            {"AMRADR", detail::bldg(1000, -50, "radar", 1,              // airforce command
                Facts{.maxHp = 600})},
            // ---- Soviet (L216-229) ----
            {"NACNST", detail::bldg(3000, 0, "conyard", 3,
                Facts{.maxHp = 1000})},
            {"NAPOWR", detail::bldg(600, 150, "power", 1,
                Facts{.maxHp = 750})},
            {"NANRCT", detail::bldg(2000, 2000, "power", 2,
                Facts{.maxHp = 1000})},
            {"NAREFN", detail::bldg(2000, -50, "refinery", 2,
                Facts{.maxHp = 1000})},
            {"NAHAND", detail::bldg(500, -10, "production", 1,
                Facts{.maxHp = 500})},
            {"NAWEAP", detail::bldg(2000, -25, "production", 2,
                Facts{.maxHp = 1000})},
            {"NARADR", detail::bldg(1000, -50, "radar", 1,
                Facts{.maxHp = 1000, .powered = true})},
            {"NATECH", detail::bldg(2000, -100, "tech", 1,
                Facts{.maxHp = 500})},
            {"NADEPT", detail::bldg(800, -20, "repair", 2,
                Facts{.maxHp = 1200})},
            {"NAINDP", detail::bldg(2500, -100, "economy", 2,
                Facts{.maxHp = 1000})},
            {"NALASR", detail::bldg(500, 0, "defense", 1,               // sentry gun
                Facts{.range = 5.5, .vs = {1, 1, 0, 0}, .maxHp = 400})}, // powered=false in Lua
            {"NAFLAK", detail::bldg(1000, -50, "defense", 1,            // flak cannon
                Facts{.range = 12, .vs = {0, 0, 0, 2}, .maxHp = 900, .powered = true})},
            {"TESLA", detail::bldg(1500, -75, "defense", 2,             // tesla coil
                Facts{.range = 7, .vs = {2, 2, 0, 0}, .maxHp = 600, .powered = true})},
            {"NABNKR", detail::bldg(500, 0, "defense", 2,
                Facts{.maxHp = 600})},                                   // battle bunker (garrison)
            // ---- Yuri (L231-242) ----
            {"YACNST", detail::bldg(3000, 0, "conyard", 3,
                Facts{.maxHp = 1000})},
            {"YAPOWR", detail::bldg(600, 150, "power", 1,
                Facts{.maxHp = 700})},
            {"YAREFN", detail::bldg(1750, 0, "refinery", 2,             // slave miner structure form
                Facts{.maxHp = 2000})},
            {"YABRCK", detail::bldg(500, -10, "production", 1,
                Facts{.maxHp = 500})},
            {"YAWEAP", detail::bldg(2000, -25, "production", 2,
                Facts{.maxHp = 1000})},
            {"NAPSIS", detail::bldg(1000, -50, "radar", 1,              // psychic radar/sensor
                Facts{.maxHp = 750, .powered = true})},
            {"YATECH", detail::bldg(2000, -100, "tech", 1,
                Facts{.maxHp = 500})},
            {"YADEPT", detail::bldg(800, -25, "repair", 2,
                Facts{.maxHp = 1200})},
            {"YAGRND", detail::bldg(600, -50, "economy", 2,             // grinder; also yuri MCV prereq
                Facts{.maxHp = 900})},
            {"YAGGUN", detail::bldg(1000, -50, "defense", 1,            // gattling cannon
                Facts{.range = 6, .vs = {2, 0, 0, 2}, .maxHp = 810, .powered = true})},
            {"YAPSYT", detail::bldg(1500, -100, "defense", 2,           // psychic tower
                Facts{.range = 7, .vs = {2, 2, 0, 0}, .maxHp = 600, .powered = true})},
            {"NATBNK", detail::bldg(400, 0, "defense", 2,
                Facts{})},                                               // tank bunker (yuri); maxHp not in Lua table
        };
        for (auto& [_, f] : m)
            f.retention = retention_of(f.kind);
        return m;
    }();
    return t;
}

// ---------------------------------------------------------------------------
// Retention tiers (L178-182): redundant/idle 10, auxiliary 30, secondary 60,
// working production 90, income/grid 100, primary construction 120.
// Sale code never infers value from price. Unknown kind -> 10.
// ---------------------------------------------------------------------------
inline int retention_of(std::string_view kind) {
    static const std::unordered_map<std::string_view, int> m = {
        {"other", 10}, {"support", 25}, {"economy", 30}, {"repair", 30},
        {"tech", 35}, {"radar", 40}, {"defense", 55}, {"dock", 90},
        {"production", 90}, {"refinery", 100}, {"power", 100}, {"conyard", 120},
    };
    const auto it = m.find(kind);
    return it == m.end() ? 10 : it->second;
}

// ---------------------------------------------------------------------------
// Narrow lookups retain the separate Lua unit, naval, and building sets.
// The public facts() lookup below searches across them.
// ---------------------------------------------------------------------------
inline const Facts* find(std::string_view type) {
    const auto& t = unit_table();
    const auto it = t.find(type);
    return it == t.end() ? nullptr : &it->second;
}
inline const Facts* find_naval(std::string_view type) {
    const auto& t = naval_table();
    const auto it = t.find(type);
    return it == t.end() ? nullptr : &it->second;
}
inline const Facts& naval_facts(std::string_view type) {
    const Facts* f = find_naval(type);
    return f ? *f : unknown_naval_facts();
}

inline const Facts* find_building(std::string_view type) {
    const auto& t = building_table();
    const auto it = t.find(type);
    return it == t.end() ? nullptr : &it->second;
}
inline const Facts& building_facts(std::string_view type) {
    const Facts* f = find_building(type);
    return f ? *f : unknown_building_facts();
}
inline bool is_known_building(std::string_view type) {
    return find_building(type) != nullptr;
}

// ---------------------------------------------------------------------------
// Transport facts — Lua K.transport / K.unknownTransport (L19-29).
// travel = approximate driving time relative to infantry, not a pathfinder.
// buy only ranks an actually offered product. Captured or map-added vehicles
// rank via observed board candidates, independently of the owning house.
// ---------------------------------------------------------------------------
struct TransportFacts {
    int seats = 0;
    double travel = 0.75;          // K.unknownTransport default (L29)
    bool repairGunner = false;     // FV only: weapon follows the passenger
    bool flies = false;
    int buy = 0;                   // offer price when actually purchasable; 0 = n/a
};
inline const TransportFacts& transport_facts(std::string_view type) {
    static const std::unordered_map<std::string_view, TransportFacts> m = {
        {"FV", TransportFacts{1, .42, /*repairGunner*/ true, false, 600}},
        {"HTK", TransportFacts{5, .52, false, false, 500}},
        {"BFRT", TransportFacts{5, .95}},
        {"SHAD", TransportFacts{5, .38, false, /*flies*/ true}},
        {"HIND", TransportFacts{10, .38, false, true}},
        {"LCRF", TransportFacts{12, .72}}, {"SAPC", TransportFacts{12, .72}},
        {"YHVR", TransportFacts{12, .72}},
        {"BUS", TransportFacts{5, .55}}, {"DDBX", TransportFacts{5, .55}},
        {"PROPA", TransportFacts{5, .55}},
    };
    static const TransportFacts unknown{};   // seats 0, travel .75
    const auto it = m.find(type);
    return it == m.end() ? unknown : it->second;
}

// Unified lookup. Preserve combat roles for armed transports such as FV and
// BFRT. Types listed only in K.transport have no combat data or buy price;
// expose their known transport role without inventing the missing values.
inline const Facts* find_facts(std::string_view type) {
    if (const Facts* f = find(type)) return f;
    if (const Facts* f = find_naval(type)) return f;
    if (const Facts* f = find_building(type)) return f;
    if (transport_facts(type).seats > 0) {
        static constexpr Facts transport{.role = "transport", .crushable = false};
        return &transport; // transport-only types have no buy value in Lua
    }
    return nullptr;
}
inline const Facts& facts(std::string_view type) {
    const Facts* f = find_facts(type);
    return f ? *f : unknown_facts();
}
inline bool is_known(std::string_view type) { return find_facts(type) != nullptr; }

// ---------------------------------------------------------------------------
// IFV (FV) gunner modes — Lua K.gunnerModes / K.gunnerMode (L38-53).
// Retail IFVMode is zero-based (i.e. Ivan mode 7 uses FV Weapon8).
// Ratings are strategy estimates; 'mode' is a rules fact. The SDK exposes
// repair mode only, so other modes need our own confirmed boarding history.
// Only weapon-changing combat passengers appear in gunner_mode() — engineers
// go to the transport lift instead.
// ---------------------------------------------------------------------------
struct GunnerFacts {
    double range = 0.0;
    std::array<int, 4> vs{0, 0, 0, 0}; // {inf, arm, bld, air}; omitted tiers are zero
    bool blast = false;                // suicide/demolition mode
};
// Indexed directly by retail mode number; slots 0,1 are unused in the Lua table.
inline constexpr std::array<GunnerFacts, 17> kGunnerModes{{
    /*0*/ GunnerFacts{},
    /*1*/ GunnerFacts{},
    /*2*/ GunnerFacts{6.0, {2, 1, 1, 0}},
    /*3*/ GunnerFacts{7.0, {2, 1, 1, 0}},
    /*4*/ GunnerFacts{7.0, {2, 0, 0, 0}},
    /*5*/ GunnerFacts{14.0, {2, 0, 0, 0}},
    /*6*/ GunnerFacts{6.0, {2, 2, 1, 0}},
    /*7*/ GunnerFacts{1.0, {2, 2, 2, 0}, true},
    /*8*/ GunnerFacts{1.0, {2, 0, 0, 0}},
    /*9*/ GunnerFacts{7.0, {2, 1, 0, 0}},
    /*10*/ GunnerFacts{6.0, {1, 2, 2, 0}},
    /*11*/ GunnerFacts{1.5, {2, 2, 2, 0}, true},
    /*12*/ GunnerFacts{12.0, {2, 2, 2, 0}},
    /*13*/ GunnerFacts{6.5, {2, 1, 1, 0}},
    /*14*/ GunnerFacts{12.0, {2, 0, 0, 0}},
    /*15*/ GunnerFacts{1.0, {2, 0, 0, 0}},
    /*16*/ GunnerFacts{8.0, {0, 2, 1, 2}},
}};

// Infantry type -> IFV mode number; 0 = not a combat gunner (L51-53).
inline int gunner_mode(std::string_view infantryType) {
    static const std::unordered_map<std::string_view, int> m = {
        {"E1", 2}, {"E2", 2}, {"SPY", 2}, {"FLAKT", 3},
        {"GHOST", 4}, {"TANY", 4}, {"BORIS", 4}, {"PTROOP", 4}, {"CCOMAND", 4},
        {"CLNT", 4}, {"ARND", 4}, {"STLN", 4},
        {"SNIPE", 5}, {"SHK", 6}, {"IVAN", 7}, {"CIVAN", 7}, {"YURI", 8},
        {"DESO", 9}, {"CLEG", 10}, {"TERROR", 11},
        {"COW", 12}, {"ALL", 12}, {"POLARB", 12}, {"JOSH", 12}, {"CAML", 12},
        {"PRES", 12},
        {"INIT", 13}, {"VIRUS", 14}, {"YURIPR", 15}, {"GGI", 16},
    };
    const auto it = m.find(infantryType);
    return it == m.end() ? 0 : it->second;
}
// Mode number -> gunner stats; out-of-table modes return a zeroed row.
inline const GunnerFacts& gunner_facts(int mode) {
    static const GunnerFacts empty{};
    if (mode < 0 || mode >= static_cast<int>(kGunnerModes.size()))
        return empty;
    return kGunnerModes[static_cast<std::size_t>(mode)];
}

// ---------------------------------------------------------------------------
// Mixed-tech: a foreign construction yard is an opportunity, not an unlock by
// itself (L54-61). Work down one affordable, currently offered prerequisite at
// a time; these optional investments must lose to a missing home factory.
// ---------------------------------------------------------------------------
struct MixedTech {
    std::string_view yard;
    std::string_view product;
    std::array<std::string_view, 3> needs{}; // empty string_view = unused slot
    int mode = -1;                           // IFV mode when product boards FV; -1 = n/a
};
inline constexpr std::array<MixedTech, 3> kMixedTech{{
    MixedTech{"NACNST", "IVAN", {"NAHAND", "NARADR", "NAREFN"}, 7},
    MixedTech{"YACNST", "VIRUS", {"YABRCK", "NAPSIS", ""}, 14},
    MixedTech{"GACNST", "FV", {"GAWEAP", "GAPILE", "GAREFN"}, -1},
}};

// ---------------------------------------------------------------------------
// patientScore (L63-67): repair-priority score for a damaged unit.
// health is 0-100; distance in cells. Types absent from K.units cost 800.
// ---------------------------------------------------------------------------
inline double patient_score(std::string_view type, int health, double distance) {
    const double missing = 100.0 - static_cast<double>(health);
    const Facts* unit = find(type); // Lua patientScore reads K.units only
    const int cost = unit ? unit->cost : 800;
    return missing * (0.8 + std::min(cost / 2000.0, 0.9))
           - distance * 1.6;
}

// ---------------------------------------------------------------------------
// Engineer / flying / target-class helpers (L30-36).
// ---------------------------------------------------------------------------
inline bool is_engineer(std::string_view type) {       // K.engineers (L30)
    return type == "ENGINEER" || type == "SENGINEER" || type == "YENGINEER";
}
inline bool is_flying(std::string_view type) {          // `flying` set (L34)
    return type == "JUMPJET" || type == "COSMO" || type == "DISK"
        || type == "ZEP" || type == "SCHP" || type == "SHAD" || type == "HIND";
}
// K.targetClass (L35): flying overrides category; unknown category -> Arm.
inline Target target_class(std::string_view type, std::string_view category) {
    if (is_flying(type))
        return Target::Air;
    if (category == "infantry") return Target::Inf;
    if (category == "vehicle" || category == "naval") return Target::Arm;
    if (category == "building") return Target::Bld;
    if (category == "aircraft") return Target::Air;
    return Target::Arm;
}
// K.effect (L36): vs[] value for this target, 0 when the tier is missing.
inline int effect(const Facts& info, std::string_view type,
                  std::string_view category) {
    return info.vs[static_cast<std::size_t>(target_class(type, category))];
}

// ---------------------------------------------------------------------------
// Building sell/retention keyed by kind is retention_of() above.
// productionLane (L183-185): which lane a production building feeds.
// ---------------------------------------------------------------------------
inline std::string_view production_lane(std::string_view buildingType) {
    static const std::unordered_map<std::string_view, std::string_view> m = {
        {"GAPILE", "infantry"}, {"NAHAND", "infantry"}, {"YABRCK", "infantry"},
        {"GAWEAP", "vehicle"}, {"NAWEAP", "vehicle"}, {"YAWEAP", "vehicle"},
        {"GAAIRC", "aircraft"}, {"AMRADR", "aircraft"},
        {"GAYARD", "naval"}, {"NAYARD", "naval"}, {"YAYARD", "naval"},
    };
    const auto it = m.find(buildingType);
    return it == m.end() ? std::string_view{} : it->second;
}

// ---------------------------------------------------------------------------
// siteValue / captureValue (L31-32): map-structure capture and what capturing
// a building kind is worth.
// ---------------------------------------------------------------------------
inline int site_value(std::string_view type) {          // K.siteValue (L31)
    if (type == "CAOILD") return 42;
    if (type == "CAAIRP") return 50;
    return 0;
}
inline int capture_value(std::string_view kind) {       // K.captureValue (L32)
    static const std::unordered_map<std::string_view, int> m = {
        {"conyard", 58}, {"production", 44}, {"refinery", 35}, {"tech", 38},
        {"power", 20}, {"radar", 25}, {"repair", 22}, {"economy", 32},
    };
    const auto it = m.find(kind);
    return it == m.end() ? 0 : it->second;
}

// ---------------------------------------------------------------------------
// killValue (L245-260): target value of destroying a building — what it denies.
// ---------------------------------------------------------------------------
inline int kill_value(std::string_view type) {
    static const std::unordered_map<std::string_view, int> m = {
        // vehicle production + MCV prereq
        {"GAWEAP", 30}, {"NAWEAP", 30}, {"YAWEAP", 30},
        // MCV prereq + free repair
        {"GADEPT", 22}, {"NADEPT", 22}, {"YADEPT", 22},
        // economy
        {"GAREFN", 20}, {"NAREFN", 20}, {"YAREFN", 20},
        // expansion/rebuild
        {"GACNST", 26}, {"NACNST", 26}, {"YACNST", 26},
        // high-tech prereq
        {"GATECH", 18}, {"NATECH", 18}, {"YATECH", 18},
        {"GAPILE", 12}, {"NAHAND", 12}, {"YABRCK", 12},
        // radar offline
        {"GAAIRC", 10}, {"NARADR", 10}, {"NAPSIS", 10},
        // power plants (conditional, see ops)
        {"GAPOWR", 12}, {"NAPOWR", 10}, {"NANRCT", 22}, {"YAPOWR", 10},
        {"GAOREP", 14}, {"NAINDP", 14}, {"YAGRND", 10},
        // powered defenses: direct removal
        {"GTGCAN", 24}, {"TESLA", 14}, {"ATESLA", 14}, {"YAPSYT", 14},
        {"GAPILL", 8}, {"NALASR", 8}, {"YAGGUN", 10}, {"NASAM", 6},
        {"NAFLAK", 6},
        {"CAOILD", 28}, {"CAAIRP", 26},
    };
    const auto it = m.find(type);
    return it == m.end() ? 0 : it->second;
}

// ===========================================================================
// Faction families (L262-295): identifying/key types per side.
// Empty string_view = the faction has no such key type (e.g. yuri aaInf,
// soviet mobileRefinery/techArmor/cannon/air).
// ===========================================================================
struct FactionFacts {
    std::string_view yard, mcv, power, refinery, barracks, factory, radar, tech;
    std::string_view depot, miner, mobileRefinery, tank, dog;
    std::string_view rifle, aaVeh, aaInf, flak;
    std::string_view artillery, heavyTank, techArmor, cannon, air, engineer;
    std::string_view baseAA, baseDefense, powerDefense;
    std::array<std::string_view, 2> radarAlternatives{}; // "" slots unused
    std::array<std::string_view, 8> buildOrder{};
};
inline const FactionFacts& faction(std::string_view name) {
    static const FactionFacts allied{
        /*yard*/ "GACNST", /*mcv*/ "AMCV", /*power*/ "GAPOWR",
        /*refinery*/ "GAREFN", /*barracks*/ "GAPILE", /*factory*/ "GAWEAP",
        /*radar*/ "GAAIRC", /*tech*/ "GATECH",
        /*depot*/ "GADEPT", /*miner*/ "CMIN", /*mobileRefinery*/ "",
        /*tank*/ "MTNK", /*dog*/ "ADOG",
        /*rifle*/ "E1", /*aaVeh*/ "FV", /*aaInf*/ "GGI", /*flak*/ "FV",
        /*artillery*/ "SREF", /*heavyTank*/ "BFRT", /*techArmor*/ "MGTK",
        /*cannon*/ "GTGCAN", /*air*/ "ORCA", /*engineer*/ "ENGINEER",
        /*baseAA*/ "NASAM", /*baseDefense*/ "GAPILL", /*powerDefense*/ "ATESLA",
        /*radarAlternatives*/ {"GAAIRC", "AMRADR"},
        /*buildOrder*/ {"GAPOWR", "GAREFN", "GAPILE", "GAWEAP",
                        "GAREFN", "GAAIRC", "GATECH", "GADEPT"},
    };
    static const FactionFacts soviet{
        "NACNST", "SMCV", "NAPOWR", "NAREFN", "NAHAND", "NAWEAP", "NARADR",
        "NATECH", "NADEPT", "HARV", /*mobileRefinery*/ "", "HTNK", "DOG",
        "E2", "HTK", "FLAKT", "HTK", "V3", "APOC", /*techArmor*/ "",
        /*cannon*/ "", /*air*/ "", "SENGINEER",
        "NAFLAK", "NALASR", "TESLA",
        {},
        {"NAPOWR", "NAREFN", "NAHAND", "NAWEAP",
         "NAREFN", "NARADR", "NATECH", "NADEPT"},
    };
    // grinder doubles as the MCV prereq for yuri; build it where the service
    // depot would go in other factions.
    static const FactionFacts yuri{
        "YACNST", "PCV", "YAPOWR", "YAREFN", "YABRCK", "YAWEAP", "NAPSIS",
        "YATECH", /*depot*/ "YAGRND", /*miner*/ "SMIN", /*mobileRefinery*/ "SMIN",
        "LTNK", /*dog*/ "BRUTE", "INIT", "YTNK", /*aaInf*/ "", "YTNK",
        "TELE", "MIND", /*techArmor*/ "", /*cannon*/ "", /*air*/ "",
        "YENGINEER", "YAGGUN", "YAGGUN", "YAPSYT",
        {},
        {"YAPOWR", "YAREFN", "YABRCK", "YAWEAP",
         "YAREFN", "NAPSIS", "YATECH", "YAGRND"},
    };
    static const FactionFacts none{};
    if (name == "allied") return allied;
    if (name == "soviet") return soviet;
    if (name == "yuri") return yuri;
    return none;
}

// ---------------------------------------------------------------------------
// unitFaction (L321-331): owning faction for the listed types, "" otherwise.
// The Lua table is intentionally partial — it lists scoutable identifiers,
// not every unit.
// ---------------------------------------------------------------------------
inline std::string_view unit_faction(std::string_view type) {
    static const std::unordered_map<std::string_view, std::string_view> m = {
        {"E1", "allied"}, {"GGI", "allied"}, {"ADOG", "allied"},
        {"MTNK", "allied"}, {"TNKD", "allied"}, {"MGTK", "allied"},
        {"SREF", "allied"}, {"CMIN", "allied"}, {"FV", "allied"},
        {"ROBO", "allied"}, {"ORCA", "allied"}, {"BEAG", "allied"},
        {"JUMPJET", "allied"}, {"GACNST", "allied"}, {"GAWEAP", "allied"},
        {"E2", "soviet"}, {"FLAKT", "soviet"}, {"DOG", "soviet"},
        {"HTNK", "soviet"}, {"TTNK", "soviet"}, {"APOC", "soviet"},
        {"DRON", "soviet"}, {"HTK", "soviet"}, {"HARV", "soviet"},
        {"DESO", "soviet"}, {"V3", "soviet"}, {"ZEP", "soviet"},
        {"NACNST", "soviet"}, {"NAWEAP", "soviet"},
        {"INIT", "yuri"}, {"BRUTE", "yuri"}, {"YURI", "yuri"},
        {"YURIPR", "yuri"}, {"LTNK", "yuri"}, {"YTNK", "yuri"},
        {"MIND", "yuri"}, {"TELE", "yuri"}, {"SMIN", "yuri"},
        {"DISK", "yuri"}, {"YACNST", "yuri"}, {"YAWEAP", "yuri"},
    };
    const auto it = m.find(type);
    return it == m.end() ? std::string_view{} : it->second;
}

// ---------------------------------------------------------------------------
// countryByUnique (L297-301): country-unique types that reveal the enemy's
// exact country. "" when the type is not country-unique.
// ---------------------------------------------------------------------------
inline std::string_view country_of(std::string_view type) {
    static const std::unordered_map<std::string_view, std::string_view> m = {
        {"GTGCAN", "france"}, {"SNIPE", "britain"}, {"TNKD", "germany"},
        {"BEAG", "korea"}, {"TTNK", "russia"}, {"DESO", "iraq"},
        {"TERROR", "cuba"}, {"DTRUCK", "libya"},
    };
    const auto it = m.find(type);
    return it == m.end() ? std::string_view{} : it->second;
}

// ---------------------------------------------------------------------------
// maxHp lookup — Lua K.maxHp / K.hp (L333-369). Single authoritative retail
// Strength table shared by solver, sortie, and squad so kill math and threat
// budgets never diverge. Also covers map structures (CAOILD/CAAIRP) and types
// absent from the unit/building tables. 0 = not in the table (Lua nil).
// ---------------------------------------------------------------------------
inline int hp(std::string_view type) {
    static const std::unordered_map<std::string_view, int> m = {
        // Allied infantry & vehicles
        {"ADOG", 100}, {"E1", 125}, {"GGI", 130}, {"ENGINEER", 75},
        {"SNIPE", 125}, {"SPY", 100}, {"JUMPJET", 125}, {"CLEG", 125},
        {"TANY", 125}, {"GHOST", 125},
        {"AMCV", 1000}, {"CMIN", 1000}, {"FV", 200}, {"MTNK", 300},
        {"MGTK", 200}, {"SREF", 150}, {"BFRT", 600}, {"TNKD", 400},
        {"ORCA", 150}, {"BEAG", 200}, {"SHAD", 175},
        // Soviet infantry & vehicles
        {"DOG", 100}, {"E2", 125}, {"FLAKT", 100}, {"TERROR", 100},
        {"DESO", 150}, {"IVAN", 125}, {"SHK", 230}, {"BORIS", 150},
        {"SENGINEER", 75},
        {"SMCV", 1000}, {"HARV", 1000}, {"HTK", 180}, {"HTNK", 400},
        {"TTNK", 300}, {"DRON", 100}, {"V3", 150}, {"APOC", 800},
        {"DTRUCK", 150}, {"SCHP", 225}, {"ZEP", 2000},
        // Yuri infantry & vehicles
        {"INIT", 125}, {"BRUTE", 300}, {"VIRUS", 100}, {"YURI", 100},
        {"YURIPR", 200}, {"SLAV", 125}, {"YENGINEER", 75},
        {"PCV", 1000}, {"SMIN", 2000}, {"LTNK", 300}, {"YTNK", 300},
        {"TELE", 150}, {"MIND", 600}, {"CAOS", 130}, {"DISK", 600},
        // Naval
        {"AEGIS", 800}, {"HYD", 400}, {"DEST", 600}, {"DRED", 800},
        {"LCRF", 300}, {"SAPC", 300}, {"YHVR", 300},
        // Buildings (powered defenses, power, production, tech, eco)
        {"ATESLA", 600}, {"TESLA", 600}, {"GTGCAN", 900}, {"NASAM", 900},
        {"NAFLAK", 900}, {"YAGGUN", 810}, {"YAPSYT", 600},
        {"GAPOWR", 750}, {"NAPOWR", 750}, {"YAPOWR", 700}, {"NANRCT", 1000},
        {"GAWEAP", 1000}, {"NAWEAP", 1000}, {"YAWEAP", 1000},
        {"GAREFN", 1000}, {"NAREFN", 1000}, {"YAREFN", 2000},
        {"GACNST", 1000}, {"NACNST", 1000}, {"YACNST", 1000},
        {"GAAIRC", 600}, {"AMRADR", 600}, {"NARADR", 1000}, {"NAPSIS", 750},
        {"GATECH", 500}, {"NATECH", 500}, {"YATECH", 500},
        {"GAPILE", 500}, {"NAHAND", 500}, {"YABRCK", 500},
        {"GADEPT", 1200}, {"NADEPT", 1200}, {"YADEPT", 1200},
        {"GAOREP", 900}, {"NAINDP", 1000}, {"YAGRND", 900},
        {"GAPILL", 400}, {"NALASR", 400}, {"GAGAP", 900}, {"GAROBO", 600},
        {"NABNKR", 600}, {"CAOILD", 1000}, {"CAAIRP", 1000},
    };
    const auto it = m.find(type);
    return it == m.end() ? 0 : it->second;
}

// ---------------------------------------------------------------------------
// roleOf (L311-319): best-effort role for an unknown combat unit.
// ---------------------------------------------------------------------------
inline std::string_view role_of(std::string_view type,
                                std::string_view category) {
    if (const Facts* f = find(type))
        return f->role;
    if (category == "aircraft") return "aircraft";
    return "brawler";   // infantry / vehicle / anything else
}

} // namespace ra_sparring
