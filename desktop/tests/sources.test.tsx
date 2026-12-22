import { newGitHubIssuesSource, newAzureDevOpsSource, sourceSupportsTrigger } from "../src/context/factory/domain/source-connectors";
import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, within, waitFor } from "@testing-library/react";
import { SourcesPage } from "../src/context/factory/infrastructure/presentations/sources";
import { noticeSettings, deferred } from "./fixtures/notices";
import type { Settings } from "../src/context/factory/domain/types";
afterEach(cleanup);
function add() {
  fireEvent.click(screen.getByRole("button", {name:"Add connector"}));
  const picker = within(screen.getByRole("dialog", {name:"Choose a connector"}));
  expect(picker.getAllByRole("button")).toHaveLength(3);
  expect(picker.getByRole("button", {name:"Azure DevOps"})).toBeTruthy();
  expect(picker.getByRole("button", {name:"GitHub Issues"}).querySelector("svg")).toBeTruthy();
  fireEvent.click(picker.getByRole("button", {name:"GitHub Issues"}));
}
function fill(label="Work", token="fixture-token") {
  fireEvent.change(screen.getByLabelText("Name"), {target:{value:label}});
  fireEvent.change(screen.getByLabelText("GitHub account"), {target:{value:"alice"}});
  fireEvent.change(screen.getByLabelText("API token"), {target:{value:token}});
  fireEvent.change(screen.getByLabelText("GitHub owners"), {target:{value:" team, , second "}});
  fireEvent.change(screen.getByLabelText("Allowed authors"), {target:{value:"alice"}});
}
function apply() {fireEvent.click(screen.getByRole("button", {name:"Apply changes"}));}
function open(label="Work") {fireEvent.click(screen.getByRole("button", {name:`Edit connector ${label}`}));}
function save() {fireEvent.click(screen.getByRole("button", {name:"Save changes"}));}
function prefixInput(label: string) {
  return screen.getByRole<HTMLInputElement>("textbox", {name: label});
}
it("adds independent same-account sources, applies before saving and clears secrets after void success", async () => {
 const onSave=vi.fn(async (_s:Settings)=>{});
 render(<SourcesPage settings={noticeSettings()} onSave={onSave}/>);
 expect(screen.getByText("No source connectors")).toBeTruthy();
 add(); fill(); apply(); expect(onSave).not.toHaveBeenCalled();
 add(); fill("Personal","fixture-second"); apply(); save();
 await screen.findByText("Source settings saved.");
 const sources=onSave.mock.calls[0][0].source_connectors;
 expect(sources).toHaveLength(2); expect(sources[0].id).not.toBe(sources[1].id);
 expect(sources[0].owners).toEqual(["team","second"]);
 expect(sources[1].token).toBe("fixture-second");
 open(); expect((screen.getByLabelText("API token") as HTMLInputElement).value).toBe("");
 expect(screen.getByText("Token configured")).toBeTruthy();
 fireEvent.change(screen.getByLabelText("Name"),{target:{value:"Renamed"}}); apply(); save();
 await waitFor(()=>expect(onSave).toHaveBeenCalledTimes(2));
 expect(onSave.mock.calls[1][0].source_connectors[0].token).toBeUndefined();
});
it("cancels, removes and discards drafts with focus restoration", async()=>{
 render(<SourcesPage settings={noticeSettings()} onSave={vi.fn()}/>);
 add(); fill(); fireEvent.keyDown(screen.getByRole("dialog"),{key:"Escape"});
 expect(screen.getByText("No source connectors")).toBeTruthy();
 add(); fill(); apply(); open();
 fireEvent.click(screen.getByRole("button",{name:"Remove connector Work"}));
 await waitFor(()=>expect(document.activeElement).toBe(screen.getByRole("button",{name:"Add connector"})));
 expect(screen.getByText("No source connectors")).toBeTruthy();
});
it("retains pending secrets on sanitized failure and refresh, prevents double save and preserves current unrelated settings",async()=>{
 const pending=deferred<Settings>();const onSave=vi.fn((_s:Settings)=>pending.promise);
 const original=noticeSettings(); const view=render(<SourcesPage settings={original} onSave={onSave}/>);
 add(); fill(); apply(); view.rerender(<SourcesPage settings={{...original,max_concurrent:9}} onSave={onSave}/>);
 const saveButton=screen.getByRole("button",{name:"Save changes"}); fireEvent.click(saveButton);fireEvent.click(saveButton);expect(onSave).toHaveBeenCalledTimes(1);
 expect(onSave.mock.calls[0][0].max_concurrent).toBe(9);
 expect(screen.getByRole("button",{name:"Add connector"}).matches(":disabled")).toBe(true);
 pending.reject(new Error("fixture-token private-url"));
 await screen.findByRole("alert");expect(screen.getByRole("alert").textContent).not.toContain("fixture-token");
 open();expect((screen.getByLabelText("API token") as HTMLInputElement).value).toBe("fixture-token");
 fireEvent.click(screen.getByRole("button",{name:"Cancel"}));
 fireEvent.click(screen.getByRole("button",{name:"Discard changes"}));
 expect(screen.getByText("No source connectors")).toBeTruthy();
});
it("validates incomplete sources and requires a replacement after account change",async()=>{
 const onSave=vi.fn(async(s:Settings)=>s);
 render(<SourcesPage settings={noticeSettings()} onSave={onSave}/>);
 add();apply();save();expect(onSave).not.toHaveBeenCalled();
 expect(within(screen.getByRole("dialog")).getByRole("alert")).toBeTruthy();
 fill();apply();save(); await screen.findByText("Source settings saved.");
 open();fireEvent.change(screen.getByLabelText("GitHub account"),{target:{value:"bob"}});apply();save();
 expect(onSave).toHaveBeenCalledTimes(1);
 expect(within(screen.getByRole("dialog")).getByRole("alert").textContent).toMatch(/token/i);
});

it("defaults to requested reviews and reloads both saved scope values", async () => {
  const onSave = vi.fn(async (settings:Settings) => structuredClone(settings));
  const view = render(<SourcesPage settings={noticeSettings()} onSave={onSave}/>);
  add(); fill();
  const scope = () => screen.getByRole("checkbox", {
    name:"Review all open PRs in configured owners"
  }) as HTMLInputElement;
  expect(scope().checked).toBe(false);
  fireEvent.click(scope()); apply(); save();
  await screen.findByText("Source settings saved.");
  expect(onSave.mock.calls[0][0].source_connectors[0].review_all_open_pull_requests)
    .toBe(true);
  const stored = structuredClone(onSave.mock.calls[0][0]);
  stored.source_connectors[0].has_token = true;
  delete stored.source_connectors[0].token;
  view.unmount();

  render(<SourcesPage settings={stored} onSave={onSave}/>);
  open();
  expect(scope().checked).toBe(true);
  expect((screen.getByLabelText("API token") as HTMLInputElement).value).toBe("");
  fireEvent.click(scope()); apply(); save();
  await screen.findByText("Source settings saved.");
  expect(onSave.mock.calls[1][0].source_connectors[0].review_all_open_pull_requests)
    .toBe(false);
  expect(onSave.mock.calls[1][0].source_connectors[0].token).toBeUndefined();
  open();
  expect(scope().checked).toBe(false);
});

it("keeps old settings valid and cancels scope changes with the existing editor", async () => {
  const {review_all_open_pull_requests: _scope, ...legacy} =
    {...newGitHubIssuesSource("work"), label:"Work", account:"alice",
      has_token:true, owners:["team"], reviewers:["alice"]};
  const onSave = vi.fn(async (settings:Settings) => settings);
  render(<SourcesPage settings={{...noticeSettings(),source_connectors:[legacy]}}
    onSave={onSave}/>);
  const scope = () => screen.getByRole("checkbox", {
    name:"Review all open PRs in configured owners"
  }) as HTMLInputElement;
  open();
  expect(scope().checked).toBe(false);
  fireEvent.click(scope());
  fireEvent.click(screen.getByRole("button",{name:"Cancel"}));
  open();
  expect(scope().checked).toBe(false);
  fireEvent.change(screen.getByLabelText("Name"),{target:{value:"Renamed"}});
  apply(); save();
  await screen.findByText("Source settings saved.");
  expect(onSave.mock.calls[0][0].source_connectors[0].review_all_open_pull_requests)
    .toBe(false);
  expect(onSave.mock.calls[0][0].source_connectors[0].token).toBeUndefined();
});

it("saves, reloads, retains and clears PR authors independently per source", async () => {
  const onSave = vi.fn(async (s:Settings) => structuredClone(s));
  const view = render(<SourcesPage settings={noticeSettings()} onSave={onSave}/>);
  const scope = () => screen.getByRole("checkbox", {name:"Review all open PRs in configured owners"});
  const authors = () => screen.getByLabelText("Allowed PR authors") as HTMLInputElement;
  add(); fill();
  expect(screen.queryByLabelText("Allowed PR authors")).toBeNull();
  fireEvent.click(scope());
  fireEvent.change(authors(), {target:{value:" CCarneroMerida, , ccarneromerida, NEXT-dvalverde, laubernal "}});
  apply();
  add(); fill("Personal", "fixture-second");
  fireEvent.click(scope());
  fireEvent.change(authors(), {target:{value:"someone-else"}});
  apply(); save();
  await waitFor(() => expect(onSave).toHaveBeenCalledTimes(1));
  await screen.findByText("Source settings saved.");
  const stored = structuredClone(onSave.mock.calls[0][0]);
  expect(stored.source_connectors[0].pull_request_authors).toEqual(["ccarneromerida","next-dvalverde","laubernal"]);
  expect(stored.source_connectors[1].pull_request_authors).toEqual(["someone-else"]);
  expect(stored.source_connectors.map(c => c.authors)).toEqual([["alice"],["alice"]]);
  for (const c of stored.source_connectors) {c.has_token=true; delete c.token;}
  view.unmount();
  render(<SourcesPage settings={stored} onSave={onSave}/>);
  open();
  expect(authors().value).toBe("ccarneromerida, next-dvalverde, laubernal");
  fireEvent.click(scope());
  expect(screen.queryByLabelText("Allowed PR authors")).toBeNull();
  apply(); save();
  await waitFor(() => expect(onSave).toHaveBeenCalledTimes(2));
  await screen.findByText("Source settings saved.");
  expect(onSave.mock.calls[1][0].source_connectors[0].pull_request_authors).toEqual(["ccarneromerida","next-dvalverde","laubernal"]);
  open(); fireEvent.click(scope());
  expect(authors().value).toBe("ccarneromerida, next-dvalverde, laubernal");
  fireEvent.change(authors(), {target:{value:""}});
  apply(); save();
  await waitFor(() => expect(onSave).toHaveBeenCalledTimes(3));
  await screen.findByText("Source settings saved.");
  const cleared = onSave.mock.calls[2][0].source_connectors;
  expect(cleared[0].pull_request_authors).toEqual([]);
  expect(cleared[1]).toEqual(stored.source_connectors[1]);
  expect(cleared[0].authors).toEqual(["alice"]);
  expect(cleared[0].token).toBeUndefined();
});

it("loads legacy PR author settings as empty and saves without replacing a token", async () => {
  const {pull_request_authors: removed, ...legacy} = {
    ...newGitHubIssuesSource("legacy"), label:"Work", account:"alice",
    has_token:true, owners:["team"], authors:["alice"], reviewers:["alice"]
  };
  expect(removed).toEqual([]);
  const onSave = vi.fn(async (s:Settings) => structuredClone(s));
  render(<SourcesPage settings={{...noticeSettings(),source_connectors:[legacy]}} onSave={onSave}/>);
  open();
  fireEvent.click(screen.getByRole("checkbox", {name:"Review all open PRs in configured owners"}));
  expect((screen.getByLabelText("Allowed PR authors") as HTMLInputElement).value).toBe("");
  apply(); save();
  await screen.findByText("Source settings saved.");
  const saved = onSave.mock.calls[0][0].source_connectors[0];
  expect(saved.pull_request_authors).toEqual([]);
  expect(saved.authors).toEqual(["alice"]);
  expect(saved.token).toBeUndefined();
});

it("defaults and saves both literal prefixes independently for same-account sources", async () => {
  const onSave = vi.fn(async (settings: Settings) => structuredClone(settings));
  const view = render(<SourcesPage settings={noticeSettings()} onSave={onSave} />);
  const issue = () => prefixInput("New issue title prefix");
  const release = () => prefixInput("Release issue title prefix");

  add(); fill();
  expect(issue().value).toBe("[AI]");
  expect(release().value).toBe("[RELEASE]");
  expect(document.getElementById(issue().getAttribute("aria-describedby")!)?.textContent)
    .toContain("Letter case matters");
  fireEvent.change(issue(), {target: {value: " \tBoT[.*] "}});
  fireEvent.change(release(), {target: {value: " Ship: "}});
  apply();
  add(); fill("Personal", "fixture-other");
  expect(issue().value).toBe("[AI]");
  expect(release().value).toBe("[RELEASE]");
  fireEvent.change(release(), {target: {value: " Deploy: "}});
  apply(); save();
  await screen.findByText("Source settings saved.");

  const stored = onSave.mock.calls[0][0];
  expect(stored.source_connectors.map(c => [c.issue_title_prefix, c.release_issue_title_prefix]))
    .toEqual([["BoT[.*]", "Ship:"], ["[AI]", "Deploy:"]]);
  expect(stored).not.toHaveProperty("issue_title_prefix");
  expect(stored).not.toHaveProperty("release_issue_title_prefix");
  view.unmount();

  render(<SourcesPage settings={stored} onSave={onSave} />);
  open();
  expect(issue().value).toBe("BoT[.*]");
  expect(release().value).toBe("Ship:");
  fireEvent.change(release(), {target: {value: "discard:"}});
  fireEvent.click(screen.getByRole("button", {name: "Cancel"}));
  open();
  expect(release().value).toBe("Ship:");
});

it.each([
  ["New issue title prefix", "Issue title prefix cannot be empty.", ""],
  ["Release issue title prefix", "Release issue title prefix cannot be empty.", " \t"],
])("blocks saving an invalid %s and focuses its field", (label, message, value) => {
  const onSave = vi.fn();
  const source = {...newGitHubIssuesSource("work"), label: "Work", account: "alice", has_token: true};
  render(<SourcesPage settings={{...noticeSettings(), source_connectors: [source]}} onSave={onSave} />);
  open();
  fireEvent.change(prefixInput(label), {target: {value}});
  apply(); save();

  expect(onSave).not.toHaveBeenCalled();
  expect(within(screen.getByRole("dialog")).getByRole("alert").textContent).toContain(message);
  expect(prefixInput(label).getAttribute("aria-invalid")).toBe("true");
  expect(document.activeElement).toBe(prefixInput(label));
});

it("adds and edits an Azure DevOps source without reusing a credential for another organization", async () => {
  const onSave=vi.fn(async (_settings:Settings)=>{});
  render(<SourcesPage settings={noticeSettings()} onSave={onSave}/>);
  fireEvent.click(screen.getByRole("button",{name:"Add connector"}));
  fireEvent.click(screen.getByRole("button",{name:"Azure DevOps"}));
  fireEvent.change(screen.getByLabelText("Organization"),{target:{value:" Contoso "}});
  fireEvent.change(screen.getByLabelText("User ID"),{target:{value:"33333333-3333-4333-8333-333333333333"}});
  fireEvent.change(screen.getByLabelText("PAT"),{target:{value:"fixture-pat"}});
  fireEvent.click(screen.getByRole("button",{name:"Add repository"}));
  fireEvent.change(screen.getByLabelText("Project ID"),{target:{value:"11111111-1111-4111-8111-111111111111"}});
  fireEvent.change(screen.getByLabelText("Repository ID"),{target:{value:"22222222-2222-4222-8222-222222222222"}});
  fireEvent.change(screen.getByLabelText("Boards target repository"),{target:{value:"22222222-2222-4222-8222-222222222222"}});
  apply();save();
  await screen.findByText("Source settings saved.");
  const source=onSave.mock.calls[0][0].source_connectors[0];
  expect(source.type).toBe("azure_devops");
  expect(source.azure_devops?.organization).toBe("contoso");
  expect(source.azure_devops?.boards).toEqual(source.azure_devops?.repositories);
  expect(source.token).toBe("fixture-pat");
  open("Azure DevOps");
  expect((screen.getByLabelText("PAT") as HTMLInputElement).value).toBe("");
  fireEvent.change(screen.getByLabelText("Repository ID"),{target:{value:"00000000-0000-0000-0000-000000000000"}});
  apply();save();
  await within(screen.getByRole("dialog")).findByText("Enter valid Azure project and repository IDs.",{exact:false});
  expect(onSave).toHaveBeenCalledTimes(1);
  fireEvent.change(screen.getByLabelText("Repository ID"),{target:{value:"22222222-2222-4222-8222-222222222222"}});
  fireEvent.change(screen.getByLabelText("Organization"),{target:{value:"other"}});
  apply();save();
  await within(screen.getByRole("dialog")).findByText("Source connector token is required.",{exact:false});
  expect(onSave).toHaveBeenCalledTimes(1);
});

it("preserves the Boards mapping when equivalent UUIDs are edited and saved", async () => {
  const scope = {project_id:"aaaaaaaa-1111-4111-8111-111111111111",repository_id:"bbbbbbbb-2222-4222-8222-222222222222"};
  const source = {...newAzureDevOpsSource("azure"),account:"33333333-3333-4333-8333-333333333333",has_token:true,
    azure_devops:{organization:"contoso",repositories:[scope],boards:[scope]}};
  const onSave = vi.fn(async (_settings: Settings) => {});
  render(<SourcesPage settings={{...noticeSettings(),source_connectors:[source]}} onSave={onSave}/>);
  open("Azure DevOps");
  fireEvent.change(screen.getByLabelText("Project ID"), {target:{value:` ${scope.project_id.toUpperCase()} `}});
  fireEvent.change(screen.getByLabelText("Repository ID"), {target:{value:` ${scope.repository_id.toUpperCase()} `}});
  expect((screen.getByLabelText("Boards target repository") as HTMLSelectElement).value).toBe(scope.repository_id);
  apply(); save();
  await screen.findByText("Source settings saved.");
  const saved = onSave.mock.calls[0][0].source_connectors[0];
  expect(saved.azure_devops?.boards).toEqual([scope]);
  expect(sourceSupportsTrigger(saved,"new_issue")).toBe(true);
});
