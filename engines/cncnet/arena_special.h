#pragma once
#include <WWKeyboardClass.h>
#include <InfantryTypeClass.h>
#include <WeaponTypeClass.h>
#include <WarheadTypeClass.h>

static bool g_forceFirePreview = false;

DEFINE_HOOK(0x54F5C0, Keyboard_Down_ArenaForceFire, 0x5)
{
	if (!g_forceFirePreview)
		return 0;
	const int key = R->Stack<int>(4) & 0xff;
	const auto& opts = GameOptionsClass::Instance;
	if (key == 0 || (key != (opts.KeyForceFire1 & 0xff) && key != (opts.KeyForceFire2 & 0xff)))
		return 0;
	R->EAX(1u);
	return 0x54F603;
}

struct ArenaForceFire
{
	const bool previous = g_forceFirePreview;
	ArenaForceFire() { g_forceFirePreview = true; }
	~ArenaForceFire() { g_forceFirePreview = previous; }
};

static InfantryTypeClass* ArenaInfantryType(FootClass* foot)
{
	return foot->WhatAmI() == AbstractType::Infantry ? static_cast<InfantryClass*>(foot)->Type : nullptr;
}

static bool IsArenaSpy(const InfantryTypeClass* type)
{
	return type && Policy::ClassifyRole(type->Engineer, type->Agent, type->Infiltrate, false) == Policy::Role::Spy;
}

static Policy::Role ArenaRole(FootClass* foot)
{
	auto const type = ArenaInfantryType(foot);
	return Policy::ClassifyRole(type && type->Engineer, type && type->Agent,
		type && type->Infiltrate, foot->IsArmed());
}

static bool CanArenaForceFire(FootClass* foot)
{
	return ArenaRole(foot) == Policy::Role::Combat;
}

static bool ArenaRepairIFV(TechnoClass* vehicle)
{
	if (!vehicle || vehicle->WhatAmI() != AbstractType::Unit)
		return false;
	auto const type = vehicle->GetTechnoType();
	auto const passenger = vehicle->Passengers.GetFirstPassenger();
	if (!type || std::strcmp(type->ID, "FV") || !passenger || passenger->Owner != vehicle->Owner)
		return false;
	auto const infantry = ArenaInfantryType(passenger);
	return infantry && infantry->Engineer;
}

static WarheadTypeClass* ArenaWeaponWarhead(FootClass* foot, AbstractClass* target)
{
	const int index = foot->SelectWeapon(target);
	auto const weapon = index < 0 ? nullptr : foot->GetWeapon(index);
	return weapon && weapon->WeaponType ? weapon->WeaponType->Warhead : nullptr;
}

static bool ArenaNonTemporalShot(FootClass* foot, AbstractClass* target)
{
	auto const warhead = ArenaWeaponWarhead(foot, target);
	return warhead && !warhead->Temporal;
}

static Policy::Relation ArenaRelation(const HouseClass* self, const HouseClass* owner)
{
	if (!owner || !self || !owner->Type)
		return Policy::Relation::Unknown;
	if (self == owner)
		return Policy::Relation::Own;
	if (self->IsAlliedWith(owner))
		return Policy::Relation::Ally;
	return owner->Type->MultiplayPassive ? Policy::Relation::Neutral : Policy::Relation::Enemy;
}

DEFINE_HOOK(0x51A002, Infantry_Arrival_ArenaNoSelfSpy, 0x6)
{
	if (ArenaOnline::Enabled() || !SdkRecordsEnabled())
		return 0;
	auto const spy = R->ESI<InfantryClass*>();
	auto const building = R->EDI<BuildingClass*>();
	if (spy && building && building->Type && building->GetOwningHouse() == building->Owner
		&& Policy::AllowsInfiltrationEffect(ArenaRelation(spy->Owner, building->Owner),
			IsArenaSpy(spy->Type), building->Type->Spyable))
	{
		LogLine("spy: native infiltration reached an opposing building\n");
		return 0;
	}
	LogLine("policy: blocked non-hostile spy arrival\n");
	return 0x51A03E;
}

DEFINE_HOOK(0x71AF20, Temporal_Fire_ArenaNoFriendlyFreeze, 0x5)
{
	if (ArenaOnline::Enabled() || !SdkRecordsEnabled())
		return 0;
	auto const temporal = R->ECX<TemporalClass*>();
	auto const target = R->Stack<TechnoClass*>(4);
	auto const owner = temporal && temporal->Owner ? temporal->Owner->Owner : nullptr;
	if (target && !Policy::AllowsTemporalEffect(ArenaRelation(owner, target->Owner)))
		return 0x71B180;
	return 0;
}

static Action ArenaForceCellAction(FootClass* unit, const CellStruct& cell)
{
	auto const ground = MapClass::Instance.TryGetCellAt(cell);
	if (!ground || !Policy::AllowsForceGround(ArenaRole(unit),
		ArenaUsableCell(cell) && !ground->IsShrouded() && !ground->IsFogged(),
		!ArenaNonTemporalShot(unit, ground)))
		return Action::None;
	ArenaForceFire force;
	const Action action = unit->MouseOverCell(&cell, true, false);
	return action == Action::Attack || action == Action::AreaAttack ? action : Action::None;
}
