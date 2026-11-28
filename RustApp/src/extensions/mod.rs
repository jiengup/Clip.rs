mod gallery;
pub mod keyboard;
pub mod share;

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_foundation::NSArray;
use objc2_ui_kit::{NSLayoutConstraint, UIView};

fn pin(mtm: MainThreadMarker, parent: &UIView, view: &UIView, inset: f64) {
    parent.addSubview(view);
    view.setTranslatesAutoresizingMaskIntoConstraints(false);
    let edges: [Retained<NSLayoutConstraint>; 4] = [
        view.topAnchor()
            .constraintEqualToAnchor_constant(&parent.topAnchor(), inset),
        view.bottomAnchor()
            .constraintEqualToAnchor_constant(&parent.bottomAnchor(), -inset),
        view.leadingAnchor()
            .constraintEqualToAnchor_constant(&parent.leadingAnchor(), inset),
        view.trailingAnchor()
            .constraintEqualToAnchor_constant(&parent.trailingAnchor(), -inset),
    ];
    NSLayoutConstraint::activateConstraints(&NSArray::from_retained_slice(&edges), mtm);
}
