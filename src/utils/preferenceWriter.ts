import type { Preferences } from '../types/workspace';

export type PreferencePatch = Partial<Preferences> | ((previous: Preferences) => Partial<Preferences>);

export function createPreferenceWriter(
  initial: Preferences,
  save: (ui: Preferences) => Promise<void>,
  display: (ui: Preferences) => void,
  report: (message: string) => void,
) {
  let saved = initial;
  let pending = Promise.resolve();

  return (patch: PreferencePatch) => {
    // Rebase each write on the last successful save. A failed patch must not
    // reappear in a later unrelated write that was already queued.
    const write = pending.then(async () => {
      const ui = { ...saved, ...(typeof patch === 'function' ? patch(saved) : patch) };
      try {
        await save(ui);
      } catch (error) {
        throw new Error('工作区设置保存失败，' + String(error));
      }
      saved = ui;
      display(ui);
    });
    pending = write.catch((error) => report(error.message));
    return write;
  };
}
