import type { LauncherConfig } from '../types/agent';

export function latestConfig(current: LauncherConfig, incoming: LauncherConfig): LauncherConfig {
  return incoming.revision >= current.revision ? incoming : current;
}

export function createFolderCoordinator() {
  let tail: Promise<void> = Promise.resolve();
  return {
    enqueue<T>(commit: () => Promise<T>): Promise<T> {
      const run = tail.then(commit);
      tail = run.then(() => undefined, () => undefined);
      return run;
    },
  };
}
