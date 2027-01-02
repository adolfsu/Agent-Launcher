import { invoke } from '@tauri-apps/api/core';
import { CircleAlert, Ellipsis } from 'lucide-react';
import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import type { AgentEntry } from '../types/agent';
import type { SoftwareItem } from '../types/workspace';
import { gridWindow, rowHeight, keyOf } from '../utils/workspace';
import { AgentIconAvatar } from './AgentIconAvatar';

interface GridProps {
  items: SoftwareItem[];
  iconCache: Map<string, string>;
  agents: Map<string, AgentEntry>;
  getIcon: (agent: AgentEntry) => { src: string; inherited: boolean } | null;
  onOpen: (item: SoftwareItem) => void;
  onManage: (item: SoftwareItem, x: number, y: number) => void;
}

const MAX_MEMORY_ICONS = 128;

function SoftwareIcon({
  iconCache,
  item,
  index,
  agent,
  getIcon,
}: {
  iconCache: GridProps['iconCache'];
  item: SoftwareItem;
  index: number;
  agent?: AgentEntry;
  getIcon: GridProps['getIcon'];
}) {
  const [loaded, setLoaded] = useState<{ cache: GridProps['iconCache']; src: string }>();
  const icon = loaded?.cache === iconCache ? loaded.src : iconCache.get(item.id);
  // Keep each tile's initial batch while it stays mounted, even if the window scrolls.
  const batch = useRef(Math.floor(index / 8));
  useEffect(() => {
    if (item.isAgent || item.missing || icon) return;
    let disposed = false;
    const load = async (retry: boolean) => {
      const src = await invoke<string | null>('software_icon', { id: item.id }).catch(() => null);
      if (disposed) return;
      if (!src) {
        if (retry) timer = setTimeout(() => void load(false), 5000);
        return;
      }
      iconCache.set(item.id, src);
      if (iconCache.size > MAX_MEMORY_ICONS) {
        const oldest = iconCache.keys().next();
        if (!oldest.done) iconCache.delete(oldest.value);
      }
      setLoaded({ cache: iconCache, src });
    };
    let timer = setTimeout(() => void load(true), 40 + batch.current * 55);
    return () => {
      disposed = true;
      clearTimeout(timer);
    };
  }, [item.id, item.isAgent, item.missing, iconCache, icon]);

  const src = agent ? getIcon(agent)?.src : !item.missing && icon;
  if (src) return <img className="size-9 object-contain" draggable={false} src={src} alt="" />;
  if (agent) return <AgentIconAvatar agent={agent} size="sm" showBadges={false} />;
  return (
    <span
      aria-hidden="true"
      className="grid size-9 place-items-center rounded-xl border border-[var(--tile-border)] bg-[var(--tile-bg)] text-sm font-semibold"
    >
      {Array.from(item.name).slice(0, 2).join('')}
    </span>
  );
}

export function SoftwareGrid({ items, iconCache, agents, getIcon, onOpen, onManage }: GridProps) {
  const container = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState({ width: 0, height: 0 });
  const [scroll, setScroll] = useState(0);
  useLayoutEffect(() => {
    const element = container.current!;
    const measure = () => setSize({ width: element.clientWidth, height: element.clientHeight });
    const observer = new ResizeObserver(measure);
    measure();
    observer.observe(element);
    return () => observer.disconnect();
  }, []);
  const grid = gridWindow(size.width, size.height, scroll, items.length);

  function move(event: React.KeyboardEvent<HTMLDivElement>) {
    if (event.nativeEvent.isComposing || !(event.target instanceof HTMLButtonElement)) return;
    const steps: Record<string, number> = {
      ArrowDown: grid.columns,
      ArrowUp: -grid.columns,
      ArrowLeft: -1,
      ArrowRight: 1,
    };
    const step = steps[event.key];
    if (!step || !event.target.hasAttribute('data-entry')) return;
    event.preventDefault();
    const buttons = Array.from(event.currentTarget.querySelectorAll<HTMLButtonElement>('[data-entry]'));
    const next = buttons[buttons.indexOf(event.target) + step];
    next?.focus({ preventScroll: true });
    next?.scrollIntoView({ block: 'nearest' });
  }

  return (
    <div
      ref={container}
      className="min-h-0 flex-1 overflow-y-auto overscroll-contain [scrollbar-gutter:stable]"
      onScroll={(e) => setScroll(e.currentTarget.scrollTop)}
      onKeyDown={move}
    >
      <div
        className="grid content-start"
        style={{
          gridTemplateColumns: `repeat(${grid.columns}, minmax(0, 1fr))`,
          gridAutoRows: rowHeight,
          height: grid.height,
          paddingTop: grid.top,
        }}
      >
        {items.slice(grid.start, grid.end).map((item, index) => (
          <div
            key={item.id}
            className="software-tile group relative m-0.5 rounded-xl"
            onContextMenu={(e) => {
              e.preventDefault();
              onManage(item, e.clientX, e.clientY);
            }}
          >
            <button
              type="button"
              data-entry
              aria-label={item.missing ? `修复 ${item.name} 的路径` : item.name}
              className="flex size-full flex-col items-center gap-1.5 rounded-xl px-1.5 pt-2.5"
              onClick={() => onOpen(item)}
              draggable
              onDragStart={(e) => {
                e.dataTransfer.effectAllowed = 'move';
                e.dataTransfer.setData('application/x-launcher-software', keyOf(item));
              }}
              title={`${item.name}${item.missing ? ' · 路径失效，点击修复' : ''}\n${item.path} ${item.args}`.trim()}
            >
              <span className="relative shrink-0">
                <SoftwareIcon
                  iconCache={iconCache}
                  item={item}
                  index={index}
                  agent={agents.get(item.agentId ?? '')}
                  getIcon={getIcon}
                />
                {item.missing && (
                  <CircleAlert
                    aria-label="路径失效"
                    className="absolute -right-1 -bottom-1 size-4 rounded-full bg-[var(--surface-popover)] text-[var(--status-busy)]"
                  />
                )}
              </span>
              <span className="line-clamp-2 w-full text-center text-[12px] leading-4 [overflow-wrap:anywhere]">
                {item.name.match(/Visual C\+\+/i)
                  ? item.name.replace(/^(.*)\((x86|x64|arm64)\)(.*)$/i, '$2 · $1$3')
                  : item.name}
              </span>
              {item.duplicate && <span className="software-badge">可能重复</span>}
              {(item.modes?.length ?? 0) > 1 && (
                <span className="software-badge">{item.modes?.length} 种打开方式</span>
              )}
            </button>
            <button
              type="button"
              aria-label={`管理 ${item.name}`}
              className="absolute top-0.5 right-0.5 grid size-5 place-items-center rounded-md text-[var(--text-muted)] opacity-0 group-hover:opacity-100 hover:bg-[var(--tile-bg-hover)] focus-visible:opacity-100"
              onClick={(e) => {
                const rect = e.currentTarget.getBoundingClientRect();
                onManage(item, rect.left, rect.bottom);
              }}
            >
              <Ellipsis className="size-4" />
            </button>
          </div>
        ))}
      </div>
    </div>
  );
}
