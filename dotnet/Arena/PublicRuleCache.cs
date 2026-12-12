namespace RaArena;

// A fresh instance belongs to exactly one seat of one round. A rule records
// public base values, not whether a command would still be legal this step.
internal sealed class PublicRuleCache
{
    private readonly HashSet<string> _known = new(StringComparer.Ordinal);
    private readonly List<PublicTypeRule> _rows = [];
    private int _revision;
    private int _sent;
    private MatchInfo? _latest;

    // A realtime session may still be handling a previous decision. Only
    // advance its cursor when BotSession actually starts a new request.
    internal MatchInfo? ForDelivery()
    {
        if (_latest is null || _sent == _revision) return null;
        if (Update is not null && (Update.BaseRevision ?? 0) == _sent) return Update;
        return _latest with { EffectiveFrame = _frame, BaseRevision = null, TypeRules = [.. _rows] };
    }

    internal void Dispatched() => _sent = _revision;

    private ulong? _prerequisites;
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
                row.BuildFrames is null || row.Prerequisites is { Length: > 64 } ||
                row.Factories is { } lanes && (lanes.Length != 1 || !BotProtocol.ProductionCategory(lanes[0])) ||
                row.Capabilities is { } flags && (flags.Length > 6 || flags.Distinct().Count() != flags.Length ||
                    flags.Any(f => f is not ("naval" or "harvester" or "deploys_into" or "transport" or "occupiable" or "cloakable")))) ||
            _known.Count + rows.Length > BotProtocol.MaxPublicTypes || !rows.Select(row => row.Code).SequenceEqual(expected))
            throw new InvalidDataException("Public rules do not match the declared stock list and this seat's production candidates");
        _frame = frame;
        Update = null;
        ulong mask = prerequisites ?? _prerequisites!.Value;
        if (rows.Length == 0 && mask == _prerequisites && _latest is { } last &&
            last.CurrentOptions == opening.CurrentOptions && last.Role == opening.Role &&
            last.ObjectiveState == opening.ObjectiveState && last.Objectives.SequenceEqual(opening.Objectives)) return;
        _prerequisites = mask;
        _rows.AddRange(rows);
        _known.UnionWith(expected);
        Update = opening with
        {
            BaseRevision = _revision == 0 ? null : _revision,
            Revision = _revision + 1, EffectiveFrame = frame,
            RulesState = "partial", TypeRules = rows,
            StockPrerequisitesMet = BotProtocol.StockTypes.Where((_, i) => (mask & (1UL << i)) != 0).ToArray(),
        };
        _latest = Update;
        _revision++;
    }
}
