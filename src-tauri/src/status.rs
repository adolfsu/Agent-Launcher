use crate::{
    models::{AgentEntry, AgentStatus},
    process::StatusMonitor,
    windows,
};
use std::{sync::Arc, time::Instant};

struct Sample {
    started_at: Instant,
    agents: Vec<AgentEntry>,
    rows: Vec<AgentStatus>,
}

#[derive(Default)]
pub(crate) struct StatusSampler {
    monitor: Arc<std::sync::Mutex<StatusMonitor>>,
    latest: tokio::sync::Mutex<Option<Sample>>,
}

impl StatusSampler {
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
