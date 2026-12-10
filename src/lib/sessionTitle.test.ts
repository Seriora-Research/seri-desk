import { describe, expect, it } from "vitest";
import { deriveInitialSessionTitle } from "./sessionTitle";

describe("deriveInitialSessionTitle", () => {
  it("strips conversational openers and slash prefixes cleanly", () => {
    expect(deriveInitialSessionTitle("Hola, podes analizar el proyecto ml-kb?")).toBe(
      "Analizar el proyecto ml-kb",
    );
    expect(deriveInitialSessionTitle("/plan refactor auth token refresh flow")).toBe(
      "Refactor auth token refresh flow",
    );
    expect(deriveInitialSessionTitle("Can you fix the SQLite WAL lock issue?")).toBe(
      "Fix the SQLite WAL lock issue",
    );
  });

  it("truncates long prompts at word boundaries without mid-word cuts", () => {
    const title = deriveInitialSessionTitle(
      "Investigate why the desktop window drag handler stops working after maximizing on Windows 11",
    );
    expect(title.length).toBeLessThanOrEqual(56);
    expect(title.endsWith("…")).toBe(true);
    expect(title).not.toContain(" …");
  });

  it("handles image-only prompts cleanly", () => {
    expect(deriveInitialSessionTitle("   ", 2)).toBe("Image conversation");
    expect(deriveInitialSessionTitle("   ", 0)).toBe("New session");
  });
});
