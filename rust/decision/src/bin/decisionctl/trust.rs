use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const USAGE: &str = "usage: decisionctl check-hook-trust --cwd <directory> [--plugin-id <id>] [--codex <executable>] [--json]";

struct Options<'a> {
    cwd: &'a Path,
    plugin_id: Option<&'a str>,
    codex: &'a Path,
    json: bool,
}

fn options(args: &[String]) -> Result<Options<'_>, String> {
    let mut args = args.iter().map(String::as_str);
    let mut cwd = None;
    let mut plugin_id = None;
    let mut codex = None;
    let mut json = false;
    while let Some(flag) = args.next() {
        if flag == "--json" && !json {
            json = true;
            continue;
        }
        let value = args
            .next()
            .filter(|value| !value.is_empty() && !value.starts_with("--"))
            .ok_or(USAGE)?;
        match flag {
            "--cwd" if cwd.is_none() => cwd = Some(Path::new(value)),
            "--plugin-id" if plugin_id.is_none() => plugin_id = Some(value),
            "--codex" if codex.is_none() => {
                let path = Path::new(value);
                if !path.is_absolute() && path.file_name() != Some(path.as_os_str()) {
                    return Err("expected a Codex executable name or absolute path".into());
                }
                codex = Some(path);
            }
            _ => return Err(USAGE.into()),
        }
    }
    Ok(Options {
        cwd: cwd.ok_or(USAGE)?,
        plugin_id,
        codex: codex.unwrap_or(Path::new("codex")),
        json,
    })
}

fn hook_status(result: &Value, wanted: Option<&str>) -> Result<(String, String), String> {
    let entries = result["data"]
        .as_array()
        .ok_or("Codex returned invalid hook status")?;
    let matching: Vec<&Value> = entries
        .iter()
        .filter_map(|entry| entry["hooks"].as_array())
        .flat_map(|hooks| hooks.iter())
        .filter(|hook| {
            let id = hook["pluginId"].as_str().unwrap_or("");
            hook["source"] == "plugin"
                && hook["eventName"] == "postToolUse"
                && wanted.map_or_else(|| id.starts_with("codex-decision@"), |wanted| id == wanted)
        })
        .collect();
    if matching.len() != 1 {
        return Err("expected one installed Decision PostToolUse hook".into());
    }
    let hook = matching[0];
    if hook["handlerType"] != "command" {
        return Err("Decision PostToolUse is not a command hook".into());
    }
    let id = hook["pluginId"].as_str().ok_or("hook plugin ID missing")?;
    let status = match (hook["enabled"].as_bool(), hook["trustStatus"].as_str()) {
        (Some(false), _) => "disabled",
        (Some(true), Some(status @ ("trusted" | "untrusted" | "modified"))) => status,
        _ => "unknown",
    };
    Ok((id.to_owned(), status.to_owned()))
}

pub fn run(args: &[String]) -> Result<(), String> {
    let Options {
        cwd,
        plugin_id,
        codex,
        json,
    } = options(args)?;
    if !cwd.is_absolute() || !cwd.is_dir() {
        return Err("invalid working directory".into());
    }
    let mut child = Command::new(codex)
        .args(["app-server", "--listen", "stdio://"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("Codex app-server failed: {error}"))?;
    let result = (|| -> Result<Value, String> {
        let input = child.stdin.as_mut().ok_or("Codex stdin unavailable")?;
        for message in [
            json!({"method":"initialize","id":1,"params":{"clientInfo":{
                "name":"codex_decision_trust_check","title":"Codex Decision Trust Check","version":"0.1.0"}}}),
            json!({"method":"initialized","params":{}}),
            json!({"method":"hooks/list","id":2,"params":{"cwds":[cwd]}}),
        ] {
            writeln!(input, "{message}").map_err(|error| error.to_string())?;
        }
        input.flush().map_err(|error| error.to_string())?;
        let output = child.stdout.take().ok_or("Codex stdout unavailable")?;
        let (sender, receiver) = mpsc::sync_channel(1);
        std::thread::spawn(move || {
            let mut reader = BufReader::new(output.take(2_000_001));
            let mut total = 0usize;
            let answer = loop {
                let mut line = Vec::new();
                match reader.read_until(b'\n', &mut line) {
                    Ok(0) => break Err("Codex did not return hook status".into()),
                    Ok(length) => {
                        total += length;
                        if total > 2_000_000 {
                            break Err("Codex hook status response is too large".into());
                        }
                        match serde_json::from_slice::<Value>(&line) {
                            Ok(value) if value["id"] == 2 => {
                                if value.get("error").is_some() || !value["result"].is_object() {
                                    break Err("Codex could not list hooks".into());
                                }
                                break Ok(value["result"].clone());
                            }
                            Ok(_) => {}
                            Err(_) => break Err("Codex returned invalid hook JSON".into()),
                        }
                    }
                    Err(error) => break Err(format!("Codex hook read failed: {error}")),
                }
            };
            let _ = sender.send(answer);
        });
        receiver
            .recv_timeout(Duration::from_secs(30))
            .map_err(|_| "Codex did not return hook status before timeout".to_owned())?
    })();
    // A launcher can supervise a separate app-server. EOF lets both exit.
    drop(child.stdin.take());
    let deadline = Instant::now() + Duration::from_secs(1);
    while matches!(child.try_wait(), Ok(None)) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    if !matches!(child.try_wait(), Ok(Some(_))) {
        let _ = child.kill();
    }
    let _ = child.wait();
    let (id, status) = hook_status(&result?, plugin_id)?;
    if json {
        println!("{}", json!({"pluginId": id, "status": status}));
        return Ok(());
    }
    if status != "trusted" {
        return Err(format!("{id} PostToolUse is {status}. Open /hooks in Codex, review and trust it, then start a new thread."));
    }
    println!("{id} PostToolUse is trusted and enabled.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_selected_launcher_without_changing_standalone_defaults() {
        let cwd_args = ["--cwd", "workspace"].map(String::from);
        let default = options(&cwd_args).unwrap();
        assert_eq!(default.codex, Path::new("codex"));
        assert!(default.plugin_id.is_none() && !default.json);
        let args = [
            "--codex",
            "codex-vscode-history",
            "--plugin-id",
            "codex-decision@personal",
            "--json",
            "--cwd",
            "workspace",
        ]
        .map(String::from);
        let selected = options(&args).unwrap();
        assert_eq!(selected.codex, Path::new("codex-vscode-history"));
        assert_eq!(selected.plugin_id, Some("codex-decision@personal"));
        assert!(selected.json);
        for extra in [
            vec!["--codex", "../codex"],
            vec!["--codex", "--json"],
            vec!["--json", "--json"],
        ] {
            let args: Vec<_> = cwd_args
                .iter()
                .cloned()
                .chain(extra.into_iter().map(String::from))
                .collect();
            assert!(options(&args).is_err());
        }
    }

    #[test]
    fn status_requires_one_matching_command_hook() {
        let entry = json!({"data":[{"hooks":[{"source":"plugin","eventName":"postToolUse",
            "pluginId":"codex-decision@personal","handlerType":"command","enabled":true,
            "trustStatus":"trusted"}]}]});
        assert_eq!(hook_status(&entry, None).unwrap().1, "trusted");
        assert_eq!(
            hook_status(&entry, Some("codex-decision@personal"))
                .unwrap()
                .1,
            "trusted"
        );
        assert!(hook_status(&entry, Some("codex-decision@other")).is_err());
        let mut changed = entry.clone();
        for (raw, expected) in [
            ("modified", "modified"),
            ("untrusted", "untrusted"),
            ("unsupported", "unknown"),
        ] {
            changed["data"][0]["hooks"][0]["trustStatus"] = json!(raw);
            assert_eq!(hook_status(&changed, None).unwrap().1, expected);
        }
        changed["data"][0]["hooks"][0]["enabled"] = json!(false);
        assert_eq!(hook_status(&changed, None).unwrap().1, "disabled");
    }
}
