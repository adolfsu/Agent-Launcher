import type { AgentFolder, FolderAction, LauncherConfig } from '../types/agent';

export interface FullConfigToken {
  folderEpoch: number;
}

export interface FolderCoordinator {
  enqueue(
    action: FolderAction,
    executor: (action: FolderAction) => Promise<AgentFolder[]>,
    onCommit: (folders: AgentFolder[]) => void,
  ): Promise<AgentFolder[]>;
  captureFullConfigToken(): FullConfigToken;
  mergeFullConfig(
    prev: LauncherConfig,
    incoming: LauncherConfig,
    token: FullConfigToken,
    options?: { authoritativeFolders?: boolean },
  ): LauncherConfig;
  getPendingCount(): number;
  waitForIdle(): Promise<void>;
}

type MergeDecision = 'incoming' | 'prune_prev' | 'keep_prev';

export function createFolderCoordinator(): FolderCoordinator {
  let tail: Promise<void> = Promise.resolve();
  let folderEpoch = 0;
  let pendingCount = 0;
  // Cache merge decisions per token so React StrictMode double-invocations of
  // setState(prev => mergeFullConfig(...)) remain pure and idempotent.
  const tokenDecisions = new WeakMap<FullConfigToken, MergeDecision>();

  return {
    enqueue(action, executor, onCommit) {
      pendingCount += 1;
      const run = tail.then(async () => {
        try {
          const folders = await executor(action);
          folderEpoch += 1;
          onCommit(folders);
          return folders;
        } finally {
          pendingCount -= 1;
        }
      });

      // Keep the internal serial chain alive even when an action fails.
      tail = run.then(
        () => undefined,
        () => undefined,
      );

      return run;
    },

    captureFullConfigToken() {
      return { folderEpoch };
    },

    mergeFullConfig(prev, incoming, token, options) {
      let decision = tokenDecisions.get(token);
      if (!decision) {
        const folderChangedSinceStart = folderEpoch !== token.folderEpoch;
        const hasPendingFolderOps = pendingCount > 0;

        if (options?.authoritativeFolders) {
          if (!folderChangedSinceStart && !hasPendingFolderOps) {
            folderEpoch += 1;
            decision = 'incoming';
          } else {
            decision = 'prune_prev';
          }
        } else if (folderChangedSinceStart || hasPendingFolderOps) {
          decision = 'keep_prev';
        } else {
          decision = 'incoming';
        }
        tokenDecisions.set(token, decision);
      }

      if (decision === 'incoming') {
        return incoming;
      }

      if (decision === 'prune_prev') {
        // Keep newer confirmed folder groupings, but prune any agents removed by backend.
        const validIds = new Set(incoming.agents.map((a) => a.id));
        return {
          ...incoming,
          folders: prev.folders.map((folder) => ({
            ...folder,
            agent_ids: folder.agent_ids.filter((id) => validIds.has(id)),
          })),
        };
      }

      return {
        ...incoming,
        folders: prev.folders,
      };
    },

    getPendingCount() {
      return pendingCount;
    },

    waitForIdle() {
      return tail;
    },
  };
}
