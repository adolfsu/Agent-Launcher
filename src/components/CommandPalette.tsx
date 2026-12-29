import { invoke } from '@tauri-apps/api/core';
import { softwareView } from '../utils/workspace';
import type { Preferences, SoftwareCatalog } from '../types/workspace';
import { Search, X } from 'lucide-react';
import { useEffect, useMemo, useState } from 'react';
import type { AgentEntry } from '../types/agent';
import type { WorkspacePage } from '../types/workspace';

interface CommandPaletteProps {
  agents: AgentEntry[];
  prefs: Preferences;
  onNotice: (msg: string, error?: boolean) => void;
  onStart: (agent: AgentEntry) => void;
  onClose: () => void;
  onNavigate: (page: WorkspacePage) => void;
  onOpenScan: () => void;
  onOpenSettings: () => void;
}

type PaletteAction = { id: string; label: string; detail: string; run: () => void };

export function CommandPalette({
  agents,
  prefs,
  onNotice,
  onStart,
  onClose,
  onNavigate,
  onOpenScan,
  onOpenSettings,
}: CommandPaletteProps) {
  const [query, setQuery] = useState('');
  const [selected, setSelected] = useState(0);
  const [catalog, setCatalog] = useState<SoftwareCatalog>();
  useEffect(() => {
    void invoke<SoftwareCatalog>('get_software_catalog', { scan: false })
      .then(setCatalog)
      .catch((e) => onNotice(String(e), true));
  }, [onNotice]);
  useEffect(() => {
    document.querySelector('[data-current="true"]')?.scrollIntoView({ block: 'nearest' });
  }, [selected]);
  const actions = useMemo<PaletteAction[]>(
    () => [
      {
        id: 'agents',
        label: 'Agent 工作台',
        detail: '回到运行中的 Agent',
        run: () => onNavigate('agents'),
      },
      {
        id: 'software',
        label: '打开软件页',
        detail: '启动、分组或发现已安装的软件',
        run: () => onNavigate('software'),
      },
      { id: 'scan', label: '扫描 Agent', detail: '手动扫描并导入本机 Agent', run: onOpenScan },
      { id: 'settings', label: '打开设置', detail: '快捷键、代理与更新', run: onOpenSettings },
    ],
    [onNavigate, onOpenScan, onOpenSettings],
  );
  const results = useMemo(() => {
    const q = query.trim().toLowerCase();
    const commands = actions.filter(
      (action) => !q || `${action.label} ${action.detail}`.toLowerCase().includes(q),
    );
    const matchingAgents = agents
      .filter(
        (agent) =>
          !q || `${agent.name} ${agent.description} ${agent.executable_path}`.toLowerCase().includes(q),
      )
      .slice(0, 8)
      .map((agent) => ({
        id: `agent-${agent.id}`,
        label: `启动 ${agent.name}`,
        detail: agent.executable_path,
        run: () => onStart(agent),
      }));
    const apps = softwareView(catalog?.items ?? [], prefs, 'all', query)
      .results.filter(
        (i) =>
          !i.isAgent &&
          !i.missing &&
          !i.path.startsWith('component:') &&
          [i.name, i.publisher, i.path, i.args].join(' ').toLowerCase().includes(q),
      )
      .slice(0, 16)
      .map((i) => ({
        id: i.id,
        label: i.name,
        detail: i.path + ' ' + i.args,
        run: () => void invoke('open_software', { id: i.id }).catch((e) => onNotice(String(e), true)),
      }));
    return [commands, matchingAgents, apps].flatMap((group, index) =>
      group.map((item, i) => ({
        ...item,
        heading: i === 0 ? ['操作', 'Agent', '软件'][index] : '',
      })),
    );
  }, [actions, agents, onStart, query, catalog, prefs, onNotice]);
  useEffect(() => {
    const handle = (event: KeyboardEvent) => {
      if (event.isComposing || event.keyCode === 229) return;
      if (event.key === 'Escape') {
        event.preventDefault();
        onClose();
      }
      if (event.key === 'ArrowDown') {
        event.preventDefault();
        setSelected((value) => Math.min(value + 1, Math.max(0, results.length - 1)));
      }
      if (event.key === 'ArrowUp') {
        event.preventDefault();
        setSelected((value) => Math.max(0, value - 1));
      }
      if (event.key === 'Enter' && results[selected]) {
        event.preventDefault();
        results[selected].run();
        onClose();
      }
    };
    window.addEventListener('keydown', handle);
    return () => window.removeEventListener('keydown', handle);
  }, [onClose, results, selected]);
  return (
    <div
      className="fixed inset-0 z-[60] flex items-start justify-center bg-black/60 p-5 pt-[13vh] backdrop-blur-sm"
      onClick={onClose}
    >
      <div
        className="theme-modal-surface w-full max-w-xl overflow-hidden rounded-2xl border border-slate-700 bg-slate-950 shadow-2xl"
        onClick={(event) => event.stopPropagation()}
      >
        <div className="flex items-center gap-2 border-b px-4 py-3" style={{ borderColor: 'var(--divider)' }}>
          <Search className="h-4 w-4" style={{ color: 'var(--text-subtle)' }} />
          <input
            autoFocus
            value={query}
            onChange={(event) => {
              setQuery(event.target.value);
              setSelected(0);
            }}
            placeholder="搜索 Agent、软件或命令"
            className="w-full bg-transparent text-sm outline-none"
            style={{ color: 'var(--text-primary)' }}
          />
          <button type="button" onClick={onClose} aria-label="关闭命令面板">
            <X className="h-4 w-4" style={{ color: 'var(--text-subtle)' }} />
          </button>
        </div>
        <div className="max-h-[55vh] overflow-y-auto p-2">
          {results.map((result, index) => (
            <div key={result.id}>
              {result.heading && <h4 className="px-3 py-2 text-xs opacity-60">{result.heading}</h4>}
              <button
                data-current={index === selected}
                type="button"
                onClick={() => {
                  result.run();
                  onClose();
                }}
                className={`flex w-full items-center justify-between gap-3 rounded-xl px-3 py-2.5 text-left ${selected === index ? 'bg-indigo-500/20' : 'hover:bg-white/5'}`}
              >
                <span className="min-w-0">
                  <span className="block truncate text-sm" style={{ color: 'var(--text-primary)' }}>
                    {result.label}
                  </span>
                  <span className="mt-0.5 block truncate text-[11px]" style={{ color: 'var(--text-subtle)' }}>
                    {result.detail}
                  </span>
                </span>
                <kbd
                  className="shrink-0 rounded border px-1.5 py-0.5 text-[10px]"
                  style={{ borderColor: 'var(--divider)', color: 'var(--text-subtle)' }}
                >
                  {index < 9 ? index + 1 : ''}
                </kbd>
              </button>
            </div>
          ))}
          {results.length === 0 && (
            <p className="p-8 text-center text-xs" style={{ color: 'var(--text-subtle)' }}>
              没有匹配命令
            </p>
          )}
        </div>
        <div
          className="border-t px-4 py-2 text-[10px]"
          style={{ borderColor: 'var(--divider)', color: 'var(--text-subtle)' }}
        >
          ↑↓ 选择 · Enter 执行 · Esc 关闭
        </div>
      </div>
    </div>
  );
}
