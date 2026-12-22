import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { DEFAULT_ISSUE_TITLE_PREFIX, DEFAULT_RELEASE_ISSUE_TITLE_PREFIX, type SourceConnector } from "../../domain/types";
import { azureScopeKey, normalizeAzureSource, isInvalidSourceTitlePrefix, parseSourceScope, validateSourceConnectors, type SourceScopeField } from "../../domain/source-connectors";
import { Field, Notice } from "./ui";

type SourceConnectorDialogProps = {
  id: string;
  connector: SourceConnector;
  mode: "new" | "existing";
  attempted: boolean;
  busy: boolean;
  onChange: (patch: Partial<SourceConnector>) => void;
  onApply: () => void;
  onCancel: () => void;
  onRemove?: () => void;
  returnFocus: () => HTMLElement | null;
};

function focusable(node: HTMLElement | null): HTMLElement[] {
  return Array.from(node?.querySelectorAll<HTMLElement>("button, input, select, textarea, a[href], [tabindex]") ?? [])
    .filter(control => !control.matches(":disabled, [hidden], [type=hidden]") && control.tabIndex >= 0 && !control.closest("[hidden], [inert]"));
}

export function SourceConnectorDialog({id, connector: c, mode, attempted, busy, onChange, onApply, onCancel, onRemove, returnFocus}: SourceConnectorDialogProps) {
  const dialog = useRef<HTMLElement>(null);
  const close = useRef<HTMLButtonElement>(null);
  const restore = useRef(returnFocus);
  restore.current = returnFocus;
  useLayoutEffect(() => {
    const node = dialog.current;
    const invalid = node?.querySelector<HTMLElement>('[aria-invalid="true"]');
    const target = invalid && (focusable(node).includes(invalid) ? invalid : focusable(invalid)[0]);
    (target || close.current)?.focus();
    const contain = (event: FocusEvent) => {
      if (node?.isConnected && event.target instanceof Node && !node.contains(event.target)) close.current?.focus();
    };
    document.addEventListener("focusin", contain);
    return () => {
      document.removeEventListener("focusin", contain);
      queueMicrotask(() => {
        if (node?.isConnected) return;
        // A replacement dialog may already own focus (for example, validation
        // immediately after Apply). Its initial error focus must take precedence.
        if (document.activeElement?.closest('[role="dialog"], [role="alertdialog"]')) return;
        const opener = restore.current();
        const target = opener?.isConnected && !opener.matches(":disabled") && !opener.closest("[inert]")
          ? opener : document.querySelector<HTMLElement>("main:not([inert])");
        target?.focus();
      });
    };
  }, []);
  const errors = attempted ? validateSourceConnectors([c]) : [];
  return createPortal(<div className="dialog-backdrop notification-connector-backdrop" onKeyDown={event => {
    if (event.key === "Escape") { event.preventDefault(); event.stopPropagation(); if (!busy) onCancel(); return; }
    if (event.key !== "Tab") return;
    const controls = focusable(dialog.current), first = controls[0], last = controls.at(-1);
    if (!first || !last) { event.preventDefault(); return; }
    if (event.shiftKey && document.activeElement === first) { event.preventDefault(); last.focus(); }
    else if (!event.shiftKey && document.activeElement === last) { event.preventDefault(); first.focus(); }
  }}>
    <section ref={dialog} id={id} role="dialog" aria-modal="true" aria-labelledby={`${id}-title`} aria-describedby={`${id}-description`}
      className="confirm-dialog notification-connector-dialog">
      <div className="connector-picker-heading">
        <h2 id={`${id}-title`}>{mode === "new" ? "Configure new connector" : "Edit connector"}</h2>
        <button ref={close} type="button" className="button button-secondary" disabled={busy} aria-label="Close connector editor" onClick={onCancel}>Close</button>
      </div>
      <p id={`${id}-description`}>Changes apply to this page. Use Save changes to save your settings.</p>
      {errors.length > 0 && <Notice>{errors.join(" ")}</Notice>}
      <fieldset className="notifications-connector-content" disabled={busy}>
        <div className="form-grid">
          <Field label="Connector type"><select value={c.type} disabled><option value="github_issues">GitHub Issues</option><option value="azure_devops">Azure DevOps</option></select></Field>
          <Field label="Name"><input value={c.label} aria-invalid={attempted && !c.label.trim()} onChange={e => onChange({label:e.target.value})} /></Field>
          {c.type === "azure_devops" ? <AzureFields source={c} onChange={onChange} /> : <div className="source-account-fields">
            <Field label="GitHub account"><input value={c.account} autoCapitalize="none" spellCheck={false} aria-invalid={attempted && !c.account.trim()} onChange={e => onChange({account:e.target.value, has_token:false})} /></Field>
            <label className="checkbox-label source-review-scope">
              <input type="checkbox" checked={c.review_all_open_pull_requests ?? false}
                aria-describedby={`${id}-review-scope-hint`}
                onChange={e => onChange({review_all_open_pull_requests:e.target.checked})} />
              <span>Review all open PRs in configured owners</span>
            </label>
            <small className="footnote" id={`${id}-review-scope-hint`}>
              When off, only PRs with a review requested from this account are discovered. Applies only to PR review.
            </small>
            {c.review_all_open_pull_requests && <SourceScopeInput
              field="pull_request_authors" label="Allowed PR authors" source={c} onChange={onChange}
              hint="Separate GitHub logins with commas. Empty includes all authors in configured owners. Applies only when reviewing all open PRs."
            />}
          </div>}
          <Field label={c.type === "azure_devops" ? "PAT" : "API token"} hint="Leave blank to keep a configured token."><input type="password" autoComplete="new-password" spellCheck={false} value={c.token ?? ""} aria-invalid={attempted && !c.has_token && !c.token?.trim()} onChange={e => onChange({token:e.target.value})} /></Field>
        </div>
        <p>{c.has_token ? "Token configured" : "Token not configured"}</p>
        {c.type === "github_issues" && <><div className="form-grid">
          {([ ["owners", "GitHub owners"], ["authors", "Allowed authors"], ["reviewers", "Allowed reviewers"] ] as const).map(([field,label]) => <SourceScopeInput key={field} field={field} label={label} source={c} onChange={onChange} />)}
        </div>
        <div className="form-grid">
          {([
            ["issue_title_prefix", "New issue title prefix", DEFAULT_ISSUE_TITLE_PREFIX, "New task"],
            ["release_issue_title_prefix", "Release issue title prefix", DEFAULT_RELEASE_ISSUE_TITLE_PREFIX, "Release"],
          ] as const).map(([field, label, fallback, workflow]) => {
            const value = c[field] === undefined ? fallback : c[field];
            return <Field key={field} label={label}
              hint={`For ${workflow} on this source. Titles must start with this exact text after trimming outer whitespace. Letter case matters.`}>
              <input type="text" required className="code-input" spellCheck={false} autoCapitalize="none"
                value={typeof value === "string" ? value : ""}
                aria-invalid={attempted && isInvalidSourceTitlePrefix(value)}
                onChange={e => onChange({[field]: e.target.value})} />
            </Field>;
          })}
        </div></>}
      </fieldset>
      <div className="notifications-connector-actions" role="group" aria-label="Connector actions">
        {onRemove && <button type="button" className="button button-secondary" disabled={busy} onClick={onRemove} aria-label={`Remove connector ${c.label || "Connector"}`}>Remove connector</button>}
        <button type="button" className="button button-secondary" disabled={busy} onClick={onCancel}>Cancel</button>
        <button type="button" className="button button-primary" disabled={busy} onClick={onApply}>Apply changes</button>
      </div>
    </section>
  </div>, document.body);
}

function SourceScopeInput({field, label, source, onChange, hint = "Separate GitHub logins with commas."}: {
  field:SourceScopeField; label:string; source:SourceConnector;
  onChange:(patch:Partial<SourceConnector>)=>void; hint?:string;
}) {
  const values = source[field] ?? [];
  const [text, setText] = useState(() => values.join(", "));
  useEffect(() => {
    if (JSON.stringify(parseSourceScope(text)) !== JSON.stringify(values)) setText(values.join(", "));
  }, [source[field]]);
  return <Field label={label} hint={hint}><input value={text} autoCapitalize="none" spellCheck={false} onChange={e => {setText(e.target.value); onChange({[field]:parseSourceScope(e.target.value)});}} /></Field>;
}

function AzureFields({source, onChange}: {source:SourceConnector; onChange:(patch:Partial<SourceConnector>)=>void}) {
  const config = source.azure_devops ?? {organization:"",repositories:[],boards:[]};
  const boards = config.boards ?? [];
  const canonical = normalizeAzureSource(source).azure_devops ?? config;
  const canonicalBoards = canonical.boards ?? [];
  const updateRepositories = (repositories: typeof config.repositories) => onChange({azure_devops:{...config,repositories,
    boards:boards.filter(board => repositories.some(scope => azureScopeKey(scope) === azureScopeKey(board)))}});
  return <div className="source-account-fields">
    <Field label="Organization"><input value={config.organization} onChange={e => onChange({azure_devops:{...config,organization:e.target.value},has_token:false})} /></Field>
    <Field label="User ID"><input value={source.account} onChange={e => onChange({account:e.target.value,has_token:false})} /></Field>
    {config.repositories.map((scope,index) => <div key={index} className="form-grid">
      <Field label="Project ID"><input value={scope.project_id} onChange={e => updateRepositories(config.repositories.map((item,i) => i === index ? {...item,project_id:e.target.value} : item))} /></Field>
      <Field label="Repository ID"><input value={scope.repository_id} onChange={e => updateRepositories(config.repositories.map((item,i) => i === index ? {...item,repository_id:e.target.value} : item))} /></Field>
      <button type="button" className="button button-secondary" onClick={() => updateRepositories(config.repositories.filter((_,i) => i !== index))}>Remove repository</button>
    </div>)}
    <button type="button" className="button button-secondary" onClick={() => updateRepositories([...config.repositories,{project_id:"",repository_id:""}])}>Add repository</button>
    {[...new Set(canonical.repositories.map(scope => scope.project_id).filter(Boolean))].map(project => <Field key={project} label="Boards target repository" hint={project}>
      <select value={canonicalBoards.find(board => board.project_id === project)?.repository_id ?? ""} onChange={e => onChange({azure_devops:{...config,boards:[...canonicalBoards.filter(board => board.project_id !== project),...canonical.repositories.filter(scope => scope.project_id === project && scope.repository_id === e.target.value)]}})}>
        <option value="">None (PR reviews only)</option>
        {canonical.repositories.filter(scope => scope.project_id === project && scope.repository_id).map(scope => <option key={scope.repository_id} value={scope.repository_id}>{scope.repository_id}</option>)}
      </select>
    </Field>)}
    {boards.length > 0 && <Field label="New issue title prefix"><input value={source.issue_title_prefix ?? DEFAULT_ISSUE_TITLE_PREFIX} onChange={e => onChange({issue_title_prefix:e.target.value})} /></Field>}
  </div>;
}
