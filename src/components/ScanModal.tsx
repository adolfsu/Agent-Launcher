import { open } from '@tauri-apps/plugin-dialog';
import { CheckCircle2, FolderPlus, Loader2, RefreshCw, Trash2, X } from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import type { ScanCandidate, ScanReport } from '../types/agent';

type DirectoryChange = { path: string; remove: boolean };

interface ScanModalProps {
  preferredPath?: string;
  scanDirs: string[];
  onUpdateScanDirs: (dirs: string[]) => Promise<void>;
  onScan: () => Promise<ScanReport>;
  onImport: (candidates: ScanCandidate[]) => Promise<void>;
  onClose: () => void;
}

export function ScanModal({
  preferredPath,
  scanDirs,
  onUpdateScanDirs,
  onScan,
  onImport,
  onClose,
}: ScanModalProps) {
  const [loading, setLoading] = useState(true);
  const [candidates, setCandidates] = useState<ScanCandidate[]>([]);
  const [selected, setSelected] = useState<Record<string, boolean>>({});
  const [importing, setImporting] = useState(false);

  const [writeError, setWriteError] = useState<{ message: string; retry?: DirectoryChange } | null>(null);
  const [editingDirs, setEditingDirs] = useState(false);
  const pending = editingDirs || importing || loading;
  const [error, setError] = useState('');
  const [warnings, setWarnings] = useState<string[]>([]);
  const sequence = useRef(0);
  const runScan = useCallback(async () => {
    const request = ++sequence.current;
    setError('');
    setWriteError(null);
    setWarnings([]);
    setLoading(true);
    try {
      const { candidates: list, warnings: issues } = await onScan();
      if (request !== sequence.current) return;
      setWarnings(issues);
      const target = preferredPath
        ? list.find((c) => c.executable_path.toLowerCase() === preferredPath.toLowerCase())
        : undefined;
      if (preferredPath && !target) setError('未扫描到所选程序的原路径，可添加其安装目录后重新扫描。');
      setCandidates(target ? [target, ...list.filter((c) => c !== target)] : list);
      const initSelected: Record<string, boolean> = {};
      list.forEach((c) => {
        if (!c.already_added && (!preferredPath || c === target)) {
          initSelected[c.executable_path] = true;
        }
      });
      setSelected(initSelected);
    } catch (e) {
      if (request === sequence.current) { setError(String(e)); setCandidates([]); setSelected({}); }
    } finally {
      if (request === sequence.current) setLoading(false);
    }
  }, [onScan, preferredPath]);

  useEffect(() => {
    let active = true;
    void Promise.resolve().then(() => { if (active) void runScan(); });
    return () => { active = false; };
  }, [runScan]);

  const updateDirs = async (change?: DirectoryChange) => {
    if (pending) return;
    setEditingDirs(true);
    try {
      if (!change) {
        const path = await open({ directory: true, multiple: false, title: '添加自定义扫描目录' });
        if (typeof path !== 'string') return;
        change = { path, remove: false };
      }
      setWriteError(null);
      const { path, remove } = change;
      if (scanDirs.includes(path) !== remove) return;
      await onUpdateScanDirs(remove ? scanDirs.filter((d) => d !== path) : [...scanDirs, path]);
      await runScan();
    } catch (e) {
      setWriteError({ message: '扫描目录更新失败。' + String(e), retry: change });
    } finally {
      setEditingDirs(false);
    }
  };

  const handleImport = async () => {
    const chosen = candidates.filter((c) => !c.already_added && selected[c.executable_path]);
    if (chosen.length === 0) {
      onClose();
      return;
    }
    if (pending) return;
    setWriteError(null);
    setImporting(true);
    try {
      await onImport(chosen);
      onClose();
    } catch (e) {
      setWriteError({ message: '导入失败，已保留选择。' + String(e) });
    } finally {
      setImporting(false);
    }
  };

  const newCount = candidates.filter((c) => !c.already_added && selected[c.executable_path]).length;

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4 backdrop-blur-sm">
      <div className="theme-modal-surface animate-modal-spring flex max-h-[85vh] w-full max-w-2xl flex-col rounded-2xl border border-slate-800 bg-slate-900 p-6 shadow-2xl">
        <div className="flex items-center justify-between">
          <div>
            <h2 className="text-lg font-semibold text-slate-100">扫描本机软件</h2>
            <p className="mt-0.5 text-xs text-slate-400">
              自动识别开始菜单、Microsoft Store、系统 PATH 及自定义目录中的 Agent 和中转软件
            </p>
          </div>
          <button
            disabled={editingDirs || importing} onClick={onClose}
            className="rounded-lg p-1.5 text-slate-400 hover:bg-slate-800 hover:text-slate-200"
          >
            <X className="h-5 w-5" />
          </button>
        </div>

        {/* Scan Dirs */}
        <div className="mt-4 rounded-xl border border-slate-800 bg-slate-950/60 p-3">
          <div className="flex items-center justify-between">
            <span className="text-xs font-medium text-slate-300">扫描目录</span>
            <div className="flex items-center gap-2">
              <button
                disabled={pending} onClick={() => void updateDirs()}
                className="inline-flex items-center gap-1 rounded-lg bg-slate-800 px-2.5 py-1 text-xs text-slate-200 hover:bg-slate-700"
              >
                <FolderPlus className="h-3.5 w-3.5" />
                添加目录
              </button>
              <button
                disabled={pending}
                onClick={runScan}
                className="inline-flex items-center gap-1 rounded-lg bg-indigo-600/20 px-2.5 py-1 text-xs text-indigo-300 hover:bg-indigo-600/30 disabled:opacity-50"
              >
                <RefreshCw className={`h-3.5 w-3.5 ${loading ? 'animate-spin' : ''}`} />
                重新扫描
              </button>
            </div>
          </div>
          <div className="mt-2 flex flex-wrap gap-1.5">
            {scanDirs.map((dir) => (
              <span
                key={dir}
                className="inline-flex items-center gap-1.5 rounded-lg border border-slate-800 bg-slate-900 px-2 py-1 font-mono text-[11px] text-slate-300"
              >
                {dir}
                <button
                  disabled={pending} onClick={() => void updateDirs({ path: dir, remove: true })}
                  className="text-slate-500 hover:text-rose-400"
                  title="移除目录"
                >
                  <Trash2 className="h-3 w-3" />
                </button>
              </span>
            ))}
          </div>
        </div>

        {writeError && (
          <div role="alert" className="mt-3 break-all text-xs text-rose-300">
            {writeError.message}
            {writeError.retry && (
              <button
                disabled={pending}
                onClick={() => void updateDirs(writeError.retry)}
                className="ml-2 text-indigo-300 underline disabled:opacity-50"
              >
                重试{writeError.retry.remove ? '移除' : '添加'} {writeError.retry.path}
              </button>
            )}
          </div>
        )}

        {/* Candidates List */}
        <div className="mt-4 flex-1 space-y-2 overflow-y-auto pr-1">
          {warnings.length > 0 && <p role="status" className="text-xs text-amber-300">部分来源未完成：{warnings.join('；')}</p>}
          {error && <p role="alert" className="text-xs text-rose-300">{error}</p>}
          {loading ? (
            <div className="flex flex-col items-center justify-center py-14 text-slate-400">
              <Loader2 className="h-7 w-7 animate-spin text-indigo-400" />
              <p className="mt-2 text-xs">正在扫描开始菜单、应用商店和系统目录...</p>
            </div>
          ) : error || (warnings.length > 0 && !candidates.length) ? null : candidates.length === 0 ? (
            <div className="py-12 text-center text-xs text-slate-400">
              未检测到内置特征库中的 Agent，你可以点击“添加目录”或使用“手动添加”。
            </div>
          ) : (
            candidates.map((cand) => (
              <label
                key={`${cand.signature_id ?? cand.name}-${cand.executable_path}`}
                className={`flex items-center justify-between gap-3 rounded-xl border p-3 transition ${
                  cand.already_added
                    ? 'border-slate-800/60 bg-slate-950/30 opacity-65'
                    : 'cursor-pointer border-slate-800 bg-slate-950/70 hover:border-indigo-500/40'
                }`}
              >
                <div className="flex min-w-0 items-center gap-3">
                  {cand.already_added ? (
                    <CheckCircle2 className="h-4 w-4 shrink-0 text-emerald-400" />
                  ) : (
                    <input
                      type="checkbox"
                      disabled={pending}
                      checked={Boolean(selected[cand.executable_path])}
                      onChange={(e) =>
                        setSelected((prev) => ({
                          ...prev,
                          [cand.executable_path]: e.target.checked,
                        }))
                      }
                      className="h-4 w-4 rounded border-slate-600 accent-indigo-500"
                    />
                  )}
                  <div className="min-w-0">
                    <div className="flex items-center gap-2">
                      <span className="text-sm font-medium text-slate-100">{cand.name}</span>
                      <span className="rounded bg-slate-800 px-1.5 py-0.5 text-[10px] text-slate-300">
                        {cand.source}
                      </span>
                    </div>
                    <p className="truncate font-mono text-[11px] text-slate-500">
                      {cand.executable_path}
                    </p>
                  </div>
                </div>
                <span className="shrink-0 text-xs text-slate-400">
                  {cand.already_added ? '已添加' : '可导入'}
                </span>
              </label>
            ))
          )}
        </div>

        <div className="mt-4 flex justify-end gap-2 border-t border-slate-800 pt-4">
          <button
            disabled={editingDirs || importing} onClick={onClose}
            className="rounded-xl border border-slate-700 px-4 py-2 text-xs font-medium text-slate-300 hover:bg-slate-800"
          >
            关闭
          </button>
          <button
            disabled={pending || newCount === 0}
            onClick={handleImport}
            className="rounded-xl bg-indigo-600 px-5 py-2 text-xs font-medium text-white hover:bg-indigo-500 disabled:opacity-50"
          >
            {importing ? '导入中...' : `导入选中项 (${newCount})`}
          </button>
        </div>
      </div>
    </div>
  );
}
