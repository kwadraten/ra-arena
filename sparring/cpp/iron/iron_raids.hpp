#ifndef RA_SPARRING_IRON_RAIDS_HPP
#define RA_SPARRING_IRON_RAIDS_HPP

#include "iron_types.hpp"

namespace ra_iron {

class TerrorRaid {
    std::string carrier_;
    std::string passenger_;
    Point aim_{};
    int started_ = 0;
    int boarded_ = -1;
    int unloaded_ = -1;

public:
    bool uses(SV id) const {
        return !carrier_.empty() && (id == passenger_ || (unloaded_ < 0 && id == carrier_));
    }

    void plan(const Value& view, const Field& field, const ActionIndex& index,
              int frame, Point home, int homeThreat, std::vector<Bid>& bids) {
        const Value* bus = object(view["units"], carrier_);
        const Value* sapper = object(view["units"], passenger_);
        if (frame < started_ || (!carrier_.empty() &&
            ((!bus && unloaded_ < 0) || (boarded_ < 0 && !sapper) ||
             (unloaded_ >= 0 && frame - unloaded_ > 240) ||
             (boarded_ >= 0 && unloaded_ < 0 && sapper && frame - boarded_ > 180) ||
             frame - started_ > 1000))) {
            *this = {};
            bus = sapper = nullptr;
        }
        const Value* target = nullptr;
        int best = 0;
        for (const auto& e : view["enemies"].array()) {
            const auto t = text(e, "type");
            const auto kind = building_facts(t).kind;
            if (!one_of(kind, {"conyard", "production", "refinery", "power"}) ||
                text(e, "category") != "building") continue;
            const int d = manhattan(bus ? point(*bus) : home, point(e));
            if (d > 60) continue;
            const int score = (kind == "conyard" ? 125 : kind == "production" ? 104 : 87) - d;
            if (score > best) { best = score; target = &e; }
        }
        if (carrier_.empty()) {
            if (!target || homeThreat >= 3) return;
            for (const auto& u : view["units"].array()) {
                if (text(u, "type") == "TERROR" && !sapper) sapper = &u;
                if (text(u, "type") == "HTK" && hp(u) >= 65 && !bus) bus = &u;
            }
            if (!bus || !sapper || dist2(point(*bus), point(*sapper)) > 16 * 16) return;
            carrier_ = text(*bus, "id");
            passenger_ = text(*sapper, "id");
            started_ = frame;
        }
        if (target) aim_ = point(*target);
        const auto add = [&](const Value& actor, const Value* action, Point to, bool hold = false) {
            Bid b;
            b.actor = &actor;
            b.action = action;
            b.priority = 1045;
            b.destination = to;
            b.mode = Scout;
            b.hold = hold;
            b.followRoute = true;
            bids.push_back(std::move(b));
        };
        if (unloaded_ >= 0) {
            if (sapper && target) {
                if (const auto* attack = find_action(index, passenger_, "attack", text(*target, "id")))
                    add(*sapper, attack, aim_);
            }
            return;
        }
        if (!bus) return;
        if (sapper) {
            if (boarded_ < 0) {
                if (const auto* board = find_action(index, passenger_, "board", carrier_)) {
                    add(*sapper, board, point(*bus));
                } else {
                    const Point meet = field.waypoint(point(*sapper), point(*bus), Travel::Land, 1);
                    if (meet != point(*sapper)) add(*sapper, nullptr, meet);
                    if (dist2(point(*sapper), point(*bus)) <= 9 && has_cap(*bus, "guard"))
                        add(*bus, nullptr, point(*bus), true);
                }
            }
            return;
        }
        if (boarded_ < 0) return;
        const bool friendlyNear = std::any_of(view["units"].array().begin(), view["units"].array().end(),
            [&](const Value& u) { return text(u, "id") != carrier_ && dist2(point(u), point(*bus)) <= 16; });
        if (target && dist2(point(*bus), aim_) <= 25 && !friendlyNear) {
            if (const auto* unload = find_action(index, carrier_, "unload")) {
                add(*bus, unload, point(*bus));
                return;
            }
        }
        const Point advance = field.destination(point(*bus), aim_, Travel::Land, 2);
        if (advance != point(*bus)) add(*bus, nullptr, advance);
    }

    void record(const Value& action, int frame) {
        const auto kind = text(action, "kind"), id = text(action, "unit");
        if (kind == "board" && id == passenger_ && text(action, "target") == carrier_) boarded_ = frame;
        if (kind == "unload" && id == carrier_) {
            unloaded_ = frame;
        }
    }
};

} // namespace ra_iron
#endif
