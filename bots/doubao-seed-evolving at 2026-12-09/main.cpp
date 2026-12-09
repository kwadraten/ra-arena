// redstorm —— 俄国专精的 RA Arena C++20 对战 bot。
//
// 决策管线（每 16 逻辑帧一次）：
//   observe            解析 BotView，更新地图/矿石/敌人 last-known 情报
//   deploy + place     展开基地车、按战略锚点放置就绪建筑
//   production         建筑/防御/步兵/载具/空军五条生产线编排
//   repairs            受损建筑扳手
//   military           超武、矿车调度、工程师占领、侦察、攻防波次
//
// 所有下单经 OrderBook 去重（每对象一步一令、每生产线一步一令、
// 总数 <= maxOrdersPerStep），对象目标只使用本步候选 id，
// 迷雾机动只走 march/attack_march 参数化请求，杜绝弃权。

#include "rs_brain.h"

#include <vector>

int main() {
    return ra_arena::run(
        [](const ra_arena::Value& view) -> std::vector<std::string> {
            static rs::Brain brain;  // 每席每局一个新进程，静态状态即对局状态
            try {
                brain.observe(view);
                rs::OrderBook book(brain.max_orders);
                brain.order_deploy_and_place(book);
                brain.order_production(book);
                brain.order_repairs(book);
                brain.order_military(book);
                return book.orders();
            } catch (...) {
                // 内部异常时本步等待，保证不因策略 bug 弃权
                return {};
            }
        },
        ra_arena::Options{"redstorm", "1.0.0"});
}
