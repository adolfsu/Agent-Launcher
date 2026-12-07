import { FolderOpen } from 'lucide-react';
import { useState } from 'react';
import type { AgentEntry, AgentFolder, AgentStatus } from '../types/agent';
import { AgentIconAvatar } from './AgentIconAvatar';

interface FolderTileProps {
  folder: AgentFolder;
  agents: AgentEntry[];
  statuses: Record<string, AgentStatus>;
  getIcon: (agent: AgentEntry) => { src: string; inherited: boolean } | null;
  onOpen: (folder: AgentFolder) => void;
  onDropAgent: (agentId: string, folderId: string) => void;
}

export function FolderTile({
  folder,
  agents,
  statuses,
  getIcon,
  onOpen,
  onDropAgent,
}: FolderTileProps) {
  const [dragOver, setDragOver] = useState(false);

  const runningCount = agents.filter((a) => statuses[a.id]?.running).length;
  const busyCount = agents.filter(
    (a) => statuses[a.id]?.running && statuses[a.id]?.activity === 'busy',
  ).length;
  const preview = agents.slice(0, 4);

  return (
    <button
      type="button"
      onClick={() => onOpen(folder)}
      onDragOver={(e) => {
        e.preventDefault();
        setDragOver(true);
      }}
      onDragLeave={() => setDragOver(false)}
      onDrop={(e) => {
        setDragOver(false);
        const agentId = e.dataTransfer.getData('text/agent-id');
        if (agentId) {
          e.preventDefault();
          onDropAgent(agentId, folder.id);
        }
      }}
      className={`group relative flex items-center gap-3 rounded-2xl border p-2.5 pl-3 text-left transition-all duration-150 ${
        dragOver
          ? 'border-indigo-400 bg-indigo-500/15 ring-2 ring-indigo-500/40'
          : busyCount > 0
            ? 'border-amber-500/35 bg-slate-900/90 hover:border-amber-400/55'
            : runningCount > 0
              ? 'border-emerald-500/30 bg-slate-900/80 hover:border-emerald-400/45 hover:bg-slate-900'
              : 'border-slate-800/90 bg-slate-900/55 hover:border-slate-700 hover:bg-slate-900/85'
      }`}
    >
      {/* Win11-style 2x2 Thumbnail Grid */}
      <div className="relative flex h-12 w-12 shrink-0 items-center justify-center rounded-xl border border-slate-700/80 bg-slate-950/80 p-1 shadow-inner">
        {preview.length > 0 ? (
          <div className="grid grid-cols-2 gap-0.5">
            {preview.map((agent) => (
              <AgentIconAvatar
                key={agent.id}
                agent={agent}
                status={statuses[agent.id]}
                icon={getIcon(agent)}
                size="xs"
                showBadges={false}
              />
            ))}
          </div>
        ) : (
          <FolderOpen className="h-5 w-5 text-slate-600" />
        )}

        {busyCount > 0 ? (
          <span
            title={`${busyCount} 个任务运行中`}
            className="absolute -top-1 -right-1 flex h-3 w-3 items-center justify-center"
          >
            <span className="absolute inline-flex h-full w-full animate-ping rounded-full bg-amber-400 opacity-75" />
            <span className="relative inline-flex h-2.5 w-2.5 rounded-full bg-amber-400 ring-2 ring-slate-900" />
          </span>
        ) : runningCount > 0 ? (
          <span
            title={`${runningCount} 个运行中`}
            className="absolute -top-1 -right-1 h-2.5 w-2.5 rounded-full bg-emerald-400 ring-2 ring-slate-900"
          />
        ) : null}
      </div>

      {/* Folder Name & Count */}
      <div className="min-w-0 flex-1">
        <div className="truncate text-sm font-semibold text-slate-100 group-hover:text-indigo-300">
          {folder.name}
        </div>
        <div className="mt-0.5 flex items-center gap-1.5 text-[11px] text-slate-400">
          <span>{agents.length} 个软件</span>
          {runningCount > 0 && (
            <span className={busyCount > 0 ? 'text-amber-300' : 'text-emerald-400'}>
              · {runningCount} 运行中
              {busyCount > 0 ? ` (${busyCount} 忙碌)` : ''}
            </span>
          )}
        </div>
      </div>
    </button>
  );
}
