# Requested work and patch review

Use **Decision: Configure Lifecycle Hooks** to enable **Review requested outcomes** or **Review proposed patches**. Both settings start off and apply to enabled Decision sessions. Reviewing requested outcomes also requires Completion Verification in Observe or Enforce mode.

## What goes into a review

On `UserPromptSubmit`, Decision keeps a private copy of the root turn's eligible user prompt. A steering message delivered through that hook adds newer instructions in order. Worker prompts and patches in the same session leave the root review untouched. Each review considers up to four prompts and 4,096 UTF-8 bytes in total. Later corrections can supersede earlier instructions. A sensitive or oversized prompt invalidates the snapshot for the rest of that turn. A new turn starts fresh. The prompt hook makes no provider request.

The private session log files `requirements.json` and `.requirements-generation` hold the latest snapshot and its generation. A snapshot belongs to its turn and agent and to the features enabled when the prompt arrived. Read and write failures can make review unavailable. A capture replaces the previous snapshot. Turning a feature off stops its reviews. An earlier private snapshot can remain on disk until another prompt replaces it.

## Requested deliverables at Stop

Decision divides the submitted wording into at most 12 exact spans and checks which spans express active requests or constraints. The provider receives the surrounding prompts with the spans so it can interpret qualifications and steering. The Stop review compares those requests with the same bounded current-turn observations used for [completion verification](completion-verification.md).

For example, after “Validate Windows and WSL,” a Windows-only run can support the Windows result. The WSL request can appear as having insufficient evidence even if the final report never mentions it. With zero eligible observations, Decision can report that it could not verify the requested work. Uncertain scope and missing evidence never request a continuation.

## Proposed patches

With **Review proposed patches** enabled, `PreToolUse` checks supported `apply_patch` calls against the captured scope. The selected provider receives the explicit prompts and the proposed patch, up to 16,384 UTF-8 bytes. Eligible patches have a complete patch envelope and at least one add, update, or delete header. A patch can name its target with an optional `*** Environment ID:` header of up to 256 ID bytes. Each hunk retains the target and its line numbers in the original patch. Sensitive data, unsupported calls, stale state, and provider or budget failures skip the check.

Decision numbers file operations and update hunks locally. It accepts up to 12 complete hunks and 48 hunk–requirement pairs. An unrecognized or over-budget patch skips the entire review. The provider answers separate predicates for an active requirement and each exact hunk’s direct conflict with it. Both probabilities must reach 0.95 for Decision to show a match. The user sees the affected file, patch line range, and requirement quotation. Model-visible context uses local line and byte references. The hook can supply an advisory even in Enforce completion mode. Codex retains its normal permission and patch execution behavior.

The 0.95 thresholds are local policy values. Test the reviews on synthetic or authorized work before relying on them for a particular workflow.
