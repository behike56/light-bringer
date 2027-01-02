use crate::core::canvas_view::CanvasView;

#[test]
fn default_view_opens_at_the_origin_at_actual_size() {
    let view = CanvasView::default();

    assert_eq!(
        view,
        CanvasView {
            pan_x: 0.0,
            pan_y: 0.0,
            zoom: 1.0
        }
    );
    assert!(view.validate().is_ok());
}

#[test]
fn zoom_accepts_both_limits_and_rejects_values_outside_them() {
    let cases = [
        (0.2_f64.next_down(), false),
        (0.2, true),
        (3.0, true),
        (3.0_f64.next_up(), false),
        (f64::NAN, false),
        (f64::INFINITY, false),
    ];
    for (zoom, valid) in cases {
        let view = CanvasView {
            pan_x: -10.0,
            pan_y: 20.0,
            zoom,
        };

        assert_eq!(view.validate().is_ok(), valid, "zoom of {zoom}");
    }
}

#[test]
fn pan_requires_finite_coordinates_on_both_axes() {
    for (pan_x, pan_y) in [(f64::NAN, 0.0), (0.0, f64::NEG_INFINITY)] {
        let view = CanvasView {
            pan_x,
            pan_y,
            ..CanvasView::default()
        };

        assert!(view.validate().is_err(), "pan of ({pan_x}, {pan_y})");
    }
}
