#include "steppe.hpp"

#include <cmath>
#include <limits>

namespace steppe {
namespace {

float techValue(const Entity& b) {
    if (b.type == "CAOILD") return 37.f;
    if (b.type == "CAAIRP") return 24.f;
    if (oneOf(b.type, {"CAMACH", "CAOUTP", "CAPOWR"})) return 18.f;
    return 0.f;
}

bool defensibleTech(const Step& s, const Entity& b) {
    for (const Entity& e : s.foes) {
        if ((e.fighting() || staticWeapon(e.type)) && distance(e.pos, b.pos) < 8.f) return false;
    }
    return true;
}

bool start(const Step& s, Orders& out, string_view type) {
    const Action* a = s.offer(type);
    return a && !s.active(a->lane) && out.add(*a);
}

bool airfieldSeen(const Step& s) {
    return std::any_of(s.foes.begin(), s.foes.end(), [](const Entity& e) {
        return e.type == "GAAIRC" || e.type == "AMRADR";
    });
}

} // namespace

void Bot::place(const Step& s, const Situation& f, Orders& out) {
    const Action* best = nullptr;
    float bestScore = -std::numeric_limits<float>::max();
    const Cell factorySize = foundation("NAWEAP");
    std::vector<std::pair<Cell, int>> factorySites;
    if (!s.placements.empty() && s.have("NAWEAP") == 0 && s.grid.samples().size() < 225) {
        for (int y = f.home.y - 10; y <= f.home.y + 10; ++y) {
            for (int x = f.home.x - 10; x <= f.home.x + 10; ++x) {
                int open = 0;
                for (int dy = 0; dy < factorySize.y; ++dy) {
                    for (int dx = 0; dx < factorySize.x; ++dx) open += map.passable({x + dx, y + dy});
                }
                if (open >= 11) factorySites.emplace_back(Cell{x, y}, open);
            }
        }
    }
    for (std::size_t i : s.placements) {
        const Action& a = s.actions[i];
        if (!a.pos.valid()) continue;
        const Cell size = foundation(a.type);
        const Cell center{a.pos.x + size.x / 2, a.pos.y + size.y / 2};
        const bool isRefinery = a.type == "NAREFN";
        const bool isFactory = a.type == "NAWEAP";
        const bool onFront = a.lane == "defense" && !superStructure(a.type);
        const bool safeBack = oneOf(a.type, {"NAPOWR", "NANRCT", "NATECH", "NAINDP"}) || superStructure(a.type);
        Cell desired = onFront && f.threat.valid() ? f.threat : f.staging;
        if (safeBack) desired = toward(f.home, f.staging, -0.50f);
        float score = -(safeBack ? 1.2f : 0.7f) * distance(center, desired) - 0.25f * distance(center, f.home);
        if (a.lane == "building") score += 6.f;
        if (onFront && f.emergency) score += 10.f;
        if (!isFactory && !factorySites.empty()) {
            int bestArea = 0, space = 0;
            for (const auto& [p, open] : factorySites) {
                const bool overlap = p.x < a.pos.x + size.x && a.pos.x < p.x + factorySize.x &&
                    p.y < a.pos.y + size.y && a.pos.y < p.y + factorySize.y;
                if (overlap) continue;
                bestArea = std::max(bestArea, open);
                if (open == factorySize.x * factorySize.y) ++space;
            }
            score += 2.1f * static_cast<float>(bestArea) + 0.8f * static_cast<float>(std::min(8, space));
        }
        if (a.type == "NAHAND" && s.have("NAWEAP") == 0) {
            int clearExit = 0, frontier = 0;
            for (int dy = -3; dy <= 4; ++dy) {
                for (int dx = -4; dx <= 4; ++dx) {
                    const Cell p{center.x + dx, center.y + dy};
                    if (map.passable(p)) ++clearExit;
                    else if (!map.known(p)) ++frontier;
                }
            }
            score += 0.13f * static_cast<float>(clearExit) + 0.14f * static_cast<float>(frontier);
            const Cell door{a.pos.x, a.pos.y + 2};
            for (int dx = -1; dx <= 2; ++dx) if (map.passable({door.x + dx, door.y})) score += 1.7f;
            for (const Entity& b : s.buildings) {
                if (b.type == "NAREFN" && distance(center, b.pos) < 6.f) score -= 6.f;
            }
        }
        if (isRefinery && !nearbyOre.empty()) {
            const Cell dock{a.pos.x - 2, a.pos.y + 1};
            float nearestOre = 50.f;
            float density = 0.f;
            for (Cell p : nearbyOre) {
                const float d = distance(dock, p);
                nearestOre = std::min(nearestOre, d - (map.gems(p) ? 3.f : 0.f));
                if (d <= 10.f) density += (map.gems(p) ? 2.5f : 1.f) / (d + 2.f);
            }
            score += 19.f - 2.4f * nearestOre + std::min(16.f, 5.f * density);
            for (const Entity& b : s.buildings) {
                if (b.type == "NAREFN") score -= 2.0f * std::max(0.f, 8.f - distance(b.pos, a.pos));
            }
            if (!map.passable(dock)) score -= 3.f;
        } else if (a.type == "NAPOWR" && f.refineries == 0 && !nearbyOre.empty()) {
            float d = 40.f;
            for (Cell p : nearbyOre) d = std::min(d, distance(p, center));
            score -= 1.1f * d;
        }
        for (int dy = 0; dy < size.y; ++dy) {
            for (int dx = 0; dx < size.x; ++dx) {
                const Cell p{a.pos.x + dx, a.pos.y + dy};
                if (map.ore(p)) score -= map.gems(p) ? 7.f : 2.f;
            }
        }
        for (const Entity& b : s.buildings) {
            const float d = distance(b.pos, center);
            if (b.type == "NAWEAP") {
                const Cell exit{b.pos.x + 2, b.pos.y + 3};
                if (distance(exit, center) <= 4.f) score -= 7.f;
            }
            if (safeBack && d < 4.f && b.type != "NACNST") score -= 2.f;
        }
        if (isFactory) {
            for (int dx = 0; dx < size.x; ++dx) {
                if (map.passable({a.pos.x + dx, a.pos.y + size.y})) score += 1.2f;
            }
            const bool hailMary = s.rally == Cell{84, 85};
            if (hailMary || f.jammedFactory.valid()) {
                const Cell spawnCell{a.pos.x + 2, a.pos.y + 1};
                if (map.kind(spawnCell) == 7) score -= 6.f;
                for (int dy = size.y; dy <= size.y + 1; ++dy) {
                    for (int dx = 1; dx <= 3; ++dx) {
                        if (map.passable({a.pos.x + dx, a.pos.y + dy})) score += 1.6f;
                    }
                }
            }
            if (f.jammedFactory.valid()) {
                score += 1.15f * distance(a.pos, f.jammedFactory);
                for (int dy = -2; dy <= 4; ++dy) {
                    for (int dx = -1; dx <= size.x; ++dx) {
                        const Cell p{a.pos.x + dx, a.pos.y + dy};
                        if (map.kind(p) == 0 || map.kind(p) == 1) score += 0.62f;
                    }
                }
            }
        }
        for (const Entity& e : s.foes) {
            if (!e.fighting() && !staticWeapon(e.type)) continue;
            const float d = distance(center, e.pos);
            if (d < 12.f) score -= (onFront ? 0.25f : 0.65f) * strength(e) * (12.f - d);
        }
        const int site = a.pos.y * Terrain::width + a.pos.x;
        const auto attempt = failedPlacement.find(site);
        if (attempt != failedPlacement.end()) {
            score -= 0.8f * std::max(0, 22 - (s.tick - attempt->second));
        }
        if (score > bestScore) { best = &a; bestScore = score; }
    }
    if (best && out.add(*best)) failedPlacement[best->pos.y * Terrain::width + best->pos.x] = s.tick;
    if (s.tick % 128 == 0) {
        std::erase_if(failedPlacement, [&](const auto& entry) { return s.tick - entry.second > 28; });
    }
}

void Bot::buildings(const Step& s, const Situation& f, Orders& out) const {
    const bool war = s.have("NAWEAP") > 0;
    const bool radar = s.have("NARADR") > 0;
    const bool lab = s.have("NATECH") > 0;
    const bool richStart = initialCredits >= 15000;
    const bool compactMap = distance(f.home, s.rally) < 29.f;
    const bool safe = !f.emergency || f.localArmy >= f.localEnemy * 1.1f;
    const bool racing = !safe && f.localEnemy > 2.0f;
    const bool healthy = f.miners >= 2 && f.ore >= 12;
    const bool enough = s.credits > 2400 || (healthy && s.credits > 1150);
    const bool wantLab = radar && !lab && (!compactMap || (f.tanks >= 5 && s.credits >= 7000)) &&
        (safe || f.localArmy > f.localEnemy * 0.8f) &&
        ((f.tanks >= 5 && s.credits >= 4700) || (f.tanks >= 8 && healthy && s.credits >= 2900) ||
         ((f.forts >= 2 || f.heavyForts > 0) && s.credits >= 3200));

    if (s.have("NACNST") > 0 && !s.active("building") && !out.laneUsed("building")) {
        string_view wanted;
        if (s.have("NAPOWR") + s.have("NANRCT") == 0) wanted = "NAPOWR";
        else if (f.refineries == 0 && s.credits >= 180) wanted = "NAREFN";
        else if (s.have("NAHAND") == 0) wanted = "NAHAND";
        else if (!war && s.credits >= 140) wanted = "NAWEAP";
        else if (s.power < 0) wanted = lab && s.credits >= 1400 && s.have("NANRCT") == 0 ? "NANRCT" : "NAPOWR";
        else if (f.jammedFactory.valid() && !f.alternateFactory && s.have("NAWEAP") < 3 && s.credits >= 650) wanted = "NAWEAP";
        else if (s.power < (wantLab ? 105 : 50) && !racing && s.credits > (healthy ? 500 : 1550)) wanted = "NAPOWR";
        else if (compactMap && f.refineries < 2 && f.ore >= 9 && safe && enough) wanted = "NAREFN";
        else if (s.have("NAWEAP") < 2 && safe && s.power >= 25 &&
                 ((!compactMap && richStart && s.credits >= 8200) ||
                  (f.tanks >= (compactMap ? 7 : 3) && s.credits >= (compactMap ? 5850 : 3750)))) wanted = "NAWEAP";
        else if (f.refineries < 2 && f.ore >= 9 && safe && (enough || (richStart && s.credits >= 1100))) wanted = "NAREFN";
        else if (!radar && enough && (safe || f.tanks >= 3)) wanted = "NARADR";
        else if (compactMap && f.refineries < 3 && f.ore >= 48 && f.miners >= 3 && s.credits >= 3800 && safe) wanted = "NAREFN";
        else if (wantLab && s.power >= 100) wanted = "NATECH";
        else if (lab && s.have("NANRCT") == 0 && s.power < 165 && s.credits >= 1250 && safe) wanted = "NANRCT";
        else if (lab && s.have("NAINDP") == 0 && s.credits >= 3750 && f.tanks >= 6 && safe) wanted = "NAINDP";
        else if (f.refineries < 3 && s.credits >= 2900 && f.miners >= 3 && f.ore >= 60 && f.tanks >= 5 && safe) wanted = "NAREFN";
        else if (s.have("NAWEAP") < 3 && s.credits >= 4900 && f.tanks >= 7 && s.power >= 28) wanted = "NAWEAP";
        else if (lab && s.have("NADEPT") == 0 && s.credits >= 2300 && s.have("SMCV") == 0 && f.tanks >= 6 && safe) wanted = "NADEPT";
        start(s, out, wanted);
    }

    if (!s.active("defense") && !out.laneUsed("defense") && s.credits > 110) {
        const int sentries = s.have("NALASR");
        const int coils = s.have("TESLA");
        const int flak = s.have("NAFLAK");
        const bool airAtHome = f.airThreat.valid() && distance(f.airThreat, f.home) <= 23.f;
        if (((f.hostileAir > s.have("HTK") + 2 * flak && (f.hostileAir >= 2 || airAtHome)) ||
             (airfieldSeen(s) && flak == 0 && s.credits >= 1900)) && flak < 3 && s.power >= 30) {
            start(s, out, "NAFLAK");
        } else if (blockedYardSince >= 0 && s.tick - blockedYardSince >= 22 &&
                   s.credits >= 750 && sentries < (s.credits >= 4000 ? 2 : 1) && s.have("NAWEAP") == 0) {
            start(s, out, "NALASR");
        } else if (racing && f.hostileArmor > 1 && coils < 2 && s.power >= 80 && s.credits > 950 && radar) {
            start(s, out, "TESLA");
        } else if (f.emergency && f.hostileFoot >= 3 && sentries < 2 && (racing || f.hostileFoot >= 10)) {
            start(s, out, "NALASR");
        } else if (f.emergency && f.hostileArmor >= 2 && f.localArmy < 2.5f && sentries < 1 && s.credits > 700) {
            start(s, out, "NALASR");
        } else if (lab && safe && s.power >= 200 && s.have("NAMISL") == 0 &&
                   s.credits >= (f.forts >= 2 ? 3000 : 4750) && start(s, out, "NAMISL")) {
            // Give the longer charging weapon the first slot against a fortification.
        } else if (lab && safe && s.power >= 200 && s.have("NAIRON") == 0 && f.tanks >= 5 && s.credits > 2650) {
            start(s, out, "NAIRON");
        }
    }
}

void Bot::train(const Step& s, const Situation& f, Orders& out) const {
    const bool threatened = f.emergency && f.localEnemy > std::max(1.8f, f.localArmy * 0.75f);
    const bool siegeNeeded = f.heavyForts > 0 || f.forts >= 3 ||
        (f.enemyBase.valid() && s.tick > 440 && f.hostileFoot >= 12);
    const int apocs = s.have("APOC"), rhinos = s.have("HTNK"), flak = s.have("HTK");
    const bool airfield = airfieldSeen(s);
    int desiredMiners = 2;
    if (f.ore >= 30 && (initialCredits >= 10000 || f.gems >= 10 || f.tanks >= 3)) desiredMiners = 3;
    if (f.refineries >= 2 && f.ore >= 60 && f.tanks >= 4 && s.credits >= 500) desiredMiners = 4;
    if (f.refineries >= 2 && f.ore >= 90 && f.tanks >= 6 && s.credits >= 380) desiredMiners = 5;
    if (s.credits > 9000) desiredMiners = std::min(3, desiredMiners);

    if (!s.active("vehicle") && !out.laneUsed("vehicle") && (!f.jammedFactory.valid() || f.alternateFactory)) {
        if (s.have("NACNST") == 0 && s.have("SMCV") == 0 && s.credits > 2400 && start(s, out, "SMCV")) {
            // Recover construction capability when an old yard is lost.
        } else if (f.refineries && f.miners == 0 && (f.ore > 0 || s.credits < 5500)) {
            start(s, out, "HARV");
        } else if ((f.hostileAir > 0 || (airfield && rhinos >= 4)) &&
                   flak + apocs < std::min(6, 1 + f.hostileAir / 2) &&
                   (f.airThreat.valid() || rhinos >= 2 || s.credits >= 1900)) {
            start(s, out, "HTK");
        } else if (f.miners < desiredMiners && f.refineries > 0 && !threatened && f.ore >= 9 &&
                   (f.tanks >= 4 || (f.miners == 1 && f.tanks >= 2) || (f.miners == 1 && s.credits < 2400)) &&
                   s.credits >= 140) {
            start(s, out, "HARV");
        } else if (siegeNeeded && (f.tanks >= 2 || s.credits > 5500) &&
                   s.have("V3") < std::min(5, 2 + f.heavyForts + f.forts / 3) &&
                   (!threatened || f.localArmy > 0.8f * f.localEnemy) && start(s, out, "V3")) {
            // Keep siege units behind a tank screen.
        } else if (siegeNeeded && f.tanks >= 3 && s.credits > 3250 && f.hostileAir <= 1 && s.have("ZEP") < 2 && start(s, out, "ZEP")) {
        } else if (rhinos >= 4 && s.credits >= 1000 && apocs < 1 + rhinos / 3 && start(s, out, "APOC")) {
        } else if (!threatened && f.hostileArmor >= 3 && s.have("DRON") < 1 && s.credits >= 1300 && f.tanks >= 4 &&
                   (rhinos % 3 == 1) && start(s, out, "DRON")) {
        } else {
            start(s, out, "HTNK");
        }
    }

    if (s.active("infantry") || out.laneUsed("infantry")) return;
    const bool haveFactory = s.have("NAWEAP") > 0;
    if (!threatened && s.have("SENGINEER") == 0 && s.tick - lastCapture > 35 &&
        ((initialCredits >= 10000 && s.credits > 1450) || (haveFactory && s.credits >= 550))) {
        for (const Entity& b : s.neutral) {
            if (techValue(b) > 0.f && distance(f.home, b.pos) < 40.f && defensibleTech(s, b)) {
                if (start(s, out, "SENGINEER")) return;
            }
        }
    }
    if (s.have("DOG") == 0 && !f.enemyBase.valid() && s.tick < 600 &&
        (s.credits > 1400 || (haveFactory && f.miners >= 2 && s.credits > 600))) {
        if (start(s, out, "DOG")) return;
    }
    if (f.hostileAir > flak + apocs && s.have("FLAKT") < std::min(8, f.hostileAir + 2) && s.credits > 280) {
        if (start(s, out, "FLAKT")) return;
    }
    if (f.hostileFoot >= 6 && s.have("DESO") < std::min(3, 1 + f.hostileFoot / 11) &&
        (s.credits >= 1050 || (threatened && f.hostileFoot > 10)) && start(s, out, "DESO")) return;
    if (siegeNeeded && s.credits > 2900 && s.have("BORIS") == 0 && start(s, out, "BORIS")) return;
    if ((f.hostileArmor >= 3 || (s.credits >= 3200 && f.tanks >= 3)) &&
        s.have("SHK") < std::min(10, 2 + f.hostileArmor / 2) && s.credits >= (threatened ? 450 : 1500)) {
        if (start(s, out, "SHK")) return;
    }
    int conscripts = s.have("E2");
    for (const Entity& b : s.buildings) conscripts += b.occupants;
    const int maxConscripts = threatened ? 12 : (s.credits >= 2700 ? 10 : 4);
    const int reserve = haveFactory ? (f.miners <= 1 ? 800 : 275) : (initialCredits >= 10000 ? 2100 : 2600);
    if (conscripts < maxConscripts && (s.credits >= reserve || threatened)) start(s, out, "E2");
}

void Bot::economy(const Step& s, const Situation& f, Orders& out) {
    if (f.alternateFactory && s.tick - lastPrimaryChange >= 45 &&
        out.request("primary_factory", *f.alternateFactory, string_view{})) lastPrimaryChange = s.tick;
    if (f.blockedReserve && !f.alternateFactory && s.have("NAWEAP") >= 2 && s.credits < 1800) {
        for (std::size_t i : s.forActor(f.blockedReserve->id)) {
            if (s.actions[i].kind == "sell" && out.add(s.actions[i])) break;
        }
    }
    const Product* project = s.active("building");
    if (project && project->state == "ready" && s.placements.empty()) {
        if (blockedYardSince < 0) blockedYardSince = s.tick;
    } else {
        blockedYardSince = -1;
    }
    place(s, f, out);
    for (const Action& a : s.actions) if (a.kind == "resume") out.add(a);
    buildings(s, f, out);
    train(s, f, out);
    if (s.credits <= 95 && f.miners == 0 && s.tick > 185) {
        for (const Entity& b : s.buildings) {
            if (!oneOf(b.type, {"NADEPT", "NARADR", "NAINDP", "NATECH"}) &&
                !(b.type == "NAPOWR" && s.power >= 170)) continue;
            for (std::size_t i : s.forActor(b.id)) {
                if (s.actions[i].kind == "sell" && out.add(s.actions[i])) return;
            }
        }
    }
}

void Bot::support(const Step& s, const Situation& f, Orders& out) {
    int ordersForRepairs = 0;
    if (s.credits > 450) {
        for (const Entity& b : s.buildings) {
            if (b.hp >= 80 || ordersForRepairs >= 3) continue;
            if (s.credits < 1200 && !(yard(b.type) || b.type == "NAWEAP" || b.type == "NAREFN")) continue;
            for (std::size_t i : s.forActor(b.id)) {
                if (s.actions[i].kind == "repair" && out.add(s.actions[i])) ++ordersForRepairs;
            }
        }
    }
    std::unordered_set<string_view> targets;
    for (std::size_t i = 0; i < s.units.size() && !out.full(); ++i) {
        const Entity& u = s.units[i];
        if (out.used(u.id)) continue;
        Track& t = tracks[i];
        if (engineer(u.type)) {
            const Entity* chosen = nullptr;
            float value = 0.f;
            for (const Entity& b : s.neutral) {
                if (targets.contains(b.id) || !defensibleTech(s, b)) continue;
                const float rank = techValue(b) - 0.47f * distance(u.pos, b.pos);
                if (techValue(b) > 0.f && rank > value) { value = rank; chosen = &b; }
            }
            const Action* capture = nullptr;
            for (std::size_t a : s.forActor(u.id)) {
                const Action& act = s.actions[a];
                if (act.kind == "capture" && !targets.contains(act.target)) {
                    if (chosen && act.target == chosen->id) { capture = &act; break; }
                    const auto foe = s.enemyIndex.find(act.target);
                    if (!chosen && foe != s.enemyIndex.end() && !f.emergency &&
                        distance(u.pos, s.foes[foe->second].pos) <= 5.f &&
                        !staticWeapon(s.foes[foe->second].type)) capture = &act;
                }
                if (act.kind == "engineer_repair" && !chosen && distance(u.pos, act.pos) < 4.f) capture = &act;
            }
            if (capture) {
                if (t.mission != Mission::capture || s.tick - t.issued > 16 || t.goal != capture->pos) {
                    if (out.add(*capture)) {
                        t.order(Mission::capture, capture->pos, s.tick);
                        lastCapture = s.tick;
                    }
                }
                targets.insert(capture->target);
            } else if (chosen) {
                targets.insert(chosen->id);
                if (t.mission != Mission::capture || s.tick - t.issued > 25) {
                    march(s, out, u, t, map.nearest(chosen->pos, 4), Mission::scout, false);
                }
            } else if (distance(u.pos, f.home) > 6.f) {
                march(s, out, u, t, map.nearest(f.home, 6), Mission::retreat, false);
            }
        } else if (miner(u.type)) {
            float danger = 0;
            Cell closest;
            for (const Entity& e : s.foes) {
                if (!e.fighting() || dog(e.type)) continue;
                const float d = distance(e.pos, u.pos);
                const float risk = (e.type == "DRON" ? 14.f : 8.f + strength(e)) - d;
                if (risk > danger) { danger = risk; closest = e.pos; }
            }
            if (danger > 2.f && (u.hp <= 60 || distance(closest, u.pos) < 4.3f)) {
                Cell safe = toward(u.pos, closest, -0.8f);
                if (distance(f.home, closest) > distance(u.pos, closest) + 3.f) safe = toward(u.pos, f.home, 0.50f);
                march(s, out, u, t, map.nearest(safe, 3), Mission::retreat, false, 10);
                continue;
            }
            if ((u.cargo > 0 && t.mission != Mission::retreat && t.mission != Mission::mine) ||
                s.tick - t.issued < 29 || s.tick - t.moved < 14) continue;
            const Action* best = nullptr;
            float value = -10000.f;
            for (std::size_t a : s.forActor(u.id)) {
                const Action& act = s.actions[a];
                if (act.kind != "harvest") continue;
                float score = (map.gems(act.pos) ? 7.f : 0.f) - distance(u.pos, act.pos);
                for (const Entity& other : s.units) {
                    if (other.id != u.id && miner(other.type) && distance(other.pos, act.pos) <= 1.5f) score -= 7.f;
                }
                if (score > value && (!closest.valid() || distance(closest, act.pos) > 7.f)) {
                    best = &act;
                    value = score;
                }
            }
            if (best && out.add(*best)) {
                t.order(Mission::mine, best->pos, s.tick);
            } else if (f.refineries > 0 && (!f.emergency || distance(u.pos, f.home) < 16.f)) {
                Cell patch;
                float score = 31.f;
                for (Cell ore : nearbyOre) {
                    if (!map.passable(ore) || (closest.valid() && distance(ore, closest) < 10.f)) continue;
                    const float cost = distance(u.pos, ore) + 0.42f * distance(f.home, ore) - (map.gems(ore) ? 4.f : 0.f);
                    if (cost < score) { score = cost; patch = ore; }
                }
                if (patch.valid() && distance(u.pos, patch) > 2.f) {
                    march(s, out, u, t, patch, Mission::mine, false);
                }
            }
        }
    }
}

} // namespace steppe
