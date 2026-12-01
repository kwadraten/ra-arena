#include "ra_opening.hpp"
#include "ra_knowledge.hpp"

#include <array>
#include <cmath>
#include <cstdint>
#include <functional>
#include <limits>
#include <queue>

namespace stardust {
using namespace ra_sparring;

constexpr int side = 512;
constexpr int area = side * side;
constexpr std::array<Point, 4> steps{{{0, -1}, {-1, 0}, {1, 0}, {0, 1}}};
bool inside(Point p) { return p.x >= 0 && p.y >= 0 && p.x < side && p.y < side; }
int cell(Point p) { return p.y * side + p.x; }
Point add(Point p, Point q) { return {p.x + q.x, p.y + q.y}; }
double distance(Point p, Point q) { return std::sqrt(static_cast<double>(dist2(p, q))); }

enum Domain { Ground, Air, Water, Static };
enum Intent { Advance, Rally, Retreat, Screen, Line, Scout };

struct Fighter {
    const Value* row;
    Point p;
    Domain domain;
    int cls;
    double health;
    double capacity;
    double value;
    double range;
    double stride;
    double volley;
    std::array<int, 4> vs;
    SV role;
    bool armed() const { return range > 0 && *std::max_element(vs.begin(), vs.end()) > 0; }
    SV id() const { return text(*row, "id"); }
};

Fighter read_fighter(const Value& row) {
    const auto type = text(row, "type"), cat = text(row, "category");
    const auto& f = facts(type);
    const int cls = static_cast<int>(target_class(type, cat));
    const Domain domain = cat == "building" ? Static : cls == 3 ? Air : cat == "naval" ? Water : Ground;
    const double rawHp = f.maxHp > 0 ? f.maxHp : domain == Static ? 600 : cls == 0 ? 125 : 300;
    const double capacity = std::sqrt(rawHp / 280.0);
    const double value = f.cost > 0 ? std::clamp(f.cost / 700.0, .22, 2.8) : .65;
    const double stride = domain == Static ? 0. : f.speed == "fast" ? 1.9 : f.speed == "slow" ? .9 : 1.35;
    const bool repairing = text(row, "mode") == "repair";
    return {&row, point(row), domain, cls, std::clamp(num(row, "health", 100), 5, 100) / 100.0,
        capacity, value, repairing ? 0. : std::clamp(f.range, 0., 18.), stride,
        .18 + .10 * std::sqrt(value), domain == Static && !f.isBuilding ? std::array<int, 4>{} : f.vs, f.role};
}

double fire(const Fighter& a, int cls) {
    const int tier = a.vs[cls];
    return a.range <= 0 || tier <= 0 ? 0. : a.volley * (tier == 1 ? .86 : 1.28);
}

struct Board {
    std::vector<std::uint8_t> ground = std::vector<std::uint8_t>(area);
    std::vector<std::uint8_t> traffic = std::vector<std::uint8_t>(area);
    std::vector<int> visited = std::vector<int>(area, -1);
    int tick = 0;

    void observe(const Value& view) {
        std::fill(ground.begin(), ground.end(), 0);
        std::fill(traffic.begin(), traffic.end(), 0);
        tick = num(view, "tick");
        for (const auto& t : view["terrain"].array()) {
            const Point p = point(t);
            if (!inside(p)) continue;
            const int kind = num(t, "kind", -1), at = cell(p);
            const auto overlay = text(t, "overlay");
            const bool bridge = overlay.starts_with("BRIDGE") || overlay.starts_with("BRIDG");
            ground[at] = bridge ? 1 : kind == 2 ? 2 :
                kind == 3 || kind == 4 || kind == 8 || !text(t, "object").empty() ? 3 :
                kind == 5 || kind == 7 ? 4 : 1;
            visited[at] = tick;
        }
        for (auto lane : {"buildings", "neutralBuildings", "enemies", "units"}) {
            for (const auto& row : view[lane].array()) {
                const Point p = point(row);
                if (!inside(p)) continue;
                auto& occ = traffic[cell(p)];
                if (text(row, "category") == "building" || SV(lane) == "buildings" || SV(lane) == "neutralBuildings") occ = 255;
                else if (occ < 12) ++occ;
            }
        }
    }

    bool pass(Point p, Domain d) const {
        if (!inside(p)) return false;
        const auto kind = ground[cell(p)];
        if (d == Air) return kind != 0;
        if (!kind || traffic[cell(p)] == 255) return false;
        return d == Water ? kind == 2 : kind == 1 || kind == 4;
    }
    // This is a movement penalty, not an assumption that shells are blocked by cliffs.
    double separation(Point a, Point b, Domain d) const {
        if (d == Air || d == Static) return 0.;
        const int dx = b.x - a.x, dy = b.y - a.y;
        const int count = std::max(std::abs(dx), std::abs(dy));
        for (int i = 1; i < count; ++i) {
            const Point p{a.x + dx * i / count, a.y + dy * i / count};
            if (!pass(p, d) && ground[cell(p)] != 0) return 4.;
        }
        return 0.;
    }
    double prospect(Point p) const {
        double out = 0.;
        for (auto [dx, dy] : steps) {
            const Point q = add(p, {dx * 4, dy * 4});
            if (!inside(q)) continue;
            const int age = visited[cell(q)];
            out += age < 0 ? 1. : tick - age > 26 ? .35 : 0.;
        }
        return out;
    }
};

struct Group {
    Point anchor;
    Point center;
    Domain domain;
    std::vector<int> members;
};

std::vector<Group> squad(const std::vector<Fighter>& own) {
    std::vector<Group> groups;
    for (int i = 0; i < static_cast<int>(own.size()); ++i) {
        const auto& a = own[i];
        if (a.domain == Static || !a.armed() || one_of(a.role, {"mcv", "miner", "economy", "transport"})) continue;
        Group* best = nullptr;
        int limit = 82;
        for (auto& g : groups) {
            const int d = dist2(g.anchor, a.p);
            if (g.domain == a.domain && d < limit) { limit = d; best = &g; }
        }
        if (!best) groups.push_back({a.p, a.p, a.domain, {i}});
        else best->members.push_back(i);
    }
    for (auto& g : groups) {
        Point sum{};
        for (int i : g.members) sum = add(sum, own[i].p);
        const int n = static_cast<int>(g.members.size());
        g.center = {sum.x / n, sum.y / n};
    }
    return groups;
}

using Roster = std::vector<const Fighter*>;
Roster nearby(const std::vector<Fighter>& input, Point around, int radius, bool armedOnly) {
    Roster result;
    for (const auto& f : input) if ((!armedOnly || f.armed()) && dist2(around, f.p) <= radius * radius) result.push_back(&f);
    const auto nearer = [=](const Fighter* a, const Fighter* b) { return dist2(around, a->p) < dist2(around, b->p); };
    std::stable_sort(result.begin(), result.end(), nearer);
    // Keep the simulation budget fixed even with huge contact lists.
    if (result.size() > 28) result.resize(28);
    return result;
}

struct Outcome { double friendlyLoss{}, enemyLoss{}, balance{}; };

// Simultaneous pulses: choose by ETA, effective volley and remaining enemy HP;
// committed damage makes focus cheap without assigning the entire squad to an overkill.
Outcome exchange(const Board& board, const Roster& own, const Roster& foe, bool advance) {
    constexpr int limit = 56;
    std::array<const Fighter*, limit> actors{};
    std::array<double, limit> hp{}, initial{}, x{}, y{};
    std::array<std::array<double, limit>, limit> detour{};
    int n = 0;
    for (const auto* a : own) actors[n++] = a;
    const int split = n;
    for (const auto* a : foe) actors[n++] = a;
    for (int i = 0; i < n; ++i) {
        const auto& a = *actors[i];
        hp[i] = initial[i] = a.capacity * a.health;
        x[i] = a.p.x; y[i] = a.p.y;
        for (int j = i < split ? split : 0; j < (i < split ? n : split); ++j)
            detour[i][j] = board.separation(a.p, actors[j]->p, a.domain);
    }
    for (int pulse = 0; pulse < 7; ++pulse) {
        std::array<double, limit> hit{}, dx{}, dy{};
        for (int i = 0; i < n; ++i) {
            const auto& a = *actors[i];
            if (hp[i] <= 0. || !a.armed()) continue;
            int target = -1;
            double high = -1e9, gap = 0., damage = 0.;
            for (int j = i < split ? split : 0; j < (i < split ? n : split); ++j) {
                if (hp[j] <= 0.) continue;
                const auto& b = *actors[j];
                const double power = fire(a, b.cls);
                if (power <= 0.) continue;
                const double xx = x[j] - x[i], yy = y[j] - y[i];
                const double d = std::sqrt(xx * xx + yy * yy);
                const double reach = a.range + .35;
                if (d > reach && a.stride == 0.) continue;
                const double delay = std::max(0., d - reach + (d > reach ? detour[i][j] : 0.));
                const double score = 3.6 * power - .45 * delay + .38 * (1. - hp[j] / b.capacity)
                    + (b.armed() ? .25 : 0.) - (hit[j] >= hp[j] ? 2. : 0.);
                if (score > high) { high = score; target = j; gap = d; damage = power; }
            }
            if (target < 0) continue;
            if (gap <= a.range + .35) hit[target] += damage;
            else if ((advance || i >= split) && a.stride > 0.) {
                const double speed = a.stride / (1. + .24 * detour[i][target]);
                const double step = std::min(speed, gap - a.range);
                dx[i] = step * (x[target] - x[i]) / gap;
                dy[i] = step * (y[target] - y[i]) / gap;
            }
        }
        for (int i = 0; i < n; ++i) {
            hp[i] = std::max(0., hp[i] - hit[i]);
            x[i] += dx[i]; y[i] += dy[i];
        }
    }
    Outcome out;
    for (int i = 0; i < n; ++i) {
        const auto& f = *actors[i];
        const auto lost = f.value * (initial[i] - hp[i]) / f.capacity;
        if (i < split) out.friendlyLoss += lost;
        else out.enemyLoss += lost;
        if (f.armed()) out.balance += (i < split ? 1. : -1.) * f.value * hp[i] / f.capacity;
    }
    return out;
}

struct MemoryMark { Point p; Domain domain; int until; };

struct Tactics {
    Board board;
    std::vector<MemoryMark> withdrawals;
    Point lastScout{-1, -1};
    int scoutTick = -100;

    static double danger(Point p, const Fighter& a, const Roster& foes) {
        double total = 0.;
        for (const auto* e : foes) {
            const double power = fire(*e, a.cls);
            if (power <= 0. || dist2(p, e->p) > 484) continue;
            const double margin = e->range + (e->domain == Static ? 1. : 2.5) - distance(p, e->p);
            if (margin > 0.) total += power * (std::min(margin, 5.) + .5) * std::sqrt(e->health);
        }
        return total;
    }

    // Bounded costed flood on witnessed cells; intentionally never issue an unseen destination.
    Point route(const Fighter& a, Point goal, Intent style, const Roster& foes, const std::vector<Point>& committed) const {
        constexpr int radius = 9, width = 2 * radius + 1, count = width * width;
        constexpr int root = radius * width + radius;
        std::array<double, count> cost, threats;
        cost.fill(std::numeric_limits<double>::infinity());
        threats.fill(-1.);
        auto decode = [&](int pos) { return add(a.p, {pos % width - radius, pos / width - radius}); };
        auto exposure = [&](int pos) {
            if (threats[pos] < 0.) threats[pos] = danger(decode(pos), a, foes);
            return threats[pos];
        };
        using Entry = std::pair<double, int>;
        std::priority_queue<Entry, std::vector<Entry>, std::greater<>> queue;
        cost[root] = 0.; queue.emplace(0., root);
        Point best = a.p;
        double bestScore = -std::numeric_limits<double>::infinity();
        const double wanted = style == Line ? std::max(3., a.range - .35) : 0.;
        const double original = std::abs(distance(a.p, goal) - wanted);
        const double avoid = style == Retreat ? 2.9 : style == Scout ? 1.7 : style == Advance ? .40 : 1.2;
        while (!queue.empty()) {
            const auto [spent, pos] = queue.top(); queue.pop();
            if (spent != cost[pos]) continue;
            const Point p = decode(pos);
            const double gap = std::abs(distance(p, goal) - wanted);
            if (pos == root || spent <= 18.) {
                double score = (original - gap) * (style == Retreat ? .52 : style == Scout ? .25 : 1.15)
                    - avoid * exposure(pos) - spent * .19;
                if (style == Scout) {
                    score += 2.35 * board.prospect(p);
                    if (dist2(p, lastScout) <= 4 && board.tick - scoutTick < 6) score -= 3.3;
                }
                if (a.domain != Air) {
                    score -= .40 * board.traffic[cell(p)];
                    for (Point q : committed) if (dist2(p, q) <= 2) score -= 1.2;
                }
                if (pos != root) score -= .45;
                if (score > bestScore) { bestScore = score; best = p; }
            }
            if (spent > 17.) continue;
            for (auto [dx, dy] : steps) {
                const int nx = pos % width + dx, ny = pos / width + dy;
                if (nx < 0 || nx >= width || ny < 0 || ny >= width) continue;
                const int next = ny * width + nx;
                const Point q = decode(next);
                if (!board.pass(q, a.domain)) continue;
                const double rough = a.domain == Air ? 0. : .16 * board.traffic[cell(q)] + (board.ground[cell(q)] == 4 ? .38 : 0.);
                const double total = spent + 1. + rough + .26 * avoid * exposure(next);
                if (total < cost[next]) { cost[next] = total; queue.emplace(total, next); }
            }
        }
        return best;
    }

    const Fighter* target(const Fighter& a, const Roster& enemies, const std::vector<Fighter>& foe,
                          const std::vector<double>& allocated, Point strategic, double leash) const {
        const Fighter* result = nullptr;
        double high = -1.e9;
        for (const auto* b : enemies) {
            const double power = fire(a, b->cls);
            if (power <= 0.) continue;
            const double gap = distance(a.p, b->p);
            if (gap > leash) continue;
            const auto used = allocated[static_cast<std::size_t>(b - foe.data())];
            const double hp = b->capacity * b->health;
            const double travel = std::max(0., gap - a.range);
            const double defend = fire(*b, a.cls) > 0. ? 1.15 : b->armed() ? .55 : 0.;
            const double focus = used >= hp ? -2.7 : used > 0. ? .85 : 0.;
            const double score = 4.1 * power + 1.7 * (1. - b->health) + defend + focus - .49 * travel
                - .045 * distance(b->p, strategic) - (travel > 1. ? .26 * board.separation(a.p, b->p, a.domain) : 0.);
            if (score > high) { high = score; result = b; }
        }
        return result;
    }

    bool navigate(const Value& view, Orders& orders, const Fighter& a, Point aim, Intent mode,
                  const Roster& threats, std::vector<Point>& claimed) const {
        const auto at = route(a, aim, mode, threats, claimed);
        const bool quiet = mode == Retreat || mode == Scout;
        if (at != a.p) {
            if ((!quiet && orders.request("attack_move", *a.row, at)) || orders.request("move", *a.row, at)) {
                claimed.push_back(at);
                return true;
            }
        }
        if (mode == Scout || mode == Line || (mode != Retreat && dist2(aim, a.p) < 9)) return false;
        // Sparse observations can omit all neighbors; use only informed live candidates.
        const Value* best = nullptr;
        double score = 0.;
        for (const auto& act : view["actions"].array()) {
            const auto k = text(act, "kind");
            if (text(act, "unit") != a.id() || !(k == "move" || (!quiet && k == "attack_move"))) continue;
            const Point p = point(act);
            if (!board.pass(p, a.domain) || board.separation(a.p, p, a.domain) > 0.) continue;
            const double improvement = distance(a.p, aim) - distance(p, aim)
                + (mode == Retreat ? 5. : 1.) * (danger(a.p, a, threats) - danger(p, a, threats));
            if (improvement > score) { score = improvement; best = &act; }
        }
        return best && orders.offer(*best);
    }

    void plan(const Value& view, Orders& orders, int allowance) {
        if (allowance <= 0 || view["units"].array().empty()) return;
        const int stop = orders.size() + allowance;
        board.observe(view);
        std::vector<Fighter> own, foe;
        for (const auto& row : view["units"].array()) if (inside(point(row))) own.push_back(read_fighter(row));
        for (const auto& row : view["buildings"].array()) if (inside(point(row))) own.push_back(read_fighter(row));
        for (const auto& row : view["enemies"].array()) if (inside(point(row))) foe.push_back(read_fighter(row));
        auto groups = squad(own);
        if (groups.empty()) return;
        const auto& family = opening_family(view);
        Point home = rally(view);
        for (const auto& b : view["buildings"].array()) if (text(b, "type") == family.yard) { home = point(b); break; }
        const Fighter* invasion = nullptr;
        int limit = 18 * 18;
        for (const auto& e : foe) {
            const int d = dist2(home, e.p);
            if (d < limit && (e.armed() || e.role == "agent")) { invasion = &e; limit = d; }
        }
        std::erase_if(withdrawals, [&](const auto& m) { return m.until < board.tick; });
        std::stable_sort(groups.begin(), groups.end(), [&](const Group& a, const Group& b) {
            if (invasion) return dist2(a.center, invasion->p) < dist2(b.center, invasion->p);
            return a.members.size() > b.members.size();
        });
        std::vector<Point> claimed;
        std::vector<double> allocated(foe.size());

        // Scout before the movement batch on some quiet steps, including one-order games.
        if (foe.empty() && board.tick % 3 == 0) {
            const Fighter* scout = nullptr;
            double high = -1.;
            for (const auto& g : groups) for (int i : g.members) {
                const auto& a = own[i];
                if (orders.busy(a.id()) || a.health < .65 || a.domain == Water || !has_cap(*a.row, "move")) continue;
                const double rank = a.stride + .6 * a.health + .65 * (a.domain == Air) + .3 * (a.role == "flanker")
                    - .018 * distance(a.p, rally(view));
                if (rank > high) { scout = &a; high = rank; }
            }
            if (scout) {
                const auto p = route(*scout, rally(view), Scout, {}, claimed);
                if (p != scout->p && orders.request("move", *scout->row, p)) {
                    lastScout = p;
                    scoutTick = board.tick;
                    claimed.push_back(p);
                }
            }
        }

        const auto groupRotation = static_cast<std::size_t>(std::max(0, board.tick) / 2) % groups.size();
        for (std::size_t gi = 0; gi < groups.size() && orders.size() < stop; ++gi) {
            auto& g = groups[invasion ? gi : (gi + groupRotation) % groups.size()];
            const auto near = nearby(foe, g.center, 26, false);
            const auto friendly = nearby(own, g.center, 15, true);
            const bool dangerNear = std::any_of(near.begin(), near.end(), [&](const auto* e) {
                return e->armed() && dist2(e->p, g.center) <= 18 * 18;
            });
            Intent mode = Advance;
            Point objective = rally(view);
            // Keep a screen near the home approach while a main force pushes.
            const bool reserve = groups.size() >= 2 && g.members.size() <= 3 && dist2(g.center, home) <= 17 * 17
                && &g != &groups.front();
            const bool defending = invasion && (gi == 0 || reserve || dist2(g.center, invasion->p) <= 23 * 23);
            std::array<bool, 4> canHit{};
            for (int i : g.members) for (int cls = 0; cls < 4; ++cls) canHit[cls] = canHit[cls] || fire(own[i], cls) > 0.;
            const Fighter* contact = nullptr;
            for (const auto& e : foe) {
                if (!canHit[e.cls]) continue;
                if (!contact || dist2(e.p, g.center) < dist2(contact->p, g.center)) contact = &e;
            }
            if (defending && canHit[invasion->cls]) objective = invasion->p;
            else if (contact) objective = contact->p;
            else if (reserve || invasion) {
                const double t = std::min(1., 10. / std::max(1., distance(home, objective)));
                objective = {home.x + static_cast<int>((objective.x - home.x) * t), home.y + static_cast<int>((objective.y - home.y) * t)};
                mode = Screen;
            } else if (g.members.size() <= 3 && groups.size() > 1 && dist2(g.center, groups.front().center) <= 24 * 24 && &g != &groups.front()) {
                objective = groups.front().center;
                mode = Rally;
            }

            if (dangerNear) {
                const Outcome push = exchange(board, friendly, near, true);
                const Outcome hold = exchange(board, friendly, near, false);
                const double trade = push.enemyLoss - push.friendlyLoss;
                const bool recentlyBacked = std::any_of(withdrawals.begin(), withdrawals.end(), [&](const auto& m) {
                    return m.domain == g.domain && dist2(g.center, m.p) <= 14 * 14;
                });
                const bool losing = push.friendlyLoss > .20 && trade < (recentlyBacked ? .02 : -.13)
                    && (push.balance < .9 || push.friendlyLoss > 1.45 * push.enemyLoss);
                if (losing && (!defending || trade < -.40)) {
                    mode = Retreat;
                    objective = home;
                    if (dist2(home, g.center) < 12 * 12 && !near.empty())
                        objective = {std::clamp(2 * g.center.x - near.front()->p.x, 0, side - 1),
                                     std::clamp(2 * g.center.y - near.front()->p.y, 0, side - 1)};
                    if (!recentlyBacked) withdrawals.push_back({g.center, g.domain, board.tick + 6});
                } else if (!defending && contact && hold.enemyLoss - hold.friendlyLoss > trade + .22 && hold.enemyLoss > .20) {
                    mode = Line;
                    objective = contact->p;
                }
            }

            const auto n = g.members.size();
            const std::size_t offset = static_cast<std::size_t>(std::max(0, board.tick)) % n;
            for (std::size_t mi = 0; mi < n && orders.size() < stop; ++mi) {
                const auto& a = own[g.members[(mi + offset) % n]];
                if (orders.busy(a.id())) continue;
                const double incoming = danger(a.p, a, near);
                if (mode == Retreat || (a.health <= .30 && incoming >= .63)) {
                    navigate(view, orders, a, mode == Retreat ? objective : home, Retreat, near, claimed);
                    continue;
                }
                const auto* aim = target(a, near, foe, allocated, objective,
                    mode == Screen || mode == Rally || mode == Line ? a.range + .45 : a.range + (defending ? 7. : 4.));
                if (aim) {
                    const double gap = distance(a.p, aim->p);
                    if ((gap <= a.range + .45 || board.separation(a.p, aim->p, a.domain) == 0.) &&
                        orders.request("attack_move_target", *a.row, aim->id())) {
                        allocated[static_cast<std::size_t>(aim - foe.data())] += fire(a, aim->cls) * (gap < a.range + .5 ? 2. : 1.);
                        continue;
                    }
                }
                if (mode == Screen && dist2(a.p, objective) < 9) {
                    if ((board.tick + static_cast<int>(mi)) % 8 == 0) orders.request("guard", *a.row);
                } else if (dist2(a.p, objective) >= 9) {
                    navigate(view, orders, a, aim ? aim->p : objective, mode, near, claimed);
                }
            }
        }

    }
};
} // namespace stardust

int main() {
    stardust::Tactics tactics;
    return ra_arena::run([&](const ra_arena::Value& view) {
        using namespace ra_sparring;
        Orders orders(view);
        const int capacity = orders.remaining();
        const auto& family = opening_family(view);
        const bool established = count_type(view["buildings"], family.yard) && count_type(view["buildings"], family.refinery);
        // On very narrow budgets, alternate spending first without delaying the bootstrap.
        const bool tacticalFirst = established && capacity <= 5 && num(view, "tick") % 4 < 2;
        if (tacticalFirst) tactics.plan(view, orders, std::max(1, capacity / 2));
        opening(view, orders);
        if (!tacticalFirst) tactics.plan(view, orders, orders.remaining());
        return orders.take();
    }, {"Stardust", "0.1.0"});
}
