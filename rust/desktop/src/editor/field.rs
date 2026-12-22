use super::{Editor, Layout};
use gpui::{prelude::*, *};
use std::{cell::RefCell, rc::Rc};

#[derive(Clone, Copy)]
pub(super) struct Inline {
    pub shift_enter: bool,
    pub max_units: Option<usize>,
    pub max_rows: Option<usize>,
}

// Inline inputs use the same shaping and leading as the text they replace.
// Measure them at the actual available width, including after a window resize.
pub(super) struct Field(pub Entity<Editor>);

// Text and interactive overlays must use the same shaped rows. Using
// Editor.layout at render time hid every checkbox after a keystroke until
// the next unrelated event, since changed() invalidates the old layout.
pub(super) struct Prepared {
    pub layout: Layout,
    pub overlay: Option<AnyElement>,
}

impl Prepared {
    pub fn new(editor: &Entity<Editor>, layout: Layout, win: &mut Window, cx: &mut App) -> Self {
        let overlay = if editor.read(cx).markdown_lang.is_some() {
            Editor::prepaint_slash_menu(editor, &layout, win, cx);
            editor.update(cx, |view, cx| {
                let tasks = view.task_controls(&layout, cx);
                let controls = if view.reference_popup.is_none() {
                    view.controls(&layout, win, cx)
                } else {
                    None
                };
                if tasks.is_none() && controls.is_none() {
                    return None;
                }
                let (left, right, vertical) = view.markdown_insets();
                let area = layout.viewport_bounds();
                let mut overlay = div()
                    .relative()
                    .w(area.size.width + left + right)
                    .h(area.size.height + vertical * 2.)
                    .children(tasks)
                    .children(controls)
                    .into_any_element();
                overlay.layout_as_root(AvailableSpace::min_size(), win, cx);
                overlay.prepaint_at(area.origin - point(left, vertical), win, cx);
                Some(overlay)
            })
        } else {
            None
        };
        Self { layout, overlay }
    }
}

impl Element for Field {
    type RequestLayoutState = Option<Rc<RefCell<Option<Layout>>>>;
    type PrepaintState = Option<Prepared>;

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
    ) -> (LayoutId, Self::RequestLayoutState) {
        if self.0.read(cx).document_scroll.is_some() {
            let editor = self.0.clone();
            // Taffy runs the measurement callback after the editor's inherited
            // text style has been popped from the window's style stack.
            let style = win.text_style();
            let layout = Rc::new(RefCell::new(None::<Layout>));
            let measured = layout.clone();
            let measure = move |known: Size<Option<Pixels>>,
                                space: Size<AvailableSpace>,
                                win: &mut Window,
                                cx: &mut App| {
                let width = known
                    .width
                    .or(match space.width {
                        AvailableSpace::Definite(width) => Some(width),
                        _ => None,
                    })
                    .unwrap_or(win.viewport_size().width);
                let mut layout = measured.borrow_mut();
                if layout.as_ref().is_none_or(|layout| layout.width() != width) {
                    let bounds = Bounds::new(Point::default(), size(width, px(0.)));
                    *layout = Layout::shape_styled(editor.read(cx), bounds, win, &style);
                }
                let editor = editor.read(cx);
                let height = layout.as_ref().map_or(px(0.), Layout::height);
                let min_height = if editor.compact_markdown {
                    let (_, _, vertical) = editor.markdown_insets();
                    let minimum = if win.viewport_size().height < px(520.) {
                        px(120.)
                    } else {
                        px(152.)
                    };
                    editor.document_min_height.unwrap_or(minimum) - vertical * 2.
                } else {
                    px(120. - 26.)
                };
                size(width, height.max(min_height))
            };
            return (
                win.request_measured_layout(Style::default(), measure),
                Some(layout),
            );
        }
        let value: SharedString = self.0.read(cx).value().to_owned().into();
        let search = self.0.read(cx).search;
        let max_rows = self.0.read(cx).inline.and_then(|field| field.max_rows);
        let style = win.text_style();
        let font_size = style.font_size.to_pixels(win.rem_size());
        let run = style.to_run(value.len());
        let leading = win.line_height();
        let measure = move |known: Size<Option<Pixels>>,
                            space: Size<AvailableSpace>,
                            win: &mut Window,
                            _: &mut App| {
            let width = known.width.or(match space.width {
                AvailableSpace::Definite(w) => Some(w),
                _ => None,
            });
            let shaped = win
                .text_system()
                .shape_text(
                    value.clone(),
                    font_size,
                    std::slice::from_ref(&run),
                    width.map(super::layout::wrap_width),
                    None,
                )
                .unwrap_or_default();
            let lines = shaped
                .iter()
                .map(|line| line.wrap_boundaries().len() + 1)
                .sum::<usize>();
            let natural = shaped.iter().map(|l| l.width()).fold(px(0.), Pixels::max);
            let lines = max_rows.map_or(lines, |max| lines.min(max));
            let mut height = leading * lines.max(1);
            if search {
                let viewport = win.viewport_size().height;
                let available = crate::dock::query_height(viewport) - px(10.);
                height = height.min(available.max(leading));
            }
            size(width.unwrap_or(natural + px(2.)), height)
        };
        (win.request_measured_layout(Style::default(), measure), None)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        state: &mut Self::RequestLayoutState,
        win: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let editor = self.0.read(cx);
        let layout = if let Some(mut layout) = state
            .as_ref()
            .and_then(|state| state.borrow_mut().take())
            .filter(|layout| layout.width() == bounds.size.width)
        {
            layout.place(editor, bounds, win.line_height());
            layout
        } else {
            Layout::shape(editor, bounds, win)?
        };
        Some(Prepared::new(&self.0, layout, win, cx))
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        state: &mut Self::PrepaintState,
        win: &mut Window,
        cx: &mut App,
    ) {
        Editor::paint_text(&self.0, bounds, state.take(), win, cx);
    }
}
