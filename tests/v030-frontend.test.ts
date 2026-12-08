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
import {
  getDockStateLabel,
  getTileIconTitle,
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

test('proxy status read error survives an older successful poll and clears on a new read', async () => {
  const controller = createProxyController();
  const pending = deferred<ProxyStatus>();
  let state = 'loading';
  const update = () => { state = 'ready'; };
  const failed = () => { state = 'failed'; };
  const older = controller.poll(() => pending.promise, update, failed);
  await controller.poll(async () => { throw Error('read'); }, update, failed);
  pending.resolve({ enabled: true } as ProxyStatus);
  await older;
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
