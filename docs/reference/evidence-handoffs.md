# Evidence handoffs

**Worker briefing** gives a new Codex worker up to three observations relevant to its configured role. **Compact handoff** gives the root agent up to three observations after automatic or manual context compaction. Each feature has its own switch and starts off. Both require an enabled Decision thread.

For example, after a failed `cargo test`, a test reviewer can receive the exit code and a reference to the exact assertion line. The reviewer can use the observation ID to find the command and excerpt in the private evidence file. A later successful run with the same tool input supersedes the older result within the retained turn.

## What Decision captures

With either feature enabled, Decision captures bounded excerpts of parent shell test, build and search results. The source must fit 256 KiB and 10,000 lines. Each observation contains the command, available exit code and up to three numbered output lines of at most 256 bytes each. Line numbers refer to the readable output projection. Decision excludes sensitive inputs and output, unfinished shell results, commands with a different explicit working directory and tool events marked as belonging to a worker.

The private session file `logs/handoff-evidence.json` holds up to 12 recent observations and fits 32 KiB. The session ID, working directory and source turn scope the evidence. Codex gives a new worker its own turn ID. For a direct child, Decision verifies the child and root thread IDs in its local Codex transcript, then reads the root turn ID recorded for that exact child turn. Missing or unverifiable metadata skips the briefing. Compact recovery uses the supplied turn ID when available. Root compaction events that omit the turn ID use the most recently captured parent turn for that workspace. Disabling both switches stops new capture. Retained observations remain in the session file until overwritten or manually removed.

## What each agent receives

On `SubagentStart`, Decision uses the worker's configured `agent_type` to rank evidence. Codex supplies the role at this event. A worker's specific assignment may differ from its role. On root `SessionStart` with source `compact`, Decision ranks the observations for diagnostic evidence, verification results and source locations. Ordinary startup and resume events do not trigger recovery.

The selected provider receives bounded observation text and the ranking question. The existing `rank_context` workflow uses a Score judgment for each candidate. Only scores of 2 or higher on its 0–3 scale qualify. Decision checks each observation again after ranking. The hook's `additionalContext` contains the evidence file path, observation ID, category, available exit code and line numbers. Command and output text stay in the local record and provider request. A link to an exact saved original appears only when the file still matches its recorded content digest.

The shortlist is advisory. A worker with filesystem access to the evidence file can also read its other retained rows. Missing observations, low scores, provider failures and unsupported hosts leave the agent's context unchanged. Neither handoff runs a command. See the [Codex hook contracts](https://learn.chatgpt.com/docs/hooks) and [Decision context ranking](context-ranking.md).
