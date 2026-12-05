import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { useCallback, useEffect, useRef, useState } from 'react';
import type { LauncherConfig } from '../types/agent';

type Source = 'cnb' | 'github';
interface Update { version: string; notes: string; source: Source }
interface CheckResult { update: Update | null; fallback_notice: string | null }
interface Progress { stage: 'started' | 'progress' | 'verifying' | 'restarting'; percent: number; source: Source }

export function useLauncherUpdates(config: LauncherConfig, ready: boolean, setConfig: (c: LauncherConfig) => void) {
  const [version, setVersion] = useState('');
  const [available, setAvailable] = useState<Update | null>(null);
  const [busy, setBusy] = useState<'check' | 'install' | 'skip' | null>(null);
  const [message, setMessage] = useState('');
  const [error, setError] = useState('');
  const [progress, setProgress] = useState<Progress | null>(null);
  const started = useRef(false);
  const active = useRef(false);
  useEffect(() => {
    void invoke<string>('get_app_version').then(setVersion).catch(() => {});
    const off = listen<Progress>('update-download-progress', ({ payload }) => setProgress(payload));
    return () => { void off.then(fn => fn()).catch(() => {}); };
  }, []);
  const check = useCallback(async (automatic: boolean) => {
    if (active.current) return;
    active.current = true;
    setBusy('check'); setError(''); setMessage(''); setAvailable(null); setProgress(null);
    try {
      const result = await invoke<CheckResult>('check_for_update');
      setAvailable(result.update);
      if (!automatic) setMessage([result.update ? '' : '已是最新版本。', result.fallback_notice].filter(Boolean).join(' '));
    } catch (e) {
      if (!automatic) setError(String(e));
    } finally { setBusy(null); active.current = false; }
  }, []);
  useEffect(() => {
    if (!ready || started.current) return;
    started.current = true;
    if (config.auto_check_update) void Promise.resolve().then(() => check(true));
  }, [ready, config.auto_check_update, check]);
  const [showSkipped, setShowSkipped] = useState(false);
  const manualCheck = () => { setShowSkipped(true); void check(false); };
  const actionable = available && (available.version !== config.skipped_version || showSkipped) ? available : null;
  const install = async () => {
    if (!actionable || active.current) return;
    active.current = true;
    setBusy('install'); setError(''); setMessage(''); setProgress(null);
    try { await invoke('install_update'); }
    catch (e) { setError(String(e)); setBusy(null); setProgress(null); active.current = false; }
  };
  const skip = async () => {
    if (!actionable || active.current) return;
    active.current = true; setBusy('skip'); setError('');
    try {
      setConfig(await invoke<LauncherConfig>('set_skipped_version', { version: actionable.version }));
      setShowSkipped(false); setMessage('已跳过 v' + actionable.version);
    } catch (e) { setError(String(e)); }
    finally { setBusy(null); active.current = false; }
  };
  return { version, available: actionable, busy, message, error, progress, manualCheck, install, skip };
}
