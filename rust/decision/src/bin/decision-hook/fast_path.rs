//! Use local format contracts before asking Decision for semantic relevance.
use super::*;

#[derive(Clone, Copy)]
pub(super) enum FormatDecision {
    Direct(&'static str),
    Classify,
    Keep(&'static str),
}
#[cfg(test)]
#[path = "fast_path_tests.rs"]
mod tests;

pub(super) fn format_decision(event: &Value, lines: &mut [SourceLine]) -> FormatDecision {
    let tool = event["tool_name"].as_str().unwrap_or("");
    let route = output_format(event).unwrap_or("output");
    if exact_file_tool(event, tool) {
        return FormatDecision::Keep("exact_content");
    }
    // Summary flags can coexist with patches. Their source spans remain
    // coupled even when the command also has a listing route.
    if lines
        .iter()
        .any(|line| line.model_text.starts_with("diff --git "))
    {
        return FormatDecision::Keep("exact_content");
    }
    if route != "output" && command_tool(event) {
        if !apply_route_structure(route, tool, command(event), lines) {
            return FormatDecision::Keep("structure_guard");
        }
        return FormatDecision::Direct(if route == "test_build" {
            if lines.iter().any(|line| {
                line.model_text.trim_start().starts_with("Compiling ")
                    || line.model_text.trim_start().starts_with("Building ")
            }) {
                "progress_output"
            } else {
                "repetitive_log"
            }
        } else if lines.iter().any(|line| {
            numbered_match(&line.model_text)
                || line.model_text.starts_with('{')
                    && strict_json::parse(line.model_text.as_bytes())
                        .is_ok_and(|row| row.get("type").is_some_and(|kind| kind == "match"))
        }) {
            "independent_matches"
        } else {
            "independent_records"
        });
    }
    // Arbitrary JSON and source/diff reads have no independent-line contract.
    if !apply_route_structure("output", tool, command(event), lines) {
        return FormatDecision::Keep("structure_guard");
    }
    if command_tool(event) && exact_read(command(event)) {
        return FormatDecision::Keep("exact_content");
    }
    // Code-mode wrappers do not expose a trustworthy shell command. Validate
    // numbered records directly, while preserving their metadata and headers.
    let records = lines
        .iter()
        .filter(|line| {
            line.protected_reason.as_deref() != Some("tool_metadata")
                && !line.model_text.trim().is_empty()
        })
        .collect::<Vec<_>>();
    if records.len() >= 3 && records.iter().all(|line| numbered_match(&line.model_text)) {
        return FormatDecision::Direct("independent_matches");
    }
    // Recognize an entire log, including sparse diagnostic/context lines. A
    // mixed explanation does not acquire this contract because it has logs.
    let independent = lines
        .iter()
        .filter(|line| log_line(&line.model_text))
        .count();
    let substantive = lines
        .iter()
        .filter(|line| !line.model_text.trim().is_empty())
        .count();
    let unknown = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| {
            !log_line(&line.model_text)
                && line.protected_reason.is_none()
                && !line.model_text.trim().is_empty()
                && !final_status(&line.model_text)
                && !line.model_text.starts_with("Command result metadata:")
                && !line.model_text.starts_with("Script completed")
                && !line.model_text.starts_with("Wall time ")
                && line.model_text.trim() != "Output:"
        })
        .map(|(index, _)| index)
        .collect::<Vec<_>>();
    let sparse_context = unknown.len() <= 10
        && unknown.iter().all(|index| {
            let text = lines[*index].model_text.trim();
            !text.ends_with('.')
                && ![
                    "```",
                    "diff --git",
                    "---",
                    "+++",
                    "{",
                    "[",
                    "<",
                    "const ",
                    "function ",
                ]
                .iter()
                .any(|prefix| text.starts_with(prefix))
        });
    if sparse_context && independent >= 3 && independent * 2 >= substantive {
        // A sparse fact does not require classifying an otherwise known log.
        // Keep every unfamiliar line locally; Decision judges only known events.
        for index in unknown {
            lines[index].protected_reason = Some("unrecognized_log_context".into());
        }
        return FormatDecision::Direct(
            if lines
                .iter()
                .any(|line| line.model_text.trim_start().starts_with("Compiling "))
            {
                "progress_output"
            } else {
                "repetitive_log"
            },
        );
    }
    FormatDecision::Classify
}

fn exact_read(command: &str) -> bool {
    let Some(commands) = output_commands(command, 0) else {
        // A file viewer with an unsupported shell form (for example a
        // heredoc) cannot establish an independent-log contract.
        if command.len() <= 4096 {
            if let Some(groups) = output_groups(command) {
                return groups.iter().any(|group| {
                    group
                        .first()
                        .and_then(|source| command_words(source))
                        .is_some_and(|words| exact_source_command(&words))
                });
            }
        }
        let first = command.lines().next().unwrap_or("");
        if first.len() > 4096 {
            return false;
        }
        let Some(words) = command_words(first) else {
            return false;
        };
        return exact_source_command(&words);
    };
    commands.iter().any(|words| exact_source_command(words))
}

fn exact_source_command(words: &[String]) -> bool {
    let executable = basename(&words[0]);
    let action = subcommand(words, executable);
    if executable.eq_ignore_ascii_case("Get-Content") {
        // Only a single literal log operand has a reviewed line contract.
        // Providers, wildcards, formatting options and mixed paths stay exact.
        let path = match &words[1..] {
            [flag, path] if flag.eq_ignore_ascii_case("-LiteralPath") => Some(path),
            [path] if !path.starts_with('-') => Some(path),
            _ => None,
        };
        return !path.is_some_and(|path| {
            let bytes = path.as_bytes();
            let tail = match bytes {
                [drive, b':', b'/' | b'\\', ..] if drive.is_ascii_alphabetic() => &path[2..],
                _ => path,
            };
            !tail.contains(['$', '*', '?', '[', ']', ',', ':']) && explicit_log_path(path)
        });
    }
    executable == "git" && matches!(action, "diff" | "show")
        || matches!(executable, "cat" | "sed" | "head" | "tail")
            && !explicit_log_read(words, executable)
}

fn exact_file_tool(event: &Value, tool: &str) -> bool {
    let action = tool_action(tool);
    if ![
        "read",
        "read_file",
        "readfile",
        "read_text_file",
        "readtextfile",
    ]
    .iter()
    .any(|name| action.eq_ignore_ascii_case(name))
    {
        return false;
    }
    let input = &event["tool_input"];
    let mut explicit_log = false;
    for field in ["file_path", "path", "filePath"] {
        if let Some(value) = input.get(field) {
            if !value.as_str().is_some_and(explicit_log_path) {
                return true;
            }
            explicit_log = true;
        }
    }
    !explicit_log
}

fn explicit_log_read(words: &[String], executable: &str) -> bool {
    let mut index = 1;
    let mut script = executable != "sed";
    let mut operands = false;
    let mut logs = 0;
    while let Some(word) = words.get(index) {
        index += 1;
        if !operands && word == "--" {
            operands = true;
        } else if !operands && word.starts_with('-') {
            if matches!(executable, "head" | "tail")
                && matches!(word.as_str(), "-n" | "--lines" | "-c" | "--bytes")
            {
                if words.get(index).is_none() {
                    return false;
                }
                index += 1;
            } else if executable == "sed" && matches!(word.as_str(), "-e" | "--expression") {
                if words.get(index).is_none() {
                    return false;
                }
                index += 1;
                script = true;
            } else if executable == "sed" && word.starts_with("--expression=") {
                script = true;
            } else if executable == "sed" && word != "-n" && word != "--quiet" {
                return false;
            }
        } else if !script {
            script = true;
        } else if explicit_log_path(word) {
            logs += 1;
        } else {
            return false;
        }
    }
    logs > 0
}

fn explicit_log_path(path: &str) -> bool {
    let filename = path.rsplit(['/', '\\']).next().unwrap_or("");
    let lower = filename.to_ascii_lowercase();
    lower.ends_with(".log")
        || lower.rsplit_once(".log.").is_some_and(|(stem, rotation)| {
            !stem.is_empty()
                && !rotation.is_empty()
                && rotation.bytes().all(|byte| byte.is_ascii_digit())
        })
}

fn final_status(text: &str) -> bool {
    let text = text.trim().to_ascii_lowercase();
    matches!(
        text.as_str(),
        "done" | "complete" | "completed" | "finished" | "ok"
    ) || [
        "finished ",
        "build successful",
        "run complete",
        "service stopped",
        "test result:",
    ]
    .iter()
    .any(|prefix| text.starts_with(prefix))
}

fn log_line(text: &str) -> bool {
    let text = text.trim_start();
    let text = text
        .split_once(char::is_whitespace)
        .filter(|(timestamp, _)| {
            timestamp.len() <= 40 && chrono::DateTime::parse_from_rfc3339(timestamp).is_ok()
        })
        .map_or(text, |(_, rest)| rest.trim_start());
    known_build_progress(text)
        || [
            "INFO ",
            "INFO:",
            "DEBUG ",
            "DEBUG:",
            "TRACE ",
            "TRACE:",
            "WARN ",
            "WARN:",
            "WARNING ",
            "ERROR ",
            "ERROR:",
            "Compiling ",
            "Checking ",
            "Downloading ",
            "Building ",
            "Finished ",
        ]
        .iter()
        .any(|prefix| text.starts_with(prefix))
        || text.starts_with("test ") && text.contains(" ... ")
}
