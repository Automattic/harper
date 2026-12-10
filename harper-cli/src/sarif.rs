use std::collections::BTreeMap;

use serde::Serialize;

pub const SARIF_SCHEMA: &str = "https://raw.githubusercontent.com/oasis-tcs/sarif-spec/main/sarif-2.1/schema/sarif-schema-2.1.0.json";
pub const SARIF_VERSION: &str = "2.1.0";

pub struct SarifLint {
    pub rule: String,
    pub kind: String,
    pub message: String,
    pub start_line: usize,
    pub start_column: usize,
    pub end_line: usize,
    pub end_column: usize,
}

pub struct SarifFileResult {
    pub file: String,
    pub lints: Vec<SarifLint>,
    pub error: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SarifLog {
    #[serde(rename = "$schema")]
    pub schema: &'static str,
    pub version: &'static str,
    pub runs: Vec<SarifRun>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SarifRun {
    pub tool: SarifTool,
    pub results: Vec<SarifResult>,
    pub invocations: Vec<SarifInvocation>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SarifTool {
    pub driver: SarifDriver,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SarifDriver {
    pub name: &'static str,
    pub version: &'static str,
    pub information_uri: &'static str,
    pub rules: Vec<SarifReportingDescriptor>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SarifReportingDescriptor {
    pub id: String,
    pub short_description: SarifMessage,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SarifResult {
    pub rule_id: String,
    pub rule_index: usize,
    pub level: &'static str,
    pub message: SarifMessage,
    pub locations: Vec<SarifLocation>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SarifMessage {
    pub text: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SarifLocation {
    pub physical_location: SarifPhysicalLocation,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SarifPhysicalLocation {
    pub artifact_location: SarifArtifactLocation,
    pub region: SarifRegion,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SarifArtifactLocation {
    pub uri: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SarifRegion {
    pub start_line: usize,
    pub start_column: usize,
    pub end_line: usize,
    pub end_column: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SarifInvocation {
    pub execution_successful: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tool_execution_notifications: Vec<SarifNotification>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SarifNotification {
    pub level: &'static str,
    pub message: SarifMessage,
}

pub fn normalize_sarif_uri(path: &str) -> String {
    let forward = path.replace('\\', "/");
    forward.strip_prefix("./").unwrap_or(&forward).to_string()
}

pub fn build_sarif_report(file_results: &[SarifFileResult]) -> SarifLog {
    let mut rule_map: BTreeMap<String, String> = BTreeMap::new();
    for file_result in file_results {
        for lint in &file_result.lints {
            rule_map
                .entry(lint.rule.clone())
                .or_insert_with(|| lint.kind.clone());
        }
    }

    let mut rule_indices: BTreeMap<String, usize> = BTreeMap::new();
    let mut rules = Vec::with_capacity(rule_map.len());
    for (idx, (id, kind)) in rule_map.into_iter().enumerate() {
        rule_indices.insert(id.clone(), idx);
        rules.push(SarifReportingDescriptor {
            id,
            short_description: SarifMessage { text: kind },
        });
    }

    let mut results = Vec::new();
    let mut notifications = Vec::new();

    for file_result in file_results {
        if let Some(err) = &file_result.error {
            notifications.push(SarifNotification {
                level: "error",
                message: SarifMessage {
                    text: format!("{}: {err}", file_result.file),
                },
            });
        }

        let uri = normalize_sarif_uri(&file_result.file);
        for lint in &file_result.lints {
            let rule_index = rule_indices[&lint.rule];
            results.push(SarifResult {
                rule_id: lint.rule.clone(),
                rule_index,
                level: "warning",
                message: SarifMessage {
                    text: lint.message.clone(),
                },
                locations: vec![SarifLocation {
                    physical_location: SarifPhysicalLocation {
                        artifact_location: SarifArtifactLocation { uri: uri.clone() },
                        region: SarifRegion {
                            start_line: lint.start_line,
                            start_column: lint.start_column,
                            end_line: lint.end_line,
                            end_column: lint.end_column,
                        },
                    },
                }],
            });
        }
    }

    let invocation = SarifInvocation {
        execution_successful: notifications.is_empty(),
        tool_execution_notifications: notifications,
    };

    SarifLog {
        schema: SARIF_SCHEMA,
        version: SARIF_VERSION,
        runs: vec![SarifRun {
            tool: SarifTool {
                driver: SarifDriver {
                    name: "harper-cli",
                    version: env!("CARGO_PKG_VERSION"),
                    information_uri: "https://writewithharper.com",
                    rules,
                },
            },
            results,
            invocations: vec![invocation],
        }],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_results_produce_valid_sarif_log() {
        let log = build_sarif_report(&[]);
        let json = serde_json::to_value(&log).unwrap();

        assert_eq!(json["$schema"], SARIF_SCHEMA);
        assert_eq!(json["version"], "2.1.0");
        assert_eq!(json["runs"][0]["tool"]["driver"]["name"], "harper-cli");
        assert_eq!(
            json["runs"][0]["tool"]["driver"]["rules"],
            serde_json::json!([])
        );
        assert_eq!(json["runs"][0]["results"], serde_json::json!([]));
        assert_eq!(
            json["runs"][0]["invocations"][0]["executionSuccessful"],
            true
        );
    }

    #[test]
    fn deduplicates_rules_and_normalizes_uris() {
        let report = build_sarif_report(&[
            SarifFileResult {
                file: r".\docs\intro.md".to_string(),
                lints: vec![
                    SarifLint {
                        rule: "SpellCheck".to_string(),
                        kind: "Spelling".to_string(),
                        message: "Did you mean to spell `teh` this way?".to_string(),
                        start_line: 1,
                        start_column: 5,
                        end_line: 1,
                        end_column: 8,
                    },
                    SarifLint {
                        rule: "RepeatedWords".to_string(),
                        kind: "Repetition".to_string(),
                        message: "Did you mean to repeat this word?".to_string(),
                        start_line: 2,
                        start_column: 1,
                        end_line: 2,
                        end_column: 8,
                    },
                ],
                error: None,
            },
            SarifFileResult {
                file: r"docs\guide.md".to_string(),
                lints: vec![SarifLint {
                    rule: "SpellCheck".to_string(),
                    kind: "Spelling".to_string(),
                    message: "Unknown word".to_string(),
                    start_line: 3,
                    start_column: 10,
                    end_line: 3,
                    end_column: 15,
                }],
                error: None,
            },
        ]);

        let json = serde_json::to_value(&report).unwrap();
        let rules = json["runs"][0]["tool"]["driver"]["rules"]
            .as_array()
            .unwrap();
        assert_eq!(rules.len(), 2);
        // Sorted alphabetically by rule ID: RepeatedWords (0), SpellCheck (1)
        assert_eq!(rules[0]["id"], "RepeatedWords");
        assert_eq!(rules[1]["id"], "SpellCheck");

        let results = json["runs"][0]["results"].as_array().unwrap();
        assert_eq!(results.len(), 3);
        assert_eq!(results[0]["ruleId"], "SpellCheck");
        assert_eq!(results[0]["ruleIndex"], 1);
        assert_eq!(
            results[0]["locations"][0]["physicalLocation"]["artifactLocation"]["uri"],
            "docs/intro.md"
        );
        assert_eq!(
            results[0]["locations"][0]["physicalLocation"]["region"],
            serde_json::json!({
                "startLine": 1,
                "startColumn": 5,
                "endLine": 1,
                "endColumn": 8
            })
        );
        assert_eq!(results[1]["ruleIndex"], 0);
        assert_eq!(
            results[2]["locations"][0]["physicalLocation"]["artifactLocation"]["uri"],
            "docs/guide.md"
        );
    }

    #[test]
    fn records_file_errors_in_invocations() {
        let report = build_sarif_report(&[SarifFileResult {
            file: "missing.md".to_string(),
            lints: vec![],
            error: Some("No such file or directory".to_string()),
        }]);

        let json = serde_json::to_value(&report).unwrap();
        assert_eq!(
            json["runs"][0]["invocations"][0]["executionSuccessful"],
            false
        );
        assert_eq!(
            json["runs"][0]["invocations"][0]["toolExecutionNotifications"][0]["level"],
            "error"
        );
        assert_eq!(
            json["runs"][0]["invocations"][0]["toolExecutionNotifications"][0]["message"]["text"],
            "missing.md: No such file or directory"
        );
    }
}
