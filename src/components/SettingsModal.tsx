import { invoke } from '@tauri-apps/api/core';
import { Keyboard, Palette, RotateCcw, Settings, Shield, Sparkles, Sun, Trash2, X } from 'lucide-react';
import { useEffect, useState } from 'react';
import { LauncherUpdates } from './LauncherUpdates';
import type { useLauncherUpdates } from '../hooks/useLauncherUpdates';
import type { AgentEntry, ProxyConfig } from '../types/agent';
import { APP_THEMES, type AppTheme } from '../utils/theme';

interface SettingsModalProps {
  currentShortcut: string | null;
  currentHideShortcut: string | null;
  currentAutoCheck: boolean;
  currentProxyConfig: ProxyConfig;
  currentTheme: AppTheme;
  onChangeTheme: (theme: AppTheme) => void;
  agents: AgentEntry[];
  updates: ReturnType<typeof useLauncherUpdates>;
  onSaveSettings: (
    shortcut: string | null,
    hideShortcut: string | null,
    autostart: boolean,
    autoCheck: boolean,
    proxyConfig: ProxyConfig,
  ) => Promise<void>;
  onClose: () => void;
}

const shortcutFields = {
  panel: { label: '唤起 / 隐藏启动器面板', presets: ['Alt+Shift+A', 'Ctrl+Alt+A', 'Ctrl+Shift+Space', 'Alt+Space'] },
  hide: { label: '隐藏全部软件窗口', presets: ['Ctrl+Alt+H', 'Alt+Shift+H'] },
};
type ShortcutAction = keyof typeof shortcutFields;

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
  currentHideShortcut,
  currentAutoCheck,
  currentProxyConfig,
  currentTheme,
  onChangeTheme,
  agents,
  updates,
  onSaveSettings,
  onClose,
}: SettingsModalProps) {
  const [drafts, setDrafts] = useState({ panel: currentShortcut, hide: currentHideShortcut });
  const [recording, setRecording] = useState<ShortcutAction | null>(null);
  const [registrationWarning, setRegistrationWarning] = useState<string | null>(null);
  const [recordError, setRecordError] = useState<string | null>(null);
  const [saveError, setSaveError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [autoCheck, setAutoCheck] = useState(currentAutoCheck);
  const [proxyDraft, setProxyDraft] = useState<ProxyConfig>(currentProxyConfig);
  const [configPath, setConfigPath] = useState('');
  const [autostart, setAutostart] = useState<boolean | null>(null);
  const [autostartError, setAutostartError] = useState<string | null>(null);

  const loadAutostart = async () => {
    try {
      setAutostart(await invoke<boolean>('get_autostart_enabled'));
      setAutostartError(null);
    } catch (e) {
      setAutostartError(String(e));
    }
  };

  useEffect(() => {
    void invoke<string | null>('shortcut_warning').then(setRegistrationWarning).catch(() => {});
    void invoke<boolean>('get_autostart_enabled')
      .then(setAutostart)
      .catch((e) => setAutostartError(String(e)));
    void invoke<string>('get_config_file_path')
      .then(setConfigPath)
      .catch(() => {});
  }, []);

  const isRecording = recording !== null;
  useEffect(() => {
    if (!isRecording) return;
    void invoke('set_shortcut_suspended', { suspended: true }).catch((e) => setSaveError(String(e)));
    return () => { void invoke('set_shortcut_suspended', { suspended: false }).catch((e) => setRegistrationWarning(String(e))); };
  }, [isRecording]);

  useEffect(() => {
    if (!recording) return;
    const handleKeyDown = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();

      if (e.code === 'Escape' && !e.ctrlKey && !e.altKey && !e.shiftKey && !e.metaKey) {
        setRecording(null);
        setRecordError(null);
        return;
      }

      const result = mapKeyEventToShortcut(e);
      if (result.error) {
        setRecordError(result.error);
        return;
      }
      if (result.shortcut) {
        const shortcut = result.shortcut;
        setDrafts((prev) => ({ ...prev, [recording]: shortcut }));
        setRecordError(null);
        setSaveError(null);
        setRecording(null);
      }
    };

    window.addEventListener('keydown', handleKeyDown, true);
    return () => {
      window.removeEventListener('keydown', handleKeyDown, true);
    };
  }, [recording]);

  const changeShortcut = (action: ShortcutAction, value: string | null) => {
    setDrafts((prev) => ({ ...prev, [action]: value }));
    setRecordError(null);
    setSaveError(null);
    setRecording(null);
  };

  const handleClose = () => {
    if (saving) return;
    if (recording) {
      setRecording(null);
    }
    onClose();
  };

  const handleSave = async () => {
    if (autostart === null || saving || recording) return;
    setSaving(true);
    setSaveError(null);
    try {
      await onSaveSettings(drafts.panel, drafts.hide, autostart, autoCheck, proxyDraft);
      onClose();
    } catch (e) {
      setSaveError(String(e));
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/65 p-4 backdrop-blur-sm">
      <div className="theme-modal-surface animate-modal-spring max-h-[calc(100dvh-2rem)] w-full max-w-lg overflow-y-auto rounded-2xl border border-slate-800 bg-slate-900 p-6 shadow-2xl">
        <div className="flex items-center justify-between">
          <div className="flex items-center gap-2">
            <Settings className="h-5 w-5 text-indigo-400" />
            <h2 className="text-lg font-semibold text-slate-100">启动器设置</h2>
          </div>
          <button
            onClick={handleClose}
            disabled={saving}
            aria-label="关闭设置"
            className="rounded-lg p-1.5 text-slate-400 hover:bg-slate-800 hover:text-slate-200"
          >
            <X className="h-5 w-5" />
          </button>
        </div>

        <div className="mt-5 space-y-4">
          {/* Appearance & Material Theme Selector */}
          <div className="rounded-xl border border-slate-800 bg-slate-950/60 p-4">
            <div className="flex items-center gap-2">
              <Palette className="h-4 w-4 text-indigo-400" />
              <h3 className="text-sm font-medium text-slate-100">外观与窗口材质</h3>
            </div>
            <p className="mt-1 text-xs text-slate-400">
              即时切换并保存，顶部标题栏也支持一键循环切换。
            </p>
            <div className="mt-3 grid grid-cols-2 gap-2.5">
              {APP_THEMES.map((item) => {
                const active = currentTheme === item.id;
                const Icon = item.id === 'mica' ? Sparkles : Sun;
                return (
                  <button
                    key={item.id}
                    type="button"
                    onClick={() => onChangeTheme(item.id)}
                    className={`flex cursor-pointer flex-col items-start gap-1 rounded-xl border p-2.5 text-left transition ${
                      active
                        ? 'border-indigo-500 bg-indigo-500/15 ring-1 ring-indigo-500/40'
                        : 'border-slate-800 bg-slate-900/70 hover:border-slate-700'
                    }`}
                  >
                    <div className="flex items-center gap-1.5">
                      <Icon className="h-3.5 w-3.5 text-indigo-400" />
                      <span className="text-xs font-semibold text-slate-100">{item.label}</span>
                    </div>
                    <span className="text-[10px] leading-snug text-slate-400">
                      {item.description}
                    </span>
                  </button>
                );
              })}
            </div>
          </div>

          <LauncherUpdates state={updates} autoCheck={autoCheck} setAutoCheck={setAutoCheck} />
          <div className="rounded-xl border border-slate-800 bg-slate-950/60 p-4">
            <div className="flex items-start justify-between gap-4">
              <div>
                <h3 id="autostart-label" className="text-sm font-medium text-slate-100">
                  开机自动后台静默启动
                </h3>
                <p id="autostart-description" className="mt-1 text-xs leading-relaxed text-slate-400">
                  登录 Windows 后自动启动并常驻系统托盘，不弹出主窗口。可通过托盘图标或全局快捷键打开。
                </p>
              </div>
              <button
                type="button"
                role="switch"
                aria-checked={autostart === true}
                aria-labelledby="autostart-label"
                aria-describedby="autostart-description"
                disabled={autostart === null || saving || isRecording}
                onClick={() => {
                  setAutostart((enabled) => !enabled);
                  setSaveError(null);
                }}
                className={`relative inline-flex h-6 w-11 shrink-0 rounded-full transition-colors focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-400 disabled:opacity-50 ${
                  autostart ? 'bg-indigo-600' : 'bg-slate-700'
                }`}
              >
                <span className={`mt-0.5 h-5 w-5 rounded-full bg-white shadow transition-transform ${autostart ? 'translate-x-5' : 'translate-x-0.5'}`} />
              </button>
            </div>
            <p className="mt-2 text-[11px] text-slate-500" aria-live="polite">
              {autostartError ? '读取失败，请重试。' : autostart === null ? '正在读取开机启动状态…' : '点击“保存设置”后生效；手动打开程序仍显示主窗口。'}
            </p>
            {autostartError && (
              <div role="alert" className="mt-2 text-xs text-rose-300">
                {autostartError}
                <button type="button" onClick={() => void loadAutostart()} className="ml-2 underline">
                  重试
                </button>
              </div>
            )}
          </div>

          {(['panel', 'hide'] as const).map((action) => {
            const field = shortcutFields[action];
            const shortcut = drafts[action];
            const active = recording === action;
            return (
              <fieldset key={action} disabled={saving} className="rounded-xl border border-slate-800 bg-slate-950/60 p-4">
                <h3 className="text-sm font-medium text-slate-100">{field.label}</h3>
                <div className="mt-3 flex gap-2">
                  <button type="button" aria-label={`录制${field.label}`} aria-pressed={active}
                    onClick={() => {
                      setRecordError(null);
                      setSaveError(null);
                      setRecording(active ? null : action);
                    }}
                    className={`inline-flex flex-1 items-center gap-2 rounded-xl border px-3.5 py-2.5 text-xs ${active
                      ? 'border-indigo-500 bg-indigo-500/15 text-indigo-200'
                      : 'border-slate-700 bg-slate-900 text-slate-100 hover:border-slate-600'}`}>
                    <Keyboard className="h-4 w-4 text-indigo-400" />
                    <span className="font-mono">{active ? '请按组合键（Esc 取消）' : shortcut || '已禁用'}</span>
                  </button>
                  <button type="button" title={`恢复默认 (${field.presets[0]})`} aria-label={`恢复默认${field.label}`}
                    onClick={() => changeShortcut(action, field.presets[0])}
                    className="rounded-xl border border-slate-700 bg-slate-900 p-2.5 text-slate-300 hover:bg-slate-800">
                    <RotateCcw className="h-4 w-4" />
                  </button>
                  <button type="button" title="禁用快捷键" aria-label={`禁用${field.label}`}
                    onClick={() => changeShortcut(action, null)}
                    className="rounded-xl border border-slate-700 bg-slate-900 p-2.5 text-slate-400 hover:text-rose-300">
                    <Trash2 className="h-4 w-4" />
                  </button>
                </div>
                <div className="mt-3 flex flex-wrap gap-1.5">
                  {field.presets.map((preset) => (
                    <button key={preset} type="button" onClick={() => changeShortcut(action, preset)}
                      className={`rounded-lg border px-2 py-0.5 font-mono text-[11px] ${shortcut === preset
                        ? 'border-indigo-500/50 bg-indigo-500/20 text-indigo-200'
                        : 'border-slate-800 bg-slate-900 text-slate-400 hover:border-slate-700'}`}>
                      {preset}
                    </button>
                  ))}
                </div>
                {active && recordError && <p role="alert" className="mt-2 text-xs text-amber-300">{recordError}</p>}
              </fieldset>
            );
          })}
          {registrationWarning && <p role="alert" className="text-xs text-amber-300">{registrationWarning}</p>}

          {/* Proxy & Clash Verge Settings */}
          <div className="rounded-xl border border-slate-800 bg-slate-950/60 p-4">
            <div className="flex items-center gap-2">
              <Shield className="h-4 w-4 text-cyan-400" />
              <h3 className="text-sm font-medium text-slate-100">代理与 Clash Verge 联动</h3>
            </div>
            <p className="mt-1 text-xs text-slate-400">
              默认自动读取 Clash Verge Rev 本地配置；留空即使用自动探测值。
            </p>
            <div className="mt-3 space-y-2.5 text-xs">
              <div>
                <label className="mb-1 block text-[11px] text-slate-400">关联 VPN 客户端（开启代理前自动检测并启动）</label>
                <select
                  value={proxyDraft.vpn_agent_id ?? ''}
                  onChange={(e) =>
                    setProxyDraft((p) => ({ ...p, vpn_agent_id: e.target.value || null }))
                  }
                  className="w-full rounded-xl border border-slate-700 bg-slate-900 px-3 py-2 text-slate-100 outline-none focus:border-cyan-500"
                >
                  <option value="">自动匹配（优先 Clash Verge / VPN 类型）</option>
                  {agents.map((a) => (
                    <option key={a.id} value={a.id}>
                      {a.name}
                    </option>
                  ))}
                </select>
              </div>
              <div className="grid grid-cols-2 gap-2.5">
                <div>
                  <label className="mb-1 block text-[11px] text-slate-400">系统代理地址</label>
                  <input
                    value={proxyDraft.proxy_server}
                    onChange={(e) =>
                      setProxyDraft((p) => ({ ...p, proxy_server: e.target.value }))
                    }
                    placeholder="127.0.0.1:7897"
                    className="w-full rounded-xl border border-slate-700 bg-slate-900 px-3 py-2 font-mono text-xs text-slate-100 outline-none focus:border-cyan-500"
                  />
                </div>
                <div>
                  <label className="mb-1 block text-[11px] text-slate-400">Mihomo 控制接口（可选）</label>
                  <input
                    value={proxyDraft.mihomo_api_url ?? ''}
                    onChange={(e) =>
                      setProxyDraft((p) => ({ ...p, mihomo_api_url: e.target.value || null }))
                    }
                    placeholder="自动探测（如 127.0.0.1:9097）"
                    className="w-full rounded-xl border border-slate-700 bg-slate-900 px-3 py-2 font-mono text-xs text-slate-100 outline-none focus:border-cyan-500"
                  />
                </div>
              </div>
              <div>
                <label className="mb-1 block text-[11px] text-slate-400">Mihomo 接口密钥 Secret（可选）</label>
                <input
                  type="password"
                  value={proxyDraft.mihomo_secret ?? ''}
                  onChange={(e) =>
                    setProxyDraft((p) => ({ ...p, mihomo_secret: e.target.value }))
                  }
                  placeholder={currentProxyConfig.has_mihomo_secret ? '已保存密钥，输入以替换' : '留空使用自动探测'}
                  className="w-full rounded-xl border border-slate-700 bg-slate-900 px-3 py-2 font-mono text-xs text-slate-100 outline-none focus:border-cyan-500"
                />
                {currentProxyConfig.has_mihomo_secret && (
                  <button type="button" className="mt-1 text-xs text-cyan-400" onClick={() => setProxyDraft(p => ({ ...p, mihomo_secret: p.mihomo_secret === '' ? undefined : '' }))}>
                    {proxyDraft.mihomo_secret === '' ? '将清除已保存密钥 · 撤销' : '清除已保存密钥'}
                  </button>
                )}
                <p className="mt-1 text-[11px] leading-relaxed text-slate-500">
                  密钥由当前 Windows 账户保护。更换控制接口时，请重新填写该接口的密钥。
                </p>
              </div>
            </div>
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

        {saveError && (
          <p role="alert" className="mt-3 rounded-lg bg-rose-500/15 px-3 py-1.5 text-xs text-rose-300">
            {saveError}
          </p>
        )}

        <div className="mt-5 flex justify-end gap-2 border-t border-slate-800 pt-4">
          <button
            type="button"
            onClick={handleClose}
            disabled={saving}
            className="rounded-xl border border-slate-700 px-4 py-2 text-xs font-medium text-slate-300 hover:bg-slate-800"
          >
            取消
          </button>
          <button
            type="button"
            disabled={saving || isRecording || autostart === null}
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
