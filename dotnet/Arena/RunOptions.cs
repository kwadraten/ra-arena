using System.Globalization;

namespace RaArena;

internal sealed record TimingSettings(string Mode, int BotCpuMs, double? BotCpuBankSeconds, int BotWallMs, bool NoCpuLimit)
{
    public bool Ranked => !NoCpuLimit;

    public static TimingSettings Parse(Options opts, int defaultWallMs)
    {
        string mode = opts.Optional("timing") ?? "lockstep";
        if (mode is not ("lockstep" or "realtime"))
            throw new ArgumentException("--timing must be lockstep or realtime");
        bool unlimited = opts.Flag("no-cpu-limit");
        string? cpu = opts.Optional("bot-cpu-ms"), bank = opts.Optional("bot-cpu-bank");
        if (unlimited && (cpu is not null || bank is not null))
            throw new ArgumentException("--no-cpu-limit cannot be combined with CPU budget options");
        double? seconds = null;
        if (bank is not null)
        {
            if (!double.TryParse(bank, NumberStyles.AllowDecimalPoint, CultureInfo.InvariantCulture, out double value) ||
                !double.IsFinite(value) || value <= 0 || value > 3600)
                throw new ArgumentException("--bot-cpu-bank must be positive and at most 3600 seconds");
            seconds = value;
        }
        return new(mode, Milliseconds(cpu, "bot-cpu-ms", defaultWallMs), seconds,
                   Milliseconds(opts.Optional("bot-wall-ms"), "bot-wall-ms", defaultWallMs), unlimited);
    }

    private static int Milliseconds(string? raw, string option, int fallback) => raw is null ? fallback :
        int.TryParse(raw, NumberStyles.None, CultureInfo.InvariantCulture, out int n) && n is >= 1 and <= 2000
            ? n : throw new ArgumentException($"--{option} must be 1..2000 milliseconds");
}

// A bank is one finite reserve for the whole match, not a fresh allowance each step.
internal readonly record struct CpuBudget(TimeSpan PerStep, TimeSpan? Remaining)
{
    public bool Exceeded(TimeSpan elapsed) => elapsed > PerStep &&
        (Remaining is null || elapsed - PerStep >= Remaining.Value);

    public CpuBudget Charge(TimeSpan elapsed) => Remaining is { } bank && elapsed > PerStep
        ? this with { Remaining = bank - (elapsed - PerStep) } : this;
}

internal sealed record RunOptions(string Engine, string Mode, string? Runtime, string? Bridge, string? Map,
    string? Game, string? VeraHost, string? VeraViewer, string Output, TimingSettings Timing,
    string Trace = "own", string? TraceBot = null)
{
    public static RunOptions Parse(Options opts, ArenaConfig cfg)
    {
        string engine = opts.Optional("engine") ?? "vera";
        string mode = opts.Optional("mode") ?? "headless";
        if (engine is not ("vera" or "cncnet")) throw new ArgumentException("--engine must be vera or cncnet");
        if (mode is not ("headless" or "spectate")) throw new ArgumentException("--mode must be headless or spectate");
        string? runtime = opts.Optional("runtime"), bridge = opts.Optional("bridge"), game = opts.Optional("game");
        string? host = opts.Optional("vera-host"), viewer = opts.Optional("vera-viewer"), map = opts.Optional("map");
        if (engine == "vera" && (runtime is not null || bridge is not null))
            throw new ArgumentException("--runtime and --bridge require --engine cncnet");
        if (engine == "cncnet" && (viewer is not null || game is not null ||
            host is not null && MapCatalog.Find(map ?? cfg.Map ?? cfg.VeraMap) is not { IsRetail: true }))
            throw new ArgumentException("--vera-viewer and run --game require VERA; CnCNet uses --vera-host only for retail map aliases");
        string trace = opts.Optional("trace") ?? cfg.Trace;
        if (trace is not ("own" or "none")) throw new ArgumentException("--trace must be own or none");
        var result = new RunOptions(engine, mode, runtime, bridge, map, game, host, viewer,
            Path.GetFullPath(opts.Required("out")), TimingSettings.Parse(opts, cfg.BotMs), trace,
            opts.Optional("trace-bot") ?? cfg.TraceBot);
        opts.CheckUnused();
        return result;
    }

    private string? MapChoice(ArenaConfig cfg) => Map ?? cfg.Map ??
        (Engine == "vera" || MapCatalog.Find(cfg.VeraMap) is not null ? cfg.VeraMap : null);

    internal ArenaConfig MapDefaults(ArenaConfig cfg) => MapCatalog.Find(MapChoice(cfg))?.Defaults(cfg) ?? cfg;

    public IEngineBackend CreateBackend(ArenaConfig cfg, string root, string? configPath)
    {
        string? name = MapChoice(cfg);
        var entry = MapCatalog.Find(name);
        string basePath = Map is null && configPath is not null
            ? Path.GetDirectoryName(Path.GetFullPath(configPath))! : Directory.GetCurrentDirectory();
        if (Engine == "vera")
            return VeraBackend.Create(this, root, name!, basePath, entry);
        string runtime = Path.GetFullPath(Runtime ?? "runtime/yr");
        string path = entry is { IsRetail: true } ? entry.Filename
            : entry?.CommunityPath(root) ?? (name is not null ? Path.GetFullPath(name, basePath)
                : Path.GetFullPath(cfg.FullGame ? "runtime/reference-map.dat" : "runtime/native-duel.dat"));
        return new CncnetBackend(Mode, runtime, Path.GetFullPath(Bridge ?? "runtime/native/ArenaBridge.dll"), path,
            entry is { IsRetail: true } ? VeraBackend.RequireHost(VeraHost, root) : null, entry);
    }

    public static string ProjectRoot()
    {
        foreach (string start in new[] { Directory.GetCurrentDirectory(), AppContext.BaseDirectory })
            for (DirectoryInfo? dir = new(start); dir is not null; dir = dir.Parent)
                if (File.Exists(Path.Combine(dir.FullName, "engines", "vera", "host", "Cargo.toml")))
                    return dir.FullName;
        return Directory.GetCurrentDirectory();
    }
}
