namespace RaArena;

/// Per-seat counters; native AI seats stay empty.
internal sealed class RoundMetrics(int seats = 2)
{
    public int[] Frames { get; } = new int[seats];
    public int[] LastAliveFrames { get; } = new int[seats];
    public int[] Sent { get; } = new int[seats];
    public int Decisions { get; set; }
    public System.Text.Json.JsonElement? EffectiveMode { get; set; }
    public System.Text.Json.JsonElement? EndgameScores { get; set; }
    public string? StateHash { get; set; }
    public string? RulesHash { get; set; }
    public string? MapHash { get; set; }
    private readonly Dictionary<int, (int, int)>[] _prior = Each<Dictionary<int, (int, int)>>(seats);
    private readonly Dictionary<string, int>[] _orders = Each<Dictionary<string, int>>(seats);
    private readonly Dictionary<int, int>[] _steps = Each<Dictionary<int, int>>(seats);
    private readonly HashSet<string>[] _buildings = Each<HashSet<string>>(seats), _units = Each<HashSet<string>>(seats);
    private readonly int[] _terrain = new int[seats], _production = new int[seats], _enemies = new int[seats];
    private readonly bool[] _moved = new bool[seats], _economy = new bool[seats];

    private static T[] Each<T>(int count) where T : new() => Enumerable.Range(0, count).Select(_ => new T()).ToArray();

    public void Observe(int seat, NativeView view)
    {
        if (view.Units.Length > 0 && view.Frame > LastAliveFrames[seat])
            LastAliveFrames[seat] = view.Frame;
        _economy[seat] |= view.Economy is not null;
        _terrain[seat] = Math.Max(_terrain[seat], view.Terrain.Length);
        _production[seat] = Math.Max(_production[seat], view.Production.Length);
        _enemies[seat] = Math.Max(_enemies[seat], view.Enemies.Length);
        foreach (var unit in view.Units)
        {
            if (unit.Code is { } code) (unit.Category == "building" ? _buildings[seat] : _units[seat]).Add(code);
            var position = (unit.X, unit.Y);
            if (_prior[seat].TryGetValue(unit.Id, out var previous) && previous != position) _moved[seat] = true;
            _prior[seat][unit.Id] = position;
        }
    }

    public void Record(int seat, NativeOrder order)
    {
        Sent[seat]++;
        _orders[seat][order.Kind] = _orders[seat].GetValueOrDefault(order.Kind) + 1;
    }

    public void RecordStep(int seat, int count) => _steps[seat][count] = _steps[seat].GetValueOrDefault(count) + 1;

    public bool MatchesHistogram(Dictionary<int, int>[] histogram) => histogram.Length == _steps.Length &&
        _steps.Select((counts, seat) => histogram[seat] is { } observed && counts.Count == observed.Count &&
            counts.All(entry => observed.GetValueOrDefault(entry.Key) == entry.Value)).All(match => match);

    public RoundObservation Wrap(Outcome result, int decisions, bool nativeBrutal = false, int gameTimeFrames = 0) =>
        new(result, decisions, Frames, Sent, _moved, _economy, _terrain, _orders,
            _buildings.Select(Sorted).ToArray(), _units.Select(Sorted).ToArray(), _production, _enemies,
            nativeBrutal, StateHash, RulesHash, MapHash, OrdersPerStep: _steps, GameTimeFrames: gameTimeFrames, EffectiveMode: EffectiveMode, SurvivalFrames: LastAliveFrames, EndgameScores: EndgameScores);

    private static string[] Sorted(HashSet<string> values) => values.Order(StringComparer.Ordinal).ToArray();
}
