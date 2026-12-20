#pragma once
// Generated static map data for RA Arena Season 2 maps.
// Source: map-info, VERA matchInfo/exploredTerrain (shroud=false), review frame-0 resources,
// [Structures] CAOILD, and precomputed shore/landing/water-anchor routing facts from the terrain grids.
#include <string_view>

namespace ra_arena_mapdata {

struct SpawnCell { int waypoint; int x; int y; };
struct Cell { int x; int y; };
struct ResourceCluster { int x; int y; int ore_cells; int gems_cells; int nearest_spawn; double nearest_spawn_distance; };
struct ClusterRepDist { int x; int y; double distance; };

struct SpawnFacts {
    int waypoint;
    int spawn_x, spawn_y;
    int shore_x, shore_y;
    int landing_x, landing_y;
    int nearest_ore_x, nearest_ore_y;
    double nearest_ore_distance;
    int nearest_gems_x, nearest_gems_y;
    double nearest_gems_distance;
    bool has_gems;
    int water_anchor_x, water_anchor_y;
    double water_anchor_distance;
    bool has_water_anchor;
    ClusterRepDist nearest_clusters[3];
    bool shore_connected_by_land;
    int shore_land_path_distance;
    int shore_local_7x7_land;
    int shore_local_3x3_land;
    bool non_water_fallback;
};

struct LandingCell {
    int component_id;
    int component_cells;
    int x, y;
    int spawn_waypoint;
    int nearest_spawn_waypoint;
    double nearest_spawn_distance;
    bool connected_by_land_to_spawn;
    int land_path_distance_from_spawn;
    int local_7x7_land;
    int local_3x3_land;
    bool adjacent_water;
    int water_anchor_x, water_anchor_y;
    double water_anchor_distance;
    bool has_water_anchor;
    bool non_water_fallback;
};

struct MapData {
    const char* map;
    const char* mode;
    const char* alias;
    int width;
    int height;
    const SpawnCell* spawns;
    int spawn_count;
    const Cell* oil_wells;
    int oil_well_count;
    const ResourceCluster* clusters;
    int cluster_count;
    const SpawnFacts* spawn_facts;
    int spawn_fact_count;
    const LandingCell* landing_cells;
    int landing_cell_count;
};

// XMP32S8.MAP (yr:battle, alias ice)
inline constexpr SpawnCell k_ice_spawns[] = {
    {0, 39, 82},
    {1, 88, 34},
    {2, 151, 119},
    {3, 87, 157},
    {4, 50, 121},
    {5, 119, 152},
    {6, 146, 76},
    {7, 120, 83},
};
inline constexpr ResourceCluster k_ice_clusters[] = {
    {44, 72, 39, 0, 0, 6.32},
    {56, 89, 136, 0, 0, 12.37},
    {27, 92, 0, 28, 0, 12.73},
    {57, 59, 116, 0, 0, 20.81},
    {103, 29, 38, 27, 1, 10.00},
    {85, 56, 131, 0, 1, 16.00},
    {143, 131, 77, 0, 2, 9.22},
    {164, 107, 0, 26, 2, 14.87},
    {162, 102, 0, 1, 2, 20.25},
    {75, 146, 57, 0, 3, 9.22},
    {79, 144, 1, 0, 3, 15.26},
    {92, 130, 74, 0, 3, 21.38},
    {92, 118, 62, 0, 3, 34.21},
    {59, 115, 0, 11, 4, 9.43},
    {62, 136, 62, 0, 4, 11.31},
    {59, 99, 1, 0, 4, 23.77},
    {133, 143, 48, 0, 5, 10.63},
    {107, 171, 73, 30, 5, 12.53},
    {160, 82, 101, 0, 6, 6.32},
    {123, 47, 118, 0, 6, 27.20},
    {123, 97, 103, 0, 7, 6.71},
    {93, 89, 0, 128, 7, 20.88},
};
inline constexpr SpawnFacts k_ice_spawn_facts[] = {
    {
        0, 39, 82,
        39, 82,
        39, 82,
        41, 76, 6.32,
        30, 91, 12.73, true,
        -1, -1, -1.00, false,
        {{44, 72, 11.18}, {27, 92, 15.62}, {56, 89, 18.38}},
        true, 0,
        49, 9,
        true,
    },
    {
        1, 88, 34,
        88, 34,
        88, 34,
        101, 29, 13.93,
        94, 26, 10.00, true,
        -1, -1, -1.00, false,
        {{103, 29, 15.81}, {85, 56, 22.20}, {123, 47, 37.34}},
        true, 0,
        49, 9,
        true,
    },
    {
        2, 151, 119,
        151, 119,
        151, 119,
        145, 126, 9.22,
        162, 109, 14.87, true,
        -1, -1, -1.00, false,
        {{143, 131, 14.42}, {164, 107, 17.69}, {162, 102, 20.25}},
        true, 0,
        49, 9,
        true,
    },
    {
        3, 87, 157,
        87, 157,
        87, 157,
        80, 151, 9.22,
        106, 168, 21.95, true,
        -1, -1, -1.00, false,
        {{79, 144, 15.26}, {75, 146, 16.28}, {107, 171, 24.41}},
        true, 0,
        49, 9,
        true,
    },
    {
        4, 50, 121,
        50, 121,
        50, 121,
        58, 129, 11.31,
        58, 116, 9.43, true,
        -1, -1, -1.00, false,
        {{59, 115, 10.82}, {62, 136, 19.21}, {59, 99, 23.77}},
        true, 0,
        49, 9,
        true,
    },
    {
        5, 119, 152,
        119, 152,
        119, 152,
        127, 145, 10.63,
        112, 164, 13.89, true,
        -1, -1, -1.00, false,
        {{133, 143, 16.64}, {107, 171, 22.47}, {143, 131, 31.89}},
        true, 0,
        49, 9,
        true,
    },
    {
        6, 146, 76,
        146, 76,
        146, 76,
        152, 74, 6.32,
        162, 102, 30.53, true,
        -1, -1, -1.00, false,
        {{160, 82, 15.23}, {162, 102, 30.53}, {123, 97, 31.14}},
        true, 0,
        49, 9,
        true,
    },
    {
        7, 120, 83,
        120, 83,
        120, 83,
        117, 89, 6.71,
        100, 89, 20.88, true,
        -1, -1, -1.00, false,
        {{123, 97, 14.32}, {93, 89, 27.66}, {123, 47, 36.12}},
        true, 0,
        49, 9,
        true,
    },
};
inline constexpr LandingCell k_ice_landing_cells[] = {
    {0, 15197, 39, 82, 0, 0, 0.00, true, 0, 49, 9, false, -1, -1, -1.00, false, true},
};

// TOUROFEGYPT.MAP (yr:meatgrind, alias egypt)
inline constexpr SpawnCell k_egypt_spawns[] = {
    {0, 22, 72},
    {1, 41, 91},
    {2, 62, 111},
    {3, 72, 22},
    {4, 91, 41},
    {5, 111, 61},
};
inline constexpr ResourceCluster k_egypt_clusters[] = {
    {29, 84, 114, 0, 0, 6.40},
    {43, 67, 0, 30, 0, 18.44},
    {37, 51, 47, 0, 0, 23.43},
    {49, 104, 89, 0, 1, 9.00},
    {62, 71, 46, 0, 1, 26.87},
    {63, 91, 0, 26, 2, 18.00},
    {78, 91, 49, 0, 2, 22.63},
    {76, 77, 127, 0, 2, 30.08},
    {68, 39, 0, 28, 3, 14.56},
    {52, 32, 43, 0, 3, 19.72},
    {56, 51, 121, 0, 3, 26.63},
    {84, 29, 94, 0, 4, 7.62},
    {102, 48, 89, 0, 4, 8.06},
    {74, 55, 45, 0, 4, 19.85},
    {94, 63, 0, 28, 5, 14.14},
    {95, 77, 50, 0, 5, 18.38},
};
inline constexpr SpawnFacts k_egypt_spawn_facts[] = {
    {
        0, 22, 72,
        22, 72,
        22, 72,
        26, 77, 6.40,
        40, 68, 18.44, true,
        -1, -1, -1.00, false,
        {{29, 84, 13.89}, {43, 67, 21.59}, {37, 51, 25.81}},
        true, 0,
        49, 9,
        true,
    },
    {
        1, 41, 91,
        41, 91,
        41, 91,
        35, 88, 6.71,
        61, 91, 20.00, true,
        -1, -1, -1.00, false,
        {{29, 84, 13.89}, {49, 104, 15.26}, {63, 91, 22.00}},
        true, 0,
        49, 9,
        true,
    },
    {
        2, 62, 111,
        62, 111,
        62, 111,
        53, 108, 9.49,
        62, 93, 18.00, true,
        -1, -1, -1.00, false,
        {{49, 104, 14.76}, {63, 91, 20.02}, {78, 91, 25.61}},
        true, 0,
        49, 9,
        true,
    },
    {
        3, 72, 22,
        72, 22,
        72, 22,
        80, 22, 8.00,
        68, 36, 14.56, true,
        -1, -1, -1.00, false,
        {{84, 29, 13.89}, {68, 39, 17.46}, {52, 32, 22.36}},
        true, 0,
        49, 9,
        true,
    },
    {
        4, 91, 41,
        91, 41,
        91, 41,
        88, 34, 7.62,
        94, 60, 19.24, true,
        -1, -1, -1.00, false,
        {{102, 48, 13.04}, {84, 29, 13.89}, {74, 55, 22.02}},
        true, 0,
        49, 9,
        true,
    },
    {
        5, 111, 61,
        111, 61,
        111, 61,
        104, 53, 10.63,
        97, 63, 14.14, true,
        -1, -1, -1.00, false,
        {{102, 48, 15.81}, {94, 63, 17.12}, {95, 77, 22.63}},
        true, 0,
        49, 9,
        true,
    },
};
inline constexpr LandingCell k_egypt_landing_cells[] = {
    {0, 7008, 22, 72, 0, 0, 0.00, true, 0, 49, 9, false, -1, -1, -1.00, false, true},
};

// XTsunami.MAP (yr:navalwar, alias tsunami)
inline constexpr SpawnCell k_tsunami_spawns[] = {
    {0, 56, 99},
    {1, 100, 58},
    {2, 134, 98},
    {3, 106, 141},
};
inline constexpr Cell k_tsunami_oil_wells[] = {
    {86, 49},
    {84, 52},
    {143, 93},
    {145, 96},
    {50, 106},
    {51, 109},
    {83, 136},
    {100, 149},
};
inline constexpr ResourceCluster k_tsunami_clusters[] = {
    {62, 83, 155, 0, 0, 8.54},
    {95, 66, 77, 0, 1, 4.47},
    {100, 47, 94, 0, 1, 5.39},
    {141, 112, 73, 0, 2, 10.63},
    {144, 87, 89, 0, 2, 10.82},
    {94, 136, 78, 0, 3, 7.07},
    {118, 133, 81, 0, 3, 9.43},
};
inline constexpr SpawnFacts k_tsunami_spawn_facts[] = {
    {
        0, 56, 99,
        60, 112,
        60, 112,
        59, 91, 8.54,
        -1, -1, -1.00, false,
        60, 114, 15.52, true,
        {{62, 83, 17.09}, {95, 66, 51.09}, {94, 136, 53.04}},
        true, 17,
        35, 7,
        false,
    },
    {
        1, 100, 58,
        109, 49,
        109, 49,
        98, 62, 4.47,
        -1, -1, -1.00, false,
        110, 48, 14.14, true,
        {{95, 66, 9.43}, {100, 47, 11.00}, {62, 83, 45.49}},
        true, 18,
        32, 6,
        false,
    },
    {
        2, 134, 98,
        123, 88,
        123, 88,
        141, 106, 10.63,
        -1, -1, -1.00, false,
        126, 83, 17.00, true,
        {{144, 87, 14.87}, {141, 112, 15.65}, {118, 133, 38.48}},
        true, 21,
        36, 7,
        false,
    },
    {
        3, 106, 141,
        106, 152,
        106, 152,
        99, 140, 7.07,
        -1, -1, -1.00, false,
        106, 154, 13.00, true,
        {{94, 136, 13.00}, {118, 133, 14.42}, {141, 112, 45.45}},
        true, 11,
        31, 6,
        false,
    },
};
inline constexpr LandingCell k_tsunami_landing_cells[] = {
    {0, 1704, 60, 112, 0, 0, 13.60, true, 17, 35, 7, true, 60, 114, 2.00, true, false},
    {1, 1642, 123, 88, 2, 2, 14.87, true, 21, 36, 7, true, 121, 87, 2.24, true, false},
    {2, 1532, 109, 49, 1, 1, 12.73, true, 18, 32, 6, true, 110, 48, 1.41, true, false},
    {3, 1469, 106, 152, 3, 3, 11.00, true, 11, 31, 6, true, 106, 154, 2.00, true, false},
    {4, 130, 87, 81, -1, 1, 26.42, false, -1, 31, 7, true, 89, 81, 2.00, true, false},
    {5, 127, 61, 129, -1, 0, 30.41, false, -1, 34, 7, true, 60, 131, 2.24, true, false},
    {6, 119, 163, 94, -1, 2, 29.27, false, -1, 35, 7, true, 161, 95, 2.24, true, false},
    {7, 42, 96, 173, -1, 3, 33.53, false, -1, 27, 6, true, 96, 175, 2.00, true, false},
    {8, 40, 66, 49, -1, 1, 35.17, false, -1, 25, 6, true, 64, 49, 2.00, true, false},
    {9, 40, 136, 62, -1, 2, 36.06, false, -1, 25, 6, true, 134, 62, 2.00, true, false},
};

// XMP10S4.MAP (yr:megawealth, alias megawealth)
inline constexpr SpawnCell k_megawealth_spawns[] = {
    {0, 125, 81},
    {1, 84, 40},
    {2, 44, 87},
    {3, 80, 124},
};
inline constexpr Cell k_megawealth_oil_wells[] = {
    {112, 51},
    {78, 72},
    {72, 73},
    {71, 79},
    {97, 90},
    {96, 95},
    {90, 96},
    {56, 116},
};
inline constexpr ResourceCluster k_megawealth_clusters[] = {
    {135, 77, 0, 38, 0, 7.21},
    {114, 72, 85, 0, 0, 9.22},
    {80, 30, 0, 53, 1, 8.06},
    {89, 52, 77, 0, 1, 8.25},
    {56, 91, 76, 0, 2, 8.06},
    {30, 84, 0, 58, 2, 11.05},
    {73, 113, 73, 0, 3, 8.06},
    {77, 135, 0, 62, 3, 8.06},
};
inline constexpr SpawnFacts k_megawealth_spawn_facts[] = {
    {
        0, 125, 81,
        131, 84,
        131, 84,
        119, 74, 9.22,
        131, 77, 7.21, true,
        117, 87, 10.00, true,
        {{135, 77, 10.77}, {114, 72, 14.21}, {89, 52, 46.23}},
        true, 9,
        38, 7,
        false,
    },
    {
        1, 84, 40,
        94, 37,
        94, 37,
        86, 48, 8.25,
        80, 33, 8.06, true,
        96, 45, 13.00, true,
        {{80, 30, 10.77}, {89, 52, 13.00}, {114, 72, 43.86}},
        true, 13,
        42, 7,
        false,
    },
    {
        2, 44, 87,
        44, 77,
        44, 77,
        51, 91, 8.06,
        33, 88, 11.05, true,
        44, 75, 12.00, true,
        {{56, 91, 12.65}, {30, 84, 14.32}, {73, 113, 38.95}},
        true, 10,
        31, 6,
        false,
    },
    {
        3, 80, 124,
        71, 124,
        71, 124,
        76, 117, 8.06,
        73, 128, 8.06, true,
        90, 130, 11.66, true,
        {{77, 135, 11.40}, {73, 113, 13.04}, {56, 91, 40.80}},
        true, 9,
        42, 7,
        false,
    },
};
inline constexpr LandingCell k_megawealth_landing_cells[] = {
    {0, 1757, 69, 93, -1, 2, 25.71, false, -1, 33, 7, true, 67, 94, 2.24, true, false},
    {1, 845, 44, 77, 2, 2, 10.00, true, 10, 31, 6, true, 44, 75, 2.00, true, false},
    {2, 780, 94, 37, 1, 1, 10.44, true, 13, 42, 7, true, 97, 33, 5.00, true, false},
    {3, 685, 71, 124, 3, 3, 9.00, true, 9, 42, 7, true, 66, 124, 5.00, true, false},
    {4, 663, 131, 84, 0, 0, 6.71, true, 9, 38, 7, true, 133, 87, 3.61, true, false},
    {5, 91, 114, 48, -1, 1, 31.05, false, -1, 32, 7, true, 115, 46, 2.24, true, false},
    {6, 88, 59, 114, -1, 3, 23.26, false, -1, 30, 7, true, 61, 113, 2.24, true, false},
};

inline constexpr MapData k_maps[] = {
    {"XMP32S8.MAP", "yr:battle", "ice", 90, 110, k_ice_spawns, 8, nullptr, 0, k_ice_clusters, 22, k_ice_spawn_facts, 8, k_ice_landing_cells, 1},
    {"TOUROFEGYPT.MAP", "yr:meatgrind", "egypt", 65, 67, k_egypt_spawns, 6, nullptr, 0, k_egypt_clusters, 16, k_egypt_spawn_facts, 6, k_egypt_landing_cells, 1},
    {"XTsunami.MAP", "yr:navalwar", "tsunami", 94, 99, k_tsunami_spawns, 4, k_tsunami_oil_wells, 8, k_tsunami_clusters, 7, k_tsunami_spawn_facts, 4, k_tsunami_landing_cells, 10},
    {"XMP10S4.MAP", "yr:megawealth", "megawealth", 79, 85, k_megawealth_spawns, 4, k_megawealth_oil_wells, 8, k_megawealth_clusters, 8, k_megawealth_spawn_facts, 4, k_megawealth_landing_cells, 7},
};

inline constexpr int k_map_count = static_cast<int>(sizeof(k_maps) / sizeof(k_maps[0]));

inline constexpr const MapData* find_map(std::string_view name) noexcept {
    for (const MapData& m : k_maps)
        if (name == m.map) return &m;
    return nullptr;
}

inline constexpr const SpawnFacts* find_spawn_facts(const MapData& m, int waypoint) noexcept {
    for (int i = 0; i < m.spawn_fact_count; ++i)
        if (m.spawn_facts[i].waypoint == waypoint) return &m.spawn_facts[i];
    return nullptr;
}

}  // namespace ra_arena_mapdata
