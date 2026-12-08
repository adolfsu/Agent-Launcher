import { open } from '@tauri-apps/plugin-dialog';
import { FolderOpen, Terminal, X } from 'lucide-react';
import { useEffect, useState } from 'react';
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
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && !launching) {
        onClose();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [launching, onClose]);

  const updateDir = (value: string) => {
    setDir(value);
    if (error) setError(null);
  };

  const pickFolder = async () => {
    const selected = await open({
      directory: true,
      multiple: false,
      title: `为 ${agent.name} 选择项目工作目录`,
    });
    if (typeof selected === 'string') {
      updateDir(selected);
    }
  };

  const handleLaunch = async () => {
    if (launching) return;
    setLaunching(true);
    setError(null);
    try {
      await onLaunch(dir.trim());
      onClose();
    } catch (e) {
      setError(String(e));
    } finally {
      setLaunching(false);
    }
  };

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-labelledby="cli-launch-title"
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4 backdrop-blur-sm"
    >
      <div className="theme-modal-surface animate-modal-spring w-full max-w-md rounded-2xl border border-slate-800 bg-slate-900 p-6 shadow-2xl">
        <div className="flex items-center justify-between">
          <div className="flex items-center gap-2">
            <Terminal className="h-5 w-5 text-indigo-400" />
            <h2 id="cli-launch-title" className="text-base font-semibold text-slate-100">
              启动 {agent.name}
            </h2>
          </div>
          <button
            type="button"
            onClick={onClose}
            disabled={launching}
            aria-label="关闭"
            className="rounded-lg p-1.5 text-slate-400 hover:bg-slate-800 hover:text-slate-200 disabled:opacity-40"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <p className="mt-2 text-xs text-slate-400">
          请选择要在哪个项目目录下打开命令行终端（留空则使用默认用户目录）：
        </p>

        <div className="mt-3 flex gap-2">
          <input
            value={dir}
            onChange={(e) => updateDir(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter') {
                e.preventDefault();
                void handleLaunch();
              }
            }}
            placeholder="例如：C:\Projects\my-app"
            aria-invalid={Boolean(error)}
            className={`flex-1 rounded-xl border bg-slate-950 px-3 py-2 font-mono text-xs text-slate-100 outline-none transition ${
              error
                ? 'border-rose-500/70 focus:border-rose-400'
                : 'border-slate-700 focus:border-indigo-500'
            }`}
          />
          <button
            type="button"
            disabled={launching}
            onClick={() => void pickFolder()}
            className="inline-flex items-center gap-1 rounded-xl border border-slate-700 bg-slate-800 px-3 py-2 text-xs text-slate-200 hover:bg-slate-700 disabled:opacity-50"
          >
            <FolderOpen className="h-4 w-4" />
            选择
          </button>
        </div>

        {error && (
          <p
            role="alert"
            className="mt-2.5 rounded-lg border border-rose-500/30 bg-rose-500/15 px-3 py-2 text-xs break-words text-rose-200"
          >
            {error}
          </p>
        )}

        {recentDirs.length > 0 && (
          <div className="mt-3">
            <span className="text-[11px] text-slate-500">最近使用目录</span>
            <div className="mt-1.5 flex flex-col gap-1">
              {recentDirs.slice(0, 4).map((d) => (
                <button
                  key={d}
                  type="button"
                  disabled={launching}
                  onClick={() => updateDir(d)}
                  className={`truncate rounded-lg border px-2.5 py-1.5 text-left font-mono text-[11px] transition disabled:opacity-50 ${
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
            type="button"
            disabled={launching}
            onClick={onClose}
            className="rounded-xl border border-slate-700 px-4 py-2 text-xs font-medium text-slate-300 hover:bg-slate-800 disabled:opacity-50"
          >
            取消
          </button>
          <button
            type="button"
            disabled={launching}
            onClick={() => void handleLaunch()}
            className="rounded-xl bg-indigo-600 px-5 py-2 text-xs font-medium text-white hover:bg-indigo-500 disabled:opacity-50"
          >
            {launching ? '启动中...' : '打开终端并启动'}
          </button>
        </div>
      </div>
    </div>
  );
}
