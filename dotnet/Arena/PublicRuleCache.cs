namespace RaArena;

// A fresh instance belongs to exactly one seat of one round. A rule records
// public base values, not whether a command would still be legal this step.
internal sealed class PublicRuleCache
{
    private readonly HashSet<string> _known = new(StringComparer.Ordinal);
    private int _revision;
    private ulong? _prerequisites;
    private Objective[] _objectives = [];
    private int _frame = -1;
    internal MatchInfo? Update { get; private set; }

    internal void Advance(MatchInfo opening, int frame, IEnumerable<string> offered, PublicTypeRule[] rows, ulong? prerequisites = null)
    {
        if (frame <= _frame || _revision == 0 && frame != 0)
            throw new InvalidDataException("Out-of-order public rule frame");
        if ((_revision == 0 || rows.Length > 0) && prerequisites is null ||
            prerequisites is { } bits && BotProtocol.StockTypes.Length < 64 && (bits >> BotProtocol.StockTypes.Length) != 0)
            throw new InvalidDataException("Missing or out-of-range stock prerequisite mask");
        var codes = _revision == 0 ? offered.Concat(BotProtocol.StockTypes) : offered;
        var expected = codes.Except(_known, StringComparer.Ordinal).Order(StringComparer.Ordinal).ToArray();
        if (rows.Any(row => row is null || row.TechLevel is not int tech || row.StartingUnit is null ||
                row.Access != (tech >= 0 && tech <= opening.CurrentOptions.TechLevel ? "allowed" : "banned") ||
                row.Price is null ||
                row.BuildFrames is null || row.Prerequisites is { Length: > 64 }) ||
            _known.Count + rows.Length > BotProtocol.MaxPublicTypes || !rows.Select(row => row.Code).SequenceEqual(expected))
            throw new InvalidDataException("Public rules do not match the declared stock list and this seat's production candidates");
        _frame = frame;
        Update = null;
        ulong mask = prerequisites ?? _prerequisites!.Value;
        if (rows.Length == 0 && mask == _prerequisites && _objectives.SequenceEqual(opening.Objectives)) return;
        _prerequisites = mask;
        _objectives = opening.Objectives;
        _known.UnionWith(expected);
        Update = opening with
        {
            BaseRevision = _revision == 0 ? null : _revision,
            Revision = _revision + 1, EffectiveFrame = frame,
            RulesState = "partial", TypeRules = rows,
            StockPrerequisitesMet = BotProtocol.StockTypes.Where((_, i) => (mask & (1UL << i)) != 0).ToArray(),
        };
        _revision++;
    }
}
