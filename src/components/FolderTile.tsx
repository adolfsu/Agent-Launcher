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
      data-state={busyCount > 0 ? 'busy' : runningCount > 0 ? 'running' : 'stopped'}
      className={`spatial-tile group relative flex cursor-pointer items-center gap-3 rounded-2xl p-2.5 pl-3 text-left transition-all duration-150 ${
        dragOver ? 'ring-2 ring-indigo-500/60' : ''
      }`}
    >
      {/* Win11-style 2x2 Thumbnail Grid */}
      <div
        className="relative flex h-12 w-12 shrink-0 items-center justify-center rounded-xl p-1 shadow-inner"
        style={{
          background: 'var(--input-bg)',
          border: '1px solid var(--divider)',
        }}
      >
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
          <FolderOpen className="h-5 w-5 opacity-50" style={{ color: 'var(--text-subtle)' }} />
        )}

        {busyCount > 0 ? (
          <span
            title={`${busyCount} 个任务运行中`}
            className="absolute -top-1 -right-1 flex h-3 w-3 items-center justify-center"
          >
            <span className="absolute inline-flex h-full w-full animate-ping rounded-full bg-amber-400 opacity-75" />
            <span className="relative inline-flex h-2.5 w-2.5 rounded-full bg-amber-400 ring-2 ring-black/40" />
          </span>
        ) : runningCount > 0 ? (
          <span
            title={`${runningCount} 个运行中`}
            className="absolute -top-1 -right-1 h-2.5 w-2.5 rounded-full bg-emerald-400 ring-2 ring-black/40"
          />
        ) : null}
      </div>

      {/* Folder Name & Count */}
      <div className="min-w-0 flex-1">
        <div
          className="truncate text-sm font-semibold transition group-hover:text-indigo-400"
          style={{ color: 'var(--text-primary)' }}
        >
          {folder.name}
        </div>
        <div
          className="mt-0.5 flex items-center gap-1.5 text-[11px]"
          style={{ color: 'var(--text-muted)' }}
        >
          <span>{agents.length} 个软件</span>
          {runningCount > 0 && (
            <span
              className="font-medium"
              style={{ color: busyCount > 0 ? 'var(--status-busy)' : 'var(--status-running)' }}
            >
              · {runningCount} 运行中
              {busyCount > 0 ? ` (${busyCount} 忙碌)` : ''}
            </span>
          )}
        </div>
      </div>
    </button>
  );
}
