// eco.h — opening, placement, production, rally and repairs.
#pragma once

#include "world.h"

namespace polaris {

inline bool has_conyard(const World& w) {
    for (const Obj& b : w.step.buildings) {
        if (b.bk == BK_CONYARD) return true;
    }
    return false;
}

inline int count_kind(const World& w, BKind k) {
    int n = 0;
    for (const Obj& b : w.step.buildings) {
        if (b.bk == k) ++n;
    }
    for (const Prod& p : w.step.production) {
        if (p.category == "building" && building_kind(p.type) == k) ++n;
    }
    return n;
}

inline int count_type(const World& w, std::string_view type) {
    int n = 0;
    for (const Obj& u : w.step.units) {
        if (u.type == type && !w.is_foreign(u)) ++n;
    }
    for (const Obj& b : w.step.buildings) {
        if (b.type == type) ++n;
    }
    return n;
}

inline int count_units(const World& w, std::string_view type, std::string_view lane) {
    int n = 0;
    for (const Obj& u : w.step.units) {
        if (u.type == type && !w.is_foreign(u)) ++n;
    }
    for (const Prod& p : w.step.production) {
        if (p.category == lane && p.type == type) n += 1 + p.queued;
    }
    return n;
}

inline bool lane_busy(const World& w, std::string_view cat) {
    for (const Prod& p : w.step.production) {
        if (p.category == cat && (p.state == "building" || p.state == "paused")) return true;
    }
    return false;
}

inline bool lane_ready(const World& w, std::string_view cat) {
    for (const Prod& p : w.step.production) {
        if (p.category == cat && p.state == "ready") return true;
    }
    return false;
}

inline const Action* find_produce(const World& w, std::string_view cat, std::string_view type) {
    for (const Action& a : w.step.actions) {
        if (a.kind == "produce" && a.category == cat && a.type == type) return &a;
    }
    return nullptr;
}

// Approximate rule costs; only used to decide what is affordable and in which order.
inline int cost_of(std::string_view t) {
    if (t == "NAPOWR") return 600;
    if (t == "NANRCT") return 1000;
    if (t == "NAREFN") return 2000;
    if (t == "NAHAND") return 500;
    if (t == "NAWEAP") return 2000;
    if (t == "NARADR") return 1000;
    if (t == "NATECH") return 2000;
    if (t == "NADEPT") return 800;
    if (t == "NAINDP") return 2500;
    if (t == "NACLON") return 2000;
    if (t == "NAMISL") return 5000;
    if (t == "NAFLAK") return 900;
    if (t == "TESLA") return 1500;
    if (t == "NALASR") return 500;
    if (t == "NABNKR") return 500;
    if (t == "SCHP") return 1000;
    if (t == "DTRUCK") return 2500;
    if (t == "NAWALL") return 10;
    if (t == "E2") return 100;
    if (t == "DOG") return 200;
    if (t == "FLAKT") return 300;
    if (t == "SHK") return 500;
    if (t == "IVAN") return 600;
    if (t == "BORIS") return 1200;
    if (t == "SENGINEER") return 500;
    if (t == "DESO") return 400;
    if (t == "TERROR") return 500;
    if (t == "HARV") return 1400;
    if (t == "HTNK") return 900;
    if (t == "HTK") return 500;
    if (t == "APOC") return 1750;
    if (t == "V3") return 500;
    if (t == "ZEP") return 2000;
    if (t == "DRON") return 500;
    if (t == "TTNK") return 1200;
    if (t == "SMCV") return 3000;
    return 1000;
}

inline bool ore_near(const World& w, int x, int y, int r) {
    for (int c : w.ore) {
        if (cheb(cell_x(c), cell_y(c), x, y) <= r) return true;
    }
    return false;
}

// ------------------------------------------------------------------- opening
// The MCV walks to a deploy site that was verified to leave room for a whole base.  The engine
// offers no way to pack the conyard up again, so the choice is final; only when every site has
// failed does the bot fall back to deploying wherever the conyard happens to fit.
inline bool opening_fallback(World& w, OrderBook& ob, const Obj& mcv, UnitMem& m) {
    for (const Action& a : w.step.actions) {
        if (a.kind == "deploy" && a.unit == mcv.id && ob.candidate(a)) {
            w.deploy_sent = true;
            w.deploy_step = w.step_no;
            return true;
        }
    }
    if (w.mcv_tx < 0 || m.stuck >= 8) {
        int best = -1;
        double bs = 1e18;
        for (int y = mcv.y - 12; y <= mcv.y + 12; ++y) {
            for (int x = mcv.x - 12; x <= mcv.x + 12; ++x) {
                if ((x == mcv.x && y == mcv.y) || !w.in_playable(x, y)) continue;
                const int c = cell_of(x, y);
                if (!(w.flags[c] & F_NOW) || !w.known_passable(c)) continue;
                if (w.flags[c] & (F_BLD | F_OBJ | F_ROCK)) continue;
                int bad = 0;
                for (int dy = -1; dy <= 1; ++dy) {
                    for (int dx = -1; dx <= 1; ++dx) {
                        if (!inside(x + dx, y + dy)) {
                            ++bad;
                            continue;
                        }
                        const int fc = cell_of(x + dx, y + dy);
                        if (!(w.flags[fc] & F_VIS)) ++bad;
                        if (w.flags[fc] & (F_BLD | F_OBJ | F_ROCK) || w.kind[fc] == 3 || w.is_ore(fc)) ++bad;
                    }
                }
                const double s = bad * 10.0 + 0.5 * std::sqrt(static_cast<double>(sqdist(x, y, w.cen_x, w.cen_y)));
                if (s < bs) {
                    bs = s;
                    best = c;
                }
            }
        }
        if (best < 0) return false;
        w.mcv_tx = cell_x(best);
        w.mcv_ty = cell_y(best);
        m.stuck = 0;
    }
    if (w.step_no - m.last_order >= 6 && (mcv.caps & C_MARCH) && w.march_ok(w.mcv_tx, w.mcv_ty)) {
        if (ob.request("march", mcv.id, w.mcv_tx, w.mcv_ty)) m.last_order = w.step_no;
    }
    return false;
}

inline bool handle_opening(World& w, OrderBook& ob) {
    if (has_conyard(w)) {
        w.deploy_sent = false;
        w.mcv_tx = w.mcv_ty = -1;
        if (w.conyard_step < 0) w.conyard_step = w.step_no;
        return false;
    }
    const Obj* mcv = nullptr;
    for (const Obj& u : w.step.units) {
        if ((u.info.flags & TF_MCV) && !w.is_foreign(u)) mcv = &u;
    }
    if (!mcv) return false;
    if (w.deploy_sent) {
        if (w.step_no - w.deploy_step < 20) return false;
        w.deploy_sent = false;
    }
    UnitMem& m = w.units[mcv->id];
    const bool moved = mcv->x != w.mcv_last_x || mcv->y != w.mcv_last_y;
    w.mcv_last_x = mcv->x;
    w.mcv_last_y = mcv->y;
    w.mcv_stall = moved ? 0 : w.mcv_stall + 1;
    ++w.mcv_site_steps;

    auto deploy_now = [&]() {
        for (const Action& a : w.step.actions) {
            if (a.kind == "deploy" && a.unit == mcv->id && ob.candidate(a)) {
                w.deploy_sent = true;
                w.deploy_step = w.step_no;
                return true;
            }
        }
        return false;
    };
    auto next_site = [&]() {
        ++w.site_i;
        w.mcv_jiggle = w.mcv_jiggle_wait = w.mcv_stall = w.mcv_site_steps = 0;
        w.mcv_tx = w.mcv_ty = -1;
        if (w.site_i < static_cast<int>(w.sites.size())) {
            w.site_x = w.sites[w.site_i].first;
            w.site_y = w.sites[w.site_i].second;
            w.site_dist = w.site_dists[w.site_i];
        } else {
            w.site_x = w.site_y = -1;
        }
    };
    if (w.site_x < 0 && w.site_i < static_cast<int>(w.sites.size())) {
        w.site_x = w.sites[w.site_i].first;
        w.site_y = w.sites[w.site_i].second;
    }
    // A replacement MCV (the first conyard was destroyed) does not walk to the original site:
    // the base is in the way.  It deploys wherever the footprint fits.
    if (w.conyard_step >= 0) {
        // the engine is still walking the new MCV out of the war factory
        if (in_factory(m, *mcv, w.step_no)) return false;
        return opening_fallback(w, ob, *mcv, m);
    }
    if (w.site_x >= 0) {
        const int d = cheb(mcv->x, mcv->y, w.site_x, w.site_y);
        if (d <= w.site_dist) {
            if (deploy_now()) return true;
            // the conyard does not fit on this exact cell: try its neighbours
            if (++w.mcv_jiggle_wait >= 8) {
                w.mcv_jiggle_wait = 0;
                static const int kOff[8][2] = {{0, 0}, {1, 0}, {0, 1}, {-1, 0},
                                               {0, -1}, {1, 1}, {-1, -1}, {2, 0}};
                const int r = 1 + w.mcv_jiggle / 8;
                const int k = w.mcv_jiggle % 8;
                ++w.mcv_jiggle;
                const int tx = w.site_x + r * kOff[k][0], ty = w.site_y + r * kOff[k][1];
                if (w.march_ok(tx, ty) && w.step_no - m.last_order >= 4) {
                    if (ob.request("march", mcv->id, tx, ty)) m.last_order = w.step_no;
                }
                if (w.mcv_jiggle > 40) next_site();
            }
            return false;
        }
        if (w.mcv_site_steps > 420 || w.mcv_stall >= 45) {
            next_site();
            return false;
        }
        if ((w.mcv_site_steps <= 1 || w.mcv_stall >= 10) && w.step_no - m.last_order >= 6 &&
            (mcv->caps & C_MARCH) && w.march_ok(w.site_x, w.site_y)) {
            if (ob.request("march", mcv->id, w.site_x, w.site_y)) m.last_order = w.step_no;
        }
        return false;
    }
    return opening_fallback(w, ob, *mcv, m);
}

// ----------------------------------------------------------------- placement
// Placement scoring: how good a candidate cell is for this building type.
inline double score_place(const World& w, const Action& a) {
    const Footprint fp = footprint_of(a.type);
    const BKind bk = building_kind(a.type);
    const int ax = a.x, ay = a.y;
    const int mx = ax + fp.w / 2, my = ay + fp.h / 2;
    double s = 0;
    for (int y = ay - 1; y <= ay + fp.h; ++y) {
        for (int x = ax - 1; x <= ax + fp.w; ++x) {
            if (!inside(x, y)) {
                s -= 40;
                continue;
            }
            const int c = cell_of(x, y);
            const std::uint8_t k = w.kind[c], f = w.flags[c];
            const bool inner = x >= ax && x < ax + fp.w && y >= ay && y < ay + fp.h;
            if (f & F_BLD) s -= inner ? 500 : 150;
            if (k == kUnknown) s -= inner ? 30 : 8;
            else if (k == 3) s -= inner ? 120 : 25;
            if (w.is_ore(c)) s -= inner ? 200 : (bk == BK_REFINERY ? 0 : 45);
            if (f & F_OBJ) s -= inner ? 60 : 10;
            if (f & F_ROCK) s -= inner ? 120 : 20;
        }
    }
    // A building placed on top of one of our own units hides it: the unit disappears from the
    // observation until the building is destroyed, and in one game two dozen riflemen spent the
    // second half of the match inside a war factory.  Other cells are preferred, but this is a
    // penalty and not a veto, so a full base can still be built.
    for (const Obj& u : w.step.units) {
        if (w.is_foreign(u)) continue;
        if (u.x >= ax && u.x < ax + fp.w && u.y >= ay && u.y < ay + fp.h) s -= 400;
    }
    const double d = std::sqrt(static_cast<double>(sqdist(mx, my, w.base_x, w.base_y)));
    double ideal = 8;
    switch (bk) {
        case BK_POWER: ideal = 5; break;
        case BK_REFINERY: ideal = 8; break;
        case BK_BARRACKS: ideal = 6; break;
        case BK_WAR: ideal = 8; break;
        case BK_RADAR: ideal = 7; break;
        case BK_TECH: ideal = 8; break;
        case BK_DEFENSE: ideal = 6; break;
        default: ideal = 8; break;
    }
    s -= 1.5 * std::fabs(d - ideal);
    double fx = w.cen_x - w.base_x, fy = w.cen_y - w.base_y;
    const double fl = std::sqrt(fx * fx + fy * fy);
    if (fl > 1) {
        fx /= fl;
        fy /= fl;
        const double proj = (mx - w.base_x) * fx + (my - w.base_y) * fy;
        if (bk == BK_DEFENSE) {
            s += 2.0 * std::min(proj, 9.0) - 0.5 * std::fabs(proj - 6.0);
        } else {
            s -= 1.0 * std::max(0.0, proj - 5.0);
        }
    }
    if (bk == BK_WAR || bk == BK_BARRACKS || bk == BK_REFINERY) {
        auto bad = [&](int x, int y) {
            if (!inside(x, y)) return 1;
            const int c = cell_of(x, y);
            if (w.flags[c] & (F_BLD | F_OBJ | F_ROCK)) return 1;
            const std::uint8_t k = w.kind[c];
            return (k == kUnknown || k == 3) ? 1 : 0;
        };
        int bad_s = 0, bad_n = 0;
        for (int r = 0; r < 3; ++r) {
            for (int x = ax; x < ax + fp.w; ++x) {
                bad_s += bad(x, ay + fp.h + r);
                bad_n += bad(x, ay - 1 - r);
            }
        }
        s -= 22.0 * std::min(bad_s, bad_n + 1);
    }
    if (bk == BK_REFINERY) {
        // A refinery earns nothing by being tidy: it earns by being next to a big ore field.
        // The distance term alone used to pick a spot beside the war factory while the only
        // field on the map was twenty cells away.
        int best = 99, near = 0, refn = 0, field = 0;
        for (const Obj& b : w.step.buildings) {
            if (b.bk == BK_REFINERY) ++refn;
        }
        for (int c : w.ore) {
            const int ox = cell_x(c), oy = cell_y(c);
            const int dx = std::max({ax - ox, 0, ox - (ax + fp.w - 1)});
            const int dy = std::max({ay - oy, 0, oy - (ay + fp.h - 1)});
            const int d = std::max(dx, dy);
            if (d < best) {
                best = d;
                field = w.ore_field[c];
            }
            if (cheb(ox, oy, mx, my) <= 9) ++near;
        }
        if (best < 99) s -= 8.0 * std::max(0, best - 3);
        s += 2.0 * std::min(near, 40);
        // The first refinery goes to the field next door, because a short walk is what pays in the
        // first minutes.  The second one goes to the biggest field that is still within reach: the
        // small field beside the base runs dry long before the harvesters do, and a second dock
        // next to it only makes the queue longer.
        if (refn >= 1 && field > 0) s += 1.0 * std::min(field, 160);
    }
    if (bk == BK_DEFENSE) {
        for (const Obj& b : w.step.buildings) {
            if (building_kind(b.type) != BK_DEFENSE) continue;
            if (cheb(b.x, b.y, ax, ay) < 3) s -= 40;
        }
        // A turret earns nothing by covering the construction yard: it earns by covering the
        // refinery and the road the harvesters take to the ore.  On hail-mary the only field is
        // fourteen cells from the yard and the enemy's base is thirty-seven, so turrets that
        // hug the yard watch the harvesters die.
        double best_pen = 1e18;
        for (const Obj& b : w.step.buildings) {
            if (b.bk != BK_REFINERY) continue;
            double ux = w.cen_x - b.x, uy = w.cen_y - b.y;
            const double ul = std::sqrt(ux * ux + uy * uy);
            if (ul > 1) {
                ux /= ul;
                uy /= ul;
            }
            const int px = b.x + static_cast<int>(std::lround(3 * ux));
            const int py = b.y + static_cast<int>(std::lround(3 * uy));
            best_pen = std::min(best_pen, 2.5 * cheb(ax, ay, px, py));
        }
        // ... and the ore itself: a harvester that dies on the field costs more than the turret
        // that would have covered it.  The point is the ore cell nearest to the yard, moved two
        // cells back toward it so that the turret does not sit on the ore.
        int fx = -1, fy = -1, fd = INT_MAX;
        for (int c : w.ore) {
            const int cx = cell_x(c), cy = cell_y(c);
            const int d = sqdist(cx, cy, w.base_x, w.base_y);
            if (d < fd) {
                fd = d;
                fx = cx;
                fy = cy;
            }
        }
        if (fx >= 0 && fd <= 30 * 30) {
            const int tx = w.base_x - fx, ty = w.base_y - fy;
            const int m = std::max(std::abs(tx), std::abs(ty));
            const int px = fx + (m > 0 ? tx * 2 / m : 0);
            const int py = fy + (m > 0 ? ty * 2 / m : 0);
            best_pen = std::min(best_pen, 2.0 * cheb(ax, ay, px, py));
        }
        if (best_pen < 1e17) s -= best_pen;
    }
    // never wall the war factory in: keep the two rows above and below its footprint clear
    for (const Obj& b : w.step.buildings) {
        if (b.bk != BK_WAR) continue;
        const Footprint wf = footprint_of(b.type);
        for (int r = 0; r < 2; ++r) {
            for (int x = b.x; x < b.x + wf.w; ++x) {
                for (int yy : {b.y + wf.h + r, b.y - 1 - r}) {
                    if (x >= ax && x < ax + fp.w && yy >= ay && yy < ay + fp.h) s -= 60;
                }
            }
        }
    }
    return s;
}

// Space for the war factory is reserved before anything else is placed.  The 4x3 factory is by
// far the hardest building to fit and a base that fills its buildable area with small buildings
// can never build tanks.  The reservation is recomputed from the candidate set on offer right
// before a building is placed, so it always reflects what the engine would actually accept.
inline bool plan_war_factory(World& w, const std::vector<const Action*>& cands) {
    if (cands.empty()) return false;
    std::fill(w.mask.begin(), w.mask.end(), 0);
    for (const Action* a : cands) {
        const Footprint fp = footprint_of(a->type);
        for (int y = a->y; y < a->y + fp.h; ++y) {
            for (int x = a->x; x < a->x + fp.w; ++x) {
                if (inside(x, y)) w.mask[cell_of(x, y)] = 1;
            }
        }
    }
    auto free_cell = [&](int x, int y) {
        if (!inside(x, y)) return false;
        const int c = cell_of(x, y);
        return w.mask[c] != 0 && (w.flags[c] & F_BLD) == 0;
    };
    std::vector<int> anchors;
    for (int ay = w.base_y - 18; ay <= w.base_y + 18; ++ay) {
        for (int ax = w.base_x - 18; ax <= w.base_x + 18; ++ax) {
            bool ok = true;
            for (int y = ay; y < ay + 3 && ok; ++y) {
                for (int x = ax; x < ax + 4; ++x) {
                    if (!free_cell(x, y)) {
                        ok = false;
                        break;
                    }
                }
            }
            if (ok) anchors.push_back(cell_of(ax, ay));
        }
    }
    if (anchors.size() < 2) return false;  // nothing to spare: the ready building takes it
    int others = 0;
    for (const Action* a : cands) {
        if (building_kind(a->type) != BK_WAR) ++others;
    }
    auto overlaps = [&](const Action* a, int bx, int by) {
        const Footprint fp = footprint_of(a->type);
        for (int y = a->y; y < a->y + fp.h; ++y) {
            for (int x = a->x; x < a->x + fp.w; ++x) {
                if (x >= bx && x < bx + 4 && y >= by && y < by + 3) return true;
            }
        }
        return false;
    };
    int best = -1;
    double bs = -1e18;
    for (int c : anchors) {
        const int ax = cell_x(c), ay = cell_y(c);
        int blocked = 0;
        for (const Action* a : cands) {
            if (building_kind(a->type) != BK_WAR && overlaps(a, ax, ay)) ++blocked;
        }
        if (others > 0 && blocked >= others) continue;  // would leave the ready building no room
        int south = 0, north = 0, room = 0;
        for (int r = 0; r < 2; ++r) {
            for (int x = ax; x < ax + 4; ++x) {
                if (inside(x, ay + 3 + r) && !(w.flags[cell_of(x, ay + 3 + r)] & F_BLD)) ++south;
                if (inside(x, ay - 1 - r) && !(w.flags[cell_of(x, ay - 1 - r)] & F_BLD)) ++north;
            }
        }
        for (int y = ay - 2; y < ay + 5; ++y) {
            for (int x = ax - 2; x < ax + 6; ++x) {
                if (free_cell(x, y)) ++room;
            }
        }
        const double d = std::sqrt(static_cast<double>(sqdist(ax + 2, ay + 1, w.base_x, w.base_y)));
        const double s = room + 2.0 * std::max(south, north) - 4.0 * std::fabs(d - 8.0) - 25.0 * blocked;
        if (s > bs) {
            bs = s;
            best = c;
        }
    }
    if (best < 0) return false;
    // a plan was found: replace whatever was reserved before
    std::fill(w.resv.begin(), w.resv.end(), 0);
    const int bx = cell_x(best), by = cell_y(best);
    for (int y = by; y < by + 3; ++y) {
        for (int x = bx; x < bx + 4; ++x) {
            if (inside(x, y)) w.resv[cell_of(x, y)] = 1;
        }
    }
    w.resv_anchor = best;
    return true;
}

// The engine's place candidates are a superset of the valid ones: they may overlap our own
// buildings, and a candidate that does is never used.
inline bool place_blocked(const World& w, const Action& a) {
    const Footprint fp = footprint_of(a.type);
    const bool war = building_kind(a.type) == BK_WAR;
    for (int y = a.y; y < a.y + fp.h; ++y) {
        for (int x = a.x; x < a.x + fp.w; ++x) {
            if (!inside(x, y)) return true;
            const int c = cell_of(x, y);
            if (w.flags[c] & F_BLD) return true;
            if (!war && w.resv[c]) return true;
        }
    }
    // A building placed on top of one of our own vehicles hides it until the building is
    // destroyed: the tank cannot be ordered, does not shoot and does not count in the army, and
    // one game lost a heavy tank that way for the whole match.  Infantry are only priced out of
    // the way (see score_place); a vehicle is never built upon.
    for (const Obj& u : w.step.units) {
        if (u.info.cls == 1 || w.is_foreign(u)) continue;
        if (u.x >= a.x && u.x < a.x + fp.w && u.y >= a.y && u.y < a.y + fp.h) return true;
    }
    return false;
}

// Last resort when a ready building has no room anywhere: sell the least important building.
inline void sell_for_space(World& w, OrderBook& ob) {
    const Obj* victim = nullptr;
    for (const Obj& b : w.step.buildings) {
        if (b.bk == BK_DEFENSE) {
            victim = &b;
            break;
        }
    }
    if (!victim) {
        for (const Obj& b : w.step.buildings) {
            if (b.bk == BK_BARRACKS) {
                victim = &b;
                break;
            }
        }
    }
    if (!victim) return;
    for (const Action& a : w.step.actions) {
        if (a.kind == "sell" && a.unit == victim->id) {
            ob.candidate(a);
            return;
        }
    }
}

inline void handle_placement(World& w, OrderBook& ob) {
    const bool b_ready = lane_ready(w, "building");
    const bool d_ready = lane_ready(w, "defense");
    if (b_ready && w.bld_ready_since < 0) w.bld_ready_since = w.step_no;
    if (!b_ready) w.bld_ready_since = -1;
    if (d_ready && w.def_ready_since < 0) w.def_ready_since = w.step_no;
    if (!d_ready) w.def_ready_since = -1;
    if (!b_ready && !d_ready) {
        w.no_place_steps = 0;
        return;
    }
    for (const Obj& b : w.step.buildings) {
        if (b.bk == BK_WAR) w.war_done = true;
    }
    if (w.war_done) {
        std::fill(w.resv.begin(), w.resv.end(), 0);
        w.resv_anchor = -1;
    }
    std::vector<const Action*> cands;
    bool any_building = false;
    for (const Action& a : w.step.actions) {
        if (a.kind != "place" || a.x < 0 || a.y < 0) continue;
        cands.push_back(&a);
        if (a.category == "building") any_building = true;
    }
    if (any_building && !w.war_done) plan_war_factory(w, cands);
    const Action* best = nullptr;
    double bs = -1e18;
    auto pick = [&]() {
        best = nullptr;
        bs = -1e18;
        for (int pass = 0; pass < 2; ++pass) {
            const char* cat = pass == 0 ? "building" : "defense";
            if (pass == 0 ? !b_ready : !d_ready) continue;
            for (const Action* a : cands) {
                if (a->category != cat || place_blocked(w, *a)) continue;
                double s = score_place(w, *a);
                if (building_kind(a->type) == BK_WAR && w.resv_anchor >= 0 &&
                    cell_of(a->x, a->y) == w.resv_anchor) {
                    s += 1000;
                }
                if (s > bs) {
                    bs = s;
                    best = a;
                }
            }
            if (best) break;
        }
    };
    pick();
    // the reservation itself blocks everything: give it up rather than stall for ever
    if (!best && w.resv_anchor >= 0 && b_ready && w.step_no - w.bld_ready_since > 150) {
        std::fill(w.resv.begin(), w.resv.end(), 0);
        w.resv_anchor = -1;
        pick();
    }
    if (!best) {
        if (++w.no_place_steps > 120) {
            w.no_place_steps = 0;
            sell_for_space(w, ob);
        }
        return;
    }
    w.no_place_steps = 0;
    // a terrible spot is worth waiting for a better one, but not for ever
    const int since = best->category == "building" ? w.bld_ready_since : w.def_ready_since;
    if (bs < -350 && w.step_no - since < 40) return;
    ob.candidate(*best);
}

// ---------------------------------------------------------------- production
inline std::string want_building(const World& w, bool* essential = nullptr) {
    if (essential) *essential = false;
    int power = 0, nrct = 0, refn = 0, hand = 0, weap = 0, radar = 0, tech = 0, depot = 0, ind = 0, silo = 0;
    for (const Obj& b : w.step.buildings) {
        switch (b.bk) {
            case BK_POWER:
                if (ends_with(b.type, "NRCT")) ++nrct; else ++power;
                break;
            case BK_REFINERY: ++refn; break;
            case BK_BARRACKS: ++hand; break;
            case BK_WAR: ++weap; break;
            case BK_RADAR: ++radar; break;
            case BK_TECH: ++tech; break;
            case BK_DEPOT: ++depot; break;
            case BK_IND: ++ind; break;
            case BK_SUPER: ++silo; break;
            default: break;
        }
    }
    for (const Prod& p : w.step.production) {
        if (p.category != "building") continue;
        switch (building_kind(p.type)) {
            case BK_POWER:
                if (ends_with(p.type, "NRCT")) ++nrct; else ++power;
                break;
            case BK_REFINERY: ++refn; break;
            case BK_BARRACKS: ++hand; break;
            case BK_WAR: ++weap; break;
            case BK_RADAR: ++radar; break;
            case BK_TECH: ++tech; break;
            case BK_DEPOT: ++depot; break;
            case BK_IND: ++ind; break;
            case BK_SUPER: ++silo; break;
            default: break;
        }
    }
    const int margin = w.step.power_out - w.step.power_drain;
    // a second refinery is worth building even when the field is a long walk away: on hail-mary
    // the seat-1 spawn has no ore at all within eighteen cells
    const bool ore_ok = ore_near(w, w.base_x, w.base_y, 30);
    struct Cand {
        const char* type;
        bool cond;
        bool must;  // the base cannot do without it: it may take the money a tank is waiting for
    };
    // War factory before barracks: the strongest sparring bot opens the same way, and a tank
    // is worth more than a rifleman when the enemy is already at the gate.  The second refinery
    // comes before the second power plant: it pays for itself with the harvester it brings.
    // With a full treasury the second refinery comes before the war factory: it brings a free
    // harvester and doubles the income just when the first tanks are being paid for, which is
    // how the strongest sparring bot reaches six harvesters by step 500.  With a small treasury
    // the war factory has to come first, or the first tank waits for income that a single
    // harvester cannot deliver in time.
    const bool rich = w.start_credits >= 9000;
    // Hail-mary holds less than two hundred cells of ore for both sides: the fields are empty
    // long before a second refinery has paid for itself, and the strongest sparring bot opens
    // that map with five tanks and no second refinery at all.  So on an ore-poor map the war
    // factory comes third and the second refinery waits for the money a tank needs; on a rich
    // map the refinery still comes first, because it brings a free harvester.
    const bool close = w.static_ore.size() < 300;
    // When the enemy's army is the bigger one, money that goes into a building is a tank that
    // does not exist: only what the base cannot do without still takes the money.
    const bool behind = w.army_str < w.enemy_army_str;
    const long long credits = w.step.credits;
    // tanks already built or on the line: an ore-poor map wants four of them before it pays for
    // a second dock
    int tanks = 0;
    for (const Obj& u : w.step.units) {
        if (u.info.cls == 2 && (u.info.flags & TF_COMBAT) && !w.is_foreign(u)) ++tanks;
    }
    for (const Prod& p : w.step.production) {
        if (p.category == "vehicle" && p.type != "HARV" && p.type != "SMCV") ++tanks;
    }
    const Cand cands[] = {
        {"NAPOWR", power + nrct == 0, true},
        {"NAREFN", refn == 0, true},
        {"NAHAND", hand == 0 && rich && !close, true},
        {"NAREFN", refn < 2 && ore_ok && rich && !close, true},
        {"NAWEAP", weap == 0, true},
        {"NAHAND", hand == 0, true},
        {"NAPOWR", margin < 30, true},
        // the second refinery is an investment that pays for itself within a minute: on a wide
        // map it may take the money a tank is waiting for, or a base with one harvester never
        // gets a second; on a close map the tanks come first
        // A base that is outnumbered does not catch up by starving its army - but only while the
        // bank is empty: with money to spare the second dock and the second factory are free, and
        // one game sat on twenty thousand credits behind a single factory.
        {"NAREFN", refn < 2 && ore_ok && (!close || tanks >= 4),
         !close && (!behind || credits > 4000) && rich},
        {"NAPOWR", margin < 80, false},
        // A second factory is the only way to turn a healthy income into tanks faster: one
        // factory turns out a tank every hundred steps, and a base that earns twice that sits on
        // its credits.  It is bought out of money that is already in the bank, so it never delays
        // a tank, and it is worth having on an ore-poor map as well - the strongest sparring bot
        // opens hail-mary with three of them.
        // On an ore-poor map a second factory is not worth its price before the first tank column
        // has left: the treasury there is the whole economy, and two thousand credits spent on a
        // factory are two tanks that never reach the tempo wave.  With six thousand in the bank
        // that is no longer true - one factory turns out a tank every forty steps, and a bank that
        // cannot be spent is worth nothing.
        {"NAWEAP", weap < 2 && ((refn >= 2 && credits > 2500) || credits > 6000), true},
        {"NAWEAP", weap < 3 && credits > 9000, true},
        {"NARADR", radar == 0 && refn >= 2 && credits > 4000, false},
        {"NATECH", tech == 0 && radar > 0 && credits > 5000, false},
        {"NADEPT", depot == 0 && credits > 6000, false},
        {"NAINDP", ind == 0 && credits > 9000, false},
        {"NANRCT", nrct == 0 && margin < 100 && credits > 5000, false},
    };
    (void)silo;
    for (const Cand& c : cands) {
        if (c.cond && find_produce(w, "building", c.type)) {
            if (essential) *essential = c.must;
            return c.type;
        }
    }
    return {};
}

// Two lasers and two tesla coils are the whole defence budget: turrets cost the army its
// money, and a base that spends its income on them loses to the first tank column.  Flak is
// only built once an enemy aircraft has really been seen.
inline std::string want_defense(const World& w) {
    if (count_kind(w, BK_REFINERY) == 0) return {};
    // A turret that is shot down and built again is a tank that never existed: one besieged base
    // rebuilt thirteen lasers while its army stayed at two tanks.
    if (w.def_built >= 9) return {};
    const long long credits = w.step.credits;
    const bool war = count_kind(w, BK_WAR) > 0;
    const bool threat = w.base_threat(22);
    int lasr = 0, tesla = 0, flak = 0;
    auto tally = [&](std::string_view type) {
        if (type == "NALASR") ++lasr;
        else if (type == "TESLA") ++tesla;
        else if (type == "NAFLAK") ++flak;
    };
    for (const Obj& b : w.step.buildings) tally(b.type);
    for (const Prod& p : w.step.production) {
        if (p.category == "defense") tally(p.type);
    }
    // the first two lasers go up as soon as the refinery stands - they are cheap and they are
    // what keeps the harvesters alive; everything else waits for the war factory, because
    // defences also eat the buildable area and the money for the first tanks
    if (!war && !threat && lasr >= 2) return {};
    if (credits < 1500 && !threat && lasr >= 2) return {};
    const int margin = w.step.power_out - w.step.power_drain;
    const char* type = nullptr;
    // A base that has been under attack for a quarter of the game gets a thicker shell: the
    // turrets are cheaper than the harvesters and the factories they keep alive.
    const bool besieged = w.threat_steps > 400 || w.raids >= 3;
    const int tesla_cap = w.threat_steps > 800 ? 4 : (besieged ? 3 : 2);
    if (lasr < 2) type = "NALASR";  // cheap and needs no power: the early base defence
    else if (tesla < tesla_cap && war && margin > 60 && credits > 1500) type = "TESLA";
    else if (flak < 3 && w.seen_air && margin > 60 && credits > 1500) type = "NAFLAK";
    else if (lasr < (besieged ? 4 : 2) && (credits > 5000 || besieged)) type = "NALASR";
    if (!type || !find_produce(w, "defense", type)) return {};
    return type;
}

inline std::string want_infantry(const World& w) {
    int e2 = count_units(w, "E2", "infantry");
    int flakt = count_units(w, "FLAKT", "infantry");
    int shk = count_units(w, "SHK", "infantry");
    int eng = count_units(w, "SENGINEER", "infantry");
    int total = 0;
    for (const Obj& u : w.step.units) {
        if (u.info.cls == 1 && !w.is_foreign(u)) ++total;
    }
    for (const Prod& p : w.step.production) {
        if (p.category == "infantry") total += 1 + p.queued;
    }
    const bool air = w.air_threat();
    // A small squad and no more: 114 conscripts and 25 shock troopers were bought in one game,
    // a quarter of everything the base earned, and none of it ever held a line.  On an ore-poor
    // map the squad is smaller still: every rifleman is a ninth of the tank the base cannot
    // afford, and the turrets around the refinery do the work the squad used to do.
    const bool close = w.static_ore.size() < 300;
    int cap = close ? 4 : 6;
    // A squad that keeps dying is a leak, not a defence: sixty-five riflemen bought in one game
    // cost seven tanks, and the turrets around the refinery do the work the squad was doing.
    // After two dozen the lane stops replacing them.
    if (w.inf_built >= 16) cap = 0;
    // Engineers only for oil derricks that have actually been seen: the static table lists
    // things that are not derricks at all, and an engineer with nothing to capture is five
    // hundred credits of nothing.  One more may try for an enemy building when the base is rich.
    int oil_free = 0;
    for (const Obj& n : w.step.neutrals) {
        if (n.bk != BK_OIL) continue;
        bool mine = false;
        for (const Obj& b : w.step.buildings) {
            if (cheb(b.x, b.y, n.x, n.y) <= 2) mine = true;
        }
        if (!mine) ++oil_free;
    }
    int want_eng = std::min(2, oil_free) + (!w.enemy_blds.empty() && w.step.credits > 3000 ? 1 : 0);
    // an engineer that dies on the way is five hundred credits gone, and the enemy keeps the
    // derrick: after three of them the lane stops sending more
    if (w.eng_built >= 3) want_eng = 0;
    if (total >= cap + want_eng) return {};
    const char* type = nullptr;
    // Riflemen are the cheapest answer to a tank and cost a ninth of one; shock troopers are
    // five times the price, so only two are kept.
    if (air && flakt < 2) type = "FLAKT";
    else if (e2 < 4) type = "E2";
    else if (eng < want_eng && w.step.credits > 1200) type = "SENGINEER";
    else if (shk < 1 && w.shk_built < 2) type = "SHK";
    else return {};
    return find_produce(w, "infantry", type) ? std::string(type) : std::string{};
}

// The vehicle lane carries the economy and the army: harvesters first, then tanks.  Infantry
// are built in the gaps by handle_production, never out of money that a tank is waiting for.
inline std::string want_vehicle(const World& w) {
    const int refn = count_kind(w, BK_REFINERY);
    if (refn == 0) return {};
    // the construction yard is gone: a new MCV brings it back
    if (count_kind(w, BK_CONYARD) == 0 && count_units(w, "SMCV", "vehicle") == 0 && w.step.credits > 3200) {
        return find_produce(w, "vehicle", "SMCV") ? std::string("SMCV") : std::string{};
    }
    const int harv = count_units(w, "HARV", "vehicle");
    const int htnk = count_units(w, "HTNK", "vehicle");
    const int htk = count_units(w, "HTK", "vehicle");
    const int apoc = count_units(w, "APOC", "vehicle");
    const int v3 = count_units(w, "V3", "vehicle");
    const bool tech = count_kind(w, BK_TECH) > 0;
    const bool air = w.air_threat() || w.seen_air;
    const char* type = nullptr;
    const bool close = w.static_ore.size() < 300;  // ore-poor map: the first fight decides it
    const bool behind = w.army_str < w.enemy_army_str;  // the enemy's army is the bigger one
    // On an ore-poor map the fight is decided in the first ten minutes: two harvesters, then
    // four tanks, then the rest of the economy.  A base that opens hail-mary with six harvesters
    // is overrun before its first tank column is ready.
    // ... and a base that is being shot at wants guns before anything else
    const int tank_floor = w.base_threat(24) ? 6 : (close ? 4 : 2);
    // A small treasury cannot afford three harvesters before its first tank: the free one the
    // refinery brings is the economy, and every further thousand credits is a tank that does not
    // exist.
    const int harv_first = close ? 2 : (w.start_credits < 8000 ? 2 : 3);
    if (harv < harv_first) type = "HARV";                     // the economy comes first
    else if (htnk < (close ? 2 : 1)) type = "HTNK";           // ... but never without a gun
    else if (harv < 4 && !close && w.start_credits >= 8000) type = "HARV";  // a dead economy comes first
    else if (htnk < tank_floor) type = "HTNK";
    else if (harv < (close ? 3 : 4)) type = "HARV";
    // The economy is what pays for the army: a base whose tanks are outnumbered does not catch
    // up by starving its harvesters.  On hail-mary that mistake cost the game - three harvesters
    // against six, no credits from the tenth minute on, and no wave ever strong enough to leave.
    else if (!close && harv < (behind ? 5 : 6)) type = "HARV";   // six is the most a base can keep busy
    else if (air && htk < 3) type = "HTK";
    else if (tech && v3 < 2 && w.step.credits > 2000) type = "V3";  // outranges base defences
    else if (tech && apoc * 2 < htnk && w.step.credits > 2500) type = "APOC";
    else type = "HTNK";
    // A harvester the bank cannot pay for is no reason to stand still: one game lost its army
    // that way - its only harvester died, and the lane waited two hundred steps for a second one
    // it could not afford while the enemy's tanks walked in.  A gun it can afford comes first.
    if (type && std::string_view(type) == "HARV" && w.step.credits < cost_of("HARV") &&
        w.step.credits >= cost_of("HTNK")) {
        type = "HTNK";
    }
    return find_produce(w, "vehicle", type) ? std::string(type) : std::string{};
}

// Items of one production category that are in the queue: one per row that is being built,
// paused or waiting to be picked up, plus everything queued behind it.
inline int lane_items(const World& w, std::string_view cat) {
    int n = 0;
    for (const Prod& p : w.step.production) {
        if (p.category != cat) continue;
        if (p.state == "building" || p.state == "paused" || p.state == "ready") n += 1 + p.queued;
        else n += std::max(p.queued, 1);
    }
    return n;
}

inline void handle_production(World& w, OrderBook& ob) {
    // Production survives the loss of the construction yard as long as a factory stands.
    bool conyard = false, factory = false;
    for (const Obj& b : w.step.buildings) {
        if (b.bk == BK_CONYARD) conyard = true;
        else if (b.bk == BK_WAR || b.bk == BK_BARRACKS) factory = true;
    }
    if (!conyard && !factory) return;
    long long budget = w.step.credits;
    auto spend = [&](long long c) {
        if (budget < c) return false;
        budget -= c;
        return true;
    };
    int war = 0, hand = 0;
    for (const Obj& b : w.step.buildings) {
        if (b.bk == BK_WAR) ++war;
        else if (b.bk == BK_BARRACKS) ++hand;
    }

    // A factory that stands idle while money is available is wasted time, so the unit lanes are
    // topped up to one item per factory.
    std::string vwant, iwant, dwant;
    if (war > 0 && lane_items(w, "vehicle") < war && !ob.lane_used("vehicle")) vwant = want_vehicle(w);
    if (hand > 0 && lane_items(w, "infantry") < hand && !ob.lane_used("infantry")) iwant = want_infantry(w);
    if (!lane_busy(w, "defense") && !lane_ready(w, "defense")) dwant = want_defense(w);

    // The vehicle lane must never starve.  Riflemen are cheap enough to be bought the instant
    // they are affordable, and they would eat the money for the next harvester or tank for
    // ever; so everything cheaper than a tank has to leave a tank's price behind.  The one
    // exception is an attack on the base, when a hundred credits of infantry is worth more
    // than the tank it delays.
    long long save = 0;
    if (!vwant.empty()) save = cost_of(vwant);
    else {
        for (const Prod& p : w.step.production) {
            if (p.category == "vehicle" && (p.state == "building" || p.state == "paused")) {
                save = std::max(save, static_cast<long long>(cost_of(p.type)));
            }
        }
    }

    // Buildings: the four a base cannot do without, and a power plant when the base is browning
    // out, come before any tank; every later building has to leave a tank's price behind, or
    // the war factory spends the whole game paused at thirty per cent.
    bool must = false;
    std::string bwant;
    if (conyard && !lane_busy(w, "building") && !lane_ready(w, "building")) bwant = want_building(w, &must);
    const bool threat = w.base_threat(24);
    // A factory that starts a new tank the moment it can afford one never lets the money for a
    // refinery or a tesla coil accumulate: on hail-mary the base sat on one refinery and two
    // tanks for twenty minutes that way.  So when the next building is out of reach, the unit
    // lanes stand still for two minutes and let the credits pile up.
    // The window ends the moment the building is bought, so a rich base pays for it within a
    // minute and a poor one waits a little longer; it is capped so that the army is never held
    // back for more than a fifth of a cycle.
    const bool bsave = !bwant.empty() && !must && budget < cost_of(bwant);
    const bool dsave_want = bwant.empty() && !dwant.empty() && budget < cost_of(dwant);
    // It never opens while the enemy's army is the bigger one: on ice the base built four power
    // plants, a radar, a tech centre and two tesla coils that way while its five tanks met eight.
    const bool behind = w.army_str < w.enemy_army_str;
    if ((bsave || dsave_want) && !threat && !behind && w.step_no >= w.save_until &&
        w.step_no - w.save_started >= 300) {
        w.save_started = w.step_no;
        w.save_until = w.step_no + 150;
    }
    if (behind && w.step_no < w.save_until) w.save_until = w.step_no;
    const bool saving = w.step_no < w.save_until && !threat;
    if (saving) {
        vwant.clear();
        iwant.clear();
    }
    const long long need = saving ? 0 : save;
    if (!bwant.empty() && (must || budget >= cost_of(bwant) + need) && spend(cost_of(bwant))) {
        if (const Action* a = find_produce(w, "building", bwant)) ob.candidate(*a, "building");
        if (!must) w.save_until = w.step_no;
    }
    // the first two lasers and the first few riflemen are cheap enough to be worth their
    // price even when a tank is waiting for the money
    int lasr = 0, inf = 0, tanks = 0;
    for (const Obj& b : w.step.buildings) {
        if (b.type == "NALASR") ++lasr;
    }
    for (const Obj& u : w.step.units) {
        if (w.is_foreign(u)) continue;
        if (u.info.cls == 1) ++inf;
        else if (u.info.cls == 2 && (u.info.flags & TF_COMBAT)) ++tanks;
    }
    for (const Prod& p : w.step.production) {
        if (p.category == "defense" && p.type == "NALASR") ++lasr;
        else if (p.category == "infantry") ++inf;
        else if (p.category == "vehicle" && p.type != "HARV" && p.type != "SMCV") ++tanks;
    }
    const long long dsave = (lasr < 2 || saving) ? 0 : save;
    // riflemen may only take a tank's money while there is no tank at all to wait for
    const long long isave = (inf < 4 && tanks == 0 && w.enemy_army_str < 8) ? 0 : save;

    if (!vwant.empty() && spend(cost_of(vwant) - 150)) {
        if (const Action* a = find_produce(w, "vehicle", vwant)) ob.candidate(*a, "vehicle");
    }
    // under attack only the first two lasers may take the money a tank is waiting for
    if (!dwant.empty() && ((threat && lasr < 2) || budget >= cost_of(dwant) + dsave) && spend(cost_of(dwant))) {
        if (const Action* a = find_produce(w, "defense", dwant)) ob.candidate(*a, "defense");
        ++w.def_built;
        if (saving) w.save_until = w.step_no;
    }
    // under attack a small squad of riflemen is worth having even at the tank's expense, but
    // only a small one: a base that answers every raid with fresh infantry never fields a tank
    if (!iwant.empty() &&
        ((threat && inf < 4 && tanks == 0 && w.enemy_army_str < 8) || budget >= cost_of(iwant) + isave) &&
        spend(cost_of(iwant))) {
        if (const Action* a = find_produce(w, "infantry", iwant)) ob.candidate(*a, "infantry");
        if (iwant == "SENGINEER") ++w.eng_built;
        else ++w.inf_built;
        if (iwant == "SHK") ++w.shk_built;
    }
}

// --------------------------------------------------------------------- rally
// Keep the rally point of each factory a short, safe hop from the building: the cell must be
// sampled in this step, passable and within reach of the building.
// Rally points are deliberately not used.  The engine rejects a set_rally request whose target
// cell is not drivable, and nothing in the observation says which cells those are (the frozen
// lake on ice is reported as ordinary ground), while a rejected request forfeits the match.
// Freshly built units are ordered to the staging point by the military code instead.
inline void handle_rally(World& w, OrderBook& ob) {
    (void)w;
    (void)ob;
}

// ------------------------------------------------------------------ repairs
inline void handle_repairs(World& w, OrderBook& ob) {
    if (w.step.credits < 1200) return;
    for (const Obj& b : w.step.buildings) {
        if (b.health >= 100) continue;
        auto it = w.blds.find(b.id);
        if (it == w.blds.end()) continue;
        BldMem& m = it->second;
        if (m.repair_sent) {
            // still damaged: if nothing changed the wrench is probably off, toggle it again
            if (b.health > m.repair_health || w.step_no - m.repair_step < 40) continue;
        }
        for (const Action& a : w.step.actions) {
            if (a.kind == "repair" && a.unit == b.id) {
                if (ob.candidate(a)) {
                    m.repair_sent = true;
                    m.repair_step = w.step_no;
                    m.repair_health = b.health;
                }
                break;
            }
        }
    }
}

}  // namespace polaris
