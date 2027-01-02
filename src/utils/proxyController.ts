import type { ProxyStatus } from '../types/agent';

export interface ProxyController {
  poll(
    fetcher: () => Promise<ProxyStatus>,
    onUpdate: (status: ProxyStatus) => void,
    onError?: (err: unknown) => void,
    fresh?: boolean,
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
  let reading: Promise<boolean> | undefined;

  return {
    async poll(fetcher, onUpdate, onError, fresh = false) {
      if (inFlight) return false;
      if (reading && !fresh) return reading;
      const mySeq = ++seq;
      // Explicit refreshes after a mutation need a new read, even if a poll
      // started earlier. Invalidate its response and wait for it to finish.
      if (reading) await reading;
      if (inFlight || mySeq !== seq) return false;
      const request = async () => {
        try {
          const status = await fetcher();
          if (inFlight || mySeq !== seq) return false;
          onUpdate(status);
          return true;
        } catch (err) {
          if (!inFlight && mySeq === seq) onError?.(err);
          return false;
        }
      };
      reading = request();
      try {
        return await reading;
      } finally {
        reading = undefined;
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
