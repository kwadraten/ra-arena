#pragma once
#include "model.hpp"
namespace meridian {

inline void Turn::deploy() {
    // With an empty army, the time spent travelling pays for itself in gems.
    if (mem.ice && !mem.troops && !mem.forwardBase && t < 135) {
        for (auto& u : army) if (type(u) == "SMCV") {
            Pt p = pos(u), center{87, 80};
            if (mem.lastDeploy >= t - 5) return;
            if (dist(p, center) > 2.5 && t < 120 && (state(u).still < 5 || dist(p, center) > 9)) {
                march(u, center, false, 32);
                return;
            }
            if (options["deploy"].empty()) {
                if (dist(p, center) > 2 && state(u).still < 4) march(u, center, false, 24);
                else if (t % 10 == 0) {
                    Pt close = t % 30 == 0 ? Pt{87, 84} : t % 30 == 10 ? Pt{86, 80} : Pt{90, 84};
                    march(u, close, false, 9);
                }
                return;
            }
        }
    }
    for (auto a : options["deploy"]) if (type(*a) == "SMCV" && take(*a)) mem.lastDeploy = t;
    for (auto& u : army) if (type(u) == "SMCV" && t - mem.lastDeploy > 6) {
        if (mem.ice && mem.home.x < 80 && t < 60) {
            // The initial shroud on the western plateau cuts through the footprint.
            static constexpr Pt route[] = {{46, 88}, {42, 81}, {39, 81}, {37, 79}, {35, 76}};
            if (t % 12 == 0) march(u, route[t / 12], false, 1);
        } else if (t % 10 == 0) {
            const Value* choice = nullptr;
            double best = -1e9;
            for (auto a : options["move"]) if ((*a)["unit"].string() == id(u)) {
                int clear = 0;
                for (auto& c : view["terrain"].array()) if (norm2(pos(c) - pos(*a)) <= 2) {
                    auto k = c["kind"].integer();
                    if ((k == 0 || k == 7 || k == 1) && c["object"].is_null()) ++clear;
                }
                Pt p = pos(*a);
                double score = clear * 5 - dist(mem.home, p) * 0.5 + ((t / 10 + 11) * p.x + 13 * p.y) % 17;
                if (score > best) { best = score; choice = a; }
            }
            if (choice) take(*choice);
            else march(u, mem.rally);
        }
    }
}

inline void Turn::place() {
    if (options["place"].empty()) return;
    // Compare only legal placement candidates. Score ore at the unloading ramp.
    vector<pair<Pt, double>> fields;
    for (auto& c : view["terrain"].array()) if (c["kind"].integer() == 5 && dist(pos(c), mem.home) < 48)
        fields.push_back({pos(c), c["gems"].boolean() ? 2.6 : 1.0});
    for (Key row : {"building", "defense"}) {
        double best = -1e9;
        const Value* choice = nullptr;
        for (auto a : options["place"]) if (cat(*a) == row) {
            Pt p = pos(*a);
            Key k = type(*a);
            double score = -dist(p, mem.foe);
            if (k == "NAREFN") {
                double value = 0;
                Pt dock = p + Pt{1, 3};
                for (auto [ore, amount] : fields) {
                    double d = dist(ore, dock);
                    if (d < 20) value += amount / (2 + d * d);
                }
                score = 8 * value - 0.07 * dist(mem.home, p);
                if (mem.dune && mem.troops && t < 180) score -= dist(p, {57, 57}) * 0.9;
                for (auto& b : base) if (type(b) == k) score -= max(0., 7 - dist(pos(b), p)) * 1.1;
            } else if (k == "NAWEAP") {
                Pt site = toward(mem.home, mem.stage, mem.dune ? 2 : 6);
                score = -dist(p, site);
                if (mem.dune) score = -dist(p, mem.home.x < 70 ? Pt{61, 82} : Pt{78, 51});
            } else if (k == "NAPOWR" && count[k] == 0) {
                score = -dist(p, mem.foe);
                if (mem.dune) score = -dist(p, mem.home.x < 70 ? Pt{57, 74} : Pt{75, 55});
            } else if (k == "NAHAND" && mem.dune) {
                score = -dist(p, mem.home.x < 70 ? Pt{58, 70} : Pt{72, 55});
            } else if (k == "NALASR" || k == "TESLA") {
                Pt guard = toward(mem.home, mem.foe, 5);
                if (danger && nearest < 20) guard = toward(mem.home, pos(*danger), min(nearest, 6.0));
                if (!buildings.empty()) for (auto& b : base) if (yard(type(b)) && dist(pos(b), mem.foe) < 10)
                    guard = goal;
                score = -dist(p, guard);
                for (auto& b : base) if (type(b) == k) score -= max(0., 4 - dist(p, pos(b)));
            } else if (k == "NAFLAK") {
                score = -dist(p, toward(mem.home, mem.foe, 3));
                for (auto& b : base) if (type(b) == k) score -= max(0., 6 - dist(p, pos(b)));
            } else if (k != "NAHAND") {
                score = -dist(p, mem.home) * 0.7 + dist(p, mem.foe) * 0.3;
            }
            if (k != "NAREFN") for (auto& b : base) if (type(b) == "NAREFN" || type(b) == "NAWEAP") {
                score -= max(0., 4.0 - dist(pos(b) + Pt{1, 3}, p)) * 4;
            }
            if (score > best) { best = score; choice = a; }
        }
        if (choice) take(*choice);
    }
}

inline void Turn::production() {
    int refs = count["NAREFN"], factories = count["NAWEAP"], miners = count["HARV"];
    int tanks = count["HTNK"], aa = count["HTK"];
    bool alert = nearest < (mem.dune ? 13 : 17);
    bool airAlarm = t - mem.airTime < 200;

    bool lowBudget = mem.starting == 5000;
    bool refineryFirst = mem.ice || ((mem.egypt || mem.hail) && (mem.troops || mem.yuri));
    bool sw = available.count("NAMISL") || count["NAMISL"];
    bool capturedYard = t - mem.captured < 350;
    // Cash in a remote captured yard while our own yard is still available.
    if (mem.captured == t && t < 320) {
        bool local = false;
        for (auto& b : base) if (yard(type(b)) && dist(pos(b), mem.home) < 10) local = true;
        if (local) for (auto a : options["sell"]) if (yard(type(*a))) {
            auto it = obj.find((*a)["unit"].string());
            if (it != obj.end() && dist(pos(*it->second), mem.foe) < 14) take(*a);
        }
    }
    for (auto a : options["repair"]) if (cash > 40) take(*a);
    for (auto a : options["resume"]) if (cash > 0) take(*a);
    for (auto& u : army) if (type(u) == "HARV" && refs) {
        auto& r = state(u);
        if (r.still >= 26 && t - r.issued >= 30) {
            for (auto a : options["harvest"]) if ((*a)["unit"].string() == id(u)) {
                if (take(*a)) r.issued = t;
                break;
            }
        }
    }

    // Calls within a queue are in priority order. A busy queue keeps its item.
    if (!count["NAPOWR"] || power < 0) make("NAPOWR");
    if (refineryFirst && !refs) make("NAREFN");
    if (!count["NAHAND"]) make("NAHAND");
    if (!refs) make("NAREFN");
    if (!factories) make("NAWEAP");
    if (factories && refs) {
        if (refs < 2 && cash > 1800) make("NAREFN");
        if (cash > 1250 && power < 50) make("NAPOWR");
        if ((mem.dune || mem.yuri) && cash > 850 && !count["NARADR"]) make("NARADR");
        if (cash >= 2600 || (miners >= 4 && cash >= 1750)) {
            if (factories < 2 && miners >= 3) make("NAWEAP");
            if (!count["NARADR"] && (tanks >= 3 || cash > 3600)) make("NARADR");
            if (power < 115 && count["NARADR"]) make("NAPOWR");
            if (!count["NATECH"] && (tanks >= 3 || cash > 3400 || mem.yuri)) make("NATECH");
            if (count["NATECH"]) {
                if (power < 215 && !count["NANRCT"]) make("NANRCT");
                if (!count["NAINDP"] && cash > 2900) make("NAINDP");
                if (factories < 4 && cash > 3500) make("NAWEAP");
            }
            if (miners >= 5 && refs < 3 && cash > 2500 && power >= 50) make("NAREFN");
        }
    }

    // Respond to visible threats and invest spare funds in late-game tech.
    if (nearAir > 0 && count["NAFLAK"] < min(2, nearAir / 3 + 1) && cash > 160) make("NAFLAK");
    if (count["NALASR"] < 1 && alert && cash > 460 && !mem.dune) make("NALASR");
    if (mem.allied && t > 500 && count["NAFLAK"] < 1 && cash > 1600) make("NAFLAK");
    if (sw && ((cash >= 3900 && tanks >= 3) || (mem.dune && cash >= 2200 && miners >= 4))) {
        if (!count["NAMISL"]) make("NAMISL");
        if (!count["NAIRON"] && tanks > 3) make("NAIRON");
    }

    // Infantry. Cover the engineers, split conscripts between garrisons.
    if (count["NATECH"] && cash > 3100 && !count["BORIS"]) make("BORIS");
    if (nearAir > 0 && aa < 2 && count["FLAKT"] < min(4, nearAir + 1)) make("FLAKT");
    if (mem.dune && mem.engineers == 0 && t < 120) make("SENGINEER");
    if (mem.dune && mem.engineers < 2 && t < 120 && (mem.scouts > 0 || mem.troops)) make("SENGINEER");
    if (!mem.troops && !refineryFirst && mem.engineers < 1 && t < 100) make("SENGINEER");
    if (mem.scouts < 1 && t < 345 && cash > 850) make("DOG");
    if (!mem.troops && !refineryFirst && !mem.dune && mem.scouts < 2 && t < 100) make("DOG");
    if (!mem.troops && !refineryFirst && !mem.dune && !lowBudget && mem.engineers < 2 && t < 105) make("SENGINEER");
    if (!mem.troops && !refineryFirst && !lowBudget && t < 130 && mem.scouts < 3) make("DOG");
    if (capturedYard && cash > 1050 && t < 280 && count["DOG"] < 1) make("DOG");
    if (alert && nearInf > 0 && count["DOG"] < 1 && cash > 650 && (!mem.dune || t > 300) && !mem.yuri) make("DOG");
    if (mem.dune && !mem.troops && mem.conscripts < 8 && cash > 1100 && t < 145) make("E2");
    if (cash > 5200 && count["SHK"] < 3 && (alert || (!mem.troops && !mem.dune && !mem.ice))) make("SHK");
    if (((alert && cash > 1400) || (cash > 6800 && t > 260)) && count["E2"] < 4) make("E2");
    if (((cash > 2200 && infantry >= 4) || (mem.yuri && cash > 750)) && count["DESO"] < 2) make("DESO");

    // Vehicles. Balance early reinforcements with extra miners, then add siege.
    if (miners == 0 && refs) make("HARV");
    if ((airAlarm && aa < min(4, airCount / 2 + 1)) || (mem.allied && aa == 0 && tanks >= 4)) make("HTK");
    if (miners < 2 && (!alert || mem.dune) && (!capturedYard || tanks >= 1)) make("HARV");
    if (miners < 3 && tanks >= 1 && !alert && cash > 350 && !capturedYard) make("HARV");
    if ((mem.dune || mem.yuri) && count["V3"] < 2 && (tanks >= 1 || t > 500) && (!alert || tanks > 0)) make("V3");
    if (mem.yuri && hostile["YURI"] + hostile["MIND"] > 0 && count["DRON"] < 2 && tanks >= 1 && mem.drones < 10) make("DRON");
    if (!capturedYard && armor >= 2 && mem.drones < 2 && (t < 525 || alert) && !mem.dune) make("DRON");
    if (miners < 4 && tanks >= 2 && !alert && cash > 400 && !capturedYard) make("HARV");
    if (miners < 5 && tanks >= 4 && cash > 1300 && !alert) make("HARV");
    if ((tanks >= 3 || hostile["GTGCAN"]) && count["V3"] < 2 && !buildings.empty()) make("V3");
    // Against dense anti-air, let armor accumulate instead of replacing lone airships.
    int enemyAA = hostile["NASAM"] + hostile["NAFLAK"] + hostile["YAGGUN"] + hostile["FV"] + hostile["HTK"];
    bool airRoute = enemyAA < 5 || tanks >= 6 || mem.yuri;
    if (airRoute && (tanks >= 2 || mem.yuri || t > 1000) && count["ZEP"] < 3 && cash > 550) make("ZEP");
    if (tanks >= 4 && count["HTK"] < 1 && infantry > 0) make("HTK");
    if (tanks < 25) make("HTNK");
}

inline void Turn::specials() {
    for (auto& w : view["superweapons"].array()) {
        if (!oneOf(type(w), {"SpyPlaneSpecial", "NukeSpecial", "IronCurtainSpecial"})) continue;
        Pt target = goal;
        if (type(w) == "IronCurtainSpecial") {
            int n = 0;
            for (auto& u : army) if (type(u) == "HTNK" && dist(pos(u), goal) < 21) {
                int k = 0;
                for (auto& v : army) if (type(v) == "HTNK" && dist(pos(u), pos(v)) < 3) ++k;
                if (k > n) { target = pos(u); n = k; }
            }
            if (!n) continue;
        } else if (buildings.empty()) continue;
        else if (type(w) == "NukeSpecial") {
            // Prefer clusters of production buildings away from our own base.
            double best = 0;
            for (auto b : buildings) {
                Pt site = pos(*b);
                double value = 0;
                for (auto e : buildings) if (dist(site, pos(*e)) < 6.5) {
                    Key k = type(*e);
                    value += yard(k) ? 6 : k.ends_with("WEAP") ? 5 : k.starts_with("CA") ? 0.5 : 2;
                }
                for (auto& e : enemy) if (cat(e) == "vehicle" && dist(site, pos(e)) < 6.5) value += 0.8;
                for (auto& own : base) if (dist(site, pos(own)) < 8) value -= 8;
                if (value > best) { target = site; best = value; }
            }
            if (best <= 0) continue;
        }
        bool visible = false;
        for (auto& c : view["terrain"].array()) if (pos(c) == target) { visible = true; break; }
        if (!visible) continue;
        string cmd = "r:" + to_string(t) + ":superweapon:" + string(type(w));
        if (w["target"].string() == "cell") cmd += ":" + target.arg();
        if (issue(cmd)) break;
    }
}
}
