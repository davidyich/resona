//! Device-local preferences for an explicitly authorized Electron transition.
//!
//! The caller must establish the exact local Electron profile and authenticate
//! its protected library before calling this module. Folder imports and remote
//! snapshots must keep using the ordinary, credential-free import preferences.
//! This module only transforms settings in memory. The caller must retain the
//! source library's storage protection when it writes the staged copy.
use crate::{Error, Result, providers::PROVIDERS};
use serde_json::{Value, json};

fn text(value: &Value, limit: usize) -> Option<&str> {
    value
        .as_str()
        .filter(|s| s.encode_utf16().count() <= limit && !s.chars().any(char::is_control))
}

fn credential(value: &Value) -> Option<&str> {
    let token = value.as_str()?.trim();
    (!token.is_empty() && token.len() <= 16_384 && token.bytes().all(|b| b.is_ascii_graphic()))
        .then_some(token)
}

fn password(value: &Value) -> Option<&str> {
    value
        .as_str()
        .filter(|s| !s.trim().is_empty() && s.encode_utf16().count() <= 4096)
}

fn provider(value: &Value) -> Option<&str> {
    value.as_str().filter(|id| PROVIDERS.contains(id))
}

fn available(settings: &Value, selected: &Value) -> bool {
    provider(selected).is_some_and(|id| credential(&settings["keys"][id]).is_some())
}

/// Supplement already filtered import preferences with local authorization.
/// Never add this allowlist to `portable_settings` or `sanitize_settings`.
pub(super) fn restore(settings: &mut Value, source: &Value, protected: bool) -> Result<()> {
    if !settings.is_object() || !source.is_object() {
        return Err(Error::Inconsistent);
    }
    // Replace the credential map rather than merging arbitrary source fields.
    settings["keys"] = json!({});
    for id in PROVIDERS {
        if let Some(key) = credential(&source["keys"][id]) {
            settings["keys"][id] = key.into();
        }
    }
    restore_connection(settings, source);

    // These controls belong to this same device, not to a sync snapshot. The
    // desktop retains responsibility for native shortcut normalization and
    // collision checks, including conversion of earlier shortcut spellings.
    for field in ["hotkey", "handsFreeHotkey", "micId"] {
        if let Some(value) = text(&source[field], if field == "micId" { 1024 } else { 128 }) {
            settings[field] = value.into();
        }
    }
    for field in ["listen", "modelsReviewed", "onboarded"] {
        if source[field].is_boolean() {
            settings[field] = source[field].clone();
        }
    }
    for action in ["start", "pause", "stop"] {
        if let Some(value) = text(&source["meetingKeys"][action], 128) {
            settings["meetingKeys"][action] = value.into();
        }
    }
    if matches!(
        source["notificationSeconds"].as_str(),
        Some("5" | "10" | "20")
    ) {
        settings["notificationSeconds"] = source["notificationSeconds"].clone();
    }
    settings["markdownObjects"] = (!protected && source["markdownObjects"] == true).into();

    // The ordinary import keeps automatic cloud work off because it carries
    // no credentials. Restore only work that was enabled with a supported
    // provider and a usable key on this very device.
    for (flag, selected, model) in [
        ("dictationCleanup", "cleanupProvider", Some("cleanupModel")),
        ("autoIndex", "provider", None),
        (
            "assistantEnabled",
            "assistantProvider",
            Some("assistantModel"),
        ),
    ] {
        if let Some(enabled) = source[flag].as_bool() {
            let selected = source.get(selected).unwrap_or(&settings[selected]);
            settings[flag] = (enabled
                && available(settings, selected)
                && model.is_none_or(|field| {
                    settings[field]
                        .as_str()
                        .is_some_and(|s| !s.trim().is_empty())
                }))
            .into();
        }
    }
    if let Some(enabled) = source["autoTranscribe"].as_bool() {
        settings["autoTranscribe"] = (enabled
            && (settings["meeting"] != "openai"
                || credential(&settings["keys"]["openai"]).is_some()))
        .into();
    }
    restore_schedules(settings, source);
    restore_recipes(settings, source);
    Ok(())
}

fn restore_connection(settings: &mut Value, source: &Value) {
    let Some(token) = credential(&source["keys"]["token"]) else {
        return;
    };
    let Some(repo) = source["repo"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return;
    };
    let kind = match source.get("syncProvider") {
        None => "github", // Earlier Electron versions only supported GitHub.
        Some(Value::String(kind)) => kind.as_str(),
        _ => return,
    };
    let (kind, repo, endpoint) = match kind {
        "github" => {
            let Ok(repo) = crate::sync::repository(repo) else {
                return;
            };
            ("github", repo, String::new())
        }
        "cloudflare" => {
            let Some(endpoint) = source["syncEndpoint"].as_str().map(str::trim) else {
                return;
            };
            if !crate::sync::Cloudflare::valid_endpoint(endpoint, repo) {
                return;
            }
            let Ok(url) = url::Url::parse(endpoint) else {
                return;
            };
            (
                "cloudflare",
                repo.to_owned(),
                url.origin().ascii_serialization(),
            )
        }
        _ => return,
    };
    let encrypted = source["encrypted"] != false;
    let passphrase = password(&source["keys"]["passphrase"]);
    settings["syncProvider"] = kind.into();
    settings["repo"] = repo.into();
    settings["syncEndpoint"] = endpoint.into();
    settings["keys"]["token"] = token.into();
    settings["encrypted"] = encrypted.into();
    if encrypted && let Some(passphrase) = passphrase {
        settings["keys"]["passphrase"] = passphrase.into();
    }
    settings["audio"] = (source["audio"] == true).into();
    let minutes = source["syncMinutes"]
        .as_u64()
        .filter(|n| matches!(n, 2 | 5 | 10 | 1440));
    settings["syncMinutes"] = minutes.unwrap_or(2).into();
    settings["autoSync"] = (source["autoSync"] == true
        && (!encrypted || passphrase.is_some())
        && (source["syncMinutes"].is_null() || minutes.is_some()))
    .into();
    settings.as_object_mut().unwrap().remove("importedArchive");
}

fn timestamp(value: &Value) -> Option<i64> {
    value
        .as_i64()
        .filter(|n| (-crate::entry::MAX_SAFE..=crate::entry::MAX_SAFE).contains(n))
}

fn restore_schedules(settings: &mut Value, source: &Value) {
    for period in ["daily", "weekly"] {
        let saved = &source["schedules"][period];
        let Some(enabled) = saved["enabled"].as_bool() else {
            continue;
        };
        let Some(since) = timestamp(&saved["since"]) else {
            continue;
        };
        let current = &settings["schedules"][period];
        // All executable schedule fields must have survived the existing
        // shared validator. Do not re-enable a partially filtered schedule.
        let complete = ["provider", "model", "prompt", "time", "weekday"]
            .iter()
            .all(|&field| !saved[field].is_null() && current[field] == saved[field])
            && saved
                .get("effort")
                .is_none_or(|value| current.get("effort") == Some(value));
        let enabled = enabled
            && complete
            && available(settings, &saved["provider"])
            && saved["model"]
                .as_str()
                .is_some_and(|s| !s.trim().is_empty());
        if current.is_object() {
            settings["schedules"][period]["enabled"] = enabled.into();
            settings["schedules"][period]["since"] = since.into();
        }
    }
}

fn time(value: &Value) -> bool {
    value.as_str().is_some_and(|s| {
        matches!(
            s.as_bytes(),
            [b'0'..=b'1', b'0'..=b'9', b':', b'0'..=b'5', b'0'..=b'9']
                | [b'2', b'0'..=b'3', b':', b'0'..=b'5', b'0'..=b'9']
        )
    })
}

fn run_key(value: &Value, id: &str) -> bool {
    let Some(suffix) = value
        .as_str()
        .and_then(|s| s.strip_prefix(id))
        .and_then(|s| s.strip_prefix('/'))
    else {
        return false;
    };
    let Some(date) = suffix
        .strip_prefix("daily/")
        .or_else(|| suffix.strip_prefix("weekly/"))
    else {
        return false;
    };
    date.len() == 10
        && date.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 4 | 7) {
                b == b'-'
            } else {
                b.is_ascii_digit()
            }
        })
}

fn executable_recipe(value: &Value) -> bool {
    let nonempty = |field: &str, limit| {
        value[field]
            .as_str()
            .is_some_and(|s| !s.trim().is_empty() && s.encode_utf16().count() <= limit)
    };
    value["range"] == "relative"
        && nonempty("title", 120)
        && nonempty("prompt", 6000)
        && value["days"]
            .as_u64()
            .is_some_and(|n| (1..=366).contains(&n))
        && value["from"].is_string()
        && value["to"].is_string()
        && value["types"].as_array().is_some_and(|types| {
            (1..=200).contains(&types.len())
                && types.iter().all(|kind| {
                    kind.as_str().is_some_and(|kind| {
                        matches!(
                            kind,
                            "meeting"
                                | "note"
                                | "person"
                                | "term"
                                | "project"
                                | "task"
                                | "fact"
                                | "file"
                                | "link"
                                | "custom"
                        ) || (kind.starts_with("custom:")
                            && (8..=67).contains(&kind.encode_utf16().count())
                            && crate::normalize_topic_text(kind) == kind)
                    })
                })
        })
}

fn restore_recipes(settings: &mut Value, source: &Value) {
    let assistant =
        settings["assistantEnabled"] == true && available(settings, &settings["assistantProvider"]);
    let Some(saved) = source["recipes"]
        .as_array()
        .filter(|recipes| recipes.len() <= 50)
    else {
        return;
    };
    let Some(recipes) = settings["recipes"].as_array_mut() else {
        return;
    };
    let mut runs = json!({});
    for recipe in recipes {
        let Some(id) = recipe["id"]
            .as_str()
            .filter(|id| crate::entry::uuid(id))
            .map(str::to_owned)
        else {
            continue;
        };
        let mut matches = saved.iter().filter(|value| value["id"] == id);
        let Some(original) = matches.next() else {
            continue;
        };
        if matches.next().is_some() {
            continue;
        }
        let Some(since) = timestamp(&original["since"]).filter(|n| *n >= 0) else {
            continue;
        };
        if !time(&original["time"])
            || !original["weekday"].as_u64().is_some_and(|n| n <= 6)
            || ![
                "title", "prompt", "types", "range", "days", "from", "to", "time", "weekday",
            ]
            .iter()
            .all(|&field| recipe[field] == original[field])
        {
            continue;
        }
        let repeat = original["repeat"].as_str().filter(|repeat| {
            *repeat == "manual"
                || (assistant
                    && executable_recipe(original)
                    && matches!(*repeat, "daily" | "weekly"))
        });
        if let Some(repeat) = repeat {
            recipe["repeat"] = repeat.into();
            recipe["since"] = since.into();
        }
        let previous = &source["recipeRuns"][&id];
        if run_key(previous, &id) {
            runs[&id] = previous.clone();
        }
    }
    settings["recipeRuns"] = runs;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filtered(source: &Value, protected: bool) -> Result<Value> {
        super::super::import_settings(
            &json!({"hotkey":"Fn", "cliEnabled":false}),
            source,
            protected,
        )
    }

    #[test]
    fn trusted_transition_keeps_device_controls_cloud_preferences_and_secrets_local() -> Result<()>
    {
        for protected in [false, true] {
            let source = json!({
                "keys":{"openai":"synthetic-openai", "polza":"synthetic-polza", "deepseek":"synthetic-deepseek", "openrouter":"synthetic-openrouter", "token":"synthetic-github", "passphrase":"  synthetic archive password  ", "unknown":"never"},
                "repo":"https://github.com/Owner/Archive.git", "autoSync":true,
                "audio":true, "syncMinutes":10, "encrypted":true,
                "provider":"polza", "autoIndex":true, "assistantProvider":"deepseek",
                "assistantModel":"deepseek-model", "assistantEnabled":true,
                "cleanupProvider":"openrouter", "cleanupModel":"cleanup-model", "dictationCleanup":true,
                "meeting":"openai", "autoTranscribe":true, "dictation":"gigaam4", "dictationInsertion":"animated",
                "hotkey":"Control+Meta", "handsFreeHotkey":"Alt+KeyD",
                "meetingKeys":{"start":"Control+Shift+R", "pause":"Control+Shift+P", "stop":"Control+Shift+S", "hidden":"never"},
                "listen":false, "micId":"synthetic-microphone", "notificationSeconds":"10",
                "onboarded":true, "modelsReviewed":true, "markdownObjects":true,
                "cliEnabled":true, "cliToken":"never", "installation":{"secret":"never"}, "unknown":"never"
            });
            let before = source.clone();
            let mut settings = filtered(&source, protected)?;
            restore(&mut settings, &source, protected)?;
            assert_eq!(source, before);
            assert_eq!(settings["repo"], "owner/archive");
            assert_eq!(settings["keys"]["token"], source["keys"]["token"]);
            assert_eq!(settings["keys"]["passphrase"], source["keys"]["passphrase"]);
            for id in PROVIDERS {
                assert_eq!(settings["keys"][id], source["keys"][id]);
            }
            for flag in [
                "autoSync",
                "audio",
                "dictationCleanup",
                "autoIndex",
                "assistantEnabled",
                "autoTranscribe",
            ] {
                assert_eq!(settings[flag], true, "{flag}");
            }
            for field in [
                "hotkey",
                "handsFreeHotkey",
                "micId",
                "listen",
                "notificationSeconds",
                "dictation",
                "dictationInsertion",
                "onboarded",
                "modelsReviewed",
            ] {
                assert_eq!(settings[field], source[field], "{field}");
            }
            assert_eq!(settings["markdownObjects"], !protected);
            for field in ["cliToken", "installation", "unknown"] {
                assert!(settings.get(field).is_none());
            }
            assert_ne!(settings["cliEnabled"], true);
            assert!(settings["keys"].get("unknown").is_none());
            assert!(settings["meetingKeys"].get("hidden").is_none());
            assert!(settings.get("importedArchive").is_none());
            let public = crate::sync::portable_settings(&settings).to_string();
            for secret in source["keys"]
                .as_object()
                .unwrap()
                .values()
                .filter_map(Value::as_str)
            {
                assert!(!public.contains(secret));
            }
            assert!(!public.contains("owner/archive"));
        }
        Ok(())
    }

    #[test]
    fn only_supported_previous_sync_connections_receive_credentials() -> Result<()> {
        for (provider, repo, endpoint, accepted) in [
            (
                "cloudflare",
                "my_archive",
                "https://sync.example.test/",
                true,
            ),
            (
                "cloudflare",
                "my_archive",
                "http://sync.example.test",
                false,
            ),
            (
                "cloudflare",
                "my_archive",
                "https://user:password@sync.example.test",
                false,
            ),
            (
                "cloudflare",
                "my_archive",
                "https://sync.example.test/path",
                false,
            ),
            (
                "cloudflare",
                "my_archive",
                "https://sync.example.test/?token=secret",
                false,
            ),
            (
                "cloudflare",
                "../archive",
                "https://sync.example.test",
                false,
            ),
            (
                "github",
                "owner/archive",
                "https://ignored.example.test",
                true,
            ),
            (
                "github",
                "https://other.example.test/owner/archive",
                "",
                false,
            ),
            (
                "future-provider",
                "owner/archive",
                "https://sync.example.test",
                false,
            ),
        ] {
            let source = json!({"syncProvider":provider,"repo":repo,"syncEndpoint":endpoint,
                "encrypted":false,"autoSync":true,"audio":true,"keys":{"token":"synthetic-token"}});
            let mut settings = filtered(&source, false)?;
            restore(&mut settings, &source, false)?;
            assert_eq!(settings["autoSync"], accepted, "{provider}: {endpoint}");
            assert_eq!(settings["keys"].get("token").is_some(), accepted);
            if accepted && provider == "github" {
                assert_eq!(settings["syncEndpoint"], "");
            }
            if accepted && provider == "cloudflare" {
                assert_eq!(settings["syncEndpoint"], "https://sync.example.test");
            }
        }
        Ok(())
    }

    #[test]
    fn malformed_or_missing_credentials_never_enable_automatic_cloud_work() -> Result<()> {
        for token in [
            Value::Null,
            json!(""),
            json!("invalid\nheader"),
            json!({"value":"synthetic"}),
        ] {
            let source = json!({"keys":{"token":token,"openai":token},"repo":"owner/archive",
                "autoSync":true,"autoIndex":true,"provider":"openai","meeting":"openai","autoTranscribe":true,
                "assistantEnabled":true,"assistantProvider":"openai","dictationCleanup":true,"cleanupProvider":"openai"});
            let mut settings = filtered(&source, true)?;
            restore(&mut settings, &source, true)?;
            for flag in [
                "autoSync",
                "autoIndex",
                "assistantEnabled",
                "dictationCleanup",
                "autoTranscribe",
            ] {
                assert_eq!(settings[flag], false, "{flag}");
            }
            assert!(settings["keys"].get("token").is_none());
        }
        let source = json!({"repo":"owner/archive","keys":{"token":"synthetic"},"autoSync":true,"encrypted":true});
        let mut settings = filtered(&source, false)?;
        restore(&mut settings, &source, false)?;
        assert_eq!(settings["repo"], "owner/archive");
        assert_eq!(settings["keys"]["token"], "synthetic");
        assert_eq!(settings["autoSync"], false);
        Ok(())
    }

    #[test]
    fn inactive_and_incomplete_connections_do_not_gain_authorization() -> Result<()> {
        for (provider, minutes, expected_token) in [
            (json!("github"), json!(5), true),
            (json!("github"), json!(0), true),
            (json!(123), json!(5), false),
            (Value::Null, json!(5), false),
        ] {
            let source = json!({"syncProvider":provider,"syncMinutes":minutes,
                "repo":"owner/archive","keys":{"token":"synthetic"},"autoSync":false,"encrypted":false});
            let mut settings = filtered(&source, false)?;
            restore(&mut settings, &source, false)?;
            assert_eq!(settings["autoSync"], false);
            assert_eq!(settings["keys"].get("token").is_some(), expected_token);
        }
        let source = json!({"repo":"owner/archive","keys":{"token":"synthetic"},
            "autoSync":true,"encrypted":false,"syncMinutes":0});
        let mut settings = filtered(&source, false)?;
        restore(&mut settings, &source, false)?;
        assert_eq!(settings["autoSync"], false);
        Ok(())
    }

    #[test]
    fn saved_schedules_and_recipe_run_guards_survive_the_transition() -> Result<()> {
        let id = "002beea2-f52a-4cf4-b183-121875f722cd";
        let source = json!({
            "keys":{"openai":"synthetic"}, "assistantProvider":"openai", "assistantEnabled":true,"assistantModel":"model",
            "schedules":{"daily":{"enabled":true,"since":123456,"provider":"openai","model":"model","prompt":"summary","time":"18:00","weekday":5}},
            "recipes":[{"id":id,"title":"Weekly recap","prompt":"Summarize","types":["meeting"],"range":"relative","days":7,"from":"","to":"","repeat":"weekly","time":"18:00","weekday":5,"since":123456,"unknown":"never"}],
            "recipeRuns":{(id):format!("{id}/weekly/2026-12-20"),"unrelated":"never"}
        });
        let mut settings = filtered(&source, true)?;
        assert_eq!(settings["schedules"]["daily"]["enabled"], false);
        assert_eq!(settings["recipes"][0]["repeat"], "manual");
        restore(&mut settings, &source, true)?;
        assert_eq!(settings["schedules"]["daily"]["enabled"], true);
        assert_eq!(settings["schedules"]["daily"]["since"], 123456);
        assert_eq!(settings["recipes"][0]["repeat"], "weekly");
        assert_eq!(settings["recipes"][0]["since"], 123456);
        assert_eq!(settings["recipeRuns"][id], source["recipeRuns"][id]);
        assert!(settings["recipes"][0].get("unknown").is_none());
        assert!(settings["recipeRuns"].get("unrelated").is_none());
        let mut invalid = source.clone();
        invalid["schedules"]["daily"]["time"] = "99:99".into();
        invalid["recipes"][0]["time"] = "99:99".into();
        let mut settings = filtered(&invalid, true)?;
        restore(&mut settings, &invalid, true)?;
        assert_ne!(settings["schedules"]["daily"]["enabled"], true);
        assert_eq!(settings["recipes"][0]["repeat"], "manual");
        for (field, invalid_value) in [
            ("days", json!(0)),
            ("title", json!("")),
            ("prompt", json!("")),
            ("types", json!(["unsupported-type"])),
        ] {
            let mut invalid = source.clone();
            invalid["recipes"][0][field] = invalid_value;
            let mut settings = filtered(&invalid, true)?;
            restore(&mut settings, &invalid, true)?;
            assert_eq!(settings["recipes"][0]["repeat"], "manual", "{field}");
        }
        Ok(())
    }

    #[test]
    fn invalid_roots_fail_without_modifying_settings() {
        let mut settings = json!({"untouched":true});
        let before = settings.clone();
        assert!(restore(&mut settings, &Value::Null, false).is_err());
        assert_eq!(settings, before);
    }
}
