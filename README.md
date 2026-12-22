# AI Factory

Desktop app for local GitHub and Azure DevOps automation through visual workflows and CLI agents. Built with Rust and GPUI. English interface, dark theme. Configure credentials per account in Sources. The desktop app needs neither `gh` nor Python.

## Run locally

Install stable Rust, Git and the CLI for each agent you use. This workspace has been built with Rust 1.100.1. On macOS install Xcode Command Line Tools. The app compiles Metal shaders at runtime. See [.ci/ubuntu-build.Dockerfile](.ci/ubuntu-build.Dockerfile) for Ubuntu build dependencies. Connect Codex in Settings → Agents and authenticate OpenCode and Antigravity through their own CLIs.

```sh
cargo run --locked -p factory-desktop
```

Quit the previous application before upgrading. The app uses the same local data directory, database, account homes and system credential store. On macOS, ⌘W and the red close button hide the window while the engine keeps working. Reopen from the Dock or the status menu. The app remembers the window size, position and display on quit. If the previous display is unavailable, the window opens centered on the primary display. ⌘Q and **Quit AI Factory** stop the engine and wait for cleanup. For a separate debug profile use `AI_FACTORY_DATA_DIR="$(mktemp -d)" cargo run --locked -p factory-desktop`.

Commands can be configured as absolute executable paths when your desktop session has a limited PATH.

To try Antigravity, sign in once by running `agy` in a terminal, then select **Antigravity** on a workflow step. The default executable is `agy`, configurable under **Settings → General → Agents and tools**. Factory uses the CLI's active account and lists the models returned by `agy models`. The integration requires a CLI with session settings and structured streaming output, verified with 1.5.18. Use a test repository for a first run. For direct Release publication, choose Codex or OpenCode.

## Set up your factory

1. Add GitHub Issues profiles in Sources or follow [Azure DevOps Sources](#azure-devops-sources) for Azure Repos and Boards. Each GitHub token must belong to its configured login. Multiple accounts are supported; the issue author or assigned reviewer selects the account for a run.
2. Set GitHub owners, allowed authors and allowed reviewers inside each token profile. A profile searches only its own owners with its own token. Include its GitHub login in allowed authors for issues and approval handling, or allowed reviewers for review requests. Empty owners disable discovery for that profile; an empty reviewer list skips its review request discovery.
3. In Settings → Agents, connect one or more Codex accounts through browser OAuth, assign an account to each source profile, then save. A profile without an assigned Codex account blocks Codex nodes before CLI execution. OpenCode keeps its default CLI account and needs no assignment. Repositories are downloaded automatically from GitHub using the event actor's token. No local clone or folder mapping is required.
4. Edit the four Flows. Add/delete/drag nodes, connect dependencies, select Codex or OpenCode, model, effort, access, prompt and result JSON Schema. Save to apply changes to new runs.
5. Set global concurrency and GitHub polling interval. Agents run without a duration limit and can be cancelled manually. Enable startup at login if required.

Tokens are never returned to the UI after storage. An empty replacement field preserves the existing token; removing its profile removes the stored credential. Tokens need access to the repositories and the corresponding contents, issues and pull request operations. Factory verifies token identity and uses process-local Git credentials without changing global account settings.

Codex OAuth uses the installed CLI's native app-server login flow. Each connected account has a private home under `agent-accounts/codex/<account-id>` in the application data directory. Codex writes and refreshes its own `auth.json`; Factory stores account metadata and profile assignments, and never copies or replaces global Codex or Orca credentials. Each Codex subprocess receives that account's `CODEX_HOME`, file credential storage and no inherited API-key override. The model catalog uses the managed account, and the work process discovers skills with that same account. Base workflow model menus use the first assigned GitHub profile; profile overrides use their own assigned account.

Account assignments are frozen when a run is admitted. Reassigning a profile affects new runs and manual retries; queued and running attempts keep their original account. Accounts referenced by queued or active workers, or by model discovery, cannot be removed until those operations finish. Removing an unused account cancels any pending login, deletes its private home and clears its assignments. An unavailable account blocks its Codex node without falling back to global CLI auth. Connect and assign accounts before enabling Codex workflows after upgrading.

Permission lists are scoped to each profile, not shared across accounts. For example, a personal profile can watch `pausegarra` while a work profile watches `ITACCIONA`; neither token searches the other profile's owners. Search failures remain isolated from unrelated accounts and workflows.

Existing global permission lists migrate when settings are loaded. Owners are copied to existing profiles without guessing which organizations each token can access; review each profile's owners once after upgrading. Authors and reviewers retain only the matching profile's login, preserving the previously effective account permissions. Explicit profile lists, including empty lists, take precedence. New profiles start with empty lists. Saved settings contain only profile scopes; token credentials and workflow activation preferences are preserved.

GitHub tokens and Azure DevOps PATs are stored in macOS Keychain, Windows Credential Manager or Linux Secret Service. SQLite stores account metadata and opaque credential references. There is no plaintext fallback: unlock the system credential store if saving or reading a token fails. Linux needs a running user D-Bus session and an unlocked Secret Service provider (such as GNOME Keyring or KWallet). Each GitHub operation retrieves only its actor's credential; an unavailable profile does not disable the scheduler or unrelated accounts. Native credential reads run outside the async executor. Historical logs are withheld if required secrets cannot be loaded for redaction.

On first launch after upgrading, existing plaintext tokens are written to the native store and read back before settings are replaced. A failed migration keeps the previous settings available for retry. Successful migration scrubs the live SQLite database and truncates its WAL; it cannot erase external backups or filesystem snapshots. Token rotation uses a new verified entry before switching references. Failed cleanup is queued and retried on the next save or launch. Credentials are local to the OS account and do not travel with a copied SQLite file; re-enter tokens on another machine. The engine's `Credentials` port can be supplied by a server secret manager; tests use an injected in-memory store.

## Four triggers

- **New issue:** open issues whose titles start with the source connector's issue title prefix, from allowed authors in configured owners. The default is `[AI]`.
- **PR approved:** only PRs published and verified by an issue workflow. A review must approve the current head SHA. Alternatively, a new conversation comment exactly `OK` after trimming whitespace and ignoring case is accepted when its author is both the PR author and source issue author. A head creates at most one event; consumed comment IDs remain consumed across restarts and head changes.
- **Review requested:** only open PRs targeting their repository's GitHub default branch, with a request directed to a configured reviewer or all eligible open PRs when that Source's broader review scope is enabled. Promotions from the principal branch to other branches are excluded. The target is rechecked before execution and before publishing a new review. An active approval from the Source's own GitHub account skips the PR, even after further pushes; approvals from other accounts do not replace its decision. After that account requests changes, a different head SHA creates a new review run once per repository, PR, account and SHA, without needing another review request. The reviewed head itself does not repeat. Comments and pending reviews do not replace an approval or changes request; dismissed decisions are inactive. Ordinary requests still create another event after an observed withdrawal and fresh request. The PR need not originate from an issue workflow.
- **Release:** open issues whose titles start with the source connector's Release issue title prefix, created by allowed authors in configured owners. The default is `[RELEASE]`. The workflow is disabled by default, including after upgrading existing three-workflow settings. Enabling it can discover issues that were already open. It has the same editable workflow, account activation, run history, capacity and notification filters as the other triggers.

Edit both prefixes in **Sources → Edit connector**. Matching is literal and case sensitive. Factory trims outer whitespace in the title and prefix, accepts a suffix without a separator, and rejects empty prefixes. On upgrade, existing sources inherit their previous General prefixes unless they already have their own values. New sources start with `[AI]` and `[RELEASE]`.

For a change spanning repositories, write the shared goal in a parent issue (for example, in a backlog repository). Link direct subissues in each implementation repository and add the New issue prefix to the parent when the scope is ready. Factory uses the parent as the trigger and prepares one checkout per repository with open subissues. An issue with no subissues follows the single-repository workflow.

The issue's GitHub profile needs access to every selected repository and permission to close the parent issue. Run details show the selected repositories and their PRs. After the workflow passes, Factory publishes one PR per changed repository. Each PR links the parent and closes its own subissues on merge. A publication retry reuses the verified commits and workflow snapshot. Factory closes the parent after all published PRs have merged and its direct subissues are closed. For a repository with no changes, resolve its subissues in GitHub to complete the parent.

The default Release publication node reuses an installed publishing skill available to the agent and may adapt or omit its unnecessary pipeline phases. Configure its distribution target and required credentials through the project's existing procedure. Missing prerequisites block/fail honestly. Only its write-capable `publish_app` node may use the verified profile token through `gh` and a temporary Git credential helper to inspect remote refs, create and push an existing-version tag, create a GitHub Release when required, and trigger/monitor the configured distribution pipeline. Codex receives network access for this node while retaining its filesystem sandbox. These permissions override older default publication prohibitions; other nodes keep their existing restrictions. Tags must never be overwritten or force-pushed, branches must not be pushed, and existing matching tags/runs must be reconciled before publishing. GitHub Actions secrets are checked through metadata and pipeline evidence rather than local environment presence. No new Factory result action is added; publication evidence uses descriptive `distribution_result` and `verification` data. After every Release workflow step succeeds and the writable `publish_app` result confirms `data.distribution_result.published=true`, Factory closes the source issue as completed and records a confirmed receipt. Agents must not close it themselves. Missing publication confirmation blocks completion; failed, blocked, cancelled or analysis-only workflows leave the issue open. Closure rechecks the actor and issue identity, accepts an already closed issue, and reconciles uncertain write responses without repeating the close. If closure cannot be confirmed, the run fails while retaining the successful publication node and its evidence. An explicit retry with the same workflow reuses the prior successful steps and reconciles only issue closure, including when GitHub closed the issue but its confirmation response was lost; publication is not repeated. Original artifacts stay owned by their source run. Existing explicit notification trigger selections are preserved; new connectors and legacy Telegram settings with no trigger field include Release.

Discovery is grouped per token profile and allowed owners: open issues, open authored PRs when local origins exist, and review searches when enabled. Assigned-only review discovery also searches outstanding change requests reviewed by that account, so correction pushes remain discoverable after the original review request disappears. Large owner lists are batched within GitHub search limits; all search and review pages must be read before admitting a scan. Issues already consumed or linked to a published PR are filtered locally before detail requests. Approval discovery intersects open PRs with trusted local origins, so historical closed PRs receive no individual polling requests. Operational origins and receipts remain available for explicit retries after incomplete merge or cleanup. Automatic re-review head receipts survive run deletion, preventing an unchanged SHA from replaying when local history is removed.

Polling caches verified token identity for five minutes and revalidates JSON reads with ETag or Last-Modified when provided. Cache entries are bounded in memory and isolated by credential and API base; token rotation cannot reuse another credential's results. Worker and mutation reads remain uncached. GitHub response headers pace core and search budgets independently: discovery pauses with 50 or fewer core requests left, preserving a reserve for in-flight actions, and resumes at the reported reset. Exhaustion and secondary limits honor reset/Retry-After backoff without sleeping inside requests. Other profiles can continue. The configured poll interval is unchanged.

Each trigger has its own editable DAG and enabled switch. Nodes wait for successful dependencies; blocked or failed nodes prevent descendants from executing. Writers are serialized within each run. Per-flow node parallelism is configurable. The default global limit is **4 concurrent runs**, shared by all triggers. Each trigger can also have its own ceiling from 1 to 64 in Settings > Execution. Trigger limits inherit the global limit until explicitly set. Their sum can exceed the global limit: global 8 with new issue 4, PR review 4 and PR approved 2 is valid, while at most 8 workers can be active in total. An individual ceiling may also exceed the global limit; the global maximum still applies. These ceilings do not reserve slots. Waiting runs stay queued without starting agents or preparing workspaces. A worker occupies its slot through cancellation drain and workspace cleanup until it exits. Reducing a limit does not stop active runs. Per-flow step parallelism and workflow activation are configured separately.

Workflows provides a global switch and a preference for each GitHub profile for the selected trigger. New runs are allowed only when both are enabled. Profiles without a saved preference are allowed by default; the global switch always wins. Save workflow applies the draft; Discard restores saved settings. These controls affect this installation, not GitHub Actions. Activation uses the issue author for new issues and Release, the source issue author for approved PRs, and the requested reviewer for reviews.

Preferences follow the stable profile ID, not its token value, account label or row position. Rotating a token preserves preferences. Removed profiles appear unavailable, with removable preferences; a new profile ID does not inherit an old exclusion. Activation still requires the existing allowlists, credentials, identity and permission checks.

Model menus are loaded from the selected installed CLI. Codex supplies its available models and reasoning efforts; OpenCode 2 supplies enabled provider models and their variants. Refresh reloads the catalog. Changing agent clears model and effort; changing model clears effort. Discovery failures keep saved values visible and allow retry. An empty model keeps the CLI default.

Dependencies are edited only on the canvas: drag a step’s output dot to another step’s input dot. Each connection is one dependency; select an arrow and press Delete to remove it. Parallel dependents display as separate branches. Arrange flow restores a dependency-based layout; manually moved node positions are preserved.

Runs keep immutable flow snapshots. Retrying creates a new attempt using the current flow. Uncertain sessions after an unexpected exit are interrupted and require an explicit retry.

Each execution gets a fresh clone in `workspaces/<run-id>` under the application data directory. Nodes in that execution share its clone; concurrent issues and retry attempts use different directories. PR workflows fetch and verify the expected head SHA. GitHub tokens stay in process-local Git configuration and are not embedded in remote URLs.

After all agent and Git processes stop, Factory removes the clone on success, failure or cancellation. Startup also removes leftovers belonging to known completed/interrupted runs; unrelated directories and queued runs are preserved. Cleanup failures remain visible and are retried at the next launch. Existing legacy local-folder and agent timeout settings are accepted but no longer used.

History, session logs, structured results and project memory stay outside temporary clones. Declared artifacts are validated, copied into persistent per-run memory, and returned with their archived paths and hashes so downstream steps and history retain them. Unpublished changes and undeclared files in a workspace are removed when the execution ends; workflows that implement code should include their publishing step before completion.

## Live operations

Overview and Runs show queued, active and historical tasks. Run details include step states, session identity, results and live logs, with cancel/retry actions. The Rust engine emits local events for creation, lifecycle changes and output. The UI subscribes before reading its initial snapshot and repeats reads if events arrive during a request. Event lag forces resynchronization.

Need attention counts events with an unresolved failed, interrupted or blocked
attempt. A later successful attempt of the same event clears its contribution;
queued, running and cancelled retries do not. Historical attempt totals stay
unchanged. The count uses visible history: deleting a resolving success can make
an older visible failure need attention again.

**Delete run** permanently removes one stopped attempt and its local logs, results,
artifacts, private memory and remaining managed workspace. Cancel queued or running
runs first, then wait for their processes and cleanup to finish. Confirm deletion
from run details; there is no undo.

GitHub resources, other attempts, shared import archives, action receipts and
verified PR provenance are kept. For GitHub events, deleting the last attempt
clears its deduplication mark, so eligible issues can run again on the next sync.
While any attempt remains, including pending deletions, the mark prevents duplicate
runs. Azure DevOps retains a separate consumption record after the last attempt is
deleted. Keep an attempt for retry and recovery (see Azure DevOps Sources).
Pending deletions show their run ID and a **Retry deletion**
action; restarting Factory also resumes cleanup, never the workflow. Local deletion
does not require a GitHub token or network access.

External source files, CLI-owned sessions, backups and copies already embedded in
other runs are outside this deletion. A later explicit legacy import can restore
imported history from its unchanged source archive.

Disabling a workflow applies to new runs and explicit retries, including Sync now and periodic discovery. A disabled retry returns an error without creating an attempt. Already queued or running tasks continue with their immutable snapshots, including their own GitHub actions and review correction rounds. Use Cancel to stop an existing task.

Disabled discovery skips the corresponding credential lookup and GitHub queries. It does not consume issues, approvals, OK comments or review request observations. Saving and final admission share a transaction boundary: if disabling is saved before admission, even an in-flight discovery response cannot consume the event. Read requests already in flight need not be cancelled. Reenabling discovers work that remains eligible; it does not replay closed work or reconstruct review withdrawal/rerequest transitions never observed while disabled. Existing deduplication and consumed approvals remain intact.

Closing the window leaves Factory in the system tray. Choose **Quit AI Factory** from the tray to stop the engine and child processes. Startup at login uses each OS's native startup mechanism and opens in the background.

AI Factory sends system notifications when a run starts and when it succeeds,
fails or is blocked. Queued runs and individual steps do not produce notifications;
cancelled and interrupted runs do not produce result notifications.
Notifications work while the window is visible or hidden. Your operating system
controls permission and presentation; denied or unavailable notifications do not
affect runs or cleanup. Error details in notifications use brief safe summaries.
Full run details remain available in Runs. Browser preview does not send native
notifications.


Open **Notifications → Add connector**, then choose **Telegram** or **Google Chat**.
Both connectors use **Run events**, **GitHub triggers** and **GitHub profiles**.
Choose Run started, Run succeeded, Run failed and/or Run blocked, the GitHub
triggers and the detecting GitHub profiles, then enable the connector and **Save
changes**. New connectors start disabled, with all events and triggers selected
and no GitHub profiles selected. Select profiles explicitly before enabling.
Disabled connectors can be saved incomplete. Each connector keeps its own filters;
changes apply only after saving. **Discard changes** restores saved preferences.

Selections within each group are alternatives (OR); all three groups must match
(AND). For example, Run started + New task + Work sends only starts of issue runs
detected using the Work profile. The origin is the stable ID of the detecting
GitHub profile, not its actor, author or reviewer. Runs without an origin profile,
with an unselected origin or with a deleted origin do not send external connector
notifications. This includes historical or manually created runs without an origin.
Adding a profile does not select it automatically. Renaming a profile keeps its
selection; removing a selected profile requires fixing or disabling its connector.
Unavailable selections remain visible and removable for both providers.

Older Telegram configurations without trigger/profile fields receive the known
triggers and the profiles stored in the same settings when loaded. The first
explicit save persists these editable selections; explicit empty lists are never
filled, and profiles added after that save are not selected. An enabled legacy
connector without profiles still loads, but must be corrected or disabled to save.

For **Telegram**, enter its own bot token and chat ID. For **Google Chat**, paste
the complete incoming webhook URL in **Webhook URL**. The URL already includes
its credentials; no separate Google token is needed. GitHub profile selections
are filters and never replace either provider's transport credentials.

Webhook URLs are stored in the OS credential store and never returned by Settings.
Leave the URL blank to keep the configured webhook; paste a new URL to replace it.
Google Chat requests require HTTPS, never follow redirects,
and use bounded timeouts and responses. Delivery is asynchronous and best effort;
there are no automatic delivery retries or historical replays. Disabling, removing
or replacing a Google Chat connector cancels pending work; a request already
accepted by the remote service cannot be recalled.

Multiple destinations can have independent event, trigger and profile selections. Other
connector types can be added in the future; unsupported saved types are preserved
but never send messages.

Bot tokens use the OS credential store, without a plaintext fallback. The UI only
reports whether a token is configured: leave the replacement field blank to keep
it. Removing a connector removes its credential reference and schedules secure
credential cleanup; failed cleanup is retried on a later save or restart. Unlock
the OS credential store and retry if credentials cannot be saved or read.

Telegram delivery works while the engine process is active, independently of the
current page and the system notification channel. It uses the same safe run
summaries, without raw errors, agent output or event URLs. Opening Notifications
and saving preferences do not contact Telegram. Invalid credentials and delivery
failures never change run results; safe diagnostics on stderr contain only the
connector ID and a fixed failure code. There is no remote test action, automatic
retry, durable delivery queue or delivery history. Each connector has an independent
backlog of up to 64 pending messages; overflow and shutdown can discard messages.
HTTP requests have a 10 second total timeout, a 3 second connection timeout and a
64 KiB response limit. Pending events keep the destination and preferences captured
at their transition; rotating or removing a credential invalidates pending jobs
using its old reference. An already started delivery may finish.

## Agent results and GitHub actions

By default, Codex uses `codex exec --json`, access-specific sandboxing and an output schema. OpenCode uses `opencode run --format json --standalone --auto --agent ai-factory` with its private standalone server, model/variant and per-node tool permissions. The prompt includes event context, workspace, project memory and dependency results. Each node execution invokes its agent once. There is no automatic response-repair or format-retry call. Codex receives its native `--output-schema`; OpenCode receives the final-response contract in both the task prompt and its configured agent system prompt. OpenCode's `--format json` controls CLI events and does not provide schema-constrained model output. Before returning, agents must check their complete JSON envelope against the supplied schema. Invalid first responses fail the node and skip its dependents; Factory retains `<node>.invalid-response.txt` and `<node>.validation-error.txt` in session history. Manual run retries and reviewer-requested content corrections retain their existing behavior.

CLI output limits are nonfatal. Lines larger than 4 MiB are discarded through the next newline or EOF with a warning in the session log; both output streams keep draining. In-memory capture retains at most 64 MiB or 8192 complete lines, while the latest final-response candidate is retained separately so trailing diagnostics cannot evict it. Ordinary session log lines remain on disk with secrets redacted. These warnings do not fail a node or skip its dependents; process errors and final-result validation still apply.

```json
{
  "status": "succeeded",
  "summary": "Work completed and checks performed",
  "artifacts": [],
  "data": {}
}
```

Valid statuses are `succeeded`, `blocked` and `failed`. `data` must satisfy the node schema. `data.approved=false` cannot be declared successful. Artifacts include `path`, `sha256` and `kind`; Factory validates authorized paths, existence and hashes.

The top-level node-data keys `publish`, `update_pr`, `merge`, `review`, `comment` and `bump_version` are reserved GitHub action requests, including when nested inside Codex `data_json`. Use `review_details`, `findings` or `verification` for descriptive reports. Default approval-gate schemas forbid action keys while allowing report metadata. A plan approval is not a GitHub PR review: `data.review` is only for an assigned PR submission with `event` and `body`.

Artifact `kind` is descriptive metadata, not verification evidence. Factory replaces missing or blank categories with the neutral value `artifact`, and accepts a legacy `type` category when `kind` is absent. This normalization does not alter status, verification limitations, approval decisions or requested actions. Missing category metadata alone is not a workflow blocker; normalization preserves supplied paths, hashes and categories. The canonical response must still pass the node schema and every artifact must pass filesystem and hash validation.

Artifact references may arrive as an array, a single reference or a named/grouped collection. Factory parses the first response into a canonical artifact array without another agent invocation. Changing representation or group labels cannot make unchanged files appear modified. Every reference still requires string `path` and `sha256` fields; malformed entries are rejected rather than silently dropped. Prefer absolute paths. Relative paths resolve against both the workspace and per-run project memory; paths found in both roots are rejected as ambiguous. A file with `sha256: ""` gets its hash calculated from its actual bytes; any nonempty supplied hash must match. A directory with an empty hash expands recursively into regular-file artifacts, each archived with its computed hash. Empty directories, directory hashes, symlinks, parent traversal, external paths and special files are rejected. Filesystem errors identify the offending reference. This deterministic processing does not alter node status, approval decisions, verification limitations or requested GitHub actions.

For `new_issue`, Factory automatically comments on the source issue after each persisted node result: `succeeded`, `blocked`, `failed` and `skipped`. Pending, running, cancelled and interrupted nodes do not produce result comments. A skipped step is described as not executed; a dependency reason appears only when recorded on that node. Preparation failures or unknown causes use a generic explanation.

Settings → General → Execution → **Automatic issue comments** controls these node result comments for all accounts in this installation. It is enabled by default, including for existing settings. Turning it off stops capturing new result comments and pauses delivery of pending comments without deleting them or spending retries. Turning it back on resumes eligible pending comments with the same identity; results completed while it was off are not backfilled. A request already sent to GitHub may finish and be recorded. Explicit authorized comments, PR reviews and other notification channels are unaffected.

These comments use the originating actor's GitHub token and the repository/issue captured in the event. They work for read-access nodes and do not depend on `data.comment`; an authorized explicit comment remains a separate action. `pr_review` and `pr_approved` do not receive automatic result comments. Messages contain step identity, status, run/attempt/result revision and a minimal redacted summary or safe fallback, never arbitrary agent data or artifact contents. Bodies are limited to 6000 UTF-8 bytes. There is currently no public run URL, so no run link is added. Factory preserves explicitly separated paragraphs in automatic issue summaries after redaction and sanitization. When flattening reveals additional secret material, Factory uses the redacted single-paragraph form. A short summary fits in one paragraph. GitHub renders the paragraphs without a Markdown parser in Factory.

A durable SQLite outbox captures the terminal transition atomically. Hidden markers distinguish run, node and result revision, including repeated identical results during review correction. Before creating a comment, Factory reconciles the actor and marker against GitHub, including after a lost response or restart. Delivery has at most five failed cycles, with delays of 1, 5, 30 and 120 seconds. Failures appear in the step log and remain recorded in the outbox; exhausted delivery is not reported as confirmed and reopening does not reset its budget. A new explicit run retry has a new identity. Existing pending comments survive completion, cancellation and shutdown and resume when notification delivery starts, independently of polling and workspace cleanup. Historical results are not replayed on installation. Deleting a run suppresses new requests and removes its outbox rows; a request already in flight may finish. Permanent GitHub rejection or unavailable credentials can prevent delivery without altering the node result.

Agents request GitHub operations through `data`; the engine performs REST calls with the actor token:

- `publish: {title, body}` pushes the issue branch and creates its PR against the repository's current default branch, resolved through GitHub before pushing. Legacy `base` values from agents are ignored. An existing matching PR is reused without retargeting it. The body must close the source issue using `Closes #N`.
- `merge: {method: "squash"}` in an approved PR flow, guarded by its head SHA. After confirming the merge, Factory deletes only the verified remote source branch in the same repository, never the target or default branch.
- `bump_version: {version: "X.Y.Z", bump: "major" | "minor" | "patch", reason: "diff evidence"}` only in the configured `version_bump` node after confirmed merge and source cleanup. Factory publishes the local version commit to the default branch. It never creates tags or GitHub releases.
- `review: {event: "APPROVE" | "REQUEST_CHANGES" | "COMMENT", body}` in a review flow.
- `comment: "text"` comments on the event.

GitHub renders agent-authored review bodies and explicit comments as Markdown. The prompts call for short paragraphs and sections or lists when several topics need them. Factory sends these action strings with their existing hidden deduplication marker.

Factory validates every requested action before performing any mutation. Blocked results can report comments or request changes, but cannot publish, merge or approve. Retries reconcile existing PRs/merges and use durable receipts plus hidden markers for comments and reviews, including recovery after a lost API response. Cancellation is checked before new writes.

Approval workflows use current-head GitHub `APPROVED` reviews or exact `OK` comments from the authorized PR author. `release` comments are ignored. The default graph for new configurations is **Merge → Bump version**. Saved workflows are executed exactly as configured in the editor: loading settings, admitting events and retrying runs never add nodes, rename steps or change dependencies. Existing approval workflows need an explicitly configured `version_bump` node to bump versions; removing that node disables the bump. The version node inspects the merged PR diff against its first parent, chooses major for incompatibilities, minor for compatible functionality or patch for fixes/maintenance, and updates project manifests and lockfiles together. A bump already included in the PR is preserved. Version publication uses an exact base lease and durable receipts so retries cannot duplicate the bump; a lease conflict blocks that attempt, and retry recalculates from the latest version without overwriting concurrent changes. Only one queued or running attempt per event can be admitted.

Source-branch cleanup is part of completing the existing merge action; saved workflows need no new action or opt-in. Factory rechecks PR identity, target, default branch and the source reference's approved SHA before deletion. Fork cleanup and local-branch deletion are not supported, and branch protections are never bypassed. An already absent source is accepted only after verifying repository and reference access. If merge succeeds but cleanup fails, the action reports a partial failure without undoing the merge or running later actions as if cleanup succeeded. Use the existing explicit retry to finish cleanup without repeating the merge. A source branch that has visibly moved is preserved. GitHub deletion has no conditional SHA guard, so a concurrent push between the final read and deletion remains a limitation.

Default flow prompts explain these contracts. No `gh` process is used by the desktop app.

Every node also receives a shared unattended execution instruction, including nodes in saved or custom workflows. Agents complete their assigned role without asking for human spec/plan approval, clarification or execution-mode choices: spec authors deliver the specification, planners deliver the plan, builders finish implementation/build/verification, and reviewers return a decision. Skills' interactive checkpoints are delegated to downstream workflow reviews. Nonblocking ambiguity is resolved with documented assumptions; genuine blockers return a structured `blocked` result instead of waiting for a reply. Access restrictions and actual upstream review decisions still apply. By default, Codex uses `approval_policy="never"` with the node's `read-only` or `workspace-write` sandbox; this suppresses prompts but does not grant network access. Settings → General → Execution → **Codex YOLO mode** opts all subsequent Codex node launches into `--dangerously-bypass-approvals-and-sandbox` instead. The option defaults to off for new and existing settings and is saved with the other settings. YOLO removes Codex sandbox and approval restrictions, including read-only sandboxing, allowing full filesystem and network access. OS permissions still apply; running processes are unaffected. Factory still validates artifacts and enforces read-node restrictions on requested GitHub actions. OpenCode runs automatically with its question tool denied and is unaffected by this option.

Code verification and installer distribution are separate gates. Plans and reviewers must require relevant headless source builds, tests and checks, while keeping environment-dependent installer packaging optional for ordinary changes unrelated to packaging behavior. Generic build scripts may invoke GUI automation internally (for example, DMG customization through Finder); inspect scripts and use a supported headless/app-only target instead. Preserve the exact failed command or not-run reason and never present app-only verification as a successful DMG build. Existing saved prompts, generated plans and review feedback receive this standing policy on every node launch. Genuine source/test failures, required headless checks and regressions in changed bundler/resources/signing/installer configuration, and installer deliverables explicitly requested in the original task remain blocking. The engine continues to respect node and review decisions; it does not automatically convert blocked results into approvals.

Read-only nodes may inspect source, diffs, referenced artifacts and available skill instructions through native file tools or permitted read-only shell commands. The shared execution contract permits this inspection even when an older saved prompt prohibits commands; it does not grant extra tool permissions or allow static reviewers to execute tests, change files or delegate. Read-only reports belong in `summary`/`data`, with `artifacts: []` unless referencing existing files. Default test reviewers and PR reviews use write access only for generated verification results, caches and logs, while their prompts prohibit edits to source, tests, manifests, locks and documentation. Approval gates use `data.approved` and return `blocked` on rejection; custom analysis nodes follow their report schema and can complete successfully with findings for a downstream decision node.

Agents discover installed skills through their native configuration and workspace. A workflow node has no skill selector. Old per-node selections are ignored when loaded and omitted on save. The agent's effective permissions still govern which skills it can load.

## Local data and migration

All app-owned data lives in the OS application data directory:

- macOS: `~/Library/Application Support/dev.aifactory.desktop`
- Windows: `%APPDATA%` followed by `dev.aifactory.desktop`
- Ubuntu: `~/.local/share/dev.aifactory.desktop`, respecting `XDG_DATA_HOME`.

This includes `factory.sqlite3`, settings, temporary workspaces, persistent project memory, prompts, results and session logs. Settings shows the exact path. Factory clones directly from GitHub and does not modify local repositories.

Settings provides an explicit legacy YAML and/or SQLite import. The source database opens read-only. Available history, flow snapshots, logs, memory, PR provenance and trigger/comment/review deduplication are preserved. Legacy pending or active work is imported as interrupted for review before retrying. Imports are idempotent and report missing data with warnings and an archive of source tables. Tokens previously managed through `gh` must be added in Settings.

Old settings without profile activation preferences allow profiles under their existing global switch. Importing legacy configuration resets those preferences to this default while respecting the imported global setting. Importing only history preserves current preferences and existing snapshots; historical snapshots are never backfilled with current preferences.

The previous daemon and its Python dependencies have been removed. The importer is implemented entirely in Rust; importing old configuration or history does not require Python.

## Check and build

```sh
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo fmt --all -- --check
cargo build --release --locked -p factory-desktop
```

Build packages on their native hosts. On macOS run `bash .ci/package-macos.sh` for the ad hoc signed app and DMG or pass `--app-only`. On Windows run `makensis .ci\package-windows.nsi` after building the release executable. On Ubuntu run `bash .ci/package-linux.sh` for the deb or pass `--appimage` with appimagetool installed. Linux notifications use notify-send. Packages require the native graphics stack and Git. Public distribution requires separate signing.

Run `bash .ci/test-window-size-macos.sh` to resize and move the window, hide and restore it, then verify both its position and content size across two relaunches in an isolated profile.

For native visual checks on macOS, run the following from a logged-in desktop session. The debug test uses a new directory per viewport, captures each view and exercises the editor, connector dialogs, window restoration and keyboard shortcuts. The screenshots are saved in the printed directories.

```sh
cargo build --locked -p factory-desktop --features visual-tests
for width in 1000 1440 1600; do
  dir=$(mktemp -d)
  echo "$dir"
  AI_FACTORY_DATA_DIR="$dir" AI_FACTORY_TEST_WIDTH="$width" target/debug/factory-desktop --visual-tests || exit 1
done
```

### Agent usage

Choose **View Usage** at the bottom of the sidebar to query every configured Codex account (including accounts without a GitHub profile binding) and the configured OpenCode and Antigravity CLIs. **Refresh** requests a new snapshot while the dialog is open. Nothing is polled in the background and no usage history is saved.

Each compatible quota window shows an accessible remaining percentage bar and its reset time when reported. Account and window labels keep multiple quotas distinct. Codex remaining percentages are calculated as 100% minus reported usage for each quota window. Absolute token amounts are not inferred. Pending and failed accounts stay visible without invented percentages. Codex and OpenCode retain the previous valid percentages and reset times after a failed refresh, with a stale notice.

OpenCode uses the experimental Console/Go usage API through a temporary private CLI process. Reported percentages keep their original meaning and are not displayed as remaining bars. If no explicit remaining percentage is available, the dialog shows a brief explanation. Historical stats are never interpreted as remaining quota. Versions without compatible API/standalone support show an explanation. An explicit absent Console session does not imply that credentials for other providers are missing.

Antigravity uses `agy usage --json` to show the active CLI account’s five-hour and weekly quotas per model group. When the CLI has no scheduled reset for a window, the dialog displays the quota without a reset date.

### Azure DevOps Sources

In Sources, select Azure DevOps, enter the organization name and the authenticated
user UUID from the organization's connectionData response. Add the project and
repository UUID pairs returned by Azure Repos. Supply an organization-scoped
PAT with a limited lifetime and rotate it in Sources when needed. Use Code
(Read) and pull request thread permissions for PR review. The effective account
must have access to the configured repositories. Changing organization or user
requires a replacement PAT.

PR review discovers active PRs directly assigned to the configured reviewer.
Factory checks the actual source and target branch revisions and posts a review
thread identifying both checked commits. Apply the Azure reviewer vote manually.
A changed eligible head can be discovered again. A target branch change alone
does not trigger another review of the same head. Use **Retry** on a stopped run
while the PR remains eligible and the source head is unchanged to review it
against the current target revision. A change to either revision during the
attempt makes its review stale. Confirmed threads remain historical, and a
retry of the same head can publish a separate review for the new base. Factory
reconciles uncertain threads from earlier attempts for that head. Only forks in
explicitly configured repositories are supported.

Azure Boards is optional. Choose a target repository per project and configure
the New issue title prefix. Work Items created by the configured user with that
prefix and a Proposed or InProgress state category can request work. Boards
requires Code (Read & Write) and Work Items (Read & Write), including permission
to create branches, PRs and comments. Factory leaves merging and Work Item
state transitions to Azure users. Azure DevOps Sources do not support the
automatic PR approval or Release workflows.

For recovery, keep at least one stopped attempt of an Azure event in Runs.
Factory retains the consumed event identity across restarts and deletion of all
attempts (PR review per head and reviewer, Work Item per organization and ID).
Deleting the last attempt removes its local recovery data and does not make the
same event eligible for discovery again. Remote branches, PRs and comments stay
in Azure DevOps.

Use **Retry** before deleting a run with incomplete publication. For a Boards
run with staged commits, Factory resumes the saved publication, checks the
branch and PR identities, and completes the Work Item link using the existing
commits and receipts. The original source, credentials and workflow must still
authorize the retry. If the default branch changes before the branch is
published, or its history no longer contains the staged base, Factory stops
and preserves the staged work.

When a PR or comment POST has an uncertain outcome, Factory keeps a pending
receipt and reconciles it through Azure reads. Factory respects shared
Retry-After deadlines per organization and user across restarts. Other
organizations and identities can continue. Automatic node
comments resume after the deadline without consuming a delivery attempt.
Keep the run and its recovery data while reconciliation is pending. Check the
original PR, Work Item, or staged branch in Azure DevOps when reconciliation
cannot establish the receipt. Restore the authorized access if needed and retry
from the existing run to resume publication. An uncertain POST is never blindly
repeated. If the receipt remains ambiguous, resolve the remote publication
manually before deleting the final recoverable attempt.
