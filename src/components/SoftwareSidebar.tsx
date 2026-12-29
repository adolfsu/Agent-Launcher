import {
  Bot,
  Boxes,
  BriefcaseBusiness,
  CodeXml,
  Ellipsis,
  EyeOff,
  Folder,
  FolderPlus,
  Gamepad2,
  LayoutGrid,
  Music,
  Settings2,
  Shapes,
  Wrench,
  MessagesSquare,
  Globe,
  ShoppingBag,
  Cloud,
  Layers,
  CircleAlert,
  type LucideIcon,
} from 'lucide-react';
import { useState } from 'react';
import type { SoftwareGroup } from '../types/workspace';
import { categories } from '../utils/workspace';

interface SidebarProps {
  byGroup: boolean;
  all: boolean;
  onMode: (group: boolean) => void;
  groups: SoftwareGroup[];
  view: string;
  counts: Map<string, number>;
  onView: (id: string) => void;
  onEdit: (group?: SoftwareGroup) => void;
  onMove: (id: string, groupId: string) => void;
  onOptions: () => void;
}

const symbols = [
  Gamepad2,
  CodeXml,
  BriefcaseBusiness,
  Music,
  Wrench,
  MessagesSquare,
  Globe,
  ShoppingBag,
  Cloud,
  Shapes,
];

export function SoftwareSidebar({
  byGroup,
  all,
  onMode,
  groups,
  view,
  counts,
  onView,
  onEdit,
  onMove,
  onOptions,
}: SidebarProps) {
  const [target, setTarget] = useState('');
  const row = (id: string, name: string, Icon: LucideIcon, group?: SoftwareGroup) => {
    const canDrop = group || id === 'ungrouped';
    return (
      <div
        key={id}
        className="software-row group relative"
        data-target={target === id}
        onContextMenu={
          group
            ? (e) => {
                e.preventDefault();
                onEdit(group);
              }
            : undefined
        }
        onDragOver={(e) => {
          if (!canDrop || !e.dataTransfer.types.includes('application/x-launcher-software')) return;
          e.preventDefault();
          e.dataTransfer.dropEffect = 'move';
          setTarget(id);
        }}
        onDragLeave={(e) => {
          if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setTarget('');
        }}
        onDrop={(e) => {
          setTarget('');
          if (!canDrop) return;
          e.preventDefault();
          const itemId = e.dataTransfer.getData('application/x-launcher-software');
          if (itemId) onMove(itemId, group?.id ?? '');
        }}
      >
        <button
          className="flex w-full items-center gap-2.5 rounded-xl px-3 py-2 text-left"
          aria-pressed={view === id}
          title={name}
          onClick={() => onView(id)}
        >
          <Icon className="size-4 shrink-0" strokeWidth={1.8} />
          <span className="min-w-0 flex-1 truncate">{name}</span>
          <span
            className={`text-[11px] tabular-nums opacity-75 ${group ? 'group-hover:invisible group-focus-within:invisible' : ''}`}
          >
            {counts.get(id) ?? 0}
          </span>
        </button>
        {group && (
          <button
            aria-label={`管理分组 ${name}`}
            title="重命名或删除分组"
            className="absolute top-1/2 right-1.5 grid size-6 -translate-y-1/2 place-items-center rounded-lg opacity-0 group-hover:opacity-100 group-focus-within:opacity-100 hover:bg-[var(--tile-bg-hover)]"
            onClick={() => onEdit(group)}
          >
            <Ellipsis className="size-4" />
          </button>
        )}
      </div>
    );
  };

  return (
    <aside className="spatial-bento flex w-[19%] min-w-40 max-w-56 shrink-0 flex-col rounded-[20px] p-2">
      <div className="min-h-0 flex-1 space-y-0.5 overflow-y-auto">
        {row('all', all ? '全部软件' : '常用软件', LayoutGrid)}
        <div className="software-switch">
          <button aria-pressed={!byGroup} onClick={() => onMode(false)}>
            按分类
          </button>
          <button aria-pressed={byGroup} onClick={() => onMode(true)}>
            按分组
          </button>
        </div>
        {byGroup ? (
          <>
            {row('ungrouped', '未分组', Boxes)}
            <div className="mx-2 my-2 h-px bg-[var(--divider)]" />
            <button
              className="software-new flex w-full items-center gap-2.5 rounded-xl px-3 py-2 text-left"
              onClick={() => onEdit()}
            >
              <FolderPlus className="size-4" />
              新建分组
            </button>
            {groups.map((group) => row(group.id, group.name, Folder, group))}
          </>
        ) : (
          <>
            {row('Agent', 'Agent', Bot)}
            {categories.map((name, i) => (counts.has(name) || view === name) && row(name, name, symbols[i]))}
          </>
        )}
        <div className="mx-2 my-2 h-px bg-[var(--divider)]" />
        {row('系统组件', '系统组件', Layers)}
        {!!counts.get('待修复') && row('待修复', '待修复', CircleAlert)}
      </div>
      <div className="mt-2 flex items-center gap-1 border-t border-[var(--divider)] pt-2">
        <div className="min-w-0 flex-1">{row('hidden', '已隐藏', EyeOff)}</div>
        <button
          className="rounded-lg p-2 hover:bg-[var(--tile-bg-hover)]"
          aria-label="软件选项"
          title="软件选项"
          onClick={onOptions}
        >
          <Settings2 className="size-4" />
        </button>
      </div>
    </aside>
  );
}
