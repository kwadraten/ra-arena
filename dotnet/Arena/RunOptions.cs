using System.Globalization;

namespace RaArena;

internal static class TimingOptions
{
    public static TimingSettings Parse(Options opts, int botMs)
    {
        string mode = opts.Optional("timing") ?? "lockstep";
        if (mode is not ("lockstep" or "realtime"))
            throw new ArgumentException("--timing must be lockstep or realtime");
        bool unlimited = opts.Flag("no-cpu-limit");
        string? cpu = opts.Optional("bot-cpu-ms"), bank = opts.Optional("bot-cpu-bank");
        if (unlimited && (cpu is not null || bank is not null))
            throw new ArgumentException("--no-cpu-limit cannot be combined with CPU budget options");
        int cpuMs = Integer(cpu, "bot-cpu-ms", botMs, 1, TimingSettings.MaxStepMs);
        var clock = CompetitionLimits.Clock;
        // Keep custom step sizes and realtime experiments opt-in for banks.
        bool standardStep = !unlimited && mode == clock.Mode && cpuMs == clock.BotCpuMs;
        double? seconds = standardStep ? clock.BotCpuBankSeconds : null;
        if (bank is not null)
        {
            if (!double.TryParse(bank, NumberStyles.AllowDecimalPoint, CultureInfo.InvariantCulture, out double value) ||
                !double.IsFinite(value) || value < 0 || value > 3600)
                throw new ArgumentException("--bot-cpu-bank must be 0..3600 seconds (0 disables the reserve)");
            seconds = value == 0 ? null : value;
        }
        int? peak = standardStep && seconds.HasValue ? clock.BotCpuPeakMs : null;
        int wall = Integer(opts.Optional("bot-wall-ms"), "bot-wall-ms", TimingSettings.Wall(cpuMs, peak), 1, 30000);
        int first = Integer(opts.Optional("bot-first-wall-ms"), "bot-first-wall-ms", TimingSettings.FirstWall(wall), wall, 60000);
        int hard = Integer(opts.Optional("bot-hard-wall-ms"), "bot-hard-wall-ms", TimingSettings.HardWall(first), first + 1, 120000);
        int stalls = Integer(opts.Optional("max-platform-stalls"), "max-platform-stalls", 3, 0, 10000);
        return new(mode, cpuMs, seconds, wall, unlimited, first, hard, stalls, peak);
    }

    private static int Integer(string? raw, string option, int fallback, int min, int max) => raw is null ? fallback :
        int.TryParse(raw, NumberStyles.None, CultureInfo.InvariantCulture, out int n) && n >= min && n <= max
            ? n : throw new ArgumentException($"--{option} must be {min}..{max}");
}

internal enum DecisionBudget { WithinBudget, CpuLimit, PlatformStall, HardPlatformStall }

internal static class DecisionLimits
{
    internal static DecisionBudget Classify(CpuBudget? budget, TimeSpan? cpu, TimeSpan wall, int softWallMs,
        bool hardTimeout) =>
        cpu is { } used && budget?.Exceeded(used) == true ? DecisionBudget.CpuLimit :
        hardTimeout ? DecisionBudget.HardPlatformStall :
        wall.TotalMilliseconds > softWallMs ? DecisionBudget.PlatformStall : DecisionBudget.WithinBudget;
}

// A bank is one finite reserve for the whole match, not a fresh allowance each step.
internal readonly record struct CpuBudget(TimeSpan PerStep, TimeSpan? Remaining, TimeSpan? Peak = null)
{
    internal static CpuBudget From(TimingSettings timing) => new(TimeSpan.FromMilliseconds(timing.BotCpuMs),
        timing.BotCpuBankSeconds is { } seconds ? TimeSpan.FromSeconds(seconds) : null,
        timing.BotCpuPeakMs is { } peak ? TimeSpan.FromMilliseconds(peak) : null);

    public bool Exceeded(TimeSpan elapsed) => elapsed > PerStep &&
        (Remaining is null || elapsed - PerStep >= Remaining.Value || Peak is { } cap && elapsed > cap);

    public CpuBudget Charge(TimeSpan elapsed) => Remaining is { } bank && elapsed > PerStep
        ? this with { Remaining = bank - (elapsed - PerStep) } : this;
}

internal sealed record RunOptions(string Engine, string Mode, string? Runtime, string? Bridge, string? Map,
    string? Game, string? VeraHost, string? VeraViewer, string Output, TimingSettings Timing,
    string Trace = "own", string? TraceBot = null, RoundVideo? Video = null,
    bool RankedCpp = false, Mixed.Policy? MixedPolicy = null, bool Review = false)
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
        if (trace is not ("own" or "compact" or "none")) throw new ArgumentException("--trace must be own, compact or none");
        if (engine != "vera" && trace == "compact") throw new ArgumentException("compact requires VERA");
        string? mixed = opts.Optional("mixed-policy"), qualification = opts.Optional("ranked-mixed");
        if (qualification is not null && mixed is null)
            throw new ArgumentException("--ranked-mixed requires --mixed-policy");
        var result = new RunOptions(engine, mode, runtime, bridge, map, game, host, viewer,
            Path.GetFullPath(opts.Required("out")), TimingOptions.Parse(opts, cfg.BotMs), trace,
            opts.Optional("trace-bot") ?? cfg.TraceBot, RoundVideo.Parse(opts, viewer), opts.Flag("ranked-cpp"),
            mixed is null ? null : Mixed.Policy.Load(mixed, qualification), opts.Flag("review"));
        opts.CheckUnused();
        return result;
    }

    internal bool UsesCompetitionLimits(MatchPlan plan) =>
        plan.Settings.MatchSeconds is null && plan.Settings.LoadSeconds == CompetitionLimits.LoadSeconds &&
        plan.Settings.IntervalFrames == CompetitionLimits.IntervalFrames &&
        plan.Settings.WorkerMemoryMb == CompetitionLimits.WorkerMemoryMb &&
        plan.Settings.BotMs == CompetitionLimits.Clock.BotCpuMs && Timing.Ranked;

    internal bool IsRanked(MatchPlan plan) =>
        !plan.Settings.Adaptive && UsesCompetitionLimits(plan) && !plan.Settings.TrustedBots && (MixedPolicy?.Ranked ??
            (RankedCpp && plan.Bots.Count > 0 && plan.Bots.Values.All(b => b.Cpp)));

    internal void ValidateCppRun(MatchPlan plan, bool allowExe, bool allowUnsandboxedCpp)
    {
        if (plan.Settings.AllowSurrender && Engine != "vera")
            throw new ArgumentException("Voluntary surrender requires the VERA backend");
        if (plan.Settings.Adaptive && (Engine != "vera" || RankedCpp || MixedPolicy is not null))
            throw new ArgumentException("native-vera is for unranked VERA practice only.");
        if (Review && (Engine != "vera" || RankedCpp || MixedPolicy is not null || IsRanked(plan) ||
            plan.Settings.UnverifiedObjective || plan.Bots.Values.Any(bot => bot.Hidden)))
            throw new ArgumentException("--review requires a public, unranked VERA self-test without hidden seats or unverified objectives");
        if (MixedPolicy is { } policy) MixedGate.Validate(policy, this, plan, allowExe, allowUnsandboxedCpp);
        if (plan.Settings.GameMode is { } id)
        {
            _ = StockMode.Resolve(id);
            if (Engine != "vera" || Mode is not ("headless" or "spectate") || !plan.Settings.FullGame)
                throw new ArgumentException("Explicit gameMode requires headless VERA full rules");
        }
        bool useCpp = plan.Bots.Values.Any(bot => bot.Cpp);
        if (plan.Bots.Values.Any(bot => bot.Wasm) &&
            (Engine != "vera" || !OperatingSystem.IsWindows() || allowUnsandboxedCpp || allowExe ||
             plan.Settings.TrustedBots || Timing.NoCpuLimit || Timing.Mode != "lockstep" || Mode != "headless"))
            throw new ArgumentException("Experimental WASM requires Windows VERA headless lockstep with CPU limits and no trust bypass");
        if (useCpp && Engine != "vera") throw new ArgumentException("C++ bots require the VERA backend");
        if (allowUnsandboxedCpp && (!OperatingSystem.IsLinux() || !useCpp))
            throw new ArgumentException("--allow-unsandboxed-cpp is for trusted, unranked Linux C++ development only");
        if (!RankedCpp) return;
        if (!UsesCompetitionLimits(plan))
            throw new ArgumentException($"--ranked-cpp requires botMs={CompetitionLimits.Clock.BotCpuMs}, intervalFrames={CompetitionLimits.IntervalFrames}, workerMemoryMb={CompetitionLimits.WorkerMemoryMb} and default lockstep and round clocks. Remove resource overrides.");
        bool supportedRankedTarget = (OperatingSystem.IsLinux() && CppBotArtifact.Target == "linux-x64") ||
            (OperatingSystem.IsWindows() && CppBotArtifact.Target == "win-x64");
        if (!supportedRankedTarget ||
            !useCpp || plan.Bots.Values.Any(bot => !bot.Cpp) || allowExe || allowUnsandboxedCpp ||
            plan.Settings.TrustedBots || Mode != "headless" || Trace != "none")
            throw new ArgumentException("--ranked-cpp requires Linux x64 (cgroups) or Win64 VERA headless lockstep, only staged C++ bots (or native AI seats), CPU limits, --trace none and no trust bypass");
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
            return VeraBackend.Create(this, root, name!, basePath, entry, cfg.Ra2);
        string runtime = Path.GetFullPath(Runtime ?? "runtime/yr");
        string path = entry is { IsRetail: true } ? entry.Filename
            : entry?.CommunityPath(root) ?? (name is not null ? Path.GetFullPath(name, basePath)
                : Path.GetFullPath(cfg.FullGame ? "runtime/reference-map.dat" : "runtime/native-duel.dat"));
        if (!cfg.Shroud) throw new ArgumentException("shroud: false requires VERA");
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
