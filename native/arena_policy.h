#pragma once

#include <cstdint>

namespace arena::policy
{
	constexpr bool AllowsDetonate(bool ownBomb, bool attached, bool armed, bool rule)
	{
		return ownBomb && attached && armed && rule;
	}

	constexpr bool AllowsWallSale(bool visible, bool wall, bool own)
	{
		return visible && wall && own;
	}

	constexpr bool AllowsChronoDestination(bool finishing, bool laterFrame, bool ready, bool exactSource)
	{
		return !finishing && laterFrame && ready && exactSource;
	}
	enum class Relation { Own, Ally, Enemy, Neutral, Unknown };

	constexpr bool AllowsGarrison(Relation relation, bool occupier, bool special, bool occupiable, bool cursor)
	{
		return (relation == Relation::Own || relation == Relation::Neutral) && occupier && !special && occupiable && cursor;
	}

	constexpr bool AllowsC4(Relation relation, bool c4, bool canC4, bool vulnerable, bool uncloaked, bool cursor)
	{
		return relation == Relation::Enemy && c4 && canC4 && vulnerable && uncloaked && cursor;
	}
	enum class Role { Combat, Engineer, Spy, Other };
	enum class TargetAction { Attack, ForceAttack, Capture, Repair, Infiltrate, Disguise };

	constexpr Role ClassifyRole(bool engineer, bool agent, bool infiltrate, bool armed)
	{
		if (engineer) return Role::Engineer;
		if (agent && infiltrate) return Role::Spy;
		return armed && !infiltrate ? Role::Combat : Role::Other;
	}

	constexpr bool NeedsDisguise(bool typeMatches, bool houseMatches)
	{
		return !typeMatches || !houseMatches;
	}

	struct TargetFacts
	{
		Relation relation;
		bool visible;
		bool building;
		bool infantry;
		bool capturable;
		bool spyable;
		bool damaged;
		bool selling;
	};

	constexpr bool AllowsInfiltrationEffect(Relation relation, bool isSpy, bool spyable)
	{
		return relation == Relation::Enemy && isSpy && spyable;
	}

	constexpr bool AllowsTemporalEffect(Relation relation)
	{
		return relation == Relation::Enemy || relation == Relation::Neutral;
	}

	constexpr bool AllowsForceGround(Role role, bool visible, bool temporal)
	{
		return role == Role::Combat && visible && !temporal;
	}

	constexpr bool AllowsBoard(Relation relation, bool visible, bool transport, bool nativeEnter)
	{
		return relation == Relation::Own && visible && transport && nativeEnter;
	}

	constexpr bool AllowsUnload(bool own, bool ready, bool occupied, bool nativeUnload)
	{
		return own && ready && occupied && nativeUnload;
	}

	constexpr bool AllowsVehicleRepair(Relation relation, bool visible, bool vehicle, bool damaged,
		bool repairWeapon, bool nativeRepair)
	{
		return relation == Relation::Own && visible && vehicle && damaged && repairWeapon && nativeRepair;
	}

	constexpr bool AllowsTarget(TargetAction action, Role role, const TargetFacts& target, bool temporal = false)
	{
		if (!target.visible)
			return false;
		const bool own = target.relation == Relation::Own;
		const bool enemy = target.relation == Relation::Enemy;
		const bool neutral = target.relation == Relation::Neutral;
		switch (action)
		{
		case TargetAction::Attack:
			return role == Role::Combat && enemy;
		case TargetAction::ForceAttack:
			return role == Role::Combat && (enemy || neutral || (own && !temporal && !(target.building && target.selling)));
		case TargetAction::Capture:
			return role == Role::Engineer && target.building && target.capturable && (enemy || neutral);
		case TargetAction::Repair:
			return role == Role::Engineer && own && target.building && target.damaged && !target.selling;
		case TargetAction::Infiltrate:
			return target.building && AllowsInfiltrationEffect(target.relation, role == Role::Spy, target.spyable);
		case TargetAction::Disguise:
			return role == Role::Spy && enemy && target.infantry;
		}
		return false;
	}

	constexpr bool AllowsSale(bool owned, bool unsellable, bool selling)
	{
		return owned && !unsellable && !selling;
	}

	constexpr bool InWireBounds(int x, int y)
	{
		return x >= 0 && x <= 511 && y >= 0 && y <= 511;
	}

	template<class IsUsable>
	constexpr bool AllowsMove(int x, int y, bool deploysIntoBuilding, IsUsable&& isUsable)
	{
		if (!InWireBounds(x, y) || !isUsable(x, y))
			return false;
		if (!deploysIntoBuilding)
			return true;
		for (int dx = -1; dx <= 1; ++dx)
			for (int dy = -1; dy <= 1; ++dy)
				if ((dx || dy) && (!InWireBounds(x + dx, y + dy) || !isUsable(x + dx, y + dy)))
					return false;
		return true;
	}

	constexpr bool ParseUnsigned(const char* text, std::uint64_t& output, std::uint64_t max = 0xffffffffffULL)
	{
		if (!text || !*text)
			return false;
		std::uint64_t value = 0;
		for (; *text; ++text)
		{
			if (*text < '0' || *text > '9')
				return false;
			const auto digit = static_cast<std::uint64_t>(*text - '0');
			if (digit > max || value > (max - digit) / 10)
				return false;
			value = value * 10 + digit;
		}
		output = value;
		return true;
	}
}
