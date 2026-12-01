//! Cursor CLI authentication, plan and advertised model catalog.

use super::{
    Authentication, AuthenticationMode, AuthenticationStatus, Evidence, MAX_CATALOG_IDS, Probe,
    ProbeOutcome, Provider, ProviderFields, ProviderReport, Reason, Surface, command_probe,
    runner::{CommandOutput, ProbeRunner},
    status_probe, version_probe,
};
use serde_json::Value;
use std::collections::BTreeSet;

const STATUS: Surface = Surface::CursorStatus;
const ABOUT: Surface = Surface::CursorAbout;
const MODELS: Surface = Surface::CursorModels;

/// Run the local status surfaces without dispatching a model.
pub fn probe(runner: &mut dyn ProbeRunner) -> ProviderReport {
    // Use the same resolved target for the version check and later probes.
    let Some(executable) = runner
        .find_executable("agent")
        .and_then(|path| path.canonicalize().ok())
    else {
        return ProviderReport::missing(Provider::Cursor);
    };
    let (version, version_probe) = version_probe(
        Surface::CursorVersion,
        runner.cursor_version(&executable),
        |text| Some(text),
    );
    if let Evidence::Unavailable { reason, source } = version {
        return ProviderReport::new(
            Provider::Cursor,
            vec![version_probe],
            ProviderFields {
                executable: Evidence::unavailable(reason, source),
                version,
                authentication: Evidence::unavailable(Reason::PrerequisiteFailed, STATUS),
                plan: Evidence::unavailable(Reason::PrerequisiteFailed, ABOUT),
                catalog: Evidence::unavailable(Reason::PrerequisiteFailed, MODELS),
                quota: Evidence::unsupported(),
            },
        );
    }
    let (status, status_probe) = command_probe(
        STATUS,
        runner.one_shot(&executable, &["status", "--format", "json"]),
        authentication,
    );
    let signed_out = matches!(&status, Ok(auth) if auth.status == AuthenticationStatus::SignedOut);
    let authentication = match status {
        Ok(auth) => Evidence::observed(auth, STATUS),
        Err(reason) => Evidence::unavailable(reason, STATUS),
    };
    let (plan, plan_probe, catalog, catalog_probe) = if signed_out {
        let (plan, plan_probe) = not_applicable(ABOUT);
        let (catalog, catalog_probe) = not_applicable(MODELS);
        (plan, plan_probe, catalog, catalog_probe)
    } else {
        let (plan, plan_probe) = command_probe(
            ABOUT,
            runner.one_shot(&executable, &["about", "--format", "json"]),
            plan,
        );
        let (models, catalog_probe) =
            command_probe(MODELS, runner.one_shot(&executable, &["models"]), catalog);
        (
            optional_field(plan, ABOUT),
            plan_probe,
            optional_field(models, MODELS),
            catalog_probe,
        )
    };
    ProviderReport::new(
        Provider::Cursor,
        vec![version_probe, status_probe, plan_probe, catalog_probe],
        ProviderFields {
            executable: Evidence::observed(true, Surface::ExecutableLookup),
            version,
            authentication,
            plan,
            catalog,
            quota: Evidence::unsupported(),
        },
    )
}

fn not_applicable<T>(surface: Surface) -> (Evidence<T>, Probe) {
    (
        Evidence::not_applicable(surface),
        status_probe(surface, ProbeOutcome::Skipped, Some(Reason::NotApplicable)),
    )
}

fn optional_field<T>(result: Result<Option<T>, Reason>, surface: Surface) -> Evidence<T> {
    match result {
        Ok(Some(value)) => Evidence::observed(value, surface),
        Ok(None) => Evidence::not_reported(surface),
        Err(reason) => Evidence::unavailable(reason, surface),
    }
}

fn json_output(output: &CommandOutput) -> Result<Value, Reason> {
    if output.exit_code != 0 {
        return Err(Reason::ExitNonzero);
    }
    let value: Value =
        serde_json::from_slice(&output.stdout).map_err(|_| Reason::InvalidResponse)?;
    if !value.is_object() {
        return Err(Reason::InvalidResponse);
    }
    Ok(value)
}

fn authentication(output: &CommandOutput) -> Result<Authentication, Reason> {
    let response = json_output(output)?;
    match (
        response["status"].as_str(),
        response["isAuthenticated"].as_bool(),
    ) {
        (Some("authenticated"), Some(true)) => Ok(Authentication {
            status: AuthenticationStatus::SignedIn,
            mode: response["userInfo"]
                .is_object()
                .then_some(AuthenticationMode::CursorAccount),
        }),
        (Some("unauthenticated"), Some(false)) => Ok(Authentication {
            status: AuthenticationStatus::SignedOut,
            mode: None,
        }),
        _ => Err(Reason::InvalidResponse),
    }
}

fn plan(output: &CommandOutput) -> Result<Option<String>, Reason> {
    let response = json_output(output)?;
    let Some(tier) = response["subscriptionTier"].as_str() else {
        return Ok(None);
    };
    let tier = tier.trim().to_ascii_lowercase();
    let recognized = match tier.as_str() {
        "hobby" | "free" | "plus" | "premium" | "super" | "pro" | "ultra" | "team" | "teams"
        | "enterprise" | "start" | "business" => Some(tier),
        "pro+" | "pro plus" | "pro_plus" => Some("pro_plus".into()),
        "teams standard" | "teams_standard" => Some("teams_standard".into()),
        "teams premium" | "teams_premium" => Some("teams_premium".into()),
        _ => None,
    };
    Ok(recognized)
}

fn catalog(output: &CommandOutput) -> Result<Option<Vec<String>>, Reason> {
    if output.exit_code != 0 {
        return Err(Reason::ExitNonzero);
    }
    let text = std::str::from_utf8(&output.stdout).map_err(|_| Reason::InvalidResponse)?;
    let mut lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
    match lines.next() {
        None => return Ok(None),
        Some("No models available" | "No models available.") if lines.next().is_none() => {
            return Ok(Some(Vec::new()));
        }
        Some("Available models" | "Available models:") => {}
        _ => return Err(Reason::InvalidResponse),
    }

    let mut raw_ids = BTreeSet::new();
    for line in lines {
        if line.starts_with("Tip:") {
            continue;
        }
        let (id, display_name) = line.split_once(" - ").ok_or(Reason::InvalidResponse)?;
        let id = id.trim();
        if display_name.is_empty() || id.is_empty() || id.chars().any(char::is_control) {
            return Err(Reason::InvalidResponse);
        }
        raw_ids.insert(id);
    }
    if raw_ids.is_empty() {
        return Ok(None);
    }
    let advertised = raw_ids.len();
    let mut ids: Vec<_> = raw_ids
        .into_iter()
        .filter(|id| public_model_id(id))
        .map(str::to_owned)
        .collect();
    let masked = (advertised - ids.len()).min(MAX_CATALOG_IDS.saturating_sub(ids.len()));
    ids.extend((1..=masked).map(|ordinal| format!("unrecognized_model_{ordinal}")));
    Ok(Some(ids))
}

fn public_model_id(id: &str) -> bool {
    let (base, options) = id
        .split_once('[')
        .map_or((id, None), |(base, options)| (base, Some(options)));
    if !matches!(
        base,
        "composer-2.5"
            | "composer-2.5-fast"
            | "grok-4.7"
            | "grok-4.7-low"
            | "grok-4.7-low-fast"
            | "grok-4.7-medium"
            | "grok-4.7-medium-fast"
            | "grok-4.7-high"
            | "grok-4.7-high-fast"
            | "grok-4.7-xhigh"
            | "grok-4.7-xhigh-fast"
            | "cursor-grok-4.6-medium"
            | "cursor-grok-4.5-medium"
            | "claude-opus-4-8"
    ) {
        return false;
    }
    options.is_none_or(|options| {
        let mut keys = BTreeSet::new();
        options.strip_suffix(']').is_some_and(|options| {
            options.split(',').all(|option| {
                option.split_once('=').is_some_and(|(key, value)| {
                    keys.insert(key)
                        && matches!(
                            (key, value),
                            ("context", "128k" | "200k" | "256k" | "500k" | "1m")
                                | ("effort", "low" | "medium" | "high" | "xhigh" | "max")
                                | ("fast", "true" | "false")
                        )
                })
            })
        })
    })
}

#[cfg(test)]
mod tests;
