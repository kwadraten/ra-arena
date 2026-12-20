// kstorm combat: scouting, defense, attack waves, target selection, superweapons.
#include "bot.hpp"
#include "maps.hpp"

namespace kst {
namespace {

bool is_combat_unit(const Obj& u) {
    if (is_harvester(u.type) || is_mcv(u.type) || is_engineer(u.type)) return false;
    if (u.type == "SPY" || u.type == "CLEG" || u.type == "JUMPJET") return false;
    if (u.type == "LCRF") return false;   // transport: no attack capability, never a warship
    if (u.type == "HORNET") return false; // carrier aircraft auto-attack; do not order
    if (u.category == "infantry") return true;
    if (u.category == "vehicle") return true;
    if (u.category == "aircraft") return true;
    if (u.is_naval()) return true;
    return false;
}

bool is_aa_type(const std::string& t) {
    return t == "FLAKT" || t == "NAFLAK" || t == "NASAM" || t == "AEGIS" || t == "HTK" || t == "YTNK" ||
           t == "IFV" || t == "Gattling";
}

int target_value(const Obj& e) {
    if (is_harvester(e.type)) return 1000;
    if (e.is_building()) {
        if (is_refinery(e.type)) return 1000;
        if (is_conyard(e.type)) return 950;
        if (e.type == "GAWEAP" || e.type == "NAWEAP" || e.type == "YAWEAP") return 800;
        if (is_power(e.type)) return 450;
        if (e.type == "GAPILE" || e.type == "NAHAND" || e.type == "YABRCK") return 500;
        if (is_aa_type(e.type)) return 400;
        return 300;
    }
    if (e.category == "infantry") return is_aa_type(e.type) ? 300 : 150;
    if (e.category == "aircraft") return 250;
    if (e.is_naval()) return 300;
    if (is_aa_type(e.type)) return 300;
    return 220;  // vehicles
}

// Best `attack` candidate for a unit. maxDist bounds target distance from the unit.
const Action* best_attack_target(const World& w, const Obj& u, int maxDist, bool airPref = false,
                                 bool shipPref = false) {
    const Action* best = nullptr;
    long long bestScore = -(1LL << 60);
    for (const Action& a : w.actions) {
        if (a.kind != "attack" || a.unit != u.id) continue;
        const Obj* target = nullptr;
        for (const Obj& e : w.enemies)
            if (e.id == a.target) { target = &e; break; }
        if (!target) continue;
        int d = dist(u.x, u.y, target->x, target->y);
        if (d > maxDist) continue;
        long long val = target_value(*target);
        if (airPref) {
            if (target->is_infantry() && !is_aa_type(target->type)) val = val * 6 / 10;
            else if (is_harvester(target->type) || target->is_building() || target->category == "vehicle")
                val = val * 3 / 2;
        }
        if (shipPref && target->is_naval()) val += 600;
        if (airPref && is_aa_type(target->type)) val = val * 2;  // aircraft dislike AA
        long long score = val * 100 / (target->hp + 20) - d * 5;
        if (!best || score > bestScore) { best = &a; bestScore = score; }
    }
    return best;
}

// Enemies (non-building) within 25 cells of any of our buildings or harvesters.
bool base_threat(const World& w, const State& s, int& tx, int& ty, int& count) {
    tx = -1; ty = -1; count = 0;
    int bd = 1 << 30;
    const int lim = 25 * 25;
    for (const Obj& e : w.enemies) {
        if (e.is_building()) continue;
        int d = 1 << 30;
        if (s.baseX >= 0) d = std::min(d, dist2(e.x, e.y, s.baseX, s.baseY));
        for (const Obj& b : w.buildings) d = std::min(d, dist2(e.x, e.y, b.x, b.y));
        if (d <= lim) {
            ++count;
            if (d < bd) { bd = d; tx = e.x; ty = e.y; }
        }
    }
    return tx >= 0;
}

// ---------------------------------------------------------------------------
// Persistent combat memory (per process; one match per process).
// ---------------------------------------------------------------------------
struct CombatMem {
    int lastTick = -1;
    std::vector<std::pair<int, int>> bldPos;  // remembered enemy building areas
    int bldIdx = 0;
    std::vector<int> sweepVisited;
    int sweepWp = -1;
    int scoutWp = -1;
    std::vector<int> scoutVisited;
    std::unordered_set<int> badFront;
    int airFrontTick = -1;
    int airFrontX = -1, airFrontY = -1;
    bool everSawEnemyBuilding = false;
    bool waveLaunched = false;
    int waveLaunchTick = -1;
};

void remember_bld(CombatMem& cm, int x, int y) {
    for (auto& p : cm.bldPos)
        if (dist(p.first, p.second, x, y) <= 6) return;
    cm.bldPos.emplace_back(x, y);
}

bool cell_adjacent_ok(const Obj& u, int x, int y) {
    return std::max(std::abs(u.x - x), std::abs(u.y - y)) >= 2;
}

// Systematic end-game exploration: nearest unexplored cell (adjacent to known water for
// ships, or adjacent to any known cell for aircraft) to (fromX,fromY). Never returns a
// cell that was already probed without revealing anything (badFront).
bool frontier_target(const State& s, int fromX, int fromY, bool waterAdj,
                     const std::unordered_set<int>& bad, int& gx, int& gy) {
    const MapMem& m = s.map;
    const MapInfo* mi = map_info(s.mapName);
    int w = mi ? mi->w : 200, h = mi ? mi->h : 200;
    if (w > kMapSide) w = kMapSide;
    if (h > kMapSide) h = kMapSide;
    int minx = w, maxx = -1, miny = h, maxy = -1;
    for (int y = 0; y < h; ++y)
        for (int x = 0; x < w; ++x)
            if (m.kind[m.idx(x, y)] != 255) {
                if (x < minx) minx = x;
                if (x > maxx) maxx = x;
                if (y < miny) miny = y;
                if (y > maxy) maxy = y;
            }
    if (maxx < 0) return false;
    const int x0 = std::max(0, minx - 6), x1 = std::min(w - 1, maxx + 6);
    const int y0 = std::max(0, miny - 6), y1 = std::min(h - 1, maxy + 6);
    static const int nb[4][2] = {{1, 0}, {-1, 0}, {0, 1}, {0, -1}};
    long long bd = (1LL << 60);
    bool found = false;
    for (int y = y0; y <= y1; ++y)
        for (int x = x0; x <= x1; ++x) {
            const int id = m.idx(x, y);
            if (m.kind[id] != 255 || bad.count(id)) continue;
            bool ok = false;
            for (int k = 0; k < 4; ++k) {
                const int nx = x + nb[k][0], ny = y + nb[k][1];
                if (!m.in(nx, ny)) continue;
                const int nid = m.idx(nx, ny);
                if (m.kind[nid] == 255) continue;
                if (waterAdj && !(m.kind[nid] == 2 || m.water(nx, ny))) continue;
                ok = true;
                break;
            }
            if (!ok) continue;
            const long long d = dist2(x, y, fromX, fromY);
            if (d < bd) { bd = d; gx = x; gy = y; found = true; }
        }
    return found;
}

// ---------------------------------------------------------------------------
// BFS over known reachable terrain (4-connected) to find the best cell toward
// (gx,gy). This guarantees the parameterized march/attack_march target is
// reachable on explored map memory (unreachable cells get rejected).
// ---------------------------------------------------------------------------
int g_seen[kMapSide * kMapSide];
int g_dist[kMapSide * kMapSide];
int g_gen = 0;

bool cell_is_used(const std::vector<int>& used, int x, int y) {
    const int id = y * kMapSide + x;
    return std::find(used.begin(), used.end(), id) != used.end();
}

// Frontier exploration over known reachable terrain (4-connected). If the goal itself is
// reachable/close via known passable cells, head there; otherwise step to the best reachable
// frontier cell (adjacent to unexplored terrain) weighted by distance to goal. This avoids
// dead-end local minima (e.g. lake peninsulas) while keeping every target cell known-passable
// and reachable (parameterized march requests to unreachable cells get rejected).
bool explore_step_cell(const State& s, const OrderBook& ob, const Obj& u, int gx, int gy, bool water,
                       const std::vector<int>& used, int& ox, int& oy, int reachRad2 = 36) {
    const MapMem& m = s.map;
    if (!m.in(u.x, u.y)) return false;
    ++g_gen;
    if (g_gen <= 0) {
        std::fill(g_seen, g_seen + kMapSide * kMapSide, 0);
        g_gen = 1;
    }
    auto traversable = [&](int x, int y) -> bool {
        if (!m.in(x, y)) return false;
        const int id = m.idx(x, y);
        if (m.kind[id] == 255) return false;  // unknown: only target frontier, never traverse
        if (water) return m.water(x, y) && m.bld[id] != 1;
        return m.passable_land(x, y);
    };
    auto is_frontier = [&](int x, int y) -> bool {
        const int nb[4][2] = {{1, 0}, {-1, 0}, {0, 1}, {0, -1}};
        for (int k = 0; k < 4; ++k) {
            const int nx = x + nb[k][0], ny = y + nb[k][1];
            if (!m.in(nx, ny)) continue;
            if (m.kind[m.idx(nx, ny)] == 255) return true;
        }
        return false;
    };
    std::vector<int> q;
    q.reserve(2048);
    const int start = m.idx(u.x, u.y);
    g_seen[start] = g_gen;
    g_dist[start] = 0;
    q.push_back(start);
    int bestFrontier = -1;
    long long bestFrontierScore = (1LL << 60);
    int bestReach = -1;
    long long bestReachD = (1LL << 60);
    int bestReachSteps = 1 << 30;
    long long bestFrontierGoalD = (1LL << 60);
    for (std::size_t qi = 0; qi < q.size(); ++qi) {
        const int cur = q[qi];
        const int steps = g_dist[cur];
        const int cx = cur % kMapSide, cy = cur / kMapSide;
        if (steps > 0 && cell_adjacent_ok(u, cx, cy) && ob.target_cell_ok(u.id, cx, cy, water) &&
            !cell_is_used(used, cx, cy)) {
            const long long gd2 = dist2(cx, cy, gx, gy);
            // Nearest reachable cell to goal (tie: fewer steps).
            if (gd2 < bestReachD || (gd2 == bestReachD && steps < bestReachSteps)) {
                bestReachD = gd2;
                bestReachSteps = steps;
                bestReach = cur;
            }
            if (is_frontier(cx, cy)) {
                const long long eu = static_cast<long long>(std::sqrt(static_cast<double>(gd2)) + 0.5);
                const long long score = steps + 2 * eu;
                if (score < bestFrontierScore || (score == bestFrontierScore && gd2 < bestFrontierGoalD)) {
                    bestFrontierScore = score;
                    bestFrontierGoalD = gd2;
                    bestFrontier = cur;
                }
            }
        }
        if (steps >= 140) continue;
        const int nb[4][2] = {{1, 0}, {-1, 0}, {0, 1}, {0, -1}};
        for (int k = 0; k < 4; ++k) {
            const int nx = cx + nb[k][0], ny = cy + nb[k][1];
            if (!m.in(nx, ny)) continue;
            const int nid = m.idx(nx, ny);
            if (g_seen[nid] == g_gen) continue;
            if (!traversable(nx, ny)) continue;
            g_seen[nid] = g_gen;
            g_dist[nid] = steps + 1;
            q.push_back(nid);
        }
    }
    if (bestReach >= 0 && bestReachD <= reachRad2) {  // goal area reachable
        ox = bestReach % kMapSide;
        oy = bestReach / kMapSide;
        return true;
    }
    if (bestFrontier >= 0) {
        ox = bestFrontier % kMapSide;
        oy = bestFrontier / kMapSide;
        return true;
    }
    return false;
}

// Pick a referee-provided short step candidate for the unit toward (gx,gy).
const Action* best_step_candidate(const World& w, const OrderBook& ob, const Obj& u, int gx, int gy, bool attack,
                                  bool allowLateral, const std::vector<int>& used) {
    const char* kinds[2];
    int nk = 0;
    if (attack) {
        if (u.cap("attack_move")) kinds[nk++] = "attack_move";
        if (u.cap("move")) kinds[nk++] = "move";
    } else {
        if (u.cap("move")) kinds[nk++] = "move";
        if (u.cap("attack_move")) kinds[nk++] = "attack_move";
    }
    if (nk == 0) return nullptr;
    const long long curD = dist2(u.x, u.y, gx, gy);
    const Action* best = nullptr;
    long long bestD = 0;
    int bestKindRank = 99;
    for (int ki = 0; ki < nk; ++ki) {
        const char* want = kinds[ki];
        for (const Action& a : w.actions) {
            if (a.kind != want || a.unit != u.id) continue;
            if (a.x < 0 || a.y < 0) continue;
            if (!ob.is_repeat(u.id, a.kind, a.x, a.y, "")) {
                // ok
            } else {
                continue;
            }
            if (std::max(std::abs(a.x - u.x), std::abs(a.y - u.y)) < 2) continue;
            if (cell_is_used(used, a.x, a.y)) continue;
            long long d = dist2(a.x, a.y, gx, gy);
            if (!allowLateral && d >= curD) continue;
            if (!best || d < bestD || (d == bestD && ki < bestKindRank)) {
                best = &a;
                bestD = d;
                bestKindRank = ki;
            }
        }
        if (best) break;  // prefer attack_move/move capability order
    }
    return best;
}

bool unit_can_move(const Obj& u) {
    return u.cap("move") || u.cap("march") || u.cap("attack_move") || u.cap("attack_march");
}

bool should_reissue(const UnitMem& m, int tick) {
    if (tick - m.last_order_tick < 2) return false;
    if (m.still_ticks >= 2) return true;
    return tick - m.last_order_tick >= 6;
}

// Long-range march/attack_march (via OrderBook guards) with short candidate-step fallback.
bool order_move_toward(World& w, State& s, OrderBook& ob, const Obj& u, int gx, int gy, bool attack, bool water,
                       bool allowLateral, std::vector<int>& used, int reachRad2 = 36) {
    if (!unit_can_move(u)) return false;
    int bx = -1, by = -1;
    if (explore_step_cell(s, ob, u, gx, gy, water, used, bx, by, reachRad2)) {
        if (ob.unit_move(u.id, bx, by, attack, water)) {
            used.push_back(by * kMapSide + bx);
            return true;
        }
    }
    const Action* a = best_step_candidate(w, ob, u, gx, gy, attack, false, used);
    // Lateral steps only when stalled, to move around crowding without wandering in circles.
    if (!a && allowLateral) {
        const UnitMem& um = s.umem[u.mem_id];
        if (um.still_ticks >= 4) a = best_step_candidate(w, ob, u, gx, gy, attack, true, used);
    }
    if (a && ob.push(*a)) {
        used.push_back(a->y * kMapSide + a->x);
        return true;
    }
    return false;
}

bool order_air_move(World& w, State& s, OrderBook& ob, const Obj& u, int gx, int gy, bool attack,
                    std::vector<int>& used) {
    if (!unit_can_move(u)) return false;
    const bool canAttackOrder = u.cap("attack_march") || u.cap("attack_move");
    const bool atk = attack && canAttackOrder;
    if (s.mode == "megawealth" && u.cap("march")) {
        // Fly directly to a free cell adjacent to the enemy building (perimeter of up to
        // a 4x4 footprint) instead of find_target's far-away land cell.
        int bx = -1, by = -1;
        long long bd = (1LL << 60);
        for (int y = gy - 2; y <= gy + 5; ++y) {
            for (int x = gx - 2; x <= gx + 5; ++x) {
                if (x < 0 || y < 0 || x > 511 || y > 511) continue;
                if (s.map.bld[s.map.idx(x, y)] == 1) continue;
                if (std::max(std::abs(x - gx), std::abs(y - gy)) > 4) continue;
                if (std::max(std::abs(u.x - x), std::abs(u.y - y)) <= 1) continue;
                bool occ = false;
                for (const Obj& e : w.enemies)
                    if (e.category != "building" && e.x == x && e.y == y) { occ = true; break; }
                if (occ) continue;
                long long d = dist2(x, y, u.x, u.y);
                if (d < bd) { bd = d; bx = x; by = y; }
            }
        }
        if (bx >= 0 && ob.unit_march_raw(u.id, bx, by)) {
            used.push_back(by * kMapSide + bx);
            return true;
        }
    }
    int tx = gx, ty = gy;
    if (ob.find_target(u.id, gx, gy, 10, false, tx, ty) && !cell_is_used(used, tx, ty)) {
        if (ob.unit_move(u.id, tx, ty, atk, false)) {
            used.push_back(ty * kMapSide + tx);
            return true;
        }
    }
    // Goal is shrouded (e.g. enemy island base): fly there with a raw march; aircraft
    // ignore water/terrain, and march is legal into unexplored cells.
    {
        int rx = std::clamp(gx, 0, kMapSide - 1), ry = std::clamp(gy, 0, kMapSide - 1);
        if (u.cap("march") && !cell_is_used(used, rx, ry) && ob.unit_march_raw(u.id, rx, ry)) {
            used.push_back(ry * kMapSide + rx);
            return true;
        }
    }
    const Action* a = best_step_candidate(w, ob, u, gx, gy, atk, true, used);
    if (a && ob.push(*a)) {
        used.push_back(a->y * kMapSide + a->x);
        return true;
    }
    return false;
}

// Flow-field-free water goal: nearest known water cell to (x,y).
void nearest_water_goal(const State& s, int x, int y, int& ox, int& oy) {
    ox = x; oy = y;
    if (!s.map.in(x, y)) return;
    for (int r = 0; r <= 40; ++r) {
        for (int dy = -r; dy <= r; ++dy) {
            for (int dx = -r; dx <= r; ++dx) {
                if (std::max(std::abs(dx), std::abs(dy)) != r) continue;
                const int cx = x + dx, cy = y + dy;
                if (s.map.in(cx, cy) && s.map.water(cx, cy)) { ox = cx; oy = cy; return; }
            }
        }
    }
}

// Global wave target selection with remembered buildings and waypoint sweep.
void choose_wave_target(World& w, State& s, CombatMem& cm, const std::vector<const Obj*>& army, int& tx, int& ty) {
    tx = -1; ty = -1;
    int cx = s.baseX, cy = s.baseY;
    if (!army.empty()) {
        long long sx = 0, sy = 0;
        for (const Obj* u : army) { sx += u->x; sy += u->y; }
        cx = static_cast<int>(sx / (long long)army.size());
        cy = static_cast<int>(sy / (long long)army.size());
    }

    // 1) Visible enemy buildings always take priority.
    const Obj* bestB = nullptr;
    long long bestScore = -(1LL << 60);
    for (const Obj& e : w.enemies) {
        if (!e.is_building()) continue;
        long long score = target_value(e) * 100 / (e.hp + 20) - dist(e.x, e.y, cx, cy) * 4;
        if (is_conyard(e.type)) score += 150;
        if (!bestB || score > bestScore) { bestB = &e; bestScore = score; }
    }
    if (bestB) {
        tx = bestB->x; ty = bestB->y;
        return;
    }

    // 2) Remembered enemy building areas (erase cleared ones when reached).
    for (int guard = 0; guard < 16 && !cm.bldPos.empty(); ++guard) {
        if (cm.bldIdx < 0 || cm.bldIdx >= (int)cm.bldPos.size()) cm.bldIdx = 0;
        const auto pos = cm.bldPos[cm.bldIdx];
        bool reached = false;
        {
            bool enemyNear = false;
            for (const Obj& e : w.enemies) {
                if (dist2(e.x, e.y, pos.first, pos.second) <= 15 * 15) { enemyNear = true; break; }
            }
            if (!enemyNear) reached = true;
        }
        if (!reached && !army.empty()) {
            int minD = 1 << 30;
            for (const Obj* u : army) minD = std::min(minD, dist2(u->x, u->y, pos.first, pos.second));
            if (minD <= 7 * 7) reached = true;
        }
        if (reached) {
            cm.bldPos.erase(cm.bldPos.begin() + cm.bldIdx);
            if (cm.bldIdx >= (int)cm.bldPos.size()) cm.bldIdx = 0;
            continue;
        }
        tx = pos.first; ty = pos.second;
        return;
    }

    // 3) No known buildings: sweep waypoints (enemy base first) to find leftovers.
    if (s.waypoints.empty()) {
        if (s.enemyBaseKnown) { tx = s.enemyBaseX; ty = s.enemyBaseY; return; }
        tx = s.baseX; ty = s.baseY;
        return;
    }
    auto pick_sweep = [&]() -> int {
        if (cm.sweepWp >= 0 && cm.sweepWp < (int)s.waypoints.size() && cm.sweepWp != s.myWaypoint) return cm.sweepWp;
        int want = (s.enemyWaypoint >= 0 && s.enemyWaypoint < (int)s.waypoints.size() && s.enemyWaypoint != s.myWaypoint)
                       ? s.enemyWaypoint
                       : -1;
        if (want >= 0 && std::find(cm.sweepVisited.begin(), cm.sweepVisited.end(), want) == cm.sweepVisited.end())
            return want;
        int best = -1, bd = 1 << 30;
        for (int i = 0; i < (int)s.waypoints.size(); ++i) {
            if (i == s.myWaypoint) continue;
            if (std::find(cm.sweepVisited.begin(), cm.sweepVisited.end(), i) != cm.sweepVisited.end()) continue;
            int d = dist2(s.waypoints[i].first, s.waypoints[i].second, cx, cy);
            if (d < bd) { bd = d; best = i; }
        }
        if (best < 0) {  // all visited: start a new cycle
            cm.sweepVisited.clear();
            for (int i = 0; i < (int)s.waypoints.size(); ++i) {
                if (i == s.myWaypoint) continue;
                int d = dist2(s.waypoints[i].first, s.waypoints[i].second, cx, cy);
                if (d < bd) { bd = d; best = i; }
            }
        }
        return best;
    };
    cm.sweepWp = pick_sweep();
    if (cm.sweepWp < 0) { tx = s.baseX; ty = s.baseY; return; }
    int wpx = s.waypoints[cm.sweepWp].first, wpy = s.waypoints[cm.sweepWp].second;
    if (!army.empty()) {
        int minD = 1 << 30;
        for (const Obj* u : army) minD = std::min(minD, dist2(u->x, u->y, wpx, wpy));
        if (minD <= 8 * 8) {
            bool enemyNear = false;
            for (const Obj& e : w.enemies) {
                if (dist2(e.x, e.y, wpx, wpy) <= 16 * 16) { enemyNear = true; break; }
            }
            if (!enemyNear) {
                if (std::find(cm.sweepVisited.begin(), cm.sweepVisited.end(), cm.sweepWp) == cm.sweepVisited.end())
                    cm.sweepVisited.push_back(cm.sweepWp);
                cm.sweepWp = pick_sweep();
                if (cm.sweepWp >= 0) { wpx = s.waypoints[cm.sweepWp].first; wpy = s.waypoints[cm.sweepWp].second; }
            }
        }
    }
    tx = wpx; ty = wpy;
}

int rally_x(const State& s, const UnitMem& m, int tx, int ty, int distOut) {
    double dx = tx - s.baseX, dy = ty - s.baseY;
    double len = std::sqrt(dx * dx + dy * dy);
    if (len < 1.0) { dx = 1.0; dy = 0.0; len = 1.0; }
    dx /= len; dy /= len;
    const int side = (m.id % 5) - 2;
    return s.baseX + static_cast<int>(std::lround(dx * distOut - dy * side * 1.5));
}
int rally_y(const State& s, const UnitMem& m, int tx, int ty, int distOut) {
    double dx = tx - s.baseX, dy = ty - s.baseY;
    double len = std::sqrt(dx * dx + dy * dy);
    if (len < 1.0) { dx = 1.0; dy = 0.0; len = 1.0; }
    dx /= len; dy /= len;
    const int side = (m.id % 5) - 2;
    return s.baseY + static_cast<int>(std::lround(dy * distOut + dx * side * 1.5));
}

void gather_step(World& w, State& s, OrderBook& ob, const Obj& u, UnitMem& m, int tick, int tx, int ty,
                 std::vector<int>& used) {
    if (!unit_can_move(u)) return;
    if (m.still_ticks < 2 || tick - m.last_order_tick < 4) return;
    const int rx = rally_x(s, m, tx, ty, 6);
    const int ry = rally_y(s, m, tx, ty, 6);
    if (dist2(u.x, u.y, rx, ry) <= 4) return;
    const Action* a = ob.candidate_step(u.id, rx, ry, false);
    if (a && cell_is_used(used, a->x, a->y)) a = nullptr;
    if (!a) {
        a = ob.candidate_step(u.id, rx, ry, true);
        if (a && cell_is_used(used, a->x, a->y)) a = nullptr;
    }
    if (a && ob.push(*a)) used.push_back(a->y * kMapSide + a->x);
}

void fire_superweapons(World& w, State& s, OrderBook& ob, int tick) {
    if (!w.view) return;
    const auto& sws = (*w.view)["superweapons"].array();
    for (const auto& sw : sws) {
        if (ob.superweaponUsed) break;
        const std::string_view type = sw["type"].string();
        const std::string_view target = sw["target"].string();
        if (type.empty()) continue;
        // Force Shield needs one of our own buildings as target; the cell form targeting an
        // enemy cell was rejected by the engine. Never fire it (a rejection forfeits the match).
        if (type.find("ForceShield") != std::string_view::npos) continue;
        // Only fire area weapons we own for sure (storm / nuke / dominator style).
        if (type.find("Lightning") == std::string_view::npos && type.find("Nuke") == std::string_view::npos &&
            type.find("Dominator") == std::string_view::npos && type.find("Psychic") == std::string_view::npos &&
            type.find("ParaDrop") == std::string_view::npos) continue;
        if (target == "cell") {
            int x = -1, y = -1;
            if (s.enemyBaseKnown) { x = s.enemyBaseX; y = s.enemyBaseY; }
            else if (!s.waypoints.empty() && s.enemyWaypoint >= 0 && s.enemyWaypoint < (int)s.waypoints.size()) {
                x = s.waypoints[s.enemyWaypoint].first;
                y = s.waypoints[s.enemyWaypoint].second;
            }
            if (x < 0 || y < 0) continue;
            std::string req = ra_arena::request::superweapon(tick, type, x, y);
            if (ob.push_req(std::move(req))) ob.superweaponUsed = true;
        } else if (target == "none") {
            std::string req = ra_arena::request::superweapon(tick, type);
            if (ob.push_req(std::move(req))) ob.superweaponUsed = true;
        }
    }
}

}  // namespace

void combat_update(World& w, State& s, OrderBook& ob) {
    const int tick = w.tick;
    static CombatMem cm;
    if (tick < cm.lastTick) cm = CombatMem();
    cm.lastTick = tick;

    // Remember every visible enemy building (persistent memory).
    for (const Obj& e : w.enemies)
        if (e.is_building()) remember_bld(cm, e.x, e.y);

    // Collect combat units.
    std::vector<const Obj*> army;
    for (const Obj& u : w.units)
        if (is_combat_unit(u) && u.mem_id >= 0 && u.mem_id < (int)s.umem.size()) army.push_back(&u);

    // Stats.
    int vehicles = 0, ships = 0, aircraft = 0;
    for (const Obj* u : army) {
        if (u->category == "aircraft") ++aircraft;
        else if (u->is_naval()) ++ships;
        else if (u->category == "vehicle") ++vehicles;
    }
    const int total = (int)army.size();

    int threatX = -1, threatY = -1, threatCount = 0;
    const bool threatened = base_threat(w, s, threatX, threatY, threatCount);

    int tx = s.baseX, ty = s.baseY;
    choose_wave_target(w, s, cm, army, tx, ty);
    if (s.mode == "navalwar") {
        bool visB = false;
        for (const Obj& e : w.enemies) if (e.is_building()) { visB = true; break; }
        if (visB) cm.everSawEnemyBuilding = true;
        if (!visB && cm.bldPos.empty() && cm.everSawEnemyBuilding) {
            int cx = s.baseX, cy = s.baseY, n = 0;
            for (const Obj* u : army) if (u->is_naval()) { cx += u->x - s.baseX; cy += u->y - s.baseY; ++n; }
            if (n > 0) { cx /= n; cy /= n; }
            int fx = -1, fy = -1;
            if (frontier_target(s, cx, cy, true, cm.badFront, fx, fy)) { tx = fx; ty = fy; }
        }
    }

    const bool meat = s.mode == "meatgrind";
    const bool naval = s.mode == "navalwar";
    const bool mega = s.mode == "megawealth";
    const bool ground = !naval && !mega;
    const bool hasDept = w.count_building("GADEPT") > 0;
    bool waveReady = false;
    if (naval) waveReady = ships >= 3;
    else if (mega) waveReady = total >= 5;
    else waveReady = false;
    const bool late = tick > 600;
    int visEnemyCombat = 0;
    for (const Obj& e : w.enemies)
        if (!e.is_building() && is_combat_unit(e)) ++visEnemyCombat;
    const bool ratio = s.enemyBaseKnown && visEnemyCombat > 0 && (long long)total * 10 >= (long long)visEnemyCombat * 6;

    // Ground modes (battle/meatgrind): rally 8 cells from base toward the enemy, launch one
    // group attack only with >= 8 vehicles and >= 8 units gathered. Defend at home with
    // everything when the base is threatened. Never feed units piecemeal.
    int rallyX = s.baseX, rallyY = s.baseY;
    {
        double dx = (double)tx - s.baseX, dy = (double)ty - s.baseY;
        double len = std::sqrt(dx * dx + dy * dy);
        if (len < 1.0) { dx = 1.0; dy = 0.0; len = 1.0; }
        int ix = s.baseX + (int)std::lround(dx / len * 8.0);
        int iy = s.baseY + (int)std::lround(dy / len * 8.0);
        if (s.map.find_land_near(ix, iy, 5, rallyX, rallyY)) {}
        else { rallyX = ix; rallyY = iy; }
    }
    int gathered = 0;
    for (const Obj* u : army)
        if (dist2(u->x, u->y, rallyX, rallyY) <= 8 * 8) ++gathered;
    if (ground) {
        if (threatened) cm.waveLaunched = false;
        else if (!cm.waveLaunched) {
            if (vehicles >= 8 && gathered >= 8) {
                cm.waveLaunched = true;
                cm.waveLaunchTick = tick;
            }
        } else if (vehicles < 5 || total < 5) {
            cm.waveLaunched = false;
        }
    }
    const bool attacking = !threatened && (ground ? cm.waveLaunched : (waveReady || late || ratio));

    // Scout: one cheap infantry while enemy base unknown.
    const Obj* scout = nullptr;
    if (!mega && !s.enemyBaseKnown) {
        for (const Obj* u : army)
            if (u->type == "E1") { scout = u; break; }
        if (!scout)
            for (const Obj* u : army)
                if (u->category == "infantry") { scout = u; break; }
    }

    // Naval: until a shipyard is placed, walk up to two infantry to the shore next to the
    // map-known shipyard anchor points so the engine reveals whole 4x4 water footprints and
    // offers GAYARD place candidates.
    struct WaterScout { const Obj* u; int gx; int gy; };
    std::vector<WaterScout> waterScouts;
    if (naval && w.count_building("GAYARD") == 0) {
        const MapInfo* mi = map_info(s.mapName);
        if (mi) {
            const int sp = (s.myWaypoint == 1) ? 1 : 0;
            std::vector<Point> anchors;
            for (int i = 0; i < mi->navalYardCount[sp]; ++i) anchors.push_back(mi->navalYard[sp][i]);
            std::sort(anchors.begin(), anchors.end(), [&](const Point& a, const Point& b) {
                return dist2(a.x, a.y, s.baseX, s.baseY) < dist2(b.x, b.y, s.baseX, s.baseY);
            });
            for (const Obj* u : army) {
                if ((int)waterScouts.size() >= 3) break;
                if (u->category != "infantry") continue;
                if (ob.unit_taken(u->id)) continue;
                bool used = false;
                for (const WaterScout& ws : waterScouts) if (ws.u == u) used = true;
                if (used) continue;
                Point a = anchors.empty() ? mi->nearestWater[sp]
                                          : anchors[waterScouts.size() % anchors.size()];
                waterScouts.push_back({u, a.x, a.y});
            }
        }
    }

    // Garrison: keep 2-3 infantry home while attacking.
    std::vector<std::string> garrisonIds;
    if (attacking && !threatened) {
        std::vector<const Obj*> infs;
        for (const Obj* u : army)
            if (u->category == "infantry" && u != scout) infs.push_back(u);
        std::sort(infs.begin(), infs.end(), [&](const Obj* a, const Obj* b) {
            return dist2(a->x, a->y, s.baseX, s.baseY) < dist2(b->x, b->y, s.baseX, s.baseY);
        });
        int keep = 0;
        if (total >= 4) keep = (meat && total >= 16) ? 3 : 2;
        else if (total >= 2) keep = 1;
        if (keep > (int)infs.size()) keep = (int)infs.size();
        for (int i = 0; i < keep; ++i) garrisonIds.push_back(infs[i]->id);
    }

    std::vector<int> usedCells;
    usedCells.reserve(64);
    for (const Obj* up : army) {
        const Obj& u = *up;
        if (ob.unit_taken(u.id)) continue;
        const bool isAir = u.category == "aircraft";
        if (!isAir && !ob.unit_position_ok(u.id)) continue;
        UnitMem& m = s.umem[u.mem_id];
        if (mega && (m.role == 99 || u.type == "LCRF")) continue;
        const bool isScout = (up == scout);
        const bool isShip = u.is_naval();
        const bool isGarrison = std::find(garrisonIds.begin(), garrisonIds.end(), u.id) != garrisonIds.end();

        // 1) Direct attack on a visible enemy (best value target).
        // Megawealth aircraft first fly to the target area (order_air_move below) instead of
        // spamming long-range attack orders from their home airfield.
        // Ground modes: only engage visible targets when defending home or after launch;
        // infantry stay home until we have >= 6 vehicles.
        bool allowDirect = true;
        if (ground) {
            if (!threatened && !(attacking && cm.waveLaunched)) allowDirect = false;
            if (!threatened && u.category == "infantry" && vehicles < 6) allowDirect = false;
        }
        if ((mega || naval) && isAir) {
            // Island-map aircraft are handled in the aircraft branch below (fly to the
            // target area first, then bomb; avoids landed/distant attack spam).
        } else if (!allowDirect) {
            // fall through to scouting / defense / group movement below
        } else if (isScout && !s.enemyBaseKnown) {
            if (const Action* a = best_attack_target(w, u, 10)) {
                if (ob.push(*a)) continue;
            }
        } else {
            // Aircraft only take a direct attack order when the target is already close;
            // otherwise they must fly out with a march (a distant attack candidate is
            // admitted but leaves a landed BEAG sitting on its airfield).
            if (const Action* a = best_attack_target(w, u, isAir ? 14 : 60, isAir, isShip)) {
                ob.push(*a);
                continue;
            }
        }

        // 1b) Naval water scouts (reveal shore for shipyard placement).
        bool isWaterScout = false;
        int wsx = -1, wsy = -1;
        for (const WaterScout& ws : waterScouts)
            if (ws.u == up) { isWaterScout = true; wsx = ws.gx; wsy = ws.gy; break; }
        if (isWaterScout && !threatened) {
            if (should_reissue(m, tick))
                order_move_toward(w, s, ob, u, wsx, wsy, false, false, true, usedCells, 4);
            continue;
        }

        // 2) Scouting.
        if (isScout) {
            if (!s.waypoints.empty()) {
                if (cm.scoutWp < 0 || cm.scoutWp >= (int)s.waypoints.size()) {
                    cm.scoutWp = (s.enemyWaypoint >= 0 && s.enemyWaypoint < (int)s.waypoints.size()) ? s.enemyWaypoint : 0;
                }
                int sx = s.waypoints[cm.scoutWp].first, sy = s.waypoints[cm.scoutWp].second;
                if (dist(u.x, u.y, sx, sy) <= 6) {
                    if (std::find(cm.scoutVisited.begin(), cm.scoutVisited.end(), cm.scoutWp) == cm.scoutVisited.end())
                        cm.scoutVisited.push_back(cm.scoutWp);
                    int best = -1, bd = 1 << 30;
                    for (int i = 0; i < (int)s.waypoints.size(); ++i) {
                        if (i == s.myWaypoint) continue;
                        if (std::find(cm.scoutVisited.begin(), cm.scoutVisited.end(), i) != cm.scoutVisited.end()) continue;
                        int d = dist2(u.x, u.y, s.waypoints[i].first, s.waypoints[i].second);
                        if (d < bd) { bd = d; best = i; }
                    }
                    if (best < 0) {
                        cm.scoutVisited.clear();
                        for (int i = 0; i < (int)s.waypoints.size(); ++i) {
                            if (i == s.myWaypoint) continue;
                            int d = dist2(u.x, u.y, s.waypoints[i].first, s.waypoints[i].second);
                            if (d < bd) { bd = d; best = i; }
                        }
                    }
                    if (best >= 0) {
                        cm.scoutWp = best;
                        sx = s.waypoints[cm.scoutWp].first;
                        sy = s.waypoints[cm.scoutWp].second;
                    }
                }
                if (should_reissue(m, tick)) order_move_toward(w, s, ob, u, sx, sy, false, false, true, usedCells);
            } else if (s.enemyWaypoint >= 0) {
                order_move_toward(w, s, ob, u, s.enemyBaseKnown ? s.enemyBaseX : tx,
                                  s.enemyBaseKnown ? s.enemyBaseY : ty, false, false, true, usedCells);
            }
            continue;
        }

        // 3) Defense.
        if (threatened) {
            if (isAir) {
                if (tick - m.last_order_tick >= 3) order_air_move(w, s, ob, u, threatX, threatY, true, usedCells);
            } else if (should_reissue(m, tick)) {
                order_move_toward(w, s, ob, u, threatX, threatY, true, isShip, true, usedCells);
            }
            continue;
        }

        // 4) Aircraft: in megawealth mass 4 eagles before sending them at the island base;
        // order only every 60 ticks so attack runs/rearm complete instead of hovering dry.
        if (isAir) {
            if (mega || naval) {
                int airAlive = 0;
                for (const Obj& o : w.units) if (o.type == "BEAG") ++airAlive;
                if (mega && airAlive < 4 && tick < 15000) continue;
                {
                    int atx = tx, aty = ty;
                    bool visB = false;
                    for (const Obj& e : w.enemies) if (e.is_building()) { visB = true; break; }
                    if (naval && !visB && cm.bldPos.empty() && cm.everSawEnemyBuilding) {
                        if (cm.airFrontTick != tick) {
                            cm.airFrontTick = tick;
                            cm.airFrontX = -1;
                            int ax = u.x, ay = u.y, an = 1;
                            for (const Obj& o : w.units)
                                if (o.type == "BEAG") { ax += o.x; ay += o.y; ++an; }
                            int fx = -1, fy = -1;
                            if (frontier_target(s, ax / an, ay / an, false, cm.badFront, fx, fy)) {
                                cm.airFrontX = fx; cm.airFrontY = fy;
                            }
                        }
                        if (cm.airFrontX >= 0) { atx = cm.airFrontX; aty = cm.airFrontY; }
                    }
                    if (visB || mega) {
                        // Bomb visible enemy buildings/units when close; let the attack
                        // run complete (don't re-order every few ticks).
                        if (const Action* a = best_attack_target(w, u, 30, true, false)) {
                            m.last_target = a->target;
                            if (m.last_kind != "attack" || tick - m.last_order_tick >= 45) {
                                m.last_kind = "march";  // force push record below
                                ob.push(*a);
                            }
                            continue;
                        }
                    }
                    if (atx >= 0 && aty >= 0 && s.map.in(atx, aty) && s.map.kind[s.map.idx(atx, aty)] == 255 &&
                        dist2(u.x, u.y, atx, aty) <= 9)
                        cm.badFront.insert(s.map.idx(atx, aty));
                    if (tick - m.last_order_tick >= 20 && atx >= 0 && aty >= 0 &&
                        dist2(u.x, u.y, atx, aty) > 4 * 4) {
                        order_air_move(w, s, ob, u, atx, aty, true, usedCells);
                    }
                }
                continue;
            }
            if (ground && !attacking) continue;
            if (tick - m.last_order_tick >= 5) order_air_move(w, s, ob, u, tx, ty, true, usedCells);
            continue;
        }

        // 5) Ships.
        if (isShip) {
            if (attacking) {
                int gx = tx, gy = ty;
                // Engage visible enemy ships first.
                int bd = 1 << 30;
                for (const Obj& e : w.enemies) {
                    if (!e.is_naval() && e.category != "ship") continue;
                    int d = dist2(e.x, e.y, u.x, u.y);
                    if (d < bd) { bd = d; gx = e.x; gy = e.y; }
                }
                // Explore known water frontier progressively toward the goal (enemy island):
                // do not snap to the nearest known water cell, or ships park far from the
                // enemy base before the intervening water is revealed.
                if (should_reissue(m, tick)) order_move_toward(w, s, ob, u, gx, gy, true, true, true, usedCells);
                if (s.map.in(gx, gy) && s.map.kind[s.map.idx(gx, gy)] == 255 &&
                    dist2(u.x, u.y, gx, gy) <= 9)
                    cm.badFront.insert(s.map.idx(gx, gy));
            } else {
                gather_step(w, s, ob, u, m, tick, tx, ty, usedCells);
            }
            continue;
        }

        // 6) Ground units.
        if (ground) {
            // Retreat badly damaged tanks to base for GADEPT repair.
            if (hasDept && u.category == "vehicle" && u.hp < 30 &&
                dist2(u.x, u.y, s.baseX, s.baseY) > 36) {
                if (should_reissue(m, tick))
                    order_move_toward(w, s, ob, u, s.baseX, s.baseY, false, false, true, usedCells);
                continue;
            }
            if (attacking && !isGarrison) {
                if (should_reissue(m, tick))
                    order_move_toward(w, s, ob, u, tx, ty, true, false, true, usedCells);
                continue;
            }
            // Infantry held at home until the armoured force reaches 6 vehicles.
            if (u.category == "infantry" && vehicles < 6) {
                if (should_reissue(m, tick))
                    order_move_toward(w, s, ob, u, s.baseX, s.baseY, false, false, true, usedCells);
                continue;
            }
            // Gather first at the rally point 8 cells from base toward the enemy.
            const int ox = ((m.id % 3) - 1) * 2;
            const int oy = ((m.id / 3 % 3) - 1) * 2;
            const int gx = rallyX + ox, gy = rallyY + oy;
            bool atRally = dist2(u.x, u.y, gx, gy) <= 16;
            if (!atRally && should_reissue(m, tick))
                order_move_toward(w, s, ob, u, gx, gy, false, false, true, usedCells);
            continue;
        }
        // Megawealth: landed tanks (far from home) attack-march enemy buildings; home
        // vehicles walk to the LCRF staging shore; infantry stays home.
        if (attacking && !isGarrison && !naval) {
            const bool expeditionary = !mega || dist2(u.x, u.y, s.baseX, s.baseY) > 34 * 34;
            if (expeditionary) {
                if (should_reissue(m, tick)) order_move_toward(w, s, ob, u, tx, ty, true, false, true, usedCells);
                continue;
            }
        }
        if (mega && !isGarrison && u.category == "vehicle") {
            continue;  // economy stages home vehicles at the LCRF beach
        }
        // Gather near base (garrison, pre-wave buildup, naval ground).
        gather_step(w, s, ob, u, m, tick, tx, ty, usedCells);
    }

    // Navy mode: build 1-2 GAPILL at home and an air HQ (so the existing economy aircraft
    // queue produces BEAG, which can reach enemy buildings inland on the enemy island).
    if (naval) {
        if (!ob.cat_taken("defense") && !w.prod("defense") && w.count_building("GAPILE") > 0) {
            const int pills = w.count_building("GAPILL") + w.queued_count("GAPILL");
            if (pills < 2 && w.credits >= 1100) {
                if (const Action* a = w.produce_for("GAPILL")) ob.produce(*a);
            }
        }
        if (!ob.cat_taken("building") && w.count_building("GAYARD") > 0) {
            const Prod* bp = w.prod("building");
            const bool bEmpty = !bp || (bp->state != "building" && bp->state != "paused" && bp->state != "ready");
            if (bEmpty && w.count_building("GAAIRC") == 0 && w.credits >= 1200) {
                if (const Action* a = w.produce_for("GAAIRC")) ob.produce(*a);
            }
        }
    }

    // Megawealth / navalwar: make sure the air force exists (BEAG reaches inland targets
    // on islands). Safe if economy already took the aircraft category.
    if ((mega || naval) && !ob.cat_taken("aircraft") && w.count_building("GAAIRC") > 0) {
        const int airCount = w.count_type(w.units, "BEAG") + w.queued_count("BEAG");
        const bool megaOk = !mega || w.count_building("CAOILD") >= 1;
        if (airCount < 4 && megaOk && w.credits >= 1100) {
            if (const Action* a = w.produce_for("BEAG")) ob.produce(*a);
        }
    }

    fire_superweapons(w, s, ob, tick);
}

}  // namespace kst
