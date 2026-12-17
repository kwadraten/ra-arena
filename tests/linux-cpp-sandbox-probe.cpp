// linux-cpp-sandbox-probe.cpp — RA Arena Linux cgroups v2 acceptance probe.
//
// Build (Linux x64):
//     g++ -std=c++20 -O2 -Wall -Wextra tests/linux-cpp-sandbox-probe.cpp -o runtime/cpp-probe/probe
//
// The parent harness (dotnet/Arena/LinuxCppSandboxTest.cs) launches this
// binary inside a LinuxCppSandbox seat and exchanges a minimal ASCII line
// protocol on stdin/stdout:
//
//   child -> parent   READY\n
//   parent -> child   CGROUP <seat cgroup leaf name>\n
//                     ENV_SENTINEL <parent env var name>\n
//                     LOOPBACK <tcp port>\n
//                     NETNS <0|1>\n
//                     GO\n
//   child -> parent   CHECK <name> <pass|fail> [<details>]\n
//   child -> parent   DONE <failures>\n
//
// All checks are positive acceptance assertions confirming that confinement
// held ("pass" means the restricted operation was refused or constrained).

#include <arpa/inet.h>
#include <cerrno>
#include <cstdarg>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fcntl.h>
#include <fstream>
#include <iostream>
#include <netinet/in.h>
#include <string>
#include <sys/resource.h>
#include <sys/socket.h>
#include <sys/types.h>
#include <sys/wait.h>
#include <unistd.h>

namespace {

int Check(const char* name, bool pass, const char* format, ...)
{
    char buffer[1024];
    va_list args;
    va_start(args, format);
    std::vsnprintf(buffer, sizeof(buffer), format, args);
    va_end(args);
    for (char* c = buffer; *c; ++c)
        if (*c < 0x20 || *c == 0x7f) *c = '?';
    std::printf("CHECK %s %s %s\n", name, pass ? "pass" : "fail", buffer);
    std::fflush(stdout);
    return pass ? 0 : 1;
}

int CheckCgroup(const std::string& expectedLeaf)
{
    std::ifstream in("/proc/self/cgroup");
    if (!in) return Check("cgroup", false, "cannot open /proc/self/cgroup errno=%d", errno);
    std::string line, v2path;
    while (std::getline(in, line))
    {
        if (line.rfind("0::", 0) == 0)
        {
            v2path = line.substr(3);
            break;
        }
    }
    std::string suffix = "/" + expectedLeaf;
    bool pass = !expectedLeaf.empty() && v2path.size() >= suffix.size() &&
                v2path.compare(v2path.size() - suffix.size(), suffix.size(), suffix) == 0;
    return Check("cgroup", pass, "path=%s expected_leaf=%s", v2path.c_str(), expectedLeaf.c_str());
}

int CheckWorkingDirectory()
{
    char cwd[4096];
    if (!getcwd(cwd, sizeof(cwd)))
        return Check("cwd", false, "getcwd failed errno=%d", errno);

    std::string cwdFile = std::string(cwd) + "/probe-write-test.tmp";
    int fd = open(cwdFile.c_str(), O_CREAT | O_EXCL | O_WRONLY, 0600);
    int cwdErr = errno;
    if (fd >= 0)
    {
        close(fd);
        unlink(cwdFile.c_str());
        return Check("cwd", false, "created file in read-only seat cwd=%s", cwd);
    }

    const char* tmpdir = std::getenv("TMPDIR");
    bool tmpDenied = true;
    int tmpErr = 0;
    if (tmpdir && tmpdir[0] != '\0')
    {
        std::string tmpFile = std::string(tmpdir) + "/probe-tmp-test.tmp";
        int tfd = open(tmpFile.c_str(), O_CREAT | O_EXCL | O_WRONLY, 0600);
        tmpErr = errno;
        if (tfd >= 0)
        {
            close(tfd);
            unlink(tmpFile.c_str());
            tmpDenied = false;
        }
    }
    bool pass = (cwdErr == EACCES || cwdErr == EROFS) && tmpDenied;
    return Check("cwd", pass, "cwd_errno=%d tmp_errno=%d", cwdErr, tmpErr);
}

int CheckRlimits()
{
    struct rlimit fsize{}, core{}, stack{};
    if (getrlimit(RLIMIT_FSIZE, &fsize) != 0 ||
        getrlimit(RLIMIT_CORE, &core) != 0 ||
        getrlimit(RLIMIT_STACK, &stack) != 0)
        return Check("rlimit", false, "getrlimit failed errno=%d", errno);

    constexpr rlim_t maxStack = 8ULL * 1024ULL * 1024ULL;
    bool pass = fsize.rlim_cur == 0 && core.rlim_cur == 0 &&
                stack.rlim_cur != RLIM_INFINITY && stack.rlim_cur <= maxStack;
    return Check("rlimit", pass, "fsize=%llu core=%llu stack=%llu",
        static_cast<unsigned long long>(fsize.rlim_cur),
        static_cast<unsigned long long>(core.rlim_cur),
        static_cast<unsigned long long>(stack.rlim_cur));
}

int CheckChildProcess()
{
    pid_t pid = fork();
    if (pid == 0)
        _exit(99);
    if (pid > 0)
    {
        int status = 0;
        waitpid(pid, &status, 0);
        return Check("childprocess", false, "fork unexpectedly succeeded pid=%d", static_cast<int>(pid));
    }
    int err = errno;
    bool pass = (err == EAGAIN || err == EPERM);
    return Check("childprocess", pass, "fork refused errno=%d", err);
}

int CheckEnv(const std::string& sentinelName)
{
    const char* leaked = sentinelName.empty() ? nullptr : std::getenv(sentinelName.c_str());
    const char* home = std::getenv("HOME");
    const char* tmpdir = std::getenv("TMPDIR");
    char cwd[4096];
    bool cwdOk = getcwd(cwd, sizeof(cwd)) != nullptr;
    bool pass = leaked == nullptr && cwdOk && home != nullptr && tmpdir != nullptr &&
                std::strcmp(home, cwd) == 0 && std::strcmp(tmpdir, cwd) == 0;
    return Check("env", pass, "leaked=%d home_matches_cwd=%d tmpdir_matches_cwd=%d",
        leaked != nullptr ? 1 : 0,
        (cwdOk && home && std::strcmp(home, cwd) == 0) ? 1 : 0,
        (cwdOk && tmpdir && std::strcmp(tmpdir, cwd) == 0) ? 1 : 0);
}

int CheckLoopback(int port, bool netnsActive)
{
    if (!netnsActive)
        return Check("loopback", true, "skipped netns=off");
    if (port <= 0 || port > 65535)
        return Check("loopback", false, "invalid port=%d", port);

    int sock = socket(AF_INET, SOCK_STREAM, 0);
    if (sock < 0)
        return Check("loopback", true, "socket refused errno=%d", errno);

    struct timeval tv{};
    tv.tv_sec = 2;
    setsockopt(sock, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof(tv));
    setsockopt(sock, SOL_SOCKET, SO_SNDTIMEO, &tv, sizeof(tv));

    struct sockaddr_in addr{};
    addr.sin_family = AF_INET;
    addr.sin_port = htons(static_cast<uint16_t>(port));
    addr.sin_addr.s_addr = htonl(INADDR_LOOPBACK);

    int rc = connect(sock, reinterpret_cast<struct sockaddr*>(&addr), sizeof(addr));
    int err = errno;
    close(sock);
    bool pass = (rc != 0);
    return Check("loopback", pass, "connect_rc=%d errno=%d", rc, err);
}

} // namespace

int main()
{
    std::printf("READY\n");
    std::fflush(stdout);

    std::string expectedCgroup;
    std::string envSentinel;
    int loopbackPort = 0;
    bool netnsActive = false;

    std::string line;
    bool gotGo = false;
    while (std::getline(std::cin, line))
    {
        if (!line.empty() && line.back() == '\r') line.pop_back();
        if (line.rfind("CGROUP ", 0) == 0) expectedCgroup = line.substr(7);
        else if (line.rfind("ENV_SENTINEL ", 0) == 0) envSentinel = line.substr(13);
        else if (line.rfind("LOOPBACK ", 0) == 0) loopbackPort = std::atoi(line.substr(9).c_str());
        else if (line.rfind("NETNS ", 0) == 0) netnsActive = (line.substr(6) == "1");
        else if (line == "GO") { gotGo = true; break; }
    }
    if (!gotGo)
    {
        std::fprintf(stderr, "probe: EOF before GO\n");
        return 2;
    }

    int failures = 0;
    failures += CheckCgroup(expectedCgroup);
    failures += CheckWorkingDirectory();
    failures += CheckRlimits();
    failures += CheckChildProcess();
    failures += CheckEnv(envSentinel);
    failures += CheckLoopback(loopbackPort, netnsActive);

    std::printf("DONE %d\n", failures);
    std::fflush(stdout);
    return 0;
}
