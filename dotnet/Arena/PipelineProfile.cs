using System.Diagnostics;

namespace RaArena;

internal sealed class PipelineProfile
{
    private readonly long _started = Stopwatch.GetTimestamp();
    internal static PipelineProfile? Start() => Environment.GetEnvironmentVariable("RA_ARENA_PROFILE") == "1" ? new() : null;

    internal double ParseMs, FilterMs, DecideMs, HostReplyMs, TraceMs;
    internal int ParsedViews;
    internal long ViewBytes, BotObservationBytes;

    internal static double Elapsed(long started) => Stopwatch.GetElapsedTime(started).TotalMilliseconds;

    internal void Write(string output, int round, int decisions)
    {
        try
        {
            Assets.WriteJson(Path.Combine(output, $"pipeline-{round}.json"), new
            {
                round, decisions, ParsedViews, ViewBytes, wallMs = Elapsed(_started),
                ParseMs, FilterMs, DecideMs, HostReplyMs, TraceMs, BotObservationBytes,
            });
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            Console.Error.WriteLine($"Could not write round-{round} pipeline metrics.");
        }
    }
}
