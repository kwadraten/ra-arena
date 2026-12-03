// Build with the Windows .NET Framework v4 x64 csc.exe and /r:System.ServiceProcess.dll.
// Run through the Service Control Manager with arguments: SERVICE_NAME ARENA_WORK_ROOT.
// ARENA_WORK_ROOT contains bin/RaArenaElo.dll, elo-solo.json, and the writable elo-data directory.
using System;
using System.Diagnostics;
using System.IO;
using System.ServiceProcess;
using System.Threading;

internal sealed class EloWindowsService : ServiceBase
{
    private readonly string root;
    private readonly string dataDir;
    private readonly string drainFile;
    private readonly object logLock = new object();
    private Process worker;
    private FileStream lease;
    private volatile bool stopping;
    private bool probe;

    private EloWindowsService(string name, string workRoot)
    {
        ServiceName = name;
        CanStop = true;
        CanShutdown = true;
        AutoLog = false;
        root = Path.GetFullPath(workRoot);
        dataDir = Path.Combine(root, "elo-data");
        drainFile = Path.Combine(dataDir, "service.drain");
    }

    private static void Main(string[] args)
    {
        if (args.Length != 2)
            throw new ArgumentException("Expected SERVICE_NAME ARENA_WORK_ROOT.");
        ServiceBase.Run(new EloWindowsService(args[0], args[1]));
    }

    protected override void OnStart(string[] args)
    {
        probe = File.Exists(Path.Combine(root, "service-probe.flag"));
        try
        {
            lease = new FileStream(Path.Combine(dataDir, "service.lock"), FileMode.OpenOrCreate,
                FileAccess.ReadWrite, FileShare.None);
            File.Delete(drainFile);
            string dotnetRoot = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles), "dotnet");
            var startup = new ProcessStartInfo
            {
                FileName = Path.Combine(dotnetRoot, "dotnet.exe"),
                WorkingDirectory = root,
                UseShellExecute = false,
                CreateNoWindow = true,
                RedirectStandardOutput = true,
                RedirectStandardError = true
            };
            if (probe)
            {
                startup.Arguments = Quote(Path.Combine(root, "bin", "RaArena.dll"))
                    + " self-test-cpp-sandbox --fixture "
                    + Quote(Path.Combine(root, "bin", "windows-cpp-sandbox-probe.exe"));
            }
            else
            {
                startup.Arguments = Quote(Path.Combine(root, "bin", "RaArenaElo.dll"))
                    + " --config " + Quote(Path.Combine(root, "elo-solo.json"))
                    + " --drain-file " + Quote(drainFile);
            }
            startup.EnvironmentVariables["DOTNET_ROOT"] = dotnetRoot;
            startup.EnvironmentVariables["DOTNET_ROLL_FORWARD"] = "Major";
            startup.EnvironmentVariables["RA_ARENA_GAME_DIR"] = Path.GetFullPath(Path.Combine(root, "..", "runtime", "yr"));
            startup.EnvironmentVariables["RA2_DIR"] = startup.EnvironmentVariables["RA_ARENA_GAME_DIR"];
            startup.EnvironmentVariables["TEMP"] = Path.Combine(dataDir, "temp");
            startup.EnvironmentVariables["TMP"] = startup.EnvironmentVariables["TEMP"];

            worker = new Process { StartInfo = startup };
            worker.OutputDataReceived += delegate(object sender, DataReceivedEventArgs e) { Log("stdout", e.Data); };
            worker.ErrorDataReceived += delegate(object sender, DataReceivedEventArgs e) { Log("stderr", e.Data); };
            worker.Exited += WorkerExited;
            worker.Start();
            worker.BeginOutputReadLine();
            worker.BeginErrorReadLine();
            Log("service", "Started worker PID " + worker.Id);
            worker.EnableRaisingEvents = true;
        }
        catch
        {
            if (lease != null)
                lease.Dispose();
            throw;
        }
    }

    private void WorkerExited(object sender, EventArgs args)
    {
        Process exited = (Process)sender;
        exited.WaitForExit();
        Log("service", "Worker exited with code " + exited.ExitCode);
        if (stopping)
            return;
        if (probe && exited.ExitCode == 0)
            ThreadPool.QueueUserWorkItem(delegate { Stop(); });
        else
            Environment.Exit(exited.ExitCode == 0 ? 1 : exited.ExitCode);
    }

    protected override void OnStop()
    {
        StopWorker(true);
    }

    protected override void OnShutdown()
    {
        StopWorker(false);
    }

    private void StopWorker(bool notifyManager)
    {
        stopping = true;
        try
        {
            if (worker == null || worker.HasExited)
                return;
            File.WriteAllText(drainFile, "Finish the current match, save its result, then stop.");
            for (int attempt = 0; attempt < 24; attempt++)
            {
                if (notifyManager)
                    RequestAdditionalTime(15000);
                if (worker.WaitForExit(10000))
                    return;
            }
            Log("service", "Drain timed out. Ending this service's worker tree.");
            if (!worker.HasExited)
            {
                string taskkill = Path.Combine(Environment.SystemDirectory, "taskkill.exe");
                using (var killer = Process.Start(new ProcessStartInfo(taskkill, "/F /T /PID " + worker.Id)
                {
                    UseShellExecute = false,
                    CreateNoWindow = true
                }))
                    killer.WaitForExit(10000);
            }
        }
        finally
        {
            if (lease != null)
                lease.Dispose();
        }
    }

    private void Log(string channel, string data)
    {
        if (data == null)
            return;
        lock (logLock)
            File.AppendAllText(Path.Combine(dataDir, probe ? "service-probe.log" : "service.log"),
                DateTimeOffset.UtcNow.ToString("O") + " [" + channel + "] " + data + Environment.NewLine);
    }

    private static string Quote(string path)
    {
        return "\"" + path + "\"";
    }
}
