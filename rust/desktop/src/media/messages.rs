//! Worker diagnostics cross process boundaries as plain text. Restrict
//! translation to known messages and leave unknown native details intact.
use crate::style::Language;

pub(crate) fn localized(lang: Language, message: String) -> String {
    let source = message.as_str();
    let (ru, en) = match source {
        "Could not receive audio" => ("Ошибка приёма звука", "Could not receive audio"),
        "No audio received or the recording was interrupted" => (
            "Источник не передал звук или запись прервалась",
            "No audio received or the recording was interrupted",
        ),
        "Missing tracks. Available audio was saved." => (
            "Получены не все дорожки. Доступный звук сохранён.",
            "A track is missing. The available audio has been saved.",
        ),
        "Could not save audio fast enough. Recording stopped." => (
            "Не удалось сохранить звук с нужной скоростью. Запись остановлена.",
            "Recording stopped because the disk could not keep up.",
        ),
        "Recording unavailable" => ("Запись недоступна.", "Recording unavailable."),
        "Could not open the audio source." => (
            "Не удалось подключить источник звука.",
            "Could not open the audio source.",
        ),
        "Audio source did not respond" | "Timed out opening an audio source." => (
            "Источник звука не отвечает.",
            "Audio source did not respond.",
        ),
        "mic: The chosen microphone is unavailable." | "The chosen microphone is unavailable." => (
            "Выбранный микрофон недоступен.",
            "The chosen microphone is unavailable.",
        ),
        "Microphone access is required. Grant it to Resona in System Settings." => (
            "Разрешите микрофон в разделе «Настройки → Система»",
            "Allow microphone access under Settings → System",
        ),
        "Screen & System Audio Recording access is required. Grant it to Resona in System Settings." => {
            (
                "Разрешите системный звук в разделе «Настройки → Система»",
                "Allow system audio under Settings → System",
            )
        }
        "Audio unavailable" => (
            "Аудио нет на этом устройстве. Включите синхронизацию звука.",
            "Audio is missing on this device. Enable audio sync.",
        ),
        "Invalid audio chunk size" => ("Недопустимый размер фрагмента", "Invalid audio chunk size"),
        "Damaged audio chunk" => ("Повреждён фрагмент звука", "Damaged audio chunk"),
        "Model unavailable for this recording" | "Unsupported model for this operation" => (
            "Выбранная модель не подходит для этой записи.",
            "The selected model does not support this recording.",
        ),
        "Select OpenAI and add an API key to transcribe." => (
            "Выберите OpenAI и добавьте ключ для расшифровки.",
            "Select OpenAI and add an API key to transcribe.",
        ),
        "OpenAI speech settings changed" => (
            "Настройки распознавания OpenAI изменились. Повторите расшифровку.",
            "OpenAI speech settings changed. Retry transcription.",
        ),
        "Speech worker exited" => (
            "Процесс распознавания завершился. Повторите расшифровку.",
            "The speech engine stopped. Retry transcription.",
        ),
        "Local transcription did not complete" | "Speech backend unavailable" => (
            "Не удалось завершить распознавание. Повторите расшифровку.",
            "Recognition did not finish. Retry transcription.",
        ),
        "The selected model does not support this speech language" => (
            "Выбранная модель не поддерживает этот язык.",
            "The selected model does not support this language.",
        ),
        "GigaAM v3 E2E RNNT supports Russian" => (
            "GigaAM v3 E2E RNNT поддерживает русский язык.",
            "GigaAM v3 E2E RNNT supports Russian.",
        ),
        "Recording changed" => (
            "Запись изменилась. Повторите расшифровку.",
            "The recording changed. Retry transcription.",
        ),
        _ if source.starts_with("Speech model is not installed (") && source.ends_with(')') => (
            "Скачайте модель в настройках голоса и запустите расшифровку.",
            "Download a model in Voice settings and start transcription.",
        ),
        _ => {
            if let Some(detail) = source.strip_prefix("Audio storage failed: ") {
                return lang
                    .t("Не удалось сохранить звук. {}", "Audio storage failed. {}")
                    .replace("{}", detail);
            }
            return message;
        }
    };
    lang.t(ru, en).into()
}
