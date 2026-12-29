import { open } from '@tauri-apps/plugin-dialog';
import { FolderSearch, X } from 'lucide-react';
import { useState } from 'react';
import type { AgentEntry, AgentKind, LaunchMode } from '../types/agent';

interface AddEditModalProps {
  initial?: AgentEntry | null;
  onClose: () => void;
  onSave: (agent: AgentEntry) => Promise<void>;
}

export function AddEditModal({ initial, onClose, onSave }: AddEditModalProps) {
  const [name, setName] = useState(initial?.name ?? '');
  const [kind, setKind] = useState<AgentKind>(initial?.kind ?? 'desktop');
  const [launchMode, setLaunchMode] = useState<LaunchMode>(initial?.launch_mode ?? 'executable');
  const [executablePath, setExecutablePath] = useState(initial?.executable_path ?? '');
  const [args, setArgs] = useState(initial?.args ?? '');
  const [workingDir, setWorkingDir] = useState(initial?.working_dir ?? '');
  const [processNames, setProcessNames] = useState(initial?.process_names.join(', ') ?? '');
  const [description, setDescription] = useState(initial?.description ?? '');
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState('');
  const isScript = (path: string) => /\.(cmd|bat|ps1)$/i.test(path.trim());

  const pickExecutable = async () => {
    const selected = await open({
      multiple: false,
      title: '选择 Agent 可执行文件或脚本',
      filters: [
        { name: '可执行文件', extensions: ['exe', 'cmd', 'bat', 'ps1'] },
        { name: '所有文件', extensions: ['*'] },
      ],
    });
    if (typeof selected === 'string') {
      setExecutablePath(selected);
      if (isScript(selected)) setLaunchMode('cli_terminal');
      setSaveError('');
      const fileName = selected.split(/[/\\]/).pop() ?? '';
      if (!name.trim() && fileName) {
        setName(fileName.replace(/\.(exe|cmd|bat|ps1)$/i, ''));
      }
      if (!processNames.trim() && fileName.toLowerCase().endsWith('.exe')) {
        setProcessNames(fileName);
      }
    }
  };

  const pickWorkingDir = async () => {
    const selected = await open({
      directory: true,
      multiple: false,
      title: '选择默认工作目录',
    });
    if (typeof selected === 'string') {
      setWorkingDir(selected);
    }
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!name.trim() || !executablePath.trim()) return;
    if (saving) return;
    if (launchMode === 'executable' && isScript(executablePath)) {
      setSaveError('脚本需要选择「终端中启动 (CLI)」');
      return;
    }
    setSaveError('');
    setSaving(true);
    try {
      const parsedProcs = processNames
        .split(',')
        .map((s) => s.trim())
        .filter(Boolean);
      const normalizePath = (path: string) => path.trim().replaceAll('/', '\\').toLowerCase();
      const retargeted = Boolean(initial && (initial.launch_mode !== launchMode ||
        normalizePath(initial.executable_path) !== normalizePath(executablePath)));
      const inheritedNames = initial?.is_auto_detected && processNames === initial.process_names.join(', ');
      await onSave({
        id: initial?.id ?? '',
        name: name.trim(),
        signature_id: retargeted ? null : initial?.signature_id ?? null,
        kind,
        launch_mode: launchMode,
        executable_path: executablePath.trim(),
        args: args.trim(),
        working_dir: workingDir.trim() ? workingDir.trim() : null,
        process_names: retargeted && inheritedNames ? [] : parsedProcs,
        description: description.trim(),
        tags: initial?.tags ?? [],
        pinned: initial?.pinned ?? false,
        is_auto_detected: !retargeted && (initial?.is_auto_detected ?? false),
      });
      onClose();
    } catch (e) {
      setSaveError('保存失败，请检查后重试。' + String(e));
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4 backdrop-blur-sm">
      <div className="theme-modal-surface animate-modal-spring max-h-[92vh] w-full max-w-lg overflow-y-auto rounded-2xl border border-slate-800 bg-slate-900 p-6 shadow-2xl">
        <div className="flex items-center justify-between">
          <h2 className="text-lg font-semibold text-slate-100">
            {initial ? '编辑 Agent' : '手动添加 Agent'}
          </h2>
          <button
            disabled={saving} onClick={onClose}
            className="rounded-lg p-1.5 text-slate-400 hover:bg-slate-800 hover:text-slate-200"
          >
            <X className="h-5 w-5" />
          </button>
        </div>

        <form onSubmit={handleSubmit} className="mt-4 space-y-3.5 text-sm">
          <div>
            <label className="mb-1 block text-xs font-medium text-slate-400">名称 *</label>
            <input
              required
              value={name}
              onChange={(e) => setName(e.target.value)}
              placeholder="例如：Claude Code / WorkBuddy"
              className="w-full rounded-xl border border-slate-700 bg-slate-950 px-3 py-2 text-slate-100 outline-none focus:border-indigo-500"
            />
          </div>

          <div className="grid grid-cols-2 gap-3">
            <div>
              <label className="mb-1 block text-xs font-medium text-slate-400">类型</label>
              <select
                value={kind}
                onChange={(e) => {
                  const val = e.target.value as AgentKind;
                  setKind(val);
                  if (val === 'cli') setLaunchMode('cli_terminal');
                  else if (val === 'desktop' || val === 'router' || val === 'vpn') setLaunchMode('executable');
                }}
                className="w-full rounded-xl border border-slate-700 bg-slate-950 px-3 py-2 text-slate-100 outline-none focus:border-indigo-500"
              >
                <option value="desktop">桌面端</option>
                <option value="cli">CLI 命令行</option>
                <option value="service">本地服务</option>
                <option value="router">中转 / 路由</option>
                <option value="vpn">VPN / 代理</option>
                <option value="custom">自定义</option>
              </select>
            </div>
            <div>
              <label className="mb-1 block text-xs font-medium text-slate-400">启动方式</label>
              <select
                value={launchMode}
                onChange={(e) => setLaunchMode(e.target.value as LaunchMode)}
                className="w-full rounded-xl border border-slate-700 bg-slate-950 px-3 py-2 text-slate-100 outline-none focus:border-indigo-500"
              >
                <option value="executable">直接启动程序 (.exe)</option>
                <option value="cli_terminal">终端中启动 (CLI)</option>
                <option value="appx">Windows 商店应用</option>
                <option value="command">自定义命令</option>
              </select>
            </div>
          </div>

          <div>
            <label className="mb-1 block text-xs font-medium text-slate-400">
              程序路径 / 命令 *
            </label>
            <div className="flex gap-2">
              <input
                required
                value={executablePath}
                onChange={(e) => {
                  setExecutablePath(e.target.value);
                  if (launchMode === 'executable' && isScript(e.target.value)) setLaunchMode('cli_terminal');
                }}
                placeholder="例如：C:\Program Files\...\Agent.exe 或 agy"
                className="flex-1 rounded-xl border border-slate-700 bg-slate-950 px-3 py-2 font-mono text-xs text-slate-100 outline-none focus:border-indigo-500"
              />
              <button
                type="button"
                onClick={pickExecutable}
                className="inline-flex items-center gap-1 rounded-xl border border-slate-700 bg-slate-800 px-3 py-2 text-xs text-slate-200 hover:bg-slate-700"
              >
                <FolderSearch className="h-4 w-4" />
                浏览
              </button>
            </div>
          </div>

          <div className="grid grid-cols-2 gap-3">
            <div>
              <label className="mb-1 block text-xs font-medium text-slate-400">启动参数 (可选)</label>
              <input
                value={args}
                onChange={(e) => setArgs(e.target.value)}
                placeholder="例如：--port 3000"
                className="w-full rounded-xl border border-slate-700 bg-slate-950 px-3 py-2 font-mono text-xs text-slate-100 outline-none focus:border-indigo-500"
              />
            </div>
            <div>
              <label className="mb-1 block text-xs font-medium text-slate-400">
                状态识别进程名 (可选)
              </label>
              <input
                value={processNames}
                onChange={(e) => setProcessNames(e.target.value)}
                placeholder="例如：WorkBuddy.exe"
                className="w-full rounded-xl border border-slate-700 bg-slate-950 px-3 py-2 font-mono text-xs text-slate-100 outline-none focus:border-indigo-500"
              />
            </div>
          </div>

          <div>
            <label className="mb-1 block text-xs font-medium text-slate-400">默认工作目录 (可选)</label>
            <div className="flex gap-2">
              <input
                value={workingDir}
                onChange={(e) => setWorkingDir(e.target.value)}
                placeholder="留空则使用默认路径"
                className="flex-1 rounded-xl border border-slate-700 bg-slate-950 px-3 py-2 font-mono text-xs text-slate-100 outline-none focus:border-indigo-500"
              />
              <button
                type="button"
                onClick={pickWorkingDir}
                className="rounded-xl border border-slate-700 bg-slate-800 px-3 py-2 text-xs text-slate-200 hover:bg-slate-700"
              >
                选择目录
              </button>
            </div>
          </div>

          <div>
            <label className="mb-1 block text-xs font-medium text-slate-400">个人备注 (可选)</label>
            <textarea
              rows={2}
              value={description}
              onChange={(e) => setDescription(e.target.value)}
              placeholder="记一下这个 Agent 平时用来做什么..."
              className="w-full resize-none rounded-xl border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-slate-100 outline-none focus:border-indigo-500"
            />
          </div>

          {saveError && <p role="alert" className="break-all text-xs text-rose-300">{saveError}</p>}
          <div className="flex justify-end gap-2 pt-2">
            <button
              type="button"
              disabled={saving} onClick={onClose}
              className="rounded-xl border border-slate-700 px-4 py-2 text-xs font-medium text-slate-300 hover:bg-slate-800"
            >
              取消
            </button>
            <button
              type="submit"
              disabled={saving}
              className="rounded-xl bg-indigo-600 px-5 py-2 text-xs font-medium text-white hover:bg-indigo-500 disabled:opacity-50"
            >
              {saving ? '保存中...' : '保存'}
            </button>
          </div>
        </form>
      </div>
    </div>
  );
}
