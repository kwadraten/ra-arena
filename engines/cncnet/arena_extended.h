#pragma once
#include <BombClass.h>
#include <OverlayTypeClass.h>
#include <RulesClass.h>
#include <SuperClass.h>

namespace ArenaExtended
{
	static bool ArchiveEnabled()
	{
		const DWORD attrs = GetFileAttributesA("arena-archive.flag");
		return attrs != INVALID_FILE_ATTRIBUTES && !(attrs & FILE_ATTRIBUTE_DIRECTORY);
	}

	static bool BuildingReady(BuildingClass* b, HouseClass* house)
	{
		return RichObjectVisible(b, house) && b->Type && !ArenaBuildingSelling(b)
			&& b->CurrentMission != Mission::Construction && b->QueuedMission != Mission::Construction
			&& !b->BeingWarpedOut && !b->TemporalTargetingMe;
	}

	static bool Factory(BuildingClass* b)
	{
		const auto factory = b->Type->Factory;
		return factory == AbstractType::AircraftType || factory == AbstractType::BuildingType
			|| factory == AbstractType::InfantryType || factory == AbstractType::UnitType;
	}

	static bool HasMobileExit(BuildingClass* b)
	{
		return Factory(b) && b->Type->Factory != AbstractType::BuildingType;
	}

	static bool UnitCanGuard(FootClass* actor)
	{
		return UnitIsOrderable(actor) && !actor->BunkerLinkedItem;
	}

	static bool BunkerCanEject(BuildingClass* b, HouseClass* house)
	{
		return BuildingReady(b, house) && b->Type->Bunker && b->BunkerLinkedItem
			&& b->TankBunkerState == TankBunkerState::Bunkered
			&& b->BunkerLinkedItem->WhatAmI() == AbstractType::Unit
			&& b->BunkerLinkedItem->Owner == house && b->BunkerLinkedItem->GetOwningHouse() == house;
	}

	static TechnoClass* Target(uint32_t id, HouseClass* house)
	{
		TechnoClass* target = FindOwnBuilding(id, house);
		if (!target) target = FindOwnUnit(id, house);
		if (target)
			return RichObjectVisible(target, house) && ArenaVis::VisibleGroundCell(CellClass::Coord2Cell(target->Location)) ? target : nullptr;
		return ArenaVis::EnemyWasEmitted(id) ? ArenaVis::FindRenderedContact(id, house) : nullptr;
	}

	static bool CanDetonate(TechnoClass* target, HouseClass* house)
	{
		auto bomb = target ? target->AttachedBomb : nullptr;
		return bomb && Policy::AllowsDetonate(bomb->OwnerHouse == house, bomb->Target == target,
			!bomb->Harmless, bomb->IsDeathBomb() ? RulesClass::Instance->CanDetonateDeathBomb
				: RulesClass::Instance->CanDetonateTimeBomb);
	}

	static bool CanSellWall(const CellStruct& pos, HouseClass* house)
	{
		if (!ArenaVis::VisibleGroundCell(pos)) return false;
		const auto cell = MapClass::Instance.TryGetCellAt(pos);
		if (!cell) return false;
		const int idx = cell->OverlayTypeIndex;
		const auto type = idx >= 0 && idx < OverlayTypeClass::Array.Count ? OverlayTypeClass::Array[idx] : nullptr;
		return Policy::AllowsWallSale(true, type && type->Wall, cell->WallOwnerIndex == house->ArrayIndex);
	}

	// Keep source and destination on a single flight. Do not infer confirmation
	// from OutList insertion: HouseClass's SpecialPlace handler writes the
	// coordinates to the source SW; on the second event it copies them into
	// the post-click SW and consumes the source's readiness.
	static struct ChronoFlight
	{
		int warp = -1;
		int source = -1;
		int frame = -1;
		CellStruct cell{};
		bool finishing = false;
	} g_chrono;

	static bool SuperReady(SuperClass* sw, HouseClass* house)
	{
		return sw && sw->Owner == house && sw->Type && sw->IsPresent && !sw->IsSuspended
			&& sw->CanFire() && (!sw->Type->IsPowered || house->HasFullPower());
	}

	static SuperClass* SuperAt(HouseClass* house, int index)
	{
		return index >= 0 && index < house->Supers.Count ? house->Supers[index] : nullptr;
	}

	static void UpdateChrono(HouseClass* house)
	{
		if (g_chrono.warp < 0) return;
		const auto warp = SuperAt(house, g_chrono.warp);
		const auto source = SuperAt(house, g_chrono.source);
		const int age = Unsorted::CurrentFrame - g_chrono.frame;
		if (!warp || !warp->Type || warp->Type->Type != SuperWeaponType::ChronoWarp || !source || !source->IsPresent
			|| age > 600 || (g_chrono.finishing && age > 0 && !source->IsReady))
			g_chrono = {};
	}

	static bool SuperOffered(SuperClass* sw, HouseClass* house)
	{
		if (!sw || !sw->Type || sw->Type->ArrayIndex < 0 || SuperAt(house, sw->Type->ArrayIndex) != sw)
			return false;
		const auto kind = sw->Type->Type;
		if (kind == SuperWeaponType::ChronoWarp)
		{
			const auto source = SuperAt(house, g_chrono.source);
			return sw->Owner == house && sw->Type->ArrayIndex == g_chrono.warp &&
				Policy::AllowsChronoDestination(g_chrono.finishing, Unsorted::CurrentFrame > g_chrono.frame,
					SuperReady(source, house) && (!sw->Type->IsPowered || house->HasFullPower()),
					source && source->ChronoMapCoords == g_chrono.cell);
		}
		if (!SuperReady(sw, house)) return false;
		if (g_chrono.warp >= 0) return false;
		if (kind == SuperWeaponType::ChronoSphere)
			return sw->Type->PreClick && sw->Type->Action == Action::ChronoSphere;
		return kind >= SuperWeaponType::Nuke && kind <= SuperWeaponType::PsychicReveal
			&& !sw->Type->PreClick && !sw->Type->PostClick;
	}

	static bool SuperId(const char* id)
	{
		if (!id || !*id || std::strlen(id) > 23) return false;
		for (; *id; ++id) if (*id < '!' || *id > '~' || *id == ':') return false;
		return true;
	}

	static bool SuperFire(const char* id, int x, int y, HouseClass* house)
	{
		if (!SuperId(id) || !Policy::InWireBounds(x, y)) return false;
		UpdateChrono(house);
		for (auto sw : house->Supers)
		{
			if (!SuperOffered(sw, house) || std::strcmp(id, sw->Type->ID)) continue;
			const CellStruct pos{static_cast<short>(x), static_cast<short>(y)};
			const auto type = sw->Type;
			const auto kind = type->Type;
			if (type->Action == Action::None)
			{
				if (x || y) return false;
			}
			else
			{
				if (!ArenaVis::VisibleGroundCell(pos)) return false;
				const auto cell = MapClass::Instance.TryGetCellAt(pos);
				if (!cell) return false;
				auto obj = cell->GetSomeObject(cell->GetCoords(), cell->ContainsBridge());
				if (obj)
				{
					switch (obj->WhatAmI())
					{
					case AbstractType::Building: case AbstractType::Unit: case AbstractType::Infantry: case AbstractType::Aircraft:
						auto techno = static_cast<TechnoClass*>(obj);
						if (!RichObjectVisible(techno, house) && !ArenaVis::ContactRenderedForSeat(techno, house)) obj = nullptr;
						break;
					}
				}
				if (type->MouseOverObject(pos, obj) != type->Action) return false;
			}
			SuperClass* warp = nullptr;
			if (kind == SuperWeaponType::ChronoSphere)
			{
				for (auto candidate : house->Supers)
					if (candidate && candidate->Owner == house && candidate->Type
						&& candidate->Type->Type == SuperWeaponType::ChronoWarp && candidate->Type->PostClick
						&& SuperAt(house, candidate->Type->ArrayIndex) == candidate
						&& candidate->Type->PreDependent == type->ArrayIndex)
					{
						warp = candidate;
						break;
					}
				// An unchanged pre-existing coordinate is not evidence of execution.
				if (!warp || sw->ChronoMapCoords == pos) return false;
			}
			if (kind == SuperWeaponType::ChronoSphere || kind == SuperWeaponType::ChronoWarp)
			{
				// The stock 3x3 effect must not straddle the playable map boundary.
				if (!Policy::AllowsMove(x, y, true, [](int cx, int cy) {
					return ArenaUsableCell({static_cast<short>(cx), static_cast<short>(cy)});
				})) return false;
				if (kind == SuperWeaponType::ChronoWarp && !ArenaVis::VisibleGroundCell(g_chrono.cell)) return false;
			}
			// No-target types have no cursor cell. Send an own visible anchor,
			// not the wire sentinel: stock effects can still dereference a cell.
			auto chosen = pos;
			if (type->Action == Action::None)
			{
				bool found = false;
				for (auto b : house->Buildings)
					if (BuildingReady(b, house) && ArenaVis::VisibleGroundCell(b->GetMapCoords()))
					{
						chosen = b->GetMapCoords();
						found = true;
						break;
					}
				if (!found) return false;
			}
			const bool inserted = EventClass::OutList.Add(EventClass(house->ArrayIndex, EventType::SpecialPlace, type->ArrayIndex, chosen));
#ifdef DEBUG
			if (inserted) LogLine("effect frame=%d special-event=%s cell=%d,%d noTarget=%d\n", Unsorted::CurrentFrame,
				id, chosen.X, chosen.Y, type->Action == Action::None);
#endif
			if (inserted && warp)
				g_chrono = {warp->Type->ArrayIndex, type->ArrayIndex, Unsorted::CurrentFrame, pos, false};
			else if (inserted && kind == SuperWeaponType::ChronoWarp)
			{
				g_chrono.finishing = true;
				g_chrono.frame = Unsorted::CurrentFrame;
			}
			return inserted;
		}
		return false;
	}

	static bool Dispatch(const char* name, uint32_t id, int a, int b, HouseClass* house)
	{
		if (!ArenaVis::SeatIsLive(house)) return false;
		const auto is = [&](const char* kind) { return std::strcmp(name, kind) == 0; };
		const auto pos = [&] { return CellStruct{static_cast<short>(a), static_cast<short>(b)}; };
		if (is("sell_wall"))
			return id == 0 && Policy::InWireBounds(a, b) && CanSellWall(pos(), house)
				&& EventClass::OutList.Add(EventClass(house->ArrayIndex, EventType::SellCell, pos()));
		if (!std::strncmp(name, "superweapon:", 12))
			return id == 0 && SuperFire(name + 12, a, b, house);
		if (is("detonate"))
		{
			if (id || !a || b) return false;
			auto target = Target(a, house);
			// Detonate's synchronized payload targets the bomb carrier, not the
			// planter. Use the bounded target producer directly without selection.
			if (!CanDetonate(target, house)) return false;
			EventClass event(house->ArrayIndex, EventType::Detonate);
			event.Detonate.Whom = TargetClass(target);
			return EventClass::OutList.Add(event);
		}
		if (is("set_rally") || is("primary_factory") || is("set_archive") || is("unload"))
		{
			auto building = FindOwnBuilding(id, house);
			if (!BuildingReady(building, house)) return false;
			if (is("unload"))
				// Stock ejects through the unit's Deploy/Unload path, not a
				// Mission::Unload issued to the bunker building itself.
				return !a && !b && BunkerCanEject(building, house)
					&& building->BunkerLinkedItem->ClickedEvent(EventType::Deploy);
			if (is("set_archive"))
			{
				if (b || !a || !ArchiveEnabled() || Factory(building)) return false;
				auto target = Target(a, house);
				return target && target != building && EventClass::OutList.Add(EventClass(house->ArrayIndex,
					EventType::Archive, TargetClass(building), TargetClass(target)));
			}
			if (!Factory(building)) return false;
			if (is("primary_factory"))
				return !a && !b && !building->IsPrimaryFactory && building->ClickedEvent(EventType::Primary);
			if (!HasMobileExit(building) || !Policy::InWireBounds(a, b) || !ArenaVis::VisibleGroundCell(pos())) return false;
			auto cell = pos();
			building->SetRallypoint(&cell, false);
			return true;
		}
		auto actor = FindOwnUnit(id, house);
		if (!UnitIsOrderable(actor)) return false;
		if (is("stop")) return !a && !b && actor->ClickedEvent(EventType::Idle);
		if (is("scatter")) return !a && !b && actor->CanScatter() && actor->ClickedEvent(EventType::Scatter);
		if (is("guard") || is("guard_cell"))
		{
			if (!UnitCanGuard(actor) || (is("guard") ? a || b : !Policy::InWireBounds(a, b))) return false;
			auto cell = is("guard") ? actor->GetMapCoords() : pos();
			if (is("guard"))
				return ArenaVis::VisibleGroundCell(cell) && EventClass::OutList.Add(EventClass(house->ArrayIndex,
					TargetClass(actor), Mission::Area_Guard, TargetClass(), TargetClass(cell), TargetClass()));
			return ArenaVis::VisibleGroundCell(cell) && actor->CellClickedAction(Action::GuardArea, &cell, &cell, false);
		}
		if (!a || b) return false;
		auto target = Target(a, house);
		if (!target || target == actor) return false;
		const auto relation = ArenaRelation(house, target->Owner);
		const auto building = target->WhatAmI() == AbstractType::Building ? static_cast<BuildingClass*>(target) : nullptr;
		if (is("attack_move_target"))
			return relation == Policy::Relation::Enemy && CanAttackMove(actor)
				&& ArenaMoveDestination(actor, target->GetMapCoords())
				&& actor->ObjectClickedAction(Action::AttackMoveTar, target, false);
		if (is("guard_target"))
		{
			if (relation != Policy::Relation::Own || !UnitCanGuard(actor)) return false;
			// Stock Area Guard archives a cell; use the object's current visible
			// post rather than asking it to follow a moving guard leader.
			auto cell = CellClass::Coord2Cell(target->Location);
			for (const auto& d : kDirections)
			{
				auto post = CellStruct{static_cast<short>(cell.X + d[0]), static_cast<short>(cell.Y + d[1])};
				if (ArenaVis::VisibleGroundCell(post) && actor->MouseOverCell(&post, true, true) == Action::Move)
					return actor->CellClickedAction(Action::GuardArea, &post, &post, false);
			}
			return false;
		}
		if (is("move_target"))
		{
			if (!ArenaMoveDestination(actor, target->GetMapCoords())) return false;
			const auto cursor = actor->MouseOverObject(target, true);
			if (cursor == Action::Move || cursor == Action::NoMove || cursor == Action::Tote)
				return actor->ObjectClickedAction(cursor, target, false);
			// Explicit SDK navigation asks to approach the object, not to apply
			// the default contextual click (select/attack/board). Keep the object
			// as a synchronized destination, after a visible passable approach.
			if (cursor != Action::Select && cursor != Action::Attack && cursor != Action::Enter) return false;
			const auto anchor = target->GetMapCoords();
			for (const auto& d : kDirections)
			{
				auto approach = CellStruct{static_cast<short>(anchor.X + d[0]), static_cast<short>(anchor.Y + d[1])};
				if (ArenaVis::VisibleGroundCell(approach) && ArenaMoveDestination(actor, approach)
					&& actor->MouseOverCell(&approach, true, true) == Action::Move)
					return EventClass::OutList.Add(EventClass(house->ArrayIndex, TargetClass(actor), Mission::Move,
						TargetClass(), TargetClass(target), TargetClass()));
			}
			return false;
		}
		if (!building || !building->Type) return false;
		const auto type = building->Type;
		const auto cursor = actor->MouseOverObject(target, true);
#ifdef DEBUG
		if (is("enter") || is("recycle")) LogLine("effect frame=%d entry=%s actor=%d target=%d cursor=%d depot=%d docks=%d absorb=%d grinder=%d\n",
			Unsorted::CurrentFrame, name, actor->Fetch_ID(), target->Fetch_ID(), static_cast<int>(cursor),
			type->UnitRepair, type->NumberOfDocks, type->InfantryAbsorb, type->Grinding);
#endif
		if (is("enter"))
		{
			if (!BuildingReady(building, house) || type->Grinding) return false;
			// An explicit return order must work even if the default click would
			// select the home pad. Match a real dock type and a free/own slot.
			const auto actorType = actor->GetTechnoType();
			if (actor->WhatAmI() == AbstractType::Aircraft && type->NumberOfDocks > 0 && building->IsPowerOnline()
				&& actorType && actorType->Ammo > 0 && actor->Ammo < actorType->Ammo
				&& actor->IsInAir() && building->HasFreeLink(actor))
				for (const auto dock : actorType->Dock)
					if (dock == type)
						return EventClass::OutList.Add(EventClass(house->ArrayIndex, TargetClass(actor), Mission::Enter,
							TargetClass(), TargetClass(target), TargetClass()));
			// Manual cash-out: a harvester clicking its own DockUnload refinery.
			// Original UnitClass::What_Action_OnObject (0x00740122..0x007401BC)
			// asks the refinery CAN_LOAD, whose DockUnload arm (0x0043C64F)
			// answers ROGER for any Harvester= unit regardless of load ��
			// partial cargo included. Only the stock cursor gates admission:
			// Enter when the pad admits the miner, NoEnter otherwise. The same
			// Enter is what Mission_Harvest state 3 queues when full, so a
			// partial-load manual return unloads and pays exactly as an
			// automatic one. Require the real cursor so an occupied or offline
			// pad refuses exactly as the original UI does.
			if (type->DockUnload && actor->WhatAmI() == AbstractType::Unit
				&& building->IsPowerOnline() && building->HasFreeLink(actor))
			{
				const auto unit = static_cast<UnitClass*>(actor);
				if (unit->Type && unit->Type->Harvester && cursor == Action::Enter)
					return actor->ObjectClickedAction(cursor, target, false);
			}
			return (type->UnitRepair || type->Bunker || type->InfantryAbsorb ||
					(actor->WhatAmI() == AbstractType::Aircraft && type->NumberOfDocks > 0))
				&& (cursor == Action::Enter || cursor == Action::Repair || cursor == Action::GRepair)
				&& actor->ObjectClickedAction(cursor, target, false);
		}
		if (is("recycle"))
			return BuildingReady(building, house) && type->Grinding && (cursor == Action::Repair || cursor == Action::Eaten
				// Ivan's bomb cursor takes precedence over the grinder cursor.
				|| (cursor == Action::IvanBomb && building->HasFreeLink()))
				&& EventClass::OutList.Add(EventClass(house->ArrayIndex, TargetClass(actor), Mission::Eaten,
					TargetClass(), TargetClass(target), TargetClass()));
		const auto infantry = ArenaInfantryType(actor);
		if (is("garrison"))
			return Policy::AllowsGarrison(relation, infantry && infantry->Occupier,
				infantry && (infantry->Engineer || IsArenaSpy(infantry)), type->CanBeOccupied, cursor == Action::Capture)
				&& building->CanBeOccupiedBy(static_cast<InfantryClass*>(actor))
				&& actor->ObjectClickedAction(Action::Capture, target, false);
		if (is("plant_c4"))
			return Policy::AllowsC4(relation, infantry && infantry->C4, type->CanC4,
				!building->IsIronCurtained(), building->CloakState == CloakState::Uncloaked,
				cursor == Action::Demolish || cursor == Action::Sabotage)
				&& actor->ObjectClickedAction(cursor, target, false);
		return false;
	}

	static size_t AppendCapabilities(char* out, size_t len, size_t cap, HouseClass* house)
	{
		auto unit = [&](FootClass* p) {
			if (!p || cap - len < 200 || !SdkIdWasEmitted(p->Fetch_ID(), g_sdkActorIds, g_sdkActorCount)) return;
			const auto infantry = ArenaInfantryType(p);
			len += std::snprintf(out + len, cap - len, "c\t%u\tstop,move,move_target,enter,recycle%s%s%s%s%s\n",
				static_cast<unsigned>(p->Fetch_ID()), UnitCanGuard(p) ? ",guard,guard_cell,guard_target" : "", p->CanScatter() ? ",scatter" : "",
				CanAttackMove(p) ? ",attack_move,attack_move_target" : "",
				infantry && infantry->Occupier && !infantry->Engineer && !IsArenaSpy(infantry) ? ",garrison" : "",
				infantry && infantry->C4 ? ",plant_c4" : "");
		};
		for (auto p : InfantryClass::Array) unit(p);
		for (auto p : UnitClass::Array) unit(p);
		for (auto p : AircraftClass::Array) unit(p);
		const bool archive = ArchiveEnabled();
		int bunkerRows = 0;
		for (auto b : house->Buildings)
		{
			if (cap - len < 200 || !BuildingReady(b, house) || !SdkIdWasEmitted(b->Fetch_ID(), g_sdkBuildingIds, g_sdkBuildingCount)) continue;
			const char* caps = nullptr;
			if (Factory(b))
				caps = HasMobileExit(b) ? (b->IsPrimaryFactory ? "set_rally" : "set_rally,primary_factory")
					: b->IsPrimaryFactory ? nullptr : "primary_factory";
			else if (archive) caps = "set_archive";
			if (caps)
				len += std::snprintf(out + len, cap - len, "c\t%u\t%s\n", static_cast<unsigned>(b->Fetch_ID()), caps);
			if (bunkerRows < 128 && BunkerCanEject(b, house))
			{
				len += std::snprintf(out + len, cap - len, "a\tunload\t%u\t0\t0\n", static_cast<unsigned>(b->Fetch_ID()));
				++bunkerRows;
			}
		}
		int bombs = 0;
		auto offerBomb = [&](TechnoClass* p) {
			if (!p || !p->AttachedBomb || bombs >= 128 || cap - len < 112) return;
			const auto id = static_cast<uint32_t>(p->Fetch_ID());
			if (!SdkIdWasEmitted(id, g_sdkOwnIds, g_sdkOwnCount) &&
				!SdkIdWasEmitted(id, ArenaVis::g_emittedEnemy[ArenaVis::g_emittedSlot], ArenaVis::g_emittedCount[ArenaVis::g_emittedSlot])) return;
			if (CanDetonate(Target(id, house), house) && ArenaVis::AppendTerrainProof(out, cap, len, CellClass::Coord2Cell(p->Location)))
			{
				len += std::snprintf(out + len, cap - len, "a\tdetonate\t0\t%u\t0\n", id);
				++bombs;
			}
		};
		for (auto p : InfantryClass::Array) offerBomb(p);
		for (auto p : UnitClass::Array) offerBomb(p);
		for (auto p : AircraftClass::Array) offerBomb(p);
		for (auto p : BuildingClass::Array) offerBomb(p);
		UpdateChrono(house);
		int count = 0;
		for (auto sw : house->Supers)
			if (count < 128 && cap - len >= 80 && SuperOffered(sw, house) && SuperId(sw->Type->ID))
			{
				len += std::snprintf(out + len, cap - len, "w\t%s\t%s\n", sw->Type->ID, sw->Type->Action == Action::None ? "none" : "cell");
				++count;
			}
		return len;
	}
}
