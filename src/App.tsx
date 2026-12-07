import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import {
  AlertTriangle,
  Bot,
  EyeOff,
  FolderPlus,
  Folders,
  LayoutGrid,
  Plus,
  Radar,
  Search,
  Settings,
  Sparkles,
  Wand2,
  X,
} from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { AddEditModal } from './components/AddEditModal';
import { AgentTile } from './components/AgentTile';
import { CliLaunchModal } from './components/CliLaunchModal';
import { DockBar } from './components/DockBar';
import { FolderModal } from './components/FolderModal';
import { FolderTile } from './components/FolderTile';
import { ProxyPill } from './components/ProxyPill';
import { ScanModal } from './components/ScanModal';
import { SettingsModal } from './components/SettingsModal';
import { UpdateModal } from './components/UpdateModal';
import { useLauncherUpdates } from './hooks/useLauncherUpdates';
import type {
  AgentEntry,
  AgentFolder,
  AgentKind,
  AgentStatus,
  LauncherConfig,
  ProxyConfig,
  ProxyStatus,
  ScanCandidate,
} from './types/agent';
import { GROUP_ORDER, resolveNativeIcon } from './utils/agentVisuals';

type FilterTab = 'all' | 'running' | 'desktop' | 'cli' | 'service' | 'router' | 'vpn';

const filterTabs: { id: FilterTab; label: string }[] = [
  { id: 'all', label: '全部' },
  { id: 'running', label: '运行中' },
  { id: 'desktop', label: '桌面端' },
  { id: 'cli', label: 'CLI' },
  { id: 'service', label: '服务' },
  { id: 'router', label: '中转 / 路由' },
  { id: 'vpn', label: 'VPN / 代理' },
];

const KIND_FOLDER_LABELS: Record<AgentKind, string> = {
  desktop: '桌面端应用',
  cli: 'CLI 命令行',
  router: '中转 / 路由',
  service: '本地服务',
  vpn: 'VPN / 代理',
  custom: '自定义软件',
};

export function App() {
  const [config, setConfig] = useState<LauncherConfig>({
    auto_check_update: true,
    skipped_version: null,
    agents: [],
    scan_dirs: [],
    recent_dirs: [],
    toggle_shortcut: 'Alt+Shift+A',
    hide_shortcut: 'Ctrl+Alt+H',
    folders: [],
    proxy_config: {
      vpn_agent_id: null,
      proxy_server: '127.0.0.1:7897',
      mihomo_api_url: null,
      mihomo_secret: null,
    },
  });
  const [statuses, setStatuses] = useState<Record<string, AgentStatus>>({});
  const [proxyStatus, setProxyStatus] = useState<ProxyStatus | null>(null);
  const [proxyBusy, setProxyBusy] = useState(false);
  const [icons, setIcons] = useState<Record<string, string>>({});
  const [search, setSearch] = useState('');
  const [tab, setTab] = useState<FilterTab>('all');
  const [folderView, setFolderView] = useState<boolean>(() => {
    try {
      return localStorage.getItem('agent-launcher.folder-view') !== 'false';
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
  const [openFolderId, setOpenFolderId] = useState<string | null>(null);
  const [creatingFolder, setCreatingFolder] = useState(false);
  const [newFolderName, setNewFolderName] = useState('');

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

  const refreshProxyStatus = useCallback(async () => {
    try {
      const st = await invoke<ProxyStatus>('get_proxy_status');
      setProxyStatus(st);
    } catch {
      // Ignore transient proxy polling errors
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
      await Promise.all([refreshStatuses(), refreshProxyStatus()]);
    } catch (e) {
      showNotice(`加载配置失败: ${String(e)}`, true);
    }
  }, [refreshStatuses, refreshProxyStatus, showNotice]);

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
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [configReady, agentIconSignature]);

  useEffect(() => {
    const unlisten = listen<string>('window-action-error', ({ payload }) => showNotice(payload, true));
    return () => {
      void unlisten.then((remove) => remove()).catch(() => {});
    };
  }, [showNotice]);

  useEffect(() => {
    const timer = setInterval(() => {
      void refreshStatuses();
    }, 2000);
    return () => clearInterval(timer);
  }, [refreshStatuses]);

  useEffect(() => {
    const timer = setInterval(() => {
      void refreshProxyStatus();
    }, 5000);
    return () => clearInterval(timer);
  }, [refreshProxyStatus]);

  const anyModalOpen =
    showScan ||
    showSettings ||
    editingAgent !== undefined ||
    cliTarget !== null ||
    openFolderId !== null ||
    creatingFolder ||
    (updates.promptOpen && Boolean(updates.available));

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

  const toggleFolderView = () => {
    setFolderView((prev) => {
      const next = !prev;
      try {
        localStorage.setItem('agent-launcher.folder-view', String(next));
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

  // Left click on icon: start if stopped, otherwise activate & bring to front
  const handlePrimaryIconClick = (agent: AgentEntry) => {
    const st = statuses[agent.id];
    const running = st?.running ?? false;
    const windowState = st?.window_state ?? 'none';
    if (!running) {
      void handleStart(agent);
    } else if (windowState !== 'none') {
      void handleWindow(agent, true);
    } else {
      showNotice(`${agent.name} 正在后台运行（无可激活窗口）`);
    }
  };

  // Right click on icon: hide if visible, restore if hidden
  const handleSecondaryIconClick = (agent: AgentEntry) => {
    const st = statuses[agent.id];
    const windowState = st?.window_state ?? 'none';
    if (windowState === 'visible') {
      void handleWindow(agent, false);
    } else if (windowState === 'hidden') {
      void handleWindow(agent, true);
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
    void refreshProxyStatus();
  };

  // Folder persistence helpers
  const persistFolders = async (nextFolders: AgentFolder[], notice?: string) => {
    try {
      const cfg = await invoke<LauncherConfig>('save_folders', { folders: nextFolders });
      setConfig(cfg);
      if (notice) showNotice(notice);
    } catch (e) {
      showNotice(`保存文件夹失败: ${String(e)}`, true);
    }
  };

  const handleCreateFolder = async () => {
    const name = newFolderName.trim();
    if (!name) return;
    const next: AgentFolder[] = [
      ...config.folders,
      { id: '', name, agent_ids: [] },
    ];
    await persistFolders(next, `已创建文件夹「${name}」`);
    setNewFolderName('');
    setCreatingFolder(false);
  };

  const handleAutoOrganizeFolders = async () => {
    const buckets = new Map<AgentKind, string[]>();
    for (const a of config.agents) {
      const list = buckets.get(a.kind) ?? [];
      list.push(a.id);
      buckets.set(a.kind, list);
    }
    const next: AgentFolder[] = [];
    for (const g of GROUP_ORDER) {
      if (g.key === 'pinned') continue;
      const ids = buckets.get(g.key);
      if (ids && ids.length > 0) {
        next.push({ id: '', name: KIND_FOLDER_LABELS[g.key], agent_ids: ids });
      }
    }
    if (next.length === 0) return;
    await persistFolders(next, `已按类型整理为 ${next.length} 个文件夹`);
  };

  const handleMoveToFolder = (agentId: string, targetFolderId: string | null) => {
    const next = config.folders.map((f) => {
      const filtered = f.agent_ids.filter((id) => id !== agentId);
      if (f.id === targetFolderId) {
        return { ...f, agent_ids: [...filtered, agentId] };
      }
      return { ...f, agent_ids: filtered };
    });
    void persistFolders(next);
  };

  const handleDropOnAgent = (draggedId: string, targetId: string) => {
    if (draggedId === targetId) return;
    const targetAgent = config.agents.find((a) => a.id === targetId);
    const folderName = targetAgent ? KIND_FOLDER_LABELS[targetAgent.kind] : '新建分组';
    const cleaned = config.folders.map((f) => ({
      ...f,
      agent_ids: f.agent_ids.filter((id) => id !== draggedId && id !== targetId),
    }));
    const next: AgentFolder[] = [
      ...cleaned,
      { id: '', name: folderName, agent_ids: [targetId, draggedId] },
    ];
    void persistFolders(next, `已合并创建文件夹「${folderName}」`);
  };

  const handleRenameFolder = (folderId: string, nextName: string) => {
    const next = config.folders.map((f) => (f.id === folderId ? { ...f, name: nextName } : f));
    void persistFolders(next, `已重命名为「${nextName}」`);
  };

  const handleDissolveFolder = (folderId: string) => {
    const next = config.folders.filter((f) => f.id !== folderId);
    void persistFolders(next, '已解散文件夹');
  };

  // Proxy handlers
  const handleToggleProxy = async (enable: boolean) => {
    setProxyBusy(true);
    try {
      const st = await invoke<ProxyStatus>('set_system_proxy', { enabled: enable });
      setProxyStatus(st);
      showNotice(enable ? `系统代理已开启 (${st.server})` : '系统代理已关闭');
      void refreshStatuses();
    } catch (e) {
      showNotice(String(e), true);
    } finally {
      setProxyBusy(false);
    }
  };

  const handleChangeProxyMode = async (mode: 'rule' | 'global' | 'direct') => {
    setProxyBusy(true);
    try {
      const st = await invoke<ProxyStatus>('set_proxy_mode', { mode });
      setProxyStatus(st);
      const label = mode === 'rule' ? '规则' : mode === 'global' ? '全局' : '直连';
      showNotice(`Clash Verge 已切换至「${label}」模式`);
    } catch (e) {
      showNotice(String(e), true);
    } finally {
      setProxyBusy(false);
    }
  };

  const handleOpenVpnApp = () => {
    if (!proxyStatus?.vpn_agent_id) return;
    const vpnAgent = config.agents.find((a) => a.id === proxyStatus.vpn_agent_id);
    if (vpnAgent) {
      handlePrimaryIconClick(vpnAgent);
    }
  };

  const sortAgents = useCallback(
    (list: AgentEntry[]) =>
      [...list].sort((a, b) => {
        const ra = statuses[a.id]?.running ?? false;
        const rb = statuses[b.id]?.running ?? false;
        if (ra !== rb) return ra ? -1 : 1;
        const ba = ra && statuses[a.id]?.activity === 'busy';
        const bb = rb && statuses[b.id]?.activity === 'busy';
        if (ba !== bb) return ba ? -1 : 1;
        return a.name.localeCompare(b.name, 'zh-CN');
      }),
    [statuses],
  );

  const pinnedAgents = useMemo(
    () => sortAgents(config.agents.filter((a) => a.pinned)),
    [config.agents, sortAgents],
  );

  const filteredAgents = useMemo(() => {
    const q = search.trim().toLowerCase();
    const list = config.agents.filter((a) => {
      const isRunning = statuses[a.id]?.running ?? false;
      if (tab === 'running' && !isRunning) return false;
      if (tab === 'desktop' && a.kind !== 'desktop') return false;
      if (tab === 'cli' && a.kind !== 'cli') return false;
      if (tab === 'service' && a.kind !== 'service') return false;
      if (tab === 'router' && a.kind !== 'router') return false;
      if (tab === 'vpn' && a.kind !== 'vpn') return false;

      if (!q) return true;
      return (
        a.name.toLowerCase().includes(q) ||
        a.description.toLowerCase().includes(q) ||
        a.executable_path.toLowerCase().includes(q) ||
        a.tags.some((t) => t.toLowerCase().includes(q))
      );
    });
    return sortAgents(list);
  }, [config.agents, statuses, search, tab, sortAgents]);

  const useFolders = tab === 'all' && !search.trim() && folderView;

  const agentMap = useMemo(() => {
    const map = new Map<string, AgentEntry>();
    config.agents.forEach((a) => map.set(a.id, a));
    return map;
  }, [config.agents]);

  const groupedAgentIds = useMemo(() => {
    const set = new Set<string>();
    config.folders.forEach((f) => f.agent_ids.forEach((id) => set.add(id)));
    return set;
  }, [config.folders]);

  const ungroupedAgents = useMemo(
    () => sortAgents(config.agents.filter((a) => !groupedAgentIds.has(a.id))),
    [config.agents, groupedAgentIds, sortAgents],
  );

  const runningCount = useMemo(
    () => config.agents.filter((a) => statuses[a.id]?.running).length,
    [config.agents, statuses],
  );

  const busyCount = useMemo(
    () =>
      config.agents.filter(
        (a) => statuses[a.id]?.running && statuses[a.id]?.activity === 'busy',
      ).length,
    [config.agents, statuses],
  );

  const getIcon = useCallback(
    (agent: AgentEntry) => resolveNativeIcon(agent, config.agents, icons),
    [config.agents, icons],
  );

  const activeFolder = useMemo(
    () => (openFolderId ? config.folders.find((f) => f.id === openFolderId) ?? null : null),
    [config.folders, openFolderId],
  );

  const renderTile = (agent: AgentEntry, draggable = false) => (
    <AgentTile
      key={agent.id}
      agent={agent}
      status={statuses[agent.id]}
      icon={getIcon(agent)}
      busy={Boolean(busyIds[agent.id])}
      folders={config.folders}
      draggable={draggable}
      onDropOnAgent={draggable ? handleDropOnAgent : undefined}
      onPrimaryClick={handlePrimaryIconClick}
      onSecondaryClick={handleSecondaryIconClick}
      onStart={handleStart}
      onStop={handleStop}
      onRestart={handleRestart}
      onWindow={handleWindow}
      onTogglePin={handleTogglePin}
      onEdit={(a) => setEditingAgent(a)}
      onDelete={handleDelete}
      onOpenFolder={handleOpenFolder}
      onMoveToFolder={handleMoveToFolder}
    />
  );

  return (
    <div className="flex h-screen bg-slate-950 text-slate-100">
      {/* Slim Left Icon Rail */}
      <aside className="flex w-13 shrink-0 flex-col items-center justify-between border-r border-slate-800/80 bg-slate-950 py-3.5">
        <div className="flex flex-col items-center gap-3">
          <div
            title={`Agent 启动器${updates.version ? ` v${updates.version}` : ''}`}
            className="flex h-9 w-9 items-center justify-center rounded-xl bg-indigo-600/20 text-indigo-400 ring-1 ring-indigo-500/35"
          >
            <Bot className="h-5 w-5" />
          </div>

          <div className="h-px w-6 bg-slate-800" />

          <button
            type="button"
            onClick={() => {
              setTab('all');
              setSearch('');
            }}
            title="启动台"
            className="flex h-9 w-9 items-center justify-center rounded-xl bg-indigo-600/20 text-indigo-300 ring-1 ring-indigo-500/35 transition hover:bg-indigo-600/30"
          >
            <LayoutGrid className="h-4.5 w-4.5" />
          </button>

          <button
            type="button"
            onClick={() => setShowScan(true)}
            title="扫描本机软件"
            className="flex h-9 w-9 items-center justify-center rounded-xl text-slate-400 transition hover:bg-slate-900 hover:text-indigo-300"
          >
            <Radar className="h-4.5 w-4.5" />
          </button>

          <button
            type="button"
            onClick={() => setEditingAgent(null)}
            title="手动添加软件"
            className="flex h-9 w-9 items-center justify-center rounded-xl text-slate-400 transition hover:bg-slate-900 hover:text-indigo-300"
          >
            <Plus className="h-4.5 w-4.5" />
          </button>
        </div>

        <div className="flex flex-col items-center gap-2">
          {updates.available && (
            <button
              type="button"
              onClick={updates.openPrompt}
              title={`发现新版 v${updates.available.version}`}
              className="flex h-9 w-9 items-center justify-center rounded-xl bg-indigo-500/20 text-indigo-300 ring-1 ring-indigo-500/40 transition hover:bg-indigo-500/30"
            >
              <Sparkles className="h-4 w-4" />
            </button>
          )}
          <button
            type="button"
            onClick={() => setShowSettings(true)}
            disabled={!configReady}
            title="设置、代理与更新"
            aria-label="设置、代理与更新"
            className="flex h-9 w-9 items-center justify-center rounded-xl text-slate-400 transition hover:bg-slate-900 hover:text-slate-100 disabled:opacity-50"
          >
            <Settings className="h-4.5 w-4.5" />
          </button>
        </div>
      </aside>

      {/* Right Main Column */}
      <div className="flex min-w-0 flex-1 flex-col">
        {/* Compact Header */}
        <header className="border-b border-slate-800/80 bg-slate-950/90 px-5 py-3 backdrop-blur">
          <div className="mx-auto flex max-w-6xl flex-wrap items-center justify-between gap-3">
            <div className="flex items-center gap-3">
              <div>
                <div className="flex items-center gap-2">
                  <h1 className="text-base font-bold tracking-tight text-slate-100">Agent 启动器</h1>
                  {updates.version && (
                    <span className="rounded-md border border-slate-800 bg-slate-900 px-1.5 py-0.5 font-mono text-[10px] font-medium text-slate-400">
                      v{updates.version}
                    </span>
                  )}
                </div>
                <p className="text-[11px] text-slate-400">
                  纳管 <span className="font-medium text-slate-200">{config.agents.length}</span> ·{' '}
                  <span className="font-medium text-emerald-400">{runningCount}</span> 运行中
                  {busyCount > 0 && (
                    <>
                      {' '}
                      · <span className="font-medium text-amber-300">{busyCount} 忙碌</span>
                    </>
                  )}
                  <span className="hidden sm:inline text-slate-500"> · 左键启动/激活，右键隐藏</span>
                </p>
              </div>
            </div>

            <div className="flex flex-wrap items-center gap-2">
              <div className="relative">
                <Search className="pointer-events-none absolute top-1/2 left-2.5 h-3.5 w-3.5 -translate-y-1/2 text-slate-500" />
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
                  className="w-52 rounded-xl border border-slate-800 bg-slate-900 py-1.5 pr-12 pl-8 text-xs text-slate-100 outline-none transition focus:border-indigo-500"
                />
                {!search && (
                  <kbd className="pointer-events-none absolute top-1/2 right-2 -translate-y-1/2 rounded border border-slate-700/80 bg-slate-800/80 px-1.5 py-0.5 font-mono text-[10px] text-slate-400">
                    Ctrl+K
                  </kbd>
                )}
              </div>

              <ProxyPill
                status={proxyStatus}
                busy={proxyBusy}
                onToggle={(enable) => void handleToggleProxy(enable)}
                onChangeMode={(mode) => void handleChangeProxyMode(mode)}
                onOpenVpnApp={handleOpenVpnApp}
                onOpenSettings={() => setShowSettings(true)}
              />

              <button
                type="button"
                onClick={handleHideAll}
                disabled={hidingAll}
                title={
                  config.hide_shortcut
                    ? `隐藏全部窗口 (${config.hide_shortcut})`
                    : '隐藏全部窗口'
                }
                className="inline-flex shrink-0 items-center gap-1.5 rounded-xl border border-slate-800 bg-slate-900 px-2.5 py-2 text-xs text-slate-300 transition hover:border-slate-700 hover:bg-slate-800 disabled:opacity-50"
              >
                <EyeOff className="h-3.5 w-3.5" />
                隐藏全部
              </button>
            </div>
          </div>

          {/* Filter Tabs + View Controls */}
          <div className="mx-auto mt-3 flex max-w-6xl items-center gap-1 overflow-x-auto">
            {filterTabs.map((t) => (
              <button
                key={t.id}
                type="button"
                onClick={() => setTab(t.id)}
                className={`shrink-0 rounded-lg px-2.5 py-1 text-xs font-medium transition ${
                  tab === t.id
                    ? 'bg-indigo-600/20 text-indigo-300 ring-1 ring-indigo-500/35'
                    : 'text-slate-400 hover:bg-slate-900 hover:text-slate-200'
                }`}
              >
                {t.label}
              </button>
            ))}

            <div className="ml-auto flex shrink-0 items-center gap-1">
              {tab === 'all' && !search.trim() && (
                <>
                  {folderView && (
                    <>
                      <button
                        type="button"
                        onClick={() => setCreatingFolder(true)}
                        title="新建文件夹"
                        className="inline-flex items-center gap-1 rounded-lg px-2 py-1 text-xs text-slate-400 transition hover:bg-slate-800 hover:text-slate-200"
                      >
                        <FolderPlus className="h-3.5 w-3.5" />
                        新建
                      </button>
                      {config.folders.length === 0 && config.agents.length > 0 && (
                        <button
                          type="button"
                          onClick={() => void handleAutoOrganizeFolders()}
                          title="按软件类型自动创建文件夹"
                          className="inline-flex items-center gap-1 rounded-lg bg-indigo-500/15 px-2 py-1 text-xs text-indigo-300 transition hover:bg-indigo-500/25"
                        >
                          <Wand2 className="h-3.5 w-3.5" />
                          按类型整理
                        </button>
                      )}
                    </>
                  )}
                  <button
                    type="button"
                    onClick={toggleFolderView}
                    title={folderView ? '切换为紧凑平铺视图' : '切换为文件夹分组视图'}
                    className={`inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-xs transition ${
                      folderView
                        ? 'bg-slate-800/90 text-indigo-300 hover:bg-slate-800'
                        : 'text-slate-400 hover:bg-slate-800 hover:text-slate-200'
                    }`}
                  >
                    {folderView ? (
                      <Folders className="h-3.5 w-3.5" />
                    ) : (
                      <LayoutGrid className="h-3.5 w-3.5" />
                    )}
                    {folderView ? '文件夹' : '平铺'}
                  </button>
                </>
              )}
            </div>
          </div>
        </header>

        {/* Pinned Quick Dock Bar */}
        <DockBar
          agents={pinnedAgents}
          statuses={statuses}
          getIcon={getIcon}
          busyIds={busyIds}
          onPrimaryClick={handlePrimaryIconClick}
          onSecondaryClick={handleSecondaryIconClick}
        />

        {/* Main Content */}
        <main className="flex-1 overflow-y-auto px-5 py-4">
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
              <div className="flex flex-col items-center justify-center rounded-2xl border border-dashed border-slate-800 py-16 text-center">
                <Bot className="h-10 w-10 text-slate-600" />
                <p className="mt-3 text-sm font-medium text-slate-300">当前筛选下没有软件</p>
                <p className="mt-1 text-xs text-slate-500">
                  点击左侧“扫描本机”自动发现，或“手动添加”任意本地程序
                </p>
              </div>
            ) : useFolders ? (
              <div className="space-y-5">
                {/* Win11-style Folder Grid */}
                {config.folders.length > 0 && (
                  <section aria-label="文件夹">
                    <div className="mb-2.5 flex items-center gap-2">
                      <h2 className="text-xs font-semibold tracking-wide text-slate-300">
                        文件夹
                      </h2>
                      <span className="rounded-md bg-slate-800/90 px-1.5 py-0.5 font-mono text-[10px] text-slate-400">
                        {config.folders.length}
                      </span>
                      <div className="h-px flex-1 bg-slate-800/70" />
                    </div>
                    <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4">
                      {config.folders.map((folder) => {
                        const members = folder.agent_ids
                          .map((id) => agentMap.get(id))
                          .filter((a): a is AgentEntry => Boolean(a));
                        return (
                          <FolderTile
                            key={folder.id}
                            folder={folder}
                            agents={members}
                            statuses={statuses}
                            getIcon={getIcon}
                            onOpen={(f) => setOpenFolderId(f.id)}
                            onDropAgent={(agentId, folderId) =>
                              handleMoveToFolder(agentId, folderId)
                            }
                          />
                        );
                      })}
                    </div>
                  </section>
                )}

                {/* Ungrouped Compact Tiles */}
                {ungroupedAgents.length > 0 && (
                  <section aria-label="全部应用">
                    {config.folders.length > 0 && (
                      <div className="mb-2.5 flex items-center gap-2">
                        <h2 className="text-xs font-semibold tracking-wide text-slate-300">
                          未分组应用
                        </h2>
                        <span className="rounded-md bg-slate-800/90 px-1.5 py-0.5 font-mono text-[10px] text-slate-400">
                          {ungroupedAgents.length}
                        </span>
                        <span className="text-[11px] text-slate-500">
                          （可拖拽到文件夹或拖到另一应用上合并建组）
                        </span>
                        <div className="h-px flex-1 bg-slate-800/70" />
                      </div>
                    )}
                    <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4">
                      {ungroupedAgents.map((a) => renderTile(a, true))}
                    </div>
                  </section>
                )}
              </div>
            ) : (
              <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4">
                {filteredAgents.map((a) => renderTile(a, false))}
              </div>
            )}
          </div>
        </main>
      </div>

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

      {/* New Folder Dialog */}
      {creatingFolder && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/65 p-4 backdrop-blur-sm"
          onClick={() => setCreatingFolder(false)}
        >
          <div
            className="w-full max-w-sm rounded-2xl border border-slate-800 bg-slate-900 p-5 shadow-2xl"
            onClick={(e) => e.stopPropagation()}
          >
            <h3 className="text-sm font-semibold text-slate-100">新建文件夹</h3>
            <input
              autoFocus
              value={newFolderName}
              onChange={(e) => setNewFolderName(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') void handleCreateFolder();
                if (e.key === 'Escape') setCreatingFolder(false);
              }}
              placeholder="例如：编程 Agent / 代理工具"
              className="mt-3 w-full rounded-xl border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-slate-100 outline-none focus:border-indigo-500"
            />
            <div className="mt-4 flex justify-end gap-2">
              <button
                type="button"
                onClick={() => setCreatingFolder(false)}
                className="rounded-xl border border-slate-700 px-3.5 py-1.5 text-xs text-slate-300 hover:bg-slate-800"
              >
                取消
              </button>
              <button
                type="button"
                onClick={() => void handleCreateFolder()}
                disabled={!newFolderName.trim()}
                className="rounded-xl bg-indigo-600 px-4 py-1.5 text-xs font-medium text-white hover:bg-indigo-500 disabled:opacity-50"
              >
                创建
              </button>
            </div>
          </div>
        </div>
      )}

      {/* Expanded Folder Popover */}
      {activeFolder && (
        <FolderModal
          folder={activeFolder}
          folderAgents={sortAgents(
            activeFolder.agent_ids
              .map((id) => agentMap.get(id))
              .filter((a): a is AgentEntry => Boolean(a)),
          )}
          ungroupedAgents={ungroupedAgents}
          allFolders={config.folders}
          statuses={statuses}
          getIcon={getIcon}
          busyIds={busyIds}
          onClose={() => setOpenFolderId(null)}
          onRename={handleRenameFolder}
          onDissolve={handleDissolveFolder}
          onMoveToFolder={handleMoveToFolder}
          onPrimaryClick={handlePrimaryIconClick}
          onSecondaryClick={handleSecondaryIconClick}
          onStart={handleStart}
          onStop={handleStop}
          onRestart={handleRestart}
          onWindow={handleWindow}
          onTogglePin={handleTogglePin}
          onEdit={(a) => setEditingAgent(a)}
          onDelete={handleDelete}
          onOpenFolder={handleOpenFolder}
        />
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
            showNotice(`成功导入 ${cands.length} 个软件`);
            void refreshStatuses();
            void refreshProxyStatus();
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
          currentProxyConfig={config.proxy_config}
          agents={config.agents}
          updates={updates}
          onSaveSettings={async (shortcut, hideShortcut, autostart, autoCheckUpdate, proxyConfig: ProxyConfig) => {
            await invoke<LauncherConfig>('update_settings', {
              shortcut,
              hideShortcut,
              autostart,
              autoCheckUpdate,
            });
            const cfg = await invoke<LauncherConfig>('update_proxy_config', { proxyConfig });
            setConfig(cfg);
            showNotice('已保存启动器与代理设置');
            void refreshProxyStatus();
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
