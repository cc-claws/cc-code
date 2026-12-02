//! Session-scoped agent component pool for reusing heavy objects across prompts.
//!
//! The biggest allocation win: `reqwest::Client` inside each LLM instance
//! is ~1-2 MB (connection pool + TLS session cache). Caching these across
//! prompts eliminates ~2-4 MB of transient allocation per turn.
//!
//! ### Cached entries
//! | Cache | Key | Entry | Lifetime |
//! |-------|-----|-------|----------|
//! | `cached_llm` | `"provider:model"` fingerprint | `compact_model` + `auto_classifier_model` | Validated per-prompt via `has_valid_cache()` |
//! | `subagent_llm_cache` | `"provider:model"` fingerprint | `Arc<dyn BaseModel>` (shared `reqwest::Client`) | Held until `invalidate()` or session close |

use std::{
    collections::HashMap,
    sync::{Arc, Weak},
};

use cc_agent::llm::BaseModel;

use crate::provider::LlmProvider;

/// Session-scoped cached LLM instances.
///
/// Contains `reqwest::Client` with connection pool + TLS session cache.
/// Reusing across prompts eliminates transient per-turn allocations.
#[derive(Clone)]
pub struct CachedLlmInstances {
    /// compact_model LLM (used by CompactMiddleware for full compact).
    /// Contains reqwest Client with connection pool.
    pub compact_model: Arc<dyn BaseModel>,
    /// auto_classifier LLM (used by HITL HumanInTheLoopMiddleware).
    /// Contains a second reqwest Client.
    pub auto_classifier_model: Arc<tokio::sync::Mutex<Box<dyn BaseModel>>>,
    /// Provider fingerprint at time of creation (`"provider_name:model_name"`).
    pub fingerprint: String,
}

/// Session-scoped agent component pool.
///
/// Populated on first prompt, reused on subsequent prompts.
/// Invalidated when provider changes (model switch via `session/set_model`).
pub struct AgentPool {
    /// 技能激活记录随会话存活，模型缓存失效与 compact 不得清除原始正文。
    pub invoked_skills: cc_agent::agent::compact::re_inject::InvokedSkillRegistry,
    /// Cached LLM instances (biggest allocation win).
    cached_llm: Option<CachedLlmInstances>,
    /// Provider fingerprint for invalidation detection.
    fingerprint: String,
    /// SubAgent LLM cache: keyed by `"provider_name:model_name"` fingerprint.
    /// Each entry holds an `Arc<dyn BaseModel>` with a shared `reqwest::Client`.
    /// Avoids creating a new HTTP client per SubAgent invocation.
    pub(crate) subagent_llm_cache: HashMap<String, Arc<dyn BaseModel>>,
    pub(crate) project_tools: Option<ProjectToolResources>,
    /// 会话工作目录句柄（`EnterWorktree` / `ExitWorktree` 运行中切换）。
    ///
    /// 由 ACP 会话在每轮 prompt 前写入；builder 用它构造 worktree 工具，
    /// 保证「工具拿到的句柄」与「下一轮 cwd」是同一个。
    pub session_cwd: Option<cc_agent::session_cwd::SessionCwd>,
    pub t3_delegation: Option<Arc<super::t3_delegation::T3Delegation>>,
    pub wait_for_subagents: bool,
}

/// deferred tool 索引按会话目录隔离，避免上一项目的 MCP 工具残留。
#[derive(Clone)]
pub(crate) struct ProjectToolResources {
    pub cwd: String,
    pub mcp_pool: Option<Arc<cc_middlewares::mcp::McpClientPool>>,
    pub index: Arc<cc_middlewares::tool_search::ToolSearchIndex>,
    pub tools: Arc<parking_lot::RwLock<HashMap<String, Arc<dyn cc_agent::tools::BaseTool>>>>,
}

impl Default for AgentPool {
    fn default() -> Self {
        Self::new()
    }
}

impl AgentPool {
    pub fn new() -> Self {
        Self {
            invoked_skills: Default::default(),
            cached_llm: None,
            fingerprint: String::new(),
            subagent_llm_cache: HashMap::new(),
            project_tools: None,
            session_cwd: None,
            t3_delegation: None,
            wait_for_subagents: false,
        }
    }

    /// Whether the cached LLM instances are valid for this provider.
    pub fn has_valid_cache(&self, provider: &LlmProvider) -> bool {
        let fp = fingerprint(provider);
        self.cached_llm.is_some() && self.fingerprint == fp
    }

    /// Store LLM instances after building.
    pub fn store_llm(&mut self, instances: CachedLlmInstances) {
        self.fingerprint = instances.fingerprint.clone();
        self.cached_llm = Some(instances);
    }

    /// Get cached LLM instances (returns `None` if cache empty or invalid).
    pub fn get_cached_llm(&self) -> Option<&CachedLlmInstances> {
        self.cached_llm.as_ref()
    }

    /// Invalidate cache (on model change, session clear, etc.).
    pub fn invalidate(&mut self) {
        self.cached_llm = None;
        self.fingerprint.clear();
        self.subagent_llm_cache.clear();
    }

    /// Current fingerprint (empty if no cache).
    pub fn fingerprint(&self) -> &str {
        &self.fingerprint
    }

    /// Get or create a SubAgent LLM instance (double-checked locking).
    ///
    /// Fast path (cache hit): holds lock ~1μs to query HashMap.
    /// Slow path (cache miss): creates `reqwest::Client` outside lock (~10-100ms),
    /// then writes to cache inside lock, avoiding blocking other SubAgents' fast paths.
    /// 工具工厂只持有弱引用，避免 pool -> tools -> factory -> pool 形成环。
    /// 会话释放后，仍在执行的后台任务直接创建模型，不再访问会话缓存。
    pub(crate) fn get_or_create_subagent_llm(
        pool: &Weak<parking_lot::Mutex<AgentPool>>,
        fingerprint: &str,
        create: impl FnOnce() -> Box<dyn BaseModel>,
    ) -> Arc<dyn BaseModel> {
        let Some(pool) = pool.upgrade() else {
            return Arc::from(create());
        };
        // Fast path: query cache under lock
        {
            let guard = pool.lock();
            if let Some(cached) = guard.subagent_llm_cache.get(fingerprint) {
                return Arc::clone(cached);
            }
        }
        // Slow path: create outside lock
        let new_model: Arc<dyn BaseModel> = Arc::from(create());
        // Write back under lock (or_insert handles concurrent insert race)
        let model = pool
            .lock()
            .subagent_llm_cache
            .entry(fingerprint.to_string())
            .or_insert(new_model)
            .clone();
        model
    }
}

fn fingerprint(provider: &LlmProvider) -> String {
    format!("{}:{}", provider.display_name(), provider.model_name())
}

#[cfg(test)]
#[path = "agent_pool_test.rs"]
mod tests;
