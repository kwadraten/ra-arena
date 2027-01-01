#pragma once

// Engine-independent decisions. Distances use integer thousandths of a cell;
// the caller supplies verified movement edges, never a land-type guess.
#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <functional>
#include <limits>
#include <map>
#include <queue>
#include <utility>
#include <vector>

namespace nxminer {

constexpr int Unreachable = std::numeric_limits<int>::max();
constexpr int StepX[8] = {0, 1, 1, 1, 0, -1, -1, -1};
constexpr int StepY[8] = {-1, -1, 0, 1, 1, 1, 0, -1};
constexpr int StepCost[8] = {1000, 1414, 1000, 1414, 1000, 1414, 1000, 1414};

inline bool tunnel_mouth_allows(int direction, int mouthFacing) {
    if (direction < 0 || direction >= 8 || mouthFacing < 0 || mouthFacing >= 8)
        return false;
    const int difference = direction > mouthFacing ? direction - mouthFacing
                                                   : mouthFacing - direction;
    return difference <= 2 || difference >= 6;
}

// Native movement follows every Faces entry, whereas its pathfinder charges
// only the distance between endpoints. Count must leave space for the -1
// terminator used by actual movement; an invalid tube is not a route edge.
inline int tunnel_distance(int enterX, int enterY, int exitX, int exitY,
                           const int* faces, int count, int storage = 100) {
    if (!faces || count <= 0 || count >= storage || faces[count] != -1)
        return Unreachable;
    int x = enterX, y = enterY, cost = 0;
    for (int i = 0; i < count; ++i) {
        const int direction = faces[i];
        if (direction < 0 || direction >= 8 || cost > Unreachable - StepCost[direction])
            return Unreachable;
        x += StepX[direction];
        y += StepY[direction];
        cost += StepCost[direction];
    }
    return x == exitX && y == exitY ? cost : Unreachable;
}

inline int capacity(int ordinaryCells, int cellsPerMiner = 4,
                    int minimumCells = 3) {
    if (ordinaryCells < minimumCells) return 0;
    return std::max(1, ordinaryCells / std::max(1, cellsPerMiner));
}

struct Field {
    int id = -1;
    int ordinary = 0;
    int gems = 0;
    std::vector<int> cells;
};

struct Fields {
    std::vector<Field> list;
    std::vector<int> at;
};

// kind: 0=no resource, 1=ore, 2=gems. Connectivity is strict eight-neighbour
// connectivity and the actual directed transition must work BOTH ways.
template<class CanStep>
Fields cluster(int width, int height, const std::vector<uint8_t>& kind,
               CanStep canStep) {
    Fields result;
    result.at.assign(kind.size(), -1);
    for (int start = 0; start < static_cast<int>(kind.size()); ++start) {
        if (!kind[start] || result.at[start] >= 0) continue;
        const int id = static_cast<int>(result.list.size());
        result.list.push_back(Field{});
        Field& field = result.list.back();
        field.id = id;
        field.cells.push_back(start);
        result.at[start] = id;
        for (size_t p = 0; p < field.cells.size(); ++p) {
            const int from = field.cells[p], x = from % width, y = from / width;
            if (kind[from] == 2) ++field.gems; else ++field.ordinary;
            for (int direction = 0; direction < 8; ++direction) {
                const int nx = x + StepX[direction], ny = y + StepY[direction];
                if (nx < 0 || ny < 0 || nx >= width || ny >= height) continue;
                const int to = ny * width + nx;
                if (!kind[to] || result.at[to] >= 0) continue;
                if (!canStep(from, to, direction) ||
                    !canStep(to, from, (direction + 4) % 8)) continue;
                result.at[to] = id;
                field.cells.push_back(to);
            }
        }
        std::sort(field.cells.begin(), field.cells.end());
    }
    return result;
}

struct Routes {
    std::vector<int> distance;
    std::vector<int> previous;
};

// One live query's exact Dijkstra frontier, shared by its refinery and parking
// decisions. It is never retained across engine callbacks. Every stop is proved
// by the remaining frontier's lower bound; unreachable exhausts that frontier.
class RouteSearch {
    using Node=std::pair<int,int>;
    std::vector<int> distance_;
    std::priority_queue<Node,std::vector<Node>,std::greater<Node>> open_;
public:
    explicit RouteSearch(int count,int source):distance_(std::max(0,count),Unreachable) {
        if(source>=0 && source<count) {distance_[source]=0;open_.push({0,source});}
    }

    template<class Neighbours>
    int terminal(const std::map<int,int>& entries,Neighbours neighbours,
                 int limit=Unreachable) {
        if(entries.empty() || limit<0)return Unreachable;
        int best=Unreachable;
        auto consider=[&](int node,int tail) {
            if(node<0 || node>=static_cast<int>(distance_.size()) || tail<0 ||
               distance_[node]==Unreachable || distance_[node]>Unreachable-tail)return;
            best=std::min(best,distance_[node]+tail);
        };
        // Earlier queries may already have proved a path to an entry. Even an
        // unsettled distance is a valid upper bound, never an inferred route.
        for(const auto& entry:entries)consider(entry.first,entry.second);
        while(!open_.empty()) {
            const Node item=open_.top();
            const int cost=item.first,from=item.second;
            if(cost!=distance_[from]) {open_.pop();continue;}
            // Do not pop this node: a later goal may need to expand it.
            if(cost>=best || cost>limit)break;
            open_.pop();
            const auto entry=entries.find(from);
            if(entry!=entries.end())consider(from,entry->second);
            neighbours(from,[&](int to,int added) {
                if(to<0 || to>=static_cast<int>(distance_.size()) ||
                   added<=0 || cost>Unreachable-added)return;
                const int next=cost+added;
                if(next>=distance_[to])return;
                distance_[to]=next;open_.push({next,to});
                const auto destination=entries.find(to);
                if(destination!=entries.end())consider(to,destination->second);
            });
        }
        return best<=limit?best:Unreachable;
    }

    template<class Neighbours>
    int cell(int node,Neighbours neighbours) {
        if(node<0 || node>=static_cast<int>(distance_.size()))return Unreachable;
        return terminal(std::map<int,int>{{node,0}},neighbours);
    }
};

// A docking destination may lie inside its own refinery foundation. Join the
// ordinary route graph to that terminal region without opening the building
// as a shortcut between outside cells. predecessors emits legal directed
// edges in reverse; only interior nodes are expanded after the terminal.
template<class IsInterior, class Predecessors>
int terminal_distance(const Routes& routes, int terminal,
                      IsInterior isInterior, Predecessors predecessors) {
    const int count = static_cast<int>(routes.distance.size());
    if (terminal < 0 || terminal >= count) return Unreachable;
    int best = routes.distance[terminal];
    if (!isInterior(terminal)) return best;
    using Node = std::pair<int, int>;
    std::priority_queue<Node, std::vector<Node>, std::greater<Node>> open;
    std::map<int, int> tail;
    tail.emplace(terminal, 0);
    open.push({0, terminal});
    while (!open.empty()) {
        const Node item = open.top(); open.pop();
        const int distance = item.first, current = item.second;
        if (distance != tail[current] || distance >= best) continue;
        predecessors(current, [&](int previous, int cost) {
            if (previous < 0 || previous >= count || cost <= 0 ||
                distance > Unreachable - cost) return;
            const int next = distance + cost;
            const int prefix = routes.distance[previous];
            if (prefix != Unreachable && prefix <= Unreachable - next)
                best = std::min(best, prefix + next);
            if (next >= best || !isInterior(previous)) return;
            const auto found = tail.find(previous);
            if (found != tail.end() && found->second <= next) return;
            tail[previous] = next;
            open.push({next, previous});
        });
    }
    return best;
}

// General graph form also represents bridge decks and ground as separate
// nodes. neighbours(from, emit) calls emit(to, movementCost) for each edge.
template<class Neighbours>
Routes graph_routes(int count, int source, Neighbours neighbours) {
    Routes result;
    result.distance.assign(count, Unreachable);
    result.previous.assign(count, -1);
    if (source < 0 || source >= count) return result;
    using Node = std::pair<int, int>;
    std::priority_queue<Node, std::vector<Node>, std::greater<Node>> open;
    result.distance[source] = 0;
    open.push({0, source});
    while (!open.empty()) {
        const Node item = open.top(); open.pop();
        const int distance = item.first, from = item.second;
        if (distance != result.distance[from]) continue;
        neighbours(from, [&](int to, int cost) {
            if (to < 0 || to >= count || cost <= 0 || distance > Unreachable - cost) return;
            const int nextDistance = distance + cost;
            if (nextDistance >= result.distance[to]) return;
            result.distance[to] = nextDistance;
            result.previous[to] = from;
            open.push({nextDistance, to});
        });
    }
    return result;
}

// Complete reverse costs inside the terminal foundation, including its entry
// boundary. Outside nodes are never expanded through the building as a shortcut.
template<class IsInterior,class Predecessors>
std::map<int,int> terminal_entries(int count,int terminal,
                                  IsInterior isInterior,Predecessors predecessors) {
    std::map<int,int> tail;
    if(terminal<0 || terminal>=count)return tail;
    using Node=std::pair<int,int>;
    std::priority_queue<Node,std::vector<Node>,std::greater<Node>> open;
    tail[terminal]=0;
    if(isInterior(terminal))open.push({0,terminal});
    while(!open.empty()) {
        const Node item=open.top();open.pop();
        if(tail[item.second]!=item.first)continue;
        predecessors(item.second,[&](int previous,int cost) {
            if(previous<0 || previous>=count || cost<=0 || item.first>Unreachable-cost)return;
            const int next=item.first+cost;
            auto found=tail.find(previous);
            if(found!=tail.end() && found->second<=next)return;
            tail[previous]=next;
            if(isInterior(previous))open.push({next,previous});
        });
    }
    return tail;
}

// Exact shortest source -> terminal cost. A settled candidate is final only
// when the remaining frontier cannot improve it. There is no radius/node/time
// budget, and unreachable still requires exhausting the reachable component.
template<class Neighbours>
int graph_terminal_distance(int count,int source,const std::map<int,int>& entries,
                            Neighbours neighbours) {
    if(source<0 || source>=count || entries.empty())return Unreachable;
    using Node=std::pair<int,int>;
    std::priority_queue<Node,std::vector<Node>,std::greater<Node>> open;
    std::vector<int> distance(count,Unreachable);
    distance[source]=0;open.push({0,source});
    int best=Unreachable;
    while(!open.empty()) {
        const Node item=open.top();open.pop();
        const int cost=item.first,from=item.second;
        if(cost!=distance[from])continue;
        if(cost>=best)break;
        auto goal=entries.find(from);
        if(goal!=entries.end() && goal->second<=Unreachable-cost)
            best=std::min(best,cost+goal->second);
        neighbours(from,[&](int to,int added) {
            if(to<0 || to>=count || added<=0 || cost>Unreachable-added)return;
            const int next=cost+added;
            if(next>=best || next>=distance[to])return;
            distance[to]=next;open.push({next,to});
        });
    }
    return best;
}

// Full Dijkstra: unreachable remains unreachable. No straight-line fallback,
// search-budget approximation, or moving the start across a wall.
template<class CanStep>
Routes routes(int width, int height, int source, CanStep canStep) {
    return graph_routes(width * height, source, [&](int from, auto emit) {
        const int x = from % width, y = from / width;
        for (int direction = 0; direction < 8; ++direction) {
            const int nx = x + StepX[direction], ny = y + StepY[direction];
            if (nx < 0 || ny < 0 || nx >= width || ny >= height) continue;
            const int to = ny * width + nx;
            if (!canStep(from, to, direction)) continue;
            emit(to, StepCost[direction]);
        }
    });
}

struct Choice {
    int field = -1;
    int cell = -1;
    int distance = Unreachable;
};

constexpr int GemExtraDistance = 6000; // Six actual route cells, in thousandths.

// Keep the nearest eligible cell of each resource kind, then compare once.
// A mixed field's ordinary edge never inherits its distant gems' preference.
struct ResourceChoices {
    Choice ordinary, gems;

    void consider(int field, int cell, const std::vector<uint8_t>& kind,
                  const std::vector<int>& distances,
                  const std::vector<int>& claimedCells) {
        if (cell < 0 || cell >= static_cast<int>(kind.size()) ||
            cell >= static_cast<int>(distances.size())) return;
        if (kind[cell] != 1 && kind[cell] != 2) return;
        if (cell < static_cast<int>(claimedCells.size()) && claimedCells[cell] > 0) return;
        const int distance = distances[cell];
        if (distance == Unreachable || distance < 0) return;
        Choice& best = kind[cell] == 2 ? gems : ordinary;
        if (distance < best.distance ||
            (distance == best.distance && (best.cell < 0 || cell < best.cell)))
            best = {field, cell, distance};
    }

    Choice result(int gemExtraDistance = GemExtraDistance) const {
        if (gems.cell >= 0 && (ordinary.cell < 0 ||
            static_cast<int64_t>(gems.distance) <=
                static_cast<int64_t>(ordinary.distance) + std::max(0, gemExtraDistance)))
            return gems;
        return ordinary;
    }
};

// Natural target changes stay inside this trip's surviving bound field. Its
// original reservation remains valid even after the ordinary field shrinks.
inline Choice choose_in_field(const std::vector<int>& cells,
                              const std::vector<uint8_t>& kind,
                              const std::vector<int>& distances,
                              const std::vector<int>& claimedCells,
                              int gemExtraDistance = GemExtraDistance) {
    ResourceChoices choices;
    for (int cell : cells) choices.consider(-1, cell, kind, distances, claimedCells);
    return choices.result(gemExtraDistance);
}

// Settle only the prefix needed to prove the SAME within-field resource
// choice. Positive directed costs make every unvisited candidate at least
// the frontier distance. Process all ties to retain the lowest-cell winner.
// Unreachable candidates still exhaust the reachable component when needed.
template<class Neighbours>
Choice graph_choose_in_field(int count,int source,const std::vector<int>& cells,
                            const std::vector<uint8_t>& kind,
                            const std::vector<int>& claimedCells,
                            Neighbours neighbours,int gemExtraDistance=GemExtraDistance,
                            Routes* selectedRoutes=nullptr) {
    ResourceChoices choices;
    if(selectedRoutes) {
        selectedRoutes->distance.clear();
        selectedRoutes->previous.clear();
    }
    if(source<0 || source>=count)return choices.result(gemExtraDistance);
    std::vector<uint8_t> eligible(count,0);
    bool any=false,gems=false;
    for(int cell:cells) {
        if(cell<0 || cell>=count || cell>=static_cast<int>(kind.size()) || !kind[cell] ||
           (cell<static_cast<int>(claimedCells.size()) && claimedCells[cell]>0))continue;
        eligible[cell]=1;any=true;gems|=kind[cell]==2;
    }
    if(!any)return choices.result(gemExtraDistance);
    std::vector<int> distances(count,Unreachable);
    std::vector<int> previous;
    if(selectedRoutes)previous.assign(count,-1);
    std::priority_queue<std::pair<int,int>,std::vector<std::pair<int,int>>,
                        std::greater<std::pair<int,int>>> pending;
    distances[source]=0;pending.push({0,source});
    while(!pending.empty()) {
        const auto item=pending.top();pending.pop();
        const int cost=item.first,node=item.second;
        if(cost!=distances[node])continue;
        int64_t ceiling=Unreachable;
        if(choices.gems.cell>=0)ceiling=choices.gems.distance;
        else if(choices.ordinary.cell>=0)
            ceiling=int64_t(choices.ordinary.distance)+(gems?std::max(0,gemExtraDistance):0);
        if(cost>ceiling)break;
        if(eligible[node])choices.consider(-1,node,kind,distances,claimedCells);
        neighbours(node,[&](int target,int weight) {
            if(target<0 || target>=count || weight<=0 || cost>Unreachable-weight)return;
            const int next=cost+weight;
            if(next<distances[target]) {
                distances[target]=next;
                if(selectedRoutes)previous[target]=node;
                pending.push({next,target});
            }
        });
    }
    // Positive edges guarantee that the chosen target's complete predecessor
    // chain is already final. Other, unsettled distances are not published.
    if(selectedRoutes) {
        selectedRoutes->distance=std::move(distances);
        selectedRoutes->previous=std::move(previous);
    }
    return choices.result(gemExtraDistance);
}

// Reservations include outbound, harvesting, returning and unloading miners.
// The caller releases only the requesting miner before this call and commits
// the result before assigning the next miner, including in the same frame.
inline Choice choose(const Fields& fields, const std::vector<uint8_t>& kind,
                     const std::vector<int>& distances,
                     const std::vector<int>& reservations,
                     const std::vector<int>& claimedCells,
                     int cellsPerMiner = 4, int minimumCells = 3,
                     int gemExtraDistance = GemExtraDistance) {
    ResourceChoices choices;
    for (const Field& field : fields.list) {
        const int reserved = field.id < static_cast<int>(reservations.size())
                           ? reservations[field.id] : 0;
        if (!field.gems && reserved >= capacity(field.ordinary, cellsPerMiner, minimumCells))
            continue;
        for (int cell : field.cells)
            choices.consider(field.id, cell, kind, distances, claimedCells);
    }
    return choices.result(gemExtraDistance);
}

// Apply the same field-capacity eligibility before the exact resource search.
// The old full-map distances are unnecessary once its frontier proves the
// winner. No query budget or geometric approximation replaces route distance.
template<class Neighbours>
Choice graph_choose(int count,int source,const Fields& fields,
                    const std::vector<uint8_t>& kind,
                    const std::vector<int>& reservations,
                    const std::vector<int>& claimedCells,Neighbours neighbours,
                    int cellsPerMiner=4,int minimumCells=3,
                    int gemExtraDistance=GemExtraDistance,
                    Routes* selectedRoutes=nullptr) {
    std::vector<int> cells;
    std::vector<int> owners(kind.size(),-1);
    for(const Field& field:fields.list) {
        const int reserved=field.id<static_cast<int>(reservations.size())
                         ?reservations[field.id]:0;
        if(!field.gems && reserved>=capacity(field.ordinary,cellsPerMiner,minimumCells))
            continue;
        for(int cell:field.cells) {
            if(cell<0 || cell>=static_cast<int>(kind.size()) || owners[cell]>=0)continue;
            owners[cell]=field.id;cells.push_back(cell);
        }
    }
    auto choice=graph_choose_in_field(count,source,cells,kind,claimedCells,neighbours,
                                      gemExtraDistance,selectedRoutes);
    if(choice.cell>=0)choice.field=owners[choice.cell];
    return choice;
}

} // namespace nxminer
