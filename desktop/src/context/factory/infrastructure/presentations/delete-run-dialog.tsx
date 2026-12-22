import { useLayoutEffect, useRef } from "react";
import { repositoryLabel } from "../../domain/source-connectors";
import type { Run } from "../../domain/types";

export function DeleteRunDialog({ run, busy, onCancel, onConfirm }: {
  run: Pick<Run, "id" | "title" | "repository" | "number" | "attempt" | "azure_devops">;
  busy: boolean;
  onCancel: () => void;
  onConfirm: () => void;
}) {
  const cancel = useRef<HTMLButtonElement>(null);
  useLayoutEffect(() => {
    const opener = document.activeElement as HTMLElement | null;
    cancel.current?.focus();
    return () => { if (opener?.isConnected && !(opener instanceof HTMLButtonElement && opener.disabled)) opener.focus(); };
  }, []);
  return <div className="dialog-backdrop" onKeyDown={event => {
    if (event.key === "Escape" && !busy) { event.preventDefault(); onCancel(); }
    if (event.key === "Tab") {
      const buttons = Array.from(event.currentTarget.querySelectorAll<HTMLButtonElement>("button:not(:disabled)"));
      const first = buttons[0], last = buttons.at(-1);
      if (!first || !last) { event.preventDefault(); return; }
      if (event.shiftKey && document.activeElement === first) { event.preventDefault(); last.focus(); }
      else if (!event.shiftKey && document.activeElement === last) { event.preventDefault(); first.focus(); }
    }
  }}>
    <section role="alertdialog" aria-modal="true" aria-labelledby="delete-run-heading"
      aria-describedby="delete-run-description" className="confirm-dialog">
      <h2 id="delete-run-heading">Delete run?</h2>
      <p>{run.title}</p>
      <p>{run.azure_devops && "Azure DevOps · "}{repositoryLabel(run)} #{run.number} · Attempt {run.attempt}</p>
      <code>{run.id}</code>
      <p id="delete-run-description">This permanently deletes this run and its local logs, results, artifacts, memory and remaining workspace. This cannot be undone. {run.azure_devops
        ? "Azure DevOps resources, other runs and shared import archives are kept. Factory retains the record of consumed work, so it will not run automatically again. Retry before deleting the last recoverable attempt."
        : "GitHub resources, other runs and shared import archives are kept. If no other attempts remain, eligible work can run again on the next sync."}</p>
      <div className="dialog-actions">
        <button ref={cancel} className="button button-secondary" disabled={busy} onClick={onCancel}>Cancel</button>
        <button className="button button-danger" disabled={busy} onClick={onConfirm}>{busy ? "Deleting…" : "Delete run"}</button>
      </div>
    </section>
  </div>;
}
