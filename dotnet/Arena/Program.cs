using System.Globalization;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;

namespace RaArena;

internal static class Program
{
    internal static readonly JsonSerializerOptions Json = new(JsonSerializerDefaults.Web)
    {
        PropertyNameCaseInsensitive = false,
        UnmappedMemberHandling = JsonUnmappedMemberHandling.Disallow,
    };

    public static async Task<int> Main(string[] args)
    {
        Console.InputEncoding = new UTF8Encoding(false, true);
        Console.OutputEncoding = new UTF8Encoding(false);
        CultureInfo.CurrentCulture = CultureInfo.InvariantCulture;
        try
        {
            if (args.Length == 0 || args[0] is "--help" or "help")
            {
                PrintHelp();
                return 0;
            }
            if (args is ["self-test"])
            {
                await SelfTest.RunAsync();
                return 0;
            }
            if (args is ["self-test-video"])
            {
                VideoSelfTest.Run();
                await FrameSelfTest.RunAsync();
                Console.WriteLine("Video self-test passed.");
                return 0;
            }
            if (args is ["--self-test-vera-host", var fixture])
                return await SelfTest.FakeVeraHostAsync(fixture);
            if (args is ["--self-test-bot", ..])
                return SelfTestBot.Run(args[1..]);
            if (args[0] == "trace")
            {
                using var cancel = new CancellationTokenSource();
                ConsoleCancelEventHandler onCancel = (_, ev) => { ev.Cancel = true; cancel.Cancel(); };
                Console.CancelKeyPress += onCancel;
                try { return await TraceCommand.RunAsync(args[1..], Console.Out, cancel.Token); }
                finally { Console.CancelKeyPress -= onCancel; }
            }
            var opts = new Options(args[0] == "render-frames" ? FrameCommand.Normalize(args[1..]) : args[1..]);
            switch (args[0])
            {
                case "catalog":
                {
                    var catalog = LobbyCatalog.Read(opts.Required("ini"));
                    string? entry = opts.Optional("entry");
                    opts.CheckUnused();
                    Console.WriteLine(JsonSerializer.Serialize(entry is null ? catalog :
                        (catalog with { Maps = [catalog.Find(entry)] }), Json));
                    return 0;
                }
                case "review":
                    ReviewCommand.Run(opts);
                    return 0;
                case "render-frames":
                case "video":
                {
                    using var cancel = new CancellationTokenSource();
                    ConsoleCancelEventHandler onCancel = (_, ev) => { ev.Cancel = true; cancel.Cancel(); };
                    Console.CancelKeyPress += onCancel;
                    try
                    {
                        if (args[0] == "render-frames") await FrameCommand.RunAsync(opts, cancel.Token);
                        else await VideoCommand.RunAsync(opts, cancel.Token);
                        return 0;
                    }
                    finally { Console.CancelKeyPress -= onCancel; }
                }
                case "run":
                {
                    string config = opts.Required("config");
                    bool allowExe = opts.Flag("allow-exe-bots");
                    bool allowUnsandboxedCpp = opts.Flag("allow-unsandboxed-cpp");
                    var plan = MatchPlan.Load(config, opts.Optional("round"), allowExe, allowUnsandboxedCpp);
                    if (opts.Flag("allow-surrender"))
                        plan = plan with { Settings = plan.Settings with { AllowSurrender = true } };
                    var run = RunOptions.Parse(opts, plan.Settings);
                    run.ValidateCppRun(plan, allowExe, allowUnsandboxedCpp);
                    plan = plan with { Settings = run.MapDefaults(plan.Settings) with { MixedRules = run.MixedPolicy?.RulesHash } };
                    using var backend = run.CreateBackend(plan.Settings, RunOptions.ProjectRoot(), config);
                    if (plan.Settings.Multi)
                    {
                        if (backend is not VeraBackend vera)
                            throw new ArgumentException("Multi-seat matches (lineup/players) require --engine vera");
                        plan = plan.ResolveSeats(await vera.MapSeatsAsync(CancellationToken.None));
                    }
                    using var cancel = new CancellationTokenSource();
                    ConsoleCancelEventHandler onCancel = (_, ev) =>
                    {
                        ev.Cancel = true;
                        cancel.Cancel();
                    };
                    Console.CancelKeyPress += onCancel;
                    try
                    {
                        return await Tournament.RunAsync(plan, run, backend, cancel.Token);
                    }
                    finally
                    {
                        Console.CancelKeyPress -= onCancel;
                    }
                }
                case "self-test-cpp-sandbox":
                {
                    if (!OperatingSystem.IsWindows() && !OperatingSystem.IsLinux())
                        throw new PlatformNotSupportedException("C++ sandbox self-test requires Linux x64 or Windows x64");
                    string sandboxProbe = Path.GetFullPath(opts.Required("fixture"));
                    opts.CheckUnused();
                    try
                    {
                        if (OperatingSystem.IsLinux())
                            await LinuxCppSandboxTest.RunAsync(sandboxProbe);
                        else if (OperatingSystem.IsWindows())
                            await WindowsCppSandboxTest.RunAsync(sandboxProbe);
                    }
                    catch (Exception e)
                    {
                        Console.Error.WriteLine(e); // organizer-only synthetic fixture diagnostics
                        return 1;
                    }
                    return 0;
                }
                case "upstream":
                {
                    string target = Path.GetFullPath(opts.Required("out"));
                    string? archives = opts.Optional("archives");
                    opts.CheckUnused();
                    await Upstream.ProvisionAsync(target, archives);
                    Console.WriteLine(target);
                    return 0;
                }
                case "stage":
                {
                    string? game = opts.Optional("game");
                    string upstream = opts.PathOr("upstream", Path.Combine("runtime", "upstream"));
                    string target = Path.GetFullPath(opts.Required("out"));
                    opts.CheckUnused();
                    Assets.Stage(GameDir.Resolve(game), upstream, target);
                    Console.WriteLine(Assets.RuntimeHash(target));
                    return 0;
                }
                case "duel-map":
                {
                    string sourceMap = opts.PathOr("source", Path.Combine("runtime", "reference-map.dat"));
                    string target = Path.GetFullPath(opts.Required("out"));
                    var start = MapInput.Point(opts.Optional("p1") ?? "95,105");
                    var other = MapInput.Point(opts.Optional("p2") ?? "91,108");
                    opts.CheckUnused();
                    MapInput.Derive(sourceMap, target, start, other);
                    Console.WriteLine(target);
                    return 0;
                }
                default:
                    throw new ArgumentException($"Unknown command: {args[0]}");
            }
        }
        catch (OperationCanceledException)
        {
            Console.Error.WriteLine("Arena stopped.");
            return 130;
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or
                                   ArgumentException or InvalidOperationException or JsonException or
                                   InvalidDataException or TimeoutException or System.ComponentModel.Win32Exception or
                                    PlatformNotSupportedException or BotFault or KeyNotFoundException or FormatException)
        {
            Console.Error.WriteLine($"Arena: {ex.Message}");
            return 1;
        }
    }

    private static void PrintHelp() => Console.WriteLine("""
        RA Arena (.NET / C++)
          catalog --ini MPMaps.ini [--entry SECTION]
          run --out DIR [--engine vera|cncnet] [--mode headless|spectate] [--round N] --config FILE
                        [--map ice|hail-mary|egypt|dune|b2|plot|plot-ore|NAME_OR_FILE] [--timing lockstep|realtime] [--allow-exe-bots] [--allow-surrender]
                        [--ranked-cpp | --allow-unsandboxed-cpp | --mixed-policy FILE [--ranked-mixed QUALIFICATION]]
                        [--bot-cpu-ms N] [--bot-cpu-bank SECONDS] [--bot-wall-ms N] [--no-cpu-limit]
                        [--bot-first-wall-ms N] [--bot-hard-wall-ms N] [--max-platform-stalls N]
                        [--trace own|compact|none] [--trace-bot NAME]
                        [--review] [--video auto|none|DIRECTOR] [--video-view observer|own] [--video-bot NAME]
              vera (default): [--game DIR] [--vera-host FILE] [--vera-viewer FILE]
              cncnet (Windows): [--runtime DIR] [--bridge FILE] [--vera-host FILE for retail map aliases]
          upstream --out DIR [--archives DIR]
          stage --out DIR [--game DIR] [--upstream DIR]
          duel-map --out FILE [--source FILE] [--p1 X,Y] [--p2 X,Y]
          trace summary FILE_OR_DIR [--json]
          trace show FILE --step N [--context K] [--full]
          trace query FILE [--kind K] [--type T] [--from N] [--to N] [--offered|--chosen|--rejected]
          trace rerun FILE --bot PATH_OR_SPEC [--diff] [--allow-exe-bots | --allow-unsandboxed-cpp]
          trace frame FILE --step N
          trace export FILE --out FILE [--from N] [--to N]
          review [--run DIR] --round N [--player pN]
                 ((--time MM:SS|end | --frame N) [--area X1,Y1,X2,Y2] [--category KIND]
                  | --events [--from MM:SS] [--to MM:SS] [--area X1,Y1,X2,Y2] [--category KIND] [--offset N] [--limit N]
                  | --orders --from MM:SS [--to MM:SS] [--kind KIND] [--offset N] [--limit N]
                  | --stats | --charts)
          render-frames --replay FILE --frame N [N ...] --out NEW_DIR
                        [--cell X Y] [--zoom 0.5..4] [--viewer FILE] [--game DIR]
          video --replay FILE (--auto | --director FILE) --out FILE.mp4 [--lock-seat 1|2]
                [--resolution 1280x720] [--fps 30] [--crf 20] [--audio none] [--raw-hash]
                [--game DIR] [--viewer FILE] [--ffmpeg FILE]
          self-test | self-test-video
          self-test-cpp-sandbox --fixture TRUSTED_NATIVE_PROBE_EXE
        Run these commands from the ra-arena project root.
        Retail YR game directory precedence: --game DIR, RA_ARENA_GAME_DIR, RA2_DIR,
        then gameDir in arena.local.json at the project root.
        """);
}

internal sealed class Options
{
    private readonly Dictionary<string, string> _values = new(StringComparer.Ordinal);
    private readonly HashSet<string> _flags = new(StringComparer.Ordinal);

    public Options(string[] args)
    {
        for (int i = 0; i < args.Length;)
        {
            if (args[i] is "--allow-surrender" or "--review" or "--events" or "--orders" or "--stats" or "--charts" or "--no-cpu-limit" or "--allow-exe-bots" or "--allow-unsandboxed-cpp" or "--ranked-cpp" or "--json" or "--full" or
                "--offered" or "--chosen" or "--rejected" or "--diff" or "--auto" or "--raw-hash")
            {
                if (!_flags.Add(args[i][2..])) throw new ArgumentException($"Repeated option: {args[i]}");
                i++;
                continue;
            }
            if (i + 1 >= args.Length || !args[i].StartsWith("--", StringComparison.Ordinal) ||
                args[i + 1].StartsWith("--", StringComparison.Ordinal) ||
                !_values.TryAdd(args[i][2..], args[i + 1]))
                throw new ArgumentException($"Invalid or repeated option: {args[i]}");
            i += 2;
        }
    }

    public string? Optional(string key) => _values.Remove(key, out var value) ? value : null;
    public bool Flag(string key) => _flags.Remove(key);
    public string Required(string key) =>
        Optional(key) ?? throw new ArgumentException($"--{key} is required");
    public string PathOr(string key, string fallback) => Path.GetFullPath(Optional(key) ?? fallback);
    public void CheckUnused()
    {
        if (_values.Count > 0)
            throw new ArgumentException($"Unknown option: --{_values.Keys.First()}");
        if (_flags.Count > 0)
            throw new ArgumentException($"Unknown option: --{_flags.First()}");
    }
}
