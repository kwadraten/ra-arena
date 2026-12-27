#include <windows.h>
#include <objbase.h> // LPSTREAM/LPUNKNOWN/byte for YRpp headers
#include <cstdarg>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <share.h>

#include <Syringe.h>
#include <Helpers/Macro.h>

#include <Unsorted.h>
#include <EventClass.h>
#include <QueueClass.h>
#include <TargetClass.h>
#include <AbstractClass.h>
#include <ObjectClass.h>
#include <TechnoClass.h>
#include <TechnoTypeClass.h>
#include <FootClass.h>
#include <InfantryClass.h>
#include <UnitClass.h>
#include <BuildingClass.h>
#include <AircraftClass.h>
#include <HouseClass.h>
#include <HouseTypeClass.h>
#include <SessionClass.h>
#include <CellClass.h>
#include <MapClass.h>
#include "arena_policy.h"
#include "arena_mailbox.h"
#include "arena_online.h"

namespace Policy = arena::policy;

// ---------------------------------------------------------------------------
// Mailbox layout
// ---------------------------------------------------------------------------

static constexpr char kCommandFile[] = "arena-command.txt";
static constexpr char kViewFile[]    = "arena-view.txt";
static constexpr char kViewTmp[]     = "arena-view.tmp";
static constexpr char kLogFile[]     = "arena-native.log";
static constexpr char kSdkFlag[]     = "arena-sdk.flag";
// Presence of this file in the private seat directory opts the `playing`
// snapshot into the rich records below (p/o/t). Without it the view is
// emitted exactly as before.
static constexpr char kRichFlag[]    = "arena-rich.flag";
// Presence of this file in the private seat directory opts the `o` records
// into the trailing cargo field. Controllers that predate the field parse
// any unknown tail as a protocol error, so the emission must stay opt-in:
// only controllers that write this flag understand the extra column.
static constexpr char kCargoFlag[]   = "arena-cargo.flag";

static constexpr DWORD kViewPeriodMs      = 100;   // at most one snapshot per 100 ms
static constexpr DWORD kCommandReadCap    = 64u << 10;
static constexpr DWORD kViewCap           = 64u << 10;
static constexpr DWORD kSdkViewCap        = 500000;
static constexpr int   kOutListHeadroom   = 16;    // leave room for UI/network events

static FILE* g_log = nullptr;

static void LogLine(const char* fmt, ...)
{
	if (!g_log)
	{
		g_log = _fsopen(kLogFile, "w", _SH_DENYNO);
		if (!g_log)
			return;
	}

	va_list args;
	va_start(args, fmt);
	std::vfprintf(g_log, fmt, args);
	va_end(args);
	std::fflush(g_log);
}

// ---------------------------------------------------------------------------
// One immutable batch at a time; acknowledge only after removing its inbox.
// ---------------------------------------------------------------------------

static uint64_t   g_lastHandledSeq = 0;   // last command sequence fully processed
static uint64_t   g_ackSeq = 0;
static char g_batchBuffer[kCommandReadCap + 1];
static arena::mailbox::Order g_batch[arena::mailbox::MaxOrders];
static int g_batchCount, g_batchCursor, g_batchRetries;
static int g_lastBatchFrame = -1;
static bool g_wasPlaying = false;

static bool SdkRecordsEnabled()
{
	if (ArenaOnline::Enabled()) return true;
	const DWORD attrs = GetFileAttributesA(kSdkFlag);
	return attrs != INVALID_FILE_ATTRIBUTES && !(attrs & FILE_ATTRIBUTE_DIRECTORY);
}

// ---------------------------------------------------------------------------
// Game state helpers
// ---------------------------------------------------------------------------

static bool OwnHouseReady(HouseClass** out)
{
	auto const pHouse = static_cast<HouseClass*>(HouseClass::CurrentPlayer);
	if (out)
		*out = pHouse;
	return pHouse && pHouse->ArrayIndex >= 0;
}

// "Playing" requires the scenario to be live and our house assigned.
static const char* MatchStatus(HouseClass* pHouse)
{
	if (g_wasPlaying && pHouse && pHouse->IsWinner)
		return "win";
	if (g_wasPlaying && pHouse && (pHouse->IsLoser || pHouse->Defeated))
		return "loss";
	if (!Game::IsActive || !Unsorted::ScenarioStarted || Unsorted::ScenarioInit != 0
		|| !pHouse || pHouse->IsObserver() || pHouse->IsGameOver)
	{
		return "not_ready";
	}
	g_wasPlaying = true;
	return "playing";
}

// Alive, on-map, not-limbo mobile object that could receive an order.
static bool UnitIsOrderable(FootClass* pFoot)
{
	return pFoot
		&& pFoot->IsAlive
		&& pFoot->Health > 0
		&& pFoot->IsOnMap
		&& !pFoot->InLimbo
		&& !pFoot->InOpenToppedTransport
		&& !pFoot->IsFallingDown
		&& !pFoot->Deactivated
		&& !pFoot->TemporalTargetingMe
		&& !pFoot->BeingWarpedOut
		&& !pFoot->IsParalyzed()
		&& pFoot->IsSelectable()
		&& pFoot->IsControllable();
}

static bool UnitIsOurs(FootClass* pFoot, HouseClass* pHouse)
{
	return pFoot->Owner == pHouse && pFoot->GetOwningHouse() == pHouse;
}

// Resolve a wire id (Fetch_ID, the same value TargetClass encodes) to a unit.
static FootClass* FindOwnUnit(uint32_t id, HouseClass* pHouse)
{
	for (int i = 0; i < InfantryClass::Array.Count; ++i)
	{
		auto pFoot = InfantryClass::Array[i];
		if (pFoot && UnitIsOurs(pFoot, pHouse)
			&& static_cast<uint32_t>(pFoot->Fetch_ID()) == id)
		{
			return pFoot;
		}
	}
	for (int i = 0; i < UnitClass::Array.Count; ++i)
	{
		auto pFoot = UnitClass::Array[i];
		if (pFoot && UnitIsOurs(pFoot, pHouse)
			&& static_cast<uint32_t>(pFoot->Fetch_ID()) == id)
		{
			return pFoot;
		}
	}
	if (SdkRecordsEnabled())
	{
		for (int i = 0; i < AircraftClass::Array.Count; ++i)
		{
			auto pFoot = AircraftClass::Array[i];
			if (pFoot && UnitIsOurs(pFoot, pHouse)
				&& static_cast<uint32_t>(pFoot->Fetch_ID()) == id)
				return pFoot;
		}
	}
	return nullptr;
}

// ---------------------------------------------------------------------------
// Command intake: arena-command.txt
//   sequence \t operation \t subject \t arg1 \t arg2
// ---------------------------------------------------------------------------

enum class CmdKind { Move, AttackMove, Harvest, ForceCell, TargetAction, Production, Extended };

// Hard limits make visibility and command enumeration deterministic. Do not
// query occupancies (or the cursor) until current player sight is established.
static constexpr int kRadii[] = { 5, 3, 1 };
static constexpr int kDirections[][2] = {
	{ 1, 0 }, { 0, 1 }, { -1, 0 }, { 0, -1 },
	{ 1, 1 }, { 1, -1 }, { -1, 1 }, { -1, -1 }
};

static bool ArenaUsableCell(const CellStruct& cell)
{
	return Policy::InWireBounds(cell.X, cell.Y)
		&& MapClass::Instance.IsWithinUsableArea(cell, true);
}

static bool ArenaMoveDestination(FootClass* unit, const CellStruct& cell)
{
	auto const type = unit->GetTechnoType();
	const bool deploys = unit->WhatAmI() == AbstractType::Unit && type && type->DeploysInto;
	return Policy::AllowsMove(cell.X, cell.Y, deploys, [](int x, int y) {
		return ArenaUsableCell({ static_cast<short>(x), static_cast<short>(y) });
	});
}

static bool VisibleMoveCell(FootClass* unit, const CellStruct& cell, bool nearbyOnly = false)
{
	if (!ArenaMoveDestination(unit, cell))
		return false;
	auto const current = CellClass::Coord2Cell(unit->Location);
	const int dx = abs(static_cast<int>(cell.X) - current.X);
	const int dy = abs(static_cast<int>(cell.Y) - current.Y);
	if (!(dx || dy) || (nearbyOnly && (dx > 5 || dy > 5)))
		return false;
	auto const target = MapClass::Instance.TryGetCellAt(cell);
	return target && !target->IsShrouded() && !target->IsFogged() && !target->GapsCoveringThisCell
		&& unit->MouseOverCell(&cell, true, true) == Action::Move;
}

static bool CanAttackMove(FootClass* unit)
{
	auto const type = unit->GetTechnoType();
	return type && unit->IsArmed() && type->CanAttackMove();
}

static bool VisibleHarvestCell(FootClass* unit, const CellStruct& cell)
{
	if (!ArenaUsableCell(cell))
		return false;
	auto const target = MapClass::Instance.TryGetCellAt(cell);
	return target && !target->IsShrouded() && !target->IsFogged() && !target->GapsCoveringThisCell
		&& unit->MouseOverCell(&cell, true, true) == Action::Harvest;
}

static void SanitizeTypeToken(const char* raw, char* out, size_t outCap);
static bool RichObjectVisible(TechnoClass* pObj, HouseClass* pHouse);

// The byte and record limits may exclude objects in large matches. Never
// advertise an action whose actor was omitted by one of those limits.
static constexpr int kOwnLimit = 1024;
static uint32_t g_sdkActorIds[kOwnLimit], g_sdkBuildingIds[kOwnLimit], g_sdkOwnIds[kOwnLimit];
static int g_sdkActorCount, g_sdkBuildingCount, g_sdkOwnCount;

static bool SdkIdWasEmitted(uint32_t id, const uint32_t* ids, int count)
{
	for (int i = 0; i < count; ++i)
		if (ids[i] == id)
			return true;
	return false;
}
#include "arena_production.h"
#include "arena_special.h"
#include "arena_visibility.h"
#include "arena_extended.h"

#ifdef DEBUG
// Test-only, referee-side observations. No extra rows in the bot view.
static void LogEffectState(HouseClass* house)
{
	const int frame = Unsorted::CurrentFrame;
	LogLine("effect frame=%d cash=%d storm=%d stormX=%d stormY=%d dominator=%u nuke=%u\n", frame,
		house->Balance, LightningStorm::Active && LightningStorm::Owner == house,
		LightningStorm::Coords.X, LightningStorm::Coords.Y, static_cast<unsigned>(PsyDom::Status),
		static_cast<unsigned>(NukeFlash::Status));
	auto emit = [&](TechnoClass* p, FootClass* foot) {
		if (!p || p->Owner != house || !p->IsAlive || !p->GetTechnoType()) return;
		const auto pos = CellClass::Coord2Cell(p->Location);
		const auto archive = p->ArchiveTarget;
		const auto dest = foot ? foot->Destination : nullptr;
		auto coords = [](AbstractClass* target) {
			return target && target->WhatAmI() == AbstractType::Cell ? static_cast<CellClass*>(target)->MapCoords : CellStruct{-1,-1};
		};
		const auto ac = coords(archive), dc = coords(dest);
		LogLine("effect frame=%d object=%d type=%s xy=%d,%d hp=%d ammo=%d mission=%d/%d state=%d limbo=%d absorbed=%d shield=%d deploy=%d bomb=%d archive=%d@%d,%d dest=%d@%d,%d mega=%d@%d berserk=%d\n",
			frame, p->Fetch_ID(), p->GetTechnoType()->ID, pos.X, pos.Y, p->Health, p->Ammo,
			static_cast<int>(p->CurrentMission), static_cast<int>(p->QueuedMission), p->MissionStatus,
			p->InLimbo, p->Absorbed, p->IsIronCurtained(), p->WhatAmI() == AbstractType::Unit && static_cast<UnitClass*>(p)->Deployed,
			p->AttachedBomb != nullptr, archive ? archive->Fetch_ID() : -1, ac.X, ac.Y, dest ? dest->Fetch_ID() : -1, dc.X, dc.Y,
			foot ? static_cast<int>(foot->MegaMission) : -1, foot && foot->MegaTarget ? foot->MegaTarget->Fetch_ID() : -1, p->Berzerk);
		if (auto bomb = p->AttachedBomb)
			LogLine("effect frame=%d bomb-carrier=%d owner=%d attached=%d harmless=%d death=%d timeRule=%d deathRule=%d\n",
				frame, p->Fetch_ID(), bomb->OwnerHouse == house, bomb->Target == p,
				bomb->Harmless, bomb->IsDeathBomb(), RulesClass::Instance->CanDetonateTimeBomb, RulesClass::Instance->CanDetonateDeathBomb);
	};
	for (auto p : InfantryClass::Array) emit(p,p);
	for (auto p : UnitClass::Array) emit(p,p);
	for (auto p : AircraftClass::Array) emit(p,p);
	for (auto p : house->Buildings) emit(p,nullptr);
}
#endif

static bool DispatchCommand(const arena::mailbox::Order& order, HouseClass* pHouse)
{
	const char* name = order.kind;
	const bool sdk = SdkRecordsEnabled();
	CmdKind kind = CmdKind::Extended;
	if (std::strcmp(name, "move") == 0)
		kind = CmdKind::Move;
	else if (std::strcmp(name, "attack_move") == 0)
		kind = CmdKind::AttackMove;
	else if (sdk)
	{
		if (IsArenaTargetCommand(name))
			kind = CmdKind::TargetAction;
		else if (std::strcmp(name, "force_attack") == 0)
			kind = CmdKind::ForceCell;
		else if (std::strcmp(name, "harvest") == 0)
			kind = CmdKind::Harvest;
		else if (IsProductionCommand(name))
			kind = CmdKind::Production;
	}

	const auto subject = static_cast<uint32_t>(order.actor);
	const int cx = static_cast<int>(order.a), cy = static_cast<int>(order.b);
	bool accepted = false;
	if (kind == CmdKind::Extended)
		accepted = sdk && ArenaExtended::Dispatch(name, subject, cx, cy, pHouse);
	else if (kind == CmdKind::TargetAction)
		accepted = cy == 0 && DispatchArenaTargetCommand(name, subject, static_cast<uint32_t>(cx), pHouse);
	else if (kind == CmdKind::Production)
		accepted = sdk && !std::strcmp(name, "unload") && FindOwnBuilding(subject, pHouse)
			? ArenaExtended::Dispatch(name, subject, cx, cy, pHouse)
			: DispatchProduction(name, subject, cx, cy, pHouse);
	else if (cx <= 511 && cy <= 511)
	{
		auto const pUnit = FindOwnUnit(subject, pHouse);
		CellStruct clicked{ static_cast<short>(cx), static_cast<short>(cy) };
		if (kind == CmdKind::ForceCell)
		{
			if (UnitIsOrderable(pUnit) && CanArenaForceFire(pUnit)
				&& ArenaVis::VisibleGroundCell(clicked))
			{
				const auto action = ArenaForceCellAction(pUnit, clicked);
				if (action != Action::None)
				{
					ArenaForceFire force;
					accepted = pUnit->CellClickedAction(action, &clicked, &clicked, false);
				}
			}
		}
		else if (UnitIsOrderable(pUnit) &&
			(kind == CmdKind::Harvest ? VisibleHarvestCell(pUnit, clicked) :
				VisibleMoveCell(pUnit, clicked, !sdk) && (kind != CmdKind::AttackMove || CanAttackMove(pUnit))))
		{
			accepted = pUnit->CellClickedAction(
				kind == CmdKind::Harvest ? Action::Harvest :
				kind == CmdKind::AttackMove ? Action::AttackMoveNav : Action::Move,
				&clicked, &clicked, false);
		}
	}
	return accepted;
}

static void LoadBatch()
{
	HANDLE h = CreateFileA(kCommandFile, GENERIC_READ,
		FILE_SHARE_READ,
		nullptr, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, nullptr);
	if (h == INVALID_HANDLE_VALUE)
		return;

	DWORD size = GetFileSize(h, nullptr);
	if (size == INVALID_FILE_SIZE || size > kCommandReadCap)
	{
		CloseHandle(h);
		LogLine("batch: invalid size; no acknowledgment\n");
		DeleteFileA(kCommandFile);
		return;
	}

	DWORD got = 0;
	BOOL ok = ReadFile(h, g_batchBuffer, size, &got, nullptr);
	CloseHandle(h);
	if (!ok || got != size) return;
	g_batchBuffer[got] = '\0';
	g_batchCount = arena::mailbox::Parse(g_batchBuffer, got, g_batch, g_lastHandledSeq);
	if (!g_batchCount)
	{
		LogLine("batch: malformed or stale; no acknowledgment\n");
		DeleteFileA(kCommandFile);
	}
}

static void ReadCommands(HouseClass* pHouse)
{
	if (g_lastBatchFrame == Unsorted::CurrentFrame) return;
	g_lastBatchFrame = Unsorted::CurrentFrame;
	if (!g_batchCount) LoadBatch();
	if (!g_batchCount) return;
	// Avoid saturating the stock network packet with unrelated missions at once.
	constexpr int perFrame = 8;
	for (int i = 0; i < perFrame && g_batchCursor < g_batchCount; ++i)
	{
		const auto& order = g_batch[g_batchCursor];
		const int before = EventClass::OutList.Count;
		if (before >= EventClass::MAX_EVENTS - kOutListHeadroom)
		{
			LogLine("cmd seq=%llu: deferred (out queue near full) frame=%d\n", order.seq, Unsorted::CurrentFrame);
			return;
		}
		// Some UI producers return success even when they appended nothing.
		const bool requested = DispatchCommand(order, pHouse);
		const int inserted = EventClass::OutList.Count - before;
		if (requested && inserted <= 0 && ++g_batchRetries < arena::mailbox::RetryFrames)
		{
			LogLine("cmd seq=%llu: deferred (no insertion) frame=%d\n", order.seq, Unsorted::CurrentFrame);
			return;
		}
		g_batchRetries = 0;
		++g_batchCursor;
		g_lastHandledSeq = order.seq;
		LogLine("cmd seq=%llu: %s %s id=%u -> %u,%u frame=%d inserted=%d\n", order.seq,
			inserted > 0 ? "dispatched" : requested ? "dropped (retry limit)" : "rejected",
			order.kind, static_cast<unsigned>(order.actor), static_cast<unsigned>(order.a),
			static_cast<unsigned>(order.b), Unsorted::CurrentFrame, inserted);
	}
	if (g_batchCursor == g_batchCount && DeleteFileA(kCommandFile))
	{
		g_ackSeq = g_lastHandledSeq;
		LogLine("batch ack=%llu count=%d frame=%d\n", g_ackSeq, g_batchCount, Unsorted::CurrentFrame);
		g_batchCount = g_batchCursor = 0;
	}
}

// ---------------------------------------------------------------------------
// Snapshot output: arena-view.txt
//   header: YR1 \t engineFrame \t playing|win|loss|not_ready \t lastSeq
//   u lines: u \t id \t cell_x \t cell_y      (own selectable infantry/vehicles)
//   a lines: a \t move|attack_move \t id \t cell_x \t cell_y  (offered orders)
//
// Opt-in rich records, appended only when arena-rich.flag exists in the seat
// directory (all own-side/engine-visible data only; no enemy objects and no
// hidden-map cells are ever emitted):
//   p lines: p \t credits \t powerOutput \t powerDrain      (own house state)
//   o lines: o \t id \t x \t y \t category \t type \t hp \t maxHp (own objects)
//   t lines: t \t x \t y \t landType                        (currently visible)
// ---------------------------------------------------------------------------

static bool RichRecordsEnabled()
{
	return GetFileAttributesA(kRichFlag) != INVALID_FILE_ATTRIBUTES;
}

static bool CargoRecordsEnabled()
{
	return GetFileAttributesA(kCargoFlag) != INVALID_FILE_ATTRIBUTES;
}

// Alive, on-map, not-limbo object owned by the current player. Broader than
// UnitIsOrderable on purpose: the o lines describe state, not orderability.
static bool RichObjectVisible(TechnoClass* pObj, HouseClass* pHouse)
{
	return pObj
		&& pObj->IsAlive
		&& pObj->Health > 0
		&& pObj->IsOnMap
		&& !pObj->InLimbo
		&& pObj->Owner == pHouse
		&& pObj->GetOwningHouse() == pHouse;
}

// Flatten a raw type ID into a bounded printable-ASCII token (no tab, no
// whitespace, no pointer or engine internals).
static void SanitizeTypeToken(const char* raw, char* out, size_t outCap)
{
	size_t n = 0;
	if (raw)
	{
		for (; raw[n] && n < outCap - 1; ++n)
		{
			const unsigned char c = static_cast<unsigned char>(raw[n]);
			out[n] = (c > 32 && c < 127) ? static_cast<char>(c) : '_';
		}
	}
	if (n == 0)
	{
		out[0] = '?';
		++n;
	}
	out[n] = '\0';
}

// Bounded so a view cannot grow past kViewCap and a scan cannot run wild on
// a huge map; rows are one per map cell, so no dedup structure is needed.
static constexpr int kRichTerrainCap = 4096;

static size_t AppendOwnObjects(char* out, size_t cap, size_t len, HouseClass* pHouse, bool sdk)
{
	// p: own house economy/power as the engine's UI computes them.
	if (cap - len < 96)
		return len;
	int n = std::snprintf(out + len, cap - len, "p\t%d\t%d\t%d\n",
		pHouse->Balance, pHouse->PowerOutput, pHouse->PowerDrain);
	if (n > 0)
		len += static_cast<size_t>(n);

	// o: own alive/on-map objects of the combatant categories.
	int objectCount = 0;
	auto emitObj = [&](TechnoClass* pObj, const char* category)
	{
		if ((sdk && objectCount >= kOwnLimit) || !RichObjectVisible(pObj, pHouse))
			return;
		auto const cell = CellClass::Coord2Cell(pObj->Location);
		auto const pCell = MapClass::Instance.TryGetCellAt(cell);
		if (!pCell)
			return;
		if (cap - len < 96)
			return;
		auto const pType = pObj->GetTechnoType();
		char token[24];
		SanitizeTypeToken(pType ? pType->ID : nullptr, token, sizeof(token));
		const int maxHp = (pType && pType->Strength > 0) ? pType->Strength : pObj->Health;
		// Own-harvester cargo in ore-volume units (TechnoTypeClass Storage is
		// the 25-credit unit count; GetStoragePercentage is the load fraction).
		// This is the same public pip information the stock sidebar shows, so
		// a manual cash-out never has to guess whether the hull is empty.
		char cargo[24] = "";
		if (sdk && CargoRecordsEnabled() && pObj->WhatAmI() == AbstractType::Unit)
		{
			const auto unit = static_cast<UnitClass*>(pObj);
			if (unit->Type && unit->Type->Harvester && unit->Type->Storage > 0)
			{
				const double load = pObj->GetStoragePercentage() * unit->Type->Storage;
				const int volume = load > 0.0 ? static_cast<int>(load + 0.5) : 0;
				if (volume > 0)
					std::snprintf(cargo, sizeof(cargo), "\tcargo\t%d", volume);
			}
		}
		n = std::snprintf(out + len, cap - len, "o\t%u\t%d\t%d\t%s\t%s\t%d\t%d%s%s\n",
			static_cast<unsigned>(pObj->Fetch_ID()),
			static_cast<int>(pCell->MapCoords.X),
			static_cast<int>(pCell->MapCoords.Y),
			category, token, pObj->Health, maxHp, sdk && ArenaRepairIFV(pObj) ? "\trepair" : "", cargo);
		if (n > 0)
		{
			len += static_cast<size_t>(n);
			++objectCount;
			if (sdk)
			{
				g_sdkOwnIds[g_sdkOwnCount++] = static_cast<uint32_t>(pObj->Fetch_ID());
				if (pObj->WhatAmI() == AbstractType::Building)
					g_sdkBuildingIds[g_sdkBuildingCount++] = static_cast<uint32_t>(pObj->Fetch_ID());
			}
		}
	};

	// Reserve own buildings first in SDK snapshots so repair/sell and
	// economy observations remain useful even after building a large army.
	if (sdk)
		for (int i = 0; i < BuildingClass::Array.Count && cap - len >= 64; ++i)
			emitObj(BuildingClass::Array[i], "building");
	for (int i = 0; i < InfantryClass::Array.Count && cap - len >= 64; ++i)
		emitObj(InfantryClass::Array[i], "infantry");
	for (int i = 0; i < UnitClass::Array.Count && cap - len >= 64; ++i)
	{
		if (auto p = UnitClass::Array[i])
			emitObj(p, sdk && p->Type && p->Type->Naval ? "naval" : "vehicle");
	}
	if (!sdk)
		for (int i = 0; i < BuildingClass::Array.Count && cap - len >= 64; ++i)
			emitObj(BuildingClass::Array[i], "building");
	for (int i = 0; i < AircraftClass::Array.Count && cap - len >= 64; ++i)
		emitObj(AircraftClass::Array[i], "aircraft");
	return len;
}

static size_t AppendTerrain(char* out, size_t cap, size_t len, bool sdk, HouseClass* house)
{
	// t: land type of cells currently visible to the current player, i.e.
	// neither black-shrouded nor war-fogged. This is the same per-player
	// shroud/fog state the engine's renderer reads; it is checked only here
	// (never inferred from path validation) and only for the playable map
	// bounds, so nothing beyond what the player can already see is emitted.
	const auto& bounds = MapClass::Instance.MapCoordBounds;
	int emitted = sdk ? ArenaVis::g_terrainProofCount : 0;
	int wallRows = 0;
	for (int y = bounds.Top; y <= bounds.Bottom && emitted < kRichTerrainCap; ++y)
	{
		for (int x = bounds.Left; x <= bounds.Right && emitted < kRichTerrainCap; ++x)
		{
			const CellStruct cs{ static_cast<short>(x), static_cast<short>(y) };
			if (sdk && !ArenaVis::VisibleGroundCell(cs)) continue;
			auto const pCell = MapClass::Instance.TryGetCellAt(cs);
			if (!pCell || pCell->IsShrouded() || pCell->IsFogged())
				continue;
			const int kind = static_cast<int>(pCell->LandType);
			if (kind < 0 || kind > 11)
				continue; // LandType::None or unexpected: emit only 0..11
			if (cap - len < 160)
			{
				emitted = kRichTerrainCap;
				break;
			}
			if (!sdk || !ArenaVis::TerrainProofWritten(x, y))
			{
				len += ArenaVis::FormatTerrain(out + len, cap - len, cs, pCell, sdk);
				++emitted;
			}
			if (sdk && wallRows < 128 && ArenaExtended::CanSellWall(cs, house))
			{
				len += std::snprintf(out + len, cap - len, "a\tsell_wall\t0\t%d\t%d\n", x, y);
				++wallRows;
			}
		}
	}
	return len;
}

static size_t AppendSkirmishProof(char* out, size_t cap, size_t len, HouseClass* player)
{
	if (!SessionClass::IsSkirmish())
		return len;
	int opponents = 0, hard = 0;
	for (auto house : HouseClass::Array)
	{
		if (!house || house == player || !house->Type || house->Type->MultiplayPassive || house->IsObserver())
			continue;
		++opponents;
		if (!house->IsHumanPlayer && house->AIDifficulty == AIDifficulty::Hard)
			++hard;
	}
	const int n = std::snprintf(out + len, cap - len, "s\t%d\t%d\n", opponents, hard);
	return n > 0 && static_cast<size_t>(n) < cap - len ? len + static_cast<size_t>(n) : len;
}

static size_t AppendUnitLines(char* out, size_t cap, size_t len, HouseClass* pHouse, bool sdk)
{
	int orderRows = 0;
	int forceRows = 0;
	auto emit = [&](FootClass* pFoot)
	{
		if ((sdk && g_sdkActorCount >= kOwnLimit) || !pFoot || !UnitIsOurs(pFoot, pHouse) || !UnitIsOrderable(pFoot))
			return;
		if (sdk && !SdkIdWasEmitted(pFoot->Fetch_ID(), g_sdkOwnIds, g_sdkOwnCount)) return;
		// Own units are always inside own vision by engine definition; still
		// resolve the real cell object so we never print a non-existent cell.
		auto const cell = CellClass::Coord2Cell(pFoot->Location);
		auto const pCell = MapClass::Instance.TryGetCellAt(cell);
		if (!pCell)
			return;
		// snprintf returns the length that *would* be written; stop before
		// the buffer could be overrun and give up on further lines.
		if (cap - len < 96)
			return;
		int n = std::snprintf(out + len, cap - len, "u\t%u\t%d\t%d\n",
			static_cast<unsigned>(pFoot->Fetch_ID()),
			static_cast<int>(pCell->MapCoords.X),
			static_cast<int>(pCell->MapCoords.Y));
		if (n > 0)
		{
			len += static_cast<size_t>(n);
			if (sdk)
				g_sdkActorIds[g_sdkActorCount++] = static_cast<uint32_t>(pFoot->Fetch_ID());
		}
		const bool attackMove = CanAttackMove(pFoot);
		const bool canForce = sdk && CanArenaForceFire(pFoot);
		for (const int radius : kRadii)
		{
			for (auto const& d : kDirections)
			{
				const CellStruct dest{
					static_cast<short>(cell.X + d[0] * radius),
					static_cast<short>(cell.Y + d[1] * radius)
				};
				if (cap - len < 96)
					return;
				if (orderRows >= 1800)
					return;
				if (canForce && forceRows < 256 && ArenaVis::VisibleGroundCell(dest)
					&& ArenaForceCellAction(pFoot, dest) != Action::None
					&& ArenaVis::AppendTerrainProof(out, cap, len, dest))
				{
					n = std::snprintf(out + len, cap - len, "a\tforce_attack\t%u\t%d\t%d\n",
						static_cast<unsigned>(pFoot->Fetch_ID()), dest.X, dest.Y);
					if (n > 0) len += static_cast<size_t>(n);
					++forceRows;
					++orderRows;
				}
				if (sdk && orderRows < 1800 && VisibleHarvestCell(pFoot, dest))
				{
					n = std::snprintf(out + len, cap - len, "a\tharvest\t%u\t%d\t%d\n",
						static_cast<unsigned>(pFoot->Fetch_ID()), dest.X, dest.Y);
					if (n > 0) len += static_cast<size_t>(n);
					++orderRows;
				}
				if (orderRows >= 1800 || !VisibleMoveCell(pFoot, dest, true))
					continue;
				n = std::snprintf(out + len, cap - len, "a\tmove\t%u\t%d\t%d\n",
					static_cast<unsigned>(pFoot->Fetch_ID()), dest.X, dest.Y);
				if (n > 0)
					len += static_cast<size_t>(n);
				++orderRows;
				if (attackMove && orderRows < 1800)
				{
					n = std::snprintf(out + len, cap - len, "a\tattack_move\t%u\t%d\t%d\n",
						static_cast<unsigned>(pFoot->Fetch_ID()), dest.X, dest.Y);
					if (n > 0)
						len += static_cast<size_t>(n);
					++orderRows;
				}
			}
		}
	};

	for (int i = 0; i < InfantryClass::Array.Count && len < cap - 64; ++i)
		if (auto p = InfantryClass::Array[i])
			emit(p);
	for (int i = 0; i < UnitClass::Array.Count && len < cap - 64; ++i)
		if (auto p = UnitClass::Array[i])
			emit(p);
	if (sdk)
		for (int i = 0; i < AircraftClass::Array.Count && len < cap - 64; ++i)
			if (auto p = AircraftClass::Array[i])
				emit(p);
	return len;
}

static bool WriteView(HouseClass* pHouse, const char* status)
{
	const bool sdk = SdkRecordsEnabled();
	const size_t cap = sdk ? kSdkViewCap : kViewCap;
	char* buf = static_cast<char*>(LocalAlloc(LMEM_FIXED, cap));
	if (!buf)
		return false;

	size_t len = static_cast<size_t>(std::snprintf(buf, cap,
		"YR1\t%d\t%s\t%llu\n",
		Unsorted::CurrentFrame,
		status,
		static_cast<unsigned long long>(g_ackSeq)));
	if (sdk) len += std::snprintf(buf + len, cap - len, "v\t6\n");

	if (std::strcmp(status, "playing") == 0)
	{
		if (sdk)
		{
#ifdef DEBUG
			LogEffectState(pHouse);
#endif
			len = AppendSkirmishProof(buf, cap, len, pHouse);
			g_sdkActorCount = g_sdkBuildingCount = g_sdkOwnCount = 0;
			ArenaVis::ResetTerrainProof();
			len = AppendOwnObjects(buf, len + (52u << 10), len, pHouse, true);
			len = AppendUnitLines(buf, len + (90u << 10), len, pHouse, true);
			len = AppendProduction(buf, len + (32u << 10), len, pHouse);
			len = AppendEnemies(buf, len + (32u << 10), len, pHouse);
			len = AppendArenaTargetActions(buf, len + (16u << 10), len, pHouse);
			len = ArenaExtended::AppendCapabilities(buf, len, len + (148u << 10), pHouse);
			len = AppendTerrain(buf, cap, len, true, pHouse);
		}
		else
		{
			len = AppendUnitLines(buf, cap, len, pHouse, false);
			if (RichRecordsEnabled())
			{
				len = AppendOwnObjects(buf, cap, len, pHouse, false);
				len = AppendTerrain(buf, cap, len, false, pHouse);
			}
		}
	}

	HANDLE h = CreateFileA(kViewTmp, GENERIC_WRITE, 0, nullptr,
		CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
	if (h == INVALID_HANDLE_VALUE)
	{
		LocalFree(buf);
		return false;
	}

	DWORD written = 0;
	BOOL ok = WriteFile(h, buf, static_cast<DWORD>(len), &written, nullptr)
		&& written == len;
	FlushFileBuffers(h);
	CloseHandle(h);
	LocalFree(buf);

	wchar_t tmpW[MAX_PATH], viewW[MAX_PATH];
	int n1 = MultiByteToWideChar(CP_ACP, 0, kViewTmp, -1, tmpW, MAX_PATH);
	int n2 = MultiByteToWideChar(CP_ACP, 0, kViewFile, -1, viewW, MAX_PATH);
	return ok && n1 && n2
		&& MoveFileExW(tmpW, viewW, MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH);
}

// ---------------------------------------------------------------------------
// Frame hook
// ---------------------------------------------------------------------------

static DWORD g_lastViewTick = 0;
static int   g_lastViewFrame = -1;
static const char* g_lastStatus = "";
static uint64_t g_lastViewAck = 0;

// 0x55D360 is the top of Main_Loop's per-frame step (same address Phobos
// uses for MainLoop_FrameStep_Begin). Runs on the game thread, once per
// engine frame.
DEFINE_HOOK(0x55D360, MainLoop_FrameStep_ArenaBridge, 0x5)
{
	HouseClass* pHouse = nullptr;
	OwnHouseReady(&pHouse);
	const char* status = MatchStatus(pHouse);
	if (ArenaOnline::Enabled())
	{
		if (std::strcmp(status, "playing") == 0) ArenaOnline::Announce(pHouse);
		if (!ArenaOnline::Armed(pHouse)) return 0;
	}

	if (std::strcmp(status, "playing") == 0)
		ReadCommands(pHouse);

	const DWORD now = GetTickCount();
	const bool due = (now - g_lastViewTick) >= kViewPeriodMs;
	const bool dirty = Unsorted::CurrentFrame != g_lastViewFrame || g_ackSeq != g_lastViewAck;
	if (((std::strcmp(status, g_lastStatus) != 0) || (due && (dirty || g_lastViewTick == 0)))
		&& WriteView(pHouse, status))
	{
		g_lastViewTick = now;
		g_lastViewFrame = Unsorted::CurrentFrame;
		g_lastViewAck = g_ackSeq;
		g_lastStatus = status;
	}

	return 0;
}

DEFINE_HOOK(0x72DFB0, ExitGameLoop_ArenaBridge, 0x6)
{
	HouseClass* house = nullptr;
	OwnHouseReady(&house);
	if (ArenaOnline::Enabled() && !ArenaOnline::Armed(house)) return 0;
	const char* status = MatchStatus(house);
	if (std::strcmp(status, "win") == 0 || std::strcmp(status, "loss") == 0)
		for (int tries = 0; tries < 4 && !WriteView(house, status); ++tries)
			Sleep(5);
	return 0;
}

// ---------------------------------------------------------------------------
// DLL entry / optional Syringe handshake
// ---------------------------------------------------------------------------

extern "C" __declspec(dllexport) HRESULT __cdecl SyringeHandshake(SyringeHandshakeInfo* pInfo)
{
	// Called inside the Syringe launcher process, not the game.
	if (!pInfo || pInfo->cbSize < static_cast<int>(sizeof(SyringeHandshakeInfo)))
		return E_FAIL;

	static char message[256];
	std::snprintf(message, sizeof(message),
		"RA Arena native bridge; exe crc=%08X ts=%08X", pInfo->exeCRC, pInfo->exeTimestamp);
	const int len = static_cast<int>(std::strlen(message));
	if (pInfo->Message && pInfo->cchMessage > 0)
	{
		std::strncpy(pInfo->Message, message, static_cast<size_t>(pInfo->cchMessage) - 1);
		pInfo->Message[pInfo->cchMessage - 1] = '\0';
		if (pInfo->cchMessage > len)
			pInfo->cchMessage = len;
	}
	return S_OK; // hooks are always safe to apply; runtime guards handle state
}

BOOL WINAPI DllMain(HINSTANCE, DWORD reason, LPVOID)
{
	if (reason == DLL_PROCESS_DETACH && g_log)
	{
		std::fclose(g_log);
		g_log = nullptr;
	}
	return TRUE;
}
