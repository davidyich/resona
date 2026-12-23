use gpui::{Bounds, Pixels, Size, point, px, size};
use std::path::Path;

/// Native host dimensions include the same 9 px clear margin on every side.
pub(super) const DEFAULT: Size<Pixels> = Size {
    width: px(362.),
    height: px(322.),
};
const MAXIMUM: Size<Pixels> = Size {
    width: px(1440.),
    height: px(1200.),
};

pub(super) fn grip(panel: resona_platform::Island) -> Bounds<Pixels> {
    Bounds::new(
        point(
            px((panel.left + panel.width - 32.) as f32),
            px((panel.top + panel.height - 9.) as f32),
        ),
        size(px(20.), px(6.)),
    )
}

pub(super) fn constrain(requested: Size<Pixels>, available: Size<Pixels>) -> Size<Pixels> {
    let dimension = |value: Pixels, minimum: Pixels, maximum: Pixels, room: Pixels| {
        let maximum = maximum.min(room.max(px(1.)));
        px(f32::from(value).round())
            .max(minimum.min(maximum))
            .min(maximum)
    };
    size(
        dimension(
            requested.width,
            DEFAULT.width,
            MAXIMUM.width,
            available.width,
        ),
        dimension(
            requested.height,
            DEFAULT.height,
            MAXIMUM.height,
            available.height,
        ),
    )
}

pub(super) fn read(profile: &Path) -> Size<Pixels> {
    std::fs::read(profile.join("compact-window.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<[f32; 2]>(&bytes).ok())
        .filter(|values| values.iter().all(|v| v.is_finite() && *v > 0.))
        .map(|[width, height]| constrain(size(px(width), px(height)), MAXIMUM))
        .unwrap_or(DEFAULT)
}

pub(super) fn write(profile: &Path, dimensions: Size<Pixels>) -> anyhow::Result<()> {
    let dimensions = constrain(dimensions, MAXIMUM);
    let mut file = tempfile::NamedTempFile::new_in(profile)?;
    serde_json::to_writer(
        &mut file,
        &[f32::from(dimensions.width), f32::from(dimensions.height)],
    )?;
    file.as_file().sync_all()?;
    file.persist(profile.join("compact-window.json"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resize_target_stays_inside_the_round_corner_and_below_stop() {
        for (width, height) in [(344., 304.), (602., 492.)] {
            let panel = resona_platform::Island {
                left: 9.,
                top: 9.,
                width,
                height,
                radius: 22.,
                opacity: 1.,
            };
            let target = grip(panel);
            let bottom = panel.top + height;
            assert!(f64::from(f32::from(target.top())) > bottom - 12.);
            let center = (panel.left + width - 22., bottom - 22.);
            for x in [target.left(), target.right()] {
                for y in [target.top(), target.bottom()] {
                    let dx = f64::from(f32::from(x)) - center.0;
                    let dy = f64::from(f32::from(y)) - center.1;
                    assert!(dx * dx + dy * dy < 22_f64.powi(2));
                }
            }
        }
    }

    #[test]
    fn recording_dimensions_survive_reopening_without_changing_library_settings()
    -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        assert_eq!(read(directory.path()), DEFAULT);
        let chosen = size(px(620.), px(510.));
        write(directory.path(), chosen)?;
        assert_eq!(read(directory.path()), chosen);
        let small = constrain(chosen, size(px(480.), px(410.)));
        assert_eq!(small, size(px(480.), px(410.)));
        // A temporary smaller monitor must not erase the user's chosen size.
        assert_eq!(read(directory.path()), chosen);
        assert_eq!(std::fs::read_dir(directory.path())?.count(), 1);
        Ok(())
    }

    #[test]
    fn corrupt_extreme_and_short_screen_dimensions_are_bounded() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        for bytes in ["null", "[-1,500]", "[0,0]", "broken"] {
            std::fs::write(directory.path().join("compact-window.json"), bytes)?;
            assert_eq!(read(directory.path()), DEFAULT);
        }
        std::fs::write(
            directory.path().join("compact-window.json"),
            "[99999,99999]",
        )?;
        assert_eq!(read(directory.path()), MAXIMUM);
        assert_eq!(
            constrain(DEFAULT, size(px(320.), px(240.))),
            size(px(320.), px(240.))
        );
        Ok(())
    }
}
