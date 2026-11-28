using System.Diagnostics;
using System.Runtime;

namespace RaArena;

internal sealed record WorkerPerformance(long Received, long ReplyStarted, double JsonMs,
    double MaterializeMs, double LuaMs, double GcPauseMs, int Gen0, int Gen1, int Gen2,
    double JitMs, long JitMethods, long JitIlBytes, long AllocatedBytes, long HeapBytes);

internal readonly record struct RuntimeCounters(TimeSpan GcPause, int Gen0, int Gen1, int Gen2,
    TimeSpan JitTime, long JitMethods, long JitIlBytes, long AllocatedBytes)
{
    internal static RuntimeCounters Read() => new(GC.GetTotalPauseDuration(), GC.CollectionCount(0),
        GC.CollectionCount(1), GC.CollectionCount(2), JitInfo.GetCompilationTime(),
        JitInfo.GetCompiledMethodCount(), JitInfo.GetCompiledILBytes(), GC.GetTotalAllocatedBytes());

    internal WorkerPerformance Since(RuntimeCounters before, long received, double jsonMs,
        double materializeMs, double luaMs) => new(received, Stopwatch.GetTimestamp(), jsonMs,
        materializeMs, luaMs, (GcPause - before.GcPause).TotalMilliseconds, Gen0 - before.Gen0,
        Gen1 - before.Gen1, Gen2 - before.Gen2, (JitTime - before.JitTime).TotalMilliseconds,
        JitMethods - before.JitMethods, JitIlBytes - before.JitIlBytes,
        AllocatedBytes - before.AllocatedBytes, GC.GetGCMemoryInfo().HeapSizeBytes);
}
