// Windows runtime primitives for the native YR engine and bot workers.
//
// Only Win32 kernel/user APIs are used; the game process contents are never
// inspected. Off-Windows hosts throw PlatformNotSupportedException.

using System.ComponentModel;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Runtime.Versioning;
using System.Text;

namespace RaArena;

/// <summary>A private Win32 desktop created via CreateDesktopW. Owns the handle.</summary>
[SupportedOSPlatform("windows")]
public sealed class GameDesktop : IDisposable
{
    private IntPtr _handle;

    internal GameDesktop(IntPtr handle, string name)
    {
        _handle = handle;
        Name = name;
    }

    /// <summary>Desktop name, e.g. "RaArena-&lt;32 hex chars&gt;".</summary>
    public string Name { get; }

    /// <summary>CloseDesktop; any processes still on this desktop are closed by their jobs.</summary>
    public void Dispose()
    {
        IntPtr handle = Interlocked.Exchange(ref _handle, IntPtr.Zero);
        if (handle != IntPtr.Zero)
            Native.CloseDesktop(handle);
    }
}

/// <summary>
/// A native launcher started suspended on a Win32 desktop inside a
/// kill-on-close Job object.
/// </summary>
[SupportedOSPlatform("windows")]
public sealed class GameProcess : IDisposable
{
    private IntPtr _process;
    private IntPtr _job;
    private uint _launcherPid;
    private uint _gamePid;
    private IntPtr _hwnd;
    private bool _raised;

    internal GameProcess(IntPtr process, IntPtr job, uint launcherPid)
    {
        _process = process;
        _job = job;
        _launcherPid = launcherPid;
    }

    /// <summary>True once the launcher has exited.</summary>
    public bool HasExited
    {
        get
        {
            IntPtr process = _process;
            return process == IntPtr.Zero
                || Native.WaitForSingleObject(process, 0) != Native.WAIT_TIMEOUT;
        }
    }

    /// <summary>
    /// PID of the single GAMEMD.EXE child of this seat's launcher
    /// (winui.game_child), or null until it exists. Never inspects any other
    /// process's contents.
    /// </summary>
    public int? GamePid
    {
        get
        {
            if (_gamePid != 0)
                return (int)_gamePid;
            if (HasExited)
                return null;
            uint? found = WindowsRuntime.FindGameChild(_launcherPid);
            if (found is uint pid)
            {
                _gamePid = pid;
                return (int)pid;
            }
            return null;
        }
    }

    /// <summary>PID of the launched Syringe process itself.</summary>
    internal int LauncherPid => (int)_launcherPid;

    /// <summary>
    /// observer.VisibleGame.ready: find the one "Yuri's Revenge" top-level
    /// window owned by the game PID, raise it to the top of the normal layer
    /// without stealing focus, then disable physical input. Must be called
    /// from a thread attached to the desktop the window lives on.
    /// </summary>
    public bool TryShowReadOnlyWindow()
    {
        if (HasExited)
            return false;
        if (_gamePid == 0 && GamePid is null)
            return false;
        if (_hwnd == IntPtr.Zero || !Native.IsWindow(_hwnd))
        {
            var found = new List<IntPtr>(2);
            uint gamePid = _gamePid;
            bool Collect(IntPtr hwnd, IntPtr _)
            {
                if (Native.GetWindowThreadProcessId(hwnd, out uint pid) != 0 && pid == gamePid)
                {
                    var cls = new StringBuilder(128);
                    if (Native.GetClassNameW(hwnd, cls, cls.Capacity) > 0
                        && cls.ToString() == "Yuri's Revenge")
                        found.Add(hwnd);
                }
                return true;
            }
            Native.EnumWindowsProc collect = Collect;
            Native.EnumWindows(collect, IntPtr.Zero);
            GC.KeepAlive(collect);
            if (found.Count != 1)
            {
                _hwnd = IntPtr.Zero;
                return false;
            }
            _hwnd = found[0];
            if (!_raised)
            {
                // Raise just this window in the regular layer, never activating it:
                // HWND_TOP + SWP_NOSIZE|SWP_NOMOVE|SWP_NOACTIVATE|SWP_SHOWWINDOW|SWP_ASYNCWINDOWPOS.
                Native.SetWindowPos(_hwnd, IntPtr.Zero, 0, 0, 0, 0, 0x4053);
                _raised = true;
            }
        }
        // Re-verify ownership: the window must still belong to the game process.
        if (Native.GetWindowThreadProcessId(_hwnd, out uint owner) == 0 || owner != _gamePid)
        {
            _hwnd = IntPtr.Zero;
            return false;
        }
        if (Native.IsWindowEnabled(_hwnd))
            Native.EnableWindow(_hwnd, false);
        return Native.IsWindowVisible(_hwnd) && !Native.IsWindowEnabled(_hwnd);
    }

    /// <summary>TerminateJobObject then close process + job handles (PrivateProcess.close).</summary>
    public void Dispose()
    {
        IntPtr job = Interlocked.Exchange(ref _job, IntPtr.Zero);
        if (job != IntPtr.Zero)
        {
            Native.TerminateJobObject(job, 1);
            Native.CloseHandle(job);
        }
        IntPtr process = Interlocked.Exchange(ref _process, IntPtr.Zero);
        if (process != IntPtr.Zero)
        {
            // Let the old launcher release its working-directory files before
            // the tournament reuses this seat for the next match.
            Native.WaitForSingleObject(process, 2000);
            Native.CloseHandle(process);
        }
        _launcherPid = 0;
        _hwnd = IntPtr.Zero;
    }
}

[SupportedOSPlatform("windows")]
internal static class WindowsRuntime
{
    internal static bool TryProcessCycles(Process process, out ulong cycles)
    {
        try { return Native.QueryProcessCycleTime(process.SafeHandle, out cycles); }
        catch (Exception e) when (e is InvalidOperationException or Win32Exception)
        {
            cycles = 0;
            return false;
        }
    }
    private const uint ERROR_NO_MORE_FILES = 18;

    private static void EnsureWindows()
    {
        if (!OperatingSystem.IsWindows())
            throw new PlatformNotSupportedException("the native YR engine requires Windows");
    }

    /// <summary>desk.PrivateDesktop: CreateDesktopW on a unique unswitched desktop.</summary>
    public static GameDesktop OpenDesktop()
    {
        EnsureWindows();
        string name = "RaArena-" + Guid.NewGuid().ToString("N");
        IntPtr handle = Native.CreateDesktopW(name, null, IntPtr.Zero, 0,
            Native.DESKTOP_ALL_ACCESS, IntPtr.Zero);
        if (handle == IntPtr.Zero)
            throw new Win32Exception(Marshal.GetLastWin32Error());
        return new GameDesktop(handle, name);
    }

    /// <summary>
    /// desk.interactive_desktop: name of the desktop bound to the calling
    /// thread (e.g. "Default"). Pass to Start for the visible spectate seat.
    /// </summary>
    public static string CurrentDesktop()
    {
        EnsureWindows();
        IntPtr desktop = Native.GetThreadDesktop(Native.GetCurrentThreadId());
        var buffer = new StringBuilder(260);
        uint needed;
        if (desktop == IntPtr.Zero
            || !Native.GetUserObjectInformationW(desktop, Native.UOI_NAME, buffer,
                (uint)buffer.Capacity * 2, out needed))
            throw new Win32Exception(Marshal.GetLastWin32Error());
        return buffer.ToString();
    }

    /// <summary>
    /// desk.spawn_on_desktop: CreateProcessW suspended on STARTUPINFO.lpDesktop,
    /// assigned to a fresh kill-on-close Job, then ResumeThread. Returns the
    /// owning GameProcess.
    /// </summary>
    public static GameProcess Start(string executable, string workingDirectory,
        IReadOnlyList<string> args, string desktop)
    {
        EnsureWindows();
        ArgumentException.ThrowIfNullOrEmpty(executable);
        ArgumentException.ThrowIfNullOrEmpty(workingDirectory);
        ArgumentNullException.ThrowIfNull(args);
        ArgumentException.ThrowIfNullOrEmpty(desktop);

        IntPtr job = Native.CreateJobObjectW(IntPtr.Zero, null);
        if (job == IntPtr.Zero)
            throw new Win32Exception(Marshal.GetLastWin32Error());
        try
        {
            var limits = new Native.JOBOBJECT_EXTENDED_LIMIT_INFORMATION();
            limits.BasicLimitInformation.LimitFlags = Native.JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if (!Native.SetInformationJobObject(job, Native.JobObjectExtendedLimitInformation,
                    ref limits, (uint)Marshal.SizeOf<Native.JOBOBJECT_EXTENDED_LIMIT_INFORMATION>()))
                throw new Win32Exception(Marshal.GetLastWin32Error());

            var startup = new Native.STARTUPINFOW
            {
                cb = (uint)Marshal.SizeOf<Native.STARTUPINFOW>(),
                lpDesktop = desktop,
            };
            var argv = new List<string>(args.Count + 1) { executable };
            argv.AddRange(args);
            string commandLine = CommandLine(argv);
            var command = new StringBuilder(commandLine, commandLine.Length + 1);
            if (!Native.CreateProcessW(executable, command, IntPtr.Zero, IntPtr.Zero, false,
                    Native.CREATE_NO_WINDOW | Native.CREATE_SUSPENDED, IntPtr.Zero,
                    workingDirectory, ref startup, out Native.PROCESS_INFORMATION info))
                throw new Win32Exception(Marshal.GetLastWin32Error());
            bool running = false;
            try
            {
                if (!Native.AssignProcessToJobObject(job, info.hProcess)
                    || Native.ResumeThread(info.hThread) == uint.MaxValue)
                {
                    int error = Marshal.GetLastWin32Error();
                    Native.TerminateProcess(info.hProcess, 1);
                    throw new Win32Exception(error);
                }
                running = true;
                return new GameProcess(info.hProcess, job, info.dwProcessId);
            }
            finally
            {
                Native.CloseHandle(info.hThread);
                if (!running)
                    Native.CloseHandle(info.hProcess);
            }
        }
        catch
        {
            Native.CloseHandle(job);
            throw;
        }
    }

    /// <summary>
    /// Confine an already-started trusted executable worker in a Job object: kill the whole
    /// job when the returned handle is disposed, cap per-process committed
    /// memory at <paramref name="bytes"/>, and forbid subprocesses by limiting
    /// the job to a single active process. Breakaway rights are withheld.
    /// </summary>
    public static IDisposable LimitWorker(Process worker, long bytes)
    {
        EnsureWindows();
        ArgumentNullException.ThrowIfNull(worker);
        if (bytes <= 0)
            throw new ArgumentOutOfRangeException(nameof(bytes), "memory limit must be positive");

        IntPtr job = Native.CreateJobObjectW(IntPtr.Zero, null);
        if (job == IntPtr.Zero)
            throw new Win32Exception(Marshal.GetLastWin32Error());
        try
        {
            var limits = new Native.JOBOBJECT_EXTENDED_LIMIT_INFORMATION();
            limits.BasicLimitInformation.LimitFlags =
                Native.JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
                | Native.JOB_OBJECT_LIMIT_PROCESS_MEMORY
                | Native.JOB_OBJECT_LIMIT_ACTIVE_PROCESS;
            limits.ProcessMemoryLimit = new UIntPtr(unchecked((ulong)bytes));
            limits.BasicLimitInformation.ActiveProcessLimit = 1;
            if (!Native.SetInformationJobObject(job, Native.JobObjectExtendedLimitInformation,
                    ref limits, (uint)Marshal.SizeOf<Native.JOBOBJECT_EXTENDED_LIMIT_INFORMATION>()))
                throw new Win32Exception(Marshal.GetLastWin32Error());

            // Keep the worker process handle alive while assigning it.
            SafeHandle safe = worker.SafeHandle;
            bool added = false;
            try
            {
                safe.DangerousAddRef(ref added); // throws ObjectDisposedException if closed
                if (!Native.AssignProcessToJobObject(job, safe.DangerousGetHandle()))
                    throw new Win32Exception(Marshal.GetLastWin32Error());
            }
            finally
            {
                if (added)
                    safe.DangerousRelease();
            }
            return new WorkerLimit(job);
        }
        catch
        {
            Native.TerminateJobObject(job, 1);
            Native.CloseHandle(job);
            throw;
        }
    }

    /// <summary>winui.game_child: the single GAMEMD.EXE child of a launcher PID.</summary>
    internal static uint? FindGameChild(uint launcherPid)
    {
        EnsureWindows();
        IntPtr snapshot = Native.CreateToolhelp32Snapshot(Native.TH32CS_SNAPPROCESS, 0);
        if (snapshot == IntPtr.Zero || snapshot == Native.INVALID_HANDLE_VALUE)
            throw new Win32Exception(Marshal.GetLastWin32Error());
        try
        {
            var entry = new Native.PROCESSENTRY32W
            {
                dwSize = (uint)Marshal.SizeOf<Native.PROCESSENTRY32W>(),
            };
            if (!Native.Process32FirstW(snapshot, ref entry))
            {
                int error = Marshal.GetLastWin32Error();
                if (error == ERROR_NO_MORE_FILES)
                    return null; // empty snapshot, launcher has no child yet
                throw new Win32Exception(error);
            }
            var found = new List<uint>(2);
            do
            {
                if (entry.th32ParentProcessID == launcherPid
                    && string.Equals(entry.szExeFile, "gamemd.exe",
                        StringComparison.OrdinalIgnoreCase))
                    found.Add(entry.th32ProcessID);
            }
            while (Native.Process32NextW(snapshot, ref entry));
            if (found.Count > 1)
                throw new InvalidOperationException("launcher spawned multiple game processes");
            return found.Count == 1 ? found[0] : null;
        }
        finally
        {
            Native.CloseHandle(snapshot);
        }
    }

    /// <summary>MSVCRT quoting of an argv list.</summary>
    private static string CommandLine(IReadOnlyList<string> argv)
    {
        var result = new StringBuilder();
        for (int index = 0; index < argv.Count; index++)
        {
            if (index > 0)
                result.Append(' ');
            Quote(argv[index] ?? string.Empty, result);
        }
        return result.ToString();
    }

    private static void Quote(string arg, StringBuilder result)
    {
        bool needQuote = arg.Length == 0 || arg.IndexOfAny(QuoteChars) >= 0;
        var backslashes = new StringBuilder();
        if (needQuote)
            result.Append('"');
        foreach (char ch in arg)
        {
            if (ch == '\\')
            {
                backslashes.Append(ch);
            }
            else if (ch == '"')
            {
                result.Append(backslashes).Append(backslashes).Append('\\').Append('"');
                backslashes.Clear();
            }
            else
            {
                result.Append(backslashes).Append(ch);
                backslashes.Clear();
            }
        }
        if (needQuote)
            result.Append(backslashes).Append(backslashes).Append('"');
        else
            result.Append(backslashes);
    }

    private static readonly char[] QuoteChars = { ' ', '\t', '"' };

    private sealed class WorkerLimit : IDisposable
    {
        private IntPtr _job;

        internal WorkerLimit(IntPtr job) => _job = job;

        public void Dispose()
        {
            IntPtr job = Interlocked.Exchange(ref _job, IntPtr.Zero);
            if (job == IntPtr.Zero)
                return;
            Native.TerminateJobObject(job, 1); // KILL_ON_JOB_CLOSE also fires on close
            Native.CloseHandle(job);
        }
    }
}

/// <summary>Win32 P/Invoke surface used by WindowsRuntime/GameDesktop/GameProcess.</summary>
internal static class Native
{
    [DllImport("kernel32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    internal static extern bool QueryProcessCycleTime(Microsoft.Win32.SafeHandles.SafeProcessHandle process, out ulong cycles);

    internal const uint WAIT_TIMEOUT = 0x102;
    internal const uint CREATE_SUSPENDED = 0x00000004;
    internal const uint CREATE_NO_WINDOW = 0x08000000;
    internal const uint TH32CS_SNAPPROCESS = 0x00000002;
    internal const int UOI_NAME = 2;
    internal const int JobObjectExtendedLimitInformation = 9;
    internal const uint JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE = 0x00002000;
    internal const uint JOB_OBJECT_LIMIT_ACTIVE_PROCESS = 0x00000008;
    internal const uint JOB_OBJECT_LIMIT_PROCESS_MEMORY = 0x00000100;
    // All desktop-specific rights + standard rights, per winuser.h DESKTOP_ALL_ACCESS.
    internal const uint DESKTOP_ALL_ACCESS = 0x000F01FF;
    internal static readonly IntPtr INVALID_HANDLE_VALUE = new(-1);

    [return: MarshalAs(UnmanagedType.Bool)]
    internal delegate bool EnumWindowsProc(IntPtr hwnd, IntPtr lParam);

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    internal struct STARTUPINFOW
    {
        internal uint cb;
        internal string lpReserved;
        internal string lpDesktop;
        internal string lpTitle;
        internal uint dwX;
        internal uint dwY;
        internal uint dwXSize;
        internal uint dwYSize;
        internal uint dwXCountChars;
        internal uint dwYCountChars;
        internal uint dwFillAttribute;
        internal uint dwFlags;
        internal ushort wShowWindow;
        internal ushort cbReserved2;
        internal IntPtr lpReserved2;
        internal IntPtr hStdInput;
        internal IntPtr hStdOutput;
        internal IntPtr hStdError;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct PROCESS_INFORMATION
    {
        internal IntPtr hProcess;
        internal IntPtr hThread;
        internal uint dwProcessId;
        internal uint dwThreadId;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct JOBOBJECT_BASIC_LIMIT_INFORMATION
    {
        internal long PerProcessUserTimeLimit;
        internal long PerJobUserTimeLimit;
        internal uint LimitFlags;
        internal UIntPtr MinimumWorkingSetSize;
        internal UIntPtr MaximumWorkingSetSize;
        internal uint ActiveProcessLimit;
        internal UIntPtr Affinity;
        internal uint PriorityClass;
        internal uint SchedulingClass;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct IO_COUNTERS
    {
        internal ulong ReadOperationCount;
        internal ulong WriteOperationCount;
        internal ulong OtherOperationCount;
        internal ulong ReadTransferCount;
        internal ulong WriteTransferCount;
        internal ulong OtherTransferCount;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct JOBOBJECT_EXTENDED_LIMIT_INFORMATION
    {
        internal JOBOBJECT_BASIC_LIMIT_INFORMATION BasicLimitInformation;
        internal IO_COUNTERS IoInfo;
        internal UIntPtr ProcessMemoryLimit;
        internal UIntPtr JobMemoryLimit;
        internal UIntPtr PeakProcessMemoryUsed;
        internal UIntPtr PeakJobMemoryUsed;
    }

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    internal struct PROCESSENTRY32W
    {
        internal uint dwSize;
        internal uint cntUsage;
        internal uint th32ProcessID;
        internal UIntPtr th32DefaultHeapID;
        internal uint th32ModuleID;
        internal uint cntThreads;
        internal uint th32ParentProcessID;
        internal int pcPriClassBase;
        internal uint dwFlags;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 260)]
        internal string szExeFile;
    }

    [DllImport("kernel32.dll", SetLastError = true)]
    internal static extern uint GetCurrentThreadId();

    [DllImport("user32.dll", SetLastError = true)]
    internal static extern IntPtr GetThreadDesktop(uint dwThreadId);

    [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    internal static extern bool GetUserObjectInformationW(IntPtr hObj, int nIndex,
        StringBuilder pvInfo, uint nLength, out uint lpnLengthNeeded);

    [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    internal static extern IntPtr CreateDesktopW(string lpszDesktop, string? lpszDevice,
        IntPtr pDevmode, uint dwFlags, uint dwDesiredAccess, IntPtr lpsa);

    [DllImport("user32.dll", SetLastError = true)]
    internal static extern bool CloseDesktop(IntPtr hDesktop);

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    internal static extern bool CreateProcessW(string lpApplicationName,
        StringBuilder lpCommandLine, IntPtr lpProcessAttributes,
        IntPtr lpThreadAttributes, bool bInheritHandles, uint dwCreationFlags,
        IntPtr lpEnvironment, string lpCurrentDirectory,
        ref STARTUPINFOW lpStartupInfo, out PROCESS_INFORMATION lpProcessInformation);

    [DllImport("kernel32.dll", SetLastError = true)]
    internal static extern IntPtr CreateJobObjectW(IntPtr lpJobAttributes, string? lpName);

    [DllImport("kernel32.dll", SetLastError = true)]
    internal static extern bool SetInformationJobObject(IntPtr hJob, int jobObjectInfoClass,
        ref JOBOBJECT_EXTENDED_LIMIT_INFORMATION lpJobObjectInfo, uint cbJobObjectInfoLength);

    [DllImport("kernel32.dll", SetLastError = true)]
    internal static extern bool AssignProcessToJobObject(IntPtr hJob, IntPtr hProcess);

    [DllImport("kernel32.dll", SetLastError = true)]
    internal static extern bool TerminateJobObject(IntPtr hJob, uint uExitCode);

    [DllImport("kernel32.dll", SetLastError = true)]
    internal static extern bool TerminateProcess(IntPtr hProcess, uint uExitCode);

    [DllImport("kernel32.dll", SetLastError = true)]
    internal static extern uint ResumeThread(IntPtr hThread);

    [DllImport("kernel32.dll", SetLastError = true)]
    internal static extern uint WaitForSingleObject(IntPtr hHandle, uint dwMilliseconds);

    [DllImport("kernel32.dll", SetLastError = true)]
    internal static extern bool CloseHandle(IntPtr hObject);

    [DllImport("kernel32.dll", SetLastError = true)]
    internal static extern IntPtr CreateToolhelp32Snapshot(uint dwFlags, uint th32ProcessID);

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    internal static extern bool Process32FirstW(IntPtr hSnapshot, ref PROCESSENTRY32W lppe);

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    internal static extern bool Process32NextW(IntPtr hSnapshot, ref PROCESSENTRY32W lppe);

    [DllImport("user32.dll")]
    internal static extern bool EnumWindows(EnumWindowsProc lpEnumFunc, IntPtr lParam);

    [DllImport("user32.dll", SetLastError = true)]
    internal static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint lpdwProcessId);

    [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    internal static extern int GetClassNameW(IntPtr hWnd, StringBuilder lpClassName, int nMaxCount);

    [DllImport("user32.dll")]
    internal static extern bool IsWindow(IntPtr hWnd);

    [DllImport("user32.dll")]
    internal static extern bool IsWindowVisible(IntPtr hWnd);

    [DllImport("user32.dll")]
    internal static extern bool IsWindowEnabled(IntPtr hWnd);

    [DllImport("user32.dll")]
    internal static extern bool EnableWindow(IntPtr hWnd, bool bEnable);

    [DllImport("user32.dll", SetLastError = true)]
    internal static extern bool SetWindowPos(IntPtr hWnd, IntPtr hWndInsertAfter,
        int X, int Y, int cx, int cy, uint uFlags);
}
