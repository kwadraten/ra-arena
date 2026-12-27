use super::*;

fn coordinates(target: i64) -> Option<(i32, i32)> {
    let x = ((target >> 16) & 65535) as i32;
    let y = (target & 65535) as i32;
    (target == cell(x, y) && x <= 511 && y <= 511).then_some((x, y))
}

impl Seat {
    // The query and the actual submission must see exactly the same reservations.
    // Nothing is committed while translating or probing a batch.
    fn resolve(&self, house: i64, order: &Order) -> Option<(Vec<String>, Option<String>)> {
        let view = self.snapshot.as_ref()?;
        if house != REF_HOUSE
            || self.pending.len() + order.units.len().max(1)
                > view.max_orders_per_step.clamp(0, MAX_DECISION_ORDERS) as usize
        {
            return None;
        }
        let kind = order.kind;
        let target = order.target;
        let xy = coordinates(target);
        if order.units.is_empty() {
            if kind == CMD_LAUNCH_SUPER_WEAPON {
                let (x, y) = xy?;
                if self.launched || order.value >> 16 != REF_SUPER_TYPE >> 16 {
                    return None;
                }
                let grant = self.grants.get(&(REF_SUPER | (order.value & 65535)))?;
                let prefix = format!("r:{}:{}:{}", view.tick, request_kind(kind)?, grant.code);
                let token = match grant.target.as_deref()? {
                    "cell" => format!("{prefix}:{x}:{y}"),
                    "none" if (x, y) == (0, 0) => prefix,
                    _ => return None,
                };
                return Some((vec![token], None));
            }
            let expected = candidate_kind(kind)?;
            let Some(a) = view.actions.iter().find(|a| {
                if kind == CMD_SELL_WALL_AT_CELL {
                    return order.value == 0
                        && a.kind == expected
                        && xy.is_some()
                        && a.x.zip(a.y) == xy;
                }
                matches!(
                    kind,
                    CMD_QUEUE_PRODUCTION
                        | CMD_SUSPEND_PRODUCTION
                        | CMD_CANCEL_PRODUCTION_BY_TYPE
                        | CMD_PLACE_READY_BUILDING
                ) && (a.kind == expected || resume_kind(kind) == Some(a.kind.as_str()))
                    && a.type_.as_ref().and_then(|s| self.types.get(s)) == Some(&order.value)
                    && if kind == CMD_PLACE_READY_BUILDING {
                        xy.is_some() && a.x.zip(a.y) == xy
                    } else {
                        target == 0
                    }
            }) else {
                if kind != CMD_PLACE_READY_BUILDING { return None; }
                let (lane, keys) = self.sites.get(&order.value)?;
                let (x, y) = xy?;
                if !view.production.iter().any(|p| p.category == *lane && p.state == "ready"
                    && self.types.get(&p.type_) == Some(&order.value)) { return None; }
                if self.products.contains(lane) || !keys.contains(&((i64::from(y) << 16) | i64::from(x))) {
                    return None;
                }
                let ty = self.type_names.get(&order.value)?;
                return Some((vec![format!("r:{}:place:{ty}:{x}:{y}", view.tick)], Some(lane.clone())));
            };
            let product = if kind == CMD_SELL_WALL_AT_CELL {
                None
            } else {
                Some(a.category.clone()?)
            };
            if self.pending.contains(&a.id)
                || product
                    .as_ref()
                    .is_some_and(|lane| self.products.contains(lane))
            {
                return None;
            }
            return Some((vec![a.id.clone()], product));
        }
        if order.value != 0 {
            return None;
        }
        let mut ids = Vec::new();
        let mut actors = BTreeSet::new();
        for &unit in &order.units {
            if self.actors.contains(&unit) || !actors.insert(unit) {
                return None;
            }
            let id = self.actor_order(view, unit, kind, target)?;
            if self.pending.contains(&id) || ids.contains(&id) {
                return None;
            }
            ids.push(id);
        }
        Some((ids, None))
    }

    pub(super) fn translate(&mut self, house: i64, order: &Order) -> Option<Vec<String>> {
        let (ids, product) = self.resolve(house, order)?;
        self.products.extend(product);
        self.actors.extend(order.units.iter().copied());
        self.launched |= order.kind == CMD_LAUNCH_SUPER_WEAPON;
        Some(ids)
    }

    pub(super) fn order_offer(&self, query: &str) -> Option<i32> {
        let mut args = query.split('/');
        let kind = args.next()?.parse().ok()?;
        let actor: i64 = args.next()?.parse().ok()?;
        let target = args.next()?.parse().ok()?;
        let value = args.next()?.parse().ok()?;
        if args.next().is_some() {
            return None;
        }
        let units = if actor == 0 { vec![] } else { vec![actor] };
        self.resolve(
            REF_HOUSE,
            &Order {
                kind,
                units,
                target,
                value,
            },
        )?;
        Some(ORDER_QUERY_SLOT)
    }

    fn actor_order(&self, view: &BotView, unit: i64, kind: i32, target: i64) -> Option<String> {
        let (true, obj) = self.objects.get(&unit)? else {
            return None;
        };
        let xy = coordinates(target);
        let other = self.objects.get(&target).filter(|_| target != unit);
        let expected = candidate_kind(kind);
        if let Some(a) = view.actions.iter().find(|a| {
            a.unit.as_ref() == Some(&obj.id)
                && (Some(a.kind.as_str()) == expected || alternate_candidate(kind, &a.kind))
                && match kind {
                    CMD_ATTACK | CMD_CAPTURE_BUILDING | CMD_ENTER => {
                        other.is_some_and(|(_, o)| a.target.as_ref() == Some(&o.id))
                    }
                    CMD_MOVE | CMD_ATTACK_MOVE | CMD_HARVEST | CMD_FORCE_ATTACK_CELL => {
                        xy.is_some() && a.target.is_none() && a.x.zip(a.y) == xy
                    }
                    CMD_TOGGLE_INFANTRY_DEPLOY => {
                        target == 0 && obj.category.as_deref() == Some("infantry")
                    }
                    CMD_DEPLOY_MCV => target == 0 && obj.category.as_deref() != Some("infantry"),
                    CMD_UNDEPLOY_BUILDING
                    | CMD_SELL_BUILDING
                    | CMD_TOGGLE_REPAIR
                    | CMD_UNLOAD_PASSENGERS => target == 0,
                    _ => false,
                }
        }) {
            return Some(a.id.clone());
        }

        let capabilities = obj.capabilities.as_ref()?;
        let supports = |name: &str| capabilities.iter().any(|s| s == name);
        let mut request = request_kind(kind)?;
        let suffix = match kind {
            CMD_STOP | CMD_SCATTER | CMD_TOGGLE_PRIMARY_FACTORY | CMD_GUARD if target == 0 => {
                String::new()
            }
            CMD_GUARD | CMD_MOVE | CMD_ATTACK_MOVE | CMD_SET_RALLY | CMD_FORCE_ATTACK_CELL if xy.is_some() => {
                let (x, y) = xy?;
                if kind == CMD_FORCE_ATTACK_CELL && view.explored_terrain.is_none()
                    && !view.terrain.iter().any(|t| (t.x, t.y) == (x, y)) {
                    return None;
                }
                if kind == CMD_GUARD || (kind == CMD_FORCE_ATTACK_CELL && obj.category.as_deref() == Some("building")) {
                    request = cell_kind(kind)?;
                } else if let Some(strategic) = strategic_kind(kind)
                    && supports(strategic)
                    && (view.explored_terrain.is_some()
                        || view.terrain.iter().any(|t| (t.x, t.y) == (x, y)))
                {
                    request = strategic;
                }
                format!(":{x}:{y}")
            }
            CMD_GUARD | CMD_ENTER | CMD_CAPTURE_BUILDING | CMD_MOVE_TO_OBJECT | CMD_PLANT_C4 => {
                let (own, to) = other?;
                let building = to.category.as_deref() == Some("building");
                let enemy = view.enemies.iter().any(|e| e.id == to.id);
                match kind {
                    CMD_GUARD if *own => request = object_kind(kind)?,
                    CMD_ENTER if *own && building => (),
                    CMD_ENTER if *own && to.capacity.is_some_and(|n| n > 0)
                        && matches!(to.category.as_deref(), Some("vehicle" | "naval" | "aircraft")) =>
                    {
                        request = object_kind(kind)?;
                    }
                    CMD_CAPTURE_BUILDING
                        if building
                            && to.capacity.is_some()
                            && matches!(
                                self.relations[&target],
                                RELATION_SELF | RELATION_NEUTRAL
                            ) =>
                    {
                        ()
                    }
                    CMD_PLANT_C4 if enemy && building => (),
                    CMD_MOVE_TO_OBJECT
                        if *own
                            || enemy
                            || view.neutral_buildings.iter().any(|n| n.id == to.id) =>
                    {
                        ()
                    }
                    _ => return None,
                }
                format!(":{}", to.id)
            }
            _ => return None,
        };
        supports(request).then(|| format!("r:{}:{request}:{}{suffix}", view.tick, obj.id))
    }
}
