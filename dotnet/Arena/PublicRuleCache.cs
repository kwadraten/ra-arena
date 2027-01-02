namespace RaArena;

// A fresh instance belongs to exactly one seat of one round. A rule records
// public base values, not whether a command would still be legal this step.
internal sealed partial class PublicRuleCache
{
    private readonly HashSet<string> _known = new(StringComparer.Ordinal);
    private readonly List<PublicTypeRule> _rows = [];
    private int _revision;
    private int _sent;
    private MatchInfo? _latest;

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
        if (_latest is { } previous && !SameMatch(previous, opening))
            throw new InvalidDataException("Fixed match fields changed within a seat");
        // RA2 keeps the YR bit indices so older SDKs can decode the mask.
        bool InCatalog(string code) => opening.Mode.Domain != "ra2" || code is not ("GGI" or "INIT" or "LTNK");
        if (prerequisites is { } maskBits && BotProtocol.StockTypes
            .Where((code, i) => !InCatalog(code) && (maskBits & (1UL << i)) != 0).Any())
            throw new InvalidDataException("YR-only prerequisite in RA2");
        var codes = _revision == 0 ? offered.Concat(BotProtocol.StockTypes.Where(InCatalog)) : offered;
        var expected = codes.Except(_known, StringComparer.Ordinal).Order(StringComparer.Ordinal).ToArray();
        if (rows.Any(row => row is null || row.TechLevel is not int tech || row.StartingUnit is null ||
                row.Access != (tech >= 0 && tech <= opening.CurrentOptions.TechLevel ? "allowed" : "banned") ||
                row.LandCosts is { Length: not 12 } || row.Foundation is { } footprint &&
                    (footprint.Length > 65536 || footprint.Length % 2 != 0) ||
                row.Price is null ||
                row.BuildFrames is null || row.Prerequisites is { Length: > 64 } ||
                row.Factories is { } lanes && (lanes.Length != 1 || !BotProtocol.ProductionCategory(lanes[0])) ||
                row.Capabilities is { } flags && (flags.Length > 6 || flags.Distinct().Count() != flags.Length ||
                    flags.Any(f => f is not ("naval" or "harvester" or "deploys_into" or "transport" or "occupiable" or "cloakable")))) ||
            _known.Count + rows.Length > BotProtocol.MaxPublicTypes || !rows.Select(row => row.Code).SequenceEqual(expected))
            throw new InvalidDataException("Public rules do not match the declared stock list and this seat's production candidates");
        ulong mask = prerequisites ?? _prerequisites!.Value;
        bool changed = rows.Length != 0 || mask != _prerequisites || _latest is null || !SameLiveFields(_latest, opening);
        Update = changed ? CreateUpdate(opening, frame, rows, mask) : null;
        _frame = frame;
        if (Update is null) return;
        _prerequisites = mask;
        _rows.AddRange(rows);
        _known.UnionWith(expected);
        _latest = Update;
        _revision = Update.Revision;
    }
}
