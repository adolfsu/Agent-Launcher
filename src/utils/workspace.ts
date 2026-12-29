import type { SystemMemory } from '../types/agent';
import type { Preferences, SoftwareItem } from '../types/workspace';

export const categories = [
  '游戏',
  '开发',
  '办公',
  '影音',
  '系统工具',
  '通讯',
  '浏览器',
  '电商',
  '云存储',
  '其他',
];

export function memorySummary(memory: SystemMemory | null) {
  if (!memory) return null;
  const { usedBytes, totalBytes } = memory;
  if (!(totalBytes > 0 && usedBytes >= 0 && usedBytes <= totalBytes)) return null;
  return {
    used: (usedBytes / 1024 ** 3).toFixed(1),
    total: (totalBytes / 1024 ** 3).toFixed(1),
    percent: Math.round((100 * usedBytes) / totalBytes),
  };
}

export function withAssignment(map: Record<string, string>, id: string, value: string) {
  const next = { ...map };
  if (value) next[id] = value;
  else delete next[id];
  return next;
}

export function removeGroup(prefs: Preferences, id: string) {
  return {
    groups: prefs.groups.filter((g) => g.id !== id),
    groupByItem: Object.fromEntries(Object.entries(prefs.groupByItem).filter(([, group]) => group !== id)),
  };
}

// Software IDs depend on path and arguments. Move preferences with a confirmed relocation.
export function relocatePreferences(prefs: Preferences, oldId: string, newId: string) {
  const transfer = (map: Record<string, string>) => {
    if (!map[oldId]) return map;
    const next = { ...map, [newId]: map[oldId] };
    delete next[oldId];
    return next;
  };
  if (oldId === newId) return prefs;
  return {
    groupByItem: transfer(prefs.groupByItem),
    categories: transfer(prefs.categories),
    renamed: transfer(prefs.renamed ?? {}),
    split: prefs.split?.map((id) => (id === oldId ? newId : id)),
    merged: Object.fromEntries(
      Object.entries(transfer(prefs.merged ?? {})).map(([k, v]) => [k, v === oldId ? newId : v]),
    ),
    hidden: [...new Set(prefs.hidden.map((id) => (id === oldId ? newId : id)))],
  };
}

export const keyOf = (item: SoftwareItem) => item.prefId ?? item.id;

export function softwareEntries(items: SoftwareItem[], prefs: Preferences) {
  const overrides = new Set([
    ...prefs.hidden,
    ...Object.keys(prefs.categories),
    ...Object.keys(prefs.groupByItem),
    ...Object.keys(prefs.renamed ?? {}),
    ...Object.keys(prefs.merged ?? {}),
    ...Object.values(prefs.merged ?? {}),
    ...(prefs.split ?? []),
  ]);
  const rows = items.map((i) => {
    const prefId = [i.id, ...(i.aliases ?? [])].find((id) => overrides.has(id)) ?? i.prefId ?? i.id;
    return { ...i, prefId, name: prefs.renamed?.[prefId] || i.name };
  });
  const ids = new Map(rows.map((r) => [r.prefId, r]));
  const into = new Map<string, string>();
  const split = new Set(prefs.split);
  for (const [child, parent] of Object.entries(prefs.merged ?? {})) {
    if (ids.has(parent) && child !== parent) into.set(child, parent);
  }
  // A single unambiguous desktop/CLI pair may share a tile. Multiple installs remain independent.
  for (const app of rows) {
    if (!app.family?.endsWith(':desktop') || split.has(app.prefId) || into.has(app.prefId)) continue;
    const cli = rows.filter((r) => r.family === app.family!.replace(':desktop', ':cli'));
    if (cli.length !== 1 || rows.filter((r) => r.family === app.family).length !== 1) continue;
    const child = cli[0].prefId;
    if (!split.has(child) && !into.has(child) && !prefs.hidden.includes(child)) into.set(child, app.prefId);
  }
  const groups = new Map<string, SoftwareItem[]>();
  for (const row of rows) {
    let target = row.prefId;
    const visited = new Set<string>();
    while (into.has(target) && !visited.has(target)) {
      visited.add(target);
      target = into.get(target)!;
    }
    if (visited.has(target)) target = row.prefId;
    const group = groups.get(target) ?? [];
    group.push(row);
    groups.set(target, group);
  }
  const entries = [...groups].map(([id, modes]) => {
    const primary = ids.get(id)!;
    const launch = primary.missing ? (modes.find((r) => !r.missing) ?? primary) : primary;
    return {
      ...launch,
      name: primary.name,
      prefId: id,
      modes: [primary, ...modes.filter((m) => m !== primary)],
    };
  });
  const normalized = (s: string) => s.toLowerCase().replace(/\s+/g, '');
  const names = new Map<string, number>();
  for (const app of entries) {
    const k = normalized(app.name);
    names.set(k, (names.get(k) ?? 0) + 1);
  }
  return entries.map((app) => ({
    ...app,
    duplicate: !split.has(keyOf(app)) && names.get(normalized(app.name))! > 1,
  }));
}

export function splitEntries(prefs: Preferences, item: SoftwareItem) {
  const keys = (item.modes ?? [item]).map(keyOf);
  return {
    merged: Object.fromEntries(Object.entries(prefs.merged ?? {}).filter(([id]) => !keys.includes(id))),
    split: [...new Set([...(prefs.split ?? []), ...keys])],
  };
}

export function softwareView(items: SoftwareItem[], prefs: Preferences, view: string, query: string) {
  const hidden = new Set(prefs.hidden);
  const names = new Map(prefs.groups.map((g) => [g.id, g.name]));
  const counts = new Map<string, number>();
  const count = (key: string) => counts.set(key, (counts.get(key) ?? 0) + 1);
  const text = query.trim().toLowerCase();
  const entries = softwareEntries(items, prefs);
  const results = entries.filter((item) => {
    const id = keyOf(item);
    const group = prefs.groupByItem[id];
    const category = prefs.categories[id] ?? (item.isAgent ? 'Agent' : prefs.auto ? item.category : '其他');
    const component = item.component && !prefs.categories[id];
    if (
      text &&
      ![
        item.name,
        item.publisher,
        item.path,
        item.args,
        category,
        names.get(group),
        ...item.modes.flatMap((m) => [m.name, m.path]),
      ]
        .join(' ')
        .toLowerCase()
        .includes(text)
    )
      return false;
    if (hidden.has(id)) {
      count('hidden');
      return view === 'hidden';
    }
    if (component) count('系统组件');
    else if (item.missing) count('待修复');
    if (!prefs.allSoftware && (component || item.missing)) {
      return view === (component ? '系统组件' : '待修复');
    }
    const folder = names.has(group) ? group : 'ungrouped';
    count('all');
    count(folder);
    if (!component && !item.missing) count(category);
    return (
      view === 'all' ||
      view === folder ||
      view === (component ? '系统组件' : item.missing ? '待修复' : category)
    );
  });
  return { results, counts, entries, combined: items.length - entries.length };
}

export const rowHeight = 96;
export function gridWindow(width: number, height: number, scroll: number, count: number) {
  const columns = Math.max(1, Math.floor(width / 100));
  const rows = Math.ceil(count / columns);
  const visibleRows = Math.ceil(height / rowHeight) + 1;
  const first = Math.max(0, Math.min(Math.floor(scroll / rowHeight), rows - visibleRows) - 1);
  return {
    columns,
    start: first * columns,
    end: (first + visibleRows + 2) * columns,
    top: first * rowHeight,
    height: rows * rowHeight,
  };
}
