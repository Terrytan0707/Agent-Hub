use crate::config::{load_device_local, load_sync_config, SyncProvider};
use crate::drivers::skills::auto_distribute_skills;
use crate::paths::{create_snapshot, HubPaths};
use crate::sync::{run_pull_only, run_sync};
use std::sync::Arc;
use tokio::sync::{Notify, RwLock};
use tokio::time::{interval, Duration};

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SchedulerState {
    pub running: bool,
    pub last_auto_sync: Option<String>,
    pub last_auto_backup: Option<String>,
    pub last_error: Option<String>,
}

impl Default for SchedulerState {
    fn default() -> Self {
        Self {
            running: false,
            last_auto_sync: None,
            last_auto_backup: None,
            last_error: None,
        }
    }
}

#[derive(Clone)]
pub struct SyncScheduler {
    hub: HubPaths,
    git_push_trigger: Arc<Notify>,
    state: Arc<RwLock<SchedulerState>>,
}

impl SyncScheduler {
    pub fn new(hub: HubPaths) -> Self {
        Self {
            hub,
            git_push_trigger: Arc::new(Notify::new()),
            state: Arc::new(RwLock::new(SchedulerState::default())),
        }
    }

    pub async fn status(&self) -> SchedulerState {
        self.state.read().await.clone()
    }

    /// Triggers a debounced Git auto-push (and optional local skill auto-distribute) after a mutation.
    pub fn notify_local_mutation(&self) {
        if let Ok(local) = load_device_local(&self.hub) {
            if local.automation.auto_distribute_skills {
                let _ = auto_distribute_skills(&self.hub);
            }
            if local.automation.git_auto_push {
                self.git_push_trigger.notify_one();
            }
        }
    }

    /// Starts startup pull -> skill auto-distribute, debounced Git auto-push, periodic sync, and periodic backup tasks.
    pub fn spawn(&self) {
        self.spawn_on(&tokio::runtime::Handle::current());
    }

    /// Spawns background tasks on an explicit Tokio runtime handle (safe from non-async UI threads).
    pub fn spawn_on(&self, handle: &tokio::runtime::Handle) {
        let hub = self.hub.clone();
        let state = self.state.clone();
        handle.spawn(async move {
            {
                let mut st = state.write().await;
                st.running = true;
            }
            // 1. 启动自动拉取 -> 本机技能自动分发
            if let Ok(local) = load_device_local(&hub) {
                if local.automation.auto_pull_on_startup {
                    if let Ok(sync_cfg) = load_sync_config(&hub) {
                        if sync_cfg.enabled {
                            match run_pull_only(&hub).await {
                                Ok(r) => {
                                    let mut st = state.write().await;
                                    st.last_auto_sync = Some(r.timestamp);
                                }
                                Err(e) => {
                                    let mut st = state.write().await;
                                    st.last_error = Some(e.to_string());
                                }
                            }
                        }
                    }
                }
                if local.automation.auto_distribute_skills {
                    let _ = auto_distribute_skills(&hub);
                }
            }

            // 2. 后台定时双向同步 + 后台定时备份 loop (ticks every 60s, checks configured intervals)
            let mut ticker = interval(Duration::from_secs(60));
            let mut last_sync_tick = tokio::time::Instant::now();
            let mut last_backup_tick = tokio::time::Instant::now();
            loop {
                ticker.tick().await;
                let Ok(local) = load_device_local(&hub) else {
                    continue;
                };
                if local.automation.background_sync_enabled {
                    let mins = local.automation.sync_interval_minutes.max(1);
                    if last_sync_tick.elapsed() >= Duration::from_secs(mins * 60) {
                        last_sync_tick = tokio::time::Instant::now();
                        if let Ok(sync_cfg) = load_sync_config(&hub) {
                            if sync_cfg.enabled {
                                match run_sync(&hub, None).await {
                                    Ok(r) => {
                                        if local.automation.auto_distribute_skills {
                                            let _ = auto_distribute_skills(&hub);
                                        }
                                        let mut st = state.write().await;
                                        st.last_auto_sync = Some(r.timestamp);
                                        st.last_error = None;
                                    }
                                    Err(e) => {
                                        let mut st = state.write().await;
                                        st.last_error = Some(e.to_string());
                                    }
                                }
                            }
                        }
                    }
                }
                if local.automation.auto_backup_enabled {
                    let mins = local.automation.backup_interval_minutes.max(5);
                    if last_backup_tick.elapsed() >= Duration::from_secs(mins * 60) {
                        last_backup_tick = tokio::time::Instant::now();
                        if let Ok(snap) =
                            create_snapshot(&hub, "scheduled-backup", local.automation.backup_retention)
                        {
                            let mut st = state.write().await;
                            st.last_auto_backup = Some(snap.created_at);
                        }
                    }
                }
            }
        });

        // 3. Debounced Git 自动推送 worker
        let hub2 = self.hub.clone();
        let notify = self.git_push_trigger.clone();
        let state2 = self.state.clone();
        handle.spawn(async move {
            loop {
                notify.notified().await;
                // Coalesce rapid mutations into one push
                tokio::time::sleep(Duration::from_secs(10)).await;
                let Ok(local) = load_device_local(&hub2) else {
                    continue;
                };
                if !local.automation.git_auto_push {
                    continue;
                }
                if let Ok(cfg) = load_sync_config(&hub2) {
                    if cfg.enabled && cfg.provider == SyncProvider::Git {
                        match run_sync(&hub2, Some(&cfg)).await {
                            Ok(r) => {
                                let mut st = state2.write().await;
                                st.last_auto_sync = Some(r.timestamp);
                                st.last_error = None;
                            }
                            Err(e) => {
                                let mut st = state2.write().await;
                                st.last_error = Some(e.to_string());
                            }
                        }
                    }
                }
            }
        });
    }
}
