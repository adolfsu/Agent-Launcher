import { Check, FolderOpen, Pencil, Plus, Trash2, X } from 'lucide-react';
import { useState } from 'react';
import type { AgentEntry, AgentFolder, AgentStatus } from '../types/agent';
import { AgentTile } from './AgentTile';

interface FolderModalProps {
  folder: AgentFolder;
  folderAgents: AgentEntry[];
  ungroupedAgents: AgentEntry[];
  allFolders: AgentFolder[];
  statuses: Record<string, AgentStatus>;
  whitelistIds: Set<string>;
  getIcon: (agent: AgentEntry) => { src: string; inherited: boolean } | null;
  busyIds: Record<string, boolean>;
  onClose: () => void;
  onRename: (folderId: string, nextName: string) => Promise<boolean> | boolean | void;
  onDissolve: (folderId: string) => Promise<boolean> | boolean | void;
  onMoveToFolder: (agentId: string, folderId: string | null) => void;
  onPrimaryClick: (agent: AgentEntry) => void;
  onSecondaryClick: (agent: AgentEntry) => void;
  onStart: (agent: AgentEntry, admin?: boolean) => void;
  onStop: (agent: AgentEntry, force: boolean) => void;
  onRestart: (agent: AgentEntry) => void;
  onWindow: (agent: AgentEntry, show: boolean) => void;
  onTogglePin: (agent: AgentEntry) => void;
  onToggleWhitelist: (agent: AgentEntry) => void;
  onEdit: (agent: AgentEntry) => void;
  onDelete: (agent: AgentEntry) => void;
  onOpenFolder: (agent: AgentEntry) => void;
}

export function FolderModal({
  folder,
  folderAgents,
  ungroupedAgents,
  allFolders,
  statuses,
  whitelistIds,
  getIcon,
  busyIds,
  onClose,
  onRename,
  onDissolve,
  onMoveToFolder,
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
}: FolderModalProps) {
  const [editingName, setEditingName] = useState(false);
  const [nameDraft, setNameDraft] = useState(folder.name);
  const [renaming, setRenaming] = useState(false);
  const [dissolving, setDissolving] = useState(false);
  const [addingOpen, setAddingOpen] = useState(false);

  const commitRename = async () => {
    if (renaming) return;
    const trimmed = nameDraft.trim();
    if (!trimmed) return;
    if (trimmed === folder.name) {
      setNameDraft(folder.name);
      setEditingName(false);
      return;
    }
    setRenaming(true);
    try {
      const ok = await onRename(folder.id, trimmed);
      if (ok !== false) {
        setEditingName(false);
      }
    } finally {
      setRenaming(false);
    }
  };

  const handleDissolve = async () => {
    if (dissolving) return;
    setDissolving(true);
    try {
      const ok = await onDissolve(folder.id);
      if (ok !== false) {
        onClose();
      }
    } finally {
      setDissolving(false);
    }
  };

  return (
    <div
      className="fixed inset-0 z-40 flex items-center justify-center bg-black/65 p-5 backdrop-blur-sm"
      onClick={onClose}
    >
      <div
        className="theme-modal-surface animate-modal-spring flex max-h-[82vh] w-full max-w-4xl flex-col rounded-3xl border border-slate-700/80 bg-slate-900/95 shadow-2xl backdrop-blur"
        onClick={(e) => e.stopPropagation()}
      >
        {/* Header */}
        <div className="flex items-center justify-between gap-3 border-b border-slate-800 px-6 py-4">
          <div className="flex min-w-0 items-center gap-2.5">
            <div className="flex h-9 w-9 shrink-0 items-center justify-center rounded-xl bg-indigo-500/15 text-indigo-300 ring-1 ring-indigo-500/30">
              <FolderOpen className="h-4.5 w-4.5" />
            </div>

            {editingName ? (
              <div className="flex items-center gap-1.5">
                <input
                  autoFocus
                  value={nameDraft}
                  onChange={(e) => setNameDraft(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') void commitRename();
                    if (e.key === 'Escape' && !renaming) {
                      setNameDraft(folder.name);
                      setEditingName(false);
                    }
                  }}
                  disabled={renaming}
                  className="rounded-lg border border-indigo-500 bg-slate-950 px-2.5 py-1 text-sm font-semibold text-slate-100 outline-none disabled:opacity-60"
                />
                <button
                  type="button"
                  disabled={renaming || !nameDraft.trim()}
                  onClick={() => void commitRename()}
                  className="rounded-lg bg-indigo-600 p-1.5 text-white hover:bg-indigo-500 disabled:opacity-50"
                >
                  <Check className="h-3.5 w-3.5" />
                </button>
              </div>
            ) : (
              <div className="flex items-center gap-2">
                <h2 className="truncate text-base font-semibold text-slate-100">{folder.name}</h2>
                <span className="rounded-md bg-slate-800 px-1.5 py-0.5 font-mono text-[11px] text-slate-400">
                  {folderAgents.length}
                </span>
                <button
                  type="button"
                  onClick={() => {
                    setNameDraft(folder.name);
                    setEditingName(true);
                  }}
                  title="重命名文件夹"
                  className="rounded-lg p-1 text-slate-400 hover:bg-slate-800 hover:text-slate-200"
                >
                  <Pencil className="h-3.5 w-3.5" />
                </button>
              </div>
            )}
          </div>

          <div className="flex items-center gap-1.5">
            {ungroupedAgents.length > 0 && (
              <button
                type="button"
                onClick={() => setAddingOpen((v) => !v)}
                className="inline-flex items-center gap-1 rounded-xl border border-slate-700 bg-slate-800/80 px-2.5 py-1.5 text-xs font-medium text-slate-200 transition hover:border-indigo-500/50 hover:bg-slate-800"
              >
                <Plus className="h-3.5 w-3.5 text-indigo-400" />
                添加软件
              </button>
            )}
            <button
              type="button"
              disabled={dissolving}
              onClick={() => void handleDissolve()}
              title="解散文件夹（不会删除里面的软件）"
              className="inline-flex items-center gap-1 rounded-xl border border-slate-800 px-2.5 py-1.5 text-xs text-slate-400 transition hover:border-rose-500/40 hover:bg-rose-500/10 hover:text-rose-300 disabled:opacity-50"
            >
              <Trash2 className="h-3.5 w-3.5" />
              解散
            </button>
            <button
              type="button"
              onClick={onClose}
              className="rounded-lg p-1.5 text-slate-400 hover:bg-slate-800 hover:text-slate-200"
            >
              <X className="h-4.5 w-4.5" />
            </button>
          </div>
        </div>

        {/* Optional Quick-Add Strip */}
        {addingOpen && ungroupedAgents.length > 0 && (
          <div className="border-b border-slate-800 bg-slate-950/60 px-6 py-3">
            <div className="mb-2 text-[11px] font-medium text-slate-400">
              点击将未分组软件移入「{folder.name}」：
            </div>
            <div className="flex flex-wrap gap-1.5">
              {ungroupedAgents.map((a) => (
                <button
                  key={a.id}
                  type="button"
                  onClick={() => onMoveToFolder(a.id, folder.id)}
                  className="inline-flex items-center gap-1 rounded-lg border border-slate-700 bg-slate-900 px-2.5 py-1 text-xs text-slate-200 transition hover:border-indigo-500 hover:bg-indigo-600/20 hover:text-indigo-200"
                >
                  <Plus className="h-3 w-3 text-indigo-400" />
                  {a.name}
                </button>
              ))}
            </div>
          </div>
        )}

        {/* Agents Grid */}
        <div className="flex-1 overflow-y-auto p-6">
          {folderAgents.length === 0 ? (
            <div className="rounded-2xl border border-dashed border-slate-800 py-12 text-center text-xs text-slate-500">
              该文件夹暂无软件，可点击右上角“添加软件”或直接拖拽图标到文件夹上。
            </div>
          ) : (
            <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-3">
              {folderAgents.map((agent) => (
                <AgentTile
                  key={agent.id}
                  agent={agent}
                  status={statuses[agent.id]}
                  icon={getIcon(agent)}
                  busy={Boolean(busyIds[agent.id])}
                  whitelisted={whitelistIds.has(agent.id)}
                  folders={allFolders}
                  currentFolderId={folder.id}
                  onPrimaryClick={onPrimaryClick}
                  onSecondaryClick={onSecondaryClick}
                  onStart={onStart}
                  onStop={onStop}
                  onRestart={onRestart}
                  onWindow={onWindow}
                  onTogglePin={onTogglePin}
                  onToggleWhitelist={onToggleWhitelist}
                  onEdit={onEdit}
                  onDelete={onDelete}
                  onOpenFolder={onOpenFolder}
                  onMoveToFolder={onMoveToFolder}
                />
              ))}
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
