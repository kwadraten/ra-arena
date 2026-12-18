// Economy: MCV deployment, build order, placement, harvester management.
#pragma once

#include "world.hpp"

namespace pol {

// ------------------------------------------------------------------ placement
inline const Value* choose_place(Bot& b, const Value& actions, std::string_view type) {
    const Value* best = nullptr;
    double best_score = -1e18;
    const TypeInfo* ti = type_info(type);
    const int w = ti ? ti->w : 2, h = ti ? ti->h : 2;
    const bool refinery = (type == "NAREFN");
    const bool defense = ti && ti->defense;
    int ox = -1, oy = -1;
    if (refinery && b.con_x >= 0) {
        int c = best_ore_anchor(b, b.base_x, b.base_y, 28);
        if (c >= 0) { ox = c % kMap; oy = c / kMap; }
    }
    const double edx = b.enemy_x - b.base_x, edy = b.enemy_y - b.base_y;
    const double elen = std::sqrt(edx * edx + edy * edy) + 1e-9;
    // exit zones: units leave barracks/factories through the cells just south of them; never build there
    struct Zone { int x0, y0, x1, y1; };
    std::vector<Zone> zones;
    for (const Obj& bl : b.buildings) {
        const TypeInfo* bt = type_info(bl.type);
        const int bw = bt ? bt->w : 2, bh = bt ? bt->h : 2;
        // unit exits: 1 cell south of the barracks, but a 3-cell corridor south of the war factory (tanks
        // pile up there and need room to spread out); 1-cell margin on both sides
        if (bl.type == "NAHAND") zones.push_back({bl.x - 1, bl.y + bh, bl.x + bw, bl.y + bh + 1});
        if (bl.type == "NAWEAP") zones.push_back({bl.x - 1, bl.y + bh, bl.x + bw, bl.y + bh + 3});
    }
    // refinery docks: harvesters unload at (ref.x+3, ref.y+1); keep that column and its approach clear
    std::vector<Zone> docks;
    for (const Obj& bl : b.buildings) if (bl.type == "NAREFN") docks.push_back({bl.x + 3, bl.y, bl.x + 4, bl.y + 3});
    for (const Obj& bl : b.buildings) if (bl.type == "NAREFN") docks.push_back({bl.x + 4, bl.y + 1, bl.x + 5, bl.y + 2});
    auto hits_building = [&](int x, int y, int w, int h) {
        for (const Obj& bl : b.buildings) {
            const TypeInfo* bt = type_info(bl.type);
            const int bw = bt ? bt->w : 2, bh = bt ? bt->h : 2;
            if (x < bl.x + bw && x + w > bl.x && y < bl.y + bh && y + h > bl.y) return true;
        }
        return false;
    };
    const Value* fallback = nullptr; long long fb = 1LL << 60;
    for (const Value& a : actions.array()) {
        if (a["kind"].string() != "place") continue;
        if (!type.empty() && a["type"].string() != type) continue;
        const int x = (int)a["x"].integer(-1), y = (int)a["y"].integer(-1);
        if (x < 0) continue;
        { const long long d = dist2(x + w / 2, y + h / 2, b.base_x, b.base_y); if (d < fb) { fb = d; fallback = &a; } }
        // the refinery's dock cell (x+3,y+1) plus its eastern approach must be free of buildings
        if (refinery && (hits_building(x + 3, y, 1, 3) || hits_building(x + 4, y + 1, 1, 1))) continue;
        bool blocked_zone = false;
        for (const Zone& z : docks) {
            if (x < z.x1 && x + w > z.x0 && y < z.y1 && y + h > z.y0) { blocked_zone = true; break; }
        }
        if (blocked_zone) continue;
        for (const Zone& z : zones) {
            // candidate footprint [x,x+w) x [y,y+h) vs zone (not adjacent-left overlap: allow x == z.x1)
            if (x < z.x1 && x + w > z.x0 && y < z.y1 && y + h > z.y0) { blocked_zone = true; break; }
        }
        if (blocked_zone && type != "NAHAND" && type != "NAWEAP") continue;
        if (blocked_zone && b.blacklist.count(std::to_string(x) + "," + std::to_string(y))) continue;
        if (b.blacklist.count(std::to_string(x) + "," + std::to_string(y))) continue;
        const int cx = x + w / 2, cy = y + h / 2;
        double score;
        if (refinery && ox >= 0) {
            const double d = dist(cx, cy, ox, oy);
            const double db = dist(cx, cy, b.base_x, b.base_y);
            score = -d * 10 - std::abs(db - 7) * 2;
        } else if (defense) {
            const double d = dist(cx, cy, b.base_x, b.base_y);
            const double proj = ((cx - b.base_x) * edx + (cy - b.base_y) * edy) / elen;
            score = -std::abs(d - 7) * 10 + proj * 2;
        } else {
            // compact base: closest legal spot to the base centre, but production buildings need open ground
            // south/east of them (unit exits): prefer spots with more explored walkable cells around
            score = -dist(cx, cy, b.base_x, b.base_y) * 10;
            // the war factory needs an open exit corridor south (and east): hard requirement
            if (type == "NAWEAP") {
                int open_s = 0, open_e = 0;
                for (int k = 1; k <= 3; ++k) {
                    const int sx = x + w / 2, sy = y + h + k, ex = x + w + k, ey = y + h / 2;
                    if (!in_map(sx, sy) || !b.explored[idx(sx, sy)] || !b.walkable[idx(sx, sy)] || b.blocked[idx(sx, sy)]) break;
                    ++open_s;
                    if (in_map(ex, ey) && b.explored[idx(ex, ey)] && b.walkable[idx(ex, ey)] && !b.blocked[idx(ex, ey)]) ++open_e;
                }
                // the engine spawns vehicles at the factory's bottom-right exit and moves them east/south:
                // exit openness dominates the score (a dead-end factory traps the whole army)
                score += open_s * 400 + open_e * 300;
                if (open_s < 2) score -= 3000;
            }
        }
        // Reserve a footprint for the war factory (4x3) until it is built: a small building may not take the
        // last free 4x3 rectangle near the base. We approximate "free" with our own building footprints on
        // explored walkable ground.
        if (type != "NAWEAP" && count_type(b.buildings, "NAWEAP") == 0 && (type == "NAPOWR" || type == "NAHAND" || type == "NARADR")) {
            auto occupies = [&](int bx, int by) {
                for (const Obj& bl : b.buildings) {
                    const TypeInfo* bt = type_info(bl.type);
                    const int bw = bt ? bt->w : 2, bh = bt ? bt->h : 2;
                    if (bx < bl.x + bw && bx + 4 > bl.x && by < bl.y + bh && by + 3 > bl.y) return true;
                }
                if (bx < x + w && bx + 4 > x && by < y + h && by + 3 > y) return true;   // the candidate itself
                return false;
            };
            int room = 0;
            for (int by = b.base_y - 9; by <= b.base_y + 9 && room == 0; ++by)
                for (int bx = b.base_x - 9; bx <= b.base_x + 9; ++bx) {
                    if (bx < 2 || by < 2 || bx + 4 >= kMap || by + 3 >= kMap) continue;
                    if (dist2(bx + 2, by + 1, b.base_x, b.base_y) > 12 * 12) continue;
                    if (occupies(bx, by)) continue;
                    bool ok = true;
                    for (int dy = 0; dy < 3 && ok; ++dy) for (int dx = 0; dx < 4; ++dx) {
                        const int at = idx(bx + dx, by + dy);
                        if (!b.explored[at] || !b.walkable[at] || b.blocked[at]) { ok = false; break; }
                    }
                    if (!ok) continue;
                    // and an exit corridor below it (2 cells of walkable ground under the middle column)
                    int corridor = 0;
                    for (int k = 1; k <= 2; ++k) {
                        const int at = idx(bx + 2, by + 3 + k);
                        if (b.explored[at] && b.walkable[at] && !b.blocked[at] && !occupies(bx + 2, by + 3 + k - 2) ) ++corridor; else break;
                    }
                    if (corridor < 1) continue;
                    ++room; break;
                }
            if (room == 0) continue;
        }
        if (score > best_score) { best_score = score; best = &a; }
    }
    return best ? best : fallback;   // never stall: fall back to the closest legal spot
}

// ------------------------------------------------------------------ build order
struct Counts {
    int power = 0, nrct = 0, refn = 0, hand = 0, weap = 0, radr = 0, tech = 0, dept = 0, tesla = 0, bunker = 0, flak = 0, misk = 0, indp = 0;
};
inline Counts count_buildings(const Bot& b) {
    Counts c;
    for (const Obj& bl : b.buildings) {
        if (bl.type == "NAPOWR") ++c.power;
        else if (bl.type == "NANRCT") ++c.nrct;
        else if (bl.type == "NAREFN") ++c.refn;
        else if (bl.type == "NAHAND") ++c.hand;
        else if (bl.type == "NAWEAP") ++c.weap;
        else if (bl.type == "NARADR") ++c.radr;
        else if (bl.type == "NATECH") ++c.tech;
        else if (bl.type == "NADEPT") ++c.dept;
        else if (bl.type == "ATESLA" || bl.type == "TESLA") ++c.tesla;
        else if (bl.type == "NABNKR") ++c.bunker;
        else if (bl.type == "NAFLAK") ++c.flak;
        else if (bl.type == "NAMISK") ++c.misk;
        else if (bl.type == "NAINDP") ++c.indp;
    }
    return c;
}

// which building should the building lane work on next ("" = none)
inline std::string_view pick_building(Bot& b, const Counts& c) {
    const Value& actions = *b.actions;
    const int queued_refn = queued_count(b, "NAREFN");
    const int power_margin = b.power_out - b.power_drain;
    const int tanks = count_type(b.units, "HTNK") + count_type(b.units, "APOC") + count_type(b.units, "HTK");
    const int harv = count_type(b.units, "HARV");
    // upcoming drain: refinery 50, war factory 25, radar 50, tech 100, tesla 150
    // power: keep headroom for the next planned structure (refinery 50, factory 25, radar 50+tesla 150, tech 100)
    const int soon = (c.refn < 2 ? 50 : 0) + (c.hand == 0 ? 10 : 0) + (c.weap == 0 ? 25 : 0) + (c.radr == 0 ? 50 : 0) + (c.radr > 0 && c.tesla == 0 ? 150 : 0) + (c.tech == 0 && c.radr > 0 ? 100 : 0);
    if (c.power + 3 * c.nrct == 0) { if (offered_produce(actions, "building", "NAPOWR")) return "NAPOWR"; }
    if (c.weap == 0 && power_margin >= 30) {
        // opening: the factory (25 power) comes before any second power plant
    } else if (power_margin < soon + 10) {
        if (offered_produce(actions, "building", "NANRCT") && b.credits >= 1500 && (c.power >= 3 || c.tech > 0)) return "NANRCT";
        if (offered_produce(actions, "building", "NAPOWR")) return "NAPOWR";
    }
    const auto can = [&](const char* t) { return offered_produce(actions, "building", t); };
    // 1. core: power -> refinery -> barracks -> factory; economy (2nd refinery) right behind it,
    //    then radar (unlocks tesla/flak/desolator) and a tesla on the base's exposed side.
    if (c.refn == 0 && queued_refn == 0 && can("NAREFN")) return "NAREFN";
    if (c.hand == 0 && can("NAHAND")) return "NAHAND";
    if (c.weap == 0 && can("NAWEAP")) return "NAWEAP";
    if (c.refn == 1 && queued_refn == 0 && harv >= 1 && b.credits > 500 && can("NAREFN")) return "NAREFN";
    if (c.radr == 0 && c.refn >= 2 && b.credits > 800 && can("NARADR")) return "NARADR";
    if (c.tesla == 0 && c.radr > 0 && b.credits > 1500 && b.power_out - b.power_drain > 180 && !lane_busy(b, "defense")) return "__TESLA__";
    if (c.refn == 2 && queued_refn == 0 && tanks >= 4 && b.credits > 1200 && can("NAREFN")) return "NAREFN";
    if (c.tech == 0 && c.radr > 0 && c.refn >= 2 && c.tesla >= 1 && b.credits > 1500 && can("NATECH")) return "NATECH";
    if (c.weap == 1 && c.refn >= 3 && b.credits > 2500 && can("NAWEAP")) return "NAWEAP";   // second factory: faster production
    // 3. late game (only once the economy is established)
    const bool established = c.refn >= 2 && c.radr >= 1;
    if (!established) return "";
    if (c.refn == 3 && queued_refn == 0 && b.credits > 4000 && can("NAREFN")) return "NAREFN";
    if (c.indp == 0 && b.credits > 3500 && can("NAINDP")) return "NAINDP";
    if (c.nrct == 0 && c.power >= 3 && b.credits > 2500 && can("NANRCT")) return "NANRCT";
    if (c.dept == 0 && b.credits > 4000 && can("NADEPT")) return "NADEPT";
    if (c.misk == 0 && c.tech > 0 && b.credits > 4500 && can("NAMISK")) return "NAMISK";   // nuke (when the game allows superweapons)
    return "";
}

inline std::string_view pick_defense(Bot& b, const Counts& c) {
    const Value& actions = *b.actions;
    if (b.credits < 1500) return "";
    if (b.power_out - b.power_drain < 220) return "";
    const int desired = 1;   // a second coil just becomes artillery bait
    if (c.tesla < desired && offered_produce(actions, "defense", "TESLA")) return "TESLA";
    return "";
}

inline const Value* find_any(const Value& actions, std::string_view kind, std::string_view category, std::string_view type) {
    for (const Value& a : actions.array()) {
        if (a["kind"].string() != kind) continue;
        if (!category.empty() && a["category"].string() != category) continue;
        if (!type.empty() && a["type"].string() != type) continue;
        return &a;
    }
    return nullptr;
}

inline void economy(Bot& b, Orders& O) {
    const Value& actions = *b.actions;
    const Counts c = count_buildings(b);

    // ---- place one ready building (prefer the refinery toward ore, others compact, defences forward)
    for (const Value& a : actions.array()) {
        if (a["kind"].string() != "place") { continue; }
        const Value* pick = choose_place(b, actions, a["type"].string());
        if (b.spacer_mode) {
            // the spacer should not block the buildable corridor: pick the legal spot closest to the base centre
            long long bd = 1LL << 60;
            for (const Value& c : actions.array()) {
                if (c["kind"].string() != "place") continue;
                const long long d = dist2((int)c["x"].integer(), (int)c["y"].integer(), b.base_x, b.base_y);
                if (d < bd) { bd = d; pick = &c; }
            }
            b.spacer_mode = false;
        }
        if (pick) { O.act(*pick); b.logf(" place %s@%d,%d", std::string((*pick)["type"].string()).c_str(), (int)(*pick)["x"].integer(), (int)(*pick)["y"].integer()); }
        break;
    }
    // stuck detection: a finished building with no legal spot for a long time. Cancel it (full refund),
    // drop a cheap spacer (power plant) to extend the buildable area, then re-queue the original.
    if (lane_head_state(b, "building") == "ready") {
        bool any = false;
        for (const Value& a : actions.array()) if (a["kind"].string() == "place") { any = true; break; }
        if (!any) {
            ++b.stuck_place;
            if (b.stuck_place >= 20 && b.stuck_place % 20 == 0) {
                const std::string head = lane_head_type(b, "building");
                if (const Value* ca = find_any(actions, "cancel", "building", head)) {
                    O.act(*ca);
                    b.spacer_pending = true;
                    b.logf(" UNSTUCK cancel %s", head.c_str());
                }
            }
        } else b.stuck_place = 0;
    } else b.stuck_place = 0;
    if (b.spacer_pending && O.lane_free("building") && !lane_busy(b, "building")) {
        // place the spacer toward the map interior so the base grows into open ground
        b.spacer_pending = false;
        b.spacer_mode = true;
        if (const Value* a = find_produce(actions, "building", "NAPOWR")) { O.act(*a); b.logf(" spacer"); }
    }
    // ---- building lane
    if (O.lane_free("building") && !lane_busy(b, "building") && b.con_x >= 0) {
        std::string_view want = pick_building(b, c);
        if (want == "__TESLA__") {
            if (const Value* a = find_produce(actions, "defense", "TESLA")) { O.act(*a); b.logf(" def TESLA"); }
            want = "";
        }
        if (!want.empty()) {
            if (const Value* a = find_produce(actions, "building", want)) { O.act(*a); b.logf(" build %s", std::string(want).c_str()); }
        }
    }
    // ---- defense lane
    if (O.lane_free("defense") && !lane_busy(b, "defense") && b.con_x >= 0) {
        std::string_view want = pick_defense(b, c);
        if (!want.empty()) {
            if (const Value* a = find_produce(actions, "defense", want)) { O.act(*a); b.logf(" def %s", std::string(want).c_str()); }
        }
    }

    // ---- ghost detection: a lane item completed but no such unit appeared -> stop building it for a while
    {
        const char* lanes_k[2] = {"infantry", "vehicle"};
        for (int i = 0; i < 2; ++i) {
            const std::string head = lane_head_type(b, lanes_k[i]);
            const bool busy = lane_busy(b, lanes_k[i]);
            if (busy && b.ghost_pending_tick[i] < 0) { b.last_lane_head[i] = head; }
            else if (!busy && !b.last_lane_head[i].empty()) {
                // lane just became idle: the head completed (or was cancelled). Give it a few ticks to appear.
                if (b.ghost_pending_tick[i] < 0) { b.ghost_pending_tick[i] = (int)b.tick; b.ghost_pending_type[i] = b.last_lane_head[i]; b.last_lane_head[i].clear(); }
            }
            if (b.ghost_pending_tick[i] >= 0 && b.tick - b.ghost_pending_tick[i] >= 6) {
                const std::string& t = b.ghost_pending_type[i];
                int observed = count_type(b.units, t);
                // Only trust the signal when nothing was fighting near us: a unit that died right after leaving
                // the factory must not look like a "ghost" (that would stall production for minutes).
                const bool calm = b.tick - b.last_threat_tick > 40;
                if (calm && (t == "HARV" || t == "HTNK" || t == "E2" || t == "DOG" || t == "HTK" || t == "SHK" || t == "DESO" || t == "APOC")) {
                    if (observed <= b.ghost_baseline[t]) { b.ghosts[t] += 1; b.ghost_tick[t] = (int)b.tick; b.logf(" GHOST+%s", t.c_str()); }
                    else b.ghosts[t] = 0;
                }
                b.ghost_baseline.erase(t);
                b.ghost_pending_tick[i] = -1;
            }
            if (busy && b.ghost_baseline.find(b.last_lane_head[i]) == b.ghost_baseline.end()) b.ghost_baseline[b.last_lane_head[i]] = count_type(b.units, b.last_lane_head[i]);
        }
    }
    // blocked exits: if infantry keep vanishing, sell the barracks and rebuild it elsewhere
    if ((b.ghosts["E2"] + b.ghosts["DOG"]) >= 3 && !b.barracks_sold) {
        for (const Obj& bl : b.buildings) {
            if (bl.type != "NAHAND") continue;
            if (const Value* sa = find_any(actions, "sell", "building", "NAHAND")) {
                O.act(*sa);
                b.blacklist.insert(std::to_string(bl.x) + "," + std::to_string(bl.y));
                b.barracks_sold = true;
                b.ghosts["E2"] = b.ghosts["DOG"] = 0;
                b.logf(" SELL-BARRACKS@%d,%d", bl.x, bl.y);
            }
        }
    }
    auto ghost_blocked = [&](std::string_view t) {
        auto it = b.ghosts.find(std::string(t));
        if (it == b.ghosts.end() || it->second < 2) return false;          // two consecutive vanishings
        if (b.tick - b.ghost_tick[std::string(t)] > 240) { it->second = 0; return false; }
        return true;
    };

    // ---- unit lanes
    int harvesters = 0;
    for (const Obj& u : b.units) if (is_harvester(u.type)) ++harvesters;
    const int harv_in_prod = queued_count(b, "HARV");
    const int rhino = count_type(b.units, "HTNK"), apoc = count_type(b.units, "APOC");
    const int e2 = count_type(b.units, "E2"), deso = count_type(b.units, "DESO"), shk = count_type(b.units, "SHK"), dog = count_type(b.units, "DOG");
    const int tanks = rhino + apoc;
    const int want_harv = c.refn * 2;
    // deadlock: a paused combat vehicle blocks the lane while we lack harvesters -> cancel it
    if (lane_head_state(b, "vehicle") == "paused") {
        const std::string head = lane_head_type(b, "vehicle");
        const bool harv_short = harvesters + harv_in_prod < 2 * c.refn;
        if (head != "HARV" && harv_short && (head == "APOC" || head == "V3" || head == "HTK")) {
            if (const Value* ca = find_any(actions, "cancel", "vehicle", head)) { O.act(*ca); b.logf(" cancel %s", head.c_str()); }
        }
    }
    if (O.lane_free("vehicle") && !lane_busy(b, "vehicle") && b.credits > 300) {
        std::string_view want;
        const bool harv_offered = offered_produce(actions, "vehicle", "HARV");
        const bool ht = offered_produce(actions, "vehicle", "HTNK");
        const int flak = count_type(b.units, "HTK");
        const int v3 = count_type(b.units, "V3");
        bool air_seen = false;
        for (const Obj& e : b.enemies) { const TypeInfo* et = type_info(e.type); if (et && et->airborne) { air_seen = true; break; } }
        if (b.air_seen_tick > 0 && b.tick - b.air_seen_tick < 1800) air_seen = true;
        const int harv_total = harvesters + harv_in_prod;
        // economy first: two harvesters per refinery, then rhinos (flak tracks as an anti-infantry screen)
        // harvesters pay for themselves in under a minute: keep two per refinery before luxury units
        if (c.refn > 0 && harv_total < 2 && harv_offered && !ghost_blocked("HARV")) want = "HARV";
        else if (tanks < 2 && ht && !ghost_blocked("HTNK")) want = "HTNK";                 // minimal deterrent first
        else if (c.refn > 0 && harv_total < want_harv && b.credits >= 1000 && harv_offered && !ghost_blocked("HARV")) want = "HARV";
        else if (air_seen && flak < std::min(4, tanks / 3 + 1) && tanks >= 2 && b.credits >= 900 && offered_produce(actions, "vehicle", "HTK")) want = "HTK";
        else if (flak < 2 && tanks >= 6 && b.credits >= 1500 && offered_produce(actions, "vehicle", "HTK")) want = "HTK";
        else if (v3 < (tanks + 3) / 4 && tanks >= 4 && b.credits >= 1200 && offered_produce(actions, "vehicle", "V3")) want = "V3";
        else if (apoc * 2 < rhino && b.credits >= 2000 && offered_produce(actions, "vehicle", "APOC")) want = "APOC";
        else if (ht && !ghost_blocked("HTNK")) want = "HTNK";
        else {
            for (const Value& a : actions.array()) {
                if (a["kind"].string() != "produce" || a["category"].string() != "vehicle") continue;
                std::string_view t = a["type"].string();
                if (is_harvester(t) || is_mcv(t) || t == "ENGINEER" || t == "ZEP" || t == "SCHP") continue;
                const TypeInfo* ti = type_info(t);
                if (ti && ti->vs_ground < 0.5) continue;
                want = t; break;
            }
        }
        if (!want.empty()) {
            if (const Value* a = find_produce(actions, "vehicle", want)) { O.act(*a); b.logf(" veh %s", std::string(want).c_str()); }
        }
    }
    if (O.lane_free("infantry") && !lane_busy(b, "infantry") && b.credits > 400) {
        std::string_view want;
        const int inf_total = e2 + deso + shk + dog;
        const int inf_cap = (b.enemies_near_seen ? 12 : 5) + (b.tick < 900 ? 0 : (int)(tanks * 1.2));
        // infantry spending must not starve the tank lane: only build when cheap or money is plentiful
        const bool inf_budget = c.weap > 0 ? (b.credits >= 1200 && tanks >= 2) : (inf_total < 2 && b.credits >= 300);
        if (inf_total < inf_cap && inf_budget) {
            const bool deso_ok = offered_produce(actions, "infantry", "DESO");
            if (dog < 2 && b.credits >= 500 && offered_produce(actions, "infantry", "DOG") && !ghost_blocked("DOG")) want = "DOG";
            else if (deso_ok && deso * 3 < tanks + 2 && b.credits > 1500 && !ghost_blocked("DESO")) want = "DESO";
            else if (shk * 4 < e2 && tanks >= 5 && b.credits > 2000 && offered_produce(actions, "infantry", "SHK") && !ghost_blocked("SHK")) want = "SHK";
            else if (offered_produce(actions, "infantry", "E2") && !ghost_blocked("E2")) want = "E2";
            if (!want.empty()) {
                if (const Value* a = find_produce(actions, "infantry", want)) { O.act(*a); b.logf(" inf %s", std::string(want).c_str()); }
            }
        }
    }
}

// ------------------------------------------------------------------ MCV
// The engine only offers `deploy` when the MCV is stationary on a spot where the
// construction yard fits. Some spawn points are not deployable with a lone MCV, so we
// walk the engine-offered move candidates (spiral around the spawn, biased toward the
// map centre) until the candidate appears.
inline void handle_mcv(Bot& b, Orders& O) {
    for (const Value& a : b.actions->array()) {
        if (a["kind"].string() != "deploy") continue;
        std::string_view t = a["type"].string();
        if (!is_mcv(t)) continue;
        O.act(a);
        b.mcv_deploy_tick = (int)b.tick;
        b.logf(" deploy");
        return;
    }
    if (b.tick - b.mcv_deploy_tick < 12) return;   // deployment in progress: never interrupt it with a move
    // Known deployable cell per ladder spawn (verified by self-test); walk there first.
    int gx = -1, gy = -1;
    for (const SpawnInfo& sp : kSpawns)
        if (sp.x == b.spawn_x && sp.y == b.spawn_y && b.map_name == "ice" && b.spawn_x == 39) { gx = 32; gy = 81; }
    for (const Obj& u : b.units) {
        if (!is_mcv(u.type) || !O.actor_free(u.id)) continue;
        UnitState& st = b.state[std::string(u.id)];
        if (st.last_x == u.x && st.last_y == u.y) ++st.still_ticks; else { st.still_ticks = 0; st.last_x = u.x; st.last_y = u.y; }
        if (gx >= 0) {
            // scripted walk to the known deployable cell
            if (u.x == gx && u.y == gy) continue;               // arrived: wait for the deploy candidate
            if (dist2(u.x, u.y, gx, gy) <= 2) {
                // next to the target: wait a few ticks for a deploy candidate, then step onto the exact cell
                if (st.still_ticks < 6) continue;
            }
            if (b.tick - st.last_order_tick < 8 && st.still_ticks == 0) continue;
            const Value* best = nullptr; long long bs = LLONG_MAX;
            for (const Value& a : b.actions->array()) {
                if (a["kind"].string() != "move" || a["unit"].string() != u.id) continue;
                const int x = (int)a["x"].integer(-1), y = (int)a["y"].integer(-1);
                if (!in_map(x, y)) continue;
                const long long score = dist2(x, y, gx, gy);
                if (score < bs) { bs = score; best = &a; }
            }
            if (best) {
                O.act(*best);
                st.last_order_tick = (int)b.tick; st.order = "move"; st.target_x = (int)(*best)["x"].integer(); st.target_y = (int)(*best)["y"].integer();
                b.logf(" mcv->%d,%d", st.target_x, st.target_y);
            }
            continue;
        }
        // generic search (unknown map): spiral over engine-offered move candidates toward the map centre
        if (st.still_ticks < 2) continue;
        if (b.tick - st.last_order_tick < 3) continue;
        b.visited[idx(u.x, u.y)] = 1;
        const double dx = b.rx - b.spawn_x, dy = b.ry - b.spawn_y;
        const double len = std::sqrt(dx * dx + dy * dy) + 1e-9;
        const int tx = (int)(b.spawn_x + dx / len * 5 + 0.5), ty = (int)(b.spawn_y + dy / len * 5 + 0.5);
        const Value* best = nullptr; long long bs = LLONG_MAX;
        for (const Value& a : b.actions->array()) {
            if (a["kind"].string() != "move" || a["unit"].string() != u.id) continue;
            const int x = (int)a["x"].integer(-1), y = (int)a["y"].integer(-1);
            if (!in_map(x, y) || b.visited[idx(x, y)]) continue;
            const long long score = dist2(x, y, tx, ty) * 4 + dist2(x, y, u.x, u.y);
            if (score < bs) { bs = score; best = &a; }
        }
        if (best) {
            O.act(*best);
            st.last_order_tick = (int)b.tick; st.order = "move"; st.target_x = (int)(*best)["x"].integer(); st.target_y = (int)(*best)["y"].integer();
            b.logf(" mcv->%d,%d", st.target_x, st.target_y);
        } else if (u.cap("march")) {
            O.req("march", u.id, tx, ty);
            st.last_order_tick = (int)b.tick; st.order = "march";
            b.logf(" mcv_march->%d,%d", tx, ty);
        }
    }
}

// ------------------------------------------------------------------ harvesters
// Harvesters manage themselves once they leave the refinery. We only intervene when one
// has been standing still for a while *off* ore (not mining) and is not full: hand it a
// harvest order on an offered ore cell. Never interrupt a harvester that is mining.
inline void handle_harvesters(Bot& b, Orders& O) {
    for (const Obj& u : b.units) {
        if (!is_harvester(u.type) || !O.actor_free(u.id)) continue;
        UnitState& st = b.state[std::string(u.id)];
        if (st.last_x == u.x && st.last_y == u.y) ++st.still_ticks; else { st.still_ticks = 0; st.last_x = u.x; st.last_y = u.y; }
        if (st.still_ticks < 30) continue;                        // moving, mining or unloading
        if (b.tick - st.last_order_tick < 20) continue;
        if (u.cargo >= 5) continue;                               // waiting to unload: refinery busy
        if (in_map(u.x, u.y) && b.ore[idx(u.x, u.y)]) continue;   // standing on ore: mining
        const Value* best = nullptr; long long bs = LLONG_MAX;
        for (const Value& a : b.actions->array()) {
            if (a["kind"].string() != "harvest" || a["unit"].string() != u.id) continue;
            const int x = (int)a["x"].integer(-1), y = (int)a["y"].integer(-1);
            if (!in_map(x, y)) continue;
            const long long score = dist2(x, y, u.x, u.y) - (b.ore[idx(x, y)] == 2 ? 20 : 0);
            if (score < bs) { bs = score; best = &a; }
        }
        if (best) {
            O.act(*best);
            st.last_order_tick = (int)b.tick; st.order = "harvest";
            b.logf(" harv!");
        } else if (u.cap("march")) {
            // no ore in reach of the sampler: head for the nearest known ore field
            const int t = nearest_ore(b, u.x, u.y, 60);
            if (t >= 0) {
                O.req("march", u.id, t % kMap, t / kMap);
                st.last_order_tick = (int)b.tick; st.order = "march";
                b.logf(" harvm");
            }
        }
    }
}

}  // namespace pol
