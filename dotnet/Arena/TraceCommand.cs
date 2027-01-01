using System.Text.Json;

namespace RaArena;

internal static partial class TraceCommand
{
    private static readonly JsonSerializerOptions Pretty = new(BotTrace.Json) { WriteIndented = true };

    internal static async Task<int> RunAsync(string[] args, TextWriter output, CancellationToken ct)
    {
        if (args.Length < 2) throw new ArgumentException("Usage: trace summary|show|query|rerun|frame|export FILE [options]");
        string path = Path.GetFullPath(args[1]);
        var opts = new Options(args[2..]);
        switch (args[0])
        {
            case "summary":
                bool json = opts.Flag("json");
                opts.CheckUnused();
                var summaries = Files(path).Select(Summarize).ToArray();
                if (json) Print(output, summaries);
                else foreach (var summary in summaries)
                {
                    output.WriteLine($"{summary.Bot} ({summary.Seat}), round {summary.Round}: {summary.Steps} observed steps — " +
                        (summary.Result is { } result ? $"{Text(result, "status")}, winner={Text(result, "winner") ?? "-"}" : "no result"));
                    foreach (var (name, series) in summary.Economy)
                        output.WriteLine($"  {name} min/mean/max: {series.Min:G}/{series.Mean:F1}/{series.Max:G} (n={series.Samples})");
                    foreach (var (kind, orders) in summary.Orders)
                        output.WriteLine($"  {kind}: {orders.Total}, admitted={orders.AdmittedRate:P1}, rejected={orders.RejectedRate:P1} " +
                            $"(executed/invalidated/unknown={orders.Executed}/{orders.Invalidated}/{orders.Unknown})");
                    output.WriteLine("  Reasons: " + JsonSerializer.Serialize(summary.Reasons, BotTrace.Json));
                    foreach (var (name, t) in summary.Timing)
                        output.WriteLine($"  {name} p50/p95/p99: {t.P50:F2}/{t.P95:F2}/{t.P99:F2} (n={t.Samples})");
                    output.WriteLine($"  Error log lines: {summary.LogErrors}; decision faults: {summary.Faults}");
                }
                break;
            case "show":
                int step = Number(opts.Required("step"), "step");
                int context = Number(opts.Optional("context") ?? "0", "context");
                bool full = opts.Flag("full") | opts.Flag("json");
                opts.CheckUnused();
                bool found = false;
                foreach (var row in Observations(path, full))
                {
                    int n = Int(row, "step");
                    if (n < (long)step - context) continue;
                    if (n > (long)step + context) break;
                    found |= n == step;
                    if (full) Print(output, row);
                    else
                    {
                        var obs = Optional(row, "observation") ?? row;
                        Print(output, new
                        {
                            step = n, frame = Int(row, "frame"), economy = Optional(obs, "economy"),
                            units = Count(obs, "units"), buildings = Count(obs, "buildings"), enemies = Count(obs, "enemies"),
                            visibleTerrainCells = Count(obs, "terrain"), offered = Count(obs, "actions"),
                            reply = row.GetProperty("reply"), outcomes = row.GetProperty("outcomes"), log = row.GetProperty("log"),
                            fault = Text(row, "fault"), wallMs = Optional(row, "wallMs"), cpuMs = Optional(row, "cpuMs"),
                            late = Optional(row, "late"), incomplete = Optional(row, "incomplete"),
                        });
                    }
                }
                if (!found) throw new ArgumentException($"Step {step} has no recorded observation");
                break;
            case "export":
                Export(path, opts, ct);
                break;
            case "query":
                Query(path, opts, output);
                break;
            case "rerun":
                return await RerunAsync(path, opts, output, ct);
            case "frame":
                Frame(path, opts, output);
                break;
            default: throw new ArgumentException($"Unknown trace command: {args[0]}");
        }
        return 0;
    }

    // Publish only after every requested step and the replay tail have verified.
    private static void Export(string path, Options opts, CancellationToken ct)
    {
        string destination = Path.GetFullPath(opts.Required("out"));
        int from = Number(opts.Optional("from") ?? "0", "from");
        int to = Number(opts.Optional("to") ?? "2147483647", "to");
        opts.CheckUnused();
        if (from > to || File.Exists(destination)) throw new ArgumentException("Expected --from <= --to and a new output file");
        string pending = destination + "." + Guid.NewGuid().ToString("N") + ".tmp";
        try
        {
            using (var stream = new FileStream(pending, FileMode.CreateNew, FileAccess.Write, FileShare.None))
            {
                foreach (var row in Observations(path, true))
                {
                    ct.ThrowIfCancellationRequested();
                    int i = Int(row, "step");
                    if (i < from || i > to) continue;
                    JsonSerializer.Serialize(stream, row.GetProperty("observation"), BotTrace.Json);
                    stream.WriteByte(10);
                }
            }
            File.Move(pending, destination);
        }
        finally { File.Delete(pending); }
    }

    private static void Query(string path, Options opts, TextWriter output)
    {
        string? kind = opts.Optional("kind"), type = opts.Optional("type");
        int from = Number(opts.Optional("from") ?? "0", "from"), to = Number(opts.Optional("to") ?? "2147483647", "to");
        bool offered = opts.Flag("offered"), chosen = opts.Flag("chosen"), rejected = opts.Flag("rejected");
        opts.CheckUnused();
        if ((offered ? 1 : 0) + (chosen ? 1 : 0) + (rejected ? 1 : 0) > 1 || from > to)
            throw new ArgumentException("Choose one of --offered, --chosen, --rejected and use --from <= --to");
        var types = new SortedSet<string>(StringComparer.Ordinal);
        int matches = 0;
        foreach (var row in Observations(path, !chosen && !rejected))
        {
            int n = Int(row, "step");
            if (n < from) continue;
            if (n > to) break;
            var orders = row.GetProperty("outcomes");
            var candidates = offered || !chosen && !rejected ? row.GetProperty("observation").GetProperty("actions") : orders;
            var hits = candidates.EnumerateArray().Where(a =>
                (!rejected || Text(a, "status") is "rejected" or "invalidated") &&
                (kind is null || Text(a, "kind") == kind) && (type is null || Text(a, "type") == type)).ToArray();
            if (hits.Length == 0) continue;
            matches++;
            foreach (var hit in hits) if (Text(hit, "type") is { } code) types.Add(code);
            output.WriteLine(JsonSerializer.Serialize(new { step = n, frame = Int(row, "frame"), matches = hits }, BotTrace.Json));
        }
        output.WriteLine($"Matching steps: {matches}; types: {(types.Count == 0 ? "-" : string.Join(", ", types))}");
    }

    private static async Task<int> RerunAsync(string path, Options opts, TextWriter output, CancellationToken ct)
    {
        string source = opts.Required("bot");
        bool diff = opts.Flag("diff"), allowExe = opts.Flag("allow-exe-bots");
        bool allowUnsandboxedCpp = opts.Flag("allow-unsandboxed-cpp");
        opts.CheckUnused();
        var spec = BotSpec.FromArgument(source);
        spec.Validate();
        if (spec.Kind == "exe" && !allowExe) throw new ArgumentException("Rerun of a trusted executable requires --allow-exe-bots");
        if (allowUnsandboxedCpp && (!OperatingSystem.IsLinux() || !spec.Cpp))
            throw new ArgumentException("--allow-unsandboxed-cpp is for trusted Linux C++ development only");
        if (spec.Cpp && !OperatingSystem.IsWindows() && !OperatingSystem.IsLinux())
            throw new ArgumentException("C++ bot isolation requires Linux x64 (cgroups v2) or Windows x64 (AppContainer+Job).");
        spec = spec with { Path = Path.GetFullPath(spec.Path), AllowUnsandboxedCpp = allowUnsandboxedCpp };
        var header = Header(path);
        var timing = header.GetProperty("timing").Deserialize<TimingSettings>(Program.Json) ?? throw new InvalidDataException("Missing trace timing");
        int memory = Int(header, "workerMemoryMb");
        if (memory is < 96 or > 512 || timing.BotWallMs is < 1 or > 30000 || timing.BotCpuMs is < 1 or > TimingSettings.MaxStepMs ||
            timing.BotCpuPeakMs is { } peak && (peak <= timing.BotCpuMs || peak > TimingSettings.MaxStepMs || timing.BotCpuBankSeconds is null) ||
            timing.BotFirstWallMs < 0 || timing.FirstWallMs < timing.BotWallMs || timing.FirstWallMs > 60000 ||
            timing.BotHardWallMs < 0 || timing.HardWallMs <= timing.FirstWallMs || timing.HardWallMs > 120000 ||
            timing.BotCpuBankSeconds is <= 0 or > 3600)
            throw new InvalidDataException("Invalid trace timing or worker memory settings");
        var bot = await PreparedBot.LoadAsync(spec, ct);
        using var worker = await BotSession.StartAsync(bot, memory, ct, timing);
        if (Optional(header, "botProtocolVersion") is { } version && version.GetInt32() != worker.ProtocolVersion)
            throw new ArgumentException("Rerun requires the same bot protocol version to preserve observation bytes");
        int compared = 0, divergence = 0, untested = 0;
        int? first = null;
        bool stopped = false;
        foreach (var row in Observations(path, true))
        {
            ct.ThrowIfCancellationRequested();
            if (stopped) { untested++; continue; }
            int n = Int(row, "step");
            string? expectedFault = Text(row, "fault"), fault = null;
            var reply = row.GetProperty("reply");
            bool comparable = reply.ValueKind != JsonValueKind.Null || expectedFault is not null;
            string[] expected = DecisionIds(reply), actual = [];
            var obs = row.GetProperty("observation");
            var view = obs.Deserialize<BotView>(Program.Json);
            if (view is null || view.Actions is null || view.Units is null || view.Buildings is null || view.Enemies is null ||
                view.NeutralBuildings is null || view.MaxOrdersPerStep is < 1 or > 128 || view.Tick != n ||
                view.Frame != Int(row, "frame"))
                throw new InvalidDataException($"Invalid observation in trace step {n}");
            try { actual = await worker.RerunAsync(obs.GetRawText(), view, timing, ct, Text(row, "format")); }
            catch (BotFault e) { fault = e.Category; stopped = true; }
            if (!comparable && fault is null) { untested++; continue; }
            compared++;
            if (expectedFault == fault && (fault is not null || actual.SequenceEqual(expected))) continue;
            first ??= n;
            divergence++;
            if (diff) Print(output, new { step = n, expected, actual, expectedFault, fault });
        }
        output.WriteLine($"Compared: {compared}; divergences: {divergence}; first divergence: {first?.ToString() ?? "-"}; not compared: {untested}");
        return divergence != 0 ? 2 : untested != 0 || compared == 0 ? 1 : 0;
    }

    internal static string[] DecisionIds(JsonElement reply) => reply.ValueKind switch
    {
        JsonValueKind.String when reply.GetString() is { } id && id != "wait" => [id],
        JsonValueKind.Array => reply.EnumerateArray().Where(id => id.ValueKind == JsonValueKind.String).Select(id => id.GetString()!).ToArray(),
        _ => [],
    };

    private static void Frame(string path, Options opts, TextWriter output)
    {
        int step = Number(opts.Required("step"), "step");
        opts.CheckUnused();
        var header = Header(path);
        if (Text(header, "engine") != "vera20k") throw new ArgumentException("trace frame is only available for VERA");
        int? found = Steps(path).Where(r => Int(r, "step") == step).Select(r => (int?)Int(r, "frame")).FirstOrDefault();
        int frame = found ?? throw new ArgumentException($"Step {step} has no recorded observation");
        int round = Int(header, "round");
        string replay = Path.GetFullPath(Path.Combine(Path.GetDirectoryName(path)!, "..", "..", "replays", $"round-{round}.json"));
        if (!File.Exists(replay)) throw new ArgumentException($"Completed VERA replay not found: {replay}");
        int seat = VideoDirector.SeatOf(Text(header, "seat")) ?? 1;
        string[] commands = [.. new object[] { new { id = 1, cmd = "seek", frame }, new { id = 2, cmd = "view", player = seat },
            new { id = 3, cmd = "render", format = "png" }, new { id = 4, cmd = "quit" } }.Select(c => JsonSerializer.Serialize(c, BotTrace.Json))];
        output.WriteLine($"Replay frame: {frame} (step {step})");
        if (OperatingSystem.IsWindows())
            output.WriteLine($"{string.Join(", ", commands.Select(Quote))} | .\\target\\fast\\ra-arena-viewer.exe --arena-control stdin --offscreen --arena-replay {Quote(replay)} --ra2-dir \"$env:RA2_DIR\"");
        else
            output.WriteLine($"printf '%s\\n' {string.Join(" ", commands.Select(Quote))} | ./target/fast/ra-arena-viewer --arena-control stdin --offscreen --arena-replay {Quote(replay)} --ra2-dir \"$RA2_DIR\"");

        static string Quote(string value) => "'" + value.Replace("'", OperatingSystem.IsWindows() ? "''" : "'\"'\"'") + "'";
    }

    private static Summary Summarize(string path)
    {
        using var rows = Read(path).GetEnumerator();
        var header = Header(rows, path).Clone();
        var eco = new Dictionary<string, List<double>>();
        var timing = new Dictionary<string, List<double>>();
        var orders = new SortedDictionary<string, OrderStats>(StringComparer.Ordinal);
        var reasons = new SortedDictionary<string, int>(StringComparer.Ordinal);
        int steps = 0, logErrors = 0, faultCount = 0;
        JsonElement? result = null;
        while (rows.MoveNext())
        {
            var row = rows.Current;
            if (Text(row, "type") == "result") { result = row.Clone(); break; }
            if (Text(row, "type") != "step") throw new InvalidDataException("Unexpected trace record type");
            steps++;
            if (Optional(Optional(row, "observation") ?? row, "economy") is { ValueKind: JsonValueKind.Object } economy)
                foreach (var name in new[] { "credits", "powerOutput", "powerDrain" }) Sample(eco, economy, name);
            foreach (var name in new[] { "wallMs", "cpuMs", "serializeMs", "startupMs" }) Sample(timing, row, name);
            if (Text(row, "fault") is { } fault)
            {
                faultCount++;
                if (Count(row, "outcomes") == 0) reasons[fault] = reasons.GetValueOrDefault(fault) + 1;
            }
            logErrors += row.GetProperty("log").EnumerateArray().Count(l => l.GetString()!.TrimStart().StartsWith("error", StringComparison.OrdinalIgnoreCase));
            foreach (var order in row.GetProperty("outcomes").EnumerateArray())
            {
                string kind = Text(order, "kind") ?? "unknown";
                if (!orders.TryGetValue(kind, out var stats)) orders[kind] = stats = new();
                stats.Add(Text(order, "status"));
                if (Text(order, "reason") is { } reason) reasons[reason] = reasons.GetValueOrDefault(reason) + 1;
            }
        }
        return new(path, Text(header.GetProperty("bot"), "name"), Text(header, "seat"), Int(header, "round"), steps, result,
            eco.ToDictionary(p => p.Key, p => new Series(p.Value.Count, p.Value[0], p.Value[^1], p.Value.Min(), p.Value.Average(), p.Value.Max())),
            orders, reasons, timing.ToDictionary(p => p.Key, p => Percentiles.From(p.Value)), logErrors, faultCount);

        static void Sample(Dictionary<string, List<double>> series, JsonElement row, string name)
        {
            if (Optional(row, name) is not { ValueKind: JsonValueKind.Number } sample) return;
            if (!series.TryGetValue(name, out var values)) series[name] = values = [];
            values.Add(sample.GetDouble());
        }
    }

    private sealed record Summary(string File, string? Bot, string? Seat, int Round, int Steps, JsonElement? Result,
        Dictionary<string, Series> Economy, SortedDictionary<string, OrderStats> Orders, SortedDictionary<string, int> Reasons,
        Dictionary<string, Percentiles> Timing, int LogErrors, int Faults);

    private sealed record Series(int Samples, double First, double Last, double Min, double Mean, double Max);
    private sealed record Percentiles(int Samples, double P50, double P95, double P99)
    {
        internal static Percentiles From(List<double> values)
        {
            values.Sort();
            return new(values.Count, At(.5), At(.95), At(.99));
            double At(double p) => values[(int)Math.Ceiling(values.Count * p) - 1];
        }
    }

    private sealed class OrderStats
    {
        public int Admitted { get; private set; }
        public int Executed { get; private set; }
        public int Rejected { get; private set; }
        public int Invalidated { get; private set; }
        public int Unknown { get; private set; }
        public int Total => Admitted + Executed + Rejected + Invalidated + Unknown;
        public double AdmittedRate => (double)(Admitted + Executed) / Total;
        public double RejectedRate => (double)(Rejected + Invalidated) / Total;
        internal void Add(string? status)
        {
            switch (status)
            {
                case "admitted": Admitted++; break;
                case "executed": Executed++; break;
                case "rejected": Rejected++; break;
                case "invalidated": Invalidated++; break;
                default: Unknown++; break;
            }
        }
    }

    private static string[] Files(string path)
    {
        if (!Directory.Exists(path)) return [path];
        string trace = Path.Combine(path, "trace");
        if (Directory.Exists(trace)) path = trace;
        var files = Directory.EnumerateFiles(path, "p?-*.jsonl", SearchOption.AllDirectories).Order(StringComparer.Ordinal).ToArray();
        if (files.Length == 0) throw new ArgumentException($"No trace files under {path}");
        return files;
    }

    private static IEnumerable<JsonElement> Read(string path)
    {
        using var file = File.OpenRead(path);
        var reader = new BotPipe(file);
        while (reader.LineAsync(BotProtocol.ObservationBytes + 128 * 1024, CancellationToken.None).GetAwaiter().GetResult() is { } line)
        {
            using var document = JsonDocument.Parse(line);
            if (document.RootElement.ValueKind != JsonValueKind.Object) throw new InvalidDataException("Trace records must be JSON objects");
            yield return document.RootElement;
        }
    }

    private static IEnumerable<JsonElement> Steps(string path)
    {
        using var rows = Read(path).GetEnumerator();
        Header(rows, path);
        while (rows.MoveNext())
        {
            var row = rows.Current;
            if (Text(row, "type") == "result") yield break;
            if (Text(row, "type") != "step") throw new InvalidDataException("Unexpected trace record type");
            yield return row;
        }
    }

    private static JsonElement Header(string path)
    {
        using var rows = Read(path).GetEnumerator();
        return Header(rows, path).Clone();
    }

    private static JsonElement Header(IEnumerator<JsonElement> rows, string path) =>
        rows.MoveNext() && Text(rows.Current, "type") == "header" && Optional(rows.Current, "traceVersion")?.GetInt32() is BotTrace.Version or 2
            ? rows.Current : throw new InvalidDataException($"Missing or unsupported trace header: {path}");

    private static JsonElement? Optional(JsonElement row, string name) => row.TryGetProperty(name, out var value) ? value : null;
    private static string? Text(JsonElement row, string name) => Optional(row, name)?.GetString();
    private static int Int(JsonElement row, string name) => row.GetProperty(name).GetInt32();
    private static int Count(JsonElement row, string name)
    {
        if (Optional(row, "counts") is {} counts)
        {
            int index = name switch { "units" => 0, "buildings" => 1, "enemies" => 2,
                                      "terrain" => 3, "actions" => 4, _ => -1 };
            if (index >= 0) return counts[index].GetInt32();
        }
        var value = Optional(row, name) ?? Optional(row, name switch { "terrain" => "terrainCells", "enemies" => "contacts", _ => name });
        return value?.ValueKind == JsonValueKind.Number ? value.Value.GetInt32() : value?.GetArrayLength() ?? 0;
    }
    private static int Number(string raw, string name) => int.TryParse(raw, out int result) && result >= 0 ? result :
        throw new ArgumentException($"--{name} must be a nonnegative integer");
    private static void Print(TextWriter output, object value) => output.WriteLine(JsonSerializer.Serialize(value, Pretty));
}
