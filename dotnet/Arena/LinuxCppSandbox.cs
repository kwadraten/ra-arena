// Cgroups v2 lightweight isolated launcher for untrusted compiled (C++) bots on Linux.
//
// Like WindowsCppSandbox, this refuses to execute a bot binary from its staging
// path: it copies the ELF into a private per-seat directory, re-hashes the copy
// (defends against a swap between verification and exec), locks the seat
// directory and binary read-only (0500), prepares a dedicated cgroup v2 leaf
// with hard memory.max, memory.swap.max=0 (when present), memory.oom.group=1
// (when present) and pids.max=1, and enters the cgroup BEFORE execve() of the
// bot binary (along with scrubbed environment, RLIMIT_CORE=0, RLIMIT_STACK=8 MiB,
// RLIMIT_FSIZE=0, and optional unshare --net network namespace isolation).
// Any setup failure tears the whole seat down and throws; there is no weaker
// fallback path.

using System.Diagnostics;
using System.Globalization;
using System.Runtime.Versioning;
using System.Security.Cryptography;

namespace RaArena;

internal sealed class SandboxHostException(string message, Exception? inner = null)
    : InvalidOperationException(message, inner);

internal enum LinuxNetnsMode { Auto, Required, Off }

/// <summary>
/// One cgroups v2 seat for an untrusted Linux C++ bot. Owns the cgroup leaf,
/// the child process, its three anonymous-pipe ends, and the read-only seat
/// directory.
/// </summary>
internal sealed class LinuxCppSandbox : IDisposable
{
    private const string CgroupMountRoot = "/sys/fs/cgroup";
    private const string CgroupRootEnv = "RA_ARENA_CGROUP_ROOT";
    private const string NetnsModeEnv = "RA_ARENA_LINUX_NETNS";
    private const int StackLimitKiB = 8192; // 8 MiB, aligned with Win64 /STACK:8388608

    private static readonly Lazy<string?> ProbedUnshareArgs = new(ProbeUnshareArgs);
    private static readonly object CgroupInitLock = new();

    /// <summary>The managed view of the child process.</summary>
    public Process Process { get; }

    /// <summary>Parent -> child stdin write end.</summary>
    public Stream Input { get; }

    /// <summary>Parent <- child stdout read end.</summary>
    public Stream Output { get; }

    /// <summary>Parent <- child stderr read end. Private: drain and discard only.</summary>
    public Stream Error { get; }

    /// <summary>The private seat directory (read-only 0500 to the child).</summary>
    internal string SeatDirectory { get; }

    /// <summary>The per-seat cgroup v2 directory.</summary>
    internal string CgroupDirectory { get; }

    /// <summary>True when the child was also placed in an isolated empty network namespace.</summary>
    internal bool NetworkIsolated { get; }

    private readonly SandboxResources _resources;

    private LinuxCppSandbox(Process process, Stream input, Stream output, Stream error,
        string seatDirectory, string cgroupDirectory, bool networkIsolated, SandboxResources resources)
    {
        Process = process;
        Input = input;
        Output = output;
        Error = error;
        SeatDirectory = seatDirectory;
        CgroupDirectory = cgroupDirectory;
        NetworkIsolated = networkIsolated;
        _resources = resources;
    }

    [SupportedOSPlatform("linux")]
    public static LinuxCppSandbox Start(string executable, int memoryMb, string expectedSha256)
    {
        if (!OperatingSystem.IsLinux())
            throw new PlatformNotSupportedException("The Linux cgroups C++ sandbox requires Linux");
        ArgumentException.ThrowIfNullOrEmpty(executable);
        ArgumentException.ThrowIfNullOrEmpty(expectedSha256);
        if (memoryMb <= 0)
            throw new ArgumentOutOfRangeException(nameof(memoryMb), "memory limit must be positive");
        if (!File.Exists(executable))
            throw new FileNotFoundException("sandboxed executable not found", executable);
        executable = Path.GetFullPath(executable);

        var res = new SandboxResources();
        try
        {
            string cgroupParent = ResolveCgroupParent();
            string seatId = "ra-arena-seat-" + Guid.NewGuid().ToString("N");
            string cgroupDir = Path.Combine(cgroupParent, seatId);
            Directory.CreateDirectory(cgroupDir);
            res.CgroupDirectory = cgroupDir;

            long memoryBytes = (long)memoryMb * 1024L * 1024L;
            ConfigureCgroupLimits(cgroupDir, memoryBytes);

            string tempPath = Path.GetTempPath();
            AssertNoSymlinkAncestors(tempPath);
            string seatDir = Path.Combine(tempPath, seatId);
            Directory.CreateDirectory(seatDir,
                UnixFileMode.UserRead | UnixFileMode.UserWrite | UnixFileMode.UserExecute);
            res.SeatDirectory = seatDir;

            string snapshot = Path.Combine(seatDir, "bot");
            File.Copy(executable, snapshot);
            File.SetUnixFileMode(snapshot, UnixFileMode.UserRead | UnixFileMode.UserExecute);

            using (var image = File.OpenRead(snapshot))
            {
                string actual = Convert.ToHexString(SHA256.HashData(image));
                if (!string.Equals(actual, expectedSha256, StringComparison.OrdinalIgnoreCase))
                    throw new InvalidDataException("Sandbox snapshot SHA-256 mismatch");
            }

            // Lock seat directory read-only (0500) before spawning the child.
            File.SetUnixFileMode(seatDir, UnixFileMode.UserRead | UnixFileMode.UserExecute);

            string? unshareArgs = ResolveUnshareArgs();
            string shellScript = BuildShellCommand(unshareArgs);

            var psi = new ProcessStartInfo("/bin/sh")
            {
                UseShellExecute = false,
                CreateNoWindow = true,
                WorkingDirectory = seatDir,
                RedirectStandardInput = true,
                RedirectStandardOutput = true,
                RedirectStandardError = true,
            };
            psi.ArgumentList.Add("-c");
            psi.ArgumentList.Add(shellScript);
            psi.ArgumentList.Add("ra-arena-seat");
            psi.ArgumentList.Add(Path.Combine(cgroupDir, "cgroup.procs"));
            psi.ArgumentList.Add(snapshot);

            psi.Environment.Clear();
            psi.Environment["PATH"] = "/usr/bin:/bin";
            psi.Environment["HOME"] = seatDir;
            psi.Environment["TMPDIR"] = seatDir;
            psi.Environment["TEMP"] = seatDir;
            psi.Environment["TMP"] = seatDir;
            psi.Environment["LC_ALL"] = "C";

            Process process = Process.Start(psi)
                ?? throw new SandboxHostException("Failed to start Linux cgroup seat launcher");
            res.Process = process;
            var input = process.StandardInput.BaseStream;
            var output = process.StandardOutput.BaseStream;
            var error = process.StandardError.BaseStream;
            res.TrackStream(input);
            res.TrackStream(output);
            res.TrackStream(error);

            return new LinuxCppSandbox(process, input, output, error, seatDir, cgroupDir,
                networkIsolated: unshareArgs is not null, res);
        }
        catch
        {
            res.Dispose();
            throw;
        }
    }

    /// <summary>
    /// Verifies that the live bot process is actually confined inside its
    /// dedicated cgroup leaf (call once the bot has completed handshake).
    /// </summary>
    [SupportedOSPlatform("linux")]
    internal void VerifyConfined()
    {
        if (Process.HasExited)
            throw new SandboxHostException("Bot exited before cgroup confinement could be verified");
        string procsPath = Path.Combine(CgroupDirectory, "cgroup.procs");
        string[] lines;
        try { lines = File.ReadAllLines(procsPath); }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            throw new SandboxHostException("Could not read seat cgroup.procs to verify confinement", e);
        }
        string expectedPid = Process.Id.ToString(CultureInfo.InvariantCulture);
        if (!lines.Any(line => string.Equals(line.Trim(), expectedPid, StringComparison.Ordinal)))
            throw new SandboxHostException(
                $"Linux cgroup confinement check failed: child PID {expectedPid} is not in {CgroupDirectory}");
    }

    /// <summary>Peak memory recorded by cgroups v2 memory.peak (kernel 5.19+), or null if unavailable.</summary>
    internal ulong? PeakCommitBytes
    {
        get
        {
            string peakPath = Path.Combine(CgroupDirectory, "memory.peak");
            try
            {
                if (!File.Exists(peakPath)) return null;
                return ParseUInt64File(File.ReadAllText(peakPath));
            }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException)
            {
                return null;
            }
        }
    }

    /// <summary>
    /// Microsecond-resolution cgroups v2 CPU usage from cpu.stat, or null if
    /// unreadable or after the child has exited (caller falls back to Process.TotalProcessorTime).
    /// </summary>
    internal TimeSpan? TryCpuTime()
    {
        try
        {
            if (Process.HasExited) return null;
            string statPath = Path.Combine(CgroupDirectory, "cpu.stat");
            if (!File.Exists(statPath)) return null;
            ulong? usec = ParseCpuUsageUsec(File.ReadAllText(statPath));
            return usec is { } u ? TimeSpan.FromTicks(checked((long)u * 10L)) : null;
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or InvalidOperationException)
        {
            return null;
        }
    }

    public void Dispose() => _resources.Dispose();

    // ---- Pure helpers (unit-tested on all platforms in SelfTest) ----

    internal static string? ParseCgroupV2Path(string procSelfCgroup)
    {
        foreach (string raw in procSelfCgroup.Split('\n'))
        {
            string line = raw.Trim();
            if (!line.StartsWith("0::", StringComparison.Ordinal)) continue;
            string rel = line[3..].Trim();
            if (rel.Length == 0 || !rel.StartsWith('/')) return null;
            return rel;
        }
        return null;
    }

    internal static bool HasControllers(string content, params string[] required)
    {
        var available = new HashSet<string>(
            content.Split((char[]?)null, StringSplitOptions.RemoveEmptyEntries),
            StringComparer.Ordinal);
        return required.All(available.Contains);
    }

    internal static ulong? ParseCpuUsageUsec(string cpuStat)
    {
        foreach (string raw in cpuStat.Split('\n'))
        {
            string line = raw.Trim();
            if (!line.StartsWith("usage_usec ", StringComparison.Ordinal)) continue;
            if (ulong.TryParse(line.AsSpan(11).Trim(), NumberStyles.None, CultureInfo.InvariantCulture, out ulong value))
                return value;
        }
        return null;
    }

    internal static ulong? ParseUInt64File(string content) =>
        ulong.TryParse(content.Trim(), NumberStyles.None, CultureInfo.InvariantCulture, out ulong value)
            ? value : null;

    internal static LinuxNetnsMode ParseNetnsMode(string? value) =>
        string.IsNullOrWhiteSpace(value) ? LinuxNetnsMode.Auto :
        value.Trim().ToLowerInvariant() switch
        {
            "auto" => LinuxNetnsMode.Auto,
            "required" => LinuxNetnsMode.Required,
            "off" or "none" or "0" => LinuxNetnsMode.Off,
            _ => throw new SandboxHostException(
                $"Invalid {NetnsModeEnv} value '{value}' (expected auto, required, or off)"),
        };

    /// <summary>
    /// Builds a zero-fork POSIX /bin/sh bootstrap command that joins the target
    /// cgroup via positional parameter $1 BEFORE applying RLIMIT_FSIZE=0 and
    /// exec'ing the bot binary $2. No paths are interpolated into shell code.
    /// </summary>
    internal static string BuildShellCommand(string? unshareArgs)
    {
        string execTarget = string.IsNullOrWhiteSpace(unshareArgs)
            ? "exec \"$2\""
            : $"exec unshare {unshareArgs} -- \"$2\"";
        return $"ulimit -c 0 && ulimit -s {StackLimitKiB} && echo \"$$\" > \"$1\" && ulimit -f 0 && {execTarget}";
    }

    internal static string CombineCgroupPath(string mountRoot, string relativeCgroupPath)
    {
        string trimmed = relativeCgroupPath.Trim('/');
        if (trimmed.Length == 0) return mountRoot;
        string[] parts = trimmed.Split('/');
        if (parts.Any(p => p is "" or "." or ".."))
            throw new SandboxHostException($"Invalid cgroup relative path: '{relativeCgroupPath}'");
        return Path.Combine([mountRoot, .. parts]);
    }

    // ---- Linux host cgroups v2 setup ----

    [SupportedOSPlatform("linux")]
    private static string ResolveCgroupParent()
    {
        lock (CgroupInitLock)
        {
            return ResolveCgroupParentLocked();
        }
    }

    [SupportedOSPlatform("linux")]
    private static string ResolveCgroupParentLocked()
    {
        string rootControllers = Path.Combine(CgroupMountRoot, "cgroup.controllers");
        if (!File.Exists(rootControllers))
            throw new SandboxHostException(
                "Linux C++ sandbox requires cgroups v2 unified hierarchy at /sys/fs/cgroup");

        string? configured = Environment.GetEnvironmentVariable(CgroupRootEnv);
        if (!string.IsNullOrWhiteSpace(configured))
        {
            string full = Path.GetFullPath(configured.Trim());
            if (!IsWithinCgroupMount(full))
                throw new SandboxHostException($"{CgroupRootEnv} must point inside {CgroupMountRoot}: {full}");
            AssertNoSymlinkAncestors(full);
            Directory.CreateDirectory(full);
            EnsureSubtreeControllers(full, "memory", "pids");
            return full;
        }

        string procCgroup = File.ReadAllText("/proc/self/cgroup");
        string relPath = ParseCgroupV2Path(procCgroup)
            ?? throw new SandboxHostException("Could not determine cgroups v2 path from /proc/self/cgroup");
        string selfCgroup = CombineCgroupPath(CgroupMountRoot, relPath);

        // 1. Prefer a sibling directory under our parent cgroup so we never violate
        // the cgroups v2 no-internal-process rule for RaArena itself.
        if (!string.Equals(selfCgroup, CgroupMountRoot, StringComparison.Ordinal))
        {
            string? parent = Path.GetDirectoryName(selfCgroup);
            if (parent is not null && IsWithinCgroupMount(parent) && TryPrepareSeatsRoot(parent, out string? siblingSeats))
                return siblingSeats!;
        }

        // 2. Delegated self-cgroup (e.g., systemd Delegate=yes or root container):
        // if controllers are already enabled on selfCgroup, create seats directly;
        // otherwise move only RaArena itself into a host leaf so subtree_control
        // can be enabled on selfCgroup.
        if (TryPrepareDelegatedSelf(selfCgroup, out string? delegatedSeats))
            return delegatedSeats!;

        throw new SandboxHostException(
            $"No writable cgroups v2 parent with memory and pids controllers found (current cgroup: {selfCgroup}). " +
            $"Set {CgroupRootEnv} to a delegated cgroup v2 directory with '+memory +pids' enabled in cgroup.subtree_control, " +
            "or run under a systemd unit with Delegate=yes.");
    }

    [SupportedOSPlatform("linux")]
    private static bool TryPrepareSeatsRoot(string parent, out string? seatsDir)
    {
        seatsDir = null;
        try
        {
            EnsureSubtreeControllers(parent, "memory", "pids");
            string candidate = Path.Combine(parent, "ra-arena-seats");
            Directory.CreateDirectory(candidate);
            EnsureSubtreeControllers(candidate, "memory", "pids");
            seatsDir = candidate;
            return true;
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or SandboxHostException)
        {
            return false;
        }
    }

    [SupportedOSPlatform("linux")]
    private static bool TryPrepareDelegatedSelf(string selfCgroup, out string? seatsDir)
    {
        seatsDir = null;
        try
        {
            string controllersPath = Path.Combine(selfCgroup, "cgroup.controllers");
            if (!File.Exists(controllersPath) || !HasControllers(File.ReadAllText(controllersPath), "memory", "pids"))
                return false;

            string subtreePath = Path.Combine(selfCgroup, "cgroup.subtree_control");
            if (!HasControllers(File.ReadAllText(subtreePath), "memory", "pids"))
            {
                string hostLeaf = Path.Combine(selfCgroup, "ra-arena-host");
                Directory.CreateDirectory(hostLeaf);
                File.WriteAllText(Path.Combine(hostLeaf, "cgroup.procs"),
                    Environment.ProcessId.ToString(CultureInfo.InvariantCulture) + "\n");
                EnsureSubtreeControllers(selfCgroup, "memory", "pids");
            }

            string candidate = Path.Combine(selfCgroup, "ra-arena-seats");
            Directory.CreateDirectory(candidate);
            EnsureSubtreeControllers(candidate, "memory", "pids");
            seatsDir = candidate;
            return true;
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or SandboxHostException)
        {
            return false;
        }
    }

    [SupportedOSPlatform("linux")]
    private static void EnsureSubtreeControllers(string cgroupDir, params string[] required)
    {
        string controllersPath = Path.Combine(cgroupDir, "cgroup.controllers");
        if (!File.Exists(controllersPath))
            throw new SandboxHostException($"Not a cgroups v2 directory: {cgroupDir}");
        string available = File.ReadAllText(controllersPath);
        if (!HasControllers(available, required))
            throw new SandboxHostException(
                $"cgroup '{cgroupDir}' is missing required controllers ({string.Join(", ", required)}); available: '{available.Trim()}'");

        string subtreePath = Path.Combine(cgroupDir, "cgroup.subtree_control");
        string current = File.ReadAllText(subtreePath);
        if (HasControllers(current, required)) return;

        string enable = string.Join(' ', required.Select(c => "+" + c));
        try
        {
            File.WriteAllText(subtreePath, enable + "\n");
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            throw new SandboxHostException(
                $"Failed to enable '{enable}' in {subtreePath}: {e.Message}", e);
        }

        if (!HasControllers(File.ReadAllText(subtreePath), required))
            throw new SandboxHostException(
                $"Controllers '{enable}' did not take effect in {subtreePath}");
    }

    [SupportedOSPlatform("linux")]
    private static void ConfigureCgroupLimits(string cgroupDir, long memoryBytes)
    {
        string memPath = Path.Combine(cgroupDir, "memory.max");
        string expectedMem = memoryBytes.ToString(CultureInfo.InvariantCulture);
        File.WriteAllText(memPath, expectedMem + "\n");
        if (File.ReadAllText(memPath).Trim() != expectedMem)
            throw new SandboxHostException($"memory.max did not apply in {cgroupDir}");

        string swapPath = Path.Combine(cgroupDir, "memory.swap.max");
        if (File.Exists(swapPath))
            File.WriteAllText(swapPath, "0\n");

        string oomGroupPath = Path.Combine(cgroupDir, "memory.oom.group");
        if (File.Exists(oomGroupPath))
            File.WriteAllText(oomGroupPath, "1\n");

        string pidsPath = Path.Combine(cgroupDir, "pids.max");
        File.WriteAllText(pidsPath, "1\n");
        if (File.ReadAllText(pidsPath).Trim() != "1")
            throw new SandboxHostException($"pids.max=1 did not apply in {cgroupDir}");
    }

    [SupportedOSPlatform("linux")]
    private static string? ResolveUnshareArgs()
    {
        LinuxNetnsMode mode = ParseNetnsMode(Environment.GetEnvironmentVariable(NetnsModeEnv));
        if (mode == LinuxNetnsMode.Off) return null;
        string? detected = ProbedUnshareArgs.Value;
        if (detected is null && mode == LinuxNetnsMode.Required)
            throw new SandboxHostException(
                $"{NetnsModeEnv}=required, but neither 'unshare --net' nor 'unshare --user --map-root-user --net' is permitted on this host");
        return detected;
    }

    private static string? ProbeUnshareArgs()
    {
        if (!OperatingSystem.IsLinux()) return null;
        foreach (string args in new[] { "--net", "--user --map-root-user --net" })
        {
            if (TryProbeUnshare(args)) return args;
        }
        return null;
    }

    private static bool TryProbeUnshare(string unshareArgs)
    {
        try
        {
            var psi = new ProcessStartInfo("/bin/sh")
            {
                UseShellExecute = false,
                CreateNoWindow = true,
                RedirectStandardOutput = true,
                RedirectStandardError = true,
            };
            psi.ArgumentList.Add("-c");
            psi.ArgumentList.Add($"ulimit -c 0 && ulimit -s {StackLimitKiB} && ulimit -f 0 && exec unshare {unshareArgs} -- true");
            using var proc = Process.Start(psi);
            if (proc is null) return false;
            if (!proc.WaitForExit(3000))
            {
                try { proc.Kill(entireProcessTree: true); } catch { }
                return false;
            }
            return proc.ExitCode == 0;
        }
        catch
        {
            return false;
        }
    }

    private static bool IsWithinCgroupMount(string fullPath) =>
        string.Equals(fullPath, CgroupMountRoot, StringComparison.Ordinal) ||
        fullPath.StartsWith(CgroupMountRoot + "/", StringComparison.Ordinal);

    private static void AssertNoSymlinkAncestors(string path)
    {
        for (DirectoryInfo? dir = new(path); dir is not null; dir = dir.Parent)
        {
            if (!dir.Exists) continue;
            var attrs = File.GetAttributes(dir.FullName);
            if ((attrs & (FileAttributes.Directory | FileAttributes.ReparsePoint)) != FileAttributes.Directory)
                throw new SandboxHostException("Sandbox path must have normal directory ancestors without symlinks: " + dir.FullName);
        }
    }

    private sealed class SandboxResources : IDisposable
    {
        internal Process? Process;
        internal string? SeatDirectory;
        internal string? CgroupDirectory;
        private readonly List<Stream> _streams = new(3);
        private int _disposed;

        internal void TrackStream(Stream stream) => _streams.Add(stream);

        public void Dispose()
        {
            if (Interlocked.Exchange(ref _disposed, 1) != 0) return;

            if (CgroupDirectory is { } cgroup)
                KillCgroup(cgroup);

            if (Process is { } proc)
            {
                try
                {
                    if (!proc.HasExited) proc.Kill(entireProcessTree: true);
                    proc.WaitForExit(2000);
                }
                catch { /* best-effort teardown */ }
                try { proc.Dispose(); } catch { }
                Process = null;
            }

            foreach (Stream stream in _streams)
            {
                try { stream.Dispose(); } catch { }
            }
            _streams.Clear();

            if (CgroupDirectory is { } cgroupToRemove)
                RemoveCgroupDirectory(cgroupToRemove);

            if (SeatDirectory is { } seat)
            {
                try
                {
                    if (OperatingSystem.IsLinux() && Directory.Exists(seat))
                        File.SetUnixFileMode(seat,
                            UnixFileMode.UserRead | UnixFileMode.UserWrite | UnixFileMode.UserExecute);
                    if (Directory.Exists(seat))
                        Directory.Delete(seat, recursive: true);
                }
                catch { /* best-effort teardown */ }
            }
        }

        private static void KillCgroup(string cgroupDir)
        {
            string killPath = Path.Combine(cgroupDir, "cgroup.kill");
            try
            {
                if (File.Exists(killPath))
                    File.WriteAllText(killPath, "1\n");
            }
            catch { /* fall through to cgroup.procs sweep */ }

            string procsPath = Path.Combine(cgroupDir, "cgroup.procs");
            var deadline = Stopwatch.StartNew();
            while (deadline.ElapsedMilliseconds < 2000)
            {
                string[] lines;
                try
                {
                    if (!File.Exists(procsPath)) return;
                    lines = File.ReadAllLines(procsPath);
                }
                catch { return; }

                bool anyAlive = false;
                foreach (string raw in lines)
                {
                    if (!int.TryParse(raw.Trim(), NumberStyles.None, CultureInfo.InvariantCulture, out int pid) || pid <= 0)
                        continue;
                    anyAlive = true;
                    try
                    {
                        using var p = Process.GetProcessById(pid);
                        p.Kill();
                    }
                    catch { /* process already exited */ }
                }
                if (!anyAlive) return;
                Thread.Sleep(20);
            }
        }

        private static void RemoveCgroupDirectory(string cgroupDir)
        {
            for (int attempt = 0; attempt < 25; attempt++)
            {
                try
                {
                    if (!Directory.Exists(cgroupDir)) return;
                    Directory.Delete(cgroupDir);
                    return;
                }
                catch (IOException)
                {
                    Thread.Sleep(20);
                }
                catch (UnauthorizedAccessException)
                {
                    return;
                }
            }
        }
    }
}
