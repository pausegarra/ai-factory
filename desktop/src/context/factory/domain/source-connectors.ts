import { DEFAULT_ISSUE_TITLE_PREFIX, DEFAULT_RELEASE_ISSUE_TITLE_PREFIX, type SourceConnector, type Trigger, type AzureRepositoryScope, type Run } from "./types";
export type SourceScopeField = "owners" | "authors" | "reviewers" | "pull_request_authors";
export function newGitHubIssuesSource(id: string): SourceConnector {
  return {id, label:"GitHub Issues", type:"github_issues", account:"", owners:[], authors:[], reviewers:[], has_token:false,
    issue_title_prefix: DEFAULT_ISSUE_TITLE_PREFIX, release_issue_title_prefix: DEFAULT_RELEASE_ISSUE_TITLE_PREFIX,
    review_all_open_pull_requests:false, pull_request_authors:[]};
}
export function newAzureDevOpsSource(id: string): SourceConnector {
  return {...newGitHubIssuesSource(id), label:"Azure DevOps", type:"azure_devops",
    azure_devops:{organization:"",repositories:[],boards:[]}};
}

export function sourceSupportsTrigger(source: SourceConnector, trigger: Trigger): boolean {
  return source.type === "github_issues" || (source.type === "azure_devops" &&
    (trigger === "pr_review" || (trigger === "new_issue" && !!source.azure_devops?.boards?.length)));
}

export function sameSourceCredential(a: SourceConnector, b: SourceConnector): boolean {
  return a.id === b.id && a.type === b.type && a.account.trim().toLowerCase() === b.account.trim().toLowerCase()
    && (a.type !== "azure_devops" || a.azure_devops?.organization.trim().toLowerCase() === b.azure_devops?.organization.trim().toLowerCase());
}

function validUuid(value: string): boolean {
  return /^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$/i.test(value.trim()) && value.trim() !== "00000000-0000-0000-0000-000000000000";
}

export function azureScopeKey(scope: AzureRepositoryScope): string {
  return scope.project_id.trim().toLowerCase() + "/" + scope.repository_id.trim().toLowerCase();
}

export function normalizeAzureSource(source: SourceConnector): SourceConnector {
  if (source.type !== "azure_devops" || !source.azure_devops) return source;
  const normalize = (scopes: AzureRepositoryScope[]) => [...new Map(scopes.map(scope => [azureScopeKey(scope), {
    project_id: scope.project_id.trim().toLowerCase(), repository_id: scope.repository_id.trim().toLowerCase()
  }])).values()];
  return {...source, azure_devops:{organization:source.azure_devops.organization.trim().toLowerCase(),
    repositories:normalize(source.azure_devops.repositories), boards:normalize(source.azure_devops.boards ?? [])}};
}

export function sourceReady(source: SourceConnector): boolean {
  return source.has_token && (source.type === "azure_devops" ? validateSourceConnectors([source]).length === 0 : source.owners.length > 0);
}

export function cleanSourceConnectors(items: SourceConnector[]): SourceConnector[] {
  return structuredClone(items).map(source => {
    delete source.token;
    if (source.pull_request_authors === undefined) source.pull_request_authors = [];
    if (source.review_all_open_pull_requests === undefined) source.review_all_open_pull_requests = false;
    return source;
  });
}
export function parseSourceScope(value: string): string[] {
  return value.split(",").map(item => item.trim()).filter(Boolean);
}
export function normalizePullRequestAuthors(values: readonly string[]): string[] {
  return [...new Set(values.map(value => value.trim().toLowerCase()).filter(Boolean))];
}
export function isInvalidSourceTitlePrefix(value: unknown): boolean {
  return value !== undefined && (typeof value !== "string" || !value.trim());
}
export function validateSourceConnectors(items: SourceConnector[]): string[] {
  const errors: string[] = [], ids = new Set<string>();
  for (const source of items) {
    if ((!/^[A-Za-z0-9_.-]{1,128}$/.test(source.id) || source.id === "." || source.id === "..") || ids.has(source.id)) errors.push("Source connector IDs must be valid and unique.");
    ids.add(source.id);
    if (source.type === "azure_devops") {
      const config = source.azure_devops;
      if (!config || !/^[a-z0-9](?:[a-z0-9-]{0,48}[a-z0-9])?$/i.test(config.organization.trim())) errors.push("Enter a valid Azure DevOps organization.");
      if (!validUuid(source.account)) errors.push("Enter a valid Azure DevOps user ID.");
      if (!config?.repositories.length || config.repositories.some(scope => !validUuid(scope.project_id) || !validUuid(scope.repository_id))) errors.push("Enter valid Azure project and repository IDs.");
      const projects = new Map<string,string>();
      for (const board of config?.boards ?? []) {
        const key = azureScopeKey(board), project = board.project_id.trim().toLowerCase();
        if (!config?.repositories.some(scope => azureScopeKey(scope) === key) || (projects.has(project) && projects.get(project) !== key)) errors.push("Choose one configured Boards repository per project.");
        projects.set(project,key);
      }
      if (!source.label.trim()) errors.push("Source connector name is required.");
      if (source.owners.length || source.authors.length || source.reviewers.length || source.pull_request_authors?.length || source.review_all_open_pull_requests) errors.push("GitHub scope fields are unavailable for Azure DevOps.");
      if (isInvalidSourceTitlePrefix(source.issue_title_prefix)) errors.push("Issue title prefix cannot be empty.");
      if (!source.has_token && !source.token?.trim()) errors.push("Source connector token is required.");
      continue;
    }
    if (source.type !== "github_issues") errors.push("Unsupported source connector type.");
    if (source.review_all_open_pull_requests !== undefined && typeof source.review_all_open_pull_requests !== "boolean") errors.push("PR review scope must be a boolean.");
    if (!source.label.trim()) errors.push("Source connector name is required.");
    if (!/^[a-zA-Z0-9_.\[\]-]{1,100}$/.test(source.account)) errors.push("Enter a valid GitHub account.");
    if (isInvalidSourceTitlePrefix(source.issue_title_prefix)) errors.push("Issue title prefix cannot be empty.");
    if (isInvalidSourceTitlePrefix(source.release_issue_title_prefix)) errors.push("Release issue title prefix cannot be empty.");
    for (const field of ["owners", "authors", "reviewers"] as const) {
      const values = source[field];
      if (!Array.isArray(values) || values.some(value => typeof value !== "string" || !/^[a-zA-Z0-9_.\[\]-]{1,100}$/.test(value))) errors.push(`${field} must contain valid GitHub logins.`);
    }
    const prAuthors = source.pull_request_authors;
    if (prAuthors !== undefined && (!Array.isArray(prAuthors) || prAuthors.some(
      value => typeof value !== "string" || !/^[a-zA-Z0-9_.\[\]-]{1,100}$/.test(value)
    ))) errors.push("pull_request_authors must contain valid GitHub logins.");
    if (!source.has_token && !source.token?.trim()) errors.push("Source connector token is required.");
  }
  return errors;
}

export function sourceLabel(source: SourceConnector, sources: SourceConnector[]): string {
  const label = source.type === "azure_devops" ? `${source.label || "Azure DevOps"} (${source.azure_devops?.organization} · ${source.account})` : `${source.label || source.account} (@${source.account})`;
  return label + (sources.some(other => other.id !== source.id && other.label === source.label && other.account === source.account) ? ` (${source.id})` : "");
}


export function repositoryLabel(run: Pick<Run, "repository" | "azure_devops">): string {
  return run.azure_devops
    ? `${run.azure_devops.organization}/${run.azure_devops.project_name}/${run.azure_devops.repository_name}`
    : run.repository;
}
