import { EyeOff } from 'lucide-react';
import { useState } from 'react';
import type { AgentEntry, AgentStatus } from '../types/agent';
import { getAgentVisualTheme } from '../utils/agentVisuals';
import { AgentBrandIcon } from './AgentBrandIcon';

interface AgentIconAvatarProps {
  agent: AgentEntry;
  status?: AgentStatus;
  icon?: { src: string; inherited: boolean } | null;
  size?: 'xs' | 'sm' | 'md';
  showBadges?: boolean;
  showBadgeTitles?: boolean;
}

const sizeMap = {
  xs: { box: 'h-6 w-6 rounded-md p-0.5 text-[10px]', svg: 'h-3.5 w-3.5', dot: 'h-1.5 w-1.5' },
  sm: { box: 'h-9 w-9 rounded-xl p-1.5 text-xs', svg: 'h-4 w-4', dot: 'h-2.5 w-2.5' },
  md: { box: 'h-11 w-11 rounded-xl p-1.5 text-sm', svg: 'h-5 w-5', dot: 'h-2.5 w-2.5' },
};

export function AgentIconAvatar({
  agent,
  status,
  icon = null,
  size = 'md',
  showBadges = true,
  showBadgeTitles = true,
}: AgentIconAvatarProps) {
  const [failedSrc, setFailedSrc] = useState<string | null>(null);
  const theme = getAgentVisualTheme(agent);
  const showNative = Boolean(icon && icon.src !== failedSrc);
  const running = status?.running ?? false;
  const busy = running && status?.activity === 'busy';
  const hidden = status?.window_state === 'hidden';
  const isCli = agent.kind === 'cli';
  const sz = sizeMap[size];

  return (
    <div className="relative inline-flex shrink-0">
      {showNative && icon ? (
        <div
          className={`flex items-center justify-center overflow-hidden ring-1 transition ${sz.box} ${
            hidden ? 'opacity-55' : ''
          } ${
            icon.inherited && isCli
              ? 'bg-slate-950/90 ring-violet-500/45'
              : running
                ? busy
                  ? 'bg-slate-950/85 ring-amber-400/60'
                  : 'bg-slate-950/85 ring-emerald-500/45'
                : 'bg-slate-950/75 ring-slate-700/80'
          }`}
        >
          <img
            src={icon.src}
            alt=""
            draggable={false}
            onError={() => setFailedSrc(icon.src)}
            className="h-full w-full object-contain"
          />
        </div>
      ) : (
        <div
          aria-hidden="true"
          className={`flex items-center justify-center font-mono font-bold tracking-tight ring-1 transition ${sz.box} ${
            hidden ? 'opacity-55' : ''
          } ${theme.badgeClass}`}
        >
          {theme.brandKey ? (
            <AgentBrandIcon brand={theme.brandKey} className={sz.svg} />
          ) : (
            theme.monogram
          )}
        </div>
      )}

      {showBadges && running && (
        <span
          title={showBadgeTitles ? (busy ? '有任务运行中' : '运行中（空闲）') : undefined}
          className={`absolute -top-0.5 -right-0.5 flex items-center justify-center ${sz.dot}`}
        >
          {busy && (
            <span className="absolute inline-flex h-full w-full animate-ping rounded-full bg-amber-400 opacity-75" />
          )}
          <span
            className={`relative inline-flex rounded-full ring-2 ring-slate-900 ${sz.dot} ${
              busy
                ? 'bg-amber-400 shadow-[0_0_8px_rgba(251,191,36,0.9)]'
                : 'bg-emerald-400 shadow-[0_0_8px_rgba(52,211,153,0.9)]'
            }`}
          />
        </span>
      )}

      {showBadges && hidden && size !== 'xs' && (
        <span
          title={showBadgeTitles ? '窗口已隐藏' : undefined}
          className="absolute -bottom-1 -left-1 flex h-4 w-4 items-center justify-center rounded-full border border-slate-900 bg-slate-800 text-slate-300 shadow"
        >
          <EyeOff className="h-2.5 w-2.5" />
        </span>
      )}
    </div>
  );
}
