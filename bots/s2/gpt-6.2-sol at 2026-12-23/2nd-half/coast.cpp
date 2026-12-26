#include "bot.hpp"

#include <algorithm>
#include <cmath>
#include <string>
#include <unordered_map>
#include <unordered_set>
#include <vector>

namespace bot {
namespace {

enum class ThreatKind { None, Transport, Sub, Siege, Air, Raider, Engineer, Ground };

constexpr int kCapAir = 1;
constexpr int kCapSub = 2;
constexpr int kCapShip = 4;
constexpr int kCapGround = 8;

bool transport_type(Str t) {
    return one_of(t, {"LCRF", "SAPC", "YHVR"});
}

bool sub_type(Str t) {
    return one_of(t, {"SUB", "BSUB", "DLPH", "TYPH"});
}

ThreatKind classify(const Obj& e) {
    if (transport_type(e.type)) return ThreatKind::Transport;
    if (sub_type(e.type)) return ThreatKind::Sub;
    if (one_of(e.type, {"DRED", "CARRIER"})) return ThreatKind::Siege;
    if (is_air(e) && (is_combat(e) || e.type == "SHAD")) return ThreatKind::Air;
    if (e.type == "DEST") return ThreatKind::Raider;
    if (is_engineer(e.type)) return ThreatKind::Engineer;
    if (!is_building(e) && !is_air(e) && !is_ship(e) && is_combat(e))
        return ThreatKind::Ground;
    return ThreatKind::None;
}

int needed_cap(ThreatKind k) {
    switch (k) {
        case ThreatKind::Transport: return kCapShip;
        case ThreatKind::Sub: return kCapSub;
        case ThreatKind::Siege: return kCapShip;
        case ThreatKind::Air: return kCapAir;
        case ThreatKind::Raider: return kCapShip;
        case ThreatKind::Engineer: return kCapGround;
        case ThreatKind::Ground: return kCapGround;
        default: return 0;
    }
}

int unit_cap(const Obj& u) {
    const Str t = u.type;
    if (t == "AEGIS") return kCapAir;
    if (t == "GGI") return kCapAir | kCapGround;
    if (t == "FV") return kCapAir | kCapGround;
    if (t == "DEST") return kCapShip | kCapSub | kCapGround;
    if (t == "DLPH") return kCapShip | kCapSub;
    if (t == "CARRIER") return kCapShip;
    if (one_of(t, {"TANY", "GHOST", "SEAL"})) return kCapShip | kCapGround;
    if (one_of(t, {"E1", "GI", "ADOG", "DOG", "MTNK", "ROBO", "SREF", "APOC", "MGTK", "HTNK"}))
        return kCapGround;
    return 0;
}

bool loaded_transport(const Obj& u) {
    if (!one_of(u.type, {"LCRF", "SHAD"}) || !u.j) return false;
    int occ = int((*u.j)["occupants"].integer(-1));
    if (occ < 0 && (*u.j)["passengers"].is_array())
        occ = int((*u.j)["passengers"].array().size());
    return occ > 0;
}

double legal_radius(const Ctx& c, const Obj& u, const Obj& e) {
    const Str t = u.type;
    if (t == "CARRIER") return 25.0;
    if (t == "AEGIS") return 12.5;
    if (t == "DEST") return 8.4;
    if (t == "DLPH") return 6.4;
    if (t == "FV") return 7.0;
    if (t == "GGI") return is_air(e) ? 8.2 : (u.deployed ? 8.0 : 5.2);
    if (one_of(t, {"TANY", "GHOST", "SEAL"})) return is_ship(e) ? 1.8 : 6.0;
    double r = 0.0;
    if (const auto* rule = c.rules.type(t)) {
        const int pr = int((*rule)["primaryRange"].integer(0));
        const int sr = int((*rule)["secondaryRange"].integer(0));
        if (pr > 0) r = std::max(r, pr / 256.0);
        if (sr > 0) r = std::max(r, sr / 256.0);
    }
    if (r <= 0.0) r = 5.6;
    return std::clamp(r, 1.5, 26.0) + 0.6;
}

bool in_legal_range(const Ctx& c, const Obj& u, const Obj& e) {
    if (u.j && (*u.j)["target"].string() == e.id &&
        ((*u.j)["targetInRange"].boolean(false) || (*u.j)["canFireAtTarget"].boolean(false)))
        return true;
    return dist(u.p, e.p) <= legal_radius(c, u, e);
}

bool can_chase(const Obj& u, ThreatKind k) {
    if (u.type == "CARRIER" || is_air(u)) return false;
    if (u.deployed) return false;
    if (k == ThreatKind::Air && u.type != "AEGIS" && u.type != "GGI" && u.type != "FV")
        return false;
    if (is_building(u) || is_mcv(u.type) || is_miner(u.type) || is_engineer(u.type))
        return false;
    return u.has("march") || u.has("move");
}

double asset_radius(ThreatKind k, int assetKind) {
    switch (k) {
        case ThreatKind::Transport:
            return assetKind == 0 ? 30.0 : assetKind == 1 ? 14.0 : assetKind == 2 ? 22.0 : 14.0;
        case ThreatKind::Sub:
            return assetKind == 0 ? 26.0 : assetKind == 1 ? 14.0 : assetKind == 2 ? 24.0 : 14.0;
        case ThreatKind::Siege:
            return assetKind == 0 ? 30.0 : assetKind == 1 ? 28.0 : assetKind == 2 ? 28.0 : 16.0;
        case ThreatKind::Air:
            return assetKind == 0 ? 24.0 : assetKind == 1 ? 14.0 : assetKind == 2 ? 16.0 : 16.0;
        case ThreatKind::Raider:
            return assetKind == 0 ? 18.0 : assetKind == 1 ? 12.0 : assetKind == 2 ? 13.0 : 14.0;
        case ThreatKind::Engineer:
            return assetKind == 0 ? 18.0 : assetKind == 1 ? 10.0 : assetKind == 2 ? 10.0 : 12.0;
        case ThreatKind::Ground:
            return assetKind == 0 ? 18.0 : assetKind == 1 ? 8.0 : assetKind == 2 ? 10.0 : 10.0;
        default:
            return 0.0;
    }
}

int base_priority(ThreatKind k) {
    switch (k) {
        case ThreatKind::Transport: return 985;
        case ThreatKind::Sub: return 981;
        case ThreatKind::Siege: return 980;
        case ThreatKind::Air: return 975;
        case ThreatKind::Raider: return 970;
        case ThreatKind::Engineer: return 964;
        case ThreatKind::Ground: return 955;
        default: return 0;
    }
}

double chase_distance(const Ctx& c, const Obj& u, ThreatKind k) {
    double base = 36.0;
    switch (k) {
        case ThreatKind::Transport: base = 38.0; break;
        case ThreatKind::Sub: base = 32.0; break;
        case ThreatKind::Siege: base = 40.0; break;
        case ThreatKind::Air: base = 28.0; break;
        case ThreatKind::Raider: base = 32.0; break;
        case ThreatKind::Engineer: base = 16.0; break;
        case ThreatKind::Ground: base = 14.0; break;
        default: break;
    }
    if (c.frame < 6000) base = std::min(base, 24.0);
    const Move mv = mobility(u);
    if (mv == Move::Foot)
        base = std::min(base, (k == ThreatKind::Air || k == ThreatKind::Transport) ? 18.0 : 12.0);
    else if (mv == Move::Land)
        base = std::min(base, (k == ThreatKind::Air || k == ThreatKind::Transport) ? 18.0 : 14.0);
    else if (mv == Move::Amphibious)
        base = std::min(base, 24.0);
    return base;
}

std::string pair_key(Str a, Str b) {
    std::string k(a);
    k.push_back('\x1f');
    k.append(b.data(), b.size());
    return k;
}

bool issue_attack(Book& b,
                  const std::unordered_map<std::string, const Value*>& idx,
                  const Obj& u, const Obj& e, int prio) {
    const auto it = idx.find(pair_key(u.id, e.id));
    if (it != idx.end()) {
        b.add(*it->second, prio);
        return true;
    }
    return false;
}

bool issue_toward(const Nav& nav, Book& b, const Obj& u, Pos goal,
                  bool attackMove, int prio, double maxDist, int& wpBudget) {
    if (!goal.valid()) return false;
    if (attackMove) {
        if (!u.has("attack_march") && !u.has("attack_move") && !u.has("march") && !u.has("move"))
            return false;
    } else if (!u.has("march") && !u.has("move")) {
        return false;
    }
    const Move mv = mobility(u);
    Pos dest = goal;
    if (!nav.goal_ok(dest) || !nav.traversable(dest, mv, false)) {
        Pos s = nav.snap(dest, u.p, mv, 8, false);
        if (!s.valid()) s = nav.snap(dest, u.p, mv, 8, true);
        if (!s.valid()) return false;
        dest = s;
    }
    if (!nav.goal_ok(dest)) return false;
    const int dx = std::abs(u.p.x - dest.x);
    const int dy = std::abs(u.p.y - dest.y);
    const int oct = 10 * std::max(dx, dy) + 4 * std::min(dx, dy);
    if (oct > int(maxDist * 10.0)) return false;
    const int rc = nav.route(u.p, dest, mv);
    if (rc < 0 || rc > oct * 2 + 80) return false;
    if (cheb(u.p, dest) <= 1) return false;
    Pos g = dest;
    if (cheb(u.p, dest) > 10 && wpBudget > 0) {
        const Pos wp = nav.waypoint(u.p, dest, mv, mv == Move::Water ? 12 : 10);
        if (wp.valid() && wp != u.p) {
            g = wp;
            --wpBudget;
        }
    }
    if (!g.valid() || g == u.p || !nav.goal_ok(g)) return false;
    b.march(u, g, attackMove, prio);
    return true;
}

struct Well {
    Pos p{-1, -1};
    bool own = false;
    bool neutral = false;
    bool enemy = false;
    int seen = -100000;
};

struct CoastMemo {
    struct Commit { int frame = -100000; Pos p; bool firing = false; };
    struct Contact { Pos p; int frame = -100000; };
    int tick = -1;
    int frame = -1;
    bool transportSeen = false;
    int lastTransportFrame = -100000;
    std::vector<Well> wells;
    std::unordered_map<std::string, Commit> last;
    std::unordered_map<std::string, Contact> transports;
};

CoastMemo& memo() {
    static CoastMemo m;
    return m;
}

void note_well(CoastMemo& m, Pos p, bool own, bool neutral, bool enemy, int frame) {
    if (!p.valid()) return;
    for (auto& w : m.wells) {
        if (cheb(w.p, p) > 2) continue;
        w.p = p;
        if (own) { w.own = true; w.neutral = false; w.enemy = false; }
        else if (enemy) { w.own = false; w.neutral = false; w.enemy = true; }
        else if (neutral) { w.own = false; w.neutral = true; w.enemy = false; }
        w.seen = frame;
        return;
    }
    if (m.wells.size() >= 24) return;
    m.wells.push_back({p, own, neutral && !own && !enemy, enemy, frame});
}

struct Asset {
    Pos p;
    int kind = 0;
};

struct Threat {
    const Obj* e = nullptr;
    ThreatKind kind = ThreatKind::None;
    int prio = 0;
    double assetDist = 1e9;
    bool nearWell = false;
    bool nearLcrf = false;
    Pos intercept;
};

Str current_target(const Obj& u) {
    return u.j ? (*u.j)["target"].string() : Str{};
}

} // namespace

void coast(const Ctx& c, const Nav& nav, Book& book) {
    if (c.mode != Mode::Naval && c.mode != Mode::Wealth) return;
    CoastMemo& M = memo();
    if (c.tick == 0 || c.frame == 0 || c.tick < M.tick || c.frame < M.frame)
        M = CoastMemo{};
    M.tick = c.tick;
    M.frame = c.frame;
    if (c.tick % 128 == 0) {
        std::erase_if(M.last, [&](const auto& kv) { return c.frame - kv.second.frame > 4500; });
        std::erase_if(M.transports, [&](const auto& kv) { return c.frame - kv.second.frame > 900; });
    }

    for (const auto& o : c.neutrals)
        if (o.type == "CAOILD" && !o.constructing)
            note_well(M, o.p, false, true, false, c.frame);
    for (const auto& b : c.buildings)
        if (b.type == "CAOILD")
            note_well(M, b.p, true, false, false, c.frame);
    for (const auto& e : c.enemies) {
        if (e.type == "CAOILD")
            note_well(M, e.p, false, false, true, c.frame);
        if (transport_type(e.type)) {
            M.transportSeen = true;
            M.lastTransportFrame = c.frame;
        }
    }

    std::vector<Asset> assets;
    assets.reserve(c.buildings.size() + 16);
    auto add_asset = [&](Pos p, int kind) {
        if (!p.valid()) return;
        for (const auto& a : assets)
            if (a.kind == kind && cheb(a.p, p) <= 2) return;
        assets.push_back({p, kind});
    };
    add_asset(c.home, 0);
    for (const auto& b : c.buildings) {
        if (b.constructing) continue;
        if (b.type == "CAOILD") add_asset(b.p, 2);
        else if (!is_mcv(b.type)) add_asset(b.p, 1);
    }
    for (const auto& w : M.wells)
        if (w.own || w.neutral) add_asset(w.p, 2);
    for (const auto& u : c.units)
        if (loaded_transport(u)) add_asset(u.p, 3);

    std::unordered_map<std::string, const Value*> attackIdx;
    for (const auto& a : c.v["actions"].array()) {
        const Str kind = a["kind"].string();
        if (kind != "attack" && kind != "force_attack") continue;
        const Str actor = a["unit"].string();
        const Str target = a["target"].string();
        if (actor.empty() || target.empty() || !c.enemy(target)) continue;
        const std::string k = pair_key(actor, target);
        auto it = attackIdx.find(k);
        if (it == attackIdx.end()) attackIdx.emplace(k, &a);
        else if (kind == "attack") it->second = &a;
    }

    std::vector<Threat> threats;
    threats.reserve(c.enemies.size());
    for (const auto& e : c.enemies) {
        const ThreatKind k = classify(e);
        if (k == ThreatKind::None) continue;
        Threat t;
        t.e = &e;
        t.kind = k;
        bool near = false;
        t.intercept = e.p;
        for (const auto& a : assets) {
            const double d = dist(e.p, a.p);
            if (d > asset_radius(k, a.kind)) continue;
            near = true;
            t.assetDist = std::min(t.assetDist, d);
            if (a.kind == 2) t.nearWell = true;
            if (a.kind == 3) t.nearLcrf = true;
        }
        if (c.mode == Mode::Naval && k == ThreatKind::Transport && c.home.valid()) {
            auto& old = M.transports[std::string(e.id)];
            const double toward = old.p.valid() ? dist(old.p,c.home) - dist(e.p,c.home) : 0.;
            const double homeD = dist(e.p,c.home);
            if (homeD <= 49. && toward >= 0.4 && c.frame - old.frame <= 150) {
                near = true;
                t.assetDist = std::min(t.assetDist, homeD - 6.);
                const int mx = std::clamp((e.p.x-old.p.x) * 2,-5,5);
                const int my = std::clamp((e.p.y-old.p.y) * 2,-5,5);
                const Pos q{e.p.x+mx,e.p.y+my};
                if (q.valid() && nav.goal_ok(q)) t.intercept=q;
            }
            if (!old.p.valid() || old.p != e.p || c.frame-old.frame >= 56) old={e.p,c.frame};
        }
        if (!near) continue;
        t.prio = base_priority(k);
        if (t.nearLcrf) t.prio = std::min(985, t.prio + 2);
        if (t.nearWell) t.prio = std::min(985, t.prio + 1);
        threats.push_back(t);
    }
    std::sort(threats.begin(), threats.end(), [](const Threat& a, const Threat& b) {
        if (a.prio != b.prio) return a.prio > b.prio;
        if (a.assetDist != b.assetDist) return a.assetDist < b.assetDist;
        return a.e->id < b.e->id;
    });
    if (threats.size() > 8) threats.resize(8);

    const int maxActors = c.frame < 6000 ? 4 : 7;
    const int maxMoves = c.frame < 6000 ? 2 : 3;
    int totalActors = 0;
    int movedActors = 0;
    int wpBudget = 4;
    std::unordered_set<std::string> used;

    if (c.mode == Mode::Naval && c.frame < 28500) {
        const bool emergencyLanding = std::any_of(threats.begin(),threats.end(),[](const Threat& t) {
            return t.kind == ThreatKind::Transport && t.assetDist < 14.0;
        });
        for (const auto& u : c.units) {
            if (emergencyLanding || movedActors >= 3 || u.type != "DEST" || u.hp < 20 || !u.has("march")) continue;
            double foes = 0., allies = 0.;
            const Obj* closest = nullptr;
            double cd = 99.;
            for (const auto& e : c.enemies) {
                const double d = dist(u.p,e.p);
                if (!sub_type(e.type) || d > 14.) continue;
                foes += e.type == "BSUB" ? 1.7 : 1.;
                if (d < cd) { cd=d; closest=&e; }
            }
            if (!closest || cd > 10.0) continue;
            for (const auto& z : c.units) {
                if (!one_of(z.type, {"DEST", "DLPH"}) || dist(u.p,z.p) > 10.) continue;
                allies += (z.type == "DLPH" ? 1.5 : 1.0) * (0.40 + 0.60 * std::clamp(z.hp,10,100)/100.);
            }
            if (foes <= allies * 0.88 + (u.hp >= 80 ? 0.22 : -0.10)) continue;
            const double d = std::max(1.,cd);
            const Pos away{int(std::lround(u.p.x + (u.p.x-closest->p.x)*7.0/d)),
                           int(std::lround(u.p.y + (u.p.y-closest->p.y)*7.0/d))};
            Pos q = nav.snap(away,u.p,Move::Water,7,false);
            if (!q.valid() || dist(q,closest->p) < cd + 2.)
                q = nav.water_sidestep(u.p,c.home,c.tick / 9 + 39);
            if (!q.valid() || dist(q,closest->p) < cd + 2.) continue;
            auto& recent = M.last[std::string(u.id)];
            if (recent.p.valid() && cheb(recent.p,q) <= 3 && c.frame-recent.frame < 120) book.keep(u,989);
            else if (issue_toward(nav,book,u,q,false,989,23.,wpBudget)) recent={c.frame,q,false};
            else continue;
            used.insert(std::string(u.id));
            ++movedActors;
        }
    }

    for (const auto& t : threats) {
        if (!t.e || totalActors >= maxActors) break;
        const int need = needed_cap(t.kind);
        if (!need) continue;
        int maxHere = 1;
        if (t.kind == ThreatKind::Transport) maxHere = 3;
        else if (t.kind == ThreatKind::Sub || t.kind == ThreatKind::Siege ||
                 t.kind == ThreatKind::Air || t.kind == ThreatKind::Raider)
            maxHere = 2;
        if (c.frame < 6000) maxHere = std::min(maxHere, t.kind == ThreatKind::Transport ? 2 : 1);

        struct Cand {
            const Obj* u = nullptr;
            bool inRange = false;
            double score = 0.0;
        };
        std::vector<Cand> cands;
        cands.reserve(c.units.size());
        for (const auto& u : c.units) {
            if (u.type.empty() || !is_combat(u) || !u.online || u.constructing) continue;
            if (used.contains(std::string(u.id))) continue;
            if ((unit_cap(u) & need) == 0) continue;
            const bool inR = in_legal_range(c, u, *t.e);
            if (inR && !attackIdx.contains(pair_key(u.id, t.e->id))) continue;
            if (!inR && (!can_chase(u, t.kind) || movedActors >= maxMoves)) continue;
            double score = dist(u.p, t.e->p);
            if (inR) score -= 1000.0;
            if (current_target(u) == t.e->id) score -= 30.0;
            cands.push_back({&u, inR, score});
        }
        std::sort(cands.begin(), cands.end(), [](const Cand& a, const Cand& b) {
            return a.score < b.score;
        });
        int usedHere = 0;
        for (const auto& cd : cands) {
            if (usedHere >= maxHere || totalActors >= maxActors) break;
            const Obj& u = *cd.u;
            auto& recent = M.last[std::string(u.id)];
            if (cd.inRange) {
                const bool same = current_target(u) == t.e->id ||
                    (recent.firing && recent.p.valid() && cheb(recent.p, t.e->p) <= 2 && c.frame - recent.frame < 64);
                if (same) book.keep(u, t.prio);
                else {
                    if (!issue_attack(book, attackIdx, u, *t.e, t.prio)) continue;
                    recent = {c.frame, t.e->p, true};
                }
                used.insert(std::string(u.id));
                ++usedHere;
                ++totalActors;
            } else {
                if (movedActors >= maxMoves) continue;
                if (!recent.firing && recent.p.valid() && cheb(recent.p, t.e->p) <= 4 &&
                        c.frame - recent.frame < (u.moving ? 176 : 72)) book.keep(u, t.prio);
                else {
                    const double chase = t.kind == ThreatKind::Transport && mobility(u) == Move::Water ?
                        std::max(29.,chase_distance(c,u,t.kind)) : chase_distance(c,u,t.kind);
                    if (!issue_toward(nav, book, u, t.intercept, true, t.prio, chase, wpBudget)) continue;
                    recent = {c.frame, t.e->p, false};
                }
                used.insert(std::string(u.id));
                ++usedHere;
                ++totalActors;
                ++movedActors;
            }
        }
    }

    if (M.transportSeen && c.home.valid() && c.count("DEST") >= (c.mode == Mode::Wealth ? 4 : 2) &&
            c.frame - M.lastTransportFrame < 4300) {
        const Obj* held = nullptr;
        double best = 1e9;
        for (const auto& u : c.units) {
            if (u.type != "DEST" || !u.online || used.contains(std::string(u.id))) continue;
            if (!u.has("guard") && !u.has("stop") && !u.has("march") && !u.has("move")) continue;
            const double d = dist(u.p, c.home);
            if (d < best) {
                best = d;
                held = &u;
            }
        }
        if (held) {
            Pos anchor = nav.snap(c.home, held->p, Move::Water, 16, false);
            if (!anchor.valid()) anchor = nav.snap(c.home, held->p, Move::Water, 24, false);
            if (!anchor.valid()) anchor = nav.snap(c.home, held->p, Move::Water, 32, false);
            if (!anchor.valid()) anchor = nav.snap(c.home, held->p, Move::Water, 28, true);
            if (anchor.valid()) {
                auto& recent = M.last[std::string(held->id)];
                if (cheb(held->p, anchor) <= 3) {
                    if (held->moving && held->has("guard") && c.frame - recent.frame >= 100) {
                        book.self(*held, "guard", 900);
                        recent = {c.frame, anchor, false};
                    } else book.keep(*held, 900);
                } else {
                    if (recent.p == anchor && c.frame - recent.frame < (held->moving ? 190 : 100)) book.keep(*held, 900);
                    else if (issue_toward(nav, book, *held, anchor, false, 900, 60.0, wpBudget))
                        recent = {c.frame, anchor, false};
                }
            }
        }
    }

    const bool soviet = one_of(c.enemyCountry,{"Arabs","Russians","Africans","Confederation"});
    // A SEAL is the local answer to passengers already ashore. A destroyer
    // screening the water cannot stop infantry that have reached our refinery.
    if (c.mode == Mode::Naval && c.home.valid() && c.frame >= 3150 && c.frame <= 14200 &&
            (soviet || M.transportSeen) && (c.count("TANY") == 0 || c.enemyNear > 1.0)) {
        const Obj* guard = nullptr;
        const Obj* transport = nullptr;
        for (const auto& t : threats)
            if (t.kind == ThreatKind::Transport && dist(c.home,t.e->p) <= 33.) { transport=t.e; break; }
        for (const auto& u : c.units) {
            if (!one_of(u.type,{"GHOST","TANY"}) || used.contains(std::string(u.id)) || u.hp < 45) continue;
            if (cheb(u.p,c.home) > 25 || !u.has("march")) continue;
            if (!guard || d2(c.home,u.p) < d2(c.home,guard->p)) guard=&u;
        }
        if (guard) {
            Pos direction = transport ? transport->p : nav.center();
            if (!direction.valid()) direction=c.rally;
            Pos raw = blend(c.home,direction, transport ? 42 : 15);
            const Pos q = nav.snap(raw,c.home,Move::Foot,8,false);
            if (q.valid() && nav.route(guard->p,q,Move::Amphibious) >= 0) {
                auto& recent = M.last[std::string(guard->id)];
                if (cheb(guard->p,q) <= 3 || (recent.p.valid() && cheb(recent.p,q) <= 3 && c.frame-recent.frame < 150))
                    book.keep(*guard, 918);
                else if (issue_toward(nav,book,*guard,q,true,923,30.,wpBudget))
                    recent = {c.frame,q,false};
            }
        }
    }
}

} // namespace bot
