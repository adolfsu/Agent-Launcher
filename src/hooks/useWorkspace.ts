import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { useCallback, useEffect, useRef, useState } from 'react';
import type { Preferences } from '../types/workspace';
import { createPreferenceWriter, type PreferencePatch } from '../utils/preferenceWriter';

const defaults: Preferences = {
  background: true,
  auto: true,
  hidden: [],
  categories: {},
  groups: [],
  groupByItem: {},
};
export function useWorkspace(notice: (msg: string, error?: boolean) => void) {
  const [active, setActive] = useState(false),
    [prefs, setPrefs] = useState(defaults),
    [ready, setReady] = useState(false);
  const writer = useRef<ReturnType<typeof createPreferenceWriter> | null>(null);
  const change = useCallback((patch: PreferencePatch) => writer.current!(patch), []);
  useEffect(() => {
    let disposed = false;
    let seq = 0;
    const refresh = () => {
      const request = ++seq;
      void invoke<boolean>('workspace_active')
        .then((ok) => {
          if (!disposed && request === seq) setActive(ok && !document.hidden);
        })
        .catch(() => {});
    };
    const stop = () => {
      seq++;
      setActive(false);
    };
    const events = [listen('workspace-hidden', stop), listen('workspace-shown', refresh)];
    window.addEventListener('focus', refresh);
    window.addEventListener('resize', refresh);
    document.addEventListener('visibilitychange', refresh);
    let initial = defaults;
    void invoke<{ ui: Partial<Preferences> | null; warning: string | null }>('preferences')
      .then(({ ui, warning }) => {
        if (disposed) return;
        if (warning) notice(warning, true);
        if (ui) {
          initial = {
            renamed: ui.renamed ?? {},
            merged: ui.merged ?? {},
            split: ui.split ?? [],
            allSoftware: ui.allSoftware ?? false,
            byGroup: ui.byGroup ?? false,
            background: ui.background ?? defaults.background,
            auto: ui.auto ?? defaults.auto,
            hidden: ui.hidden ?? [],
            categories: ui.categories ?? {},
            groups: ui.groups ?? [],
            groupByItem: ui.groupByItem ?? {},
          };
          setPrefs(initial);
        }
      })
      .catch((e) => notice(String(e), true))
      .finally(() => {
        if (disposed) return;
        writer.current = createPreferenceWriter(initial, (ui) => invoke<void>('save_preferences', { ui }),
          setPrefs, (message) => notice(message, true));
        setReady(true);
      });
    refresh();
    return () => {
      disposed = true;
      window.removeEventListener('focus', refresh);
      window.removeEventListener('resize', refresh);
      document.removeEventListener('visibilitychange', refresh);
      for (const listener of events) void listener.then((f) => f());
    };
  }, [notice]);
  return { active: active && ready, ready, prefs, change };
}
export type WorkspaceState = ReturnType<typeof useWorkspace>;
