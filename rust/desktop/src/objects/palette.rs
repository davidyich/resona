use super::*;
use crate::style::Palette;

#[derive(Clone, Copy)]
pub(super) struct ObjectCardColors {
    pub(super) fill: Hsla,
    pub(super) hover: Hsla,
    pub(super) badge: Hsla,
    pub(super) glyph: Hsla,
}

impl ObjectCardColors {
    fn new(p: Palette, color: Hsla) -> Self {
        let dark = p.ink.l > 0.5;
        let fill = p.secondary;
        Self {
            fill,
            hover: if p.glass {
                p.active
            } else {
                fill.blend(p.ink.opacity(if dark { 0.08 } else { 0.055 }))
            },
            badge: color.opacity(if dark { 0.20 } else { 0.15 }),
            glyph: p.ink.blend(color.opacity(if dark { 0.42 } else { 0.55 })),
        }
    }

    pub(super) fn focus(p: Palette, button: Stateful<Div>) -> Stateful<Div> {
        button.focus_visible(move |style| {
            style.bg(transparent_black()).shadow(vec![
                BoxShadow::new(px(0.), px(0.), p.accent)
                    .spread_radius(px(1.))
                    .inset(),
            ])
        })
    }

    pub(super) fn reveal(button: Stateful<Div>, group: &'static str) -> Stateful<Div> {
        button
            .opacity(0.)
            .group_hover(group, |style| style.opacity(1.))
            .focus(|style| style.opacity(1.))
    }
}

impl Resona {
    pub(super) fn object_card_colors(&self, topic: Option<&Value>) -> ObjectCardColors {
        let color = topic.map_or("gray", |topic| {
            self.saved_type_style(&topic_type_key(topic))
                .and_then(|style| style["color"].as_str())
                .unwrap_or("accent")
        });
        ObjectCardColors::new(self.palette, self.object_color(color))
    }
}
