using System.Diagnostics;

namespace RaArena;

internal sealed class PipelineProfile
{
    private readonly long _started = Stopwatch.GetTimestamp();
    internal static PipelineProfile? Start() => Environment.GetEnvironmentVariable("RA_ARENA_PROFILE") == "1" ? new() : null;

    internal double ParseMs, FilterMs, DecideMs, HostReplyMs, TraceMs;
    internal int ParsedViews;
    internal double EncodeMs, HashMs;
    private readonly Dictionary<int, List<int>> _sizes = [];
    internal void Record(int seat, int bytes, double elapsed)
    {
        lock (_sizes)
        {
            EncodeMs += elapsed;
            if (!_sizes.TryGetValue(seat, out var list)) _sizes.Add(seat, list = []);
            list.Add(bytes);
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
                bySeat = _sizes.ToDictionary(p => Tournament.Seat(p.Key), p => Distribution(p.Value)),
            });
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            Console.Error.WriteLine($"Could not write round-{round} pipeline metrics.");
        }
    }
}
