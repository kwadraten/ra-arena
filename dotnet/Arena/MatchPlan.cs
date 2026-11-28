using System.Text.Json;

namespace RaArena;

internal sealed record ArenaConfig
{
    private int? _unitCount;
    private int[]? _waypoints, _rally;

    [System.Text.Json.Serialization.JsonIgnore(Condition = System.Text.Json.Serialization.JsonIgnoreCondition.WhenWritingNull)]
    public Dictionary<string, JsonElement>? Bots { get; init; }
    public bool TrustedBots { get; init; }
    public string Trace { get; init; } = "own";
    public string? TraceBot { get; init; }
    public int Seed { get; init; } = 61077;
    public int? ScenarioSeed { get; init; }
    public int Repeats { get; init; } = 1;
    public int[] Waypoints { get => _waypoints ?? [0, 1]; init => _waypoints = value ?? throw new ArgumentException("waypoints must not be null"); }
    public int[] Rally { get => _rally ?? [93, 106]; init => _rally = value ?? throw new ArgumentException("rally must not be null"); }
    internal int[]? ExplicitWaypoints => _waypoints;
    internal int[]? ExplicitRally => _rally;
    public string Rules { get; init; } = "tactical";
    public string? Map { get; init; }
    public string VeraMap { get; init; } = "XMP02T2.MAP";
    public bool? McvRedeploy { get; init; }
    public bool? FogOfWar { get; init; }
    public bool? ShortGame { get; init; }
    public int Side { get; init; }
    public int? NativeAiSide { get; init; }
    public int UnitCount { get => _unitCount ?? (FullGame ? 0 : 4); init => _unitCount = value; }
    public int StartingCredits { get; init; } = 10000;
    public bool Superweapons { get; init; }
    public bool AllowPowerToggle { get; init; }
    public bool AllowSetArchive { get; init; }
    public bool AllowPaidSuperweapons { get; init; }
    public int GameSpeed { get; init; } = 3;
    public int BotMs { get; init; } = 400;
    public int WorkerMemoryMb { get; init; } = 256;
    public int IntervalFrames { get; init; } = 16;
    public int MaxOrdersPerStep { get; init; } = 128;
    public int LoadSeconds { get; init; } = 45;
    public int? MatchSeconds { get; init; }
    public int? MaxFrames { get; init; }
    public int? MaxGameMinutes { get; init; }
    [System.Text.Json.Serialization.JsonIgnore]
    public bool FullGame => Rules == "full";
    [System.Text.Json.Serialization.JsonIgnore]
    public bool Skirmish => NativeAiSide is not null;
}

internal sealed record MatchLimits(int? MaxGameMinutes, int MaxFrames, int MatchSeconds, int EngineFps, int? GameSpeed)
{
    internal static MatchLimits Resolve(ArenaConfig cfg, int fps, int? gameSpeed)
    {
        int? minutes = cfg.MaxGameMinutes ?? (cfg.FullGame ? 10 : (int?)null);
        int frames = cfg.MaxFrames ?? (minutes is { } m ? m * 60 * fps : 4500);
        double seconds = (double)frames / fps;
        // Native YR runs in real time. Dividing by the selected rate already accounts
        // for its speed factor. VERA can run faster or slower than real time.
        int wall = cfg.MatchSeconds ?? (gameSpeed is not null
            ? (int)Math.Ceiling(seconds * 1.5) + cfg.LoadSeconds
            : Math.Max(1800, (int)Math.Ceiling(seconds * 3) + cfg.LoadSeconds));
        return new(minutes, frames, wall, fps, gameSpeed);
    }
}

internal sealed record Round(int Id, int Seed, int GameId, string[] Bots)
{
    public int Waypoint(ArenaConfig cfg, int seat) =>
        cfg.Waypoints[cfg.Skirmish ? (Id - 1 + seat) % 2 : seat];
}

internal sealed record MatchPlan(ArenaConfig Settings, Dictionary<string, BotSpec> Bots, Round[] Rounds)
{
    public static MatchPlan Load(string? path, string? onlyRound, bool allowExe = false)
    {
        ArenaConfig cfg = path is null ? new() :
            JsonSerializer.Deserialize<ArenaConfig>(File.ReadAllText(path), Program.Json)
            ?? throw new ArgumentException("Empty configuration");
        string basePath = path is null ? Directory.GetCurrentDirectory() :
            Path.GetDirectoryName(Path.GetFullPath(path))!;
        string[] defaults = cfg.Skirmish ? ["iron"] : cfg.FullGame ? ["economy", "pressure"] : ["rush", "cohesion"];
        var bots = cfg.Bots?.ToDictionary(pair => pair.Key, pair =>
        {
            var bot = BotSpec.Parse(pair.Value);
            if (pair.Value.ValueKind == JsonValueKind.String && !Path.GetExtension(bot.Path).Equals(".lua", StringComparison.OrdinalIgnoreCase))
                throw new ArgumentException("String bot entries must specify a .lua file");
            return bot;
        }, StringComparer.Ordinal) ?? defaults.ToDictionary(name => name,
            name => new BotSpec("lua", Path.GetFullPath(Path.Combine("bots", name + ".lua"))), StringComparer.Ordinal);
        return Create(cfg with { Bots = null }, bots, basePath, onlyRound, allowExe);
    }

    internal static MatchPlan Create(ArenaConfig cfg, Dictionary<string, string> paths,
                                     string basePath, string? onlyRound) => Create(cfg,
        paths.ToDictionary(p => p.Key, p => new BotSpec("lua", p.Value)), basePath, onlyRound, false);

    private static MatchPlan Create(ArenaConfig cfg, Dictionary<string, BotSpec> bots,
                                    string basePath, string? onlyRound, bool allowExe)
    {
        if (cfg.Skirmish ? bots.Count != 1 : bots.Count is < 2 or > 32)
            throw new ArgumentException(cfg.Skirmish ? "Skirmish requires exactly one bot" : "Specify 2–32 bots");
        var paths = new Dictionary<string, BotSpec>(StringComparer.Ordinal);
        foreach (var (key, value) in bots)
        {
            if (!BotMetadata.ValidName(key) || (cfg.Skirmish && key == "native-brutal") || string.IsNullOrWhiteSpace(value.Path))
                throw new ArgumentException("Invalid bot name or path");
            if (value.Kind is not ("lua" or "exe") || value.Entry is not null && value.Kind != "lua" ||
                value.Args is not null && (value.Kind != "exe" || value.Args.Length > 64 || value.Args.Any(a => a is null || a.Length > 2048 || a.Contains('\0'))) ||
                value.Sha256 is not null && (!value.External || value.Sha256.Length != 64 || !value.Sha256.All(char.IsAsciiHexDigit)) ||
                !BotMetadata.ValidVersion(value.Version))
                throw new ArgumentException($"Invalid bot configuration: {key}");
            if (value.External && !cfg.TrustedBots && !allowExe)
                throw new ArgumentException($"Bot {key} requires trustedBots: true or --allow-exe-bots");
            try { paths[key] = value with { Path = Path.GetFullPath(value.Path, basePath) }; }
            catch (Exception e) when (value.Redact && e is ArgumentException or NotSupportedException)
            { throw new ArgumentException($"Invalid bot path: {key}"); }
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
        if (cfg.ShortGame == true && !cfg.FullGame)
            throw new ArgumentException("shortGame requires rules: full");
        if (cfg.Trace is not ("own" or "none")) throw new ArgumentException("trace must be own or none");
        if (cfg.TraceBot is { } own && !paths.ContainsKey(own)) throw new ArgumentException("traceBot must name a configured bot");
        Check(cfg.UnitCount, cfg.FullGame ? 0 : 1, 10, "unitCount");
        Check(cfg.StartingCredits, 1000, 100_000, "startingCredits");
        Check(cfg.GameSpeed, 0, 6, "gameSpeed");
        Check(cfg.BotMs, 25, 2_000, "botMs");
        Check(cfg.WorkerMemoryMb, 96, 512, "workerMemoryMb");
        Check(cfg.IntervalFrames, 1, 120, "intervalFrames");
        Check(cfg.MaxOrdersPerStep, 1, 128, "maxOrdersPerStep");
        Check(cfg.LoadSeconds, 3, 300, "loadSeconds");
        if (cfg.MatchSeconds is { } matchSeconds) Check(matchSeconds, 5, 28_800, "matchSeconds");
        if (cfg.MaxFrames is { } maxFrames) Check(maxFrames, 30, 216_000, "maxFrames");
        if (cfg.MaxGameMinutes is { } minutes) Check(minutes, 1, 60, "maxGameMinutes");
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
