"""Emit the validated match-info-v1 append-only cache contract."""

from action_model import require
from types_model import upper

BEGIN = "// BEGIN generated match cache"
END = "// END generated match cache"
NOTICE = "// Generated from protocol/messages.toml and protocol/types.toml. Do not edit."


def sender(messages, types):
    policy = messages["match_delivery"]
    fields = types["MatchInfo"]
    require(isinstance(policy, dict) and set(policy) == {"fixed", "live", "derived", "missed_update", "unchanged"}
            and policy["missed_update"] == "full_snapshot" and policy["unchanged"] == "omit"
            and policy["derived"] == ["revision", "baseRevision", "effectiveFrame", "rulesState",
                                      "typeRules", "stockPrerequisitesMet"], "unsupported match delivery")
    for key, required in (("fixed", {"map", "mode", "competitorSeats", "initialOptions"}),
                          ("live", {"role", "currentOptions", "objectiveState", "objectives"})):
        names = policy[key]
        require(isinstance(names, list) and all(isinstance(n, str) for n in names)
                and required <= set(names), f"invalid {key} match fields")
    names = policy["fixed"] + policy["live"] + policy["derived"]
    require(len(names) == len(fields) and set(names) == set(fields), "missing or repeated MatchInfo delivery rule")

    def compare(name):
        col = upper(name)
        if fields[name]["type"].endswith("[]"):
            require(not fields[name].get("optional"), f"review nullable array comparison for {name}")
            return f"last.{col}.SequenceEqual(next.{col})"
        return f"last.{col} == next.{col}"

    lines = [NOTICE, "#nullable enable", "namespace RaArena;", "", "internal sealed partial class PublicRuleCache", "{"]
    for key, method in (("fixed", "SameMatch"), ("live", "SameLiveFields")):
        lines += [f"    private static bool {method}(MatchInfo last, MatchInfo next) =>",
                  "        " + " &&\n        ".join(map(compare, policy[key])) + ";", ""]
    return "\n".join(lines) + SENDER.replace("@FIRST@", str(messages["match_info"]["first_revision"]))


SENDER = """
    private MatchInfo CreateUpdate(MatchInfo opening, int frame, PublicTypeRule[] rows, ulong mask) =>
        opening with
        {
            BaseRevision = _revision == 0 ? null : _revision,
            Revision = _revision == 0 ? @FIRST@ : checked(_revision + 1),
            EffectiveFrame = frame,
            RulesState = "partial",
            TypeRules = rows,
            StockPrerequisitesMet = BotProtocol.StockTypes.Where((_, i) => (mask & (1UL << i)) != 0).ToArray(),
        };

    // The cursor advances only when this seat actually starts a request.
    internal MatchInfo? ForDelivery()
    {
        if (_latest is null || _sent == _revision) return null;
        if (Update is not null && (Update.BaseRevision ?? 0) == _sent) return Update;
        return _latest with { EffectiveFrame = _frame, BaseRevision = null, TypeRules = [.. _rows] };
    }

    internal void Dispatched() => _sent = _revision;
}
"""


def cpp(header, extension):
    if header.count(BEGIN) != 1 or header.count(END) != 1 or header.index(BEGIN) >= header.index(END):
        raise ValueError("missing or ambiguous match cache region")
    body = CPP.replace("@FIELD@", extension["field"]).replace("@FIRST@", str(extension["first_revision"]))
    return header.split(BEGIN)[0] + "\n".join([BEGIN, NOTICE, body, END]) + header.split(END)[1]


def rust(extension, entries):
    return RUST.replace("@FIRST@", str(extension["first_revision"])).replace("@ENTRIES@", str(entries))


RUST = """// Validate the entire update before changing any seat-local identity or rule.
pub fn check_match_update(
    info: &crate::model::MatchInfo, frame: i32, current: i32,
    known: usize, contains: impl Fn(&str) -> bool,
) -> anyhow::Result<()> {
    use anyhow::ensure;
    ensure!(info.revision >= @FIRST@ && frame >= 0 && info.effective_frame == frame, "wrong public rule frame");
    let retained = if let Some(base) = info.base_revision {
        ensure!(current >= @FIRST@ && current == base && info.revision - 1 == base, "public rule revision gap");
        known
    } else {
        0
    };
    ensure!(retained + info.type_rules.len() <= MAX_PUBLIC_TYPES, "too many rules");
    ensure!(info.objectives.len() <= @ENTRIES@, "too many stage goals");
    let mut codes = std::collections::BTreeSet::new();
    for row in &info.type_rules {
        ensure!(!row.code.is_empty() && codes.insert(row.code.as_str())
            && (info.base_revision.is_none() || !contains(&row.code)), "duplicate or empty public rule");
        ensure!(row.prerequisites.as_ref().is_none_or(|v| v.len() <= 64)
            && row.factories.as_ref().is_none_or(|v| v.len() <= 8)
            && row.capabilities.as_ref().is_none_or(|v| v.len() <= 50), "type rule list overflow");
    }
    Ok(())
}"""


CPP = """// Each run starts empty. A new complete snapshot replaces the whole cache.
// Missing rules have unknown access. Current legality still comes from actions.
class MatchCache {
    std::map<std::string, Value, std::less<>> types_;
    Value info_;
    std::int64_t revision_ = 0;
public:
    std::int64_t revision() const { return revision_; }
    const Value& info() const { return info_; }
    const Value& options() const { return info_["currentOptions"]; }
    const Value& objectives() const { return info_["objectives"]; }
    const Value* type(std::string_view code) const {
        const auto it = types_.find(code);
        return it == types_.end() ? nullptr : &it->second;
    }
    std::optional<bool> tech_allowed(std::string_view code) const {
        const auto* rule = type(code);
        if (!rule) return std::nullopt;
        const auto access = (*rule)["access"].string();
        if (access == "allowed") return true;
        if (access == "banned") return false;
        return std::nullopt;
    }
    std::optional<bool> prerequisites_met(std::string_view code) const {
        const auto& met = info_["stockPrerequisitesMet"];
        if (!met.is_array() || !type(code)) return std::nullopt;
        for (auto stock : kStockTypes) {
            if (stock != code) continue;
            for (const auto& name : met.array()) if (name.string() == code) return true;
            return false;
        }
        return std::nullopt;
    }
    std::optional<bool> covers_base_price(const Value& view, std::string_view code) const {
        const auto* rule = type(code);
        const auto& credits = view["economy"]["credits"];
        if (!rule || (*rule)["price"].kind() != Value::Kind::Int || credits.kind() != Value::Kind::Int)
            return std::nullopt;
        return credits.integer() >= (*rule)["price"].integer();
    }
    bool apply(const Value& view) {
        const auto& update = view["@FIELD@"];
        if (update.is_null()) return true;
        const auto& base = update["baseRevision"];
        const auto& rev = update["revision"];
        const auto& rows = update["typeRules"];
        if (!rows.is_array() || rev.kind() != Value::Kind::Int || rev.integer() < @FIRST@ ||
            rev.integer() > INT32_MAX || view["frame"].kind() != Value::Kind::Int ||
            view["frame"].integer() < 0 || view["frame"].integer() > INT32_MAX ||
            update["effectiveFrame"].kind() != Value::Kind::Int ||
            update["effectiveFrame"].integer() != view["frame"].integer(-1)) return false;
        if (!base.is_null() && (base.kind() != Value::Kind::Int || revision_ == 0 ||
            base.integer() != revision_ || rev.integer() - 1 != revision_)) return false;
        if ((base.is_null() ? 0 : types_.size()) + rows.array().size() > kMaxPublicTypes) return false;
        std::map<std::string, Value, std::less<>> next;
        for (const auto& row : rows.array()) {
            const auto code = row["code"].string();
            if (code.empty() || (!base.is_null() && type(code)) ||
                !next.emplace(std::string(code), row).second) return false;
        }
        if (base.is_null()) types_.clear();
        types_.merge(next);
        info_ = update;
        revision_ = rev.integer();
        return true;
    }
};"""
