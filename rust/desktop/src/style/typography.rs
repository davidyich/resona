use super::{FONT, init_fonts};
use anyhow::{Context, Result, ensure};
use gpui::{Font, FontId, FontWeight, TextRun, WindowTextSystem, font, px, white};
use std::{cell::RefCell, rc::Rc};

// DirectWrite caches the ID of a glyph run by the underlying face. The
// footer uses the same face with tnum enabled, so either ID can be returned
// after its first layout. A different family, weight or style is a failure.
pub(crate) fn matches_face(ts: &WindowTextSystem, expected: &Font, id: FontId) -> bool {
    let Some(mut actual) = ts.get_font_for_id(id) else {
        return false;
    };
    if actual.features == super::tabular_numbers() {
        actual.features = Default::default();
    }
    let mut expected = expected.clone();
    if expected.features == super::tabular_numbers() {
        expected.features = Default::default();
    }
    actual == expected
}

#[test]
#[ignore = "uses the system text shaper in an interactive GPUI application"]
fn onest_metrics() -> Result<()> {
    let result = Rc::new(RefCell::new(None));
    let out = result.clone();
    gpui_platform::application().run(move |cx| {
        init_fonts(cx);
        *out.borrow_mut() = Some(check(&WindowTextSystem::new(cx.text_system().clone())));
        cx.quit();
    });
    result.take().context("missing text probe")?
}

fn check(ts: &WindowTextSystem) -> Result<()> {
    let mut measurements = vec![];
    for weight in [FontWeight::NORMAL, FontWeight::MEDIUM, FontWeight::SEMIBOLD] {
        let mut face = font(FONT);
        face.weight = weight;
        if weight == FontWeight::MEDIUM {
            face.features = super::tabular_numbers();
        }
        let id = ts.resolve_font(&face);
        ensure!(
            ts.get_font_for_id(id)
                .is_some_and(|resolved| resolved.family.as_ref() == FONT),
            "system font substitution"
        );
        let shape = |text: &'static str, pt: f32| {
            ts.layout_line(
                text,
                px(pt),
                &[TextRun {
                    len: text.len(),
                    font: face.clone(),
                    color: white(),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                }],
                None,
            )
        };
        let sample = shape("Диктовка встречи Ёж ЙуфЦщ 0123 Recording", 14.);
        ensure!(
            !sample.runs.is_empty()
                && sample
                    .runs
                    .iter()
                    .all(|run| matches_face(ts, &face, run.font_id)),
            "unexpected fallback in mixed Cyrillic and Latin label"
        );
        measurements.push(sample.width);
        if weight == FontWeight::MEDIUM {
            let timer = shape("00:00", 13.).width;
            for value in ["11:11", "23:59", "48:08"] {
                let width = shape(value, 13.).width;
                ensure!(
                    (width - timer).abs() <= px(0.1),
                    "timer shifts: {timer:?} vs {width:?} for {value}"
                );
            }
        }
        for (pt, leading) in [
            (12., 18.),
            (13., 20.),
            (14., 22.),
            (16., 24.),
            (18., 24.),
            (24., 30.),
            (34., 42.),
        ] {
            // GPUI paints from the shaped line. DirectWrite's raw font
            // descent is signed, whereas the shaped descent is a distance.
            let line = shape("ННН AAA", pt);
            let baseline = (px(leading) + line.ascent - line.descent) / 2.;
            let offset = baseline - ts.cap_height(id, px(pt)) / 2. - px(leading / 2.);
            ensure!(
                f32::from(offset).abs() <= 1.,
                "capital center offset {offset:?} at {pt}"
            );
        }
        let labels: &[(&str, f32, f32)] = if weight == FontWeight::SEMIBOLD {
            &[
                ("Как будете пользоваться Resona?", 24., 460.),
                ("How will you use Resona?", 24., 460.),
                ("Диктовка и встречи", 14., 192.),
                ("Dictation and meetings", 14., 192.),
            ]
        } else if weight == FontWeight::MEDIUM {
            &[
                ("Настройки", 14., 146.),
                ("Все записи", 14., 146.),
                ("All recordings", 14., 146.),
                ("Встречи", 13., 70.),
                ("Заметки", 13., 70.),
                ("Выжимки", 13., 70.),
                ("Summaries", 13., 74.5),
                ("Записать", 13., 92.),
                ("Record", 13., 92.),
                ("Сохранено", 13., 100.),
                ("Расшифровка · 100%", 13., 157.),
                ("Transcribing · 100%", 13., 157.),
                ("Проверьте диктовки", 13., 172.),
                ("No speech detected", 13., 172.),
            ]
        } else {
            &[
                ("Поиск по библиотеке", 14., 180.),
                ("Search library", 14., 180.),
                ("Пропустить", 13., 110.),
                ("Open library", 13., 145.),
            ]
        };
        for &(text, pt, limit) in labels {
            let width = shape(text, pt).width;
            println!("{text}: {width:?}/{limit}");
            ensure!(width <= px(limit), "label exceeds available width: {text}");
        }
    }
    println!("Onest sample 400/500/600 widths {measurements:?}");
    ensure!(
        measurements.windows(2).all(|pair| pair[0] != pair[1]),
        "font weights collapsed"
    );
    Ok(())
}
