using RaArena.Mixed;

namespace RaArena;

internal static class MixedGate
{
    internal static void Validate(Policy p, RunOptions options, MatchPlan plan, bool allowExe, bool allowNative)
    {
        var cfg = plan.Settings;
        if (options.RankedCpp || allowExe || allowNative || cfg.TrustedBots || options.Engine != "vera" ||
            options.Mode != "headless" || options.Trace != "none" || options.Video is not null ||
            options.Map is not null || cfg.Map != p.Map || cfg.GameMode != p.GameMode ||
            options.VeraHost != p.Host || options.Game != p.Game ||
            Environment.ProcessPath is not { } executable || Assets.FileHash(executable) != p.ArenaSha256 ||
            Assets.FileHash(typeof(Program).Assembly.Location) != p.ArenaDllSha256 ||
            options.Timing != new TimingSettings("lockstep", 600, null, 4000, false, 8000, 16000, 3) ||
            cfg.BotMs != 600 || cfg.WorkerMemoryMb != 256 || cfg.IntervalFrames != 16 ||
            cfg.MaxOrdersPerStep != 128 || cfg.MaxFrames != p.MaxFrames || cfg.MatchSeconds is not null ||
            cfg.UnitCount != p.UnitCount || cfg.StartingCredits != p.StartingCredits ||
            cfg.Superweapons != p.Superweapons || cfg.McvRedeploy != p.McvRedeploy ||
            cfg.Lobby is not null || cfg.Scenario is not null || cfg.Defense is not null || cfg.FixedAi is not null ||
            cfg.Players is not null || cfg.Teams is not null || cfg.Skirmish || cfg.Repeats != 1 ||
            cfg.Lineup is not [var first, var second] || first.Bot == second.Bot || plan.Bots.Count != 2 ||
            cfg.ScenarioSeed is null || CppBotArtifact.Target != "win-x64")
            throw new ArgumentException("Mixed matches require the exact approved two-seat room, CPU budgets and sandbox");
        for (int i = 0; i < 2; i++)
        {
            var seat = cfg.Lineup[i];
            var entry = p.Entrants.SingleOrDefault(e => e.Name == seat.Bot);
            if (entry is null || !plan.Bots.TryGetValue(seat.Bot, out var spec) ||
                seat.Team is not null || seat.Waypoint != p.Waypoints[i] || seat.Side != entry.Side ||
                spec.Kind != entry.Kind || spec.Path != Path.GetFullPath(entry.Input) ||
                spec.Sha256 != entry.Sha256 || spec.Hidden ||
                spec.ReceiptSha256 != (spec.Wasm ? entry.ReceiptSha256 : null))
                throw new ArgumentException("Mixed seat differs from approved entrant or start");
        }
    }

    internal static void CheckPrepared(Policy p, Dictionary<string, PreparedBot> bots, Dictionary<string, object?> manifest)
    {
        if (!Equals(manifest["mapSha256"], p.MapSha256) ||
            !Equals(manifest["forcedOptionsSha256"], p.ForcedOptionsSha256))
            throw new InvalidDataException("Mixed map or forced room options differ from policy");
        foreach (var (name, bot) in bots)
        {
            var e = p.Entrants.Single(x => x.Name == name);
            if (bot.Sha256 != e.Sha256 ||
                (bot.Wasm?.Build?.Toolchain ?? bot.CppArtifact?.Build.Toolchain) != e.Toolchain ||
                (bot.Spec.Wasm && (bot.Wasm?.WorkerHash != p.WorkerSha256 || bot.Wasm.Build is null)) ||
                (bot.Spec.Cpp && (bot.CppArtifact is not { } cpp || !cpp.Metadata.Sides.Contains(e.Side) ||
                    Assets.FileHash(Path.Combine(e.Directory, "build.json")) != e.ReceiptSha256)))
                throw new InvalidDataException($"Mixed entrant {name} failed prepared artifact checks");
        }
        manifest["mixedPolicySha256"] = p.Id;
        manifest["mixedQualificationSha256"] = p.QualificationSha256;
        manifest["hostSha256"] = p.HostSha256;
    }
}
