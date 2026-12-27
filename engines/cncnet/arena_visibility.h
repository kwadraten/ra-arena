#pragma once

#include <windows.h>
#include <objbase.h> // LPSTREAM/LPUNKNOWN/byte for YRpp headers

#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstring>

#include <Unsorted.h>
#include <EventClass.h>
#include <QueueClass.h>
#include <AbstractClass.h>
#include <AbstractTypeClass.h>
#include <ObjectClass.h>
#include <ObjectTypeClass.h>
#include <TechnoClass.h>
#include <TechnoTypeClass.h>
#include <FootClass.h>
#include <InfantryClass.h>
#include <UnitClass.h>
#include <BuildingClass.h>
#include <AircraftClass.h>
#include <HouseClass.h>
#include <HouseTypeClass.h>
#include <CellClass.h>
#include <TerrainClass.h>
#include <OverlayTypeClass.h>
#include <MapClass.h>

namespace ArenaVis
{
	// Two-generation set of contact ids actually written by AppendEnemies.
	inline constexpr int kMaxTrackedEnemies = 512;
	inline constexpr size_t kMaxAttackLines = 384;

	inline uint32_t g_emittedEnemy[2][kMaxTrackedEnemies] = {};
	inline int      g_emittedCount[2] = { 0, 0 };
	inline int      g_emittedSlot = 0;
	inline uint32_t g_terrainProof[512 * 512 / 32] = {};
	inline int g_terrainProofCount = 0;
	inline bool g_gemTerrain = false;

	inline bool CellInProjection(int x, int y)
	{
		return x >= 0 && y >= 0 && x < 512 && y < 512;
	}

	inline bool TerrainProofWritten(int x, int y)
	{
		if (!CellInProjection(x, y))
			return false;
		const int bit = y * 512 + x;
		return (g_terrainProof[bit / 32] & (1u << (bit % 32))) != 0;
	}

	inline void MarkTerrainProof(int x, int y)
	{
		const int bit = y * 512 + x;
		g_terrainProof[bit / 32] |= 1u << (bit % 32);
		++g_terrainProofCount;
	}

	inline void ResetTerrainProof()
	{
		std::memset(g_terrainProof, 0, sizeof(g_terrainProof));
		g_terrainProofCount = 0;
		const DWORD attrs = GetFileAttributesA("arena-gems.flag");
		g_gemTerrain = attrs != INVALID_FILE_ATTRIBUTES && !(attrs & FILE_ATTRIBUTE_DIRECTORY);
	}

	inline bool VisibleGroundCell(const CellStruct& coord)
	{
		if (!ArenaUsableCell(coord))
			return false;
		auto const cell = MapClass::Instance.TryGetCellAt(coord);
		return cell && !cell->IsShrouded() && !cell->IsFogged() && !cell->GapsCoveringThisCell;
	}

	// Called after visibility checks. An unnegotiated client gets the exact legacy row.
	inline int FormatTerrain(char* out, size_t cap, const CellStruct& coord, const CellClass* cell, bool sdk)
	{
		const int land = static_cast<int>(cell->LandType);
		const bool gems = sdk && g_gemTerrain && land == 5 && cell->GetContainedTiberiumIndex() == 1;
		char object[32] = {}, overlay[32] = {};
		if (sdk)
		{
			// Both callers have already checked current ground visibility.
			auto const tree = cell->GetTerrain(false);
			if (tree && tree->Type && tree->IsAlive && tree->IsOnMap && !tree->InLimbo)
				SanitizeTypeToken(tree->Type->ID, object, sizeof(object));
			const int index = cell->OverlayTypeIndex;
			auto const type = index >= 0 && index < OverlayTypeClass::Array.Count
				? OverlayTypeClass::Array[index] : nullptr;
			if (type && !type->Tiberium)
				SanitizeTypeToken(type->ID, overlay, sizeof(overlay));
		}
		return std::snprintf(out, cap, "t\t%d\t%d\t%d%s%s%s%s%s\n", coord.X, coord.Y, land,
			gems ? "\tgems" : "", *object ? "\tobject\t" : "", object,
			*overlay ? "\toverlay\t" : "", overlay);
	}

	inline bool AppendTerrainProof(char* out, size_t cap, size_t& len, const CellStruct& coord)
	{
		if (TerrainProofWritten(coord.X, coord.Y))
			return true;
		if (cap - len < 128 || g_terrainProofCount >= 4096 || !VisibleGroundCell(coord))
			return false;
		auto const cell = MapClass::Instance.TryGetCellAt(coord);
		const int land = static_cast<int>(cell->LandType);
		if (land < 0 || land > 11)
			return false;
		const int n = FormatTerrain(out + len, cap - len, coord, cell, true);
		if (n <= 0 || static_cast<size_t>(n) >= cap - len)
			return false;
		len += static_cast<size_t>(n);
		MarkTerrainProof(coord.X, coord.Y);
		return true;
	}

	inline void TrackEmittedEnemy(uint32_t id)
	{
		if (g_emittedCount[g_emittedSlot] < kMaxTrackedEnemies)
			g_emittedEnemy[g_emittedSlot][g_emittedCount[g_emittedSlot]++] = id;
	}

	inline bool EnemyWasEmitted(uint32_t id)
	{
		for (int slot = 0; slot < 2; ++slot)
			for (int i = 0; i < g_emittedCount[slot]; ++i)
				if (g_emittedEnemy[slot][i] == id)
					return true;
		return false;
	}

	// The per-seat render flags this module relies on are the *local*
	// player's. A foreign or stale house is refused, mirroring the main
	// TU's MatchStatus() "playing" requirements.
	inline bool SeatIsLive(HouseClass* house)
	{
		return house
			&& house == HouseClass::CurrentPlayer
			&& house->ArrayIndex >= 0
			&& !house->IsObserver()
			&& Game::IsActive
			&& Unsorted::ScenarioStarted
			&& Unsorted::ScenarioInit == 0;
	}

	// True iff obj is part of what this seat's renderer genuinely draws as
	// a hostile object right now. Every test is an engine field or engine
	// function; see the header comment for the per-check rationale.
	inline bool ContactRenderedForSeat(TechnoClass* obj, HouseClass* house)
	{
		if (!obj || !house)
			return false;
		// Ghost/post-mortem placeholders are never drawn.
		if (!obj->IsAlive || obj->Health <= 0 || !obj->IsOnMap || obj->InLimbo)
			return false;
		if (!obj->Owner || obj->Owner == house || house->IsAlliedWith(obj)
			|| !obj->Owner->Type || obj->GetOwningHouse() != obj->Owner)
			return false;
		if (obj->Owner->Type->MultiplayPassive)
		{
			if (obj->WhatAmI() != AbstractType::Building)
				return false;
			auto const type = static_cast<BuildingClass*>(obj)->Type;
			if (!type || !type->Capturable || type->BridgeRepairHut)
				return false;
		}
		// Underground/none-layer objects (dug-in tunnel locomotion) are not
		// rendered for the player.
		const Layer layer = obj->InWhichLayer();
		if (layer == Layer::None || layer == Layer::Underground)
			return false;
		// Anchor cell must be in the seat's current per-player visibility:
		// not black-shrouded and not war-fogged. Same flags the renderer
		// reads; a fogged enemy building is only a remembered silhouette in
		// the engine too, so its live state must not be reported.
		const CellStruct anchor = CellClass::Coord2Cell(obj->Location);
		if (!VisibleGroundCell(anchor))
			return false;
		// DiscoveredBy(house) is a mutation in the discovery path, not a query.
		if (!obj->DiscoveredByCurrentPlayer)
			return false;
		if (obj->CloakState != CloakState::Uncloaked)
			return false;
		auto const type = obj->GetTechnoType();
		if (!type || obj->IsDisguised() || obj->Disguise != nullptr
			|| type->DisguiseWhenStill || type->PermaDisguise)
			return false;
		return true;
	}

	// Health percentage floored to steps of 5 - never reports more health
	// than the object has; only full strength reports 100.
	inline int HealthPercent5(const TechnoClass* obj)
	{
		if (!obj)
			return 0;
		auto const type = obj->GetTechnoType();
		const int maxHp = (type && type->Strength > 0) ? type->Strength : obj->Health;
		if (maxHp <= 0)
			return 0;
		int64_t pct = static_cast<int64_t>(obj->Health) * 100 / maxHp;
		if (pct < 0)
			pct = 0;
		else if (pct > 100)
			pct = 100;
		return static_cast<int>(pct - (pct % 5));
	}

	// Resolve an emitted enemy id to a still-renderable object. Stores
	// ids, not pointers, so nothing can dangle between records.
	inline TechnoClass* FindRenderedContact(uint32_t id, HouseClass* house)
	{
		const auto check = [&](TechnoClass* obj) -> TechnoClass*
		{
			return obj
				&& static_cast<uint32_t>(obj->Fetch_ID()) == id
				&& ContactRenderedForSeat(obj, house)
					? obj : nullptr;
		};
		for (int i = 0; i < InfantryClass::Array.Count; ++i)
			if (auto p = check(InfantryClass::Array[i]))
				return p;
		for (int i = 0; i < UnitClass::Array.Count; ++i)
			if (auto p = check(UnitClass::Array[i]))
				return p;
		for (int i = 0; i < BuildingClass::Array.Count; ++i)
			if (auto p = check(BuildingClass::Array[i]))
				return p;
		for (int i = 0; i < AircraftClass::Array.Count; ++i)
			if (auto p = check(AircraftClass::Array[i]))
				return p;
		return nullptr;
	}

} // namespace ArenaVis

// e\t<Fetch_ID>\t<x>\t<y>\t<category>\t<typeCode>\t<healthPercent>
// See the header comment for the visibility contract.
static size_t AppendEnemies(char* out, size_t cap, size_t len, HouseClass* house)
{
	// Rotate the emitted-set generations before rebuilding this view's.
	ArenaVis::g_emittedSlot ^= 1;
	ArenaVis::g_emittedCount[ArenaVis::g_emittedSlot] = 0;

	if (!out || len >= cap || !ArenaVis::SeatIsLive(house))
		return len;

	const auto emit = [&](TechnoClass* obj, const char* category)
	{
		if (ArenaVis::g_emittedCount[ArenaVis::g_emittedSlot] >= ArenaVis::kMaxTrackedEnemies
			|| !ArenaVis::ContactRenderedForSeat(obj, house))
			return;
		const CellStruct anchor = CellClass::Coord2Cell(obj->Location);
		if (cap - len < 96)
			return;
		auto const type = obj->GetTechnoType();
		if (!ArenaVis::AppendTerrainProof(out, cap, len, anchor))
			return;
		char token[24];
		SanitizeTypeToken(type ? type->ID : nullptr, token, sizeof(token));
		const int n = std::snprintf(out + len, cap - len,
			"%c\t%u\t%d\t%d\t%s\t%s\t%d\n", obj->Owner->Type->MultiplayPassive ? 'n' : 'e',
			static_cast<unsigned>(obj->Fetch_ID()),
			anchor.X, anchor.Y,
			category, token, ArenaVis::HealthPercent5(obj));
		// A truncated record would corrupt the stream; only count complete
		// lines, and only complete lines may be targeted later.
		if (n <= 0 || static_cast<size_t>(n) >= cap - len)
			return;
		len += static_cast<size_t>(n);
		ArenaVis::TrackEmittedEnemy(static_cast<uint32_t>(obj->Fetch_ID()));
	};

	for (int i = 0; i < InfantryClass::Array.Count && cap - len >= 96; ++i)
		emit(InfantryClass::Array[i], "infantry");
	for (int i = 0; i < UnitClass::Array.Count && cap - len >= 96; ++i)
		if (auto p = UnitClass::Array[i])
			emit(p, p->Type && p->Type->Naval ? "naval" : "vehicle");
	for (int i = 0; i < BuildingClass::Array.Count && cap - len >= 96; ++i)
		emit(BuildingClass::Array[i], "building");
	for (int i = 0; i < AircraftClass::Array.Count && cap - len >= 96; ++i)
		emit(AircraftClass::Array[i], "aircraft");
	return len;
}

static Policy::TargetAction ArenaTargetKind(const char* kind)
{
	using Op = Policy::TargetAction;
	if (!std::strcmp(kind, "attack")) return Op::Attack;
	if (!std::strcmp(kind, "force_attack_target")) return Op::ForceAttack;
	if (!std::strcmp(kind, "capture")) return Op::Capture;
	if (!std::strcmp(kind, "engineer_repair")) return Op::Repair;
	if (!std::strcmp(kind, "infiltrate")) return Op::Infiltrate;
	if (!std::strcmp(kind, "disguise")) return Op::Disguise;
	return static_cast<Op>(-1);
}

static bool IsArenaTargetCommand(const char* kind)
{
	return static_cast<int>(ArenaTargetKind(kind)) >= 0
		|| !std::strcmp(kind, "board") || !std::strcmp(kind, "repair_vehicle");
}

static Action ArenaTargetCursor(const char* kind, FootClass* actor, TechnoClass* target, HouseClass* house)
{
	if (!actor || !target || actor == target || !UnitIsOurs(actor, house) || !UnitIsOrderable(actor))
		return Action::None;
	const bool own = RichObjectVisible(target, house);
	if (!own && !ArenaVis::ContactRenderedForSeat(target, house))
		return Action::None;
	if (!ArenaVis::VisibleGroundCell(CellClass::Coord2Cell(target->Location)))
		return Action::None;
	const auto relation = ArenaRelation(house, target->Owner);
	if (!std::strcmp(kind, "board"))
	{
		if (!own || !ArenaTransportType(target) || actor->Transporter)
			return Action::None;
		auto const transport = static_cast<FootClass*>(target);
		return Policy::AllowsBoard(relation, own, UnitIsOrderable(transport),
			actor->MouseOverObject(target, true) == Action::Enter) ? Action::Enter : Action::None;
	}
	if (!std::strcmp(kind, "repair_vehicle"))
	{
		if (!own || target->WhatAmI() != AbstractType::Unit || !ArenaRepairIFV(actor))
			return Action::None;
		auto const targetType = target->GetTechnoType();
		if (!targetType)
			return Action::None;
		const int index = actor->SelectWeapon(target);
		auto const weapon = index < 0 ? nullptr : actor->GetWeapon(index);
		const auto cursor = actor->MouseOverObject(target, true);
		const bool nativeRepair = cursor == Action::Repair || cursor == Action::GRepair
			|| cursor == Action::Heal || cursor == Action::Attack;
		return Policy::AllowsVehicleRepair(relation, own, true, target->Health < targetType->Strength,
			weapon && weapon->WeaponType && weapon->WeaponType->Damage < 0, nativeRepair)
			? cursor : Action::None;
	}
	auto const building = target->WhatAmI() == AbstractType::Building ? static_cast<BuildingClass*>(target) : nullptr;
	auto const type = building ? building->Type : nullptr;
	using Op = Policy::TargetAction;
	const auto op = ArenaTargetKind(kind);
	const Policy::TargetFacts facts{
		relation, true, building != nullptr,
		target->WhatAmI() == AbstractType::Infantry,
		type && type->Capturable && !type->BridgeRepairHut, type && type->Spyable,
		type && !type->BridgeRepairHut && building->Health < type->Strength,
		building && ArenaBuildingSelling(building)
	};
	const auto role = ArenaRole(actor);
	const bool temporal = own && op == Op::ForceAttack && role == Policy::Role::Combat
		&& !ArenaNonTemporalShot(actor, target);
	if (!Policy::AllowsTarget(op, role, facts, temporal))
		return Action::None;
	if (op == Op::ForceAttack)
	{
		ArenaForceFire force;
		const auto action = actor->MouseOverObject(target, false);
		if (action == Action::IvanBomb)
		{
			const auto warhead = ArenaWeaponWarhead(actor, target);
			return !target->AttachedBomb && warhead && warhead->IvanBomb ? action : Action::None;
		}
		return action == Action::Attack || action == Action::AreaAttack ? action : Action::None;
	}
	if (op == Op::Disguise)
	{
		auto const warhead = ArenaWeaponWarhead(actor, target);
		if (!warhead || !warhead->MakesDisguise || (actor->IsDisguised() &&
			!Policy::NeedsDisguise(actor->Disguise == target->GetTechnoType(), actor->DisguisedAsHouse == target->Owner)))
			return Action::None;
	}
	const auto cursor = actor->MouseOverObject(target, true);
	if (op == Op::Repair)
		return cursor == Action::GRepair || cursor == Action::Enter ? cursor : Action::None;
	const auto expected = op == Op::Capture || op == Op::Infiltrate ? Action::Capture :
		Action::Attack;
	// An Ivan plant is a native object attack, not a separate bot command.
	if (op == Op::Attack && cursor == Action::IvanBomb)
	{
		const auto warhead = ArenaWeaponWarhead(actor, target);
		return !target->AttachedBomb && warhead && warhead->IvanBomb ? cursor : Action::None;
	}
	return cursor == expected ? expected : Action::None;
}

// Reuse exactly the contacts and owned objects already exported in this view.
static size_t AppendArenaTargetActions(char* out, size_t cap, size_t len, HouseClass* house)
{
	if (!out || len >= cap || !ArenaVis::SeatIsLive(house))
		return len;

	TechnoClass* targets[ArenaVis::kMaxTrackedEnemies];
	int targetCount = 0;
	for (int i = 0; i < ArenaVis::g_emittedCount[ArenaVis::g_emittedSlot]; ++i)
	{
		const uint32_t id = ArenaVis::g_emittedEnemy[ArenaVis::g_emittedSlot][i];
		if (auto p = ArenaVis::FindRenderedContact(id, house))
			targets[targetCount++] = p;
	}
	FootClass* actors[kOwnLimit];
	int actorCount = 0;
	using ArenaVis::kMaxAttackLines;
	const auto collect = [&](FootClass* unit) {
		if (actorCount < kOwnLimit && unit && unit->Owner == house
			&& SdkIdWasEmitted(static_cast<uint32_t>(unit->Fetch_ID()), g_sdkActorIds, g_sdkActorCount))
			actors[actorCount++] = unit;
	};
	for (auto unit : InfantryClass::Array) collect(unit);
	for (auto unit : UnitClass::Array) collect(unit);
	for (auto unit : AircraftClass::Array) collect(unit);

	size_t emitted = 0;
	const auto offer = [&](const char* kind, FootClass* actor, TechnoClass* target)
	{
		if (emitted >= kMaxAttackLines || cap - len < 112
			|| ArenaTargetCursor(kind, actor, target, house) == Action::None
			|| !ArenaVis::AppendTerrainProof(out, cap, len, CellClass::Coord2Cell(target->Location)))
			return;
		const int n = std::snprintf(out + len, cap - len, "a\t%s\t%u\t%u\t0\n", kind,
			static_cast<unsigned>(actor->Fetch_ID()), static_cast<unsigned>(target->Fetch_ID()));
		if (n > 0 && static_cast<size_t>(n) < cap - len)
		{
			len += static_cast<size_t>(n);
			++emitted;
		}
	};
	const auto close = [](FootClass* actor, TechnoClass* target) {
		const auto a = CellClass::Coord2Cell(actor->Location), b = CellClass::Coord2Cell(target->Location);
		return abs(a.X - b.X) <= 5 && abs(a.Y - b.Y) <= 5;
	};
	for (int j = 0; j < actorCount && emitted < 64; ++j)
	{
		auto const transport = actors[j];
		if (ArenaTransportType(transport))
			for (int i = 0; i < actorCount && emitted < 64; ++i)
				if (i != j)
					offer("board", actors[i], transport);
		if (ArenaRepairIFV(transport))
			for (int i = 0; i < actorCount && emitted < 64; ++i)
				if (i != j)
					offer("repair_vehicle", transport, actors[i]);
	}
	for (int i = 0; i < actorCount && emitted < kMaxAttackLines; ++i)
	{
		auto const actor = actors[i];
		auto const type = ArenaInfantryType(actor);
		if (!type)
			continue;
		if (type->Engineer)
		{
			for (int j = 0; j < targetCount && emitted < kMaxAttackLines; ++j)
				offer("capture", actor, targets[j]);
			for (auto b : house->Buildings)
				if (b && SdkIdWasEmitted(static_cast<uint32_t>(b->Fetch_ID()), g_sdkBuildingIds, g_sdkBuildingCount))
					offer("engineer_repair", actor, b);
		}
		else if (IsArenaSpy(type))
		{
			for (int j = 0; j < targetCount && emitted < kMaxAttackLines; ++j)
				offer(targets[j]->WhatAmI() == AbstractType::Building ? "infiltrate" : "disguise", actor, targets[j]);
		}
	}
	for (int i = 0; i < actorCount && emitted < kMaxAttackLines; ++i)
		if (CanArenaForceFire(actors[i]))
			for (int j = 0; j < targetCount && emitted < kMaxAttackLines; ++j)
				offer("attack", actors[i], targets[j]);
	for (int i = 0; i < actorCount && emitted < kMaxAttackLines; ++i)
	{
		auto const actor = actors[i];
		if (!CanArenaForceFire(actor))
			continue;
		for (int j = 0; j < targetCount && emitted < kMaxAttackLines; ++j)
			if (close(actor, targets[j]) && ArenaTargetCursor("attack", actor, targets[j], house) == Action::None)
				offer("force_attack_target", actor, targets[j]);
		for (auto b : house->Buildings)
			if (b && close(actor, b)
				&& SdkIdWasEmitted(static_cast<uint32_t>(b->Fetch_ID()), g_sdkBuildingIds, g_sdkBuildingCount))
				offer("force_attack_target", actor, b);
		for (int j = 0; j < actorCount && emitted < kMaxAttackLines; ++j)
			if (i != j && close(actor, actors[j]))
				offer("force_attack_target", actor, actors[j]);
	}
	return len;
}

static bool DispatchArenaTargetCommand(const char* kind, uint32_t actor, uint32_t id, HouseClass* house)
{
	if (!ArenaVis::SeatIsLive(house))
		return false;
	auto const pActor = FindOwnUnit(actor, house);
	if (!pActor)
		return false;
	const bool force = !std::strcmp(kind, "force_attack_target");
	const bool ownUnit = !std::strcmp(kind, "board") || !std::strcmp(kind, "repair_vehicle");
	const bool own = force || !std::strcmp(kind, "engineer_repair");
	TechnoClass* target = nullptr;
	if (ownUnit)
		target = FindOwnUnit(id, house);
	else if (own)
		target = FindOwnBuilding(id, house);
	if (force && !target)
		target = FindOwnUnit(id, house);
	if (!target && !ownUnit && ArenaVis::EnemyWasEmitted(id))
		target = ArenaVis::FindRenderedContact(id, house);
	const auto action = ArenaTargetCursor(kind, pActor, target, house);
	if (action == Action::None)
		return false;
	if (force)
	{
		ArenaForceFire modifier;
		return pActor->ObjectClickedAction(action, target, false);
	}
	return pActor->ObjectClickedAction(action, target, false);
}
