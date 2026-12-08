import { getCurrentWindow } from '@tauri-apps/api/window';
import {
  EyeOff,
  Maximize2,
  Minimize2,
  Minus,
  Plus,
  Radar,
  Settings,
  Sparkles,
  Sun,
  X,
  Zap,
} from 'lucide-react';
import { useEffect, useState } from 'react';
import type { ProxyStatus } from '../types/agent';
import { APP_THEMES, type AppTheme } from '../utils/theme';
import { ProxyPill } from './ProxyPill';

interface TitleBarProps {
  version: string | null;
  availableUpdateVersion: string | null;
  configReady: boolean;
  theme: AppTheme;
  hideShortcut: string | null;
  hidingAll: boolean;
  proxyStatus: ProxyStatus | null;
  proxyReadFailed: boolean;
  proxyBusy: boolean;
  onCycleTheme: () => void;
  onOpenScan: () => void;
  onOpenAdd: () => void;
  onOpenSettings: () => void;
  onOpenUpdate: () => void;
  onHideAll: () => void;
  onToggleProxy: (enable: boolean) => void;
  onChangeProxyMode: (mode: 'rule' | 'global' | 'direct') => void;
  onOpenVpnApp: () => void;
}

export function TitleBar({
  version,
  availableUpdateVersion,
  configReady,
  theme,
  hideShortcut,
  hidingAll,
  proxyStatus,
  proxyReadFailed,
  proxyBusy,
  onCycleTheme,
  onOpenScan,
  onOpenAdd,
  onOpenSettings,
  onOpenUpdate,
  onHideAll,
  onToggleProxy,
  onChangeProxyMode,
  onOpenVpnApp,
}: TitleBarProps) {
  const [maximized, setMaximized] = useState(false);
  const themeMeta = APP_THEMES.find((t) => t.id === theme) ?? APP_THEMES[0];

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let resizeTimer: ReturnType<typeof setTimeout> | undefined;
    let disposed = false;
    try {
      const win = getCurrentWindow();
      const syncMaximized = () => {
        void win
          .isMaximized()
          .then((val) => {
            if (!disposed) setMaximized(val);
          })
          .catch(() => {});
      };
      syncMaximized();
      void win
        .onResized(() => {
          if (resizeTimer !== undefined) clearTimeout(resizeTimer);
          resizeTimer = setTimeout(syncMaximized, 120);
        })
        .then((fn) => {
          if (disposed) {
            fn();
          } else {
            unlisten = fn;
          }
        })
        .catch(() => {});
    } catch {
      // Running outside Tauri (browser preview)
    }
    return () => {
      disposed = true;
      if (resizeTimer !== undefined) clearTimeout(resizeTimer);
      unlisten?.();
    };
  }, []);

  const handleMinimize = () => {
    try {
      void getCurrentWindow().minimize();
    } catch {
      // ignore outside Tauri
    }
  };

  const handleToggleMaximize = () => {
    try {
      void getCurrentWindow().toggleMaximize();
    } catch {
      // ignore outside Tauri
    }
  };

  const handleCloseToTray = () => {
    try {
      void getCurrentWindow().close();
    } catch {
      // ignore outside Tauri
    }
  };

  const ThemeIcon = theme === 'light' ? Sun : Sparkles;

  return (
    <header
      data-tauri-drag-region
      onDoubleClick={(e) => {
        if ((e.target as HTMLElement).closest('button, input, a')) return;
        handleToggleMaximize();
      }}
      className="relative z-20 flex h-12 shrink-0 items-center justify-between gap-2 border-b px-4 select-none"
      style={{
        background: 'var(--topbar-bg)',
        borderColor: 'var(--divider)',
      }}
    >
      {/* Left: Brand Identity */}
      <div data-tauri-drag-region className="flex min-w-0 items-center gap-2.5">
        <div
          className="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg text-white shadow-md"
          style={{
            background: 'linear-gradient(135deg, #6366f1 0%, #ec4899 100%)',
            boxShadow: '0 6px 16px -4px rgba(99, 102, 241, 0.55)',
          }}
        >
          <Zap className="h-4 w-4" />
        </div>
        <span
          data-tauri-drag-region
          className="truncate text-sm font-semibold tracking-tight"
          style={{ color: 'var(--text-primary)' }}
        >
          Agent 启动器
        </span>
        {version && (
          <span
            data-tauri-drag-region
            className="hidden rounded-full px-2 py-0.5 font-mono text-[10px] font-medium sm:inline-block"
            style={{
              background: 'var(--pill-bg)',
              border: '1px solid var(--pill-border)',
              color: 'var(--text-muted)',
            }}
          >
            v{version}
          </span>
        )}
        {availableUpdateVersion && (
          <button
            type="button"
            onClick={onOpenUpdate}
            title={`发现新版 v${availableUpdateVersion}`}
            className="inline-flex cursor-pointer items-center gap-1 rounded-full border border-indigo-400/40 bg-indigo-500/20 px-2 py-0.5 text-[11px] font-medium text-indigo-300 transition hover:bg-indigo-500/30"
          >
            <Sparkles className="h-3 w-3" />
            <span>v{availableUpdateVersion}</span>
          </button>
        )}
      </div>

      {/* Center: Compact Action Pills */}
      <div className="hidden items-center gap-1.5 md:flex">
        <button
          type="button"
          onClick={onOpenScan}
          title="扫描本机 AI 软件"
          className="spatial-pill inline-flex cursor-pointer items-center gap-1.5 rounded-full px-2.5 py-1 text-xs font-medium transition"
        >
          <Radar className="h-3.5 w-3.5 text-indigo-400" />
          <span>雷达扫描</span>
        </button>
        <button
          type="button"
          onClick={onOpenAdd}
          title="手动添加软件或 CLI"
          className="spatial-pill inline-flex cursor-pointer items-center gap-1 rounded-full px-2.5 py-1 text-xs font-medium transition"
        >
          <Plus className="h-3.5 w-3.5 text-emerald-400" />
          <span>添加</span>
        </button>
        <button
          type="button"
          onClick={onOpenSettings}
          disabled={!configReady}
          title="设置、代理与更新"
          className="spatial-pill inline-flex cursor-pointer items-center gap-1.5 rounded-full px-2.5 py-1 text-xs font-medium transition disabled:opacity-50"
        >
          <Settings className="h-3.5 w-3.5" />
          <span>设置</span>
        </button>
      </div>

      {/* Right: Proxy + Theme Switch + Hide All + Native Window Controls */}
      <div className="flex shrink-0 items-center gap-1.5">
        <ProxyPill
          status={proxyStatus}
          readFailed={proxyReadFailed}
          busy={proxyBusy}
          onToggle={onToggleProxy}
          onChangeMode={onChangeProxyMode}
          onOpenVpnApp={onOpenVpnApp}
          onOpenSettings={onOpenSettings}
        />

        <button
          type="button"
          onClick={onCycleTheme}
          title={`当前样式：${themeMeta.label}（点击一键切换：云母玻璃 / 浅色晨雾）`}
          className="spatial-pill inline-flex cursor-pointer items-center gap-1.5 rounded-full px-2.5 py-1 text-xs font-medium transition"
        >
          <ThemeIcon className="h-3.5 w-3.5 text-indigo-400" />
          <span className="hidden sm:inline">{themeMeta.label}</span>
        </button>

        <button
          type="button"
          onClick={onHideAll}
          disabled={hidingAll}
          title={hideShortcut ? `隐藏全部窗口 (${hideShortcut})` : '隐藏全部窗口'}
          className="spatial-pill inline-flex cursor-pointer items-center gap-1 rounded-full px-2.5 py-1 text-xs font-medium transition hover:!border-rose-400/50 hover:!bg-rose-500/20 disabled:opacity-50"
        >
          <EyeOff className="h-3.5 w-3.5" />
          <span className="hidden lg:inline">一键隐藏</span>
        </button>

        {/* Compact mobile action buttons */}
        <button
          type="button"
          onClick={onOpenSettings}
          disabled={!configReady}
          title="设置"
          className="spatial-pill flex h-7 w-7 cursor-pointer items-center justify-center rounded-lg md:hidden"
        >
          <Settings className="h-3.5 w-3.5" />
        </button>

        {/* Custom Integrated Window Controls */}
        <div
          className="ml-1 flex items-center gap-0.5 border-l pl-1.5"
          style={{ borderColor: 'var(--divider)' }}
        >
          <button
            type="button"
            onClick={handleMinimize}
            title="最小化"
            aria-label="最小化"
            className="flex h-7 w-7 cursor-pointer items-center justify-center rounded-lg transition hover:bg-white/10"
            style={{ color: 'var(--text-muted)' }}
          >
            <Minus className="h-3.5 w-3.5" />
          </button>
          <button
            type="button"
            onClick={handleToggleMaximize}
            title={maximized ? '还原窗口' : '最大化窗口'}
            aria-label={maximized ? '还原窗口' : '最大化窗口'}
            className="flex h-7 w-7 cursor-pointer items-center justify-center rounded-lg transition hover:bg-white/10"
            style={{ color: 'var(--text-muted)' }}
          >
            {maximized ? <Minimize2 className="h-3 w-3" /> : <Maximize2 className="h-3 w-3" />}
          </button>
          <button
            type="button"
            onClick={handleCloseToTray}
            title="隐藏到系统托盘"
            aria-label="隐藏到系统托盘"
            className="flex h-7 w-7 cursor-pointer items-center justify-center rounded-lg transition hover:bg-rose-600 hover:text-white"
            style={{ color: 'var(--text-muted)' }}
          >
            <X className="h-3.5 w-3.5" />
          </button>
        </div>
      </div>
    </header>
  );
}
