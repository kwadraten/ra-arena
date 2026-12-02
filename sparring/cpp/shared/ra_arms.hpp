#ifndef RA_SPARRING_ARMS_HPP
#define RA_SPARRING_ARMS_HPP

#include "ra_knowledge.hpp"
#include "ra_shared.hpp"

#include <cmath>
#include <unordered_map>

namespace ra_sparring {

inline bool air_unit(const Value& unit) {
    return target_class(text(unit, "type"), text(unit, "category")) == Target::Air;
}
inline bool shipyard(SV type) { return one_of(type, {"GAYARD", "NAYARD", "YAYARD"}); }
inline bool naval_unit(const Value& unit) { return text(unit, "category") == "naval"; }

// Observed water only. A water component must be large enough to launch and
// maneuver before the macro invests in a dock. Unknown cells are never orders.
class Waterways {
    std::unordered_map<int, int> regions_;
    std::vector<int> sizes_;

    static bool valid(Point p) { return p.x >= 0 && p.x < 512 && p.y >= 0 && p.y < 512; }
    static int key(Point p) { return p.y * 512 + p.x; }

public:
    explicit Waterways(const Value& terrain) {
        for (const auto& row : terrain.array()) {
            const Point p = point(row);
            if (valid(p) && num(row, "kind") == 2 && !text(row, "overlay").starts_with("BRIDG"))
                regions_.try_emplace(key(p), -1);
        }
        std::vector<int> pending;
        for (auto& [cell, region] : regions_) {
            if (region >= 0) continue;
            const int index = static_cast<int>(sizes_.size());
            region = index;
            pending.clear();
            pending.push_back(cell);
            for (std::size_t i = 0; i < pending.size(); ++i) {
                const Point p{pending[i] % 512, pending[i] / 512};
                for (const Point q : {Point{p.x - 1, p.y}, Point{p.x + 1, p.y}, Point{p.x, p.y - 1}, Point{p.x, p.y + 1}}) {
                    if (!valid(q)) continue;
                    const auto next = regions_.find(key(q));
                    if (next == regions_.end() || next->second >= 0) continue;
                    next->second = index;
                    pending.push_back(next->first);
                }
            }
            sizes_.push_back(static_cast<int>(pending.size()));
        }
    }

    int region(Point p) const {
        if (!valid(p)) return -1;
        const auto it = regions_.find(key(p));
        return it == regions_.end() ? -1 : it->second;
    }

    int region_size(int part) const { return part < 0 ? 0 : sizes_[part]; }

    int dock_water(Point site, int reach) const {
        int largest = 0;
        for (int y = -reach; y <= reach; ++y) for (int x = -reach; x <= reach; ++x) {
            const int part = region({site.x + x, site.y + y});
            if (part >= 0) largest = std::max(largest, sizes_[part]);
        }
        return largest;
    }

    int launch_region(Point home) const {
        if (regions_.empty()) return -1;
        int best = -1;
        int nearest = 11 * 11 + 1;
        for (int y = -11; y <= 11; ++y) for (int x = -11; x <= 11; ++x) {
            const int d = x * x + y * y;
            if (d >= nearest) continue;
            const int part = region({home.x + x, home.y + y});
            if (part < 0 || sizes_[part] < 24) continue;
            nearest = d;
            best = part;
        }
        return best;
    }

    bool reaches(int part, Point target, int range) const {
        if (part < 0) return false;
        for (int y = -range; y <= range; ++y) for (int x = -range; x <= range; ++x)
            if (x * x + y * y <= range * range && region({target.x + x, target.y + y}) == part) return true;
        return false;
    }
};

class ArmsPlan {
    const Value& view_;
    Point home_;
    int cash_, ships_ = 0, hostileShips_ = 0, hostileAir_ = 0, dock_ = 0, pads_ = 0;
    int launchRegion_ = -1;
    bool secureAirTarget_ = false, seaTarget_ = false, pressure_ = false;
    std::unordered_map<SV, int> stock_, lanes_;
    std::vector<const Value*> antiAir_;
    Waterways water_;

    static const Facts& weapon(const Value& unit) {
        return text(unit, "category") == "building" ? building_facts(text(unit, "type")) : facts(text(unit, "type"));
    }
    int coverage(Point at) const {
        int total = 0;
        for (const auto* enemy : antiAir_) {
            const auto& gun = weapon(*enemy);
            const double reach = gun.range + 2.;
            if (dist2(at, point(*enemy)) <= reach * reach) total += gun.vs[3];
        }
        return total;
    }
    int stock(SV type) const {
        const auto it = stock_.find(type);
        return it == stock_.end() ? 0 : it->second;
    }
    bool queued(SV lane) const { return lanes_.contains(lane); }

public:
    explicit ArmsPlan(const Value& view, Point home)
        : view_(view), home_(home), cash_(num(view["economy"], "credits")), water_(view["terrain"]) {
        launchRegion_ = water_.launch_region(home_);
        for (const auto& b : view["buildings"].array()) {
            const auto type = text(b, "type");
            ++stock_[type];
            dock_ += shipyard(type);
            pads_ += one_of(type, {"GAAIRC", "AMRADR"});
        }
        for (const auto& u : view["units"].array()) {
            ++stock_[text(u, "type")];
            ships_ += naval_unit(u);
        }
        for (const auto& q : view["production"].array()) {
            const int n = num(q, "queued") + (text(q, "state") != "queued");
            if (n <= 0) continue;
            stock_[text(q, "type")] += n;
            lanes_[text(q, "category")] += n;
        }
        for (const auto& enemy : view["enemies"].array()) {
            const auto type = text(enemy, "type");
            const auto& gun = weapon(enemy);
            if (gun.vs[3] > 0 && gun.range > 0.) antiAir_.push_back(&enemy);
            hostileShips_ += naval_unit(enemy) || shipyard(type);
            hostileAir_ += air_unit(enemy) && gun.range > 0.;
            const double reach = naval_unit(enemy) ? gun.range + 3. : 13.;
            pressure_ |= gun.vs[2] > 0 && dist2(home_, point(enemy)) <= reach * reach;
        }
        for (const auto& enemy : view["enemies"].array()) {
            const auto& info = weapon(enemy);
            if (air_unit(enemy)) continue;
            if ((info.isBuilding || info.role == "miner") && coverage(point(enemy)) < 4) secureAirTarget_ = true;
            if (info.isBuilding && !seaTarget_ && water_.reaches(launchRegion_, point(enemy), 20)) seaTarget_ = true;
            if (secureAirTarget_ && seaTarget_) break;
        }
    }

    int dock_placement(Point site) const { return std::min(water_.dock_water(site, 4), 160); }

    // Positive scores are mapped into each bot's existing production priorities.
    int production(const Value& action, bool established) const {
        if (!established || text(action, "kind") != "produce") return 0;
        const SV type = text(action, "type"), lane = text(action, "category");
        if (queued(lane)) return 0;
        if (shipyard(type)) {
            const bool scout = water_.region_size(launchRegion_) >= 64 && cash_ >= 5200;
            const bool useful = hostileShips_ || seaTarget_ || scout;
            const auto& economy = view_["economy"];
            const int power = num(economy, "powerOutput") - num(economy, "powerDrain");
            return !dock_ && useful && (!pressure_ || hostileShips_) && cash_ >= 3000 && power >= 25 &&
                launchRegion_ >= 0 ? (hostileShips_ ? 34 : seaTarget_ ? 29 : 26) : 0;
        }
        const auto& unit = facts(type);
        if (lane == "naval") {
            const int limit = hostileShips_ ? 6 : seaTarget_ ? 4 : 1;
            if (!unit.naval || ships_ >= limit || cash_ < unit.cost + (pressure_ ? 1600 : 900)) return 0;
            if (hostileAir_ && unit.vs[3] > 0 && stock(type) < 2) return 36;
            if (hostileShips_ && unit.vs[1] > 0 && stock(type) < 3) return unit.range < 12 ? 32 : 28;
            if (unit.vs[2] > 0 && stock(type) < 2) return unit.range >= 18 && seaTarget_ ? 33 : 24;
            return unit.vs[1] > 0 && !ships_ ? 18 : 0;
        }
        if (!one_of(type, {"JUMPJET", "ORCA", "BEAG", "SCHP", "ZEP", "DISK"}) ||
            pressure_ || (!secureAirTarget_ && (cash_ < 4800 || !view_["enemies"].array().empty())) ||
            cash_ < unit.cost + 1600) return 0;
        if (unit.pad) return stock("ORCA") + stock("BEAG") < 4 * pads_ ? (type == "BEAG" ? 30 : 29) : 0;
        return stock(type) < (type == "JUMPJET" ? 4 : 2) ? (type == "ZEP" ? 22 : 27) : 0;
    }
};
}
#endif
