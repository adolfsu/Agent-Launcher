import assert from 'node:assert/strict';
import test from 'node:test';
import { createPreferenceWriter } from '../src/utils/preferenceWriter.ts';
import { createCatalogLoader } from '../src/utils/catalogLoader.ts';
import type { Preferences, SoftwareCatalog, SoftwareItem } from '../src/types/workspace.ts';
import {
  gridWindow,
  memorySummary,
  relocatePreferences,
  removeGroup,
  rowHeight,
  softwareView,
  splitEntries,
  withAssignment,
} from '../src/utils/workspace.ts';

function software(id: string): SoftwareItem {
  return {
    id,
    name: id,
    category: '办公',
    path: 'C:\\' + id + '.exe',
    source: '测试',
    args: '',
    version: null,
    publisher: null,
    isAgent: false,
    agentId: null,
    missing: false,
    candidatePaths: [],
    needsConfirmation: false,
    recognized: false,
  };
}

const catalog = [
  software('editor'),
  software('music'),
  software('hidden'),
  { ...software('agent-1'), isAgent: true, agentId: '1' },
];
const prefs: Preferences = {
  background: true,
  auto: true,
  hidden: ['hidden'],
  categories: { music: '影音' },
  groups: [
    { id: 'g1', name: '工作' },
    { id: 'g2', name: '生活' },
  ],
  groupByItem: { editor: 'g1', 'agent-1': 'g1', hidden: 'g1', music: 'g2' },
};
const ids = (view: string, p = prefs, query = '') =>
  softwareView(catalog, p, view, query).results.map((i) => i.id);

test('a settings change during a full scan reads the committed catalog with the latest options', async () => {
  const gate = Promise.withResolvers<void>();
  let saved: SoftwareCatalog = { items: [], merged: 0, filtered: 0, warnings: [], scannedAt: 0 };
  const requests: boolean[] = [];
  const load = createCatalogLoader(async ({ scan, incremental }) => {
    if (scan) {
      await gate.promise;
      saved = { ...saved, items: [software('new')], scannedAt: 1 };
      return { ...saved, warnings: ['部分目录不可读'] };
    } else {
      requests.push(incremental);
    }
    return saved;
  });
  const shown: SoftwareCatalog[] = [];
  const loading: boolean[] = [];
  const refresh = (scan: boolean, incremental: boolean) => load(
    { scan, incremental }, (value) => shown.push(value), (value) => loading.push(value), assert.fail,
  );
  const full = refresh(true, true);
  const earlier = refresh(false, true);
  const update = refresh(false, false);
  await Promise.resolve();
  assert.deepEqual(requests, []);
  gate.resolve();
  await Promise.all([full, earlier, update]);
  assert.deepEqual(shown.map((value) => value.scannedAt), [1]);
  assert.deepEqual(shown[0].warnings, ['部分目录不可读']);
  assert.deepEqual(requests, [false]);
  assert.deepEqual(loading, [true, true, true, false]);
});

test('a failed scan reports once and releases the pending catalog read', async () => {
  const gate = Promise.withResolvers<SoftwareCatalog>();
  const existing: SoftwareCatalog = { items: [], merged: 0, filtered: 0, warnings: [], scannedAt: 2 };
  const load = createCatalogLoader(async ({ scan }) => scan ? gate.promise : existing);
  const shown: SoftwareCatalog[] = [];
  const errors: string[] = [];
  const refresh = (scan: boolean) => load(
    { scan, incremental: false }, (value) => shown.push(value), () => {}, (message) => errors.push(message),
  );
  const requests = Promise.all([refresh(true), refresh(false)]);
  gate.reject('扫描中断');
  await requests;
  assert.deepEqual(shown, [existing]);
  assert.deepEqual(errors, ['扫描中断']);
});

test('failed saves reject before success, report the error and let later writes recover', async () => {
  const gate = Promise.withResolvers<void>();
  const errors: string[] = [];
  const shown: Preferences[] = [];
  let calls = 0;
  const change = createPreferenceWriter(prefs, async () => {
    if (++calls === 1) await gate.promise;
  }, (ui) => shown.push(ui), (message) => errors.push(message));
  let success = false;
  const hide = change({ hidden: ['editor'] }).then(() => { success = true; });
  const retry = change((prev) => ({ background: !prev.background }));
  await Promise.resolve();
  assert.equal(calls, 1);
  assert.equal(success, false);
  gate.reject('只读');
  await assert.rejects(hide, /设置保存失败.*只读/);
  await retry;
  assert.equal(success, false);
  assert.equal(errors.length, 1);
  assert.deepEqual(shown, [{ ...prefs, background: false }]);
});

test('custom groups coexist with automatic categories, Agent and hidden filters', () => {
  assert.deepEqual(ids('g1'), ['editor', 'agent-1']);
  assert.deepEqual(ids('all', prefs, '工作'), ['editor', 'agent-1']);
  assert.deepEqual(ids('hidden'), ['hidden']);
  assert.deepEqual(ids('Agent'), ['agent-1']);
  assert.deepEqual(ids('办公'), ['editor']);
  assert.deepEqual(ids('影音', { ...prefs, auto: false }), ['music']);
  assert.deepEqual(ids('其他', { ...prefs, auto: false }), ['editor']);
  assert.equal(softwareView(catalog, prefs, 'all', '').counts.get('g1'), 2);
});

test('moving, renaming and deleting groups preserve software and hidden choices', () => {
  const moved = { ...prefs, groupByItem: withAssignment(prefs.groupByItem, 'editor', 'g2') };
  assert.deepEqual(ids('g2', moved), ['editor', 'music']);
  assert.deepEqual(ids('g1', moved), ['agent-1']);
  const renamed = { ...moved, groups: moved.groups.map((g) => (g.id === 'g2' ? { ...g, name: '娱乐' } : g)) };
  assert.deepEqual(ids('all', renamed, '娱乐'), ['editor', 'music']);
  const removed = { ...renamed, ...removeGroup(renamed, 'g1') };
  assert.deepEqual(ids('ungrouped', removed), ['agent-1']);
  assert.deepEqual(removed.groupByItem, { editor: 'g2', music: 'g2' });
  assert.deepEqual(ids('hidden', removed), ['hidden']);
  assert.deepEqual(ids('all', removed), ids('all'));
  assert.deepEqual(withAssignment(removed.groupByItem, 'music', ''), { editor: 'g2' });
});

test('path changes carry group, category and visibility to the new software ID', () => {
  const original = { ...prefs, hidden: ['music'] };
  const next = relocatePreferences(original, 'music', 'new-player');
  assert.equal(next.groupByItem.music, undefined);
  assert.equal(next.groupByItem['new-player'], 'g2');
  assert.deepEqual(next.categories, { 'new-player': '影音' });
  assert.deepEqual(next.hidden, ['new-player']);
  assert.deepEqual(relocatePreferences(original, 'music', 'music'), original);
});

test('grid window covers visible rows, keyboard neighbors and the final partial row after resizing', () => {
  for (const width of [610, 852, 1100]) {
    for (const count of [0, 1, 56, 505]) {
      const height = 497;
      const cols = Math.floor(width / 100);
      const fullHeight = Math.ceil(count / cols) * rowHeight;
      for (const top of [0, 39, 246, 1188, fullHeight + 900]) {
        const grid = gridWindow(width, height, top, count);
        const actualTop = Math.min(top, Math.max(0, fullHeight - height));
        assert.equal(grid.height, fullHeight);
        assert.equal(grid.columns, cols);
        assert.ok(grid.top <= Math.max(0, actualTop - rowHeight));
        assert.ok(grid.end >= Math.min(count, Math.ceil((actualTop + height) / rowHeight) * cols + cols));
        assert.equal(grid.start, (grid.top / rowHeight) * cols);
        assert.ok(grid.end - grid.start <= 9 * cols);
      }
    }
  }
});

test('system memory uses physical used / total, including zero and unavailable readings', () => {
  const gb = 1024 ** 3;
  assert.deepEqual(memorySummary({ usedBytes: 9.5 * gb, totalBytes: 16 * gb }), {
    used: '9.5',
    total: '16.0',
    percent: 59,
  });
  assert.deepEqual(memorySummary({ usedBytes: 0, totalBytes: 8 * gb }), {
    used: '0.0',
    total: '8.0',
    percent: 0,
  });
  assert.equal(memorySummary({ usedBytes: 0, totalBytes: 0 }), null);
  assert.equal(memorySummary({ usedBytes: 8, totalBytes: 7 }), null);
  assert.equal(memorySummary(null), null);
});

test('default list and category totals exclude components, hidden and missing rows', () => {
  const items = [
    ...catalog,
    { ...software('runtime'), component: true, category: '系统组件' },
    { ...software('lost'), missing: true },
  ];
  const view = softwareView(items, prefs, 'all', '');
  assert.equal(view.results.length, 3);
  assert.equal(view.counts.get('系统组件'), 1);
  assert.equal(view.counts.get('待修复'), 1);
  assert.equal(softwareView(items, prefs, '系统组件', '').results[0].name, 'runtime');
  assert.equal(softwareView(items, { ...prefs, allSoftware: true }, 'all', '').results.length, 5);
  assert.equal(softwareView(items, prefs, 'all', 'editor').counts.get('all'), 1);
});

test('a hidden desktop stays hidden with CLI after a rescan, split is persisted', () => {
  const items = [
    { ...software('desktop'), family: 'opencode:desktop' },
    { ...software('cli'), family: 'opencode:cli' },
  ];
  const initial = softwareView(items, prefs, 'all', '');
  assert.equal(initial.results.length, 1);
  assert.equal(initial.results[0].modes?.length, 2);
  assert.equal(softwareView(items, { ...prefs, hidden: ['desktop'] }, 'all', '').results.length, 0);
  const split = { ...prefs, ...splitEntries(prefs, initial.results[0]) };
  assert.equal(
    softwareView([...items].reverse(), JSON.parse(JSON.stringify(split)), 'all', '').results.length,
    2,
  );
});

test('same names alone are flagged, explicit merges and aliases keep custom settings', () => {
  const items = [
    { ...software('new'), name: 'Studio', aliases: ['old'] },
    { ...software('elsewhere'), name: 'Studio' },
  ];
  assert.ok(softwareView(items, prefs, 'all', '').results.every((i) => i.duplicate));
  const corrected = {
    ...prefs,
    merged: { elsewhere: 'old' },
    renamed: { old: '编辑器' },
    categories: { old: '开发' },
  };
  const after = softwareView(items, JSON.parse(JSON.stringify(corrected)), '开发', '');
  assert.equal(after.results[0].name, '编辑器');
  assert.equal(after.results[0].modes?.length, 2);
  assert.equal(after.counts.get('all'), 1);
  const fresh = { ...corrected, ...splitEntries(corrected, after.results[0]) };
  assert.equal(softwareView(items, fresh, 'all', '').results.length, 2);
  assert.equal(softwareView(items, { ...corrected, hidden: ['old'] }, 'all', '').results.length, 0);
});
