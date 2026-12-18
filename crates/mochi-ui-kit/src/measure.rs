//! `Measured`: an element that records the size its child was laid out at,
//! so a view can size itself or animate from what its children ask for, as
//! QML reads `implicitWidth` and `implicitHeight`.
//!
//! The size arrives one frame late: a change asks for the next frame, whose
//! layout uses it. By default that frame redraws the whole window; with
//! [`Measured::notify`] it redraws only the view that reads the size.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, Element, ElementId, EntityId, GlobalElementId, InspectorElementId,
    IntoElement, LayoutId, Pixels, Size, Window,
};

/// Where a [`Measured`] element leaves its child's size.
#[derive(Clone, Debug, Default)]
pub struct Measure(Rc<Cell<Option<Size<Pixels>>>>);

impl Measure {
    /// The size the child had at the last layout, if it was laid out.
    pub fn get(&self) -> Option<Size<Pixels>> {
        self.0.get()
    }

    pub fn width(&self) -> Option<f32> {
        self.get().map(|size| size.width.into())
    }

    pub fn height(&self) -> Option<f32> {
        self.get().map(|size| size.height.into())
    }
}

/// Wraps `child`, which must size itself (`flex_none`), and records its
/// size in `measure`.
pub fn measured(child: impl IntoElement, measure: &Measure) -> Measured {
    Measured {
        child: child.into_any_element(),
        measure: measure.clone(),
        view: None,
    }
}

pub struct Measured {
    child: AnyElement,
    measure: Measure,
    view: Option<EntityId>,
}

impl std::fmt::Debug for Measured {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Measured")
            .field("measure", &self.measure)
            .field("view", &self.view)
            .finish_non_exhaustive()
    }
}

impl Measured {
    /// Redraw `view` when the size changes, rather than the whole window.
    pub fn notify(mut self, view: EntityId) -> Self {
        self.view = Some(view);
        self
    }
}

impl Element for Measured {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _state: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let size = bounds.size;
        if self.measure.0.get() != Some(size) {
            self.measure.0.set(Some(size));
            // The view read the old size in this frame's render: draw again
            // with the new one. A refresh now is ignored while drawing.
            match self.view {
                Some(view) => window.on_next_frame(move |_, cx| cx.notify(view)),
                None => window.on_next_frame(|window, _| window.refresh()),
            }
        }
        self.child.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _state: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
    }
}
