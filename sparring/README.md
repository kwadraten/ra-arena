# 主办方陪练

本目录只跟踪这份说明。主办方从受限备份恢复私有陪练；不要向参赛工作区分发源码。

C++ 陪练放在 `sparring/cpp/{themelios,stardust,iron}/`，共用 `sparring/cpp/shared/` 的领域知识、基础开局及协议帮助函数。Themelios 继承旧 RA Arena Iron；新 Iron 是依据 Brood War `Iron` 策略独立实现的陪练。用 [stage-cpp-sparring.py](../tools/stage-cpp-sparring.py) 生成三个预构建目录与双地图七席配置，用 [check-cpp-sparring.py](../tests/check-cpp-sparring.py) 验证真实对局、三个席位的开局/交战、沙箱路径及回放。未经调试通过的产物不加入比赛陪练。
