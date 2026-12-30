import { describe, expect, it } from "vitest";
import type {
  ConnectorAccountView_Serialize,
  ConnectorCapabilities,
  ConnectorDescriptor_Serialize,
} from "../../bindings/tauri";
import {
  findManagedConnectorForMcpServer,
  findManagedConnectorForMcpUrl,
  findManagedConnectorForRegistryEntry,
  normalizeMcpEndpointUrl,
} from "./mcpOverlap";

function makeCaps(chatChannel = false): ConnectorCapabilities {
  return {
    chatChannel,
    tools: true,
    triggers: false,
    remoteApprovals: chatChannel,
    streamingEdits: false,
    threads: chatChannel,
    attachmentsIn: chatChannel,
    attachmentsOut: chatChannel,
    reactions: false,
  };
}

function makeMcpDescriptor(
  id: string,
  displayName: string,
  mcpEndpointUrl: string,
  options?: {
    readonlyEndpointUrl?: string | null;
    chatChannel?: boolean;
    mcpEndpointAliases?: string[];
  },
): ConnectorDescriptor_Serialize {
  const caps = makeCaps(options?.chatChannel ?? false);
  return {
    id,
    displayName,
    tagline: `${displayName} tools`,
    category: "productivity",
    backend: options?.chatChannel ? "hybrid" : "mcp-remote",
    iconKey: id,
    docsUrl: null,
    capabilities: caps,
    authModes: [
      {
        id: "mcp-oauth",
        label: "1-Click OAuth",
        badge: "Recommended",
        description: `Connect ${displayName}`,
        unlockedCapabilities: makeCaps(false),
        flow: {
          kind: "mcp-oauth",
          mcpEndpointUrl,
          readonlyEndpointUrl: options?.readonlyEndpointUrl ?? null,
          fallbackScopes: [],
          scopesSummary: [],
        },
      },
    ],
    mcpEndpointAliases: options?.mcpEndpointAliases ?? [],
    accountConfigSchema: [],
    bindingConfigSchema: [],
  };
}

function makeAccount(
  connectorId: string,
  authKind = "mcp-oauth",
  status: ConnectorAccountView_Serialize["status"] = "connected",
  enabled = true,
): ConnectorAccountView_Serialize {
  return {
    id: `acc-${connectorId}-${authKind}`,
    connectorId,
    label: connectorId,
    authKind,
    maskedHint: null,
    externalIdentityJson: "{}",
    configJson: "{}",
    enabled,
    status,
    lastError: null,
    createdAtMs: 1,
    updatedAtMs: 1,
  };
}

const DESCRIPTORS: ConnectorDescriptor_Serialize[] = [
  makeMcpDescriptor("linear", "Linear", "https://mcp.linear.app/mcp", {
    readonlyEndpointUrl: "https://mcp.linear.app/mcp/readonly",
  }),
  makeMcpDescriptor("notion", "Notion", "https://mcp.notion.com/mcp"),
  makeMcpDescriptor("github", "GitHub", "https://api.githubcopilot.com/mcp/"),
  makeMcpDescriptor("sentry", "Sentry", "https://mcp.sentry.dev/mcp"),
  makeMcpDescriptor("slack", "Slack", "https://mcp.slack.com/mcp", { chatChannel: true }),
  makeMcpDescriptor("vercel", "Vercel", "https://mcp.vercel.com"),
  makeMcpDescriptor("cloudflare", "Cloudflare", "https://mcp.cloudflare.com/mcp"),
  makeMcpDescriptor("supabase", "Supabase", "https://mcp.supabase.com/mcp", {
    readonlyEndpointUrl: "https://mcp.supabase.com/mcp?read_only=true",
  }),
  makeMcpDescriptor("posthog", "PostHog", "https://mcp.posthog.com/mcp", {
    mcpEndpointAliases: ["https://mcp-eu.posthog.com/mcp"],
  }),
  makeMcpDescriptor("figma", "Figma", "https://mcp.figma.com/mcp", {
    mcpEndpointAliases: ["https://mcp.figma-gov.com/mcp"],
  }),
  makeMcpDescriptor("atlassian", "Atlassian", "https://mcp.atlassian.com/v2/mcp"),
  {
    id: "google-workspace",
    displayName: "Google Workspace",
    tagline: "Gmail, Calendar, Drive & Tasks",
    category: "productivity",
    backend: "native",
    iconKey: "google-workspace",
    docsUrl: null,
    capabilities: makeCaps(false),
    authModes: [
      {
        id: "oauth-pkce",
        label: "Sign in with Google",
        badge: "Recommended",
        description: "Google OAuth",
        unlockedCapabilities: makeCaps(false),
        flow: {
          kind: "oauth-pkce",
          authorizeUrl: "https://accounts.google.com/o/oauth2/v2/auth",
          tokenUrl: "https://oauth2.googleapis.com/token",
          clientId: null,
          scopes: [],
          scopesSummary: [],
        },
      },
    ],
    mcpEndpointAliases: [
      "https://gmailmcp.googleapis.com/mcp/v1",
      "https://drivemcp.googleapis.com/mcp/v1",
      "https://calendarmcp.googleapis.com/mcp/v1",
    ],
    accountConfigSchema: [],
    bindingConfigSchema: [],
  },
];

describe("mcpOverlap generic descriptor matching", () => {
  it("normalizes endpoints across case, trailing slashes, query params, and /readonly", () => {
    expect(normalizeMcpEndpointUrl("https://MCP.LINEAR.APP/mcp/readonly/?foo=bar")).toBe(
      "https://mcp.linear.app/mcp",
    );
    expect(normalizeMcpEndpointUrl("https://api.githubcopilot.com/mcp/")).toBe(
      "https://api.githubcopilot.com/mcp",
    );
    expect(normalizeMcpEndpointUrl("not-a-url")).toBeNull();
    expect(normalizeMcpEndpointUrl("ftp://mcp.linear.app/mcp")).toBeNull();
  });

  it("matches every MCP-backed connector dynamically including future descriptors", () => {
    expect(
      findManagedConnectorForMcpUrl("https://mcp.linear.app/mcp", DESCRIPTORS, [])?.descriptor.id,
    ).toBe("linear");
    expect(
      findManagedConnectorForMcpUrl("https://mcp.linear.app/mcp/readonly", DESCRIPTORS, [])
        ?.descriptor.id,
    ).toBe("linear");
    expect(
      findManagedConnectorForMcpUrl("https://mcp.linear.app/sse", DESCRIPTORS, [])?.descriptor.id,
    ).toBe("linear");
    expect(
      findManagedConnectorForMcpUrl("https://mcp.notion.com/sse", DESCRIPTORS, [])?.descriptor.id,
    ).toBe("notion");
    expect(
      findManagedConnectorForMcpUrl("https://api.githubcopilot.com/mcp/x/repos", DESCRIPTORS, [])
        ?.descriptor.id,
    ).toBe("github");
    expect(
      findManagedConnectorForMcpUrl("https://mcp.sentry.dev/mcp", DESCRIPTORS, [])?.descriptor.id,
    ).toBe("sentry");
    expect(
      findManagedConnectorForMcpUrl("https://mcp.slack.com/mcp", DESCRIPTORS, [])?.descriptor.id,
    ).toBe("slack");
    expect(
      findManagedConnectorForMcpUrl("https://mcp.figma.com/mcp", DESCRIPTORS, [])?.descriptor.id,
    ).toBe("figma");
    expect(
      findManagedConnectorForMcpUrl("https://mcp.vercel.com/", DESCRIPTORS, [])?.descriptor.id,
    ).toBe("vercel");
    expect(
      findManagedConnectorForMcpUrl("https://bindings.mcp.cloudflare.com/mcp", DESCRIPTORS, [])
        ?.descriptor.id,
    ).toBe("cloudflare");
    expect(
      findManagedConnectorForMcpUrl("https://mcp.supabase.com/mcp?read_only=true", DESCRIPTORS, [])
        ?.descriptor.id,
    ).toBe("supabase");
    expect(
      findManagedConnectorForMcpUrl("https://mcp-eu.posthog.com/mcp", DESCRIPTORS, [])?.descriptor
        .id,
    ).toBe("posthog");
    expect(
      findManagedConnectorForMcpUrl("https://mcp.atlassian.com/v1/sse", DESCRIPTORS, [])?.descriptor
        .id,
    ).toBe("atlassian");
    expect(
      findManagedConnectorForMcpUrl("https://gmailmcp.googleapis.com/mcp/v1", DESCRIPTORS, [])
        ?.descriptor.id,
    ).toBe("google-workspace");
    expect(
      findManagedConnectorForMcpUrl("https://drivemcp.googleapis.com/mcp/v1", DESCRIPTORS, [])
        ?.descriptor.id,
    ).toBe("google-workspace");
  });

  it("avoids false positives on unrelated endpoints and non-MCP paths on shared API hosts", () => {
    expect(
      findManagedConnectorForMcpUrl("https://mcp.context7.com/mcp", DESCRIPTORS, []),
    ).toBeNull();
    expect(
      findManagedConnectorForMcpUrl("https://evil-mcp.cloudflare.com/mcp", DESCRIPTORS, []),
    ).toBeNull();
    expect(
      findManagedConnectorForMcpUrl(
        "https://api.githubcopilot.com/chat/completions",
        DESCRIPTORS,
        [],
      ),
    ).toBeNull();
  });

  it("distinguishes chat-only hybrid accounts and disabled accounts from active tool accounts", () => {
    const slackSocketOnly = [makeAccount("slack", "socket-mode")];
    const socketOverlap = findManagedConnectorForMcpUrl(
      "https://mcp.slack.com/mcp",
      DESCRIPTORS,
      slackSocketOnly,
    );
    expect(socketOverlap?.descriptor.id).toBe("slack");
    expect(socketOverlap?.connectedAccount).toBeNull();

    const slackMcp = [makeAccount("slack", "mcp-oauth")];
    const mcpOverlap = findManagedConnectorForMcpUrl(
      "https://mcp.slack.com/mcp",
      DESCRIPTORS,
      slackMcp,
    );
    expect(mcpOverlap?.connectedAccount?.id).toBe("acc-slack-mcp-oauth");

    const disabledLinear = [makeAccount("linear", "mcp-oauth", "paused", false)];
    expect(
      findManagedConnectorForMcpUrl("https://mcp.linear.app/mcp", DESCRIPTORS, disabledLinear)
        ?.connectedAccount,
    ).toBeNull();

    const linearApiKey = [makeAccount("linear", "api-key")];
    expect(
      findManagedConnectorForMcpUrl("https://mcp.linear.app/mcp", DESCRIPTORS, linearApiKey)
        ?.connectedAccount?.id,
    ).toBe("acc-linear-api-key");
  });

  it("detects overlap for HTTP and mcp-remote stdio servers and registry entries", () => {
    const accounts = [makeAccount("notion", "mcp-oauth")];

    const httpServer = findManagedConnectorForMcpServer(
      { transportKind: "http", displayTarget: "https://mcp.notion.com/mcp" },
      DESCRIPTORS,
      accounts,
    );
    expect(httpServer?.descriptor.id).toBe("notion");
    expect(httpServer?.connectedAccount?.id).toBe("acc-notion-mcp-oauth");

    const stdioProxy = findManagedConnectorForMcpServer(
      { transportKind: "stdio", displayTarget: "npx -y mcp-remote https://mcp.notion.com/sse" },
      DESCRIPTORS,
      accounts,
    );
    expect(stdioProxy?.descriptor.id).toBe("notion");

    const regEntry = findManagedConnectorForRegistryEntry(
      {
        transportKind: "stdio",
        url: null,
        args: ["-y", "mcp-remote", "https://mcp.sentry.dev/mcp"],
      },
      DESCRIPTORS,
      accounts,
    );
    expect(regEntry?.descriptor.id).toBe("sentry");

    const publicDescriptor: ConnectorDescriptor_Serialize = {
      id: "deepwiki",
      displayName: "DeepWiki",
      tagline: "Public GitHub repo wikis",
      category: "research",
      backend: "mcp-remote",
      iconKey: "deepwiki",
      docsUrl: null,
      capabilities: {
        chatChannel: false,
        tools: true,
        triggers: false,
        remoteApprovals: false,
        streamingEdits: false,
        threads: false,
        attachmentsIn: false,
        attachmentsOut: false,
        reactions: false,
      },
      authModes: [
        {
          id: "public-mcp",
          label: "1-Click Connect",
          badge: "No Login",
          description: "Zero-auth public MCP",
          unlockedCapabilities: {
            chatChannel: false,
            tools: true,
            triggers: false,
            remoteApprovals: false,
            streamingEdits: false,
            threads: false,
            attachmentsIn: false,
            attachmentsOut: false,
            reactions: false,
          },
          flow: {
            kind: "public-mcp",
            mcpEndpointUrl: "https://mcp.deepwiki.com/mcp",
            scopesSummary: [],
          },
        },
      ],
      mcpEndpointAliases: ["https://mcp.deepwiki.com/sse"],
      accountConfigSchema: [],
      bindingConfigSchema: [],
    };
    const deepwikiMatch = findManagedConnectorForMcpUrl(
      "https://mcp.deepwiki.com/mcp",
      [...DESCRIPTORS, publicDescriptor],
      [],
    );
    expect(deepwikiMatch?.descriptor.id).toBe("deepwiki");
    expect(regEntry?.connectedAccount).toBeNull();
  });
});
