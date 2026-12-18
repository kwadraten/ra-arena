#ifndef OVERMIND_WORLD_HPP
#define OVERMIND_WORLD_HPP

#include "common.hpp"
#include "ra_arena_bot.hpp"

#include <array>
#include <cstdint>
#include <string>
#include <unordered_map>
#include <vector>

namespace overmind {

struct KnownEnemyBuilding {
    std::string type;
    Pos pos;
    int last_seen_tick = 0;
    int last_hp = 100;
    bool is_defense = false;
};

struct KnownNeutral {
    std::string type;
    Pos pos;
    int capacity = -1;
    int last_seen_tick = 0;
};

struct OrePatch {
    Pos center;
    int gem_tiles = 0;
    int ore_tiles = 0;
    int drill_tiles = 0;
    int score() const { return gem_tiles * 6 + drill_tiles * 12 + ore_tiles * 2; }
};

class WorldState {
public:
    WorldState();

    void update(const ra_arena::Value& view, const ra_arena::TerrainGrid& grid);

    // Core tick & economy state
    std::int64_t tick = 0;
    std::int64_t frame = 0;
    int max_orders = 128;
    Pos rally{64, 64};

    int credits = 10000;
    int initial_credits = -1;
    int initial_combat_units = -1;
    int power_output = 0;
    int power_drain = 0;
    bool has_economy = false;
    bool superweapons_enabled = false;
    bool has_conyard_ever = false;

    // Faction & opponent intel
    std::string own_name;
    std::string enemy_name;
    std::string enemy_country;
    EnemyFaction enemy_faction = EnemyFaction::Unknown;

    // Current step observations
    std::vector<UnitInfo> units;
    std::vector<BuildingInfo> buildings;
    std::vector<EnemyInfo> enemies;
    std::vector<NeutralInfo> neutrals;
    std::vector<ProdInfo> production;
    std::vector<ActionInfo> actions;
    std::vector<SWInfo> superweapons;

    // Fast lookup indices (cleared every tick)
    std::unordered_map<std::string, int> unit_idx;
    std::unordered_map<std::string, int> bld_idx;
    std::unordered_map<std::string, int> enemy_idx;
    std::unordered_map<std::string, int> neutral_idx;
    std::unordered_map<std::string, std::vector<int>> actions_by_unit;
    std::unordered_map<std::string, std::vector<int>> actions_by_kind;

    // Strategic positions
    Pos home_pos{-1, -1};         // Main base center (ConYard or MCV spawn)
    Pos base_centroid{-1, -1};    // Average of our buildings
    Pos enemy_base_est{-1, -1};   // Best estimate of enemy base
    bool enemy_base_confirmed = false;
    Pos last_enemy_seen{-1, -1};
    int last_enemy_seen_tick = -9999;

    // Scout waypoints around the map
    std::vector<Pos> scout_targets;
    std::vector<int> scout_visited_tick;

    // Persistent enemy & neutral memory
    std::vector<KnownEnemyBuilding> known_enemy_buildings;
    std::vector<KnownNeutral> known_neutrals;
    std::vector<OrePatch> ore_patches;

    // Observed enemy tech/threat flags
    int enemy_air_seen_tick = -9999;
    int enemy_deso_seen_tick = -9999;
    int enemy_drone_seen_tick = -9999;
    int enemy_inf_mass_seen_tick = -9999;
    int enemy_heavy_def_seen_tick = -9999;
    int enemy_sw_seen_tick = -9999;
    int enemy_max_tanks_seen = 0;
    int enemy_current_combat_power = 0;

    // Base emergency / damage tracking
    bool base_under_attack = false;
    bool base_crisis = false;
    bool home_crisis = false;
    Pos base_threat_pos{-1, -1};
    int base_threat_power = 0;
    bool conyard_critical_hit = false;
    int prev_conyard_hp = 100;

    // Persistent 512x512 map memory
    std::vector<std::int8_t> base_kind;      // -1 unknown, 0..11 terrain kind
    std::vector<std::uint8_t> res_flags;     // bit0=ore, bit1=gem, bit2=drill(TIBTRE)
    std::vector<std::uint8_t> blocked_flags; // bit0=tree/rock/wall
    std::vector<std::int32_t> vis_tick;      // last tick visible
    std::vector<std::uint8_t> coarse_added;  // dedup for coarse passable cells
    std::vector<Pos> coarse_passable;        // stride-2 explored passable cells
    std::vector<Pos> coarse_explored;        // stride-2 all explored cells (for air)
    std::vector<Pos> resource_cells;         // known active ore/gem cells
    std::vector<std::uint8_t> res_in_list;
    std::vector<Pos> current_terrain_passable; // this step's passable terrain samples

    // Sector sweep memory (32x32 grid of 16x16-tile sectors) for 100% map coverage in endgame
    std::vector<std::uint8_t> sector_visited;
    std::vector<Pos> shroud_frontier_targets;

    // Helpers
    bool cell_explored(int x, int y) const;
    bool cell_passable_ground(int x, int y) const;
    bool cell_visible_now(int x, int y) const;
    int cell_kind(int x, int y) const;

    // Returns a guaranteed-valid on-map target cell moving toward `desired`
    Pos safe_nav_cell(Pos from, Pos desired, bool is_air) const;

    // Returns a safe move cell from THIS step's visible terrain samples near `desired`
    Pos visible_step_cell(Pos from, Pos desired) const;

    // Returns a guaranteed currently-visible cell near `desired` (safe for superweapons)
    Pos nearest_visible_cell(Pos desired, int max_radius = 4) const;

    // Returns a guaranteed currently-visible cell bordering unexplored shroud (for PsychicReveal)
    Pos pick_visible_shroud_frontier(Pos desired) const;

    // True if ground vehicle is still inside a friendly War Factory rollout footprint
    bool is_inside_friendly_war_factory(const UnitInfo& u) const;

    // Counts
    int count_unit(std::string_view type) const;
    int count_building(std::string_view type) const;
    int count_harvesters_total() const; // SMIN + YAREFN
    int count_slaves() const;
    int count_open_cells_around(Pos p, int radius) const;
    bool near_any_enemy(Pos p, int radius) const;
    bool is_in_production(std::string_view type) const;
    bool is_lane_busy(std::string_view lane) const;
    bool is_lane_ready(std::string_view lane) const;
    int own_combat_power() const;
    int own_ground_combat_count() const;
    int own_disc_count() const;

    // Find best offered action for a unit & kind
    const ActionInfo* find_unit_action(const std::string& uid, std::string_view kind) const;
    const ActionInfo* find_unit_attack_target(const std::string& uid, const std::string& target_id) const;
    const ActionInfo* find_produce_action(std::string_view type, std::string_view lane = {}) const;

private:
    void parse_players(const ra_arena::Value& view);
    void parse_terrain(const ra_arena::Value& view, const ra_arena::TerrainGrid& grid);
    void init_scout_targets();
    void update_intel();
    void update_ore_patches();
    Pos nearest_shroud_frontier(Pos from, Pos desired, bool is_air) const;
};

}  // namespace overmind

#endif  // OVERMIND_WORLD_HPP
