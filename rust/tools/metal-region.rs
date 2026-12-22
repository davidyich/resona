// Device-pixel copy rectangle shared by D3D11 and Metal. Its top-left is
// also the origin for the UV coordinates in the two blur passes.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Region {
    pub left: usize,
    pub top: usize,
    pub width: usize,
    pub height: usize,
    pub level: usize,
}

impl Region {
    pub fn clipped(
        code: u32,
        scale: f32,
        [x, y, right, bottom]: [f32; 4],
        [screen_w, screen_h]: [usize; 2],
    ) -> Option<Self> {
        if right <= 0.
            || bottom <= 0.
            || x >= screen_w as f32
            || y >= screen_h as f32
            || right <= x
            || bottom <= y
        {
            return None;
        }
        let radius = if matches!(code, 8 | 14 | 28) {
            code as f32 * scale
        } else {
            0.
        };
        let margin = (radius * 3.).ceil();
        let above = if code == 180 {
            (12. * scale).ceil()
        } else {
            margin
        };
        // Negative origins saturate to zero. Round outwards to keep the last
        // sampled texel in the copy even at noninteger layout coordinates.
        let left = (x - margin).floor() as usize;
        let top = (y - above).floor() as usize;
        let right = ((right + margin).ceil() as usize).min(screen_w);
        let bottom = ((bottom + margin).ceil() as usize).min(screen_h);
        if left >= right || top >= bottom {
            return None;
        }
        let width = right - left;
        let height = bottom - top;
        // Use 2..4 texels per sigma to avoid repeating thin
        // glyphs through the filter. Edge masks and the dock stay full size.
        let level =
            ((radius / 4.).max(1.).log2().ceil() as usize).min(width.max(height).ilog2() as usize);
        // Every mip must halve both axes exactly. A fractional 2x2 sample
        // can otherwise lock onto one phase of a fine pattern and change
        // the brightness of an entire control when scrolling one pixel.
        // Grow into the margin opposite a screen edge, never into uninitialised
        // texture memory. For full-screen copies retain all visible pixels.
        let block = 1 << level;
        let width = width.next_multiple_of(block).min(screen_w);
        let height = height.next_multiple_of(block).min(screen_h);
        Some(Self {
            left: left.min(screen_w - width),
            top: top.min(screen_h - height),
            width,
            height,
            level,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::Region;

    #[test]
    fn clipped_and_fractional_bounds_keep_all_visible_pixel_centres() {
        let target = [427, 251];
        for code in [8, 14, 28, 180, 201, 202, 208] {
            for scale in [1., 1.25, 1.5, 2.] {
                for bounds in [
                    [-30., -12., 20.25, 57.],
                    [0.8, 22.75, 96.6, 248.9],
                    [215.5, 241.15, 520.25, 304.],
                    [209., 110., 265., 245.],
                ] {
                    let r = Region::clipped(code, scale, bounds, target).unwrap();
                    for (origin, length, start, end, size) in [
                        (r.left, r.width, bounds[0], bounds[2], target[0]),
                        (r.top, r.height, bounds[1], bounds[3], target[1]),
                    ] {
                        assert!(origin + length <= size);
                        for pixel in 0..size {
                            let center = pixel as f32 + 0.5;
                            if !(start..end).contains(&center) {
                                continue;
                            }
                            let uv = (center - origin as f32) / length as f32;
                            assert!((0.0..1.0).contains(&uv));
                            let index = (uv * length as f32).floor() as usize;
                            assert_eq!(index + origin, pixel);
                        }
                    }
                }
            }
        }
        assert!(Region::clipped(28, 2., [-20., 4., -1., 50.], target).is_none());
    }

    #[test]
    fn retina_and_fractional_blur_use_the_next_coarser_mip() {
        for (code, scale, lod) in [(8, 1., 1), (8, 1.25, 2), (28, 1., 3), (28, 2., 4)] {
            let r = Region::clipped(code, scale, [180., 200., 290., 320.], [800, 600]).unwrap();
            assert_eq!(r.level, lod);
            let margin = (code as f32 * 3. * scale).ceil() as usize;
            assert_eq!((r.left, r.top), (180 - margin, 200 - margin));
            for (size, want) in [(r.width, 110 + 2 * margin), (r.height, 120 + 2 * margin)] {
                assert!(size.is_multiple_of(1 << lod));
                assert!((want..want + (1 << lod)).contains(&size));
            }
        }
        let tiny = Region::clipped(28, 2., [0., 0., 4., 4.], [1, 1]).unwrap();
        assert_eq!(tiny.level, 0);
    }

    #[test]
    fn odd_control_at_viewport_edge_keeps_a_complete_filter_kernel() {
        let region = Region::clipped(28, 1., [831., 64., 928., 98.], [1030, 748]).unwrap();
        assert_eq!((region.left, region.width), (747, 272));
        let end = Region::clipped(28, 1., [932., 64., 999., 98.], [1030, 748]).unwrap();
        assert_eq!(end.left + end.width, 1030);
        assert!(end.left <= 932 - 84 && end.width.is_multiple_of(8));
    }

    #[test]
    fn dock_reads_only_above_and_masks_read_exactly_their_band() {
        let bounds = [80., 102., 505., 214.];
        let target = [1024, 600];
        let dock = Region::clipped(180, 2., bounds, target).unwrap();
        assert_eq!(
            dock,
            Region {
                left: 80,
                top: 78,
                width: 425,
                height: 136,
                level: 0
            }
        );
        for code in 201..=208 {
            let edge = Region::clipped(code, 2., bounds, target).unwrap();
            assert_eq!(
                edge,
                Region {
                    left: 80,
                    top: 102,
                    width: 425,
                    height: 112,
                    level: 0
                }
            );
        }
    }
}
