// bot.hpp - strategy: economy, production, placement and army control.
#pragma once

#include "world.hpp"

namespace rh {

enum Role : int { R_NONE = 0, R_ARMY, R_SCOUT, R_ENGINEER, R_HARV, R_MCV, R_REPAIR };
enum Group : int { G_HOME = 0, G_FIELD = 1, G_JOIN = 2 };

struct UMem {
    std::string type;
    int role = R_NONE;
    int group = G_HOME;
    long born = 0;
    long last_cmd = -1000;
    std::string last_kind;
    P last_pos{-1, -1};
    std::string last_target;
    P prev{-1, -1};
    long moved_tick = 0;
    int prev_hp = 100;
    long hurt_tick = -1000;
    int scout_idx = -1;
    P eng_goal{-1, -1};
    bool spawned_inside = false;  // first seen inside one of our buildings (factory exit sequence)
    P harv_goal{-1, -1};          // field a fleeing harvester was sent to
    long harv_flee_tick = -1000;
};

struct ArmyCtl {
    int mode = 0;          // 0 gather, 1 attack
    long since = 0;
    double launch_value = 0;
    P target{-1, -1};
    long target_tick = -1000;
    int waves = 0;
    long last_retreat = -1000;
    // progress watchdog: cohesion pulls can freeze the army in place (leaders recalled to the
    // median while the rest advance), so a stalled army pushes straight in for a while
    P prog_target{-1, -1};
    double prog_best = 1e9;
    long prog_tick = 0;
    long push_until = -1000;
};

struct Rect { int x0, y0, x1, y1; };  // inclusive
inline bool rect_overlap(const Rect& a, const Rect& b) {
    return a.x0 <= b.x1 && b.x0 <= a.x1 && a.y0 <= b.y1 && b.y0 <= a.y1;
}
// War factories release vehicles through their east (+x) side; refineries dock harvesters there.
inline bool exit_apron(BRole r, P o, int fw, int fh, Rect& hard, Rect& soft) {
    if (r != B_WARFACTORY && r != B_REFINERY) return false;
    hard = Rect{o.x + fw, o.y, o.x + fw + 1, o.y + fh - 1};
    soft = Rect{o.x + fw, o.y - 1, o.x + fw + 2, o.y + fh};
    return true;
}
inline Rect footprint(const Obj& b) {
    int bw = b.ti ? std::max<int>(1, b.ti->fw) : 1, bh = b.ti ? std::max<int>(1, b.ti->fh) : 1;
    return Rect{b.p.x, b.p.y, b.p.x + bw - 1, b.p.y + bh - 1};
}

class Bot {
public:
    void step(const Value& raw, std::vector<std::string>& orders, std::vector<std::string>& logs);

private:
    View v;
    World w;
    OrderBook ob;
    std::unordered_map<std::string, UMem> um;
    ArmyCtl army;
    std::vector<std::string>* logp = nullptr;
    long last_log_tick = -1000;
    long last_army_log = -1000;
    int start_credits = -1;
    std::unordered_map<std::string, long> repair_toggled;
    long last_produce_tick[8] = {0};
    std::set<int> mcv_visited;
    int mcv_phase = 0;
    long mcv_phase_tick = 0;
    int place_starved = 0;       // consecutive steps with a ready building and no usable placement
    bool sw_enabled = false;     // superweapons seen in this match
    std::string revealer;        // unit walking around the base to reveal building ground
    int reveal_idx = 0;
    long reveal_tick = -1000;

    // per-step indexes
    std::unordered_map<std::string, const Obj*> my_by_id;
    std::unordered_map<std::string, const Obj*> en_by_id;
    std::unordered_map<std::string, std::vector<const Act*>> attack_by_target;
    std::unordered_map<std::string, std::vector<const Act*>> acts_by_unit;
    int nrole[B_COUNT] = {0};
    int nrole_prod[B_COUNT] = {0};
    P base{-1, -1};
    P enemy_hint{-1, -1};
    P staging{-1, -1};
    struct Gun { P c; double r; double val; };
    std::vector<Gun> guns;  // known enemy ground defenses with their reach (refreshed each step)
    bool near_gun(P p, double extra) const {
        for (const auto& g : guns) if (dist(g.c, p) < g.r + extra) return true;
        return false;
    }

    void log(const std::string& s) {
        if (logp && logp->size() < 40) logp->push_back(s);
    }

    // ------------------------------------------------------------ helpers
    double minutes() const { return v.frame / (45.0 * 60.0); }
    const Act* produce_act(const std::string& cat, const std::string& type) const {
        for (const auto& a : v.acts)
            if (a.kind == "produce" && a.cat == cat && a.type == type) return &a;
        return nullptr;
    }
    bool lane_busy(const std::string& cat) const {
        for (const auto& p : v.prod)
            if (p.cat == cat) return true;
        return false;
    }
    int queued_count(const std::string& cat) const {
        int n = 0;
        for (const auto& p : v.prod)
            if (p.cat == cat) n += 1 + std::max(0, p.queued);
        return n;
    }
    int count_units(const std::string& type) const {
        int n = 0;
        for (const auto& u : v.units) if (u.type == type) ++n;
        for (const auto& p : v.prod) if (p.type == type) n += 1 + std::max(0, p.queued);
        return n;
    }
    bool have_building(BRole r) const { return nrole[r] > 0; }

    P snap_passable(P p, int maxr = 6) const {
        if (w.passable_known(p)) return p;
        for (int r = 1; r <= maxr; ++r)
            for (int dx = -r; dx <= r; ++dx)
                for (int dy = -r; dy <= r; ++dy) {
                    if (std::max(std::abs(dx), std::abs(dy)) != r) continue;
                    P q{p.x + dx, p.y + dy};
                    if (w.passable_known(q)) return q;
                }
        return p;
    }

    // ------------------------------------------------------------ setup
    void index_step();
    void compute_base();

    // ------------------------------------------------------------ economy
    void econ();
    void deploy_mcv();
    void place_buildings();
    std::string plan_building();
    std::string plan_defense();
    void build_structures();
    void build_units();
    std::string pick_vehicle();
    std::string pick_infantry();
    void repair_buildings();
    int desired_harvesters() const;
    int harvester_count() const;
    double place_score(const Act& a, BRole role, const std::vector<P>& ore) const;
    P defense_spot() const;

    // ------------------------------------------------------------ army
    void units_step();
    void engineers(std::vector<const Obj*>& engs);
    void scouts(std::vector<const Obj*>& sc);
    void reveal_base(std::vector<const Obj*>& combat, std::vector<const Obj*>& sc);
    void army_step(std::vector<const Obj*>& combat);
    void harvesters(std::vector<const Obj*>& hv);
    P choose_attack_target(P from) const;
    int micro(const std::vector<const Obj*>& group, double radius_extra,
              const std::function<bool(const Obj&)>& allow = nullptr);
    void move_unit(const Obj& u, const std::string& kind, P to, int prio, int refresh);
    bool engaged(const Obj* u) const;
    // Value of one of our combat units scaled by how well it hurts the enemy ground mix seen so far.
    double fight_value(const Obj& u) const {
        double base_v = obj_value(u);
        if (!u.ti) return base_v;
        double tot = 0, hit = 0, mx = 0.05;
        for (int a = 0; a < 6; ++a) mx = std::max<double>(mx, u.ti->gdps[a]);
        for (int a = 0; a < 11; ++a) { tot += w.seen_armor[a]; hit += w.seen_armor[a] * u.ti->gdps[a]; }
        if (tot < 500) return base_v;
        double eff = std::clamp(hit / tot / mx, 0.15, 1.0);
        return base_v * eff;
    }
    bool valid_target(P to) const;
    bool exiting(const Obj& u) const;
    void superweapons_step();
    P nuke_target() const;
};

// =====================================================================================
// Step entry
// =====================================================================================
inline void Bot::step(const Value& raw, std::vector<std::string>& orders, std::vector<std::string>& logs) {
    v = View{};
    parse_view(raw, v);
    logp = &logs;
    ob = OrderBook{};
    ob.cap = std::max(1, v.max_orders);
    ob.tick = v.tick;
    if (start_credits < 0 && v.has_eco) start_credits = v.credits;
    if (!v.sws.empty()) sw_enabled = true;

    w.init_map(v);
    w.update_terrain(v);
    w.update_intel(v);
    index_step();
    compute_base();

    econ();
    units_step();
    superweapons_step();

    orders = ob.finalize();
    if (v.tick - last_log_tick >= 150 || v.tick < 2) {
        last_log_tick = v.tick;
        char buf[300];
        std::snprintf(buf, sizeof buf, "t=%ld f=%ld map=%d st=%d cr=%d pw=%d/%d units=%zu blds=%zu en=%zu army=%d tgt=(%d,%d) ebld=%zu",
                      v.tick, v.frame, w.map_idx, w.my_start, v.credits, v.pow_out, v.pow_drain, v.units.size(),
                      v.buildings.size(), v.enemies.size(), army.mode, army.target.x, army.target.y, w.ebld.size());
        log(buf);
    }
}

inline void Bot::index_step() {
    my_by_id.clear(); en_by_id.clear(); attack_by_target.clear(); acts_by_unit.clear();
    for (const auto& u : v.units) my_by_id[u.id] = &u;
    for (const auto& b : v.buildings) my_by_id[b.id] = &b;
    for (const auto& e : v.enemies) en_by_id[e.id] = &e;
    for (const auto& a : v.acts) {
        if (a.kind == "attack") attack_by_target[a.target].push_back(&a);
        if (!a.unit.empty()) acts_by_unit[a.unit].push_back(&a);
    }
    std::fill(std::begin(nrole), std::end(nrole), 0);
    std::fill(std::begin(nrole_prod), std::end(nrole_prod), 0);
    for (const auto& b : v.buildings) nrole[brole(b.type)]++;
    for (const auto& p : v.prod)
        if (p.cat == "building" || p.cat == "defense") nrole_prod[brole(p.type)] += 1 + std::max(0, p.queued);
    // unit memory maintenance
    std::unordered_set<std::string> alive;
    for (const auto& u : v.units) {
        alive.insert(u.id);
        auto& m = um[u.id];
        if (m.type != u.type) {
            m = UMem{}; m.type = u.type; m.born = v.tick; m.prev = u.p; m.moved_tick = v.tick; m.prev_hp = u.hp;
            for (const auto& b : v.buildings) {
                Rect r = footprint(b);
                if (u.p.x >= r.x0 && u.p.x <= r.x1 && u.p.y >= r.y0 && u.p.y <= r.y1) { m.spawned_inside = true; break; }
            }
        }
        if (m.prev != u.p) { m.prev = u.p; m.moved_tick = v.tick; }
        if (u.hp < m.prev_hp) m.hurt_tick = v.tick;
        m.prev_hp = u.hp;
    }
    for (auto it = um.begin(); it != um.end();) {
        if (!alive.count(it->first)) it = um.erase(it); else ++it;
    }
}

inline void Bot::compute_base() {
    guns.clear();
    for (const auto& [k, b] : w.ebld)
        if (b.ti && brole(b.type) == B_DEFENSE && std::max(b.ti->gdps[5], b.ti->gdps[0]) > 0.1)
            guns.push_back({b.c, std::max(5.0, static_cast<double>(b.ti->grange)), static_cast<double>(b.ti->cost)});
    // civilian buildings owned by the enemy are garrisoned (occupants are not reported): bunkers
    for (const auto& e : v.enemies)
        if (e.is_building() && e.capacity > 0 && !e.owner.empty() && e.type.rfind("CA", 0) == 0)
            guns.push_back({e.center(), 6.5, 1200.0});
    base = P{-1, -1};
    for (const auto& b : v.buildings)
        if (brole(b.type) == B_CONYARD) { base = b.center(); break; }
    if (base.x < 0 && !v.buildings.empty()) {
        long sx = 0, sy = 0;
        for (const auto& b : v.buildings) { sx += b.center().x; sy += b.center().y; }
        base = P{static_cast<int>(sx / static_cast<long>(v.buildings.size())), static_cast<int>(sy / static_cast<long>(v.buildings.size()))};
    }
    if (base.x < 0) {
        for (const auto& u : v.units) if (u.ti && (u.ti->flags & gen::F_MCV)) { base = u.p; break; }
    }
    if (base.x < 0) base = w.my_start_pos;
    if (base.x < 0 && !v.units.empty()) base = v.units[0].p;

    // enemy hint: confirmed start, else nearest known enemy building, else nearest unknown candidate, else rally
    enemy_hint = P{-1, -1};
    int ce = w.confirmed_enemy_start();
    if (ce >= 0) enemy_hint = w.cand_starts[ce];
    if (enemy_hint.x < 0 && !w.ebld.empty()) {
        int best = 1 << 30;
        for (const auto& [k, b] : w.ebld) {
            int dd = d2(b.c, base);
            if (dd < best) { best = dd; enemy_hint = b.c; }
        }
    }
    if (enemy_hint.x < 0) {
        int best = 1 << 30;
        for (size_t i = 0; i < w.cand_starts.size(); ++i) {
            if (w.cand_status[i] == 1) continue;
            int dd = d2(w.cand_starts[i], base);
            if (dd < best) { best = dd; enemy_hint = w.cand_starts[i]; }
        }
    }
    if (enemy_hint.x < 0) enemy_hint = v.rally;
    // staging point: ~11 cells from base toward the enemy hint
    if (base.x >= 0) {
        double dx = enemy_hint.x - base.x, dy = enemy_hint.y - base.y;
        double L = std::sqrt(dx * dx + dy * dy);
        if (L < 1) { dx = 1; dy = 0; L = 1; }
        double k = std::min(10.0, L * 0.28);
        // close spawns: the "front" is a knife fight next to their guns; wait at home instead,
        // behind our own coils, and let them come to us
        if (L < 40) k = std::min(k, std::max(2.5, L * 0.14));
        // Stay well outside the reach of known enemy guns and the enemy base perimeter (close
        // spawns otherwise park the home army in range of their defenses).
        P s{base.x, base.y};
        for (;;) {
            s = P{static_cast<int>(std::lround(base.x + dx / L * k)), static_cast<int>(std::lround(base.y + dy / L * k))};
            bool ok = !near_gun(s, 4.0);
            if (ok)
                for (const auto& [kk, b] : w.ebld)
                    if (brole(b.type) != B_WALL && dist(b.c, s) < 9) { ok = false; break; }
            if (ok || k <= 2.5) break;
            k -= 1.5;
        }
        staging = snap_passable(s, 6);
    }
}

// =====================================================================================
// Economy
// =====================================================================================
inline void Bot::econ() {
    deploy_mcv();
    place_buildings();
    build_structures();
    build_units();
    repair_buildings();
}

// Measured on ice (XMP32S8): no start waypoint is deployable; these nearby cells are.
struct DeployHint { short sx, sy, tx, ty; };
inline constexpr DeployHint kDeployHints[] = {
    {39, 82, 36, 78}, {88, 34, 85, 30}, {151, 119, 147, 116}, {87, 157, 85, 152},
    {50, 121, 47, 118}, {119, 152, 115, 148}, {146, 76, 142, 74}, {120, 83, 118, 81},
};

inline void Bot::deploy_mcv() {
    bool have_cy = have_building(B_CONYARD);
    for (const auto& u : v.units) {
        if (!u.ti || !(u.ti->flags & gen::F_MCV)) continue;
        if (exiting(u)) continue;
        const Act* dep = nullptr;
        auto it = acts_by_unit.find(u.id);
        if (it != acts_by_unit.end())
            for (const Act* a : it->second) if (a->kind == "deploy") { dep = a; break; }
        auto& m = um[u.id];
        if (dep) {
            // Deploy the first MCV immediately; extra MCVs only when no construction yard.
            if ((!have_cy || v.tick < 5) && ob.add(dep->id, u.id, "", 1000)) {
                m.last_kind = "deploy"; m.last_cmd = v.tick;
            }
            continue;
        }
        if (have_cy) continue;
        // A deploy order was just given: the MCV turns before unpacking; do not interrupt it.
        if (m.last_kind == "deploy" && v.tick - m.last_cmd < 8) continue;
        // Not deployable here. Deploying (and placing buildings) needs revealed cells, and elevated
        // starts reveal an area shifted up-left. Phase 0: short walk down-right to reveal the start
        // area; phase 1: come back to the start; phase 2: known-good cell; phase 3: explore.
        mcv_visited.insert(cell_index(u.p.x, u.p.y));
        P S = w.my_start_pos.x >= 0 ? w.my_start_pos : u.p;
        bool stuck = v.tick - m.moved_tick > 10 && v.tick - mcv_phase_tick > 10;
        for (int guard = 0; guard < 4 && mcv_phase < 3; ++guard) {
            P goal{-1, -1};
            int limit = 0;
            if (mcv_phase == 0) { goal = P{S.x + 3, S.y + 3}; limit = 14; }
            else if (mcv_phase == 1) { goal = S; limit = 18; }
            else {
                for (const auto& h : kDeployHints)
                    if (cheb(P{h.sx, h.sy}, S) <= 2 && cheb(P{h.sx, h.sy}, u.p) <= 16) goal = P{h.tx, h.ty};
                limit = 30;
            }
            bool done = goal.x < 0 || !valid_target(goal) || cheb(u.p, goal) <= (mcv_phase == 0 ? 1 : 0) ||
                        v.tick - mcv_phase_tick > limit || stuck;
            if (dist(S, u.p) > 16 && mcv_phase < 2) done = true;  // not near the start: skip reveal walk
            if (!done) {
                move_unit(u, "march", goal, 1000, 8);
                break;
            }
            ++mcv_phase;
            mcv_phase_tick = v.tick;
            stuck = false;
        }
        if (mcv_phase < 3) continue;
        bool idle = v.tick - m.moved_tick >= 2;
        if (!idle && v.tick - m.last_cmd < 12) continue;
        const Act* best = nullptr;
        double bs = -1e18;
        if (it != acts_by_unit.end())
            for (const Act* a : it->second) {
                if (a->kind != "move") continue;
                P t{a->x, a->y};
                if (!in_grid(t.x, t.y)) continue;
                double nov = 1e9;
                for (int ci : mcv_visited) nov = std::min(nov, dist(t, P{ci % 512, ci / 512}));
                double s = std::min(nov, 6.0) - 0.15 * dist(t, base.x >= 0 ? base : u.p);
                if (s > bs) { bs = s; best = a; }
            }
        if (best && ob.add(best->id, u.id, "", 1000)) { m.last_cmd = v.tick; m.last_kind = "move"; }
    }
}

inline int Bot::harvester_count() const {
    int n = 0;
    for (const auto& u : v.units) if (u.ti && (u.ti->flags & gen::F_HARVESTER)) ++n;
    return n;
}

inline int Bot::desired_harvesters() const {
    int refs = nrole[B_REFINERY];
    int want = refs * 2;
    if (refs >= 3) want = refs * 2 - 1;
    return std::min(want, 10);
}

inline std::string Bot::plan_building() {
    if (!have_building(B_CONYARD)) return "";
    auto avail = [&](const char* t) { return produce_act("building", t) != nullptr; };
    auto pick = [&](std::initializer_list<const char*> ts) -> std::string {
        for (const char* t : ts) if (avail(t)) return t;
        return "";
    };
    auto cnt = [&](BRole r) { return nrole[r] + nrole_prod[r]; };
    int margin = v.pow_out - v.pow_drain;
    double mins = minutes();
    bool rich = v.credits >= 4000;
    std::string power = pick({"NAPOWR", "GAPOWR", "YAPOWR"});
    auto needs_power = [&](int drain) { return margin - drain < 10; };

    struct Step { BRole r; int n; int drain; std::initializer_list<const char*> ts; };
    // Ordered wish list; first unmet entry is built.
    int ref_target = 2;
    if (mins > 4 || rich) ref_target = 3;
    if (mins > 9 && v.credits < 6000) ref_target = 4;
    int wf_target = 1;
    if (cnt(B_REFINERY) >= 2 && (rich || mins > 6)) wf_target = 2;
    if (cnt(B_REFINERY) >= 3 && v.credits > 5000 && mins > 8) wf_target = 3;
    if (v.credits > 9000 && mins > 10) wf_target = 4;

    const Step plan[] = {
        {B_POWER, 1, 0, {"NAPOWR", "GAPOWR", "YAPOWR"}},
        {B_REFINERY, 1, 50, {"NAREFN", "GAREFN", "YAREFN"}},
        {B_BARRACKS, 1, 10, {"NAHAND", "GAPILE", "YABRCK"}},
        {B_WARFACTORY, 1, 25, {"NAWEAP", "GAWEAP", "YAWEAP"}},
        {B_REFINERY, 2, 50, {"NAREFN", "GAREFN", "YAREFN"}},
        {B_RADAR, 1, 50, {"NARADR", "GAAIRC", "NAPSIS"}},
        {B_WARFACTORY, std::min(wf_target, 2), 25, {"NAWEAP", "GAWEAP", "YAWEAP"}},
        {B_REFINERY, ref_target, 50, {"NAREFN", "GAREFN", "YAREFN"}},
        {B_TECH, (mins > 8 && cnt(B_REFINERY) >= 3) || (rich && mins > 5) || (sw_enabled && mins > 4 && cnt(B_REFINERY) >= 2) ? 1 : 0,
         100, {"NATECH", "GATECH", "YATECH"}},
        {B_WARFACTORY, wf_target, 25, {"NAWEAP", "GAWEAP", "YAWEAP"}},
        {B_INDUSTRIAL, (mins > 14 && v.credits > 3000) ? 1 : 0, 200, {"NAINDP"}},
    };
    for (const auto& s : plan) {
        if (cnt(s.r) >= s.n) continue;
        std::string t = pick(s.ts);
        if (t.empty()) continue;
        if (s.r != B_POWER && needs_power(s.drain) && !power.empty()) return power;
        return t;
    }
    // surplus: keep power healthy, otherwise more power for future defenses / the silo
    bool want_silo = produce_act("defense", "NAMISL") != nullptr && nrole[B_SUPER] == 0;
    if ((margin < 60 || (want_silo && margin < 220)) && !power.empty()) return power;
    return "";
}

inline std::string Bot::plan_defense() {
    if (!have_building(B_CONYARD)) return "";
    auto avail = [&](const char* t) { return produce_act("defense", t) != nullptr; };
    int margin = v.pow_out - v.pow_drain;
    double mins = minutes();
    int ndef = nrole[B_DEFENSE] + nrole_prod[B_DEFENSE];
    int nflak = 0;
    for (const auto& b : v.buildings) if (b.type == "NAFLAK" || b.type == "NASAM") ++nflak;
    for (const auto& p : v.prod) if (p.type == "NAFLAK" || p.type == "NASAM") ++nflak;
    int want_flak = w.air_val_peak >= 6000 ? 3 : (w.air_val_peak >= 2500 ? 2 : 1);
    if (w.enemy_air_seen && nflak < want_flak) {
        if (margin >= 50 && avail("NAFLAK")) return "NAFLAK";
        if (margin >= 50 && avail("NASAM")) return "NASAM";
    }
    // Nuclear silo when the match enables superweapons (it then shows up as a defense option).
    if (avail("NAMISL")) {
        int nmisl = 0;
        for (const auto& b : v.buildings) if (b.type == "NAMISL") ++nmisl;
        for (const auto& p : v.prod) if (p.type == "NAMISL") ++nmisl;
        if (nmisl == 0 && v.credits >= 5200 && margin >= 200) return "NAMISL";
    }
    bool threatened = v.tick - w.last_base_threat_tick < 60 && w.enemy_army_value(v.tick) > 2500;
    // enemy buildings close to our base: a knife fight, coils pay off early
    bool close_enemy = false;
    for (const auto& [k, b] : w.ebld) if (dist(b.c, base) < 32) { close_enemy = true; break; }
    int want = 0;
    if (mins > 7 && v.credits > 2500) want = 1;
    if (mins > 11 && v.credits > 3000) want = 2;
    if (close_enemy && mins > 2.5) want = std::max(want, 1);
    if (close_enemy && mins > 4) want = std::max(want, 2);
    if (close_enemy && mins > 7 && v.credits > 1500) want = std::max(want, 3);
    if (threatened && mins > 4) want += 1;
    if (v.credits > 8000) want += 1;
    want = std::min(want, 4);
    if (ndef - nflak < want) {
        if (margin >= 75 && avail("TESLA") && v.credits > 1600) return "TESLA";
        if (margin >= 75 && avail("ATESLA") && v.credits > 1600) return "ATESLA";
    }
    return "";
}

inline void Bot::build_structures() {
    if (!lane_busy("building") && ob.lane_free("building")) {
        std::string t = plan_building();
        if (!t.empty()) {
            const Act* a = produce_act("building", t);
            if (a) ob.add(a->id, "", "building", 900);
        }
    }
    if (!lane_busy("defense") && ob.lane_free("defense")) {
        std::string t = plan_defense();
        if (!t.empty()) {
            const Act* a = produce_act("defense", t);
            if (a) ob.add(a->id, "", "defense", 850);
        }
    }
}

inline P Bot::defense_spot() const {
    // Toward the enemy from base, about 7 cells out; near threatened area if recent.
    double dx = enemy_hint.x - base.x, dy = enemy_hint.y - base.y;
    double L = std::sqrt(dx * dx + dy * dy);
    if (L < 1) return base;
    return P{static_cast<int>(base.x + dx / L * 7), static_cast<int>(base.y + dy / L * 7)};
}

inline double Bot::place_score(const Act& a, BRole role, const std::vector<P>& ore) const {
    const auto* ti = types().get(a.type);
    int fw = ti ? ti->fw : 2, fh = ti ? ti->fh : 2;
    P c{a.x + fw / 2, a.y + fh / 2};
    double s = 0;
    // ---- hard constraints: never block a factory exit / refinery dock (units get trapped)
    Rect fp{a.x, a.y, a.x + fw - 1, a.y + fh - 1};
    double soft_pen = 0;
    for (const auto& b : v.buildings) {
        Rect hard, soft;
        if (!b.ti || !exit_apron(brole(b.type), b.p, b.ti->fw, b.ti->fh, hard, soft)) continue;
        if (rect_overlap(fp, hard)) return -1e9;
        if (rect_overlap(fp, soft)) soft_pen += 4;
    }
    {
        Rect hard, soft;
        if (exit_apron(role, P{a.x, a.y}, fw, fh, hard, soft)) {
            auto blocked_by = [&](const std::vector<Obj>& objs, const Rect& r) {
                for (const auto& b : objs) if (b.is_building() && rect_overlap(footprint(b), r)) return true;
                return false;
            };
            if (blocked_by(v.buildings, hard) || blocked_by(v.neutrals, hard) || blocked_by(v.enemies, hard)) return -1e9;
            if (blocked_by(v.buildings, soft) || blocked_by(v.neutrals, soft)) soft_pen += 4;
            for (int x = hard.x0; x <= hard.x1; ++x)
                for (int y = hard.y0; y <= hard.y1; ++y)
                    if (!w.passable_known(P{x, y})) return -1e9;
        }
    }
    s -= soft_pen;
    double db = dist(c, base);
    double ex = enemy_hint.x - base.x, ey = enemy_hint.y - base.y;
    double L = std::sqrt(ex * ex + ey * ey);
    if (L < 1) { ex = 1; ey = 0; L = 1; }
    ex /= L; ey /= L;
    double fwd = (c.x - base.x) * ex + (c.y - base.y) * ey;  // + toward enemy

    // ore under foundation / gap to other buildings
    int ore_under = 0;
    for (int x = a.x; x < a.x + fw; ++x)
        for (int y = a.y; y < a.y + fh; ++y)
            if (w.ore_at(P{x, y})) ++ore_under;
    int gap = 99;
    for (const auto& b : v.buildings) {
        int bw = b.ti ? b.ti->fw : 1, bh = b.ti ? b.ti->fh : 1;
        int sx = std::max({0, b.p.x - (a.x + fw - 1) - 1, a.x - (b.p.x + bw - 1) - 1});
        int sy = std::max({0, b.p.y - (a.y + fh - 1) - 1, a.y - (b.p.y + bh - 1) - 1});
        gap = std::min(gap, std::max(sx, sy));
    }

    switch (role) {
        case B_REFINERY: {
            double best = 1e9;
            for (const P& o : ore) best = std::min(best, dist(c, o));
            if (ore.empty()) best = 0;
            // avoid stacking refineries next to each other
            double near_ref = 0;
            for (const auto& b : v.buildings)
                if (brole(b.type) == B_REFINERY && dist(b.center(), c) < 7) near_ref += 1;
            s += -best * 3.0 - db * 0.4 - near_ref * 4.0 - ore_under * 1.0;
            if (gap == 0) s -= 2;
            break;
        }
        case B_DEFENSE: {
            P spot = defense_spot();
            s += -dist(c, spot) * 2.0 - ore_under * 2.0;
            // spread defenses
            for (const auto& b : v.buildings)
                if (brole(b.type) == B_DEFENSE && dist(b.center(), c) < 4) s -= 6;
            break;
        }
        case B_WARFACTORY:
        case B_BARRACKS:
            s += -db * 1.0 + fwd * 0.25 - ore_under * 3.0;
            if (gap == 0) s -= 8;
            else if (gap == 1) s -= 1;
            break;
        case B_POWER:
            s += -db * 1.0 - fwd * 0.5 - ore_under * 3.0;
            if (gap == 0) s -= 1;
            break;
        default:
            s += -db * 1.0 - fwd * 0.4 - ore_under * 3.0;
            if (gap == 0) s -= 3;
            break;
    }
    return s;
}

inline void Bot::place_buildings() {
    // one placement per category per step
    for (const char* cat : {"building", "defense"}) {
        if (!ob.lane_free(cat)) continue;
        const Act* best = nullptr;
        double bs = -1e18;
        std::vector<P> ore;
        bool ore_ready = false;
        for (const auto& a : v.acts) {
            if (a.kind != "place" || a.cat != cat) continue;
            BRole r = brole(a.type);
            if (r == B_REFINERY && !ore_ready) {
                ore_ready = true;
                // collect known ore cells near base, excluding fields already served by a refinery
                for (int y = std::max(0, base.y - 26); y <= std::min(511, base.y + 26); ++y)
                    for (int x = std::max(0, base.x - 26); x <= std::min(511, base.x + 26); ++x) {
                        P o{x, y};
                        if (!w.ore_at(o)) continue;
                        if (near_gun(o, 3.0)) continue;  // contested: their guns cover it
                        if (w.confirmed_enemy_start() >= 0 && dist(o, enemy_hint) < dist(o, base) - 2) continue;
                        bool served = false;
                        for (const auto& b : v.buildings)
                            if (brole(b.type) == B_REFINERY && dist(b.center(), o) < 6) { served = true; break; }
                        if (!served) ore.push_back(o);
                    }
                if (ore.empty() && w.map_idx >= 0) {
                    const auto& mi = gen::kMaps[w.map_idx];
                    for (int i = 0; i < mi.nfields; ++i) {
                        P o{mi.fields[i].x, mi.fields[i].y};
                        if (dist(o, base) < 30) ore.push_back(o);
                    }
                }
            }
            double s = place_score(a, r, ore);
            if (s <= -1e8) continue;  // would trap units / block a dock
            if (s > bs) { bs = s; best = &a; }
        }
        if (best) ob.add(best->id, "", cat, 950);
        // Track placement shortage (ready item but no usable spot): needs revealed ground around base.
        bool ready = false;
        for (const auto& p : v.prod) if (p.cat == cat && p.state == "ready") ready = true;
        if (std::string(cat) == "building") {
            if (ready && !best) ++place_starved; else if (best || !ready) place_starved = 0;
        }
    }
}

inline std::string Bot::pick_vehicle() {
    auto avail = [&](const char* t) { return produce_act("vehicle", t) != nullptr; };
    int harv = harvester_count();
    for (const auto& p : v.prod) if (p.type == "HARV" || p.type == "CMIN" || p.type == "SMIN") harv += 1 + p.queued;
    int want_h = desired_harvesters();
    bool have_ref = nrole[B_REFINERY] > 0;
    // MCV replacement if construction yard lost
    if (!have_building(B_CONYARD)) {
        bool mcv_exists = false;
        for (const auto& u : v.units) if (u.ti && (u.ti->flags & gen::F_MCV)) mcv_exists = true;
        for (const auto& p : v.prod) if (p.type == "SMCV" || p.type == "AMCV" || p.type == "PCV") mcv_exists = true;
        if (!mcv_exists) {
            for (const char* t : {"SMCV", "AMCV", "PCV"}) if (avail(t)) return t;
        }
    }
    if (have_ref && harv < 1) {
        for (const char* t : {"HARV", "CMIN", "SMIN"}) if (avail(t)) return t;
    }
    int army_n = 0, flak_n = 0, apoc_n = 0;
    for (const auto& u : v.units) {
        if (!is_combat_unit(u) || u.is_infantry()) continue;
        ++army_n;
        if (u.type == "HTK" || u.type == "FV" || u.type == "YTNK") ++flak_n;
        if (u.type == "APOC") ++apoc_n;
    }
    for (const auto& p : v.prod)
        if (p.type == "HTK" || p.type == "FV" || p.type == "YTNK") flak_n += 1 + p.queued;
    bool econ_ok = harv >= want_h;
    // two tanks first, then miners while under target (they pay back within a minute)
    if (!econ_ok && have_ref && army_n >= 2) {
        for (const char* t : {"HARV", "CMIN", "SMIN"}) if (avail(t)) return t;
    }
    // Anti-air sized to the air force actually seen (decaying peak value), capped by army size.
    int flak_want = 0;
    if (w.enemy_air_seen) {
        int by_air = static_cast<int>(w.air_val_peak / 1500.0) + 1;
        flak_want = std::min(by_air, 1 + army_n / 5);
    }
    if (flak_n < flak_want && army_n >= 3) {
        for (const char* t : {"HTK", "FV", "YTNK"}) if (avail(t)) return t;
    }
    if (avail("APOC") && v.credits >= 2200 && apoc_n < 2 + army_n / 4) return "APOC";
    // Tesla tanks shred the infantry-heavy armies the sparring bots field; Rhinos for armour.
    int ttnk_n = 0;
    for (const auto& u : v.units) if (u.type == "TTNK") ++ttnk_n;
    for (const auto& p : v.prod) if (p.type == "TTNK") ttnk_n += 1 + p.queued;
    double inf_share = w.seen_inf / std::max(1.0, w.seen_inf + w.seen_veh);
    double tt_share = 0.25 + 0.4 * inf_share;
    if (avail("TTNK") && ttnk_n < (army_n + 1) * tt_share) return "TTNK";
    for (const char* t : {"HTNK", "MTNK", "LTNK"}) if (avail(t)) return t;
    if (!econ_ok) for (const char* t : {"HARV", "CMIN", "SMIN"}) if (avail(t)) return t;
    return "";
}

inline std::string Bot::pick_infantry() {
    auto avail = [&](const char* t) { return produce_act("infantry", t) != nullptr; };
    // engineers for oil derricks (when map has nearby uncaptured derricks)
    int engs = count_units("SENGINEER") + count_units("ENGINEER") + count_units("YENGINEER");
    int targets = 0;
    if (w.map_idx >= 0) {
        const auto& mi = gen::kMaps[w.map_idx];
        for (int i = 0; i < mi.ntech; ++i) {
            if (std::string(mi.tech[i].type) != "CAOILD") continue;
            P p{mi.tech[i].x, mi.tech[i].y};
            if (dist(p, base) > 42) continue;
            if (enemy_hint.x >= 0 && dist(p, base) + 6 > dist(p, enemy_hint)) continue;  // their side
            if (near_gun(p, 3.0)) continue;
            bool mine = false;
            for (const auto& b : v.buildings) if (b.type == "CAOILD" && cheb(b.p, p) <= 1) mine = true;
            if (!mine) ++targets;
        }
    }
    // a derrick pays 1000 on capture plus ~540 per minute: worth an engineer each
    if (targets > 0 && engs < std::min(targets, 2) && minutes() < 20 && have_building(B_WARFACTORY) && v.credits > 600) {
        for (const char* t : {"SENGINEER", "ENGINEER", "YENGINEER"}) if (avail(t)) return t;
    }
    // scout dog for multi-start maps
    if (w.cand_starts.size() > 1 && w.confirmed_enemy_start() < 0 && count_units("DOG") + count_units("ADOG") < 1 && minutes() < 8) {
        for (const char* t : {"DOG", "ADOG"}) if (avail(t)) return t;
    }
    // anti-air infantry when air threat
    if (w.enemy_air_seen) {
        int nf = count_units("FLAKT");
        for (const auto& p : v.prod) if (p.type == "FLAKT") nf += 1 + p.queued;
        int want_f = std::min(3, static_cast<int>(w.air_val_peak / 2000.0));
        if (nf < want_f && avail("FLAKT")) return "FLAKT";
    }
    // spend surplus on infantry when rich and vehicles are saturated
    if (v.credits > 6000 && minutes() > 3) {
        if (avail("SHK")) return "SHK";
        if (avail("E2")) return "E2";
    }
    return "";
}

inline void Bot::build_units() {
    // Without a refinery there is no income: keep cash for rebuilding one first.
    bool saving = have_building(B_CONYARD) && nrole[B_REFINERY] == 0 && v.credits < 2600 && minutes() > 1.0;
    if (ob.lane_free("vehicle") && have_building(B_WARFACTORY)) {
        int q = queued_count("vehicle");
        int depth = v.credits > 3000 ? 2 : 1;
        if (v.credits > 8000) depth = 3;
        if (q < depth && !saving) {
            std::string t = pick_vehicle();
            if (!t.empty() && (q == 0 || v.credits > 2000)) {
                const Act* a = produce_act("vehicle", t);
                if (a) ob.add(a->id, "", "vehicle", 800);
            }
        }
    }
    if (ob.lane_free("infantry") && have_building(B_BARRACKS) && !saving) {
        int q = queued_count("infantry");
        if (q < 1) {
            std::string t = pick_infantry();
            if (!t.empty()) {
                const Act* a = produce_act("infantry", t);
                if (a) ob.add(a->id, "", "infantry", 700);
            }
        }
    }
}

inline void Bot::repair_buildings() {
    if (v.credits < 300) return;
    for (const auto& a : v.acts) {
        if (a.kind != "repair") continue;
        const Obj* b = my_by_id.count(a.unit) ? my_by_id[a.unit] : nullptr;
        if (!b || b->hp > 75) continue;
        std::string key = b->type + "@" + std::to_string(b->p.x) + "," + std::to_string(b->p.y);
        auto it = repair_toggled.find(key);
        if (it != repair_toggled.end() && v.tick - it->second < 400) continue;
        if (ob.add(a.id, a.unit, "", 300)) repair_toggled[key] = v.tick;
    }
}

// =====================================================================================
// Units
// =====================================================================================
inline bool Bot::valid_target(P to) const {
    // march/attack_march are validated by the engine only against the playable map area
    // (impassable, wooded and shrouded targets are accepted; verified experimentally).
    if (!in_grid(to.x, to.y) || to.x < 1 || to.y < 1) return false;
    if (w.map_idx >= 0) return w.on_map(to, 3);
    if (w.explored(to)) return true;
    for (const auto& [k, b] : w.ebld) if (cheb(to, b.c) <= 2) return true;
    return false;
}

inline void Bot::move_unit(const Obj& u, const std::string& kind, P to, int prio, int refresh) {
    if (!valid_target(to)) return;
    auto& m = um[u.id];
    bool same = m.last_kind == kind && m.last_pos.x >= 0 && dist(m.last_pos, to) <= 2.5;
    if (same && v.tick - m.last_cmd < refresh) return;
    uint32_t need = 0;
    if (kind == "attack_march") need = static_cast<uint32_t>(C_ATTACK_MARCH);
    else if (kind == "march") need = static_cast<uint32_t>(C_MARCH);
    if (need == 0 || !u.has(need)) return;
    if (ob.req_xy(kind, u.id, to, prio)) {
        m.last_cmd = v.tick; m.last_kind = kind; m.last_pos = to; m.last_target.clear();
    }
}

// A vehicle that gets ANY order while still in its factory exit sequence freezes inside the
// factory forever (verified in traces). Leave new units alone until they are out.
inline bool Bot::exiting(const Obj& u) const {
    auto it = um.find(u.id);
    if (it == um.end() || !it->second.spawned_inside) return false;
    long age = v.tick - it->second.born;
    if (age > 45) return false;
    for (const auto& b : v.buildings) {
        Rect r = footprint(b);
        if (u.p.x >= r.x0 && u.p.x <= r.x1 && u.p.y >= r.y0 && u.p.y <= r.y1) return true;
    }
    return age < 2;
}

inline void Bot::units_step() {
    std::vector<const Obj*> combat, engs, hv, sc;
    for (const auto& u : v.units) {
        if (exiting(u)) continue;
        auto& m = um[u.id];
        if (u.ti && (u.ti->flags & gen::F_MCV)) { m.role = R_MCV; continue; }
        if (u.ti && (u.ti->flags & gen::F_HARVESTER)) { m.role = R_HARV; hv.push_back(&u); continue; }
        if (u.ti && (u.ti->flags & gen::F_ENGINEER)) { m.role = R_ENGINEER; engs.push_back(&u); continue; }
        if ((u.type == "DOG" || u.type == "ADOG") && (m.role == R_SCOUT || m.role == R_NONE)) {
            bool have_scout = false;
            for (const auto& [id, mm] : um) if (mm.role == R_SCOUT && id != u.id && my_by_id.count(id)) have_scout = true;
            if (!have_scout && w.cand_starts.size() > 1 && w.confirmed_enemy_start() < 0) { m.role = R_SCOUT; sc.push_back(&u); continue; }
        }
        if (m.role == R_SCOUT) { sc.push_back(&u); continue; }
        if (is_combat_unit(u)) { if (m.role == R_NONE) m.role = R_ARMY; combat.push_back(&u); }
    }
    engineers(engs);
    reveal_base(combat, sc);
    scouts(sc);
    army_step(combat);
    harvesters(hv);
}

// When a finished building has nowhere to go, the ground around the base is probably still
// shrouded (elevated bases reveal an area shifted up-left). Walk one unit around the base.
inline void Bot::reveal_base(std::vector<const Obj*>& combat, std::vector<const Obj*>& sc) {
    static const P kOff[] = {{6, 6}, {9, 2}, {2, 9}, {-4, 9}, {9, -4}, {11, 8}, {8, 11}, {-8, 3}, {3, -8}};
    constexpr int kN = sizeof(kOff) / sizeof(kOff[0]);
    bool want = place_starved >= 4 && base.x >= 0;
    if (!revealer.empty() && !my_by_id.count(revealer)) revealer.clear();
    if (revealer.empty()) {
        if (!want) return;
        const Obj* best = nullptr;
        double bd = 1e9;
        for (const auto* lst : {&sc, &combat})
            for (const Obj* u : *lst) {
                if (um[u->id].group != G_HOME) continue;
                double d = dist(u->p, base);
                if (d < bd) { bd = d; best = u; }
            }
        if (!best) return;
        revealer = best->id;
        reveal_idx = 0;
        reveal_tick = v.tick;
        log("reveal base with " + revealer);
    }
    if (reveal_idx >= kN || (!want && v.tick - reveal_tick > 30 && place_starved == 0 && reveal_idx >= 3)) {
        revealer.clear();
        return;
    }
    const Obj* u = my_by_id[revealer];
    P goal{base.x + kOff[reveal_idx].x, base.y + kOff[reveal_idx].y};
    if (!valid_target(goal) || cheb(u->p, goal) <= 2 || v.tick - reveal_tick > 22) {
        ++reveal_idx;
        reveal_tick = v.tick;
    } else {
        move_unit(*u, "march", goal, 520, 8);
    }
    auto drop = [&](std::vector<const Obj*>& lst) {
        lst.erase(std::remove_if(lst.begin(), lst.end(), [&](const Obj* o) { return o->id == revealer; }), lst.end());
    };
    drop(combat);
    drop(sc);
}

inline void Bot::engineers(std::vector<const Obj*>& engs) {
    std::set<std::string> taken;
    for (const Obj* e : engs) {
        // capture candidate on a neutral oil derrick / tech building
        const Act* cap = nullptr;
        double bd = 1e9;
        auto it = acts_by_unit.find(e->id);
        if (it != acts_by_unit.end()) {
            for (const Act* a : it->second) {
                if (a->kind != "capture") continue;
                const Obj* tgt = nullptr;
                for (const auto& n : v.neutrals) if (n.id == a->target) tgt = &n;
                if (!tgt) for (const auto& n : v.enemies) if (n.id == a->target) tgt = &n;
                if (!tgt) continue;
                if (taken.count(a->target)) continue;
                double d = dist(tgt->p, e->p);
                bool oil = tgt->type == "CAOILD";
                if (!oil && tgt->is_building() && brole(tgt->type) == B_CONYARD) d -= 30;  // juicy
                if (!oil && d > 12) continue;
                if (d < bd) { bd = d; cap = a; }
            }
        }
        if (cap) {
            auto& m = um[e->id];
            if (!(m.last_kind == "capture" && m.last_target == cap->target && v.tick - m.last_cmd < 30)) {
                if (ob.add(cap->id, e->id, "", 600)) { m.last_kind = "capture"; m.last_target = cap->target; m.last_cmd = v.tick; }
            }
            taken.insert(cap->target);
            continue;
        }
        // walk toward nearest uncaptured derrick
        P goal{-1, -1};
        double best = 1e9;
        if (w.map_idx >= 0) {
            const auto& mi = gen::kMaps[w.map_idx];
            for (int i = 0; i < mi.ntech; ++i) {
                if (std::string(mi.tech[i].type) != "CAOILD") continue;
                P p{mi.tech[i].x, mi.tech[i].y};
                bool mine = false;
                for (const auto& b : v.buildings) if (b.type == "CAOILD" && cheb(b.p, p) <= 1) mine = true;
                if (mine) continue;
                bool claimed = false;
                for (const auto& [id, mm] : um) if (id != e->id && mm.role == R_ENGINEER && mm.eng_goal == p && my_by_id.count(id)) claimed = true;
                if (claimed) continue;
                if (dist(p, base) > 44) continue;
                if (enemy_hint.x >= 0 && dist(p, base) + 6 > dist(p, enemy_hint)) continue;
                if (near_gun(p, 3.0)) continue;
                double d = dist(p, e->p);
                if (d < best) { best = d; goal = p; }
            }
        }
        if (goal.x >= 0) {
            um[e->id].eng_goal = goal;
            move_unit(*e, "march", P{goal.x + 1, goal.y + 2}, 550, 40);
        } else if (staging.x >= 0 && dist(e->p, base) > 8) {
            move_unit(*e, "march", base, 200, 80);
        }
    }
}

inline void Bot::scouts(std::vector<const Obj*>& sc) {
    for (const Obj* s : sc) {
        auto& m = um[s->id];
        // next unchecked candidate start, nearest to scout
        int best = -1;
        double bd = 1e9;
        for (size_t i = 0; i < w.cand_starts.size(); ++i) {
            if (w.cand_status[i] != 0) continue;
            double d = dist(w.cand_starts[i], s->p);
            if (d < bd) { bd = d; best = static_cast<int>(i); }
        }
        if (best < 0) { m.role = R_ARMY; continue; }
        move_unit(*s, "march", w.cand_starts[best], 500, 60);
    }
}

inline void Bot::harvesters(std::vector<const Obj*>& hv) {
    // The engine runs the harvest cycle; it happily walks miners into enemy bases. We steer
    // them: every miner gets a field on our side of the map, flees from guns and raiders, and
    // is restarted on ore near its field.
    auto raiders_near = [&](P p, double r) {
        double val = 0;
        for (const auto& e : v.enemies)
            if (!e.is_building() && is_combat_unit(e) && dist(e.p, p) < r) val += obj_value(e);
        return val;
    };
    auto enemy_ground = [&](P p) {
        if (near_gun(p, 3.0)) return true;
        for (const auto& [k, b] : w.ebld)
            if (brole(b.type) != B_WALL && b.type != "CAOILD" && dist(b.c, p) < 12) return true;
        if (w.confirmed_enemy_start() >= 0 && dist(p, enemy_hint) < dist(p, base) - 6) return true;
        return false;
    };
    // Only ore on our side of the map is worth mining: the engine auto-drives miners to whatever
    // ore it likes, including fields under the enemy base, where they die by the dozen.
    // Near-base patches run dry while the match goes on (egypt/dune especially), so the radius
    // grows with time and the scoring below trades distance against remaining ore.
    double safe_r = 34.0 + std::min(36.0, std::max(0.0, (minutes() - 6.0) * 4.0));
    auto safe_cell = [&](P p) {
        double db = dist(p, base);
        if (db > safe_r) return false;
        if (enemy_hint.x >= 0 && dist(p, enemy_hint) < db - 6) return false;
        return !enemy_ground(p);
    };
    // candidate fields (static map data), scored once per step
    struct F { P c; double score; };
    std::vector<F> fields;
    if (w.map_idx >= 0 && base.x >= 0) {
        const auto& mi = gen::kMaps[w.map_idx];
        for (int i = 0; i < mi.nfields; ++i) {
            P c{mi.fields[i].x, mi.fields[i].y};
            if (!safe_cell(c)) continue;
            int sampled = 0;
            int ore = w.ore_near(c, 6, &sampled);
            bool well_sampled = sampled >= mi.fields[i].cells;
            if (sampled > 4 && ore < 3 && well_sampled) continue;  // mined out
            double rich = (sampled > 4 && well_sampled) ? std::min(1.0, ore / 25.0) : 0.65;
            double sc = rich * 12.0 + (mi.fields[i].gems ? 2.0 : 0.0) - dist(c, base) * 0.3 - raiders_near(c, 9) / 300.0;
            fields.push_back({c, sc});
        }
    }
    auto pick_field = [&](P from, P avoid, double mindist) -> P {
        P best{-1, -1};
        double bs = -1e18;
        for (const auto& f : fields) {
            if (avoid.x >= 0 && dist(f.c, avoid) < 8) continue;
            if (dist(f.c, from) < mindist) continue;
            double sc = f.score - dist(f.c, from) * 0.1;
            if (sc > bs) { bs = sc; best = f.c; }
        }
        // some field centers sit off the playable iso-rectangle: pull the target toward
        // base until it is on-map (a march to an off-map cell is dropped by the referee)
        if (best.x >= 0)
            for (int k = 0; k < 24 && !w.on_map(best, 3); ++k)
                best = P{best.x + ((base.x > best.x) ? 1 : (base.x < best.x) ? -1 : 0),
                         best.y + ((base.y > best.y) ? 1 : (base.y < best.y) ? -1 : 0)};
        return best;
    };
    for (const Obj* h : hv) {
        auto& m = um[h->id];
        // never touch a miner that is docked / unloading inside a building
        bool docked = false;
        for (const auto& b : v.buildings) {
            Rect r = footprint(b);
            if (h->p.x >= r.x0 && h->p.x <= r.x1 && h->p.y >= r.y0 && h->p.y <= r.y1) { docked = true; break; }
        }
        if (docked) continue;
        bool hurt = v.tick - m.hurt_tick < 3;
        double raid = raiders_near(h->p, 7);
        bool covered = near_gun(h->p, 1.5);
        bool loaded = h->cargo >= 30;  // nearly full: it is heading home anyway
        bool bad_spot = covered || !safe_cell(h->p);
        // (a) flee / relocate
        if ((!loaded || covered) && (bad_spot || (hurt && raid > 0) || raid >= 1500) && v.tick - m.harv_flee_tick > 12) {
            P f = pick_field(h->p, bad_spot ? P{-1, -1} : h->p, 0.0);
            if (f.x < 0 && bad_spot) f = base;  // nothing safe left to mine: wait at home
            if (f.x >= 0 && dist(f, h->p) > 5) {
                move_unit(*h, "march", f, 600, 0);
                if (m.last_cmd == v.tick && m.last_kind == "march") { m.harv_goal = f; m.harv_flee_tick = v.tick; }
                continue;
            }
        }
        // (b) restart on ore near the assigned field when arrived, idle or stalled
        bool arrived = m.harv_goal.x >= 0 && dist(h->p, m.harv_goal) < 6;
        bool idle = v.tick - m.moved_tick >= 20 && v.tick - m.last_cmd >= 20;
        bool stalled = m.harv_goal.x >= 0 && v.tick - m.moved_tick >= 4 && v.tick - m.last_cmd >= 6;
        if (!arrived && !idle && !stalled) continue;
        auto it = acts_by_unit.find(h->id);
        P pref = m.harv_goal.x >= 0 ? m.harv_goal : base;
        const Act* best = nullptr;
        double bd = 1e9;
        if (it != acts_by_unit.end())
            for (const Act* a : it->second) {
                if (a->kind != "harvest") continue;
                P ap{a->x, a->y};
                if (!safe_cell(ap)) continue;
                double d = dist(ap, pref);
                if (d < bd) { bd = d; best = a; }
            }
        if (best && ob.add(best->id, h->id, "", 250)) {
            m.last_cmd = v.tick; m.last_kind = "harvest";
            if (arrived || stalled) m.harv_goal = P{-1, -1};
        } else if (!best && (idle || arrived || stalled) && h->cargo < 30 && v.tick - m.harv_flee_tick > 30) {
            // no usable ore in reach: walk to the best field
            P f = pick_field(h->p, (arrived || stalled) ? h->p : P{-1, -1}, 6.0);
            if (f.x >= 0) {
                move_unit(*h, "march", f, 240, 0);
                if (m.last_cmd == v.tick && m.last_kind == "march") { m.harv_goal = f; m.harv_flee_tick = v.tick; }
            }
        }
    }
}

inline P Bot::choose_attack_target(P from) const {
    // Prefer known enemy buildings: score by importance and distance.
    P best{-1, -1};
    double bs = -1e18;
    std::vector<std::pair<P, double>> defs;  // guarded spots are worth less
    for (const auto& [k, b] : w.ebld)
        if (brole(b.type) == B_DEFENSE && b.ti && std::max(b.ti->gdps[5], b.ti->gdps[0]) > 0.1)
            defs.push_back({b.c, static_cast<double>(b.ti->cost)});
    for (const auto& [k, b] : w.ebld) {
        BRole r = brole(b.type);
        double imp = 1.0;
        switch (r) {
            case B_CONYARD: imp = 3.0; break;
            case B_WARFACTORY: imp = 2.6; break;
            case B_BARRACKS: imp = 1.6; break;
            case B_REFINERY: imp = 2.4; break;
            case B_POWER: imp = 1.6; break;
            case B_DEFENSE: imp = 1.0; break;
            case B_WALL: imp = 0.05; break;
            default: imp = 1.0;
        }
        if (b.type == "CAOILD") imp = 0.8;
        double d = dist(b.c, from);
        double guard = 0;
        for (const auto& [dp, dv] : defs) if (dist(dp, b.c) < 9 && dp != b.c) guard += dv;
        double s = imp * 10.0 - d * 0.35 - guard / 400.0;
        if (s > bs) { bs = s; best = b.c; }
    }
    if (best.x >= 0) return best;
    // unknown: candidate starts not yet checked, nearest first
    double bd = 1e18;
    for (size_t i = 0; i < w.cand_starts.size(); ++i) {
        if (w.cand_status[i] == 1) continue;
        double d = dist(w.cand_starts[i], from);
        if (d < bd) { bd = d; best = w.cand_starts[i]; }
    }
    if (best.x >= 0) return best;
    // explore: ore fields / waypoints least recently seen
    if (w.map_idx >= 0) {
        const auto& mi = gen::kMaps[w.map_idx];
        long oldest = 1L << 40;
        auto consider = [&](P p) {
            if (!in_grid(p.x, p.y)) return;
            long st = w.seen_tick[cell_index(p.x, p.y)];
            double d = dist(p, from);
            long key = st * 100 + static_cast<long>(d);
            if (key < oldest) { oldest = key; best = p; }
        };
        for (int i = 0; i < mi.nstarts; ++i) consider(P{mi.starts[i].x, mi.starts[i].y});
        for (int i = 0; i < mi.nfields; ++i) consider(P{mi.fields[i].x, mi.fields[i].y});
        for (int i = 0; i < mi.nwps; ++i) consider(P{mi.wps[i].x, mi.wps[i].y});
        if (best.x >= 0) return best;
    }
    // unknown map: explored passable frontier cell (next to unexplored), far and stale
    double bsc = -1e18;
    for (int y = std::max(1, w.miny); y <= std::min(510, w.maxy); y += 2)
        for (int x = std::max(1, w.minx); x <= std::min(510, w.maxx); x += 2) {
            P p{x, y};
            if (!w.passable_known(p)) continue;
            bool frontier = !w.explored(P{x + 1, y}) || !w.explored(P{x - 1, y}) || !w.explored(P{x, y + 1}) ||
                            !w.explored(P{x, y - 1});
            if (!frontier) continue;
            double sc = dist(p, base) * 0.5 - dist(p, from) * 0.3 - (v.tick - w.seen_tick[cell_index(x, y)] < 200 ? 50 : 0);
            if (sc > bsc) { bsc = sc; best = p; }
        }
    if (best.x < 0 && w.explored(v.rally)) best = v.rally;
    return best;
}

// Focus-fire micro using attack candidates. Returns number of orders issued.
// True when an enemy is within weapon reach of the unit: issuing a move order then would cancel
// its fire and march it through the enemy. (Attack candidates are range-unlimited, so they
// say nothing about engagement.)
inline bool Bot::engaged(const Obj* u) const {
    if (!u || !u->ti) return false;
    double r = std::max(5.5, static_cast<double>(u->ti->grange) + 1.0);
    for (const auto& e : v.enemies) {
        if (e.owner.empty() || (e.is_building() && brole(e.type) != B_DEFENSE)) continue;
        if (!e.is_building() && !is_combat_unit(e)) continue;
        if (dist(e.p, u->p) <= r) return true;
    }
    return false;
}

inline int Bot::micro(const std::vector<const Obj*>& group, double radius_extra,
                      const std::function<bool(const Obj&)>& allow) {
    if (group.empty() || v.enemies.empty()) return 0;
    // relevant enemies: within reach of some unit
    struct Tgt { const Obj* e; double score; double need; double got; };
    std::vector<Tgt> tg;
    for (const auto& e : v.enemies) {
        if (e.type == "CAOILD" && e.owner.empty()) continue;
        if (allow && !allow(e)) continue;
        double best_d = 1e9;
        for (const Obj* u : group) best_d = std::min(best_d, dist(u->p, e.p));
        double reach = 6.0 + radius_extra;
        if (best_d > reach + (e.is_building() ? 2.0 : 0.0)) continue;
        double threat = 0;
        if (e.ti) {
            threat = std::max<double>(e.ti->gdps[5], e.ti->gdps[0] * 0.5);
            if (e.ti->flags & (gen::F_HARVESTER)) threat = 0.3;
        } else threat = 0.5;
        double hp = std::max(30.0, e.cur_hp());
        double sc = (threat + 0.15) / hp * 1000.0;
        if (e.is_building()) {
            BRole r = brole(e.type);
            sc = (r == B_DEFENSE ? (threat + 0.2) / hp * 1000.0 : 0.25 / hp * 1000.0);
            if (r == B_WALL) sc *= 0.05;
        }
        if (e.ti && (e.ti->flags & gen::F_HARVESTER)) sc *= 1.5;  // economic damage
        if (e.ti && (e.ti->flags & gen::F_MCV)) sc *= 3.0;
        tg.push_back({&e, sc, e.cur_hp() * 1.25 + 20, 0});
    }
    if (tg.empty()) return 0;
    std::sort(tg.begin(), tg.end(), [](const Tgt& a, const Tgt& b) { return a.score > b.score; });
    std::unordered_set<std::string> in_group;
    for (const Obj* u : group) in_group.insert(u->id);
    int issued = 0;
    std::unordered_set<std::string> assigned;
    for (auto& t : tg) {
        auto it = attack_by_target.find(t.e->id);
        if (it == attack_by_target.end()) continue;
        // candidates sorted by distance to target
        std::vector<std::pair<double, const Act*>> cands;
        for (const Act* a : it->second) {
            if (!in_group.count(a->unit) || assigned.count(a->unit)) continue;
            const Obj* u = my_by_id.count(a->unit) ? my_by_id[a->unit] : nullptr;
            if (!u) continue;
            double dps = dps_vs(u->ti, t.e->ti);
            if (dps < 0.02) continue;
            double rng = u->ti ? std::max(u->ti->grange, 1.5f) : 5.0;
            double d = dist(u->p, t.e->p);
            if (d > rng + 4.0 + (t.e->is_building() ? 2.0 : 0.0)) continue;
            cands.push_back({d, a});
        }
        std::sort(cands.begin(), cands.end(), [](const auto& x, const auto& y) { return x.first < y.first; });
        for (auto& [d, a] : cands) {
            if (t.got >= t.need) break;
            const Obj* u = my_by_id[a->unit];
            auto& m = um[u->id];
            double dps = dps_vs(u->ti, t.e->ti);
            t.got += dps * 90.0;  // damage over ~2 seconds
            assigned.insert(u->id);
            if (m.last_kind == "attack" && m.last_target == t.e->id && v.tick - m.last_cmd < 6) continue;  // keep firing
            if (ob.add(a->id, u->id, "", 400)) {
                m.last_kind = "attack"; m.last_target = t.e->id; m.last_cmd = v.tick; m.last_pos = t.e->p;
                ++issued;
            }
        }
    }
    return issued;
}

inline void Bot::army_step(std::vector<const Obj*>& combat) {
    P ebase = enemy_hint;
    // our side of the map: closer to our base than to the enemy's
    auto in_our_land = [&](P p) {
        double db = dist(p, base);
        if (db < 12) return true;
        if (ebase.x < 0) return db < 30;
        return db + 4 < dist(p, ebase) && db < 42;
    };
    // ---- base threat detection (only on our side; never chase under enemy guns)
    std::vector<const Obj*> threats;
    std::unordered_set<std::string> gun_threats;  // enemy guns whose reach covers our buildings
    double threat_val = 0;
    P tc{0, 0};
    for (const auto& e : v.enemies) {
        if (e.is_building()) {
            if (brole(e.type) != B_DEFENSE || !e.ti || std::max(e.ti->gdps[5], e.ti->gdps[0]) <= 0.1) continue;
            double r = std::max(5.0, static_cast<double>(e.ti->grange));
            bool covers = false;
            for (const auto& b : v.buildings)
                if (b.type != "CAOILD" && brole(b.type) != B_WALL && dist(b.center(), e.center()) < r + 1.5) { covers = true; break; }
            if (!covers) continue;
            threats.push_back(&e);
            gun_threats.insert(e.id);
            threat_val += obj_value(e) * 1.3;
            tc.x += e.p.x; tc.y += e.p.y;
            continue;
        }
        bool eng = e.ti && (e.ti->flags & gen::F_ENGINEER);
        if (!is_combat_unit(e) && !eng) continue;
        double dcore = 1e9;
        for (const auto& b : v.buildings) {
            if (b.type == "CAOILD" || brole(b.type) == B_WALL) continue;
            dcore = std::min(dcore, dist(b.center(), e.p));
        }
        bool near_harv = false;
        for (const auto& u : v.units)
            if (u.ti && (u.ti->flags & gen::F_HARVESTER) && dist(u.p, e.p) < 8) { near_harv = true; break; }
        bool ours = in_our_land(e.p);
        bool hit = dcore < 9 || (dcore < 15 && ours) || (near_harv && ours);
        if (!hit) continue;
        if (dcore >= 9 && near_gun(e.p, 2.0)) continue;
        threats.push_back(&e);
        threat_val += obj_value(e);
        tc.x += e.p.x; tc.y += e.p.y;
    }
    if (!threats.empty()) {
        tc.x /= static_cast<int>(threats.size()); tc.y /= static_cast<int>(threats.size());
        w.last_base_threat_tick = v.tick;
    }

    // ---- groups
    std::vector<const Obj*> home, field, joining;
    double home_val = 0, field_val = 0, join_val = 0;
    for (const Obj* u : combat) {
        auto& m = um[u->id];
        if (m.group == G_FIELD) { field.push_back(u); field_val += fight_value(*u); }
        else if (m.group == G_JOIN) { joining.push_back(u); join_val += fight_value(*u); }
        else { home.push_back(u); home_val += fight_value(*u); }
    }
    auto median_pos = [](const std::vector<const Obj*>& g) {
        std::vector<int> xs, ys;
        for (const Obj* u : g) { xs.push_back(u->p.x); ys.push_back(u->p.y); }
        std::nth_element(xs.begin(), xs.begin() + xs.size() / 2, xs.end());
        std::nth_element(ys.begin(), ys.begin() + ys.size() / 2, ys.end());
        return P{xs[xs.size() / 2], ys[ys.size() / 2]};
    };
    auto to_home = [&](std::vector<const Obj*>& g, double& gv) {
        for (const Obj* u : g) um[u->id].group = G_HOME;
        home.insert(home.end(), g.begin(), g.end());
        home_val += gv;
        g.clear(); gv = 0;
    };

    // ---- field army: retreat check (count enemy units and static defenses near the army)
    P fc{-1, -1};
    if (!field.empty()) {
        fc = median_pos(field);
        double local_enemy = 0;
        for (const auto& e : v.enemies) {
            if (dist(e.p, fc) > 12) continue;
            if (e.is_building()) {
                if (brole(e.type) == B_DEFENSE && e.ti && std::max(e.ti->gdps[5], e.ti->gdps[0]) > 0.1)
                    local_enemy += obj_value(e) * 1.5;
                continue;
            }
            if (is_combat_unit(e)) local_enemy += obj_value(e);
        }
        double near_join = 0;
        for (const Obj* u : joining) if (dist(u->p, fc) < 14) near_join += fight_value(*u);
        // Fresh waves need a grace period: within 60 ticks of launch the army hasn't
        // started trading yet; use a looser threshold so we don't panic-retreat on first contact.
        double retreat_ratio = (v.tick - army.since < 60) ? 0.35 : 0.75;
        bool losing = field_val + near_join < retreat_ratio * local_enemy && local_enemy > 1200;
        bool depleted = field_val < 0.3 * army.launch_value && field_val < 2500;
        if (losing || depleted) {
            log("retreat: field=" + std::to_string(static_cast<int>(field_val)) + " enemy=" +
                std::to_string(static_cast<int>(local_enemy)));
            to_home(field, field_val);
            to_home(joining, join_val);
            army.mode = 0; army.last_retreat = v.tick;
            fc = P{-1, -1};
        }
    }
    // joining units merge when they reach the army; fall back home if the army is gone
    if (field.empty() && !joining.empty()) to_home(joining, join_val);
    for (size_t i = 0; i < joining.size();) {
        if (fc.x >= 0 && dist(joining[i]->p, fc) < 9) {
            um[joining[i]->id].group = G_FIELD;
            field.push_back(joining[i]);
            field_val += fight_value(*joining[i]);
            join_val -= fight_value(*joining[i]);
            joining.erase(joining.begin() + static_cast<long>(i));
        } else {
            ++i;
        }
    }

    // ---- launch decision
    double mins = minutes();
    double enemy_est = std::max(w.enemy_army_value(v.tick), w.army_val_peak * 0.8);
    double threshold = std::clamp(3500.0 + mins * 400.0, 3500.0, 12000.0);
    // known static defenses around the likely first target raise the bar (capped: turtles must
    // still be attacked eventually)
    double def_near_tgt = 0;
    {
        P t0 = choose_attack_target(staging.x >= 0 ? staging : base);
        if (t0.x >= 0)
            for (const auto& [k, b] : w.ebld)
                if (brole(b.type) == B_DEFENSE && b.ti && std::max(b.ti->gdps[5], b.ti->gdps[0]) > 0.1 &&
                    dist(b.c, t0) < 12)
                    def_near_tgt += b.ti->cost;
    }
    // Attack only with a clear edge over the remembered enemy army plus the guns at the target
    // (enemy units hidden in the shroud are remembered, so this is a fair lower bound).
    double need = enemy_est * 1.35 + std::min(def_near_tgt * 1.75, 9000.0);
    if (v.credits > 8000) need *= 0.85;  // losses are cheap to replace
    threshold = std::max(threshold, need);
    // very late: accept parity rather than idling into a draw, but never a clear disadvantage
    // ore-starved maps freeze both armies; then any clear edge is worth pressing
    if (mins > 14) threshold = std::min(threshold, std::max(4000.0, enemy_est * 1.15 + std::min(def_near_tgt, 6000.0)));
    if (mins > 20) threshold = std::min(threshold, std::max(3500.0, enemy_est * 1.0 + std::min(def_near_tgt, 5000.0)));
    if (mins > 25) threshold = std::min(threshold, std::max(3000.0, enemy_est * 0.9 + std::min(def_near_tgt, 4500.0)));
    if (mins > 30) threshold = std::min(threshold, std::max(3000.0, enemy_est * 0.8 + std::min(def_near_tgt, 4000.0)));
    // last resort: a big idle army must not simply run out the clock
    if (mins > 26 && home_val > 12000) threshold = std::min(threshold, home_val);
    bool base_threat = threat_val > 0;
    bool can_launch = !base_threat || threat_val < home_val * 0.25;
    // Never open with the starting army: the enemy's identical starting army defends at home.
    bool too_early = mins < 3.0;
    // The first wave meets an unscouted base (pillboxes, cannons, the whole starting army); a
    // thin early wave dies and invites the counter-push that loses the game.
    if (army.waves == 0 && mins < 6.0 && !guns.empty()) threshold = std::max(threshold, 7000.0);
    if (field.empty() && can_launch && !too_early && home_val >= threshold && v.tick - army.last_retreat > 45) {
        for (const Obj* u : home) um[u->id].group = G_FIELD;
        field = home; field_val = home_val;
        home.clear(); home_val = 0;
        army.mode = 1; army.since = v.tick; army.launch_value = field_val; army.waves++;
        fc = median_pos(field);
        // fresh wave: reset the progress watchdog so it is not judged against the stalled
        // position of the wave that just retreated
        army.prog_target = P{-1, -1}; army.prog_best = 0; army.prog_tick = v.tick; army.push_until = 0;
        log("launch wave " + std::to_string(army.waves) + " value=" + std::to_string(static_cast<int>(field_val)) +
            " enemy_est=" + std::to_string(static_cast<int>(enemy_est)));
    } else if (!field.empty() && can_launch && home_val >= std::max(2500.0, threshold * 0.3)) {
        // reinforcements travel as a group to the army, merging on arrival
        for (const Obj* u : home) um[u->id].group = G_JOIN;
        joining.insert(joining.end(), home.begin(), home.end());
        join_val += home_val;
        army.launch_value = std::max(army.launch_value, field_val + join_val);
        home.clear(); home_val = 0;
    }

    // ---- recall field for a serious base threat (hysteresis against launch/recall flip-flop)
    if (base_threat && !field.empty() && field_val > 0) {
        bool serious = threat_val >= 1500 || (threat_val >= 800 && home_val < 300);
        bool fresh = v.tick - army.since < 25;
        if (serious && threat_val > home_val * 1.2 && (!fresh || threat_val >= 3000)) {
            double fd = dist(fc, base);
            if (fd < 45 || threat_val > field_val * 0.5) {
                log("recall field for base defense, threat=" + std::to_string(static_cast<int>(threat_val)));
                to_home(field, field_val);
                to_home(joining, join_val);
                army.mode = 0; army.last_retreat = v.tick;
            }
        }
    }

    // ---- home group: defend our side only
    // Home units that drifted into enemy gun cover pull straight back (unless the gun itself is
    // shelling our buildings, which the threat logic handles).
    if (!home.empty() && gun_threats.empty()) {
        for (const Obj* u : home)
            if (near_gun(u->p, 1.0) && ob.actor_free(u->id)) move_unit(*u, "march", base, 380, 6);
    }
    if (!home.empty()) {
        auto allow_home = [&](const Obj& e) {
            if (e.is_building()) return gun_threats.count(e.id) > 0 || (dist(e.p, base) < 14 && !near_gun(e.p, 1.0));
            return in_our_land(e.p) && !near_gun(e.p, 1.0);
        };
        if (base_threat) {
            double def_val = 0;
            for (const auto& b : v.buildings)
                if (brole(b.type) == B_DEFENSE && dist(b.center(), tc) < 10) def_val += b.cost();
            // Fight with local superiority only, unless buildings are under direct attack.
            double tdcore = 1e9;
            for (const Obj* e : threats)
                for (const auto& b : v.buildings)
                    if (b.type != "CAOILD") tdcore = std::min(tdcore, dist(b.center(), e->p));
            bool engage = home_val >= 1.2 * threat_val ||
                          (tdcore < 9 && home_val + def_val * 0.8 >= 0.9 * threat_val) ||
                          (tdcore < 5 && home_val + def_val >= 0.5 * threat_val);
            bool hold = !engage;
            // holding: only shoot what comes into reach of our core, never walk out to it
            auto allow_hold = [&](const Obj& e) {
                if (!allow_home(e)) return false;
                for (const auto& b : v.buildings)
                    if (b.type != "CAOILD" && brole(b.type) != B_WALL && dist(b.center(), e.p) < 6) return true;
                return false;
            };
            if (hold) micro(home, 0.0, allow_hold);
            else micro(home, 5.0, allow_home);
            for (const Obj* u : home) {
                if (!ob.actor_free(u->id)) continue;
                if (hold) {
                    // regroup at the core when the threat is at our buildings, else at the staging point
                    P rp = (tdcore < 14 || staging.x < 0) ? base : staging;
                    if (dist(u->p, rp) > 5) move_unit(*u, "attack_march", rp, 350, 10);
                    continue;
                }
                const Obj* nt = nullptr;
                double bd = 1e9;
                for (const Obj* e : threats) {
                    if (dps_vs(u->ti, e->ti) < 0.02) continue;
                    // never chase into their gun cover (a gun covering our buildings is fair game)
                    if (!gun_threats.count(e->id) && near_gun(e->p, 1.5)) continue;
                    double d = dist(e->p, u->p);
                    if (d < bd) { bd = d; nt = e; }
                }
                if (!nt) {
                    P rp = staging.x >= 0 ? staging : base;
                    if (dist(u->p, rp) > 5 && !engaged(u)) move_unit(*u, "attack_march", rp, 340, 10);
                    continue;
                }
                if (dist(u->p, base) > 24 && dist(nt->p, base) > 18) {  // leash
                    if (staging.x >= 0) move_unit(*u, "attack_march", staging, 340, 10);
                    continue;
                }
                move_unit(*u, "attack_march", nt->p, 350, 8);
            }
        } else {
            micro(home, 2.0, allow_home);
            for (const Obj* u : home) {
                if (!ob.actor_free(u->id)) continue;
                if (staging.x < 0) continue;
                if (dist(u->p, staging) > 5) move_unit(*u, "attack_march", staging, 150, 40);
            }
        }
    }

    // ---- reinforcements: travel together to the army
    if (!joining.empty() && fc.x >= 0) {
        micro(joining, 2.0);
        for (const Obj* u : joining) {
            if (!ob.actor_free(u->id)) continue;
            auto& m = um[u->id];
            if (m.last_kind == "attack" && v.tick - m.last_cmd < 4 && en_by_id.count(m.last_target)) continue;
            move_unit(*u, "attack_march", fc, 300, 12);
        }
    }

    // ---- field army behaviour
    if (!field.empty()) {
        fc = median_pos(field);
        if (army.target.x < 0 || v.tick - army.target_tick > 8) {
            P t = choose_attack_target(fc);
            if (t != army.target) army.target = t;
            army.target_tick = v.tick;
        }
        micro(field, 3.0);
        double spread = 0;
        for (const Obj* u : field) spread = std::max(spread, dist(u->p, fc));
        P goal = army.target;
        if (goal.x < 0) goal = staging;
        double dt = dist(fc, goal);
        if (goal.x < 0 || army.prog_target.x < 0 || dist(goal, army.prog_target) > 6) {
            army.prog_target = goal; army.prog_best = dt; army.prog_tick = v.tick;
        } else if (dt < army.prog_best - 3) {
            army.prog_best = dt; army.prog_tick = v.tick;
        } else if (v.tick - army.prog_tick > 120 && dt > 8) {
            army.push_until = v.tick + 250;
            army.prog_best = dt; army.prog_tick = v.tick;
            log("army stalled, pushing to (" + std::to_string(goal.x) + "," + std::to_string(goal.y) + ")");
        }
        bool pushing = v.tick < army.push_until;
        bool regroup = !pushing && spread > 12 && field.size() >= 3 && dt > 15;
        if (regroup) {
            double k = std::min(4.0, dt);
            goal = P{static_cast<int>(fc.x + (goal.x - fc.x) / std::max(1.0, dt) * k),
                     static_cast<int>(fc.y + (goal.y - fc.y) / std::max(1.0, dt) * k)};
        }
        for (const Obj* u : field) {
            if (!ob.actor_free(u->id)) continue;
            auto& m = um[u->id];
            if (m.last_kind == "attack" && v.tick - m.last_cmd < 4 && en_by_id.count(m.last_target)) continue;
            if (!pushing && engaged(u)) continue;  // during a push, keep advancing even under fire
            // cohesion: units running ahead of the pack wait for it (no strung-out arrival)
            if (!pushing && !regroup && field.size() >= 4 && dist(u->p, goal) < dt - 6 && dist(u->p, fc) > 5) {
                move_unit(*u, "attack_march", fc, 300, 6);
                continue;
            }
            move_unit(*u, "attack_march", goal, 300, regroup ? 6 : 15);
        }
        if (dt < 5 && w.ebld.empty()) army.target_tick = -1000;
    }
}

// =====================================================================================
// Superweapons (only present when the match enables them). Targets must be explored cells.
// =====================================================================================
inline P Bot::nuke_target() const {
    // candidate centres: known enemy buildings and visible enemy units
    std::vector<P> cands;
    for (const auto& [k, b] : w.ebld) cands.push_back(b.c);
    for (const auto& e : v.enemies) if (!e.is_building() && is_combat_unit(e)) cands.push_back(e.p);
    P best{-1, -1};
    double bs = 0;
    for (const P& c : cands) {
        if (!w.explored(c) || !w.on_map(c, 1)) continue;
        if (dist(c, base) < 12) continue;  // never near our own base
        bool own_near = false;
        for (const auto& u : v.units) if (dist(u.p, c) < 5) { own_near = true; break; }
        if (own_near) continue;
        double val = 0;
        for (const auto& [k, b] : w.ebld) {
            double d = dist(b.c, c);
            if (d > 6) continue;
            double f = d <= 2 ? 1.0 : d <= 4 ? 0.6 : 0.25;
            double wgt = 1.0;
            switch (brole(b.type)) {
                case B_CONYARD: wgt = 3.0; break;
                case B_SUPER: wgt = 3.0; break;
                case B_WARFACTORY: wgt = 2.0; break;
                case B_REFINERY: wgt = 1.5; break;
                case B_POWER: wgt = 1.3; break;
                case B_WALL: wgt = 0.05; break;
                default: wgt = 1.0;
            }
            if (b.type == "CAOILD") wgt = 0.3;
            val += f * wgt * (b.ti ? b.ti->cost : 800);
        }
        for (const auto& e : v.enemies) {
            if (e.is_building()) continue;
            double d = dist(e.p, c);
            if (d > 5) continue;
            val += (d <= 3 ? 0.8 : 0.4) * obj_value(e);
        }
        if (val > bs) { bs = val; best = c; }
    }
    return bs >= 2500 ? best : P{-1, -1};
}

inline void Bot::superweapons_step() {
    if (v.sws.empty() || ob.sw_used) return;
    for (const auto& [type, mode] : v.sws) {
        if (type != "NukeSpecial" && type != "LightningStormSpecial") continue;
        if (mode != "cell") continue;
        P t = nuke_target();
        if (t.x < 0) continue;
        if (ob.req_xy("superweapon", type, t, 990)) {
            ob.sw_used = true;
            log("fire " + type + " at " + std::to_string(t.x) + "," + std::to_string(t.y));
        }
        break;
    }
}

}  // namespace rh
