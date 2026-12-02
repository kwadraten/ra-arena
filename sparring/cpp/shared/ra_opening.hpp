#ifndef RA_SPARRING_OPENING_HPP
#define RA_SPARRING_OPENING_HPP

#include "ra_arms.hpp"
#include "ra_field.hpp"

namespace ra_sparring {
struct Family {
    SV yard, mcv, power, refinery, barracks, factory, radar, tech, depot;
    SV miner, tank, rifle, aa, artillery, heavy;
};
inline constexpr Family allied_opening{"GACNST", "AMCV", "GAPOWR", "GAREFN", "GAPILE", "GAWEAP", "GAAIRC", "GATECH", "GADEPT",
    "CMIN", "MTNK", "E1", "FV", "SREF", "BFRT"};
inline constexpr Family soviet_opening{"NACNST", "SMCV", "NAPOWR", "NAREFN", "NAHAND", "NAWEAP", "NARADR", "NATECH", "NADEPT",
    "HARV", "HTNK", "E2", "HTK", "V3", "APOC"};
inline constexpr Family yuri_opening{"YACNST", "PCV", "YAPOWR", "YAREFN", "YABRCK", "YAWEAP", "NAPSIS", "YATECH", "YAGRND",
    "SMIN", "LTNK", "INIT", "YTNK", "TELE", "MIND"};

inline int count_type(const Value& rows, SV type, SV field = "type") {
    return static_cast<int>(std::count_if(rows.array().begin(), rows.array().end(), [=](const auto& row) {
        return text(row, field) == type;
    }));
}
inline const Family& opening_family(const Value& view) {
    for (auto* f : {&allied_opening, &soviet_opening, &yuri_opening}) {
        if (count_type(view["buildings"], f->yard) || count_type(view["units"], f->mcv)) return *f;
    }
    for (auto* f : {&allied_opening, &soviet_opening, &yuri_opening}) {
        if (count_type(view["buildings"], f->factory) || count_type(view["buildings"], f->refinery)) return *f;
    }
    return allied_opening;
}

inline Point base_position(const Value& view, const Family& family) {
    for (SV type : {family.yard, family.factory, family.refinery})
        for (const auto& b : view["buildings"].array())
            if (text(b, "type") == type) return point(b);
    return rally(view);
}

// Reposition an MCV only when the engine cannot offer a deployment.
class OpeningMcv {
    std::string actor_;
    std::unordered_set<int> tried_;
    Point goal_{}, lastPos_{};
    int frame_ = -1, moveFrame_ = -1, stationary_ = 0;

    static bool is_mcv(const Value& unit) {
        return one_of(text(unit, "type"), {"AMCV", "SMCV", "PCV"});
    }

public:
    void plan(const Value& view, const ra_arena::TerrainGrid& grid, const Field& field,
              Orders& orders, bool haveYard) {
        if (haveYard) {
            if (!actor_.empty()) *this = OpeningMcv{};
            return;
        }
        if (!orders.remaining()) return;

        const Value* unit = nullptr;
        for (const auto& own : view["units"].array()) {
            if (!is_mcv(own) || orders.busy(text(own, "id"))) continue;
            if (!unit || text(own, "id") == actor_) unit = &own;
        }
        if (!unit) {
            *this = OpeningMcv{};
            return;
        }

        for (const auto& action : view["actions"].array()) {
            if (text(action, "kind") != "deploy") continue;
            const auto* deployer = object(view["units"], text(action, "unit"));
            if (deployer && is_mcv(*deployer) && orders.offer(action)) return;
        }

        const int frame = num(view, "frame", num(view, "tick"));
        const auto actor = text(*unit, "id");
        if (frame < frame_ || actor != actor_) {
            *this = OpeningMcv{};
            actor_ = actor;
        }
        frame_ = frame;
        const Point pos = point(*unit);
        stationary_ = pos == lastPos_ ? stationary_ + 1 : 0;
        lastPos_ = pos;

        constexpr int moveTimeoutFrames = 384;
        constexpr int stallSteps = 14;
        constexpr int settleSteps = 2;
        if (moveFrame_ >= 0 && frame - moveFrame_ < moveTimeoutFrames &&
            stationary_ < (pos == goal_ ? settleSteps : stallSteps)) return;

        constexpr int flatCellScore = 30;
        constexpr int invalidScore = -10000;
        constexpr int localRadius = 8;
        const auto score = [&](Point target) {
            if (target == pos || !field.pass(target, Travel::Land) || field.occupied(target) ||
                tried_.contains(field_key(target))) return invalidScore;
            int flat = 0;
            for (int dy = -1; dy <= 2; ++dy) {
                for (int dx = -1; dx <= 2; ++dx) {
                    const Point cell{target.x + dx, target.y + dy};
                    const int kind = grid.kind_at(cell.x, cell.y);
                    flat += (kind == 0 || kind == 1) && field.pass(cell, Travel::Land) &&
                        !field.occupied(cell);
                }
            }
            return flatCellScore * flat - dist2(pos, target);
        };

        const Value* move = nullptr;
        int best = invalidScore;
        for (const auto& action : view["actions"].array()) {
            if (text(action, "kind") != "move" || text(action, "unit") != actor) continue;
            const int value = score(point(action));
            if (value > best) { move = &action; best = value; }
        }

        // Move offers sample only a few of the cells the MCV can reach.
        Point goal = pos;
        for (int dy = -localRadius; dy <= localRadius; ++dy) {
            for (int dx = -localRadius; dx <= localRadius; ++dx) {
                const Point target{pos.x + dx, pos.y + dy};
                const int kind = grid.kind_at(target.x, target.y);
                if (kind != 0 && kind != 1) continue;
                const int value = score(target);
                if (value > best) { goal = target; best = value; }
            }
        }

        // The visible terrain class cannot certify a buildable foundation.
        // If the area looks poor or local attempts failed, scout inland.
        bool sent = false;
        const Point center = rally(view);
        const int centerDistance = dist2(pos, center);
        if ((best < flatCellScore * 16 - 64 || tried_.size() % 3 == 2) &&
            centerDistance > localRadius * localRadius) {
            const double scale = 12.0 / std::sqrt(static_cast<double>(centerDistance));
            const Point inland{
                std::clamp(static_cast<int>(std::lround(pos.x + (center.x - pos.x) * scale)), 0, field_side - 1),
                std::clamp(static_cast<int>(std::lround(pos.y + (center.y - pos.y) * scale)), 0, field_side - 1)
            };
            if ((!grid.present(inland.x, inland.y) || field.pass(inland, Travel::Land)) &&
                !tried_.contains(field_key(inland)) && orders.march(false, *unit, inland)) {
                goal = inland;
                sent = true;
            }
        }
        if (!sent && (goal == pos || !orders.march(false, *unit, goal))) {
            if (!move || !orders.offer(*move)) return;
            goal = point(*move);
        }
        tried_.insert(field_key(goal));
        goal_ = goal;
        moveFrame_ = frame;
        stationary_ = 0;
    }
};
}
#endif
