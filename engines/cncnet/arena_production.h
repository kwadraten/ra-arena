// arena_production - production/sidebar extension for the RA Arena YR 1.001 bridge.
//
// This header is #included by native\arena_native.cpp right after the command
// parsing helpers (before HandleCommandLine), so it can reuse the TU-local
// helpers (LogLine, SdkRecordsEnabled, UnitIsOrderable, UnitIsOurs,
// FindOwnUnit, kOutListHeadroom) without changing their visibility.
// Everything below is self-contained apart from additional YRpp headers,
// which are idempotent (#pragma once).
//
// Protocol additions (all opt-in; emitted only when the seat directory contains
// "arena-sdk.flag", see SdkRecordsEnabled):
//
//   q \t category \t typeCode \t progress \t state \t queuedCount
//       category = building|defense|infantry|vehicle|aircraft|naval
//       typeCode = published rules ID (e.g. GAPOWR); only the command path
//                  uses the internal type index.
//       progress = 0..100 (54-step cameo clock normalised; 100 == IsDone())
//       state    = building | paused | ready | queued
//                  "ready" means the factory product is complete: for
//                  building/defense it is awaiting a `place` command.
//                  "paused" covers manual suspension AND the engine's
//                  out-of-credits OnHold.
//       queuedCount >= 0 counts QueuedObjects entries of this type (the item
//                  currently in production is not counted).
//                  Types that are queued but not in production appear with
//                  progress 0 and state "queued".
//
//   a \t kind \t subject \t arg1 \t arg2 \t typeCode \t category
//       (7 columns; the 5-column move/attack_move records are unchanged.
//        category is the same lane tag used by q records.)
//
//       produce subject = AbstractType enum (BuildingType=7, InfantryType=16,
//                         UnitType=40, AircraftType=3), arg1 = type array index,
//                         arg2 = naval flag 0/1 (only meaningful for UnitType)
//       hold/resume/cancel same encoding as produce; hold pauses the item
//                         currently in production (the vanilla sidebar suspend),
//                         cancel abandons production/queue of that type.
//       place   subject = completed BuildingType index, arg1/arg2 = target
//                         foundation top-left cell X/Y.
//       deploy  subject = Fetch_ID of an own unit (MCV), arg1 = arg2 = 0,
//                         typeCode = its rules ID.
//       repair  subject = Fetch_ID of an own building, arg1 = arg2 = 0,
//                         typeCode = its rules ID (wrench toggle).
//       sell    subject = Fetch_ID of an own building, arg1 = arg2 = 0,
//                         typeCode = its rules ID.
//
// Dispatch uses the same channels the in-game UI uses and nothing else:
//   produce/hold/cancel -> EventClass::OutList.Add(EventClass(house,
//                         EventType::Produce/Suspend/Abandon, rtti, heap, naval))
//   place               -> EventClass::OutList.Add(EventClass(house,
//                         EventType::Place, AbstractType::Building, heap,
//                         naval, cell))   -- the exact event the sidebar emits
//   deploy              -> pUnit->ClickedEvent(EventType::Deploy)
//                         (native deploy hotkey)
//   repair/sell         -> BuildingClass::ClickedEvent(EventType::Repair/Sell),
//                         the same helper ObjectClickedAction uses for the
//                         primary-factory click (see Phobos
//                         Hooks.Unload.cpp usage of ClickedEvent).
//
// place is additionally gated by the same checks the placement cursor uses:
// every foundation cell must exist on the map and be neither shrouded nor
// fogged for THIS seat (per-player visibility bits, never inferred), and the
// native BuildingTypeClass::CanPlaceHere + DisplayClass::PassesProximityCheck
// pair (the same combination ra2yrcpp's PlaceQuery uses) must accept the cell.
// No pointer values, no opponent objects, no hidden-map data are emitted.
//
// Command intake: production commands arrive through the same arena-command.txt
// 5-field line as move/attack_move -- `seq\tkind\tsubject\targ1\targ2` -- with
// kind in {produce,hold,resume,cancel,place,deploy,repair,sell}. The view-side
// `a` records carry the rules ID and category; those are not command fields.

#pragma once

#include <cstdarg>
#include <cstdint>
#include <cstdio>
#include <cstring>

#include <FactoryClass.h>
#include <BuildingTypeClass.h>
#include <InfantryTypeClass.h>
#include <UnitTypeClass.h>
#include <AircraftTypeClass.h>
#include <DisplayClass.h>
#include <HouseClass.h>
#include <MapClass.h>
#include <CellClass.h>
#include <EventClass.h>
#include <GeneralDefinitions.h>

// SdkRecordsEnabled()/kSdkFlag are defined in the including TU; the snapshot
// records in this header are emitted only when "arena-sdk.flag" is present.

// ---------------------------------------------------------------------------
// Type-array helpers
// ---------------------------------------------------------------------------

// Resolve (AbstractType enum, array index) -> TechnoTypeClass*, bounds-checked
// against the concrete type arrays. Returns nullptr for unsupported rtti or
// out-of-range indices so callers can never form an unchecked pointer.
static TechnoTypeClass* ProductionTypeAt(AbstractType rtti, int index)
{
	if (index < 0)
		return nullptr;
	switch (rtti)
	{
	case AbstractType::BuildingType:
		return index < BuildingTypeClass::Array.Count
			? BuildingTypeClass::Array[index] : nullptr;
	case AbstractType::InfantryType:
		return index < InfantryTypeClass::Array.Count
			? InfantryTypeClass::Array[index] : nullptr;
	case AbstractType::UnitType:
		return index < UnitTypeClass::Array.Count
			? UnitTypeClass::Array[index] : nullptr;
	case AbstractType::AircraftType:
		return index < AircraftTypeClass::Array.Count
			? AircraftTypeClass::Array[index] : nullptr;
	default:
		return nullptr;
	}
}

// Index of a TechnoType inside its own type array (== the event HeapID).
static int ProductionTypeIndex(const TechnoTypeClass* pType)
{
	if (!pType)
		return -1;
	switch (pType->WhatAmI())
	{
	case AbstractType::BuildingType:
		return static_cast<const BuildingTypeClass*>(pType)->ArrayIndex;
	case AbstractType::InfantryType:
		return static_cast<const InfantryTypeClass*>(pType)->ArrayIndex;
	case AbstractType::UnitType:
		return static_cast<const UnitTypeClass*>(pType)->ArrayIndex;
	case AbstractType::AircraftType:
		return static_cast<const AircraftTypeClass*>(pType)->ArrayIndex;
	default:
		return -1;
	}
}

// Sidebar lane for a type; matches the q/a `category` column.
static const char* ProductionCategory(const TechnoTypeClass* pType)
{
	if (!pType)
		return "none";
	switch (pType->WhatAmI())
	{
	case AbstractType::BuildingType:
		return static_cast<const BuildingTypeClass*>(pType)->BuildCat == BuildCat::Combat
			? "defense" : "building";
	case AbstractType::InfantryType:  return "infantry";
	case AbstractType::UnitType:      return pType->Naval ? "naval" : "vehicle";
	case AbstractType::AircraftType:  return "aircraft";
	default:                          return "none";
	}
}

// ---------------------------------------------------------------------------
// Factory helpers
// ---------------------------------------------------------------------------

// The house's primary production lane per category (what the sidebar drives).
// "defense" is the BuildCat::Combat building lane; "naval" is the Naval
// UnitType lane (Primary_ForShips). Returned factories are never nullptr for
// lanes the engine created; callers still must check.
static FactoryClass* ProductionLaneFactory(HouseClass* pHouse, const char* category)
{
	if (!pHouse || !category)
		return nullptr;
	if (std::strcmp(category, "building") == 0)
		return pHouse->GetPrimaryFactory(AbstractType::BuildingType, false, BuildCat::DontCare);
	if (std::strcmp(category, "defense") == 0)
		return pHouse->GetPrimaryFactory(AbstractType::BuildingType, false, BuildCat::Combat);
	if (std::strcmp(category, "infantry") == 0)
		return pHouse->GetPrimaryFactory(AbstractType::InfantryType, false, BuildCat::DontCare);
	if (std::strcmp(category, "vehicle") == 0)
		return pHouse->GetPrimaryFactory(AbstractType::UnitType, false, BuildCat::DontCare);
	if (std::strcmp(category, "naval") == 0)
		return pHouse->GetPrimaryFactory(AbstractType::UnitType, true, BuildCat::DontCare);
	if (std::strcmp(category, "aircraft") == 0)
		return pHouse->GetPrimaryFactory(AbstractType::AircraftType, false, BuildCat::DontCare);
	return nullptr;
}

static bool ProductionMayStart(HouseClass* house, TechnoTypeClass* type)
{
	const auto rtti = type->WhatAmI();
	const bool building = rtti == AbstractType::BuildingType;
	if (building)
	{
		auto const lane = ProductionLaneFactory(house, ProductionCategory(type));
		if (lane && lane->Object)
			return false;
	}
	if (house->CanBuild(type, false, !building) != CanBuildResult::Buildable)
		return false;
	// Naval on a *building* describes its products, not the construction
	// yard it requires. Only naval UnitTypes need a naval producer.
	const bool needsNavalFactory = rtti == AbstractType::UnitType && type->Naval;
	for (auto b : house->Buildings)
		if (RichObjectVisible(b, house) && b->Type && b->Type->Factory == rtti
			&& b->Type->Naval == needsNavalFactory)
			return true;
	return false;
}

// Normalize the 54-step cameo clock to 0..100. IsDone() forces 100.
static int ProductionProgress(const FactoryClass* pFactory)
{
	if (!pFactory || !pFactory->Object)
		return 0;
	if (pFactory->IsDone())
		return 100;
	int v = pFactory->Production.Value * 100 / 54;
	if (v < 0)   v = 0;
	if (v > 100) v = 100;
	return v;
}

// How many QueuedObjects entries are `pType` (the in-production item is the
// factory's Object, not part of QueuedObjects).
static int ProductionQueueCount(const FactoryClass* pFactory, const TechnoTypeClass* pType)
{
	if (!pFactory || !pType)
		return 0;
	int n = 0;
	for (int i = 0; i < pFactory->QueuedObjects.Count; ++i)
		if (pFactory->QueuedObjects[i] == pType)
			++n;
	return n;
}

// Find an own factory lane that holds a COMPLETED building of type index
// `typeIndex` (ready, awaiting placement). Scans every factory of the house,
// not just the two primaries, and only accepts real Building objects so a
// stale pointer can never be mistaken for a ready product.
static bool OwnReadyProductExists(HouseClass* pHouse, int typeIndex)
{
	if (!pHouse || typeIndex < 0)
		return false;
	for (int i = 0; i < FactoryClass::Array.Count; ++i)
	{
		auto const pFactory = FactoryClass::Array[i];
		if (!pFactory || pFactory->Owner != pHouse || !pFactory->IsDone())
			continue;
		auto const pObj = pFactory->Object;
		if (!pObj || pObj->WhatAmI() != AbstractType::Building)
			continue;
		auto const pType = static_cast<BuildingClass*>(pObj)->Type;
		if (pType && pType->ArrayIndex == typeIndex)
			return true;
	}
	return false;
}

// Find an own building by wire id (Fetch_ID) for repair/sell.
static BuildingClass* FindOwnBuilding(uint32_t id, HouseClass* pHouse)
{
	for (int i = 0; i < BuildingClass::Array.Count; ++i)
	{
		auto const pBld = BuildingClass::Array[i];
		if (pBld
			&& pBld->IsAlive
			&& pBld->Health > 0
			&& pBld->IsOnMap
			&& !pBld->InLimbo
			&& pBld->Owner == pHouse
			&& pBld->GetOwningHouse() == pHouse
			&& static_cast<uint32_t>(pBld->Fetch_ID()) == id)
		{
			return pBld;
		}
	}
	return nullptr;
}

// ---------------------------------------------------------------------------
// Placement legality (the same pair the placement cursor uses)
// ---------------------------------------------------------------------------

// Foundation footprint (offsets from the top-left anchor cell). The engine
// terminates the list with {0x7FFF,0x7FFF}; never trust more than 0x7F entries
// (DisplayClass foundation copies are bounded similarly).
static constexpr int kMaxFoundationCells = 0x7F;

// Every foundation cell must be on the map and currently visible to this seat
// (same per-player IsShrouded/IsFogged bits the renderer reads).
static bool ProductionFoundationVisible(BuildingTypeClass* pType, const CellStruct& topLeft,
	HouseClass* deployOwner = nullptr, const CellStruct* deployerCell = nullptr)
{
	if (!pType || topLeft.X < 0 || topLeft.Y < 0 || topLeft.X > 511 || topLeft.Y > 511)
		return false;
	auto const pFoundation = pType->GetFoundationData(true);
	if (!pFoundation)
		return false;
	for (int i = 0; i < kMaxFoundationCells; ++i)
	{
		const CellStruct off = pFoundation[i];
		if (off.X == 0x7FFF && off.Y == 0x7FFF)
			return true;
		const int x = topLeft.X + off.X, y = topLeft.Y + off.Y;
		if (x < 0 || y < 0 || x > 511 || y > 511)
			return false;
		const CellStruct cell{ static_cast<short>(x), static_cast<short>(y) };
		if (!ArenaUsableCell(cell))
			return false;
		auto const pCell = MapClass::Instance.TryGetCellAt(cell);
		if (!pCell || pCell->IsShrouded() || pCell->IsFogged() || pCell->GapsCoveringThisCell)
			return false;
		// The MCV occupies its own cell during this read-only preflight.
		// The actual synchronized Deploy event checks that cell as well.
		if (deployerCell && !(cell == *deployerCell)
			&& !pCell->CanThisExistHere(pType->SpeedType, pType, deployOwner))
			return false;
	}
	return false;
}

// Native UI legality: proximity (adjacent-to-own-buildings) + per-cell
// footprint check. PlaceAnywhere=yes bypasses the proximity requirement in the
// engine UI as well.
static bool ProductionPlaceLegal(BuildingTypeClass* pType, const CellStruct& topLeft, HouseClass* pHouse)
{
	if (!pType || !pHouse)
		return false;
	if (!pType->PlaceAnywhere)
	{
		auto const pFoundation = pType->GetFoundationData(true);
		if (!pFoundation)
			return false;
		CellStruct pos = topLeft;
		// foundationData is the full offset array, not a single entry.
		if (!DisplayClass::Instance.PassesProximityCheck(
			pType, pHouse->ArrayIndex, pFoundation, &pos))
		{
			return false;
		}
	}
	CellStruct cell = topLeft;
	return pType->CanPlaceHere(&cell, pHouse);
}

// Combined gate used both for `place` command dispatch and for enumerating
// `a place` offers.
static bool ProductionPlaceAllowed(BuildingTypeClass* pType, const CellStruct& topLeft, HouseClass* pHouse)
{
	return ProductionFoundationVisible(pType, topLeft)
		&& ProductionPlaceLegal(pType, topLeft, pHouse);
}

static bool ProductionCanRequestDeploy(FootClass* unit)
{
	if (!UnitIsOrderable(unit) || unit->IsDeploying || unit->CurrentMission == Mission::Unload || unit->QueuedMission == Mission::Unload)
		return false;
	auto const type = unit->GetTechnoType();
	if (!type)
		return false;
	if (unit->WhatAmI() == AbstractType::Unit && type->DeploysInto)
	{
		// MCVs use the normal Deploy event, not the simple-deployer predicate.
		// Do not call the stock self-target cursor check here: it temporarily
		// removes the vehicle from the occupancy list. Let Deploy resolve
		// actual occupancy through the synchronized native mission.
		const auto occupied = unit->GetMapCoords();
		auto pos = occupied;
		auto const building = type->DeploysInto;
		if (building->GetFoundationWidth() > 2 || building->GetFoundationHeight(false) > 2)
			pos += CellStruct{ -1, -1 };
		return ProductionFoundationVisible(building, pos, unit->Owner, &occupied);
	}
	return unit->CanDeployNow() || (unit->Passengers.NumPassengers == 0 && unit->CanDeploySlashUnload());
}

static bool ArenaTransportType(const TechnoClass* unit)
{
	if (!unit || (unit->WhatAmI() != AbstractType::Unit && unit->WhatAmI() != AbstractType::Aircraft))
		return false;
	auto const type = unit->GetTechnoType();
	return type && type->Passengers > 0;
}

static bool ArenaCanUnload(FootClass* unit, HouseClass* house)
{
	if (!ArenaTransportType(unit) || !UnitIsOrderable(unit))
		return false;
	const bool own = UnitIsOurs(unit, house);
	const bool ready = !unit->IsDeploying && unit->CurrentMission != Mission::Unload
		&& unit->QueuedMission != Mission::Unload && ArenaUsableCell(unit->GetMapCoords());
	return Policy::AllowsUnload(own, ready, unit->Passengers.NumPassengers > 0,
		unit->CanDeploySlashUnload());
}

static bool ArenaBuildingSelling(const BuildingClass* b)
{
	return b->CurrentMission == Mission::Selling || b->QueuedMission == Mission::Selling;
}

// ---------------------------------------------------------------------------
// Snapshot records
// ---------------------------------------------------------------------------

static size_t AppendProductionPlaceOffers(
	char* out, size_t cap, size_t len, HouseClass* pHouse, BuildingTypeClass* pType);

// Emits the q/a production records. Called per snapshot; returns the new
// buffer length. Opt-in: without arena-sdk.flag this is a no-op so the
// original protocol stays byte-identical.
static size_t AppendProduction(char* out, size_t cap, size_t len, HouseClass* pHouse)
{
	if (!pHouse || len >= cap || !SdkRecordsEnabled())
		return len;

	int actionRows = 0;
	auto emit = [&](const char* fmt, ...) -> bool
	{
		if (len >= cap || cap - len < 80 || (fmt[0] == 'a' && actionRows >= 1024))
			return false;
		va_list args;
		va_start(args, fmt);
		const int n = std::vsnprintf(out + len, cap - len, fmt, args);
		va_end(args);
		// vsnprintf reports the would-be length; never advance past what was
		// actually written so a truncation cannot overrun the view buffer.
		if (n <= 0 || static_cast<size_t>(n) >= cap - len)
			return false;
		len += static_cast<size_t>(n);
		if (fmt[0] == 'a') ++actionRows;
		return true;
	};

	// ------------------------------------------------------------------
	// q records: one per in-production item + one per queued type per lane.
	// ------------------------------------------------------------------
	static const char* const kLanes[] = {
		"building", "defense", "infantry", "vehicle", "naval", "aircraft"
	};
	for (const char* lane : kLanes)
	{
		auto const pFactory = ProductionLaneFactory(pHouse, lane);
		if (!pFactory)
			continue;

		const bool ready   = pFactory->IsDone();
		const bool paused  = !ready && (pFactory->IsSuspended || pFactory->OnHold);
		const char* state  = ready ? "ready" : (paused ? "paused" : "building");
		const int progress = ProductionProgress(pFactory);

		if (auto const pObj = pFactory->Object)
		{
			if (auto const pType = pObj->GetTechnoType())
			{
				const int idx = ProductionTypeIndex(pType);
				if (idx >= 0)
				{
					char token[24];
					SanitizeTypeToken(pType->ID, token, sizeof(token));
					emit("q\t%s\t%s\t%d\t%s\t%d\n",
						ProductionCategory(pType), token, progress, state,
						ProductionQueueCount(pFactory, pType));

					// place offers for a completed own building product.
					if (ready && pObj->WhatAmI() == AbstractType::Building)
					{
						auto const pBldType = static_cast<BuildingClass*>(pObj)->Type;
						len = AppendProductionPlaceOffers(out, cap, len, pHouse, pBldType);
					}
				}
			}
		}

		// Queued-but-not-producing types: dedupe by pointer, report the count.
		TechnoTypeClass* seen[64];
		int nSeen = 0;
		for (int i = 0; i < pFactory->QueuedObjects.Count; ++i)
		{
			auto const pType = pFactory->QueuedObjects[i];
			if (!pType || (pFactory->Object && pType == pFactory->Object->GetTechnoType()))
				continue;
			bool dup = false;
			for (int s = 0; s < nSeen; ++s)
				if (seen[s] == pType) { dup = true; break; }
			if (dup)
				continue;
			if (nSeen >= 64)
				break; // dedupe table full: stop rather than emit duplicates
			seen[nSeen++] = pType;
			const int idx = ProductionTypeIndex(pType);
			if (idx >= 0)
			{
				char token[24];
				SanitizeTypeToken(pType->ID, token, sizeof(token));
				emit("q\t%s\t%s\t0\tqueued\t%d\n",
					ProductionCategory(pType), token, ProductionQueueCount(pFactory, pType));
			}
		}
	}

	// ------------------------------------------------------------------
	// a records: producible types, hold/cancel for items in flight, deploy
	// for deployable own units, repair/sell for eligible own buildings.
	// ------------------------------------------------------------------
	const struct { AbstractType rtti; } kRtTypes[] = {
		{ AbstractType::BuildingType },
		{ AbstractType::InfantryType },
		{ AbstractType::UnitType },
		{ AbstractType::AircraftType },
	};
	for (const auto& r : kRtTypes)
	{
		const AbstractType rtti = r.rtti;
		const int count =
			rtti == AbstractType::BuildingType ? BuildingTypeClass::Array.Count :
			rtti == AbstractType::InfantryType ? InfantryTypeClass::Array.Count :
			rtti == AbstractType::UnitType ? UnitTypeClass::Array.Count :
			AircraftTypeClass::Array.Count;

		for (int idx = 0; idx < count; ++idx)
		{
			auto const pType = ProductionTypeAt(rtti, idx);
			if (!pType)
				continue;
			const char* cat = ProductionCategory(pType);
			const int naval = rtti == AbstractType::UnitType && pType->Naval ? 1 : 0;
			char token[24];
			SanitizeTypeToken(pType->ID, token, sizeof(token));

			// produce offer: engine legality only (no money fabrication).
			// buildings may not queue a duplicate (allowIfInProduction=false),
			// units stack freely -- same rules the sidebar applies.
			if (ProductionMayStart(pHouse, pType))
			{
				emit("a\tproduce\t%d\t%d\t%d\t%s\t%s\n",
					static_cast<int>(rtti), idx, naval, token, cat);
			}

			// Funds-paused factories resume themselves; only a manual
			// suspension is resumed by a player production event.
			auto const pProducing = pHouse->GetFactoryProducing(pType);
			if (pProducing && !pProducing->IsDone())
			{
				if (!pProducing->IsSuspended || pProducing->IsManual)
					emit("a\t%s\t%d\t%d\t%d\t%s\t%s\n",
						pProducing->IsSuspended ? "resume" : "hold",
						static_cast<int>(rtti), idx, naval, token, cat);
			}

			// cancel offer: producing or queued (the sidebar right-click path).
			if (pProducing || FactoryClass::FindByOwnerAndProduct(pHouse, pType))
			{
				emit("a\tcancel\t%d\t%d\t%d\t%s\t%s\n",
					static_cast<int>(rtti), idx, naval, token, cat);
			}
		}
	}

	// deploy offers: own units the engine itself says can deploy now (MCV).
	auto emitDeploy = [&](FootClass* pFoot)
	{
		if (!pFoot || !UnitIsOurs(pFoot, pHouse))
			return;
		const bool unload = ArenaCanUnload(pFoot, pHouse);
		if (!unload && !ProductionCanRequestDeploy(pFoot))
			return;
		const auto id = static_cast<uint32_t>(pFoot->Fetch_ID());
		if (!SdkIdWasEmitted(id, g_sdkActorIds, g_sdkActorCount))
			return;
		auto const pType = pFoot->GetTechnoType();
		char token[24];
		SanitizeTypeToken(pType->ID, token, sizeof(token));
		emit("a\t%s\t%u\t0\t0\t%s\t%s\n",
			unload ? "unload" : "deploy", static_cast<unsigned>(id),
			token, ProductionCategory(pType));
	};
	for (int i = 0; i < UnitClass::Array.Count && cap - len >= 80; ++i)
		emitDeploy(UnitClass::Array[i]);
	for (int i = 0; i < InfantryClass::Array.Count && cap - len >= 80; ++i)
		emitDeploy(InfantryClass::Array[i]);
	for (int i = 0; i < AircraftClass::Array.Count && cap - len >= 80; ++i)
		emitDeploy(AircraftClass::Array[i]);

	// repair/sell offers for own buildings (wrench/$ cursor targets).
	for (int i = 0; i < pHouse->Buildings.Count && cap - len >= 80; ++i)
	{
		auto const pBld = pHouse->Buildings[i];
		if (!pBld || !pBld->IsAlive || pBld->Health <= 0
			|| !pBld->IsOnMap || pBld->InLimbo
			|| pBld->Owner != pHouse || pBld->GetOwningHouse() != pHouse)
		{
			continue;
		}
		auto const pBType = pBld->Type;
		if (!pBType)
			continue;
		const unsigned id = static_cast<unsigned>(pBld->Fetch_ID());
		if (!SdkIdWasEmitted(id, g_sdkBuildingIds, g_sdkBuildingCount))
			continue;
		char token[24];
		SanitizeTypeToken(pBType->ID, token, sizeof(token));
		const char* const cat = ProductionCategory(pBType);
		if (ArenaBuildingSelling(pBld))
			continue;
		if (pBType->ClickRepairable && !pBld->IsBeingRepaired && pBld->Health < pBType->Strength)
			emit("a\trepair\t%u\t0\t0\t%s\t%s\n", id, token, cat);
		if (Policy::AllowsSale(true, pBType->Unsellable, false))
			emit("a\tsell\t%u\t0\t0\t%s\t%s\n", id, token, cat);
	}

	return len;
}

// Bounded enumeration of legal placement cells for a completed building type.
// Candidates are the Adjacent-neighbourhood of own buildings (where proximity
// can actually be satisfied), each re-verified through the native checks.
static size_t AppendProductionPlaceOffers(
	char* out, size_t cap, size_t len, HouseClass* pHouse, BuildingTypeClass* pType)
{
	if (!pType || !pHouse || len >= cap)
		return len;
	const int typeIndex = pType->ArrayIndex;
	char token[24];
	SanitizeTypeToken(pType->ID, token, sizeof(token));

	uint32_t seen[512 * 512 / 32] = {};
	constexpr int kPlacementOffers = 128, kPlacementChecks = 8192;
	int emitted = 0;
	int tested = 0;

	// Adjacent is the engine's placement distance; +6 covers the largest
	// standard foundation. Reach is clamped so enumeration stays bounded.
	int reach = pType->Adjacent + 6;
	if (reach < 4)  reach = 4;
	if (reach > 16) reach = 16;

	const auto consider = [&](int cx, int cy)
	{
		if (cx < 0 || cy < 0 || cx > 511 || cy > 511 || cap - len < 80)
			return;
		const auto cell = CellStruct{ static_cast<short>(cx), static_cast<short>(cy) };
		const int bit = 512 * cy + cx;
		const uint32_t mask = 1u << (bit % 32);
		if ((seen[bit / 32] & mask) != 0)
			return;
		seen[bit / 32] |= mask;
		auto const anchor = MapClass::Instance.TryGetCellAt(cell);
		if (!anchor || anchor->IsShrouded() || anchor->IsFogged())
			return;
		++tested;
		if (!ProductionPlaceAllowed(pType, cell, pHouse))
			return;
		const int n = std::snprintf(out + len, cap - len,
			"a\tplace\t%d\t%d\t%d\t%s\t%s\n",
			typeIndex, cx, cy, token, ProductionCategory(pType));
		if (n > 0 && static_cast<size_t>(n) < cap - len)
		{
			len += static_cast<size_t>(n);
			++emitted;
		}
	};
	const auto more = [&]() { return emitted < kPlacementOffers && tested < kPlacementChecks && cap - len >= 80; };

	if (pType->PlaceAnywhere)
	{
		const auto& bounds = MapClass::Instance.MapCoordBounds;
		for (int y = bounds.Top; y <= bounds.Bottom && more(); ++y)
			for (int x = bounds.Left; x <= bounds.Right && more(); ++x)
				consider(x, y);
	}
	else
	{
		const int count = pHouse->Buildings.Count;
		// When the limit is hit, alternate which base gets scanned first.
		const int start = count ? (Unsorted::CurrentFrame / 48) % count : 0;
		for (int b = 0; b < count && more(); ++b)
		{
			auto const pBld = pHouse->Buildings[(start + b) % count];
			if (!RichObjectVisible(pBld, pHouse))
				continue;
			const auto base = pBld->GetMapCoords();
			for (int dy = -reach; dy <= reach && more(); ++dy)
				for (int dx = -reach; dx <= reach && more(); ++dx)
					consider(base.X + dx, base.Y + dy);
		}
	}
	return len;
}

// ---------------------------------------------------------------------------
// Command dispatch
// ---------------------------------------------------------------------------

static bool IsProductionCommand(const char* kind)
{
	return kind
		&& (!std::strcmp(kind, "produce")
		|| !std::strcmp(kind, "hold")
		|| !std::strcmp(kind, "resume")
		|| !std::strcmp(kind, "cancel")
		|| !std::strcmp(kind, "place")
		|| !std::strcmp(kind, "deploy")
		|| !std::strcmp(kind, "unload")
		|| !std::strcmp(kind, "repair")
		|| !std::strcmp(kind, "sell"));
}

// Outbound queue headroom check, identical policy to the move path: never let
// arena traffic crowd out engine/UI events.
static bool ProductionOutListHasRoom()
{
	return EventClass::OutList.Count <= EventClass::MAX_EVENTS - kOutListHeadroom;
}

// Push a sidebar production event through the exact same OutList the UI uses.
static bool EnqueueProductionEvent(
	EventType type, AbstractType rtti, int heapId, int naval, HouseClass* pHouse)
{
	if (!ProductionOutListHasRoom())
	{
		LogLine("prod %d: deferred (out queue near full)\n", static_cast<int>(type));
		return false;
	}
	EventClass ev(pHouse->ArrayIndex, type, static_cast<int>(rtti), heapId,
		static_cast<BOOL>(naval));
	return EventClass::OutList.Add(ev);
}

// Dispatch one production command word.
//
//   kind     produce|hold|resume|cancel|place|deploy|repair|sell
//   subject  produce/hold/resume/cancel: AbstractType enum of the type array
//            place: BuildingType index
//            deploy/repair/sell: Fetch_ID of an own object
//   arg1     type array index (queue actions) | cell X (place) | 0
//   arg2     naval 0/1 (queue actions) | cell Y (place) | 0
//   pHouse   own house (already validated by the frame hook)
//
// True means submitted to the native event path, not that the simulation
// has completed the operation. The caller handles queue backpressure first.
static bool DispatchProduction(
	const char* kind, uint32_t subject, int arg1, int arg2, HouseClass* pHouse)
{
	if (!kind || !pHouse)
		return false;

	// ---- produce / hold / cancel -------------------------------------------
	if (!std::strcmp(kind, "produce") || !std::strcmp(kind, "hold") ||
		!std::strcmp(kind, "resume") || !std::strcmp(kind, "cancel"))
	{
		const AbstractType rtti = static_cast<AbstractType>(subject);
		auto const pType = ProductionTypeAt(rtti, arg1);
		if (!pType || pType->WhatAmI() != rtti)
		{
			LogLine("prod %s: bad type rtti=%u idx=%d\n", kind, subject, arg1);
			return false;
		}
		// Reject an inconsistent lane rather than reinterpreting the order.
		const int naval = rtti == AbstractType::UnitType && pType->Naval ? 1 : 0;
		if (arg2 != naval)
		{
			LogLine("prod %s: bad naval flag %d\n", kind, arg2);
			return false;
		}

		if (!std::strcmp(kind, "produce"))
		{
			if (!ProductionMayStart(pHouse, pType))
			{
				LogLine("prod produce: not currently buildable rtti=%u idx=%d\n", subject, arg1);
				return false;
			}
			const bool ok = EnqueueProductionEvent(EventType::Produce, rtti, arg1, naval, pHouse);
			LogLine("prod produce: %s rtti=%u idx=%d naval=%d\n",
				ok ? "dispatched" : "rejected", subject, arg1, naval);
			return ok;
		}

		if (!std::strcmp(kind, "hold") || !std::strcmp(kind, "resume"))
		{
			// Only pause/resume an item the engine reports as producing;
			// a finished product awaiting placement cannot be suspended.
			auto const pProducing = pHouse->GetFactoryProducing(pType);
			if (!pProducing || pProducing->IsDone())
			{
				LogLine("prod hold: type not in production rtti=%u idx=%d\n", subject, arg1);
				return false;
			}
			const bool resume = !std::strcmp(kind, "resume");
			if (resume != pProducing->IsSuspended || (resume && !pProducing->IsManual))
				return false;
			const bool ok = EnqueueProductionEvent(
				resume ? EventType::Produce : EventType::Suspend, rtti, arg1, naval, pHouse);
			LogLine("prod %s: %s rtti=%u idx=%d\n", kind, ok ? "dispatched" : "rejected", subject, arg1);
			return ok;
		}

		// cancel: producing or queued items only.
		if (!pHouse->GetFactoryProducing(pType)
			&& !FactoryClass::FindByOwnerAndProduct(pHouse, pType))
		{
			LogLine("prod cancel: type not in production/queue rtti=%u idx=%d\n", subject, arg1);
			return false;
		}
		const bool ok = EnqueueProductionEvent(EventType::Abandon, rtti, arg1, naval, pHouse);
		LogLine("prod cancel: %s rtti=%u idx=%d\n", ok ? "dispatched" : "rejected", subject, arg1);
		return ok;
	}

	// ---- place --------------------------------------------------------------
	if (!std::strcmp(kind, "place"))
	{
		if (arg1 < 0 || arg2 < 0 || arg1 > 511 || arg2 > 511)
		{
			LogLine("prod place: bad cell %d,%d\n", arg1, arg2);
			return false;
		}
		auto const pType = static_cast<BuildingTypeClass*>(
			ProductionTypeAt(AbstractType::BuildingType, static_cast<int>(subject)));
		if (!pType)
		{
			LogLine("prod place: bad building type %u\n", subject);
			return false;
		}
		// Only a completed own product may be placed, and only where the
		// placement cursor itself would be green: native proximity +
		// foundation checks on top of this seat's real visibility bits.
		if (!OwnReadyProductExists(pHouse, static_cast<int>(subject)))
		{
			LogLine("prod place: no ready own product of type %u\n", subject);
			return false;
		}
		const CellStruct cell{ static_cast<short>(arg1), static_cast<short>(arg2) };
		if (!ProductionPlaceAllowed(pType, cell, pHouse))
		{
			LogLine("prod place: native placement refused at %d,%d type=%u\n", arg1, arg2, subject);
			return false;
		}
		if (!ProductionOutListHasRoom())
		{
			LogLine("prod place: deferred (out queue near full)\n");
			return false;
		}
		EventClass ev(pHouse->ArrayIndex, EventType::Place,
			AbstractType::Building, static_cast<int>(subject),
			pType->Naval ? 1 : 0, cell);
		const bool ok = EventClass::OutList.Add(ev);
		LogLine("prod place: %s type=%u at %d,%d\n",
			ok ? "dispatched" : "rejected", subject, arg1, arg2);
		return ok;
	}

	// ---- deploy -------------------------------------------------------------
	if (!std::strcmp(kind, "deploy") || !std::strcmp(kind, "unload"))
	{
		const bool unload = !std::strcmp(kind, "unload");
		if (arg1 != 0 || arg2 != 0)
		{
			LogLine("prod deploy: nonzero args %d,%d\n", arg1, arg2);
			return false;
		}
		auto const pUnit = FindOwnUnit(subject, pHouse);
		if (unload ? !ArenaCanUnload(pUnit, pHouse) : !ProductionCanRequestDeploy(pUnit))
		{
			LogLine("prod deploy: unit not deployable id=%u\n", subject);
			return false;
		}
		CellStruct cell = CellClass::Coord2Cell(pUnit->Location);
		const bool ok = pUnit->ClickedEvent(EventType::Deploy);
		LogLine("prod deploy: %s id=%u at %d,%d\n",
			ok ? "dispatched" : "native action returned false", subject, cell.X, cell.Y);
		return ok;
	}

	// ---- repair / sell ------------------------------------------------------
	if (!std::strcmp(kind, "repair") || !std::strcmp(kind, "sell"))
	{
		if (arg1 != 0 || arg2 != 0)
		{
			LogLine("prod %s: nonzero args %d,%d\n", kind, arg1, arg2);
			return false;
		}
		auto const pBld = FindOwnBuilding(subject, pHouse);
		if (!pBld || !pBld->Type || ArenaBuildingSelling(pBld))
		{
			LogLine("prod %s: no own building id=%u\n", kind, subject);
			return false;
		}
		if (!std::strcmp(kind, "sell")
			&& !Policy::AllowsSale(true, pBld->Type->Unsellable, ArenaBuildingSelling(pBld)))
		{
			LogLine("prod sell: building type is Unsellable id=%u\n", subject);
			return false;
		}
		if (!std::strcmp(kind, "repair") && (!pBld->Type->ClickRepairable || pBld->IsBeingRepaired
			|| pBld->Health >= pBld->Type->Strength))
		{
			LogLine("prod repair: building is not click-repairable id=%u\n", subject);
			return false;
		}
		const bool ok = pBld->ClickedEvent(
			!std::strcmp(kind, "sell") ? EventType::Sell : EventType::Repair);
		LogLine("prod %s: %s id=%u\n", kind, ok ? "dispatched" : "rejected", subject);
		return ok;
	}

	return false;
}
