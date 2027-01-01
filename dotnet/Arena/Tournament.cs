using System.ComponentModel;
using System.Diagnostics;
using System.Globalization;
using System.Text;
using System.Text.Json;

namespace RaArena;

internal sealed record Outcome(string Status, string? Winner, string Reason,
                               Dictionary<string, string>? Faults = null, string[]? Winners = null, DefenseDecision? Decision = null)
{
    /// Winner seats: Winners for a team victory, else the lone Winner.
    public string[] WinningSeats => Winners ?? (Winner is { } one ? [one] : []);
}

internal sealed record RoundObservation(Outcome Result, int Decisions, int[] Frames, int[] OrdersSent,
    bool[] MovementSeen, bool[] EconomySeen, int[] TerrainCells, Dictionary<string, int>[] OrdersByKind,
    string[][] SeenBuildingTypes, string[][] SeenUnitTypes, int[] ProductionSlots, int[] VisibleEnemies,
    bool NativeBrutalVerified = false, string? StateHash = null, string? RulesHash = null, string? MapHash = null,
    NativeAiProof? NativeAiProof = null, Dictionary<int, int>[]? OrdersPerStep = null, string[]? TraceFiles = null,
    int GameTimeFrames = 0, int[]? PlatformStalls = null, string? TimingFault = null, string[]? BotWorkers = null,
    JsonElement? EffectiveMode = null, string?[]? WorkerReasons = null, ulong?[]? PeakCommitBytes = null,
    int[]? SurvivalFrames = null, JsonElement? EndgameScores = null);

internal sealed record NativeAiProof(int NonPassiveHouses, bool? Human, string? Difficulty, bool? CommandDriven);

internal interface IEngineBackend : IDisposable
{
    string Engine { get; }
    MatchLimits Limits(ArenaConfig cfg, TimingSettings? timing = null, int externalSeats = 0);
    string EffectiveTiming(string requested);
    string TraceMap { get; }
    Task PrepareAsync(ArenaConfig cfg, string output, Dictionary<string, object?> manifest, CancellationToken ct);
    Task<RoundObservation> RunRoundAsync(ArenaConfig cfg, MatchLimits limits, Round round, RoundBots bots, string output, CancellationToken ct);
}

internal sealed class RoundBots(ArenaConfig cfg, TimingSettings timing, int count, BotTrace? trace = null,
    PipelineProfile? profile = null) : IDisposable
{
    private readonly BotSession?[] _sessions = new BotSession?[count];
    private readonly Dictionary<int, string>[] _aliases = Enumerable.Range(0, count).Select(_ => new Dictionary<int, string>()).ToArray();
    private readonly IdentityHistory[] _identity = Enumerable.Range(0, count).Select(_ => new IdentityHistory()).ToArray();
    private readonly EnemyAliases[] _visible = Enumerable.Range(0, count).Select(_ => new EnemyAliases()).ToArray();
    internal MatchInfo? Opening { get; set; }
    private readonly PublicRuleCache[] _rules = Enumerable.Range(0, count).Select(_ => new PublicRuleCache()).ToArray();

    internal void ProjectRules(int seat, NativeView view, PublicTypeRule[] rows, ulong? prerequisites, DefensePolicy? defense, int? team)
    {
        var opening = Opening ?? throw new InvalidDataException("Missing match opening");
        _rules[seat].Advance(defense?.Project(opening, team, view.Frame) ?? opening, view.Frame,
            view.Orders.Where(a => a.Kind == "produce").Select(a => a.Type!), rows, prerequisites);
    }

    internal int[] PlaceableSeats => Enumerable.Range(0, count).Where(i => _sessions[i]?.WantsPlaceable == true).ToArray();
    internal int[] IdentitySeats => Enumerable.Range(0, count).Where(i => _sessions[i]?.WantsIdentity == true).ToArray();
    internal int[] CommandEventSeats => Enumerable.Range(0, count).Where(i => _sessions[i]?.WantsCommandEvents == true).ToArray();
    internal int? TraceSeat => trace?.Seat;
    internal PipelineProfile? Profile => profile;
    internal long ObservationWireBytes => _sessions.Sum(session => session?.ObservationWireBytes ?? 0);
    internal void Receipt(int seat, string? bits, string? events = null) => _sessions[seat]!.Receipt(bits, events);
    internal int? ProtocolVersion(int seat) => _sessions[seat]?.ProtocolVersion;
    internal string? WorkerKind(int seat) => _sessions[seat]?.WorkerKind;
    internal string?[] WorkerReasons { get; } = new string?[count];
    internal ulong?[] PeakCommitBytes => _sessions.Select(session => session?.PeakCommitBytes).ToArray();
    internal string[] WorkerKinds => _sessions.Select(session => session?.WorkerKind ?? "unavailable").ToArray();
    internal int[] PlatformStalls => _sessions.Select(session => session?.PlatformStalls ?? 0).ToArray();
    internal bool HardPlatformStall => _sessions.Any(session => session?.HardPlatformStall == true);
    internal Outcome? HardStallOutcome => HardPlatformStall ? new("invalid", null, "Worker hard wall limit reached") : null;
    internal TraceStep? TraceAt(int seat) => trace?.Seat == seat ? trace.Current : null;

    /// Every seat of the round, native AI included; decides who a forfeit awards.
    internal int TotalSeats { get; private set; } = 2;

    public async Task<Outcome?> BootAsync(Round round, Dictionary<string, PreparedBot> scripts,
        CancellationToken ct)
    {
        TotalSeats = round.Bots.Length;
        return Tournament.BotForfeit(await Task.WhenAll(Enumerable.Range(0, count).Select(async seat =>
        {
            try
            {
                _sessions[seat] = await BotSession.StartAsync(scripts[round.Bots[seat]], cfg.WorkerMemoryMb, ct, timing);
                _sessions[seat]!.Profile = profile;
                _sessions[seat]!.Seat = seat;
                return null;
            }
            catch (BotFault fault) { WorkerReasons[seat] = fault.WorkerReason; return fault.Message; }
        })), TotalSeats);
    }

    public async Task<(NativeOrder[] Orders, string? Error)> DecideAsync(int seat, NativeView view, int tick,
        CancellationToken ct, TimeSpan? deadline = null, EnemyAliases? visibleAliases = null)
    {
        TraceStep? step = null;
        BotView? botView = null;
        try
        {
            var contacts = visibleAliases ?? _visible[seat];
            long filterStarted = profile is null ? 0 : Stopwatch.GetTimestamp();
            botView = view.Filter(tick, cfg.Rally, _aliases[seat], contacts, cfg.MaxOrdersPerStep,
                view.IdentityEnabled ? _identity[seat] : null);
            if (_sessions[seat]!.WantsMatchInfo && _rules[seat].ForDelivery() is { } update)
                botView = botView with { MatchInfo = update };
            if (profile is not null) profile.FilterMs += PipelineProfile.Elapsed(filterStarted);
            string[] ids = await _sessions[seat]!.DecideAsync(botView, timing, deadline, ct,
                trace?.Seat == seat || botView.MatchInfo is not null ? Begin : null);
            if (step is { Completed: true, Late: false }) step.Describe(ids);
            Dictionary<string, int>? currentAliases = null;
            return (ids.Select(id =>
            {
                if (id[0] == 'a') return view.Orders[int.Parse(id.AsSpan(id.IndexOf('_') + 1), CultureInfo.InvariantCulture)];
                var request = NativeView.ResolveRequest(botView, id)!;
                if (request.Kind == "place") return new("place", 0, request.X!.Value, request.Y!.Value, request.Type, request.Category);
                if (request.Kind == "superweapon") return new(request.Kind, 0, request.X ?? 0, request.Y ?? 0, request.Type);
                currentAliases ??= view.Units.Select(u => (_aliases[seat][u.Id], u.Id))
                    .Concat(view.Enemies.Concat(view.NeutralBuildings).Select(e => (contacts[e.Id], e.Id)))
                    .ToDictionary(pair => pair.Item1, pair => pair.Id, StringComparer.Ordinal);
                return new(request.Kind, currentAliases[request.Unit!], request.Target is { } target ? currentAliases[target] : request.X ?? 0,
                    request.Y ?? 0, Waypoints: BotProtocol.PathTail(request));
            }).ToArray(), null);
        }
        catch (BotFault fault)
        {
            WorkerReasons[seat] = fault.WorkerReason;
            if (fault.Category == "platform_stall") return ([], null);
            if (step is { Completed: true, Reply: { } reply, Late: false } && botView is not null)
            {
                step.Describe(TraceCommand.DecisionIds(reply));
                step.Resolve("rejected", fault.Category);
            }
            return ([], fault.Message);
        }
        finally { if (step is not null) trace?.DiscardUnsent(step); }

        TraceStep? Begin()
        {
            if (botView?.MatchInfo is not null) _rules[seat].Dispatched();
            if (trace?.Seat != seat) return null;
            step = trace.Begin(tick, view.Frame, view.SdkVersion);
            if (step is not null)
            {
                step.View = botView;
                if (tick == 0) step.StartupMs = _sessions[seat]!.StartupMs;
            }
            return step;
        }
    }

    public void Dispose()
    {
        foreach (var worker in _sessions) worker?.Dispose();
    }

    public async Task<Outcome?> DrainAsync(CancellationToken ct) =>
        Tournament.BotForfeit(await Task.WhenAll(_sessions.Select(async worker =>
        {
            try { await worker!.DrainAsync(ct); return null; }
            catch (BotFault fault) { return fault.Message; }
        })), TotalSeats);
}

internal sealed class Score
{
    public required string Bot { get; init; }
    public int Points { get; private set; }
    public int Wins { get; private set; }
    public int Draws { get; private set; }
    public int Losses { get; private set; }
    public int Forfeits { get; private set; }
    public int Invalid { get; private set; }
    public int Timeout { get; private set; }
    public int Matches { get; private set; }

    public void Add(Outcome outcome, int seat)
    {
        Matches++;
        string own = Tournament.Seat(seat);
        switch (outcome.Status)
        {
            case "invalid": Invalid++; break;
            case "timeout": Timeout++; break;
            case "forfeit" when outcome.Faults!.ContainsKey(own): Forfeits++; Losses++; break;
            case "finished" when outcome.WinningSeats.Length == 0: Draws++; Points++; break;
            case "finished" or "forfeit" when outcome.WinningSeats.Contains(own): Wins++; Points += 3; break;
            case "finished": Losses++; break;
        }
    }
}

internal static class Tournament
{
    public static string Seat(int i) => $"p{i + 1}";

    internal static int SeatIndex(string seat) => int.Parse(seat.AsSpan(1), CultureInfo.InvariantCulture) - 1;

    // Unverified scenarios may report faults but can never award a win.
    internal const string UnverifiedReason = "Unverified external objective";

    internal static Outcome Unverified(Outcome result) =>
        new("invalid", null, result.Status switch
        {
            "invalid" or "forfeit" => result.Reason,
            "timeout" when result.Reason != "maxFrames reached" => result.Reason,
            _ => UnverifiedReason
        }, result.Faults);

    /// A failing bot forfeits its seat. In a duel the other seat wins; with more
    /// seats the round has no winner and only the faulting seats lose.
    /// `seats` counts every seat of the round, native AI included (they follow the bot seats).
    internal static Outcome? BotForfeit(string?[] faults, int seats = 2)
    {
        var bad = new Dictionary<string, string>();
        for (int i = 0; i < faults.Length; i++)
            if (faults[i] is { } error) bad[Seat(i)] = error;
        if (bad.Count == 0) return null;
        string? winner = seats == 2 && bad.Count == 1 ? (faults[0] is null ? "p1" : "p2") : null;
        return new("forfeit", winner, "Bot failed", bad);
    }

    public static async Task<int> RunAsync(MatchPlan plan, RunOptions options, IEngineBackend backend, CancellationToken ct)
    {
        string output = options.Output;
        if (Directory.Exists(output) || File.Exists(output)) throw new ArgumentException("--out must be a new directory");
        if (options.TraceBot is { } name && !plan.Bots.ContainsKey(name)) throw new ArgumentException("--trace-bot must name a configured bot");
        if (options.Video?.Bot is { } videoBot && !plan.Bots.ContainsKey(videoBot))
            throw new ArgumentException("--video-bot must name a configured bot");
        var timing = options.Timing;
        string timingMode = backend.EffectiveTiming(timing.Mode);
        bool hasCpp = plan.Bots.Values.Any(bot => bot.Cpp);
        bool ranked = options.IsRanked(plan);
        int externalSeats = plan.Rounds.Max(r => r.BotSeats(plan.Settings));
        var limits = backend.Limits(plan.Settings, timing, externalSeats);
        var manifest = new Dictionary<string, object?>
        {
            ["product"] = "ra-arena", ["engine"] = backend.Engine, ["runner"] = "dotnet",
            ["botProtocolVersion"] = BotProtocol.Version,
            ["mode"] = options.Mode, ["settings"] = plan.Settings with
            {
                Shroud = plan.Settings.Shroud, FogOfWar = plan.Settings.FogOfWar == true,
                MaxFrames = limits.MaxFrames, MatchSeconds = limits.MatchSeconds, MaxGameMinutes = limits.MaxGameMinutes,
            },
            ["matchLimits"] = limits, ["rounds"] = plan.Rounds,
            ["timing"] = timing, ["timingMode"] = timingMode, ["ranked"] = ranked,
            ["cppMode"] = !hasCpp ? null : ranked ? $"{CppBotArtifact.Target}-ranked" : "development",
            ["trace"] = options.Trace, ["traceBot"] = options.TraceBot,
            ["review"] = options.Review,
            ["video"] = options.Video is null ? "none" : options.Video.Mode == "auto" ? "auto" : "director",
            ["videoView"] = options.Video?.View,
        };
        await backend.PrepareAsync(plan.Settings, output, manifest, ct);
        Directory.CreateDirectory(output);
        var scripts = await PrepareBotsAsync(plan, ct);
        foreach (var (botName, bot) in scripts)
            if (bot.Spec.UsesSandbox && bot.LoadFault is { } fault)
                throw new InvalidDataException($"Could not validate the staged {bot.Spec.Kind} artifact for {botName}: {fault.Category}");
        if (options.MixedPolicy is { } policy) MixedGate.CheckPrepared(policy, scripts, manifest);
        if (options.RankedCpp && (scripts.Values.Select(bot => bot.CppArtifact!.Build.Toolchain)
                .Distinct(StringComparer.Ordinal).ToArray() is not [var toolchain] ||
                !CppBotArtifact.IsRankedToolchain(CppBotArtifact.Target, toolchain)))
            throw new InvalidDataException($"Ranked C++ artifacts must come from the same pinned {CppBotArtifact.Target} toolchain");
        string? videoBotName = options.Video is { View: "own" } ownVideo
            ? RoundVideo.ResolveBot(ownVideo.Bot ?? options.TraceBot, scripts) : null;
        manifest["videoBot"] = videoBotName;
        var hashes = new Dictionary<int, object>();
        var skirmishProofs = new Dictionary<int, object>();
        string manifestPath = Path.Combine(output, "manifest.json");
        UpdateManifest(first: true);
        var scores = scripts.Keys.ToDictionary(name => name, name => new Score { Bot = name });
        foreach (string nativeBot in plan.Rounds.SelectMany(r => r.Bots.Take(r.CompetitorSeats(plan.Settings))).Where(Round.IsNativeBot).Distinct(StringComparer.Ordinal))
            scores.TryAdd(nativeBot, new Score { Bot = nativeBot });
        if (plan.Settings.Skirmish)
            scores.TryAdd(Round.NativeBotForDifficulty(plan.Settings.NativeAiDifficulty),
                new Score { Bot = Round.NativeBotForDifficulty(plan.Settings.NativeAiDifficulty) });
        var defense = plan.Settings.Defense;
        var table = defense is not null && backend is VeraBackend && !ranked ? new Mixed.QualificationTable() : null;
        using var report = new StreamWriter(new FileStream(Path.Combine(output, "results.jsonl"),
            FileMode.CreateNew, FileAccess.Write, FileShare.Read), new UTF8Encoding(false)) { AutoFlush = true };
        Console.WriteLine($"Match output: {output}");
        foreach (var round in plan.Rounds)
        {
            ct.ThrowIfCancellationRequested();
            RoundObservation observed = await RunRoundAsync(plan.Settings, limits, round, scripts, backend, timing, output, ct,
                options.Trace, options.TraceBot);
            Outcome outcome = plan.Settings.UnverifiedObjective
                ? Unverified(observed.Result)
                : observed.Result;
            if (options.MixedPolicy is { } mixed && (observed.TimingFault is not null ||
                observed.StateHash is null || observed.RulesHash != mixed.RulesHash ||
                outcome.Status != "finished" && !(outcome.Status == "timeout" &&
                    outcome.Reason == "maxFrames reached" && observed.GameTimeFrames == mixed.MaxFrames)))
                throw new InvalidDataException($"Mixed round quarantined: {outcome.Status} {outcome.Reason}");
            for (int seat = 0; seat < round.CompetitorSeats(plan.Settings); seat++)
                scores[round.Bots[seat]].Add(outcome, seat);
            if (table is not null)
            {
                if (outcome.Status != "finished" || outcome.Decision is not { } decision ||
                    observed.TimingFault is not null || observed.StateHash is null || outcome.Faults is not null)
                    table = null; // Never publish a partial set.
                else
                    foreach (var group in Enumerable.Range(0, round.CompetitorSeats(plan.Settings)).GroupBy(round.Team))
                        table.Add(round.Id, group.Select(i => round.Bots[i]),
                            group.Key == defense!.Team ? "defender" : "attacker", group.Key,
                            decision.WinningTeam is null ? null : decision.WinningTeam == group.Key);
            }
            string winner = outcome.WinningSeats.Length == 0 ? "-" :
                string.Join("+", outcome.WinningSeats.Select(seat => round.Bots[SeatIndex(seat)]).Distinct());
            string faults = outcome.Faults is null ? "" : " (" + string.Join(", ", outcome.Faults.Select(p => $"{p.Key}: {p.Value}")) + ")";
            Console.WriteLine($"{round.Id}: {round.Matchup()} -> {outcome.Status} ({winner}) - {outcome.Reason}{faults}");
            if (options.Review && !ranked && backend is VeraBackend vera && observed.TimingFault is null)
                await vera.PublishReviewAsync(output, round.Id, observed, ct);
            string? video = options.Video is { } settings ? await MakeVideoAsync(round, outcome, settings) : null;
            report.WriteLine(JsonSerializer.Serialize(new
            {
                round.Id, round.Seed, round.GameId,
                bots = Enumerable.Range(0, round.Bots.Length).ToDictionary(Seat, seat => round.Bots[seat]),
                waypoints = Enumerable.Range(0, round.Bots.Length).ToDictionary(Seat, seat => round.Waypoint(plan.Settings, seat)),
                teams = round.Seats?.Any(s => s.Team is not null) == true
                    ? Enumerable.Range(0, round.Bots.Length).ToDictionary(Seat, seat => round.Team(seat)) : null,
                outcome.Status, outcome.Winner, winners = outcome.Winners, outcome.Reason, outcome.Faults, outcome.Decision,
                ranked = ranked && observed.TimingFault is null, timingMode, observed.StateHash,
                observed.PlatformStalls, observed.TimingFault, observed.BotWorkers, observed.WorkerReasons, observed.PeakCommitBytes,
                observed.Decisions, observed.Frames, observed.SurvivalFrames, observed.EndgameScores, observed.OrdersSent, observed.MovementSeen,
                observed.GameTimeFrames, gameTimeSeconds = (double)observed.GameTimeFrames / limits.EngineFps,
                observed.EconomySeen, observed.TerrainCells, observed.OrdersByKind, observed.SeenBuildingTypes,
                observed.SeenUnitTypes, observed.ProductionSlots, observed.VisibleEnemies, observed.NativeBrutalVerified,
                observed.NativeAiProof, observed.OrdersPerStep, traceFiles = observed.TraceFiles ?? [],
                video,
            }, Program.Json));
            if (observed.RulesHash is not null || observed.MapHash is not null)
                hashes[round.Id] = new { observed.RulesHash, observed.MapHash, observed.EffectiveMode };
            if (round.NativeSeats(plan.Settings) > 0)
                skirmishProofs[round.Id] = new { observed.NativeBrutalVerified, observed.NativeAiProof };
            UpdateManifest(first: false);
        }
        var ranking = scores.Values.OrderByDescending(s => s.Points).ThenByDescending(s => s.Wins)
            .ThenBy(s => s.Forfeits).ThenBy(s => s.Bot, StringComparer.Ordinal).ToArray();
        Assets.WriteJson(Path.Combine(output, "standings.json"), ranking.Select(s => new
        {
            s.Bot, s.Points, s.Wins, s.Draws, s.Losses, s.Forfeits, s.Invalid, s.Timeout, s.Matches,
            ranked, timingMode,
        }));
        if (table is not null && defense is not null)
        {
            var taskPolicy = new { defense, plan.Settings.FixedAi, plan.Settings.Scenario };
            var digest = System.Security.Cryptography.SHA256.HashData(JsonSerializer.SerializeToUtf8Bytes(taskPolicy, Program.Json));
            Assets.WriteJson(Path.Combine(output, "qualification-table.json"),
                table.Report(plan.Settings.GameMode!, defense.MapSha256, defense.RulesHash,
                    (string)manifest["forcedOptionsSha256"]!, defense.Version, Convert.ToHexString(digest).ToLowerInvariant(), "defense"));
        }
        foreach (var score in ranking)
            Console.WriteLine($"{score.Bot}: {score.Points} pts ({score.Wins}/{score.Draws}/{score.Losses}; " +
                              $"invalid={score.Invalid}, timeout={score.Timeout})");
        if (plan.Settings.Skirmish) return scores[Round.NativeBotForDifficulty(plan.Settings.NativeAiDifficulty)].Losses > 0 ? 0 : 2;
        return ranking.All(s => s.Invalid + s.Timeout == s.Matches) ? 2 : 0;

        async Task<string?> MakeVideoAsync(Round round, Outcome outcome, RoundVideo settings)
        {
            string name = $"round-{round.Id}";
            try
            {
                string replay = Path.Combine(output, "replays", name + ".json");
                if (backend is not VeraBackend || !File.Exists(replay))
                    throw new IOException("no completed VERA replay");
                int? seat = null;
                if (settings.View == "own")
                {
                    int? own = videoBotName is null ? null : BotTrace.OwnSeat("own", videoBotName, round, round.BotSeats(plan.Settings), scripts);
                    if (own is null) throw new ArgumentException("no unambiguous public C++ owner in this round; set --video-bot NAME");
                    seat = own + 1;
                }
                string relative = $"videos/{name}.mp4";
                await VideoCommand.RenderAsync(replay, settings.Mode == "auto" ? null : settings.Mode,
                    Path.Combine(output, relative), settings.Encoding, options.Game, seat, outcome, ct);
                return relative;
            }
            catch (OperationCanceledException) when (ct.IsCancellationRequested)
            {
                // Persist the scored round even if Ctrl+C interrupted its optional render.
                Console.Error.WriteLine($"Video for {name} cancelled; round result kept.");
                return null;
            }
            catch (Exception e)
            {
                Console.Error.WriteLine($"Video for {name} skipped; scoring continues: {e.Message}");
                return null;
            }
        }

        void UpdateManifest(bool first)
        {
            manifest["bots"] = scripts.ToDictionary(p => p.Key, p =>
            {
                var bot = p.Value;
                var item = new Dictionary<string, string> { ["name"] = bot.DisplayName ?? p.Key, ["kind"] = bot.Spec.Kind };
                if (bot.Version is { } version) item["version"] = version;
                if (bot.Sha256 is { } sha256) item["sha256"] = sha256;
                if (bot.Spec.UsesSandbox)
                    item["workerKind"] = BotLaunch.Resolve(bot.Spec, OperatingSystem.IsWindows(), OperatingSystem.IsLinux()).WorkerKind;
                if (bot.Wasm is { } wasm)
                {
                    item["workerSha256"] = wasm.WorkerHash;
                    item["abi"] = "vera:sim@1.0";
                    if (wasm.Build is { } build)
                    {
                        item["receiptSha256"] = bot.Spec.ReceiptSha256!;
                        item["profile"] = build.Profile;
                        item["sourceSha256"] = build.SourceSha256;
                        item["sdkSha256"] = build.SdkSha256;
                        item["definitionSha256"] = build.DefinitionSha256;
                        item["toolchain"] = build.Toolchain;
                        item["moonSha256"] = build.MoonSha256;
                        item["compilerSha256"] = build.CompilerSha256;
                    }
                }
                if (bot.CppArtifact is { } artifact)
                {
                    item["receiptSha256"] = artifact.ReceiptSha256;
                    if (artifact.Build.SdkSha256 is { } sdk && artifact.Build.DefinitionSha256 is { } definition)
                    {
                        item["sdkSha256"] = sdk;
                        item["definitionSha256"] = definition;
                    }
                    item["sourceSha256"] = artifact.Build.SourceSha256;
                    item["target"] = artifact.Build.Target;
                    item["toolchain"] = artifact.Build.Toolchain;
                }
                return item;
            });
            if (hashes.Count != 0) manifest["roundHashes"] = hashes;
            if (skirmishProofs.Count != 0) manifest["skirmishProofs"] = skirmishProofs;
            string next = first ? manifestPath : manifestPath + ".tmp";
            Assets.WriteJson(next, manifest);
            if (!first) File.Move(next, manifestPath, overwrite: true);
        }
    }

    internal static async Task<RoundObservation> RunRoundAsync(ArenaConfig cfg, MatchLimits limits, Round round,
        Dictionary<string, PreparedBot> scripts, IEngineBackend backend, TimingSettings timing, string output, CancellationToken ct,
        string? traceMode = null, string? traceBot = null)
    {
        int seats = round.BotSeats(cfg);
        var profile = backend is VeraBackend ? PipelineProfile.Start() : null;
        using var trace = OpenTrace();
        using var bots = new RoundBots(cfg, timing, seats, trace, profile);
        RoundObservation observed;
        try
        {
            var fault = await bots.BootAsync(round, scripts, ct);
            if (trace is not null)
                trace.Header(round, scripts[round.Bots[trace.Seat]], bots.ProtocolVersion(trace.Seat), cfg, limits, timing,
                    backend.Engine, backend.EffectiveTiming(timing.Mode), backend.TraceMap,
                    backend is CncnetBackend ? 1 : cfg.MaxOrdersPerStep, backend is VeraBackend ? VeraBackend.TickMs : null,
                    bots.WorkerKind(trace.Seat));
            observed = fault is null ? await backend.RunRoundAsync(cfg, limits, round, bots, output, ct) : Empty(fault);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or InvalidDataException or Win32Exception)
        {
            observed = Empty(new("invalid", null, e.Message));
        }
        int[] stalls = bots.PlatformStalls;
        observed = observed with { PlatformStalls = stalls, BotWorkers = bots.WorkerKinds,
            WorkerReasons = bots.WorkerReasons, PeakCommitBytes = bots.PeakCommitBytes };
        if (bots.HardStallOutcome is { } hard)
            observed = observed with { Result = hard, TimingFault = "hard_platform_stall" };
        else if (stalls.Sum() > timing.MaxPlatformStalls)
            observed = observed with
            {
                Result = new("invalid", null, "Exceeded the round's platform stall allowance"),
                TimingFault = "platform_stall",
            };
        if (trace?.Finish(observed) == true) observed = observed with { TraceFiles = [trace.RelativePath] };
        if (profile is not null)
        {
            profile.BotObservationBytes = bots.ObservationWireBytes;
            profile.Write(output, round.Id, observed.Decisions);
        }
        return observed;

        BotTrace? OpenTrace()
        {
            if (BotTrace.OwnSeat(traceMode ?? cfg.Trace, traceBot ?? cfg.TraceBot, round, seats, scripts) is not { } seat) return null;
            try { return new(output, seat, round, profile, (traceMode ?? cfg.Trace) == "compact"); }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException)
            {
                Console.Error.WriteLine($"Could not open round-{round.Id} bot trace; scoring continues.");
                return null;
            }
        }
    }

    private static RoundObservation Empty(Outcome result) => new RoundMetrics().Wrap(result, 0);

    internal static async Task<Dictionary<string, PreparedBot>> PrepareBotsAsync(MatchPlan plan, CancellationToken ct)
    {
        var prepared = new Dictionary<string, PreparedBot>(StringComparer.Ordinal);
        foreach (var (name, source) in plan.Bots)
        {
            var bot = await PreparedBot.LoadAsync(source, ct);
            prepared.Add(name, bot);
        }
        return prepared;
    }
}
