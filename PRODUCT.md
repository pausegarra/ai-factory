# Product

<!-- impeccable:product-schema 1 -->

## Platform

desktop

## Users

AI Factory serves engineering leads who coordinate issue, review, and release work across GitHub and Azure DevOps accounts. They configure or oversee automations, check whether work reached its intended outcome, and intervene when a run needs attention.

## Product Purpose

AI Factory turns eligible GitHub and Azure DevOps events into repeatable workflows run by local CLI agents. Success means an engineering lead can verify what ran, under which account, what changed, and how to recover if the run failed or stopped. When priorities compete, favor verifiable outcomes and clear recovery paths.

## Positioning

AI Factory links account-scoped discovery to editable workflows executed on the operator’s machine. A run connects the source event, workflow snapshot, step results, logs, and relevant source evidence in one history. A parent issue can coordinate work in multiple repositories through linked subissues, with a separate pull request for each changed repository.

## Operating Context

- GPUI renders the native desktop interface. The engine runs locally in the same Rust process.
- Operators configure GitHub source profiles, eligible owners and users, and agent accounts. Codex uses managed account assignments. OpenCode uses its configured CLI account.
- Operators edit and activate workflows, then monitor queued and active work in Overview and Runs. Run details expose step status, structured results, and session logs. Operators can cancel or retry from the app. The app sends system notifications and supports filtered delivery to Telegram and Google Chat.

## Capabilities and Constraints

- The four trigger types are new issue, PR approved, review requested, and release. Eligibility and activation depend on the trigger and source profile. Azure DevOps supports review requests and new tasks from mapped Azure Boards projects. Issue and release title prefixes are configurable per source.
- Workflows are editable dependency graphs. Each step can specify its agent, model, reasoning effort, access, prompt, and result schema. Global and per-trigger concurrency limits control run admission.
- Runs preserve the workflow used for the original attempt. Session logs, structured results, and declared artifacts persist outside temporary repository workspaces. Retries create new attempts and preserve history.
- GitHub profiles scope discovery and GitHub operations. The OS credential store holds GitHub tokens, Azure DevOps PATs and notification secrets. Settings reports credential presence while stored values stay in the credential store.

## Brand Commitments

The product name is AI Factory. The desktop interface uses English and a dark theme. The existing app icon appears in the shell and desktop bundle.

## Evidence on Hand

- Product setup, trigger rules, recovery behavior, and local data handling are documented in `README.md`.
- See README for workflow activation, builds and the native visual checks. Desktop resources live in `crates/factory-desktop/assets/`.

## Product Principles

1. Keep the source event, source account, workflow, and step outcome traceable from the run.
2. Make intervention clear. Surface work that needs attention, show the reason, and expose the recovery actions available for its current state.
3. Make scope visible before automation runs. Show which profiles and triggers are eligible, which agent account will execute, and where limits apply.
4. Preserve execution evidence. Keep the original attempt available when operators change a workflow or retry a run.
