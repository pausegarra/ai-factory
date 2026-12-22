import { beforeAll, afterEach, it, expect, vi } from "vitest";
import {
  cleanup,
  render,
  act,
  screen,
  fireEvent,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { SourcesPage } from "../src/context/factory/infrastructure/presentations/sources";
import { SettingsPage } from "../src/context/factory/infrastructure/presentations/settings";
import { FlowsPage } from "../src/context/factory/infrastructure/presentations/flows";
import { factoryApi } from "../src/context/factory/infrastructure/ipc/factory-api";
import { deferred } from "./fixtures/notices";
import type { Settings } from "../src/context/factory/domain/types";
beforeAll(() => {
  globalThis.ResizeObserver = class {
    observe() {}
    unobserve() {}
    disconnect() {}
  } as unknown as typeof ResizeObserver;
});
afterEach(cleanup);
function githubAccounts() {
  fireEvent.click(screen.getByRole("button", {name:"Edit connector Work"}));
}
const settings = (): Settings => ({
  source_connectors: [
    { id: "work", label: "Work", type: "github_issues" as const, account: "worker", has_token: true, owners: [], authors: [], reviewers: [] },
  ],
  projects: [],
  commands: { codex: "codex", opencode: "opencode", git: "git" },
  poll_interval_seconds: 15,
  max_concurrent: 4,
  start_at_login: false,
  flows: [
    {
      id: "new_issue",
      name: "Issue",
      enabled: true,
      nodes: [
        {
          id: "plan",
          name: "Plan",
          agent: "codex",
          model: "",
          effort: "",
          access: "write",
          prompt: "Plan task",
          result_schema: { type: "object" },
          depends_on: [],
          position: { x: 0, y: 0 },
        },
      ],
    },
    { id: "pr_approved", name: "Approved", enabled: false, nodes: [] },
    { id: "pr_review", name: "Review", enabled: false, nodes: [] },
  ],
});
it("does not offer an agent timeout setting", () => {
  render(
    <SettingsPage settings={settings()} onSave={vi.fn()} appDir="/app/data" />,
  );

  expect(screen.queryByLabelText(/step timeout/i)).toBeNull();
});

it("explains temporary workspaces without local repository controls", () => {
  const value = settings();
  value.projects = [
    { id: "legacy", repository: "owner/repo", source_path: "/old/repo" },
  ];
  render(
    <SettingsPage settings={value} onSave={vi.fn()} appDir="/app/data" />,
  );

  expect(screen.getByRole("heading", { name: "Temporary workspaces" })).toBeTruthy();
  expect(screen.getByText(/cloned automatically from configured sources for each run/i)).toBeTruthy();
  expect(screen.getByText("/app/data/workspaces/<run-id>")).toBeTruthy();
  expect(screen.getByText(/deleted after success, failure, or cancellation/i)).toBeTruthy();
  expect(screen.getByText(/logs, results, and declared artifacts are kept outside/i)).toBeTruthy();
  expect(screen.queryByLabelText("Local folder")).toBeNull();
  expect(screen.queryByRole("button", { name: "Add project" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Choose local folder" })).toBeNull();
});

it("preserves legacy projects when saving unrelated settings", async () => {
  const value = settings();
  value.projects = [
    { id: "legacy", repository: "owner/repo", source_path: "unused/path" },
  ];
  const save = vi.fn().mockResolvedValue(undefined);
  render(
    <SourcesPage settings={value} onSave={save} />,
  );

  githubAccounts();
  fireEvent.change(screen.getByLabelText("GitHub owners"), {
    target: { value: "owner" },
  });
  fireEvent.click(screen.getByRole("button", {name:"Apply changes"}));
  fireEvent.click(screen.getByRole("button", { name: "Save changes" }));

  await waitFor(() => expect(save).toHaveBeenCalled());
  expect(save.mock.calls[0][0].projects).toEqual(value.projects);
});

it("keeps account tokens when replacement is typed then cleared", async () => {
  const save = vi.fn().mockResolvedValue(undefined);
  render(
    <SourcesPage settings={settings()} onSave={save} />,
  );
  githubAccounts();
  const user = userEvent.setup();
  const secret = screen.getByLabelText("API token");
  await user.type(secret, "replacement");
  await user.clear(secret);
  await user.clear(screen.getByLabelText("Name"));
  await user.type(screen.getByLabelText("Name"), "New label");
  fireEvent.click(screen.getByRole("button", {name:"Apply changes"}));
  await user.click(screen.getByRole("button", { name: "Save changes" }));
  await waitFor(() => expect(save).toHaveBeenCalled());
  expect(save.mock.calls[0][0].source_connectors[0].token).toBeUndefined();
});

it("dismisses Settings save errors without discarding edits and restores page focus", async () => {
  const save = vi.fn().mockRejectedValue(new Error("fixture save denied"));
  render(<SettingsPage settings={settings()} onSave={save} appDir="/fixture" />);
  fireEvent.change(screen.getByLabelText("Concurrent tasks"), { target: { value: "5" } });
  fireEvent.click(screen.getByRole("button", { name: "Save changes" }));
  const alert = await screen.findByRole("alert");
  expect(alert.textContent).toContain("Could not save settings.");
  expect(alert.textContent).toContain("fixture save denied");
  screen.getByRole("button", { name: "Dismiss notice" }).focus();
  await userEvent.setup().keyboard("{Enter}");
  expect(screen.queryByRole("alert")).toBeNull();
  expect((screen.getByLabelText("Concurrent tasks") as HTMLInputElement).value).toBe("5");
  expect(document.activeElement).toBe(screen.getByRole("heading", { name: "Settings" }));
  expect(save).toHaveBeenCalledTimes(1);
});

it("keeps newer Settings edits when an earlier save finishes", async () => {
  let resolve!: (value: Settings) => void;
  const save = vi.fn(() => new Promise<Settings>((done) => { resolve = done; }));
  render(<SettingsPage settings={settings()} onSave={save} appDir="/fixture" />);
  fireEvent.change(screen.getByLabelText("Concurrent tasks"), { target: { value: "5" } });
  fireEvent.click(screen.getByRole("button", { name: "Save changes" }));
  fireEvent.change(screen.getByLabelText("Concurrent tasks"), { target: { value: "6" } });
  await act(async () => resolve({ ...settings(), max_concurrent: 5 }));
  expect((screen.getByLabelText("Concurrent tasks") as HTMLInputElement).value).toBe("6");
  expect(screen.queryByText("Settings saved.")).toBeNull();
  expect((screen.getByRole("button", { name: "Save changes" }) as HTMLButtonElement).disabled).toBe(false);
});
it("allows comma separated owners while typing", async () => {
  const save = vi.fn().mockResolvedValue(undefined);
  render(
    <SourcesPage settings={settings()} onSave={save} />,
  );
  githubAccounts();
  const user = userEvent.setup();
  await user.type(screen.getByLabelText("GitHub owners"), "one, two");
  fireEvent.click(screen.getByRole("button", {name:"Apply changes"}));
  await user.click(screen.getByRole("button", { name: "Save changes" }));
  await waitFor(() => expect(save).toHaveBeenCalled());
  expect(save.mock.calls[0][0].source_connectors[0].owners).toEqual(["one", "two"]);
});
it("blocks saving invalid schema text and keeps invalid draft on node selection", async () => {
  const save = vi.fn().mockResolvedValue(undefined);
  render(<FlowsPage settings={settings()} onSave={save} />);
  const user = userEvent.setup();
  fireEvent.click(screen.getByText("Plan", { exact: true }));
  fireEvent.change(screen.getByLabelText("Name"), {
    target: { value: "Updated" },
  });
  const schema = screen.getByLabelText("Result schema · JSON");
  fireEvent.change(schema, { target: { value: "{" } });
  await user.click(screen.getByRole("button", { name: "Save workflow" }));
  expect(save).not.toHaveBeenCalled();
  expect(screen.getByRole("alert").textContent).toMatch(/valid JSON/i);
});

const activationCheck = () => screen.getByRole("checkbox", { name: "Enable new_issue for Work (@worker)" }) as HTMLInputElement;
const globalCheck = () => screen.getByRole("checkbox", { name: "Enable workflow globally for new_issue" }) as HTMLInputElement;

it("keeps activation edits local, discards them and prevents dirty trigger switching", async () => {
  const value = settings();
  const dirty = vi.fn();
  const save = vi.fn();
  render(<FlowsPage settings={value} onSave={save} onDirtyChange={dirty} />);
  fireEvent.click(activationCheck());
  fireEvent.click(globalCheck());
  expect(save).not.toHaveBeenCalled();
  expect(value.flows[0].profile_activation).toBeUndefined();
  expect(value.flows[0].enabled).toBe(true);
  expect(dirty).toHaveBeenLastCalledWith(true);
  fireEvent.click(screen.getByRole("button", { name: /PR approved/ }));
  expect(screen.getByRole("alert").textContent).toContain("Save or discard");
  expect(activationCheck().checked).toBe(false);
  fireEvent.click(screen.getByRole("button", { name: "Discard" }));
  expect(activationCheck().checked).toBe(true);
  expect(globalCheck().checked).toBe(true);
  expect(dirty).toHaveBeenLastCalledWith(false);
  fireEvent.click(screen.getByRole("button", { name: /PR approved/ }));
  expect(screen.getByRole("checkbox", { name: "Enable workflow globally for pr_approved" })).toBeTruthy();
});

it("saves activation for selected trigger and preserves latest other flows and node overrides", async () => {
  const value = settings();
  value.flows[0].nodes[0].token_overrides = { work: { agent: "codex", model: "model", effort: "" } };
  const save = vi.fn().mockResolvedValue(undefined);
  const view = render(<FlowsPage settings={value} onSave={save} />);
  fireEvent.click(activationCheck());
  const latest = structuredClone(value);
  latest.flows[1].profile_activation = { work: false };
  view.rerender(<FlowsPage settings={latest} onSave={save} />);
  expect(activationCheck().checked).toBe(false);
  fireEvent.click(screen.getByRole("button", { name: "Save workflow" }));
  await waitFor(() => expect(save).toHaveBeenCalledTimes(1));
  expect(save.mock.calls[0][0].flows[0]).toEqual({ ...value.flows[0], profile_activation: { work: false } });
  expect(save.mock.calls[0][0].flows.slice(1)).toEqual(latest.flows.slice(1));
  await screen.findByText("Workflow saved. New tasks will use this version.");
});

it("retains activation draft after save failure and allows correction and retry", async () => {
  const save = vi.fn().mockRejectedValueOnce(new Error("fixture save denied")).mockResolvedValue(undefined);
  const dirty = vi.fn();
  render(<FlowsPage settings={settings()} onSave={save} onDirtyChange={dirty} />);
  fireEvent.click(activationCheck());
  fireEvent.click(screen.getByRole("button", { name: "Save workflow" }));
  await waitFor(() => expect(screen.getByRole("alert").textContent).toContain("fixture save denied"));
  expect(activationCheck().checked).toBe(false);
  expect(dirty).toHaveBeenLastCalledWith(true);
  expect(screen.queryByText("Workflow saved. New tasks will use this version.")).toBeNull();
  fireEvent.click(globalCheck());
  fireEvent.click(screen.getByRole("button", { name: "Save workflow" }));
  await waitFor(() => expect(save).toHaveBeenCalledTimes(2));
  expect(save.mock.calls[1][0].flows[0]).toMatchObject({ enabled: false, profile_activation: { work: false } });
});

it("keeps workflow save errors across step selection and preserves the draft", async () => {
  const value = settings();
  value.flows[0].nodes.push({
    ...value.flows[0].nodes[0],
    id: "build",
    name: "Build",
    position: { x: 280, y: 0 },
  });
  const save = vi.fn().mockRejectedValue(new Error("fixture workflow denied"));
  render(<FlowsPage settings={value} onSave={save} />);
  fireEvent.click(screen.getByText("Plan", { exact: true }));
  fireEvent.change(screen.getByLabelText("Name"), { target: { value: "Plan draft" } });
  fireEvent.click(screen.getByRole("button", { name: "Save workflow" }));
  const alert = await screen.findByRole("alert");
  expect(alert.textContent).toContain("Could not save workflow.");
  expect(alert.textContent).toContain("fixture workflow denied");
  fireEvent.click(screen.getByText("Build", { exact: true }));
  expect(screen.getByRole("alert").textContent).toContain("Could not save workflow.");
  fireEvent.click(screen.getByRole("button", { name: "Dismiss notice" }));
  expect(screen.queryByRole("alert")).toBeNull();
  fireEvent.click(screen.getByText("Plan draft", { exact: true }));
  expect((screen.getByLabelText("Name") as HTMLInputElement).value).toBe("Plan draft");
});

it("locks all native editor controls and draft mutations while save is pending", async () => {
  let resolve!: () => void;
  const save = vi.fn(() => new Promise<void>((done) => { resolve = done; }));
  const busy = vi.fn();
  const dirty = vi.fn();
  render(<FlowsPage settings={settings()} onSave={save} onBusyChange={busy} onDirtyChange={dirty} />);
  fireEvent.click(screen.getByText("Plan", { exact: true }));
  fireEvent.click(activationCheck());
  fireEvent.click(screen.getByRole("button", { name: "Save workflow" }));
  await waitFor(() => expect(busy).toHaveBeenLastCalledWith(true));
  const editor = screen.getByRole("group", { name: "Workflow editor" }) as HTMLFieldSetElement;
  expect(editor.disabled).toBe(true);
  expect(editor.getAttribute("aria-busy")).toBe("true");
  expect((screen.getByRole("button", { name: "Saving…" }) as HTMLButtonElement).disabled).toBe(true);
  expect((screen.getByRole("button", { name: "Discard" }) as HTMLButtonElement).disabled).toBe(true);
  const user = userEvent.setup();
  await user.click(globalCheck());
  await user.click(activationCheck());
  await user.click(screen.getByRole("button", { name: /PR approved/ }));
  await user.click(screen.getByRole("button", { name: "Add step" }));
  await user.click(screen.getByRole("button", { name: "Arrange flow" }));
  await user.click(screen.getByRole("button", { name: "Delete step" }));
  fireEvent.change(screen.getByLabelText("Result schema · JSON"), { target: { value: "{" } });
  fireEvent.change(screen.getByLabelText("Name"), { target: { value: "blocked" } });
  fireEvent.click(screen.getByRole("button", { name: "Saving…" }));
  expect(globalCheck().checked).toBe(true);
  expect(activationCheck().checked).toBe(false);
  expect((screen.getByLabelText("Name") as HTMLInputElement).value).toBe("Plan");
  expect((screen.getByLabelText("Result schema · JSON") as HTMLTextAreaElement).value).toContain('"type": "object"');
  expect(save).toHaveBeenCalledTimes(1);
  resolve();
  await screen.findByText("Workflow saved. New tasks will use this version.");
  expect(busy).toHaveBeenLastCalledWith(false);
  expect(dirty).toHaveBeenLastCalledWith(false);
});

it("preserves schema and activation drafts on settings events, but reflects clean updates", () => {
  const value = settings();
  const save = vi.fn();
  const view = render(<FlowsPage settings={value} onSave={save} />);
  const latest = structuredClone(value);
  latest.flows[0].profile_activation = { work: false };
  view.rerender(<FlowsPage settings={latest} onSave={save} />);
  expect(activationCheck().checked).toBe(false);
  fireEvent.click(activationCheck());
  fireEvent.click(screen.getByText("Plan", { exact: true }));
  fireEvent.change(screen.getByLabelText("Result schema · JSON"), { target: { value: "{" } });
  view.rerender(<FlowsPage settings={value} onSave={save} />);
  expect(activationCheck().checked).toBe(true);
  expect((screen.getByLabelText("Result schema · JSON") as HTMLTextAreaElement).value).toBe("{");
});

it.each(["poll interval"])("saves unrelated %s edits with a legacy dotted node ID and preserves activation", async (field) => {
  const value = settings();
  value.flows[0].nodes[0].id = "review.code";
  value.flows[0].profile_activation = { work: false, removed: true };
  value.flows[1].profile_activation = { work: true, removed: false };
  const original = structuredClone(value);
  const save = vi.fn().mockResolvedValue(undefined);
  render(<SettingsPage settings={value} onSave={save} appDir="/app" />);

  fireEvent.change(screen.getByLabelText("Source poll interval · seconds"), {
    target: { value: "30" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Save changes" }));

  await waitFor(() => expect(save).toHaveBeenCalledTimes(1));
  const saved = save.mock.calls[0][0] as Settings;
  expect(saved.flows).toEqual(original.flows);
  expect(saved.poll_interval_seconds).toBe(30);
  expect(value).toEqual(original);
  expect(screen.queryByRole("alert")).toBeNull();
});

it("Settings validates latest activation metadata instead of stale draft flows", async () => {
  const value = settings();
  const save = vi.fn().mockResolvedValue(undefined);
  const view = render(<SettingsPage settings={value} onSave={save} appDir="/app" />);
  fireEvent.change(screen.getByLabelText("Source poll interval · seconds"), { target: { value:"30" } });
  const latest = structuredClone(value);
  latest.flows[0].profile_activation = { work: false };
  view.rerender(<SettingsPage settings={latest} onSave={save} appDir="/app" />);
  fireEvent.click(screen.getByRole("button", { name: "Save changes" }));
  await waitFor(() => expect(save).toHaveBeenCalledTimes(1));
  expect(save.mock.calls[0][0]).toMatchObject({ source_connectors: value.source_connectors, flows: latest.flows });
  latest.flows[0].profile_activation = { work: "bad" } as unknown as Record<string, boolean>;
  view.rerender(<SettingsPage settings={structuredClone(latest)} onSave={save} appDir="/app" />);
  fireEvent.change(screen.getByLabelText("Source poll interval · seconds"), { target: { value:"31" } });
  fireEvent.click(screen.getByRole("button", { name: "Save changes" }));
  expect(screen.getByRole("alert").textContent).toMatch(/activation must contain booleans/);
  expect(save).toHaveBeenCalledTimes(1);
});

it('requires a replacement token when changing an existing profile account', async () => {
  const save = vi.fn().mockResolvedValue(undefined);
  render(<SourcesPage settings={settings()} onSave={save} />);
  githubAccounts();
  fireEvent.change(screen.getByLabelText('GitHub account'), {target: {value: 'another-account'}});
  fireEvent.click(screen.getByRole('button', {name:'Apply changes'}));
  fireEvent.click(screen.getByRole('button', {name: 'Save changes'}));
  await waitFor(() => expect(within(screen.getByRole('dialog')).getByRole('alert').textContent).toMatch(/token/i));
  expect(save).not.toHaveBeenCalled();
});

vi.mock("../src/context/factory/infrastructure/ipc/factory-api", async (original) => {
  const actual = await original<typeof import("../src/context/factory/infrastructure/ipc/factory-api")>();
  return { ...actual, native: true, factoryApi: { ...actual.factoryApi, settings: vi.fn(), importLegacy: vi.fn(), agentModels: vi.fn(async (agent: string) => agent === "codex" ? [
    {id: "codex-a", name: "Codex A", efforts: ["low", "high"]},
    {id: "codex-b", name: "Codex B", efforts: ["medium"]},
  ] : [{id: "provider/open-model", name: "Open model", efforts: ["fast", "deep"]}]) } };
});

it("selects models and efforts from the agent catalog and clears incompatible choices", async () => {
  const save = vi.fn().mockResolvedValue(undefined);
  render(<FlowsPage settings={settings()} onSave={save} />);
  const user = userEvent.setup();
  fireEvent.click(screen.getByText("Plan", {exact: true}));
  const model = await screen.findByRole("combobox", {name: "Model"});
  await screen.findByRole("option", {name: "Codex A"});
  await user.selectOptions(model, "codex-a");
  const effort = screen.getByRole("combobox", {name: "Effort"});
  expect(Array.from((effort as HTMLSelectElement).options).map(o => o.value)).toEqual(["", "low", "high"]);
  await user.selectOptions(effort, "high");
  await user.selectOptions(model, "codex-b");
  expect((effort as HTMLSelectElement).value).toBe("");
  expect(Array.from((effort as HTMLSelectElement).options).map(o => o.value)).toEqual(["", "medium"]);
  await user.selectOptions(screen.getByLabelText("Agent"), "opencode");
  await screen.findByRole("option", {name: "Open model (provider/open-model)"});
  expect((model as HTMLSelectElement).value).toBe("");
  expect(screen.queryByRole("option", {name: "Codex A"})).toBeNull();
  await user.selectOptions(model, "provider/open-model");
  expect(Array.from((effort as HTMLSelectElement).options).map(o => o.value)).toEqual(["", "fast", "deep"]);
  await user.selectOptions(effort, "deep");
  await user.click(screen.getByRole("button", {name: "Save workflow"}));
  await waitFor(() => expect(save).toHaveBeenCalled());
  expect(save.mock.calls[0][0].flows[0].nodes[0]).toMatchObject({agent: "opencode", model: "provider/open-model", effort: "deep"});
});

it("saves independent agent configurations for every node and GitHub token", async () => {
  const { within } = await import("@testing-library/react");
  const value = settings();
  value.source_connectors.push({ id: "personal", label: "Personal", type: "github_issues" as const, account: "bob", has_token: true, owners: [], authors: [], reviewers: [] });
  value.flows[0].nodes.push({ ...value.flows[0].nodes[0], id: "build", name: "Build", position: { x: 300, y: 0 } });
  const save = vi.fn().mockResolvedValue(undefined);
  const view = render(<FlowsPage settings={value} onSave={save} />);
  const user = userEvent.setup();
  fireEvent.click(screen.getByText("Plan", { exact: true }));
  const work = within(screen.getByRole("group", { name: "Work (@worker)" }));
  const personal = within(screen.getByRole("group", { name: "Personal (@bob)" }));
  expect((work.getByLabelText("Agent for Work") as HTMLSelectElement).value).toBe("");
  expect(work.queryByLabelText("Model")).toBeNull();
  await user.selectOptions(work.getByLabelText("Agent for Work"), "opencode");
  await work.findByRole("option", { name: "Open model (provider/open-model)" });
  await user.selectOptions(work.getByLabelText("Model"), "provider/open-model");
  await user.selectOptions(work.getByLabelText("Effort"), "deep");
  await user.selectOptions(personal.getByLabelText("Agent for Personal"), "codex");
  await personal.findByRole("option", { name: "Codex A" });
  await user.selectOptions(personal.getByLabelText("Model"), "codex-a");
  await user.selectOptions(personal.getByLabelText("Effort"), "low");

  fireEvent.click(screen.getByText("Build", { exact: true }));
  const buildWork = within(screen.getByRole("group", { name: "Work (@worker)" }));
  expect((buildWork.getByLabelText("Agent for Work") as HTMLSelectElement).value).toBe("");
  await user.selectOptions(buildWork.getByLabelText("Agent for Work"), "codex");
  await buildWork.findByRole("option", { name: "Codex B" });
  await user.selectOptions(buildWork.getByLabelText("Model"), "codex-b");
  await user.selectOptions(buildWork.getByLabelText("Effort"), "medium");
  await user.click(screen.getByRole("button", { name: "Save workflow" }));
  await waitFor(() => expect(save).toHaveBeenCalledTimes(1));
  const saved = save.mock.calls[0][0];
  expect(saved.flows[0].nodes[0].token_overrides).toEqual({
    work: { agent: "opencode", model: "provider/open-model", effort: "deep" },
    personal: { agent: "codex", model: "codex-a", effort: "low" },
  });
  expect(saved.flows[0].nodes[1].token_overrides).toEqual({
    work: { agent: "codex", model: "codex-b", effort: "medium" },
  });
  expect(saved.flows[0].nodes.map((node: { agent: string; model: string; effort: string }) => [node.agent, node.model, node.effort])).toEqual([["codex", "", ""], ["codex", "", ""]]);

  view.rerender(<FlowsPage settings={saved} onSave={save} />);
  fireEvent.click(screen.getByText("Plan", { exact: true }));
  const restored = within(screen.getByRole("group", { name: "Work (@worker)" }));
  expect((restored.getByLabelText("Model") as HTMLSelectElement).value).toBe("provider/open-model");
  await user.selectOptions(restored.getByLabelText("Agent for Work"), "");
  expect(restored.queryByLabelText("Model")).toBeNull();
  await user.click(screen.getByRole("button", { name: "Save workflow" }));
  await waitFor(() => expect(save).toHaveBeenCalledTimes(2));
  expect(save.mock.calls[1][0].flows[0].nodes[0].token_overrides).toEqual({ personal: saved.flows[0].nodes[0].token_overrides.personal });
  expect(save.mock.calls[1][0].flows[0].nodes[1].token_overrides).toEqual(saved.flows[0].nodes[1].token_overrides);
});

it("clears incompatible token choices without changing step defaults", async () => {
  const { within } = await import("@testing-library/react");
  const value = settings();
  value.flows[0].nodes[0].model = "codex-b";
  value.flows[0].nodes[0].effort = "medium";
  value.flows[0].nodes[0].token_overrides = { work: { agent: "codex", model: "codex-a", effort: "high" } };
  const save = vi.fn().mockResolvedValue(undefined);
  render(<FlowsPage settings={value} onSave={save} />);
  const user = userEvent.setup();
  fireEvent.click(screen.getByText("Plan", { exact: true }));
  const work = within(screen.getByRole("group", { name: "Work (@worker)" }));
  await work.findByRole("option", { name: "Codex B" });
  await user.selectOptions(work.getByLabelText("Model"), "codex-b");
  expect((work.getByLabelText("Effort") as HTMLSelectElement).value).toBe("");
  await user.selectOptions(work.getByLabelText("Effort"), "medium");
  await user.selectOptions(work.getByLabelText("Agent for Work"), "opencode");
  await work.findByRole("option", { name: "Open model (provider/open-model)" });
  expect((work.getByLabelText("Model") as HTMLSelectElement).value).toBe("");
  expect((work.getByLabelText("Effort") as HTMLSelectElement).value).toBe("");
  await user.click(screen.getByRole("button", { name: "Save workflow" }));
  await waitFor(() => expect(save).toHaveBeenCalled());
  expect(save.mock.calls[0][0].flows[0].nodes[0]).toMatchObject({
    agent: "codex", model: "codex-b", effort: "medium",
    token_overrides: { work: { agent: "opencode", model: "", effort: "" } },
  });
});

it("shows empty profile help and lets users remove inactive overrides", async () => {
  const value = settings();
  value.source_connectors = [];
  value.flows[0].nodes[0].token_overrides = { removed: { agent: "codex", model: "codex-a", effort: "high" } };
  const save = vi.fn().mockResolvedValue(undefined);
  render(<FlowsPage settings={value} onSave={save} />);
  fireEvent.click(screen.getByText("Plan", { exact: true }));
  expect(within(screen.getByRole("region",{name:"Source token overrides"})).getByText(/Add a source connector in Sources/)).toBeTruthy();
  expect(screen.getByRole("group", { name: "Unavailable source: removed" })).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Remove override for removed" }));
  expect(screen.queryByRole("group", { name: "Unavailable source: removed" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Save workflow" }));
  await waitFor(() => expect(save).toHaveBeenCalled());
  expect(save.mock.calls[0][0].flows[0].nodes[0].token_overrides).toEqual({});
});

it.each(["constructor", "__proto__"])("stores overrides for profile ID %s without inherited object properties", async (id) => {
  const { within } = await import("@testing-library/react");
  const value = settings();
  value.source_connectors[0].id = id;
  const save = vi.fn().mockResolvedValue(undefined);
  render(<FlowsPage settings={value} onSave={save} />);
  const user = userEvent.setup();
  fireEvent.click(screen.getByText("Plan", { exact: true }));
  const work = within(screen.getByRole("group", { name: "Work (@worker)" }));
  expect(work.queryByLabelText("Model")).toBeNull();
  await user.selectOptions(work.getByLabelText("Agent for Work"), "opencode");
  await work.findByRole("option", { name: "Open model (provider/open-model)" });
  await user.click(screen.getByRole("button", { name: "Save workflow" }));
  await waitFor(() => expect(save).toHaveBeenCalled());
  const overrides = save.mock.calls[0][0].flows[0].nodes[0].token_overrides;
  expect(Object.keys(overrides)).toEqual([id]);
  expect(overrides[id]).toEqual({ agent: "opencode", model: "", effort: "" });
});


function twoAccountSettings(): Settings {
  const value = settings();
  value.source_connectors[0] = { ...value.source_connectors[0], owners: ["work-org"], authors: ["worker"], reviewers: [] };
  value.source_connectors.push({ id: "personal", label: "Personal", type: "github_issues" as const, account: "alice", has_token: true, owners: ["alice"], authors: [], reviewers: ["alice"] });
  return value;
}
const accountFields = (name: string) => within(screen.getByRole("group", { name }));

it("saves independent source permission scopes while preserving comma drafts and tokens", async () => {
 const value=twoAccountSettings(), original=structuredClone(value);const save=vi.fn(async(_s:Settings)=>{});
 render(<SourcesPage settings={value} onSave={save}/>);
 githubAccounts();const user=userEvent.setup();
 await user.type(screen.getByLabelText("GitHub owners"),", next-org, ");
 expect((screen.getByLabelText("GitHub owners") as HTMLInputElement).value).toBe("work-org, next-org, ");
 fireEvent.change(screen.getByLabelText("API token"),{target:{value:"replacement-fixture"}});
 fireEvent.click(screen.getByRole("button",{name:"Apply changes"}));
 fireEvent.click(screen.getByRole("button",{name:"Edit connector Personal"}));
 fireEvent.change(screen.getByLabelText("Allowed authors"),{target:{value:"alice, worker"}});
 fireEvent.change(screen.getByLabelText("Allowed reviewers"),{target:{value:""}});
 fireEvent.click(screen.getByRole("button",{name:"Apply changes"}));
 fireEvent.click(screen.getByRole("button",{name:"Save changes"}));
 await waitFor(()=>expect(save).toHaveBeenCalledOnce());
 const saved=save.mock.calls[0][0] as Settings;
 expect(saved.source_connectors[0]).toMatchObject({owners:["work-org","next-org"],authors:["worker"],reviewers:[],token:"replacement-fixture",has_token:true});
 expect(saved.source_connectors[1]).toMatchObject({owners:["alice"],authors:["alice","worker"],reviewers:[],has_token:true});
 expect(saved.source_connectors[1].token).toBeUndefined();expect(value).toEqual(original);
});

it("discards source scope drafts and leaves new sources unscoped", () => {
 render(<SourcesPage settings={twoAccountSettings()} onSave={vi.fn()}/>);
 githubAccounts();fireEvent.change(screen.getByLabelText("GitHub owners"),{target:{value:"other-org, "}});
 fireEvent.click(screen.getByRole("button",{name:"Apply changes"}));
 fireEvent.click(screen.getByRole("button",{name:"Discard changes"}));
 githubAccounts();expect((screen.getByLabelText("GitHub owners") as HTMLInputElement).value).toBe("work-org");
 fireEvent.click(screen.getByRole("button",{name:"Cancel"}));
 fireEvent.click(screen.getByRole("button",{name:"Add connector"}));fireEvent.click(screen.getByRole("button",{name:"GitHub Issues"}));
 for(const label of ["GitHub owners","Allowed authors","Allowed reviewers"]) expect((screen.getByLabelText(label) as HTMLInputElement).value).toBe("");
});

it("reloads general options after legacy import while retaining the Sources catalogue", async () => {
 const imported=twoAccountSettings();imported.max_concurrent=7;
 vi.mocked(factoryApi.settings).mockResolvedValue(imported);
 vi.mocked(factoryApi.importLegacy).mockResolvedValue({runs_imported:0,settings_imported:true,archive_path:"/archive",warnings:[]});
 render(<SettingsPage settings={settings()} onSave={vi.fn()} appDir="/app"/>);
 fireEvent.change(screen.getByLabelText("Previous YAML config"),{target:{value:"/old/config.yaml"}});
 fireEvent.click(screen.getByRole("button",{name:"Import data"}));
 await waitFor(()=>expect((screen.getByLabelText("Concurrent tasks") as HTMLInputElement).value).toBe("7"));
 expect(screen.queryByRole("tab",{name:"GitHub accounts"})).toBeNull();
 expect(screen.getByText("/archive")).toBeTruthy();
});

it("does not let an import refresh overwrite a newer settings draft", async () => {
  const refresh = deferred<Settings>();
  vi.mocked(factoryApi.settings).mockReturnValueOnce(refresh.promise);
  vi.mocked(factoryApi.importLegacy).mockResolvedValue({ runs_imported: 1, settings_imported: true, archive_path: "/archive", warnings: [] });
  render(<SettingsPage settings={settings()} onSave={vi.fn()} appDir="/app" />);
  fireEvent.change(screen.getByLabelText("Previous YAML config"), { target: { value: "/old/config.yaml" } });
  fireEvent.click(screen.getByRole("button", { name: "Import data" }));
  await waitFor(() => expect(factoryApi.settings).toHaveBeenCalled());
  fireEvent.change(screen.getByLabelText("Concurrent tasks"), { target: { value: "9" } });
  await act(async () => refresh.resolve({ ...settings(), max_concurrent: 22 }));
  expect((screen.getByLabelText("Concurrent tasks") as HTMLInputElement).value).toBe("9");
  expect(screen.queryByText("Settings saved.")).toBeNull();
  expect(screen.getByText("/archive")).toBeTruthy();
});

it.each(["GitHub owners", "Allowed authors", "Allowed reviewers"])("rejects malformed logins in per-account %s", async (label) => {
  const save = vi.fn();
  render(<SourcesPage settings={settings()} onSave={save} />);
  githubAccounts();
  fireEvent.change(within(screen.getByRole("dialog")).getByLabelText(label), { target: { value: "valid-login, owner/repo" } });
  fireEvent.click(screen.getByRole("button", {name:"Apply changes"}));
  fireEvent.click(screen.getByRole("button", { name: "Save changes" }));
  expect(within(screen.getByRole("dialog")).getByRole("alert").textContent).toMatch(/GitHub login/);
  expect(save).not.toHaveBeenCalled();
});

it("preserves backend-compatible bot and legacy logins in each account scope", async () => {
  const save = vi.fn().mockResolvedValue(undefined);
  render(<SourcesPage settings={settings()} onSave={save} />);
  githubAccounts();
  for (const label of ["GitHub owners", "Allowed authors", "Allowed reviewers"]) {
    fireEvent.change(within(screen.getByRole("dialog")).getByLabelText(label), { target: { value: "dependabot[bot], legacy_login.name" } });
  }
  fireEvent.click(screen.getByRole("button", {name:"Apply changes"}));
  fireEvent.click(screen.getByRole("button", { name: "Save changes" }));
  await waitFor(() => expect(save).toHaveBeenCalledTimes(1));
  expect(save.mock.calls[0][0].source_connectors[0]).toMatchObject({
    owners: ["dependabot[bot]", "legacy_login.name"],
    authors: ["dependabot[bot]", "legacy_login.name"],
    reviewers: ["dependabot[bot]", "legacy_login.name"],
  });
});

it("reloads base and profile model catalogs when the bound Codex account changes", async () => {
  vi.mocked(factoryApi.agentModels).mockClear();
  const value = settings();
  value.codex_bindings = { work: "account-a" };
  value.flows[0].nodes[0].token_overrides = { work: { agent: "codex", model: "", effort: "" } };
  const view = render(<FlowsPage settings={value} onSave={vi.fn()} />);
  fireEvent.click(screen.getByText("Plan", { exact: true }));
  await waitFor(() => expect(factoryApi.agentModels).toHaveBeenCalledTimes(2));
  view.rerender(<FlowsPage settings={{ ...value, codex_bindings: { work: "account-b" } }} onSave={vi.fn()} />);
  await waitFor(() => expect(factoryApi.agentModels).toHaveBeenCalledTimes(4));
  expect(factoryApi.agentModels).toHaveBeenCalledWith("codex", "work");
});

it("does not carry a model catalog error from one selected workflow step to another", async () => {
  vi.mocked(factoryApi.agentModels).mockReset()
    .mockRejectedValueOnce(new Error("first step catalog denied"))
    .mockResolvedValueOnce([]);
  const value = settings();
  value.flows[0].nodes.push({ ...value.flows[0].nodes[0], id: "build", name: "Build", position: { x: 280, y: 0 } });
  render(<FlowsPage settings={value} onSave={vi.fn()} />);
  fireEvent.click(screen.getByText("Plan", { exact: true }));
  expect((await screen.findByRole("alert")).textContent).toContain("first step catalog denied");
  fireEvent.click(screen.getByText("Build", { exact: true }));
  await screen.findByText(/No models available\. Check Codex provider configuration\./);
  expect(screen.queryByText(/first step catalog denied/)).toBeNull();
  expect(screen.queryByText(/Could not load Codex models\./)).toBeNull();
});

it("preserves connectors refreshed while general settings are dirty", async () => {
  const original = settings();
  const onSave = vi.fn(async (value: Settings) => value);
  const view = render(<SettingsPage settings={original} onSave={onSave} appDir="/fixture/data" />);
  fireEvent.change(screen.getByLabelText("Concurrent tasks"), { target: { value: "5" } });
  const connector = {id:"external-team",label:"Team",enabled:false,events:[],type:"telegram",config:{chat_id:"",has_token:false,triggers:["new_issue"],token_profile_ids:["work"]}};
  view.rerender(<SettingsPage settings={{...original, notification_connectors:[connector]}} onSave={onSave} appDir="/fixture/data" />);
  fireEvent.click(screen.getByRole("button", { name: "Save changes" }));
  await waitFor(() => expect(onSave).toHaveBeenCalledTimes(1));
  expect(onSave.mock.calls[0][0].max_concurrent).toBe(5);
  expect(onSave.mock.calls[0][0].notification_connectors).toEqual([connector]);
});
it("follows global only for inherited trigger fields", () => {
  render(<SettingsPage settings={{ ...settings(), max_concurrent: 8 }} onSave={vi.fn()} appDir="/fixture" />);
  const issue = screen.getByLabelText("New issue concurrent tasks") as HTMLInputElement;
  const review = screen.getByLabelText("PR review concurrent tasks") as HTMLInputElement;
  expect(issue.disabled).toBe(true);
  fireEvent.click(screen.getByRole("checkbox", { name: "Use global capacity for new issue" }));
  expect(issue.disabled).toBe(false);
  fireEvent.change(screen.getByLabelText("Concurrent tasks"), { target: { value: "4" } });
  expect(issue.value).toBe("8");
  expect(review.value).toBe("4");
});

it("persists independent trigger ceilings and restores inheritance on discard", async () => {
  const original = { ...settings(), max_concurrent: 8 };
  original.flows[0].max_parallel = 2;
  original.notification_connectors = [{ id: "team", label: "Team", enabled: false, events: [], type: "telegram", config: { chat_id: "", has_token: false, triggers: ["new_issue"], token_profile_ids: ["work"] } }];
  const save = vi.fn(async (value: Settings) => value);
  const view = render(<SettingsPage settings={original} onSave={save} appDir="/fixture" />);
  for (const [name, label, limit] of [["new issue", "New issue", "4"], ["PR review", "PR review", "4"], ["PR approved", "PR approved", "2"]]) {
    fireEvent.click(screen.getByRole("checkbox", { name: `Use global capacity for ${name}` }));
    fireEvent.change(screen.getByLabelText(`${label} concurrent tasks`), { target: { value: limit } });
  }
  fireEvent.click(screen.getByRole("button", { name: "Save changes" }));
  await waitFor(() => expect(save).toHaveBeenCalledTimes(1));
  const saved = save.mock.calls[0][0];
  expect(saved.trigger_max_concurrent).toEqual({ new_issue: 4, pr_review: 4, pr_approved: 2 });
  expect(saved.flows).toEqual(original.flows);
  expect(saved.notification_connectors).toEqual(original.notification_connectors);
  view.rerender(<SettingsPage settings={saved} onSave={save} appDir="/fixture" />);
  expect((screen.getByLabelText("PR approved concurrent tasks") as HTMLInputElement).value).toBe("2");
  fireEvent.click(screen.getByRole("checkbox", { name: "Use global capacity for PR approved" }));
  expect((screen.getByLabelText("PR approved concurrent tasks") as HTMLInputElement).value).toBe("8");
  fireEvent.click(screen.getByRole("button", { name: "Discard" }));
  expect((screen.getByLabelText("PR approved concurrent tasks") as HTMLInputElement).value).toBe("2");
  expect((screen.getByRole("checkbox", { name: "Use global capacity for PR approved" }) as HTMLInputElement).checked).toBe(false);
});

for (const [label, inherit] of [["Concurrent tasks", undefined], ["New issue concurrent tasks", "new issue"], ["PR review concurrent tasks", "PR review"], ["PR approved concurrent tasks", "PR approved"], ["Release concurrent tasks", "release"]] as const) {
  it.each(["0", "-1", "1.5", "65", "", "text"])(`rejects invalid ${label} input %s without saving`, invalid => {
    const save = vi.fn();
    render(<SettingsPage settings={settings()} onSave={save} appDir="/fixture" />);
    if (inherit) fireEvent.click(screen.getByRole("checkbox", { name: `Use global capacity for ${inherit}` }));
    fireEvent.change(screen.getByLabelText(label), { target: { value: invalid } });
    fireEvent.click(screen.getByRole("button", { name: "Save changes" }));
    expect(screen.getByRole("alert").textContent).toMatch(/Concurrency.*integer from 1 to 64/);
    expect(save).not.toHaveBeenCalled();
  });
}

it("preserves a newer trigger draft when an earlier save completes", async () => {
  const pending = deferred<Settings>();
  const save = vi.fn().mockReturnValueOnce(pending.promise).mockImplementation(async value => value);
  render(<SettingsPage settings={settings()} onSave={save} appDir="/fixture" />);
  fireEvent.click(screen.getByRole("checkbox", { name: "Use global capacity for new issue" }));
  fireEvent.change(screen.getByLabelText("New issue concurrent tasks"), { target: { value: "2" } });
  fireEvent.click(screen.getByRole("button", { name: "Save changes" }));
  fireEvent.change(screen.getByLabelText("New issue concurrent tasks"), { target: { value: "3" } });
  await act(async () => pending.resolve({ ...settings(), trigger_max_concurrent: { new_issue: 2 } }));
  expect((screen.getByLabelText("New issue concurrent tasks") as HTMLInputElement).value).toBe("3");
  fireEvent.click(screen.getByRole("button", { name: "Save changes" }));
  await waitFor(() => expect(save).toHaveBeenCalledTimes(2));
  expect(save.mock.calls[1][0].trigger_max_concurrent).toEqual({ new_issue: 3 });
});

it("keeps trigger edits across import refresh and preserves fresh workflow and connector settings", async () => {
  const pending = deferred<Settings>();
  vi.mocked(factoryApi.settings).mockReturnValueOnce(pending.promise);
  vi.mocked(factoryApi.importLegacy).mockResolvedValue({ runs_imported: 0, settings_imported: true, archive_path: "/archive", warnings: [] });
  const original = settings();
  const save = vi.fn(async (value: Settings) => value);
  const view = render(<SettingsPage settings={original} onSave={save} appDir="/fixture" />);
  fireEvent.change(screen.getByLabelText("Previous YAML config"), { target: { value: "/old/config.yaml" } });
  fireEvent.click(screen.getByRole("button", { name: "Import data" }));
  await waitFor(() => expect(factoryApi.settings).toHaveBeenCalled());
  fireEvent.click(screen.getByRole("checkbox", { name: "Use global capacity for PR review" }));
  fireEvent.change(screen.getByLabelText("PR review concurrent tasks"), { target: { value: "2" } });
  await act(async () => pending.resolve({ ...original, trigger_max_concurrent: { pr_review: 5 } }));
  expect((screen.getByLabelText("PR review concurrent tasks") as HTMLInputElement).value).toBe("2");
  const refreshed = structuredClone(original);
  refreshed.flows[0].max_parallel = 3;
  refreshed.notification_connectors = [{ id: "team", label: "Team", enabled: false, events: [], type: "telegram", config: { chat_id: "", has_token: false, triggers: ["new_issue"], token_profile_ids: ["work"] } }];
  view.rerender(<SettingsPage settings={refreshed} onSave={save} appDir="/fixture" />);
  fireEvent.click(screen.getByRole("button", { name: "Save changes" }));
  await waitFor(() => expect(save).toHaveBeenCalledTimes(1));
  expect(save.mock.calls[0][0].trigger_max_concurrent).toEqual({ pr_review: 2 });
  expect(save.mock.calls[0][0].flows[0].max_parallel).toBe(3);
  expect(save.mock.calls[0][0].notification_connectors).toEqual(refreshed.notification_connectors);
});

it("saves an explicit Release ceiling and then restores global inheritance", async () => {
  const save = vi.fn(async (value: Settings) => value);
  const view = render(<SettingsPage settings={settings()} onSave={save} appDir="/fixture" />);
  fireEvent.click(screen.getByRole("checkbox", { name: "Use global capacity for release" }));
  fireEvent.change(screen.getByLabelText("Release concurrent tasks"), { target: { value: "2" } });
  fireEvent.click(screen.getByRole("button", { name: "Save changes" }));
  await waitFor(() => expect(save).toHaveBeenCalledTimes(1));
  const stored = save.mock.calls[0][0];
  expect(stored.trigger_max_concurrent).toEqual({ release: 2 });
  view.rerender(<SettingsPage settings={stored} onSave={save} appDir="/fixture" />);
  fireEvent.click(screen.getByRole("checkbox", { name: "Use global capacity for release" }));
  fireEvent.click(screen.getByRole("button", { name: "Save changes" }));
  await waitFor(() => expect(save).toHaveBeenCalledTimes(2));
  expect(save.mock.calls[1][0].trigger_max_concurrent).toEqual({});
});

it("configures step overrides for an Azure-only Boards source", async () => {
  const value = settings();
  const scope = {project_id:"11111111-1111-4111-8111-111111111111",repository_id:"22222222-2222-4222-8222-222222222222"};
  value.source_connectors = [{...value.source_connectors[0],id:"azure",label:"Azure",type:"azure_devops",account:"33333333-3333-4333-8333-333333333333",
    azure_devops:{organization:"contoso",repositories:[scope],boards:[scope]}}];
  const save = vi.fn().mockResolvedValue(undefined);
  render(<FlowsPage settings={value} onSave={save} />);
  expect(screen.getByText(/Azure Boards Work Items/)).toBeTruthy();
  fireEvent.click(screen.getByText("Plan", {exact:true}));
  const overrides = within(screen.getByRole("region",{name:"Source token overrides"}));
  fireEvent.change(overrides.getByLabelText("Agent for Azure"), {target:{value:"opencode"}});
  fireEvent.click(screen.getByRole("button",{name:"Save workflow"}));
  await waitFor(() => expect(save).toHaveBeenCalled());
  expect(save.mock.calls[0][0].flows[0].nodes[0].token_overrides).toEqual({azure:{agent:"opencode",model:"",effort:""}});
});


it("describes shared settings for an Azure-only installation", () => {
  const value = settings();
  value.source_connectors = [{...value.source_connectors[0],type:"azure_devops"}];
  render(<SettingsPage settings={value} onSave={vi.fn()} appDir="/fixture" />);
  expect(screen.getByLabelText("Source poll interval · seconds")).toBeTruthy();
  expect(screen.getByText(/Repositories are cloned automatically from configured sources/)).toBeTruthy();
});
