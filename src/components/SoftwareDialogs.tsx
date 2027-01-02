import { Eye, EyeOff, FolderOpen, FolderPlus, MapPin, ScanSearch, ShieldCheck, Trash2, X } from 'lucide-react';
import { useLayoutEffect, useRef, useState, type ReactNode } from 'react';
import type { WorkspaceState } from '../hooks/useWorkspace';
import type { SoftwareGroup, SoftwareItem } from '../types/workspace';
import { categories, keyOf, splitEntries, withAssignment } from '../utils/workspace';

interface DialogProps {
  title: string;
  onClose: () => void;
  children: ReactNode;
  anchor?: { x: number; y: number };
  wide?: boolean;
  busy?: boolean;
}

export function SoftwareDialog({ title, onClose, children, anchor, wide, busy }: DialogProps) {
  const ref = useRef<HTMLDialogElement>(null);
  useLayoutEffect(() => {
    const dialog = ref.current!;
    dialog.showModal();
    const input = dialog.querySelector<HTMLInputElement>('input[type="text"]');
    input?.focus();
    input?.select();
    if (anchor) {
      dialog.style.left = Math.max(8, Math.min(anchor.x, window.innerWidth - dialog.offsetWidth - 12)) + 'px';
      dialog.style.top =
        Math.max(8, Math.min(anchor.y, window.innerHeight - dialog.offsetHeight - 12)) + 'px';
    }
    return () => dialog.close();
  }, [anchor]);

  return (
    <dialog
      ref={ref}
      aria-label={title}
      className={`software-dialog ${anchor ? 'context w-72' : wide ? 'm-auto w-[660px]' : 'm-auto w-80'}`}
      onCancel={(e) => {
        e.preventDefault();
        if (!busy) onClose();
      }}
      onClick={(e) => {
        if (!busy && e.target === e.currentTarget) onClose();
      }}
    >
      <section className={`space-y-3 ${anchor ? 'p-3.5' : 'p-5'}`}>
        <header className="flex items-center justify-between gap-2">
          <h2 className="truncate text-sm font-semibold" title={title}>
            {title}
          </h2>
          <button
            disabled={busy}
            aria-label="关闭"
            onClick={onClose}
            className="shrink-0 rounded-lg p-1 hover:bg-[var(--tile-bg-hover)]"
          >
            <X className="size-4" />
          </button>
        </header>
        {children}
      </section>
    </dialog>
  );
}

export function GroupDialog({
  group,
  item,
  groups,
  onClose,
  onSave,
  onDelete,
}: {
  group?: SoftwareGroup;
  item?: SoftwareItem;
  groups: SoftwareGroup[];
  onClose: () => void;
  onSave: (name: string) => Promise<void>;
  onDelete: () => Promise<void>;
}) {
  const [name, setName] = useState(group?.name ?? '');
  const [error, setError] = useState('');
  const [saving, setSaving] = useState(false);
  async function submit(action: () => Promise<void>) {
    if (saving) return;
    setSaving(true);
    try {
      await action();
    } catch (e) {
      setError(String(e));
    } finally {
      setSaving(false);
    }
  }
  const [removing, setRemoving] = useState(false);
  const trimmed = name.trim();
  const duplicate = groups.some((g) => g.id !== group?.id && g.name.toLowerCase() === trimmed.toLowerCase());
  return (
    <SoftwareDialog title={removing ? '删除分组' : group ? '重命名分组' : '新建分组'} onClose={onClose} busy={saving}>
      {error && <p role="alert">{error}</p>}
      {removing ? (
        <>
          <p className="break-all text-[var(--text-muted)]">
            删除“{group?.name}”后，组内软件将回到“未分组”，不会卸载任何程序。
          </p>
          <div className="software-actions justify-end">
            <button onClick={onClose}>取消</button>
            <button className="danger" disabled={saving} onClick={() => void submit(onDelete)}>
              确认删除
            </button>
          </div>
        </>
      ) : (
        <form
          className="space-y-3"
          onSubmit={(event) => {
            event.preventDefault();
            if (trimmed && !duplicate) void submit(() => onSave(trimmed));
          }}
        >
          {item && <p className="truncate">将“{item.name}”移入新分组</p>}
          <input
            type="text"
            className="w-full"
            maxLength={32}
            value={name}
            aria-label="分组名称"
            onChange={(e) => setName(e.target.value)}
            placeholder="输入分组名称"
          />
          {duplicate && (
            <p role="alert" className="text-[var(--status-busy)]">
              已有同名分组
            </p>
          )}
          <div className="software-actions justify-end">
            {group && (
              <button className="danger mr-auto" type="button" onClick={() => setRemoving(true)}>
                <Trash2 className="size-3.5" />
                删除分组
              </button>
            )}
            <button type="button" onClick={onClose}>
              取消
            </button>
            <button type="submit" className="primary" disabled={saving || !trimmed || duplicate}>
              {group ? '保存' : '创建'}
            </button>
          </div>
        </form>
      )}
    </SoftwareDialog>
  );
}

export function SoftwareMenu({
  item,
  anchor,
  prefs,
  change,
  onClose,
  onGroup,
  onMove,
  onScan,
  onReveal,
  onRepair,
  onRemove,
  onEdit,
  onOpen,
}: Pick<WorkspaceState, 'prefs' | 'change'> & {
  item: SoftwareItem;
  anchor: { x: number; y: number };
  onClose: () => void;
  onGroup: () => void;
  onMove: (id: string, groupId: string) => void;
  onScan: () => void;
  onReveal: (() => void) | null;
  onRepair: () => void;
  onRemove: () => void;
  onEdit: () => void;
  onOpen: (i: SoftwareItem, admin?: boolean) => void;
}) {
  const key = keyOf(item);
  const hidden = prefs.hidden.includes(key);
  return (
    <SoftwareDialog title={item.name} onClose={onClose} anchor={anchor}>
      <div className="space-y-1 text-[11px] text-[var(--text-muted)]">
        <div>{[item.publisher, item.version, item.source].filter(Boolean).join(' · ')}</div>
        {!!item.oldVersions?.length && (
          <details>
            <summary>版本目录记录 · {item.oldVersions.length} 处</summary>
            <p className="break-all select-text">{item.oldVersions.join(' · ')}</p>
          </details>
        )}
        <p className="max-h-16 select-text overflow-auto break-all">
          {item.path} {item.args}
        </p>
      </div>
      {(item.modes?.length ?? 0) > 1 && (
        <div className="space-y-1">
          <p className="text-[var(--text-muted)]">打开方式</p>
          {item.modes!.map((m) => (
            <button className="software-mode" key={m.id} title={m.path} onClick={() => onOpen(m)}>
              {m.family?.endsWith(':cli') ? '命令行 · ' : m.family ? '桌面版 · ' : ''}
              {m.name}
              {m.missing ? ' · 修复路径' : ''}
            </button>
          ))}
        </div>
      )}
      <div className="flex items-center gap-2">
        <label htmlFor="software-group">分组</label>
        <select
          className="min-w-0 flex-1"
          id="software-group"
          value={prefs.groupByItem[key] ?? ''}
          onChange={(e) => {
            onMove(key, e.target.value);
            onClose();
          }}
        >
          <option value="">未分组</option>
          {prefs.groups.map((g) => (
            <option key={g.id} value={g.id}>
              {g.name}
            </option>
          ))}
        </select>
        <button
          className="rounded-lg p-1.5 hover:bg-[var(--tile-bg-hover)]"
          title="新建分组并移入"
          aria-label="新建分组并移入"
          onClick={onGroup}
        >
          <FolderPlus className="size-4" />
        </button>
      </div>
      {
        <label className="flex items-center gap-2">
          分类
          <select
            className="min-w-0 flex-1"
            value={prefs.categories[key] ?? ''}
            onChange={(e) => {
              change({ categories: withAssignment(prefs.categories, key, e.target.value) });
              onClose();
            }}
          >
            <option value="">{prefs.auto ? item.category : '其他'} · 默认</option>
            {categories.map((c) => (
              <option key={c}>{c}</option>
            ))}
          </select>
        </label>
      }
      <div className="software-actions border-t border-[var(--divider)] pt-3">
        {!item.missing && !item.component && !item.path.startsWith('shell:') && (
          <button onClick={() => onOpen(item, true)}>
            <ShieldCheck className="size-3.5" />
            以管理员身份启动
          </button>
        )}
        <button
          onClick={onReveal ?? undefined}
          disabled={!onReveal}
          title={onReveal ? '在资源管理器中定位程序' : '商店应用或自定义命令没有固定的程序位置'}
        >
          <FolderOpen className="size-3.5" />
          打开所在位置
        </button>
        {!item.path.startsWith('shell:') && !item.path.startsWith('component:') && (
          <button onClick={onRepair}>
            <MapPin className="size-3.5" />
            {item.missing ? '修复路径' : '改址'}
          </button>
        )}
        {
          <button
            onClick={() => {
              change({
                hidden: hidden ? prefs.hidden.filter((id) => id !== key) : [...prefs.hidden, key],
              });
              onClose();
            }}
          >
            {hidden ? <Eye className="size-3.5" /> : <EyeOff className="size-3.5" />}
            {hidden ? '恢复' : '隐藏'}
          </button>
        }
        <button onClick={onEdit}>{item.duplicate ? '可能重复 · 手动合并' : '改名 / 合并'}</button>
        {(item.modes?.length ?? 0) > 1 && (
          <button
            onClick={() => {
              change(splitEntries(prefs, item));
              onClose();
            }}
          >
            拆分图标
          </button>
        )}
        {item.recognized && (
          <button onClick={onScan}>
            <ScanSearch className="size-3.5" />
            可加入 Agent
          </button>
        )}
      </div>
      <button className="software-remove" onClick={onRemove}>
        <Trash2 className="size-3.5" />
        卸载软件
      </button>
    </SoftwareDialog>
  );
}

export function RepairDialog({
  item,
  retrySave,
  onClose,
  onApply,
}: {
  item: SoftwareItem;
  onClose: () => void;
  onApply: (path: string | null, launch: boolean) => Promise<void>;
  retrySave: boolean;
}) {
  const [candidate, setCandidate] = useState('');
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState('');
  async function apply(path: string | null, launch: boolean) {
    setSaving(true);
    setError('');
    try {
      await onApply(path, launch);
    } catch (e) {
      setError(String(e));
    } finally {
      setSaving(false);
    }
  }
  return (
    <SoftwareDialog title={`${item.name} · 确认改址`} onClose={onClose} wide busy={saving}>
      <div className="space-y-1 break-all">
        <span className="text-[var(--text-muted)]">原路径 · {item.source}</span>
        <p>{item.path}</p>
        <p>启动参数将保留 {item.args || '（空）'}</p>
      </div>
      {!retrySave && item.candidatePaths.length > 0 && (
        <label className="block space-y-1 break-all">
          <span>本机候选</span>
          <select value={candidate} className="block w-full" onChange={(e) => setCandidate(e.target.value)}>
            <option value="">选择候选或手选程序</option>
            {item.candidatePaths.map((p) => (
              <option key={p}>{p}</option>
            ))}
          </select>
          {candidate}
        </label>
      )}
      {error && (
        <p role="alert" className="text-[var(--status-busy)]">
          {error}
        </p>
      )}
      <fieldset className="software-actions justify-end" disabled={saving}>
        {!retrySave && item.candidatePaths.length > 0 && (
          <>
            <button disabled={!candidate} onClick={() => void apply(candidate, false)}>
              仅改址
            </button>
            <button disabled={!candidate} onClick={() => void apply(candidate, true)}>
              确认改址并打开
            </button>
          </>
        )}
        {!retrySave && <button onClick={() => void apply(null, false)}>手选程序</button>}
        {retrySave ? (
          <button onClick={() => void apply(null, false)}>重试保存分组</button>
        ) : (
          <button onClick={() => void apply(null, true)}>手选并打开</button>
        )}
        <button onClick={onClose}>取消</button>
      </fieldset>
    </SoftwareDialog>
  );
}
