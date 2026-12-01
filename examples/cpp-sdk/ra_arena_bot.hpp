// ra_arena_bot.hpp —— RA Arena JSON Lines v2 单头文件 bot SDK（C++20，仅标准库）
//
// 用法：
//   #include "ra_arena_bot.hpp"
//   int main() {
//       return ra_arena::run([](const ra_arena::Value& view) {
//           std::vector<std::string> orders;
//           for (const auto& a : view["actions"].array()) {
//               if (a["kind"].string() == "deploy")
//                   orders.push_back(std::string(a["id"].string()));
//           }
//           return orders;              // 空向量 = wait
//       });
//   }
//
// 协议要点（docs/bot-protocol.md）：
//   - 进程先等待 stdin 的一行 "BOOT"，然后回 {"type":"ready","protocolVersion":2}
//   - 之后每行是一个 JSON BotView；本 SDK 回 {"type":"act","tick":<输入tick>,...}
//     orders 为空 → "actionId":"wait"；否则 "actionIds":[...]（空数组也等同等待）
//   - orders 元素既可以是候选 action.id，也可以是 "r:<tick>:<kind>:<actor>[:...]" 请求串
//   - UTF-8 无 BOM、LF 换行（接收侧兼容 CRLF）；观测单条 ≤ 1 MiB，回复 ≤ 16 KiB
//   - 观测校验：tick 须为非负整数，maxOrdersPerStep 须在 1–128，否则 protocol_error
//   - 回调校验：条数 > maxOrdersPerStep、混入 "wait"/空串、回复 > 16 KiB
//     一律显式 runtime_error——不静默过滤/截断，免得掩盖策略 bug
//   - stdin EOF（行边界）= 对局结束/无对局：run 返回 0；
//     EOF 出现在行内（不完整尾行）= protocol_error
//
// run 返回值（建议作为进程退出码）：
//   0 = 正常：等待 BOOT 前或决策循环中遇到 stdin EOF
//   2 = 失败：已回 {"type":"error","category":"protocol_error"|"runtime_error"}

#ifndef RA_ARENA_BOT_HPP
#define RA_ARENA_BOT_HPP

#include <charconv>
#include <cctype>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <functional>
#include <iostream>
#include <string>
#include <string_view>
#include <type_traits>
#include <utility>
#include <vector>

#ifdef _WIN32
#  include <fcntl.h>
#  include <io.h>
#endif

namespace ra_arena {

// 协议上限（docs/bot-protocol.md）
inline constexpr std::size_t kMaxObservationBytes = 1024 * 1024;  // 单条观测 1 MiB（不含 LF）
inline constexpr std::size_t kMaxReplyBytes       = 16 * 1024;    // v2 单条回复 16 KiB
inline constexpr int         kMaxJsonDepth        = 64;           // JSON 嵌套深度限制

namespace detail { class parser; }

// ---------------------------------------------------------------------------
// Value：一棵最小的 JSON 值树。所有访问器都带兜底值，缺失/类型不符不抛异常。
// string() 返回的 string_view 指向 Value 内部存储，仅在 view 存活期有效
// （决策回调作用域内安全；跨步保存请复制成 std::string——别名本就不能跨步用）。
// ---------------------------------------------------------------------------
class Value {
public:
    enum class Kind { Null, Bool, Int, Real, String, Array, Object };

    Value() = default;  // 空值（Null）

    // 对象成员查找；非对象或缺失键返回共享空值（Null）。
    const Value& operator[](std::string_view key) const {
        if (kind_ == Kind::Object) {
            for (const auto& kv : obj_)
                if (kv.first == key) return kv.second;
        }
        return empty();
    }
    // 数组下标；非数组或越界返回共享空值。
    const Value& operator[](std::size_t index) const {
        if (kind_ == Kind::Array && index < arr_.size()) return arr_[index];
        return empty();
    }

    std::string_view string(std::string_view fallback = {}) const {
        return kind_ == Kind::String ? std::string_view(str_) : fallback;
    }
    std::int64_t integer(std::int64_t fallback = 0) const {
        if (kind_ == Kind::Int)  return int_;
        if (kind_ == Kind::Real) return static_cast<std::int64_t>(real_);
        return fallback;
    }
    bool boolean(bool fallback = false) const {
        return kind_ == Kind::Bool ? bool_ : fallback;
    }
    double number(double fallback = 0.0) const {
        if (kind_ == Kind::Int)  return static_cast<double>(int_);
        if (kind_ == Kind::Real) return real_;
        return fallback;
    }
    const std::vector<Value>& array() const {
        return kind_ == Kind::Array ? arr_ : empty_array();
    }

    // 数组元素数 / 对象成员数；其他类型为 0。
    std::size_t size() const {
        if (kind_ == Kind::Array)  return arr_.size();
        if (kind_ == Kind::Object) return obj_.size();
        return 0;
    }

    bool is_null()    const { return kind_ == Kind::Null; }
    bool is_boolean() const { return kind_ == Kind::Bool; }
    bool is_number()  const { return kind_ == Kind::Int || kind_ == Kind::Real; }
    bool is_string()  const { return kind_ == Kind::String; }
    bool is_array()   const { return kind_ == Kind::Array; }
    bool is_object()  const { return kind_ == Kind::Object; }
    Kind kind()       const { return kind_; }

private:
    friend class detail::parser;

    static const Value& empty() {
        static const Value v;
        return v;
    }
    static const std::vector<Value>& empty_array() {
        static const std::vector<Value> a;
        return a;
    }

    Kind kind_ = Kind::Null;
    bool bool_ = false;
    std::int64_t int_ = 0;
    double real_ = 0.0;
    std::string str_;
    std::vector<Value> arr_;
    std::vector<std::pair<std::string, Value>> obj_;  // 保留字段顺序；键可为 UTF-8
};

namespace detail {

struct parse_error {};  // 观测 JSON 非法（含超深、截断、尾随垃圾）

// --- UTF-8 / 转义 -----------------------------------------------------------

inline void append_utf8(std::string& out, char32_t cp) {
    if (cp <= 0x7F) {
        out += static_cast<char>(cp);
    } else if (cp <= 0x7FF) {
        out += static_cast<char>(0xC0 | (cp >> 6));
        out += static_cast<char>(0x80 | (cp & 0x3F));
    } else if (cp <= 0xFFFF) {
        out += static_cast<char>(0xE0 | (cp >> 12));
        out += static_cast<char>(0x80 | ((cp >> 6) & 0x3F));
        out += static_cast<char>(0x80 | (cp & 0x3F));
    } else {
        out += static_cast<char>(0xF0 | (cp >> 18));
        out += static_cast<char>(0x80 | ((cp >> 12) & 0x3F));
        out += static_cast<char>(0x80 | ((cp >> 6) & 0x3F));
        out += static_cast<char>(0x80 | (cp & 0x3F));
    }
}

// 把任意字符串序列化为 JSON 字符串字面量。ASCII 控制字符用 \uXXXX；
// 0x20 以上字节（含 UTF-8 多字节序列）原样透传——协议要求 UTF-8。
inline void append_json_string(std::string& out, std::string_view s) {
    static const char kHex[] = "0123456789abcdef";
    out += '"';
    for (const unsigned char c : s) {
        switch (c) {
        case '"':  out += "\\\""; break;
        case '\\': out += "\\\\"; break;
        case '\b': out += "\\b";  break;
        case '\f': out += "\\f";  break;
        case '\n': out += "\\n";  break;
        case '\r': out += "\\r";  break;
        case '\t': out += "\\t";  break;
        default:
            if (c < 0x20) {
                out += "\\u00";
                out += kHex[c >> 4];
                out += kHex[c & 0x0F];
            } else {
                out += static_cast<char>(c);
            }
        }
    }
    out += '"';
}

// --- JSON 解析器（递归下降，带深度限制）-------------------------------------

class parser {
public:
    explicit parser(std::string_view text)
        : cur_(text.data()), end_(text.data() + text.size()) {}

    Value run() {
        skip_ws();
        Value v = value(0);
        skip_ws();
        if (cur_ != end_) throw parse_error{};  // 行内尾随垃圾
        return v;
    }

private:
    const char* cur_;
    const char* end_;

    void skip_ws() {
        while (cur_ != end_ &&
               (*cur_ == ' ' || *cur_ == '\t' || *cur_ == '\r' || *cur_ == '\n'))
            ++cur_;
    }

    void expect(std::string_view lit) {
        for (const char c : lit) {
            if (cur_ == end_ || *cur_ != c) throw parse_error{};
            ++cur_;
        }
    }

    Value value(int depth) {
        if (depth > kMaxJsonDepth) throw parse_error{};  // 深度限制
        if (cur_ == end_) throw parse_error{};
        switch (*cur_) {
        case '{': return object(depth);
        case '[': return array_value(depth);
        case '"': return string_value();
        case 't': expect("true");  { Value v; v.kind_ = Value::Kind::Bool; v.bool_ = true;  return v; }
        case 'f': expect("false"); { Value v; v.kind_ = Value::Kind::Bool; v.bool_ = false; return v; }
        case 'n': expect("null");  return Value{};
        default:  return number_value();
        }
    }

    Value object(int depth) {
        ++cur_;  // '{'
        Value v; v.kind_ = Value::Kind::Object;
        skip_ws();
        if (cur_ != end_ && *cur_ == '}') { ++cur_; return v; }
        for (;;) {
            skip_ws();
            if (cur_ == end_ || *cur_ != '"') throw parse_error{};
            std::string key = string_raw();
            skip_ws();
            if (cur_ == end_ || *cur_ != ':') throw parse_error{};
            ++cur_;
            skip_ws();
            v.obj_.emplace_back(std::move(key), value(depth + 1));
            skip_ws();
            if (cur_ == end_) throw parse_error{};
            if (*cur_ == ',') { ++cur_; continue; }
            if (*cur_ == '}') { ++cur_; return v; }
            throw parse_error{};
        }
    }

    Value array_value(int depth) {
        ++cur_;  // '['
        Value v; v.kind_ = Value::Kind::Array;
        skip_ws();
        if (cur_ != end_ && *cur_ == ']') { ++cur_; return v; }
        for (;;) {
            skip_ws();
            v.arr_.push_back(value(depth + 1));
            skip_ws();
            if (cur_ == end_) throw parse_error{};
            if (*cur_ == ',') { ++cur_; continue; }
            if (*cur_ == ']') { ++cur_; return v; }
            throw parse_error{};
        }
    }

    char32_t hex4() {
        if (end_ - cur_ < 4) throw parse_error{};
        char32_t v = 0;
        for (int i = 0; i < 4; ++i) {
            const unsigned char c = static_cast<unsigned char>(*cur_++);
            v <<= 4;
            if      (c >= '0' && c <= '9') v |= c - '0';
            else if (c >= 'a' && c <= 'f') v |= c - 'a' + 10;
            else if (c >= 'A' && c <= 'F') v |= c - 'A' + 10;
            else throw parse_error{};
        }
        return v;
    }

    // cur_ 位于开引号；返回解析出的 UTF-8 字符串。
    std::string string_raw() {
        ++cur_;  // '"'
        std::string out;
        for (;;) {
            if (cur_ == end_) throw parse_error{};
            const unsigned char c = static_cast<unsigned char>(*cur_++);
            if (c == '"') return out;
            if (c == '\\') {
                if (cur_ == end_) throw parse_error{};
                const char e = *cur_++;
                switch (e) {
                case '"':  out += '"';  break;
                case '\\': out += '\\'; break;
                case '/':  out += '/';  break;
                case 'b':  out += '\b'; break;
                case 'f':  out += '\f'; break;
                case 'n':  out += '\n'; break;
                case 'r':  out += '\r'; break;
                case 't':  out += '\t'; break;
                case 'u': {
                    char32_t cp = hex4();
                    if (cp >= 0xD800 && cp <= 0xDBFF) {
                        // 高代理项：尝试吸收 \uXXXX 低代理项，拼成单个码点
                        if (end_ - cur_ >= 2 && cur_[0] == '\\' && cur_[1] == 'u') {
                            cur_ += 2;
                            const char32_t lo = hex4();
                            cp = (lo >= 0xDC00 && lo <= 0xDFFF)
                                   ? 0x10000 + ((cp - 0xD800) << 10) + (lo - 0xDC00)
                                   : 0xFFFD;
                        } else {
                            cp = 0xFFFD;
                        }
                    } else if (cp >= 0xDC00 && cp <= 0xDFFF) {
                        cp = 0xFFFD;  // 孤立低代理项
                    }
                    append_utf8(out, cp);
                    break;
                }
                default: throw parse_error{};
                }
            } else if (c < 0x20) {
                throw parse_error{};  // JSON 字符串不允许未转义控制字符
            } else {
                out += static_cast<char>(c);  // 含 UTF-8 续字节，原样保留
            }
        }
    }

    Value string_value() {
        Value v;
        v.kind_ = Value::Kind::String;
        v.str_ = string_raw();
        return v;
    }

    Value number_value() {
        const char* start = cur_;
        if (cur_ != end_ && *cur_ == '-') ++cur_;
        while (cur_ != end_ &&
               std::isdigit(static_cast<unsigned char>(*cur_)))
            ++cur_;
        bool real = false;
        if (cur_ != end_ && *cur_ == '.') {
            real = true;
            ++cur_;
            while (cur_ != end_ &&
                   std::isdigit(static_cast<unsigned char>(*cur_)))
                ++cur_;
        }
        if (cur_ != end_ && (*cur_ == 'e' || *cur_ == 'E')) {
            real = true;
            ++cur_;
            if (cur_ != end_ && (*cur_ == '+' || *cur_ == '-')) ++cur_;
            while (cur_ != end_ &&
                   std::isdigit(static_cast<unsigned char>(*cur_)))
                ++cur_;
        }

        const std::string_view tok(start, static_cast<std::size_t>(cur_ - start));
        if (!real) {
            std::int64_t v = 0;
            const auto [ptr, ec] =
                std::from_chars(tok.data(), tok.data() + tok.size(), v);
            if (ec == std::errc{} && ptr == tok.data() + tok.size()) {
                Value r;
                r.kind_ = Value::Kind::Int;
                r.int_ = v;
                return r;
            }
            real = true;  // int64 溢出 → 按实数处理
        }
        if (real) {
            const std::string copy(tok);
            char* tail = nullptr;
            const double d = std::strtod(copy.c_str(), &tail);
            if (tail != copy.c_str() + copy.size()) throw parse_error{};
            Value r;
            r.kind_ = Value::Kind::Real;
            r.real_ = d;
            return r;
        }
        throw parse_error{};
    }
};

// --- 行 I/O -----------------------------------------------------------------

enum class line_status { ok, eof, truncated, too_long };

// 读一行（不含 LF；剥掉可选的尾随 CR）。EOF 语义明确：
//   eof       —— 在行边界读到 EOF：正常结束
//   truncated —— 行内（'\n' 之前）遇到 EOF：不完整尾行，属协议异常，由调用方报错
//   ok        —— 读到完整的一行（以 '\n' 结束）
//   too_long  —— 超过 max_bytes（此时行余量仍留在流中，调用方应退出）
inline line_status read_line(std::istream& in, std::string& out,
                             std::size_t max_bytes) {
    out.clear();
    for (;;) {
        const int ch = in.get();
        if (ch == std::char_traits<char>::eof())
            return out.empty() ? line_status::eof : line_status::truncated;
        if (ch == '\n') {
            if (!out.empty() && out.back() == '\r') out.pop_back();
            return line_status::ok;
        }
        if (out.size() >= max_bytes) return line_status::too_long;
        out += static_cast<char>(ch);
    }
}

inline void write_line(std::string_view s) {
    std::cout.write(s.data(), static_cast<std::streamsize>(s.size()));
    std::cout.put('\n');
    std::cout.flush();
}

// 写 {"type":"error",...} 并返回建议退出码。stdout 只写协议行。
inline int fail(std::string_view category, std::string_view message = {}) {
    std::string out = "{\"type\":\"error\",\"category\":";
    append_json_string(out, category);
    if (!message.empty()) {
        out += ",\"message\":";
        append_json_string(out, message);
    }
    out += '}';
    write_line(out);
    return 2;
}

inline void platform_binary_stdio() {
#ifdef _WIN32
    // 避免 Windows 文本模式把 '\n' 翻译成 CRLF / 把 stdin 的 CRLF 打乱计数
    ::_setmode(::_fileno(stdin), _O_BINARY);
    ::_setmode(::_fileno(stdout), _O_BINARY);
#endif
}

}  // namespace detail

// ---------------------------------------------------------------------------
// act 回复构造：空 orders → {"type":"act","tick":N,"actionId":"wait"}；
// 否则 actionIds 数组，**全量序列化、不静默截断**——订单数/字节超限由 run
// 在校验阶段显式报 runtime_error，而不是让 bot 自以为下达了实际未提交的指令。
// ---------------------------------------------------------------------------
namespace detail {

inline std::string build_act(const Value& view,
                             const std::vector<std::string>& orders) {
    std::string out = "{\"type\":\"act\",\"tick\":";
    out += std::to_string(view["tick"].integer());
    if (orders.empty()) {
        out += ",\"actionId\":\"wait\"}";
        return out;
    }
    out += ",\"actionIds\":[";
    bool first = true;
    for (const std::string& id : orders) {
        std::string esc;
        append_json_string(esc, id);
        if (!first) out += ',';
        out += esc;
        first = false;
    }
    out += "]}";
    return out;
}

}  // namespace detail

// ---------------------------------------------------------------------------
// run：完整握手 + 决策循环。decide(const Value& view) 必须返回
// std::vector<std::string>（action id 或 "r:..." 请求串；空 = wait）。
// ---------------------------------------------------------------------------
struct Options {
    std::string_view name;     // 可选：写入 ready.name（[A-Za-z0-9_-]{1,32}）
    std::string_view version;  // 可选：写入 ready.version
};

template <typename F>
int run(F&& decide, Options options = {}) {
    static_assert(
        std::is_same_v<std::invoke_result_t<F&, const Value&>,
                       std::vector<std::string>>,
        "ra_arena::run: decide(const Value&) must return std::vector<std::string>");

    detail::platform_binary_stdio();
    std::ios::sync_with_stdio(false);
    std::cin.tie(nullptr);

    std::string line;

    // 1) 握手：等待 BOOT。行边界 EOF → 直接 0 退出（没有可服务的对局）。
    for (;;) {
        const detail::line_status st =
            detail::read_line(std::cin, line, kMaxObservationBytes);
        if (st == detail::line_status::eof) return 0;
        if (st == detail::line_status::truncated)
            return detail::fail("protocol_error", "incomplete final line");
        if (st == detail::line_status::too_long)
            return detail::fail("protocol_error", "oversized line before BOOT");
        if (line.empty()) continue;          // 容忍多余空行
        if (line == "BOOT") break;
        return detail::fail("protocol_error", "expected BOOT");
    }

    // 2) ready
    {
        std::string ready = "{\"type\":\"ready\",\"protocolVersion\":2";
        if (!options.name.empty()) {
            ready += ",\"name\":";
            detail::append_json_string(ready, options.name);
        }
        if (!options.version.empty()) {
            ready += ",\"version\":";
            detail::append_json_string(ready, options.version);
        }
        ready += '}';
        detail::write_line(ready);
    }

    // 3) 决策循环：一行 BotView → 一行 act。行边界 EOF = 对局结束，正常 0 退出。
    for (;;) {
        const detail::line_status st =
            detail::read_line(std::cin, line, kMaxObservationBytes);
        if (st == detail::line_status::eof) return 0;
        if (st == detail::line_status::truncated)
            return detail::fail("protocol_error", "incomplete final line");
        if (st == detail::line_status::too_long)
            return detail::fail("protocol_error", "observation exceeds 1 MiB");
        if (line.empty()) continue;          // 空行无 tick 可回，跳过

        Value view;
        try {
            view = detail::parser(line).run();
        } catch (const detail::parse_error&) {
            return detail::fail("protocol_error", "invalid observation JSON");
        }

        // 观测前置校验：tick 必须是非负整数；maxOrdersPerStep 必须 1–128。
        // 观测本身非法时静默兜底只会掩盖编排器 bug，直接 protocol_error。
        const Value& tick_v = view["tick"];
        if (tick_v.kind() != Value::Kind::Int || tick_v.integer() < 0)
            return detail::fail("protocol_error", "tick is not a non-negative integer");
        const std::int64_t max_orders = view["maxOrdersPerStep"].integer(-1);
        if (max_orders < 1 || max_orders > 128)
            return detail::fail("protocol_error",
                                "maxOrdersPerStep out of range 1..128");

        std::vector<std::string> orders;
        try {
            orders = decide(view);
        } catch (...) {
            return detail::fail("runtime_error", "decide() threw");
        }

        // 回调输出校验：业务错误显式 runtime_error，不过滤、不截断掩盖。
        // 只有空向量才表示 wait；"wait"/空串混在数组里、条数超限都是 bug。
        if (!orders.empty()) {
            if (orders.size() > static_cast<std::size_t>(max_orders))
                return detail::fail("runtime_error",
                                    "orders exceed maxOrdersPerStep");
            for (const std::string& id : orders) {
                if (id.empty())
                    return detail::fail("runtime_error", "empty order string");
                if (id == "wait")
                    return detail::fail(
                        "runtime_error",
                        "\"wait\" must not appear inside orders; return {} instead");
            }
        }

        const std::string act = detail::build_act(view, orders);
        if (act.size() > kMaxReplyBytes)
            return detail::fail("runtime_error", "act reply exceeds 16 KiB");
        detail::write_line(act);
    }
}

}  // namespace ra_arena

#endif  // RA_ARENA_BOT_HPP
