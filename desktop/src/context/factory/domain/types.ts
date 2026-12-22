export type Trigger = "new_issue" | "pr_approved" | "pr_review" | "release";
export const USAGE_AGENTS = ["codex", "opencode", "antigravity"] as const;
export type UsageAgent = (typeof USAGE_AGENTS)[number];
export type Agent = UsageAgent;
export const AGENT_NAMES: Record<Agent, string> = { codex: "Codex", opencode: "OpenCode", antigravity: "Antigravity" };
export interface AgentAccount {
  id: string;
  agent: "codex";
  label: string;
  email: string | null;
  status: "pending" | "ready" | "failed";
  error: string | null;
}
export interface CodexLogin {
  account: AgentAccount;
  auth_url: string;
}
export interface AgentModel {
  id: string;
  name: string;
  efforts: string[];
}
export interface AgentConfig {
  agent: Agent;
  model: string;
  effort: string;
}
export interface FlowNode extends AgentConfig {
  id: string;
  name: string;
  token_overrides?: Record<string, AgentConfig>;
  access: "read" | "write";
  prompt: string;
  result_schema: unknown;
  depends_on: string[];
  position: { x: number; y: number };
}
export interface Flow {
  id: Trigger;
  name: string;
  enabled: boolean;
  // Wire name retained; keys are stable SourceConnector IDs.
  profile_activation?: Record<string, boolean>;
  max_parallel?: number;
  nodes: FlowNode[];
}
export interface AzureRepositoryScope {
  project_id: string;
  repository_id: string;
}
export interface AzureDevOpsConfig {
  organization: string;
  repositories: AzureRepositoryScope[];
  boards?: AzureRepositoryScope[];
}
export interface AzureSourceIdentity extends AzureRepositoryScope {
  organization: string;
  project_name: string;
  repository_name: string;
  actor_id: string;
}
export interface SourceConnector {
  type: "github_issues" | "azure_devops";
  azure_devops?: AzureDevOpsConfig;
  id: string;
  label: string;
  account: string;
  token?: string;
  has_token: boolean;
  owners: string[];
  authors: string[];
  reviewers: string[];
  issue_title_prefix?: string;
  release_issue_title_prefix?: string;
  review_all_open_pull_requests?: boolean;
  pull_request_authors?: string[];
}
export interface Project {
  id: string;
  repository: string;
  source_path: string;
}
export const DEFAULT_ISSUE_TITLE_PREFIX = "[AI]";
export const DEFAULT_RELEASE_ISSUE_TITLE_PREFIX = "[RELEASE]";
export interface Settings {
  notification_connectors?: NotificationConnector[];
  source_connectors: SourceConnector[];
  // Keys are SourceConnector IDs; removed sources remain inactive.
  codex_bindings?: Record<string, string>;
  projects: Project[];
  commands: { codex: string; opencode: string; antigravity?: string; git: string };
  issue_node_comments_enabled?: boolean;
  codex_yolo?: boolean;
  poll_interval_seconds: number;
  max_concurrent: number;
  trigger_max_concurrent?: Partial<Record<Trigger, number>>;
  start_at_login: boolean;
  flows: Flow[];
}
export interface FactoryEvent {
  kind: string;
  run_id?: string;
  node_id?: string;
  timestamp: string;
}
export const TRIGGERS: Record<
  Trigger,
  { label: string; short: string; description: string }
> = {
  new_issue: {
    label: "New task",
    short: "Prefixed issue",
    description:
      "Open GitHub issues from allowed authors and Azure Boards Work Items from the configured creator, whose titles start with the New issue prefix for their source.",
  },
  pr_approved: {
    label: "PR approved",
    short: "PR approved",
    description:
      "Current head approvals or OK comments merge the PR, then bump its version based on the diff.",
  },
  pr_review: {
    label: "Review requested",
    short: "PR review",
    description: "Review requests sent to your configured reviewers.",
  },
  release: {
    label: "Release",
    short: "Release",
    description: "Open issues whose trimmed title starts with the Release prefix configured for their GitHub source. Letter case matters. Created by allowed authors. Disabled by default.",
  },
};
export interface Run {
  azure_devops?: AzureSourceIdentity | null;
  origin_token_profile_id?: string | null;
  id: string;
  event_id: string;
  trigger_id: Trigger;
  repository: string;
  number: number;
  title: string;
  actor: string;
  url: string;
  status: string;
  current_step: string | null;
  created_at: string;
  started_at: string | null;
  finished_at: string | null;
  error: string | null;
  attempt: number;
  workspace: string | null;
}
export interface NodeRun {
  id: string;
  name: string;
  agent: Agent;
  status: string;
  started_at: string | null;
  finished_at: string | null;
  error: string | null;
  result: unknown;
  session_id: string | null;
}
export interface RunDetail {
  azure_review_snapshot?: {head_sha:string; base_sha:string; source_repository:string; source_ref:string; target_repository:string; target_ref:string} | null;
  azure_published_pr?: {number:number;url:string;head_sha:string;linked:boolean} | null;
  run: Run;
  event: unknown;
  flow: Flow;
  nodes: NodeRun[];
  issue_work?: {
    parent_closed: boolean;
    repositories: {
      repository: string;
      sub_issues: number[];
      pull_request: number | null;
      status: "selected" | "pending" | "published" | "no_changes";
    }[];
  };
}
export interface CapacityUsage { active: number; limit: number }
export interface ExecutionCapacity {
  global: CapacityUsage;
  by_trigger: Record<Trigger, CapacityUsage>;
}
export interface Snapshot {
  capacity: ExecutionCapacity;
  runs: Run[];
  deletions: RunDeletion[];
  metrics: {
    total: number;
    queued: number;
    running: number;
    succeeded: number;
    failed: number;
    cancelled: number;
    interrupted: number;
  };
  service: {
    running: boolean;
    polling: boolean;
    last_poll_at: string | null;
    last_error: string | null;
    app_data_dir: string;
  };
}
export interface LogChunk {
  text: string;
  offset: number;
  next_offset: number;
  eof: boolean;
}

export interface RunDeletion {
  run_id: string;
  repository: string;
  number: number;
  title: string;
  attempt: number;
  state: "pending" | "failed";
  last_error: string | null;
}
export type RunView =
  | { state: "available"; detail: RunDetail }
  | { state: "deleting"; deletion: RunDeletion }
  | { state: "missing" };
export type DeleteRunOutcome =
  | { state: "deleted"; run_id: string }
  | { state: "pending"; deletion: RunDeletion };

export interface ImportReport {
  runs_imported: number;
  settings_imported: boolean;
  archive_path: string;
  warnings: string[];
}

export type UsageStatus = "available" | "no_accounts" | "pending" | "failed" | "unauthenticated" | "unavailable" | "error" | "preview";
export type UsageMetricKind = "remaining" | "used" | "reported" | "limit";
export type UsageMetricDerivation = "codex_used_percent_complement";
export type UsageCode = "not_connected" | "sign_in_pending" | "sign_in_failed" | "unsupported" | "no_quota_data" | "cli_missing" | "timed_out" | "protocol" | "query_failed" | "home_unavailable" | "stopping" | "desktop_required";
export interface UsageMetric {
  id: string;
  label: string;
  kind: UsageMetricKind;
  derivation: UsageMetricDerivation | null;
  value: number;
  unit: string;
  period: string | null;
  resets_at: string | null;
  limit_reached: boolean | null;
}
export interface UsageObservation {
  status: UsageStatus;
  metrics: UsageMetric[];
  code: UsageCode | null;
}
export interface UsageEntry {
  id: string;
  label: string;
  email: string | null;
  account_status: string | null;
  observation: UsageObservation;
  checked_at: string;
}
export interface AgentUsage {
  agent: UsageAgent;
  status: UsageStatus;
  entries: UsageEntry[];
  checked_at: string;
  code: UsageCode | null;
}
export type NotificationEvent = "run_started" | "run_succeeded" | "run_failed" | "run_blocked";
export interface NotificationConnector {
  id: string;
  label: string;
  enabled: boolean;
  events: NotificationEvent[];
  type: string;
  config: Record<string, unknown>;
}
export interface GitHubNotificationFilters {
  triggers: Trigger[];
  token_profile_ids: string[];
}
export type TelegramNotificationConnector = NotificationConnector & {
  type: "telegram";
  config: GitHubNotificationFilters & { chat_id: string; has_token: boolean; bot_token?: string };
};
export type GoogleChatNotificationConnector = NotificationConnector & {
  type: "google_chat";
  config: GitHubNotificationFilters & { has_webhook_url: boolean; webhook_url?: string };
};
