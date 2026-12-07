import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { AlertTriangle, Bot, EyeOff, Layers, LayoutGrid, Plus, Radar, Search, Settings, Sparkles, X } from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { AddEditModal } from './components/AddEditModal';
import { AgentCard } from './components/AgentCard';
import { CliLaunchModal } from './components/CliLaunchModal';
import { ScanModal } from './components/ScanModal';
import { SettingsModal } from './components/SettingsModal';
import { UpdateModal } from './components/UpdateModal';
import { useLauncherUpdates } from './hooks/useLauncherUpdates';
import type { AgentEntry, AgentStatus, LauncherConfig, ScanCandidate } from './types/agent';
import { GROUP_ORDER, resolveNativeIcon } from './utils/agentVisuals';

type FilterTab = 'all' | 'running' | 'pinned' | 'desktop' | 'cli' | 'service' | 'router';

const filterTabs: { id: FilterTab; label: string }[] = [
  { id: 'all', label: '全部' },
  { id: 'running', label: '运行中' },
  { id: 'pinned', label: '已置顶' },
  { id: 'desktop', label: '桌面端' },
  { id: 'cli', label: 'CLI' },
  { id: 'service', label: '服务' },
  { id: 'router', label: '中转 / 路由' },
];

export function App() {
  const [config, setConfig] = useState<LauncherConfig>({
    auto_check_update: true, skipped_version: null,
    agents: [],
    scan_dirs: [],
    recent_dirs: [],
    toggle_shortcut: 'Alt+Shift+A',
    hide_shortcut: 'Ctrl+Alt+H',
  });
  const [statuses, setStatuses] = useState<Record<string, AgentStatus>>({});
  const [icons, setIcons] = useState<Record<string, string>>({});
  const [search, setSearch] = useState('');
  const [tab, setTab] = useState<FilterTab>('all');
  const [groupedView, setGroupedView] = useState<boolean>(() => {
    try {
      return localStorage.getItem('agent-launcher.grouped-view') !== 'false';
    } catch {
      return true;
    }
  });
  const searchInputRef = useRef<HTMLInputElement>(null);
  const [busyIds, setBusyIds] = useState<Record<string, boolean>>({});
  const [hidingAll, setHidingAll] = useState(false);
  const [toast, setToast] = useState<{ msg: string; error?: boolean } | null>(null);

  const [showScan, setShowScan] = useState(false);
  const [showSettings, setShowSettings] = useState(false);
  const [configReady, setConfigReady] = useState(false);
  const [configWarning, setConfigWarning] = useState<string | null>(null);
  const updates = useLauncherUpdates(config, configReady, setConfig);
  const [editingAgent, setEditingAgent] = useState<AgentEntry | null | undefined>(undefined);
  const [cliTarget, setCliTarget] = useState<AgentEntry | null>(null);

  const showNotice = useCallback((msg: string, error = false) => {
    setToast({ msg, error });
    setTimeout(() => {
      setToast((prev) => (prev?.msg === msg ? null : prev));
    }, 3000);
  }, []);

  const refreshStatuses = useCallback(async () => {
    try {
      const list = await invoke<AgentStatus[]>('get_statuses');
      const map: Record<string, AgentStatus> = {};
      list.forEach((s) => {
        map[s.id] = s;
      });
      setStatuses(map);
    } catch {
      // Ignore transient polling errors
    }
  }, []);

  const loadConfig = useCallback(async () => {
    try {
      const cfg = await invoke<LauncherConfig>('get_config');
      setConfig(cfg);
      setConfigReady(true);
      void invoke<string | null>('get_config_warning')
        .then(setConfigWarning)
        .catch(() => {});
      await refreshStatuses();
    } catch (e) {
      showNotice(`加载配置失败: ${String(e)}`, true);
    }
  }, [refreshStatuses, showNotice]);

  useEffect(() => {
    void loadConfig();
  }, [loadConfig]);

  const agentIconSignature = useMemo(
    () => config.agents.map((a) => `${a.id}:${a.executable_path}:${a.launch_mode}`).join('|'),
    [config.agents],
  );

  useEffect(() => {
    if (!configReady) return;
    let cancelled = false;
    void invoke<Record<string, string>>('get_agent_icons')
      .then((map) => {
        if (!cancelled) setIcons(map);
      })
      .catch(() => {
        // Ignore icon extraction failures and fall back to built-in SVG / monogram
      });
    return () => {
      cancelled = true;
    };
  }, [configReady, agentIconSignature]);

  useEffect(() => {
    const unlisten = listen<string>('window-action-error', ({ payload }) => showNotice(payload, true));
    return () => { void unlisten.then((remove) => remove()).catch(() => {}); };
  }, [showNotice]);

  useEffect(() => {
    const timer = setInterval(() => {
      void refreshStatuses();
    }, 2000);
    return () => clearInterval(timer);
  }, [refreshStatuses]);

  const anyModalOpen =
    showScan || showSettings || editingAgent !== undefined || cliTarget !== null || (updates.promptOpen && Boolean(updates.available));

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (anyModalOpen) return;
      const target = e.target as HTMLElement | null;
      const inEditable =
        target instanceof HTMLInputElement ||
        target instanceof HTMLTextAreaElement ||
        target?.isContentEditable;

      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        searchInputRef.current?.focus();
        searchInputRef.current?.select();
      } else if (!inEditable && e.key === '/' && !e.ctrlKey && !e.metaKey && !e.altKey) {
        e.preventDefault();
        searchInputRef.current?.focus();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [anyModalOpen]);

  const toggleGroupedView = () => {
    setGroupedView((prev) => {
      const next = !prev;
      try {
        localStorage.setItem('agent-launcher.grouped-view', String(next));
      } catch {
        // ignore storage errors
      }
      return next;
    });
  };

  const setAgentBusy = (id: string, val: boolean) => {
    setBusyIds((prev) => ({ ...prev, [id]: val }));
  };

  const handleStart = async (agent: AgentEntry) => {
    if (agent.launch_mode === 'cli_terminal') {
      setCliTarget(agent);
      return;
    }
    setAgentBusy(agent.id, true);
    try {
      const cfg = await invoke<LauncherConfig>('start_agent', {
        id: agent.id,
        workingDir: null,
      });
      setConfig(cfg);
      showNotice(`已启动 ${agent.name}`);
      setTimeout(() => void refreshStatuses(), 600);
    } catch (e) {
      showNotice(String(e), true);
    } finally {
      setAgentBusy(agent.id, false);
    }
  };

  const handleCliLaunch = async (agent: AgentEntry, dir: string) => {
    setAgentBusy(agent.id, true);
    try {
      const cfg = await invoke<LauncherConfig>('start_agent', {
        id: agent.id,
        workingDir: dir || null,
      });
      setConfig(cfg);
      showNotice(`已在终端启动 ${agent.name}`);
      setTimeout(() => void refreshStatuses(), 600);
    } finally {
      setAgentBusy(agent.id, false);
    }
  };

  const handleStop = async (agent: AgentEntry, force: boolean) => {
    setAgentBusy(agent.id, true);
    try {
      await invoke('stop_agent', { id: agent.id, force });
      showNotice(force ? `已强制结束 ${agent.name}` : `已关闭 ${agent.name}`);
      setTimeout(() => void refreshStatuses(), 500);
    } catch (e) {
      showNotice(String(e), true);
    } finally {
      setAgentBusy(agent.id, false);
    }
  };

  const handleRestart = async (agent: AgentEntry) => {
    setAgentBusy(agent.id, true);
    try {
      await invoke('restart_agent', {
        id: agent.id,
        workingDir: agent.working_dir,
      });
      showNotice(`已重启 ${agent.name}`);
      setTimeout(() => void refreshStatuses(), 800);
    } catch (e) {
      showNotice(String(e), true);
    } finally {
      setAgentBusy(agent.id, false);
    }
  };

  const handleTogglePin = async (agent: AgentEntry) => {
    try {
      const cfg = await invoke<LauncherConfig>('toggle_pin', { id: agent.id });
      setConfig(cfg);
    } catch (e) {
      showNotice(String(e), true);
    }
  };

  const handleWindow = async (agent: AgentEntry, show: boolean) => {
    setAgentBusy(agent.id, true);
    try {
      await invoke('set_agent_window', { id: agent.id, show });
    } catch (e) {
      showNotice(String(e), true);
    } finally {
      await refreshStatuses();
      setAgentBusy(agent.id, false);
    }
  };

  const handleHideAll = async () => {
    setHidingAll(true);
    try {
      const count = await invoke<number>('hide_all_windows');
      showNotice(count ? `已隐藏 ${count} 个窗口` : '没有需要隐藏的窗口');
    } catch (e) {
      showNotice(String(e), true);
    } finally {
      await refreshStatuses();
      setHidingAll(false);
    }
  };

  const handleDelete = async (agent: AgentEntry) => {
    try {
      const cfg = await invoke<LauncherConfig>('delete_agent', { id: agent.id });
      setConfig(cfg);
      showNotice(`已移除 ${agent.name}`);
    } catch (e) {
      showNotice(String(e), true);
    }
  };

  const handleOpenFolder = async (agent: AgentEntry) => {
    try {
      await invoke('open_agent_folder', { id: agent.id });
    } catch (e) {
      showNotice(String(e), true);
    }
  };

  const handleSaveAgent = async (agent: AgentEntry) => {
    const cfg = await invoke<LauncherConfig>('upsert_agent', { agent });
    setConfig(cfg);
    showNotice(`已保存 ${agent.name}`);
    void refreshStatuses();
  };

  const filteredAgents = useMemo(() => {
    const q = search.trim().toLowerCase();
    return [...config.agents]
      .filter((a) => {
        const isRunning = statuses[a.id]?.running ?? false;
        if (tab === 'running' && !isRunning) return false;
        if (tab === 'pinned' && !a.pinned) return false;
        if (tab === 'desktop' && a.kind !== 'desktop') return false;
        if (tab === 'cli' && a.kind !== 'cli') return false;
        if (tab === 'service' && a.kind !== 'service') return false;
        if (tab === 'router' && a.kind !== 'router') return false;

        if (!q) return true;
        return (
          a.name.toLowerCase().includes(q) ||
          a.description.toLowerCase().includes(q) ||
          a.executable_path.toLowerCase().includes(q) ||
          a.tags.some((t) => t.toLowerCase().includes(q))
        );
      })
      .sort((a, b) => {
        if (a.pinned !== b.pinned) return a.pinned ? -1 : 1;
        const ra = statuses[a.id]?.running ?? false;
        const rb = statuses[b.id]?.running ?? false;
        if (ra !== rb) return ra ? -1 : 1;
        return a.name.localeCompare(b.name, 'zh-CN');
      });
  }, [config.agents, statuses, search, tab]);

  const useSections = tab === 'all' && !search.trim() && groupedView;

  const groupedSections = useMemo(() => {
    if (!useSections) return [];
    return GROUP_ORDER.map((group) => {
      const items = filteredAgents.filter((a) =>
        group.key === 'pinned' ? a.pinned : !a.pinned && a.kind === group.key,
      );
      return { ...group, items };
    }).filter((section) => section.items.length > 0);
  }, [filteredAgents, useSections]);

  const runningCount = useMemo(
    () => config.agents.filter((a) => statuses[a.id]?.running).length,
    [config.agents, statuses],
  );

  const renderAgentCard = (agent: AgentEntry) => (
    <AgentCard
      key={agent.id}
      agent={agent}
      status={statuses[agent.id]}
      icon={resolveNativeIcon(agent, config.agents, icons)}
      busy={Boolean(busyIds[agent.id])}
      onStart={handleStart}
      onStop={handleStop}
      onRestart={handleRestart}
      onWindow={handleWindow}
      onTogglePin={handleTogglePin}
      onEdit={(a) => setEditingAgent(a)}
      onDelete={handleDelete}
      onOpenFolder={handleOpenFolder}
    />
  );

  return (
    <div className="flex h-screen flex-col bg-slate-950 text-slate-100">
      {/* Top Bar */}
      <header className="border-b border-slate-800/80 bg-slate-950/90 px-6 py-4 backdrop-blur">
        <div className="mx-auto flex max-w-6xl flex-wrap items-center justify-between gap-4">
          <div className="flex items-center gap-3">
            <div className="flex h-10 w-10 items-center justify-center rounded-2xl bg-indigo-600/20 text-indigo-400 ring-1 ring-indigo-500/30">
              <Bot className="h-5 w-5" />
            </div>
            <div>
              <div className="flex items-center gap-2">
                <h1 className="text-lg font-bold tracking-tight text-slate-100">Agent 启动器</h1>
                {updates.version && (
                  <span className="rounded-md border border-slate-800 bg-slate-900 px-1.5 py-0.5 font-mono text-[11px] font-medium text-slate-400">
                    v{updates.version}
                  </span>
                )}
              </div>
              <p className="text-xs text-slate-400">
                已纳管 <span className="font-medium text-slate-200">{config.agents.length}</span> 个
                软件 ·{' '}
                <span className="font-medium text-emerald-400">{runningCount}</span> 个运行中
                {config.toggle_shortcut && (
                  <>
                    {' '}
                    · 快捷键{' '}
                    <span className="rounded bg-slate-800/90 px-1.5 py-0.5 font-mono text-[10px] text-slate-300">
                      {config.toggle_shortcut}
                    </span>
                  </>
                )}
              </p>
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-2.5">
            <div className="relative">
              <Search className="pointer-events-none absolute top-1/2 left-3 h-4 w-4 -translate-y-1/2 text-slate-500" />
              <input
                ref={searchInputRef}
                value={search}
                onChange={(e) => setSearch(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Escape' && search) {
                    e.preventDefault();
                    setSearch('');
                  }
                }}
                placeholder="搜索名称、备注或标签..."
                className="w-60 rounded-xl border border-slate-800 bg-slate-900 py-2 pr-14 pl-9 text-xs text-slate-100 outline-none transition focus:border-indigo-500"
              />
              {!search && (
                <kbd className="pointer-events-none absolute top-1/2 right-2.5 -translate-y-1/2 rounded border border-slate-700/80 bg-slate-800/80 px-1.5 py-0.5 font-mono text-[10px] text-slate-400">
                  Ctrl+K
                </kbd>
              )}
            </div>

            <button
              onClick={() => setShowScan(true)}
              className="inline-flex items-center gap-1.5 rounded-xl border border-slate-700 bg-slate-900 px-3.5 py-2 text-xs font-medium text-slate-200 transition hover:border-indigo-500/50 hover:bg-slate-800"
            >
              <Radar className="h-4 w-4 text-indigo-400" />
              扫描本机
            </button>

            <button
              onClick={() => setEditingAgent(null)}
              className="inline-flex items-center gap-1.5 rounded-xl bg-indigo-600 px-3.5 py-2 text-xs font-medium text-white transition hover:bg-indigo-500"
            >
              <Plus className="h-4 w-4" />
              手动添加
            </button>

            {updates.available && (
              <button
                type="button"
                onClick={updates.openPrompt}
                title={`点击查看 v${updates.available.version} 更新详情`}
                className="inline-flex items-center gap-1.5 rounded-xl border border-indigo-500/40 bg-indigo-500/15 px-3 py-2 text-xs font-medium text-indigo-200 transition hover:border-indigo-400/60 hover:bg-indigo-500/25"
              >
                <Sparkles className="h-3.5 w-3.5 text-indigo-300" />
                新版 v{updates.available.version}
              </button>
            )}

            <button
              onClick={() => setShowSettings(true)}
              disabled={!configReady}
              title="设置与更新"
              aria-label="设置与更新"
              className="inline-flex items-center gap-1.5 rounded-xl border border-slate-800 bg-slate-900 p-2 text-slate-300 transition hover:border-slate-700 hover:bg-slate-800 hover:text-slate-100 disabled:opacity-50"
            >
              <Settings className="h-4 w-4" />
            </button>
          </div>
        </div>

        {/* Filter Tabs */}
        <div className="mx-auto mt-4 flex max-w-6xl items-center gap-1.5 overflow-x-auto">
          {filterTabs.map((t) => (
            <button
              key={t.id}
              onClick={() => setTab(t.id)}
              className={`rounded-lg px-3 py-1.5 text-xs font-medium transition ${
                tab === t.id
                  ? 'bg-indigo-600/20 text-indigo-300 ring-1 ring-indigo-500/35'
                  : 'text-slate-400 hover:bg-slate-900 hover:text-slate-200'
              }`}
            >
              {t.label}
            </button>
          ))}
          <div className="ml-auto flex shrink-0 items-center gap-1">
            {tab === 'all' && (
              <button
                type="button"
                onClick={toggleGroupedView}
                title={groupedView ? '切换为平铺视图' : '按类型分组展示'}
                className={`inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1.5 text-xs transition ${
                  groupedView
                    ? 'bg-slate-800/90 text-indigo-300 hover:bg-slate-800'
                    : 'text-slate-400 hover:bg-slate-800 hover:text-slate-200'
                }`}
              >
                {groupedView ? <Layers className="h-3.5 w-3.5" /> : <LayoutGrid className="h-3.5 w-3.5" />}
                {groupedView ? '已分组' : '平铺'}
              </button>
            )}
            <button type="button" onClick={handleHideAll} disabled={hidingAll}
              title={config.hide_shortcut ? `隐藏全部窗口 (${config.hide_shortcut})` : '隐藏全部窗口'}
              className="inline-flex shrink-0 items-center gap-1.5 rounded-lg px-2.5 py-1.5 text-xs text-slate-300 hover:bg-slate-800 disabled:opacity-50">
              <EyeOff className="h-3.5 w-3.5" />隐藏全部
            </button>
          </div>
        </div>
      </header>

      {/* Main Content */}
      <main className="flex-1 overflow-y-auto px-6 py-5">
        <div className="mx-auto max-w-6xl">
          {configWarning && (
            <div
              role="alert"
              className="mb-4 flex items-start gap-2.5 rounded-xl border border-amber-500/35 bg-amber-500/10 px-4 py-3 text-xs text-amber-200"
            >
              <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0 text-amber-400" />
              <p className="flex-1 leading-relaxed break-words">{configWarning}</p>
              <button
                type="button"
                onClick={() => setConfigWarning(null)}
                aria-label="忽略提示"
                className="rounded-lg p-1 text-amber-300/80 transition hover:bg-amber-500/20 hover:text-amber-100"
              >
                <X className="h-3.5 w-3.5" />
              </button>
            </div>
          )}
          {filteredAgents.length === 0 ? (
            <div className="flex flex-col items-center justify-center rounded-2xl border border-dashed border-slate-800 py-20 text-center">
              <Bot className="h-10 w-10 text-slate-600" />
              <p className="mt-3 text-sm font-medium text-slate-300">当前筛选下没有软件</p>
              <p className="mt-1 text-xs text-slate-500">
                点击右上角“扫描本机”自动发现，或“手动添加”任意本地程序
              </p>
            </div>
          ) : useSections ? (
            <div className="space-y-6">
              {groupedSections.map((section) => (
                <section key={section.key} aria-label={section.label}>
                  <div className="mb-3 flex items-center gap-2">
                    <h2 className="text-xs font-semibold tracking-wide text-slate-300">
                      {section.label}
                    </h2>
                    <span className="rounded-md bg-slate-800/90 px-1.5 py-0.5 font-mono text-[10px] text-slate-400">
                      {section.items.length}
                    </span>
                    <div className="h-px flex-1 bg-slate-800/70" />
                  </div>
                  <div className="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-3">
                    {section.items.map(renderAgentCard)}
                  </div>
                </section>
              ))}
            </div>
          ) : (
            <div className="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-3">
              {filteredAgents.map(renderAgentCard)}
            </div>
          )}
        </div>
      </main>

      {/* Toast */}
      {toast && (
        <div
          className={`fixed right-5 bottom-5 z-50 rounded-xl border px-4 py-2.5 text-xs font-medium shadow-xl backdrop-blur ${
            toast.error
              ? 'border-rose-500/40 bg-rose-950/90 text-rose-200'
              : 'border-slate-700 bg-slate-900/95 text-slate-100'
          }`}
        >
          {toast.msg}
        </div>
      )}

      {/* Modals */}
      {showScan && (
        <ScanModal
          scanDirs={config.scan_dirs}
          onUpdateScanDirs={async (dirs) => {
            const cfg = await invoke<LauncherConfig>('update_scan_dirs', { scanDirs: dirs });
            setConfig(cfg);
          }}
          onScan={() => invoke<ScanCandidate[]>('scan_system')}
          onImport={async (cands) => {
            const cfg = await invoke<LauncherConfig>('import_candidates', { candidates: cands });
            setConfig(cfg);
            showNotice(`成功导入 ${cands.length} 个 Agent`);
            void refreshStatuses();
          }}
          onClose={() => setShowScan(false)}
        />
      )}

      {editingAgent !== undefined && (
        <AddEditModal
          initial={editingAgent}
          onClose={() => setEditingAgent(undefined)}
          onSave={handleSaveAgent}
        />
      )}

      {cliTarget && (
        <CliLaunchModal
          agent={cliTarget}
          recentDirs={config.recent_dirs}
          onLaunch={(dir) => handleCliLaunch(cliTarget, dir)}
          onClose={() => setCliTarget(null)}
        />
      )}

      {showSettings && (
        <SettingsModal
          currentShortcut={config.toggle_shortcut}
          currentHideShortcut={config.hide_shortcut}
          currentAutoCheck={config.auto_check_update}
          updates={updates}
          onSaveSettings={async (shortcut, hideShortcut, autostart, autoCheckUpdate) => {
            const cfg = await invoke<LauncherConfig>('update_settings', { shortcut, hideShortcut, autostart, autoCheckUpdate });
            setConfig(cfg);
            showNotice('已保存启动器设置');
          }}
          onClose={() => setShowSettings(false)}
        />
      )}

      {updates.promptOpen && updates.available && (
        <UpdateModal
          update={updates.available}
          fallbackNotice={updates.fallbackNotice}
          busy={updates.busy}
          progress={updates.progress}
          error={updates.error}
          onInstall={() => void updates.install()}
          onSkip={() => void updates.skip()}
          onDismiss={updates.dismissPrompt}
        />
      )}
    </div>
  );
}

export default App;
