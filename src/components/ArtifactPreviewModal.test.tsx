import { fireEvent, render, screen, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { MarkdownContent } from "../features/chat/MarkdownContent";
import { isSeriArtifactUrl } from "./ArtifactPreviewModal";

describe("ArtifactPreviewModal & MarkdownContent artifact links", () => {
  it("recognizes all seri-artifact URI forms and ignores external URLs", () => {
    expect(isSeriArtifactUrl("http://seri-artifact.localhost/sess-1/abc123")).toBe(true);
    expect(isSeriArtifactUrl("https://seri-artifact.localhost/sess-1/abc123")).toBe(true);
    expect(isSeriArtifactUrl("seri-artifact://localhost/sess-1/abc123")).toBe(true);
    expect(isSeriArtifactUrl("https://example.com/image.png")).toBe(false);
    expect(isSeriArtifactUrl(null)).toBe(false);
  });

  it("opens seri-artifact markdown links in-app instead of target=_blank", () => {
    render(
      <MarkdownContent
        content={
          "See [Captured screenshot](http://seri-artifact.localhost/sess-1/abc123) and [Docs](https://example.com)."
        }
      />,
    );

    const artifactBtn = screen.getByTestId("markdown-artifact-link");
    expect(artifactBtn.tagName).toBe("BUTTON");
    expect(screen.getByRole("link", { name: "Docs" })).toHaveAttribute(
      "href",
      "https://example.com",
    );

    fireEvent.click(artifactBtn);
    const modal = screen.getByTestId("artifact-preview-modal");
    const img = within(modal).getByRole("img");
    expect(img).toHaveAttribute("src", "http://seri-artifact.localhost/sess-1/abc123");

    fireEvent.click(screen.getByTestId("artifact-preview-close"));
    expect(screen.queryByTestId("artifact-preview-modal")).not.toBeInTheDocument();
  });

  it("preserves seri-artifact:// scheme in markdown images and opens modal on click", () => {
    render(<MarkdownContent content={"![Portfolio](seri-artifact://localhost/sess-1/def456)"} />);

    const previewBtn = screen.getByTestId("markdown-image-preview");
    const inlineImg = within(previewBtn).getByRole("img");
    expect(inlineImg).toHaveAttribute("src", "seri-artifact://localhost/sess-1/def456");

    fireEvent.click(previewBtn);
    expect(screen.getByTestId("artifact-preview-modal")).toBeInTheDocument();

    fireEvent.keyDown(window, { key: "Escape" });
    expect(screen.queryByTestId("artifact-preview-modal")).not.toBeInTheDocument();
  });
});
