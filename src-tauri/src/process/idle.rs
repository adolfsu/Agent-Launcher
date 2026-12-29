use super::*;
use crate::models::LauncherConfig;

const FRESH: Duration = Duration::from_secs(5);
const QUIET: Duration = Duration::from_secs(1);

#[derive(Default)]
pub(super) struct ActivityHistory {
    members: HashMap<u32, u64>,
    last: Option<Instant>,
    bytes: u64,
    quiet_since: Option<Instant>,
    pub(super) token: Option<String>,
}

impl ActivityHistory {
    pub(super) fn sample(
        &mut self,
        pids: &HashSet<u32>,
        now: Instant,
        cpu: f32,
        worker: bool,
    ) -> (ActivityState, u64) {
        let mut members = HashMap::new();
        let mut bytes = 0u64;
        let mut complete = true;
        for &pid in pids {
            let Ok(target) = ProcessTarget::open(pid) else {
                complete = false;
                continue;
            };
            members.insert(pid, target.created);
            let mut io = IO_COUNTERS::default();
            if unsafe { GetProcessIoCounters(target.handle.as_raw_handle(), &mut io) } == 0 {
                complete = false;
                continue;
            }
            bytes = bytes
                .saturating_add(io.ReadTransferCount)
                .saturating_add(io.WriteTransferCount)
                .saturating_add(io.OtherTransferCount);
        }
        // Even unreadable members must participate in overlap checks.
        for &pid in pids {
            members.entry(pid).or_insert(0);
        }
        self.record(now, members, bytes, !complete || cpu >= 4.0 || worker)
    }

    fn record(
        &mut self,
        now: Instant,
        members: HashMap<u32, u64>,
        bytes: u64,
        active: bool,
    ) -> (ActivityState, u64) {
        let elapsed = self.last.map(|t| now.saturating_duration_since(t));
        let continuous = elapsed.is_some_and(|d| d <= FRESH) && members == self.members;
        let rate = if continuous {
            let seconds = elapsed.unwrap_or_default().as_secs_f64().max(0.001);
            (bytes.saturating_sub(self.bytes) as f64 / seconds / 1024.0) as u64
        } else {
            0
        };
        self.last = Some(now);
        self.members = members;
        self.bytes = bytes;
        if !continuous || active || rate >= 24 {
            self.quiet_since = None;
            self.token = None;
        }
        if !active && rate < 24 {
            let since = *self.quiet_since.get_or_insert(now);
            if now.saturating_duration_since(since) >= QUIET {
                self.token
                    .get_or_insert_with(|| uuid::Uuid::new_v4().to_string());
            }
        }
        // Treat warm-up and incomplete readings conservatively.
        (
            if self.token.is_some() {
                ActivityState::Idle
            } else {
                ActivityState::Busy
            },
            rate,
        )
    }

    fn eligible(&self, token: &str, excluded: &HashSet<u32>) -> bool {
        self.token.as_deref() == Some(token)
            && !self.members.is_empty()
            && self.members.keys().all(|pid| !excluded.contains(pid))
    }
}

#[derive(Default, serde::Serialize)]
pub(crate) struct IdleStopResult {
    stopped: usize,
    skipped: Vec<String>,
    pending: Vec<String>,
}

impl StatusMonitor {
    pub(crate) fn stop_idle(
        &mut self,
        config: &std::sync::Mutex<LauncherConfig>,
        revision: u64,
        requested: HashMap<String, String>,
        proxy_protected: impl Fn(&str, &LauncherConfig) -> bool,
    ) -> Result<IdleStopResult, String> {
        // Wait for a meaningful CPU interval even if the user just refreshed.
        thread::sleep(Duration::from_millis(300));
        let cfg = config.lock().map_err(|_| "无法读取配置")?;
        if cfg.revision != revision {
            return Err("配置已改变，请重新确认待停止的软件".into());
        }
        let rows = self.sample_statuses(&cfg.agents);
        let mut excluded = HashSet::from([std::process::id()]);
        for row in &rows {
            if !row.running {
                continue;
            }
            if cfg.stop_all_whitelist.contains(&row.id)
                || row.activity != ActivityState::Idle
                || proxy_protected(&row.id, &cfg)
            {
                excluded.extend(self.history[&row.id].members.keys().copied());
            }
        }
        let mut result = IdleStopResult::default();
        let mut targets = Vec::new();
        let mut close = HashSet::new();
        for (agent, row) in cfg.agents.iter().zip(rows) {
            let Some(token) = requested.get(&row.id) else {
                continue;
            };
            let handles = self
                .history
                .get(&row.id)
                .filter(|h| h.eligible(token, &excluded))
                .and_then(|h| {
                    row.pids
                        .iter()
                        .map(|&pid| {
                            ProcessTarget::open(pid)
                                .ok()
                                .filter(|p| h.members.get(&pid) == Some(&p.created) && p.alive())
                        })
                        .collect::<Option<Vec<_>>>()
                });
            let Some(handles) = handles else {
                result.skipped.push(agent.name.clone());
                continue;
            };
            close.extend(row.pids);
            excluded.extend(self.history[&row.id].members.keys().copied());
            targets.push((agent.name.clone(), handles));
        }
        // Never escalate a bulk action to TerminateProcess. Only ask confirmed
        // root windows to close, keeping the selected process objects pinned.
        if !close.is_empty() {
            crate::windows::request_close(&close)?;
        }
        drop(cfg);
        let deadline = Instant::now() + Duration::from_millis(1200);
        while Instant::now() < deadline
            && targets
                .iter()
                .any(|(_, ps)| ps.iter().any(ProcessTarget::alive))
        {
            thread::sleep(Duration::from_millis(50));
        }
        for (name, handles) in targets {
            if handles.iter().any(ProcessTarget::alive) {
                result.pending.push(name);
            } else {
                result.stopped += 1;
            }
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_stop_needs_continuous_quiet_on_the_same_process_tree() {
        let mut h = ActivityHistory::default();
        let now = Instant::now();
        let tree = HashMap::from([(9, 11), (10, 12)]);
        let at = |s| now + Duration::from_secs(s);
        assert_eq!(h.record(now, tree.clone(), 0, true).0, ActivityState::Busy);
        assert_eq!(
            h.record(at(2), tree.clone(), 0, false).0,
            ActivityState::Busy
        );
        assert_eq!(
            h.record(at(4), tree.clone(), 0, false).0,
            ActivityState::Idle
        );
        let token = h.token.clone().unwrap();
        assert!(h.eligible(&token, &HashSet::new()));
        assert!(!h.eligible(&token, &HashSet::from([10])));
        h.record(at(5), tree.clone(), 32768, false);
        assert!(h.token.is_none());
        h.record(at(6), tree.clone(), 32768, false);
        h.record(at(7), tree.clone(), 32768, false);
        assert!(!h.eligible(&token, &HashSet::new()));
        assert!(h.token.is_some());
        h.record(at(13), tree.clone(), 32768, false);
        assert!(h.token.is_none());
        h.record(at(15), tree, 32768, false);
        assert!(h.token.is_some());
        h.record(at(16), HashMap::from([(9, 11), (10, 13)]), 32768, false);
        assert!(h.token.is_none());
    }
}
