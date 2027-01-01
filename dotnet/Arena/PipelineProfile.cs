using System.Diagnostics;
using System.Text.Json;

namespace RaArena;

internal sealed class PipelineProfile
{
    private readonly long _started = Stopwatch.GetTimestamp();
    internal static PipelineProfile? Start() => Environment.GetEnvironmentVariable("RA_ARENA_PROFILE") == "1" ? new() : null;

    internal double ParseMs, FilterMs, DecideMs, HostReplyMs, TraceMs;
    internal int ParsedViews;
    internal double EncodeMs, HashMs;
    private readonly Dictionary<int, List<int>> _sizes = [];
    private readonly Dictionary<int, List<double>> _decisionCpu = [];
    private readonly Dictionary<string, long> _jsonValueBytes = [];
    private readonly List<object> _clippedSteps = [];
    private long _other, _missing, _admitted, _clipped, _cascade, _cuts;
    private double _maxEncodeMs;
    private readonly TimeSpan _cpuStart = CpuTime();

    private static TimeSpan CpuTime()
    {
        using var process = Process.GetCurrentProcess();
        return process.TotalProcessorTime;
    }

    // Record the actual charge once per decision. Polls during a long
    // decision must not count as additional steps or consume the bank again.
    internal void RecordCpu(int seat, TimeSpan used)
    {
        lock (_sizes)
        {
            if (!_decisionCpu.TryGetValue(seat, out var list)) _decisionCpu.Add(seat, list = []);
            list.Add(used.TotalMilliseconds);
        }
    }

    internal void Receiver(string bits, string events)
    {
        lock (_sizes)
        {
            for (int i = 0; i < bits.Length; i++)
            {
                if (bits[i] != '1') continue;
                _admitted++;
                if (events[i] == '0') _other++;
                if (events[i] == '-') _missing++;
            }
        }
    }

    internal void Record(int seat, ReadOnlySpan<byte> wire, double elapsed, int tick, int cuts)
    {
        lock (_sizes)
        {
            EncodeMs += elapsed;
            if (!_sizes.TryGetValue(seat, out var list)) _sizes.Add(seat, list = []);
            list.Add(wire.Length);
            _maxEncodeMs = Math.Max(_maxEncodeMs, elapsed);
            _cuts += cuts;
            if (cuts > 0)
            {
                _clipped++;
                _clippedSteps.Add(new { seat, tick, cuts, bytes = wire.Length, encodeMs = elapsed });
            }
            if (cuts > 1) _cascade++;
            if (wire.IsEmpty || wire[0] != '{') return;
            var reader = new Utf8JsonReader(wire);
            while (reader.Read())
            {
                if (reader.TokenType != JsonTokenType.PropertyName) continue;
                string key = reader.GetString()!;
                reader.Read();
                long start = reader.TokenStartIndex;
                reader.Skip();
                _jsonValueBytes[key] = _jsonValueBytes.GetValueOrDefault(key) + reader.BytesConsumed - start;
            }
        }
    }

    private static object Distribution(List<int> sizes)
    {
        sizes.Sort();
        int At(double q) => sizes[(int)Math.Ceiling(q * sizes.Count) - 1];
        return new { count = sizes.Count, p50 = At(.5), p95 = At(.95), p99 = At(.99), max = sizes[^1],
            warnings = sizes.Count(n => n >= BotProtocol.ObservationBytes * .8) };
    }
    internal long ViewBytes, BotObservationBytes;

    internal static double Elapsed(long started) => Stopwatch.GetElapsedTime(started).TotalMilliseconds;

    internal void Write(string output, int round, int decisions)
    {
        try
        {
            Assets.WriteJson(Path.Combine(output, $"pipeline-{round}.json"), new
            {
                round, decisions, ParsedViews, ViewBytes, wallMs = Elapsed(_started),
                ParseMs, FilterMs, DecideMs, HostReplyMs, TraceMs, BotObservationBytes, EncodeMs, HashMs,
                refereeProcessCpuMs = (CpuTime() - _cpuStart).TotalMilliseconds,
                decisionCpuMs = _decisionCpu.ToDictionary(p => Tournament.Seat(p.Key), p => p.Value),
                maxEncodeMs = _maxEncodeMs, jsonValueBytes = _jsonValueBytes,
                clipping = new { steps = _clipped, retries = _cuts, cascades = _cascade, details = _clippedSteps },
                receiver = new { admitted = _admitted, other = _other, withoutEvent = _missing },
                bySeat = _sizes.ToDictionary(p => Tournament.Seat(p.Key), p => Distribution(p.Value)),
            });
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            Console.Error.WriteLine($"Could not write round-{round} pipeline metrics.");
        }
    }
}
