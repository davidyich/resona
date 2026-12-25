//! Main-window UI density is local to this device/profile, never a library setting.
#[cfg(all(windows, feature = "dock-filter"))]
use crate::Language;
#[cfg(all(windows, feature = "dock-filter"))]
use gpui::{Context, KeyDownEvent, Window};
use std::path::Path;

const STEPS: &[f32] = &[0.5, 0.67, 0.75, 0.8, 0.9, 1., 1.1, 1.25, 1.5, 1.75, 2.];
const FILE: &str = "ui-scale.json";

fn shortcut(current: f32, key: &gpui::Keystroke) -> Option<f32> {
    let modifiers = key.modifiers;
    if !modifiers.control || modifiers.alt || modifiers.platform || modifiers.function {
        return None;
    }
    if key.key == "0" && modifiers.shift {
        return None;
    }
    next_scale(current, &key.key)
}

fn next_scale(current: f32, key: &str) -> Option<f32> {
    match key {
        "+" | "=" => Some(
            STEPS
                .iter()
                .copied()
                .find(|s| *s > current + 0.001)
                .unwrap_or(2.),
        ),
        "-" | "_" => Some(
            STEPS
                .iter()
                .rev()
                .copied()
                .find(|s| *s < current - 0.001)
                .unwrap_or(0.5),
        ),
        "0" => Some(1.),
        _ => None,
    }
}

fn load(path: &Path) -> f32 {
    use std::io::Read;
    let path = path.join(FILE);
    if !crate::updates::regular(&path)
        .ok()
        .flatten()
        .is_some_and(|meta| meta.is_file() && meta.len() <= 64)
    {
        return 1.;
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(65).read_to_end(&mut bytes))
        .ok()
        .filter(|_| bytes.len() <= 64)
        .and_then(|_| serde_json::from_slice::<f32>(&bytes).ok())
        .filter(|s| s.is_finite() && (0.5..=2.).contains(s))
        .unwrap_or(1.)
}

fn save(path: &Path, scale: f32) -> anyhow::Result<()> {
    use std::io::Write;
    anyhow::ensure!(
        crate::updates::regular(&path.join(FILE))?.is_none_or(|meta| meta.is_file()),
        "Expected a regular UI scale preference file"
    );
    let mut file = tempfile::NamedTempFile::new_in(path)?;
    serde_json::to_writer(&mut file, &scale)?;
    file.flush()?;
    file.persist(path.join(FILE))?;
    Ok(())
}

#[cfg(all(windows, feature = "dock-filter"))]
pub(super) fn restore(path: &Path, win: &mut Window, cx: &mut gpui::App) {
    win.resona_set_ui_scale(load(path), cx);
}

#[cfg(all(windows, feature = "dock-filter"))]
pub(super) fn handle<T: 'static>(
    path: &Path,
    e: &KeyDownEvent,
    win: &mut Window,
    cx: &mut Context<T>,
    lang: Language,
    error: &mut Option<String>,
) {
    let Some(scale) = shortcut(win.resona_ui_scale(), &e.keystroke) else {
        return;
    };
    cx.stop_propagation();
    win.prevent_default();
    if scale == win.resona_ui_scale() {
        return;
    }
    win.resona_set_ui_scale(scale, cx);
    if save(path, scale).is_err() {
        *error = Some(
            lang.t(
                "Не удалось сохранить масштаб для следующего запуска.",
                "Could not save the zoom level for the next launch.",
            )
            .into(),
        );
    }
    cx.notify();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn density_shortcuts_reserve_control_without_alt_or_meta() {
        for key in ["ctrl-+", "ctrl-=", "ctrl-shift-+", "ctrl-shift-="] {
            assert_eq!(
                shortcut(1., &gpui::Keystroke::parse(key).unwrap()),
                Some(1.1),
                "{key}"
            );
        }
        for key in ["ctrl--", "ctrl-_", "ctrl-shift--", "ctrl-shift-_"] {
            assert_eq!(
                shortcut(1., &gpui::Keystroke::parse(key).unwrap()),
                Some(0.9),
                "{key}"
            );
        }
        for key in [
            "=",
            "-",
            "+",
            "0",
            "alt-ctrl-=",
            "cmd-ctrl-=",
            "ctrl-shift-0",
        ] {
            assert_eq!(
                shortcut(1., &gpui::Keystroke::parse(key).unwrap()),
                None,
                "{key}"
            );
        }
        assert_eq!(
            shortcut(2., &gpui::Keystroke::parse("ctrl-0").unwrap()),
            Some(1.)
        );
    }

    #[test]
    fn density_round_trip_and_limits() {
        let mut scale = 1.;
        while scale < 2. {
            let larger = next_scale(scale, "=").unwrap();
            assert_eq!(next_scale(larger, "-"), Some(scale));
            scale = larger;
        }
        assert_eq!(next_scale(scale, "+"), Some(2.));
        assert_eq!(next_scale(0.5, "_"), Some(0.5));
        assert_eq!(next_scale(2., "0"), Some(1.));
        assert_eq!(next_scale(1., "a"), None);
    }

    #[test]
    fn density_is_local_and_invalid_file_recovers() {
        let profile = tempfile::tempdir().unwrap();
        assert_eq!(load(profile.path()), 1.);
        save(profile.path(), 1.25).unwrap();
        assert_eq!(load(profile.path()), 1.25);
        save(profile.path(), 0.75).unwrap();
        assert_eq!(load(profile.path()), 0.75);
        for invalid in ["null", "-1", "3", "NaN", "{}"] {
            std::fs::write(profile.path().join(FILE), invalid).unwrap();
            assert_eq!(load(profile.path()), 1.);
        }
        std::fs::write(profile.path().join(FILE), format!("{}1.25", " ".repeat(65))).unwrap();
        assert_eq!(load(profile.path()), 1.);
        std::fs::remove_file(profile.path().join(FILE)).unwrap();
        std::fs::create_dir(profile.path().join(FILE)).unwrap();
        assert_eq!(load(profile.path()), 1.);
        assert!(save(profile.path(), 1.25).is_err());
    }
}
