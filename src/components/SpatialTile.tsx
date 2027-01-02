import {
  Eye,
  EyeOff,
  FolderInput,
  FolderOpen,
  MoreHorizontal,
  Pencil,
  Pin,
  Play,
  RotateCw,
  ShieldCheck,
  Skull,
  Square,
  Trash2,
} from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import type { AgentEntry, AgentFolder, AgentStatus } from '../types/agent';
import { getTileIconTitle } from '../utils/windowActions';
import { AgentIconAvatar } from './AgentIconAvatar';

interface SpatialTileProps {
  agent: AgentEntry;
  status?: AgentStatus;
  icon?: { src: string; inherited: boolean } | null;
  selected?: boolean;
  busy?: boolean;
  whitelisted?: boolean;
  folders: AgentFolder[];
  currentFolderId?: string | null;
  draggable?: boolean;
  onSelect?: (agent: AgentEntry) => void;
  onDragStartAgent?: (agentId: string) => void;
  onDropOnAgent?: (draggedId: string, targetId: string) => void;
  onPrimaryClick: (agent: AgentEntry) => void;
  onSecondaryClick: (agent: AgentEntry) => void;
  onStart: (agent: AgentEntry, admin?: boolean) => void;
  onStop: (agent: AgentEntry, force: boolean) => void;
  onRestart: (agent: AgentEntry) => void;
  onWindow: (agent: AgentEntry, show: boolean) => void;
  onTogglePin: (agent: AgentEntry) => void;
  onToggleWhitelist?: (agent: AgentEntry) => void;
  onEdit: (agent: AgentEntry) => void;
  onDelete: (agent: AgentEntry) => void;
  onOpenFolder: (agent: AgentEntry) => void;
  onMoveToFolder?: (agentId: string, folderId: string | null) => void;
}

const KIND_LABELS: Record<AgentEntry['kind'], string> = {
  desktop: '桌面端',
  cli: 'CLI',
  service: '服务',
  router: '路由',
  vpn: '代理',
  custom: '自定义',
};

export function SpatialTile({
  agent,
  status,
  icon = null,
  selected = false,
  busy = false,
  whitelisted = false,
  folders,
  currentFolderId = null,
  draggable = false,
  onSelect,
  onDragStartAgent,
  onDropOnAgent,
  onPrimaryClick,
  onSecondaryClick,
  onStart,
  onStop,
  onRestart,
  onWindow,
  onTogglePin,
  onToggleWhitelist,
  onEdit,
  onDelete,
  onOpenFolder,
  onMoveToFolder,
}: SpatialTileProps) {
  const [menuOpen, setMenuOpen] = useState(false);
  const [menuPos, setMenuPos] = useState<{ top?: number; bottom?: number; right: number }>({
    top: 0,
    right: 0,
  });
  const [dragOver, setDragOver] = useState(false);
  const menuBtnRef = useRef<HTMLButtonElement>(null);
  const menuRef = useRef<HTMLDivElement>(null);

  const running = status?.running ?? false;
  const isBusyActivity = running && status?.activity === 'busy';
  const windowState = status?.window_state ?? 'none';

  const updateMenuPos = () => {
    const rect = menuBtnRef.current?.getBoundingClientRect();
    if (!rect) return;
    const spaceBelow = window.innerHeight - rect.bottom;
    const right = Math.max(12, window.innerWidth - rect.right);
    if (rect.top > spaceBelow) {
      setMenuPos({ bottom: window.innerHeight - rect.top + 6, right });
    } else {
      setMenuPos({ top: rect.bottom + 6, right });
    }
  };

  useEffect(() => {
    if (!menuOpen) return;
    updateMenuPos();
    const onDocClick = (e: MouseEvent) => {
      const target = e.target as Node;
      if (
        menuRef.current &&
        !menuRef.current.contains(target) &&
        menuBtnRef.current &&
        !menuBtnRef.current.contains(target)
      ) {
        setMenuOpen(false);
      }
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setMenuOpen(false);
    };
    window.addEventListener('resize', updateMenuPos);
    window.addEventListener('scroll', updateMenuPos, true);
    document.addEventListener('mousedown', onDocClick);
    window.addEventListener('keydown', onKey);
    return () => {
      window.removeEventListener('resize', updateMenuPos);
      window.removeEventListener('scroll', updateMenuPos, true);
      document.removeEventListener('mousedown', onDocClick);
      window.removeEventListener('keydown', onKey);
    };
  }, [menuOpen]);

  const tileState = isBusyActivity ? 'busy' : running ? 'running' : 'stopped';

  return (
    <div
      draggable={draggable}
      onDragStart={(e) => {
        if (!draggable) return;
        e.dataTransfer.setData('text/agent-id', agent.id);
        e.dataTransfer.effectAllowed = 'move';
        onDragStartAgent?.(agent.id);
      }}
      onDragOver={(e) => {
        if (!onDropOnAgent) return;
        e.preventDefault();
        setDragOver(true);
      }}
      onDragLeave={() => setDragOver(false)}
      onDrop={(e) => {
        setDragOver(false);
        const draggedId = e.dataTransfer.getData('text/agent-id');
        if (draggedId && draggedId !== agent.id && onDropOnAgent) {
          e.preventDefault();
          onDropOnAgent(draggedId, agent.id);
        }
      }}
      onClick={() => onSelect?.(agent)}
      onDoubleClick={() => onPrimaryClick(agent)}
      onContextMenu={(e) => {
        e.preventDefault();
        onSecondaryClick(agent);
      }}
      data-state={tileState}
      title={getTileIconTitle(agent, status)}
      className={`spatial-tile group relative flex cursor-pointer flex-col items-center rounded-[18px] px-3 pt-4 pb-3.5 text-center select-none ${
        dragOver ? 'ring-2 ring-indigo-400' : selected ? 'ring-2 ring-indigo-400/75' : ''
      } ${busy ? 'opacity-65' : ''}`}
    >
      {/* Top-left Pin / Whitelist Indicators */}
      {(agent.pinned || whitelisted) && (
        <div className="absolute top-2.5 left-2.5 flex items-center gap-1">
          {agent.pinned && (
            <span
              title="已钉选到常用"
              className="flex h-5 w-5 items-center justify-center rounded-full bg-indigo-500/20 text-indigo-400"
            >
              <Pin className="h-2.5 w-2.5" />
            </span>
          )}
          {whitelisted && (
            <span
              title="已在停空闲白名单中"
              className="flex h-5 w-5 items-center justify-center rounded-full bg-emerald-500/20"
              style={{ color: 'var(--status-running)' }}
            >
              <ShieldCheck className="h-3 w-3" />
            </span>
          )}
        </div>
      )}

      {/* Top-right More Menu Button */}
      <button
        ref={menuBtnRef}
        type="button"
        onClick={(e) => {
          e.stopPropagation();
          setMenuOpen((prev) => !prev);
        }}
        title="更多操作"
        aria-label="更多操作"
        className="spatial-pill absolute top-2.5 right-2.5 flex h-6 w-6 cursor-pointer items-center justify-center rounded-lg opacity-0 transition group-hover:opacity-100 focus:opacity-100"
      >
        <MoreHorizontal className="h-3.5 w-3.5" />
      </button>

      {/* Center Large Icon */}
      <div className="mb-2.5 mt-1">
        <AgentIconAvatar agent={agent} status={status} icon={icon} size="md" />
      </div>

      {/* Name & Telemetry Subtext */}
      <div
        className="w-full truncate text-sm font-semibold"
        style={{ color: 'var(--text-primary)' }}
      >
        {agent.name}
      </div>
      <div
        className="mt-0.5 w-full truncate font-mono text-[11px] tabular-nums transition-opacity duration-150 group-hover:opacity-0"
        style={{
          color: isBusyActivity
            ? 'var(--status-busy)'
            : running
              ? 'var(--status-running)'
              : 'var(--text-muted)',
        }}
      >
        {isBusyActivity
          ? `忙碌 · ${status?.memory_mb ?? 0} MB`
          : running
            ? `运行中 · ${status?.memory_mb ?? 0} MB`
            : KIND_LABELS[agent.kind]}
      </div>

      {/* Hover 1-Click Quick Action Bar */}
      <div
        onClick={(e) => e.stopPropagation()}
        onDoubleClick={(e) => e.stopPropagation()}
        style={{
          background: 'var(--quickbar-bg)',
          borderColor: 'var(--quickbar-border)',
        }}
        className="pointer-events-none absolute right-2 bottom-2 left-2 flex translate-y-1 items-center justify-center gap-1 rounded-xl border p-0.5 opacity-0 shadow-lg transition-all duration-150 group-hover:pointer-events-auto group-hover:translate-y-0 group-hover:opacity-100"
      >
        {running ? (
          <>
            {windowState !== 'none' && (
              <button
                type="button"
                disabled={busy}
                onClick={() => onWindow(agent, windowState === 'hidden')}
                title={windowState === 'hidden' ? '恢复窗口' : '隐藏窗口'}
                aria-label={windowState === 'hidden' ? '恢复窗口' : '隐藏窗口'}
                className="flex flex-1 cursor-pointer items-center justify-center rounded-lg py-1 text-[11px] font-semibold transition hover:bg-indigo-500/15 hover:text-indigo-400 disabled:opacity-45"
                style={{ color: 'var(--text-secondary)' }}
              >
                {windowState === 'hidden' ? (
                  <Eye className="h-3.5 w-3.5" />
                ) : (
                  <EyeOff className="h-3.5 w-3.5" />
                )}
              </button>
            )}
            <button
              type="button"
              disabled={busy}
              onClick={() => onRestart(agent)}
              title="一键重启"
              className="flex flex-1 cursor-pointer items-center justify-center gap-1 rounded-lg px-1 py-1 text-[11px] font-semibold transition hover:bg-sky-500/15 hover:text-sky-400 disabled:opacity-45"
              style={{ color: 'var(--text-secondary)' }}
            >
              <RotateCw className="h-3 w-3 shrink-0" />
              <span>重启</span>
            </button>
            <button
              type="button"
              disabled={busy}
              onClick={() => onStop(agent, false)}
              title="一键关闭"
              className="flex flex-1 cursor-pointer items-center justify-center gap-1 rounded-lg px-1 py-1 text-[11px] font-semibold transition hover:bg-rose-500/15 hover:text-rose-400 disabled:opacity-45"
              style={{ color: 'var(--text-secondary)' }}
            >
              <Square className="h-2.5 w-2.5 shrink-0 fill-current" />
              <span>关闭</span>
            </button>
          </>
        ) : (
          <button
            type="button"
            disabled={busy}
            onClick={() => onStart(agent)}
            title={`启动 ${agent.name}`}
            className="flex flex-1 cursor-pointer items-center justify-center gap-1 rounded-lg py-1 text-[11px] font-semibold transition hover:bg-indigo-500/15 hover:text-indigo-400 disabled:opacity-45"
            style={{ color: 'var(--text-secondary)' }}
          >
            <Play className="h-3 w-3 fill-current" />
            <span>一键启动</span>
          </button>
        )}
      </div>

      {/* Floating Context Menu */}
      {menuOpen &&
        createPortal(
          <div
            ref={menuRef}
            onClick={(e) => e.stopPropagation()}
            style={{
              position: 'fixed',
              top: menuPos.top,
              maxHeight: window.innerHeight - (menuPos.top ?? menuPos.bottom ?? 0) - 10,
              overflowY: 'auto',
              bottom: menuPos.bottom,
              right: menuPos.right,
              background: 'var(--surface-popover)',
              borderColor: 'var(--bento-border)',
              color: 'var(--text-primary)',
            }}
            className="z-50 w-44 rounded-2xl border p-1.5 text-xs shadow-2xl backdrop-blur-xl"
          >
            {agent.launch_mode !== 'appx' && (
              <button
                type="button"
                disabled={busy}
                onClick={() => {
                  setMenuOpen(false);
                  onStart(agent, true);
                }}
                className="flex w-full cursor-pointer items-center gap-2 rounded-xl px-2.5 py-1.5 text-left hover:bg-indigo-500/15"
              >
                <ShieldCheck className="h-3.5 w-3.5 text-indigo-400" />
                以管理员身份启动
              </button>
            )}
            {!running ? (
              <button
                type="button"
                onClick={() => {
                  setMenuOpen(false);
                  onStart(agent);
                }}
                className="flex w-full cursor-pointer items-center gap-2 rounded-xl px-2.5 py-1.5 text-left hover:bg-indigo-500/15"
              >
                <Play className="h-3.5 w-3.5 text-indigo-400" />
                启动
              </button>
            ) : (
              <>
                {windowState !== 'none' && (
                  <button
                    type="button"
                    onClick={() => {
                      setMenuOpen(false);
                      onWindow(agent, windowState === 'hidden');
                    }}
                    className="flex w-full cursor-pointer items-center gap-2 rounded-xl px-2.5 py-1.5 text-left hover:bg-indigo-500/15"
                  >
                    {windowState === 'hidden' ? (
                      <>
                        <Eye className="h-3.5 w-3.5 text-emerald-400" />
                        恢复窗口
                      </>
                    ) : (
                      <>
                        <EyeOff className="h-3.5 w-3.5 text-amber-400" />
                        隐藏窗口
                      </>
                    )}
                  </button>
                )}
                <button
                  type="button"
                  onClick={() => {
                    setMenuOpen(false);
                    onRestart(agent);
                  }}
                  className="flex w-full cursor-pointer items-center gap-2 rounded-xl px-2.5 py-1.5 text-left hover:bg-indigo-500/15"
                >
                  <RotateCw className="h-3.5 w-3.5 text-sky-400" />
                  重启
                </button>
                <button
                  type="button"
                  onClick={() => {
                    setMenuOpen(false);
                    onStop(agent, false);
                  }}
                  className="flex w-full cursor-pointer items-center gap-2 rounded-xl px-2.5 py-1.5 text-left hover:bg-rose-500/15 hover:text-rose-400"
                >
                  <Square className="h-3.5 w-3.5" />
                  关闭
                </button>
                <button
                  type="button"
                  onClick={() => {
                    setMenuOpen(false);
                    onStop(agent, true);
                  }}
                  className="flex w-full cursor-pointer items-center gap-2 rounded-xl px-2.5 py-1.5 text-left text-rose-400 hover:bg-rose-500/15"
                >
                  <Skull className="h-3.5 w-3.5" />
                  强制终止
                </button>
              </>
            )}

            <div className="my-1 h-px" style={{ background: 'var(--divider)' }} />

            <button
              type="button"
              onClick={() => {
                setMenuOpen(false);
                onTogglePin(agent);
              }}
              className="flex w-full cursor-pointer items-center gap-2 rounded-xl px-2.5 py-1.5 text-left hover:bg-indigo-500/15"
            >
              <Pin className="h-3.5 w-3.5 text-indigo-400" />
              {agent.pinned ? '取消钉选' : '钉选到常用'}
            </button>

            {onToggleWhitelist && (
              <button
                type="button"
                onClick={() => {
                  setMenuOpen(false);
                  onToggleWhitelist(agent);
                }}
                className="flex w-full cursor-pointer items-center gap-2 rounded-xl px-2.5 py-1.5 text-left hover:bg-emerald-500/15"
              >
                <ShieldCheck
                  className="h-3.5 w-3.5"
                  style={{ color: 'var(--status-running)' }}
                />
                {whitelisted ? '移出停空闲白名单' : '加入停空闲白名单'}
              </button>
            )}

            {agent.launch_mode !== 'command' && !agent.executable_path.startsWith('shell:') && (
              <button
                type="button"
                onClick={() => {
                  setMenuOpen(false);
                  onOpenFolder(agent);
                }}
                className="flex w-full cursor-pointer items-center gap-2 rounded-xl px-2.5 py-1.5 text-left hover:bg-indigo-500/15"
              >
                <FolderOpen className="h-3.5 w-3.5" />
                打开所在位置
              </button>
            )}

            {onMoveToFolder && folders.length > 0 && (
              <>
                <div className="my-1 h-px" style={{ background: 'var(--divider)' }} />
                {currentFolderId && (
                  <button
                    type="button"
                    onClick={() => {
                      setMenuOpen(false);
                      onMoveToFolder(agent.id, null);
                    }}
                    className="flex w-full cursor-pointer items-center gap-2 rounded-xl px-2.5 py-1.5 text-left hover:bg-indigo-500/15"
                  >
                    <FolderInput className="h-3.5 w-3.5" />
                    移出当前分组
                  </button>
                )}
                {folders
                  .filter((f) => f.id !== currentFolderId)
                  .slice(0, 5)
                  .map((f) => (
                    <button
                      key={f.id}
                      type="button"
                      onClick={() => {
                        setMenuOpen(false);
                        onMoveToFolder(agent.id, f.id);
                      }}
                      className="flex w-full cursor-pointer items-center gap-2 rounded-xl px-2.5 py-1.5 text-left hover:bg-indigo-500/15"
                    >
                      <FolderInput className="h-3.5 w-3.5 text-indigo-400" />
                      <span className="truncate">移入「{f.name}」</span>
                    </button>
                  ))}
              </>
            )}

            <div className="my-1 h-px" style={{ background: 'var(--divider)' }} />


            <button
              type="button"
              onClick={() => {
                setMenuOpen(false);
                onEdit(agent);
              }}
              className="flex w-full cursor-pointer items-center gap-2 rounded-xl px-2.5 py-1.5 text-left hover:bg-indigo-500/15"
            >
              <Pencil className="h-3.5 w-3.5" />
              编辑配置
            </button>
            <button
              type="button"
              onClick={() => {
                setMenuOpen(false);
                onDelete(agent);
              }}
              className="flex w-full cursor-pointer items-center gap-2 rounded-xl px-2.5 py-1.5 text-left text-rose-400 hover:bg-rose-500/15"
            >
              <Trash2 className="h-3.5 w-3.5" />
              删除
            </button>
          </div>,
          document.body,
        )}
    </div>
  );
}
