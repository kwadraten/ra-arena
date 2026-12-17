// LinuxCppSandbox acceptance probe host.
//
// Drives tests/linux-cpp-sandbox-probe.cpp inside a real LinuxCppSandbox seat
// and asserts that cgroups v2 confinement, read-only seat permissions, rlimits,
// scrubbed environment, single-process pids.max=1, and optional network
// namespace isolation actually held. Only synthetic data is used; any setup or
// confinement failure throws and cleans up all artifacts.
//
// Wired up as: RaArena self-test-cpp-sandbox --fixture FILE
// where FILE is the probe binary built with g++/clang++ -std=c++20 -O2.

using System.Diagnostics;
using System.Net;
using System.Net.Sockets;
using System.Runtime.Versioning;
using System.Security.Cryptography;

namespace RaArena;

[SupportedOSPlatform("linux")]
internal sealed class LinuxCppSandboxTest
{
    private static readonly TimeSpan Deadline = TimeSpan.FromSeconds(10);
    private const int MemoryMb = 64;
    private const int MaxStderrBytes = 256 * 1024;
    private const string EnvSentinelName = "RA_ARENA_SANDBOX_SECRET_SENTINEL";
    private static readonly string[] ExpectedChecks =
        ["cgroup", "cwd", "rlimit", "childprocess", "env", "loopback"];

    internal static async Task RunAsync(string executable)
    {
        if (!OperatingSystem.IsLinux())
            throw new PlatformNotSupportedException("The Linux C++ sandbox self-test requires Linux");
        ArgumentException.ThrowIfNullOrEmpty(executable);
        executable = Path.GetFullPath(executable);
        if (!File.Exists(executable))
            throw new FileNotFoundException("Sandbox probe fixture not found", executable);

        string sha256 = Convert.ToHexString(SHA256.HashData(File.ReadAllBytes(executable)));

        // The hash pin must fail closed before any child exists.
        try
        {
            using var rejected = LinuxCppSandbox.Start(executable, MemoryMb, new string('0', 64));
            throw new InvalidOperationException(
                "Sandbox self-test failed: a wrong expected SHA-256 was accepted");
        }
        catch (InvalidDataException) { }

        string? previousSentinel = Environment.GetEnvironmentVariable(EnvSentinelName);
        Environment.SetEnvironmentVariable(EnvSentinelName, "RA-ARENA-MUST-NOT-LEAK");

        TcpListener? listener = null;
        LinuxCppSandbox? sandbox = null;
        string? seat = null;
        string? cgroup = null;
        bool netns = false;
        var transcript = new List<string>(16);
        var stderr = new MemoryStream();
        Task? drain = null;
        try
        {
            listener = new TcpListener(IPAddress.Loopback, 0);
            listener.Start();
            int port = ((IPEndPoint)listener.LocalEndpoint).Port;
            try
            {
                sandbox = LinuxCppSandbox.Start(executable, MemoryMb, sha256);
            }
            catch (Exception e)
            {
                throw new InvalidOperationException(
                    "Sandbox self-test failed: the Linux cgroups v2 seat did not start " +
                    "(no unconfined fallback is allowed)", e);
            }
            seat = sandbox.SeatDirectory;
            cgroup = sandbox.CgroupDirectory;
            netns = sandbox.NetworkIsolated;
            drain = DrainBoundedAsync(sandbox.Error, stderr);

            using var timeout = new CancellationTokenSource(Deadline);
            CancellationToken ct = timeout.Token;
            var lines = new BotPipe(sandbox.Output);

            string? ready = await lines.LineAsync(4096, ct).WaitAsync(ct);
            if (ready != "READY")
            {
                string status = sandbox.Process.WaitForExit(500) ? sandbox.Process.ExitCode.ToString() : "still running";
                throw new InvalidOperationException(
                    "Sandbox self-test failed: probe did not announce READY " +
                    $"(got {Describe(ready)}, child {status}){Tail(stderr)}");
            }

            sandbox.VerifyConfined();

            string cgroupLeaf = Path.GetFileName(cgroup);
            await WriteAsync(sandbox.Input, $"CGROUP {cgroupLeaf}\n", ct);
            await WriteAsync(sandbox.Input, $"ENV_SENTINEL {EnvSentinelName}\n", ct);
            await WriteAsync(sandbox.Input, $"LOOPBACK {port}\n", ct);
            await WriteAsync(sandbox.Input, $"NETNS {(netns ? 1 : 0)}\n", ct);
            await WriteAsync(sandbox.Input, "GO\n", ct);

            var results = new Dictionary<string, string>(StringComparer.Ordinal);
            bool done = false;
            int childFailures = -1;
            while (await lines.LineAsync(4096, ct).WaitAsync(ct) is { } line)
            {
                transcript.Add(line);
                if (line.StartsWith("CHECK ", StringComparison.Ordinal))
                {
                    string[] parts = line.Split(' ', 4);
                    if (parts.Length < 3 || parts[1].Length == 0)
                        throw new InvalidOperationException(
                            $"Sandbox self-test failed: malformed probe line '{line}'");
                    results[parts[1]] = parts[2] + (parts.Length == 4 ? " " + parts[3] : "");
                }
                else if (line.StartsWith("DONE ", StringComparison.Ordinal))
                {
                    done = int.TryParse(line[5..], out childFailures);
                    break;
                }
            }
            if (!done)
                throw new InvalidOperationException(
                    "Sandbox self-test failed: probe ended without DONE" + Tail(stderr));

            int? exitCode = sandbox.Process.WaitForExit(2000) ? sandbox.Process.ExitCode : null;

            var failures = new List<string>();
            foreach (string name in ExpectedChecks)
            {
                if (!results.TryGetValue(name, out string? result))
                    failures.Add($"{name}=missing");
                else if (!result.StartsWith("pass", StringComparison.Ordinal))
                    failures.Add($"{name}:{result}");
            }
            if (childFailures != 0)
                failures.Add($"child reported DONE {childFailures}");
            if (exitCode is not 0)
                failures.Add($"child exit code {(exitCode is null ? "unreadable" : exitCode.Value.ToString())}");
            if (failures.Count != 0)
                throw new InvalidOperationException(
                    "Sandbox self-test FAILED: confinement did not hold — " +
                    string.Join("; ", failures) + Tail(stderr));
        }
        catch (OperationCanceledException) when (!Debugger.IsAttached)
        {
            throw new InvalidOperationException(
                "Sandbox self-test failed: the 10-second safety deadline elapsed" + Tail(stderr));
        }
        finally
        {
            Environment.SetEnvironmentVariable(EnvSentinelName, previousSentinel);
            sandbox?.Dispose();
            listener?.Stop();
            if (drain is not null)
            {
                try { await drain.WaitAsync(TimeSpan.FromSeconds(5)); }
                catch (Exception e) when (e is IOException or ObjectDisposedException or TimeoutException) { }
            }
        }

        if (seat is not null && Directory.Exists(seat))
            throw new InvalidOperationException(
                $"Sandbox self-test failed: seat directory survived cleanup: {seat}");
        if (cgroup is not null && Directory.Exists(cgroup))
            throw new InvalidOperationException(
                $"Sandbox self-test failed: cgroup directory survived cleanup: {cgroup}");

        Console.Out.WriteLine("Linux C++ cgroups sandbox self-test passed:");
        foreach (string name in ExpectedChecks)
            Console.Out.WriteLine($"  {name}: passed");
        Console.Out.WriteLine($"  netns: {(netns ? "active" : "inactive (cgroups-only)")}");
        Console.Out.WriteLine($"  checks: {transcript.Count - 1} probe lines, hash pin verified, seat & cgroup cleaned");
    }

    private static async Task WriteAsync(Stream stream, string line, CancellationToken ct)
    {
        byte[] bytes = BotProtocol.Utf8.GetBytes(line);
        await stream.WriteAsync(bytes, ct);
        await stream.FlushAsync(ct);
    }

    private static async Task DrainBoundedAsync(Stream source, MemoryStream sink)
    {
        var buffer = new byte[8192];
        try
        {
            while (true)
            {
                int read = await source.ReadAsync(buffer);
                if (read == 0) return;
                if (sink.Length < MaxStderrBytes)
                    sink.Write(buffer, 0, Math.Min(read, (int)(MaxStderrBytes - sink.Length)));
            }
        }
        catch (Exception e) when (e is IOException or ObjectDisposedException) { }
    }

    private static string Describe(string? line) => line is null ? "EOF" : $"'{line}'";

    private static string Tail(MemoryStream stderr)
    {
        if (stderr.Length == 0) return "";
        byte[] bytes = stderr.GetBuffer();
        int start = (int)Math.Max(0, stderr.Length - 512);
        string text = BotProtocol.Utf8.GetString(bytes.AsSpan(start, (int)stderr.Length - start))
            .Replace('\r', ' ').Replace('\n', ' ').Trim();
        return text.Length == 0 ? "" : $" [probe stderr: {text}]";
    }
}
