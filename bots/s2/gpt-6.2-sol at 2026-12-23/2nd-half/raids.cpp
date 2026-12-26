#include "bot.hpp"

namespace bot {
namespace {

double c4_value(Str type) {
    if (one_of(type, {"GACNST", "NACNST", "YACNST"})) return 110.;
    if (one_of(type, {"GAWEAP", "NAWEAP", "YAWEAP", "GAYARD", "NAYARD", "YAYARD"})) return 100.;
    if (one_of(type, {"GAREFN", "NAREFN", "YAREFN", "CAOILD"})) return 85.;
    if (is_armed_building(type)) return 48.;
    if (type.starts_with("CA")) return 1.;
    return 54.;
}

Pos inferred_opposite(const Ctx& c, const Nav& n) {
    if (c.enemyBase.valid()) return c.enemyBase;
    const Pos ct = n.center();
    if (!ct.valid() || !c.home.valid()) return c.rally;
    Pos q = blend(c.home, ct, 195);
    if (c.mode == Mode::Battle) {
        const int dx = std::abs(c.home.x - ct.x), dy = std::abs(c.home.y - ct.y);
        if (dx > 2 * dy) q.y = blend(c.home, ct, 12).y;
        if (dy > 2 * dx) q.x = blend(c.home, ct, 12).x;
    }
    return q.valid() && n.interior(q) ? q : ct;
}

void recon_opening(const Ctx& c, const Nav& n, Book& b) {
    if (c.frame < 750 || c.frame >= 5900 || c.enemyNear >= 1.6) return;
    if (c.enemyBase.valid() || std::count_if(c.enemies.begin(), c.enemies.end(), [](const Obj& e) {
            return is_combat(e) && !is_air(e) && !is_ship(e);
        }) >= 8) return;
    const Obj* u = nullptr;
    for (const auto& d : c.units)
        if (d.type == "ADOG" && d.has("march") && d.hp >= 60 && (!u || d2(c.home, d.p) > d2(c.home,u->p))) u = &d;
    if (!u) return;
    for (const auto& e : c.enemies)
        if (d2(e.p, u->p) <= 25 && is_combat(e)) return;

    struct ReconMemo { int tick=-1, last=-1000, tries=0; Pos from, task; };
    static ReconMemo sc;
    if (c.tick <= sc.tick) sc = ReconMemo{};
    sc.tick = c.tick;
    if ((u->moving && sc.task.valid() && c.frame - sc.last < 200) || c.frame - sc.last < 80) {
        b.keep(*u, 840);
        return;
    }
    const Pos goal = inferred_opposite(c,n);
    Pos wp = n.waypoint(u->p, goal, Move::Foot, 17);
    if (!wp.valid() || wp == u->p || (sc.from == u->p && sc.task == wp)) {
        wp = n.scout(u->p,Move::Foot,goal,13 + sc.tries++ * 41);
    }
    if (wp.valid() && cheb(wp,u->p) >= 2 && n.route(u->p,wp,Move::Foot) >= 0) {
        b.march(*u,wp,false,862);
        sc.last = c.frame;
        sc.from = u->p;
        sc.task = wp;
    }
}

void chrono_raid(const Ctx& c, const Nav& n, Book& b) {
    if (c.mode != Mode::Wealth || c.count("CLEG") == 0) return;
    struct JumpMemo { int tick=-1, frame=-1000; Pos goal; };
    static JumpMemo memo;
    if (c.tick <= memo.tick) memo = JumpMemo{};
    memo.tick = c.tick;
    const Obj* leg = nullptr;
    for (const auto& u : c.units)
        if (u.type == "CLEG" && u.hp >= 20) { leg = &u; break; }
    if (!leg) return;
    if (leg->j && (*leg->j)["targetInRange"].boolean() && c.enemy((*leg->j)["target"].string())) {
        b.keep(*leg, 975);
        return;
    }
    const Value* attack = nullptr;
    double top = -1e9;
    for (const auto& a : c.v["actions"].array()) {
        if (a["kind"].string() != "attack" || a["unit"].string() != leg->id) continue;
        const auto* e = c.enemy(a["target"].string());
        if (!e || is_air(*e) || d2(e->p, leg->p) > 27) continue;
        const double score = (is_building(*e) ? c4_value(e->type) : is_combat(*e) ? 86. : 25.) - dist(leg->p,e->p);
        if (score > top) { top = score; attack = &a; }
    }
    if (attack) {
        if (c.frame - memo.frame >= 100) { b.add(*attack, 967); memo.frame = c.frame; }
        else b.keep(*leg, 967);
        return;
    }
    if (c.frame - memo.frame < (leg->moving ? 530 : 185)) { b.keep(*leg, 953); return; }
    Pos goal;
    top = -1e9;
    int tried = 0;
    const bool knownBase = c.enemyBase.valid();
    for (const auto& e : c.enemies) {
        if (!is_building(e) || e.type.starts_with("CA") || ++tried > 32) continue;
        if (!knownBase && !n.sampled(e.p)) continue;
        for (int dy=-4; dy<=4; ++dy) for (int dx=-4; dx<=4; ++dx) {
            const int r2 = dx*dx + dy*dy;
            if (r2 < 10 || r2 > 24) continue;
            const Pos q{e.p.x+dx,e.p.y+dy};
            if (!n.visible(q) || !n.goal_ok(q) || !n.traversable(q,Move::Foot) || n.blocked(q) || q == leg->p) continue;
            if (q == memo.goal && c.frame - memo.frame < 780) continue;
            double cover = 0.;
            for (const auto& f : c.enemies) {
                if (&f == &e || !is_combat(f) || is_ship(f)) continue;
                const double dd = dist(q,f.p);
                if (dd < (f.type == "GTGCAN" ? 15. : 7.5)) cover += is_building(f) ? 2.6 : strength(f) + 0.35;
            }
            const double score = c4_value(e.type) - cover * 61. - dist(leg->p,q)*0.24 - (is_armed_building(e.type) ? 28. : 0.);
            if (score > top) { top = score; goal = q; }
        }
    }
    if (goal.valid() && top > 5.) {
        b.march(*leg,goal,false,949);
        memo.goal = goal;
        memo.frame = c.frame;
    }
}

void airfield_raid(const Ctx& c, const Nav& n, Book& b) {
    if (c.mode != Mode::Battle || c.frame < 4550 || c.frame > 15500) return;
    int armor = 0, close = 0, air = 0;
    for (const auto& e : c.enemies) {
        if (one_of(e.type, {"BEAG", "ORCA", "JUMPJET"})) ++air;
        if (!is_combat(e) || is_air(e) || is_ship(e) || is_building(e)) continue;
        if (cheb(e.p,c.home) <= 20) ++close;
        if (e.category == "vehicle") ++armor;
    }
    if (close >= 2 || armor >= 4 || (air == 0 && c.enemyCountry != "Alliance" && c.enemyCountry != "Korean")) return;
    std::vector<const Obj*> tanks, aa;
    for (const auto& u : c.units) {
        if (one_of(u.type, {"MTNK", "MGTK"}) && u.hp >= 50) tanks.push_back(&u);
        if (u.type == "FV" && u.hp >= 65 && (ifv_role(u) == IfvRole::Empty || ifv_role(u) == IfvRole::Guardian))
            aa.push_back(&u);
    }
    if (tanks.size() < 4 || (air >= 1 && aa.empty()) || (!c.enemyBase.valid() && air == 0)) return;
    const Pos objective = inferred_opposite(c,n);
    if (!objective.valid()) return;
    const Obj* best = nullptr;
    double score = -1e9;
    for (const auto& e : c.enemies) {
        if (!is_miner(e.type) && !one_of(e.type, {"GAREFN", "GAAIRC", "AMRADR", "GAWEAP", "GACNST"})) continue;
        double s = 100. - 0.52 * dist(e.p, c.home) - (is_miner(e.type) ? 0. : 14.);
        for (const auto& f : c.enemies)
            if (&f != &e && is_combat(f) && !is_air(f) && d2(f.p,e.p) <= (f.type == "GTGCAN" ? 242 : 70))
                s -= is_building(f) ? 22. : 6. + strength(f)*4.;
        if (s > score) { score = s; best = &e; }
    }
    if (best && score < -3.) return;
    Pos target = best ? best->p : objective;
    const double delta = std::max(1.,dist(target,c.home));
    if (!best) {
        // Approach from a nearby lane, rather than string out along the center.
        target.x += int((objective.y - c.home.y) * 9. / delta);
        target.y -= int((objective.x - c.home.x) * 9. / delta);
    }
    if (!target.valid() || !n.interior(target)) target = objective;
    std::sort(tanks.begin(),tanks.end(),[&](const Obj* a,const Obj* z) { return d2(a->p,target) < d2(z->p,target); });
    std::array<const Obj*,3> wing{tanks[0],tanks[1],nullptr};
    if (!aa.empty()) {
        wing[2] = *std::min_element(aa.begin(),aa.end(),[&](const Obj* a,const Obj* z) {return d2(a->p, tanks[0]->p)<d2(z->p,tanks[0]->p);});
    }
    struct Lease { std::string id; int frame=-1000; Pos goal; };
    struct RaidMemo { int tick=-1; std::array<Lease,3> lanes; };
    static RaidMemo memo;
    if (c.tick <= memo.tick) memo = RaidMemo{};
    memo.tick = c.tick;
    for (std::size_t i=0;i<wing.size();++i) {
        const Obj* u=wing[i];
        if (!u) continue;
        if (u->j && (*u->j)["targetInRange"].boolean() && c.enemy((*u->j)["target"].string())) continue;
        // The rest of the army can always override these routine moves for local combat.
        auto& slot = memo.lanes[i];
        if (slot.id!=u->id) { slot=Lease{}; slot.id=u->id; }
        if (c.frame-slot.frame < (u->moving ? 220 : 96)) { b.keep(*u, 801); continue; }
        Pos aim = target;
        if (i < 2 && cheb(u->p, wing[1-i]->p) >= 10 && i == 0) aim = blend(u->p, wing[1]->p, 50);
        aim = n.snap(aim,u->p,Move::Land,9,true);
        if (!aim.valid() || cheb(aim,u->p)<2) continue;
        Pos q = cheb(u->p,aim)>16 ? n.waypoint(u->p,aim,Move::Land,15) : aim;
        if (!q.valid() || cheb(q,u->p)<2) continue;
        b.march(*u,q,true, 811);
        slot.frame=c.frame; slot.goal=q;
    }
}

void late_sweep(const Ctx& c, const Nav& n, Book& b) {
    const bool sea = c.mode == Mode::Wealth || c.mode == Mode::Naval;
    if (c.frame < (sea ? 27800 : 33000) || !c.home.valid() ||
            c.enemyNear > std::max(3.3, c.ourForce * 0.52)) return;
    if (sea && c.ourForce < 2.0) return;
    if (!sea && (c.ourForce < 7.0 || (c.mode == Mode::Meat && !c.count("GTGCAN")))) return;

    struct SweepMemo { int tick=-1, order=-10000; std::string actor; Pos objective, waypoint; };
    static SweepMemo st;
    if (c.tick <= st.tick) st = SweepMemo{};
    st.tick = c.tick;
    const Obj* actor = st.actor.empty() ? nullptr : c.own(st.actor);
    auto eligible = [&](const Obj& u) {
        return u.hp >= 60 && u.has("march") &&
            (sea ? one_of(u.type,{"GHOST","TANY","ROBO"}) : one_of(u.type,{"MTNK","MGTK","ROBO"}));
    };
    if (actor && !eligible(*actor)) actor = nullptr;
    if (!actor) {
        for (const auto& u : c.units) {
            if (!eligible(u)) continue;
            const Pos focus = c.enemyBase.valid() ? c.enemyBase : n.center();
            if (!actor || d2(u.p,focus) < d2(actor->p,focus)) actor = &u;
        }
        if (!actor) return;
        st.actor = actor->id;
        st.order = -10000;
        st.objective = {};
    }
    if (actor->mission == "Sabotage" || (actor->j && (*actor->j)["targetInRange"].boolean())) return;
    const Obj* goal = nullptr;
    double best = -1e9;
    for (const auto& e : c.enemies) {
        if ((!sea && !is_miner(e.type)) || (sea && (!is_building(e) || e.type.starts_with("CA")))) continue;
        const double d = dist(actor->p,e.p);
        if (d > 62. || cheb(e.p,c.home) < 19) continue;
        double risk = 0;
        for (const auto& f : c.enemies) {
            if (&e == &f || !is_combat(f) || is_air(f) || is_ship(f)) continue;
            if (d2(f.p,e.p) <= (f.type == "GTGCAN" ? 230 : 100)) risk += strength(f) + (is_building(f) ? 2. : 0.5);
        }
        const double score = (sea ? c4_value(e.type) : 93.) - d - risk * 16.;
        if (score > best) { best = score; goal = &e; }
    }
    if (goal && best < (c.frame >= 89000 ? -16. : 13.)) goal=nullptr;
    if (!sea && !goal) return;
    if (goal && sea && actor->has("plant_c4") && cheb(actor->p,goal->p) <= 5) {
        if (st.objective != goal->p || c.frame - st.order >= 170) {
            b.target(*actor,"plant_c4",*goal,954);
            st.objective = goal->p;
            st.order = c.frame;
        }
        return;
    }
    if (st.waypoint.valid() && c.frame - st.order < (actor->moving ? 195 : 100)) {
        b.keep(*actor,785);
        return;
    }
    const auto mv = mobility(*actor);
    Pos p = goal ? goal->p : n.scout(actor->p,mv,inferred_opposite(c,n),c.frame / 420 + 77);
    if (!p.valid()) return;
    if (goal && !sea && d2(actor->p,p) <= 30) {
        for (const auto& a : c.v["actions"].array()) {
            if (a["kind"].string() == "attack" && a["unit"].string() == actor->id && a["target"].string() == goal->id) {
                b.add(a,870); st.order=c.frame; st.objective=p; return;
            }
        }
    }
    p = n.snap(p,actor->p,mv,8,true);
    if (!p.valid()) return;
    Pos q = cheb(actor->p,p) > 14 ? n.waypoint(actor->p,p,mv,14) : p;
    if (q.valid() && cheb(actor->p,q) >= 2 && (q != st.waypoint || c.frame - st.order >= 270)) {
        b.march(*actor,q,true,793);
        st.waypoint=q;
        st.objective=p;
        st.order=c.frame;
    }
}

} // namespace

void raids(const Ctx& c, const Nav& n, Book& b) {
    const bool field = c.mode == Mode::Battle, oil = c.mode == Mode::Wealth;
    if (field || c.mode == Mode::Meat) recon_opening(c,n,b);
    if (oil) chrono_raid(c,n,b);
    if (field) airfield_raid(c,n,b);
    late_sweep(c,n,b);
    if ((!field && !oil) || !c.home.valid()) return;
    if ((field && (c.frame < 2520 || c.frame >= 20200)) ||
        (oil && (c.frame < 4700 || c.count("CAOILD") >= 3 || c.frame >= 32000))) return;
    if (c.enemyNear > (field ? 2.8 : 3.4)) return;
    if (field && std::count_if(c.enemies.begin(), c.enemies.end(), [&](const Obj& e) {
            return e.category == "infantry" && !is_air(e) && is_combat(e) && cheb(e.p, c.home) <= 32;
        }) >= 8) return;

    // One early sapper is a flanker. Other SEALs continue to screen our army.
    const Obj* u = nullptr;
    for (const auto& s : c.units) {
        if (s.type != "GHOST" || s.hp < 45 || !s.has("march")) continue;
        if (!u || d2(c.home, s.p) > d2(c.home, u->p)) u = &s;
    }
    if (!u || u->mission == "Sabotage") return;

    struct Memo { int tick=-1, age=-1000; Pos from, dest; };
    static Memo prev;
    if (c.tick <= prev.tick) prev = Memo{};
    prev.tick = c.tick;
    const Str current = u->j ? (*u->j)["target"].string() : Str{};
    if (!current.empty() && c.enemy(current) && (*u->j)["targetInRange"].boolean()) return;

    // Infantry contacts and capture attempts take precedence over moving to a building.
    const Value* shot = nullptr;
    int shotScore = 0;
    for (const auto& a : c.v["actions"].array()) {
        if (a["unit"].string() != u->id || a["kind"].string() != "attack") continue;
        const Obj* e = c.enemy(a["target"].string());
        if (!e || e->category != "infantry" || is_air(*e) || d2(u->p, e->p) > 36) continue;
        const int score = (is_engineer(e->type) ? 105 : e->type == "DESO" ? 100 : 80) - d2(e->p, u->p);
        if (score > shotScore) { shotScore = score; shot = &a; }
    }
    if (shot) {
        if (c.frame - prev.age >= 64 || prev.dest.valid()) {
            b.add(*shot, 965);
            prev.age = c.frame;
            prev.dest = {};
        }
        return;
    }

    const Obj* site = nullptr;
    double best = -1e9;
    for (const auto& e : c.enemies) {
        if (!is_building(e) || (e.type.starts_with("CA") && e.type != "CAOILD")) continue;
        if (e.type == "CAOILD" && !oil) continue;
        if (e.type == "CAOILD" && std::any_of(c.units.begin(), c.units.end(), [&](const Obj& s) {
                return is_engineer(s.type) && d2(s.p, e.p) <= 81; })) continue;
        const double d = dist(u->p, e.p);
        if (d > 38. || n.route(u->p, e.p, Move::Amphibious) < 0) continue;
        double score = c4_value(e.type) - 2.2*d;
        for (const auto& other : c.enemies) {
            if (&other == &e || !is_combat(other)) continue;
            if (d2(other.p, e.p) <= (other.type == "GTGCAN" ? 210 : 64))
                score -= other.category == "vehicle" || is_armed_building(other.type) ? 9. : 2.;
        }
        if (score > best) { best = score; site = &e; }
    }
    if (site && u->has("plant_c4") && d2(u->p, site->p) <= 58) {
        if (prev.dest != site->p || c.frame - prev.age >= 128) {
            b.target(*u, "plant_c4", *site, 960);
            prev.age = c.frame;
            prev.dest = site->p;
        }
        return;
    }

    if (u->moving && prev.dest.valid() && c.frame - prev.age < 180) return;
    if (c.frame - prev.age < 80) return;
    Pos goal = site ? site->p : oil && c.count("CAOILD") == 0 ? n.center() : inferred_opposite(c, n);
    if (!goal.valid()) return;
    if (cheb(u->p, goal) < 8 && !site) goal = n.scout(u->p, Move::Amphibious, goal, (c.frame / 500) + 17);
    goal = n.snap(goal, u->p, Move::Amphibious, 8, true);
    if (!goal.valid()) return;
    Pos next = cheb(u->p, goal) > 14 ? n.waypoint(u->p, goal, Move::Amphibious, 14) : goal;
    if (!next.valid() || next == u->p || (prev.from == u->p && prev.dest == next && c.frame - prev.age >= 160))
        next = n.scout(u->p, Move::Amphibious, goal, c.frame / 160 + 67);
    if (next.valid() && next != u->p && (!u->dest.valid() || cheb(u->dest, next) > 1 || !u->moving)) {
        b.march(*u, next, true, 903);
        prev.age = c.frame;
        prev.dest = next;
        prev.from = u->p;
    }
}

} // namespace bot
