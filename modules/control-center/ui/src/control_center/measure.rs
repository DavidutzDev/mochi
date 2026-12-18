//! An element that records the size its child was laid out at, so a view
//! can animate to it or lay out from it, as QML reads `implicitHeight`. The
//! size reaches the view one frame late: a change redraws the view.
//!
//! A copy of `mochi-ui`'s `measured.rs`, which view crates can't reach.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, Element, ElementId, EntityId, GlobalElementId, InspectorElementId,
    IntoElement, LayoutId, Pixels, Size, Window,
};

/// Where a [`Measured`] element leaves its child's size.
#[derive(Clone, Debug, Default)]
pub(crate) struct Measure(Rc<Cell<Option<Size<Pixels>>>>);

impl Measure {
    /// The size the child had at the last layout, if it was laid out.
    pub(crate) fn get(&self) -> Option<Size<Pixels>> {
        self.0.get()
    }

    pub(crate) fn height(&self) -> Option<f32> {
        self.get().map(|size| size.height.into())
    }
}

/// Wraps `child`, which sizes itself, records its size in `measure`, and
/// redraws `view` when it changed.
pub(crate) fn measured(child: impl IntoElement, measure: &Measure, view: EntityId) -> Measured {
    Measured {
        child: child.into_any_element(),
        measure: measure.clone(),
        view,
    }
}

pub(crate) struct Measured {
    child: AnyElement,
    measure: Measure,
    view: EntityId,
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
            // The view read the old size in this frame's render: draw it
            // again with the new one.
            let view = self.view;
            window.on_next_frame(move |_, cx| cx.notify(view));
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
