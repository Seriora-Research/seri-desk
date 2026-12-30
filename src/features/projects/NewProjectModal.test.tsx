import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { createPreviewClient } from "../../lib/previewClient";
import { AppStoreContext, createAppStore } from "../../stores/appStore";
import { NewProjectModal } from "./NewProjectModal";

describe("NewProjectModal (minimal local-first)", () => {
  it("renders minimal Add Folder + Skip without remote cloud tabs", () => {
    const client = createPreviewClient();
    const store = createAppStore(client);
    store.getState().setNewProjectModalOpen(true);

    render(
      <AppStoreContext.Provider value={store}>
        <NewProjectModal />
      </AppStoreContext.Provider>,
    );

    expect(screen.getByText("Create Project")).toBeInTheDocument();
    expect(screen.getByTestId("add-folder-btn")).toBeInTheDocument();
    expect(screen.getByTestId("new-project-skip")).toBeInTheDocument();
    expect(screen.queryByText(/remote/i)).not.toBeInTheDocument();
    expect(screen.queryByTestId("project-name-input")).not.toBeInTheDocument();
  });

  it("derives project name from picked folder basename and creates project", async () => {
    const client = createPreviewClient({
      pickFoldersResult: ["C:\\Users\\Lionel\\Projects\\seri-core\\"],
    });
    const store = createAppStore(client);
    await store.getState().bootstrap();
    store.getState().setNewProjectModalOpen(true);

    render(
      <AppStoreContext.Provider value={store}>
        <NewProjectModal />
      </AppStoreContext.Provider>,
    );

    fireEvent.click(screen.getByTestId("add-folder-btn"));

    await waitFor(() => {
      expect(screen.getByTestId("project-name-input")).toHaveValue("seri-core");
    });
    expect(screen.getByTestId("create-project-submit")).toBeInTheDocument();

    fireEvent.click(screen.getByTestId("create-project-submit"));

    await waitFor(() => {
      expect(store.getState().newProjectModalOpen).toBe(false);
    });
    const created = store.getState().projects.find((p) => p.name === "seri-core");
    expect(created).toBeDefined();
    expect(created?.roots).toEqual(["C:\\Users\\Lionel\\Projects\\seri-core\\"]);
  });

  it("creates an empty local project when clicking Skip and deduplicates untitled names", async () => {
    const client = createPreviewClient();
    const store = createAppStore(client);
    await store.getState().bootstrap();
    store.getState().setNewProjectModalOpen(true);

    render(
      <AppStoreContext.Provider value={store}>
        <NewProjectModal />
      </AppStoreContext.Provider>,
    );

    fireEvent.click(screen.getByTestId("new-project-skip"));
    await waitFor(() => {
      expect(store.getState().newProjectModalOpen).toBe(false);
    });
    expect(store.getState().projects.some((p) => p.name === "Untitled Project")).toBe(true);

    store.getState().setNewProjectModalOpen(true);
    await waitFor(() => {
      expect(screen.getByTestId("new-project-skip")).toBeInTheDocument();
    });
    fireEvent.click(screen.getByTestId("new-project-skip"));
    await waitFor(() => {
      expect(store.getState().newProjectModalOpen).toBe(false);
    });
    expect(store.getState().projects.some((p) => p.name === "Untitled Project 2")).toBe(true);
  });
});
