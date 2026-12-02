#ifndef RA_TURTLE_WALLS_HPP
#define RA_TURTLE_WALLS_HPP

#include "turtle_model.hpp"

namespace ra_turtle {

class Perimeter {
    struct Gate {
        Point door;
        std::vector<Point> span;
    };

    std::vector<Gate> gates_;
    Point home_{};
    int surveyAt_ = -1;
    int unwantedSince_ = -1;
    int wallRetryAt_ = 0;
    std::unordered_map<int, int> openUntil_;
    std::unordered_map<int, const Value*> sales_;

    static int depth(Point home, Point door, Point p) {
        return (p.x - door.x) * (door.x - home.x) + (p.y - door.y) * (door.y - home.y);
    }

    static bool closes_access(const TurtleIntel& intel, Point cell) {
        for (const auto& exit : intel.producerExits) {
            if (cell.x >= exit.at.x - 1 && cell.x <= exit.at.x + exit.w + 1 &&
                cell.y >= exit.at.y - 1 && cell.y <= exit.at.y + exit.h + 1) return true;
        }
        return false;
    }

    void survey(const Value& view, const TurtleIntel& intel, const Field& field) {
        if (intel.frame < surveyAt_ || ra_sparring::dist2(home_, intel.home) > 25) {
            gates_.clear();
            openUntil_.clear();
            home_ = intel.home;
            surveyAt_ = -1;
            wallRetryAt_ = 0;
        }
        if (surveyAt_ >= 0 && intel.frame - surveyAt_ < 400) return;
        surveyAt_ = intel.frame;
        if (gates_.size() == 2 || intel.conyards.empty()) return;

        struct Site { Gate gate; double score; };
        std::vector<Site> candidates;
        std::vector<Point> sites = intel.chokes;
        for (Point neck : intel.chokes) {
            for (Point d : ra_sparring::field_steps) sites.push_back(ra_sparring::shifted(neck, d));
        }
        for (Point at : sites) {
            if (dist(at, intel.home) < 6.0 || dist(at, intel.home) > 24.0 ||
                !field.visible(at) || !field.clearance(at) ||
                (intel.activeMine && depth(intel.home, at, *intel.activeMine) > -6) ||
                std::any_of(gates_.begin(), gates_.end(), [&](const Gate& g) { return dist(g.door, at) < 7.; })) continue;
            const bool buildReach = std::any_of(view["buildings"].array().begin(), view["buildings"].array().end(),
                [&](const Value& b) { return dist(ra_sparring::point(b), at) <= 11.0; });
            if (!buildReach) continue;
            for (Point across : {Point{1, 0}, Point{0, 1}}) {
                std::vector<Point> span{at};
                bool bounded = true;
                for (int direction : {-1, 1}) {
                    bool end = false;
                    for (int i = 1; i <= 4; ++i) {
                        const Point p{at.x + i * across.x * direction, at.y + i * across.y * direction};
                        if (!field.visible(p)) break;
                        if (!field.pass(p, Travel::Land)) { end = true; break; }
                        span.push_back(p);
                    }
                    bounded &= end;
                }
                if (!bounded || span.size() > 4 || std::any_of(span.begin(), span.end(), [&](Point p) {
                    return !field.clearance(p) || field.resource(p) || closes_access(intel, p) ||
                        field.lane_cut(ra_sparring::foundation(p, "GAWALL"));
                })) continue;
                const Point through{across.y, across.x};
                if (!field.pass(ra_sparring::shifted(at, through), Travel::Land) ||
                    !field.pass({at.x - through.x, at.y - through.y}, Travel::Land)) continue;
                const double score = 70.0 - 7.0 * span.size() - dist(at, intel.primaryChoke) -
                    .3 * dist(at, intel.enemyAxis);
                candidates.push_back({{at, std::move(span)}, score});
            }
        }
        std::stable_sort(candidates.begin(), candidates.end(), [](const Site& a, const Site& b) {
            return a.score > b.score;
        });
        for (auto& site : candidates) {
            if (gates_.size() >= 2) break;
            if (std::none_of(gates_.begin(), gates_.end(), [&](const Gate& g) { return dist(g.door, site.gate.door) < 7.; }))
                gates_.push_back(std::move(site.gate));
        }
    }

public:
    void clear_step_views() { sales_.clear(); }

    void plan(const Value& view, const TurtleIntel& intel, const Field& field, Orders& orders) {
        sales_.clear();
        for (const auto& a : view["actions"].array()) {
            if (ra_sparring::text(a, "kind") == "sell_wall") sales_[cell_key(ra_sparring::point(a))] = &a;
        }
        survey(view, intel, field);
        const bool moveOut = intel.posture == Posture::Advance || intel.posture == Posture::Expand;
        const Point target = intel.posture == Posture::Expand ? intel.expansionTarget.value_or(intel.enemyAxis) :
            intel.enemyCore.value_or(intel.enemyAxis);
        const Gate* exit = nullptr;
        auto open = [&](Point p) {
            const int key = cell_key(p);
            openUntil_[key] = intel.frame + 240;
            if (const auto sale = sales_.find(key); sale != sales_.end()) orders.offer(*sale->second);
        };
        for (const auto& gate : gates_) {
            const bool mineralOutside = intel.activeMine && depth(intel.home, gate.door, *intel.activeMine) > 0;
            const bool workerOutside = std::any_of(view["units"].array().begin(), view["units"].array().end(),
                [&](const Value& u) {
                    return is_miner_type(ra_sparring::text(u, "type")) &&
                        depth(intel.home, gate.door, ra_sparring::point(u)) > 0 &&
                        dist(gate.door, ra_sparring::point(u)) <= 12.0;
                });
            if (mineralOutside || workerOutside) {
                open(gate.door);
                continue;
            }
            if (moveOut && depth(intel.home, gate.door, target) > 0 &&
                (!exit || dist(gate.door, target) < dist(exit->door, target))) exit = &gate;
        }
        if (exit) open(exit->door);

        const auto placed = intel.actions.place.find("GAWALL");
        if (placed != intel.actions.place.end()) {
            for (const auto* candidate : placed->second) {
                const Point p = ra_sparring::point(*candidate);
                if (wants_cell(intel, p) && orders.offer(*candidate)) {
                    unwantedSince_ = -1;
                    return;
                }
            }
        }
        const bool ready = std::any_of(view["production"].array().begin(), view["production"].array().end(),
            [](const Value& entry) {
                return ra_sparring::text(entry, "type") == "GAWALL" && ra_sparring::text(entry, "state") == "ready";
            });
        if (!ready && placed == intel.actions.place.end()) { unwantedSince_ = -1; return; }
        if (unwantedSince_ < 0) unwantedSince_ = intel.frame;
        if (intel.frame - unwantedSince_ >= 160) {
            if (const auto cancel = intel.actions.cancel.find("GAWALL"); cancel != intel.actions.cancel.end() &&
                orders.offer(*cancel->second)) wallRetryAt_ = intel.frame + 480;
        }
    }

    bool wants_cell(const TurtleIntel& intel, Point p) const {
        const int key = cell_key(p);
        const auto opening = openUntil_.find(key);
        if (sales_.contains(key) || closes_access(intel, p) ||
            (opening != openUntil_.end() && intel.frame < opening->second)) return false;
        return std::any_of(gates_.begin(), gates_.end(), [&](const Gate& gate) {
            return (!intel.activeMine || depth(intel.home, gate.door, *intel.activeMine) <= 0) &&
                std::find(gate.span.begin(), gate.span.end(), p) != gate.span.end();
        });
    }

    bool wants_wall(const TurtleIntel& intel, const Field& field) const {
        if (intel.frame < wallRetryAt_) return false;
        return std::any_of(gates_.begin(), gates_.end(), [&](const Gate& gate) {
            return std::any_of(gate.span.begin(), gate.span.end(), [&](Point p) {
                return field.visible(p) && field.clearance(p) && !field.occupied(p) && wants_cell(intel, p);
            });
        });
    }

    double extension_bonus(const TurtleIntel& intel, const Field& field, Point p, SV type) const {
        if (!ra_sparring::one_of(type, {"GAPILL", "GTGCAN", "ATESLA", "NASAM", "GAPOWR"})) return 0.;
        const bool pushing = intel.posture == Posture::Expand || intel.posture == Posture::Advance;
        if (!pushing && (intel.posture != Posture::Hold || type != "GAPILL" || intel.have("GAPILL") == 0)) return 0.;
        if (field.hazard(p, Travel::Land) > 30) return 0.;
        for (const auto& gate : gates_) {
            if (dist(gate.door, p) <= 9. && depth(intel.home, gate.door, p) > 0 &&
                std::any_of(gate.span.begin(), gate.span.end(), [&](Point t) { return sales_.contains(cell_key(t)); }))
                return type == "GAPOWR" ? 42. : 72.;
        }
        return 0.;
    }
};

} // namespace ra_turtle
#endif
