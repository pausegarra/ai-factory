import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { OverviewPage } from "../src/context/factory/infrastructure/presentations/overview";
import { attentionSettings, attentionSnapshot } from "./fixtures/attention";
afterEach(cleanup);
it("routes empty sources setup to Sources after a clean install or upgrade", () => {
  const onPage = vi.fn();
  render(<OverviewPage snapshot={attentionSnapshot([])}
    settings={{...attentionSettings, source_connectors: []}}
    onPage={onPage} onRun={() => {}} />);
  expect(screen.getByText("Source connector")).toBeTruthy();
  expect(screen.getByText(/GitHub Issues or Azure DevOps/)).toBeTruthy();
  fireEvent.click(screen.getByRole("button", {name: "Set up Factory"}));
  expect(onPage).toHaveBeenCalledExactlyOnceWith("sources");
});
it("reacts to connector readiness without borrowing owners from another token", () => {
 const onPage=vi.fn();const base={...attentionSettings,source_connectors:[]};
 const view=render(<OverviewPage snapshot={attentionSnapshot([])} settings={base} onPage={onPage} onRun={()=>{}}/>);
 const token={id:"a",label:"Work",type:"github_issues" as const,account:"alice",has_token:true,owners:[],authors:[],reviewers:[]};
 view.rerender(<OverviewPage snapshot={attentionSnapshot([])} settings={{...base,source_connectors:[token,{...token,id:"b",has_token:false,owners:["team"]}]}} onPage={onPage} onRun={()=>{}}/>);
 expect(screen.getByRole("button",{name:"Set up Factory"})).toBeTruthy();
 view.rerender(<OverviewPage snapshot={attentionSnapshot([])} settings={{...base,source_connectors:[{...token,owners:["team"]}]}} onPage={onPage} onRun={()=>{}}/>);
 expect(screen.queryByRole("button",{name:"Set up Factory"})).toBeNull();
 view.rerender(<OverviewPage snapshot={attentionSnapshot([])} settings={base} onPage={onPage} onRun={()=>{}}/>);
 expect(screen.getByRole("button",{name:"Set up Factory"})).toBeTruthy();
});

it("shows the effective issue prefix and reacts to settings changes", () => {
  const source = {id: "work", label: "Work", type: "github_issues" as const,
    account: "alice", has_token: true, owners: ["team"], authors: [], reviewers: []};
  const props = { snapshot: attentionSnapshot([]), onPage: vi.fn(), onRun: vi.fn() };
  const view = render(<OverviewPage {...props} settings={{...attentionSettings, source_connectors: [source]}} />);
  expect(screen.getByText("Open an issue whose title starts with [AI] in a connected repository. Your workflow starts automatically.")).toBeTruthy();
  const custom = {...source, issue_title_prefix: "bot:"};
  view.rerender(<OverviewPage {...props} settings={{...attentionSettings, source_connectors: [custom]}} />);
  expect(screen.getByText("Open an issue whose title starts with bot: in a connected repository. Your workflow starts automatically.")).toBeTruthy();

  view.rerender(<OverviewPage {...props} settings={{...attentionSettings, source_connectors: [custom, {...source, id: "other", has_token: false}]}} />);
  expect(screen.getByText(/Open an issue whose title starts with bot:/)).toBeTruthy();

  view.rerender(<OverviewPage {...props} settings={{...attentionSettings, source_connectors: [custom, {...source, id: "other"}]}} />);
  expect(screen.getByText(/start its title with the prefix configured for that source in Sources/)).toBeTruthy();
  expect(screen.queryByText(/Open an issue.*starts with bot:/)).toBeNull();
});

it("shows Azure review and Boards onboarding for the configured connector", () => {
  const scope = { project_id: "11111111-1111-4111-8111-111111111111", repository_id: "22222222-2222-4222-8222-222222222222" };
  const source = {id:"azure",label:"Azure",type:"azure_devops" as const,account:"33333333-3333-4333-8333-333333333333",has_token:true,owners:[],authors:[],reviewers:[],azure_devops:{organization:"contoso",repositories:[scope],boards:[]}};
  const props = {snapshot:attentionSnapshot([]),onPage:vi.fn(),onRun:vi.fn()};
  const view = render(<OverviewPage {...props} settings={{...attentionSettings,source_connectors:[source]}} />);
  expect(screen.getByText("Request a PR review from the configured Azure DevOps reviewer.")).toBeTruthy();
  view.rerender(<OverviewPage {...props} settings={{...attentionSettings,source_connectors:[{...source,azure_devops:{...source.azure_devops,boards:[scope]}}]}} />);
  expect(screen.getByText("Create a Work Item in a mapped project with the configured title prefix.")).toBeTruthy();
  view.rerender(<OverviewPage {...props} settings={{...attentionSettings,source_connectors:[{...source,has_token:false}]}} />);
  expect(screen.getByText(/GitHub Issues or Azure DevOps/)).toBeTruthy();
  expect(screen.getByText("Set up a source connector to discover work.")).toBeTruthy();
});
