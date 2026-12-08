import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import {
  AlertTriangle,
  Bot,
  FolderPlus,
  Folders,
  LayoutGrid,
  Search,
  Wand2,
  X,
} from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { ActiveQueuePanel } from './components/ActiveQueuePanel';
import { AddEditModal } from './components/AddEditModal';
import { CliLaunchModal } from './components/CliLaunchModal';
import { FocusStage } from './components/FocusStage';
import { FolderModal } from './components/FolderModal';
import { FolderTile } from './components/FolderTile';
import { ScanModal } from './components/ScanModal';
import { SettingsModal } from './components/SettingsModal';
import { SpatialTile } from './components/SpatialTile';
import { TitleBar } from './components/TitleBar';
import { UpdateModal } from './components/UpdateModal';
import { useLauncherUpdates } from './hooks/useLauncherUpdates';
import type {
  AgentEntry,
  AgentFolder,
  AgentKind,
  AgentStatus,
  FolderAction,
  LauncherConfig,
  ProxyConfig,
  ProxyStatus,
  ScanCandidate,
} from './types/agent';
import { resolveNativeIcon } from './utils/agentVisuals';
import { createFolderCoordinator } from './utils/folderController';
import { createProxyController } from './utils/proxyController';
import {
  APP_THEMES,
  applyWindowTheme,
  getNextTheme,
  readStoredTheme,
  type AppTheme,
} from './utils/theme';
import { resolvePrimaryAction, resolveSecondaryAction } from './utils/windowActions';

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
  const [theme, setTheme] = useState<AppTheme>(() => readStoredTheme());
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
  const [stoppingAll, setStoppingAll] = useState(false);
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
  const [creatingFolderBusy, setCreatingFolderBusy] = useState(false);
  const [newFolderName, setNewFolderName] = useState('');
  const folderCoordinatorRef = useRef(createFolderCoordinator());
  const proxyControllerRef = useRef(createProxyController());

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

  const runFullConfigMutation = useCallback(
    async (
      fn: () => Promise<LauncherConfig>,
      options?: { authoritativeFolders?: boolean },
    ) => {
      const coordinator = folderCoordinatorRef.current;
      const token = coordinator.captureFullConfigToken();
      const cfg = await fn();
      setConfig((prev) => coordinator.mergeFullConfig(prev, cfg, token, options));
      return cfg;
    },
    [],
  );

  const refreshProxyStatus = useCallback(async () => {
    await proxyControllerRef.current.poll(
      () => invoke<ProxyStatus>('get_proxy_status'),
      setProxyStatus,
    );
  }, []);

  const loadConfig = useCallback(async () => {
    try {
      await runFullConfigMutation(
        () => invoke<LauncherConfig>('get_config'),
        { authoritativeFolders: true },
      );
      setConfigReady(true);
      void invoke<string | null>('get_config_warning')
        .then(setConfigWarning)
        .catch(() => {});
      await Promise.all([refreshStatuses(), refreshProxyStatus()]);
    } catch (e) {
      showNotice(`加载配置失败: ${String(e)}`, true);
    }
  }, [refreshStatuses, refreshProxyStatus, runFullConfigMutation, showNotice]);

  useEffect(() => {
    void loadConfig();
  }, [loadConfig]);

  useEffect(() => {
    void applyWindowTheme(theme);
  }, [theme]);

  const handleCycleTheme = useCallback(() => {
    setTheme((prev) => {
      const next = getNextTheme(prev);
      const meta = APP_THEMES.find((t) => t.id === next);
      if (meta) {
        showNotice(`已切换至「${meta.label}」主题`);
      }
      return next;
    });
  }, [showNotice]);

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
      await runFullConfigMutation(() =>
        invoke<LauncherConfig>('start_agent', {
          id: agent.id,
          workingDir: null,
        }),
      );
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
      await runFullConfigMutation(() =>
        invoke<LauncherConfig>('start_agent', {
          id: agent.id,
          workingDir: dir || null,
        }),
      );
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
      await runFullConfigMutation(() => invoke<LauncherConfig>('toggle_pin', { id: agent.id }));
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

  // Left click on icon: prioritize existing window (restore/activate), start only when stopped & no window
  const handlePrimaryIconClick = (agent: AgentEntry) => {
    const action = resolvePrimaryAction(statuses[agent.id]);
    if (action === 'restore' || action === 'activate') {
      void handleWindow(agent, true);
    } else if (action === 'start') {
      void handleStart(agent);
    } else {
      showNotice(`${agent.name} 正在后台运行（无可激活窗口）`);
    }
  };

  // Right click on icon: hide if visible, restore if hidden
  const handleSecondaryIconClick = (agent: AgentEntry) => {
    const action = resolveSecondaryAction(statuses[agent.id]);
    if (action === 'hide') {
      void handleWindow(agent, false);
    } else if (action === 'restore') {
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

  const handleStopAll = async () => {
    const targets = config.agents.filter((a) => statuses[a.id]?.running);
    if (targets.length === 0) {
      showNotice('当前没有运行中的软件');
      return;
    }
    setStoppingAll(true);
    try {
      const results = await Promise.allSettled(
        targets.map((a) => invoke('stop_agent', { id: a.id, force: false })),
      );
      const okCount = results.filter((r) => r.status === 'fulfilled').length;
      const failCount = results.length - okCount;
      if (failCount === 0) {
        showNotice(`已一键停止全部 ${okCount} 个软件`);
      } else {
        showNotice(`已停止 ${okCount} 个软件，${failCount} 个未成功关闭`, true);
      }
      setTimeout(() => void refreshStatuses(), 600);
    } finally {
      setStoppingAll(false);
    }
  };

  const handleDelete = async (agent: AgentEntry) => {
    try {
      const hadPendingFolders = folderCoordinatorRef.current.getPendingCount() > 0;
      await runFullConfigMutation(
        () => invoke<LauncherConfig>('delete_agent', { id: agent.id }),
        { authoritativeFolders: true },
      );
      showNotice(`已移除 ${agent.name}`);
      if (hadPendingFolders || folderCoordinatorRef.current.getPendingCount() > 0) {
        void folderCoordinatorRef.current
          .waitForIdle()
          .then(() =>
            runFullConfigMutation(() => invoke<LauncherConfig>('get_config'), {
              authoritativeFolders: true,
            }),
          )
          .catch(() => {});
      }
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
    await runFullConfigMutation(() => invoke<LauncherConfig>('upsert_agent', { agent }));
    showNotice(`已保存 ${agent.name}`);
    void refreshStatuses();
    void refreshProxyStatus();
  };

  // Atomic folder actions executed serially via apply_folder_action
  const runFolderAction = useCallback(
    async (
      action: FolderAction,
      successNotice?: string | ((folders: AgentFolder[]) => string),
    ): Promise<boolean> => {
      try {
        const folders = await folderCoordinatorRef.current.enqueue(
          action,
          (act) => invoke<AgentFolder[]>('apply_folder_action', { action: act }),
          (nextFolders) => setConfig((prev) => ({ ...prev, folders: nextFolders })),
        );
        if (successNotice) {
          const msg =
            typeof successNotice === 'function' ? successNotice(folders) : successNotice;
          if (msg) showNotice(msg);
        }
        return true;
      } catch (e) {
        showNotice(`文件夹操作失败: ${String(e)}`, true);
        return false;
      }
    },
    [showNotice],
  );

  const handleCreateFolder = async () => {
    const name = newFolderName.trim();
    if (!name || creatingFolderBusy) return;
    setCreatingFolderBusy(true);
    try {
      const ok = await runFolderAction({ type: 'create', name }, `已创建文件夹「${name}」`);
      if (ok) {
        setNewFolderName('');
        setCreatingFolder(false);
      }
    } finally {
      setCreatingFolderBusy(false);
    }
  };

  const handleAutoOrganizeFolders = async () => {
    await runFolderAction(
      { type: 'organize' },
      (folders) => `已按类型整理完成（共 ${folders.length} 个文件夹）`,
    );
  };

  const handleMoveToFolder = (agentId: string, targetFolderId: string | null) => {
    void runFolderAction({
      type: 'move',
      agent_id: agentId,
      folder_id: targetFolderId,
    });
  };

  const handleDropOnAgent = (draggedId: string, targetId: string) => {
    if (draggedId === targetId) return;
    const targetAgent = config.agents.find((a) => a.id === targetId);
    const folderName = targetAgent ? KIND_FOLDER_LABELS[targetAgent.kind] : '新建分组';
    void runFolderAction(
      {
        type: 'merge',
        target_id: targetId,
        dragged_id: draggedId,
        name: folderName,
      },
      `已合并创建文件夹「${folderName}」`,
    );
  };

  const handleRenameFolder = (folderId: string, nextName: string) => {
    const trimmed = nextName.trim();
    return runFolderAction(
      { type: 'rename', folder_id: folderId, name: trimmed },
      `已重命名为「${trimmed}」`,
    );
  };

  const handleDissolveFolder = (folderId: string) =>
    runFolderAction({ type: 'dissolve', folder_id: folderId }, '已解散文件夹');

  // Proxy handlers
  const handleToggleProxy = async (enable: boolean) => {
    await proxyControllerRef.current.runAction(
      () => invoke<ProxyStatus>('set_system_proxy', { enabled: enable }),
      setProxyBusy,
      (st) => {
        setProxyStatus(st);
        showNotice(enable ? `系统代理已开启 (${st.server})` : '系统代理已关闭');
        void refreshStatuses();
      },
      (e) => {
        showNotice(String(e), true);
      },
    );
  };

  const handleChangeProxyMode = async (mode: 'rule' | 'global' | 'direct') => {
    await proxyControllerRef.current.runAction(
      () => invoke<ProxyStatus>('set_proxy_mode', { mode }),
      setProxyBusy,
      (st) => {
        setProxyStatus(st);
        const label = mode === 'rule' ? '规则' : mode === 'global' ? '全局' : '直连';
        showNotice(`Clash Verge 已切换至「${label}」模式`);
      },
      (e) => {
        showNotice(String(e), true);
      },
    );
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

  const runningAgents = useMemo(
    () => sortAgents(config.agents.filter((a) => statuses[a.id]?.running)),
    [config.agents, statuses, sortAgents],
  );

  const totalRunningMemoryMb = useMemo(
    () => runningAgents.reduce((sum, a) => sum + (statuses[a.id]?.memory_mb ?? 0), 0),
    [runningAgents, statuses],
  );

  const renderTile = (agent: AgentEntry, draggable = false) => (
    <SpatialTile
      key={agent.id}
      agent={agent}
      status={statuses[agent.id]}
      icon={getIcon(agent)}
      selected={false}
      busy={Boolean(busyIds[agent.id])}
      folders={config.folders}
      draggable={draggable}
      onSelect={() => {}}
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
    <div
      className="spatial-shell relative flex h-screen flex-col overflow-hidden select-none"
      style={{ boxShadow: 'inset 0 0 0 1px var(--shell-border)' }}
    >
      {/* Integrated Frameless TitleBar */}
      <TitleBar
        version={updates.version}
        availableUpdateVersion={updates.available?.version ?? null}
        configReady={configReady}
        theme={theme}
        hideShortcut={config.hide_shortcut}
        hidingAll={hidingAll}
        proxyStatus={proxyStatus}
        proxyBusy={proxyBusy}
        onCycleTheme={handleCycleTheme}
        onOpenScan={() => setShowScan(true)}
        onOpenAdd={() => setEditingAgent(null)}
        onOpenSettings={() => setShowSettings(true)}
        onOpenUpdate={updates.openPrompt}
        onHideAll={() => void handleHideAll()}
        onToggleProxy={(enable) => void handleToggleProxy(enable)}
        onChangeProxyMode={(mode) => void handleChangeProxyMode(mode)}
        onOpenVpnApp={handleOpenVpnApp}
      />

      {/* Hero Spotlight Search */}
      <div className="relative z-10 mx-auto w-full max-w-2xl shrink-0 px-5 pt-3 pb-2">
        <div className="spatial-hero-search relative flex items-center rounded-2xl px-3.5 py-2">
          <Search
            className="mr-2.5 h-4 w-4 shrink-0"
            style={{ color: 'var(--text-subtle)' }}
          />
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
            placeholder="快速检索 Agent 名称、备注、路径或标签..."
            className="w-full bg-transparent text-sm outline-none placeholder:opacity-60"
            style={{ color: 'var(--text-primary)' }}
          />
          {search ? (
            <button
              type="button"
              onClick={() => setSearch('')}
              aria-label="清空搜索"
              className="ml-2 rounded-lg p-1 transition hover:bg-white/10"
              style={{ color: 'var(--text-muted)' }}
            >
              <X className="h-3.5 w-3.5" />
            </button>
          ) : (
            <kbd
              className="ml-2 shrink-0 rounded-md px-1.5 py-0.5 font-mono text-[10px]"
              style={{
                background: 'var(--pill-bg)',
                border: '1px solid var(--pill-border)',
                color: 'var(--text-subtle)',
              }}
            >
              Ctrl+K
            </kbd>
          )}
        </div>
      </div>

      {/* Config Warning Banner */}
      {configWarning && (
        <div className="relative z-10 mx-auto w-full max-w-[1440px] shrink-0 px-5 pb-2">
          <div
            role="alert"
            className="flex items-start gap-2.5 rounded-xl border border-amber-500/35 bg-amber-500/12 px-4 py-2.5 text-xs text-amber-500"
          >
            <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" />
            <p className="flex-1 leading-relaxed break-words">{configWarning}</p>
            <button
              type="button"
              onClick={() => setConfigWarning(null)}
              aria-label="忽略提示"
              className="rounded-lg p-1 transition hover:bg-amber-500/20"
            >
              <X className="h-3.5 w-3.5" />
            </button>
          </div>
        </div>
      )}

      {/* Asymmetric Bento Two-Column Stage (Plan A: Compact Overview + Wide Launchpad) */}
      <main className="relative z-10 mx-auto grid min-h-0 w-full max-w-[1440px] flex-1 grid-cols-1 gap-4 px-5 py-2 lg:grid-cols-12">
        {/* Left Column: Compact Running Overview Strip + Active Queue / Pinned */}
        <section className="flex min-h-0 flex-col gap-3 lg:col-span-4">
          <FocusStage
            runningCount={runningCount}
            totalMemoryMb={totalRunningMemoryMb}
            hidingAll={hidingAll}
            stoppingAll={stoppingAll}
            onHideAll={() => void handleHideAll()}
            onStopAll={() => void handleStopAll()}
          />
          <ActiveQueuePanel
            runningAgents={runningAgents}
            pinnedAgents={pinnedAgents}
            statuses={statuses}
            getIcon={getIcon}
            busyIds={busyIds}
            onPrimaryClick={handlePrimaryIconClick}
            onSecondaryClick={handleSecondaryIconClick}
            onWindow={handleWindow}
            onRestart={handleRestart}
            onStop={handleStop}
          />
        </section>

        {/* Right Column: Wide Launchpad Matrix + Win11 Folders */}
        <section className="spatial-bento flex min-h-0 flex-col rounded-[22px] p-4 lg:col-span-8">
          {/* Filter Tabs & View Controls */}
          <div className="mb-3 flex flex-wrap items-center gap-1.5">
            <div className="flex flex-wrap items-center gap-1">
              {filterTabs.map((t) => (
                <button
                  key={t.id}
                  type="button"
                  onClick={() => setTab(t.id)}
                  className={`cursor-pointer rounded-full px-2.5 py-1 text-xs font-medium transition ${
                    tab === t.id ? 'spatial-pill-active' : 'spatial-pill'
                  }`}
                >
                  {t.label}
                  {t.id === 'running' && runningCount > 0 && (
                    <span className="ml-1 font-mono text-[10px] opacity-80">{runningCount}</span>
                  )}
                </button>
              ))}
            </div>

            <div className="ml-auto flex shrink-0 items-center gap-1">
              {tab === 'all' && !search.trim() && (
                <>
                  {folderView && (
                    <>
                      <button
                        type="button"
                        onClick={() => setCreatingFolder(true)}
                        title="新建文件夹"
                        className="spatial-pill inline-flex cursor-pointer items-center gap-1 rounded-full px-2.5 py-1 text-xs transition"
                      >
                        <FolderPlus className="h-3.5 w-3.5" />
                        <span>新建</span>
                      </button>
                      {ungroupedAgents.length > 0 && (
                        <button
                          type="button"
                          onClick={() => void handleAutoOrganizeFolders()}
                          title={
                            config.folders.length === 0
                              ? '按软件类型自动创建文件夹'
                              : `将 ${ungroupedAgents.length} 个未分组软件按类型归入文件夹，不覆盖现有分组`
                          }
                          className="inline-flex cursor-pointer items-center gap-1 rounded-full border border-indigo-500/35 bg-indigo-500/15 px-2.5 py-1 text-xs font-medium text-indigo-400 transition hover:bg-indigo-500/25"
                        >
                          <Wand2 className="h-3.5 w-3.5" />
                          <span>{config.folders.length === 0 ? '按类型整理' : '整理未分组'}</span>
                        </button>
                      )}
                    </>
                  )}
                  <button
                    type="button"
                    onClick={toggleFolderView}
                    title={folderView ? '切换为紧凑平铺视图' : '切换为文件夹分组视图'}
                    className={`inline-flex cursor-pointer items-center gap-1 rounded-full px-2.5 py-1 text-xs font-medium transition ${
                      folderView ? 'spatial-pill-active' : 'spatial-pill'
                    }`}
                  >
                    {folderView ? (
                      <Folders className="h-3.5 w-3.5" />
                    ) : (
                      <LayoutGrid className="h-3.5 w-3.5" />
                    )}
                    <span>{folderView ? '文件夹' : '平铺'}</span>
                  </button>
                </>
              )}
            </div>
          </div>

          {/* Launchpad Scrollable Grid */}
          <div className="min-h-0 flex-1 overflow-y-auto pr-1">
            {filteredAgents.length === 0 ? (
              <div
                className="flex h-full min-h-[240px] flex-col items-center justify-center rounded-2xl border border-dashed py-12 text-center"
                style={{ borderColor: 'var(--divider)' }}
              >
                <Bot className="h-10 w-10 opacity-40" style={{ color: 'var(--text-subtle)' }} />
                <p className="mt-3 text-sm font-medium" style={{ color: 'var(--text-secondary)' }}>
                  当前筛选下没有软件
                </p>
                <p className="mt-1 text-xs" style={{ color: 'var(--text-subtle)' }}>
                  点击顶部“雷达扫描”自动发现，或“添加”任意本地程序
                </p>
              </div>
            ) : useFolders ? (
              <div className="space-y-4">
                {/* Win11-style Folder Grid */}
                {config.folders.length > 0 && (
                  <section aria-label="文件夹">
                    <div className="mb-2 flex items-center gap-2">
                      <h2
                        className="text-xs font-semibold tracking-wide"
                        style={{ color: 'var(--text-secondary)' }}
                      >
                        文件夹
                      </h2>
                      <span
                        className="rounded-md px-1.5 py-0.5 font-mono text-[10px]"
                        style={{ background: 'var(--pill-bg)', color: 'var(--text-muted)' }}
                      >
                        {config.folders.length}
                      </span>
                      <div className="h-px flex-1" style={{ background: 'var(--divider)' }} />
                    </div>
                    <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-2 xl:grid-cols-3">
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

                {/* Ungrouped 3D Spatial Tiles */}
                {ungroupedAgents.length > 0 && (
                  <section aria-label="全部应用">
                    {config.folders.length > 0 && (
                      <div className="mb-2 flex items-center gap-2">
                        <h2
                          className="text-xs font-semibold tracking-wide"
                          style={{ color: 'var(--text-secondary)' }}
                        >
                          未分组应用
                        </h2>
                        <span
                          className="rounded-md px-1.5 py-0.5 font-mono text-[10px]"
                          style={{ background: 'var(--pill-bg)', color: 'var(--text-muted)' }}
                        >
                          {ungroupedAgents.length}
                        </span>
                        <span
                          className="hidden text-[11px] sm:inline"
                          style={{ color: 'var(--text-subtle)' }}
                        >
                          拖拽到文件夹或另一应用上合并建组
                        </span>
                        <div className="h-px flex-1" style={{ background: 'var(--divider)' }} />
                      </div>
                    )}
                    <div className="grid grid-cols-2 gap-2.5 sm:grid-cols-3 xl:grid-cols-4">
                      {ungroupedAgents.map((a) => renderTile(a, true))}
                    </div>
                  </section>
                )}
              </div>
            ) : (
              <div className="grid grid-cols-2 gap-2.5 sm:grid-cols-3 xl:grid-cols-4">
                {filteredAgents.map((a) => renderTile(a, false))}
              </div>
            )}
          </div>
        </section>
      </main>

      {/* Compact Bottom Status & Shortcut Footer */}
      <footer
        className="relative z-10 flex h-8 shrink-0 items-center justify-between px-5 text-[11px]"
        style={{
          background: 'var(--footer-bg)',
          borderTop: '1px solid var(--divider)',
          color: 'var(--text-subtle)',
        }}
      >
        <div className="flex items-center gap-3 overflow-hidden">
          {config.toggle_shortcut && (
            <span className="truncate">
              唤起 <strong className="font-mono opacity-90">{config.toggle_shortcut}</strong>
            </span>
          )}
          {config.hide_shortcut && (
            <span className="hidden truncate sm:inline">
              隐藏全部 <strong className="font-mono opacity-90">{config.hide_shortcut}</strong>
            </span>
          )}
          <span className="hidden truncate md:inline">
            双击唤起/启动 · 悬停卡片或队列一键重启/关闭 · 右键隐藏/恢复
          </span>
        </div>

        <div className="flex shrink-0 items-center gap-2">
          <span>
            纳管 <strong style={{ color: 'var(--text-secondary)' }}>{config.agents.length}</strong>
          </span>
          <span>·</span>
          <span className="font-medium text-emerald-500">{runningCount} 运行中</span>
          {busyCount > 0 && (
            <>
              <span>·</span>
              <span className="font-medium text-amber-500">{busyCount} 忙碌</span>
            </>
          )}
        </div>
      </footer>

      {/* Toast */}
      {toast && (
        <div
          className={`fixed right-5 bottom-11 z-50 rounded-xl border px-4 py-2.5 text-xs font-medium shadow-xl backdrop-blur ${
            toast.error
              ? 'border-rose-500/40 bg-rose-950/90 text-rose-200'
              : 'theme-modal-surface border-slate-700 bg-slate-900/95 text-slate-100'
          }`}
        >
          {toast.msg}
        </div>
      )}

      {/* New Folder Dialog */}
      {creatingFolder && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4 backdrop-blur-sm"
          onClick={() => setCreatingFolder(false)}
        >
          <div
            className="theme-modal-surface animate-modal-spring w-full max-w-sm rounded-2xl border border-slate-800 bg-slate-900 p-5 shadow-2xl"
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
                disabled={!newFolderName.trim() || creatingFolderBusy}
                className="rounded-xl bg-indigo-600 px-4 py-1.5 text-xs font-medium text-white hover:bg-indigo-500 disabled:opacity-50"
              >
                {creatingFolderBusy ? '创建中...' : '创建'}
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
            await runFullConfigMutation(() =>
              invoke<LauncherConfig>('update_scan_dirs', { scanDirs: dirs }),
            );
          }}
          onScan={() => invoke<ScanCandidate[]>('scan_system')}
          onImport={async (cands) => {
            await runFullConfigMutation(() =>
              invoke<LauncherConfig>('import_candidates', { candidates: cands }),
            );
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
          currentTheme={theme}
          onChangeTheme={setTheme}
          agents={config.agents}
          updates={updates}
          onSaveSettings={async (shortcut, hideShortcut, autostart, autoCheckUpdate, proxyConfig: ProxyConfig) => {
            await invoke<LauncherConfig>('update_settings', {
              shortcut,
              hideShortcut,
              autostart,
              autoCheckUpdate,
            });
            await runFullConfigMutation(() =>
              invoke<LauncherConfig>('update_proxy_config', { proxyConfig }),
            );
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
