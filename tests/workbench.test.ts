import assert from 'node:assert/strict';
import test from 'node:test';
import type {
  AgentEntry,
  AgentFolder,
  AgentStatus,
  LauncherConfig,
  ProxyStatus,
} from '../src/types/agent.ts';
import { createFolderCoordinator, latestConfig } from '../src/utils/folderController.ts';
import { createProxyController } from '../src/utils/proxyController.ts';
import { formatAmbientSpeed, normalizeAmbientSpeed } from '../src/utils/theme.ts';
import {
  computeDockTooltipPosition,
  formatStopIdleSkipDetail,
  getDockStateLabel,
  getDockStatusBadge,
  getTileIconTitle,
  planStopIdleAgents,
  resolvePrimaryAction,
  resolveSecondaryAction,
} from '../src/utils/windowActions.ts';

function makeAgent(id: string, overrides: Partial<AgentEntry> = {}): AgentEntry {
  return {
    id,
    name: `Agent ${id}`,
    signature_id: null,
    kind: 'desktop',
    launch_mode: 'executable',
    executable_path: `C:\\Apps\\${id}.exe`,
    args: '',
    working_dir: null,
    process_names: [`${id}.exe`],
    description: '',
    tags: [],
    pinned: false,
    is_auto_detected: false,
    ...overrides,
  };
}

function makeConfig(agents: AgentEntry[], folders: AgentFolder[] = []): LauncherConfig {
  return {
    revision: 0,
    auto_check_update: true,
    audio_relay: { enabled: false, warn_before_limit: true },
    skipped_version: null,
    agents,
    scan_dirs: [],
    recent_dirs: [],
    toggle_shortcut: 'Alt+Shift+A',
    hide_shortcut: 'Ctrl+Alt+H',
    folders,
    proxy_config: {
      vpn_agent_id: null,
      proxy_server: '127.0.0.1:7897',
      mihomo_api_url: null,
      has_mihomo_secret: false,
    },
    stop_all_whitelist: [],
  };
}

function deferred<T>() {
  let resolve!: (value: T | PromiseLike<T>) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

test('folder mutations execute in order and a failed action does not block the next', async () => {
  const queue = createFolderCoordinator();
  const gate = deferred<void>();
  const events: string[] = [];
  const move = queue.enqueue(async () => { await gate.promise; events.push('move'); });
  const missing = queue.enqueue(async () => { events.push('missing'); throw Error('missing'); });
  const dissolve = queue.enqueue(async () => { events.push('dissolve'); });
  gate.resolve();
  await move;
  await assert.rejects(missing, /missing/);
  await dissolve;
  assert.deepEqual(events, ['move', 'missing', 'dissolve']);
});

test('out-of-order full responses preserve a later pin, folder move and authoritative deletion', () => {
  const old = makeConfig([makeAgent('A'), makeAgent('B')]);
  const moved = { ...old, revision: 1, folders: [{ id: 'f', name: 'tools', agent_ids: ['A', 'B'] }] };
  const pinned = { ...moved, revision: 2, agents: [makeAgent('A'), makeAgent('B', { pinned: true })] };
  const removed = { ...pinned, revision: 3, agents: [pinned.agents[1]], folders: [{ ...moved.folders[0], agent_ids: ['B'] }] };
  assert.equal(latestConfig(pinned, moved), pinned);
  assert.equal(latestConfig(old, removed), removed);
  for (const stale of [old, moved, pinned]) assert.equal(latestConfig(removed, stale), removed);
  assert.equal(latestConfig(removed, removed), removed);
});

test('overlapping proxy ticks share one read and one update', async () => {
  const controller = createProxyController();
  const pending = deferred<ProxyStatus>();
  let reads = 0;
  let updates = 0;
  const tick = () => controller.poll(() => { reads++; return pending.promise; }, () => { updates++; });
  const both = Promise.all([tick(), tick()]);
  assert.equal(reads, 1);
  pending.resolve({ enabled: false } as ProxyStatus);
  assert.deepEqual(await both, [true, true]);
  assert.equal(updates, 1);
});

test('fresh reads wait for a stale poll and a later success clears the error', async () => {
  const controller = createProxyController();
  const pending = deferred<ProxyStatus>();
  let state = 'loading';
  const update = () => { state = 'ready'; };
  const failed = () => { state = 'failed'; };
  const older = controller.poll(() => pending.promise, update, failed);
  let called = false;
  const fresh = controller.poll(async () => { called = true; throw Error('read'); }, update, failed, true);
  assert.equal(called, false);
  pending.resolve({ enabled: true } as ProxyStatus);
  assert.equal(await older, false);
  await fresh;
  assert.equal(state, 'failed');
  await controller.poll(() => pending.promise, update, failed);
  assert.equal(state, 'ready');
});

test('window actions: covers all 4 running/window_state combinations for primary and secondary clicks', () => {
  const cli = makeAgent('codex-cli', { kind: 'cli', launch_mode: 'cli_terminal', name: 'Codex CLI' });

  // 1. false / hidden -> restore existing window, do NOT start new instance
  const stoppedHidden: AgentStatus = {
    id: cli.id,
    running: false,
    pids: [],
    instance_count: 0,
    memory_mb: 0,
    window_state: 'hidden',
    activity: 'idle',
    cpu_percent: 0,
    io_kbps: 0,
  };
  assert.equal(resolvePrimaryAction(stoppedHidden), 'restore');
  assert.equal(resolveSecondaryAction(stoppedHidden), 'restore');
  assert.match(getTileIconTitle(cli, stoppedHidden), /恢复原窗口/);
  assert.doesNotMatch(getTileIconTitle(cli, stoppedHidden), /启动|重启/);
  assert.match(getDockStateLabel(stoppedHidden), /恢复原窗口/);

  // 2. true / hidden -> restore existing window
  const runningHidden: AgentStatus = { ...stoppedHidden, running: true };
  assert.equal(resolvePrimaryAction(runningHidden), 'restore');
  assert.equal(resolveSecondaryAction(runningHidden), 'restore');

  // 3. false / visible and true / visible -> activate existing window, right-click hides
  const stoppedVisible: AgentStatus = { ...stoppedHidden, window_state: 'visible' };
  const runningVisible: AgentStatus = { ...stoppedHidden, running: true, window_state: 'visible' };
  assert.equal(resolvePrimaryAction(stoppedVisible), 'activate');
  assert.equal(resolveSecondaryAction(stoppedVisible), 'hide');
  assert.equal(resolvePrimaryAction(runningVisible), 'activate');
  assert.equal(resolveSecondaryAction(runningVisible), 'hide');

  // 4. false / none -> start flow
  const stoppedNone: AgentStatus = { ...stoppedHidden, window_state: 'none' };
  assert.equal(resolvePrimaryAction(stoppedNone), 'start');
  assert.equal(resolveSecondaryAction(stoppedNone), 'none');
  assert.match(getTileIconTitle(cli, stoppedNone), /左键启动/);

  // 5. true / none -> background-only notice, no start
  const runningNone: AgentStatus = { ...stoppedHidden, running: true, window_state: 'none' };
  assert.equal(resolvePrimaryAction(runningNone), 'background_only');
  assert.equal(resolveSecondaryAction(runningNone), 'none');
  assert.match(getTileIconTitle(cli, runningNone), /后台运行中/);
});

test('proxy controller: blocks duplicate toggle, preserves state on timeout, discards stale poll, handles named-pipe mode', async () => {
  const controller = createProxyController();
  let uiStatus: ProxyStatus = {
    enabled: false,
    server: '127.0.0.1:7897',
    vpn_running: true,
    vpn_agent_id: 'clash',
    vpn_agent_name: 'Clash Verge',
    mihomo_reachable: true,
    mihomo_mode: 'rule',
  };
  let busy = false;
  const successes: ProxyStatus[] = [];
  const errors: string[] = [];

  // 1. In-flight poll starts while proxy is disabled
  const stalePoll = deferred<ProxyStatus>();
  const pollPromise = controller.poll(
    () => stalePoll.promise,
    (st) => {
      uiStatus = st;
    },
  );

  // 2. User toggles proxy ON -> while pending, duplicate click must be blocked
  const toggleCall = deferred<ProxyStatus>();
  let toggleExecutions = 0;
  const firstToggle = controller.runAction(
    () => {
      toggleExecutions += 1;
      return toggleCall.promise;
    },
    (b) => {
      busy = b;
    },
    (st) => {
      uiStatus = st;
      successes.push(st);
    },
    (err) => {
      errors.push(String(err));
    },
  );

  assert.equal(busy, true);
  assert.equal(controller.isBusy(), true);

  // Duplicate toggle while first is in flight
  const duplicateToggle = await controller.runAction(
    () => {
      toggleExecutions += 1;
      return Promise.resolve(uiStatus);
    },
    () => {},
    () => {},
    () => {},
  );
  assert.equal(duplicateToggle, false);
  assert.equal(toggleExecutions, 1);

  // Poll triggered while action is in flight must be skipped
  let pollSkippedCalled = false;
  const skippedPoll = await controller.poll(
    async () => {
      pollSkippedCalled = true;
      return uiStatus;
    },
    () => {},
  );
  assert.equal(skippedPoll, false);
  assert.equal(pollSkippedCalled, false);

  // First toggle succeeds (e.g., named-pipe Clash Verge returns reachable + mode 'rule')
  toggleCall.resolve({ ...uiStatus, enabled: true, mihomo_reachable: true, mihomo_mode: 'rule' });
  assert.equal(await firstToggle, true);
  assert.equal(busy, false);
  assert.equal(uiStatus.enabled, true);
  assert.equal(successes.length, 1);

  // Now the earlier stale poll resolves with enabled: false -> MUST NOT flip UI back!
  stalePoll.resolve({ ...uiStatus, enabled: false });
  assert.equal(await pollPromise, false);
  assert.equal(uiStatus.enabled, true);

  // 3. Timeout / failure when toggling proxy -> keeps previous state, no success callback
  const failed = await controller.runAction(
    () => Promise.reject(new Error('代理端口 127.0.0.1:7897 在 8 秒内未就绪')),
    (b) => {
      busy = b;
    },
    (st) => {
      uiStatus = st;
      successes.push(st);
    },
    (err) => {
      errors.push(String(err));
    },
  );
  assert.equal(failed, false);
  assert.equal(busy, false);
  assert.equal(uiStatus.enabled, true);
  assert.equal(successes.length, 1);
  assert.match(errors[0], /未就绪/);

  // 4. Named-pipe mode switch returns same ProxyStatus shape as HTTP mode
  const switched = await controller.runAction(
    async () => ({ ...uiStatus, mihomo_reachable: true, mihomo_mode: 'global' }),
    (b) => {
      busy = b;
    },
    (st) => {
      uiStatus = st;
      successes.push(st);
    },
    (err) => {
      errors.push(String(err));
    },
  );
  assert.equal(switched, true);
  assert.equal(uiStatus.mihomo_mode, 'global');
});

test('dock status badge stays consistent with window state across all 6 combinations', () => {
  const base: AgentStatus = {
    id: 'cli',
    running: false,
    pids: [],
    instance_count: 0,
    memory_mb: 0,
    window_state: 'none',
    activity: 'idle',
    cpu_percent: 0,
    io_kbps: 0,
  };

  assert.deepEqual(getDockStatusBadge(base), { label: '未启动', tone: 'stopped' });
  assert.deepEqual(
    getDockStatusBadge({ ...base, running: false, window_state: 'visible' }),
    { label: '窗口已打开', tone: 'running' },
  );
  assert.deepEqual(
    getDockStatusBadge({ ...base, running: false, window_state: 'hidden' }),
    { label: '窗口已隐藏', tone: 'hidden' },
  );
  assert.deepEqual(
    getDockStatusBadge({ ...base, running: true, window_state: 'visible', memory_mb: 512 }),
    { label: '运行中 · 512 MB', tone: 'running' },
  );
  assert.deepEqual(
    getDockStatusBadge({ ...base, running: true, window_state: 'hidden', memory_mb: 256 }),
    { label: '后台隐藏 · 256 MB', tone: 'hidden' },
  );
  assert.deepEqual(
    getDockStatusBadge({ ...base, running: true, activity: 'busy', window_state: 'visible', memory_mb: 1024 }),
    { label: '忙碌 · 1024 MB', tone: 'busy' },
  );
});

test('dock tooltip position tracks moved focus target, clamps to viewport, and hides when scrolled out of view', () => {
  const viewport = { width: 880, height: 600 };
  const scrollRect = { left: 420, right: 820 };

  // Reordered button moved 104px left stays centered on new button rect
  const before = computeDockTooltipPosition(
    { left: 600, right: 644, top: 120, bottom: 164, width: 44, height: 44 },
    viewport,
    scrollRect,
  );
  const after = computeDockTooltipPosition(
    { left: 496, right: 540, top: 120, bottom: 164, width: 44, height: 44 },
    viewport,
    scrollRect,
  );
  assert.deepEqual(before, { left: 622, top: 172 });
  assert.deepEqual(after, { left: 518, top: 172 });
  assert.equal((before?.left ?? 0) - (after?.left ?? 0), 104);

  // Clamps near right edge of viewport
  const nearRight = computeDockTooltipPosition(
    { left: 780, right: 824, top: 120, bottom: 164, width: 44, height: 44 },
    viewport,
    scrollRect,
  );
  assert.deepEqual(nearRight, { left: 880 - 144 - 12, top: 172 });

  // Flips above when insufficient room below
  const nearBottom = computeDockTooltipPosition(
    { left: 520, right: 564, top: 520, bottom: 564, width: 44, height: 44 },
    viewport,
    scrollRect,
  );
  assert.deepEqual(nearBottom, { left: 542, bottom: 600 - 520 + 8 });

  // Hidden when scrolled completely outside container bounds
  const scrolledOut = computeDockTooltipPosition(
    { left: 360, right: 404, top: 120, bottom: 164, width: 44, height: 44 },
    viewport,
    scrollRect,
  );
  assert.equal(scrolledOut, null);
});

test('ambient background motion speed clamps, snaps to 0.25 steps, and formats off state', () => {
  assert.equal(normalizeAmbientSpeed(0), 0);
  assert.equal(normalizeAmbientSpeed(-1), 0);
  assert.equal(normalizeAmbientSpeed(3.5), 2);
  assert.equal(normalizeAmbientSpeed(1.13), 1.25);
  assert.equal(normalizeAmbientSpeed('0.5'), 0.5);
  assert.equal(normalizeAmbientSpeed('invalid'), 1);
  assert.equal(formatAmbientSpeed(0), '已关闭');
  assert.equal(formatAmbientSpeed(1), '1×');
  assert.equal(formatAmbientSpeed(1.5), '1.5×');
});

test('planStopIdleAgents stops only running idle non-whitelisted agents without double counting', () => {
  const agents = [
    makeAgent('idle-stop'),
    makeAgent('busy-skip'),
    makeAgent('wl-idle-skip', { kind: 'vpn' }),
    makeAgent('wl-busy-skip', { kind: 'router' }),
    makeAgent('stopped-ignore'),
  ];
  const makeStatus = (
    id: string,
    running: boolean,
    activity: 'idle' | 'busy' = 'idle',
  ): AgentStatus => ({
    id,
    running,
    pids: running ? [agents.findIndex((a) => a.id === id) + 1] : [],
    idle_token: running && activity === 'idle' ? id : null,
    instance_count: running ? 1 : 0,
    memory_mb: running ? 128 : 0,
    window_state: running ? 'visible' : 'none',
    activity,
    cpu_percent: 0,
    io_kbps: 0,
  });
  const statuses: Record<string, AgentStatus> = {
    'idle-stop': makeStatus('idle-stop', true, 'idle'),
    'busy-skip': makeStatus('busy-skip', true, 'busy'),
    'wl-idle-skip': makeStatus('wl-idle-skip', true, 'idle'),
    'wl-busy-skip': makeStatus('wl-busy-skip', true, 'busy'),
    'stopped-ignore': makeStatus('stopped-ignore', false, 'idle'),
  };

  const plan = planStopIdleAgents(agents, statuses, ['wl-idle-skip', 'wl-busy-skip', 'missing']);
  assert.deepEqual(
    plan.targets.map((a) => a.id),
    ['idle-stop'],
  );
  assert.deepEqual(
    plan.skippedBusy.map((a) => a.id),
    ['busy-skip'],
  );
  assert.deepEqual(
    plan.skippedWhitelisted.map((a) => a.id),
    ['wl-idle-skip', 'wl-busy-skip'],
  );
  assert.equal(
    formatStopIdleSkipDetail(plan.skippedBusy.length, plan.skippedWhitelisted.length),
    '1 个忙碌、2 个白名单',
  );
  assert.equal(formatStopIdleSkipDetail(0, 0), '');
  statuses['idle-stop'].pids = statuses['wl-idle-skip'].pids;
  assert.equal(planStopIdleAgents(agents, statuses, ['wl-idle-skip', 'wl-busy-skip']).targets.length, 0);
  statuses['idle-stop'].pids = [12];
  statuses['idle-stop'].idle_token = null;
  assert.equal(planStopIdleAgents(agents, statuses, ['wl-idle-skip', 'wl-busy-skip']).targets.length, 0);
});
