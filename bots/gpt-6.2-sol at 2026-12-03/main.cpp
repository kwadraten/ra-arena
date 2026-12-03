#include "steppe.hpp"

#include <cmath>
#include <limits>

namespace steppe {

void Bot::trackUnits(const Step& s) {
    // Current aliases are never carried forward. Match consecutive observations
    // by type, location, health and veterancy to remember orders across ticks.
    std::unordered_map<string_view, std::vector<std::size_t>> byType;
    for (std::size_t i = 0; i < tracks.size(); ++i) byType[tracks[i].type].push_back(i);
    std::vector<std::size_t> prev(s.units.size(), tracks.size());
    std::vector<bool> used(tracks.size());
    for (float radius : {0.f, 4.5f}) {
        for (std::size_t i = 0; i < s.units.size(); ++i) {
            if (prev[i] != tracks.size()) continue;
            const Entity& u = s.units[i];
            const auto it = byType.find(u.type);
            if (it == byType.end()) continue;
            float best = std::numeric_limits<float>::max();
            for (std::size_t j : it->second) {
                if (used[j]) continue;
                const Track& old = tracks[j];
                const float d = distance(u.pos, old.pos);
                if (d > radius) continue;
                const float cost = d + 0.008f * static_cast<float>(std::abs(u.hp - old.hp)) +
                    0.2f * static_cast<float>(std::abs(u.veterancy - old.veterancy));
                if (cost < best) { best = cost; prev[i] = j; }
            }
            if (prev[i] < tracks.size()) used[prev[i]] = true;
        }
    }
    std::vector<Track> next;
    next.reserve(s.units.size());
    for (std::size_t i = 0; i < s.units.size(); ++i) {
        const Entity& u = s.units[i];
        if (prev[i] == tracks.size()) {
            Track& t = next.emplace_back();
            t.type = u.type;
            t.serial = serial++;
            t.born = s.tick;
            t.moved = s.tick;
        } else {
            next.push_back(std::move(tracks[prev[i]]));
        }
        Track& t = next.back();
        if (t.pos != u.pos) {
            t.moved = s.tick;
            t.detours = 0;
        }
        t.pos = u.pos;
        t.hp = u.hp;
        t.veterancy = u.veterancy;
    }
    tracks = std::move(next);
}

Cell Bot::explore(const Step& s, Cell front, Cell bias) {
    if (exploration.valid() && s.tick - lastExplore < 16 && distance(front, exploration) > 5.f) return exploration;
    lastExplore = s.tick;
    Cell best = map.nearest(bias, 3);
    float bestScore = -std::numeric_limits<float>::max();
    const float frontBias = distance(front, bias);
    for (Cell p : map.revealed()) {
        if (!map.passable(p) || distance(p, spawn) < 7.f || distance(p, front) < 4.f) continue;
        int unexplored = 0;
        for (Cell delta : {Cell{-3, 0}, Cell{3, 0}, Cell{0, -3}, Cell{0, 3},
                           Cell{-4, -4}, Cell{4, 4}, Cell{4, -4}, Cell{-4, 4}}) {
            unexplored += !map.known({p.x + delta.x, p.y + delta.y});
        }
        if (unexplored < 2) continue;
        const int sector = (p.y / 6) * Terrain::width + p.x / 6;
        const auto visited = visits.find(sector);
        const float repeat = visited == visits.end() ? 0.f : 15.f;
        const float score = 2.3f * static_cast<float>(unexplored) - distance(p, bias) -
            0.33f * distance(p, front) - repeat;
        if (score > bestScore) { bestScore = score; best = p; }
    }
    if (!best.valid() || (frontBias > 24.f && distance(best, bias) > frontBias + 4.f)) {
        best = map.nearest(s.rally, 4);
    }
    if (best.valid()) {
        const int sector = (best.y / 6) * Terrain::width + best.x / 6;
        visits[sector] = s.tick;
        if (visits.size() > 32) {
            const auto oldest = std::min_element(visits.begin(), visits.end(), [](const auto& a, const auto& b) {
                return a.second < b.second || (a.second == b.second && a.first < b.first);
            });
            visits.erase(oldest);
        }
    }
    exploration = best;
    return best;
}

Situation Bot::assess(const Step& s) {
    Situation f;
    f.home = spawn;
    for (const Entity& b : s.buildings) {
        if (yard(b.type)) { f.home = {b.pos.x + 1, b.pos.y + 1}; break; }
    }
    if (!f.home.valid()) f.home = s.rally.valid() ? s.rally : Cell{64, 64};
    const Cell forward = s.rally.valid() ? s.rally : f.home;
    f.staging = map.nearest(toward(f.home, forward, std::min(0.64f, 8.f / std::max(1.f, distance(f.home, forward)))), 6);
    if (!f.staging.valid()) f.staging = f.home;

    f.refineries = s.have("NAREFN");
    f.miners = s.have("HARV");
    f.tanks = s.have("HTNK") + s.have("APOC");
    const auto congested = [&](const Entity& b) {
        const Cell spawnCell{b.pos.x + 2, b.pos.y + 1};
        int trapped = 0;
        for (std::size_t i = 0; i < s.units.size(); ++i) {
            const Entity& u = s.units[i];
            if (u.category == "vehicle" && u.pos == spawnCell && s.tick - tracks[i].moved > 35 && ++trapped == 2) return true;
        }
        return false;
    };
    for (const Entity& b : s.buildings) {
        if (b.type == "NAWEAP" && !b.can("primary_factory") && congested(b)) {
            f.jammedFactory = b.pos;
            break;
        }
    }
    if (f.jammedFactory.valid()) {
        float bestExit = -1000.f;
        for (const Entity& b : s.buildings) {
            if (b.type != "NAWEAP" || !b.can("primary_factory")) continue;
            if (congested(b)) {
                f.blockedReserve = &b;
                continue;
            }
            const Cell exit{b.pos.x + 2, b.pos.y + 3};
            float quality = -0.20f * distance(exit, f.staging);
            for (int dx = -2; dx <= 2; ++dx) if (map.passable({exit.x + dx, exit.y})) quality += 1.f;
            if (quality > bestExit) { bestExit = quality; f.alternateFactory = &b; }
        }
    }
    nearbyOre.clear();
    for (Cell p : map.revealed()) {
        if (!map.ore(p) || distance(p, f.home) > 42.f) continue;
        nearbyOre.push_back(p);
        if (distance(p, f.home) <= 26.f) {
            ++f.ore;
            if (map.gems(p)) ++f.gems;
        }
    }

    float sx = 0, sy = 0, weights = 0;
    for (const Entity& u : s.units) {
        if (!u.fighting() || dog(u.type)) continue;
        const float value = strength(u);
        f.army += value;
        if (distance(u.pos, f.home) < 26.f) f.localArmy += value;
        if (u.type == "HTNK" || u.type == "APOC" || u.type == "SHK" || u.type == "E2") {
            const float w = value * (u.type == "HTNK" ? 3.f : 1.f);
            sx += w * static_cast<float>(u.pos.x);
            sy += w * static_cast<float>(u.pos.y);
            weights += w;
        }
    }
    f.front = weights > 0.f ? Cell{static_cast<int>(sx / weights), static_cast<int>(sy / weights)} : f.staging;
    for (const Entity& u : s.units) {
        if (u.fighting() && !dog(u.type) && distance(u.pos, f.front) < 14.f) f.readyArmy += strength(u);
    }
    float topThreat = 0.f, topBase = 0.f, topTarget = -10000.f, closestAir = 1000.f;
    Cell buildingTarget, mobileTarget;
    for (const Entity& e : s.foes) {
        const float hd = distance(e.pos, f.home);
        const float fd = distance(e.pos, f.front);
        if (e.building()) {
            if (staticWeapon(e.type) || (e.type.starts_with("CA") && e.capacity > 0)) {
                ++f.forts;
                if (oneOf(e.type, {"GTGCAN", "TESLA", "YAPSYT", "ATESLA"})) ++f.heavyForts;
                if (fd < 14.f) f.fieldEnemy += strength(e);
            }
            float value = 17.f;
            if (yard(e.type)) value = 36.f;
            else if (e.type.ends_with("WEAP")) value = 28.f;
            else if (superStructure(e.type)) value = 34.f;
            else if (e.type.starts_with("CA")) value = 6.f;
            if (value - 0.30f * fd > topBase) {
                topBase = value - 0.30f * fd;
                buildingTarget = e.pos;
            }
            continue;
        }
        if (!e.fighting() || dog(e.type)) continue;
        const float value = strength(e);
        if (e.air()) {
            ++f.hostileAir;
            if (hd < closestAir) { closestAir = hd; f.airThreat = e.pos; }
            continue;
        }
        if (e.infantry()) ++f.hostileFoot;
        else ++f.hostileArmor;
        if (fd < 18.f) f.fieldEnemy += value;
        float nearestAsset = hd;
        if (hd < 33.f) {
            for (const Entity& b : s.buildings) {
                if (!b.type.starts_with("CA") && distance(b.pos, f.home) < 21.f) {
                    nearestAsset = std::min(nearestAsset, distance(e.pos, b.pos) + 3.f);
                }
            }
            for (const Entity& u : s.units) {
                if (miner(u.type) && distance(u.pos, f.home) < 21.f) {
                    nearestAsset = std::min(nearestAsset, distance(e.pos, u.pos) + 5.f);
                }
            }
        }
        if (nearestAsset < 17.f) {
            f.localEnemy += value;
            const float rank = value * 2.f + (17.f - nearestAsset);
            if (rank > topThreat) { topThreat = rank; f.threat = e.pos; }
        }
        const float rank = value * 1.8f - fd - 0.25f * hd;
        if (rank > topTarget && !e.air()) { topTarget = rank; mobileTarget = e.pos; }
    }
    if (buildingTarget.valid()) {
        f.enemyBase = buildingTarget;
        enemyMemory = buildingTarget;
        lastEnemyBase = s.tick;
    }
    f.emergency = f.localEnemy >= 1.25f && f.threat.valid();
    if (f.emergency && f.localArmy + 1.f < f.localEnemy * 1.30f) attackUntil = -1;
    if (f.fieldEnemy > 5.f && f.readyArmy < 0.63f * f.fieldEnemy && f.tanks <= 5) attackUntil = -1;
    if (!f.emergency || f.localArmy > f.localEnemy * 1.5f) {
        const bool openRush = initialArmy && !launched && s.tick < 90 && f.tanks >= 4;
        const bool push = f.tanks >= (f.forts >= 3 && f.heavyForts > 0 ? 7 : 4) &&
            f.readyArmy >= std::max(3.8f, 0.85f * f.fieldEnemy + 1.0f);
        const bool siege = f.tanks >= 3 && (s.have("V3") >= 2 || s.have("ZEP") > 0) && f.army > 4.f;
        const bool finish = buildingTarget.valid() && f.army >= 3.0f && f.fieldEnemy < 1.0f &&
            f.forts < 2 && launched;
        if (openRush || push || siege || finish) attackUntil = s.tick + 95;
    }
    f.advancing = attackUntil >= s.tick && (!f.emergency || f.localArmy > 1.8f * f.localEnemy);
    if (f.advancing) launched = true;

    if (f.emergency && !f.advancing) {
        const float d = distance(f.threat, f.home);
        f.goal = toward(f.threat, f.home, std::min(0.60f, 3.f / std::max(1.f, d)));
    }
    else if (f.advancing) {
        if (mobileTarget.valid() && distance(mobileTarget, f.front) < 14.f && f.fieldEnemy > 1.25f) f.goal = mobileTarget;
        else if (buildingTarget.valid()) f.goal = buildingTarget;
        else if (enemyMemory.valid() && s.tick - lastEnemyBase < 50 && distance(f.front, enemyMemory) > 10.f) f.goal = enemyMemory;
        else if (s.rally.valid() && distance(f.home, f.front) < 7.f && distance(f.home, s.rally) > 15.f) f.goal = s.rally;
        else f.goal = explore(s, f.front, enemyEstimate.valid() ? enemyEstimate : forward);
    } else {
        f.goal = f.staging;
    }
    if (!f.goal.valid()) f.goal = forward;
    return f;
}

bool Bot::march(const Step& s, Orders& out, const Entity& u, Track& t, Cell goal,
                Mission mission, bool fighting, int refresh) const {
    if (!goal.valid() || distance(u.pos, goal) < 1.f) return false;
    const bool same = t.mission == mission && distance(t.goal, goal) <= 2.5f;
    const int age = s.tick - t.issued;
    if (same && age < refresh && (age < 12 || s.tick - t.moved < 10)) return true;
    const string_view strategic = fighting ? "attack_march" : "march";
    const string_view nearby = fighting ? "attack_move" : "move";
    if (t.mission == mission && mission != Mission::mine && mission != Mission::retreat &&
        age >= 12 && s.tick - t.moved >= 13 && distance(t.goal, u.pos) > 2.f) {
        std::vector<std::pair<float, const Action*>> exits;
        for (std::size_t i : s.forActor(u.id)) {
            const Action& a = s.actions[i];
            if (a.kind != nearby || a.pos == u.pos || !a.pos.valid()) continue;
            const float rank = distance(a.pos, goal) + 0.26f * distance(u.pos, a.pos);
            exits.emplace_back(rank, &a);
        }
        std::stable_sort(exits.begin(), exits.end(), [](const auto& a, const auto& b) { return a.first < b.first; });
        if (!exits.empty() && t.detours % 4 != 3) {
            const auto index = static_cast<std::size_t>(t.detours) % exits.size();
            if (out.add(*exits[index].second)) {
                ++t.detours;
                t.order(mission, goal, s.tick);
                return true;
            }
        }
        ++t.detours;
    }
    const bool explored = !s.view["exploredTerrain"].array().empty();
    const bool usable = map.known(goal) || (explored && goal == s.rally);
    if ((usable && out.request(strategic, u, goal)) ||
        (map.sampled(goal) && out.request(nearby, u, goal))) {
        t.order(mission, goal, s.tick);
        return true;
    }
    return false;
}

void Bot::deploy(const Step& s, const Situation& f, Orders& out) {
    for (std::size_t i = 0; i < s.units.size(); ++i) {
        const Entity& u = s.units[i];
        if (u.type != "SMCV" || s.have("NACNST") != 0) continue;
        Track& t = tracks[i];
        for (std::size_t a : s.forActor(u.id)) {
            if (s.actions[a].kind == "deploy" && out.add(s.actions[a])) {
                t.order(Mission::deploy, u.pos, s.tick);
                break;
            }
        }
        if (out.used(u.id) || s.tick - t.issued < 10) continue;
        Cell site;
        float best = -std::numeric_limits<float>::max();
        for (int y = -6; y <= 6; ++y) {
            for (int x = -6; x <= 6; ++x) {
                if (std::max(std::abs(x), std::abs(y)) < 2) continue;
                const Cell p{u.pos.x + x, u.pos.y + y};
                bool clear = true;
                for (int dy = -1; dy <= 1; ++dy) {
                    for (int dx = -1; dx <= 2; ++dx) clear &= map.passable({p.x + dx, p.y + dy});
                }
                if (!clear || (f.threat.valid() && distance(p, f.threat) < 7.f)) continue;
                float score = -0.45f * distance(p, u.pos) - 0.60f * distance(p, s.rally);
                for (int dy : {-3, 0, 3}) {
                    for (int dx : {-3, 0, 3}) if (map.passable({p.x + dx, p.y + dy})) score += 1.4f;
                }
                for (Cell ore : nearbyOre) score += std::max(0.f, 11.f - distance(p, ore)) * 0.10f;
                const auto attempt = deploymentAttempts.find(p.y * Terrain::width + p.x);
                if (attempt != deploymentAttempts.end()) score -= static_cast<float>(std::max(0, 60 - s.tick + attempt->second)) * 0.4f;
                if (score > best) { best = score; site = p; }
            }
        }
        if (site.valid() && march(s, out, u, t, site, Mission::march, false, 14)) {
            deploymentAttempts[site.y * Terrain::width + site.x] = s.tick;
        }
    }
}

std::vector<std::string> Bot::decide(const Value& view, const ra_arena::TerrainGrid& grid) {
    const Step s(view, grid);
    if (s.tick == 0) {
        initialCredits = s.credits;
        initialArmy = s.have("HTNK") >= 4;
        for (const Entity& u : s.units) if (mcv(u.type)) { spawn = u.pos; break; }
        if (!spawn.valid() && !s.buildings.empty()) spawn = s.buildings.front().pos;
        if (spawn.valid() && s.rally.valid()) {
            enemyEstimate = toward(spawn, s.rally, 2.f);
            if (std::abs(spawn.x - s.rally.x) >= 40) {
                enemyEstimate.x = toward(spawn, s.rally, 1.88f).x;
                enemyEstimate.y = toward(spawn, s.rally, 0.10f).y;
            }
        }
    }
    map.update(s);
    trackUnits(s);
    const Situation situation = assess(s);
    Orders orders(s);
    deploy(s, situation, orders);
    economy(s, situation, orders);
    superweapons(s, situation, orders);
    support(s, situation, orders);
    combat(s, situation, orders);
    return orders.take();
}

} // namespace steppe

int main() {
    return ra_arena::run([](const ra_arena::Value& view, const ra_arena::TerrainGrid& grid) {
        static steppe::Bot bot;
        return bot.decide(view, grid);
    }, {.name = "steppe", .version = "1.0.0"});
}
