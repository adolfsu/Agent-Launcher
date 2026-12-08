import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { type Dispatch, type SetStateAction, useCallback, useEffect, useRef, useState } from 'react';
import type {
  LauncherConfig,
  UpdateCheckResult,
  UpdateDownloadProgress,
  UpdateInfo,
} from '../types/agent';

export function useLauncherUpdates(
  config: LauncherConfig,
  ready: boolean,
  setConfig: Dispatch<SetStateAction<LauncherConfig>>,
) {
  const [version, setVersion] = useState('');
  const [available, setAvailable] = useState<UpdateInfo | null>(null);
  const [fallbackNotice, setFallbackNotice] = useState<string | null>(null);
  const [busy, setBusy] = useState<'check' | 'install' | 'skip' | null>(null);
  const [message, setMessage] = useState('');
  const [error, setError] = useState('');
  const [progress, setProgress] = useState<UpdateDownloadProgress | null>(null);
  const [showSkipped, setShowSkipped] = useState(false);
  const [promptOpen, setPromptOpen] = useState(false);

  const started = useRef(false);
  const active = useRef(false);
  const pendingAutoPrompt = useRef(false);
  const skippedVersionRef = useRef(config.skipped_version);

  useEffect(() => {
    skippedVersionRef.current = config.skipped_version;
  }, [config.skipped_version]);

  useEffect(() => {
    void invoke<string>('get_app_version').then(setVersion).catch(() => {});
    const off = listen<UpdateDownloadProgress>('update-download-progress', ({ payload }) =>
      setProgress(payload),
    );
    return () => {
      void off.then((fn) => fn()).catch(() => {});
    };
  }, []);

  // If an update was detected while the window started hidden (--silent),
  // surface the update prompt once the user first brings the window into view.
  useEffect(() => {
    const onVisible = () => {
      if (!document.hidden && pendingAutoPrompt.current) {
        pendingAutoPrompt.current = false;
        setPromptOpen(true);
      }
    };
    document.addEventListener('visibilitychange', onVisible);
    return () => {
      document.removeEventListener('visibilitychange', onVisible);
    };
  }, []);

  const check = useCallback(async (automatic: boolean) => {
    if (active.current) return;
    active.current = true;
    setBusy('check');
    setError('');
    setMessage('');
    setFallbackNotice(null);
    setAvailable(null);
    setProgress(null);
    pendingAutoPrompt.current = false;

    try {
      const result = await invoke<UpdateCheckResult>('check_for_update');
      setAvailable(result.update);
      setFallbackNotice(result.fallback_notice);

      if (result.update) {
        const isSkipped = result.update.version === skippedVersionRef.current;
        if (!automatic) {
          setPromptOpen(true);
        } else if (!isSkipped) {
          if (document.hidden) {
            pendingAutoPrompt.current = true;
          } else {
            setPromptOpen(true);
          }
        }
      } else if (!automatic) {
        setMessage(
          ['当前已是最新版本。', result.fallback_notice].filter(Boolean).join(' '),
        );
      }
    } catch (e) {
      if (!automatic) {
        setError(String(e));
      }
    } finally {
      setBusy(null);
      active.current = false;
    }
  }, []);

  useEffect(() => {
    if (!ready || started.current) return;
    started.current = true;
    if (config.auto_check_update) {
      void Promise.resolve().then(() => check(true));
    }
  }, [ready, config.auto_check_update, check]);

  const manualCheck = useCallback(() => {
    setShowSkipped(true);
    void check(false);
  }, [check]);

  const actionable =
    available && (available.version !== config.skipped_version || showSkipped) ? available : null;

  const openPrompt = useCallback(() => {
    if (actionable) {
      pendingAutoPrompt.current = false;
      setPromptOpen(true);
    }
  }, [actionable]);

  const dismissPrompt = useCallback(() => {
    if (busy === 'install') return;
    pendingAutoPrompt.current = false;
    setPromptOpen(false);
  }, [busy]);

  const install = useCallback(async () => {
    if (!actionable || active.current) return;
    active.current = true;
    setBusy('install');
    setError('');
    setMessage('');
    setProgress(null);
    try {
      await invoke('install_update');
    } catch (e) {
      setError(String(e));
      setBusy(null);
      setProgress(null);
      active.current = false;
    }
  }, [actionable]);

  const skip = useCallback(async () => {
    if (!actionable || active.current) return;
    active.current = true;
    setBusy('skip');
    setError('');
    try {
      const updated = await invoke<LauncherConfig>('set_skipped_version', {
        version: actionable.version,
      });
      setConfig((prev) => ({ ...updated, folders: prev.folders }));
      setShowSkipped(false);
      setPromptOpen(false);
      pendingAutoPrompt.current = false;
      setMessage(`已跳过 v${actionable.version}`);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(null);
      active.current = false;
    }
  }, [actionable, setConfig]);

  return {
    version,
    available: actionable,
    fallbackNotice,
    busy,
    message,
    error,
    progress,
    promptOpen,
    openPrompt,
    dismissPrompt,
    manualCheck,
    install,
    skip,
  };
}
