#include "steppe.hpp"

#include <cmath>
#include <limits>

namespace steppe {

float strength(const Entity& u) {
    float power = 0.8f;
    if (u.building()) {
        if (u.type == "GTGCAN") power = 4.6f;
        else if (oneOf(u.type, {"TESLA", "ATESLA", "YAPSYT"})) power = 2.5f;
        else if (staticWeapon(u.type)) power = 1.1f;
        else if (u.type.starts_with("CA") && u.capacity > 0) power = 1.6f;
        else power = 0.f;
    } else if (oneOf(u.type, {"APOC", "MIND", "SREF", "ZEP", "DISK"})) power = 2.1f;
    else if (oneOf(u.type, {"HTNK", "MGTK", "YTNK", "TNKD", "SCHP", "YURIPR"})) power = 1.35f;
    else if (oneOf(u.type, {"MTNK", "LTNK", "TELE", "V3", "BFRT", "DTRUCK", "DRON"})) power = 1.0f;
    else if (oneOf(u.type, {"SHK", "DESO", "YURI", "TANY", "BORIS", "GHOST", "VIRUS", "GGI"})) power = 0.62f;
    else if (u.infantry()) power = dog(u.type) ? 0.14f : 0.24f;
    return power * (0.35f + 0.0065f * static_cast<float>(u.hp)) * (1.f + 0.12f * static_cast<float>(u.veterancy));
}

float shotRange(const Entity& u) {
    if (u.type == "V3" || u.type == "GTGCAN") return 16.f;
    if (u.type == "BORIS") return 11.f;
    if (oneOf(u.type, {"SREF", "YTNK", "MIND", "TESLA", "HTK", "FLAKT", "NAFLAK"})) return 8.f;
    if (oneOf(u.type, {"HTNK", "MTNK", "LTNK", "APOC", "MGTK", "TNKD", "DESO"})) return 6.f;
    if (oneOf(u.type, {"DRON", "ZEP"}) || dog(u.type)) return 1.5f;
    return 5.f;
}

float hitPoints(const Entity& u) {
    float maxHp = 260.f;
    if (u.building()) {
        if (yard(u.type)) maxHp = 1000.f;
        else if (u.type.ends_with("WEAP") || superStructure(u.type)) maxHp = 1000.f;
        else if (u.type == "GTGCAN") maxHp = 900.f;
        else if (staticWeapon(u.type)) maxHp = 450.f;
        else maxHp = 750.f;
    } else if (u.infantry()) maxHp = u.type == "SHK" ? 130.f : 100.f;
    else if (u.type == "HTNK") maxHp = 400.f;
    else if (u.type == "APOC" || u.type == "BFRT") maxHp = 800.f;
    else if (u.type == "ZEP") maxHp = 2000.f;
    else if (miner(u.type)) maxHp = 800.f;
    else if (u.type == "DRON") maxHp = 100.f;
    else if (mcv(u.type)) maxHp = 1000.f;
    return maxHp * 0.01f * static_cast<float>(u.hp);
}

float damage(const Entity& a, const Entity& b) {
    float hit = 28.f;
    if (dog(a.type) || a.type == "DRON") return 250.f;
    if (a.type == "HTNK") hit = b.infantry() ? 20.f : 82.f;
    else if (a.type == "APOC") hit = b.infantry() ? 34.f : 135.f;
    else if (a.type == "V3" || a.type == "ZEP") hit = 170.f;
    else if (a.type == "SHK") hit = b.infantry() ? 72.f : 58.f;
    else if (a.type == "DESO") hit = b.infantry() ? 115.f : 38.f;
    else if (oneOf(a.type, {"HTK", "FLAKT", "NAFLAK"})) hit = b.infantry() || b.air() ? 45.f : 18.f;
    else if (a.type == "E2") hit = b.infantry() ? 16.f : 9.f;
    return hit * (a.veterancy == 3 ? 1.45f : 1.f);
}

namespace {

float fightDistance(const Entity& a, const Entity& b) {
    Cell p = b.pos;
    if (b.building()) {
        const Cell size = foundation(b.type);
        p.x = std::clamp(a.pos.x, p.x, p.x + size.x - 1);
        p.y = std::clamp(a.pos.y, p.y, p.y + size.y - 1);
    }
    return distance(a.pos, p);
}

bool canHurt(const Entity& u, const Entity& e) {
    if (dog(u.type)) return e.infantry() && !e.air();
    if (u.type == "DRON") return !e.building() && !e.air();
    if (e.air()) return oneOf(u.type, {"HTK", "FLAKT", "NAFLAK", "APOC", "YAGGUN", "FV", "IFV", "ROCK"});
    return true;
}

float targetValue(const Entity& u, const Entity& e) {
    if (e.air()) return e.type == "ZEP" || e.type == "DISK" ? 40.f : 32.f;
    if (u.type == "DRON") {
        if (miner(e.type)) return 42.f;
        if (e.infantry()) return 12.f;
        return 34.f;
    }
    if (u.type == "V3" || u.type == "ZEP") {
        if (superStructure(e.type) || e.type == "GTGCAN") return 55.f;
        if (yard(e.type)) return 47.f;
        if (staticWeapon(e.type) || e.type.ends_with("WEAP")) return 42.f;
        if (e.building()) return 30.f;
        if (!e.infantry()) return 13.f;
        return 16.f;
    }
    if (staticWeapon(e.type)) return e.type == "GTGCAN" ? 34.f : 25.f;
    if (e.type.starts_with("CA") && e.building()) return e.capacity > 0 ? 17.f : 9.f;
    if (e.building()) {
        if (superStructure(e.type)) return 32.f;
        if (yard(e.type)) return 31.f;
        if (e.type.ends_with("WEAP")) return 24.f;
        if (e.type.ends_with("REFN")) return 22.f;
        return 16.f;
    }
    if (e.type == "DRON") return 42.f;
    if (oneOf(e.type, {"YURI", "MIND", "YURIPR", "YTNK", "SREF", "TANY", "BORIS", "DESO"})) return 37.f;
    if (mcv(e.type)) return 40.f;
    if (miner(e.type)) return 18.f;
    if (e.infantry()) {
        if (engineer(e.type)) return 23.f;
        if (e.type == "GGI" || e.type == "SHK") return 27.f;
        return u.infantry() || u.type == "HTK" ? 23.f : 14.f;
    }
    return 30.f;
}

bool dangerous(const Entity& e, const Entity& u) {
    if (u.air()) return oneOf(e.type, {"APOC", "FV", "HTK", "FLAKT", "ROCK", "GGI", "NAFLAK",
                                       "NASAM", "YAGGUN", "AIMD", "AEGIS", "AGGI", "GAGUN"});
    if (e.building()) return staticWeapon(e.type) || (e.type.starts_with("CA") && e.capacity > 0);
    return e.fighting() && (!dog(e.type) || u.infantry());
}

Cell avoid(const Terrain& map, const Entity& u, Cell threat, Cell home) {
    constexpr int radius = 6, side = 2 * radius + 1;
    std::array<bool, side * side> visited{};
    std::array<Cell, side * side> queue{};
    int begin = 0, end = 1;
    visited[radius * side + radius] = true;
    queue[0] = u.pos;
    Cell best;
    float value = -1000.f;
    const float old = distance(u.pos, threat);
    while (begin < end) {
        const Cell p = queue[begin++];
        const float travel = distance(u.pos, p);
        const float safety = distance(p, threat) - old;
        const float rank = 2.0f * safety - 0.20f * distance(p, home) - 0.13f * travel;
        if (travel >= 2.f && safety >= 1.f && rank > value) { best = p; value = rank; }
        for (int dy = -1; dy <= 1; ++dy) {
            for (int dx = -1; dx <= 1; ++dx) {
                const Cell q{p.x + dx, p.y + dy};
                const int x = q.x - u.pos.x + radius, y = q.y - u.pos.y + radius;
                if (x < 0 || x >= side || y < 0 || y >= side || visited[y * side + x]) continue;
                if (!map.passable(q) || distance(u.pos, q) > radius + 0.5f) continue;
                if (dx && dy && !map.passable({p.x + dx, p.y}) && !map.passable({p.x, p.y + dy})) continue;
                visited[y * side + x] = true;
                queue[end++] = q;
            }
        }
    }
    return best;
}

Cell formation(const Terrain& map, const Entity& u, const Track& t, Cell goal, Cell front, int width,
               const std::unordered_set<int>& reserved) {
    const float d = distance(front, goal);
    const int side = (t.serial * 7 % 17) - 8;
    const int depth = (t.serial * 5 % 7) - 3;
    const float x = d > 1.f ? static_cast<float>(goal.x - front.x) / d : 1.f;
    const float y = d > 1.f ? static_cast<float>(goal.y - front.y) / d : 0.f;
    const float spread = static_cast<float>(width) * 0.125f * static_cast<float>(side);
    const float back = static_cast<float>(depth) * 0.65f - (u.type == "V3" ? 6.f : 0.f);
    const Cell desired{goal.x + static_cast<int>(std::round(y * spread + x * back)),
                       goal.y + static_cast<int>(std::round(-x * spread + y * back))};
    Cell best;
    float bestCost = std::numeric_limits<float>::max();
    for (int dy = -3; dy <= 3; ++dy) {
        for (int dx = -3; dx <= 3; ++dx) {
            const Cell p{desired.x + dx, desired.y + dy};
            if (!map.passable(p)) continue;
            const int index = p.y * Terrain::width + p.x;
            float cost = distance(p, desired) + 0.13f * distance(p, goal);
            if (reserved.contains(index)) cost += 8.f;
            if (p == u.pos) cost += 0.9f;
            if (cost < bestCost) { best = p; bestCost = cost; }
        }
    }
    return best;
}

struct Shot {
    const Action* act = nullptr;
    int enemy = -1;
    float range = 0.f;
};

Shot chooseShot(const Step& s, const Entity& u, const Track* track, const Situation& f,
                const std::vector<float>& assigned) {
    Shot best;
    float value = -1000.f;
    const float range = shotRange(u);
    for (std::size_t a : s.forActor(u.id)) {
        const Action& act = s.actions[a];
        if (act.kind != "attack") continue;
        const auto target = s.enemyIndex.find(act.target);
        if (target == s.enemyIndex.end()) continue;
        const int index = target->second;
        const Entity& e = s.foes[index];
        if (!canHurt(u, e)) continue;
        const float d = fightDistance(u, e);
        float lead = f.advancing ? 2.1f : 1.4f;
        if (u.type == "DRON" && !e.infantry()) lead = 7.f;
        if (d > range + lead && u.type != "ZEP") continue;
        if (!f.advancing && distance(u.pos, f.home) < 19.f && distance(e.pos, f.home) > 29.f) continue;
        if (u.type == "V3" && !e.building() && d < 5.f) continue;
        if (u.type == "BORIS" && !e.building() && d > 6.5f) continue;
        const float hp = hitPoints(e);
        const float ally = assigned[index];
        const float shot = damage(u, e);
        float score = targetValue(u, e) - 0.8f * d - 3.4f * std::max(0.f, d - range);
        score += 0.060f * static_cast<float>(100 - e.hp);
        if (d <= range + 0.5f && hp - ally <= shot && ally < hp) score += 7.f;
        if (ally >= hp + 0.15f * shot) score -= 15.f;
        else if (ally > 0.f) score += 3.2f;
        if (track && track->mission == Mission::fire && track->targetType == e.type &&
            distance(track->goal, e.pos) <= 2.f) score += 4.5f;
        if (f.emergency && distance(e.pos, f.threat) < 9.f && !e.building() && !miner(e.type)) score += 4.f;
        if (score > value) { best = {&act, index, d}; value = score; }
    }
    return best;
}

} // namespace

void Bot::combat(const Step& s, const Situation& f, Orders& out) {
    std::vector<float> assigned(s.foes.size());
    std::unordered_set<int> reserved;
    std::unordered_map<string_view, int> garrisoned;
    const int formationWidth = std::clamp(2 + f.tanks / 2, 3, 7);
    const Entity* fort = nullptr;
    for (const Entity& e : s.foes) {
        if (!oneOf(e.type, {"GTGCAN", "TESLA", "YAPSYT", "ATESLA"})) continue;
        if (!fort || distance(e.pos, f.front) < distance(fort->pos, f.front)) fort = &e;
    }

    for (const Entity& b : s.buildings) {
        if (!staticWeapon(b.type) || out.used(b.id)) continue;
        const Shot shot = chooseShot(s, b, nullptr, f, assigned);
        if (shot.act && out.add(*shot.act)) assigned[shot.enemy] += damage(b, s.foes[shot.enemy]);
    }
    for (std::size_t i = 0; i < s.units.size() && !out.full(); ++i) {
        const Entity& u = s.units[i];
        if (!u.fighting() || out.used(u.id)) continue;
        Track& t = tracks[i];
        if (s.rally == Cell{84, 85} && u.category == "vehicle" && s.tick - t.born < 12) {
            const bool stillInFactory = std::any_of(s.buildings.begin(), s.buildings.end(), [&](const Entity& b) {
                return b.type == "NAWEAP" && u.pos == Cell{b.pos.x + 2, b.pos.y + 1};
            });
            if (stillInFactory) continue;
        }
        if (t.mission == Mission::retreat && s.tick - t.issued < 7 &&
            distance(u.pos, t.goal) > 1.5f && s.tick - t.moved < 4) continue;
        Cell danger;
        const Entity* closeEnemy = nullptr;
        float nearest = 1000.f;
        int infantryCluster = 0;
        for (const Entity& e : s.foes) {
            if (!dangerous(e, u)) continue;
            const float d = fightDistance(u, e);
            if (d < nearest) { nearest = d; danger = e.pos; closeEnemy = &e; }
            if (u.type == "DESO" && e.infantry() && !e.air() && d < 7.f) ++infantryCluster;
        }
        const Shot shot = chooseShot(s, u, &t, f, assigned);
        const bool finishing = shot.act && shot.range <= shotRange(u) &&
            hitPoints(s.foes[shot.enemy]) <= damage(u, s.foes[shot.enemy]) && !s.foes[shot.enemy].building();
        const bool withdrawing = (u.hp <= (u.veterancy >= 1 ? 42 : 29) && nearest < 8.5f && !finishing &&
            (!u.infantry() || u.type == "DESO" || u.type == "BORIS")) ||
            (dog(u.type) && closeEnemy && !closeEnemy->infantry() && nearest < 5.5f) ||
            (u.type == "V3" && nearest < 5.5f && closeEnemy && !closeEnemy->building());
        if (withdrawing) {
            const Cell safe = avoid(map, u, danger, f.home);
            if (march(s, out, u, t, safe, Mission::retreat, false, 13)) continue;
        }

        if (u.type == "DESO" && (infantryCluster >= 4 || t.mission == Mission::deploy)) {
            int friends = 0;
            for (const Entity& other : s.units) {
                if (other.id != u.id && distance(other.pos, u.pos) < 8.f) ++friends;
            }
            const bool deployed = t.mission == Mission::deploy;
            const bool want = infantryCluster >= (deployed ? 2 : 4) && friends <= (deployed ? 2 : 0);
            if (deployed && want) continue;
            if (deployed != want && s.tick - t.issued > 12) {
                for (std::size_t a : s.forActor(u.id)) {
                    if (s.actions[a].kind != "deploy" || !out.add(s.actions[a])) continue;
                    t.order(want ? Mission::deploy : Mission::none, u.pos, s.tick);
                    break;
                }
                if (out.used(u.id)) continue;
            }
        }

        if (shot.act && (shot.range <= shotRange(u) + 1.5f || nearest < 6.f || f.advancing || u.type == "DRON")) {
            const Entity& target = s.foes[shot.enemy];
            if (shot.range <= shotRange(u) + 0.7f) assigned[shot.enemy] += damage(u, target);
            const bool same = t.mission == Mission::fire && t.targetType == target.type && distance(t.goal, target.pos) <= 1.7f;
            if (same && s.tick - t.issued < 17) continue;
            if (out.add(*shot.act)) {
                t.order(Mission::fire, target.pos, s.tick, target.type);
                continue;
            }
        }

        if (u.type == "E2" && (nearest < 15.f || s.tick < 125 || !f.advancing)) {
            const Entity* shelter = nullptr;
            float rank = 0.f;
            auto evaluate = [&](const Entity& b) {
                if (b.capacity < 3 || b.hp < 40) return;
                const float d = distance(u.pos, b.pos);
                const float line = distance(f.goal, b.pos);
                if (d > 11.f || distance(b.pos, s.rally) > distance(f.home, s.rally) + 1.f) return;
                const int capacity = std::min(b.capacity, f.emergency ? 9 : 5);
                if (b.occupants + garrisoned[b.id] >= capacity) return;
                const float value = 16.f - d - 0.4f * line;
                if (value > rank) { rank = value; shelter = &b; }
            };
            for (const Entity& b : s.neutral) evaluate(b);
            for (const Entity& b : s.buildings) evaluate(b);
            if (shelter) {
                if (t.mission == Mission::garrison && t.goal == shelter->pos && s.tick - t.issued < 28) {
                    ++garrisoned[shelter->id];
                    continue;
                }
                bool sent = false;
                for (std::size_t a : s.forActor(u.id)) {
                    if (s.actions[a].kind == "garrison" && s.actions[a].target == shelter->id && out.add(s.actions[a])) {
                        sent = true;
                        break;
                    }
                }
                if (sent || out.request("garrison", u, shelter->id)) {
                    t.order(Mission::garrison, shelter->pos, s.tick);
                    ++garrisoned[shelter->id];
                    continue;
                }
            }
        }

        if (dog(u.type) && !f.emergency) {
            if (s.have("NAWEAP") == 0 && distance(f.home, s.rally) > 42.f && s.grid.samples().size() < 720) {
                const Entity* minerScout = nullptr;
                for (const Entity& harvester : s.units) {
                    if (miner(harvester.type) && distance(harvester.pos, f.home) > 5.f &&
                        (!minerScout || distance(harvester.pos, u.pos) < distance(minerScout->pos, u.pos))) {
                        minerScout = &harvester;
                    }
                }
                const Cell bias = minerScout ? toward(f.home, minerScout->pos, 0.8f) : f.home;
                const Cell oreAccess = explore(s, u.pos, bias);
                if (march(s, out, u, t, oreAccess, Mission::scout, false, 27)) continue;
            }
            const Cell bias = enemyEstimate.valid() ? enemyEstimate : s.rally;
            Cell goal = f.enemyBase.valid() ? map.nearest(toward(f.enemyBase, u.pos, 0.20f), 4) :
                explore(s, u.pos, bias);
            if (!f.enemyBase.valid() && distance(u.pos, f.home) < 17.f && distance(u.pos, s.rally) > 24.f &&
                (!goal.valid() || distance(u.pos, goal) < 21.f)) goal = s.rally;
            march(s, out, u, t, goal, Mission::scout, false, 24);
            continue;
        }
        if (u.type == "DRON" && f.advancing) {
            const Entity* victim = nullptr;
            float best = 31.f;
            for (const Entity& e : s.foes) {
                if (e.air() || e.building() || e.infantry()) continue;
                const float candidate = distance(u.pos, e.pos) - (miner(e.type) ? 5.f : 0.f);
                if (candidate < best) { best = candidate; victim = &e; }
            }
            if (victim && march(s, out, u, t, victim->pos, Mission::scout, true, 16)) continue;
        }
        Cell goal = f.goal;
        if (f.airThreat.valid() && oneOf(u.type, {"HTK", "FLAKT"}) && distance(f.airThreat, f.home) < 26.f) {
            goal = toward(f.airThreat, f.home, 0.30f);
        }
        if (f.advancing && !u.air() && distance(u.pos, f.front) > 15.f &&
            distance(u.pos, goal) > distance(f.front, goal) + 11.f) {
            goal = toward(f.front, goal, std::min(0.35f, 6.f / std::max(1.f, distance(f.front, goal))));
        }
        if (fort && !f.emergency && !u.air() && u.type != "V3" && u.type != "BORIS" && f.tanks < 11 &&
            distance(fort->pos, goal) < 16.f && (!closeEnemy || closeEnemy == fort || nearest > 8.f)) {
            const float buffer = fort->type == "GTGCAN" ? 16.5f : 10.5f;
            const float range = distance(f.home, fort->pos);
            if (range > buffer) goal = toward(fort->pos, f.home, buffer / range);
        }
        if (u.type != "V3" && goal == f.staging && distance(u.pos, f.staging) <= 4.f && !danger.valid()) continue;
        if (u.type == "V3" && danger.valid() && nearest >= 9.f && nearest <= 15.f &&
            t.mission == Mission::fire && s.tick - t.issued < 18) continue;
        if (u.type == "V3" && fort && (!f.emergency || f.localArmy > f.localEnemy) &&
            distance(fort->pos, u.pos) < 39.f) {
            Cell firingCell;
            float bestCost = std::numeric_limits<float>::max();
            for (int dy = -17; dy <= 17; ++dy) {
                for (int dx = -17; dx <= 17; ++dx) {
                    const Cell p{fort->pos.x + dx, fort->pos.y + dy};
                    const float range = distance(p, fort->pos);
                    if (range < 14.f || range > 17.1f || !map.passable(p)) continue;
                    if (distance(p, f.home) > distance(fort->pos, f.home)) continue;
                    float cost = distance(u.pos, p) + 0.24f * distance(f.front, p) + 0.65f * (17.1f - range);
                    if (reserved.contains(p.y * Terrain::width + p.x)) cost += 5.f;
                    if (danger.valid() && closeEnemy != fort && nearest < 13.f) {
                        cost += std::max(0.f, 9.f - distance(p, danger)) * 3.f;
                    }
                    if (cost < bestCost) { bestCost = cost; firingCell = p; }
                }
            }
            if (firingCell.valid() && distance(u.pos, firingCell) > 1.f) {
                reserved.insert(firingCell.y * Terrain::width + firingCell.x);
                if (march(s, out, u, t, firingCell, Mission::march, true, 42)) continue;
            }
        }
        if (u.air() && f.enemyBase.valid() && f.advancing) goal = f.enemyBase;
        Cell slot = formation(map, u, t, goal, f.front, formationWidth, reserved);
        if (!slot.valid() || (goal == s.rally && distance(slot, goal) > 4.f)) slot = goal;
        if (slot.valid()) reserved.insert(slot.y * Terrain::width + slot.x);
        if (nearest > 6.f || f.advancing || f.emergency || t.mission != Mission::fire) {
            march(s, out, u, t, slot, Mission::march, !u.air() || u.type == "ZEP", 40);
        }
    }
}

void Bot::superweapons(const Step& s, const Situation& f, Orders& out) const {
    string_view bestType;
    Cell bestCell;
    float best = 0.f;
    for (const Value& weapon : s.view["superweapons"].array()) {
        const string_view type = weapon["type"].string();
        if (weapon["target"].string() != "cell") continue;
        if (type == "NukeSpecial") {
            for (const Entity& seed : s.foes) {
                for (Cell offset : {Cell{0, 0}, Cell{2, 0}, Cell{-2, 0}, Cell{0, -2}, Cell{0, 2}}) {
                    const Cell p{seed.pos.x + offset.x, seed.pos.y + offset.y};
                    if (!map.sampled(p)) continue;
                    float value = -4.3f;
                    for (const Entity& e : s.foes) {
                        if (e.air()) continue;
                        const float d = distance(p, e.pos);
                        if (d > 8.f) continue;
                        float weight = e.building() ? 1.9f : strength(e);
                        if (yard(e.type) || superStructure(e.type)) weight = 4.0f;
                        else if (staticWeapon(e.type)) weight = 2.8f;
                        value += weight * std::max(0.25f, 1.f - 0.10f * d);
                    }
                    for (const Entity& b : s.buildings) if (distance(b.pos, p) < 9.f) value -= yard(b.type) ? 7.f : 3.f;
                    for (const Entity& u : s.units) if (distance(u.pos, p) < 8.f) value -= 0.9f * strength(u);
                    if (value > best) { best = value; bestCell = p; bestType = type; }
                }
            }
        } else if (type == "IronCurtainSpecial") {
            for (const Entity& u : s.units) {
                if (!oneOf(u.type, {"HTNK", "APOC"}) || !map.sampled(u.pos)) continue;
                float value = -2.1f;
                float nearest = 40.f;
                for (const Entity& e : s.foes) if (dangerous(e, u)) nearest = std::min(nearest, fightDistance(u, e));
                if (nearest > 13.f) continue;
                for (const Entity& other : s.units) {
                    if (std::abs(other.pos.x - u.pos.x) > 1 || std::abs(other.pos.y - u.pos.y) > 1) continue;
                    if (other.infantry()) value -= 1.5f;
                    else if (other.fighting() && !other.air()) value += 1.45f * strength(other);
                }
                if (value > best) { best = value; bestCell = u.pos; bestType = type; }
            }
        } else if (oneOf(type, {"ParaDropSpecial", "AmerParaDropSpecial"})) {
            const Cell target = f.emergency ? toward(f.home, f.threat, 0.50f) :
                f.advancing ? toward(f.front, f.goal, 0.55f) : f.staging;
            const Cell drop = map.nearest(target, 6, true);
            if (drop.valid() && best < 1.8f) { best = 1.8f; bestCell = drop; bestType = type; }
        } else if (type == "SpyPlaneSpecial" && best < 0.7f) {
            const Cell bias = f.enemyBase.valid() ? f.enemyBase : enemyEstimate;
            Cell scan;
            float score = -1000.f;
            for (std::uint32_t i : s.grid.samples()) {
                const Cell p{static_cast<int>(i % Terrain::width), static_cast<int>(i / Terrain::width)};
                if (distance(p, f.home) < 10.f) continue;
                float rank = -distance(p, bias);
                for (Cell d : {Cell{-6, 0}, Cell{6, 0}, Cell{0, -6}, Cell{0, 6}}) {
                    if (!map.known({p.x + d.x, p.y + d.y})) rank += 2.1f;
                }
                if (rank > score) { score = rank; scan = p; }
            }
            if (scan.valid()) { best = 0.7f; bestCell = scan; bestType = type; }
        }
    }
    if (bestCell.valid()) out.superweapon(bestType, bestCell);
}

} // namespace steppe
