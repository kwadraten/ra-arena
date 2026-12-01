// WindowsCppSandbox acceptance probe host.
//
// Drives tests/windows-cpp-sandbox-probe.cpp inside a real
// WindowsCppSandbox seat and asserts the confinement actually held, from the
// inside: AppContainer token at low integrity with zero capabilities, a
// read-only seat working directory, no read access to a private parent-side
// file, refused subprocess creation and refused loopback TCP. Only synthetic
// data is used; the listener is a local TcpListener on an ephemeral port and
// no byte is ever sent anywhere. The whole run is fail closed: any sandbox
// launch failure, protocol problem or denied check throws, and every
// artifact created here (seat, AppContainer profile, temp dir, listener) is
// removed.
//
// Wired up by the lead as: RaArena self-test-cpp-sandbox --fixture FILE
// where FILE is the probe binary built with MSVC cl /std:c++20 /EHsc /MT.

using System.Diagnostics;
using System.Net;
using System.Net.Sockets;
using System.Runtime.Versioning;
using System.Security.Cryptography;

namespace RaArena;

[SupportedOSPlatform("windows")]
internal sealed class WindowsCppSandboxTest
{
    private static readonly TimeSpan Deadline = TimeSpan.FromSeconds(10);
    private const int MemoryMb = 64;
    private const int MaxStderrBytes = 256 * 1024;
    private static readonly string[] ExpectedChecks =
        { "token", "cwd", "sentinel", "childprocess", "loopback" };

    internal static async Task RunAsync(string executable)
    {
        if (!OperatingSystem.IsWindows())
            throw new PlatformNotSupportedException("The C++ sandbox self-test requires Windows");
        ArgumentException.ThrowIfNullOrEmpty(executable);
        executable = Path.GetFullPath(executable);
        if (!File.Exists(executable))
            throw new FileNotFoundException("Sandbox probe fixture not found", executable);
        if (Environment.OSVersion.Version < new Version(10, 0, 16299))
            throw new PlatformNotSupportedException("The C++ sandbox requires Windows 10 1709+");

        string sha256 = Convert.ToHexString(SHA256.HashData(File.ReadAllBytes(executable)));

        // The hash pin must fail closed before any child exists.
        try
        {
            using var rejected = WindowsCppSandbox.Start(executable, MemoryMb, new string('0', 64));
            throw new InvalidOperationException(
                "Sandbox self-test failed: a wrong expected SHA-256 was accepted");
        }
        catch (InvalidDataException) { }

        // Private parent-side sentinel: synthetic bytes in a private temp dir
        // the seat must not be able to read.
        string tempRoot = Path.Combine(Path.GetTempPath(),
            "RaArenaCppSandboxTest-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(tempRoot);
        string sentinel = Path.Combine(tempRoot, "sentinel.bin");
        await File.WriteAllBytesAsync(sentinel,
            BotProtocol.Utf8.GetBytes("RA-ARENA-SANDBOX-SENTINEL\n"));
        TcpListener? listener = null;
        WindowsCppSandbox? sandbox = null;
        string? seat = null;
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
                sandbox = WindowsCppSandbox.Start(executable, MemoryMb, sha256);
            }
            catch (Exception e)
            {
                throw new InvalidOperationException(
                    "Sandbox self-test failed: the AppContainer+Job seat did not start " +
                    "(no unconfined fallback is allowed)", e);
            }
            seat = sandbox.SeatDirectory;
            drain = DrainBoundedAsync(sandbox.Error, stderr);

            using var timeout = new CancellationTokenSource(Deadline);
            CancellationToken ct = timeout.Token;
            var lines = new BotPipe(sandbox.Output);

            string? ready = await lines.LineAsync(4096, ct).WaitAsync(ct);
            if (ready != "READY")
            {
                string status = sandbox.Process.WaitForExit(500) ? $"0x{sandbox.NativeExitCode():X8}" : "still running";
                throw new InvalidOperationException(
                    "Sandbox self-test failed: probe did not announce READY " +
                    $"(got {Describe(ready)}, child {status}){Tail(stderr)}");
            }

            // Config goes over stdin; the seat has no argv or usable env.
            await WriteAsync(sandbox.Input, $"SENTINEL {sentinel}\n", ct);
            await WriteAsync(sandbox.Input, $"LOOPBACK {port}\n", ct);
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

            int? exitCode = null;
            try
            {
                if (sandbox.Process.WaitForExit(2000))
                    exitCode = sandbox.NativeExitCode();
            }
            catch (Exception e) when (e is InvalidOperationException or
                System.ComponentModel.Win32Exception) { /* best-effort accounting */ }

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
            sandbox?.Dispose();
            listener?.Stop();
            if (drain is not null)
            {
                try { await drain.WaitAsync(TimeSpan.FromSeconds(5)); }
                catch (Exception e) when (e is IOException or ObjectDisposedException or TimeoutException) { }
            }
            try { Directory.Delete(tempRoot, recursive: true); }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException) { }
        }

        if (seat is not null && Directory.Exists(seat))
            throw new InvalidOperationException(
                $"Sandbox self-test failed: seat directory survived cleanup: {seat}");

        Console.Out.WriteLine("Windows C++ sandbox self-test passed:");
        foreach (string name in ExpectedChecks)
            Console.Out.WriteLine($"  {name}: passed");
        Console.Out.WriteLine($"  checks: {transcript.Count - 1} probe lines, hash pin verified, seat cleaned");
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
