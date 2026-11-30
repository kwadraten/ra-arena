#pragma once

namespace ArenaOnline
{
static constexpr char kSeatFile[] = "arena-online-seat.txt";
static constexpr char kActiveFile[] = "arena-online-active.txt";

static bool Enabled()
{
	static const bool enabled = GetFileAttributesA("arena-online.flag") != INVALID_FILE_ATTRIBUTES;
	return enabled;
}

static int localHouse = -1;
static char identity[96];
static DWORD identitySize = 0;
static bool wasArmed = false;
static bool detached = false;

// Announce only the actual local human house. A process-specific arm record
// must match before the bridge publishes observations or reads any command.
static void Announce(const HouseClass* house)
{
	if (localHouse >= 0 || !house || !house->IsHumanPlayer || house->IsObserver()
		|| (!SessionClass::IsMultiplayer() && !SessionClass::IsSkirmish()))
		return;
	FILETIME created, exited, kernel, user;
	if (!GetProcessTimes(GetCurrentProcess(), &created, &exited, &kernel, &user))
		return;
	const auto stamp = (static_cast<unsigned long long>(created.dwHighDateTime) << 32) | created.dwLowDateTime;
	const int size = std::snprintf(identity, sizeof(identity), "%lu\t%llu\t%d\t%u\n", GetCurrentProcessId(),
		stamp, house->ArrayIndex, static_cast<unsigned>(SessionClass::Instance.GameMode));
	if (size <= 0 || size >= sizeof(identity)) return;
	constexpr char tmp[] = "arena-online-seat.tmp";
	HANDLE file = CreateFileA(tmp, GENERIC_WRITE, 0, nullptr, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
	if (file == INVALID_HANDLE_VALUE) return;
	DWORD wrote = 0;
	const bool written = WriteFile(file, identity, size, &wrote, nullptr) && wrote == size;
	CloseHandle(file);
	if (written && MoveFileExA(tmp, kSeatFile, MOVEFILE_REPLACE_EXISTING))
	{
		localHouse = house->ArrayIndex;
		identitySize = size;
	}
}

static bool Armed(const HouseClass* house)
{
	if (detached || identitySize == 0 || !house || house->ArrayIndex != localHouse)
		return false;
	HANDLE file = CreateFileA(kActiveFile, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
		nullptr, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, nullptr);
	bool ok = false;
	if (file != INVALID_HANDLE_VALUE)
	{
		char data[sizeof(identity)];
		DWORD got = 0;
		ok = ReadFile(file, data, sizeof(data), &got, nullptr)
			&& got == identitySize && std::memcmp(data, identity, got) == 0;
		CloseHandle(file);
	}
	if (wasArmed && !ok) detached = true;
	if (ok) wasArmed = true;
	return ok;
}
}
