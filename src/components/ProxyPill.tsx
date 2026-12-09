import { ChevronDown, ExternalLink, Settings, Shield, ShieldOff } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import type { ProxyStatus } from '../types/agent';

interface ProxyPillProps {
  status: ProxyStatus | null;
  busy: boolean;
  readFailed: boolean;
  onToggle: (enable: boolean) => void;
  onChangeMode: (mode: 'rule' | 'global' | 'direct') => void;
  onOpenVpnApp: () => void;
  onOpenSettings: () => void;
}

const MODE_LABELS: Record<string, string> = {
  rule: '规则',
  global: '全局',
  direct: '直连',
};

export function ProxyPill({
  status,
  busy,
  readFailed,
  onToggle,
  onChangeMode,
  onOpenVpnApp,
  onOpenSettings,
}: ProxyPillProps) {
  const [open, setOpen] = useState(false);
  const [menuPos, setMenuPos] = useState<{ top: number; right: number }>({ top: 0, right: 0 });
  const triggerRef = useRef<HTMLDivElement>(null);
  const menuRef = useRef<HTMLDivElement>(null);

  const updatePos = () => {
    const rect = triggerRef.current?.getBoundingClientRect();
    if (!rect) return;
    setMenuPos({
      top: rect.bottom + 8,
      right: Math.max(12, window.innerWidth - rect.right),
    });
  };

  useEffect(() => {
    if (!open) return;
    updatePos();
    const onDocClick = (e: MouseEvent) => {
      const target = e.target as Node;
      if (
        triggerRef.current &&
        !triggerRef.current.contains(target) &&
        menuRef.current &&
        !menuRef.current.contains(target)
      ) {
        setOpen(false);
      }
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setOpen(false);
    };
    window.addEventListener('resize', updatePos);
    window.addEventListener('scroll', updatePos, true);
    document.addEventListener('mousedown', onDocClick);
    window.addEventListener('keydown', onKey);
    return () => {
      window.removeEventListener('resize', updatePos);
      window.removeEventListener('scroll', updatePos, true);
      document.removeEventListener('mousedown', onDocClick);
      window.removeEventListener('keydown', onKey);
    };
  }, [open]);

  const unknownLabel = readFailed ? '代理读取失败' : '正在读取代理';
  const enabled = status?.enabled ?? false;
  const modeKey = status?.mihomo_mode?.toLowerCase() ?? null;
  const modeLabel = modeKey ? MODE_LABELS[modeKey] ?? modeKey : null;

  return (
    <div className="relative" ref={triggerRef}>
      <div
        className={`inline-flex items-center overflow-hidden rounded-full border text-xs font-medium backdrop-blur-md transition ${
          enabled ? '' : 'spatial-pill'
        }`}
        style={
          enabled
            ? {
                background: 'var(--status-proxy-bg)',
                borderColor: 'var(--status-proxy-border)',
                color: 'var(--status-proxy)',
              }
            : undefined
        }
      >
        <button
          type="button"
          disabled={busy || !status}
          onClick={() => status && onToggle(!enabled)}
          title={
            !status ? unknownLabel : enabled
              ? `系统代理已开启 (${status?.server ?? ''})，点击关闭`
              : `系统代理已关闭，点击开启${status?.vpn_agent_name ? `（自动检测 ${status.vpn_agent_name}）` : ''}`
          }
          className="inline-flex cursor-pointer items-center gap-1.5 px-2.5 py-1 transition hover:bg-white/5 disabled:opacity-50"
        >
          {enabled ? (
            <Shield className="h-3.5 w-3.5" style={{ color: 'var(--status-proxy)' }} />
          ) : (
            <ShieldOff className="h-3.5 w-3.5 opacity-60" />
          )}
          <span>{!status ? unknownLabel : enabled ? '代理已开' : '代理已关'}</span>
          {enabled && modeLabel && (
            <span className="rounded bg-cyan-500/20 px-1.5 py-0.5 text-[10px] font-semibold">
              {modeLabel}
            </span>
          )}
        </button>

        <button
          type="button"
          onClick={() => {
            if (!open) updatePos();
            setOpen((v) => !v);
          }}
          title="代理模式与 Clash Verge 控制"
          className="cursor-pointer border-l px-1.5 py-1 transition hover:bg-white/10"
          style={{ borderColor: 'var(--divider)' }}
        >
          <ChevronDown className="h-3.5 w-3.5" />
        </button>
      </div>

      {open &&
        createPortal(
          <div
            ref={menuRef}
            style={{ top: menuPos.top, right: menuPos.right }}
            className="theme-modal-surface animate-modal-spring fixed z-50 w-64 rounded-2xl border border-slate-700/90 bg-slate-900/98 p-3 text-xs shadow-2xl backdrop-blur"
          >
            <div className="flex items-center justify-between border-b border-slate-800 pb-2">
              <div>
                <div className="font-semibold text-slate-100">Clash Verge 代理控制</div>
                <div className="mt-0.5 font-mono text-[11px] text-slate-400">
                  {status?.server || unknownLabel}
                </div>
              </div>
              <span
                className={`rounded-md px-1.5 py-0.5 text-[10px] font-medium ${
                  status?.vpn_running
                    ? 'bg-emerald-500/15 text-emerald-300'
                    : 'bg-slate-800 text-slate-400'
                }`}
              >
                {!status ? '状态未知' : status.vpn_running ? '客户端运行中' : '客户端未运行'}
              </span>
            </div>

            <div className="mt-2.5">
              <div className="mb-1.5 flex items-center justify-between text-[11px] text-slate-400">
                <span>代理模式</span>
                {status && !status.mihomo_reachable && (
                  <span className="text-[10px] text-amber-400/90">内核 API 未连接</span>
                )}
              </div>
              <div className="grid grid-cols-3 gap-1.5">
                {(['rule', 'global', 'direct'] as const).map((m) => (
                  <button
                    key={m}
                    type="button"
                    disabled={busy || !status?.mihomo_reachable}
                    onClick={() => onChangeMode(m)}
                    className={`rounded-lg py-1.5 text-center font-medium transition disabled:opacity-40 ${
                      modeKey === m
                        ? 'bg-cyan-500/25 text-cyan-200 ring-1 ring-cyan-500/45'
                        : 'bg-slate-800/80 text-slate-300 hover:bg-slate-800'
                    }`}
                  >
                    {MODE_LABELS[m]}
                  </button>
                ))}
              </div>
            </div>

            <div className="mt-3 flex flex-col gap-1 border-t border-slate-800 pt-2">
              {status?.vpn_agent_id && (
                <button
                  type="button"
                  onClick={() => {
                    setOpen(false);
                    onOpenVpnApp();
                  }}
                  className="flex w-full items-center gap-2 rounded-lg px-2 py-1.5 text-slate-200 hover:bg-slate-800"
                >
                  <ExternalLink className="h-3.5 w-3.5 text-cyan-400" />
                  {status.vpn_running
                    ? `激活 ${status.vpn_agent_name ?? 'Clash Verge'}`
                    : `启动 ${status.vpn_agent_name ?? 'Clash Verge'}`}
                </button>
              )}
              <button
                type="button"
                onClick={() => {
                  setOpen(false);
                  onOpenSettings();
                }}
                className="flex w-full items-center gap-2 rounded-lg px-2 py-1.5 text-slate-300 hover:bg-slate-800"
              >
                <Settings className="h-3.5 w-3.5 text-slate-400" />
                代理与接口设置
              </button>
            </div>
          </div>,
          document.body,
        )}
    </div>
  );
}
