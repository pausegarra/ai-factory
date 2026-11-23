# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

## Users

AI Factory serves engineering leads who coordinate issue, review, and release work across GitHub repositories and accounts. They configure or oversee automations, check whether work reached its intended outcome, and intervene when a run needs attention.

## Product Purpose

AI Factory turns eligible GitHub events into repeatable workflows run by local CLI agents. Success means an engineering lead can verify what ran, under which account, what changed, and how to recover if the run failed or stopped. When priorities compete, favor verifiable outcomes and clear recovery paths.

## Positioning

AI Factory links account-scoped GitHub discovery to editable workflows executed on the operator’s machine. A run connects the source event, workflow snapshot, step results, logs, and relevant GitHub evidence in one history. A parent issue can coordinate work in multiple repositories through linked subissues, with a separate pull request for each changed repository.

## Operating Context

- The production interface uses web technologies inside a Tauri desktop app. The Rust engine runs locally. The browser preview is for frontend development. The repository documents desktop builds for macOS, Windows, and Ubuntu.
- Operators configure GitHub source profiles, eligible owners and users, and agent accounts. Codex uses managed account assignments. OpenCode uses its configured CLI account.
- Operators edit and activate workflows, then monitor queued and active work in Overview and Runs. Run details expose step status, structured results, and session logs. Operators can cancel or retry from the app. The app sends system notifications and supports filtered delivery to Telegram and Google Chat.

## Capabilities and Constraints

- The four trigger types are new issue, PR approved, review requested, and release. Eligibility and activation depend on the trigger and GitHub profile. Issue and release title prefixes are configurable per source.
- Workflows are editable dependency graphs. Each step can specify its agent, model, reasoning effort, access, prompt, and result schema. Global and per-trigger concurrency limits control run admission.
- Runs preserve the workflow used for the original attempt. Session logs, structured results, and declared artifacts persist outside temporary repository workspaces. Retries create new attempts and preserve history.
- GitHub profiles scope discovery and GitHub operations. The OS credential store holds GitHub tokens and notification secrets. Settings reports credential presence while stored values stay in the credential store.

## Brand Commitments

The product name is AI Factory. The desktop interface uses English and a dark theme. The existing app icon appears in the shell and desktop bundle.

## Evidence on Hand

- Product setup, trigger rules, recovery behavior, and local data handling are documented in `README.md`.
- Workflow activation and frontend preview instructions are documented in `desktop/README.md`. The desktop shell and bundle are configured in `src-tauri/tauri.conf.json`.
- The shell’s app icon is at `desktop/src/assets/generated/app-icon.png`. Desktop bundle icons live in `src-tauri/icons/`.

## Product Principles

1. Keep the source event, GitHub account, workflow, and step outcome traceable from the run.
2. Make intervention clear. Surface work that needs attention, show the reason, and expose the recovery actions available for its current state.
3. Make scope visible before automation runs. Show which profiles and triggers are eligible, which agent account will execute, and where limits apply.
4. Preserve execution evidence. Keep the original attempt available when operators change a workflow or retry a run.
