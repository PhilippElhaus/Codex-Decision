//! Fail-open Codex PostToolUse adapter for per-line Decision judgments.

use chrono::Utc;
use codex_decision::semantic::*;
use codex_decision::{
    check_ancestors, protect_neighbors, render, source_lines, Action, BatchRecord, SourceLine,
};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use uuid::Uuid;

#[path = "decision-hook/json_limit.rs"]
mod json_limit;
use codex_decision::strict_json;

#[path = "decision-hook/runtime.rs"]
mod runtime;
use runtime::*;
#[path = "decision-hook/config.rs"]
mod config;
use config::*;
#[path = "decision-hook/shell.rs"]
mod shell;
use shell::*;
#[path = "decision-hook/routing.rs"]
mod routing;
use routing::*;
#[path = "decision-hook/sensitive.rs"]
mod sensitivity;
use sensitivity::*;
#[path = "decision-hook/context.rs"]
mod context;
use context::*;
#[path = "decision-hook/prepared_response.rs"]
mod prepared_response;
use prepared_response::*;
#[path = "decision-hook/command_result.rs"]
mod command_result;
#[path = "decision-hook/lab_result.rs"]
mod lab_result;
#[path = "decision-hook/projection.rs"]
mod projection;
use command_result::*;
use lab_result::*;
#[path = "decision-hook/lab_protection.rs"]
mod lab_protection;
use lab_protection::*;
#[path = "decision-hook/task.rs"]
mod task;
use task::*;
#[path = "decision-hook/structure.rs"]
mod structure;
use structure::*;
#[path = "decision-hook/fast_path.rs"]
mod fast_path;
use fast_path::*;
#[path = "decision-hook/replacement.rs"]
mod replacement;
use replacement::*;
#[path = "decision-hook/api.rs"]
mod api;
use api::*;
#[path = "decision-hook/storage.rs"]
mod storage;
use storage::*;
#[path = "decision-hook/private_file.rs"]
mod private_file;
#[path = "decision-hook/private_record.rs"]
mod private_record;
use private_file::*;
#[path = "decision-hook/retention.rs"]
mod retention;
use retention::*;
#[path = "decision-hook/telemetry.rs"]
mod telemetry;
use telemetry::*;
#[path = "decision-hook/snapshot.rs"]
mod snapshot;
use snapshot::*;
#[path = "decision-hook/prepared_json.rs"]
mod prepared_json;
use prepared_json::*;
#[path = "decision-hook/encoding.rs"]
mod encoding;
use encoding::*;
#[path = "decision-hook/record.rs"]
mod record;
use record::*;
#[path = "decision-hook/pipeline.rs"]
mod pipeline;
use pipeline::*;
#[path = "decision-hook/assistance_runtime.rs"]
mod assistance_runtime;
#[path = "decision-hook/failed_test.rs"]
mod failed_test;
#[path = "decision-hook/handoff.rs"]
mod handoff;
#[path = "decision-hook/hook_events.rs"]
mod hook_events;
#[path = "decision-hook/interruption.rs"]
mod interruption;
#[path = "decision-hook/lifecycle.rs"]
mod lifecycle;
#[cfg(test)]
#[path = "decision-hook/tests.rs"]
mod tests;

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--version") {
        println!("decision-hook {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if let Some(argument) = std::env::args().nth(1) {
        let result = match argument.as_str() {
            "--mcp" => assistance_runtime::mcp(),
            "--probe-provider" => return api::probe::run(),
            "--assist" | "--assistance-settings" => assistance_runtime::command(&argument),
            _ => Err("unsupported hook argument".into()),
        };
        if result.is_err() {
            eprintln!("Decision assistance could not complete; check configuration and provider availability.");
            std::process::exit(2);
        }
        return;
    }
    let answer = execute().unwrap_or_else(|error| {
        warn(format_args!(
            "Codex Decision hook skipped: {}",
            safe_hook_error(&error)
        ));
        // Errors after session parsing are recorded in that session by execute().
        json!({})
    });
    println!("{}", answer);
}
