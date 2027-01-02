import {
  Eye,
  EyeOff,
  FolderInput,
  FolderOpen,
  MoreHorizontal,
  Pencil,
  Pin,
  Play,
  Plus,
  RotateCw,
  ShieldCheck,
  Skull,
  Square,
  Trash2,
} from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import type { AgentEntry, AgentFolder, AgentStatus } from '../types/agent';
import { getAgentVisualTheme } from '../utils/agentVisuals';
import { getTileIconTitle } from '../utils/windowActions';
import { AgentIconAvatar } from './AgentIconAvatar';

interface AgentTileProps {
  agent: AgentEntry;
  status?: AgentStatus;
  icon?: { src: string; inherited: boolean } | null;
  busy?: boolean;
  whitelisted?: boolean;
  folders: AgentFolder[];
  currentFolderId?: string | null;
  draggable?: boolean;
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

export function AgentTile({
  agent,
  status,
  icon = null,
  busy = false,
  whitelisted = false,
  folders,
  currentFolderId = null,
  draggable = false,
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
}: AgentTileProps) {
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
  const theme = getAgentVisualTheme(agent);

  const updateMenuPos = () => {
    const rect = menuBtnRef.current?.getBoundingClientRect();
    if (!rect) return;
    const spaceBelow = window.innerHeight - rect.bottom;
    const right = Math.max(12, window.innerWidth - rect.right);
    if (spaceBelow < 280 && rect.top > spaceBelow) {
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

  const iconTitle = getTileIconTitle(agent, status);

  const metricsHint = running
    ? [
        isBusyActivity ? '忙碌' : '空闲',
        `${status?.memory_mb ?? 0} MB`,
        status && status.cpu_percent > 0 ? `CPU ${status.cpu_percent.toFixed(1)}%` : null,
        status && status.io_kbps > 0 ? `I/O ${status.io_kbps} KB/s` : null,
      ]
        .filter(Boolean)
        .join(' · ')
    : agent.description || agent.executable_path;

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
        const dragged = e.dataTransfer.getData('text/agent-id');
        if (dragged && dragged !== agent.id) {
          e.preventDefault();
          onDropOnAgent?.(dragged, agent.id);
        }
      }}
      className={`group relative flex items-center gap-3 rounded-2xl border p-2.5 pl-3.5 transition-all duration-150 ${
        dragOver
          ? 'border-indigo-400 bg-indigo-500/15 ring-2 ring-indigo-500/40'
          : running
            ? isBusyActivity
              ? 'border-amber-500/40 bg-slate-900/95 shadow-md shadow-amber-950/20'
              : 'border-emerald-500/35 bg-slate-900/90 shadow-md shadow-emerald-950/15'
            : 'border-slate-800/90 bg-slate-900/60 hover:border-slate-700 hover:bg-slate-900/90'
      }`}
    >
      {/* Left Accent Bar */}
      <span
        aria-hidden="true"
        className={`pointer-events-none absolute top-2.5 bottom-2.5 left-0 w-1 rounded-r-full transition-opacity ${theme.accentBarClass} ${
          running ? 'opacity-100' : 'opacity-50 group-hover:opacity-90'
        }`}
      />

      {/* Primary Clickable Icon Area */}
      <div className="relative shrink-0">
        <button
          type="button"
          disabled={busy}
          onClick={() => onPrimaryClick(agent)}
          onContextMenu={(e) => {
            e.preventDefault();
            onSecondaryClick(agent);
          }}
          title={iconTitle}
          className="block rounded-xl transition hover:scale-[1.04] active:scale-[0.97] disabled:opacity-50"
        >
          <AgentIconAvatar agent={agent} status={status} icon={icon} size="md" />
        </button>

        {/* Quick Hide Overlay on Hover when window is visible */}
        {windowState === 'visible' && (
          <button
            type="button"
            disabled={busy}
            onClick={(e) => {
              e.stopPropagation();
              onWindow(agent, false);
            }}
            title="隐藏窗口（也可右键点击图标）"
            aria-label="隐藏窗口"
            className="absolute -right-1 -bottom-1 flex h-5 w-5 items-center justify-center rounded-md border border-slate-700 bg-slate-900/95 text-slate-300 opacity-0 shadow-md transition group-hover:opacity-100 hover:border-indigo-400 hover:bg-indigo-600 hover:text-white"
          >
            <EyeOff className="h-3 w-3" />
          </button>
        )}
      </div>

      {/* Right Info + Compact Actions */}
      <div className="min-w-0 flex-1">
        <div className="flex items-center justify-between gap-1.5">
          <button
            type="button"
            disabled={busy}
            onClick={() => onPrimaryClick(agent)}
            onContextMenu={(e) => {
              e.preventDefault();
              onSecondaryClick(agent);
            }}
            title={metricsHint}
            className="truncate text-left text-sm font-semibold text-slate-100 transition hover:text-indigo-300"
          >
            {agent.name}
          </button>

          {agent.pinned && (
            <Pin className="h-3 w-3 shrink-0 fill-indigo-400 text-indigo-400" />
          )}
        </div>

        <div className="mt-1 flex items-center justify-between gap-1">
          {/* Status Micro Pill */}
          <span
            title={metricsHint}
            className={`truncate text-[11px] font-medium ${
              running
                ? isBusyActivity
                  ? 'text-amber-300'
                  : windowState === 'hidden'
                    ? 'text-slate-400'
                    : 'text-emerald-300/90'
                : 'text-slate-500'
            }`}
          >
            {running
              ? isBusyActivity
                ? `忙碌 · ${status?.memory_mb ?? 0}M`
                : windowState === 'hidden'
                  ? `已隐藏 · ${status?.memory_mb ?? 0}M`
                  : `空闲 · ${status?.memory_mb ?? 0}M`
              : windowState === 'hidden'
                ? '窗口已隐藏'
                : windowState === 'visible'
                  ? '窗口已打开'
                  : '未启动'}
          </span>

          {/* Compact Icon Action Bar */}
          <div className="flex shrink-0 items-center gap-0.5">
            {!running ? (
              <button
                type="button"
                disabled={busy}
                onClick={() => onStart(agent)}
                title={windowState !== 'none' ? '启动新实例' : '启动'}
                aria-label={windowState !== 'none' ? `启动新实例 ${agent.name}` : `启动 ${agent.name}`}
                className="rounded-lg p-1 text-slate-400 transition hover:bg-indigo-600/25 hover:text-indigo-300 disabled:opacity-40"
              >
                <Play className="h-3.5 w-3.5 fill-current" />
              </button>
            ) : (
              <>
                {agent.kind === 'cli' && (
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => onStart(agent)}
                    title="再开一个新终端实例"
                    className="rounded-lg p-1 text-slate-400 transition hover:bg-indigo-600/25 hover:text-indigo-300 disabled:opacity-40"
                  >
                    <Plus className="h-3.5 w-3.5" />
                  </button>
                )}
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => onRestart(agent)}
                  title="重启"
                  className="rounded-lg p-1 text-slate-400 transition hover:bg-slate-800 hover:text-slate-200 disabled:opacity-40"
                >
                  <RotateCw className="h-3.5 w-3.5" />
                </button>
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => onStop(agent, false)}
                  title="关闭"
                  className="rounded-lg p-1 text-slate-400 transition hover:bg-rose-500/20 hover:text-rose-300 disabled:opacity-40"
                >
                  <Square className="h-3 w-3 fill-current" />
                </button>
              </>
            )}

            {/* Overflow Menu */}
            <div className="relative">
              <button
                ref={menuBtnRef}
                type="button"
                onClick={() => {
                  if (!menuOpen) updateMenuPos();
                  setMenuOpen((v) => !v);
                }}
                title="更多操作"
                className="rounded-lg p-1 text-slate-400 transition hover:bg-slate-800 hover:text-slate-200"
              >
                <MoreHorizontal className="h-3.5 w-3.5" />
              </button>

              {menuOpen &&
                createPortal(
                  <div
                    ref={menuRef}
                    style={{
                      top: menuPos.top,
                      bottom: menuPos.bottom,
                      right: menuPos.right,
                    }}
                    className="fixed z-50 max-h-[75vh] w-44 overflow-y-auto rounded-xl border border-slate-700/90 bg-slate-900/98 p-1.5 text-xs shadow-2xl backdrop-blur"
                  >
                  {windowState !== 'none' && (
                    <button
                      type="button"
                      disabled={busy}
                      onClick={() => {
                        setMenuOpen(false);
                        onWindow(agent, windowState !== 'visible');
                      }}
                      className="flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-slate-200 hover:bg-slate-800 disabled:opacity-40"
                    >
                      {windowState === 'visible' ? (
                        <>
                          <EyeOff className="h-3.5 w-3.5 text-slate-400" />
                          隐藏窗口
                        </>
                      ) : (
                        <>
                          <Eye className="h-3.5 w-3.5 text-indigo-400" />
                          恢复原窗口
                        </>
                      )}
                    </button>
                  )}

                  {agent.launch_mode !== 'appx' && (
                    <button
                      type="button"
                      disabled={busy}
                      onClick={() => {
                        setMenuOpen(false);
                        onStart(agent, true);
                      }}
                      className="flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-slate-200 hover:bg-slate-800 disabled:opacity-40"
                    >
                      <ShieldCheck className="h-3.5 w-3.5 text-indigo-400" />
                      以管理员身份启动
                    </button>
                  )}

                  {!running && windowState !== 'none' && (
                    <button
                      type="button"
                      disabled={busy}
                      onClick={() => {
                        setMenuOpen(false);
                        onStart(agent);
                      }}
                      className="flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-slate-200 hover:bg-slate-800 disabled:opacity-40"
                    >
                      <Play className="h-3.5 w-3.5 text-indigo-400" />
                      启动新实例
                    </button>
                  )}

                  <button
                    type="button"
                    onClick={() => {
                      setMenuOpen(false);
                      onTogglePin(agent);
                    }}
                    className="flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-slate-200 hover:bg-slate-800"
                  >
                    <Pin className="h-3.5 w-3.5 text-indigo-400" />
                    {agent.pinned ? '从顶部常用移除' : '固定到顶部常用'}
                  </button>

                  {onToggleWhitelist && (
                    <button
                      type="button"
                      onClick={() => {
                        setMenuOpen(false);
                        onToggleWhitelist(agent);
                      }}
                      className="flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-slate-200 hover:bg-slate-800"
                    >
                      <ShieldCheck
                        className="h-3.5 w-3.5"
                        style={{ color: 'var(--status-running)' }}
                      />
                      {whitelisted ? '移出停空闲白名单' : '加入停空闲白名单'}
                    </button>
                  )}

                  {onMoveToFolder && folders.length > 0 && (
                    <div className="my-1 border-t border-slate-800 pt-1">
                      <div className="px-2.5 py-1 text-[10px] font-medium text-slate-500">
                        移动到文件夹
                      </div>
                      {currentFolderId && (
                        <button
                          type="button"
                          onClick={() => {
                            setMenuOpen(false);
                            onMoveToFolder(agent.id, null);
                          }}
                          className="flex w-full items-center gap-2 rounded-lg px-2.5 py-1 text-slate-300 hover:bg-slate-800"
                        >
                          <FolderInput className="h-3.5 w-3.5 text-slate-400" />
                          移出文件夹
                        </button>
                      )}
                      {folders
                        .filter((f) => f.id !== currentFolderId)
                        .map((f) => (
                          <button
                            key={f.id}
                            type="button"
                            onClick={() => {
                              setMenuOpen(false);
                              onMoveToFolder(agent.id, f.id);
                            }}
                            className="flex w-full items-center gap-2 rounded-lg px-2.5 py-1 text-slate-300 hover:bg-slate-800"
                          >
                            <FolderInput className="h-3.5 w-3.5 text-indigo-400" />
                            <span className="truncate">{f.name}</span>
                          </button>
                        ))}
                    </div>
                  )}

                  {agent.launch_mode !== 'command' && !agent.executable_path.startsWith('shell:') && (
                    <button
                      type="button"
                      onClick={() => {
                        setMenuOpen(false);
                        onOpenFolder(agent);
                      }}
                      className="flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-slate-200 hover:bg-slate-800"
                    >
                      <FolderOpen className="h-3.5 w-3.5 text-slate-400" />
                      打开所在位置
                    </button>
                  )}

                  <button
                    type="button"
                    onClick={() => {
                      setMenuOpen(false);
                      onEdit(agent);
                    }}
                    className="flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-slate-200 hover:bg-slate-800"
                  >
                    <Pencil className="h-3.5 w-3.5 text-slate-400" />
                    编辑配置
                  </button>

                  {running && (
                    <button
                      type="button"
                      onClick={() => {
                        setMenuOpen(false);
                        onStop(agent, true);
                      }}
                      className="flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-rose-300 hover:bg-rose-500/15"
                    >
                      <Skull className="h-3.5 w-3.5" />
                      强制结束进程树
                    </button>
                  )}

                  <button
                    type="button"
                    onClick={() => {
                      setMenuOpen(false);
                      onDelete(agent);
                    }}
                    className="flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-rose-400 hover:bg-rose-500/15"
                  >
                    <Trash2 className="h-3.5 w-3.5" />
                    从列表移除
                  </button>
                </div>,
                document.body,
              )}
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}
