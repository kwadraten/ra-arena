using System.Text.Json;
using System.Text.RegularExpressions;

namespace RaArena;

internal sealed class ArenaConfig
{
    private int? _unitCount;

    public Dictionary<string, string>? Bots { get; init; }
    public int Seed { get; init; } = 61077;
    public int? ScenarioSeed { get; init; }
    public int Repeats { get; init; } = 1;
    public int[] Waypoints { get; init; } = [0, 1];
    public int[] Rally { get; init; } = [93, 106];
    public string Rules { get; init; } = "tactical";
    public string VeraMap { get; init; } = "XMP02T2.MAP";
    public int Side { get; init; }
    public int? NativeAiSide { get; init; }
    public int UnitCount { get => _unitCount ?? (FullGame ? 0 : 4); init => _unitCount = value; }
    public int StartingCredits { get; init; } = 10000;
    public bool Superweapons { get; init; }
    public int GameSpeed { get; init; } = 3;
    public int BotMs { get; init; } = 400;
    public int WorkerMemoryMb { get; init; } = 256;
    public int IntervalFrames { get; init; } = 16;
    public int LoadSeconds { get; init; } = 45;
    public int MatchSeconds { get; init; } = 90;
    public int MaxFrames { get; init; } = 4500;
    [System.Text.Json.Serialization.JsonIgnore]
    public bool FullGame => Rules == "full";
    [System.Text.Json.Serialization.JsonIgnore]
    public bool Skirmish => NativeAiSide is not null;
}

internal sealed record Round(int Id, int Seed, int GameId, string[] Bots)
{
    public int Waypoint(ArenaConfig cfg, int seat) =>
        cfg.Waypoints[cfg.Skirmish ? (Id - 1 + seat) % 2 : seat];
}

internal sealed record MatchPlan(ArenaConfig Settings, Dictionary<string, string> Paths, Round[] Rounds)
{
    private static readonly Regex Name = new(@"^[A-Za-z0-9_-]{1,32}$", RegexOptions.CultureInvariant);

    public static MatchPlan Load(string? path, string? onlyRound)
    {
        ArenaConfig cfg = path is null ? new() :
            JsonSerializer.Deserialize<ArenaConfig>(File.ReadAllText(path), Program.Json)
            ?? throw new ArgumentException("Empty configuration");
        string basePath = path is null ? Directory.GetCurrentDirectory() :
            Path.GetDirectoryName(Path.GetFullPath(path))!;
        string[] defaults = cfg.Skirmish ? ["iron"] : cfg.FullGame ? ["economy", "pressure"] : ["rush", "cohesion"];
        var bots = cfg.Bots ?? defaults.ToDictionary(name => name,
            name => Path.GetFullPath(Path.Combine("bots", name + ".lua")), StringComparer.Ordinal);
        return Create(cfg, bots, basePath, onlyRound, requireFile: true);
    }

    internal static MatchPlan Create(ArenaConfig cfg, Dictionary<string, string> bots,
                                     string basePath, string? onlyRound, bool requireFile)
    {
        if (cfg.Skirmish ? bots.Count != 1 : bots.Count is < 2 or > 32)
            throw new ArgumentException(cfg.Skirmish ? "Skirmish requires exactly one Lua bot" : "Specify 2–32 Lua bots");
        var paths = new Dictionary<string, string>(StringComparer.Ordinal);
        foreach (var (key, value) in bots)
        {
            if (!Name.IsMatch(key) || (cfg.Skirmish && key == "native-brutal") || string.IsNullOrWhiteSpace(value))
                throw new ArgumentException("Invalid bot name or path");
            var script = Path.GetFullPath(value, basePath);
            if (!Path.GetExtension(script).Equals(".lua", StringComparison.OrdinalIgnoreCase)
                || requireFile && !File.Exists(script))
                throw new ArgumentException($"Invalid Lua script for bot {key}: {script}");
            paths[key] = script;
        }
        if (cfg.Waypoints is not [var p1, var p2] || p1 == p2 || p1 is < 0 or > 7 || p2 is < 0 or > 7)
            throw new ArgumentException("waypoints must be two distinct indices 0..7");
        if (cfg.Rally is not [var x, var y] || x is < 0 or > 511 || y is < 0 or > 511)
            throw new ArgumentException("rally must be two YR cell coordinates in 0..511");
        Check(cfg.Seed, 0, int.MaxValue, "seed");
        if (cfg.ScenarioSeed is { } scenarioSeed)
            Check(scenarioSeed, 1, int.MaxValue, "scenarioSeed");
        Check(cfg.Repeats, 1, 50, "repeats");
        Check(cfg.Side, 0, 9, "side");
        if (cfg.NativeAiSide is { } aiSide)
        {
            Check(aiSide, 0, 9, "nativeAiSide");
            if (!cfg.FullGame) throw new ArgumentException("Native skirmish requires rules: full");
        }
        if (cfg.Rules is not ("full" or "tactical"))
            throw new ArgumentException("rules must be full or tactical");
        Check(cfg.UnitCount, cfg.FullGame ? 0 : 1, 10, "unitCount");
        Check(cfg.StartingCredits, 1000, 100_000, "startingCredits");
        Check(cfg.GameSpeed, 1, 6, "gameSpeed");
        Check(cfg.BotMs, 25, 2_000, "botMs");
        Check(cfg.WorkerMemoryMb, 96, 512, "workerMemoryMb");
        Check(cfg.IntervalFrames, 1, 120, "intervalFrames");
        Check(cfg.LoadSeconds, 3, 300, "loadSeconds");
        Check(cfg.MatchSeconds, 5, 3600, "matchSeconds");
        Check(cfg.MaxFrames, 30, 160_000, "maxFrames");
        var rounds = new List<Round>();
        string[] names = paths.Keys.Order(StringComparer.Ordinal).ToArray();
        var rng = new Random(cfg.Seed);
        long root = rng.Next();
        if (cfg.Skirmish)
        {
            for (int i = 0; i < cfg.Repeats; i++)
                Add([names[0], "native-brutal"]);
        }
        else
        {
            for (int i = 0; i < names.Length; i++)
            for (int j = i + 1; j < names.Length; j++)
            for (int repeat = 0; repeat < cfg.Repeats; repeat++)
            {
                int seed = Seed();
                Add([names[i], names[j]], seed);
                Add([names[j], names[i]], seed);
            }
        }
        int Seed() => cfg.ScenarioSeed ?? rng.Next(1, int.MaxValue);
        void Add(string[] pairing, int? seed = null) =>
            rounds.Add(new(rounds.Count + 1, seed ?? Seed(), (int)((root + rounds.Count) % int.MaxValue + 1), pairing));
        if (onlyRound is not null)
        {
            if (!int.TryParse(onlyRound, out int ordinal) || ordinal < 1 || ordinal > rounds.Count)
                throw new ArgumentException($"--round must be 1..{rounds.Count}");
            return new(cfg, paths, [rounds[ordinal - 1]]);
        }
        return new(cfg, paths, rounds.ToArray());
    }

    private static void Check(int value, int low, int high, string name)
    {
        if (value < low || value > high)
            throw new ArgumentException($"{name} must be {low}..{high}");
    }
}
