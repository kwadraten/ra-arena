// Generated from protocol/messages.toml and protocol/types.toml. Do not edit.
#nullable enable
namespace RaArena;

internal sealed partial class PublicRuleCache
{
    private static bool SameMatch(MatchInfo last, MatchInfo next) =>
        last.Map == next.Map &&
        last.Mode == next.Mode &&
        last.CompetitorSeats == next.CompetitorSeats &&
        last.InitialOptions == next.InitialOptions;

    private static bool SameLiveFields(MatchInfo last, MatchInfo next) =>
        last.Role == next.Role &&
        last.CurrentOptions == next.CurrentOptions &&
        last.ObjectiveState == next.ObjectiveState &&
        last.Objectives.SequenceEqual(next.Objectives);

    private MatchInfo CreateUpdate(MatchInfo opening, int frame, PublicTypeRule[] rows, ulong mask) =>
        opening with
        {
            BaseRevision = _revision == 0 ? null : _revision,
            Revision = _revision == 0 ? 1 : checked(_revision + 1),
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
