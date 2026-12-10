# Context ranking

Decision ranks supplied source blocks or search results against a task. It returns every original block with a relevance score, confidence, and level probabilities. It does not fetch files, run commands, or discard low-ranked evidence.

Run **Decision: Register MCP Tools in Codex** to opt in after installing the VSIX. This command uses the selected host's Codex CLI to register the verified native hook and its data directory. Start a new Codex chat to load the tools. Windows and WSL use separate registrations and credentials.

The `rank_context` MCP tool accepts:

```json
{
  "query": "Find the failing assertion",
  "candidates": [
    {"id": "result-1", "text": "tests/example.rs:42: assertion failed"},
    {"id": "result-2", "text": "Build progress: compiling example"}
  ]
}
```

Supply 1–96 candidates with unique IDs. Each candidate contains only `id` and `text`. IDs are bounded to 128 bytes. Text is bounded to 24,000 bytes per candidate, and the complete request must fit the provider budgets. Oversized inputs are rejected rather than truncated.

Scores range from 0 to 3: unrelated, background, directly useful, and essential. Equal scores retain source order. Confidence describes the returned distribution; it does not establish correctness. The result includes every exact original and its `original_index`.

**Decision: Rank Context** accepts the same object as a command argument. With no argument, it uses the selected editor text as one candidate and asks for the task. Results open in an untitled JSON document.

Optional `cache_reference` supplies stable shared reference text, up to 16,384 bytes. OpenAI requests mark its boundary explicitly. Other shared evidence follows that boundary. Without this field, OpenAI uses automatic prompt caching. A hit still requires a sufficiently long, identical prefix; Decision does not pad evidence. TypeSafe receives the reference as structured state. See [provider contracts](../architecture/providers.md).

During integration checks, Decision recognizes a standard registration that points to an older release in the same plugin cache. It updates only the executable path through Codex and verifies the effective registration. Disabled servers, custom commands and project-owned overrides remain under your control. New chats use the refreshed binding.

To run the MCP server directly, use the installed hook from the executable plugin cache.

```bash
PLUGIN_DATA=/absolute/plugin-data /absolute/decision-hook --mcp
```

It uses newline-delimited JSON-RPC on standard input and output. Diagnostics stay on standard error. Provider failures return a tool error. Explicit MCP use does not enable filtering in a disabled thread.
