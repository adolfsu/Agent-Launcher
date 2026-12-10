import {
  BookOpen,
  FolderOpen,
  Eye,
  EyeOff,
  Monitor,
  Pencil,
  Pin,
  Play,
  RotateCw,
  Route,
  Server,
  Shield,
  Skull,
  Square,
  Terminal,
  Trash2,
  Wrench,
} from 'lucide-react';
import { useState } from 'react';
import type { AgentEntry, AgentStatus } from '../types/agent';
import { getAgentVisualTheme } from '../utils/agentVisuals';
import { AgentBrandIcon } from './AgentBrandIcon';

interface AgentCardProps {
  agent: AgentEntry;
  status?: AgentStatus;
  icon?: { src: string; inherited: boolean } | null;
  busy?: boolean;
  onStart: (agent: AgentEntry) => void;
  onStop: (agent: AgentEntry, force: boolean) => void;
  onRestart: (agent: AgentEntry) => void;
  onWindow: (agent: AgentEntry, show: boolean) => void;
  onTogglePin: (agent: AgentEntry) => void;
  onEdit: (agent: AgentEntry) => void;
  onManageSkills?: (agent: AgentEntry) => void;
  onDelete: (agent: AgentEntry) => void;
  onOpenFolder: (agent: AgentEntry) => void;
}

const kindMeta = {
  desktop: { label: '桌面端', Icon: Monitor, color: 'bg-sky-500/15 text-sky-300 border-sky-500/25' },
  cli: { label: 'CLI', Icon: Terminal, color: 'bg-violet-500/15 text-violet-300 border-violet-500/25' },
  service: { label: '服务', Icon: Server, color: 'bg-amber-500/15 text-amber-300 border-amber-500/25' },
  router: { label: '中转 / 路由', Icon: Route, color: 'bg-teal-500/15 text-teal-300 border-teal-500/25' },
  vpn: { label: 'VPN / 代理', Icon: Shield, color: 'bg-cyan-500/15 text-cyan-300 border-cyan-500/25' },
  custom: { label: '自定义', Icon: Wrench, color: 'bg-slate-500/20 text-slate-300 border-slate-500/30' },
};

export function AgentCard({
  agent,
  status,
  icon = null,
  busy = false,
  onStart,
  onStop,
  onRestart,
  onWindow,
  onTogglePin,
  onEdit,
  onManageSkills,
  onDelete,
  onOpenFolder,
}: AgentCardProps) {
  const [failedIconSrc, setFailedIconSrc] = useState<string | null>(null);
  const running = status?.running ?? false;
  const windowState = status?.window_state ?? 'none';
  const meta = kindMeta[agent.kind] ?? kindMeta.custom;
  const KindIcon = meta.Icon;
  const theme = getAgentVisualTheme(agent);
  const showNativeIcon = Boolean(icon && icon.src !== failedIconSrc);
  const isCli = agent.kind === 'cli';

  return (
    <div
      className={`group relative flex flex-col justify-between overflow-hidden rounded-2xl border p-4 pl-5 transition-all duration-200 ${
        running
          ? 'border-emerald-500/35 bg-slate-900/90 shadow-lg shadow-emerald-950/20'
          : 'border-slate-800/90 bg-slate-900/60 hover:border-slate-700 hover:bg-slate-900/85'
      }`}
    >
      {/* Left Brand Accent Bar */}
      <span
        aria-hidden="true"
        className={`pointer-events-none absolute top-3 bottom-3 left-0 w-1 rounded-r-full transition-opacity ${theme.accentBarClass} ${
          running ? 'opacity-100' : 'opacity-65 group-hover:opacity-95'
        }`}
      />

      <div>
        {/* Header */}
        <div className="flex items-start justify-between gap-2">
          <div className="flex min-w-0 flex-1 items-start gap-3">
            {/* Native Icon / Brand SVG / Monogram Tile + Kind Corner Badge */}
            <div className="relative shrink-0">
              {showNativeIcon && icon ? (
                <div
                  className={`flex h-10 w-10 items-center justify-center overflow-hidden rounded-xl p-1.5 ring-1 ${
                    icon.inherited && isCli
                      ? 'bg-slate-950/90 ring-violet-500/45'
                      : 'bg-slate-950/75 ring-slate-700/80'
                  }`}
                >
                  <img
                    src={icon.src}
                    alt=""
                    draggable={false}
                    onError={() => setFailedIconSrc(icon.src)}
                    className="h-full w-full object-contain"
                  />
                </div>
              ) : (
                <div
                  className={`flex h-10 w-10 items-center justify-center rounded-xl font-mono text-sm font-bold tracking-tight ring-1 ${theme.badgeClass}`}
                  aria-hidden="true"
                >
                  {theme.brandKey ? (
                    <AgentBrandIcon brand={theme.brandKey} className="h-5 w-5" />
                  ) : (
                    theme.monogram
                  )}
                </div>
              )}
              <span
                title={meta.label}
                className={`absolute -right-1 -bottom-1 flex h-4.5 w-4.5 items-center justify-center rounded-md border border-slate-900 shadow-sm ${
                  isCli ? 'bg-violet-600 text-white' : 'bg-slate-800 text-slate-200'
                }`}
              >
                <KindIcon className="h-2.5 w-2.5" />
              </span>
              {running && (
                <span
                  title="运行中"
                  className="absolute -top-0.5 -right-0.5 h-2.5 w-2.5 rounded-full bg-emerald-400 ring-2 ring-slate-900 shadow-[0_0_8px_rgba(52,211,153,0.9)]"
                />
              )}
            </div>

            <div className="min-w-0 flex-1">
              <h3 className="truncate text-base font-semibold text-slate-100" title={agent.name}>
                {agent.name}
              </h3>

              <div className="mt-1 flex flex-wrap items-center gap-1.5">
                <span
                  className={`inline-flex items-center gap-1 rounded-md border px-1.5 py-0.5 text-[11px] font-medium ${meta.color}`}
                >
                  <KindIcon className="h-3 w-3" />
                  {meta.label}
                </span>

                {running ? (
                  <span className="inline-flex items-center gap-1 rounded-md bg-emerald-500/15 px-2 py-0.5 text-[11px] font-medium text-emerald-300">
                    运行中 · {status?.memory_mb ?? 0} MB
                    {windowState === 'hidden' && ' · 窗口已隐藏'}
                    {(status?.instance_count ?? 0) > 1 && ` · ${status?.instance_count} 实例`}
                  </span>
                ) : (
                  <span className="inline-flex items-center rounded-md bg-slate-800 px-2 py-0.5 text-[11px] text-slate-400">
                    {windowState === 'hidden' ? '已停止 · 窗口已隐藏' : '已停止'}
                  </span>
                )}
              </div>
            </div>
          </div>

          <button
            onClick={() => onTogglePin(agent)}
            title={agent.pinned ? '取消置顶' : '置顶常用'}
            className={`shrink-0 rounded-lg p-1.5 transition-colors ${
              agent.pinned
                ? 'bg-indigo-500/20 text-indigo-300'
                : 'text-slate-500 hover:bg-slate-800 hover:text-slate-300'
            }`}
          >
            <Pin className={`h-4 w-4 ${agent.pinned ? 'fill-current' : ''}`} />
          </button>
        </div>

        {/* Description & Path */}
        <p className="mt-3 line-clamp-2 min-h-[2.25rem] text-xs leading-relaxed text-slate-300/90">
          {agent.description || '暂无备注说明'}
        </p>

        <div
          className="mt-2 truncate rounded-lg bg-slate-950/60 px-2.5 py-1.5 font-mono text-[11px] text-slate-500"
          title={agent.executable_path}
        >
          {agent.executable_path}
        </div>
      </div>

      {/* Controls */}
      <div className="mt-4 space-y-2 border-t border-slate-800/80 pt-3">
        <div className="flex flex-wrap items-center gap-1.5 whitespace-nowrap">
          {(running || windowState !== 'none') && (
            <>
              <button type="button" disabled={busy || windowState === 'none'}
                title={windowState === 'none' ? '无可操作的独立窗口' : '激活窗口'}
                aria-label="激活窗口" onClick={() => onWindow(agent, true)}
                className="inline-flex items-center gap-1 rounded-lg bg-indigo-600/20 px-2 py-1.5 text-xs text-indigo-300 hover:bg-indigo-600/35 disabled:opacity-40">
                <Eye className="h-3.5 w-3.5" />激活
              </button>
              <button type="button" disabled={busy || windowState !== 'visible'}
                title={windowState === 'none' ? '无可操作的独立窗口' : windowState === 'hidden' ? '窗口已隐藏' : '隐藏窗口'}
                aria-label="隐藏窗口" onClick={() => onWindow(agent, false)}
                className="inline-flex items-center gap-1 rounded-lg bg-slate-800 px-2 py-1.5 text-xs text-slate-200 hover:bg-slate-700 disabled:opacity-40">
                <EyeOff className="h-3.5 w-3.5" />隐藏
              </button>
            </>
          )}
          {!running ? (
            <button
              disabled={busy}
              onClick={() => onStart(agent)}
              className="inline-flex items-center gap-1.5 rounded-xl bg-indigo-600 px-3.5 py-1.5 text-xs font-medium text-white transition hover:bg-indigo-500 disabled:opacity-50"
            >
              <Play className="h-3.5 w-3.5 fill-current" />
              启动
            </button>
          ) : (
            <>
              <button
                disabled={busy}
                onClick={() => onStop(agent, false)}
                title="优雅关闭"
                className="inline-flex items-center gap-1.5 rounded-xl bg-rose-600/90 px-3 py-1.5 text-xs font-medium text-white transition hover:bg-rose-500 disabled:opacity-50"
              >
                <Square className="h-3.5 w-3.5 fill-current" />
                关闭
              </button>
              <button
                disabled={busy}
                onClick={() => onRestart(agent)}
                title="重启"
                className="inline-flex items-center gap-1 rounded-xl bg-slate-800 px-2.5 py-1.5 text-xs font-medium text-slate-200 transition hover:bg-slate-700 disabled:opacity-50"
              >
                <RotateCw className="h-3.5 w-3.5" />
                重启
              </button>
              {agent.kind === 'cli' && (
                <button
                  disabled={busy}
                  onClick={() => onStart(agent)}
                  title="再开一个新终端实例"
                  className="rounded-xl bg-indigo-600/20 px-2 py-1.5 text-[11px] font-medium text-indigo-300 transition hover:bg-indigo-600/35"
                >
                  +新开
                </button>
              )}
            </>
          )}
        </div>

        <div className="flex items-center justify-end gap-1">
          {running && (
            <button
              disabled={busy}
              onClick={() => onStop(agent, true)}
              title="强制结束进程树 (用于关不掉的后台残留)"
              className="rounded-xl p-1.5 text-slate-400 transition hover:bg-rose-500/20 hover:text-rose-300 disabled:opacity-50"
            >
              <Skull className="h-3.5 w-3.5" />
            </button>
          )}
          {!agent.executable_path.startsWith('shell:') && (
            <button
              onClick={() => onOpenFolder(agent)}
              title="打开所在文件夹"
              className="rounded-lg p-1.5 text-slate-400 transition hover:bg-slate-800 hover:text-slate-200"
            >
              <FolderOpen className="h-3.5 w-3.5" />
            </button>
          )}
          {onManageSkills && (
            <button
              onClick={() => onManageSkills(agent)}
              title="管理技能 (Skills)"
              className="rounded-lg p-1.5 text-amber-400 transition hover:bg-amber-500/15 hover:text-amber-300"
            >
              <BookOpen className="h-3.5 w-3.5" />
            </button>
          )}
          <button
            onClick={() => onEdit(agent)}
            title="编辑配置与备注"
            className="rounded-lg p-1.5 text-slate-400 transition hover:bg-slate-800 hover:text-slate-200"
          >
            <Pencil className="h-3.5 w-3.5" />
          </button>
          <button
            onClick={() => onDelete(agent)}
            title="从列表移除"
            className="rounded-lg p-1.5 text-slate-400 transition hover:bg-rose-500/15 hover:text-rose-400"
          >
            <Trash2 className="h-3.5 w-3.5" />
          </button>
        </div>
      </div>
    </div>
  );
}
