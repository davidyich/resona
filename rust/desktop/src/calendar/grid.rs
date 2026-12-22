use gpui::{prelude::*, *};

/// Keep the labels fixed while the day columns scroll behind a clipped edge.
/// The mask runs during prepaint too, so hidden events cannot receive clicks.
pub(super) struct GridSection<'a> {
    pub scroll: &'a ScrollHandle,
    pub gutter: Pixels,
}

impl GridSection<'_> {
    pub fn labels(&self, element: Div) -> impl IntoElement + use<> {
        self.slice(element, Section::Labels)
    }

    pub fn columns(&self, element: Div) -> impl IntoElement + use<> {
        self.slice(element, Section::Columns)
    }

    fn slice(&self, element: Div, section: Section) -> Strip {
        Strip {
            element: element.into_any_element(),
            scroll: self.scroll.clone(),
            gutter: self.gutter,
            section,
        }
    }
}

#[derive(Clone, Copy)]
enum Section {
    Labels,
    Columns,
}

struct Strip {
    element: AnyElement,
    scroll: ScrollHandle,
    gutter: Pixels,
    section: Section,
}

impl Element for Strip {
    type RequestLayoutState = ();
    type PrepaintState = Option<ContentMask<Pixels>>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        win: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.element.request_layout(win, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        win: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        match self.section {
            Section::Labels => {
                win.with_element_offset(point(-self.scroll.offset().x, px(0.)), |win| {
                    self.element.prepaint(win, cx);
                });
                None
            }
            Section::Columns => {
                let mut mask = win.content_mask();
                let right = mask.bounds.right();
                mask.bounds.origin.x = self.scroll.bounds().left() + self.gutter;
                mask.bounds.size.width = (right - mask.bounds.left()).max(px(0.));
                win.with_content_mask(Some(mask.clone()), |win| {
                    self.element.prepaint(win, cx);
                });
                Some(mask)
            }
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        mask: &mut Self::PrepaintState,
        win: &mut Window,
        cx: &mut App,
    ) {
        win.with_content_mask(mask.take(), |win| self.element.paint(win, cx));
    }
}

pub(super) fn reveal_day(
    offset: Pixels,
    column_width: Pixels,
    index: i8,
    available: Pixels,
) -> Pixels {
    let left = column_width * f32::from(index);
    let right = left + column_width;
    let updated = if left + offset < px(0.) {
        -left
    } else if right + offset > available {
        available - right
    } else {
        offset
    };
    updated.clamp((available - column_width * 7.).min(px(0.)), px(0.))
}
