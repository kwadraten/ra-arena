using System.Diagnostics;
using System.Text.Json;
using System.Text.Json.Serialization;

namespace RaArena;

internal sealed class TraceStep(int step, int frame)
{
    internal int Step { get; } = step;
    internal int Frame { get; } = frame;
    internal ReadOnlyMemory<byte>? Observation;
    internal bool Compact;
    internal string? Format;
    internal int ObservationParts;
    internal JsonElement? Reply;
    internal string[] Chosen = [];
    internal OrderResult[] Validation = [];
    internal string? Fault;
    internal string[] Log = [];
    internal bool Late;
    internal volatile bool Completed;
    internal double? WallMs, CpuMs;
    internal double? SerializeMs, StartupMs;
    internal ulong? CpuCycles;
    internal string? TimingEvent;
    internal TraceOrder[] Orders = [];
    internal BotView? View;
    internal bool Submitted, Resolved;

    internal void Describe(IEnumerable<string> ids)
    {
        if (View is not { } view) return;
        Orders = ids.Select(id =>
        {
            var action = view.Actions.FirstOrDefault(a => a.Id == id) ?? NativeView.ResolveRequest(view, id);
            return new TraceOrder(id, action?.Kind, action?.Type);
        }).ToArray();
    }

    internal TraceOrder[] WithRefusals()
    {
        if (!Validation.Any(r => r.Status == "refused")) return Orders;
        var original = Reply is { ValueKind: JsonValueKind.Array } array
            ? array.EnumerateArray().Take(Validation.Length).ToArray() : [Reply ?? default];
        int submitted = 0;
        return Validation.Select(r =>
        {
            if (r.Status != "refused" && submitted < Orders.Length) return Orders[submitted++];
            string id = r.Index < original.Length && original[r.Index].ValueKind == JsonValueKind.String
                ? original[r.Index].GetString()! : "";
            return new TraceOrder(id, null, null, "rejected", r.Reason);
        }).ToArray();
    }

    internal void Resolve(string status, string? reason) => Resolve(Enumerable.Repeat((status, reason), Orders.Length));

    internal void Resolve(IEnumerable<(string Status, string? Reason)> outcomes)
    {
        Orders = Orders.Zip(outcomes, (order, result) => order with { Status = result.Status, Reason = result.Reason }).ToArray();
        Resolved = true;
    }
}

internal sealed record TraceOrder(string Id, string? Kind, string? Type, string? Status = null, string? Reason = null);

internal sealed class BotTrace : IDisposable
{
    internal const int Version = 1;
    internal static readonly JsonSerializerOptions Json = new(Program.Json)
    {
        DefaultIgnoreCondition = JsonIgnoreCondition.WhenWritingNull,
    };
    private readonly FileStream file;
    private readonly bool compact;
    private readonly string replayPath, roomPath;
    internal static string Digest(string path)
    {
        using var input = File.OpenRead(path);
        return Convert.ToHexString(System.Security.Cryptography.SHA256.HashData(input));
    }
    private readonly PipelineProfile? profile;
    private TraceStep? current;
    private bool failed;
    private int sentSteps;
    private Action<int?>? header;
    internal string RelativePath { get; }
    internal int Seat { get; }

    internal static int? OwnSeat(string mode, string? name, Round round, int botSeats,
        Dictionary<string, PreparedBot> scripts)
    {
        if (mode is not ("own" or "compact")) return null;
        int seat = name is null ? 0 : Array.IndexOf(round.Bots, name);
        return seat >= 0 && seat < botSeats && !scripts[round.Bots[seat]].Spec.Redact ? seat : null;
    }

    internal BotTrace(string output, int seat, Round round, PipelineProfile? profile = null, bool compact = false)
    {
        Seat = seat;
        this.compact = compact;
        roomPath = Path.Combine(output, "engine", $"round-{round.Id}.json");
        replayPath = Path.Combine(output, "replays", $"round-{round.Id}.json");
        this.profile = profile;
        RelativePath = $"trace/round-{round.Id}/{Tournament.Seat(seat)}-{round.Bots[seat]}.jsonl";
        string path = Path.Combine(output, RelativePath);
        Directory.CreateDirectory(Path.GetDirectoryName(path)!);
        file = new(path, FileMode.CreateNew, FileAccess.Write, FileShare.Read, 64 * 1024);
    }

    internal void Header(Round round, PreparedBot bot, int? protocol, ArenaConfig cfg, MatchLimits limits, TimingSettings timing,
        string engine, string effectiveTiming, string map, int maxOrders, int? tickMs, string? botWorker = null) => header = sdk => Write(w =>
        JsonSerializer.Serialize(w, new
        {
            type = "header", traceVersion = compact ? 2 : Version, projectionVersion = compact ? 1 : (int?)null, rally = compact ? cfg.Rally : null, round = round.Id, seat = Tournament.Seat(Seat), engine, map, round.Seed,
            bot = new { name = round.Bots[Seat], bot.DisplayName, bot.Spec.Kind, bot.Sha256, bot.Version,
                sourceSha256 = bot.CppArtifact?.Build.SourceSha256 },
            botProtocolVersion = protocol, arenaBotProtocolVersion = BotProtocol.Version, engineProtocolVersion = sdk,
            timing, timingMode = effectiveTiming, botWorker,
            cfg.IntervalFrames, limits.MaxFrames, limits.MatchSeconds, cfg.GameSpeed, tickMs, cfg.WorkerMemoryMb,
            maxOrdersPerStep = sdk is < 6 ? 1 : maxOrders,
            replay = engine == "vera20k" ? $"replays/round-{round.Id}.json" : null,
        }, Json));

    internal TraceStep? Begin(int step, int frame, int? sdk = null)
    {
        WriteHeader(sdk);
        Flush();
        // Realtime: an outstanding observation is the only observation in flight.
        // A scheduler step that sends nothing has no observation to record.
        return failed || current is not null ? null : current = new(step, frame) { Compact = compact };
    }

    internal void DiscardUnsent(TraceStep? step)
    {
        if (step is { Observation: null } && ReferenceEquals(current, step)) current = null;
    }

    internal TraceStep? Current => current;

    private void Flush(bool final = false)
    {
        if (current is not { } row) return;
        if (!final && (!row.Completed || row.Submitted && !row.Resolved)) return;
        // VERA has already collected both seat decisions by the time a receipt
        // arrives. An unresolved submitted row stays pending until its receipt.
        current = null;
        if (row.Observation is not { } observation) return;
        bool complete = row.Completed;
        if (complete && row.Late)
        {
            row.Describe(row.Chosen);
            row.Resolve("invalidated", "decision_deadline");
        }
        if (!row.Resolved && row.Orders.Length != 0)
            row.Resolve(row.Submitted ? "unknown" : "invalidated", row.Submitted ? "outcome_unavailable" : "not_submitted");
        Write(w =>
        {
            w.WriteStartObject();
            sentSteps++;
            w.WriteString("type", "step");
            w.WriteNumber("step", row.Step);
            w.WriteNumber("frame", row.Frame);
            if (compact)
            {
                long start = Stopwatch.GetTimestamp();
                var hash = System.Security.Cryptography.SHA256.HashData(observation.Span);
                if (profile != null) profile.HashMs += PipelineProfile.Elapsed(start);
                w.WriteString("sha256", Convert.ToHexString(hash));
                w.WriteString("format", row.Format ?? "json");
                w.WriteNumber("observationBytes", observation.Length);
                if (row.View?.OrderResults is { } results)
                {
                    w.WritePropertyName("orderResults");
                    JsonSerializer.Serialize(w, results, Json);
                }
                if (row.View?.ProductionJobs is { Length: > 0 } jobs)
                {
                    w.WritePropertyName("jobOrigins");
                    JsonSerializer.Serialize(w, jobs.Where(j => j.Tick.HasValue)
                        .ToDictionary(j => j.JobId, j => new[] { j.Tick!.Value, j.Index!.Value }), Json);
                }
                if (row.View?.MatchInfo is { } update)
                {
                    w.WritePropertyName("matchInfo");
                    JsonSerializer.Serialize(w, update, Json);
                }
                w.WritePropertyName("economy");
                JsonSerializer.Serialize(w, row.View?.Economy, Json);
            }
            else
            {
                w.WritePropertyName("observation");
                w.WriteRawValue(observation.Span[..^1], skipInputValidation: true);
                w.WriteNumber("observationBytes", observation.Length - 1);
            }
            if (row.ObservationParts > 0) w.WriteNumber("observationParts", row.ObservationParts);
            if (compact && row.View is { } sample)
            {
                // v2 count order is fixed. Keep this summary usable without a replay.
                w.WriteStartArray("counts");
                w.WriteNumberValue(sample.Units.Length);
                w.WriteNumberValue(sample.Buildings.Length);
                w.WriteNumberValue(sample.Enemies.Length);
                w.WriteNumberValue(sample.Terrain.Length);
                w.WriteNumberValue(sample.Actions.Length);
                w.WriteEndArray();
            }
            else if (row.View is { } view)
            {
                w.WriteNumber("units", view.Units.Length);
                w.WriteNumber("buildings", view.Buildings.Length);
                w.WriteNumber("contacts", view.Enemies.Length);
                w.WriteNumber("terrainCells", view.Terrain.Length);
                w.WriteNumber("actions", view.Actions.Length);
            }
            w.WritePropertyName("reply");
            if (complete && row.Reply is { } reply) reply.WriteTo(w); else w.WriteNullValue();
            w.WritePropertyName("outcomes");
            JsonSerializer.Serialize(w, row.WithRefusals(), Json);
            if (row.Late) w.WriteBoolean("late", true);
            if (!complete) w.WriteBoolean("incomplete", true);
            if (complete)
            {
                if (row.Fault is { } fault) w.WriteString("fault", fault);
                if (row.WallMs is { } wall) w.WriteNumber("wallMs", wall);
                if (row.CpuMs is { } cpu) w.WriteNumber("cpuMs", cpu);
                if (row.CpuCycles is { } cycles) w.WriteNumber("cpuCycles", cycles);
                if (row.TimingEvent is { } timingEvent) w.WriteString("timingEvent", timingEvent);
                if (row.SerializeMs is { } serialize) w.WriteNumber("serializeMs", serialize);
                if (row.StartupMs is { } startup) w.WriteNumber("startupMs", startup);
            }
            w.WritePropertyName("log");
            JsonSerializer.Serialize(w, complete ? row.Log : [], Json);
            w.WriteEndObject();
        });
    }

    internal bool Finish(RoundObservation observed)
    {
        WriteHeader(null);
        Flush(final: true);
        Write(w => JsonSerializer.Serialize(w, new
        {
            type = "result", observed.Result.Status, observed.Result.Winner,
            sentSteps = compact ? sentSteps : (int?)null,
            replaySha256 = compact && File.Exists(replayPath) ? Digest(replayPath) : null,
            roomSha256 = compact && File.Exists(roomPath) ? Digest(roomPath) : null,
            outcome = observed.Result.WinningSeats is { Length: > 0 } winners
                ? (winners.Contains(Tournament.Seat(Seat)) ? "win" : "loss") :
                observed.Result.Status == "finished" ? "draw" : observed.Result.Status,
            frame = observed.Frames[Seat], observed.Decisions,
            platformStalls = observed.PlatformStalls?[Seat], observed.TimingFault,
        }, Json));
        long started = profile is null ? 0 : Stopwatch.GetTimestamp();
        try { file.Flush(); }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { Disable(); }
        finally { if (profile is not null) profile.TraceMs += PipelineProfile.Elapsed(started); }
        Dispose();
        return !failed;
    }

    private void WriteHeader(int? sdk)
    {
        header?.Invoke(sdk);
        header = null;
    }

    private void Write(Action<Utf8JsonWriter> write)
    {
        if (failed) return;
        long started = profile is null ? 0 : Stopwatch.GetTimestamp();
        try
        {
            using var writer = new Utf8JsonWriter(file);
            write(writer);
            writer.Flush();
            file.WriteByte((byte)'\n');
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { Disable(); }
        finally { if (profile is not null) profile.TraceMs += PipelineProfile.Elapsed(started); }
    }

    private void Disable()
    {
        if (!failed) Console.Error.WriteLine($"Could not write {RelativePath}; trace is incomplete.");
        failed = true;
    }

    public void Dispose()
    {
        try { file.Dispose(); }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { Disable(); }
    }
}
