# 多文件 Lua bot 规范（草案 v1）

状态：草案，2026-11-28 定稿前可微调。由 P7 实现；在 P7 合入之前，平台仍只接受单个 `.lua` 文件（见文末「过渡期写法」）。

本规范只约定 **bot 作者能看到的部分**：目录结构、入口、`require`、沙箱和资源限制、`api` 查询与返回值。平台内部如何加载、封装和加密不影响 bot 代码。

## 1. 目录结构

```
my-bot/
  bot.json          可选，元数据
  main.lua          入口（默认）
  lib/
    util.lua        模块 "lib.util"
    econ.lua        模块 "lib.econ"
  tactics/
    init.lua        模块 "tactics"
    micro.lua       模块 "tactics.micro"
```

- 只收录 `.lua` 文件，其他文件忽略，不可读取。需要数据就写成返回表的 Lua 模块。
- 文件名和目录名只能用 `A–Z a–z 0–9 _ -`，区分大小写；平台在 Windows 上也按大小写严格匹配。
- 不允许符号链接，以及指向目录外的路径。

### bot.json（可选）

```json
{
  "name": "iron",
  "version": "1.2.0",
  "entry": "main.lua",
  "sdk": 5
}
```

| 字段 | 说明 |
| --- | --- |
| `name` | 显示名，`[A-Za-z0-9_-]{1,32}`；缺省用配置里的 bot 名 |
| `version` | 任意短字符串，写入 manifest |
| `entry` | 入口文件相对路径，缺省 `main.lua` |
| `sdk` | bot 依赖的最低 SDK 版本，平台低于此版本时拒绝加载 |

配置里的 `entry` 字段优先于 `bot.json`。

## 2. 入口

入口文件与现在的单文件 bot 完全一样：**返回一个函数 `function(api)`**。

```lua
-- main.lua
local util  = require("lib.util")
local micro = require("tactics.micro")

local memory = {}          -- 跨步状态放在闭包或模块里

return function(api)
  return micro.pick(api, memory) or "wait"
end
```

入口和模块的顶层代码在**开局时执行一次**，计入加载预算。之后平台每个决策步调用一次返回的函数。

## 3. require

```lua
local m = require("lib.util")
```

| 规则 | 说明 |
| --- | --- |
| 名称 | 点分隔：`a.b.c` 依次查找 `a/b/c.lua`、`a/b/c/init.lua`，找到第一个即用 |
| 合法名称 | 每段 `[A-Za-z0-9_-]+`；空段、`..`、`/`、`\`、绝对路径一律报错 |
| 来源 | 只从开局时读入内存的模块表加载，**不访问文件系统** |
| 缓存 | 每个模块只执行一次，结果缓存；之后 `require` 同名模块返回同一个值 |
| 返回值 | 模块返回 `nil` 或无返回值时，`require` 返回 `true`（与标准 Lua 一致） |
| 循环依赖 | 报错（加载阶段报错即判 bot 加载失败） |
| 运行期调用 | 允许在决策函数里调用 `require`，但只能取已存在的模块；首次执行耗时计入当步预算。建议都在顶层 `require` |
| 第二个返回值 | 不提供模块路径（标准 Lua 5.4 的第二返回值），以免泄露目录结构 |

模块之间可以共享状态：模块返回的表是同一个对象。

## 4. 沙箱

可用：`string`（无 `string.dump`）、`table`、`math`、`utf8`（若可用）、位运算、`coroutine`，以及基础函数 `assert error ipairs next pairs pcall rawequal rawget rawlen rawset select setmetatable getmetatable tonumber tostring type xpcall`，`print`（输出到标准错误，平台丢弃）。

不可用：`io` `os` `debug` `package` `load` `loadfile` `dofile` `collectgarbage` `module` `setfenv` `getfenv`，以及任何文件、网络、进程、时间（wall clock）接口。`require` 为本规范定义的受限版本。

注意：

- `math.random` 的序列不保证在不同平台和版本间一致。需要可复现的随机，请自己实现种子化的伪随机数生成器。
- 不要依赖 `pairs` 的遍历顺序；需要稳定顺序时先排序。
- `api` 表是只读的，写入会报错。

## 5. 资源限制

| 项 | 限制 |
| --- | --- |
| 单文件大小 | 128 KiB |
| 文件数 | 256 |
| 全部文件总大小 | 1 MiB |
| 加载预算（顶层代码 + 顶层 require） | 2,000,000 条 Lua 指令（与现单文件一致） |
| 每个决策步预算 | 400,000 条 Lua 指令 |
| 全局预算 | 200,000,000 条 Lua 指令 |
| 调用深度 | 与现单文件相同 |
| 内存 | 由配置 `workerMemoryMb` 决定（默认 256 MiB） |
| 墙钟和 CPU 时间 | 由比赛的计时选项决定（`botMs`、`--bot-cpu-ms`、`--bot-cpu-bank`、`--bot-wall-ms`） |

超出任何一项都判该 bot 弃权。

## 6. api 查询

与 `docs/lua.md`「Bot 查询 API」一致，多文件不改变任何查询：

`api.tick()` `api.frame()` `api.rally()` `api.units()` `api.buildings()` `api.economy()` `api.terrain()` `api.enemies()` `api.enemy(id)` `api.neutral_buildings()` `api.unit(id)` `api.production()` `api.actions([kind])`

动作种类与字段见 `docs/lua.md`。P5、P5b 会新增动作种类（停止、警戒、散开、集结点、进入建筑、驻军、C4、超武等）以及「由 bot 指定执行者或坐标」的参数化动作。bot 应当**忽略不认识的动作种类**，不要假设动作列表是固定集合。

## 7. 返回值

当前（v1）：

```lua
return "a12_3"   -- api.actions() 给出的某个 id
return "wait"    -- 本步不下令
```

预定（P5b 实现后，平台会在 `api.sdk()` 或文档中声明支持）：

```lua
return { "a12_3", "a12_7", "a12_9" }   -- 一步多条指令
```

- 数组最多 `maxOrdersPerStep` 条（默认 128，可通过 `api.limits()` 查询，具体函数名以 P5b 文档为准）。
- 同一个单位或建筑一步内最多出现一次。
- 数组里的 id 必须都是本步提供的；超过上限、重复对象或使用未提供的 id，判弃权。
- 按数组顺序校验和执行，前面的指令可能让后面的失效（例如目标已死亡），失效的只是不执行，不算违规。
- 空数组等同于 `"wait"`。

在 P5b 合入之前，**只返回单个 id 字符串**。为了以后少改代码，建议决策逻辑内部先产出一个列表，最后由一个小函数决定返回第一个还是整个列表。

## 8. 可复现与公平

- 同样的观测序列应产生同样的决策：不要依赖时间、内存地址（`tostring(table)`）、`pairs` 顺序或平台相关的随机数。封装后的 bot 必须与原 Lua 逐步决策一致（P7 的验收测试就是这样比的）。
- bot 之间不共享任何状态；每场比赛每个 bot 都是新进程。
- 隐藏或封装的陪练出错时，对手只能看到错误类别，看不到报错内容。

## 9. 配置写法（P7 实现后）

```json
{
  "bots": {
    "iron":   "bots/iron.lua",
    "mybot":  { "kind": "lua", "path": "bots/my-bot", "entry": "main.lua" },
    "spar":   { "kind": "exe", "path": "sparring/iron.exe", "hidden": true }
  },
  "trustedBots": true
}
```

- 字符串写法即单文件 bot，与现在完全兼容。
- `kind: "lua"` 指向目录（或单个文件）。
- `kind: "exe"` 只用于受信任的陪练，需要显式允许，见 `docs/bot-protocol.md`（P7）。用 `seal` 把 Lua bot 封装成的可执行文件也按 `exe` 配置。

## 过渡期写法（P7 合入之前）

平台暂时只认单个 `.lua` 文件。按本规范组织目录开发，用一个简单的打包脚本合并成单文件即可，平台支持多文件后直接改为指向目录：

```lua
-- 打包结果示意：把每个模块包成函数，放进 __modules 表
local __modules, __cache = {}, {}
local function require(name)
  local v = __cache[name]
  if v ~= nil then return v end
  local f = __modules[name] or error("module not found: " .. name)
  __cache[name] = true          -- 防止循环依赖时无限递归
  v = f()
  if v == nil then v = true end
  __cache[name] = v
  return v
end

__modules["lib.util"] = function()
  -- lib/util.lua 原文
end
__modules["tactics.micro"] = function()
  -- tactics/micro.lua 原文
end

-- main.lua 原文（最后的 return function(api) ... end 保持不变）
```

这个 `require` 与本规范的行为一致（点分隔名、缓存、`nil` 返回 `true`）。区别是循环依赖不会报错，而会拿到 `true`，开发时请自行避免循环依赖。打包脚本自己实现即可：按「点分隔名 → 路径」的规则遍历目录。注意打包后的单文件仍受 128 KiB 上限约束。
