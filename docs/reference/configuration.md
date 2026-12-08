# Configuration

Completion verification has a separate private `assistance.json` file with version 1 and `completion_verification` set to `off`, `observe`, or `enforce`. It starts off. Use **Decision: Configure Completion Verification**. See [completion verification](completion-verification.md). Explicit assistance commands and MCP use the selected provider connection independently of the filtering enabled flag.

Use **Decision: Configure Lifecycle Hooks** to change one installation-wide option at a time. Each applies only to enabled threads and defaults to off, including on upgrade. The native settings command accepts `{}` to read current settings. For example, send `{"version":1,"patch_review":true}` to `decision-hook --assistance-settings` with `PLUGIN_DATA` set to your runtime's private data directory. The command merges the change under a lock. Omitted options retain their settings.

| Option | Hook | Effect |
| --- | --- | --- |
| `requirements_review` | `UserPromptSubmit`, `Stop` | Compares explicit deliverables with available evidence. Also select Observe or Enforce in completion verification. |
| `patch_review` | `UserPromptSubmit`, `PreToolUse` | Checks proposed patch hunks against explicit requirements and returns advisory feedback. |
| `worker_briefing` | `PostToolUse`, `SubagentStart` | Ranks recent observations for the worker's role. |
| `compact_handoff` | `PostToolUse`, `SessionStart` | Returns relevant evidence when the root session compacts. |
| `interrupt_recovery` | `PreToolUse`, `PostToolUse`, `Interrupt`, `UserPromptSubmit` | Tracks eligible operations and suggests a read-only check upon explicit resume. |

The session configuration uses schema 5. Shared settings use schema 4. [config.example.json](../../config.example.json) and [config-contract.json](../../vscode-control/config-contract.json) define the shipped defaults. Validation lives in the Rust hook and [control schema](../../vscode-control/schema.js).

| Field | Default | Meaning |
| --- | --- | --- |
| `enabled` | `false` in the standalone example | Enable the selected scope |
| `mode` | `replace` | `replace` is Filter; `observe` is Monitor |
| `provider` | `openai` | `openai`, `typesafe`, or `custom` |
| `model` | `gpt-6-luna` | Model for the selected provider |
| `fallback_enabled` | `false` | Permit one complete retry with the other built-in provider |
| `min_chars` | `256` | Minimum output size in UTF-8 bytes |
| `max_chars` | `2000000` | Maximum output size in UTF-8 bytes |
| `timeout_seconds` | `3.0` | Per-request timeout. For tool-output evaluation through a custom provider, the default allows six seconds. Non-default values and the overall hook deadline still apply. |
| `allow_mcp_replacement` | `false` | Permit eligible generic MCP replacement after local checks |
| `log_limit_mb` | `50` | Managed per-session log retention budget |
| `never_delete_logs` | `false` | Preserve history; bounded telemetry stops when full |
| `relevance_policy.relevant_max` | `5` | Inclusive omission cutoff, as a percentage |

The `min_chars` and `max_chars` names are historical identifiers. Their units are bytes. Receipt character counts use Unicode scalar values.

The integrated control creates an enabled configuration once for a new local thread. It then preserves that thread's choice. This differs from the disabled standalone example. Records live under `PLUGIN_DATA/sessions/<session-hash>/`. Provider settings, mode, relevance cutoff, and retention are installation-wide in `PLUGIN_DATA/settings.json`. Shared behavior fields override corresponding session fields. They do not replace the session's enabled choice.

For standalone use, `"scope": "global"` in `PLUGIN_DATA/config.json` selects an installation-wide configuration. A session configuration takes precedence. A valid disabled selection returns without reading shared settings, contacting a provider, or writing session activity. An invalid selected session configuration fails open; it does not fall back to the global configuration. Use the settings form when available.

`codexDecision.dataDirectory` is an optional absolute override. `CODEX_DECISION_DATA_DIRECTORY` supplies the environment equivalent. Automatic discovery follows the selected native or WSL runtime. A mismatched explicit override is preserved and reported. Clear the override and run **Decision: Repair Integration** to return to automatic discovery.

Stored records remain readable where the application implements migration. New writes use the current schemas. Do not copy retired switches or old provider defaults into new configuration.

Custom endpoint, authentication identity, response model, and public CA trust belong in the `custom_provider` shared-settings object. Manage secrets through the connection form or supported CLI. See [provider setup](../setup/providers.md).
