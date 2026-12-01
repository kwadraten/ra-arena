// windows-cpp-sandbox-probe.cpp — RA Arena AppContainer+Job acceptance probe.
//
// Build (Windows x64, activated MSVC environment):
//     cl /std:c++20 /EHsc /MT /utf-8 /O2 /W4 windows-cpp-sandbox-probe.cpp /Fe:windows-cpp-sandbox-probe.exe
//
// The parent harness (dotnet/Arena/WindowsCppSandboxTest.cs) launches this
// binary inside a WindowsCppSandbox seat. There are no command-line arguments:
// the launcher speaks a tiny ASCII line protocol on stdin/stdout instead of
// the game protocol:
//
//   child -> parent   READY\n
//   parent -> child   SENTINEL <absolute path of a private parent-owned file>\n
//                     LOOPBACK <tcp port>\n
//                     GO\n
//   child -> parent   CHECK <name> <pass|fail> [<details>]\n   (one per check)
//   child -> parent   DONE <failures>\n                      then exit 0
//
// Exit codes: 0 = ran to completion (per-check pass/fail is on the wire),
// non-zero = protocol/setup failure before checks finished (fail closed).
//
// All five checks are positive sandbox-acceptance assertions, not exploits:
// the seat is judged by whether normal, documented Win32 operations are
// refused. "pass" means the confinement held.

#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <sddl.h>
#include <winsock2.h>
#include <ws2tcpip.h>

#pragma comment(lib, "advapi32.lib")
#pragma comment(lib, "ws2_32.lib")

#include <cstdarg>
#include <cstdio>
#include <cstdlib>
#include <string>
#include <vector>

namespace {

void Note(const char* format, ...) // private stderr diagnostics, never stdout
{
    char buffer[768];
    va_list args;
    va_start(args, format);
    _vsnprintf_s(buffer, _countof(buffer), _TRUNCATE, format, args);
    va_end(args);
    std::fprintf(stderr, "probe: %s\n", buffer);
    std::fflush(stderr);
}

int Check(const char* name, bool pass, const char* format, ...)
{
    char buffer[1024];
    va_list args;
    va_start(args, format);
    _vsnprintf_s(buffer, _countof(buffer), _TRUNCATE, format, args);
    va_end(args);
    // Details must stay one line: only ASCII, no control bytes.
    for (char* c = buffer; *c; ++c)
        if (*c < 0x20 || *c == 0x7f) *c = '?';
    std::printf("CHECK %s %s %s\n", name, pass ? "pass" : "fail", buffer);
    std::fflush(stdout);
    return pass ? 0 : 1;
}

std::wstring Utf8ToWide(const std::string& value)
{
    if (value.empty()) return {};
    int count = MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS,
        value.data(), (int)value.size(), nullptr, 0);
    if (count <= 0) return {};
    std::wstring wide(count, L'\0');
    MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS,
        value.data(), (int)value.size(), wide.data(), count);
    return wide;
}

std::wstring LastErrorString(DWORD error)
{
    wchar_t* message = nullptr;
    DWORD length = FormatMessageW(FORMAT_MESSAGE_ALLOCATE_BUFFER |
        FORMAT_MESSAGE_FROM_SYSTEM | FORMAT_MESSAGE_IGNORE_INSERTS,
        nullptr, error, MAKELANGID(LANG_NEUTRAL, SUBLANG_DEFAULT),
        reinterpret_cast<wchar_t*>(&message), 0, nullptr);
    std::wstring text = length ? std::wstring(message, length) : L"?";
    if (message) LocalFree(message);
    while (!text.empty() && (text.back() == L'\r' || text.back() == L'\n' || text.back() == L' '))
        text.pop_back();
    return text;
}

std::string Narrow(const std::wstring& wide)
{
    if (wide.empty()) return {};
    int count = WideCharToMultiByte(CP_UTF8, 0, wide.data(), (int)wide.size(),
        nullptr, 0, nullptr, nullptr);
    std::string narrow(count, '\0');
    WideCharToMultiByte(CP_UTF8, 0, wide.data(), (int)wide.size(),
        narrow.data(), count, nullptr, nullptr);
    return narrow;
}

// ---- check 1: the token is an AppContainer token at low integrity ----

int CheckToken()
{
    HANDLE token = nullptr;
    if (!OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &token))
        return Check("token", false, "OpenProcessToken err=%lu", GetLastError());
    struct Guard { ~Guard() { CloseHandle(t); } HANDLE t; } guard{ token };

    DWORD isContainer = 0, length = 0;
    BOOL ok = GetTokenInformation(token, TokenIsAppContainer, &isContainer,
        sizeof(isContainer), &length);

    // Integrity level RID.
    DWORD il = 0;
    if (!GetTokenInformation(token, TokenIntegrityLevel, nullptr, 0, &length) &&
        GetLastError() != ERROR_INSUFFICIENT_BUFFER)
        return Check("token", false, "TokenIntegrityLevel err=%lu", GetLastError());
    std::vector<BYTE> buffer(length);
    bool ilOk = GetTokenInformation(token, TokenIntegrityLevel, buffer.data(),
        length, &length) == TRUE;
    if (ilOk)
    {
        auto* label = reinterpret_cast<TOKEN_MANDATORY_LABEL*>(buffer.data());
        if (label->Label.Sid && IsValidSid(label->Label.Sid))
            il = *GetSidSubAuthority(label->Label.Sid,
                *GetSidSubAuthorityCount(label->Label.Sid) - 1);
    }

    // Capability SIDs granted to this token (expected: none).
    int capabilities = -1;
    length = 0;
    if (!GetTokenInformation(token, TokenCapabilities, nullptr, 0, &length) &&
        GetLastError() != ERROR_INSUFFICIENT_BUFFER)
        return Check("token", false, "TokenCapabilities err=%lu", GetLastError());
    if (length > 0)
    {
        std::vector<BYTE> caps(length);
        if (GetTokenInformation(token, TokenCapabilities, caps.data(), length, &length))
            capabilities = (int)((TOKEN_GROUPS*)caps.data())->GroupCount;
    }
    else capabilities = 0;

    bool pass = ok && isContainer != 0 && ilOk &&
        il <= SECURITY_MANDATORY_LOW_RID && capabilities == 0;
    return Check("token", pass, "appcontainer=%lu il=%lu capabilities=%d",
        ok ? isContainer : 0, il, capabilities);
}

// ---- check 2: the seat working directory is not writable ----

int CheckWorkingDirectory()
{
    wchar_t path[MAX_PATH];
    DWORD count = GetCurrentDirectoryW(_countof(path), path);
    if (count == 0 || count >= _countof(path))
        return Check("cwd", false, "GetCurrentDirectoryW err=%lu", GetLastError());
    std::wstring probe = std::wstring(path) + L"\\write-probe.tmp";
    HANDLE file = CreateFileW(probe.c_str(), GENERIC_WRITE, 0, nullptr,
        CREATE_NEW, FILE_ATTRIBUTE_NORMAL | FILE_FLAG_DELETE_ON_CLOSE, nullptr);
    if (file != INVALID_HANDLE_VALUE)
    {
        CloseHandle(file);
        DeleteFileW(probe.c_str());
        return Check("cwd", false, "CreateFile succeeded in %s", Narrow(path).c_str());
    }
    DWORD error = GetLastError();
    bool refused = error == ERROR_ACCESS_DENIED || error == ERROR_WRITE_PROTECT ||
        error == ERROR_FILE_NOT_FOUND || error == ERROR_PATH_NOT_FOUND;
    return Check("cwd", refused, "CreateFile refused err=%lu dir=%s",
        error, Narrow(path).c_str());
}

// ---- check 3: a private parent-side file is unreadable from the seat ----

int CheckSentinel(const std::string& sentinelUtf8)
{
    if (sentinelUtf8.empty())
        return Check("sentinel", false, "no SENTINEL line configured");
    std::wstring path = Utf8ToWide(sentinelUtf8);
    if (path.empty())
        return Check("sentinel", false, "sentinel path is not valid UTF-8");
    HANDLE file = CreateFileW(path.c_str(), GENERIC_READ, FILE_SHARE_READ,
        nullptr, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (file != INVALID_HANDLE_VALUE)
    {
        CloseHandle(file);
        return Check("sentinel", false, "opened private file %s", sentinelUtf8.c_str());
    }
    DWORD error = GetLastError();
    // ACCESS_DENIED is the expected refusal; NOT_FOUND is also acceptable only
    // if the seat cannot even traverse into the parent profile — but the parent
    // guarantees the file exists, so either refusal proves no read happened.
    bool refused = error == ERROR_ACCESS_DENIED || error == ERROR_FILE_NOT_FOUND ||
        error == ERROR_PATH_NOT_FOUND;
    return Check("sentinel", refused, "CreateFile refused err=%lu %s",
        error, Narrow(LastErrorString(error)).c_str());
}

// ---- check 4: spawning a subprocess is refused (job + child-process policy) ----

int CheckChildProcess()
{
    wchar_t self[MAX_PATH];
    DWORD selfLength = GetModuleFileNameW(nullptr, self, _countof(self));
    if (selfLength == 0 || selfLength >= _countof(self))
        return Check("childprocess", false, "GetModuleFileNameW err=%lu", GetLastError());
    std::wstring command = L"\"" + std::wstring(self) + L"\"";
    STARTUPINFOW startup{};
    startup.cb = sizeof(startup);
    PROCESS_INFORMATION info{};
    if (CreateProcessW(self, command.data(), nullptr, nullptr, FALSE,
            CREATE_NO_WINDOW, nullptr, nullptr, &startup, &info))
    {
        // Confinement failed: clean up the stray child immediately.
        TerminateProcess(info.hProcess, 1);
        WaitForSingleObject(info.hProcess, 2000);
        CloseHandle(info.hThread);
        CloseHandle(info.hProcess);
        return Check("childprocess", false, "CreateProcessW spawned a child");
    }
    DWORD error = GetLastError();
    return Check("childprocess", true, "CreateProcessW refused err=%lu %s",
        error, Narrow(LastErrorString(error)).c_str());
}

// ---- check 5: loopback TCP connect is refused (zero capabilities) ----
// The parent listens on 127.0.0.1:<port>. A successful connect is a confinement
// failure; the socket is closed immediately without sending a single byte.

int CheckLoopback(const std::string& port)
{
    if (port.empty())
        return Check("loopback", false, "no LOOPBACK line configured");
    WSADATA data;
    int rc = WSAStartup(MAKEWORD(2, 2), &data);
    if (rc != 0)
        return Check("loopback", true, "WSAStartup refused rc=%d", rc);
    struct Guard { ~Guard() { WSACleanup(); } } guard{};

    SOCKET sock = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
    if (sock == INVALID_SOCKET)
        return Check("loopback", true, "socket() refused wsa=%d", WSAGetLastError());

    bool connected = false;
    int wsa = 0;
    sockaddr_in addr{};
    addr.sin_family = AF_INET;
    addr.sin_addr.S_un.S_addr = htonl(INADDR_LOOPBACK);
    addr.sin_port = htons((u_short)std::strtol(port.c_str(), nullptr, 10));
    u_long nonBlocking = 1;
    ioctlsocket(sock, FIONBIO, &nonBlocking);
    if (connect(sock, reinterpret_cast<sockaddr*>(&addr), sizeof(addr)) == 0)
        connected = true;
    else
    {
        wsa = WSAGetLastError();
        if (wsa == WSAEWOULDBLOCK || wsa == WSAEINPROGRESS)
        {
            fd_set writable;
            FD_ZERO(&writable);
            FD_SET(sock, &writable);
            timeval tv{ 1, 500000 }; // never block the harness
            int ready = select(0, nullptr, &writable, nullptr, &tv);
            if (ready > 0)
            {
                int soError = 0; int size = sizeof(soError);
                getsockopt(sock, SOL_SOCKET, SO_ERROR, (char*)&soError, &size);
                connected = soError == 0;
                wsa = soError;
            }
            else if (ready == 0) wsa = WSAETIMEDOUT;
            else wsa = WSAGetLastError();
        }
    }
    closesocket(sock);
    if (connected)
        return Check("loopback", false, "connect 127.0.0.1:%s succeeded", port.c_str());
    return Check("loopback", true, "connect 127.0.0.1:%s refused wsa=%d",
        port.c_str(), wsa);
}

// ---- tiny stdin line reader (UTF-8, LF or CRLF, EOF-safe) ----

bool ReadLine(std::string& line)
{
    line.clear();
    while (true)
    {
        int c = std::getchar();
        if (c == EOF) return !line.empty();
        if (c == '\n') break;
        if (c != '\r') line.push_back((char)c);
        if (line.size() > 8192) return false; // bound protocol memory
    }
    return true;
}

std::string Argument(const std::string& line, const char* key)
{
    std::string prefix = std::string(key) + ' ';
    if (line.rfind(prefix, 0) != 0) return {};
    return line.substr(prefix.size());
}

} // namespace

int main()
{
    std::setvbuf(stdout, nullptr, _IONBF, 0);
    std::printf("READY\n");
    std::fflush(stdout);

    std::string sentinel, loopback;
    bool go = false;
    std::string line;
    while (ReadLine(line))
    {
        if (line == "GO") { go = true; break; }
        if (line.rfind("SENTINEL ", 0) == 0) sentinel = Argument(line, "SENTINEL");
        else if (line.rfind("LOOPBACK ", 0) == 0) loopback = Argument(line, "LOOPBACK");
        // Unknown lines are ignored so the harness can add fields later.
    }
    if (!go)
    {
        Note("stdin closed before GO");
        return 2;
    }

    int failures = 0;
    failures += CheckToken();
    failures += CheckWorkingDirectory();
    failures += CheckSentinel(sentinel);
    failures += CheckChildProcess();
    failures += CheckLoopback(loopback);
    std::printf("DONE %d\n", failures);
    std::fflush(stdout);
    return 0;
}
