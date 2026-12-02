#pragma once

#include "ra_specialist.hpp"

#include <exception>
#include <map>

namespace ra_sparring {

enum class Doctrine { Korea, France, Iraq, Cuba, Russia };

inline doctrine::SpecConfig doctrine_config(Doctrine doctrine) {
    using enum Doctrine;
    switch (doctrine) {
    case Korea: return {
        .side = 1,
        .targetRefineriesNoOre = 1,
        .targetRefineriesOre = 2,
        .targetMinersOre = 2,
        .targetBarracks = 1,
        .targetFactories = 1,
        .targetAirfields = 3,
        .prioritizeAirfield = true,
        .wantRadar = true,
        .wantTech = false,
        .wantDepot = false,
        .minPowerMargin = 50,
        .targetChokeWalls = 2,
        .targetBaseDefenses = 1,
        .targetPowerDefenses = 0,
        .targetAaDefenses = 1,
        .chokeWallBias = true,
        .frontCannonBias = false,
        .engineers = 1,
        .scouts = 2,
        .chokeDeployers = 1,
        .chokeYuris = 0,
        .minSortieWing = 2,
        .minAirSwarm = 2,
        .rallySquadSize = 3,
        .aggressiveEarlyRush = true,
        .terrorBus = false,
        .huntPowerWithAir = true,
        .unitPlan = {
            {"BEAG", 12, 160, 0, true, true},
            {"JUMPJET", 18, 145, 0, false, false},
            {"GGI", 3, 130, 0, false, false},
            {"FV", 6, 120, 800, false, false},
            {"MTNK", 6, 105, 1000, false, false},
        },
    };
    case France: return {
        .side = 2,
        .targetRefineriesNoOre = 1,
        .targetRefineriesOre = 2,
        .targetMinersOre = 2,
        .targetBarracks = 1,
        .targetFactories = 2,
        .targetAirfields = 1,
        .prioritizeAirfield = false,
        .wantRadar = true,
        .wantTech = true,
        .wantDepot = false,
        .minPowerMargin = 80,
        .targetChokeWalls = 0,
        .targetBaseDefenses = 1,
        .targetPowerDefenses = 1,
        .targetAaDefenses = 1,
        .chokeWallBias = false,
        .frontCannonBias = true,
        .engineers = 1,
        .scouts = 1,
        .chokeDeployers = 1,
        .chokeYuris = 0,
        .minSortieWing = 2,
        .minAirSwarm = 2,
        .rallySquadSize = 3,
        .aggressiveEarlyRush = true,
        .terrorBus = false,
        .huntPowerWithAir = false,
        .unitPlan = {
            {"SREF", 10, 160, 0, false, true},
            {"MGTK", 6, 145, 0, false, false},
            {"FV", 5, 135, 0, false, false},
            {"MTNK", 5, 125, 600, false, false},
            {"GGI", 2, 115, 0, false, false},
            {"ORCA", 4, 100, 1400, true, false},
        },
    };
    case Iraq: return {
        .side = 6,
        .targetRefineriesNoOre = 1,
        .targetRefineriesOre = 2,
        .targetMinersOre = 2,
        .targetBarracks = 1,
        .targetFactories = 2,
        .targetAirfields = 0,
        .prioritizeAirfield = false,
        .wantRadar = true,
        .wantTech = true,
        .wantDepot = false,
        .minPowerMargin = 50,
        .targetChokeWalls = 0,
        .targetBaseDefenses = 0,
        .targetPowerDefenses = 0,
        .targetAaDefenses = 1,
        .chokeWallBias = false,
        .frontCannonBias = false,
        .engineers = 1,
        .scouts = 1,
        .chokeDeployers = 1,
        .chokeYuris = 0,
        .minSortieWing = 2,
        .minAirSwarm = 2,
        .rallySquadSize = 3,
        .aggressiveEarlyRush = true,
        .terrorBus = false,
        .huntPowerWithAir = false,
        .unitPlan = {
            {"DESO", 5, 160, 0, false, false},
            {"HTNK", 10, 150, 0, false, false},
            {"V3", 6, 145, 0, false, true},
            {"HTK", 4, 130, 0, false, false},
            {"APOC", 5, 125, 1200, false, false},
            {"ZEP", 3, 110, 1800, false, false},
        },
    };
    case Cuba: return {
        .side = 7,
        .targetRefineriesNoOre = 1,
        .targetRefineriesOre = 2,
        .targetMinersOre = 2,
        .targetBarracks = 1,
        .targetFactories = 2,
        .targetAirfields = 0,
        .prioritizeAirfield = false,
        .wantRadar = true,
        .wantTech = false,
        .wantDepot = false,
        .minPowerMargin = 20,
        .targetChokeWalls = 0,
        .targetBaseDefenses = 0,
        .targetPowerDefenses = 0,
        .targetAaDefenses = 1,
        .chokeWallBias = false,
        .frontCannonBias = false,
        .engineers = 1,
        .scouts = 2,
        .chokeDeployers = 0,
        .chokeYuris = 0,
        .minSortieWing = 2,
        .minAirSwarm = 3,
        .rallySquadSize = 2,
        .aggressiveEarlyRush = true,
        .terrorBus = true,
        .huntPowerWithAir = false,
        .unitPlan = {
            {"HTNK", 12, 155, 0, false, false},
            {"TERROR", 5, 150, 0, false, false},
            {"HTK", 5, 145, 0, false, false},
            {"DRON", 4, 140, 0, false, false},
            {"E2", 6, 95, 400, false, false},
        },
    };
    case Russia: return {
        .side = 8,
        .targetRefineriesNoOre = 1,
        .targetRefineriesOre = 2,
        .targetMinersOre = 2,
        .targetBarracks = 1,
        .targetFactories = 2,
        .targetAirfields = 0,
        .prioritizeAirfield = false,
        .wantRadar = true,
        .wantTech = true,
        .wantDepot = false,
        .minPowerMargin = 60,
        .targetChokeWalls = 0,
        .targetBaseDefenses = 0,
        .targetPowerDefenses = 1,
        .targetAaDefenses = 1,
        .chokeWallBias = false,
        .frontCannonBias = false,
        .engineers = 1,
        .scouts = 1,
        .chokeDeployers = 0,
        .chokeYuris = 0,
        .minSortieWing = 2,
        .minAirSwarm = 2,
        .rallySquadSize = 3,
        .aggressiveEarlyRush = true,
        .terrorBus = false,
        .huntPowerWithAir = false,
        .unitPlan = {
            {"TTNK", 8, 155, 0, false, false},
            {"HTK", 4, 140, 0, false, false},
            {"SCHP", 6, 155, 0, false, false},
            {"APOC", 5, 145, 1200, false, false},
            {"ZEP", 3, 140, 1600, false, false},
            {"HTNK", 6, 110, 400, false, false},
        },
    };
    }
    std::terminate();
}

class CountryDoctrines {
    std::map<SV, doctrine::SpecialistBot> policies_;

public:
    explicit CountryDoctrines(std::initializer_list<Doctrine> doctrines) {
        for (Doctrine doctrine : doctrines) {
            static constexpr std::array<SV, 5> countries{
                "Alliance", "French", "Arabs", "Confederation", "Russians"};
            policies_.try_emplace(countries[static_cast<std::size_t>(doctrine)], doctrine_config(doctrine));
        }
    }

    bool plan(const Value& view, const ra_arena::TerrainGrid& grid, Orders& orders) {
        for (const auto& player : view["players"].array()) {
            if (!player["own"].boolean()) continue;
            const auto policy = policies_.find(text(player, "country"));
            if (policy == policies_.end()) return false;
            policy->second.plan(view, grid, orders);
            return true;
        }
        return false;
    }
};

} // namespace ra_sparring
