import { pollRemotePairing, requestRemotePairing } from "./remoteClient";

const SAVED_HOSTS_KEY = "seri.desktop.remoteHosts";
const ATTACHED_HOST_ID_KEY = "seri.desktop.attachedHostId";

export interface SavedRemoteHost {
  id: string;
  hostName: string;
  baseUrl: string;
  token: string;
  deviceId: string | null;
  addedAtMs: number;
}

type HostListener = (host: SavedRemoteHost | null) => void;
const listeners = new Set<HostListener>();

export function listSavedRemoteHosts(): SavedRemoteHost[] {
  if (typeof window === "undefined") return [];
  try {
    const raw = window.localStorage.getItem(SAVED_HOSTS_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    return parsed.filter(
      (item): item is SavedRemoteHost =>
        Boolean(item) &&
        typeof item.id === "string" &&
        typeof item.hostName === "string" &&
        typeof item.baseUrl === "string" &&
        typeof item.token === "string",
    );
  } catch {
    return [];
  }
}

function writeSavedRemoteHosts(hosts: SavedRemoteHost[]): void {
  if (typeof window === "undefined") return;
  try {
    window.localStorage.setItem(SAVED_HOSTS_KEY, JSON.stringify(hosts));
  } catch {
    // Ignore storage quota errors.
  }
}

export function saveRemoteHost(host: SavedRemoteHost): SavedRemoteHost[] {
  const existing = listSavedRemoteHosts().filter((h) => h.baseUrl !== host.baseUrl);
  const next = [host, ...existing];
  writeSavedRemoteHosts(next);
  return next;
}

export function removeSavedRemoteHost(hostId: string): SavedRemoteHost[] {
  const next = listSavedRemoteHosts().filter((h) => h.id !== hostId);
  writeSavedRemoteHosts(next);
  if (getAttachedRemoteHost()?.id === hostId) {
    detachRemoteHost();
  }
  return next;
}

export function getAttachedRemoteHost(): SavedRemoteHost | null {
  if (typeof window === "undefined") return null;
  try {
    const activeId = window.localStorage.getItem(ATTACHED_HOST_ID_KEY);
    if (!activeId) return null;
    return listSavedRemoteHosts().find((h) => h.id === activeId) ?? null;
  } catch {
    return null;
  }
}

export function attachRemoteHost(hostId: string): SavedRemoteHost | null {
  const found = listSavedRemoteHosts().find((h) => h.id === hostId) ?? null;
  if (!found || typeof window === "undefined") return null;
  try {
    window.localStorage.setItem(ATTACHED_HOST_ID_KEY, found.id);
  } catch {
    // Ignore storage quota errors.
  }
  for (const listener of listeners) {
    listener(found);
  }
  return found;
}

export function detachRemoteHost(): void {
  if (typeof window !== "undefined") {
    try {
      window.localStorage.removeItem(ATTACHED_HOST_ID_KEY);
    } catch {
      // Ignore storage quota errors.
    }
  }
  for (const listener of listeners) {
    listener(null);
  }
}

export function subscribeAttachedRemoteHost(listener: HostListener): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function parseHostPairUrl(raw: string): { baseUrl: string; pairToken: string } | null {
  try {
    const parsed = new URL(raw.trim());
    if (parsed.protocol !== "http:" && parsed.protocol !== "https:") {
      return null;
    }
    const pairToken = parsed.searchParams.get("pair")?.trim() ?? "";
    if (!pairToken) return null;
    return {
      baseUrl: parsed.origin,
      pairToken,
    };
  } catch {
    return null;
  }
}

export async function startHostLinkFromPairUrl(
  pairUrl: string,
  deviceName: string,
  onPendingCode?: (code: string) => void,
): Promise<SavedRemoteHost> {
  const parsed = parseHostPairUrl(pairUrl);
  if (!parsed) {
    throw new Error("Paste the pairing link from your host computer's Link a phone screen.");
  }

  const req = await requestRemotePairing(parsed.pairToken, deviceName, "Desktop", parsed.baseUrl);
  onPendingCode?.(req.confirmationCode);

  const deadline = Math.min(req.expiresAtMs, Date.now() + 180_000);
  while (Date.now() < deadline) {
    await new Promise((resolve) => window.setTimeout(resolve, 1_400));
    const poll = await pollRemotePairing(req.requestId, parsed.pairToken, parsed.baseUrl);
    if (poll.status === "approved") {
      const saved: SavedRemoteHost = {
        id: `host-${Date.now()}`,
        hostName: poll.hostName,
        baseUrl: parsed.baseUrl,
        token: poll.deviceToken,
        deviceId: poll.deviceId,
        addedAtMs: Date.now(),
      };
      saveRemoteHost(saved);
      return saved;
    }
    if (poll.status === "rejected") {
      throw new Error("Connection request was declined on the host computer.");
    }
    if (poll.status === "expired") {
      throw new Error("Pairing link expired. Generate a fresh one on the host computer.");
    }
  }
  throw new Error("Timed out waiting for approval on the host computer.");
}
