import { afterEach, describe, expect, it, vi } from "vitest";
import {
  consumePairingTokenFromUrl,
  createRemoteClient,
  detectDevicePlatformAndName,
  rewriteArtifactUrlForRemote,
  rewriteArtifactUrlsDeep,
} from "./remoteClient";

describe("remoteClient helpers", () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("rewrites Windows and Unix seri-artifact URIs to authenticated host URLs", () => {
    expect(rewriteArtifactUrlForRemote("http://seri-artifact.localhost/sess-1/deadbeef")).toBe(
      "/api/artifacts/sess-1/deadbeef",
    );
    expect(rewriteArtifactUrlForRemote("seri-artifact://localhost/sess-1/deadbeef")).toBe(
      "/api/artifacts/sess-1/deadbeef",
    );
    expect(rewriteArtifactUrlForRemote("seri-artifact://sess-1/deadbeef")).toBe(
      "/api/artifacts/sess-1/deadbeef",
    );
    expect(rewriteArtifactUrlForRemote("https://example.com/image.png")).toBe(
      "https://example.com/image.png",
    );

    const nested = rewriteArtifactUrlsDeep({
      messages: [
        {
          parts: [
            {
              kind: "image",
              url: "http://seri-artifact.localhost/s1/abc123",
            },
          ],
        },
      ],
    });
    expect(nested.messages[0]?.parts[0]?.url).toBe("/api/artifacts/s1/abc123");
  });

  it("extracts and strips ?pair= from URL query parameters", () => {
    let replaced = "";
    const token = consumePairingTokenFromUrl("?pair=secret123&foo=bar", (url) => {
      replaced = url;
    });
    expect(token).toBe("secret123");
    expect(replaced).toBe("/?foo=bar");
    expect(consumePairingTokenFromUrl("?foo=bar")).toBeNull();
  });

  it("detects friendly device names and platforms from user agents", () => {
    expect(detectDevicePlatformAndName("Mozilla/5.0 (iPhone; CPU iPhone OS 18_0)")).toEqual({
      deviceName: "iPhone",
      platform: "iOS",
    });
    expect(detectDevicePlatformAndName("Mozilla/5.0 (Linux; Android 15; Pixel 9)")).toEqual({
      deviceName: "Android phone",
      platform: "Android",
    });
    expect(detectDevicePlatformAndName("Mozilla/5.0 (Macintosh; Intel Mac OS X)")).toEqual({
      deviceName: "Mac",
      platform: "macOS",
    });
  });

  it("attaches bearer auth on RPC calls and invokes onUnauthorized on 401", async () => {
    const onUnauthorized = vi.fn();
    const fetchMock = vi
      .spyOn(globalThis, "fetch")
      .mockResolvedValueOnce(new Response(null, { status: 204 })) // session-cookie
      .mockResolvedValueOnce(
        new Response(
          JSON.stringify({
            ok: true,
            result: { name: "Seri", version: "0.6.1", platform: "windows" },
          }),
          { status: 200, headers: { "Content-Type": "application/json" } },
        ),
      )
      .mockResolvedValueOnce(
        new Response(JSON.stringify({ ok: false, error: "revoked" }), {
          status: 401,
          headers: { "Content-Type": "application/json" },
        }),
      );

    const client = createRemoteClient("seri_dev_abc123", {
      baseUrl: "http://127.0.0.1:47892",
      onUnauthorized,
    });

    const info = await client.appInfo();
    expect(info.name).toBe("Seri");
    expect(fetchMock).toHaveBeenCalledWith(
      "http://127.0.0.1:47892/api/rpc",
      expect.objectContaining({
        method: "POST",
        headers: expect.objectContaining({
          Authorization: "Bearer seri_dev_abc123",
        }),
      }),
    );

    await expect(client.listProjects(false)).rejects.toThrow("disconnected");
    expect(onUnauthorized).toHaveBeenCalledTimes(1);
    client.dispose();
  });
});
