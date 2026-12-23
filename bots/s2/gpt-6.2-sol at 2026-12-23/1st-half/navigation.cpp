#include "bot.hpp"

#include <climits>
#include <cstdint>
#include <cstring>
#include <functional>
#include <queue>
#include <string>
#include <utility>

namespace bot {
namespace {

constexpr int kSide = 512;
constexpr int kCells = kSide * kSide;

constexpr std::uint8_t F_SAMPLED  = 1u << 0;
constexpr std::uint8_t F_OBSTRUCT = 1u << 1;
constexpr std::uint8_t F_BLOCK    = 1u << 2;
constexpr std::uint8_t F_RESOURCE = 1u << 3;
constexpr std::uint8_t F_GEMS     = 1u << 4;

inline int cellIndex(Pos p) { return p.y * kSide + p.x; }
inline bool inGrid(int x, int y) {
    return static_cast<unsigned>(x) < 512u && static_cast<unsigned>(y) < 512u;
}
inline int floorDiv2(int v) { return v >= 0 ? v / 2 : -((-v + 1) / 2); }

struct Foot { int w = 0, h = 0; };

Foot buildingFoot(std::string_view t) {
    if (t == "GACNST") return {4, 4};
    if (t == "GAPOWR" || t == "NAPSIS") return {2, 2};
    if (t == "GAREFN") return {4, 3};
    if (t == "GAPILE") return {3, 2};
    if (t == "GAWEAP") return {5, 3};
    if (t == "GAAIRC" || t == "GATECH") return {3, 2};
    if (t == "GAYARD" || t == "GACSPH") return {4, 4};
    if (t == "GTGCAN" || t == "GAOREP") return {2, 2};
    if (t == "NASAM" || t == "GAPILL" || t == "GAWALL" || t == "GAFWLL") return {1, 1};
    if (t == "GADEPT" || t == "CASLAB") return {3, 3};
    if (t == "NACNST") return {4, 4};
    if (t == "NAPOWR" || t == "NARADR" || t == "NAHAND") return {2, 2};
    if (t == "NAREFN" || t == "NADEPT") return {4, 3};
    if (t == "NAWEAP") return {5, 3};
    if (t == "NATECH") return {3, 2};
    if (t == "NAYARD") return {4, 4};
    if (t == "NAIRON" || t == "NAMISL" || t == "NAINDP") return {3, 3};
    if (t == "YACNST") return {4, 4};
    if (t == "YAPOWR" || t == "YABRCK" || t == "YAREFN" || t == "YAWEAP" || t == "YAGRND") return {3, 3};
    if (t == "CAOILD" || t == "CAPOWR") return {2, 2};
    if (t == "CAOUTP") return {4, 3};
    if (t == "CAHOSP" || t == "CATHOSP") return {6, 4};
    if (t == "CAWA2A" || t == "CAWA2B" || t == "CAARMR") return {4, 4};
    if (t == "CAFNCB" || t == "CAFNCW") return {1, 1};
    return {0, 0};
}

std::uint8_t inferPassMask(int kind) {
    switch (kind) {
        case 0: case 1: case 5: case 7: return 95;
        case 2: return 248;
        case 3: case 4: return 16;
        case 6: return 216;
        default: return 0;
    }
}

std::uint8_t movePassMask(Move m) {
    switch (m) {
        case Move::Foot: return 1u << 0;
        case Move::Land: return (1u << 1) | (1u << 2);
        case Move::Water: return 1u << 5;
        case Move::Amphibious: return 1u << 6;
        case Move::Air: return 1u << 4;
    }
    return 0;
}

int zoneIndex(Move m) {
    switch (m) {
        case Move::Foot: return 7;
        case Move::Land: return 0;
        case Move::Water: return 10;
        case Move::Amphibious: return 5;
        case Move::Air: return 9;
    }
    return 0;
}

bool kindAllows(int kind, Move m) {
    if (kind < 0) return false;
    return (inferPassMask(kind) & movePassMask(m)) != 0;
}

std::vector<int> extractInts(std::string_view text) {
    std::vector<int> out;
    std::size_t i = 0;
    while (i < text.size()) {
        bool neg = false;
        if ((text[i] == '-' || text[i] == '+') && i + 1 < text.size() &&
            text[i + 1] >= '0' && text[i + 1] <= '9') {
            neg = text[i] == '-';
            ++i;
        }
        if (i >= text.size() || text[i] < '0' || text[i] > '9') { ++i; continue; }
        long long v = 0;
        while (i < text.size() && text[i] >= '0' && text[i] <= '9') {
            if (v < 1000000) v = v * 10 + (text[i] - '0');
            ++i;
        }
        out.push_back(static_cast<int>(neg ? -v : v));
        if (out.size() >= 32) break;
    }
    return out;
}

} // namespace

struct Nav::Impl {
    std::vector<std::int8_t> kind;
    std::vector<std::uint8_t> flags;
    std::vector<std::uint8_t> mob_known;
    std::vector<std::uint8_t> mob_pass;
    std::vector<std::uint8_t> occ;
    std::vector<std::uint8_t> occ_next;
    std::vector<std::uint8_t> vis;
    std::vector<std::int32_t> ore_val;
    std::vector<std::int32_t> avoid_until;
    std::vector<std::int32_t> comp_known[5];
    std::vector<std::int32_t> comp_opt[5];
    std::vector<int> queue;
    mutable std::vector<int> wp_g;
    mutable std::vector<int> wp_parent;
    mutable std::vector<std::uint32_t> wp_stamp;
    mutable std::uint32_t wp_gen = 0;

    std::uint64_t topo_ver = 0, built_ver = 0, frontier_ver = 0;
    bool comp_ready = false;
    bool ore_dirty = true;

    int map_w = 0, map_h = 0, frame = 0, waypointCalls = 0;
    std::string coords_text;

    bool have_obs = false;
    int obs_xmin = 1000000, obs_xmax = -1000000;
    int obs_ymin = 1000000, obs_ymax = -1000000;
    int obs_smin = 1000000, obs_smax = -1000000;
    int obs_dmin = 1000000, obs_dmax = -1000000;

    bool bounds_ready = false;
    bool bounds_exact = false;
    int dlo = -64, dhi = 64, slo = 0, shi = 128;
    int scan_x0 = 0, scan_y0 = 0, scan_x1 = 511, scan_y1 = 511;
    Pos center_{128, 128};

    std::vector<Pos> ore_cells_impl;
    std::vector<Pos> frontier;

    Impl()
        : kind(kCells, -1), flags(kCells, 0), mob_known(kCells, 0), mob_pass(kCells, 0),
          occ(kCells, 0), occ_next(kCells, 0), vis(kCells, 0), ore_val(kCells, 0), avoid_until(kCells, 0) {
        for (int m = 0; m < 5; ++m) {
            comp_known[m].assign(kCells, 0);
            comp_opt[m].assign(kCells, 0);
        }
        queue.reserve(32768);
    }

    void touch() { ++topo_ver; }

    bool sampledIdx(int i) const { return (flags[i] & F_SAMPLED) != 0; }
    bool obstructedIdx(int i) const { return (flags[i] & F_OBSTRUCT) != 0; }
    bool blockedFlagIdx(int i) const { return (flags[i] & F_BLOCK) != 0; }

    bool interiorIdx(int i) const {
        if (i < 0 || i >= kCells) return false;
        if (sampledIdx(i) || kind[i] >= 0 || occ[i]) return true;
        if (!bounds_ready) return true;
        int x = i & 511, y = i >> 9;
        int s = x + y, d = x - y;
        return s >= slo && s <= shi && d >= dlo && d <= dhi;
    }

    int stateIdx(int i, Move m, bool allowUnknown) const {
        if (i < 0 || i >= kCells) return -1;
        if (!interiorIdx(i)) return -1;
        if (m == Move::Air) {
            if (occ[i]) return -1;
            return 1;
        }
        if (occ[i] || obstructedIdx(i)) return -1;
        int bit = 1 << static_cast<int>(m);
        if (mob_known[i] & bit) return (mob_pass[i] & bit) ? 1 : -1;
        if (kind[i] >= 0) return kindAllows(kind[i], m) ? 1 : -1;
        return allowUnknown ? 1 : 0;
    }

    void noteObs(int x, int y) {
        have_obs = true;
        obs_xmin = std::min(obs_xmin, x);
        obs_xmax = std::max(obs_xmax, x);
        obs_ymin = std::min(obs_ymin, y);
        obs_ymax = std::max(obs_ymax, y);
        int s = x + y, d = x - y;
        obs_smin = std::min(obs_smin, s);
        obs_smax = std::max(obs_smax, s);
        obs_dmin = std::min(obs_dmin, d);
        obs_dmax = std::max(obs_dmax, d);
    }

    void recomputeOccupied(const Ctx& c) {
        std::fill(occ_next.begin(), occ_next.end(), 0);
        auto markOne = [&](const Obj& o) {
            Foot f = buildingFoot(o.type);
            bool bld = o.category == "building";
            if (f.w == 0) {
                if (!bld) return;
                f = {1, 1};
            } else if (!bld && o.category != "building") {
                bld = true;
            }
            if (!bld || !o.p.valid()) return;
            for (int dy = 0; dy < f.h; ++dy) {
                int y = o.p.y + dy;
                if (static_cast<unsigned>(y) >= 512u) continue;
                for (int dx = 0; dx < f.w; ++dx) {
                    int x = o.p.x + dx;
                    if (static_cast<unsigned>(x) >= 512u) continue;
                    occ_next[y * kSide + x] = 1;
                }
            }
        };
        for (const auto& o : c.buildings) markOne(o);
        for (const auto& o : c.enemies) markOne(o);
        for (const auto& o : c.neutrals) markOne(o);
        bool changed = false;
        for (int i = 0; i < kCells; ++i) {
            if (occ[i] != occ_next[i]) { changed = true; break; }
        }
        occ.swap(occ_next);
        if (changed) touch();
    }

    void recomputeBounds(const Ctx& c) {
        int rawW = 0, rawH = 0;
        if (map_w > 0 && map_h > 0) {
            rawW = map_w <= 256 ? map_w : map_w / 2;
            rawH = map_h <= 256 ? map_h : map_h / 2;
        } else if (have_obs) {
            int span = std::max(obs_xmax - obs_xmin + 1, obs_ymax - obs_ymin + 1);
            rawW = std::clamp(span + 16, 32, 180);
            rawH = std::clamp(span + 16, 32, 180);
        } else {
            rawW = rawH = 48;
        }
        rawW = std::clamp(rawW, 8, 256);
        rawH = std::clamp(rawH, 8, 256);

        int ndlo = -rawW, ndhi = rawW;
        int nslo = 0, nshi = 2 * rawH;
        bool exact = false;
        bool haveS = false;

        auto fitsObs = [&](int dl, int dh, int sl, int sh) {
            if (!have_obs) return true;
            const int tol = 4;
            return !(obs_dmin < dl - tol || obs_dmax > dh + tol ||
                     obs_smin < sl - tol || obs_smax > sh + tol);
        };

        // In rx-ry the stock playable polygon is an inset of the full map's
        // isometric diamond. Stay away from the outer edit-only map margin
        // when proposing black-shroud targets; sampled cells can widen it.
        if (coords_text == "rx-ry" && map_w >= 32 && map_h >= 32 && map_w <= 256 && map_h <= 256) {
            ndlo = -rawW + 8;
            ndhi = rawW - 8;
            nslo = rawW + 12;
            nshi = rawW + 2 * rawH - std::max(12, 3 * (rawH - rawW) / 2);
            haveS = nslo < nshi;
            exact = haveS;
        }
        std::vector<int> nums = (exact || coords_text.empty()) ? std::vector<int>{} : extractInts(coords_text);
        if (nums.size() >= 4) {
            int c_dlo = 2 * nums[0] - 512, c_dhi = 2 * (nums[0] + nums[2]) - 512;
            int c_slo = 2 * nums[1], c_shi = 2 * (nums[1] + nums[3]);
            if (fitsObs(c_dlo, c_dhi, c_slo, c_shi)) {
                ndlo = c_dlo; ndhi = c_dhi; nslo = c_slo; nshi = c_shi;
                exact = true; haveS = true;
            } else {
                int b_dlo = 2 * nums[0] - 512, b_dhi = 2 * nums[2] - 512;
                int b_slo = 2 * nums[1], b_shi = 2 * nums[3];
                if (fitsObs(b_dlo, b_dhi, b_slo, b_shi)) {
                    ndlo = b_dlo; ndhi = b_dhi; nslo = b_slo; nshi = b_shi;
                    exact = true; haveS = true;
                }
            }
        } else if (nums.size() >= 2) {
            int c_dlo = 2 * nums[0] - 512, c_dhi = 2 * (nums[0] + rawW) - 512;
            int c_slo = 2 * nums[1], c_shi = 2 * (nums[1] + rawH);
            if (fitsObs(c_dlo, c_dhi, c_slo, c_shi)) {
                ndlo = c_dlo; ndhi = c_dhi; nslo = c_slo; nshi = c_shi;
                exact = true; haveS = true;
            }
        }

        if (have_obs) {
            if (!haveS) {
                int pmin = obs_smin, pmax = obs_smax;
                if (c.rally.valid()) {
                    int rs = c.rally.x + c.rally.y;
                    pmin = std::min(pmin, rs);
                    pmax = std::max(pmax, rs);
                }
                if (c.enemyBase.valid()) {
                    int es = c.enemyBase.x + c.enemyBase.y;
                    pmin = std::min(pmin, es);
                    pmax = std::max(pmax, es);
                }
                int cS = (pmin + pmax) / 2;
                int half = rawH + std::max(18, rawH / 3);
                nslo = cS - half;
                nshi = cS + half;
            }
            ndlo = std::min(ndlo, obs_dmin - (exact ? 0 : 2));
            ndhi = std::max(ndhi, obs_dmax + (exact ? 0 : 2));
            nslo = std::min(nslo, obs_smin - (exact ? 0 : 4));
            nshi = std::max(nshi, obs_smax + (exact ? 0 : 4));
        } else {
            int cS = c.rally.valid() ? (c.rally.x + c.rally.y) : 0;
            int half = rawH + 24;
            nslo = cS - half; nshi = cS + half;
            ndlo -= 4; ndhi += 4;
        }
        if (!exact) { ndlo -= 2; ndhi += 2; }
        ndlo = std::clamp(ndlo, -511, 511);
        ndhi = std::clamp(ndhi, -511, 511);
        nslo = std::clamp(nslo, 0, 1022);
        nshi = std::clamp(nshi, 0, 1022);

        int nx0 = std::clamp(floorDiv2(nslo + ndlo) - 1, 0, 511);
        int nx1 = std::clamp(floorDiv2(nshi + ndhi) + 1, 0, 511);
        int ny0 = std::clamp(floorDiv2(nslo - ndhi) - 1, 0, 511);
        int ny1 = std::clamp(floorDiv2(nshi - ndlo) + 1, 0, 511);

        bool changed = !bounds_ready || exact != bounds_exact || ndlo != dlo || ndhi != dhi ||
                       nslo != slo || nshi != shi ||
                       nx0 != scan_x0 || nx1 != scan_x1 || ny0 != scan_y0 || ny1 != scan_y1;
        bounds_ready = true;
        bounds_exact = exact;
        dlo = ndlo; dhi = ndhi; slo = nslo; shi = nshi;
        scan_x0 = nx0; scan_x1 = nx1; scan_y0 = ny0; scan_y1 = ny1;

        int smid = (slo + shi) / 2;
        int dmid = (dlo + dhi) / 2;
        int cxp = (smid + dmid) / 2;
        int cyp = (smid - dmid) / 2;
        if (exact) {
            center_ = {std::clamp(cxp, 0, 511), std::clamp(cyp, 0, 511)};
        } else if (c.rally.valid()) {
            center_ = c.rally;
        } else {
            center_ = {std::clamp(cxp, 0, 511), std::clamp(cyp, 0, 511)};
        }
        if (changed) touch();
    }

    void rebuildOre() {
        ore_cells_impl.clear();
        for (int y = 0; y < 512; ++y) {
            for (int x = 0; x < 512; ++x) {
                int i = y * kSide + x;
                if ((flags[i] & F_RESOURCE) && ore_val[i] > 0)
                    ore_cells_impl.push_back({x, y});
            }
        }
        ore_dirty = false;
    }

    void rebuildFrontier() {
        frontier.clear();
        for (int y = scan_y0; y <= scan_y1; ++y) {
            for (int x = scan_x0; x <= scan_x1; ++x) {
                int i = y * kSide + x;
                if (kind[i] >= 0 || sampledIdx(i) || occ[i]) continue;
                if (!interiorIdx(i)) continue;
                bool edge = false;
                for (int dy = -1; dy <= 1 && !edge; ++dy) {
                    int ny = y + dy;
                    if (static_cast<unsigned>(ny) >= 512u) continue;
                    for (int dx = -1; dx <= 1; ++dx) {
                        if (!dx && !dy) continue;
                        int nx = x + dx;
                        if (static_cast<unsigned>(nx) >= 512u) continue;
                        int ni = ny * kSide + nx;
                        if (sampledIdx(ni) && kind[ni] >= 0 && !occ[ni] && !obstructedIdx(ni)) {
                            edge = true;
                            break;
                        }
                    }
                }
                if (edge) frontier.push_back({x, y});
            }
        }
    }

    void rebuildComponents() {
        for (int m = 0; m < 5; ++m) {
            Move mv = static_cast<Move>(m);
            for (int opt = 0; opt < 2; ++opt) {
                std::vector<std::int32_t>& lab = opt ? comp_opt[m] : comp_known[m];
                std::fill(lab.begin(), lab.end(), 0);
                int cid = 0;
                for (int y = scan_y0; y <= scan_y1; ++y) {
                    for (int x = scan_x0; x <= scan_x1; ++x) {
                        int start = y * kSide + x;
                        if (lab[start]) continue;
                        if (stateIdx(start, mv, opt != 0) != 1) continue;
                        ++cid;
                        lab[start] = cid;
                        queue.clear();
                        queue.push_back(start);
                        for (std::size_t head = 0; head < queue.size(); ++head) {
                            int cur = queue[head];
                            int cx = cur & 511, cy = cur >> 9;
                            auto tryAdd = [&](int ni) {
                                if (lab[ni]) return;
                                if (stateIdx(ni, mv, opt != 0) != 1) return;
                                lab[ni] = cid;
                                queue.push_back(ni);
                            };
                            if (cx > scan_x0) tryAdd(cur - 1);
                            if (cx < scan_x1) tryAdd(cur + 1);
                            if (cy > scan_y0) tryAdd(cur - kSide);
                            if (cy < scan_y1) tryAdd(cur + kSide);
                        }
                    }
                }
            }
        }
        comp_ready = true;
    }

    Pos nearestNeighbor(Pos goal, Pos anchor, Move m, int radius, bool allowUnknown, int compFilter) const {
        if (!goal.valid()) return {-1, -1};
        radius = std::clamp(radius, 0, 32);
        int mi = static_cast<int>(m);
        int bestScore = INT_MAX;
        Pos best{-1, -1};
        bool anchorOk = anchor.valid();
        for (int dy = -radius; dy <= radius; ++dy) {
            int y = goal.y + dy;
            if (static_cast<unsigned>(y) >= 512u) continue;
            for (int dx = -radius; dx <= radius; ++dx) {
                int x = goal.x + dx;
                if (static_cast<unsigned>(x) >= 512u) continue;
                if (!dx && !dy) continue;
                int ci = y * kSide + x;
                if (!interiorIdx(ci) || avoid_until[ci] > frame) continue;
                if (stateIdx(ci, m, allowUnknown) != 1) continue;
                if (compFilter > 0) {
                    if (!comp_ready || comp_opt[mi][ci] != compFilter) continue;
                }
                int score = d2(goal, {x, y}) * 100;
                if (anchorOk) score += cheb(anchor, {x, y}) * 2;
                if (allowUnknown && stateIdx(ci, m, false) != 1) score += 300;
                if (score < bestScore) {
                    bestScore = score;
                    best = {x, y};
                }
            }
        }
        return best;
    }

    int routeCost(Pos from, Pos to, Move m) const {
        if (!from.valid() || !to.valid()) return -1;
        int mi = static_cast<int>(m);
        if (mi < 0 || mi > 4) return -1;
        int fi = cellIndex(from), ti = cellIndex(to);
        if (!interiorIdx(fi) || !interiorIdx(ti)) return -1;
        Pos fp = from;
        if (stateIdx(fi, m, true) != 1) {
            if (!(occ[fi] || blockedFlagIdx(fi) || obstructedIdx(fi))) return -1;
            fp = nearestNeighbor(from, from, m, 8, true, 0);
            if (!fp.valid()) return -1;
            fi = cellIndex(fp);
            if (stateIdx(fi, m, true) != 1) return -1;
        }
        int fopt = comp_ready ? comp_opt[mi][fi] : 0;
        if (comp_ready && !fopt) return -1;
        Pos tp = to;
        if (stateIdx(ti, m, true) != 1) {
            if (!(occ[ti] || blockedFlagIdx(ti) || obstructedIdx(ti))) return -1;
            tp = nearestNeighbor(to, fp, m, 8, true, fopt);
            if (!tp.valid()) return -1;
            ti = cellIndex(tp);
        }
        if (!comp_ready) {
            if (stateIdx(ti, m, false) != 1) return -1;
            int dx = std::abs(tp.x - fp.x), dy = std::abs(tp.y - fp.y);
            int mn = std::min(dx, dy), mx = std::max(dx, dy);
            return mx * 10 + mn * 4;
        }
        int topt = comp_opt[mi][ti];
        if (!topt || topt != fopt) return -1;
        if (tp == fp) return 0;
        bool fKnown = stateIdx(fi, m, false) == 1;
        bool tKnown = stateIdx(ti, m, false) == 1;
        bool knownPath = fKnown && tKnown && comp_known[mi][fi] > 0 &&
                         comp_known[mi][fi] == comp_known[mi][ti];
        int dx = std::abs(tp.x - fp.x), dy = std::abs(tp.y - fp.y);
        int mn = std::min(dx, dy), mx = std::max(dx, dy);
        int base = mx * 10 + mn * 4;
        if (knownPath) return base;
        return base * 2 + 60;
    }

    Pos snapImpl(Pos goal, Pos from, Move m, int radius, bool unknown) const {
        if (!goal.valid()) return {-1, -1};
        int gi = cellIndex(goal);
        int mi = static_cast<int>(m);
        int comp = 0;
        if (from.valid()) {
            int fi = cellIndex(from);
            if (interiorIdx(fi) && comp_ready && stateIdx(fi, m, true) == 1)
                comp = comp_opt[mi][fi];
        }
        if (interiorIdx(gi) && avoid_until[gi] <= frame && stateIdx(gi, m, unknown) == 1 &&
                (comp == 0 || comp_opt[mi][gi] == comp)) return goal;
        if (radius <= 0) return {-1, -1};
        return nearestNeighbor(goal, from.valid() ? from : goal, m, radius, unknown, comp);
    }

    Pos scoutImpl(Pos from, Move m, Pos bias, int salt) const {
        if (!from.valid()) return {-1, -1};
        int fi = cellIndex(from);
        if (!interiorIdx(fi)) return {-1, -1};
        std::uint64_t seed = static_cast<std::uint64_t>(salt) * 0x9e3779b97f4a7c15ULL;
        seed ^= static_cast<std::uint64_t>(from.x) * 0x100000001b3ULL;
        seed ^= static_cast<std::uint64_t>(from.y) * 0x85ebca6bULL;
        auto jitter = [&](Pos p) -> int {
            std::uint64_t h = seed;
            h ^= static_cast<std::uint64_t>(p.x + 1) * 0x9e3779b1ULL;
            h ^= static_cast<std::uint64_t>(p.y + 1) * 0x85ebca77ULL;
            h ^= h >> 33;
            h *= 0xff51afd7ed558ccdULL;
            h ^= h >> 33;
            return static_cast<int>(h % 64u);
        };
        const int biasW = bias.valid() ? 3 : 0;
        auto eval = [&](Pos p, int rc) -> long long {
            long long sc = rc;
            if (bias.valid()) sc += static_cast<long long>(cheb(p, bias)) * biasW;
            sc += jitter(p);
            return sc;
        };
        Pos best{-1, -1};
        long long bestScore = LLONG_MAX;
        std::size_t n = frontier.size();
        std::size_t stride = n > 6000 ? n / 6000 : 1;
        for (std::size_t k = 0; k < n; k += stride) {
            Pos p = frontier[k];
            int ci = cellIndex(p);
            if (avoid_until[ci] > frame || stateIdx(ci, m, true) != 1) continue;
            int rc = routeCost(from, p, m);
            if (rc < 0) continue;
            long long sc = eval(p, rc);
            if (sc < bestScore) { bestScore = sc; best = p; }
        }
        if (best.valid()) return best;
        int step = (scan_x1 - scan_x0 < 80 || scan_y1 - scan_y0 < 80) ? 2 : 4;
        for (int y = scan_y0; y <= scan_y1; y += step) {
            for (int x = scan_x0; x <= scan_x1; x += step) {
                int ci = y * kSide + x;
                if (kind[ci] >= 0 || sampledIdx(ci) || occ[ci] || avoid_until[ci] > frame) continue;
                if (!interiorIdx(ci)) continue;
                if (stateIdx(ci, m, true) != 1) continue;
                Pos p{x, y};
                int rc = routeCost(from, p, m);
                if (rc < 0) continue;
                long long sc = eval(p, rc);
                if (sc < bestScore) { bestScore = sc; best = p; }
            }
        }
        if (best.valid()) return best;
        if (bias.valid() && avoid_until[cellIndex(bias)] <= frame &&
                stateIdx(cellIndex(bias), m, true) == 1 && routeCost(from, bias, m) >= 0)
            return bias;
        if (center_.valid() && avoid_until[cellIndex(center_)] <= frame &&
                stateIdx(cellIndex(center_), m, true) == 1 && routeCost(from, center_, m) >= 0)
            return center_;
        return {-1, -1};
    }
};

Nav::Nav() : p_(std::make_unique<Impl>()) {}
Nav::~Nav() = default;

void Nav::update(const Ctx& c) {
    Impl& p = *p_;
    p.frame = c.frame;
    p.waypointCalls = 0;
    std::fill(p.vis.begin(), p.vis.end(), 0);

    const auto& info = c.rules.info();
    const Value* mi = &info["map"];
    if (!mi->is_object() || mi->operator[]("width").integer(0) <= 0) {
        const auto& vm = c.v["matchInfo"]["map"];
        if (vm.is_object()) mi = &vm;
    }
    if (mi->is_object()) {
        int w = static_cast<int>((*mi)["width"].integer(0));
        int h = static_cast<int>((*mi)["height"].integer(0));
        if (w > 0 && h > 0) { p.map_w = w; p.map_h = h; }
        auto cs = (*mi)["coordinates"].string();
        if (!cs.empty()) { p.coords_text.assign(cs); }
    }

    for (const auto& row : c.v["exploredTerrain"].array()) {
        int y = static_cast<int>(row["y"].integer(-1));
        int x0 = static_cast<int>(row["x"].integer(-1));
        if (y < 0 || y >= 512 || x0 < -512 || x0 > 1023) continue;
        auto cells = row["cells"].string();
        std::size_t lim = std::min<std::size_t>(cells.size(), 512);
        for (std::size_t i = 0; i < lim; ++i) {
            char ch = cells[i];
            int k = -1;
            bool visible = false;
            if (ch >= '0' && ch <= '9') k = ch - '0';
            else if (ch >= 'a' && ch <= 'b') k = ch - 'a' + 10;
            else if (ch >= 'g' && ch <= 'r') { k = ch - 'g'; visible = true; }
            else continue;
            int x = x0 + static_cast<int>(i);
            if (!inGrid(x, y)) continue;
            p.noteObs(x, y);
            int idx = y * kSide + x;
            if (visible) p.vis[idx] = 1;
            bool wasSampled = p.sampledIdx(idx);
            int oldKind = p.kind[idx];
            if (!wasSampled) p.flags[idx] |= F_SAMPLED;
            if (oldKind < 0 || visible) {
                if (p.kind[idx] != static_cast<std::int8_t>(k)) {
                    p.kind[idx] = static_cast<std::int8_t>(k);
                    p.touch();
                }
            }
            if (!wasSampled) p.touch();
            if (k == 5 && !(p.flags[idx] & F_RESOURCE)) {
                p.flags[idx] |= F_RESOURCE;
                if (p.ore_val[idx] == 0) p.ore_val[idx] = 1;
                p.ore_dirty = true;
            }
        }
    }

    for (const auto& tile : c.v["terrain"].array()) {
        int x = static_cast<int>(tile["x"].integer(-1));
        int y = static_cast<int>(tile["y"].integer(-1));
        int k = static_cast<int>(tile["kind"].integer(-1));
        if (!inGrid(x, y) || k < 0 || k > 11) continue;
        int idx = y * kSide + x;
        p.noteObs(x, y);
        p.vis[idx] = 2;
        bool wasSampled = p.sampledIdx(idx);
        int oldKind = p.kind[idx];
        std::uint8_t oldKnown = p.mob_known[idx];
        std::uint8_t oldPass = p.mob_pass[idx];
        std::uint8_t oldFlags = p.flags[idx] & (F_OBSTRUCT | F_BLOCK | F_RESOURCE | F_GEMS);

        p.kind[idx] = static_cast<std::int8_t>(k);
        p.flags[idx] |= F_SAMPLED;

        bool obstructed = tile["obstructed"].boolean(false);
        int bridge = static_cast<int>(tile["bridgeDeck"].integer(0));
        auto obj = tile["object"].string();
        auto overlay = tile["overlay"].string();
        int passRaw = tile["passable"].is_number() ? static_cast<int>(tile["passable"].integer(-1)) : -1;
        bool block = obstructed || !obj.empty() || (!overlay.empty() && bridge == 0);
        if (obstructed) p.flags[idx] |= F_OBSTRUCT; else p.flags[idx] &= static_cast<std::uint8_t>(~F_OBSTRUCT);
        if (block) p.flags[idx] |= F_BLOCK; else p.flags[idx] &= static_cast<std::uint8_t>(~F_BLOCK);

        const auto& zarr = tile["zones"];
        bool hasZones = zarr.is_array() && zarr.size() >= 13;
        bool hasPass = passRaw >= 0;
        std::uint8_t base = hasPass ? static_cast<std::uint8_t>(passRaw & 0xFF) : inferPassMask(k);
        std::uint8_t known = 0x1F, passBits = 0;
        for (int mi = 0; mi < 5; ++mi) {
            Move mv = static_cast<Move>(mi);
            bool ok = (base & movePassMask(mv)) != 0;
            if (hasZones) {
                int zv = static_cast<int>(zarr[static_cast<std::size_t>(zoneIndex(mv))].integer(-1));
                if (zv <= 0) ok = false;
            }
            if (obstructed && mv != Move::Air) ok = false;
            if (!hasZones && !obj.empty() && (mv == Move::Land || mv == Move::Amphibious)) ok = false;
            if (!hasZones && !overlay.empty() && bridge == 0 && mv != Move::Air) ok = false;
            if (ok) passBits |= static_cast<std::uint8_t>(1u << mi);
        }
        p.mob_known[idx] = known;
        p.mob_pass[idx] = passBits;

        bool oreNum = tile["ore"].is_number();
        int oreInt = oreNum ? static_cast<int>(tile["ore"].integer(0)) : 0;
        bool gems = tile["gems"].boolean(false);
        bool resource = (k == 5) || (oreNum && oreInt > 0) || gems;
        if (resource) p.flags[idx] |= F_RESOURCE; else p.flags[idx] &= static_cast<std::uint8_t>(~F_RESOURCE);
        if (gems) p.flags[idx] |= F_GEMS; else p.flags[idx] &= static_cast<std::uint8_t>(~F_GEMS);
        int newOre = oreNum ? std::max(0, oreInt) : (resource ? 1 : 0);
        if (resource && newOre == 0) newOre = 1;
        if (p.ore_val[idx] != newOre) {
            p.ore_val[idx] = newOre;
            p.ore_dirty = true;
        }
        bool changed = !wasSampled || oldKind != k || oldKnown != known || oldPass != passBits ||
                       oldFlags != (p.flags[idx] & (F_OBSTRUCT | F_BLOCK | F_RESOURCE | F_GEMS));
        if (changed) p.touch();
    }

    p.recomputeOccupied(c);
    p.recomputeBounds(c);
    if (p.ore_dirty) p.rebuildOre();
    if (p.frontier_ver != p.topo_ver) {
        p.rebuildFrontier();
        p.frontier_ver = p.topo_ver;
    }
    if (!p.comp_ready || p.built_ver != p.topo_ver) {
        p.rebuildComponents();
        p.built_ver = p.topo_ver;
    }
}

int Nav::kind(Pos p) const {
    if (!p.valid()) return -1;
    return static_cast<int>(p_->kind[cellIndex(p)]);
}

int Nav::ore(Pos p) const {
    if (!p.valid()) return 0;
    int i = cellIndex(p);
    if (!(p_->flags[i] & F_RESOURCE)) return 0;
    return static_cast<int>(p_->ore_val[i]);
}

bool Nav::visible(Pos p) const {
    return p.valid() && p_->vis[cellIndex(p)] != 0;
}

bool Nav::sampled(Pos p) const {
    return p.valid() && p_->sampledIdx(cellIndex(p));
}

bool Nav::live_sample(Pos p) const {
    return p.valid() && p_->vis[cellIndex(p)] == 2;
}

bool Nav::occupied(Pos p) const {
    return p.valid() && p_->occ[cellIndex(p)] != 0;
}

bool Nav::blocked(Pos p) const {
    if (!p.valid()) return false;
    int i = cellIndex(p);
    return p_->occ[i] || p_->obstructedIdx(i) || p_->blockedFlagIdx(i) ||
           p_->kind[i] == 3 || p_->kind[i] == 4;
}

bool Nav::interior(Pos p) const {
    return p.valid() && p_->interiorIdx(cellIndex(p));
}

bool Nav::goal_ok(Pos p) const {
    return interior(p) && p_->avoid_until[cellIndex(p)] <= p_->frame;
}

void Nav::avoid_goal(Pos p, int untilFrame) const {
    if (p.valid()) p_->avoid_until[cellIndex(p)] = std::max(p_->avoid_until[cellIndex(p)], untilFrame);
}

bool Nav::traversable(Pos p, Move m, bool unknown) const {
    if (!p.valid()) return false;
    return p_->stateIdx(cellIndex(p), m, unknown) == 1;
}

int Nav::route(Pos from, Pos to, Move m) const {
    return p_->routeCost(from, to, m);
}

Pos Nav::snap(Pos goal, Pos from, Move m, int radius, bool unknown) const {
    return p_->snapImpl(goal, from, m, radius, unknown);
}

Pos Nav::waypoint(Pos from, Pos goal, Move m, int stride) const {
    Impl& p = *p_;
    int mi = static_cast<int>(m);
    if (mi < 0 || mi > 4 || !from.valid() || !goal.valid() || !goal_ok(goal) || stride <= 0)
        return {-1, -1};
    // New group orders can coincide on one decision. Let excess actors keep
    // their old movement until the next decision instead of growing CPU work.
    if (p.waypointCalls >= 36) return {-1, -1};
    ++p.waypointCalls;
    int gi = cellIndex(goal);
    if (p.stateIdx(gi, m, true) != 1 || p.avoid_until[gi] > p.frame) {
        Pos ng = p.snapImpl(goal, from, m, 8, true);
        if (!ng.valid() || !goal_ok(ng) || p.stateIdx(cellIndex(ng), m, true) != 1)
            return {-1, -1};
        goal = ng;
        gi = cellIndex(goal);
    }
    int fi = cellIndex(from);
    if (!p.interiorIdx(fi) || p.avoid_until[fi] > p.frame) {
        if (!p.occ[fi] && !p.blockedFlagIdx(fi) && !p.obstructedIdx(fi)) return {-1, -1};
        Pos nf = p.nearestNeighbor(from, from, m, 8, true, 0);
        if (!nf.valid() || !p.interiorIdx(cellIndex(nf)) || p.avoid_until[cellIndex(nf)] > p.frame)
            return {-1, -1};
        from = nf;
        fi = cellIndex(from);
    }
    if (p.stateIdx(fi, m, true) != 1) {
        if (!p.occ[fi] && !p.blockedFlagIdx(fi) && !p.obstructedIdx(fi)) return {-1, -1};
        Pos nf = p.nearestNeighbor(from, from, m, 8, true, 0);
        if (!nf.valid() || p.stateIdx(cellIndex(nf), m, true) != 1) return {-1, -1};
        from = nf;
        fi = cellIndex(from);
    }
    if (fi == gi) return goal;

    if (p.wp_stamp.size() != static_cast<std::size_t>(kCells)) {
        p.wp_stamp.assign(kCells, 0);
        p.wp_g.assign(kCells, 0);
        p.wp_parent.assign(kCells, -1);
    }
    if (++p.wp_gen == 0) {
        std::fill(p.wp_stamp.begin(), p.wp_stamp.end(), 0);
        p.wp_gen = 1;
    }
    const std::uint32_t gen = p.wp_gen;
    auto heuristic = [&](int x, int y) {
        int dx = std::abs(x - goal.x), dy = std::abs(y - goal.y);
        int mn = std::min(dx, dy), mx = std::max(dx, dy);
        return mx * 10 + mn * 4;
    };

    using OpenItem = std::pair<int, int>;
    std::priority_queue<OpenItem, std::vector<OpenItem>, std::greater<OpenItem>> open;
    p.wp_stamp[fi] = gen;
    p.wp_g[fi] = 0;
    p.wp_parent[fi] = -1;
    open.push({heuristic(from.x, from.y), fi});
    int startH = heuristic(from.x, from.y);
    int bestNode = fi, bestH = startH, bestG = 0;
    bool found = false;
    int expanded = 0;
    constexpr int kMaxExpansions = 3000;
    static constexpr int dxs[8] = {1, -1, 0, 0, 1, 1, -1, -1};
    static constexpr int dys[8] = {0, 0, 1, -1, 1, -1, 1, -1};

    while (!open.empty() && expanded < kMaxExpansions) {
        OpenItem item = open.top();
        open.pop();
        int cur = item.second;
        int cx = cur & 511, cy = cur >> 9;
        int cg = p.wp_g[cur];
        if (item.first != cg + heuristic(cx, cy)) continue;
        ++expanded;
        if (cy * kSide + cx == gi) { found = true; bestNode = cur; break; }
        int ch = heuristic(cx, cy);
        if (ch < bestH || (ch == bestH && cg < bestG)) {
            bestH = ch;
            bestG = cg;
            bestNode = cur;
        }
        for (int d = 0; d < 8; ++d) {
            int nx = cx + dxs[d], ny = cy + dys[d];
            if (!inGrid(nx, ny)) continue;
            int ni = ny * kSide + nx;
            if (p.avoid_until[ni] > p.frame) continue;
            if (p.stateIdx(ni, m, true) != 1) continue;
            bool diagonal = dxs[d] != 0 && dys[d] != 0;
            if (diagonal) {
                int n1 = cy * kSide + nx, n2 = ny * kSide + cx;
                if (p.stateIdx(n1, m, true) != 1 || p.stateIdx(n2, m, true) != 1) continue;
                if (p.avoid_until[n1] > p.frame || p.avoid_until[n2] > p.frame) continue;
            }
            bool known = p.stateIdx(ni, m, false) == 1;
            int stepCost = (diagonal ? 14 : 10) + (known ? 0 : (diagonal ? 7 : 6));
            int ng = cg + stepCost;
            if (p.wp_stamp[ni] == gen && ng >= p.wp_g[ni]) continue;
            p.wp_stamp[ni] = gen;
            p.wp_g[ni] = ng;
            p.wp_parent[ni] = cur;
            int nh = heuristic(nx, ny);
            if (nh < bestH || (nh == bestH && ng < bestG)) {
                bestH = nh;
                bestG = ng;
                bestNode = ni;
            }
            open.push({ng + nh, ni});
        }
    }

    if (!found && (bestNode == fi || bestH >= startH - 10)) return {-1, -1};
    int target = found ? gi : bestNode;
    std::vector<int> path;
    for (int cur = target; cur != -1; cur = p.wp_parent[cur]) {
        path.push_back(cur);
        if (cur == fi || path.size() > 65536) break;
    }
    if (path.empty() || path.back() != fi) return {-1, -1};
    std::reverse(path.begin(), path.end());
    if (path.size() <= 1) return goal;

    int stop = 1;
    for (int k = 1; k < static_cast<int>(path.size()) && k <= stride; ++k) {
        int node = path[k];
        bool known = p.stateIdx(node, m, false) == 1;
        stop = k;
        if (!known) {
            if (m == Move::Water && k >= 3) stop = k-1;
            break;
        }
    }
    int out = path[stop];
    return {out & 511, out >> 9};
}

Pos Nav::water_sidestep(Pos from, Pos goal, int salt) const {
    if (!from.valid() || !goal.valid()) return {};
    const Impl& p = *p_;
    const int comp = p.comp_known[static_cast<int>(Move::Water)][cellIndex(from)];
    if (!comp) return {};
    constexpr std::array<Pos, 12> rim{{{-6, -3}, {-6, 3}, {6, -3}, {6, 3}, {-3, -6}, {-3, 6},
                                       {3, -6}, {3, 6}, {-8, 0}, {8, 0}, {0, -8}, {0, 8}}};
    Pos best;
    double top = -1e9;
    for (int dy = -14; dy <= 14; dy += 2) {
        for (int dx = -14; dx <= 14; dx += 2) {
            if (std::max(std::abs(dx), std::abs(dy)) < 4) continue;
            const Pos q{from.x + dx, from.y + dy};
            if (!goal_ok(q) || !traversable(q, Move::Water)) continue;
            const int i = cellIndex(q);
            if (p.comp_known[static_cast<int>(Move::Water)][i] != comp) continue;
            double score = -1.85 * dist(q, goal) - 0.55 * dist(q, from);
            for (Pos k : rim) {
                k.x += q.x;
                k.y += q.y;
                if (interior(k) && kind(k) < 0) score += 3.7;
            }
            unsigned jitter = unsigned(i)*2654435761u ^ unsigned(salt)*2246822519u;
            jitter ^= jitter >> 16;
            score += (jitter & 63u) * 0.075;
            if (score > top) { top = score; best = q; }
        }
    }
    return best;
}

Pos Nav::scout(Pos from, Move m, Pos bias, int salt) const {
    return p_->scoutImpl(from, m, bias, salt);
}

Pos Nav::ore_near(Pos from, int radius) const {
    if (!from.valid()) return {-1, -1};
    int r2 = radius * radius;
    int bestD = INT_MAX;
    Pos best{-1, -1};
    for (Pos o : p_->ore_cells_impl) {
        int d = d2(from, o);
        if (radius > 0 && d > r2) continue;
        if (d < bestD) { bestD = d; best = o; }
    }
    return best;
}

const std::vector<Pos>& Nav::ore_cells() const {
    return p_->ore_cells_impl;
}

Pos Nav::center() const {
    return p_->center_;
}

} // namespace bot
