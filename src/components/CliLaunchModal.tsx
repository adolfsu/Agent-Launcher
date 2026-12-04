import { open } from '@tauri-apps/plugin-dialog';
import { FolderOpen, Terminal, X } from 'lucide-react';
import { useState } from 'react';
import type { AgentEntry } from '../types/agent';

interface CliLaunchModalProps {
  agent: AgentEntry;
  recentDirs: string[];
  onLaunch: (dir: string) => Promise<void>;
  onClose: () => void;
}

export function CliLaunchModal({
  agent,
  recentDirs,
  onLaunch,
  onClose,
}: CliLaunchModalProps) {
  const [dir, setDir] = useState(agent.working_dir || recentDirs[0] || '');
  const [launching, setLaunching] = useState(false);

  const pickFolder = async () => {
    const selected = await open({
      directory: true,
      multiple: false,
      title: `为 ${agent.name} 选择项目工作目录`,
    });
    if (typeof selected === 'string') {
      setDir(selected);
    }
  };

  const handleLaunch = async () => {
    setLaunching(true);
    try {
      await onLaunch(dir.trim());
      onClose();
    } finally {
      setLaunching(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4 backdrop-blur-sm">
      <div className="w-full max-w-md rounded-2xl border border-slate-800 bg-slate-900 p-6 shadow-2xl">
        <div className="flex items-center justify-between">
          <div className="flex items-center gap-2">
            <Terminal className="h-5 w-5 text-indigo-400" />
            <h2 className="text-base font-semibold text-slate-100">启动 {agent.name}</h2>
          </div>
          <button
            onClick={onClose}
            className="rounded-lg p-1.5 text-slate-400 hover:bg-slate-800 hover:text-slate-200"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <p className="mt-2 text-xs text-slate-400">
          请选择要在哪个项目目录下打开命令行终端：
        </p>

        <div className="mt-3 flex gap-2">
          <input
            value={dir}
            onChange={(e) => setDir(e.target.value)}
            placeholder="例如：C:\Projects\my-app"
            className="flex-1 rounded-xl border border-slate-700 bg-slate-950 px-3 py-2 font-mono text-xs text-slate-100 outline-none focus:border-indigo-500"
          />
          <button
            type="button"
            onClick={pickFolder}
            className="inline-flex items-center gap-1 rounded-xl border border-slate-700 bg-slate-800 px-3 py-2 text-xs text-slate-200 hover:bg-slate-700"
          >
            <FolderOpen className="h-4 w-4" />
            选择
          </button>
        </div>

        {recentDirs.length > 0 && (
          <div className="mt-3">
            <span className="text-[11px] text-slate-500">最近使用目录</span>
            <div className="mt-1.5 flex flex-col gap-1">
              {recentDirs.slice(0, 4).map((d) => (
                <button
                  key={d}
                  type="button"
                  onClick={() => setDir(d)}
                  className={`truncate rounded-lg border px-2.5 py-1.5 text-left font-mono text-[11px] transition ${
                    dir === d
                      ? 'border-indigo-500/50 bg-indigo-500/15 text-indigo-200'
                      : 'border-slate-800 bg-slate-950/60 text-slate-400 hover:border-slate-700 hover:text-slate-200'
                  }`}
                >
                  {d}
                </button>
              ))}
            </div>
          </div>
        )}

        <div className="mt-5 flex justify-end gap-2">
          <button
            onClick={onClose}
            className="rounded-xl border border-slate-700 px-4 py-2 text-xs font-medium text-slate-300 hover:bg-slate-800"
          >
            取消
          </button>
          <button
            disabled={launching}
            onClick={handleLaunch}
            className="rounded-xl bg-indigo-600 px-5 py-2 text-xs font-medium text-white hover:bg-indigo-500 disabled:opacity-50"
          >
            {launching ? '启动中...' : '打开终端并启动'}
          </button>
        </div>
      </div>
    </div>
  );
}
