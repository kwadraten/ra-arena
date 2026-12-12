// AppContainer-isolated launcher for untrusted compiled (C++) bot executables.
//
// Unlike the trusted side-by-side .exe path, this refuses to run a bot binary
// from its submitted location: it copies the image into a private per-seat
// directory, re-hashes the copy (defends against a swap between verification
// and exec), locks the seat down to a dedicated AppContainer SID, then starts
// the image suspended with an explicit inherited-handle list, zero
// capabilities, an emptied environment and a minimal PATH, confines it to a
// 1-process kill-on-close job with a per-process commit limit, and only then
// resumes. Any setup failure tears the whole seat down and rethrows; there is
// no weaker fallback path.
//
// Parent view: Input writes to the child's stdin, Output/Error read the
// child's stdout/stderr. Bot stderr content is private output: callers must
// discard it (like BotSession.DiscardStderrAsync) and never persist it.
//
// See the companion risk note in the doc comment at the bottom of the file
// for items that still need on-host verification.

using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Runtime.Versioning;
using System.Security.AccessControl;
using System.Security.Cryptography;
using System.Security.Principal;
using System.Text;

namespace RaArena;

/// <summary>
/// One AppContainer seat for an untrusted C++ bot. Owns the job, the process
/// handle, the anonymous-pipe parent ends, and the read-only seat directory.
/// </summary>
[SupportedOSPlatform("windows")]
internal sealed class WindowsCppSandbox : IDisposable
{
    /// <summary>The managed view of the child (for exit state and CPU sampling).</summary>
    public System.Diagnostics.Process Process { get; }

    /// <summary>Parent -> child stdin write end.</summary>
    public Stream Input { get; }

    /// <summary>Parent <- child stdout read end.</summary>
    public Stream Output { get; }

    /// <summary>Parent <- child stderr read end. Private: drain and discard only.</summary>
    public Stream Error { get; }

    /// <summary>The private seat directory (read-only to the child).</summary>
    internal string SeatDirectory { get; }

    private readonly SandboxResources _resources;

    private WindowsCppSandbox(System.Diagnostics.Process process, Stream input, Stream output,
        Stream error, string seatDirectory, SandboxResources resources)
    {
        Process = process;
        Input = input;
        Output = output;
        Error = error;
        SeatDirectory = seatDirectory;
        _resources = resources;
    }

    /// <summary>
    /// Build and launch a confined seat for <paramref name="executable"/>:
    /// per-seat AppContainer profile, per-seat SID, ACL'd read-only snapshot,
    /// scrubbed environment, suspended -> job (1 active process, commit limit,
    /// kill-on-close) -> resume. Throws on any failure after full cleanup.
    /// </summary>
    public static WindowsCppSandbox Start(string executable, int memoryMb, string expectedSha256,
        WasmSnapshot? wasm = null, bool cpuMetered = false)
    {
        if (!OperatingSystem.IsWindows())
            throw new PlatformNotSupportedException("the C++ sandbox requires Windows");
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
            // A per-seat profile => a per-seat AppContainer SID: named objects
            // and file access are isolated from other seats and from apps.
            string profile = "RaArena-Seat-" + Guid.NewGuid().ToString("N");
            res.ProfileName = profile;
            int hr = SandboxNative.CreateAppContainerProfile(profile, profile, "RA Arena C++ sandbox seat", IntPtr.Zero, 0,
                out IntPtr appContainerSid);
            if (hr < 0)
                throw new InvalidOperationException($"CreateAppContainerProfile failed (0x{hr:X8})", Marshal.GetExceptionForHR(hr));
            res.AppContainerSid = appContainerSid;
            var seatSid = new SecurityIdentifier(appContainerSid);

            // Per-seat root: a brand-new GUID directory under %TEMP% with a
            // protected DACL of exactly SYSTEM/caller full control + this seat
            // SID RX/traverse. No shared persistent directory is re-ACL'd and
            // no ACEs accumulate across seats. Ancestor reparse points on the
            // pre-existing %TEMP% path would let an attacker redirect the seat;
            // reject that layout rather than trust it.
            AssertNoReparseAncestors(Path.GetTempPath());
            string seat = Path.Combine(Path.GetTempPath(), "RaArena-Seat-" + Guid.NewGuid().ToString("N"));
            FileSystemAclExtensions.Create(new DirectoryInfo(seat), SandboxAcls.SeatAcl(seatSid));
            res.SeatDirectory = seat;
            string snapshot = Path.Combine(seat, "bot.exe");
            File.Copy(executable, snapshot);
            new FileInfo(snapshot).SetAccessControl(SandboxAcls.FileAcl(seatSid));

            // Re-verify the hash of the bytes actually on the exec path, after
            // the copy: a swapped-in image is rejected before the child exists.
            using (var image = File.OpenRead(snapshot))
            {
                string actual = Convert.ToHexString(SHA256.HashData(image));
                if (!string.Equals(actual, expectedSha256, StringComparison.OrdinalIgnoreCase))
                    throw new InvalidDataException("Sandbox snapshot SHA-256 mismatch");
            }

            if (wasm is not null)
            {
                string module = Path.Combine(seat, "bot.wasm");
                using (var file = new FileStream(module, FileMode.CreateNew, FileAccess.Write, FileShare.None))
                    file.Write(wasm.Bytes);
                new FileInfo(module).SetAccessControl(SandboxAcls.FileAcl(seatSid));
                using var handle = File.OpenRead(module);
                if (!Convert.ToHexString(SHA256.HashData(handle)).Equals(wasm.ModuleHash, StringComparison.OrdinalIgnoreCase))
                    throw new InvalidDataException("Sandbox module SHA-256 mismatch");
            }

            // Separate pipes for stdout (protocol) and stderr (private output).
            CreateInheritablePipe(res, childRead: true, out IntPtr stdinRead, out IntPtr stdinWrite);
            CreateInheritablePipe(res, childRead: false, out IntPtr stdoutRead, out IntPtr stdoutWrite);
            CreateInheritablePipe(res, childRead: false, out IntPtr stderrRead, out IntPtr stderrWrite);

            IntPtr job = SandboxNative.CreateJobObjectW(IntPtr.Zero, null);
            if (job == IntPtr.Zero) throw new Win32Exception(Marshal.GetLastWin32Error());
            res.Job = job;
            var limits = new Native.JOBOBJECT_EXTENDED_LIMIT_INFORMATION();
            limits.BasicLimitInformation.LimitFlags =
                Native.JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
                | Native.JOB_OBJECT_LIMIT_ACTIVE_PROCESS
                | Native.JOB_OBJECT_LIMIT_PROCESS_MEMORY
                | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION;
            limits.BasicLimitInformation.ActiveProcessLimit = 1;
            limits.ProcessMemoryLimit = new UIntPtr(unchecked((ulong)memoryMb * 1024 * 1024));
            if (!Native.SetInformationJobObject(job, Native.JobObjectExtendedLimitInformation,
                    ref limits, (uint)Marshal.SizeOf<Native.JOBOBJECT_EXTENDED_LIMIT_INFORMATION>()))
                throw new Win32Exception(Marshal.GetLastWin32Error());

            IntPtr attributeList = IntPtr.Zero;
            IntPtr valueBuffer = IntPtr.Zero;
            IntPtr environment = IntPtr.Zero;
            bool attributesInitialized = false;
            var startupInfoEx = new SandboxNative.STARTUPINFOEXW();
            try
            {
                var size = UIntPtr.Zero;
                SandboxNative.InitializeProcThreadAttributeList(IntPtr.Zero, AttributeCount, 0, ref size);
                attributeList = Marshal.AllocHGlobal((nint)size);
                if (!SandboxNative.InitializeProcThreadAttributeList(attributeList, AttributeCount, 0, ref size))
                    throw new Win32Exception(Marshal.GetLastWin32Error());
                attributesInitialized = true;

                int structSize = Marshal.SizeOf<SandboxNative.SECURITY_CAPABILITIES>();
                valueBuffer = Marshal.AllocHGlobal(structSize + HandleListBytes + DwordBytes + DwordBytes + Dword64Bytes);
                var caps = new SandboxNative.SECURITY_CAPABILITIES
                {
                    AppContainerSid = appContainerSid,
                    Capabilities = IntPtr.Zero, // zero capabilities: no internetClient, nothing
                    CapabilityCount = 0,
                    Reserved = 0,
                };
                Marshal.StructureToPtr(caps, valueBuffer, false);
                UpdateAttribute(attributeList, SandboxNative.PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES,
                    valueBuffer, (nuint)structSize);

                int offset = structSize;
                Marshal.WriteIntPtr(valueBuffer, offset, stdinRead);
                Marshal.WriteIntPtr(valueBuffer, offset + IntPtr.Size, stdoutWrite);
                Marshal.WriteIntPtr(valueBuffer, offset + 2 * IntPtr.Size, stderrWrite);
                UpdateAttribute(attributeList, SandboxNative.PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
                    valueBuffer + offset, (nuint)HandleListBytes);
                offset += HandleListBytes;

                Marshal.WriteInt32(valueBuffer, offset, PROCESS_CREATION_CHILD_PROCESS_RESTRICTED);
                UpdateAttribute(attributeList, SandboxNative.PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY,
                    valueBuffer + offset, DwordBytes);
                offset += DwordBytes;

                Marshal.WriteInt32(valueBuffer, offset, PROCESS_CREATION_ALL_APPLICATION_PACKAGES_OPT_OUT);
                UpdateAttribute(attributeList, SandboxNative.PROC_THREAD_ATTRIBUTE_ALL_APPLICATION_PACKAGES_POLICY,
                    valueBuffer + offset, DwordBytes);
                offset += DwordBytes;

                Marshal.WriteInt64(valueBuffer, offset, unchecked((long)MitigationPolicy));
                UpdateAttribute(attributeList, SandboxNative.PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY,
                    valueBuffer + offset, Dword64Bytes);

                // Scrubbed block: no parent variables are inherited; TEMP/TMP/
                // profile paths all point inside the read-only seat so even
                // well-meaning writers fail closed instead of touching the host
                // profile. PATH covers only System32 and Windows.
                byte[] block = EnvironmentBlock(seat);
                environment = Marshal.AllocHGlobal(block.Length);
                Marshal.Copy(block, 0, environment, block.Length);

                var startup = new Native.STARTUPINFOW
                {
                    cb = (uint)Marshal.SizeOf<SandboxNative.STARTUPINFOEXW>(),
                    dwFlags = STARTF_USESTDHANDLES,
                    hStdInput = stdinRead,
                    hStdOutput = stdoutWrite,
                    hStdError = stderrWrite,
                };
                startupInfoEx.StartupInfo = startup;
                startupInfoEx.lpAttributeList = attributeList;

                var command = new StringBuilder("\"" + snapshot + "\"", snapshot.Length + 4);
                if (wasm is not null && cpuMetered) command.Append(" --arena");
                if (!SandboxNative.CreateProcessW(snapshot, command, IntPtr.Zero, IntPtr.Zero,
                        bInheritHandles: true,
                        // Use the explicit stdio pipes without a console. On
                        // Server 2025 CREATE_NO_WINDOW failed before entry with
                        // STATUS_DLL_INIT_FAILED; DETACHED_PROCESS avoids that.
                        Native.CREATE_SUSPENDED | DETACHED_PROCESS
                            | EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT,
                        environment, seat, ref startupInfoEx, out Native.PROCESS_INFORMATION info))
                    throw new Win32Exception(Marshal.GetLastWin32Error());
                res.ProcessHandle = info.hProcess;
                res.ThreadHandle = info.hThread;
                res.ChildProcessId = (int)info.dwProcessId;

                // Confine before any bot instruction runs.
                if (!Native.AssignProcessToJobObject(job, info.hProcess))
                {
                    int win32Error = Marshal.GetLastWin32Error();
                    Native.TerminateProcess(info.hProcess, 1);
                    throw new Win32Exception(win32Error);
                }
                if (Native.ResumeThread(info.hThread) == uint.MaxValue)
                {
                    int win32Error = Marshal.GetLastWin32Error();
                    Native.TerminateJobObject(job, 1);
                    throw new Win32Exception(win32Error);
                }
                CloseTracked(res, info.hThread);
                res.ThreadHandle = IntPtr.Zero;

                // Parent must drop its copies of the child ends or EOF never
                // reaches the reader on the far side.
                CloseTracked(res, stdinRead);
                CloseTracked(res, stdoutWrite);
                CloseTracked(res, stderrWrite);
            }
            finally
            {
                if (appContainerSid != IntPtr.Zero)
                {
                    SandboxNative.FreeSid(appContainerSid);
                    res.AppContainerSid = IntPtr.Zero;
                }
                if (attributeList != IntPtr.Zero)
                {
                    if (attributesInitialized) SandboxNative.DeleteProcThreadAttributeList(attributeList);
                    Marshal.FreeHGlobal(attributeList);
                }
                if (valueBuffer != IntPtr.Zero) Marshal.FreeHGlobal(valueBuffer);
                if (environment != IntPtr.Zero) Marshal.FreeHGlobal(environment);
            }

            try
            {
                // The seat SID is gone from our token but we created the
                // process, so PROCESS_ALL_ACCESS reopening stays available and
                // TotalProcessorTime/QueryProcessCycleTime keep working.
                res.Process = System.Diagnostics.Process.GetProcessById(res.ChildProcessId);
            }
            catch (Exception e) when (e is ArgumentException or InvalidOperationException
                or Win32Exception or NotSupportedException)
            {
                string status = SandboxNative.GetExitCodeProcess(res.ProcessHandle, out uint exitCode)
                    ? $" (native status 0x{exitCode:X8})" : "";
                throw new InvalidOperationException(
                    "sandboxed child could not be reopened for CPU/exit accounting" + status, e);
            }

            var input = OwnedStream(res, stdinWrite, FileAccess.Write);
            var output = OwnedStream(res, stdoutRead, FileAccess.Read);
            var error = OwnedStream(res, stderrRead, FileAccess.Read);
            return new WindowsCppSandbox(res.Process!, input, output, error, seat, res);
        }
        catch
        {
            res.Dispose();
            throw;
        }
    }

    /// <summary>
    /// Kill the job tree, close the pipe ends and process view, wait briefly
    /// for the image to release its files, then remove the seat directory and
    /// the AppContainer profile. Unknown-SID profile deletion is ignored.
    /// </summary>
    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool QueryInformationJobObject(IntPtr job, int infoClass,
        out Native.JOBOBJECT_EXTENDED_LIMIT_INFORMATION info, uint length, IntPtr returned);

    internal ulong? PeakCommitBytes => QueryInformationJobObject(_resources.Job,
        Native.JobObjectExtendedLimitInformation, out var info,
        (uint)Marshal.SizeOf<Native.JOBOBJECT_EXTENDED_LIMIT_INFORMATION>(), IntPtr.Zero)
        ? info.PeakProcessMemoryUsed.ToUInt64() : null;

    public void Dispose() => _resources.Dispose();

    internal int NativeExitCode() => SandboxNative.GetExitCodeProcess(_resources.ProcessHandle, out uint code)
        ? unchecked((int)code) : throw new Win32Exception(Marshal.GetLastWin32Error());

    /// <summary>
    /// %TEMP% ancestors must be plain directories: a junction/symlink on the
    /// walk would let the seat land somewhere unexpected (and make cleanup
    /// follow a link). Cheap defence for the parent-side file operations.
    /// </summary>
    private static void AssertNoReparseAncestors(string tempPath)
    {
        for (DirectoryInfo? path = new(tempPath); path is not null; path = path.Parent)
        {
            if ((File.GetAttributes(path.FullName) & (FileAttributes.Directory | FileAttributes.ReparsePoint)) != FileAttributes.Directory)
                throw new InvalidOperationException("TEMP must have normal, readable directory ancestors: " + path.FullName);
        }
    }

    private const int AttributeCount = 5;
    private const uint STARTF_USESTDHANDLES = 0x00000100;
    private const uint DETACHED_PROCESS = 0x00000008;
    private const uint EXTENDED_STARTUPINFO_PRESENT = 0x00080000;
    private const uint CREATE_UNICODE_ENVIRONMENT = 0x00000400;
    private const uint JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION = 0x00000400;
    private const int PROCESS_CREATION_ALL_APPLICATION_PACKAGES_OPT_OUT = 0x00000001;
    private const int PROCESS_CREATION_CHILD_PROCESS_RESTRICTED = 0x00000001;
    private const uint PipeBufferBytes = 65536;
    private static readonly int HandleListBytes = 3 * IntPtr.Size;
    private const int DwordBytes = 4;
    private const int Dword64Bytes = 8;

    // winbase.h PROCESS_CREATION_MITIGATION_POLICY_* bitfield encodings.
    private const ulong MitigationPolicy =
        PROCESS_CREATION_MITIGATION_POLICY_SEHOP_ENABLE
        | PROCESS_CREATION_MITIGATION_POLICY_STRICT_HANDLE_CHECKS_ALWAYS_ON
        | PROCESS_CREATION_MITIGATION_POLICY_WIN32K_SYSTEM_CALL_DISABLE_ALWAYS_ON
        | PROCESS_CREATION_MITIGATION_POLICY_IMAGE_LOAD_NO_REMOTE_ALWAYS_ON
        | PROCESS_CREATION_MITIGATION_POLICY_IMAGE_LOAD_NO_LOW_LABEL_ALWAYS_ON
        | PROCESS_CREATION_MITIGATION_POLICY_IMAGE_LOAD_PREFER_SYSTEM32_ALWAYS_ON;

    private const ulong PROCESS_CREATION_MITIGATION_POLICY_SEHOP_ENABLE = 0x4;
    private const ulong PROCESS_CREATION_MITIGATION_POLICY_STRICT_HANDLE_CHECKS_ALWAYS_ON = 1UL << 24;
    private const ulong PROCESS_CREATION_MITIGATION_POLICY_WIN32K_SYSTEM_CALL_DISABLE_ALWAYS_ON = 1UL << 28;
    private const ulong PROCESS_CREATION_MITIGATION_POLICY_IMAGE_LOAD_NO_REMOTE_ALWAYS_ON = 1UL << 52;
    private const ulong PROCESS_CREATION_MITIGATION_POLICY_IMAGE_LOAD_NO_LOW_LABEL_ALWAYS_ON = 1UL << 56;
    private const ulong PROCESS_CREATION_MITIGATION_POLICY_IMAGE_LOAD_PREFER_SYSTEM32_ALWAYS_ON = 1UL << 60;

    private static void UpdateAttribute(IntPtr list, uint attribute, IntPtr value, nuint size)
    {
        if (!SandboxNative.UpdateProcThreadAttribute(list, 0, new UIntPtr(attribute), value, size,
                IntPtr.Zero, IntPtr.Zero))
            throw new Win32Exception(Marshal.GetLastWin32Error());
    }

    private static void CreateInheritablePipe(SandboxResources res, bool childRead,
        out IntPtr readEnd, out IntPtr writeEnd)
    {
        var attrs = new SandboxNative.SECURITY_ATTRIBUTES
        {
            nLength = (uint)Marshal.SizeOf<SandboxNative.SECURITY_ATTRIBUTES>(),
            bInheritHandle = false,
        };
        if (!SandboxNative.CreatePipe(out readEnd, out writeEnd, ref attrs, PipeBufferBytes))
            throw new Win32Exception(Marshal.GetLastWin32Error());
        res.Track(readEnd);
        res.Track(writeEnd);
        IntPtr childEnd = childRead ? readEnd : writeEnd;
        IntPtr parentEnd = childRead ? writeEnd : readEnd;
        if (!SandboxNative.SetHandleInformation(childEnd, SandboxNative.HANDLE_FLAG_INHERIT,
                SandboxNative.HANDLE_FLAG_INHERIT))
            throw new Win32Exception(Marshal.GetLastWin32Error());
        _ = parentEnd; // stays non-inheritable
    }

    private static void CloseTracked(SandboxResources res, IntPtr handle)
    {
        if (handle == IntPtr.Zero) return;
        Native.CloseHandle(handle);
        res.Untrack(handle);
    }

    private static FileStream OwnedStream(SandboxResources res, IntPtr handle, FileAccess access)
    {
        res.Untrack(handle); // the FileStream owns it from here
        var stream = new FileStream(new Microsoft.Win32.SafeHandles.SafeFileHandle(handle, ownsHandle: true),
            access, bufferSize: 4096, isAsync: false);
        res.TrackStream(stream); // deterministic teardown even if callers forget
        return stream;
    }

    private static byte[] EnvironmentBlock(string seat)
    {
        string systemRoot = Environment.GetEnvironmentVariable("SystemRoot")
            ?? Path.Combine(Environment.GetEnvironmentVariable("SystemDrive") ?? "C:", "Windows");
        string systemDrive = Environment.GetEnvironmentVariable("SystemDrive") ?? "C:";
        var entries = new SortedDictionary<string, string>(StringComparer.OrdinalIgnoreCase)
        {
            ["APPDATA"] = seat,
            ["ComSpec"] = Path.Combine(systemRoot, "System32", "cmd.exe"),
            ["LOCALAPPDATA"] = seat,
            ["OS"] = "Windows_NT",
            ["PATH"] = Path.Combine(systemRoot, "System32") + ";" + systemRoot,
            ["PATHEXT"] = ".COM;.EXE;.BAT;.CMD",
            ["PROCESSOR_ARCHITECTURE"] = Environment.GetEnvironmentVariable("PROCESSOR_ARCHITECTURE") ?? "AMD64",
            ["SystemDrive"] = systemDrive,
            ["SystemRoot"] = systemRoot,
            ["TEMP"] = seat,
            ["TMP"] = seat,
            ["USERPROFILE"] = seat,
            ["windir"] = systemRoot,
        };
        var chars = new List<char>();
        foreach (var pair in entries)
        {
            chars.AddRange((pair.Key + "=" + pair.Value).ToCharArray());
            chars.Add('\0');
        }
        chars.Add('\0');
        return Encoding.Unicode.GetBytes(chars.ToArray());
    }

    /// <summary>
    /// Cleanup ownership: every handle, the job, the seat directory and the
    /// profile live here so failure paths and Dispose share one teardown.
    /// </summary>
    private sealed class SandboxResources : IDisposable
    {
        internal IntPtr Job;
        internal IntPtr ProcessHandle;
        internal IntPtr ThreadHandle;
        internal IntPtr AppContainerSid;
        internal int ChildProcessId;
        internal System.Diagnostics.Process? Process;
        internal string? SeatDirectory;
        internal string? ProfileName;
        private readonly List<IntPtr> _handles = new(8);
        private readonly List<Stream> _streams = new(3);
        private int _disposed;

        internal void Track(IntPtr handle) => _handles.Add(handle);
        internal void Untrack(IntPtr handle) => _handles.Remove(handle);
        internal void TrackStream(Stream stream) => _streams.Add(stream);

        public void Dispose()
        {
            if (Interlocked.Exchange(ref _disposed, 1) != 0) return;
            // Terminate first so children cannot outlive the seat, then drop
            // our copies of every handle and stream before unlinking files.
            if (Job != IntPtr.Zero)
            {
                Native.TerminateJobObject(Job, 1);
                Native.WaitForSingleObject(ProcessHandle == IntPtr.Zero ? Job : ProcessHandle, 2000);
                Native.CloseHandle(Job);
                Job = IntPtr.Zero;
            }
            foreach (Stream stream in _streams)
            {
                try { stream.Dispose(); } catch { /* best-effort teardown */ }
            }
            _streams.Clear();
            try { Process?.Dispose(); } catch { /* best-effort teardown */ }
            Process = null;
            if (ProcessHandle != IntPtr.Zero)
            {
                Native.CloseHandle(ProcessHandle);
                ProcessHandle = IntPtr.Zero;
            }
            if (ThreadHandle != IntPtr.Zero)
            {
                Native.CloseHandle(ThreadHandle);
                ThreadHandle = IntPtr.Zero;
            }
            foreach (IntPtr handle in _handles)
                if (handle != IntPtr.Zero) Native.CloseHandle(handle);
            _handles.Clear();
            if (AppContainerSid != IntPtr.Zero)
            {
                SandboxNative.FreeSid(AppContainerSid);
                AppContainerSid = IntPtr.Zero;
            }
            if (SeatDirectory is { } seat)
            {
                try { Directory.Delete(seat, recursive: true); } catch { /* best-effort teardown */ }
            }
            if (ProfileName is { } profile)
            {
                int hr = SandboxNative.DeleteAppContainerProfile(profile);
                _ = hr; // ERROR_FILE_NOT_FOUND-style cleanup misses are fine
            }
        }
    }

    /// <summary>Extra P/Invoke surface; shares structs/consts with Native where it can.</summary>
    private static class SandboxNative
    {
        // winbase.h ProcThreadAttributeValue(...) encodings.
        internal const uint PROC_THREAD_ATTRIBUTE_HANDLE_LIST = 0x00020002;
        internal const uint PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY = 0x00020007;
        internal const uint PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES = 0x00020009;
        internal const uint PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY = 0x0002000E;
        internal const uint PROC_THREAD_ATTRIBUTE_ALL_APPLICATION_PACKAGES_POLICY = 0x0002000F;

        internal const uint HANDLE_FLAG_INHERIT = 0x00000001;

        [StructLayout(LayoutKind.Sequential)]
        internal struct SECURITY_CAPABILITIES
        {
            internal IntPtr AppContainerSid;
            internal IntPtr Capabilities; // PSID_AND_ATTRIBUTES[]
            internal int CapabilityCount;
            internal int Reserved;
        }

        [StructLayout(LayoutKind.Sequential)]
        internal struct SECURITY_ATTRIBUTES
        {
            internal uint nLength;
            internal IntPtr lpSecurityDescriptor;
            [MarshalAs(UnmanagedType.Bool)]
            internal bool bInheritHandle;
        }

        [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
        internal struct STARTUPINFOEXW
        {
            internal Native.STARTUPINFOW StartupInfo;
            internal IntPtr lpAttributeList;
        }

        [DllImport("userenv.dll", CharSet = CharSet.Unicode, ExactSpelling = true)]
        internal static extern int CreateAppContainerProfile(string pszAppContainerName,
            string pszDisplayName, string? pszDescription, IntPtr pCapabilities,
            int dwCapabilityCount, out IntPtr ppSidAppContainerSid);

        [DllImport("userenv.dll", CharSet = CharSet.Unicode, ExactSpelling = true)]
        internal static extern int DeleteAppContainerProfile(string pszAppContainerName);

        // CreateAppContainerProfile specifies FreeSid for the returned buffer.
        [DllImport("advapi32.dll", ExactSpelling = true)]
        internal static extern IntPtr FreeSid(IntPtr sid);

        [DllImport("kernel32.dll", SetLastError = true)]
        internal static extern bool GetExitCodeProcess(IntPtr process, out uint exitCode);

        [DllImport("kernel32.dll", SetLastError = true)]
        internal static extern bool CreatePipe(out IntPtr hReadPipe, out IntPtr hWritePipe,
            ref SECURITY_ATTRIBUTES lpPipeAttributes, uint nSize);

        [DllImport("kernel32.dll", SetLastError = true)]
        internal static extern bool SetHandleInformation(IntPtr hObject, uint dwMask, uint dwFlags);

        [DllImport("kernel32.dll", SetLastError = true)]
        internal static extern bool InitializeProcThreadAttributeList(IntPtr lpAttributeList,
            int dwAttributeCount, int dwFlags, ref UIntPtr lpSize);

        [DllImport("kernel32.dll", SetLastError = true)]
        internal static extern bool UpdateProcThreadAttribute(IntPtr lpAttributeList, uint dwFlags,
            UIntPtr attribute, IntPtr lpValue, nuint cbSize, IntPtr lpPreviousValue,
            IntPtr lpReturnSize);

        [DllImport("kernel32.dll")]
        internal static extern void DeleteProcThreadAttributeList(IntPtr lpAttributeList);

        [DllImport("kernel32.dll", CharSet = CharSet.Unicode, ExactSpelling = true,
            SetLastError = true)]
        internal static extern bool CreateProcessW(string lpApplicationName,
            StringBuilder lpCommandLine, IntPtr lpProcessAttributes, IntPtr lpThreadAttributes,
            bool bInheritHandles, uint dwCreationFlags, IntPtr lpEnvironment,
            string lpCurrentDirectory, ref STARTUPINFOEXW lpStartupInfoEx,
            out Native.PROCESS_INFORMATION lpProcessInformation);

        [DllImport("kernel32.dll", SetLastError = true)]
        internal static extern IntPtr CreateJobObjectW(IntPtr lpJobAttributes, string? lpName);
    }
}

/// <summary>Protected DACLs for the sandbox root, seat directory and image copy.</summary>
[SupportedOSPlatform("windows")]
internal static class SandboxAcls
{
    private static SecurityIdentifier SystemSid() => new("S-1-5-18");

    private static SecurityIdentifier Self() =>
        WindowsIdentity.GetCurrent().User
        ?? throw new InvalidOperationException("current user SID unavailable");

    /// <summary>
    /// Protected DACL for a fresh per-seat directory: SYSTEM and the caller
    /// get full control (cleanup only); the seat SID gets read+execute only.
    /// </summary>
    internal static DirectorySecurity SeatAcl(SecurityIdentifier seatSid)
    {
        var acl = new DirectorySecurity();
        acl.SetAccessRuleProtection(isProtected: true, preserveInheritance: false);
        acl.AddAccessRule(Rule(SystemSid(), FileSystemRights.FullControl));
        acl.AddAccessRule(Rule(Self(), FileSystemRights.FullControl));
        acl.AddAccessRule(new FileSystemAccessRule(seatSid,
            FileSystemRights.ReadAndExecute | FileSystemRights.Traverse,
            InheritanceFlags.None, PropagationFlags.None, AccessControlType.Allow));
        return acl;
    }

    internal static FileSecurity FileAcl(SecurityIdentifier seatSid)
    {
        var acl = new FileSecurity();
        acl.SetAccessRuleProtection(isProtected: true, preserveInheritance: false);
        acl.AddAccessRule(Rule(SystemSid(), FileSystemRights.FullControl));
        acl.AddAccessRule(Rule(Self(), FileSystemRights.FullControl));
        acl.AddAccessRule(new FileSystemAccessRule(seatSid, FileSystemRights.ReadAndExecute,
            InheritanceFlags.None, PropagationFlags.None, AccessControlType.Allow));
        return acl;
    }

    private static FileSystemAccessRule Rule(SecurityIdentifier sid, FileSystemRights rights) =>
        new(sid, rights, InheritanceFlags.None, PropagationFlags.None, AccessControlType.Allow);
}

/*
 * Host risks / items to verify before relying on the seat (untested here —
 * this implementation is conservative and fails closed, but has not been run):
 *
 *  - Requires Windows 10 1709+ (PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY,
 *    JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION). Older hosts fail at startup.
 *  - Reachability of the seat dir relies on bypass-traverse-checking plus the
 *    explicit traverse+RX ACE for the seat SID; if the host strips
 *    SeChangeNotifyPrivilege from AppContainer tokens, CreateProcessW image
 *    mapping fails. Needs a live smoke test.
 *  - AssignProcessToJobObject fails with ERROR_ACCESS_DENIED on hosts already
 *    inside a job that forbids nested jobs (nested-job hosts work). Any failure
 *    is fatal and cleaned up — there is no unsandboxed fallback.
 *  - Child-process restriction and ACTIVE_PROCESS_LIMIT=1 mean the bot binary
 *    must be fully self-contained in one process; no helpers, no cmd.
 *  - The snapshot contains bot.exe and, for WASM only, bot.wasm. Payloads needing
 *    bundled DLLs/data require extending the snapshot copy + ACL step.
 *  - Process.GetProcessById must reopen the AppContainer child for
 *    TotalProcessorTime; if a hardened host denies it, startup fails rather
 *    than running unaccounted. Needs live verification.
 *  - Anonymous-pipe FileStreams are created sync; callers doing long writes
 *    should use Task.Run/WriteAsync-as-async-over-sync like BotSession does.
 *  - AppContainer tokens can still open objects ACL'd to "Everyone"; true
 *    isolation depends on the host layout. Old Win10 issues around
 *    AppContainer + bypassed traverse are host-fixed.
 *  - If Dispose is skipped (host kill), the per-seat directory and its
 *    AppContainer profile remain; deleted SIDs are inert, but a maintenance
 *    sweep should clear stale RaArena-Seat-* profiles and directories.
 *  - The reparse-ancestor check covers %TEMP% junctions but does not defend
 *    the *source* exe path; hash re-verification after the copy is the guard
 *    there.
 */
