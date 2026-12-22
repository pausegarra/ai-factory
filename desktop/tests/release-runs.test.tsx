import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { attentionRun, attentionSnapshot } from "./fixtures/attention";
import { makeDetail } from "./fixtures/run-detail";
vi.mock("../src/context/factory/infrastructure/ipc/factory-api", () => ({
  native: true,
  factoryApi: {
    openAzurePublishedPr: vi.fn(async () => {}), openAzureRunResource: vi.fn(async () => {}), detail: vi.fn(), logs: vi.fn(async () => ({ text: "", offset: 0, next_offset: 0, eof: true })),
    subscribe: vi.fn(async () => () => {}),
  },
}));
import { factoryApi } from "../src/context/factory/infrastructure/ipc/factory-api";
import { RunsPage, RunDetailPage } from "../src/context/factory/infrastructure/presentations/runs";
afterEach(cleanup);

it("filters Release history and opens the selected run", () => {
  const release = attentionRun("release-run", "queued", { trigger_id: "release", title: "[Release] 2.0.0" });
  const issue = attentionRun("issue-run", "queued");
  const select = vi.fn();
  render(<RunsPage snapshot={attentionSnapshot([release, issue])} onSelect={select} />);
  fireEvent.change(screen.getByLabelText("Filter trigger"), { target: { value: "release" } });
  expect(screen.queryByText(issue.title)).toBeNull();
  fireEvent.click(screen.getByText(release.title));
  expect(select).toHaveBeenCalledExactlyOnceWith("release-run");
  fireEvent.change(screen.getByLabelText("Filter trigger"), { target: { value: "all" } });
  expect(screen.getByText(issue.title)).toBeTruthy();
  expect(screen.getByText(release.title)).toBeTruthy();
});

it("labels Release in the persisted run detail", async () => {
  const detail = makeDetail([["publish_app", []]]);
  detail.run.trigger_id = "release";
  detail.flow.id = "release";
  detail.run.title = "[Release] detail";
  vi.mocked(factoryApi.detail).mockResolvedValue({ state: "available", detail });
  render(<RunDetailPage id={detail.run.id} onBack={vi.fn()} onSelect={vi.fn()} />);
  await screen.findByRole("heading", { name: "[Release] detail" });
  expect(screen.getByText(/Release · Attempt 1/)).toBeTruthy();
  expect(screen.getByText("Author")).toBeTruthy();
});

it("shows an Azure review snapshot and a pending or linked Boards PR in run history", async () => {
  const identity = {organization:"contoso",project_id:"11111111-1111-4111-8111-111111111111",repository_id:"22222222-2222-4222-8222-222222222222",project_name:"Project",repository_name:"Repo",actor_id:"33333333-3333-4333-8333-333333333333"};
  const detail = makeDetail([["publish", []]]);
  detail.run.azure_devops = identity;
  detail.run.repository = "azure.devops.contoso/project.repo";
  detail.run.trigger_id = "pr_review";
  detail.azure_review_snapshot = {head_sha:"a".repeat(40),base_sha:"b".repeat(40),source_ref:"refs/heads/feature",target_ref:"refs/heads/main",source_repository:detail.run.repository,target_repository:detail.run.repository};
  vi.mocked(factoryApi.detail).mockResolvedValue({state:"available",detail});
  const view = render(<RunDetailPage id={detail.run.id} onBack={vi.fn()} onSelect={vi.fn()} />);
  await screen.findByText("Checked revision");
  expect(screen.getByText("a".repeat(40))).toBeTruthy();
  expect(screen.getByText("Reviewer")).toBeTruthy();
  expect(screen.getByText(/Azure DevOps · contoso\/Project\/Repo · PR/)).toBeTruthy();
  view.unmount();
  detail.run.trigger_id = "new_issue";
  delete detail.azure_review_snapshot;
  detail.azure_published_pr = {number:17,url:"https://dev.azure.com/contoso/Project/_git/Repo/pullrequest/17",head_sha:"a".repeat(40),linked:false};
  vi.mocked(factoryApi.detail).mockResolvedValue({state:"available",detail});
  const boards = render(<RunDetailPage id={detail.run.id} onBack={vi.fn()} onSelect={vi.fn()} />);
  await screen.findByText("Work item link pending");
  expect(screen.getByText("Creator")).toBeTruthy();
  fireEvent.click(screen.getByRole("button",{name:"PR #17"}));
  expect(factoryApi.openAzurePublishedPr).toHaveBeenCalledExactlyOnceWith(detail.run.id);
  expect(screen.getByText("Published PR")).toBeTruthy();
  boards.unmount();
  detail.azure_published_pr.linked = true;
  render(<RunDetailPage id={detail.run.id} onBack={vi.fn()} onSelect={vi.fn()} />);
  await screen.findByText("Published PR");
  expect(screen.queryByText("Work item link pending")).toBeNull();
});

it("finds Azure runs by displayed repository label and internal key", () => {
  const run = attentionRun("azure-run", "queued", {
    repository:"azure.devops.contoso/project.repo", title:"Review change",
    azure_devops:{organization:"contoso",project_id:"project",repository_id:"repo",project_name:"Project",repository_name:"Repo",actor_id:"reviewer"},
  });
  const unrelated = attentionRun("other-run", "queued");
  render(<RunsPage snapshot={attentionSnapshot([run,unrelated])} onSelect={vi.fn()} />);
  expect(screen.getByText(/contoso\/Project\/Repo/)).toBeTruthy();
  for (const value of ["contoso/Project/Repo",run.repository]) {
    fireEvent.change(screen.getByLabelText("Search runs"), {target:{value}});
    expect(screen.getByText(run.title)).toBeTruthy();
    expect(screen.queryByText(unrelated.title)).toBeNull();
  }
});

it.each([
  ["pr_review", "https://dev.azure.com/contoso/My%20Project/_git/My%20Repo/pullrequest/17", "Open original PR"],
  ["new_issue", "https://dev.azure.com/contoso/My%20Project/_workitems/edit/17", "Open original Work Item"],
] as const)("opens the original Azure %s from persisted history without a source", async (trigger, url, label) => {
  const detail = makeDetail([["publish", []]]);
  detail.run.azure_devops = {organization:"contoso",project_id:"11111111-1111-4111-8111-111111111111",repository_id:"22222222-2222-4222-8222-222222222222",project_name:"My Project",repository_name:"My Repo",actor_id:"33333333-3333-4333-8333-333333333333"};
  detail.run.trigger_id = trigger;
  detail.run.url = url;
  detail.run.number = 17;
  detail.run.origin_token_profile_id = "deleted-source";
  vi.mocked(factoryApi.detail).mockResolvedValue({state:"available",detail});
  render(<RunDetailPage id={detail.run.id} onBack={vi.fn()} onSelect={vi.fn()} />);
  fireEvent.click(await screen.findByRole("button", {name:label}));
  expect(factoryApi.openAzureRunResource).toHaveBeenLastCalledWith(detail.run.id);
});
