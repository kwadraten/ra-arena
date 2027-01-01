namespace RaArena;

// A single set of defaults for practice rooms, ranked matches and Elo.
internal static class CompetitionLimits
{
    internal const int IntervalFrames = 16;
    internal const int LoadSeconds = 45;
    internal const int WorkerMemoryMb = 256;
    internal static readonly TimingSettings Clock = TimingSettings.Standard(
        cpu: 800, reserveSeconds: 30, peak: TimingSettings.MaxPeakMs);
}

// External seats share one decision allowance. Engine AI does not issue
// protocol replies and has no external process CPU budget.
internal sealed record TimingSettings(string Mode, int BotCpuMs, double? BotCpuBankSeconds, int BotWallMs,
    bool NoCpuLimit, int BotFirstWallMs = 0, int BotHardWallMs = 0, int MaxPlatformStalls = 3,
    int? BotCpuPeakMs = null)
{
    internal const int VeraTickMs = 22;
    internal const int VeraFps = 1000 / VeraTickMs;
    internal const int MaxStepMs = 2_000;
    // This ceiling can only be reached by spending the seat's reserve.
    internal const int MaxPeakMs = 4_000;
    // Clock eligibility only. The room and its actual result have separate gates.
    public bool Ranked => this == CompetitionLimits.Clock;
    internal static int Wall(int cpu, int? peak) => Math.Max(2000, Math.Max(4 * cpu, 2 * (peak ?? 0)));
    internal static int FirstWall(int wall) => Math.Max(4000, 2 * wall);
    internal static int HardWall(int first) => Math.Max(10000, 2 * first);
    internal int FirstWallMs => BotFirstWallMs > 0 ? BotFirstWallMs : FirstWall(BotWallMs);
    internal int HardWallMs => BotHardWallMs > 0 ? BotHardWallMs : HardWall(FirstWallMs);

    // A verifier replays the frames actually played, with no bot workers.
    // Do not charge this against the time left when the last seat replied.
    internal static int VeraReplaySeconds(int playedFrames) =>
        Math.Max(600, CompetitionLimits.LoadSeconds + (int)Math.Ceiling(2.0 * playedFrames / VeraFps));

    // VERA waits for the external replies in sequence. A full legal budget
    // for both players must leave time to advance the engine as well.
    internal int VeraMatchSeconds(int frames, int externalSeats, int interval = CompetitionLimits.IntervalFrames,
        int load = CompetitionLimits.LoadSeconds, int fps = VeraFps)
    {
        double game = (double)frames / fps;
        int legacy = Math.Max(1800, load + (int)Math.Ceiling(3 * game));
        if (externalSeats == 0 || NoCpuLimit || Mode != "lockstep") return legacy;
        int steps = (frames + interval - 1) / interval;
        double seat = steps * (long)BotCpuMs / 1000.0 + (BotCpuBankSeconds ?? 0);
        return Math.Max(legacy, load + (int)Math.Ceiling(game + externalSeats * seat));
    }

    internal static TimingSettings Standard(int cpu, double reserveSeconds, int peak)
    {
        int wall = Wall(cpu, peak), first = FirstWall(wall);
        return new("lockstep", cpu, reserveSeconds, wall, false, first, HardWall(first), BotCpuPeakMs: peak);
    }
}
