// kstorm economy: build order, placement, production queues, harvesters, engineers, repair.
#include "bot.hpp"

namespace kst {
namespace {

// Count buildings of a type (own).
int cnt(const World& w, const char* t) { return w.count_building(t); }

// Positive drain of a building type (rulesmd.ini Power= values).
int power_use(const std::string& t) {
    if (t == "GAPOWR") return -200;
    if (t == "GAPILE") return 10;
    if (t == "GAREFN") return 50;
    if (t == "GAWEAP") return 25;
    if (t == "GAAIRC") return 50;
    if (t == "GADEPT") return 25;
    if (t == "GATECH") return 100;
    if (t == "GAYARD") return 25;
    if (t == "NASAM") return 50;
    if (t == "GACSPH" || t == "GAOREP") return 200;
    return 0;
}

// Per-mode build order (cumulative counts).
std::vector<std::pair<std::string, int>> build_plan(const std::string& mode) {
    std::vector<const char*> seq;
    if (mode == "meatgrind") {
        seq = {"GAPOWR", "GAPILE", "GAREFN", "GAWEAP", "GAREFN", "GAPOWR", "GAAIRC", "GADEPT"};
    } else if (mode == "navalwar") {
        seq = {"GAPOWR", "GAREFN", "GAPILE", "GAYARD", "GAPOWR", "GAREFN", "GAYARD"};
    } else if (mode == "megawealth") {
        seq = {"GAPOWR", "GAPILE", "GAWEAP", "GAPOWR", "GAAIRC", "GATECH", "GADEPT"};
    } else {
        seq = {"GAPOWR", "GAREFN", "GAPILE", "GAREFN", "GAWEAP", "GAPOWR",
               "GAAIRC", "GADEPT", "GATECH", "GAPOWR", "GAREFN", "GAWEAP"};
    }
    std::unordered_map<std::string, int> seen;
    std::vector<std::pair<std::string, int>> plan;
    plan.reserve(seq.size());
    for (const char* t : seq) plan.emplace_back(t, ++seen[t]);
    return plan;
}

bool building_wanted(const World& w, const State& s) {
    if (w.prod("building")) return true;
    if (w.powerOut - w.powerDrain < 20) return true;
    for (const auto& p : build_plan(s.mode))
        if (cnt(w, p.first.c_str()) < p.second) return true;
    return false;
}

// Completed combat vehicles (excludes harvesters / MCVs).
int combat_vehicles(const World& w) {
    int n = 0;
    for (const Obj& u : w.units) {
        if (u.category != "vehicle") continue;
        if (is_harvester(u.type) || is_mcv(u.type)) continue;
        ++n;
    }
    return n;
}

bool building_in_progress(const World& w) {
    for (const Prod& p : w.production)
        if (p.category == "building" && (p.state == "building" || p.state == "paused")) return true;
    return false;
}

struct QueueState {
    bool active = false;
    int queued = 0;
    bool any = false;
};
QueueState queue_state(const World& w, const std::string& cat) {
    QueueState q;
    for (const Prod& p : w.production) {
        if (p.category != cat) continue;
        if (p.state == "building" || p.state == "paused") q.active = true;
        if (p.state == "queued" || p.queued > 0) q.queued += std::max(1, p.queued);
        if (p.state == "building" || p.state == "paused" || p.state == "queued" || p.state == "ready") q.any = true;
    }
    return q;
}

// Next building for the army-first battle / meatgrind plans (empty = wait).
std::string next_building(const World& w, const State& s) {
    const int credits = w.credits;
    if (s.mode == "meatgrind") {
        if (cnt(w, "GAPOWR") == 0) return "GAPOWR";
        if (cnt(w, "GAPILE") == 0) return "GAPILE";
        if (cnt(w, "GAREFN") == 0) return "GAREFN";
        if (cnt(w, "GAWEAP") == 0) return "GAWEAP";
        if (cnt(w, "GAREFN") < 2) return "GAREFN";
        if (cnt(w, "GAPILL") < 2) return "";  // defenses first (defense queue builds them)
        if (cnt(w, "GAREFN") < 3) return "GAREFN";  // power guard inserts GAPOWR if needed
        if (combat_vehicles(w) < 8) return "";
        if (cnt(w, "GAAIRC") == 0) return credits >= 3000 ? "GAAIRC" : "";
        if (cnt(w, "GADEPT") == 0) return credits >= 4000 ? "GADEPT" : "";
        return "";
    }
    // battle (and default)
    if (cnt(w, "GAPOWR") == 0) return "GAPOWR";
    if (cnt(w, "GAREFN") == 0) return "GAREFN";
    if (cnt(w, "GAPILE") == 0) return "GAPILE";
    if (cnt(w, "GAWEAP") == 0) return "GAWEAP";
    if (cnt(w, "GAREFN") < 2) return "GAREFN";
    if (cnt(w, "GAREFN") < 3) return credits >= 1500 ? "GAREFN" : "";
    if (combat_vehicles(w) < 8) return "";
    if (cnt(w, "GAAIRC") == 0) return credits >= 3000 ? "GAAIRC" : "";
    if (cnt(w, "GADEPT") == 0) return credits >= 4000 ? "GADEPT" : "";
    if (cnt(w, "GATECH") == 0) return credits >= 4000 ? "GATECH" : "";
    return "";
}

// Candidate footprints on ore/gems are avoided (keep ore minable).
bool footprint_on_ore(const State& s, const Action& a, const std::string& type) {
    int fw = 2, fh = 2;
    if (!foundation(type, fw, fh)) { fw = 2; fh = 2; }
    const MapMem& m = s.map;
    for (int yy = a.y; yy < a.y + fh; ++yy)
        for (int xx = a.x; xx < a.x + fw; ++xx) {
            if (m.ore(xx, yy)) return true;
            if (m.in(xx, yy) && (m.flags[m.idx(xx, yy)] & 16)) return true;
        }
    return false;
}

void enemy_dir_point(const World& w, const State& s, int& ex, int& ey) {
    if (s.enemyBaseKnown) { ex = s.enemyBaseX; ey = s.enemyBaseY; return; }
    if (!s.waypoints.empty() && s.enemyWaypoint >= 0 && s.enemyWaypoint < (int)s.waypoints.size()) {
        ex = s.waypoints[s.enemyWaypoint].first;
        ey = s.waypoints[s.enemyWaypoint].second;
        return;
    }
    int mw = s.mapW > 0 ? s.mapW : 128, mh = s.mapH > 0 ? s.mapH : 128;
    ex = s.baseX > mw / 2 ? 0 : mw - 1;
    ey = s.baseY > mh / 2 ? 0 : mh - 1;
}

// Choose the best place candidate for a ready building.
const Action* choose_place(World& w, State& s, const std::string& type, const std::vector<const Action*>& cands) {
    if (cands.empty()) return nullptr;
    const bool refinery = is_refinery(type);
    const bool yard = type == "GAYARD" || type == "NAYARD" || type == "YAYARD";
    const bool defense = (type == "GAPILL" || type == "NASAM" || type == "GASPYSAT" || type == "GTGCAN" ||
                          type == "NAFLAK" || type == "TESLA" || type == "PBOX" || type == "GAWALL");
    int baseCX = s.baseX + 2, baseCY = s.baseY + 2;
    // Nearest known ore cell to the conyard (for refinery placement).
    int oreX = -1, oreY = -1;
    if (refinery) {
        int bd = 1 << 30;
        const MapMem& m = s.map;
        int x0 = std::max(0, s.baseX - 70), x1 = std::min(kMapSide, s.baseX + 70);
        int y0 = std::max(0, s.baseY - 70), y1 = std::min(kMapSide, s.baseY + 70);
        for (int y = y0; y < y1; ++y)
            for (int x = x0; x < x1; ++x)
                if (m.ore(x, y)) {
                    int d = dist2(x, y, s.baseX, s.baseY);
                    if (d < bd) { bd = d; oreX = x; oreY = y; }
                }
    }
    // Defense reference: refinery if any, else conyard; ideal 5 cells toward enemy.
    int refCX = baseCX, refCY = baseCY;
    if (defense) {
        for (const Obj& b : w.buildings)
            if (is_refinery(b.type)) {
                int bw = 4, bh = 3; foundation(b.type, bw, bh);
                refCX = b.x + bw / 2; refCY = b.y + bh / 2; break;
            }
    }
    int ex = 0, ey = 0, ix = 0, iy = 0;
    if (defense) {
        enemy_dir_point(w, s, ex, ey);
        int d = std::max(1, dist(refCX, refCY, ex, ey));
        ix = refCX + 5 * (ex - refCX) / d;
        iy = refCY + 5 * (ey - refCY) / d;
    }

    int best = 0;
    long long bestScore = -(1LL << 60);
    for (std::size_t i = 0; i < cands.size(); ++i) {
        const Action& a = *cands[i];
        int bw = 2, bh = 2;
        foundation(type, bw, bh);
        if (bw <= 0) { bw = 2; bh = 2; }
        int cx = a.x + bw / 2, cy = a.y + bh / 2;
        long long score = 0;
        if (refinery) {
            if (oreX >= 0) {
                score = -8LL * dist(cx, cy, oreX, oreY) * 3 - 2LL * dist(cx, cy, baseCX, baseCY);
            } else {
                // Ore not scouted yet: pick an open spot ~6 cells from the conyard toward
                // the enemy (usually toward the ore field), not hugging the conyard.
                int ex2 = 0, ey2 = 0;
                enemy_dir_point(w, s, ex2, ey2);
                int dd = std::max(1, dist(baseCX, baseCY, ex2, ey2));
                int px = baseCX + 6 * (ex2 - baseCX) / dd;
                int py = baseCY + 6 * (ey2 - baseCY) / dd;
                score = -10LL * dist(cx, cy, px, py) - 2LL * std::abs(dist(cx, cy, baseCX, baseCY) - 6);
            }
        } else if (yard) {
            score = -10LL * dist(cx, cy, baseCX, baseCY);
        } else if (defense) {
            score = -10LL * std::abs(dist(cx, cy, refCX, refCY) - 5) - 3LL * dist(cx, cy, ix, iy);
        } else {
            int d = dist(cx, cy, baseCX, baseCY);
            score = -10LL * std::abs(d - 3) - 20LL * std::max(0, d - 5) - 50LL * std::max(0, 2 - d);
        }
        if (footprint_on_ore(s, a, type)) score -= 5000;
        if (score > bestScore) { bestScore = score; best = static_cast<int>(i); }
    }
    return cands[best];
}

void place_ready(World& w, State& s, OrderBook& ob) {
    // At most ONE place order per tick (two placements in one tick -> second rejected).
    for (const Prod& p : w.production) {
        if (p.state != "ready") continue;
        if (ob.cat_taken(p.category)) continue;
        std::vector<const Action*> cands;
        for (const Action& a : w.actions)
            if (a.kind == "place" && a.category == p.category) cands.push_back(&a);
        const Action* best = choose_place(w, s, p.type, cands);
        if (best) {
            if (ob.push(*best)) return;
        }
    }
}

int building_price(const std::string& t) {
    if (t == "GAREFN" || t == "GAWEAP" || t == "GATECH") return 2000;
    if (t == "GAPOWR") return 800;
    if (t == "GAPILE" || t == "GADEPT") return 500;
    if (t == "GAAIRC" || t == "GAYARD") return 1000;
    return 1000;
}

void produce_buildings(World& w, State& s, OrderBook& ob) {
    const std::string mode = s.mode;
    // Building queue: produce candidates only exist when the building queue is empty.
    bool bQueueEmpty = true;
    for (const Prod& p : w.production)
        if (p.category == "building" &&
            (p.state == "building" || p.state == "paused" || p.state == "ready" || p.state == "queued")) {
            bQueueEmpty = false;
            break;
        }
    if (bQueueEmpty && !ob.cat_taken("building")) {
        const int net = w.powerOut - w.powerDrain;
        if (mode == "navalwar" || mode == "megawealth") {
            // Legacy plan for the other modes.
            std::vector<std::string> wish;
            auto plan = build_plan(mode);
            bool first = true;
            for (const auto& pr : plan) {
                if (cnt(w, pr.first.c_str()) >= pr.second) continue;
                if (first) {
                    if (pr.first != "GAPOWR" && net - power_use(pr.first) < 20) wish.push_back("GAPOWR");
                    wish.push_back(pr.first);
                    first = false;
                } else {
                    wish.push_back(pr.first);
                }
            }
            if (first) {
                if (net < 20) wish.push_back("GAPOWR");
            }
            for (const std::string& t : wish) {
                if (const Action* a = w.produce_for(t)) { ob.produce(*a); break; }
            }
        } else {
            // Army-first plan (battle / meatgrind).
            std::string want = next_building(w, s);
            if (!want.empty() && want != "GAPOWR" && net - power_use(want) < 20) want = "GAPOWR";
            if (want.empty() && net < 20) want = "GAPOWR";
            // Affordability gate: a building started without money starves the unit queues for
            // minutes (money is shared per frame). Start only when mostly payable, except early.
            if (!want.empty() && want != "GAPOWR" && w.tick > 120 && w.credits < building_price(want) * 6 / 10 + 200) want.clear();
            if (!want.empty()) {
                if (const Action* a = w.produce_for(want)) ob.produce(*a);
            }
        }
    }
    // Defenses (separate "defense" category).
    if (mode == "megawealth") return;
    const Prod* dp = w.prod("defense");
    if (dp) return;  // one defense at a time (wait until placed)
    if (ob.cat_taken("defense")) return;
    const int credits = w.credits;
    const int pills = cnt(w, "GAPILL") + w.queued_count("GAPILL");
    const int sams = cnt(w, "NASAM") + w.queued_count("NASAM");
    const bool hasWeap = cnt(w, "GAWEAP") > 0;
    if (mode == "navalwar") {
        const bool hasPile = cnt(w, "GAPILE") > 0;
        const bool emergency = s.firstEnemySeenTick >= 0 && w.tick - s.firstEnemySeenTick < 400;
        int wantPills = 2 + (emergency ? 2 : 0);
        const bool ready = hasPile && (hasWeap || emergency);
        if (!ready) return;
        if (pills < wantPills && credits > 1100) {
            if (const Action* a = w.produce_for("GAPILL")) { ob.produce(*a); return; }
        }
        if (sams < 1 && credits > 1800) {
            if (const Action* a = w.produce_for("NASAM")) { ob.produce(*a); return; }
        }
        return;
    }
    // battle / meatgrind: defenses after the war factory exists; allow early emergency
    // pillboxes before it if enemies show up at the base.
    const bool emergency = s.firstEnemySeenTick >= 0 && w.tick - s.firstEnemySeenTick < 400;
    const bool hasPile = cnt(w, "GAPILE") > 0;
    if (!hasWeap && !(emergency && hasPile)) return;
    int wantPills = mode == "meatgrind" ? 3 : 2;
    if (emergency && !hasWeap) wantPills += 2;
    if (pills < wantPills && credits >= 800) {
        if (const Action* a = w.produce_for("GAPILL")) { ob.produce(*a); return; }
    }
    bool enemyAir = false;
    for (const EnemyMem& e : s.enemiesSeen)
        if (e.category == "aircraft") enemyAir = true;
    const int builtPills = cnt(w, "GAPILL");
    const bool samOk = (enemyAir && credits >= 800) || (w.tick > 600 && credits >= 2500);
    if (sams < 1 && builtPills >= wantPills && samOk) {
        if (const Action* a = w.produce_for("NASAM")) { ob.produce(*a); return; }
    }
}

int harvester_capacity(const std::string& t) {
    if (t == "HARV") return 40;
    if (t == "SMIN") return 20;
    return 20;  // CMIN
}

bool is_move_order(const std::string& k) {
    return k == "move" || k == "march" || k == "attack_move" || k == "attack_march";
}

// Choose a legal destination cell near (gx,gy) that is not adjacent to the unit
// (unit_req refuses adjacent targets) and then issue a move.
bool smart_move(OrderBook& ob, const Obj& u, int gx, int gy, bool water = false) {
    int bestx = -1, besty = -1, bd = 1 << 30;
    for (int r = 0; r <= 12 && bestx < 0; ++r) {
        for (int dy = -r; dy <= r; ++dy)
            for (int dx = -r; dx <= r; ++dx) {
                if (std::max(std::abs(dx), std::abs(dy)) != r) continue;
                int cx = gx + dx, cy = gy + dy;
                if (!ob.target_cell_ok(u.id, cx, cy, water)) continue;
                int own = dist2(u.x, u.y, cx, cy);
                if (own <= 1) continue;
                int gd = dist2(cx, cy, gx, gy);
                if (gd < bd) { bd = gd; bestx = cx; besty = cy; }
            }
    }
    if (bestx < 0) return false;
    return ob.unit_move(u.id, bestx, besty, false, water);
}

void manage_harvesters(World& w, State& s, OrderBook& ob) {
    for (const Obj& u : w.units) {
        if (!is_harvester(u.type)) continue;
        if (ob.unit_taken(u.id)) continue;
        if (!u.cap("move") && !u.cap("harvest")) continue;
        UnitMem& m = s.umem[u.mem_id];
        // Harvester-owned memory: role = last observed cargo, data = tick of last cargo change.
        if (m.role != u.cargo || m.data == 0) {
            if (m.role != u.cargo) m.role = u.cargo;
            m.data = w.tick;
        }
        const int still = m.still_ticks;
        const int cap = harvester_capacity(u.type);
        const int sinceCargo = w.tick - m.data;

        const Obj* ref = nullptr;
        int rd = 1 << 30;
        for (const Obj& b : w.buildings)
            if (is_refinery(b.type)) {
                int d = dist2(b.x + 2, b.y + 1, u.x, u.y);
                if (d < rd) { rd = d; ref = &b; }
            }

        // Full: let the engine auto-return to the refinery (it unloads and resumes).
        if (u.cargo >= cap) continue;
        // Idle but cargo was just increasing: it is actively harvesting, do not disturb.
        if (still < 3 || sinceCargo < 3) continue;

        const Action* best = nullptr;
        int bestScore = 1 << 30;
        for (const Action& a : w.actions) {
            if (a.kind != "harvest" || a.unit != u.id) continue;
            int dU = dist(a.x, a.y, u.x, u.y);
            int dR = ref ? dist(a.x, a.y, ref->x + 2, ref->y + 1) : 0;
            int score = dU * 4 + dR;
            if (score < bestScore) { bestScore = score; best = &a; }
        }
        if (best) {
            // If a harvest order was already given and cargo has not moved since, wait
            // longer before retrying; if cargo did move, the cell is just depleted.
            const bool productive = m.data >= m.last_order_tick;
            if (m.last_kind == "harvest" && !productive && w.tick - m.last_order_tick < 12) continue;
            if (ob.push(*best)) continue;
        }
        // No harvest candidate (or blocked): move to nearest remembered ore cell, or home
        // if the cargo is nearly full.
        if (u.cargo >= 15 && ref) {
            if (!is_move_order(m.last_kind) || w.tick - m.last_order_tick >= 6)
                smart_move(ob, u, ref->x + 2, ref->y + 1, false);
            continue;
        }
        int bx = -1, by = -1, bd = 1 << 30;
        const MapMem& map = s.map;
        for (int y = 0; y < kMapSide; ++y)
            for (int x = 0; x < kMapSide; ++x)
                if (map.ore(x, y)) {
                    int d = dist2(x, y, u.x, u.y);
                    if (d < bd) { bd = d; bx = x; by = y; }
                }
        if (bx >= 0 && dist2(bx, by, u.x, u.y) > 4) {
            if (!is_move_order(m.last_kind) || w.tick - m.last_order_tick >= 4)
                smart_move(ob, u, bx, by, false);
        } else if (ref && (!is_move_order(m.last_kind) || w.tick - m.last_order_tick >= 6)) {
            smart_move(ob, u, ref->x + 2, ref->y + 1, false);
        }
    }
}

// Move own combat units off refinery docking cells so harvesters can unload, and
// clear clumps in the war factory exit margin so production never stalls.
void clear_docks(World& w, State& s, OrderBook& ob) {
    for (const Obj& b : w.buildings) {
        if (!is_refinery(b.type)) continue;
        int qx = b.x + 4, qy = b.y + 1;  // artmd QueueingCell=4,1
        for (const Obj& u : w.units) {
            if (u.x != qx || u.y != qy) continue;
            if (is_harvester(u.type) || is_mcv(u.type)) continue;
            if (ob.unit_taken(u.id)) continue;
            // Use unit_move via smart_move away from the dock toward the conyard.
            smart_move(ob, u, s.baseX, s.baseY, false);
        }
    }
    int rx = s.baseX, ry = s.baseY;
    if (w.rally.size() >= 2) { rx = w.rally[0]; ry = w.rally[1]; }
    for (const Obj& b : w.buildings) {
        if (b.type != "GAWEAP") continue;
        int fw = 3, fh = 5;
        foundation(b.type, fw, fh);
        const int bcx = b.x + fw / 2, bcy = b.y + fh / 2;
        const int dd = std::max(1, dist(bcx, bcy, rx, ry));
        const int gx = bcx + 6 * (rx - bcx) / dd;
        const int gy = bcy + 6 * (ry - bcy) / dd;
        for (const Obj& u : w.units) {
            if (is_harvester(u.type) || is_mcv(u.type)) continue;
            if (ob.unit_taken(u.id)) continue;
            if (u.x < b.x - 1 || u.x > b.x + fw || u.y < b.y - 1 || u.y > b.y + fh) continue;
            if (!s.map.in(u.x, u.y)) continue;
            if (s.map.bld[s.map.idx(u.x, u.y)] != 2) continue;  // margin cell, not a footprint
            if (u.mem_id < 0 || u.mem_id >= (int)s.umem.size()) continue;
            const UnitMem& m = s.umem[u.mem_id];
            if (m.still_ticks < 1) continue;  // let freshly spawned units walk out on their own
            if (w.tick - m.last_order_tick < 4) continue;
            smart_move(ob, u, gx, gy, false);
        }
    }
}

void manage_engineers(World& w, State& s, OrderBook& ob) {
    // Fresh neutral derricks (visible now / last 3 ticks).
    std::vector<std::pair<int, int>> derricks;
    for (const EnemyMem& n : s.neutralMem)
        if (is_oilderrick(n.type) && w.tick - n.tick <= 3) derricks.emplace_back(n.x, n.y);
    std::vector<bool> assigned(derricks.size(), false);
    for (const Obj& u : w.units) {
        if (!is_engineer(u.type)) continue;
        if (ob.unit_taken(u.id)) continue;
        const UnitMem& m = mem_of(s, u);
        // Capture candidate?
        const Action* cap = nullptr;
        for (const Action& a : w.actions)
            if (a.kind == "capture" && a.unit == u.id) { cap = &a; break; }
        if (cap) {
            ob.push(*cap);
            for (std::size_t i = 0; i < derricks.size(); ++i) {
                int dx = cap->x >= 0 ? cap->x : u.x, dy = cap->y >= 0 ? cap->y : u.y;
                if (dist2(derricks[i].first, derricks[i].second, dx, dy) <= 16) assigned[i] = true;
            }
            continue;
        }
        // Move toward nearest unassigned neutral oil derrick.
        int bi = -1;
        int bd = 1 << 30;
        for (std::size_t i = 0; i < derricks.size(); ++i) {
            if (assigned[i]) continue;
            int d = dist2(derricks[i].first, derricks[i].second, u.x, u.y);
            if (d < bd) { bd = d; bi = static_cast<int>(i); }
        }
        if (bi < 0) continue;
        assigned[bi] = true;
        int bx = derricks[bi].first, by = derricks[bi].second;
        int tx = bx, ty = by;
        if (!s.map.passable_land(tx, ty)) s.map.find_land_near(bx, by, 3, tx, ty);
        // Issue while idle (or retry if stalled); do not spam while walking.
        if (m.still_ticks >= 1 || m.last_order_tick < 0) {
            if (!is_move_order(m.last_kind) || w.tick - m.last_order_tick >= 3)
                ob.unit_move(u.id, tx, ty, false);
        }
    }
}

void manage_repair(World& w, State& s, OrderBook& ob) {
    (void)s;
    if (w.credits < 800) return;
    for (const Obj& b : w.buildings) {
        if (b.hp >= 60) continue;
        if (!(is_conyard(b.type) || is_refinery(b.type) || b.type == "GAWEAP" || b.type == "GAYARD")) continue;
        for (const Action& a : w.actions)
            if (a.kind == "repair" && (a.unit == b.id || a.target == b.id)) {
                ob.push(a);
                break;
            }
    }
}

void produce_units(World& w, State& s, OrderBook& ob) {
    const std::string mode = s.mode;
    const bool mega = mode == "megawealth";
    const bool meat = mode == "meatgrind";
    const bool naval = mode == "navalwar";
    const bool legacy = mega || naval;
    const bool wantedBuilding = legacy ? building_wanted(w, s) : false;
    const bool canStartLegacy = !wantedBuilding || w.credits >= 500;
    const int feedLegacy = wantedBuilding ? 900 : 500;
    const bool buildingInProgress = building_in_progress(w);

    const int refineries = cnt(w, "GAREFN");
    const int harvesters = w.count_type(w.units, "CMIN") + w.queued_count("CMIN");
    int freshDerricks = 0;
    for (const EnemyMem& n : s.neutralMem)
        if (is_oilderrick(n.type) && w.tick - n.tick <= 3) ++freshDerricks;

    // ---------------- Infantry queue ----------------
    if (!ob.cat_taken("infantry")) {
        const QueueState q = queue_state(w, "infantry");
        const bool queueEmpty = !q.active && q.queued == 0;
        const int e1n = w.count_type(w.units, "E1") + w.queued_count("E1");
        const int ggin = w.count_type(w.units, "GGI") + w.queued_count("GGI");
        const int engineerCount = w.count_type(w.units, "ENGINEER") + w.queued_count("ENGINEER");
        const bool wantEngineer = mega && freshDerricks > 0 && engineerCount < freshDerricks;
        auto pick_next = [&]() -> const Action* {
            if (wantEngineer) return w.produce_for("ENGINEER");
            if (mega && wantedBuilding) {
                // Megawealth has no mining income: keep capital for the build order + engineers.
                if (e1n == 0) return w.produce_for("E1");
                return nullptr;
            }
            if (e1n == 0) return w.produce_for("E1");
            if (meat) {
                if (ggin < e1n * 2) return w.produce_for("GGI");
                return w.produce_for("E1");
            }
            if (ggin <= e1n) return w.produce_for("GGI");
            return w.produce_for("E1");
        };
        bool ok = false;
        if (legacy) {
            if (canStartLegacy) {
                if (queueEmpty) ok = true;
                else if (q.active && q.queued == 0 && w.credits >= feedLegacy) ok = true;
            }
        } else {
            const int thresh = buildingInProgress ? 1800 : 1500;
            if (w.credits >= thresh && (queueEmpty || (q.active && q.queued == 0))) ok = true;
        }
        if (ok) {
            if (const Action* pick = pick_next()) ob.produce(*pick);
        }
    }

    // ---------------- Vehicle queue ----------------
    if (!ob.cat_taken("vehicle") && !(mega && wantedBuilding)) {
        const QueueState q = queue_state(w, "vehicle");
        const bool queueEmpty = !q.active && q.queued == 0;
        const int tanks = w.count_type(w.units, "MTNK") + w.count_type(w.units, "MGTK") +
                          w.queued_count("MTNK") + w.queued_count("MGTK");
        const int fvs = w.count_type(w.units, "FV") + w.queued_count("FV");
        auto pick_next = [&]() -> const Action* {
            const bool wantHarv = !mega && refineries > 0 && harvesters < refineries * 2;
            if (wantHarv) {
                if (const Action* a = w.produce_for("CMIN")) return a;
            }
            if (w.offered("FV") && tanks >= 4 && fvs < tanks / 4) {
                if (const Action* a = w.produce_for("FV")) return a;
            }
            if (w.offered("MGTK") && w.credits >= 1200) {
                if (const Action* a = w.produce_for("MGTK")) return a;
            }
            if (const Action* a = w.produce_for("MTNK")) return a;
            if (const Action* a = w.produce_for("MGTK")) return a;
            if (const Action* a = w.produce_for("FV")) return a;
            const char* pref[] = {"TNKD", "TTNK", "SREF", "ROBO"};
            for (const char* t : pref)
                if (const Action* a = w.produce_for(t)) return a;
            return nullptr;
        };
        bool ok = false;
        if (legacy) {
            if (canStartLegacy) {
                if (queueEmpty) ok = true;
                else if (q.active && q.queued == 0 && w.credits >= feedLegacy) ok = true;
            }
        } else {
            if (queueEmpty) ok = true;
            else if (q.active && q.queued == 0) ok = true;
        }
        if (ok) {
            if (const Action* pick = pick_next()) ob.produce(*pick);
        }
    }

    // ---------------- Aircraft queue ----------------
    if (!ob.cat_taken("aircraft") && cnt(w, "GAAIRC") > 0) {
        const QueueState q = queue_state(w, "aircraft");
        const bool queueEmpty = !q.active && q.queued == 0;
        const int air = w.count_type(w.units, "BEAG") + w.queued_count("BEAG");
        const int want = legacy ? 4 : 2;
        if (air < want && (queueEmpty || (q.active && q.queued == 0))) {
            bool ok = false;
            if (mega) ok = !wantedBuilding && canStartLegacy && w.credits > 1500;
            else if (naval) ok = canStartLegacy && w.credits > 1500;
            else ok = w.credits >= 1200;
            if (ok) {
                if (const Action* a = w.produce_for("BEAG")) ob.produce(*a);
            }
        }
    }

    // ---------------- Naval queue ----------------
    if (!ob.cat_taken("naval") && naval && canStartLegacy &&
        (cnt(w, "GAYARD") > 0 || w.produce_for("DEST") != nullptr)) {
        const QueueState q = queue_state(w, "naval");
        const bool queueEmpty = !q.active && q.queued == 0;
        auto pick_next = [&]() -> const Action* {
            const int dest = w.count_type(w.units, "DEST") + w.queued_count("DEST");
            const int dlph = w.count_type(w.units, "DLPH") + w.queued_count("DLPH");
            const int aeg = w.count_type(w.units, "AEGIS") + w.queued_count("AEGIS");
            bool enemyAir = false;
            for (const EnemyMem& e : s.enemiesSeen) if (e.category == "aircraft") enemyAir = true;
            const Action* pick = nullptr;
            if (enemyAir && aeg < 1 && dest >= 1) pick = w.produce_for("AEGIS");
            else if (dest >= 3 && dlph < dest / 3) pick = w.produce_for("DLPH");
            if (!pick) pick = w.produce_for("DEST");
            if (!pick) pick = w.produce_for("DLPH");
            if (!pick) pick = w.produce_for("AEGIS");
            if (!pick) {
                for (const Action& a : w.actions)
                    if (a.kind == "produce" && a.category == "naval") { pick = &a; break; }
            }
            return pick;
        };
        const bool ok = queueEmpty || (q.active && q.queued == 0 && w.credits >= feedLegacy);
        if (ok) {
            if (const Action* pick = pick_next()) ob.produce(*pick);
        }
    }
}

}  // namespace

// Explore the frontier around the base with idle infantry (needed to reveal water for
// GAYARD placement in navalwar and oil derricks in megawealth). Only targets known
// passable land cells, so no order can be rejected.
void explore_frontier(World& w, State& s, OrderBook& ob) {
    bool need = false;
    if (s.mode == "navalwar") {
        bool yardReady = false;
        for (const Prod& p : w.production)
            if (p.type == "GAYARD" && p.state == "ready") yardReady = true;
        bool hasPlace = false;
        for (const Action& a : w.actions)
            if (a.kind == "place" && a.category == "building") hasPlace = true;
        if (yardReady && !hasPlace) need = true;
        if (cnt(w, "GAYARD") == 0 && !yardReady && s.econStage < 8 && w.tick > 40) {
            // Also probe near the base early so shore cells are known before the yard is ready.
            need = true;
        }
    } else if (s.mode == "megawealth") {
        int freshDerricks = 0;
        for (const EnemyMem& n : s.neutralMem)
            if (is_oilderrick(n.type) && w.tick - n.tick <= 3) ++freshDerricks;
        if (freshDerricks == 0 && w.tick > 40) need = true;
    }
    if (!need) return;
    static const int dirs[8][2] = {{1,0},{1,1},{0,1},{-1,1},{-1,0},{-1,-1},{0,-1},{1,-1}};
    int issued = 0;
    for (const Obj& u : w.units) {
        if (issued >= 2) break;
        if (!u.is_infantry()) continue;
        if (ob.unit_taken(u.id)) continue;
        UnitMem& m = s.umem[u.mem_id];
        if (m.still_ticks < 2 && m.last_order_tick >= 0) continue;
        int dir = m.role % 8;
        for (int tries = 0; tries < 2; ++tries) {
            int dx = dirs[dir][0], dy = dirs[dir][1];
            int bestx = -1, besty = -1;
            long long bestScore = -1;
            const MapMem& mm = s.map;
            int x0 = std::max(0, s.baseX - 70), x1 = std::min(kMapSide, s.baseX + 70);
            int y0 = std::max(0, s.baseY - 70), y1 = std::min(kMapSide, s.baseY + 70);
            for (int y = y0; y < y1; ++y)
                for (int x = x0; x < x1; ++x) {
                    if (!mm.passable_land(x, y)) continue;
                    int rx = x - s.baseX, ry = y - s.baseY;
                    long long proj = (long long)rx * dx + (long long)ry * dy;
                    int side = std::abs(rx * dy - ry * dx);
                    if (proj < 5 || side > 10) continue;
                    long long score = proj * 10 - side * 3 - dist2(x, y, u.x, u.y) / 4;
                    if (score > bestScore) { bestScore = score; bestx = x; besty = y; }
                }
            if (bestx >= 0 && dist2(bestx, besty, u.x, u.y) > 4) {
                ob.unit_move(u.id, bestx, besty, false);
                if (!m.last_kind.empty()) m.role = (dir + 1) % 8;
                issued++;
                break;
            }
            dir = (dir + 1) % 8;
            m.role = dir;
        }
    }
}

void economy_update(World& w, State& s, OrderBook& ob) {
    place_ready(w, s, ob);
    produce_buildings(w, s, ob);
    produce_units(w, s, ob);
    clear_docks(w, s, ob);
    manage_harvesters(w, s, ob);
    manage_engineers(w, s, ob);
    manage_repair(w, s, ob);
    explore_frontier(w, s, ob);
}

}  // namespace kst
