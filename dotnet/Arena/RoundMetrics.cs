namespace RaArena;

internal sealed class RoundMetrics
{
    public int[] Frames { get; } = [0, 0];
    public int[] Sent { get; } = [0, 0];
    public int Decisions { get; set; }
    public string? StateHash { get; set; }
    public string? RulesHash { get; set; }
    public string? MapHash { get; set; }
    private readonly Dictionary<int, (int, int)>[] _prior = [new(), new()];
    private readonly Dictionary<string, int>[] _orders = [new(), new()];
    private readonly Dictionary<int, int>[] _steps = [new(), new()];
    private readonly HashSet<string>[] _buildings = [new(), new()], _units = [new(), new()];
    private readonly int[] _terrain = [0, 0], _production = [0, 0], _enemies = [0, 0];
    private readonly bool[] _moved = [false, false], _economy = [false, false];

    public void Observe(int seat, NativeView view)
    {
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
            nativeBrutal, StateHash, RulesHash, MapHash, OrdersPerStep: _steps, GameTimeFrames: gameTimeFrames);

    private static string[] Sorted(HashSet<string> values) => values.Order(StringComparer.Ordinal).ToArray();
}
