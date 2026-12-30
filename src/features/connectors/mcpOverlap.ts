import type {
  ConnectorAccountView_Serialize,
  ConnectorDescriptor_Serialize,
  McpRegistryServerEntry,
  McpServerStatusView,
} from "../../bindings/tauri";

export interface ManagedMcpOverlap {
  descriptor: ConnectorDescriptor_Serialize;
  connectedAccount: ConnectorAccountView_Serialize | null;
}

interface ParsedMcpUrl {
  origin: string;
  hostname: string;
  normalizedPath: string;
  normalizedUrl: string;
}

const HTTP_URL_PATTERN = /https?:\/\/[^\s"'<>]+/gi;

function parseMcpUrl(raw: string): ParsedMcpUrl | null {
  const trimmed = raw.trim();
  if (!trimmed) return null;

  let parsed: URL;
  try {
    parsed = new URL(trimmed);
  } catch {
    return null;
  }

  if (parsed.protocol !== "http:" && parsed.protocol !== "https:") {
    return null;
  }

  const hostname = parsed.hostname.toLowerCase();
  const origin = `${parsed.protocol}//${parsed.host.toLowerCase()}`;
  let normalizedPath = parsed.pathname.replace(/\/+$/, "");
  if (normalizedPath.toLowerCase().endsWith("/readonly")) {
    normalizedPath = normalizedPath.slice(0, -"/readonly".length).replace(/\/+$/, "");
  }

  return {
    origin,
    hostname,
    normalizedPath,
    normalizedUrl: `${origin}${normalizedPath}`,
  };
}

export function normalizeMcpEndpointUrl(raw: string): string | null {
  return parseMcpUrl(raw)?.normalizedUrl ?? null;
}

function mcpUrlsOverlap(candidate: ParsedMcpUrl, managed: ParsedMcpUrl): boolean {
  if (candidate.origin === managed.origin) {
    const candidatePath = candidate.normalizedPath.toLowerCase();
    const managedPath = managed.normalizedPath.toLowerCase();

    if (candidatePath === managedPath) {
      return true;
    }

    if (managedPath.length > 0 && candidatePath.startsWith(`${managedPath}/`)) {
      return true;
    }

    return managed.hostname.startsWith("mcp.");
  }

  return managed.hostname.startsWith("mcp.") && candidate.hostname.endsWith(`.${managed.hostname}`);
}

function extractDescriptorMcpEndpoints(descriptor: ConnectorDescriptor_Serialize): ParsedMcpUrl[] {
  const endpoints: ParsedMcpUrl[] = [];
  for (const mode of descriptor.authModes) {
    if (mode.flow.kind === "mcp-oauth") {
      const primary = parseMcpUrl(mode.flow.mcpEndpointUrl);
      if (primary) endpoints.push(primary);
      if (mode.flow.readonlyEndpointUrl) {
        const readonly = parseMcpUrl(mode.flow.readonlyEndpointUrl);
        if (readonly) endpoints.push(readonly);
      }
    } else if (mode.flow.kind === "public-mcp") {
      const primary = parseMcpUrl(mode.flow.mcpEndpointUrl);
      if (primary) endpoints.push(primary);
    }
  }
  for (const alias of descriptor.mcpEndpointAliases ?? []) {
    const parsed = parseMcpUrl(alias);
    if (parsed) endpoints.push(parsed);
  }
  return endpoints;
}

function findConnectedToolAccount(
  descriptor: ConnectorDescriptor_Serialize,
  accounts: readonly ConnectorAccountView_Serialize[],
): ConnectorAccountView_Serialize | null {
  const relevant = accounts.filter(
    (account) =>
      account.enabled &&
      account.connectorId === descriptor.id &&
      (!descriptor.capabilities.chatChannel || account.authKind === "mcp-oauth"),
  );
  if (relevant.length === 0) return null;

  return (
    relevant.find(
      (account) =>
        account.status === "connected" ||
        account.status === "connecting" ||
        account.status === "reconnecting",
    ) ??
    relevant[0] ??
    null
  );
}

export function findManagedConnectorForMcpUrl(
  rawUrl: string | null | undefined,
  descriptors: readonly ConnectorDescriptor_Serialize[],
  accounts: readonly ConnectorAccountView_Serialize[],
): ManagedMcpOverlap | null {
  if (!rawUrl) return null;
  const candidate = parseMcpUrl(rawUrl);
  if (!candidate) return null;

  for (const descriptor of descriptors) {
    const endpoints = extractDescriptorMcpEndpoints(descriptor);
    if (endpoints.some((endpoint) => mcpUrlsOverlap(candidate, endpoint))) {
      return {
        descriptor,
        connectedAccount: findConnectedToolAccount(descriptor, accounts),
      };
    }
  }

  return null;
}

export function findManagedConnectorInText(
  text: string | null | undefined,
  descriptors: readonly ConnectorDescriptor_Serialize[],
  accounts: readonly ConnectorAccountView_Serialize[],
): ManagedMcpOverlap | null {
  if (!text) return null;
  const urls = text.match(HTTP_URL_PATTERN);
  if (!urls) return null;

  for (const url of urls) {
    const match = findManagedConnectorForMcpUrl(url, descriptors, accounts);
    if (match) return match;
  }

  return null;
}

export function findManagedConnectorForMcpServer(
  server: Pick<McpServerStatusView, "transportKind" | "displayTarget">,
  descriptors: readonly ConnectorDescriptor_Serialize[],
  accounts: readonly ConnectorAccountView_Serialize[],
): ManagedMcpOverlap | null {
  if (server.transportKind === "http") {
    return findManagedConnectorForMcpUrl(server.displayTarget, descriptors, accounts);
  }
  return findManagedConnectorInText(server.displayTarget, descriptors, accounts);
}

export function findManagedConnectorForRegistryEntry(
  entry: Pick<McpRegistryServerEntry, "transportKind" | "url" | "args">,
  descriptors: readonly ConnectorDescriptor_Serialize[],
  accounts: readonly ConnectorAccountView_Serialize[],
): ManagedMcpOverlap | null {
  if (entry.transportKind === "http") {
    return findManagedConnectorForMcpUrl(entry.url, descriptors, accounts);
  }

  for (const arg of entry.args) {
    const match = findManagedConnectorInText(arg, descriptors, accounts);
    if (match) return match;
  }

  return null;
}
