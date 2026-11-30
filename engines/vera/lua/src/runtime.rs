use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Instant,
};

use mlua::{
    Function, HookTriggers, Lua, LuaOptions, MultiValue, RegistryKey, StdLib, Table, Value,
    VmState,
};

use crate::{
    log::{MAX_ERROR_MESSAGE_CHARS, StepLog, sanitize_error_text},
    observation::{ActionDto, EntityDto, ObservationSource, PlayerDto, ProductionDto, parameter_shape},
    payload::{BotMetadata, BotPayload, PATH_BYTES},
};

pub const MAX_DECISIONS: u64 = 200_000;
pub const HOOK_INTERVAL_INSTRUCTIONS: u32 = 100;
pub const INSTRUCTIONS_PER_DECISION: i64 = 400_000;
pub const INSTRUCTIONS_FOR_LOAD: i64 = 2_000_000;
pub const TOTAL_INSTRUCTION_BUDGET: i64 = 200_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorCategory {
    RuntimeError,
    CpuLimit,
    InvalidAction,
    ProtocolError,
}

impl ErrorCategory {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::RuntimeError => "runtime_error",
            Self::CpuLimit => "cpu_limit",
            Self::InvalidAction => "invalid_action",
            Self::ProtocolError => "protocol_error",
        }
    }
}

#[derive(Debug, Clone)]
pub struct BotError {
    pub category: ErrorCategory,
    pub message: String,
    pub log: Option<Vec<String>>,
    pub log_truncated: bool,
    pub instructions: Option<i64>,
}

impl BotError {
    pub fn new(category: ErrorCategory, message: impl Into<String>) -> Self {
        Self {
            category,
            message: sanitize_error_text(&message.into(), MAX_ERROR_MESSAGE_CHARS),
            log: None,
            log_truncated: false,
            instructions: None,
        }
    }
}

impl std::fmt::Display for BotError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.category.as_str(), self.message)
    }
}

impl std::error::Error for BotError {}

#[derive(Debug, Clone)]
pub struct DecisionOutput {
    pub actions: Vec<String>,
    pub instructions: i64,
    pub materialize_ms: f64,
    pub lua_ms: f64,
    pub log: Option<Vec<String>>,
    pub log_truncated: bool,
}

struct InstructionBudget {
    remaining: i64,
    armed: i64,
    remaining_total: i64,
    exhausted_reason: Option<&'static str>,
}

impl InstructionBudget {
    fn new() -> Self {
        Self {
            remaining: INSTRUCTIONS_FOR_LOAD,
            armed: INSTRUCTIONS_FOR_LOAD,
            remaining_total: TOTAL_INSTRUCTION_BUDGET,
            exhausted_reason: None,
        }
    }

    fn arm(&mut self, instructions: i64) {
        self.remaining = instructions;
        self.armed = instructions;
        self.exhausted_reason = None;
    }

    fn used(&self) -> i64 {
        self.armed - self.remaining
    }

    fn is_exhausted(&self) -> bool {
        self.exhausted_reason.is_some()
    }
}

struct ModuleState {
    sources: HashMap<String, String>,
    cache: HashMap<String, RegistryKey>,
    loading: HashSet<String>,
    failed: HashSet<String>,
}

pub struct LuaBot {
    lua: Lua,
    decide_key: RegistryKey,
    unavailable_api_key: RegistryKey,
    budget: Arc<Mutex<InstructionBudget>>,
    step_log: Option<Arc<Mutex<StepLog>>>,
    decisions: u64,
    metadata: BotMetadata,
}

impl LuaBot {
    pub fn load(payload: &BotPayload, trace_log: bool) -> Result<Self, BotError> {
        let libs =
            StdLib::STRING | StdLib::TABLE | StdLib::MATH | StdLib::BIT | StdLib::COROUTINE;
        let lua = Lua::new_with(libs, LuaOptions::default())
            .map_err(|e| BotError::new(ErrorCategory::RuntimeError, e.to_string()))?;

        let budget = Arc::new(Mutex::new(InstructionBudget::new()));
        let step_log = trace_log.then(|| Arc::new(Mutex::new(StepLog::new())));

        // Install instruction count hook globally across main thread and coroutines.
        {
            let budget_hook = Arc::clone(&budget);
            lua.set_global_hook(
                HookTriggers::new().every_nth_instruction(HOOK_INTERVAL_INSTRUCTIONS),
                move |_lua, _debug| {
                    let mut b = budget_hook.lock().unwrap();
                    b.remaining -= i64::from(HOOK_INTERVAL_INSTRUCTIONS);
                    b.remaining_total -= i64::from(HOOK_INTERVAL_INSTRUCTIONS);
                    if b.remaining <= 0 {
                        b.exhausted_reason = Some("decision instruction budget exhausted");
                        return Err(mlua::Error::RuntimeError(
                            "decision instruction budget exhausted".to_string(),
                        ));
                    }
                    if b.remaining_total <= 0 {
                        b.exhausted_reason = Some("match instruction budget exhausted");
                        return Err(mlua::Error::RuntimeError(
                            "match instruction budget exhausted".to_string(),
                        ));
                    }
                    Ok(VmState::Continue)
                },
            )
            .map_err(|e| BotError::new(ErrorCategory::RuntimeError, e.to_string()))?;
        }

        let globals = lua.globals();

        // Remove unsafe / forbidden globals.
        for name in [
            "dofile",
            "load",
            "loadfile",
            "collectgarbage",
            "print",
            "require",
            "module",
            "setfenv",
            "getfenv",
            "newproxy",
            "package",
            "io",
            "os",
            "debug",
        ] {
            globals
                .set(name, Value::Nil)
                .map_err(|e| BotError::new(ErrorCategory::RuntimeError, e.to_string()))?;
        }

        // Remove string.dump.
        if let Ok(string_lib) = globals.get::<Table>("string") {
            let _ = string_lib.set("dump", Value::Nil);
        }

        // Wrap pcall and xpcall so budget exhaustion cannot be swallowed.
        wrap_pcall(&lua, &globals, Arc::clone(&budget))
            .map_err(|e| BotError::new(ErrorCategory::RuntimeError, e.to_string()))?;

        // Install print -> step_log.
        let print_fn = make_log_fn(&lua, step_log.clone())
            .map_err(|e| BotError::new(ErrorCategory::RuntimeError, e.to_string()))?;
        globals
            .set("print", print_fn)
            .map_err(|e| BotError::new(ErrorCategory::RuntimeError, e.to_string()))?;

        // Install unavailable api proxy while loading.
        let unavailable_api = make_unavailable_api_proxy(&lua)
            .map_err(|e| BotError::new(ErrorCategory::RuntimeError, e.to_string()))?;
        globals
            .set("api", unavailable_api.clone())
            .map_err(|e| BotError::new(ErrorCategory::RuntimeError, e.to_string()))?;
        let unavailable_api_key = lua
            .create_registry_value(unavailable_api)
            .map_err(|e| BotError::new(ErrorCategory::RuntimeError, e.to_string()))?;

        // Install directory require().
        let modules = Arc::new(Mutex::new(ModuleState {
            sources: payload
                .sources
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
            cache: HashMap::new(),
            loading: HashSet::new(),
            failed: HashSet::new(),
        }));
        let require_fn = make_require_fn(&lua, Arc::clone(&modules))
            .map_err(|e| BotError::new(ErrorCategory::RuntimeError, e.to_string()))?;
        globals
            .set("require", require_fn)
            .map_err(|e| BotError::new(ErrorCategory::RuntimeError, e.to_string()))?;

        // Arm load budget and execute entry module.
        budget.lock().unwrap().arm(INSTRUCTIONS_FOR_LOAD);
        let decide_val = load_module(&lua, &modules, &payload.entry, "arena-bot").map_err(|e| {
            let b = budget.lock().unwrap();
            if b.is_exhausted() {
                BotError::new(
                    ErrorCategory::CpuLimit,
                    "startup instruction budget exhausted",
                )
            } else {
                BotError::new(ErrorCategory::RuntimeError, format_lua_error(&e))
            }
        })?;

        if budget.lock().unwrap().is_exhausted() {
            return Err(BotError::new(
                ErrorCategory::CpuLimit,
                "startup instruction budget exhausted",
            ));
        }

        let decide_fn = match decide_val {
            Value::Function(f) => f,
            _ => {
                return Err(BotError::new(
                    ErrorCategory::RuntimeError,
                    "script must return a decide(api) function",
                ));
            }
        };

        let decide_key = lua
            .create_registry_value(decide_fn)
            .map_err(|e| BotError::new(ErrorCategory::RuntimeError, e.to_string()))?;

        Ok(Self {
            lua,
            decide_key,
            unavailable_api_key,
            budget,
            step_log,
            decisions: 0,
            metadata: payload.metadata.clone(),
        })
    }

    pub fn metadata(&self) -> &BotMetadata {
        &self.metadata
    }

    pub fn used_memory(&self) -> usize {
        self.lua.used_memory()
    }

    pub fn decide(&mut self, obs: &(dyn ObservationSource + Sync)) -> Result<DecisionOutput, BotError> {
        if self.decisions >= MAX_DECISIONS {
            return Err(BotError::new(
                ErrorCategory::CpuLimit,
                "decision limit reached",
            ));
        }
        self.decisions += 1;

        if let Some(ref log) = self.step_log {
            log.lock().unwrap().begin();
        }
        self.budget.lock().unwrap().arm(INSTRUCTIONS_PER_DECISION);

        let started = Instant::now();
        let track_perf = self.step_log.is_some();
        let materialize_ns = AtomicU64::new(0);
        let cache = Mutex::new(ScopedCache::new());

        let scoped_res = self.lua.scope(|scope| -> mlua::Result<Result<Vec<String>, BotError>> {
            let api_proxy = match build_scoped_api(
                &self.lua,
                scope,
                obs,
                self.step_log.clone(),
                track_perf,
                &materialize_ns,
                &cache,
            ) {
                Ok(p) => p,
                Err(e) => {
                    return Ok(Err(BotError::new(
                        ErrorCategory::RuntimeError,
                        format_lua_error(&e),
                    )));
                }
            };

            if let Err(e) = self.lua.globals().set("api", api_proxy.clone()) {
                return Ok(Err(BotError::new(
                    ErrorCategory::RuntimeError,
                    format_lua_error(&e),
                )));
            }

            let decide_fn: Function = match self.lua.registry_value(&self.decide_key) {
                Ok(f) => f,
                Err(e) => {
                    return Ok(Err(BotError::new(
                        ErrorCategory::RuntimeError,
                        format_lua_error(&e),
                    )));
                }
            };

            let call_res = decide_fn.call::<Value>(api_proxy);

            // Restore unavailable api proxy immediately before leaving scope.
            if let Ok(unavail) = self.lua.registry_value::<Table>(&self.unavailable_api_key) {
                let _ = self.lua.globals().set("api", unavail);
            }

            let ret = match call_res {
                Ok(v) => v,
                Err(e) => {
                    let b = self.budget.lock().unwrap();
                    if let Some(reason) = b.exhausted_reason {
                        return Ok(Err(BotError::new(ErrorCategory::CpuLimit, reason)));
                    }
                    return Ok(Err(BotError::new(
                        ErrorCategory::RuntimeError,
                        format_lua_error(&e),
                    )));
                }
            };

            if let Some(reason) = self.budget.lock().unwrap().exhausted_reason {
                return Ok(Err(BotError::new(ErrorCategory::CpuLimit, reason)));
            }

            Ok(parse_decide_return(ret, obs))
        });

        let step_result = match scoped_res {
            Ok(inner) => inner,
            Err(e) => Err(BotError::new(
                ErrorCategory::RuntimeError,
                format_lua_error(&e),
            )),
        };

        let total_ms = started.elapsed().as_secs_f64() * 1000.0;
        let materialize_ms = (materialize_ns.load(Ordering::Relaxed) as f64) / 1_000_000.0;
        let lua_ms = (total_ms - materialize_ms).max(0.0);
        let instructions = self.budget.lock().unwrap().used();
        let (log_lines, log_truncated) = if let Some(ref log) = self.step_log {
            let mut guard = log.lock().unwrap();
            let lines = guard.end();
            let trunc = guard.truncated;
            (lines, trunc)
        } else {
            (None, false)
        };

        match step_result {
            Ok(actions) => Ok(DecisionOutput {
                actions,
                instructions,
                materialize_ms,
                lua_ms,
                log: log_lines,
                log_truncated,
            }),
            Err(mut err) => {
                if self.step_log.is_some() {
                    err.log = log_lines;
                    err.log_truncated = log_truncated;
                    err.instructions = Some(instructions);
                }
                Err(err)
            }
        }
    }
}

fn wrap_pcall(
    lua: &Lua,
    globals: &Table,
    budget: Arc<Mutex<InstructionBudget>>,
) -> mlua::Result<()> {
    let orig_pcall: Function = globals.get("pcall")?;
    let orig_xpcall: Function = globals.get("xpcall")?;

    let b1 = Arc::clone(&budget);
    let wrapped_pcall = lua.create_function(move |_lua, args: MultiValue| {
        let res: MultiValue = orig_pcall.call(args)?;
        if let Some(reason) = b1.lock().unwrap().exhausted_reason {
            return Err(mlua::Error::RuntimeError(reason.to_string()));
        }
        Ok(res)
    })?;
    globals.set("pcall", wrapped_pcall)?;

    let b2 = budget;
    let wrapped_xpcall = lua.create_function(move |_lua, args: MultiValue| {
        let res: MultiValue = orig_xpcall.call(args)?;
        if let Some(reason) = b2.lock().unwrap().exhausted_reason {
            return Err(mlua::Error::RuntimeError(reason.to_string()));
        }
        Ok(res)
    })?;
    globals.set("xpcall", wrapped_xpcall)?;
    Ok(())
}

fn make_log_fn(lua: &Lua, step_log: Option<Arc<Mutex<StepLog>>>) -> mlua::Result<Function> {
    lua.create_function(move |_lua, args: MultiValue| {
        if let Some(ref log) = step_log {
            let mut guard = log.lock().unwrap();
            if guard.active && !guard.truncated {
                let parts: Vec<String> = args.iter().map(format_log_value).collect();
                guard.add_parts(&parts);
            }
        }
        Ok(())
    })
}

fn format_log_value(val: &Value) -> String {
    match val {
        Value::Nil => "nil".to_string(),
        Value::Boolean(b) => if *b { "true" } else { "false" }.to_string(),
        Value::Integer(n) => n.to_string(),
        Value::Number(n) => {
            if n.fract() == 0.0 && n.abs() < 1e15 {
                format!("{}", *n as i64)
            } else {
                format!("{n}")
            }
        }
        Value::String(s) => s.to_string_lossy(),
        Value::Table(_) => "<table>".to_string(),
        Value::Function(_) => "<function>".to_string(),
        Value::Thread(_) => "<thread>".to_string(),
        Value::UserData(_) | Value::LightUserData(_) => "<userdata>".to_string(),
        Value::Error(e) => e.to_string(),
        Value::Other(_) => "<userdata>".to_string(),
    }
}

fn make_unavailable_api_proxy(lua: &Lua) -> mlua::Result<Table> {
    let proxy = lua.create_table()?;
    let meta = lua.create_table()?;
    meta.set("__metatable", "sandboxed api")?;
    meta.set(
        "__index",
        lua.create_function(|_, (_t, _k): (Value, Value)| -> mlua::Result<Value> {
            Err(mlua::Error::RuntimeError(
                "api is only available while decide() runs".to_string(),
            ))
        })?,
    )?;
    meta.set(
        "__newindex",
        lua.create_function(|_, (_t, _k, _v): (Value, Value, Value)| -> mlua::Result<()> {
            Err(mlua::Error::RuntimeError("api is read-only".to_string()))
        })?,
    )?;
    meta.set(
        "__pairs",
        lua.create_function(|_, _t: Value| -> mlua::Result<Value> {
            Err(mlua::Error::RuntimeError(
                "api is not enumerable".to_string(),
            ))
        })?,
    )?;
    proxy.set_metatable(Some(meta))?;
    Ok(proxy)
}

fn make_require_fn(lua: &Lua, modules: Arc<Mutex<ModuleState>>) -> mlua::Result<Function> {
    lua.create_function(move |lua, arg: Value| {
        let name = match arg {
            Value::String(s) => s
                .to_str()
                .map_err(|_| mlua::Error::RuntimeError("invalid module name".to_string()))?
                .to_string(),
            _ => return Err(mlua::Error::RuntimeError("invalid module name".to_string())),
        };
        if name.len() > PATH_BYTES || !name.split('.').all(BotMetadata::valid_segment) {
            return Err(mlua::Error::RuntimeError("invalid module name".to_string()));
        }
        let stem = name.replace('.', "/");
        let path = {
            let m = modules.lock().unwrap();
            let direct = format!("{stem}.lua");
            if m.sources.contains_key(&direct) {
                direct
            } else {
                let init = format!("{stem}/init.lua");
                if m.sources.contains_key(&init) {
                    init
                } else {
                    return Err(mlua::Error::RuntimeError("module not found".to_string()));
                }
            }
        };
        {
            let m = modules.lock().unwrap();
            if m.loading.contains(&path) {
                return Err(mlua::Error::RuntimeError(
                    "cyclic module dependency".to_string(),
                ));
            }
            if m.failed.contains(&path) {
                return Err(mlua::Error::RuntimeError(
                    "module previously failed".to_string(),
                ));
            }
            if let Some(key) = m.cache.get(&path) {
                return lua.registry_value::<Value>(key);
            }
        }
        load_module(lua, &modules, &path, "arena-module")
    })
}

fn load_module(
    lua: &Lua,
    modules: &Arc<Mutex<ModuleState>>,
    path: &str,
    chunk_name: &str,
) -> mlua::Result<Value> {
    let source = {
        let mut m = modules.lock().unwrap();
        m.loading.insert(path.to_string());
        m.sources
            .get(path)
            .cloned()
            .ok_or_else(|| mlua::Error::RuntimeError("module not found".to_string()))?
    };

    let result = (|| -> mlua::Result<Value> {
        if source.as_bytes().starts_with(b"\x1b") {
            return Err(mlua::Error::RuntimeError(
                "binary Lua chunks are not allowed".to_string(),
            ));
        }
        let func = lua
            .load(source)
            .set_name(chunk_name)
            .into_function()?;
        let val: Value = func.call(())?;
        let cached = if matches!(val, Value::Nil) {
            Value::Boolean(true)
        } else {
            val
        };
        let key = lua.create_registry_value(cached.clone())?;
        modules.lock().unwrap().cache.insert(path.to_string(), key);
        Ok(cached)
    })();

    let mut m = modules.lock().unwrap();
    m.loading.remove(path);
    if result.is_err() {
        m.failed.insert(path.to_string());
    }
    result
}

struct ScopedCache {
    rally: Option<Table>,
    units: Option<Table>,
    buildings: Option<Table>,
    enemies: Option<Table>,
    neutral_buildings: Option<Table>,
    players: Option<Table>,
    production: Option<Table>,
    economy: Option<Option<Table>>,
    terrain: Option<Table>,
    actions: Option<Table>,
}

impl ScopedCache {
    fn new() -> Self {
        Self {
            rally: None,
            units: None,
            buildings: None,
            enemies: None,
            neutral_buildings: None,
            players: None,
            production: None,
            economy: None,
            terrain: None,
            actions: None,
        }
    }
}

fn build_scoped_api<'scope, 'env>(
    lua: &'scope Lua,
    scope: &'scope mlua::Scope<'scope, 'env>,
    obs: &'env (dyn ObservationSource + Sync),
    step_log: Option<Arc<Mutex<StepLog>>>,
    track_perf: bool,
    materialize_ns: &'env AtomicU64,
    cache: &'env Mutex<ScopedCache>,
) -> mlua::Result<Table> {
    let api = lua.create_table_with_capacity(0, 16)?;

    api.set("log", make_log_fn(lua, step_log)?)?;

    api.set("tick", scope.create_function(move |_, ()| Ok(obs.tick()))?)?;
    api.set("frame", scope.create_function(move |_, ()| Ok(obs.frame()))?)?;
    api.set(
        "limits",
        scope.create_function(move |lua, ()| {
            let t = lua.create_table_with_capacity(0, 2)?;
            t.set("maxOrdersPerStep", obs.max_orders_per_step() as i64)?;
            t.set("maxCellCoordinate", 511i64)?;
            Ok(t)
        })?,
    )?;

    api.set(
        "order",
        scope.create_function(move |_, args: MultiValue| -> mlua::Result<Value> {
            let args: Vec<Value> = args.into_iter().collect();
            if !(2..=3).contains(&args.len()) {
                return Ok(Value::Nil);
            }
            let Some(kind) = as_str(&args[0]) else {
                return Ok(Value::Nil);
            };
            let Some(actor) = as_str(&args[1]) else {
                return Ok(Value::Nil);
            };
            if kind.len() > 24 || actor.len() > 23 {
                return Ok(Value::Nil);
            }
            let mut kind = kind;
            let mut suffix = String::new();
            let mut colons = 0usize;
            if args.len() == 3 && !matches!(args[2], Value::Nil) {
                if let Some(target) = as_str(&args[2]) {
                    if target.len() > 16 || target.contains(':') {
                        return Ok(Value::Nil);
                    }
                    if matches!(kind.as_str(), "guard" | "move" | "attack_move") {
                        kind.push_str("_target");
                    }
                    suffix.push(':');
                    suffix.push_str(&target);
                    colons = 1;
                } else if let Value::Table(ref cell) = args[2] {
                    let x = cell.get::<Value>("x").ok().and_then(|v| coordinate(&v));
                    let y = cell.get::<Value>("y").ok().and_then(|v| coordinate(&v));
                    let (Some(x), Some(y)) = (x, y) else {
                        return Ok(Value::Nil);
                    };
                    if kind == "guard" {
                        kind = "guard_cell".to_string();
                    }
                    suffix = format!(":{x}:{y}");
                    colons = 2;
                } else {
                    return Ok(Value::Nil);
                }
            }

            if kind == "superweapon" {
                let sw = obs.superweapons().iter().find(|w| w.kind_type == actor);
                let ok = match sw.map(|w| w.target.as_str()) {
                    Some("none") => colons == 0,
                    Some("cell") => colons == 2,
                    _ => false,
                };
                if ok {
                    return Ok(Value::String(lua.create_string(format!(
                        "r:{}:{kind}:{actor}{suffix}",
                        obs.tick()
                    ))?));
                }
                return Ok(Value::Nil);
            }

            let owned = obs
                .units()
                .iter()
                .chain(obs.buildings().iter())
                .find(|e| e.id.as_deref() == Some(actor.as_str()));
            let Some(shape) = parameter_shape(&kind) else {
                return Ok(Value::Nil);
            };
            let has_cap = owned
                .and_then(|o| o.capabilities.as_deref())
                .is_some_and(|caps| caps.iter().any(|c| c == &kind));
            let expected_colons = match shape {
                "cell" => 2,
                "object" => 1,
                _ => 0,
            };
            if !has_cap || colons != expected_colons {
                return Ok(Value::Nil);
            }
            Ok(Value::String(lua.create_string(format!(
                "r:{}:{kind}:{actor}{suffix}",
                obs.tick()
            ))?))
        })?,
    )?;

    api.set(
        "superweapons",
        scope.create_function(move |lua, ()| {
            let items = obs.superweapons();
            let t = lua.create_table_with_capacity(items.len(), 0)?;
            for (i, sw) in items.iter().enumerate() {
                let row = lua.create_table_with_capacity(0, 2)?;
                row.set("type", sw.kind_type.as_str())?;
                row.set("target", sw.target.as_str())?;
                t.raw_set(i + 1, row)?;
            }
            Ok(t)
        })?,
    )?;

    {
        let _ = cache;
        api.set(
            "rally",
            scope.create_function(move |lua, ()| {
                let t0 = track_perf.then(Instant::now);
                let res = {
                    let mut cache = cache.lock().unwrap();
                    if let Some(ref cached) = cache.rally {
                        Value::Table(cached.clone())
                    } else if let Some([x, y]) = obs.rally() {
                        let t = lua.create_table_with_capacity(0, 2)?;
                        t.set("x", x)?;
                        t.set("y", y)?;
                        cache.rally = Some(t.clone());
                        Value::Table(t)
                    } else {
                        Value::Nil
                    }
                };
                if let Some(t0) = t0 {
                    materialize_ns.fetch_add(t0.elapsed().as_nanos() as u64, Ordering::Relaxed);
                }
                Ok(res)
            })?,
        )?;
    }

    {
        let _ = cache;
        api.set(
            "economy",
            scope.create_function(move |lua, ()| {
                let t0 = track_perf.then(Instant::now);
                let res = {
                    let mut cache = cache.lock().unwrap();
                    if let Some(ref built) = cache.economy {
                        match built {
                            Some(t) => Value::Table(t.clone()),
                            None => Value::Nil,
                        }
                    } else if let Some(e) = obs.economy() {
                        let t = lua.create_table_with_capacity(0, 3)?;
                        t.set("credits", e.credits)?;
                        t.set("powerOutput", e.power_output)?;
                        t.set("powerDrain", e.power_drain)?;
                        cache.economy = Some(Some(t.clone()));
                        Value::Table(t)
                    } else {
                        cache.economy = Some(None);
                        Value::Nil
                    }
                };
                if let Some(t0) = t0 {
                    materialize_ns.fetch_add(t0.elapsed().as_nanos() as u64, Ordering::Relaxed);
                }
                Ok(res)
            })?,
        )?;
    }

    {
        let _ = cache;
        api.set(
            "units",
            scope.create_function(move |lua, ()| {
                let t0 = track_perf.then(Instant::now);
                let res = {
                    let mut cache = cache.lock().unwrap();
                    if let Some(ref cached) = cache.units {
                        cached.clone()
                    } else {
                        let t = entities_to_lua(lua, obs.units())?;
                        cache.units = Some(t.clone());
                        t
                    }
                };
                if let Some(t0) = t0 {
                    materialize_ns.fetch_add(t0.elapsed().as_nanos() as u64, Ordering::Relaxed);
                }
                Ok(res)
            })?,
        )?;
    }

    {
        let _ = cache;
        api.set(
            "buildings",
            scope.create_function(move |lua, ()| {
                let t0 = track_perf.then(Instant::now);
                let res = {
                    let mut cache = cache.lock().unwrap();
                    if let Some(ref cached) = cache.buildings {
                        cached.clone()
                    } else {
                        let t = entities_to_lua(lua, obs.buildings())?;
                        cache.buildings = Some(t.clone());
                        t
                    }
                };
                if let Some(t0) = t0 {
                    materialize_ns.fetch_add(t0.elapsed().as_nanos() as u64, Ordering::Relaxed);
                }
                Ok(res)
            })?,
        )?;
    }

    {
        let _ = cache;
        api.set(
            "enemies",
            scope.create_function(move |lua, ()| {
                let t0 = track_perf.then(Instant::now);
                let res = {
                    let mut cache = cache.lock().unwrap();
                    if let Some(ref cached) = cache.enemies {
                        cached.clone()
                    } else {
                        let t = entities_to_lua(lua, obs.enemies())?;
                        cache.enemies = Some(t.clone());
                        t
                    }
                };
                if let Some(t0) = t0 {
                    materialize_ns.fetch_add(t0.elapsed().as_nanos() as u64, Ordering::Relaxed);
                }
                Ok(res)
            })?,
        )?;
    }

    {
        let _ = cache;
        api.set(
            "neutral_buildings",
            scope.create_function(move |lua, ()| {
                let t0 = track_perf.then(Instant::now);
                let res = {
                    let mut cache = cache.lock().unwrap();
                    if let Some(ref cached) = cache.neutral_buildings {
                        cached.clone()
                    } else {
                        let t = entities_to_lua(lua, obs.neutral_buildings())?;
                        cache.neutral_buildings = Some(t.clone());
                        t
                    }
                };
                if let Some(t0) = t0 {
                    materialize_ns.fetch_add(t0.elapsed().as_nanos() as u64, Ordering::Relaxed);
                }
                Ok(res)
            })?,
        )?;
    }

    {
        let _ = cache;
        api.set(
            "players",
            scope.create_function(move |lua, ()| {
                let t0 = track_perf.then(Instant::now);
                let res = {
                    let mut cache = cache.lock().unwrap();
                    if let Some(ref cached) = cache.players {
                        cached.clone()
                    } else {
                        let t = players_to_lua(lua, obs.players())?;
                        cache.players = Some(t.clone());
                        t
                    }
                };
                if let Some(t0) = t0 {
                    materialize_ns.fetch_add(t0.elapsed().as_nanos() as u64, Ordering::Relaxed);
                }
                Ok(res)
            })?,
        )?;
    }

    {
        let _ = cache;
        api.set(
            "production",
            scope.create_function(move |lua, ()| {
                let t0 = track_perf.then(Instant::now);
                let res = {
                    let mut cache = cache.lock().unwrap();
                    if let Some(ref cached) = cache.production {
                        cached.clone()
                    } else {
                        let t = production_to_lua(lua, obs.production())?;
                        cache.production = Some(t.clone());
                        t
                    }
                };
                if let Some(t0) = t0 {
                    materialize_ns.fetch_add(t0.elapsed().as_nanos() as u64, Ordering::Relaxed);
                }
                Ok(res)
            })?,
        )?;
    }

    {
        let _ = cache;
        api.set(
            "terrain",
            scope.create_function(move |lua, ()| {
                let t0 = track_perf.then(Instant::now);
                let res = {
                    let mut cache = cache.lock().unwrap();
                    if let Some(ref cached) = cache.terrain {
                        cached.clone()
                    } else {
                        let items = obs.terrain();
                        let t = lua.create_table_with_capacity(items.len(), 0)?;
                        for (i, cell) in items.iter().enumerate() {
                            let extra = usize::from(cell.gems == Some(true))
                                + usize::from(cell.object.is_some())
                                + usize::from(cell.overlay.is_some());
                            let row = lua.create_table_with_capacity(0, 3 + extra)?;
                            row.set("x", cell.x)?;
                            row.set("y", cell.y)?;
                            row.set("kind", cell.kind)?;
                            if cell.gems == Some(true) {
                                row.set("gems", true)?;
                            }
                            if let Some(ref obj) = cell.object {
                                row.set("object", obj.as_str())?;
                            }
                            if let Some(ref ov) = cell.overlay {
                                row.set("overlay", ov.as_str())?;
                            }
                            t.raw_set(i + 1, row)?;
                        }
                        cache.terrain = Some(t.clone());
                        t
                    }
                };
                if let Some(t0) = t0 {
                    materialize_ns.fetch_add(t0.elapsed().as_nanos() as u64, Ordering::Relaxed);
                }
                Ok(res)
            })?,
        )?;
    }

    {
        let _ = cache;
        api.set(
            "actions",
            scope.create_function(move |lua, args: MultiValue| -> mlua::Result<Table> {
                let filter = if let Some(first) = args.into_iter().next() {
                    match first {
                        Value::String(s) => Some(
                            s.to_str()
                                .map_err(|_| {
                                    mlua::Error::RuntimeError(
                                        "api.actions expects a kind string or nothing".to_string(),
                                    )
                                })?
                                .to_string(),
                        ),
                        _ => {
                            return Err(mlua::Error::RuntimeError(
                                "api.actions expects a kind string or nothing".to_string(),
                            ));
                        }
                    }
                } else {
                    None
                };

                let t0 = track_perf.then(Instant::now);
                let res = if let Some(kind) = filter {
                    let list = obs.actions_by_kind(&kind);
                    actions_to_lua(lua, &list)?
                } else {
                    let mut cache = cache.lock().unwrap();
                    if let Some(ref cached) = cache.actions {
                        cached.clone()
                    } else {
                        let list = obs.actions_all();
                        let t = actions_to_lua(lua, &list)?;
                        cache.actions = Some(t.clone());
                        t
                    }
                };
                if let Some(t0) = t0 {
                    materialize_ns.fetch_add(t0.elapsed().as_nanos() as u64, Ordering::Relaxed);
                }
                Ok(res)
            })?,
        )?;
    }

    api.set(
        "unit",
        scope.create_function(move |lua, args: MultiValue| -> mlua::Result<Value> {
            let t0 = track_perf.then(Instant::now);
            let res = match args.into_iter().next().and_then(|v| match v {
                Value::String(s) => s.to_str().ok().map(|s| s.to_string()),
                _ => None,
            }) {
                None => Value::Nil,
                Some(alias) => {
                    if let Some(e) = obs
                        .units()
                        .iter()
                        .chain(obs.buildings().iter())
                        .find(|e| e.id.as_deref() == Some(alias.as_str()))
                    {
                        Value::Table(entity_to_lua(lua, e)?)
                    } else {
                        Value::Nil
                    }
                }
            };
            if let Some(t0) = t0 {
                materialize_ns.fetch_add(t0.elapsed().as_nanos() as u64, Ordering::Relaxed);
            }
            Ok(res)
        })?,
    )?;

    api.set(
        "enemy",
        scope.create_function(move |lua, args: MultiValue| -> mlua::Result<Value> {
            let t0 = track_perf.then(Instant::now);
            let res = match args.into_iter().next().and_then(|v| match v {
                Value::String(s) => s.to_str().ok().map(|s| s.to_string()),
                _ => None,
            }) {
                None => Value::Nil,
                Some(alias) => {
                    if let Some(e) = obs
                        .enemies()
                        .iter()
                        .find(|e| e.id.as_deref() == Some(alias.as_str()))
                    {
                        Value::Table(entity_to_lua(lua, e)?)
                    } else {
                        Value::Nil
                    }
                }
            };
            if let Some(t0) = t0 {
                materialize_ns.fetch_add(t0.elapsed().as_nanos() as u64, Ordering::Relaxed);
            }
            Ok(res)
        })?,
    )?;

    // Wrap in read-only proxy table.
    let proxy = lua.create_table()?;
    let meta = lua.create_table_with_capacity(0, 4)?;
    meta.set("__metatable", "sandboxed api")?;
    meta.set("__index", api)?;
    meta.set(
        "__newindex",
        lua.create_function(|_, (_t, _k, _v): (Value, Value, Value)| -> mlua::Result<()> {
            Err(mlua::Error::RuntimeError("api is read-only".to_string()))
        })?,
    )?;
    meta.set(
        "__pairs",
        lua.create_function(|_, _t: Value| -> mlua::Result<Value> {
            Err(mlua::Error::RuntimeError(
                "api is not enumerable".to_string(),
            ))
        })?,
    )?;
    proxy.set_metatable(Some(meta))?;
    Ok(proxy)
}



fn entities_to_lua(lua: &Lua, items: &[EntityDto]) -> mlua::Result<Table> {
    let t = lua.create_table_with_capacity(items.len(), 0)?;
    for (i, e) in items.iter().enumerate() {
        t.raw_set(i + 1, entity_to_lua(lua, e)?)?;
    }
    Ok(t)
}

fn entity_to_lua(lua: &Lua, e: &EntityDto) -> mlua::Result<Table> {
    let row = lua.create_table_with_capacity(0, 8)?;
    row.set("id", e.id.as_deref().unwrap_or(""))?;
    row.set("x", e.x)?;
    row.set("y", e.y)?;
    if let Some(ref cat) = e.category {
        row.set("category", cat.as_str())?;
    }
    if let Some(ref ty) = e.unit_type {
        row.set("type", ty.as_str())?;
    }
    if let Some(h) = e.health {
        row.set("health", h)?;
    }
    if let Some(ref m) = e.mode {
        row.set("mode", m.as_str())?;
    }
    if let Some(c) = e.cargo {
        row.set("cargo", c)?;
    }
    if let Some(occ) = e.occupants {
        row.set("occupants", occ)?;
    }
    if let Some(cap) = e.capacity {
        row.set("capacity", cap)?;
    }
    if let Some(ref caps) = e.capabilities {
        let ct = lua.create_table_with_capacity(caps.len(), 0)?;
        for (i, c) in caps.iter().enumerate() {
            ct.raw_set(i + 1, c.as_str())?;
        }
        row.set("capabilities", ct)?;
    }
    if let Some(ref owner) = e.owner {
        row.set("owner", owner.as_str())?;
    }
    Ok(row)
}

fn players_to_lua(lua: &Lua, items: &[PlayerDto]) -> mlua::Result<Table> {
    let t = lua.create_table_with_capacity(items.len(), 0)?;
    for (i, p) in items.iter().enumerate() {
        let row = lua.create_table_with_capacity(0, 5)?;
        row.set("name", p.name.as_str())?;
        if let Some(ref country) = p.country {
            row.set("country", country.as_str())?;
        }
        row.set("human", p.human)?;
        row.set("defeated", p.defeated)?;
        row.set("own", p.own)?;
        t.raw_set(i + 1, row)?;
    }
    Ok(t)
}

fn production_to_lua(lua: &Lua, items: &[ProductionDto]) -> mlua::Result<Table> {
    let t = lua.create_table_with_capacity(items.len(), 0)?;
    for (i, p) in items.iter().enumerate() {
        let row = lua.create_table_with_capacity(0, 5)?;
        row.set("category", p.category.as_deref().unwrap_or(""))?;
        row.set("type", p.prod_type.as_deref().unwrap_or(""))?;
        row.set("progress", p.progress)?;
        row.set("state", p.state.as_deref().unwrap_or(""))?;
        row.set("queued", p.queued)?;
        t.raw_set(i + 1, row)?;
    }
    Ok(t)
}

fn actions_to_lua(lua: &Lua, items: &[ActionDto]) -> mlua::Result<Table> {
    let t = lua.create_table_with_capacity(items.len(), 0)?;
    for (i, a) in items.iter().enumerate() {
        let row = lua.create_table_with_capacity(0, 8)?;
        row.set("id", a.id.as_deref().unwrap_or(""))?;
        row.set("kind", a.kind.as_deref().unwrap_or(""))?;
        if let Some(ref u) = a.unit {
            row.set("unit", u.as_str())?;
        }
        if let Some(x) = a.x {
            row.set("x", x)?;
        }
        if let Some(y) = a.y {
            row.set("y", y)?;
        }
        if let Some(ref ty) = a.action_type {
            row.set("type", ty.as_str())?;
        }
        if let Some(ref cat) = a.category {
            row.set("category", cat.as_str())?;
        }
        if let Some(ref target) = a.target {
            row.set("target", target.as_str())?;
        }
        t.raw_set(i + 1, row)?;
    }
    Ok(t)
}

fn parse_decide_return(val: Value, obs: &dyn ObservationSource) -> Result<Vec<String>, BotError> {
    match val {
        Value::Nil | Value::Boolean(false) => Ok(Vec::new()),
        Value::Table(array) => {
            let max = obs.max_orders_per_step();
            let mut slots: Vec<Option<String>> = vec![None; max];
            let mut count = 0usize;
            let mut max_index = 0usize;
            for pair in array.pairs::<Value, Value>() {
                let (k, v) = pair.map_err(|e| {
                    BotError::new(ErrorCategory::RuntimeError, format_lua_error(&e))
                })?;
                if matches!(v, Value::Nil) {
                    continue;
                }
                let index = match k {
                    Value::Integer(n) if n >= 1 && (n as usize) <= max => n as usize,
                    Value::Number(n)
                        if n >= 1.0 && n <= max as f64 && n.fract() == 0.0 =>
                    {
                        n as usize
                    }
                    _ => {
                        return Err(BotError::new(
                            ErrorCategory::InvalidAction,
                            "decide() must return a dense array within maxOrdersPerStep",
                        ));
                    }
                };
                let id = read_action_id(v, obs)?;
                if id == "wait" {
                    return Err(BotError::new(
                        ErrorCategory::InvalidAction,
                        "Use an empty array instead of wait in an array",
                    ));
                }
                slots[index - 1] = Some(id);
                count += 1;
                max_index = max_index.max(index);
            }
            if count != max_index {
                return Err(BotError::new(
                    ErrorCategory::InvalidAction,
                    "decide() returned a sparse array",
                ));
            }
            Ok(slots.into_iter().take(count).flatten().collect())
        }
        other => Ok(vec![read_action_id(other, obs)?]),
    }
}

fn read_action_id(val: Value, obs: &dyn ObservationSource) -> Result<String, BotError> {
    let id = match val {
        Value::String(s) => s
            .to_str()
            .map_err(|_| {
                BotError::new(
                    ErrorCategory::InvalidAction,
                    "decide() must return an action string or an array of action strings",
                )
            })?
            .trim()
            .to_string(),
        _ => {
            return Err(BotError::new(
                ErrorCategory::InvalidAction,
                "decide() must return an action string or an array of action strings",
            ));
        }
    };
    let is_request = id.len() <= 96 && id.starts_with("r:");
    if !is_request && !obs.is_allowed_action(&id) {
        return Err(BotError::new(
            ErrorCategory::InvalidAction,
            "decide() returned an action not offered this tick",
        ));
    }
    Ok(id)
}

fn as_str(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => s.to_str().ok().map(|b| b.to_string()),
        _ => None,
    }
}

fn coordinate(v: &Value) -> Option<i32> {
    match v {
        Value::Integer(n) if (0..=511).contains(n) => Some(*n as i32),
        Value::Number(n) if (0.0..=511.0).contains(n) && n.fract() == 0.0 => Some(*n as i32),
        _ => None,
    }
}

fn format_lua_error(e: &mlua::Error) -> String {
    match e {
        mlua::Error::RuntimeError(msg) => msg.clone(),
        mlua::Error::CallbackError { cause, .. } => format_lua_error(cause),
        other => other.to_string(),
    }
}
