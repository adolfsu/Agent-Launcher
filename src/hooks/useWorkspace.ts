import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { useCallback, useEffect, useRef, useState } from 'react';
import type { Preferences } from '../types/workspace';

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
  const current = useRef(defaults),
    saved = useRef(defaults),
    pending = useRef(Promise.resolve());
  const change = useCallback(
    (patch: Partial<Preferences> | ((prev: Preferences) => Partial<Preferences>)) => {
      const prev = current.current;
      const ui = { ...prev, ...(typeof patch === 'function' ? patch(prev) : patch) };
      current.current = ui;
      setPrefs(ui);
      pending.current = pending.current
        .then(async () => {
          await invoke<void>('save_preferences', { ui });
          saved.current = ui;
        })
        .catch((e) => {
          if (current.current === ui) {
            current.current = saved.current;
            setPrefs(saved.current);
          }
          notice(String(e), true);
        });
    },
    [notice],
  );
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
    void invoke<{ ui: Partial<Preferences> | null; warning: string | null }>('preferences')
      .then(({ ui, warning }) => {
        if (disposed) return;
        if (warning) notice(warning, true);
        if (ui) {
          current.current = saved.current = {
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
          setPrefs(current.current);
        }
      })
      .catch((e) => notice(String(e), true))
      .finally(() => {
        if (!disposed) setReady(true);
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
