//! Finite operation categories and read-only checks for interrupted turns.
use super::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Operation {
    FileEdit,
    LocalGit,
    RemotePush,
    Release,
    Service,
}

impl Operation {
    pub fn verification(self) -> (&'static str, &'static str) {
        match self {
            Self::FileEdit => (
                "inspect_diff",
                "Inspect the working-tree diff for the expected edit.",
            ),
            Self::LocalGit => (
                "inspect_history",
                "Inspect local Git status and history for the expected change.",
            ),
            Self::RemotePush => (
                "inspect_remote_ref",
                "Read the destination Git ref and compare its commit with the intended commit.",
            ),
            Self::Release => (
                "inspect_release",
                "Read the release record and compare its tag and assets with the intended release.",
            ),
            Self::Service => (
                "inspect_service",
                "Read the service status and its latest recorded transition.",
            ),
        }
    }
}

pub(super) fn questions(input: &Value) -> Result<(Value, Value), String> {
    let rows = input["operations"]
        .as_array()
        .filter(|rows| (1..=5).contains(&rows.len()))
        .ok_or("invalid recovery operations")?;
    let mut choices = serde_json::Map::new();
    for row in rows {
        let operation: Operation =
            serde_json::from_value(row.clone()).map_err(|_| "unknown recovery operation")?;
        let (key, text) = operation.verification();
        if choices.insert(key.into(), json!(text)).is_some() {
            return Err("duplicate recovery operation".into());
        }
    }
    choices.insert("review_activity".into(), json!("Review the previous tool activity when the categories alone cannot prioritize a check."));
    Ok((
        json!({"unconfirmed_operations":rows}),
        json!({"verification":{"type":"choice",
        "instructions":"Which available read-only check should come first before resuming the interrupted turn? A missing terminal result leaves effects unknown.",
        "criteria":choices}}),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_protocols_offer_only_observed_verification_choices_and_validate_the_answer() {
        let input =
            json!({"workflow":"resume_verification","operations":["remote_push","release"]});
        for protocol in [Provider::OpenAi, Provider::TypeSafe] {
            let prepared = prepare(&input, "gpt-6-luna", protocol).unwrap();
            let criteria = &prepared.request["questions"]["verification"]["criteria"];
            assert_eq!(criteria.as_object().unwrap().len(), 3);
            assert!(criteria.get("inspect_remote_ref").is_some());
            assert!(criteria.get("inspect_release").is_some());
            assert!(criteria.get("review_activity").is_some());
            let mut answer = json!({"answers":{"verification":{"type":"choice","choice":"inspect_release","confidence":0.8,
                "probabilities":{"inspect_remote_ref":0.1,"inspect_release":0.8,"review_activity":0.1}}}});
            assert_eq!(
                prepared.finish(&answer).unwrap()["verification"],
                "inspect_release"
            );
            answer["answers"]["verification"]["choice"] = json!("publish");
            assert!(prepared.finish(&answer).is_err());
        }
        for invalid in [json!([]), json!(["publish"]), json!(["release", "release"])] {
            assert!(prepare(
                &json!({"workflow":"resume_verification","operations":invalid}),
                "gpt-6-luna",
                Provider::OpenAi
            )
            .is_err());
        }
    }
}
