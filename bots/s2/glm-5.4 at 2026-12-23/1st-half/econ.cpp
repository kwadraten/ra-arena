// taegeuk bot - economy & production planning
#include "bot.hpp"
#include "mapdata.h"

#include <queue>
#include <cstring>

namespace bot {

namespace {

struct Want {
    const char* type;
    bool defense;
};

static int price_of(const World& w, const std::string& t) {
    int p = w.price(t, 0);
    if (p > 0) return p;
    if (t == "GAPOWR") return 800;
    if (t == "GAREFN") return 2000;
    if (t == "GAPILE") return 500;
    if (t == "GAWEAP") return 2000;
    if (t == "GAAIRC") return 1000;
    if (t == "GATECH") return 2000;
    if (t == "GAYARD") return 1000;
    if (t == "GAROBO") return 600;
    if (t == "GAPILL") return 500;
    if (t == "NASAM") return 1000;
    if (t == "GADEPT") return 800;
    if (t == "CMIN") return 1400;
    if (t == "MTNK") return 700;
    if (t == "FV") return 600;
    if (t == "MGTK") return 1000;
    if (t == "SREF") return 1200;
    if (t == "ROBO") return 600;
    if (t == "BEAG") return 1200;
    if (t == "GGI") return 400;
    if (t == "E1") return 200;
    if (t == "ENGINEER") return 500;
    if (t == "DEST") return 1000;
    if (t == "DLPH") return 500;
    if (t == "AEGIS") return 1200;
    return 0;
}

static bool is_enemy_tank_type(const std::string& t) {
    return t == "HTNK" || t == "MTNK" || t == "APOC" || t == "LTNK" || t == "TK" || t == "TTNK";
}

static bool seen_enemy_if(World& w, bool (*pred)(const std::string&)) {
    for (const Unit& e : w.enemies)
        if (pred(e.type)) return true;
    for (const EnemyMem& m : w.enemyMem)
        if (pred(m.type)) return true;
    return false;
}

static bool seen_enemy_air(World& w) { return seen_enemy_if(w, is_aircraft); }
static bool seen_enemy_tank(World& w) { return seen_enemy_if(w, is_enemy_tank_type); }

// expected power contribution of a building type (negative = drain)
static int power_delta(const World& w, const std::string& t) {
    if (t == "GAPOWR") return 200;
    const TypeRule* r = w.rule(t);
    if (r) {
        int p = r->power;
        if (p > 0) return -p;  // positive encoding of a drain
        return p;
    }
    if (t == "GAREFN") return -50;
    if (t == "GAPILE") return -10;
    if (t == "GAWEAP") return -25;
    if (t == "GAAIRC") return -50;
    if (t == "GATECH") return -100;
    if (t == "GAYARD") return -25;
    if (t == "GAROBO") return -100;
    if (t == "NASAM") return -50;
    if (t == "GADEPT") return -25;
    return 0;
}

// full-map terrain kinds loaded from the static tables (main.cpp never loads them
// because matchInfo is absent); used for engineer pathing over bridges.
inline bool w_in(int x, int y) { return x >= 0 && y >= 0 && x < kCells && y < kCells; }
static int8_t gKind[kCells * kCells];
static uint8_t gBridge[kCells * kCells];
static int gX0 = 0, gY0 = 0, gW = 0, gH = 0;
static bool gKindLoaded = false;
static bool gKindTried = false;
static bool gNoYard = false;

static void load_kind_table(int mapIdx) {
    if (gKindTried) return;
    gKindTried = true;
    std::fill(gKind, gKind + kCells * kCells, (int8_t)-1);
    std::fill(gBridge, gBridge + kCells * kCells, (uint8_t)0);
    if (mapIdx < 0 || mapIdx >= 4) return;
    (void)mapIdx;
    const char* want = kMaps[mapIdx].file;
    auto up = [](const char* in) {
        std::string out;
        for (const char* c = in; *c; ++c) out.push_back(*c >= 'a' && *c <= 'z' ? (char)(*c - 32) : *c);
        return out;
    };
    std::string wantUp = up(want);
    for (const MapData& md : kMapData) {
        if (up(md.file) != wantUp) continue;
        gX0 = md.x0; gY0 = md.y0; gW = md.w; gH = md.h;
        const char* k = md.kinds;
        int i = 0;
        while (*k && i < md.w * md.h) {
            int run = (int)(std::strchr(kMapAlphabet, *k) - kMapAlphabet) + 1; ++k;
            int v = (int)(std::strchr(kMapAlphabet, *k) - kMapAlphabet); ++k;
            if (v == 12) v = -1;
            for (int r = 0; r < run && i < md.w * md.h; ++r, ++i) {
                int x = md.x0 + i % md.w, y = md.y0 + i / md.w;
                if (w_in(x, y)) gKind[y * kCells + x] = (int8_t)v;
            }
        }
        gKindLoaded = true;
        return;
    }
}

static int kind_at(int x, int y) { return w_in(x, y) ? (int)gKind[y * kCells + x] : -1; }

static const std::vector<uint8_t>& reachable_from(int sx, int sy) {
    static std::vector<uint8_t> seen;
    static int lastSx = -1, lastSy = -1;
    if (lastSx == sx && lastSy == sy) return seen;
    lastSx = sx; lastSy = sy;
    seen.assign(kCells * kCells, 0);
    if (!gKindLoaded || !w_in(sx, sy)) return seen;
    std::vector<int> q;
    seen[sy * kCells + sx] = 1;
    q.push_back(sy * kCells + sx);
    const int dx[4] = {1, -1, 0, 0}, dy[4] = {0, 0, 1, -1};
    for (size_t h = 0; h < q.size(); ++h) {
        int x = q[h] % kCells, y = q[h] / kCells;
        for (int k = 0; k < 4; ++k) {
            int nx = x + dx[k], ny = y + dy[k];
            if (!w_in(nx, ny)) continue;
            int kd = kind_at(nx, ny);
            if (kd == -1 || kd == 2) continue;
            int ni = ny * kCells + nx;
            if (seen[ni]) continue;
            seen[ni] = 1;
            q.push_back(ni);
        }
    }
    return seen;
}

struct Field {
    int tx = -1, ty = -1;
    std::vector<int> d;
};
static std::vector<Field> gFields;

static const std::vector<int>& get_field(int tx, int ty) {
    for (const Field& f : gFields)
        if (f.tx == tx && f.ty == ty) return f.d;
    Field f;
    f.tx = tx; f.ty = ty;
    f.d.assign(kCells * kCells, 1000000000);
    static std::vector<Field> store;
    gFields.push_back(std::move(f));
    Field& cur = gFields.back();
    if (!gKindLoaded) return cur.d;
    struct Node { int cost, idx; };
    struct Cmp { bool operator()(const Node& a, const Node& b) const { return a.cost > b.cost; } };
    std::priority_queue<Node, std::vector<Node>, Cmp> pq;
    cur.d[ty * kCells + tx] = 0;
    pq.push({0, ty * kCells + tx});
    const int dx[4] = {1, -1, 0, 0}, dy[4] = {0, 0, 1, -1};
    while (!pq.empty()) {
        Node n = pq.top(); pq.pop();
        if (n.cost != cur.d[n.idx]) continue;
        int x = n.idx % kCells, y = n.idx / kCells;
        for (int k = 0; k < 4; ++k) {
            int nx = x + dx[k], ny = y + dy[k];
            int kd = kind_at(nx, ny);
            if (kd == -1) continue;
            if (kd == 2 && !gBridge[ny * kCells + nx]) continue;
            int step = 10;
            int ni = ny * kCells + nx;
            int nc = n.cost + step;
            if (nc < cur.d[ni]) {
                cur.d[ni] = nc;
                pq.push({nc, ni});
            }
        }
    }
    return cur.d;
}

static bool base_in_danger(const World& w, int radius) {
    for (const Unit& e : w.enemies) {
        if (e.is_bld()) continue;
        if (dist(e.x, e.y, w.baseX, w.baseY) <= radius) return true;
    }
    return false;
}

// oil derricks we still want an engineer for, nearest first, capped per mode
static void engineer_jobs(const World& w, std::vector<std::pair<int, int>>& out) {
    out.clear();
    const bool mw = w.mode == "megawealth";
    const bool naval = w.mode == "navalwar";
    if (!mw && !naval) return;
    int maxN = mw ? 5 : 3;
    int bx = w.baseX, by = w.baseY;
    for (const auto& d : w.derricks) {
        bool captured = false;
        for (const Unit& b : w.buildings) {
            if (b.type == "CAOILD" && std::abs(b.x - d.first) <= 3 && std::abs(b.y - d.second) <= 3) {
                captured = true;
                break;
            }
        }
        if (captured) continue;
        if (mw && dist(bx, by, d.first, d.second) > 45) continue;
        if (gKindLoaded) {
            const std::vector<uint8_t>& reach = reachable_from(bx, by);
            if (!reach[d.second * kCells + d.first]) continue;
        }
        out.push_back(d);
    }
    std::sort(out.begin(), out.end(), [&](const std::pair<int, int>& a, const std::pair<int, int>& b) {
        return dist2(bx, by, a.first, a.second) < dist2(bx, by, b.first, b.second);
    });
    if ((int)out.size() > maxN) out.resize(maxN);
}

static std::vector<Want> build_wants(World& w) {
    std::vector<Want> L;
    auto c = [&](const char* t) { return w.count_bld(t); };
    int refs = c("GAREFN"), barracks = c("GAPILE"), weaps = c("GAWEAP");
    int radars = c("GAAIRC"), labs = c("GATECH"), pills = c("GAPILL");
    int sams = c("NASAM"), yards = c("GAYARD"), roboc = c("GAROBO");
    int pp = c("GAPOWR");
    int margin = w.powerOut - w.powerDrain;
    int frame = w.frame;
    int credits = w.credits;
    bool enemyAir = seen_enemy_air(w);
    const bool mw = w.mode == "megawealth";
    const bool meat = w.mode == "meatgrind";
    const bool naval = w.mode == "navalwar";
    auto push = [&](const char* t, bool def = false) { L.push_back({t, def}); };

    if (pp == 0) { push("GAPOWR"); return L; }
    if (margin < 50 && pp < 12) { push("GAPOWR"); return L; }

    if (mw) {
        if (barracks < 1) push("GAPILE");
        if (weaps < 1) push("GAWEAP");
        if (radars < 1) push("GAAIRC");
        if (pills < 2 && radars >= 1 && frame > 2500) push("GAPILL", true);
        if (enemyAir && sams < 2) push("NASAM", true);
        if (labs < 1) push("GATECH");
        if (pp < 2 && weaps >= 2) push("GAPOWR");
        if (weaps < 2 && labs >= 1) push("GAWEAP");
        if (barracks < 2 && credits > 2200) push("GAPILE");
        if (weaps < 3 && credits > 3000) push("GAWEAP");
        if (pp < 12 && credits > 2500) push("GAPOWR");
        return L;
    }
    if (naval) {
        if (refs < 1) push("GAREFN");
        if (barracks < 1) push("GAPILE");
        if (!gNoYard && yards < 1) push("GAYARD");
        if (pp < 2) push("GAPOWR");
        if (weaps < 1) push("GAWEAP");
        if (pp < 3) push("GAPOWR");
        if (radars < 1) push("GAAIRC");
        if (!gNoYard && yards < 2) push("GAYARD");
        if (refs < 2 && frame > 5000) push("GAREFN");
        if (pills < 2 && yards >= 2 && frame > 4000) push("GAPILL", true);
        if (enemyAir && sams < 2) push("NASAM", true);
        if (roboc < 1 && weaps >= 1 && frame > 6000) push("GAROBO");
        if (labs < 1 && frame > 7000) push("GATECH");
        if (pills < 4 && frame > 12000 && credits > 2000) push("GAPILL", true);
        if (!gNoYard && yards < 3 && credits > 2200) push("GAYARD");
        if (refs < 3 && credits > 2500) push("GAREFN");
        if (weaps < 2 && credits > 2200) push("GAWEAP");
        if (barracks < 2 && credits > 2000) push("GAPILE");
        if (radars < 2 && credits > 2500) push("GAAIRC");
        if (pills < 6 && frame > 15000 && credits > 3000) push("GAPILL", true);
        if (pp < 12 && credits > 2500) push("GAPOWR");
        return L;
    }
    if (meat) {
        if (refs < 1) push("GAREFN");
        if (barracks < 1) push("GAPILE");
        if (weaps < 1) push("GAWEAP");
        if (refs < 2) push("GAREFN");
        if (weaps < 2) push("GAWEAP");
        if (pills < 4 && barracks >= 1) push("GAPILL", true);
        if (radars < 1) push("GAAIRC");
        if (enemyAir && sams < 2) push("NASAM", true);
        if (refs < 3 && credits > 2500) push("GAREFN");
        if (barracks < 2 && credits > 2000) push("GAPILE");
        if (weaps < 3 && credits > 2200) push("GAWEAP");
        if (weaps < 4 && credits > 3000) push("GAWEAP");
        if (refs < 4 && credits > 3000 && frame > 12000) push("GAREFN");
        if (radars < 2 && credits > 2500) push("GAAIRC");
        if (pills < 6 && frame > 15000 && credits > 3000) push("GAPILL", true);
        if (pp < 12 && credits > 2500) push("GAPOWR");
        return L;
    }
    // battle (default / unknown)
    if (refs < 1) push("GAREFN");
    if (barracks < 1) push("GAPILE");
    if (refs < 2) push("GAREFN");
    if (weaps < 1) push("GAWEAP");
    if (radars < 1) push("GAAIRC");
    if (labs < 1) push("GATECH");
    if (weaps < 2) push("GAWEAP");
    if (pills < 2 && frame > 6000) push("GAPILL", true);
    if (enemyAir && sams < 2) push("NASAM", true);
    if (refs < 3 && credits > 2500) push("GAREFN");
    if (radars < 2 && frame > 8000 && (credits > 1000 || frame > 13000)) push("GAAIRC");
    if (barracks < 2 && credits > 1800) push("GAPILE");
    if (weaps < 3 && credits > 2000) push("GAWEAP");
    if (weaps < 4 && credits > 3000) push("GAWEAP");
    if (refs < 4 && credits > 3000 && frame > 15000) push("GAREFN");
    if (pills < 4 && frame > 15000 && credits > 3000) push("GAPILL", true);
    if (pp < 12 && credits > 2500) push("GAPOWR");
    return L;
}

// The SDK options used by main.cpp do not negotiate match-info-v1, so w.mode/w.map
// can be empty. Recover the map (and therefore the mode) from our start position.
static void infer_mode(World& w) {
    static bool done = false;
    static const MapDef* gmap = nullptr;
    static std::string gmode;
    if (!done) {
        if (!w.map && w.baseX >= 0 && w.baseY >= 0) {
            long best = 400;
            const MapDef* bm = nullptr;
            for (const MapDef& m : kMaps) {
                for (int i = 0; i < m.n; ++i) {
                    long d = dist2(w.baseX, w.baseY, m.sx[i], m.sy[i]);
                    if (d < best) { best = d; bm = &m; }
                }
            }
            if (bm) {
                int idx = (int)(bm - &kMaps[0]);
                load_kind_table(idx);
                gmap = bm;
                gmode = idx == 0 ? "battle" : idx == 1 ? "meatgrind" : idx == 2 ? "navalwar" : "megawealth";
                if (w.mode.empty()) w.mode = gmode;
                if (w.derricks.empty())
                    for (int i = 0; i < bm->nd; ++i) w.derricks.push_back({bm->dx[i], bm->dy[i]});
                done = true;
            }
        } else if (w.map && !w.mode.empty()) {
            gmap = w.map;
            int idx = (int)(w.map - &kMaps[0]);
            load_kind_table(idx);
            if (idx >= 0 && idx < 4) gmode = idx == 0 ? "battle" : idx == 1 ? "meatgrind" : idx == 2 ? "navalwar" : "megawealth";
            else gmode = w.mode;
            done = true;
        }
    }
    if (done) {
        if (w.mode.empty()) w.mode = gmode;
        if (!w.map) w.map = gmap;
    }
}

static void direct_engineers(World& w, Orders& o) {
    if (w.mode != "megawealth" && w.mode != "navalwar") return;
    std::string scoutId;
    int sx = -1, sy = -1;
    if (w.mode == "navalwar" && w.count_bld("GAYARD") == 0 && gKindLoaded && w.baseX >= 0) {
        long bestD = LONG_MAX;
        for (int y = std::max(gY0, w.baseY - 35); y <= std::min(gY0 + gH - 1, w.baseY + 35); ++y) {
            for (int x = std::max(gX0, w.baseX - 35); x <= std::min(gX0 + gW - 1, w.baseX + 35); ++x) {
                int k = kind_at(x, y);
                if (k == -1 || k == 2) continue;
                bool shore = false;
                const int dd[4][2] = {{1, 0}, {-1, 0}, {0, 1}, {0, -1}};
                for (const auto& d : dd)
                    if (kind_at(x + d[0], y + d[1]) == 2) { shore = true; break; }
                if (!shore) continue;
                long ds = dist2(x, y, w.baseX, w.baseY);
                if (ds < bestD) { bestD = ds; sx = x; sy = y; }
            }
        }
        if (sx >= 0) {
            const Unit* scout = nullptr; long bd = LONG_MAX;
            for (const Unit& u : w.units) {
                if (u.type != "E1" && u.type != "GGI") continue;
                if (o.unit_used(u.id) && !o.cat_used("infantry")) continue;
                long d = dist2(u.x, u.y, sx, sy);
                if (d < bd) { bd = d; scout = &u; }
            }
            if (scout) {
                scoutId = scout->id;
                if (scout->x == sx && scout->y == sy) {
                    o.stop(*scout);
                    return;
                }
                if (!(scout->x == sx && scout->y == sy)) {
                    const std::vector<int>& fld = get_field(sx, sy);
                    const Action* bestMove = nullptr; long bestScore = LONG_MAX;
                    for (const Action& a : w.actions) {
                        if (a.kind != "move" || a.unit != scout->id) continue;
                        long score = (long)fld[a.y * kCells + a.x] * 1000 + dist2(a.x, a.y, sx, sy);
                        if (score < bestScore) { bestScore = score; bestMove = &a; }
                    }
                    if (bestMove) {
                        if (!(scout->moving && scout->destX >= 0 && std::abs(scout->destX - bestMove->x) <= 1 &&
                              std::abs(scout->destY - bestMove->y) <= 1))
                            o.add(*bestMove);
                    }
                }
            }
        }
    }
    std::vector<std::pair<int, int>> jobs;
    engineer_jobs(w, jobs);
    if (jobs.empty()) return;
    std::vector<char> claimed(jobs.size(), 0);
    // derricks engineers are already standing on / capturing are taken
    for (const Unit& u : w.units) {
        if (!is_engineer(u.type)) continue;
        for (size_t j = 0; j < jobs.size(); ++j) {
            if (!claimed[j] && dist2(u.x, u.y, jobs[j].first, jobs[j].second) <= 25) claimed[j] = 1;
        }
    }
    for (const Unit& u : w.units) {
        if (!is_engineer(u.type) || o.unit_used(u.id)) continue;
        if (!scoutId.empty() && u.id == scoutId) continue;
        int bi = -1;
        long bd = LONG_MAX;
        for (size_t j = 0; j < jobs.size(); ++j) {
            if (claimed[j]) continue;
            long d = dist2(u.x, u.y, jobs[j].first, jobs[j].second);
            if (d < bd) { bd = d; bi = (int)j; }
        }
        if (bi < 0) continue;
        claimed[bi] = 1;
        int tx = jobs[bi].first, ty = jobs[bi].second;
        // step using short candidate moves; choose the one that reduces Dijkstra
        // distance over the full terrain table (water crossed only at bridges)
        const std::vector<int>& fld = get_field(tx, ty);
        const Action* bestMove = nullptr;
        long bestScore = LONG_MAX;
        for (const Action& a : w.actions) {
            if (a.kind != "move" || a.unit != u.id) continue;
            int fv = fld[a.y * kCells + a.x];
            long score = (long)fv * 1000 + dist2(a.x, a.y, tx, ty);
            if (score < bestScore) { bestScore = score; bestMove = &a; }
        }
        if (bestMove) {
            if (u.moving && u.destX >= 0 && std::abs(u.destX - bestMove->x) <= 1 && std::abs(u.destY - bestMove->y) <= 1) continue;
            o.add(*bestMove);
        } else if (u.has_cap("move")) {
            o.req(ra_arena::request::move(w.tick, u.id, tx, ty), u.id);
        }
    }
}

}  // namespace

void econ_plan(World& w, Orders& o) {
    infer_mode(w);
    if (w.buildings.empty()) return;

    // ---- navalwar: the start island has no reachable shoreline for a shipyard.
    // If the ready shipyard never becomes placeable, cancel it and play a land game.
    if (w.mode == "navalwar" && !gNoYard && w.count_bld("GAYARD") == 0) {
        static int yardStuck = 0;
        bool ready = false, placeable = false;
        for (const Prod& p : w.production)
            if (p.type == "GAYARD" && p.state == "ready") ready = true;
        for (const Action& a : w.actions)
            if (a.kind == "place" && a.type == "GAYARD") placeable = true;
        if (ready && !placeable) ++yardStuck; else yardStuck = 0;
        if (yardStuck > 50) {
            for (const Action& a : w.actions)
                if (a.kind == "cancel" && a.type == "GAYARD" && !o.cat_used("building")) {
                    o.add(a);
                    gNoYard = true;
                    break;
                }
        }
    }

    // ---- structures (building + defense queues, strict priority per queue)
    {
        std::vector<Want> wants = build_wants(w);
        int margin = w.powerOut - w.powerDrain;
        for (const char* cat : {"building", "defense"}) {
            if (w.cat_in_prod(cat) || o.cat_used(cat)) continue;
            bool isDef = std::string(cat) == "defense";
            for (const Want& want : wants) {
                if (want.defense != isDef) continue;
                std::string type(want.type);
                const Action* a = w.find("produce", type, cat);
                if (!a) continue;  // prerequisite missing / banned / queue busy
                if (w.credits < price_of(w, type)) break;  // wait until fully funded
                if (type != "GAPOWR") {
                    int delta = power_delta(w, type);
                    if (delta < 0 && margin + delta < 0) {
                        const Action* pa = w.find("produce", "GAPOWR", "building");
                        if (pa && !w.cat_in_prod(pa->category) && !o.cat_used(pa->category) &&
                            w.credits >= price_of(w, "GAPOWR")) o.add(*pa);
                        break;
                    }
                }
                o.add(*a);
                break;
            }
        }
    }

    auto count_all = [&](const std::string& t) { return w.count_type(w.units, t) + (w.in_prod(t) ? 1 : 0); };
    auto try_prod = [&](const std::string& t, const char* cat) {
        if (o.cat_used(cat)) return false;
        if (w.credits < price_of(w, t)) return false;  // avoid half-funded stalls
        const Action* a = w.find("produce", t, cat);
        if (!a) return false;
        return o.add(*a);
    };

    // ---- engineer steering toward map derricks (base.cpp only handles nearby ones)
    direct_engineers(w, o);

    // ---- vehicles
    int refineries = w.count_bld_if([](const std::string& t) { return is_refinery(t); });
    int harvesters = w.count_unit_if([](const std::string& t) { return is_harvester(t); });
    bool mw = w.mode == "megawealth";
    int harvCap = (w.mode == "battle" || w.mode.empty()) ? 8 : 6;
    int refGoal = (w.mode == "navalwar") ? 1 : 2;
    int targetHarv = mw ? 0 : std::min(harvCap, std::max(refineries, refGoal) * 3);
    bool wantHarv = !mw && refineries > 0 && harvesters + (w.in_prod("CMIN") ? 1 : 0) < targetHarv;
    if (w.mode == "meatgrind" && w.frame < 9000 && w.credits < 1800) wantHarv = false;

    int totalCombatVeh = count_all("MTNK") + count_all("FV") + count_all("MGTK") + count_all("SREF") + count_all("ROBO");
    bool rush = base_in_danger(w, 22);
    bool needFighters = rush && totalCombatVeh < 2 && !mw;
    bool holdVeh = mw && w.count_bld("GATECH") == 0;
    if (!w.cat_in_prod("vehicle") && !o.cat_used("vehicle") && !holdVeh) {
        if (wantHarv && !needFighters) {
            // wait until a miner is affordable; never spend the miner fund on tanks
            try_prod("CMIN", "vehicle");
        } else {
            bool issued = false;
            int mtnk = count_all("MTNK"), fv = count_all("FV");
            int mgtk = count_all("MGTK"), sref = count_all("SREF"), robo = count_all("ROBO");
            bool canMtnk = w.find("produce", "MTNK", "vehicle") != nullptr;
            bool canFv = w.find("produce", "FV", "vehicle") != nullptr;
            bool canMgtk = w.find("produce", "MGTK", "vehicle") != nullptr;
            bool canSref = w.find("produce", "SREF", "vehicle") != nullptr;
            bool canRobo = w.find("produce", "ROBO", "vehicle") != nullptr;
            bool lab = canMgtk || canSref;
            std::string want;
            if (!canMtnk) {
                // navalwar (MTNK banned): IFV + robot tanks
                if (canRobo && canFv) want = (robo <= fv) ? "ROBO" : "FV";
                else if (canRobo) want = "ROBO";
                else if (canFv) want = "FV";
                else want = "FV";
            } else if (lab) {
                int tot = mtnk + fv + mgtk + sref;
                if (canFv && fv * 100 < (tot + 1) * 18) want = "FV";
                else if (canMgtk && mgtk * 100 < (tot + 1) * 35) want = "MGTK";
                else if (canSref && sref * 100 < (tot + 1) * 18) want = "SREF";
                else if (canMtnk) want = "MTNK";
                else if (canFv) want = "FV";
                else want = "MGTK";
            } else {
                int tot = mtnk + fv;
                if (canFv && fv * 100 < (tot + 1) * 30) want = "FV";
                else if (canMtnk) want = "MTNK";
                else if (canFv) want = "FV";
                else want = "MGTK";
            }
            if (w.credits >= price_of(w, want)) {
                if (!try_prod(want, "vehicle")) {
                    for (const char* t : {want.c_str(), "MTNK", "FV", "MGTK", "SREF", "ROBO"}) {
                        if (try_prod(t, "vehicle")) break;
                    }
                }
            }
        }
    }

    // ---- infantry
    std::vector<std::pair<int, int>> jobs;
    engineer_jobs(w, jobs);
    bool engineerMode = (w.mode == "megawealth" || w.mode == "navalwar");
    if (!w.cat_in_prod("infantry") && !o.cat_used("infantry")) {
        bool hasWF = w.count_bld("GAWEAP") > 0;
        int engAlive = w.count_type(w.units, "ENGINEER");
        int engProd = w.in_prod("ENGINEER") ? 1 : 0;
        bool wantEng = engineerMode && !jobs.empty() && engAlive + engProd < (int)jobs.size();
        bool issued = false;
        if (wantEng) {
            if (w.credits >= 500 && (hasWF || w.credits > 1000)) issued = try_prod("ENGINEER", "infantry");
        } else {
            int infAll = count_all("GGI") + count_all("E1");
            int vehAll = count_all("MTNK") + count_all("FV") + count_all("MGTK") + count_all("SREF") + count_all("ROBO");
            bool allow = false;
            if (!hasWF) {
                allow = w.credits > 1000 && infAll < 4;
            } else if (w.mode == "meatgrind") {
                int mtnk = count_all("MTNK"), fv = count_all("FV");
                int tgt = std::min(mtnk, fv) + 1;
                if (w.frame < 9000) tgt = std::max(tgt, 3);
                allow = w.credits > 100 && infAll < tgt + 1;
            } else if (mw) {
                allow = w.credits > 1200 && infAll < vehAll + 2;
            } else if (w.mode == "navalwar") {
                allow = w.credits > 400 && infAll < vehAll + 6;
            } else {
                allow = (w.credits > 250 && infAll < vehAll + 6) || w.credits > 2500;
            }
            bool danger = base_in_danger(w, 18);
            int dangerCap = (w.mode == "meatgrind") ? 8 : 12;
            int dangerCr = (w.mode == "meatgrind") ? 300 : 150;
            if (danger && w.credits > dangerCr && infAll < dangerCap) allow = true;
            else {
                bool threat = !w.enemies.empty() && w.tick - w.firstEnemyTick < 600;
                if (threat && w.credits > 250 && infAll < vehAll + 8) allow = true;
            }
            if (allow) {
                bool enemyTank = seen_enemy_tank(w);
                int ggi = count_all("GGI"), e1 = count_all("E1");
                bool preferGgi = enemyTank ? (ggi < e1 * 2 + 1) : (ggi <= e1);
                const char* want = preferGgi ? "GGI" : "E1";
                if (!try_prod(want, "infantry")) try_prod(preferGgi ? "E1" : "GGI", "infantry");
            }
        }
        (void)issued;
    }

    // ---- aircraft
    if (!w.cat_in_prod("aircraft") && !o.cat_used("aircraft")) {
        int pads = w.count_bld("GAAIRC");
        int beag = count_all("BEAG");
        int beagCap = std::min(8, pads * 4);
        if (pads > 0 && beag < beagCap) try_prod("BEAG", "aircraft");
    }

    // ---- naval
    if (!w.cat_in_prod("naval") && !o.cat_used("naval")) {
        int dest = count_all("DEST"), dlph = count_all("DLPH"), aeg = count_all("AEGIS");
        int tot = dest + dlph + aeg;
        bool enemyAir = seen_enemy_air(w);
        const Action* cDest = w.find("produce", "DEST", "naval");
        const Action* cDlph = w.find("produce", "DLPH", "naval");
        const Action* cAeg = w.find("produce", "AEGIS", "naval");
        if (cDest && w.credits < price_of(w, "DEST")) cDest = nullptr;
        if (cDlph && w.credits < price_of(w, "DLPH")) cDlph = nullptr;
        if (cAeg && w.credits < price_of(w, "AEGIS")) cAeg = nullptr;
        if (cDest || cDlph || cAeg) {
            std::string want;
            if (enemyAir && cAeg && aeg * 100 < (tot + 1) * 40) want = "AEGIS";
            else if (cDlph && dlph * 100 < (tot + 1) * 15) want = "DLPH";
            else if (cAeg && aeg * 100 < (tot + 1) * 15) want = "AEGIS";
            else if (cDest) want = "DEST";
            else if (cAeg) want = "AEGIS";
            else want = "DLPH";
            if (!try_prod(want, "naval")) {
                for (const char* t : {"DEST", "AEGIS", "DLPH"}) {
                    if (try_prod(t, "naval")) break;
                }
            }
        }
    }
}

}  // namespace bot
