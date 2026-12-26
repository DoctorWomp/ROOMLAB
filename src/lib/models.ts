import { useEffect, useState } from "react";
import { api } from "./api";
import type { ProviderConfig, ProviderHealth } from "./schemas";

/** The models the connected server offers now. `one`: a server that only ever has one. */
export function useServerModels(p: ProviderConfig): { models: ProviderHealth["models"] | null; one: boolean } {
  const [models, setModels] = useState<ProviderHealth["models"] | null>(null);
  const one = p.provider_kind === "MANAGED_LOCAL";
  const ask = !one && p.provider_kind !== "DEMO";
  useEffect(() => {
    setModels(null);
    let gone = false;
    if (ask) api.providerTest(p.base_url, null, p.remote_acknowledged).then((h) => { if (!gone && h.ok) setModels(h.models); }).catch(() => {});
    return () => { gone = true; };
  }, [ask, p.base_url, p.remote_acknowledged]);
  return { models, one };
}
