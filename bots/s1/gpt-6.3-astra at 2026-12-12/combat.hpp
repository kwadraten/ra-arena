#pragma once
#include "model.hpp"
namespace meridian {

inline void Turn::capture(const Value& u, set<Key>& assigned) {
    auto& r = state(u);
    Pt p = pos(u);
    bool front = mem.home.x < mem.foe.x;
    double best = -1e9;
    const Value* choice = nullptr;
    bool oil = mem.dune && r.role <= 2;
    Pt desired = front ? (r.role == 1 ? Pt{56, 67} : Pt{74, 85}) : (r.role == 1 ? Pt{68, 55} : Pt{86, 73});
    for (auto a : options["capture"]) if ((*a)["unit"].string() == id(u)) {
        Key k = (*a)["target"].string();
        if (!obj.count(k) || assigned.count(k)) continue;
        const auto& b = *obj[k];
        Key z = type(b);
        if (oil && t < 160 && (z != "CAOILD" || dist(pos(b), desired) > 5)) continue;
        double score = (yard(z) ? 80 : rax(z) ? 55 : z.ends_with("WEAP") ? 62 : z.ends_with("REFN") ? 48 :
            z == "CAOILD" ? (oil ? 90 : 42) : z.starts_with("CA") ? 25 : 20) - dist(p, pos(b));
        if (score > best) { best = score; choice = a; }
    }
    if (choice) {
        assigned.insert((*choice)["target"].string());
        take(*choice);
        r.task = "capture";
    } else if (oil && t < 170) march(u, desired);
    else march(u, goal);
}

inline bool Turn::garrison(const Value& u) {
    auto& r = state(u);
    bool front = mem.home.x < mem.foe.x;
    const Value* bunk = nullptr;
    double best = 1000;
    for (auto group : {&neutral, &base}) for (auto& b : *group) if (type(b).starts_with("CAMORR") &&
        b["capacity"].integer() > b["occupants"].integer() && dist(pos(b), mem.home) < 11) {
        double score = dist(pos(b), r.role % 2 == 0 ? (front ? Pt{60, 73} : Pt{78, 63}) : (front ? Pt{64, 77} : Pt{74, 59}));
        if (score < best) { best = score; bunk = &b; }
    }
    if (bunk && best < 4 && can(u, "garrison")) {
        if (r.task != "garrison" || t - r.issued >= 9) {
            if (req(u, "garrison", string(id(*bunk)))) { r.task = "garrison"; r.issued = t; }
        }
        return true;
    }
    return false;
}

inline void Turn::drone(const Value& u) {
    Pt p = pos(u);
    const Value* choice = nullptr; double best = -999;
    for (auto a : attacks[id(u)]) {
        auto it = obj.find((*a)["target"].string()); if (it == obj.end()) continue;
        auto& e = *it->second;
        if (cat(e) == "building" || air(e)) continue;
        double d = dist(pos(e), p);
        double score = (oneOf(type(e), {"MIND", "YURI"}) ? 35 : type(e) == "CMIN" ? 27 : cat(e) == "vehicle" ? 19 : eng(type(e)) ? 18 : 2) - d;
        if (score > best) { best = score; choice = a; }
    }
    if (choice) take(*choice); else march(u, goal);
}

// Score targets by damage threat, health and time needed to reach firing range.
inline void Turn::engage(const Value& u, Pt destination, bool pushing, bool guard, bool cleanup) {
    auto& r = state(u);
    Pt p = pos(u);
    Key s = type(u);
    bool tank = s == "HTNK";
    bool scout = dog(s);
    bool flak = (s == "HTK" || s == "FLAKT");
    if (flak && airCount && (pushing || nearAir)) {
        double best = 1000;
        for (auto& e : enemy) if (air(e) && dist(p, pos(e)) < best) { best = dist(p, pos(e)); destination = pos(e); }
    }
    const Value *choice = nullptr, *target = nullptr;
    double best = -1e9;
    for (auto a : attacks[id(u)]) {
        auto it = obj.find((*a)["target"].string());
        if (it == obj.end()) continue;
        auto& e = *it->second;
        Key z = type(e);
        double d = dist(p, pos(e));
        bool b = cat(e) == "building";
        bool inf = cat(e) == "infantry";
        bool flying = air(e);
        if (!flak && flying) continue;
        if (scout && !inf) continue;
        if (s == "ZEP" && !b) continue;
        if (s == "V3" && !b) continue;
        double reach = tank ? 6.2 : s == "V3" ? 19 : 5;
        double value = 0;

        if (b) {
            if ((!pushing || guard) && d > reach + 0.8) continue;
            value = yard(z) ? 81 : z.ends_with("WEAP") ? 68 : rax(z) ? 61 : z.ends_with("REFN") ? 59 :
                  turret(z) ? 70 : z.starts_with("CA") ? 26 : 50;
            if (yard(z) && tank && armor == 0) value += 22;
            if (s == "V3" && (z.starts_with("CAMORR") || z == "YAPSYT")) value = 118;
            if (s == "V3" && z == "GTGCAN") value = 125;
            if ((tank || s == "V3") && turret(z)) value += 16;
            if (s == "ZEP" && oneOf(z, {"NAFLAK", "NASAM", "YAGGUN"})) value += 42;
            if (flak) value -= 25;
        } else {
            double pursuit = flak && flying ? (pushing ? 29 : 13) : scout ? 14 : !pushing && !guard ? 7 : 10.5;
            if (d > pursuit && !(eng(z) && dist(pos(e), mem.home) < 16)) continue;
            if (inf) value = eng(z) ? 155 : dog(z) ? 80 : z == "YURI" || z == "DESO" || z == "SHK" || z == "GGI" ? 97 : 76;
            if (tank && inf && !eng(z)) value -= 62;
            if (z == "SLAV") value -= 88;
            if (z == "YURI") value += 75;
            if (!inf) value = mcv(z) ? 170 : miner(z) ? 61 : z == "DRON" ? 160 : 142;
            if (flying) value = 190;
            if (flak && inf) value += 23;
            if (z == "V3" || z == "SREF" || z == "MIND") value += 17;
        }
        value -= hp(e) * (tank && !inf && !b ? 0.38 : 0.145) + d * 1.9 + max(0., d - reach) * (b ? 0.7 : 6.);
        if (d <= reach) value += 13;
        if (tank && inf && d > 6 && !eng(z)) continue;
        if (value > best) { best = value; choice = a; target = &e; }
    }
    if (choice) {
        if (tank && cat(*target) == "infantry" && !eng(type(*target)) && best < 45 && pushing && !cleanup && dist(p, destination) > 3) {
            march(u, destination);
        } else if (r.task != "attack" || t - r.issued >= 7 || r.destination != pos(*target)) {
            if (take(*choice)) { r.task = "attack"; r.issued = t; r.destination = pos(*target); }
        }
    } else if (dist(p, destination) > 2.4) {
        march(u, destination, !tank && !cleanup && s != "ZEP" && s != "V3");
    } else if (!pushing && !guard && r.task != "guard") {
        if (req(u, "guard")) { r.task = "guard"; r.issued = t; }
    }
}

inline void Turn::combat() {
    const bool opening = mem.troops && t < (mem.ice ? 162 : 118);
    const bool dangerClose = nearest < (mem.dune ? 14 : mem.forwardBase ? 24 : 18);
    const bool front = mem.home.x < mem.foe.x;
    const bool cleanup = buildings.empty() && ((mem.seenBase >= 0 && t - mem.seenBase < 2000) || t > 900);
    int tanks = count["HTNK"];
    bool capturedYard = t - mem.captured < 350;
    // Once committed, keep the wave together even after the first losses.
    int threshold = mem.forwardBase ? 5 : mem.ice ? 6 : 4;
    if (mem.dune) threshold = hostile["CAMORR07"] + hostile["CAMORR08"] > 0 || t < 320 ? 9 : 6;
    if (capturedYard || (mem.lastYard >= 0 && mem.lastYard < t)) threshold = 1;
    bool airSupport = count["ZEP"] > 0 && (!mem.dune || tanks >= 3);
    if ((opening && !mem.dune) || tanks >= threshold || airSupport || t > 2800) mem.charge = t;
    bool launch = t - mem.charge < 95 || cleanup || (!count["NAWEAP"] && t > 500);
    vector<Pt> unexplored;
    if (cleanup) for (auto p : mem.sweep) if (!mem.known(p)) unexplored.push_back(p);
    if (unexplored.empty()) unexplored = mem.sweep;
    int index = 0, garrisoned = 0;
    set<Key> assigned;
    for (auto& u : army) {
        Key s = type(u);
        if (s == "SMCV" || s == "HARV" || s == "V3ROCKET" || s == "SPYP" || t < 3) continue;
        auto& r = state(u);
        Pt p = pos(u);
        // Moving a vehicle before it clears the factory can block the exit.
        if (cat(u) == "vehicle" && r.born > 0 && t - r.born < 4) continue;
        if (cat(u) == "vehicle" && r.still > 12 && r.still % 13 == 0) {
            bool stuck = false;
            for (auto& b : base) if (type(b) == "NAWEAP" && p == pos(b) + Pt{2, 1}) stuck = true;
            if (stuck) {
                for (auto a : options["move"]) if ((*a)["unit"].string() == id(u) && dist(p, pos(*a)) >= 3 && take(*a)) break;
                if (!used.count(id(u))) req(u, "scatter");
                r.task.clear();
                continue;
            }
        }
        int seq = index++;
        double home = dist(p, mem.home), away = dist(p, mem.foe);
        bool tank = s == "HTNK";
        bool scout = dog(s);
        if (eng(s)) {
            capture(u, assigned);
            continue;
        }
        if (s == "E2" && mem.dune && home < 16 && t < 180 && garrisoned < 12 && garrison(u)) {
            ++garrisoned;
            continue;
        }
        if (scout && r.role == 2 && !mem.dune && !mem.ice && t < 180 && nearInf == 0) {
            march(u, toward(mem.home, mem.foe, 7), true);
            continue;
        }
        if (mem.dune && scout && r.role == 1 && t < 135) {
            bool follow = false;
            for (auto& e : enemy) if (cat(e) == "infantry" && dist(p, pos(e)) < 11) follow = true;
            if (!follow) {
                if (t < 105 && !mem.troops) march(u, front ? Pt{67, 74} : Pt{80, 66}, true);
                else march(u, front ? Pt{49, 49} : Pt{83, 79});
                continue;
            }
        }
        if (s == "DRON") {
            drone(u);
            continue;
        }

        bool pushing = launch || capturedYard || away < 16 || scout || s == "ZEP" || s == "V3" || s == "BORIS" ||
            (opening && s == "E2") || (!mem.ice && s == "SHK" && t < 250);
        bool guard = dangerClose && home < max(mem.forwardBase ? 36.0 : 23.0, nearest + 9) && away > 15 && s != "V3";
        Pt destination = pushing ? goal : mem.stage;
        if (guard) destination = pos(*danger);
        if (mem.dune && tank && !guard && r.born == 0 && t < 135) {
            // Take the gem field, then flank around the garrisoned crossroads.
            pushing = t >= 78;
            if (t < 40) destination = front ? Pt{56, 58} : Pt{62, 55};
            else if (t < 57) destination = front ? Pt{62, 51} : Pt{51, 60};
            else if (t < 78) destination = front ? Pt{75, 46} : Pt{47, 75};
            else destination = goal;
        }
        // Pause at the midpoint to meet the slower infantry before advancing.
        if (opening && tank && !guard && !mem.dune) {
            if (mem.hail && t < 43) destination = front ? Pt{85, 91} : Pt{84, 79};
            else if (mem.egypt && t < 55) destination = front ? Pt{60, 74} : Pt{72, 58};
            else if (mem.ice && t < 111) destination = front ? Pt{83, 62} : Pt{99, 55};
        }
        if (!pushing && !guard) destination = destination + Pt{seq % 3 - 1, seq / 3 % 3 - 1};
        // If the base disappears, fan out beyond the last sighting.
        if (cleanup && !guard) {
            destination = unexplored[(seq + t / 80) % unexplored.size()];
            if (!enemy.empty() && seq % 3 != 2) destination = pos(enemy[seq % enemy.size()]);
        }
        engage(u, destination, pushing, guard, cleanup);
    }
}
}
