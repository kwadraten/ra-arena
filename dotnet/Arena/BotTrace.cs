using System.Diagnostics;
using System.Text.Json;
using System.Text.Json.Serialization;

namespace RaArena;

internal sealed class TraceStep(int step, int frame)
{
    internal int Step { get; } = step;
    internal int Frame { get; } = frame;
    internal ReadOnlyMemory<byte>? Observation;
    internal JsonElement? Reply;
    internal string[] Chosen = [];
    internal string? Fault;
    internal string[] Log = [];
    internal bool LogTruncated, Late;
    internal volatile bool Completed;
    internal long? Instructions;
    internal double? WallMs, CpuMs;
    internal double? SerializeMs, TransferMs, ReplyMs, StartupMs;
    internal WorkerPerformance? Performance;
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
    private readonly PipelineProfile? profile;
    private TraceStep? current;
    private bool failed;
    private Action<int?>? header;
    internal string RelativePath { get; }
    internal int Seat { get; }

    internal static int? OwnSeat(string mode, string? name, Round round, int botSeats,
        Dictionary<string, PreparedBot> scripts)
    {
        if (mode != "own") return null;
        int seat = name is null ? 0 : Array.IndexOf(round.Bots, name);
        return seat >= 0 && seat < botSeats && !scripts[round.Bots[seat]].Spec.Redact ? seat : null;
    }

    internal BotTrace(string output, int seat, Round round, PipelineProfile? profile = null)
    {
        Seat = seat;
        this.profile = profile;
        RelativePath = $"trace/round-{round.Id}/{Tournament.Seat(seat)}-{round.Bots[seat]}.jsonl";
        string path = Path.Combine(output, RelativePath);
        Directory.CreateDirectory(Path.GetDirectoryName(path)!);
        file = new(path, FileMode.CreateNew, FileAccess.Write, FileShare.Read, 64 * 1024);
    }

    internal void Header(Round round, PreparedBot bot, int? protocol, ArenaConfig cfg, MatchLimits limits, TimingSettings timing,
        string engine, string effectiveTiming, string map, int maxOrders, int? tickMs, string? luaWorker = null) => header = sdk => Write(w =>
        JsonSerializer.Serialize(w, new
        {
            type = "header", traceVersion = Version, round = round.Id, seat = Tournament.Seat(Seat), engine, map, round.Seed,
            bot = new { name = round.Bots[Seat], bot.DisplayName, bot.Spec.Kind, bot.Sha256, bot.Version },
            botProtocolVersion = protocol, arenaBotProtocolVersion = BotProtocol.Version, engineProtocolVersion = sdk,
            timing, timingMode = effectiveTiming, luaWorker,
            cfg.IntervalFrames, limits.MaxFrames, limits.MatchSeconds, cfg.GameSpeed, tickMs, cfg.WorkerMemoryMb,
            maxOrdersPerStep = protocol == 1 || sdk is < 6 ? 1 : maxOrders,
            replay = engine == "vera20k" ? $"replays/round-{round.Id}.json" : null,
        }, Json));

    internal TraceStep? Begin(int step, int frame, int? sdk = null)
    {
        WriteHeader(sdk);
        Flush();
        // Realtime: an outstanding observation is the only observation in flight.
        // A scheduler step that sends nothing has no observation to record.
        return failed || current is not null ? null : current = new(step, frame);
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
            w.WriteString("type", "step");
            w.WriteNumber("step", row.Step);
            w.WriteNumber("frame", row.Frame);
            w.WritePropertyName("observation");
            // Embed the actual bot wire bytes, excluding only the JSONL delimiter.
            w.WriteRawValue(observation.Span[..^1], skipInputValidation: true);
            w.WriteNumber("observationBytes", observation.Length - 1);
            if (row.View is { } view)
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
            JsonSerializer.Serialize(w, row.Orders, Json);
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
                if (row.TransferMs is { } transfer) w.WriteNumber("transferMs", transfer);
                if (row.ReplyMs is { } replyMs) w.WriteNumber("replyMs", replyMs);
                if (row.StartupMs is { } startup) w.WriteNumber("startupMs", startup);
                if (row.Performance is { } perf)
                {
                    w.WriteNumber("jsonMs", perf.JsonMs);
                    w.WriteNumber("materializeMs", perf.MaterializeMs);
                    w.WriteNumber("luaMs", perf.LuaMs);
                    w.WriteNumber("gcPauseMs", perf.GcPauseMs);
                    w.WriteNumber("gen0", perf.Gen0);
                    w.WriteNumber("gen1", perf.Gen1);
                    w.WriteNumber("gen2", perf.Gen2);
                    w.WriteNumber("jitMs", perf.JitMs);
                    w.WriteNumber("jitMethods", perf.JitMethods);
                    w.WriteNumber("jitIlBytes", perf.JitIlBytes);
                    w.WriteNumber("allocatedBytes", perf.AllocatedBytes);
                    w.WriteNumber("heapBytes", perf.HeapBytes);
                }
                if (row.Instructions is { } instructions) w.WriteNumber("instructions", instructions);
            }
            w.WritePropertyName("log");
            JsonSerializer.Serialize(w, complete ? row.Log : [], Json);
            if (complete && row.LogTruncated) w.WriteBoolean("logTruncated", true);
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
            outcome = observed.Result.WinningSeats is { Length: > 0 } winners
                ? (winners.Contains(Tournament.Seat(Seat)) ? "win" : "loss") :
                observed.Result.Status == "finished" ? "draw" : observed.Result.Status,
            frame = observed.Frames[Seat], observed.Decisions,
            platformStalls = observed.PlatformStalls?[Seat], observed.TimingFault,
        }, Json));
        long started = profile is null ? 0 : Stopwatch.GetTimestamp();
        try { file.Flush(); }
        catch (IOException) { Disable(); }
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
        catch (IOException) { Disable(); }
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
        catch (IOException) { Disable(); }
    }
}
