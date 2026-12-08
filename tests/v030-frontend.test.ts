import assert from 'node:assert/strict';
import test from 'node:test';
import type {
  AgentEntry,
  AgentFolder,
  AgentStatus,
  FolderAction,
  LauncherConfig,
  ProxyStatus,
} from '../src/types/agent.ts';
import { createFolderCoordinator } from '../src/utils/folderController.ts';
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
      mihomo_secret: null,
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

test('folder queue: serializes delayed moves, remove, rename, dissolve and preserves concurrent pin', async () => {
  const coordinator = createFolderCoordinator();
  let config = makeConfig(
    [makeAgent('A'), makeAgent('B'), makeAgent('C')],
    [{ id: 'f1', name: '分组1', agent_ids: [] }],
  );

  // Simulated backend folder store with persistence delay
  let backendFolders: AgentFolder[] = structuredClone(config.folders);
  const sentActions: FolderAction[] = [];

  const delayedApply = async (action: FolderAction): Promise<AgentFolder[]> => {
    sentActions.push(action);
    await new Promise((r) => setTimeout(r, 15));
    if (action.type === 'move') {
      assert.ok('folder_id' in action, 'move action must explicitly include folder_id');
      backendFolders = backendFolders.map((f) => ({
        ...f,
        agent_ids: f.agent_ids.filter((id) => id !== action.agent_id),
      }));
      if (action.folder_id !== null) {
        const target = backendFolders.find((f) => f.id === action.folder_id);
        if (!target) throw new Error('文件夹已不存在');
        target.agent_ids.push(action.agent_id);
      }
    } else if (action.type === 'rename') {
      const target = backendFolders.find((f) => f.id === action.folder_id);
      if (!target) throw new Error('文件夹已不存在');
      target.name = action.name;
    } else if (action.type === 'dissolve') {
      const idx = backendFolders.findIndex((f) => f.id === action.folder_id);
      if (idx === -1) throw new Error('文件夹已不存在');
      backendFolders.splice(idx, 1);
    }
    return structuredClone(backendFolders);
  };

  // Start a concurrent toggle_pin before folder moves complete
  const pinToken = coordinator.captureFullConfigToken();
  const pinResponse = deferred<LauncherConfig>();

  // Rapidly click move A -> f1, move B -> f1
  const p1 = coordinator.enqueue(
    { type: 'move', agent_id: 'A', folder_id: 'f1' },
    delayedApply,
    (folders) => {
      config = { ...config, folders };
    },
  );
  const p2 = coordinator.enqueue(
    { type: 'move', agent_id: 'B', folder_id: 'f1' },
    delayedApply,
    (folders) => {
      config = { ...config, folders };
    },
  );

  await Promise.all([p1, p2]);
  assert.deepEqual(config.folders[0].agent_ids, ['A', 'B']);

  // Now the stale toggle_pin response arrives with pinned=true for C, but OLD empty folders!
  pinResponse.resolve(
    makeConfig(
      [makeAgent('A'), makeAgent('B'), makeAgent('C', { pinned: true })],
      [{ id: 'f1', name: '分组1', agent_ids: [] }],
    ),
  );
  const pinCfg = await pinResponse.promise;
  config = coordinator.mergeFullConfig(config, pinCfg, pinToken);

  // Must keep C.pinned === true AND NOT roll back folders [A, B]
  assert.equal(config.agents.find((a) => a.id === 'C')?.pinned, true);
  assert.deepEqual(config.folders[0].agent_ids, ['A', 'B']);

  // Follow-up: move A out (explicit null), rename f1, then fail on missing folder, then dissolve f1
  const p3 = coordinator.enqueue(
    { type: 'move', agent_id: 'A', folder_id: null },
    delayedApply,
    (folders) => {
      config = { ...config, folders };
    },
  );
  const p4 = coordinator.enqueue(
    { type: 'rename', folder_id: 'f1', name: '常用分组' },
    delayedApply,
    (folders) => {
      config = { ...config, folders };
    },
  );
  const pFail = coordinator.enqueue(
    { type: 'rename', folder_id: 'missing-id', name: '不存在' },
    delayedApply,
    (folders) => {
      config = { ...config, folders };
    },
  );
  const p5 = coordinator.enqueue(
    { type: 'dissolve', folder_id: 'f1' },
    delayedApply,
    (folders) => {
      config = { ...config, folders };
    },
  );

  await p3;
  await p4;
  await assert.rejects(pFail, /文件夹已不存在/);
  await p5;

  assert.deepEqual(config.folders, []);
  assert.equal(config.agents.find((a) => a.id === 'C')?.pinned, true);
  assert.deepEqual(sentActions[2], { type: 'move', agent_id: 'A', folder_id: null });
});

test('folder coordinator: authoritative delete_agent cleans folders without rolling back concurrent moves', async () => {
  const coordinator = createFolderCoordinator();
  let config = makeConfig(
    [makeAgent('A'), makeAgent('B')],
    [{ id: 'f1', name: '分组1', agent_ids: ['A'] }],
  );

  const deleteToken = coordinator.captureFullConfigToken();
  // Concurrent move B -> f1 commits before delete_agent(A) returns
  await coordinator.enqueue(
    { type: 'move', agent_id: 'B', folder_id: 'f1' },
    async () => [{ id: 'f1', name: '分组1', agent_ids: ['A', 'B'] }],
    (folders) => {
      config = { ...config, folders };
    },
  );

  // delete_agent(A) returns config without A (and stale folder without B)
  const deleteResp = makeConfig(
    [makeAgent('B')],
    [{ id: 'f1', name: '分组1', agent_ids: [] }],
  );
  config = coordinator.mergeFullConfig(config, deleteResp, deleteToken, {
    authoritativeFolders: true,
  });

  // A is pruned, B is preserved
  assert.deepEqual(config.folders[0].agent_ids, ['B']);
});

test('folder coordinator: StrictMode double-invocation of mergeFullConfig preserves authoritative folders', () => {
  const coordinator = createFolderCoordinator();
  const initialPrev = makeConfig([], []);
  const loadedCfg = makeConfig(
    [makeAgent('A'), makeAgent('B'), makeAgent('C')],
    [
      { id: 'f1', name: '桌面端应用', agent_ids: ['A', 'B'] },
      { id: 'f2', name: 'CLI 命令行', agent_ids: ['C'] },
    ],
  );

  // Simulate React 19 StrictMode invoking the setConfig updater twice with the SAME prev & token
  const token = coordinator.captureFullConfigToken();
  const firstPass = coordinator.mergeFullConfig(initialPrev, loadedCfg, token, {
    authoritativeFolders: true,
  });
  const secondPass = coordinator.mergeFullConfig(initialPrev, loadedCfg, token, {
    authoritativeFolders: true,
  });

  assert.equal(firstPass.folders.length, 2);
  assert.deepEqual(secondPass.folders, loadedCfg.folders);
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
