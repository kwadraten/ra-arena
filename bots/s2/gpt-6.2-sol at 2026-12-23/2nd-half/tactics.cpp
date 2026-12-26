#include "bot.hpp"

#include <algorithm>
#include <limits>
#include <string>
#include <unordered_map>
#include <unordered_set>

namespace bot {
namespace {

bool ends_with(Str s, Str suffix) {
    return s.size() >= suffix.size() && s.substr(s.size() - suffix.size()) == suffix;
}

bool enemy_sub(Str t) {
    return one_of(t, {"SUB", "BSUB", "DLPH", "TYPH"});
}

bool superweapon(Str t) {
    return one_of(t, {"GAWEAT", "GACSPH", "NAMISL", "NAIRON", "YAPPET", "YAGNTC"});
}

bool mind_control(Str t) {
    return one_of(t, {"YURI", "YURIPR", "MIND", "YAPSYT", "YAGNTC"});
}

bool siege_type(Str t) {
    return one_of(t, {"GTGCAN", "V3", "SREF", "APOC", "DRED", "CARRIER", "BFRT", "TELE"});
}

bool guardian_ifv(const Obj& u) {
    return ifv_role(u) == IfvRole::Guardian;
}

bool friendly_ok(const Obj& u) {
    if (is_building(u) || (is_air(u) && u.type != "JUMPJET") || is_mcv(u.type) ||
            is_miner(u.type) || is_engineer(u.type)) return false;
    if (u.type.empty()) return false;
    if (one_of(u.type, {"LCRF", "SAPC", "YHVR", "SHAD", "SPY", "UFO", "PDPLANE", "SPYP",
                        "HORNET", "ASW", "V3ROCKET", "DMISL", "CMISL", "CAOS", "COW"})) return false;
    if (u.j && (*u.j)["mode"].string() == "repair") return false;
    return true;
}

struct Prof {
    bool armor = false, inf = false, air = false, ship = false, sub = false, bldg = false;
    bool sapper = false, long_range = false, siege = false, mind_immune = false;
    bool carrier = false, aegis = false, asw = false, amphib = false;
};

Prof profile(const Obj& u) {
    Prof p;
    const Str t = u.type;
    p.amphib = mobility(u) == Move::Amphibious;
    p.sapper = one_of(t, {"GHOST", "TANY", "SEAL"});
    p.long_range = one_of(t, {"SREF", "V3", "CLEG", "TELE", "BORIS"});
    p.siege = p.long_range || one_of(t, {"APOC", "DRED", "CARRIER"});
    p.mind_immune = one_of(t, {"ADOG", "DOG", "ROBO", "TANY", "BRUTE", "YURI", "YURIPR", "MIND"});
    p.carrier = t == "CARRIER";
    p.aegis = t == "AEGIS";
    p.asw = t == "DEST" || t == "DLPH";
    if (one_of(t, {"GGI"})) {
        p.armor = p.air = p.bldg = true; p.inf = true;
    } else if (one_of(t, {"E1", "GI"})) {
        p.inf = true; p.bldg = true;
    } else if (one_of(t, {"ADOG", "DOG"})) {
        p.inf = true;
    } else if (one_of(t, {"SNIPE", "VIRUS"})) {
        p.inf = true;
    } else if (p.sapper) {
        p.inf = true; p.bldg = true; p.ship = true;
    } else if (one_of(t, {"DESO"})) {
        p.inf = true;
    } else if (one_of(t, {"BRUTE", "INIT", "SHK"})) {
        p.inf = p.armor = p.bldg = true;
    } else if (guardian_ifv(u)) {
        p.armor = p.inf = p.bldg = p.air = true;
    } else if (ifv_role(u) == IfvRole::Gun) {
        p.inf = p.bldg = true;
    } else if (one_of(t, {"FLAKT", "YTNK", "FV", "HYD", "HTK"})) {
        p.air = p.inf = true; p.armor = one_of(t, {"FV", "YTNK"});
    } else if (one_of(t, {"AEGIS"})) {
        p.air = true;
    } else if (t == "DEST") {
        p.ship = p.sub = p.bldg = p.armor = p.inf = true;
    } else if (one_of(t, {"DLPH"})) {
        p.ship = p.sub = true;
    } else if (one_of(t, {"SUB", "BSUB"})) {
        p.ship = p.sub = true; p.bldg = t == "BSUB";
    } else if (one_of(t, {"DRED"})) {
        p.ship = p.bldg = true;
    } else if (one_of(t, {"CARRIER"})) {
        p.ship = p.bldg = p.armor = true;
    } else if (one_of(t, {"YURI", "YURIPR", "MIND", "TELE", "CLEG"})) {
        p.armor = p.inf = true; p.bldg = one_of(t, {"YURIPR", "TELE", "CLEG"});
    } else if (one_of(t, {"APOC"})) {
        p.armor = p.inf = p.bldg = p.air = true;
    } else if (t == "JUMPJET") {
        p.armor = p.inf = p.bldg = true;
    } else if (is_ship(u)) {
        p.ship = p.sub = t != "AEGIS";
    } else if (u.category == "infantry") {
        p.inf = true;
    } else {
        p.armor = p.inf = p.bldg = true;
    }
    return p;
}

bool compatible(const Prof& p, const Obj& e) {
    if (is_air(e)) return p.air;
    if (is_ship(e)) return enemy_sub(e.type) ? p.sub : p.ship;
    if (is_building(e)) return p.sapper || p.bldg;
    if (e.category == "infantry") return p.inf;
    return p.armor;
}

double max_hp(const Obj& e) {
    const Str t = e.type;
    if (is_building(e)) {
        if (t.ends_with("YARD")) return 1500;
        if (superweapon(t) || t.ends_with("TECH") || t.ends_with("WEAP") || t.ends_with("REFN")) return 1000;
        if (t == "GTGCAN") return 900;
        if (t.ends_with("POWR")) return 750;
        if (is_armed_building(t)) return 600;
        return 800;
    }
    if (is_mcv(t) || is_miner(t)) return 1000;
    if (t == "DRON") return 100;
    if (t == "HTK") return 180;
    if (one_of(t, {"APOC", "BFRT", "MIND"})) return 600;
    if (one_of(t, {"HTNK", "TNKD"})) return 400;
    if (one_of(t, {"MTNK", "LTNK", "ROBO"})) return 300;
    if (t == "MGTK") return 200;
    if (one_of(t, {"DEST", "SUB", "BSUB", "DRED", "CARRIER", "AEGIS"})) return 600;
    if (t == "DLPH" || one_of(t, {"SREF", "V3", "FV", "YTNK", "TELE"})) return 200;
    if (e.category == "infantry") return one_of(t, {"GGI", "SHK", "DESO", "BRUTE", "TANY", "GHOST", "BORIS"}) ? 150 : 100;
    return 300;
}

double damage_for(const Prof& p, Str ut, const Obj& e) {
    if (is_air(e)) {
        if (!p.air) return 0;
        return ut == "AEGIS" ? 100 : (one_of(ut, {"FLAKT", "YTNK", "NASAM"}) ? 55 : 45);
    }
    if (is_ship(e)) {
        if (enemy_sub(e.type)) {
            if (!p.sub) return 0;
            return one_of(ut, {"DLPH"}) ? 85 : 45;
        }
        if (!p.ship) return 0;
        if (p.sapper) return 750;
        if (one_of(ut, {"SUB", "BSUB"})) return 95;
        if (one_of(ut, {"DRED", "CARRIER"})) return 110;
        return 45;
    }
    if (is_building(e)) {
        if (!p.bldg) return 0;
        if (p.sapper) return 2000;
        if (one_of(ut, {"V3"})) return 190;
        if (one_of(ut, {"BSUB", "DRED", "CARRIER"})) return 140;
        if (one_of(ut, {"SREF", "APOC", "BFRT"})) return 90;
        if (is_ship(e)) return 35;
        if (one_of(ut, {"GGI", "E1", "GI", "SNIPE", "VIRUS", "DESO", "FLAKT", "INIT", "YURI", "YURIPR"})) return 10;
        return 45;
    }
    if (e.category == "infantry") {
        if (!p.inf) return 0;
        if (one_of(ut, {"ADOG", "DOG"})) return 300;
        if (one_of(ut, {"SNIPE", "VIRUS", "TANY", "GHOST", "SEAL", "DESO"})) return 150;
        if (ut == "MGTK") return 92;
        if (one_of(ut, {"FLAKT", "E1", "GI", "INIT"})) return 24;
        if (one_of(ut, {"GGI"})) return 18;
        return 30;
    }
    if (!p.armor) return 0;
    if (one_of(ut, {"HTNK", "APOC", "BFRT"})) return 100;
    if (one_of(ut, {"V3", "SREF", "TELE"})) return 80;
    if (ut == "MGTK") return 93;
    if (one_of(ut, {"GGI", "SHK", "ROBO"})) return 50;
    if (one_of(ut, {"LTNK", "MTNK", "MGTK", "BRUTE", "YURI"})) return 60;
    return 35;
}

Str cur_target(const Obj& u) {
    return u.j ? (*u.j)["target"].string() : Str{};
}

double shot_radius(const Ctx& c, const Obj& u, const Obj& e) {
    const auto t = u.type;
    if (t == "CARRIER") return 24.5;
    if (t == "AEGIS") return 12.5;
    if (t == "DEST") return 8.1;
    if (t == "DLPH") return 6.0;
    if (guardian_ifv(u)) return is_air(e) ? 11.7 : 8.1;
    if (ifv_role(u) == IfvRole::Gun) return 6.05;
    if (t == "FV" && is_air(e)) return 9.8;
    if (one_of(t, {"ADOG", "DOG"})) return 1.5;
    if (one_of(t, {"GHOST", "TANY", "SEAL"}) && is_ship(e)) return 1.5;
    if (one_of(t, {"GHOST", "TANY", "SEAL"}) && e.category == "infantry") return 6.0;
    if (t == "MTNK") return 5.1;
    if (t == "MGTK") return 7.0;
    if (t == "SREF") return 8.1;
    if (t == "GGI") return (u.deployed || is_air(e)) ? 7.8 : 5.0;
    if (t == "E1") return u.deployed ? 5.8 : 4.4;
    if (const auto* r = c.rules.type(t)) {
        const auto v = (*r)["primaryRange"].integer();
        if (v > 0) return std::clamp(double(v) / 256., 1.5, 25.);
    }
    return 5.6;
}

double strategic_value(const Obj& e) {
    const Str t = e.type;
    if (superweapon(t)) return 1500;
    if (mind_control(t)) return 1380;
    if (one_of(t, {"GTGCAN", "V3", "SREF", "DRED", "CARRIER", "TELE"})) return 1250;
    if (t == "APOC" || t == "BFRT") return 1100;
    if (t == "DRON") return 940;
    if (is_engineer(t)) return 860;
    if (is_mcv(t)) return 1220;
    if (ends_with(t, "POWR")) return 1050;
    if (one_of(t, {"GACNST", "NACNST", "YACNST"})) return 950;
    if (one_of(t, {"CARRIER", "DRED", "SUB", "BSUB"})) return 900;
    if (is_miner(t)) return 660;
    if (ends_with(t, "WEAP") || ends_with(t, "YARD") || ends_with(t, "REFN") || ends_with(t, "TECH")) return 720;
    if (is_armed_building(t)) return 600;
    if (is_air(e)) return 700;
    if (is_ship(e)) return 760;
    if (e.category == "infantry") return 300;
    if (e.category == "vehicle") return 440;
    if (is_building(e)) return 400;
    return 380;
}

struct TargetCand {
    const Obj* e = nullptr;
    double score = 0;
    bool home_threat = false;
    bool local = false;
};

void order_cannons(const Ctx& c, Book& book) {
    if (c.count("GTGCAN") == 0 || c.enemies.empty()) return;
    for (const auto& g : c.buildings) {
        if (g.type != "GTGCAN" || g.constructing || !g.online || !g.j || !(*g.j)["weaponReady"].boolean(true))
            continue;
        const Pos muzzle{g.p.x + 1, g.p.y + 1};
        const Value* best = nullptr;
        double top = 0.;
        for (const auto& a : c.v["actions"].array()) {
            if (a["unit"].string() != g.id || a["kind"].string() != "attack") continue;
            const Obj* e = c.enemy(a["target"].string());
            if (!e || is_air(*e)) continue;
            const int dd = d2(muzzle, e->p);
            if (dd < 11 || dd > 221) continue;
            double value = is_combat(*e) ? 2.4 + strength(*e) : is_mcv(e->type) ? 1.4 : 0.6;
            if (e->type == "DRON" || is_engineer(e->type)) value += 1.7;
            if (e->hp < 40) value += 0.5;
            for (const auto& n : c.enemies)
                if (&n != e && d2(n.p, e->p) <= 5) value += is_combat(n) ? 0.75 : 0.2;
            for (const auto& u : c.units)
                if (d2(u.p, e->p) <= 4) value -= is_miner(u.type) ? 2.4 : 0.95;
            const Str current = (*g.j)["target"].string();
            if (current == e->id) value += 1.1;
            if (value > top) { top = value; best = &a; }
        }
        if (best && (*best)["target"].string() != (*g.j)["target"].string()) book.add(*best, 925);
    }
}

} // namespace

void tactics(const Ctx& c, const Nav& nav, Book& book) {
    order_cannons(c, book);
    struct Memo {
        int last_frame = -1;
        Pos last_pos, goal;
        int goal_frame = -1000;
        int stuck = 0;
        Pos last_target_pos;
        int last_attack_frame = -1000;
        int last_move_frame = -1000;
        int last_deploy_frame = -1000;
        Pos deck_cell;
        Pos voyage;
        Pos attempt_origin;
    };
    struct State {
        int frame = -1, tick = -1;
        bool pushing = false;
        int push_start = 0, retreatUntil = -1;
        double peak = 0;
        std::unordered_map<std::string, Memo> memo;
    };
    static State st;
    if (st.frame < 0 || c.frame < st.frame || c.tick <= st.tick || (c.frame == 0 && st.frame > 0))
        st = State{};
    st.frame = c.frame;
    st.tick = c.tick;

    struct AttackIndex {
        std::unordered_map<std::string, const Value*> attack;
        std::unordered_map<std::string, const Value*> deploy;
        std::unordered_map<std::string, const Value*> undeploy;
    } idx;
    auto pair_key = [](Str actor, Str target) {
        std::string k(actor);
        k.push_back('\x1f');
        k.append(target);
        return k;
    };
    for (const auto& a : c.v["actions"].array()) {
        const Str kind = a["kind"].string();
        const Str actor = a["unit"].string();
        if (actor.empty()) continue;
        if (kind == "attack" || kind == "force_attack") {
            const Str target = a["target"].string();
            if (target.empty() || !c.enemy(target)) continue;
            const auto k = pair_key(actor, target);
            auto it = idx.attack.find(k);
            if (it == idx.attack.end() || (kind == "attack" && it->second->operator[]("kind").string() != "attack"))
                idx.attack[k] = &a;
        } else if (kind == "deploy") {
            idx.deploy.emplace(std::string(actor), &a);
        } else if (kind == "undeploy") {
            idx.undeploy.emplace(std::string(actor), &a);
        }
    }

    std::vector<const Obj*> units;
    units.reserve(c.units.size());
    for (const auto& u : c.units) {
        if (!friendly_ok(u)) continue;
        units.push_back(&u);
        Memo& m = st.memo[std::string(u.id)];
        if (m.last_frame < 0) { m.last_frame = c.frame; m.last_pos = u.p; }
        else if (c.frame - m.last_frame >= 32) {
            const int moved = cheb(u.p, m.last_pos);
            if (m.deck_cell.valid() && cheb(u.p, m.deck_cell) > 1) m.deck_cell = {};
            if (moved == 0 && m.goal.valid() && c.frame - m.goal_frame > 110 && cur_target(u).empty() && !u.deployed)
                ++m.stuck;
            else if (moved > 0) m.stuck = 0;
            m.last_frame = c.frame;
            m.last_pos = u.p;
        }
    }
    if (units.empty()) return;

    auto clamp_pos = [](Pos p) {
        p.x = std::clamp(p.x, 0, 511);
        p.y = std::clamp(p.y, 0, 511);
        return p;
    };
    auto deso_safe = [&](Pos from, Pos g, Move m) -> Pos {
        double dd = 1e9;
        Pos dp{};
        for (const auto& e : c.enemies) {
            if (e.type != "DESO" || !e.online || is_air(e) || is_ship(e)) continue;
            const double d = dist(g, e.p);
            if (d < dd) { dd = d; dp = e.p; }
        }
        if (dd >= 6.5 || cheb(g, dp) <= 2) return g;
        const double vx = g.x - dp.x, vy = g.y - dp.y;
        const double len = std::max(1.0, std::sqrt(vx * vx + vy * vy));
        const Pos ring{int(std::lround(dp.x + vx * 7.0 / len)),
                       int(std::lround(dp.y + vy * 7.0 / len))};
        const Pos s = nav.snap(clamp_pos(ring), from, m, 4, true);
        if (s.valid() && dist(s, dp) > dd + 0.5 && dist(s, g) <= 5.0) return s;
        const Pos away = clamp_pos(blend(g, dp, -45));
        const Pos s2 = nav.snap(away, from, m, 6, true);
        if (s2.valid() && dist(s2, dp) > dd + 0.5 && dist(s2, g) <= 7.0) return s2;
        return g;
    };
    const Pos center = nav.center();
    Pos enemy_guess = c.enemyBase;
    if (!enemy_guess.valid()) {
        if (center.valid() && c.home.valid()) {
            enemy_guess = clamp_pos({2 * center.x - c.home.x, 2 * center.y - c.home.y});
            const int dx = std::abs(c.home.x-center.x), dy = std::abs(c.home.y-center.y);
            if (c.mode != Mode::Wealth) {
                if (dx > 2 * dy) enemy_guess.y = blend(c.home, center, 22).y;
                if (dy > 2 * dx) enemy_guess.x = blend(c.home, center, 22).x;
            }
        } else enemy_guess = center.valid() ? center : Pos{256, 256};
    }

    std::vector<Pos> assets, fragile;
    assets.push_back(c.home);
    for (const auto& b : c.buildings)
        if (!b.constructing && !is_mcv(b.type) && (b.type != "CAOILD" || cheb(b.p, c.home) < 19)) assets.push_back(b.p);
    for (const auto& u : c.units) if (is_miner(u.type)) assets.push_back(u.p);
    for (const auto* u : units) {
        const Prof p = profile(*u);
        if (p.long_range || p.sapper) fragile.push_back(u->p);
    }
    auto nearest_asset = [&](Pos p, const std::vector<Pos>& list) {
        double best = 1e9;
        for (Pos q : list) best = std::min(best, dist(p, q));
        return best;
    };

    std::vector<TargetCand> targets;
    targets.reserve(c.enemies.size());
    bool home_threat_active = false, local_threat_active = false, emergency = false;
    const bool landGame = c.mode == Mode::Battle || c.mode == Mode::Meat;
    const Pos push_pos = c.enemyBase.valid() ? c.enemyBase : enemy_guess;
    int infantryWave = 0;
    for (const auto& e : c.enemies) {
        const double ad = nearest_asset(e.p, assets);
        const double fd = nearest_asset(e.p, fragile);
        const double hd = dist(e.p, c.home);
        double md = 1e9;
        for (const auto& u : c.units)
            if (is_miner(u.type)) md = std::min(md, dist(e.p, u.p));
        const double near_lim = is_air(e) ? 28.0 : (is_ship(e) ? 34.0 : (is_building(e) ? 14.0 : 21.0));
        const bool hostileApproach = is_combat(e) || is_engineer(e.type);
        bool ht = hostileApproach && (hd <= near_lim || ad <= 8.0);
        if (ht) home_threat_active = true;
        const double local_lim = is_air(e) ? 22.0 : (is_ship(e) ? 28.0 : (is_building(e) ? 12.0 : 16.0));
        const bool lt = hostileApproach &&
            (ad <= local_lim || md <= (is_air(e) ? 18.0 : 20.0) || fd <= 8.0);
        if (landGame && hd <= 43. && e.category == "infantry" && is_combat(e) && !is_air(e) &&
                !one_of(e.type,{"ADOG","DOG"})) ++infantryWave;
        if (lt) local_threat_active = true;
        if (ht && (hd <= 11.0 || ad <= 5.0)) emergency = true;
        if ((e.type == "DRON" || is_engineer(e.type)) && (hd <= 23.0 || ad <= 14.0)) {
            ht = home_threat_active = emergency = true;
        }
        double score = strategic_value(e) - 0.55 * hd;
        if (e.hp < 45) score += (45 - e.hp) * 1.4;
        if (ht) score += 1300.0 + std::max(0.0, 25.0 - ad) * 18.0;
        else if (lt) score += 520.0 + std::max(0.0, 24.0 - ad) * 12.0;
        if (fd <= 6.0) score += 380.0;
        double nearest = 1e9;
        for (const auto* u : units) nearest = std::min(nearest, dist(u->p, e.p));
        if (!ht && !lt && !is_building(e) && nearest > 34.0) continue;
        targets.push_back({&e, score, ht, lt});
    }
    std::sort(targets.begin(), targets.end(), [](const TargetCand& a, const TargetCand& b) { return a.score > b.score; });

    auto current_target_obj = [&](const Obj& u) -> const Obj* {
        const Str t = cur_target(u);
        return t.empty() ? nullptr : c.enemy(t);
    };
    auto find_attack = [&](Str actor, Str target) -> const Value* {
        auto it = idx.attack.find(pair_key(actor, target));
        return it == idx.attack.end() ? nullptr : it->second;
    };
    auto set_goal = [&](const Obj& u, Pos g) {
        Memo& m = st.memo[std::string(u.id)];
        if (!m.goal.valid() || cheb(m.goal, g) > 2) m.goal_frame = c.frame;
        m.goal = g;
    };
    auto move_to = [&](const Obj& u, Pos goal, bool attack, int prio, bool avoid_rad = true) -> bool {
        if (!goal.valid()) return false;
        Memo& memo = st.memo[std::string(u.id)];
        if (u.deployed && one_of(u.type, {"GGI", "E1", "GI"}) && cheb(u.p, goal) > 2) {
            bool pressure = false, deso_close = false;
            const double hold_r = u.type == "GGI" ? 9.0 : 6.8;
            for (const auto& e : c.enemies) {
                if (!e.online) continue;
                const double d = dist(u.p, e.p);
                if (e.type == "DESO" && !is_air(e) && !is_ship(e) && d <= 7.0) { deso_close = true; continue; }
                if (d <= hold_r && is_combat(e) && compatible(profile(u), e)) pressure = true;
            }
            if (pressure && !deso_close) return true;
            const auto id = std::string(u.id);
            const auto undo = idx.undeploy.find(id);
            const auto toggle = idx.deploy.find(id);
            if (undo != idx.undeploy.end() || toggle != idx.deploy.end()) {
                if (c.frame - memo.last_deploy_frame >= 96) {
                    const auto* a = undo != idx.undeploy.end() ? undo->second : toggle->second;
                    book.add(*a, std::min(prio + 40, 940));
                    memo.last_deploy_frame = c.frame;
                    memo.goal = {};
                    memo.deck_cell = {};
                }
                return true;
            }
        }
        const Move m = mobility(u);
        Pos g = clamp_pos(goal);
        if (avoid_rad) g = deso_safe(u.p, g, m);
        const bool seaStuck = m == Move::Water && memo.goal.valid() && !u.moving && cur_target(u).empty() &&
            u.p == memo.attempt_origin && u.p != memo.goal && c.frame - memo.last_move_frame >= 96;
        if (seaStuck) {
            nav.avoid_goal(memo.goal, c.frame + 2000);
            memo.goal = {};
            memo.voyage = {};
            const Pos detour = nav.water_sidestep(u.p, g, c.tick / 7);
            if (detour.valid()) g = detour;
        }
        if (!nav.goal_ok(g) || !nav.traversable(g, m, true) || nav.blocked(g) || nav.occupied(g) ||
                nav.route(u.p, g, m) < 0) {
            const Pos s = nav.snap(g, u.p, m, 8, true);
            if (!s.valid()) return false;
            g = s;
        }
        if (!g.valid()) return false;
        const bool longLeg = (m == Move::Water && cheb(u.p, g) > 11) ||
            (landGame && (m == Move::Foot || m == Move::Land) && prio < 900 && cheb(u.p, g) > 16);
        if (longLeg) {
            if (memo.voyage.valid() && cheb(memo.voyage, g) <= 4 && nav.goal_ok(memo.goal) &&
                    c.frame - memo.last_move_frame < (u.moving ? 420 : 100)) return true;
            Pos segment = nav.waypoint(u.p, g, m, u.type == "CARRIER" ? 13 : 16);
            if (m == Move::Water && (!segment.valid() || (!nav.sampled(segment) && cheb(segment, u.p) < 5))) {
                const Pos sideStep = nav.water_sidestep(u.p, g, c.tick / 12);
                if (sideStep.valid()) segment = sideStep;
            }
            if (!segment.valid() || segment == u.p) return false;
            memo.voyage = g;
            g = segment;
            if (m == Move::Water) attack = false;
        } else memo.voyage = {};
        if (cheb(u.p, g) <= 1) {
            st.memo[std::string(u.id)].goal = {};
            if (!attack) {
                if (u.mission.find("Guard") == Str::npos && cur_target(u).empty())
                    book.self(u, "guard", std::max(200, prio - 80));
                return true;
            }
            if (!cur_target(u).empty() || u.mission.starts_with("Attack")) return true;
        }
        if (u.moving && u.dest.valid() && cheb(u.dest, g) <= 1) {
            set_goal(u, g);
            return true;
        }
        if (memo.stuck >= 2 && memo.goal.valid() && cheb(g, memo.goal) <= 1) {
            const Pos alt = nav.scout(u.p, m, g, 7 + memo.stuck * 11);
            memo.stuck = 0;
            if (alt.valid() && cheb(alt, u.p) >= 1) { g = alt; attack = true; memo.goal = {}; }
        }
        if (memo.goal.valid() && nav.goal_ok(memo.goal) && cheb(memo.goal, g) <= 3 &&
                c.frame - memo.last_move_frame < (u.moving ? 144 : m == Move::Water ? 96 : 64)) return true;
        if (prio < 840 && u.moving && c.frame - memo.last_move_frame < 96 && nav.goal_ok(memo.goal)) return true;
        book.march(u, g, attack, prio);
        memo.attempt_origin = u.p;
        memo.last_move_frame = c.frame;
        set_goal(u, g);
        return true;
    };
    auto firing_spot = [&](const Obj& u, Pos target, double ideal, int radius) {
        if (!target.valid()) return Pos{};
        const double d = std::max(1.0, dist(u.p, target));
        const Pos anchor{int(std::lround(target.x + ideal * (u.p.x - target.x) / d)),
                         int(std::lround(target.y + ideal * (u.p.y - target.y) / d))};
        const auto m = mobility(u);
        const Pos known = nav.snap(clamp_pos(anchor), u.p, m, radius, false);
        if (known.valid() && dist(known, anchor) <= 6.) return known;
        return nav.snap(clamp_pos(anchor), u.p, m, radius, true);
    };
    auto attack_obj = [&](const Obj& u, const Obj& e, int prio) -> bool {
        Memo& m = st.memo[std::string(u.id)];
        const Str t = cur_target(u);
        const double d = dist(u.p, e.p);
        const double r = u.type == "GGI" && (u.deployed || m.deck_cell == u.p) ? 7.8 : shot_radius(c, u, e);
        const bool inRange = d <= r + (is_building(e) ? 1.35 : 0.65) ||
            (t == e.id && u.j && (*u.j)["targetInRange"].boolean());
        if (!inRange) {
            // An admitted attack on a distant contact need not start movement
            // in VERA. Deliberately approach range, especially across water.
            if (u.type == "CARRIER") return false;
            if (is_ship(u)) {
                Pos goal = firing_spot(u, e.p, r - 0.8, 9);
                if (!goal.valid() || dist(goal, e.p) > r + 1.7)
                    goal = nav.snap(e.p, u.p, mobility(u), int(r + 1.), true);
                if (!goal.valid() || dist(goal, e.p) > r + 2.) return false;
                return move_to(u, goal, true, std::min(prio, 845), e.type != "DESO");
            }
            if (nav.route(u.p, e.p, mobility(u)) < 0) return false;
            if (c.mode == Mode::Meat && !is_air(u) && d > r + 1.6) {
                const Pos q = firing_spot(u, e.p, std::max(1.0, r - 1.), 5);
                if (q.valid() && cheb(q, u.p) >= 2 && dist(q, e.p) <= r + 0.7 &&
                        move_to(u, q, true, std::min(prio, 890), e.type != "DESO")) return true;
            }
            return move_to(u, e.p, true, std::min(prio, 890), e.type != "DESO");
        }
        if (t == e.id) { m.last_target_pos = e.p; return true; }
        if (m.last_target_pos.valid() && cheb(m.last_target_pos, e.p) <= 2 &&
                c.frame - m.last_attack_frame < (prio >= 940 ? 32 : 64)) return true;
        if (t.empty() && u.mission.starts_with("Attack") && m.last_target_pos.valid() &&
            cheb(m.last_target_pos, e.p) <= 1 && c.frame - m.last_attack_frame < 150) return true;
        m.last_target_pos = e.p;
        m.last_attack_frame = c.frame;
        if (u.deployed && one_of(u.type, {"GGI", "E1", "GI"}) && dist(u.p, e.p) > 9.0 &&
                !(landGame && !st.pushing && e.type != "DESO" && (home_threat_active || local_threat_active))) {
            auto it = idx.undeploy.find(std::string(u.id));
            if (it != idx.undeploy.end()) { book.add(*it->second, std::min(prio + 30, 950)); return true; }
        }
        if (const Value* cand = find_attack(u.id, e.id)) book.add(*cand, prio);
        else return move_to(u, e.p, true, prio, e.type != "DESO");
        return true;
    };

    std::unordered_map<std::string, const Obj*> assigned;
    std::unordered_set<std::string> used;
    for (const auto& tc : targets) {
        const Obj& e = *tc.e;
        const double eff_hp = max_hp(e) * std::clamp(e.hp, 5, 100) / 100.0;
        double dealt = 0;
        int count = 0;
        const int max_attackers = e.type == "DRON" ? 2 : is_engineer(e.type) ? 2 :
            is_building(e) ? 18 : is_ship(e) ? 12 : e.category == "infantry" ? 4 : 8;
        auto add_pair = [&](const Obj& u) {
            if (count >= max_attackers) return;
            Memo& m = st.memo[std::string(u.id)];
            (void)m;
            const Prof up = profile(u);
            if (up.carrier || up.aegis) return;
            if (!compatible(up, e)) return;
            if (used.contains(std::string(u.id))) return;
            const double ud = dist(u.p, e.p);
            const bool in_effective = ud <= shot_radius(c, u, e) + 1.0;
            if (infantryWave >= 9 && landGame && !st.pushing && !in_effective && e.category == "infantry" &&
                    !is_engineer(e.type) && dist(u.p,c.home) <= 21.) return;
            if (landGame && !st.pushing && !tc.home_threat && !in_effective) {
                const double lim = tc.local ? 28.0 : 8.0;
                if (ud > lim) return;
            }
            if (up.sapper && is_ship(e) && dist(u.p, e.p) > 7.0) return;
            if (!landGame && !is_ship(u) && !is_air(u) && !up.amphib && dist(u.p, e.p) > 12.) return;
            if (mobility(u) == Move::Water && !is_ship(e)) {
                const double r = shot_radius(c, u, e);
                if (dist(u.p, e.p) > r + 1. && !nav.snap(e.p, u.p, Move::Water, int(r + 1.), true).valid()) return;
            }
            const double d = damage_for(profile(u), u.type, e);
            if (d <= 0) return;
            used.insert(std::string(u.id));
            assigned[std::string(u.id)] = &e;
            dealt += d;
            ++count;
        };
        for (const auto* u : units) {
            if (used.contains(std::string(u->id))) continue;
            if (!compatible(profile(*u), e)) continue;
            if (cur_target(*u) != e.id) continue;
            add_pair(*u);
        }
        if (count > 0 && dealt >= eff_hp * 1.02) continue;
        std::vector<std::pair<double, const Obj*>> free_units;
        for (const auto* u : units) {
            if (used.contains(std::string(u->id))) continue;
            const Prof p = profile(*u);
            if (p.carrier || p.aegis) continue;
            if (!compatible(p, e)) continue;
            if (p.sapper && is_building(e) && dist(u->p, e.p) > 16.0 && !tc.home_threat && !st.pushing) continue;
            double pref = dist(u->p, e.p) + (100.0 - std::clamp(u->hp, 5, 100)) * 0.08;
            if (e.type == "DRON" && u->type == "GGI") pref -= 3.0;
            if (e.category == "infantry" && u->type == "ADOG") pref -= 3.0;
            if (p.long_range) pref += 4.0;
            if (p.sapper) pref += is_building(e) ? 2.0 : 8.0;
            if (mind_control(e.type) && p.mind_immune) pref -= 12.0;
            if (mind_control(e.type) && p.long_range) pref -= 8.0;
            if (one_of(e.type, {"GTGCAN", "YAGSHR", "TESLA", "ATESLA"}) && p.long_range) pref -= 6.0;
            if (is_building(e) && one_of(u->type, {"E1", "GI", "GGI", "SNIPE", "VIRUS", "DESO", "INIT", "FLAKT"})) pref += 20.0;
            free_units.push_back({pref, u});
        }
        std::sort(free_units.begin(), free_units.end(), [](const auto& a, const auto& b) { return a.first < b.first; });
        for (const auto& [pref, u] : free_units) {
            (void)pref;
            if (count >= max_attackers || (count > 0 && dealt >= eff_hp * 1.02)) break;
            add_pair(*u);
        }
    }

    double main_power = 0;
    int main_count = 0;
    const bool naval_mode = c.mode == Mode::Naval;
    for (const auto* u : units) {
        if (naval_mode && !is_ship(*u) && mobility(*u) != Move::Amphibious) continue;
        main_power += strength(*u);
        ++main_count;
    }
    const double enemy_mobile = [&] {
        double s = 0;
        for (const auto& e : c.enemies) if (!is_building(e)) s += strength(e);
        return s;
    }();
    if (landGame && st.pushing && !c.enemies.empty()) {
        double enemyContact = 0., ownContact = 0.;
        for (const auto& e : c.enemies) {
            if (is_building(e) || !is_combat(e) || is_air(e) || is_ship(e)) continue;
            for (const auto* u : units) {
                if (is_ship(*u)) continue;
                if (cheb(e.p, u->p) <= 13) { enemyContact += strength(e); break; }
            }
        }
        for (const auto* u : units) {
            if (is_ship(*u)) continue;
            for (const auto& e : c.enemies) {
                if (is_combat(e) && !is_air(e) && !is_ship(e) && cheb(u->p, e.p) <= 15) { ownContact += strength(*u); break; }
            }
        }
        if (c.power >= 0) {
            for (const auto& b : c.buildings) {
                if (b.type != "GTGCAN" || b.constructing || !b.online) continue;
                for (const auto& e : c.enemies) {
                    if (is_combat(e) && !is_air(e) && !is_ship(e) && cheb(b.p, e.p) <= 13) { ownContact += 2.8; break; }
                }
            }
        }
        const bool globally_outgunned = enemy_mobile > main_power * 1.22 + 1.0;
        if (ownContact > 0.5 && enemyContact > ownContact * 1.5 + 1.6 &&
                (globally_outgunned || main_power < 4.5)) {
            st.pushing = false;
            st.peak = 0.;
            st.retreatUntil = c.frame + 720;
        }
    }
    const bool mopUp = c.frame >= 20000 && c.enemyBase.valid() && enemy_mobile < 0.35 && c.buildings.size() >= 3;
    const int need_units = landGame ? (mopUp ? 1 : c.frame < 9000 ? 5 : (c.frame < 21000 || enemy_mobile > 1. ? 3 : 2)) :
        (c.frame < 3500 ? 4 : c.frame < 5500 ? 3 : c.frame < 8500 ? 2 : 1);
    const int mobileArmor = c.count("MTNK") + c.count("MGTK") + c.count("HTNK") + c.count("TNKD") +
        c.count("LTNK") + c.count("APOC") + c.count("ROBO") + c.count("SREF") + c.count("BFRT");
    const bool earlySpear = !landGame || c.frame >= 12500 || mobileArmor >= 4 ||
        (mobileArmor >= 3 && c.count("GGI") >= 2) || (mobileArmor >= 2 && main_count >= 6) ||
        (c.count("GGI") >= 6 && main_power >= 4.0) || (main_count >= 8 && main_power >= 4.2);
    const bool ready = (earlySpear || mopUp) && main_count > 0 && c.frame >= 1600 && c.frame >= st.retreatUntil &&
        main_count >= need_units && (c.frame >= 4500 || main_count >= 3 ||
        (enemy_mobile > 0 && main_power >= enemy_mobile * 0.9) || (c.frame >= 8500 && main_count >= 1)) &&
        (!landGame || c.frame >= 18500 || mopUp || main_power >= std::max(2.0, enemy_mobile * 1.05));
    if (!st.pushing) {
        if (ready && !emergency && (!landGame || !home_threat_active || main_power > enemy_mobile * 1.55 + 1.)) {
            st.pushing = true; st.push_start = c.frame; st.peak = main_power;
        }
    } else {
        st.peak = std::max(st.peak, main_power);
        if (main_count == 0 || main_power < st.peak * 0.40 ||
                (emergency && (main_power < st.peak * 0.60 || (landGame && c.frame < 12500)))) {
            st.pushing = false; st.push_start = 0; st.peak = 0;
        }
    }

    Pos stage = clamp_pos(blend(c.home, enemy_guess, naval_mode ? 5 : landGame ? 11 : 20));
    const Obj* gun = nullptr;
    if (landGame && c.power >= 0) {
        for (const auto& b : c.buildings) {
            if (b.type != "GTGCAN" || b.constructing || !b.online) continue;
            if (!gun || dist(b.p, enemy_guess) < dist(gun->p, enemy_guess)) gun = &b;
        }
        if (gun && !st.pushing && dist(gun->p, c.home) < 18.) stage = clamp_pos(blend(gun->p, c.home, 25));
    }
    if (naval_mode) stage = nav.snap(stage, c.home, Move::Land, 8, true).valid() ? nav.snap(stage, c.home, Move::Land, 8, true) : c.home;
    else {
        const Pos s = nav.snap(stage, c.home, Move::Land, 8, true);
        if (s.valid()) stage = s;
    }
    Pos backline = clamp_pos(blend(stage, c.home, 30));
    if (const Pos s = nav.snap(backline, stage, Move::Land, 8, true); s.valid()) backline = s;

    std::string scout_id;
    const Obj* raid_miner = nullptr;
    for (const auto& e : c.enemies) if (is_miner(e.type) && (!raid_miner || dist(e.p, c.home) < dist(raid_miner->p, c.home))) raid_miner = &e;
    for (const auto* u : units) {
        const Prof p = profile(*u);
        if (p.long_range || p.sapper || p.carrier || p.aegis) continue;
        if (naval_mode && !is_ship(*u) && !p.amphib) continue;
        if (landGame && c.frame < 7200 && !one_of(u->type,{"ADOG","DOG"})) continue;
        scout_id = std::string(u->id);
        break;
    }
    const bool cleanup = st.pushing && (c.enemies.empty() || mopUp);

    auto threat_goal = [&] {
        if (emergency) return c.home;
        const Obj* best = nullptr;
        double bd = 1e9;
        for (const auto& tc : targets) if (tc.home_threat && dist(tc.e->p, c.home) < bd) { bd = dist(tc.e->p, c.home); best = tc.e; }
        return best ? best->p : c.home;
    }();

    const Obj* carrier = nullptr;
    for (const auto* u : units) if (u->type == "CARRIER") { carrier = u; break; }

    int idx_units = 0;
    for (const auto* up : units) {
        const Obj& u = *up;
        const Prof p = profile(u);
        const Memo& memo = st.memo[std::string(u.id)];
        const int unit_index = idx_units++;
        (void)memo;
        auto hold_slot = [&](Pos center) {
            constexpr std::array<Pos, 12> positions{{{0,0},{2,0},{0,2},{-2,0},{0,-2},{2,2},
                                                      {-2,-2},{2,-2},{-2,2},{4,0},{0,4},{-4,0}}};
            for (std::size_t k = 0; k < positions.size(); ++k) {
                const Pos off = positions[(k + unit_index) % positions.size()];
                const Pos q{center.x + off.x, center.y + off.y};
                if (nav.goal_ok(q) && nav.traversable(q, mobility(u)) && !nav.blocked(q) &&
                        nav.route(u.p, q, mobility(u)) >= 0) return q;
            }
            return center;
        };
        auto deploy_here = [&]() -> bool {
            if (u.deployed) return false;
            if (!one_of(u.type, {"GGI", "E1", "GI"})) return false;
            const bool ggi = u.type == "GGI";
            bool contact = false, approach = false;
            for (const auto& e : c.enemies) {
                if (!e.online) continue;
                if (e.type == "DESO" && !is_air(e) && !is_ship(e) && dist(u.p, e.p) <= 7.5) return false;
                if (!compatible(p, e) || (!is_combat(e) && !is_building(e))) continue;
                const double range = ggi ? (is_building(e) ? 7.0 : 7.9) : 5.9;
                const double d = dist(u.p, e.p);
                if (d <= range) contact = true;
                else if (!st.pushing && is_combat(e) && !is_air(e) && !is_ship(e) &&
                        d <= (ggi ? 11.0 : 9.2)) approach = true;
            }
            if (!contact && !approach) return false;
            if (!ggi && st.pushing) return false;
            if (!contact && !(home_threat_active || local_threat_active)) return false;
            if (!contact && nearest_asset(u.p, assets) > 18.0 && dist(u.p, c.home) > 18.0) return false;
            Memo& m = st.memo[std::string(u.id)];
            if (c.frame - m.last_deploy_frame < 96) return true;
            if (m.deck_cell == u.p && c.frame - m.last_deploy_frame < 540) return false;
            auto it = idx.deploy.find(std::string(u.id));
            if (it == idx.deploy.end()) return false;
            book.add(*it->second, 890);
            m.last_deploy_frame = c.frame;
            m.deck_cell = u.p;
            return true;
        };

        if (guardian_ifv(u) || ifv_role(u) == IfvRole::Gun) {
            const Obj* close = nullptr;
            double gap = 1e9, reach = 0.;
            for (const auto& e : c.enemies) {
                if (!is_combat(e) || is_air(e) || is_ship(e)) continue;
                double danger = e.type == "GTGCAN" ? 15. : is_building(e) ? 6.2 : e.type == "DRON" ? 6.0 :
                    mind_control(e.type) ? 7. : e.category == "vehicle" ? 6.0 : 4.7;
                const double g = dist(u.p, e.p) - danger;
                if (g < gap) { gap = g; reach = danger; close = &e; }
            }
            const bool reloading = !(*u.j)["weaponReady"].boolean(true);
            if (close && (gap < -0.65 || (reloading && gap < 0.8))) {
                const double d = std::max(1.0, dist(u.p, close->p));
                const double length = std::clamp(reach + 2.7 - d, 2.5, 7.0);
                const Pos retreat{int(std::lround(u.p.x + (u.p.x - close->p.x) * length / d)),
                                  int(std::lround(u.p.y + (u.p.y - close->p.y) * length / d))};
                Pos q = nav.snap(clamp_pos(retreat), u.p, Move::Land, 4, false);
                if ((!q.valid() || dist(q, close->p) <= d + 1.) && gun)
                    q = nav.snap(stage, u.p, Move::Land, 5, false);
                if (q.valid() && dist(q, close->p) > d + 0.7 && move_to(u, q, false, 952)) continue;
            }
        }

        if (p.carrier) {
            const Obj* danger = nullptr;
            double clearance = 1e9;
            for (const auto& e : c.enemies) {
                if (!is_combat(e)) continue;
                const double reach = e.type == "GTGCAN" ? 17.5 : is_ship(e) && e.type != "AEGIS" ? 11.5 :
                    one_of(e.type, {"BEAG", "ORCA", "ZEP", "DISK"}) ? 10.5 : 0.0;
                if (reach == 0.) continue;
                const double left = dist(u.p, e.p) - reach;
                if (left < clearance) { clearance = left; danger = &e; }
            }
            if (danger && clearance < 0.0) {
                const auto away = clamp_pos(blend(u.p, danger->p, -50));
                Pos safe = nav.snap(away, u.p, Move::Water, 8, true);
                if (!safe.valid() || cheb(u.p, safe) < 2) {
                    safe = nav.snap(clamp_pos(blend(u.p, c.home, 30)), u.p, Move::Water, 10, true);
                }
                if (safe.valid()) move_to(u, safe, false, 930);
                continue;
            }
            const Obj* objective = nullptr;
            const Obj* fire = nullptr;
            double score = -1e9;
            for (const auto& t : targets) {
                if (!compatible(p, *t.e)) continue;
                const double d = dist(u.p, t.e->p);
                if (!objective || d < dist(u.p, objective->p) * 0.68) objective = t.e;
                if (d > 24.5 || !find_attack(u.id, t.e->id)) continue;
                auto aa = [](Str s) {
                    return one_of(s, {"NAFLAK", "NASAM", "YAGGUN", "HTK", "YTNK", "FV", "HYD", "AEGIS", "GGI", "FLAKT"});
                };
                double cover = 0.;
                for (const auto& e : c.enemies) {
                    if (&e != t.e && e.online && aa(e.type) && cheb(t.e->p, e.p) < 8)
                        cover += is_building(e) ? 1.2 : 0.65;
                }
                const double opening = aa(t.e->type) ? 330. :
                    t.e->type.ends_with("POWR") || t.e->type == "NANRCT" ? 420. : 0.;
                const double value = t.score + opening - d * 12.0 - 165. * cover;
                if (value > score) { score = value; fire = t.e; }
            }
            if (fire) { attack_obj(u, *fire, 850); continue; }
            const Pos tgt = objective ? objective->p : enemy_guess;
            const double td = std::max(1.0, dist(tgt, u.p));
            Pos stand{int(tgt.x + (u.p.x - tgt.x) * 21.0 / td), int(tgt.y + (u.p.y - tgt.y) * 21.0 / td)};
            Pos sw = nav.snap(clamp_pos(stand), u.p, Move::Water, 12, true);
            if (!objective && (!sw.valid() || cheb(u.p, sw) < 3))
                sw = nav.scout(u.p, Move::Water, enemy_guess, unit_index + 37);
            if (sw.valid()) move_to(u, sw, false, 550);
            continue;
        }
        if (p.aegis) {
            const Obj* airborne = nullptr;
            for (const auto& t : targets) {
                if (is_air(*t.e) && dist(u.p, t.e->p) <= 14.0 && find_attack(u.id, t.e->id)) {
                    airborne = t.e;
                    break;
                }
            }
            if (airborne) { attack_obj(u, *airborne, 920); continue; }
            const Obj* escort = carrier;
            if (!escort) {
                double best = 8.0;
                for (const auto* o : units) {
                    if (o == up || o->type == "AEGIS" || !is_ship(*o)) continue;
                    const double d = dist(u.p, o->p);
                    if (d < best) { best = d; escort = o; }
                }
            }
            if (escort && dist(u.p, escort->p) > 5.0) {
                const Pos g = nav.snap(escort->p, u.p, Move::Water, 6, true);
                if (g.valid()) move_to(u, g, false, 460);
            } else if (!escort) {
                Pos fw = nav.scout(u.p, Move::Water, enemy_guess, unit_index + 9);
                if (fw.valid()) move_to(u, fw, false, 380);
            }
            continue;
        }

        if (landGame && c.frame < st.retreatUntil && !u.deployed && dist(u.p, c.home) > 15.) {
            if (move_to(u, hold_slot(p.long_range ? backline : stage), false, 907)) continue;
        }

        if (deploy_here()) continue;

        bool handled = false;
        if (auto it = assigned.find(std::string(u.id)); it != assigned.end()) {
            const Obj& e = *it->second;
            const int prio = (nearest_asset(e.p, assets) <= 8.0 || e.p == c.enemyBase) ? 965 : 850;
            if (p.sapper && is_building(e)) {
                if (dist(u.p, e.p) <= 7.5 && u.has("plant_c4")) {
                    Memo& m = st.memo[std::string(u.id)];
                    if (m.last_target_pos != e.p || c.frame - m.last_attack_frame > (u.moving ? 240 : 64)) {
                        book.target(u, "plant_c4", e, 950);
                        m.last_target_pos = e.p;
                        m.last_attack_frame = c.frame;
                    }
                } else if (dist(u.p, e.p) <= 4.0) {
                    attack_obj(u, e, prio);
                } else handled = move_to(u, e.p, true, 870);
            } else if (p.siege && is_building(e) && dist(u.p, e.p) < 5.0) {
                handled = move_to(u, clamp_pos(blend(u.p, c.home, 35)), true, prio);
            } else {
                handled = attack_obj(u, e, prio);
            }
            if (p.sapper && is_building(e) && dist(u.p, e.p) <= 7.5) handled = true;
        }
        if (handled) continue;
        if (!p.carrier && !p.aegis) {
            const Obj* nearby = nullptr;
            double nearby_score = 1e9;
            for (const auto& e : c.enemies) {
                if (!e.online || !compatible(p, e) || damage_for(p, u.type, e) <= 0) continue;
                const double d = dist(u.p, e.p);
                if (d > shot_radius(c, u, e) + (is_building(e) ? 1.35 : 0.8)) continue;
                const double pref = d - (is_combat(e) ? 2.0 : 0.0) -
                    ((e.type == "DRON" || is_engineer(e.type)) ? 2.0 : 0.0);
                if (pref < nearby_score) { nearby_score = pref; nearby = &e; }
            }
            if (nearby && attack_obj(u, *nearby, 955)) continue;
        }
        {
            bool deso_here = false;
            for (const auto& e : c.enemies) {
                if (e.type == "DESO" && e.online && !is_air(e) && !is_ship(e) &&
                        dist(u.p, e.p) <= 6.8) { deso_here = true; break; }
            }
            if (u.deployed && one_of(u.type, {"GGI", "E1", "GI"}) && !deso_here) {
                bool pressure = false;
                const double hold_r = u.type == "GGI" ? 10.0 : 7.5;
                for (const auto& e : c.enemies) {
                    if (e.online && (is_combat(e) || is_building(e)) && compatible(p, e) &&
                            dist(u.p, e.p) <= hold_r) { pressure = true; break; }
                }
                if (pressure) continue;
            }
        }
        if ((naval_mode || c.mode == Mode::Wealth) && c.count("GAYARD") == 0 && one_of(u.type, {"ADOG", "GHOST"}))
            continue; // Preserve the dock scout's mission until construction has a clear site.

        const Obj* cur = current_target_obj(u);
        if (cur && compatible(p, *cur) && c.frame - memo.goal_frame < 220) {
            const double cd = dist(u.p, cur->p);
            const bool chase_ok = is_building(*cur) || cd <= 16.0 || nearest_asset(cur->p, assets) <= 14.0;
            if (chase_ok) continue;
        }

        if (home_threat_active) {
            const bool recall = emergency || (!st.pushing && !naval_mode);
            if (recall && !(naval_mode && !is_ship(u) && !p.amphib)) {
                if (landGame && infantryWave >= 9 && !st.pushing) {
                    const double gap = std::max(1.,dist(c.home,threat_goal));
                    const Pos line = gun ? stage : blend(c.home,threat_goal,std::min(70,int(630./gap)));
                    if (!u.deployed || dist(u.p, line) > 10.) move_to(u,hold_slot(line),false,907);
                } else if (p.long_range && !st.pushing) move_to(u, hold_slot(backline), false, 900);
                else if (landGame && gun && dist(gun->p, threat_goal) > 13.0)
                    move_to(u, hold_slot(stage), true, 900);
                else move_to(u, threat_goal, true, 950);
                continue;
            }
        }

        const bool deep_ground_naval = naval_mode && !is_ship(u) && !p.amphib;
        if (is_ship(u)) {
            if ((u.type == "DEST" || u.type == "DLPH" || p.asw) && carrier && dist(u.p, carrier->p) > 7.0) {
                const Pos g = nav.snap(carrier->p, u.p, Move::Water, 7, true);
                if (g.valid()) move_to(u, g, true, 490);
            } else {
                const double d = dist(u.p, enemy_guess);
                Pos fw = d > 16.0 ? firing_spot(u, enemy_guess, 12.0 + (unit_index % 4), 13) : Pos{};
                if (!fw.valid() || cheb(fw, u.p) < 3)
                    fw = nav.scout(u.p, Move::Water, enemy_guess, unit_index + 1);
                if (!fw.valid()) fw = nav.snap(clamp_pos(blend(u.p, enemy_guess, 35)), u.p, Move::Water, 12, true);
                if (fw.valid()) move_to(u, fw, true, 540);
            }
            continue;
        }

        if (deep_ground_naval) {
            Pos g = nav.snap(clamp_pos(blend(c.home, enemy_guess, 6)), c.home, Move::Land, 6, true);
            move_to(u, g.valid() ? g : c.home, false, 470);
            continue;
        }

        if (st.pushing) {
            if (p.long_range) {
                bool screened = false;
                for (const auto* o : units) {
                    if (o == up || profile(*o).long_range || is_ship(*o)) continue;
                    if (dist(o->p, u.p) <= 10.0) { screened = true; break; }
                }
                if (!screened) {
                    const Obj* nearest_front = nullptr;
                    double nd = 1e9;
                    for (const auto* o : units) {
                        if (o == up || profile(*o).long_range || is_ship(*o)) continue;
                        const double d = dist(o->p, u.p);
                        if (d < nd) { nd = d; nearest_front = o; }
                    }
                    if (nearest_front) { const Pos g = nav.snap(nearest_front->p, u.p, mobility(u), 6, true); move_to(u, g.valid() ? g : backline, true, 690); }
                    else move_to(u, backline, true, 650);
                } else {
                    const double desired = u.type == "V3" ? 13.0 : 7.0;
                    const double td = std::max(1.0, dist(push_pos, c.home));
                    Pos stand = clamp_pos({int(push_pos.x + (c.home.x - push_pos.x) * desired / td),
                                           int(push_pos.y + (c.home.y - push_pos.y) * desired / td)});
                    const Pos s = nav.snap(stand, u.p, mobility(u), 8, true);
                    move_to(u, s.valid() ? s : stand, true, 700);
                }
            } else if (p.sapper) {
                if (!raid_miner && c.enemyBase.valid()) move_to(u, push_pos, true, 720);
                else move_to(u, push_pos, true, 700);
            } else if (cleanup) {
                const bool sweep = unit_index % 5 == 0 || cheb(u.p, push_pos) < 14;
                Pos target = push_pos;
                if (!sweep) {
                    const int stagger = (unit_index % 7 - 3) * 2;
                    if (std::abs(push_pos.x-c.home.x) >= std::abs(push_pos.y-c.home.y)) target.y += stagger;
                    else target.x += stagger;
                    if (move_to(u, clamp_pos(target), true, 720)) continue;
                }
                Pos s = nav.scout(u.p, mobility(u), push_pos, 17 + unit_index * 5 + c.frame / 1800);
                if (s.valid()) move_to(u, s, true, 680);
                else if (c.frame >= 23500) {
                    const int direction = (unit_index + c.frame / 2400) & 3;
                    Pos flank{center.x + (direction == 0 ? 45 : direction == 1 ? -45 : 0),
                              center.y + (direction == 2 ? 45 : direction == 3 ? -45 : 0)};
                    move_to(u, clamp_pos(flank), true, 675);
                } else move_to(u, push_pos, true, 670);
            } else {
                move_to(u, push_pos, true, 760);
            }
            continue;
        }

        const bool early = c.frame >= 500 && c.frame < 8500;
        if (early && std::string(u.id) == scout_id && c.enemies.empty() && !c.enemyBase.valid()) {
            Pos s = nav.scout(u.p, mobility(u), enemy_guess, 3);
            if (s.valid()) { move_to(u, s, c.frame >= 1800, c.frame >= 1800 ? 610 : 360); continue; }
        }
        if (early && std::string(u.id) == scout_id && c.frame >= 1800 && main_count >= 2 && !p.long_range) {
            const Pos raid_goal = raid_miner ? raid_miner->p : push_pos;
            move_to(u, raid_goal, true, 620);
            continue;
        }
        if (p.long_range) { move_to(u, hold_slot(backline), false, 470); continue; }
        Pos anchor = stage;
        if (landGame && !st.pushing && one_of(u.type, {"GGI", "E1", "GI", "FLAKT", "ADOG", "DOG"})) {
            const Obj* miner = nullptr;
            double md = 1e9;
            for (const auto& o : c.units) {
                if (!is_miner(o.type)) continue;
                const double d = dist(u.p, o.p);
                if (d < md) { md = d; miner = &o; }
            }
            if (miner && md <= 30.0) {
                const Pos s = nav.snap(clamp_pos(blend(miner->p, enemy_guess, 8)),
                    u.p, mobility(u), 6, true);
                if (s.valid() && !nav.blocked(s) && nav.goal_ok(s)) anchor = s;
            }
        }
        move_to(u, hold_slot(anchor), false, 450);
    }
}

} // namespace bot
