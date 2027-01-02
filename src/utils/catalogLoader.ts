import type { SoftwareCatalog } from '../types/workspace';

type CatalogOptions = { scan: boolean; incremental: boolean };

export function createCatalogLoader(read: (options: CatalogOptions) => Promise<SoftwareCatalog>) {
  let sequence = 0;
  let scanning: Promise<SoftwareCatalog> | undefined;

  return async (
    options: CatalogOptions,
    setCatalog: (catalog: SoftwareCatalog) => void,
    setLoading: (loading: boolean) => void,
    onNotice: (message: string, error: boolean) => void,
  ) => {
    const request = ++sequence;
    setLoading(true);
    let completed: SoftwareCatalog | undefined;
    let pending: Promise<SoftwareCatalog> | undefined;
    try {
      // Reads during discovery can return the old library. Wait for the commit,
      // then apply the latest Agent configuration and background setting.
      if (scanning) {
        completed = await scanning.catch(() => undefined);
        if (request !== sequence) return;
      }
      pending = read(options);
      if (options.scan) scanning = pending;
      const next = await pending;
      if (request !== sequence) return;
      if (!options.scan && completed?.warnings.length) {
        const warnings = [...new Set([...completed.warnings, ...next.warnings])];
        setCatalog({ ...next, warnings });
      } else {
        setCatalog(next);
      }
    } catch (e) {
      if (request === sequence && completed) setCatalog(completed);
      onNotice(String(e), true);
    } finally {
      if (pending === scanning) scanning = undefined;
      if (request === sequence) setLoading(false);
    }
  };
}
