//! Provider names, models and prompt versions shared by the library, sync
//! and UI. These helpers never copy API keys into the public model map.
use serde_json::{Value, json};

pub const PROVIDERS: [&str; 4] = ["openai", "polza", "openrouter", "deepseek"];
pub fn default_model(id: &str) -> Option<&'static str> {
    match id {
        "openai" => Some("gpt-4.1-mini"),
        "polza" | "openrouter" => Some("openai/gpt-4.1-mini"),
        "deepseek" => Some("deepseek-v4-flash"),
        _ => None,
    }
}

fn selected(v: &Value) -> &'static str {
    PROVIDERS
        .into_iter()
        .find(|&id| v == id)
        .unwrap_or("openai")
}

pub fn provider_preferences(current: &Value, patch: &Value) -> Value {
    let old = selected(&current["assistantProvider"]);
    let assistant = selected(
        patch
            .get("assistantProvider")
            .unwrap_or(&current["assistantProvider"]),
    );
    let analysis = selected(patch.get("provider").unwrap_or(&current["provider"]));
    let mut next = json!({"provider":analysis,"assistantProvider":assistant});
    for id in PROVIDERS {
        for field in ["models", "assistantModels"] {
            // β16 migrates the previously selected legacy scalar before
            // merging per-provider edits and selecting the next chat model.
            let scalar = (field == "assistantModels" && id == old)
                .then(|| current["assistantModel"].as_str())
                .flatten();
            let value = patch[field][id]
                .as_str()
                .or(scalar)
                .or_else(|| current[field][id].as_str())
                .or_else(|| default_model(id))
                .unwrap();
            next[field][id] = value.into();
        }
    }
    if let Some(model) = patch["assistantModel"].as_str() {
        next["assistantModels"][assistant] = model.into();
    }
    next["assistantModel"] = next["assistantModels"][assistant].clone();
    next
}

const DEFAULT_EN: &str = "Write a concise meeting summary in English. Lead with the outcome. Include only decisions, open questions, and concrete next steps supported by the transcript. For each task, include the owner and deadline only when stated. Preserve names and technical terms. Omit empty sections, small talk, and speculation.";
const DEFAULT_RU: &str = "Составь короткую выжимку по-русски. Начни с результата. Включи только решения, открытые вопросы и конкретные следующие шаги, подтверждённые расшифровкой. Укажи ответственных и сроки, если их назвали. Сохрани имена и технические термины. Опусти пустые разделы, разговоры не по делу и догадки.";
const LEGACY_EN: &str = "Create a concise summary in English. Start with the main outcome. List decisions, open questions and next steps separately. Include task owners and deadlines when mentioned. Preserve names and technical terms. Do not invent facts.";
const LEGACY_RU: &str = "Составь короткую выжимку по-русски. Начни с главного результата. Отдельно перечисли решения, открытые вопросы и следующие шаги. Для задач укажи ответственных и сроки, если их назвали. Сохрани имена и английские термины. Не добавляй факты, которых нет в записи.";

pub fn default_summary_prompt(lang: &str) -> &'static str {
    if lang == "ru" { DEFAULT_RU } else { DEFAULT_EN }
}

pub fn default_analysis_prompt(lang: &str) -> &'static str {
    if lang == "ru" {
        "Проанализируй запись целиком. Выдели главный результат, решения, открытые вопросы и конкретные следующие шаги, подтверждённые записью. Сохрани имена, технические термины и важный контекст. Указывай ответственных и сроки только тогда, когда они названы. Не выдумывай факты."
    } else {
        "Analyze the recording as a whole. Identify its main outcome, decisions, open questions, and concrete next steps supported by the recording. Preserve names, technical terms, and important context. Include task owners and deadlines only when stated. Do not invent facts."
    }
}

pub fn is_default_summary_prompt(prompt: &str) -> bool {
    matches!(prompt, DEFAULT_EN | DEFAULT_RU | LEGACY_EN | LEGACY_RU)
}

pub fn summary_prompt(settings: &Value) -> &str {
    let lang = settings["uiLanguage"].as_str().unwrap_or("en");
    settings["summaryPrompt"]
        .as_str()
        .filter(|s| !is_default_summary_prompt(s))
        .unwrap_or_else(|| default_summary_prompt(lang))
}
