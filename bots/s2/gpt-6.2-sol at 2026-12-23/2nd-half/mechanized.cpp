#include "bot.hpp"

#include <algorithm>
#include <climits>
#include <iterator>
#include <string>
#include <unordered_map>
#include <unordered_set>
#include <utility>
#include <vector>

namespace bot {
namespace {

constexpr int kHandshake = 180;
constexpr int kKeepPrio = 985;

struct Memo {
    int lastTick = -1, lastFrame = -1, lastPrune = -100000;
    std::unordered_map<std::string, std::pair<int, std::string>> board;
    struct Crew { IfvRole role; std::string id; };
    std::unordered_map<std::string, Crew> crew;
    struct Stage { int frame = -100000; Pos goal{-1, -1}; };
    std::unordered_map<std::string, Stage> stage;
};

Memo& mechanism() {
    static Memo memo;
    return memo;
}

int occupancy(const Obj& u, int& cap, int& used) {
    if (!u.j) return -1;
    const Value& j = *u.j;
    int o = j["occupants"].is_number() ? int(j["occupants"].integer(-1)) : -1;
    if (o < 0 && j["passengers"].is_array()) o = int(j["passengers"].array().size());
    cap = j["capacity"].is_number() ? int(j["capacity"].integer(-1)) : (u.type == "FV" ? 1 : -1);
    used = j["passengerSizeUsed"].is_number() ? int(j["passengerSizeUsed"].integer(o)) : o;
    return o;
}

bool isEmptyFv(const Obj& u, int& freeSlots) {
    if (u.type != "FV" || !u.j) return false;
    const Value& j = *u.j;
    if (j["mode"].string() == "repair" || j["parasite"].boolean(false)) return false;
    int cap = -1, used = -1;
    const int o = occupancy(u, cap, used);
    if (o < 0 || cap <= 0) return false;
    if (used < 0) used = o;
    freeSlots = cap - used;
    return o == 0 && freeSlots > 0;
}

bool committed(const Memo& m, const Obj& u, int frame) {
    if (one_of(u.mission, {"Enter", "Board", "Load", "Capture", "Infiltrate", "Sabotage"}) ||
        u.mission.starts_with("Attack")) return true;
    const auto it = m.board.find(std::string(u.id));
    return it != m.board.end() && frame - it->second.first < kHandshake;
}

bool fvReserved(const Memo& m, Str id, int frame) {
    for (const auto& [k, v] : m.board)
        if (v.second == id && frame - v.first < kHandshake) return true;
    return false;
}

int threatReach(const Obj& e) {
    if (e.type == "GTGCAN") return 14;
    if (one_of(e.type, {"ATESLA", "TESLA", "NATBNK", "NABNKR", "YAGGUN", "GAPILL"})) return 8;
    if (is_air(e)) return 9;
    if (is_building(e)) return 8;
    return 6;
}

bool underFire(const Ctx& c, Pos p) {
    if (!p.valid()) return true;
    for (const auto& e : c.enemies)
        if (is_combat(e) && cheb(e.p, p) <= threatReach(e)) return true;
    return false;
}

void addBoard(const Ctx& c, Book& book, const Obj& g, const Obj& fv, int prio) {
    for (const auto& a : c.v["actions"].array()) {
        if (a["kind"].string() == "board" && a["unit"].string() == g.id &&
            a["target"].string() == fv.id) {
            book.add(a, prio);
            return;
        }
    }
    book.target(g, "board", fv, prio);
}

} // namespace

IfvRole ifv_role(const Obj& u) {
    if (u.type != "FV" || !u.j) return IfvRole::Empty;
    if ((*u.j)["mode"].string() == "repair") return IfvRole::Repair;
    int cap = 0, used = 0;
    if (occupancy(u, cap, used) <= 0) return IfvRole::Empty;
    const auto& crews = mechanism().crew;
    const auto it = crews.find(std::string(u.id));
    if (it == crews.end()) return IfvRole::Guardian;
    const auto& passengers = (*u.j)["passengers"];
    if (passengers.is_array() && !passengers.array().empty()) {
        bool matched = false;
        for (const auto& p : passengers.array()) if (p.string() == it->second.id) matched = true;
        if (!matched) return IfvRole::Guardian;
    }
    return it->second.role;
}

void mechanize(const Ctx& c, const Nav& nav, Book& book) {
    Memo& memo = mechanism();
    if (c.tick < memo.lastTick || c.frame < memo.lastFrame) memo = Memo{};
    memo.lastTick = c.tick;
    memo.lastFrame = c.frame;
    if (c.mode != Mode::Battle && c.mode != Mode::Meat) return;

    if (c.frame - memo.lastPrune >= 600) {
        for (auto it = memo.board.begin(); it != memo.board.end();)
            it = (c.frame - it->second.first > 600) ? memo.board.erase(it) : std::next(it);
        for (auto it = memo.stage.begin(); it != memo.stage.end();)
            it = (c.frame - it->second.frame > 600) ? memo.stage.erase(it) : std::next(it);
        for (auto it = memo.crew.begin(); it != memo.crew.end();)
            it = c.own(it->first) ? std::next(it) : memo.crew.erase(it);
        memo.lastPrune = c.frame;
    }

    std::vector<const Obj*> ggi, emptyFv;
    for (const auto& u : c.units) {
        if (u.type == "GGI") ggi.push_back(&u);
        int freeSlots = 0;
        if (isEmptyFv(u, freeSlots)) {
            if (!fvReserved(memo, u.id, c.frame)) emptyFv.push_back(&u);
            else if (u.moving && !underFire(c, u.p)) book.self(u, "guard", 645);
        }
    }
    const int frame = c.frame;
    std::unordered_set<std::string> usedGgi, usedFv;
    std::vector<std::pair<std::string, std::string>> holds;
    for (auto it = memo.board.begin(); it != memo.board.end();) {
        const std::string gid = it->first, fid = it->second.second;
        const Obj* g = c.own(gid);
        const Obj* fv = c.own(fid);
        bool drop = frame - it->second.first >= kHandshake || !g || !fv || fv->type != "FV";
        bool release = false;
        if (!drop) {
            int cap = 0, used = 0;
            const int occ = occupancy(*fv, cap, used);
            if (occ > 0) {
                bool mine = false;
                const auto& ps = (*fv->j)["passengers"];
                if (ps.is_array())
                    for (const auto& p : ps.array()) if (p.string() == gid) mine = true;
                if (!mine) drop = true;
                else release = true;
            } else if (underFire(c, g->p) || underFire(c, fv->p) ||
                       g->deployed || g->mission.starts_with("Attack") ||
                       fv->mission.starts_with("Attack") || fv->mission == "Unload") {
                drop = true;
            }
        }
        if (drop || release) { it = memo.board.erase(it); continue; }
        const bool entering = one_of(g->mission, {"Enter", "Board", "Load"});
        const int d = cheb(g->p, fv->p);
        if (!entering && d > 16) { it = memo.board.erase(it); continue; }
        const bool holding = fv->mission.find("Guard") != Str::npos;
        if (entering) {
            if (fv->moving || !holding) book.self(*fv, "guard", 995);
            holds.push_back({gid, fid});
        } else if (d <= 5 && !fv->moving && !g->moving) {
            if (!holding) book.self(*fv, "guard", 995);
            addBoard(c, book, *g, *fv, 995);
            holds.push_back({gid, fid});
        } else if (!fv->moving && !g->moving && d > 5) {
            const Pos goal = nav.snap(g->p, fv->p, Move::Land, 4, false);
            const long long cost = goal.valid() ? nav.route(fv->p, goal, Move::Land) : -1;
            if (goal.valid() && cheb(goal, g->p) <= 4 && !underFire(c, goal) &&
                !nav.blocked(goal) && !nav.occupied(goal) && nav.goal_ok(goal) &&
                (c.explored || nav.live_sample(goal)) && cost >= 0 && cost <= 240) {
                book.march(*fv, goal, false, 995);
                book.keep(*g, kKeepPrio);
            }
            holds.push_back({gid, fid});
        } else if (g->moving) {
            book.self(*g, "guard", 995);
            holds.push_back({gid, fid});
        } else {
            holds.push_back({gid, fid});
        }
        ++it;
    }
    for (const auto& h : holds) {
        if (const Obj* g = c.own(h.first)) book.keep(*g, kKeepPrio);
        if (const Obj* fv = c.own(h.second)) book.keep(*fv, kKeepPrio);
        usedGgi.insert(h.first);
        usedFv.insert(h.second);
    }
    if (emptyFv.empty()) return;

    const int reserve = (c.mode == Mode::Meat || c.enemyNear > 0.5) ? 2 : 1;
    int committedGgi = 0;
    for (const auto* g : ggi) if (committed(memo, *g, frame)) ++committedGgi;
    int quota = std::max(0, int(ggi.size()) - reserve - committedGgi);
    int boardIssued = 0, staged = 0;
    const int maxBoard = std::min(8, std::max(1, c.limit));

    int hostileInf = 0, gunWagons = 0, riflemen = 0;
    for (const auto& e : c.enemies)
        if (e.category == "infantry" && is_combat(e) && cheb(e.p, c.home) < 40) ++hostileInf;
    for (const auto& u : c.units) {
        if (ifv_role(u) == IfvRole::Gun) ++gunWagons;
        if (u.type == "E1") ++riflemen;
    }
    if (hostileInf >= 4 && gunWagons < 2 && riflemen >= 2) {
        for (const auto& g : c.units) {
            if (g.type != "E1" || g.moving || g.deployed || committed(memo, g, frame) ||
                    !g.has("board") || underFire(c, g.p)) continue;
            for (const auto* fv : emptyFv) {
                if (fv->moving || fv->mission.starts_with("Attack") || underFire(c, fv->p) ||
                    cheb(g.p, fv->p) > 5 || cheb(g.p, c.home) > 26 || cheb(fv->p, c.home) > 26)
                    continue;
                addBoard(c, book, g, *fv, 995);
                book.self(*fv, "guard", 995);
                const std::string fid(fv->id);
                memo.crew[fid] = {IfvRole::Gun, std::string(g.id)};
                memo.board[std::string(g.id)] = {frame, fid};
                usedFv.insert(fid);
                ++boardIssued;
                break;
            }
            if (boardIssued) break;
        }
    }

    if (quota > 0) {
        struct Pair { int d; const Obj* g; const Obj* fv; };
        std::vector<Pair> pairs;
        for (const auto* g : ggi) {
            if (committed(memo, *g, frame) || !g->has("board") || g->moving || g->deployed || underFire(c, g->p))
                continue;
            for (const auto* fv : emptyFv) {
                if (fv->moving || fv->mission.starts_with("Attack") || fv->mission == "Unload")
                    continue;
                if (underFire(c, fv->p) || cheb(g->p, c.home) > 26 || cheb(fv->p, c.home) > 26) continue;
                const int d = cheb(g->p, fv->p);
                if (d <= 5) pairs.push_back({d, g, fv});
            }
        }
        std::sort(pairs.begin(), pairs.end(), [](const Pair& a, const Pair& b) { return a.d < b.d; });
        for (const auto& pr : pairs) {
            if (quota <= 0 || boardIssued >= maxBoard) break;
            const std::string gid(pr.g->id), fid(pr.fv->id);
            if (usedGgi.count(gid) || usedFv.count(fid)) continue;
            addBoard(c, book, *pr.g, *pr.fv, 995);
            book.self(*pr.fv, "guard", 995);
            memo.board[gid] = {frame, fid};
            memo.crew[fid] = {IfvRole::Guardian, gid};
            usedGgi.insert(gid);
            usedFv.insert(fid);
            --quota;
            ++boardIssued;
        }
    }

    if (quota > 0) {
        for (const auto* fv : emptyFv) {
            if (staged >= quota || staged >= 4 || boardIssued >= maxBoard) break;
            if (usedFv.count(std::string(fv->id)) || fv->moving || underFire(c, fv->p)) continue;
            if (fv->mission.starts_with("Attack") || fv->mission == "Unload") continue;
            const auto sit = memo.stage.find(std::string(fv->id));
            if (sit != memo.stage.end() && frame - sit->second.frame < 120) continue;
            const Obj* best = nullptr;
            Pos bestGoal{-1, -1};
            int bestD = 999;
            long long bestCost = LLONG_MAX;
            for (const auto* g : ggi) {
                if (committed(memo, *g, frame) || !g->has("board") || g->moving ||
                    usedGgi.count(std::string(g->id)) || underFire(c, g->p) ||
                    cheb(g->p, c.home) > 26 || cheb(fv->p, c.home) > 26) continue;
                const int d = cheb(g->p, fv->p);
                if (d <= 5 || d > 16) continue;
                const Pos goal = nav.snap(g->p, fv->p, Move::Land, 4, false);
                if (!goal.valid() || cheb(goal, g->p) > 4 || underFire(c, goal)) continue;
                if (nav.blocked(goal) || nav.occupied(goal) || !nav.goal_ok(goal)) continue;
                if (!(c.explored || nav.live_sample(goal))) continue;
                const long long cost = nav.route(fv->p, goal, Move::Land);
                if (cost < 0 || cost > 240) continue;
                if (d < bestD || (d == bestD && cost < bestCost)) {
                    best = g; bestGoal = goal; bestD = d; bestCost = cost;
                }
            }
            if (!best) continue;
            book.march(*fv, bestGoal, false, 995);
            book.keep(*best, kKeepPrio);
            memo.stage[std::string(fv->id)] = {frame, bestGoal};
            memo.board[std::string(best->id)] = {frame, std::string(fv->id)};
            memo.crew[std::string(fv->id)] = {IfvRole::Guardian, std::string(best->id)};
            usedFv.insert(std::string(fv->id));
            usedGgi.insert(std::string(best->id));
            ++staged;
            ++boardIssued;
        }
    }

    std::vector<const Obj*> spare;
    for (const auto* fv : emptyFv) {
        if (usedFv.count(std::string(fv->id)) || fv->moving || underFire(c, fv->p)) continue;
        if (fv->mission.starts_with("Attack") || fv->mission == "Unload") continue;
        spare.push_back(fv);
    }
    if (boardIssued >= maxBoard || int(spare.size()) <= quota) return;

    bool distress = false;
    for (const auto& u : c.units) {
        if (u.category == "vehicle" && !is_building(u) && !is_air(u) && !is_ship(u) && u.j &&
            (u.hp <= 50 || (*u.j)["parasite"].boolean(false))) {
            distress = true;
            break;
        }
    }
    if (!distress) return;

    const Obj* eng = nullptr;
    bool engInFlight = false;
    for (const auto& u : c.units) {
        if (!is_engineer(u.type) || !u.has("board")) continue;
        const auto it = memo.board.find(std::string(u.id));
        if (one_of(u.mission, {"Enter", "Board"}) ||
            (it != memo.board.end() && frame - it->second.first < 150)) {
            engInFlight = true;
            continue;
        }
        if (u.moving || underFire(c, u.p) || u.mission.starts_with("Attack")) continue;
        if (!eng || d2(u.p, spare.front()->p) < d2(eng->p, spare.front()->p)) eng = &u;
    }
    if (!eng || engInFlight) return;
    const Obj* best = nullptr;
    int bestD = 6;
    for (const auto* fv : spare) {
        const int d = cheb(eng->p, fv->p);
        if (d < bestD) { bestD = d; best = fv; }
    }
    if (!best) return;
    addBoard(c, book, *eng, *best, 995);
    book.self(*best, "guard", 995);
    memo.board[std::string(eng->id)] = {frame, std::string(best->id)};
    memo.crew[std::string(best->id)] = {IfvRole::Repair, std::string(eng->id)};
}

} // namespace bot
