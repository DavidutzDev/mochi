//! `Measured`: an element that records the size its child was laid out at,
//! so the shell windows can size the island and the pills from what their
//! views ask for, as QML's `implicitWidth` and `implicitHeight` do.
//!
//! The size reaches the model one frame late: a change asks for the next
//! frame, whose layout uses it.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, Size, Window,
};

/// Where a [`Measured`] element leaves its child's size.
#[derive(Clone, Debug, Default)]
pub(crate) struct Measure(Rc<Cell<Option<Size<Pixels>>>>);

impl Measure {
    /// The size the child had at the last layout, if it was laid out.
    pub(crate) fn get(&self) -> Option<Size<Pixels>> {
        self.0.get()
    }

    pub(crate) fn width(&self) -> Option<f32> {
        self.get().map(|size| size.width.into())
    }
}

/// Wraps `child`, which must size itself (`flex_none`), and records its
/// size in `measure`.
pub(crate) fn measured(child: impl IntoElement, measure: &Measure) -> Measured {
    Measured {
        child: child.into_any_element(),
        measure: measure.clone(),
    }
}

pub(crate) struct Measured {
    child: AnyElement,
    measure: Measure,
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
            // The model read the old size in this frame's render: draw again
            // with the new one. A refresh now is ignored while drawing.
            window.on_next_frame(|window, _| window.refresh());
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
