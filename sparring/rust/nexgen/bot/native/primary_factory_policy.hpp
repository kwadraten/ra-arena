#pragma once

#include <algorithm>
#include <cctype>
#include <limits>
#include <string>
#include <vector>

namespace nxprimary {
enum class Mode { Default, NearestEnemy, FarthestEnemy };
constexpr int Unreachable = std::numeric_limits<int>::max();
constexpr int CheckFrames = 120;
constexpr int SwitchFrames = 150;

inline bool parseMode(std::string text, Mode& result) {
    text.resize(text.find(';') == std::string::npos ? text.size() : text.find(';'));
    const auto begin = text.find_first_not_of(" \t\r\n");
    if (begin == std::string::npos) return false;
    text = text.substr(begin, text.find_last_not_of(" \t\r\n") - begin + 1);
    for (char& c : text) c = char(std::toupper(static_cast<unsigned char>(c)));
    if (text == "DEFAULT") result = Mode::Default;
    else if (text == "NEARESTENEMY") result = Mode::NearestEnemy;
    else if (text == "FARTHESTENEMY") result = Mode::FarthestEnemy;
    else return false;
    return true;
}
inline const char* modeName(Mode mode) {
    return mode == Mode::NearestEnemy ? "NearestEnemy" :
           mode == Mode::FarthestEnemy ? "FarthestEnemy" : "Default";
}

// Each entry is the route to that factory's nearest reachable enemy, in
// thousandths of a cell. Unreachable factories never win FarthestEnemy.
inline int choose(Mode mode, const std::vector<int>& distance, int current,
                  int elapsed, bool force = false) {
    if (mode == Mode::Default || distance.size() < 2) return -1;
    int best = -1;
    if (current >= 0 && current < int(distance.size()) && distance[current] != Unreachable)
        best = current; // stable ties, including a user's existing primary
    for (int i = 0; i < int(distance.size()); ++i) {
        if (distance[i] == Unreachable) continue;
        if (best < 0 || (mode == Mode::NearestEnemy ? distance[i] < distance[best]
                                                   : distance[i] > distance[best])) best = i;
    }
    if (best < 0 || best == current) return -1;
    if (current < 0 || current >= int(distance.size()) || distance[current] == Unreachable)
        return best;
    const int gain = mode == Mode::NearestEnemy ? distance[current] - distance[best]
                                               : distance[best] - distance[current];
    // At least two cells AND five percent improvement, unless mode just changed.
    if (!force && (elapsed < SwitchFrames || gain < std::max(2000, distance[current] / 20)))
        return -1;
    return best;
}
} // namespace nxprimary
