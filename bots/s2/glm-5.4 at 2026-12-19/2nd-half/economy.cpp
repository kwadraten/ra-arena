// kstorm economy: build order, placement, production queues, harvesters, engineers, repair.
#include "bot.hpp"
#include "maps.hpp"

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
        seq = {"GAPOWR", "GAREFN", "GAPILE", "GAYARD", "GAPOWR", "GAAIRC", "GAREFN"};
    } else if (mode == "megawealth") {
        seq = {"GAPOWR", "GAPILE", "GAYARD", "GAWEAP", "GAAIRC", "GAWEAP", "GATECH"};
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

bool base_menaced(const World& w, const State& s) {
    if (s.baseX < 0) return false;
    const int r2 = 32 * 32;
    for (const Obj& e : w.enemies) {
        if (e.is_building()) continue;
        if (dist2(e.x, e.y, s.baseX + 2, s.baseY + 2) <= r2) return true;
        for (const Obj& b : w.buildings) {
            if (!is_refinery(b.type)) continue;
            if (dist2(e.x, e.y, b.x + 2, b.y + 1) <= r2) return true;
        }
    }
    return false;
}

// Next building for battle / meatgrind (empty = wait). Shared econ opening:
// GAPOWR -> GAREFN -> GAPILE -> GAREFN -> GAWEAP, then 3rd GAREFN + 2 CMIN,
// then a late 2nd GAWEAP and late utility buildings.
std::string next_building(const World& w, const State& s) {
    if (cnt(w, "GAPOWR") == 0) return "GAPOWR";
    if (cnt(w, "GAREFN") == 0) return "GAREFN";
    if (cnt(w, "GAPILE") == 0) return "GAPILE";
    if (cnt(w, "GAREFN") < 2) return "GAREFN";
    if (cnt(w, "GAWEAP") == 0) return "GAWEAP";
    if (w.count_type(w.units, "CMIN") == 0) return "";  // recover lost miners first
    if (cnt(w, "GAREFN") < 3) return "GAREFN";
    if (cnt(w, "GAWEAP") < 2) return w.credits >= 2500 ? "GAWEAP" : "";
    if (s.mode == "battle" && cnt(w, "GAAIRC") == 0) return "GAAIRC";
    if (cnt(w, "GADEPT") == 0) return w.credits >= 1800 && combat_vehicles(w) >= 8 ? "GADEPT" : "";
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
        bool covers_unit = false;
        for (const Obj& u : w.units) {
            if (u.x >= a.x && u.x < a.x + bw && u.y >= a.y && u.y < a.y + bh) { covers_unit = true; break; }
        }
        if (covers_unit) score -= 50000;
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
            bool blockMegaTech = false;
            if (mode == "megawealth") {
                for (const auto& pr : plan) {
                    if (cnt(w, pr.first.c_str()) >= pr.second) continue;
                    if (pr.first == "GATECH" && cnt(w, "CAOILD") < 3) blockMegaTech = true;
                    break;
                }
            }
            bool first = true;
            for (const auto& pr : plan) {
                if (blockMegaTech) break;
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
            bool queued = false;
            for (const std::string& t : wish) {
                if (mode == "megawealth" && t == "GATECH" && cnt(w, "CAOILD") < 3) break;
                if (const Action* a = w.produce_for(t)) { ob.produce(*a); queued = true; break; }
            }
            if (!queued && mode == "navalwar" && first && cnt(w, "GAYARD") < 2 && w.credits >= 3000) {
                if (const Action* a = w.produce_for("GAYARD")) ob.produce(*a);
            }
        } else {
            // Shared economy opening (battle / meatgrind).
            std::string want = next_building(w, s);
            if (!want.empty() && want != "GAPOWR" && net - power_use(want) < 20) want = "GAPOWR";
            if (want.empty() && net < 20) want = "GAPOWR";
            if (!want.empty()) {
                if (const Action* a = w.produce_for(want)) ob.produce(*a);
            }
        }
    }
    // Defenses (separate "defense" category).
    if (mode == "megawealth") {
        const int ownCaoild = cnt(w, "CAOILD");
        if (!w.prod("defense") && !ob.cat_taken("defense") && cnt(w, "GAPILE") > 0 && ownCaoild >= 2) {
            const int pills = cnt(w, "GAPILL") + w.queued_count("GAPILL");
            if (pills < 2 && w.credits >= 900) {
                if (const Action* a = w.produce_for("GAPILL")) ob.produce(*a);
            }
        }
        return;
    }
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
    // battle / meatgrind: 2 GAPILL between the refinery and the enemy direction as soon
    // as the barracks exists (before tanks / rushes); up to 4 if the base is menaced.
    const bool hasPile = cnt(w, "GAPILE") > 0;
    if (!hasPile) return;
    const bool menaced = base_menaced(w, s);
    const int wantPills = 3;
    const int pillGate = menaced ? 500 : 700;
    if (pills < wantPills && credits >= pillGate) {
        if (const Action* a = w.produce_for("GAPILL")) { ob.produce(*a); return; }
    }
    bool enemyAir = false;
    for (const EnemyMem& e : s.enemiesSeen)
        if (e.category == "aircraft") enemyAir = true;
    if (sams < 1 && cnt(w, "GAPILL") >= 2 && enemyAir && credits >= 1200) {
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

bool enemy_combat_near(const World& w, int x, int y, int r) {
    const int r2 = r * r;
    for (const Obj& e : w.enemies) {
        if (e.is_building()) continue;
        if (is_harvester(e.type) || is_mcv(e.type) || is_engineer(e.type)) continue;
        if (dist2(e.x, e.y, x, y) <= r2) return true;
    }
    return false;
}

void choose_harvester_refuge(const World& w, const State& s, const Obj& u, int& rx, int& ry) {
    struct Pt { int x, y; };
    Pt cs[24];
    int n = 0;
    if (s.baseX >= 0) cs[n++] = {s.baseX + 2, s.baseY + 2};
    for (const Obj& b : w.buildings) {
        if (n >= 24) break;
        if (is_refinery(b.type)) cs[n++] = {b.x + 2, b.y + 1};
    }
    for (const Obj& b : w.buildings) {
        if (n >= 24) break;
        if (b.type == "GAWEAP") cs[n++] = {b.x + 1, b.y + 2};
    }
    if (n == 0) { rx = u.x; ry = u.y; return; }
    rx = cs[0].x; ry = cs[0].y;
    long long best = -(1LL << 60);
    for (int i = 0; i < n; ++i) {
        long long mind = (1LL << 60);
        for (const Obj& e : w.enemies) {
            if (e.is_building()) continue;
            if (is_harvester(e.type) || is_mcv(e.type) || is_engineer(e.type)) continue;
            long long d = dist2(cs[i].x, cs[i].y, e.x, e.y);
            if (d < mind) mind = d;
        }
        if (mind == (1LL << 60)) mind = 1000000;
        long long score = mind - dist2(cs[i].x, cs[i].y, u.x, u.y) / 4;
        if (score > best) { best = score; rx = cs[i].x; ry = cs[i].y; }
    }
}

void manage_harvesters(World& w, State& s, OrderBook& ob) {
    for (const Obj& u : w.units) {
        if (!is_harvester(u.type)) continue;
        if (ob.unit_taken(u.id)) continue;
        if (!u.cap("move") && !u.cap("harvest")) continue;
        UnitMem& m = s.umem[u.mem_id];
        // Harvester-owned memory: role = last observed cargo, data = tick of last cargo change,
        // harvest_tick = tick the harvest loop was issued (-1 = needs (re)issue).
        if (m.role != u.cargo || m.data == 0) {
            if (m.role != u.cargo) m.role = u.cargo;
            m.data = w.tick;
        }
        const int cap = harvester_capacity(u.type);
        const int sinceCargo = w.tick - m.data;

        // 1) Threat: enemy combat unit within 8 cells -> flee to a safe base area and
        // remember the interruption so harvesting resumes once the area is clear.
        if (enemy_combat_near(w, u.x, u.y, 8)) {
            m.flee_tick = w.tick;
            m.harvest_tick = -1;
            int rx = u.x, ry = u.y;
            choose_harvester_refuge(w, s, u, rx, ry);
            if (dist2(u.x, u.y, rx, ry) > 25) {
                if (w.tick - m.last_order_tick >= 8 || m.still_ticks >= 2)
                    smart_move(ob, u, rx, ry, false);
            } else if (m.still_ticks >= 2 && w.tick - m.last_order_tick >= 8) {
                // Already at refuge but still threatened: step away from nearest enemy.
                int ex = u.x, ey = u.y, bd = 1 << 30;
                for (const Obj& e : w.enemies) {
                    if (e.is_building()) continue;
                    if (is_harvester(e.type) || is_mcv(e.type) || is_engineer(e.type)) continue;
                    int d = dist2(e.x, e.y, u.x, u.y);
                    if (d < bd) { bd = d; ex = e.x; ey = e.y; }
                }
                int dd = std::max(1, dist(u.x, u.y, ex, ey));
                int gx = u.x + 6 * (u.x - ex) / dd;
                int gy = u.y + 6 * (u.y - ey) / dd;
                smart_move(ob, u, gx, gy, false);
            }
            continue;
        }
        // Short calm-down after fleeing before walking back to the ore field.
        if (m.flee_tick >= 0 && w.tick - m.flee_tick < 4) continue;

        // Best safe harvest candidate (skip ore cells near enemies).
        int rdx = s.baseX, rdy = s.baseY, rd = 1 << 30;
        for (const Obj& b : w.buildings)
            if (is_refinery(b.type)) {
                int d = dist2(b.x + 2, b.y + 1, u.x, u.y);
                if (d < rd) { rd = d; rdx = b.x + 2; rdy = b.y + 1; }
            }
        const Action* best = nullptr;
        int bestScore = 1 << 30;
        for (const Action& a : w.actions) {
            if (a.kind != "harvest" || a.unit != u.id) continue;
            int dU = dist(a.x, a.y, u.x, u.y);
            int dR = dist(a.x, a.y, rdx, rdy);
            int score = dU * 4 + dR;
            if (score < bestScore) { bestScore = score; best = &a; }
        }

        // Full: with an active harvest loop the engine auto-returns/unloads/resumes.
        // If the loop was interrupted (fled), re-issue harvest or head to the dock.
        if (u.cargo >= cap) {
            if (m.harvest_tick >= 0) continue;
            if (best && ob.push(*best)) {
                m.harvest_tick = w.tick;
                m.flee_tick = -1;
            } else if (rd < (1 << 30) && w.tick - m.last_order_tick >= 8) {
                smart_move(ob, u, rdx, rdy, false);
            }
            continue;
        }

        if (m.harvest_tick < 0) {
            // First issue, or resume after fleeing: ONE harvest order starts the engine's
            // automatic mine->return->unload->resume loop. Never re-issue on a timer.
            if (best) {
                if (ob.push(*best)) {
                    m.harvest_tick = w.tick;
                    m.flee_tick = -1;
                }
                continue;
            }
            // No candidate in range (e.g. far from ore after fleeing): walk to nearest
            // remembered safe ore cell, else to the refinery dock.
            if (w.tick - m.last_order_tick < 8) continue;
            int bx = -1, by = -1, bd = 1 << 30;
            const MapMem& map = s.map;
            for (int y = 0; y < kMapSide; ++y)
                for (int x = 0; x < kMapSide; ++x)
                    if (map.ore(x, y)) {
                        int d = dist2(x, y, u.x, u.y);
                        if (d < bd) { bd = d; bx = x; by = y; }
                    }
            if (bx >= 0 && bd > 4) smart_move(ob, u, bx, by, false);
            else if (rd < (1 << 30)) smart_move(ob, u, rdx, rdy, false);
            continue;
        }
        // Only re-issue after a long stall where neither cargo nor position changed.
        if (sinceCargo >= 35 && m.still_ticks >= 35) {
            if (best) {
                if (ob.push(*best)) {
                    m.harvest_tick = w.tick;
                    m.data = w.tick;
                }
                continue;
            }
        }
        // No harvest candidate any more (ore depleted) and stalled: nudge to ore / dock.
        if (!best && m.still_ticks >= 20 && w.tick - m.last_order_tick >= 8) {
            int bx = -1, by = -1, bd = 1 << 30;
            const MapMem& map = s.map;
            for (int y = 0; y < kMapSide; ++y)
                for (int x = 0; x < kMapSide; ++x)
                    if (map.ore(x, y)) {
                        int d = dist2(x, y, u.x, u.y);
                        if (d < bd) { bd = d; bx = x; by = y; }
                    }
            if (bx >= 0 && bd > 4) {
                m.harvest_tick = -1;  // re-issue harvest once back in range
                smart_move(ob, u, bx, by, false);
            } else if (u.cargo >= 15 && rd < (1 << 30)) {
                smart_move(ob, u, rdx, rdy, false);
            }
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


// ---------------------------------------------------------------------------
// Megawealth (XMP10S4): oil derricks sit on a separate island across water.
// We build a GAYARD + LCRF, ferry ENGINEERs to the main derrick island, unload
// them and let each walk to a distinct CAOILD and capture it.
// ---------------------------------------------------------------------------
struct MegaWState {
    int lastTick = -1;
    int phase = 0;        // 0 collect/load, 1 sail, 2 unload, 3 landed/done
    int lastBoardTick = -100;
    int lastUnloadTick = -100;
    int boardPushed = 0;
    int sailStartTick = -1;
    int engOrdered = 0;
    int scoutStage = 0;
    int tankPhase = 0;        // 0 load home, 1 sail enemy shore, 2 unload, 3 return
    int tankOrderTick = -100;
    int tankUnloadTick = -100;
    int tankBoarded = 0;
    int tankLoadSince = -1;
    int tankStartTick = -1;
    std::unordered_set<std::string> pendingBoard;
};
MegaWState g_mega;

void mega_main_derricks_xy(int idx, int& x, int& y) {
    static const int ids[6] = {0, 1, 3, 5, 6, 7};
    const MapInfo* mi = map_info("XMP10S4");
    int k = ids[idx % 6];
    if (mi && k < mi->derrickCount) { x = mi->derricks[k].x; y = mi->derricks[k].y; }
    else { x = 72; y = 73; }
}

void mega_landing_xy(const State& s, int& x, int& y) {
    if (s.myWaypoint == 1) { x = 84; y = 64; }
    else { x = 89; y = 78; }
}

void mega_scout_target_xy(const State& s, int& x, int& y) {
    if (s.myWaypoint == 1) { x = 76; y = 46; }
    else { x = 116; y = 85; }
}

bool mega_near_derrick_island(int x, int y) {
    for (int i = 0; i < 6; ++i) {
        int dx, dy; mega_main_derricks_xy(i, dx, dy);
        if (dist2(x, y, dx, dy) <= 22 * 22) return true;
    }
    return false;
}


bool mega_step_toward(World& w, State& s, OrderBook& ob, const Obj& u, int gx, int gy) {
    if (ob.unit_taken(u.id)) return false;
    if (u.mem_id < 0 || u.mem_id >= (int)s.umem.size()) return false;
    UnitMem& m = s.umem[u.mem_id];
    if (m.last_kind == "march" && w.tick - m.last_order_tick <= 6 && m.still_ticks == 0) return true;
    if (u.x == gx && u.y == gy) return false;
    const long long cur = dist2(u.x, u.y, gx, gy);
    const Action* best = nullptr;
    long long bestd = cur;
    for (const Action& a : w.actions) {
        if (a.unit != u.id) continue;
        if (a.kind != "move" && a.kind != "attack_move") continue;
        if (a.x < 0 || a.y < 0) continue;
        if (ob.is_repeat(u.id, a.kind, a.x, a.y, "")) continue;
        long long d = dist2(a.x, a.y, gx, gy);
        if (d >= bestd) continue;
        bestd = d;
        best = &a;
    }
    if (best && ob.push(*best)) return true;
    if (u.cap("march")) {
        if (m.last_kind == "march" && w.tick - m.last_order_tick < 8) return false;
        if (m.still_ticks >= 3 && m.last_kind == "march" && w.tick - m.last_order_tick < 16) return false;
        return ob.unit_march_raw(u.id, gx, gy);
    }
    return false;
}

void mega_water_scout(World& w, State& s, OrderBook& ob) {
    if (cnt(w, "GAYARD") > 0) {
        for (const Obj& u : w.units)
            if (u.type == "E1" && u.mem_id >= 0 && u.mem_id < (int)s.umem.size() && s.umem[u.mem_id].role == 99)
                s.umem[u.mem_id].role = 0;
        return;
    }
    const Obj* e1 = nullptr;
    for (const Obj& u : w.units) if (u.type == "E1" && u.mem_id >= 0 && u.mem_id < (int)s.umem.size()) { e1 = &u; break; }
    if (!e1) return;
    UnitMem& m = s.umem[e1->mem_id];
    m.role = 99;
    if (ob.unit_taken(e1->id)) return;
    int sx, sy; mega_scout_target_xy(s, sx, sy);
    if (s.myWaypoint == 1) {
        if (g_mega.scoutStage == 0) {
            if (e1->x == sx && e1->y == sy) g_mega.scoutStage = 1;
        }
        if (g_mega.scoutStage == 1) {
            sx = 76; sy = 48;
            if (e1->x == sx && e1->y == sy) { g_mega.scoutStage = 2; return; }
        } else if (g_mega.scoutStage >= 2) {
            return;
        }
    } else {
        if (e1->x == sx && e1->y == sy) return;
    }
    mega_step_toward(w, s, ob, *e1, sx, sy);
    return;
}

bool mega_derrick_owned(const World& w, int dx, int dy) {
    for (const Obj& b : w.buildings)
        if (is_oilderrick(b.type) && dist2(b.x, b.y, dx, dy) <= 9) return true;
    return false;
}

int mega_choose_derrick(const World& w, const Obj& u, const std::vector<int>& taken) {
    int best = -1, bd = 1 << 30;
    for (int i = 0; i < 6; ++i) {
        if (std::find(taken.begin(), taken.end(), i) != taken.end()) continue;
        int dx, dy; mega_main_derricks_xy(i, dx, dy);
        if (mega_derrick_owned(w, dx, dy)) continue;
        int d = dist2(u.x, u.y, dx, dy);
        if (d < bd) { bd = d; best = i; }
    }
    return best;
}

bool s_is_open_cell(const World& w, int x, int y) {
    for (const Obj& b : w.buildings) {
        int fw = 2, fh = 2; foundation(b.type, fw, fh);
        if (x >= b.x && x < b.x + fw && y >= b.y && y < b.y + fh) return false;
    }
    return true;
}

void mega_engineer_approach_derrick(World& w, State& s, const Obj& u, UnitMem& m, int dx, int dy, OrderBook& ob) {
    if (ob.unit_taken(u.id)) return;
    static const int nb[8][2] = {{-1,0},{-1,1},{0,-1},{1,-1},{2,0},{2,1},{0,2},{1,2}};
    int order[8] = {0,1,2,3,4,5,6,7};
    std::sort(order, order + 8, [&](int a, int b) {
        int ax = dx + nb[a][0], ay = dy + nb[a][1];
        int bx = dx + nb[b][0], by = dy + nb[b][1];
        return dist2(ax, ay, u.x, u.y) < dist2(bx, by, u.x, u.y);
    });
    int idx = (m.role >= 0 && m.role < 8) ? m.role : 0;
    if (m.last_kind == "march" && m.still_ticks >= 2 && w.tick - m.last_order_tick >= 4) {
        idx = (idx + 1) % 8;
        m.role = idx;
    }
    int tx = -1, ty = -1;
    for (int t = 0; t < 8; ++t) {
        int k = order[(idx + t) % 8];
        int cx = dx + nb[k][0], cy = dy + nb[k][1];
        if (s_is_open_cell(w, cx, cy)) { tx = cx; ty = cy; break; }
    }
    if (tx < 0) return;
    if (std::max(std::abs(u.x - tx), std::abs(u.y - ty)) <= 1) return;
    if (u.cap("march")) {
        if (m.last_kind == "march" && m.last_x == tx && m.last_y == ty && w.tick - m.last_order_tick < 8) return;
        if (m.last_kind == "march" && m.still_ticks >= 2 && w.tick - m.last_order_tick < 4) return;
        ob.unit_march_raw(u.id, tx, ty);
    } else {
        mega_step_toward(w, s, ob, u, tx, ty);
    }
}

bool mega_engineer_capture_step(World& w, OrderBook& ob, const Obj& u, UnitMem& m) {
    const Action* cap = nullptr;
    for (const Action& a : w.actions)
        if (a.kind == "capture" && a.unit == u.id) { cap = &a; break; }
    if (cap) {
        ob.push(*cap);
        m.data = m.data;  // preserve derrick assignment
        return true;
    }
    return false;
}

void manage_engineers_megawealth(World& w, State& s, OrderBook& ob) {
    if (w.tick < g_mega.lastTick) g_mega = MegaWState();
    g_mega.lastTick = w.tick;

    // Island engineers: assign distinct nearest derricks and capture/approach them.
    std::vector<const Obj*> iengs;
    for (const Obj& u : w.units) {
        if (!is_engineer(u.type)) continue;
        if (u.mem_id < 0 || u.mem_id >= (int)s.umem.size()) continue;
        if (!mega_near_derrick_island(u.x, u.y)) continue;
        iengs.push_back(&u);
    }
    std::vector<int> avail;
    for (int i = 0; i < 6; ++i) {
        int dx, dy; mega_main_derricks_xy(i, dx, dy);
        if (!mega_derrick_owned(w, dx, dy)) avail.push_back(i);
    }
    struct MP { int d; int ei; int di; };
    std::vector<MP> pairs;
    for (int ei = 0; ei < (int)iengs.size(); ++ei) {
        for (int di : avail) {
            int dx, dy; mega_main_derricks_xy(di, dx, dy);
            pairs.push_back({dist2(iengs[ei]->x, iengs[ei]->y, dx, dy), ei, di});
        }
    }
    std::sort(pairs.begin(), pairs.end(), [](const MP& a, const MP& b) { return a.d < b.d; });
    std::vector<int> assign(iengs.size(), -1);
    std::vector<bool> derUsed(6, false);
    for (const MP& p : pairs) {
        if (assign[p.ei] >= 0 || derUsed[p.di]) continue;
        assign[p.ei] = p.di;
        derUsed[p.di] = true;
    }
    for (int ei = 0; ei < (int)iengs.size(); ++ei) {
        const Obj& u = *iengs[ei];
        int idx = assign[ei];
        if (idx < 0) continue;
        int dx, dy; mega_main_derricks_xy(idx, dx, dy);
        UnitMem& m = s.umem[u.mem_id];
        m.data = idx + 1;
        if (ob.unit_taken(u.id)) continue;
        // Capture only the assigned derrick, once reasonably close (mission walks the rest).
        const Action* cap = nullptr;
        for (const Action& a : w.actions) {
            if (a.kind != "capture" || a.unit != u.id) continue;
            int ax = a.x, ay = a.y;
            if (ax < 0 || ay < 0) {
                for (const Obj& n : w.neutral)
                    if (n.id == a.target) { ax = n.x; ay = n.y; break; }
            }
            if (ax < 0 || ay < 0) continue;
            if (dist2(ax, ay, dx, dy) > 4) continue;
            if (dist2(u.x, u.y, dx, dy) > 144) continue;
            cap = &a;
            break;
        }
        if (cap) {
            ob.push(*cap);
            continue;  // keep the capture mission; never move this engineer away
        }
        mega_engineer_approach_derrick(w, s, u, m, dx, dy, ob);
    }

    // Find own LCRF transport.
    const Obj* lcrf = nullptr;
    for (const Obj& u : w.units)
        if (u.type == "LCRF" && lcrf == nullptr) lcrf = &u;

    // Collect non-island engineers (at home) for loading.
    std::vector<const Obj*> homeEngs;
    for (const Obj& u : w.units) {
        if (!is_engineer(u.type)) continue;
        if (mega_near_derrick_island(u.x, u.y)) continue;
        if (u.mem_id < 0 || u.mem_id >= (int)s.umem.size()) continue;
        const UnitMem& m = s.umem[u.mem_id];
        if (m.last_kind == "capture" && w.tick - m.last_order_tick < 40) continue;
        homeEngs.push_back(&u);
    }

    if (g_mega.phase == 0) {
        if (!lcrf) return;
        // Board candidates offered for engineers (or transport-targeted).
        bool pushed = false;
        for (const Action& a : w.actions) {
            if (a.kind != "board") continue;
            if (a.unit != lcrf->id && a.target != lcrf->id) continue;
            if (!a.unit.empty()) {
                auto it = ob.byId.find(a.unit);
                if (it == ob.byId.end() || (!is_engineer(it->second->type) && a.unit != lcrf->id)) continue;
            }
            if (ob.push(a)) {
                pushed = true;
                g_mega.lastBoardTick = w.tick;
                g_mega.boardPushed++;
            }
        }
        if (!pushed && !homeEngs.empty()) {
            // Move engineers toward land cell nearest to the transport.
            int tx = -1, ty = -1;
            if (!s.map.find_land_near(lcrf->x, lcrf->y, 10, tx, ty)) {
                for (const Obj& b : w.buildings)
                    if (b.type == "GAYARD") { s.map.find_land_near(b.x, b.y, 10, tx, ty); break; }
            }
            if (tx >= 0) {
                for (const Obj* up : homeEngs) {
                    const Obj& u = *up;
                    if (ob.unit_taken(u.id)) continue;
                    if (dist2(u.x, u.y, tx, ty) <= 4) continue;
                    UnitMem& m = s.umem[u.mem_id];
                    mega_step_toward(w, s, ob, u, tx, ty);
                }
            }
        }
        int occ = std::max(lcrf->occupants, lcrf->cargo);
        bool engInProd = false;
        for (const Prod& p : w.production)
            if (p.category == "infantry" && p.type == "ENGINEER" &&
                (p.state == "building" || p.state == "paused" || p.state == "ready" || p.state == "queued"))
                engInProd = true;
        const bool anyEngVisible = !homeEngs.empty() || !iengs.empty();
        if (occ > 0) {
            g_mega.phase = 1;
            g_mega.sailStartTick = w.tick;
        } else if (g_mega.lastBoardTick >= 0 && w.tick - g_mega.lastBoardTick >= 6 &&
                   g_mega.engOrdered >= 6 && !engInProd && !anyEngVisible) {
            g_mega.phase = 1;
            g_mega.sailStartTick = w.tick;
        }
        return;
    }

    if (g_mega.phase == 1) {
        if (!lcrf) return;
        int lx, ly; mega_landing_xy(s, lx, ly);
        if (dist2(lcrf->x, lcrf->y, lx, ly) <= 2) { g_mega.phase = 2; return; }
        auto it = ob.byId.find(lcrf->id);
        if (it == ob.byId.end()) return;
        const Obj& l = *it->second;
        if (l.mem_id < 0 || l.mem_id >= (int)s.umem.size()) return;
        const UnitMem& m = s.umem[l.mem_id];
        if (m.last_kind == "march" && w.tick - m.last_order_tick < 10) return;
        if (l.cap("march")) ob.unit_march_raw(lcrf->id, lx, ly);
        return;
    }

    if (g_mega.phase == 2) {
        if (!lcrf) return;
        int lx, ly; mega_landing_xy(s, lx, ly);
        if (w.tick - g_mega.lastUnloadTick >= 8) {
            for (const Action& a : w.actions) {
                if (a.kind != "unload") continue;
                if (a.unit != lcrf->id && a.target != lcrf->id) continue;
                if (ob.push(a)) {
                    g_mega.lastUnloadTick = w.tick;
                    g_mega.phase = 3;
                    g_mega.tankStartTick = w.tick;
                    g_mega.tankPhase = 0;
                    g_mega.tankBoarded = 0;
                    g_mega.tankLoadSince = -1;
                    g_mega.tankOrderTick = -100;
                    break;
                }
            }
        }
        return;
    }

    // phase 3: engineer mission done -> ferry tanks to the enemy island shore.
    if (g_mega.phase == 3) {
        if (!lcrf) return;
        if (g_mega.tankStartTick < 0 || w.tick - g_mega.tankStartTick < 40) return;
        int homeWx, homeWy, stageX, stageY, landWx, landWy;
        if (s.myWaypoint == 1) { homeWx = 95; homeWy = 45; stageX = 94; stageY = 45; landWx = 132; landWy = 84; }
        else { homeWx = 110; homeWy = 64; stageX = 110; stageY = 65; landWx = 95; landWy = 37; }
        auto fix_cell = [&](int& x, int& y, bool water) {
            auto ok = [&](int cx, int cy) {
                if (!s.map.in(cx, cy) || s.map.bld[s.map.idx(cx, cy)] == 1) return false;
                const int k = s.map.kind[s.map.idx(cx, cy)];
                if (k == 255) return true;
                return water ? (k == 2) : s.map.passable_land(cx, cy);
            };
            if (ok(x, y)) return;
            for (int r = 1; r <= 6; ++r)
                for (int dy = -r; dy <= r; ++dy)
                    for (int dx = -r; dx <= r; ++dx) {
                        if (std::max(std::abs(dx), std::abs(dy)) != r) continue;
                        if (ok(x + dx, y + dy)) { x += dx; y += dy; return; }
                    }
        };
        fix_cell(homeWx, homeWy, true);
        fix_cell(landWx, landWy, true);
        fix_cell(stageX, stageY, false);

        std::vector<const Obj*> vehs;
        for (const Obj& u : w.units)
            if (u.category == "vehicle" && !is_harvester(u.type) && !is_mcv(u.type)) vehs.push_back(&u);

        if (g_mega.tankPhase == 0) {
            // Confirm boarding by the cargo unit disappearing from the world.
            for (auto it = g_mega.pendingBoard.begin(); it != g_mega.pendingBoard.end();) {
                bool visible = false;
                for (const Obj& o : w.units) if (o.id == *it) { visible = true; break; }
                if (!visible) { ++g_mega.tankBoarded; it = g_mega.pendingBoard.erase(it); }
                else ++it;
            }
            const bool atDock = dist2(lcrf->x, lcrf->y, homeWx, homeWy) <= 4;
            if (!atDock && w.tick - g_mega.tankOrderTick >= 10) {
                if (ob.unit_march_raw(lcrf->id, homeWx, homeWy)) g_mega.tankOrderTick = w.tick;
            }
            bool anyHomeVeh = false;
            for (const Obj* vp : vehs) {
                const Obj& u = *vp;
                const bool nearBase = dist2(u.x, u.y, s.baseX, s.baseY) <= 34 * 34;
                if (nearBase) anyHomeVeh = true;
                if (!nearBase) continue;  // expeditionary units fight on the enemy island (combat.cpp)
                if (u.mem_id < 0 || u.mem_id >= (int)s.umem.size()) continue;
                UnitMem& m = s.umem[u.mem_id];
                if (ob.unit_taken(u.id)) continue;
                if (dist2(u.x, u.y, stageX, stageY) == 0) continue;
                if (m.still_ticks < 2 && w.tick - m.last_order_tick < 8) continue;
                mega_step_toward(w, s, ob, u, stageX, stageY);
            }
            // Board candidates for vehicles standing near the transport.
            for (const Action& a : w.actions) {
                if (a.kind != "board") continue;
                if (a.unit.empty() || a.unit == lcrf->id) continue;
                if (a.target != lcrf->id && a.target != "") continue;
                auto it = ob.byId.find(a.unit);
                if (it == ob.byId.end() || it->second->category != "vehicle") continue;
                if (is_harvester(it->second->type) || is_mcv(it->second->type)) continue;
                if (ob.push(a)) g_mega.pendingBoard.insert(a.unit);
            }
            if (g_mega.tankLoadSince < 0 && anyHomeVeh) g_mega.tankLoadSince = w.tick;
            const bool timeout = g_mega.tankLoadSince >= 0 && w.tick - g_mega.tankLoadSince >= 500;
            if (atDock && (g_mega.tankBoarded >= 6 || (g_mega.tankBoarded >= 1 && (!anyHomeVeh || timeout)))) {
                g_mega.tankPhase = 1;
                g_mega.tankOrderTick = -100;
                g_mega.tankLoadSince = -1;
                g_mega.pendingBoard.clear();
            }
            return;
        }
        if (g_mega.tankPhase == 1) {
            if (dist2(lcrf->x, lcrf->y, landWx, landWy) <= 9) { g_mega.tankPhase = 2; return; }
            if (w.tick - g_mega.tankOrderTick >= 10) {
                if (ob.unit_march_raw(lcrf->id, landWx, landWy)) g_mega.tankOrderTick = w.tick;
            }
            return;
        }
        if (g_mega.tankPhase == 2) {
            if (w.tick - g_mega.tankUnloadTick >= 8) {
                for (const Action& a : w.actions) {
                    if (a.kind != "unload") continue;
                    if (a.unit != lcrf->id && a.target != lcrf->id) continue;
                    if (ob.push(a)) {
                        g_mega.tankUnloadTick = w.tick;
                        g_mega.tankPhase = 3;
                        g_mega.tankOrderTick = -100;
                    }
                    break;
                }
            }
            return;
        }
        if (g_mega.tankPhase == 3) {
            if (dist2(lcrf->x, lcrf->y, homeWx, homeWy) <= 4) {
                g_mega.tankPhase = 0;
                g_mega.tankBoarded = 0;
                g_mega.tankLoadSince = w.tick;
                g_mega.tankOrderTick = -100;
                g_mega.pendingBoard.clear();
                return;
            }
            if (w.tick - g_mega.tankOrderTick >= 10) {
                if (ob.unit_march_raw(lcrf->id, homeWx, homeWy)) g_mega.tankOrderTick = w.tick;
            }
            return;
        }
    }
}

void manage_engineers(World& w, State& s, OrderBook& ob) {
    if (s.mode == "megawealth") {
        manage_engineers_megawealth(w, s, ob);
        return;
    }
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
    if (w.credits < 500) return;
    for (const Obj& b : w.buildings) {
        if (b.hp >= 70) continue;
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
    const int ownCaoild = w.count_type(w.buildings, "CAOILD");
    int onboardEng = 0;
    for (const Obj& u : w.units) if (u.type == "LCRF") onboardEng += std::max(u.occupants, u.cargo);
    const int feedLegacy = (wantedBuilding && !mega) ? 900 : 500;
    const bool buildingInProgress = building_in_progress(w);

    const int refineries = cnt(w, "GAREFN");
    const int harvesters = w.count_type(w.units, "CMIN") + w.queued_count("CMIN");
    const int realMiners = w.count_type(w.units, "CMIN");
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
        const bool wantEngineer = mega ? (g_mega.engOrdered < 6)
                                       : (freshDerricks > 0 && engineerCount < freshDerricks);
        auto pick_next = [&]() -> const Action* {
            if (mega) {
                if (e1n == 0 && cnt(w, "GAPILE") > 0 && cnt(w, "GAYARD") == 0) return w.produce_for("E1");
                if (wantEngineer) return w.produce_for("ENGINEER");
                return nullptr;
            }
            if (wantEngineer) return w.produce_for("ENGINEER");
            if (mega && wantedBuilding) {
                if (e1n == 0) return w.produce_for("E1");
                return nullptr;
            }
            if (naval && e1n + ggin >= 6) return nullptr;
            if (e1n == 0) return w.produce_for("E1");
            // Battle: alternate E1 / GGI. Meatgrind: 2 GGI per E1 (anti-armor).
            if (meat) return (ggin < 2 * e1n) ? w.produce_for("GGI") : w.produce_for("E1");
            if (ggin < e1n) return w.produce_for("GGI");
            return w.produce_for("E1");
        };
        bool ok = false;
        if (naval) {
            // Keep only a small home guard/scout force so credits flow to ships and aircraft.
            if (canStartLegacy) {
                if (queueEmpty) ok = w.credits >= 500;
                else if (q.active && q.queued == 0 && w.credits >= 900) ok = true;
            }
        } else if (legacy) {
            if (canStartLegacy) {
                if (queueEmpty) ok = true;
                else if (q.active && q.queued == 0 && w.credits >= feedLegacy) ok = true;
            }
        } else {
            const bool hasWeap = cnt(w, "GAWEAP") > 0;
            const bool menaced = base_menaced(w, s);
            const int infTotal = e1n + ggin + engineerCount;
            // Production discipline: at most building + vehicle early; infantry only when
            // credits >= 700 and no building is in progress. Cap the initial home garrison.
            const bool capBlock = !hasWeap && infTotal >= (menaced ? 6 : 4);
            if (!buildingInProgress && w.credits >= 700 && !capBlock &&
                (queueEmpty || (q.active && q.queued == 0)))
                ok = true;
        }
        if (ok) {
            if (const Action* pick = pick_next()) {
                if (ob.produce(*pick) && mega && pick->type == "ENGINEER") ++g_mega.engOrdered;
            }
        }
    }

    // ---------------- Vehicle queue ----------------
    if (!ob.cat_taken("vehicle") && (!mega || ownCaoild >= 1 || !wantedBuilding)) {
        const QueueState q = queue_state(w, "vehicle");
        const bool queueEmpty = !q.active && q.queued == 0;
        const int tanks = w.count_type(w.units, "MTNK") + w.count_type(w.units, "MGTK") +
                          w.queued_count("MTNK") + w.queued_count("MGTK");
        const int fvs = w.count_type(w.units, "FV") + w.queued_count("FV");
        auto pick_next = [&]() -> const Action* {
            if (naval) {
                // Navalwar: harvesters, then up to 2 IFVs; everything else is banned.
                if (refineries > 0 && harvesters < refineries * 2) {
                    if (const Action* a = w.produce_for("CMIN")) return a;
                }
                if (fvs < 2) {
                    if (const Action* a = w.produce_for("FV")) return a;
                }
                return nullptr;
            }
            if (mega && tanks + fvs >= 16) return nullptr;
            const bool wantHarv = !mega && refineries > 0 &&
                                  realMiners < refineries * 2 && harvesters < refineries * 2;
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
            // Harvesters are the highest vehicle priority: if a miner is needed and the
            // active item is a non-miner (fresh/low progress, or all miners were lost),
            // cancel it so the next tick starts a CMIN.
            const bool wantHarv = refineries > 0 && harvesters < refineries * 2;
            if (wantHarv && q.active && q.queued == 0) {
                bool cancel = false;
                for (const Prod& p : w.production) {
                    if (p.category != "vehicle") continue;
                    if (p.state != "building" && p.state != "paused") continue;
                    if (is_harvester(p.type)) break;
                    if (realMiners == 0 || p.progress <= 25) cancel = true;
                    break;
                }
                if (cancel) {
                    for (const Action& a : w.actions) {
                        if (a.kind == "cancel" && a.category == "vehicle") {
                            if (ob.push(a)) return;
                        }
                    }
                }
            }
            if (queueEmpty || (q.active && q.queued == 0)) ok = true;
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
        const bool battle = !legacy && !meat;
        int enemyAA = 0;
        for (const EnemyMem& e : s.enemiesSeen)
            if (e.type == "FLAKT" || e.type == "HTK" || e.type == "NAFLAK" || e.type == "SAM") ++enemyAA;
        const int want = naval ? 4 : (mega ? 8 : (legacy ? 4 : (battle ? 4 : 0)));
        const bool skipAA = battle && enemyAA >= 3;
        if (air < want && !skipAA && (queueEmpty || (q.active && q.queued == 0))) {
            bool ok = false;
            if (mega) ok = (ownCaoild >= 1 || !wantedBuilding) && canStartLegacy && w.credits >= 1100;
            else if (naval) ok = canStartLegacy && w.credits >= 1500;
            else ok = w.credits >= 1200;
            if (ok) {
                if (const Action* a = w.produce_for("BEAG")) ob.produce(*a);
            }
        }
    }

    // ---------------- Naval queue (megawealth: LCRF transport) ----------------
    if (!ob.cat_taken("naval") && mega && cnt(w, "GAYARD") > 0 && canStartLegacy) {
        const int lcrfs = w.count_type(w.units, "LCRF") + w.queued_count("LCRF");
        if (lcrfs < 1 && w.credits >= 900) {
            const QueueState q = queue_state(w, "naval");
            const bool queueEmpty = !q.active && q.queued == 0;
            if ((queueEmpty || (q.active && q.queued == 0)) && !ob.cat_taken("naval")) {
                if (const Action* a = w.produce_for("LCRF")) ob.produce(*a);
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
            const int car = w.count_type(w.units, "CARRIER") + w.queued_count("CARRIER");
            bool enemyAir = false;
            for (const EnemyMem& e : s.enemiesSeen) if (e.category == "aircraft") enemyAir = true;
            // Desired fleet: 5-6 DEST, 2 DLPH (anti-sub), 1-2 CARRIER (HORNETs hit inland
            // buildings DEST guns cannot reach), AEGIS only vs enemy aircraft. Never LCRF.
            std::vector<const char*> wish;
            if (enemyAir && aeg < 1) wish.push_back("AEGIS");
            if (dest < 2) wish.push_back("DEST");
            if (dlph < 1) wish.push_back("DLPH");
            if (dest < 4) wish.push_back("DEST");
            if (dlph < 2) wish.push_back("DLPH");
            if (dest < 6) wish.push_back("DEST");
            if (car < 1) wish.push_back("CARRIER");
            if (car < 2) wish.push_back("CARRIER");
            if (enemyAir && aeg < 2) wish.push_back("AEGIS");
            for (const char* t : wish)
                if (const Action* a = w.produce_for(t)) return a;
            return w.produce_for("DEST");
        };
        const bool ok = queueEmpty || (q.active && q.queued == 0 && w.credits >= (naval ? 600 : feedLegacy));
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
        need = false;
    }
    if (!need) return;
    static const int dirs[8][2] = {{1,0},{1,1},{0,1},{-1,1},{-1,0},{-1,-1},{0,-1},{1,-1}};
    int issued = 0;
    for (const Obj& u : w.units) {
        if (issued >= 2) break;
        if (!u.is_infantry()) continue;
        if (s.mode == "megawealth" && is_engineer(u.type)) continue;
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

// Last-resort recovery when all harvesters are dead and no CMIN is building:
// sell a GAPILL / GADEPT (or other surplus building) to fund a replacement CMIN.
int sell_rank(const World& w, const std::string& t) {
    if (t == "GAPILL") return 1;
    if (t == "GADEPT") return 2;
    if (t == "NASAM") return 3;
    if (t == "GAAIRC") return 4;
    if (t == "GATECH") return 5;
    if (t == "GAREFN" && cnt(w, "GAREFN") >= 2) return 6;
    return 99;
}

void emergency_miner_sell(World& w, State& s, OrderBook& ob) {
    if (s.mode == "navalwar" || s.mode == "megawealth") return;
    if (cnt(w, "GAREFN") == 0 || cnt(w, "GAWEAP") == 0) return;
    if (w.count_type(w.units, "CMIN") > 0) return;
    int need = 1400;
    for (const Prod& p : w.production) {
        if (p.category == "vehicle" && p.type == "CMIN" &&
            (p.state == "building" || p.state == "paused")) {
            need = 1400 * (100 - std::clamp(p.progress, 0, 100)) / 100;
            break;
        }
    }
    need = std::max(need, 200) + 250;
    if (w.credits >= need) return;
    const Action* best = nullptr;
    int bestRank = 100;
    for (const Action& a : w.actions) {
        if (a.kind != "sell") continue;
        int r = sell_rank(w, a.type);
        if (r < bestRank) { bestRank = r; best = &a; }
    }
    if (best && bestRank < 99) ob.push(*best);
}

void economy_update(World& w, State& s, OrderBook& ob) {
    place_ready(w, s, ob);
    emergency_miner_sell(w, s, ob);
    produce_buildings(w, s, ob);
    produce_units(w, s, ob);
    clear_docks(w, s, ob);
    manage_harvesters(w, s, ob);
    manage_engineers(w, s, ob);
    if (s.mode == "megawealth") mega_water_scout(w, s, ob);
    manage_repair(w, s, ob);
    explore_frontier(w, s, ob);
}

}  // namespace kst
