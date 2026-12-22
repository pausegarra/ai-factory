import { sourceReady, sourceSupportsTrigger } from "../../domain/source-connectors";
import {
  ArrowRight,
  ArrowUpRight,
  CheckCircle,
  Clock,
  GitBranch,
  Lightning,
  Play,
  Plus,
  Queue,
  Robot,
  Terminal,
  Tray,
  WarningCircle,
} from "@phosphor-icons/react";
import type { Settings, Snapshot } from "../../domain/types";
import { DEFAULT_ISSUE_TITLE_PREFIX, TRIGGERS } from "../../domain/types";
import { countNeedsAttention } from "../../application/services/needs-attention";
import { RunTable } from "./runs";
import { date, Empty } from "./ui";
export function OverviewPage({
  snapshot,
  settings,
  onPage,
  onRun,
}: {
  snapshot: Snapshot;
  settings: Settings;
  onPage: (page: string) => void;
  onRun: (id: string) => void;
}) {
  const readySources = settings.source_connectors.filter(sourceReady);
  const configured = readySources.length > 0;
  const issueSources = readySources.filter(source => sourceSupportsTrigger(source,"new_issue"));
  const prefixes = new Set(issueSources.map((source) => source.issue_title_prefix ?? DEFAULT_ISSUE_TITLE_PREFIX));
  const issuePrefix = prefixes.size === 1 ? [...prefixes][0] : undefined;
  const { metrics } = snapshot;
  const active = snapshot.runs.filter((r) =>
    ["running", "queued"].includes(r.status),
  );
  const recent = snapshot.runs.slice(0, 5);
  const capacity = snapshot.capacity;
  const limit = capacity.global.limit;
  const used = capacity.global.active;
  return (
    <>
      <div className="page-title">
        <div>
          <span className="eyebrow">YOUR TEAM, IN MOTION</span>
          <h1>
            Factory overview<span className="heading-dot">.</span>
          </h1>
          <p>From the first issue to the final merge, all connected.</p>
        </div>
        <span className="today">
          {new Intl.DateTimeFormat("en-US", {
            day: "numeric",
            month: "long",
            year: "numeric",
          }).format(new Date())}
        </span>
      </div>
      <div className="metrics-grid">
        {[
          {
            label: "Running",
            value: metrics.running,
            icon: <Lightning size={20} />,
            note: "runs executing",
            tone: "orange",
          },
          {
            label: "Queued",
            value: metrics.queued,
            icon: <Queue size={20} />,
            note: "waiting for their turn",
            tone: "",
          },
          {
            label: "Completed",
            value: metrics.succeeded,
            icon: <CheckCircle size={20} />,
            note: "tasks finished",
            tone: "",
          },
          {
            label: "Need attention",
            value: countNeedsAttention(snapshot.runs),
            icon: <WarningCircle size={20} />,
            note: "failed or interrupted",
            tone: "",
          },
        ].map((m) => (
          <section className={`metric ${m.tone}`} key={m.label}>
            <div className="metric-top">
              <span>{m.label}</span>
              {m.icon}
            </div>
            <strong>{m.value.toString().padStart(2, "0")}</strong>
            <span className="metric-note">{m.note}</span>
          </section>
        ))}
      </div>
      {!configured && (
        <section className="setup-banner">
          <div className="setup-symbol">
            <Robot size={32} />
          </div>
          <div>
            <span className="eyebrow">START WITH THE ESSENTIALS</span>
            <h2>Set up your first production line</h2>
            <p>Add a GitHub Issues or Azure DevOps connector in Sources and configure its access and scope.</p>
            <div className="setup-checklist">
              <span
                className={
                  settings.source_connectors.some((t) => t.has_token) ? "done" : ""
                }
              >
                <CheckCircle size={16} />
                Source connector
              </span>
              <span className={configured ? "done" : ""}>
                <CheckCircle size={16} />
                Access and scope
              </span>
            </div>
          </div>
          <button
            className="button button-primary"
            onClick={() => onPage("sources")}
          >
            Set up Factory
            <ArrowRight size={17} />
          </button>
        </section>
      )}
      <div className="overview-grid">
        <section className="panel activity-panel">
          <div className="panel-heading">
            <div className="flex items-center gap-3">
              <span className="status-dot" />
              <h2>
                {active.length ? "On the production line" : "Recent activity"}
              </h2>
            </div>
            <button className="text-button" onClick={() => onPage("runs")}>
              View runs
              <ArrowUpRight size={15} />
            </button>
          </div>
          {recent.length ? (
            <RunTable
              runs={active.length ? active.slice(0, 5) : recent}
              onSelect={onRun}
            />
          ) : (
            <Empty
              icon={<Tray size={32} />}
              title="Ready for the first task"
              description={configured && !issueSources.length ? "Request a PR review from the configured Azure DevOps reviewer." : issueSources.some(source => source.type === "azure_devops") ? "Create a Work Item in a mapped project with the configured title prefix." : issuePrefix
                ? `Open an issue whose title starts with ${issuePrefix} in a connected repository. Your workflow starts automatically.`
                : configured
                  ? "Open an issue in a connected repository and start its title with the prefix configured for that source in Sources. Your workflow starts automatically."
                  : "Set up a source connector to discover work."}
            />
          )}
          <div className="panel-footer">
            <span className="live-label">
              <span />
              Listening for run events
            </span>
            <span>{metrics.total} total tasks</span>
          </div>
        </section>
        <section className="panel capacity-panel" aria-label="Capacity">
          <div className="panel-heading">
            <h2>Capacity</h2>
            <span className="muted">GLOBAL</span>
          </div>
          <div className="capacity-value" aria-label="Global capacity">
            <strong>{used}</strong>
            <span> / {limit}</span>
          </div>
          <div className="capacity-slots">
            {Array.from({ length: Math.min(limit, 16) }, (_, i) => (
              <span key={i} className={i < used ? "used" : ""} />
            ))}
          </div>
          <p>
            {used
              ? `${Math.max(0, limit - used)} slots available for new tasks.`
              : "All execution slots are available."}
          </p>
          <dl className="capacity-by-trigger">
            {([
              ["new_issue", "New issue"],
              ["pr_review", "PR review"],
              ["pr_approved", "PR approved"],
              ["release", "Release"],
            ] as const).map(([trigger, label]) => (
              <div key={trigger}>
                <dt>{label}</dt>
                <dd aria-label={`${label} capacity`}>
                  {capacity.by_trigger[trigger].active} / {capacity.by_trigger[trigger].limit}
                </dd>
              </div>
            ))}
          </dl>
          <div className="capacity-agents">
            <span>
              <span className="agent-mini">C</span>Codex <small>CLI</small>
            </span>
            <span>
              <span className="agent-mini opencode">O</span>OpenCode{" "}
              <small>CLI</small>
            </span>
          </div>
          <button className="text-button" onClick={() => onPage("settings")}>
            Adjust concurrency
            <ArrowRight size={15} />
          </button>
        </section>
      </div>
      <div className="section-label">
        <div>
          <span className="eyebrow">AUTOMATIONS</span>
          <h2>Four entry points. One team.</h2>
        </div>
        <button className="text-button" onClick={() => onPage("flows")}>
          Edit workflows
          <ArrowUpRight size={15} />
        </button>
      </div>
      <div className="flow-summary-grid">
        {settings.flows.map((flow, i) => (
          <button
            className="flow-summary"
            key={flow.id}
            onClick={() => onPage("flows")}
          >
            <div className="flex items-center justify-between">
              <span className="flow-summary-icon">
                <GitBranch size={21} />
              </span>
              <span className={`flow-state ${flow.enabled ? "enabled" : ""}`}>
                <span />
                {flow.enabled ? "Active" : "Paused"}
              </span>
            </div>
            <div className="flow-summary-title">
              <span>0{i + 1}</span>
              <h3>{TRIGGERS[flow.id]?.label || flow.name}</h3>
            </div>
            <p>{TRIGGERS[flow.id]?.description}</p>
            <div className="flow-summary-footer">
              <span>
                {flow.nodes.length} {flow.nodes.length === 1 ? "step" : "steps"}{" "}
                · {new Set(flow.nodes.map((n) => n.agent)).size}{" "}
                {new Set(flow.nodes.map((n) => n.agent)).size === 1
                  ? "agent"
                  : "agents"}
              </span>
              <ArrowRight size={17} />
            </div>
          </button>
        ))}
      </div>
      <div className="overview-footer">
        <span>
          <Clock size={14} />
          Last source check: {date(snapshot.service.last_poll_at)}
        </span>
        <span>AI Factory · Build with intent.</span>
      </div>
    </>
  );
}
