// params.hpp - per-mode strategy parameters
#pragma once
#include <string>
#include <vector>
struct Step { std::string type; int count; int minFrame = 0; int minCredits = 0; bool optional = false; };
struct Params {
    std::vector<Step> plan;       // ordered building goals (first unmet one is built)
    int rallyDist = 11;           // rally point distance from base towards enemy
    int minNeed = 26, maxNeed = 95; // strength needed to launch an attack (conscript equivalents)
    double ratio = 0.9, retreat = 0.35;
    int oilGuard = 0;             // conscripts kept on the oil island
    int counterNeed = 26;         // strength for a counter attack right after a repelled assault
    int maxShips = 6, dropWait = 3300, minGroup = 2;
    int batch = 10;               // reinforcement batch size
    int stageDist = 24;           // path distance from the enemy base where waves regroup
    int e2Core = 40;              // conscripts before tanks get money priority
    int lasr = 1, lasrFrame = 3500;
    int engineers = 0, engMax = 0, e2BeforeEng = 0, engLoad = 4;
    int e2Reserve = 60, e2Max = 90, tankReserve = 350;
    int harvPerRef = 2, harvMax = 6, zepMax = 0;
    int sapc = 0, minLoad = 10, firstShips = 2, laterShips = 2, firstDeadline = 5200, dropMin = 6;
    int subMin = 0, subMax = 0, dredMax = 0, dredGroup = 1;
};
inline Params paramsFor(const std::string& mode) {
    Params p;
    if (mode == "meatgrind") {
        p.plan = {{"NAPOWR", 1}, {"NAHAND", 2}, {"NAREFN", 1}, {"NAHAND", 3}, {"NAREFN", 2}, {"NAWEAP", 1}, {"NAPOWR", 2}, {"NAREFN", 3, 6000, 1500}, {"NAWEAP", 2, 8000, 2500}, {"NARADR", 1, 9000, 2500}};
        p.minNeed = 55;
    } else if (mode == "navalwar") {
        p.plan = {{"NAPOWR", 1}, {"NAHAND", 1}, {"NAREFN", 1}, {"NAYARD", 1}, {"NAREFN", 2}, {"NAPOWR", 2}, {"NAHAND", 2, 5000, 1200}, {"NAWEAP", 1, 5500, 0}, {"NARADR", 1, 6000, 0}, {"NATECH", 1, 7000, 0}, {"NAREFN", 3, 9000, 3000}, {"NAYARD", 2, 12000, 5000}};
        p.sapc = 3; p.engineers = 2; p.engMax = 4; p.e2BeforeEng = 6; p.engLoad = 2;
        p.firstShips = 3; p.minGroup = 3; p.firstDeadline = 8200; p.dropWait = 4500;
        p.subMin = 1; p.subMax = 5; p.dredMax = 6; p.dredGroup = 2; p.harvMax = 5;
    } else if (mode == "megawealth") {
        p.plan = {{"NAPOWR", 1}, {"NAHAND", 1}, {"NAYARD", 1}, {"NAHAND", 2, 0, 3000}, {"NAWEAP", 1, 6000, 3500}, {"NAPOWR", 2, 6000, 2500}, {"NARADR", 1, 7000, 2500}, {"NATECH", 1, 8000, 3000}};
        p.oilGuard = 12; p.minGroup = 2; p.e2Reserve = 10;
        p.sapc = 3; p.engineers = 4; p.engMax = 8; p.e2BeforeEng = 0; p.engLoad = 4;
        p.subMax = 3; p.dredMax = 3; p.dredGroup = 1; p.harvMax = 0; p.zepMax = 4; p.tankReserve = 1500; p.lasrFrame = 5000;
    } else {
        p.plan = {{"NAPOWR", 1}, {"NAHAND", 1}, {"NAREFN", 1}, {"NAHAND", 2}, {"NAREFN", 2}, {"NAWEAP", 1}, {"NAPOWR", 2}, {"NAREFN", 3, 6000, 1500}, {"NAHAND", 3, 6000, 1500}, {"NAWEAP", 2, 8000, 2500}, {"NARADR", 1, 9000, 2500}, {"NATECH", 1, 18000, 5000}};
        p.minNeed = 42;
    }
    return p;
}
