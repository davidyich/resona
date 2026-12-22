// Shared by the pinned D3D11 and Metal backends. 8/14/28 are CSS blur
// radii, 180 is the dock mask. 201 captures an edge before its contents
// are painted and 202..208 blend that edge back into its original surface.
pub fn kind(quad: &gpui::Quad) -> Option<u32> {
    let code = quad.background.resona_effect();
    if code != 0 {
        return Some(code);
    }
    (matches!(quad.border_style, gpui::BorderStyle::Dashed)
        && quad.border_widths == Default::default()
        && quad.background
            == gpui::linear_gradient(
                180.,
                gpui::linear_color_stop(quad.border_color.opacity(0.), 0.),
                gpui::linear_color_stop(quad.border_color, 1.),
            ))
    .then_some(180)
}
