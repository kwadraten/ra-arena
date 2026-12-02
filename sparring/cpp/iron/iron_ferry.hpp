#ifndef RA_SPARRING_IRON_FERRY_HPP
#define RA_SPARRING_IRON_FERRY_HPP

#include "iron_eco.hpp"

namespace ra_iron {

inline bool ferry_type(SV type) { return one_of(type, {"LCRF", "SAPC", "YHVR"}); }

// One engineering lift at a time. The auction owns command admission; this
// state advances only after an accepted offer or visible passenger evidence.
class FerryMission {
    std::string ferry_, engineer_;
    Point site_{};
    int started_ = -10000, boarded_ = -10000, unloaded_ = -10000;

    const Value* choose_site(const Value& view, Point from, int part, const Waterways& water) const {
        const Value* best = nullptr;
        int bestDistance = 48 * 48 + 1;
        for (const auto& site : view["neutralBuildings"].array()) {
            if (!one_of(text(site, "type"), {"CAOILD", "CAAIRP"})) continue;
            const Point to = point(site);
            const int d = dist2(from, to);
            if (d <= 7 * 7 || d >= bestDistance || !water.reaches(part, to, 4) || engineer_exposed(view, to, to)) continue;
            int wet = 0;
            for (int step = 1; step < 9; ++step) {
                const Point middle{from.x + (to.x - from.x) * step / 9, from.y + (to.y - from.y) * step / 9};
                wet += water.region(middle) == part;
            }
            if (wet < 2) continue;
            best = &site;
            bestDistance = d;
        }
        return best;
    }

    static const Value* progress(const Value& view, const Value& unit, Point goal,
                                 const Waterways& water, int part) {
        const Value* best = nullptr;
        int d = dist2(point(unit), goal);
        for (const auto& action : view["actions"].array()) {
            if (text(action, "kind") != "move" || text(action, "unit") != text(unit, "id")) continue;
            const Point at = point(action);
            const int gap = dist2(at, goal);
            if (gap < d && (part < 0 || water.region(at) == part || gap <= 16)) {
                d = gap;
                best = &action;
            }
        }
        return best;
    }

    static void bid(std::vector<Bid>& bids, const Value* action, const Value& actor, int priority, Point at) {
        if (!action) return;
        Bid next;
        next.action = action;
        next.actor = &actor;
        next.priority = priority;
        next.mode = Board;
        next.destination = at;
        bids.push_back(std::move(next));
    }

public:
    SV passenger() const { return engineer_; }

    void plan(const Value& view, Point home, int frame, const Waterways& water, std::vector<Bid>& bids) {
        const Value* boat = object(view["units"], ferry_);
        const Value* engineer = object(view["units"], engineer_);
        if (!ferry_.empty() && (!boat || frame < started_ || frame - started_ > 1200 ||
            (boarded_ < started_ && !engineer) || (unloaded_ >= started_ && frame - unloaded_ > 180))) {
            *this = FerryMission{};
            boat = nullptr;
            engineer = nullptr;
        }
        if (ferry_.empty()) {
            const int launch = water.launch_region(home);
            const auto* goal = choose_site(view, home, launch, water);
            if (!goal) return;
            for (const auto& u : view["units"].array()) {
                if (ferry_type(text(u, "type")) && water.reaches(launch, point(u), 2)) { boat = &u; break; }
            }
            if (!boat) {
                const bool dock = std::any_of(view["buildings"].array().begin(), view["buildings"].array().end(),
                    [](const Value& b) { return shipyard(text(b, "type")); });
                const bool queue = std::any_of(view["production"].array().begin(), view["production"].array().end(),
                    [](const Value& q) { return text(q, "category") == "naval"; });
                if (!dock || queue || num(view["economy"], "credits") < 2500) return;
                for (const auto& action : view["actions"].array()) {
                    if (text(action, "kind") != "produce" || text(action, "category") != "naval" ||
                        !ferry_type(text(action, "type"))) continue;
                    Bid transport;
                    transport.priority = 775;
                    transport.action = &action;
                    transport.price = facts(text(action, "type")).cost;
                    bids.push_back(std::move(transport));
                }
                return;
            }
            int nearest = 14 * 14;
            for (const auto& u : view["units"].array()) {
                const int d = dist2(point(u), point(*boat));
                if (!is_engineer(text(u, "type")) || d > nearest || engineer_exposed(view, point(u), point(*boat))) continue;
                engineer = &u;
                nearest = d;
            }
            if (!engineer) return;
            ferry_ = text(*boat, "id");
            engineer_ = text(*engineer, "id");
            site_ = point(*goal);
            started_ = frame;
        }

        if (unloaded_ >= started_ && engineer) {
            *this = FerryMission{};  // the capture expert resumes after landing
            return;
        }
        if (unloaded_ >= started_) return;
        const Value* unload = nullptr;
        for (const auto& a : view["actions"].array()) {
            if (text(a, "kind") == "unload" && text(a, "unit") == ferry_) unload = &a;
            if (engineer && text(a, "kind") == "board" && text(a, "unit") == engineer_ && text(a, "target") == ferry_ &&
                (boarded_ < started_ || frame - boarded_ >= 96)) {
                bid(bids, &a, *engineer, 1020, point(*boat));
                return;
            }
        }
        if (boarded_ < started_ || engineer) {
            if (engineer && boarded_ < started_)
                bid(bids, progress(view, *engineer, point(*boat), water, -1), *engineer, 880, point(*boat));
            return;
        }
        const Point from = point(*boat);
        if (unload && dist2(from, site_) <= 16 && !engineer_exposed(view, from, site_)) {
            bid(bids, unload, *boat, 1050, from);
        } else if (!engineer_exposed(view, from, site_)) {
            bid(bids, progress(view, *boat, site_, water, water.region(from)), *boat, 900, site_);
        }
    }

    void record(const Value& action, int frame) {
        const SV kind = text(action, "kind"), actor = text(action, "unit");
        if (kind == "board" && actor == engineer_ && text(action, "target") == ferry_) boarded_ = frame;
        if (kind == "unload" && actor == ferry_) unloaded_ = frame;
    }
};
}
#endif
