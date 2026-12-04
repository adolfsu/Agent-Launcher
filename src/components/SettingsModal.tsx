import { invoke } from '@tauri-apps/api/core';
import { Keyboard, RotateCcw, Settings, Trash2, X } from 'lucide-react';
import { useEffect, useState } from 'react';

interface SettingsModalProps {
  currentShortcut: string | null;
  onSaveShortcut: (shortcut: string | null) => Promise<void>;
  onClose: () => void;
}

const DEFAULT_SHORTCUT = 'Alt+Shift+A';

const PRESET_SHORTCUTS = [
  'Alt+Shift+A',
  'Ctrl+Alt+A',
  'Ctrl+Shift+Space',
  'Alt+Space',
];

const CODE_TO_KEY: Record<string, string> = {
  Space: 'Space',
  Tab: 'Tab',
  Enter: 'Enter',
  Backspace: 'Backspace',
  Delete: 'Delete',
  Insert: 'Insert',
  Home: 'Home',
  End: 'End',
  PageUp: 'PageUp',
  PageDown: 'PageDown',
  ArrowUp: 'Up',
  ArrowDown: 'Down',
  ArrowLeft: 'Left',
  ArrowRight: 'Right',
  Backquote: 'Backquote',
  Minus: 'Minus',
  Equal: 'Equal',
  BracketLeft: 'BracketLeft',
  BracketRight: 'BracketRight',
  Backslash: 'Backslash',
  Semicolon: 'Semicolon',
  Quote: 'Quote',
  Comma: 'Comma',
  Period: 'Period',
  Slash: 'Slash',
};

function mapKeyEventToShortcut(e: KeyboardEvent): { shortcut?: string; error?: string } {
  const ignoredCodes = new Set([
    'ControlLeft',
    'ControlRight',
    'AltLeft',
    'AltRight',
    'ShiftLeft',
    'ShiftRight',
    'MetaLeft',
    'MetaRight',
  ]);
  if (ignoredCodes.has(e.code)) {
    return {};
  }

  let mainKey = '';
  if (/^Key[A-Z]$/.test(e.code)) {
    mainKey = e.code.slice(3);
  } else if (/^Digit[0-9]$/.test(e.code)) {
    mainKey = e.code.slice(5);
  } else if (/^F([1-9]|1[0-9]|2[0-4])$/.test(e.code)) {
    mainKey = e.code;
  } else if (CODE_TO_KEY[e.code]) {
    mainKey = CODE_TO_KEY[e.code];
  } else {
    return { error: `不支持的按键 (${e.code})，请使用字母、数字、空格或 F1-F12` };
  }

  const modifiers: string[] = [];
  if (e.ctrlKey) modifiers.push('Ctrl');
  if (e.altKey) modifiers.push('Alt');
  if (e.shiftKey) modifiers.push('Shift');
  if (e.metaKey) modifiers.push('Super');

  const isFunctionKey = /^F([1-9]|1[0-9]|2[0-4])$/.test(mainKey);
  if (modifiers.length === 0 && !isFunctionKey) {
    return { error: '请至少搭配一个修饰键（Ctrl / Alt / Shift），避免影响正常打字' };
  }

  return { shortcut: [...modifiers, mainKey].join('+') };
}

export function SettingsModal({
  currentShortcut,
  onSaveShortcut,
  onClose,
}: SettingsModalProps) {
  const [draftShortcut, setDraftShortcut] = useState<string | null>(currentShortcut);
  const [recording, setRecording] = useState(false);
  const [recordError, setRecordError] = useState<string | null>(null);
  const [saveError, setSaveError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [configPath, setConfigPath] = useState('');

  useEffect(() => {
    void invoke<string>('get_config_file_path')
      .then(setConfigPath)
      .catch(() => {});
  }, []);

  useEffect(() => {
    if (!recording) return;
    void invoke('set_shortcut_suspended', { suspended: true }).catch(() => {});

    const handleKeyDown = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();

      if (e.code === 'Escape' && !e.ctrlKey && !e.altKey && !e.shiftKey && !e.metaKey) {
        setRecording(false);
        setRecordError(null);
        return;
      }

      const result = mapKeyEventToShortcut(e);
      if (result.error) {
        setRecordError(result.error);
        return;
      }
      if (result.shortcut) {
        setDraftShortcut(result.shortcut);
        setRecordError(null);
        setSaveError(null);
        setRecording(false);
      }
    };

    window.addEventListener('keydown', handleKeyDown, true);
    return () => {
      window.removeEventListener('keydown', handleKeyDown, true);
      void invoke('set_shortcut_suspended', { suspended: false }).catch(() => {});
    };
  }, [recording]);

  const handleClose = () => {
    if (recording) {
      setRecording(false);
    }
    onClose();
  };

  const handleSave = async () => {
    setSaving(true);
    setSaveError(null);
    try {
      await onSaveShortcut(draftShortcut);
      onClose();
    } catch (e) {
      setSaveError(String(e));
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4 backdrop-blur-sm">
      <div className="w-full max-w-lg rounded-2xl border border-slate-800 bg-slate-900 p-6 shadow-2xl">
        <div className="flex items-center justify-between">
          <div className="flex items-center gap-2">
            <Settings className="h-5 w-5 text-indigo-400" />
            <h2 className="text-lg font-semibold text-slate-100">启动器设置</h2>
          </div>
          <button
            onClick={handleClose}
            className="rounded-lg p-1.5 text-slate-400 hover:bg-slate-800 hover:text-slate-200"
          >
            <X className="h-5 w-5" />
          </button>
        </div>

        <div className="mt-5 space-y-4">
          {/* Global Shortcut */}
          <div className="rounded-xl border border-slate-800 bg-slate-950/60 p-4">
            <div className="flex items-start justify-between gap-3">
              <div>
                <h3 className="text-sm font-medium text-slate-100">全局唤起 / 隐藏到托盘快捷键</h3>
                <p className="mt-1 text-xs text-slate-400">
                  在任何界面按下快捷键即可唤出窗口；窗口处于焦点时再按一次会隐藏到右下角托盘
                </p>
              </div>
            </div>

            <div className="mt-3 flex items-center gap-2">
              <button
                type="button"
                onClick={() => {
                  setRecordError(null);
                  setSaveError(null);
                  setRecording((r) => !r);
                }}
                className={`flex flex-1 items-center justify-between rounded-xl border px-3.5 py-2.5 text-left transition ${
                  recording
                    ? 'border-indigo-500 bg-indigo-500/15 text-indigo-200 ring-2 ring-indigo-500/30'
                    : 'border-slate-700 bg-slate-900 text-slate-100 hover:border-slate-600'
                }`}
              >
                <span className="flex items-center gap-2 text-xs">
                  <Keyboard className="h-4 w-4 text-indigo-400" />
                  {recording ? (
                    <span className="animate-pulse font-medium">
                      请按下新的组合键（按 Esc 取消）...
                    </span>
                  ) : draftShortcut ? (
                    <span className="font-mono text-sm font-semibold tracking-wide text-slate-100">
                      {draftShortcut}
                    </span>
                  ) : (
                    <span className="text-slate-500">已禁用（点击录制新快捷键）</span>
                  )}
                </span>
                <span className="rounded-md bg-slate-800 px-2 py-0.5 text-[11px] text-slate-300">
                  {recording ? '等待按键' : '点击修改'}
                </span>
              </button>

              <button
                type="button"
                title="恢复默认 (Alt+Shift+A)"
                onClick={() => {
                  setRecording(false);
                  setRecordError(null);
                  setSaveError(null);
                  setDraftShortcut(DEFAULT_SHORTCUT);
                }}
                className="rounded-xl border border-slate-700 bg-slate-900 p-2.5 text-slate-300 hover:bg-slate-800"
              >
                <RotateCcw className="h-4 w-4" />
              </button>

              <button
                type="button"
                title="禁用快捷键"
                onClick={() => {
                  setRecording(false);
                  setRecordError(null);
                  setSaveError(null);
                  setDraftShortcut(null);
                }}
                className="rounded-xl border border-slate-700 bg-slate-900 p-2.5 text-slate-400 hover:bg-rose-500/15 hover:text-rose-300"
              >
                <Trash2 className="h-4 w-4" />
              </button>
            </div>

            {/* Presets */}
            <div className="mt-3 flex flex-wrap items-center gap-1.5">
              <span className="text-[11px] text-slate-500">常用推荐：</span>
              {PRESET_SHORTCUTS.map((preset) => (
                <button
                  key={preset}
                  type="button"
                  onClick={() => {
                    setRecording(false);
                    setRecordError(null);
                    setSaveError(null);
                    setDraftShortcut(preset);
                  }}
                  className={`rounded-lg border px-2 py-0.5 font-mono text-[11px] transition ${
                    draftShortcut === preset
                      ? 'border-indigo-500/50 bg-indigo-500/20 text-indigo-200'
                      : 'border-slate-800 bg-slate-900 text-slate-400 hover:border-slate-700 hover:text-slate-200'
                  }`}
                >
                  {preset}
                </button>
              ))}
            </div>

            {recordError && (
              <p className="mt-2.5 rounded-lg bg-amber-500/10 px-3 py-1.5 text-xs text-amber-300">
                {recordError}
              </p>
            )}
            {saveError && (
              <p className="mt-2.5 rounded-lg bg-rose-500/15 px-3 py-1.5 text-xs text-rose-300">
                {saveError}
              </p>
            )}
          </div>

          {/* Config Path Info */}
          {configPath && (
            <div className="rounded-xl border border-slate-800/80 bg-slate-950/40 px-4 py-3">
              <span className="block text-[11px] font-medium text-slate-400">本地配置文件位置</span>
              <p className="mt-1 truncate font-mono text-[11px] text-slate-500" title={configPath}>
                {configPath}
              </p>
            </div>
          )}
        </div>

        <div className="mt-5 flex justify-end gap-2 border-t border-slate-800 pt-4">
          <button
            type="button"
            onClick={handleClose}
            className="rounded-xl border border-slate-700 px-4 py-2 text-xs font-medium text-slate-300 hover:bg-slate-800"
          >
            取消
          </button>
          <button
            type="button"
            disabled={saving || recording}
            onClick={handleSave}
            className="rounded-xl bg-indigo-600 px-5 py-2 text-xs font-medium text-white hover:bg-indigo-500 disabled:opacity-50"
          >
            {saving ? '保存中...' : '保存设置'}
          </button>
        </div>
      </div>
    </div>
  );
}
