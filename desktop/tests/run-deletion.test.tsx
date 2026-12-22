import { afterEach, it, expect, vi } from "vitest";
import { render, screen, within, cleanup, fireEvent } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { DeleteRunDialog } from "../src/context/factory/infrastructure/presentations/delete-run-dialog";
afterEach(cleanup);
const run = { id: "run-1", title: "[AI] Remove history", repository: "owner/repo", number: 4, attempt: 2 };
it("cancels confirmation without invoking delete and focuses Cancel", async () => {
  const user = userEvent.setup();
  const cancel = vi.fn();
  const confirm = vi.fn();
  render(<DeleteRunDialog run={run} busy={false} onCancel={cancel} onConfirm={confirm} />);
  const dialog = screen.getByRole("alertdialog", { name: "Delete run?" });
  expect(dialog.textContent).toContain(run.id);
  expect(dialog.textContent).toContain("This cannot be undone.");
  expect(dialog.textContent).toContain("If no other attempts remain, eligible work can run again on the next sync.");
  expect(document.activeElement).toBe(within(dialog).getByRole("button", { name: "Cancel" }));
  await user.keyboard("{Escape}");
  expect(cancel).toHaveBeenCalledOnce();
  expect(confirm).not.toHaveBeenCalled();
});
it("traps focus in both directions and restores opener on cancellation", async () => {
  const user = userEvent.setup();
  const opener = document.createElement("button");
  document.body.append(opener);
  opener.focus();
  const view = render(<DeleteRunDialog run={run} busy={false} onCancel={() => {}} onConfirm={() => {}} />);
  await user.tab({ shift: true });
  expect(document.activeElement).toBe(screen.getByRole("button", { name: "Delete run" }));
  await user.tab();
  expect(document.activeElement).toBe(screen.getByRole("button", { name: "Cancel" }));
  view.unmount();
  expect(document.activeElement).toBe(opener);
  opener.remove();
});
it("blocks cancellation and duplicate submission while busy", () => {
  const cancel = vi.fn(); const confirm = vi.fn();
  render(<DeleteRunDialog run={run} busy onCancel={cancel} onConfirm={confirm} />);
  fireEvent.keyDown(screen.getByRole("alertdialog"), { key: "Escape" });
  fireEvent.click(screen.getByRole("button", { name: "Deleting…" }));
  expect(cancel).not.toHaveBeenCalled(); expect(confirm).not.toHaveBeenCalled();
});
it("explains permanent Azure consumption and displays the repository name", () => {
  const azure = {...run, repository:"azure.devops.contoso/project.repo",
    azure_devops:{organization:"contoso",project_id:"project",repository_id:"repo",project_name:"Project",repository_name:"Repo",actor_id:"actor"}};
  render(<DeleteRunDialog run={azure} busy={false} onCancel={() => {}} onConfirm={() => {}} />);
  const dialog = screen.getByRole("alertdialog");
  expect(dialog.textContent).toContain("contoso/Project/Repo");
  expect(dialog.textContent).toContain("Azure DevOps");
  expect(dialog.textContent).toContain("Retry before deleting the last recoverable attempt");
  expect(dialog.textContent).not.toContain("can run again on the next sync");
  expect(dialog.textContent).not.toContain(azure.repository);
});
