import { invoke } from '@tauri-apps/api/core';
import { FolderSearch, LayoutGrid, Plus, ScanSearch, Search, X } from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { WorkspaceState } from '../hooks/useWorkspace';
import type { AgentEntry, LauncherConfig } from '../types/agent';
import type { SoftwareCatalog, SoftwareGroup, SoftwareItem } from '../types/workspace';
import { keyOf, relocatePreferences, removeGroup, softwareView, withAssignment } from '../utils/workspace';
import { GroupDialog, RepairDialog, SoftwareDialog, SoftwareMenu } from './SoftwareDialogs';
import { RemovalDialog } from './RemovalDialog';
import { RecognitionDialog } from './RecognitionDialog';
import { SoftwareGrid } from './SoftwareGrid';
import { SoftwareSidebar } from './SoftwareSidebar';

interface Props extends WorkspaceState {
  searchRef: React.Ref<HTMLInputElement>;
  agents: AgentEntry[];
  getIcon: (agent: AgentEntry) => { src: string; inherited: boolean } | null;
  onStart: (a: AgentEntry, admin?: boolean) => void;
  onScan: (item: SoftwareItem) => void;
  onNotice: (message: string, error?: boolean) => void;
  onConfigUpdated: (cfg: LauncherConfig) => void;
}

type Popup =
  | { type: 'group'; group?: SoftwareGroup; item?: SoftwareItem }
  | { type: 'menu'; item: SoftwareItem; anchor: { x: number; y: number } }
  | { type: 'repair'; item: SoftwareItem; relocated?: string }
  | { type: 'edit' | 'remove'; item: SoftwareItem }
  | { type: 'options' | 'clear' };

export function WorkspaceView({
  searchRef,
  agents,
  getIcon,
  onScan,
  onStart,
  onNotice,
  onConfigUpdated,
  prefs,
  change,
}: Props) {
  const [catalog, setCatalog] = useState<SoftwareCatalog>();
  const [query, setQuery] = useState('');
  const [view, setView] = useState('all');
  const [loading, setLoading] = useState(true);
  const [popup, setPopup] = useState<Popup>();
  const sequence = useRef(0);
  const load = useCallback(
    async (scan = false) => {
      const request = ++sequence.current;
      setLoading(true);
      try {
        const next = await invoke<SoftwareCatalog>('get_software_catalog', {
          scan,
          incremental: prefs.background,
        });
        if (request === sequence.current) setCatalog(next);
      } catch (e) {
        onNotice(String(e), true);
      } finally {
        if (request === sequence.current) setLoading(false);
      }
    },
    [onNotice, prefs.background],
  );

  useEffect(() => {
    void Promise.resolve().then(() => load());
  }, [load, agents]);

  const byId = useMemo(() => new Map(agents.map((a) => [a.id, a])), [agents]);
  const { results, counts, entries, combined } = useMemo(
    () => softwareView(catalog?.items ?? [], prefs, view, query),
    [catalog, prefs, query, view],
  );
  const close = () => setPopup(undefined);
  const showAll = () => {
    setView('all');
    setQuery('');
  };
  async function add(folder: boolean) {
    try {
      await invoke('add_software', { folder, replace: null, candidate: null });
      await load();
    } catch (e) {
      onNotice(String(e), true);
    }
  }
  function open(item: SoftwareItem, admin = false) {
    if (
      item.path.startsWith('component:') ||
      item.path.toLowerCase().includes('\\package cache\\') ||
      item.name.includes('Runtime')
    ) {
      void invoke('system_uninstall').catch((e) => onNotice(String(e), true));
      return;
    }
    if (item.missing) {
      setPopup({ type: 'repair', item });
      return;
    }
    const agent = item.agentId && byId.get(item.agentId);
    if (agent) onStart(agent, admin);
    else void invoke('open_software', { id: item.id, admin }).catch((e) => onNotice(String(e), true));
  }
  async function apply(item: SoftwareItem, path: string | null, launch: boolean) {
    if (!item.isAgent) {
      const id = (popup?.type === 'repair' && popup.relocated) || await invoke<string | null>('add_software', {
        folder: false,
        replace: item.id,
        candidate: path,
      });
      if (!id) return;
      try {
        await change((prev) => relocatePreferences(prev, keyOf(item), id));
      } catch (error) {
        setPopup({ type: 'repair', item, relocated: id });
        await load();
        throw new Error('路径已修改，重试可重新保存分组。' + String(error));
      }
      close();
      if (launch) void invoke('open_software', { id }).catch((e) => onNotice(String(e), true));
      await load();
      return;
    }
    const cfg = await invoke<LauncherConfig>('confirm_agent_path', { id: item.agentId, path });
    onConfigUpdated(cfg);
    close();
    const next = cfg.agents.find((a) => a.id === item.agentId);
    if (launch && next) onStart(next);
  }
  async function move(id: string, groupId: string) {
    if (!entries.some((i) => keyOf(i) === id) || (prefs.groupByItem[id] ?? '') === groupId) return;
    const group = prefs.groups.find((g) => g.id === groupId);
    try {
      await change((prev) => ({ groupByItem: withAssignment(prev.groupByItem, id, groupId) }));
    } catch {
      return;
    }
    onNotice(group ? `已移入“${group.name}”` : '已移到未分组');
  }
  const groupName = prefs.groups.find((g) => g.id === view)?.name;
  const empty = query.trim()
    ? '没有匹配的软件'
    : view === 'hidden'
      ? '暂无已隐藏的软件'
      : groupName
        ? `“${groupName}”还没有软件，去全部软件拖入图标即可分组`
        : view === 'all'
          ? '点击“发现已装软件”或手动添加程序'
          : '这里暂无软件';

  return (
    <section className="software flex min-h-0 flex-1 flex-col gap-3 pt-1 text-xs">
      <div className="software-actions">
        <div className="spatial-hero-search flex min-w-0 flex-1 items-center gap-2 rounded-xl px-3 py-2">
          <Search className="size-4 shrink-0 text-[var(--text-subtle)]" />
          <input
            className="min-w-0 flex-1 bg-transparent text-[13px] outline-none"
            ref={searchRef}
            aria-label="搜索软件"
            placeholder="搜索软件、分组、发布者或路径"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Escape' && !e.nativeEvent.isComposing) setQuery('');
            }}
          />
          {query && (
            <button aria-label="清空搜索" onClick={() => setQuery('')}>
              <X className="size-4" />
            </button>
          )}
        </div>
        <label className="flex items-center gap-1.5">
          <input
            type="checkbox"
            checked={!!prefs.allSoftware}
            onChange={() => {
              change({ allSoftware: !prefs.allSoftware });
              showAll();
            }}
          />
          显示全部
        </label>
        <button onClick={() => void add(false)}>
          <Plus className="size-4" />
          添加程序
        </button>
        <button onClick={() => void add(true)}>
          <FolderSearch className="size-4" />
          补查目录
        </button>
        <button disabled={loading} onClick={() => void load(true)}>
          <ScanSearch className="size-4" />
          {loading ? '读取中…' : '发现已装软件'}
        </button>
      </div>
      {catalog && catalog.warnings.length > 0 && (
        <div role="status" className="max-h-14 overflow-auto text-[var(--status-busy)]">
          {catalog.warnings.join(' · ')}
        </div>
      )}
      <div className="flex min-h-0 flex-1 gap-3">
        <SoftwareSidebar
          byGroup={!!prefs.byGroup}
          all={!!prefs.allSoftware}
          onMode={(byGroup) => {
            change({ byGroup });
            showAll();
          }}
          view={view}
          onView={setView}
          counts={counts}
          groups={prefs.groups}
          onEdit={(group) => setPopup({ type: 'group', group })}
          onMove={move}
          onOptions={() => setPopup({ type: 'options' })}
        />
        <section className="spatial-bento flex min-w-0 flex-1 flex-col rounded-[20px] p-2.5 pr-1">
          {catalog && (
            <div className="flex flex-wrap items-center gap-x-3 px-3 pt-1 pb-2 text-[11px] text-[var(--text-muted)]">
              <strong className="text-[var(--text-primary)]">{results.length} 项</strong>
              {!query && view === 'all' && (
                <span>
                  已过滤 {catalog.filtered} 条 · 合并 {catalog.merged + combined} 条 · 系统组件{' '}
                  {counts.get('系统组件') ?? 0} 项
                </span>
              )}
            </div>
          )}
          {results.length > 0 ? (
            <SoftwareGrid
              key={JSON.stringify([view, query])}
              items={results}
              agents={byId}
              getIcon={getIcon}
              onOpen={open}
              onManage={(item, x, y) => setPopup({ type: 'menu', item, anchor: { x, y } })}
            />
          ) : (
            <div className="m-auto flex max-w-sm flex-col items-center gap-3 px-5 text-center text-[var(--text-muted)]">
              <LayoutGrid className="size-8 opacity-60" />
              <p className="break-all">{loading ? '正在读取软件…' : empty}</p>
              {!loading && (view !== 'all' || query) && (
                <button className="spatial-pill rounded-xl px-3 py-2" onClick={showAll}>
                  查看全部软件
                </button>
              )}
            </div>
          )}
        </section>
      </div>
      {popup?.type === 'menu' && (
        <SoftwareMenu
          item={popup.item}
          anchor={popup.anchor}
          prefs={prefs}
          change={change}
          onMove={move}
          onOpen={(next, admin) => {
            close();
            open(next, admin);
          }}
          onEdit={() => setPopup({ type: 'edit', item: popup.item })}
          onRemove={() => setPopup({ type: 'remove', item: popup.item })}
          onClose={close}
          onReveal={
            popup.item.path.startsWith('component:') ||
            popup.item.path.startsWith('shell:') ||
            byId.get(popup.item.agentId ?? '')?.launch_mode === 'command'
              ? null
              : () => {
                  close();
                  const { id, agentId } = popup.item;
                  const request = agentId
                    ? invoke('open_agent_folder', { id: agentId })
                    : invoke('open_software_folder', { id });
                  void request.catch((e) => onNotice(String(e), true));
                }
          }
          onScan={() => {
            close();
            onScan(popup.item);
          }}
          onGroup={() => setPopup({ type: 'group', item: popup.item })}
          onRepair={() => setPopup({ type: 'repair', item: popup.item })}
        />
      )}
      {popup?.type === 'group' && (
        <GroupDialog
          group={popup.group}
          item={popup.item}
          groups={prefs.groups}
          onClose={close}
          onSave={async (name) => {
            const { group, item } = popup;
            if (group) {
              await change({ groups: prefs.groups.map((g) => (g.id === group.id ? { ...g, name } : g)) });
            } else {
              const id = crypto.randomUUID();
              await change({
                groups: [...prefs.groups, { id, name }],
                groupByItem: item ? withAssignment(prefs.groupByItem, keyOf(item), id) : prefs.groupByItem,
              });
              onNotice(item ? `已移入“${name}”` : `已创建“${name}”，可拖入软件`);
            }
            close();
          }}
          onDelete={async () => {
            if (!popup.group) return;
            await change(removeGroup(prefs, popup.group.id));
            if (view === popup.group.id) showAll();
            close();
          }}
        />
      )}
      {popup?.type === 'repair' && (
        <RepairDialog
          retrySave={!!popup.relocated}
          item={popup.item}
          onClose={close}
          onApply={(path, launch) => apply(popup.item, path, launch)}
        />
      )}
      {popup?.type === 'edit' && (
        <RecognitionDialog
          item={popup.item}
          entries={entries}
          prefs={prefs}
          change={change}
          onClose={close}
        />
      )}
      {popup?.type === 'remove' && (
        <RemovalDialog
          item={popup.item}
          onClose={close}
          onConfigUpdated={onConfigUpdated}
          shared={
            catalog?.items
              .filter((i) => i.id !== popup.item.id && i.path.toLowerCase() === popup.item.path.toLowerCase())
              .map((i) => i.name) ?? []
          }
          onDone={async (listOnly) => {
            if (listOnly) await change((prev) => ({ hidden: [...new Set([...prev.hidden, keyOf(popup.item)])] }));
            else await load(true);
          }}
        />
      )}
      {popup?.type === 'clear' && (
        <SoftwareDialog title="清除人工修正？" onClose={close}>
          <p>将恢复所有隐藏项、合并和拆分、名称、分类及分组归属。保留自建分组和手动添加的程序。</p>
          <div className="software-actions">
            <button onClick={close}>取消</button>
            <button
              className="danger"
              onClick={async () => {
                try {
                  await change({ hidden: [], merged: {}, split: [], renamed: {}, categories: {}, groupByItem: {} });
                } catch {
                  close();
                  return;
                }
                showAll();
                close();
              }}
            >
              确认清除
            </button>
          </div>
        </SoftwareDialog>
      )}
      {popup?.type === 'options' && (
        <SoftwareDialog title="软件选项" onClose={close}>
          <label className="flex items-center gap-2">
            <input type="checkbox" checked={prefs.auto} onChange={() => change({ auto: !prefs.auto })} />
            自动分类
          </label>
          <p className="text-[var(--text-muted)]">保留手动分类和自建分组。</p>
          <label className="flex items-center gap-2">
            <input
              type="checkbox"
              checked={prefs.background}
              onChange={() => change({ background: !prefs.background })}
            />
            后台任务
          </label>
          <p className="text-[var(--text-muted)]">控制开始菜单增量补查和已开启的自动更新检查。</p>
          <div className="software-actions">
            <button
              onClick={async () => {
                close();
                try {
                  await change({ auto: true });
                } catch {
                  return;
                }
                showAll();
                void load(true);
              }}
            >
              恢复自动识别
            </button>
            <button className="danger" onClick={() => setPopup({ type: 'clear' })}>
              清除人工修正…
            </button>
          </div>
          <p className="text-[var(--text-muted)]">恢复自动识别会重新扫描，并保留人工修正。</p>
        </SoftwareDialog>
      )}
    </section>
  );
}
