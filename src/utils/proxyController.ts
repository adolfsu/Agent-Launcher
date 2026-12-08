import type { ProxyStatus } from '../types/agent';

export interface ProxyController {
  poll(
    fetcher: () => Promise<ProxyStatus>,
    onUpdate: (status: ProxyStatus) => void,
    onError?: (err: unknown) => void,
  ): Promise<boolean>;
  runAction(
    executor: () => Promise<ProxyStatus>,
    onBusyChange: (busy: boolean) => void,
    onSuccess: (status: ProxyStatus) => void,
    onError: (err: unknown) => void,
  ): Promise<boolean>;
  isBusy(): boolean;
}

export function createProxyController(): ProxyController {
  let seq = 0;
  let inFlight = false;

  return {
    async poll(fetcher, onUpdate, onError) {
      if (inFlight) return false;
      const mySeq = ++seq;
      try {
        const status = await fetcher();
        if (!inFlight && mySeq === seq) {
          onUpdate(status);
          return true;
        }
        return false;
      } catch (err) {
        if (!inFlight && mySeq === seq) onError?.(err);
        return false;
      }
    },

    async runAction(executor, onBusyChange, onSuccess, onError) {
      if (inFlight) return false;
      inFlight = true;
      const mySeq = ++seq;
      onBusyChange(true);
      try {
        const status = await executor();
        if (mySeq === seq) {
          onSuccess(status);
        }
        return true;
      } catch (err) {
        onError(err);
        return false;
      } finally {
        inFlight = false;
        onBusyChange(false);
      }
    },

    isBusy() {
      return inFlight;
    },
  };
}
