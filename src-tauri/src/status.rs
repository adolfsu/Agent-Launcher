use crate::{
    models::{AgentEntry, AgentStatus},
    process::StatusMonitor,
    windows,
};
use std::{sync::Arc, time::Instant};
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

#[derive(serde::Serialize)]
pub(crate) struct Overview {
    rows: Vec<AgentStatus>,
    memory: Option<SystemMemory>,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct SystemMemory {
    used_bytes: u64,
    total_bytes: u64,
}

impl Overview {
    pub(crate) fn new(rows: Vec<AgentStatus>) -> Self {
        // Read physical RAM once per existing Agent poll, even with no managed apps.
        let mut stats = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        let ok = unsafe { GlobalMemoryStatusEx(&mut stats) } != 0;
        let memory = (ok && stats.ullTotalPhys > 0 && stats.ullAvailPhys <= stats.ullTotalPhys)
            .then(|| SystemMemory {
                used_bytes: stats.ullTotalPhys - stats.ullAvailPhys,
                total_bytes: stats.ullTotalPhys,
            });
        Self { rows, memory }
    }
}

struct Sample {
    started_at: Instant,
    agents: Vec<AgentEntry>,
    rows: Vec<AgentStatus>,
}

#[derive(Default)]
pub(crate) struct StatusSampler {
    pub(crate) monitor: Arc<std::sync::Mutex<StatusMonitor>>,
    latest: tokio::sync::Mutex<Option<Sample>>,
}

impl StatusSampler {
    pub(crate) async fn recent_running(&self, agent: &AgentEntry) -> Option<bool> {
        let latest = self.latest.lock().await;
        let sample = latest.as_ref()?;
        // Overview polls every two seconds. Never reuse a different launch target.
        if sample.started_at.elapsed() > std::time::Duration::from_millis(2500) {
            return None;
        }
        let index = sample.agents.iter().position(|entry| entry == agent)?;
        sample
            .rows
            .get(index)
            .filter(|row| row.id == agent.id)
            .map(|row| row.running)
    }

    pub(crate) async fn get(&self, agents: Vec<AgentEntry>) -> Result<Vec<AgentStatus>, String> {
        let requested_at = Instant::now();
        let monitor = self.monitor.clone();
        self.sample_with(agents, requested_at, move |agents| {
            let mut rows = monitor.lock().unwrap().sample_statuses(agents);
            windows::fill_states(agents, &mut rows);
            rows
        })
        .await
    }

    async fn sample_with(
        &self,
        agents: Vec<AgentEntry>,
        requested_at: Instant,
        collect: impl FnOnce(&[AgentEntry]) -> Vec<AgentStatus> + Send + 'static,
    ) -> Result<Vec<AgentStatus>, String> {
        let mut latest = self.latest.lock().await;
        // A completed window action may have happened after an older sample started.
        if let Some(sample) = latest.as_ref() {
            if sample.agents == agents && sample.started_at > requested_at {
                return Ok(sample.rows.clone());
            }
        }
        let sample = tauri::async_runtime::spawn_blocking(move || {
            let started_at = Instant::now();
            let rows = collect(&agents);
            Sample {
                started_at,
                agents,
                rows,
            }
        })
        .await
        .map_err(|e| format!("读取运行状态失败：{e}"))?;
        let rows = sample.rows.clone();
        *latest = Some(sample);
        Ok(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn demo_vpn() -> AgentEntry {
        AgentEntry {
            id: "test-vpn".into(),
            name: "Test VPN".into(),
            kind: crate::models::AgentKind::Vpn,
            launch_mode: crate::models::LaunchMode::Executable,
            executable_path: r"C:\LauncherFixture\test-vpn.exe".into(),
            args: String::new(),
            signature_id: None,
            working_dir: None,
            process_names: vec![],
            description: String::new(),
            tags: vec![],
            pinned: false,
            is_auto_detected: false,
        }
    }
    #[test]
    fn vpn_poll_only_reuses_a_recent_sample_for_the_same_target() {
        tauri::async_runtime::block_on(async {
            let sampler = StatusSampler::default();
            let mut agent = demo_vpn();
            assert_eq!(sampler.recent_running(&agent).await, None);
            let rows = sampler.get(vec![agent.clone()]).await.unwrap();
            assert_eq!(sampler.recent_running(&agent).await, Some(rows[0].running));
            agent.args.push_str("--changed");
            assert_eq!(sampler.recent_running(&agent).await, None);
            agent.args.clear();
            sampler.latest.lock().await.as_mut().unwrap().started_at -=
                std::time::Duration::from_secs(3);
            assert_eq!(sampler.recent_running(&agent).await, None);
        });
    }

    #[test]
    fn physical_memory_is_available_without_agents() {
        let overview = Overview::new(vec![]);
        let memory = overview.memory.unwrap();
        assert!(memory.total_bytes > 0 && memory.used_bytes <= memory.total_bytes);
    }

    #[test]
    fn queued_polls_only_share_a_snapshot_taken_after_the_request() {
        tauri::async_runtime::block_on(async {
            let sampler = StatusSampler::default();
            let before = Instant::now() - std::time::Duration::from_millis(1);
            let (after_capture, after_window_action) = tokio::sync::oneshot::channel();
            sampler
                .sample_with(vec![], before, move |_| {
                    // A refresh is requested after the old window state was read but before it returns.
                    after_capture.send(Instant::now()).unwrap();
                    vec![]
                })
                .await
                .unwrap();
            sampler
                .sample_with(vec![], before, |_| {
                    panic!("queued polls should share the scan")
                })
                .await
                .unwrap();
            let (resampled, confirm) = tokio::sync::oneshot::channel();
            sampler
                .sample_with(vec![], after_window_action.await.unwrap(), move |_| {
                    resampled.send(()).unwrap();
                    vec![]
                })
                .await
                .unwrap();
            confirm
                .await
                .expect("the post-action poll must start a fresh scan");
        });
    }
}
