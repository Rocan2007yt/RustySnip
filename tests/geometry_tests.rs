//! Conversión lógico <-> físico con monitores negativos y DPI mixto (spec §4.5).

use rustysnip::geometry::{
    LogicalPoint, MonitorInfo, PhysicalPoint, PhysicalRect, rect_from_points,
};

fn monitor(x: i32, y: i32, w: u32, h: u32, scale: f32, primary: bool) -> MonitorInfo {
    MonitorInfo {
        id: format!("m-{x}-{y}"),
        name: "test".to_string(),
        bounds: PhysicalRect::new(x, y, w, h),
        scale_factor: scale,
        is_primary: primary,
    }
}

#[test]
fn negative_monitor_origin_roundtrip() {
    // Secundario a la izquierda (x negativa) y encima (y negativa).
    let m = monitor(-1920, -1080, 1920, 1080, 1.0, false);
    assert_eq!(
        m.physical_point_from_local(LogicalPoint::new(0.0, 0.0)),
        PhysicalPoint::new(-1920, -1080)
    );
    assert_eq!(
        m.physical_point_from_local(LogicalPoint::new(1919.0, 1079.0)),
        PhysicalPoint::new(-1, -1)
    );
    assert_eq!(
        m.local_from_physical(PhysicalPoint::new(-960, -540)),
        LogicalPoint::new(960.0, 540.0)
    );
}

#[test]
fn mixed_dpi_conversion() {
    // 100 % + 150 %: un punto lógico en el monitor 150 % vale 1.5 físicos.
    let primary = monitor(0, 0, 2560, 1440, 1.0, true);
    let secondary = monitor(2560, 0, 2880, 1620, 1.5, false);

    assert_eq!(
        secondary.physical_point_from_local(LogicalPoint::new(100.0, 100.0)),
        PhysicalPoint::new(2560 + 150, 150)
    );
    assert_eq!(
        secondary.local_from_physical(PhysicalPoint::new(2560 + 300, 150)),
        LogicalPoint::new(200.0, 100.0)
    );
    // El primario al 100 % convierte 1:1.
    assert_eq!(
        primary.physical_point_from_local(LogicalPoint::new(10.0, 20.0)),
        PhysicalPoint::new(10, 20)
    );
    // logical_bounds divide por la escala de cada monitor.
    assert_eq!(secondary.logical_bounds().width, 1920.0);
    assert_eq!(primary.logical_bounds().width, 2560.0);
}

#[test]
fn reversed_drag_is_normalized() {
    let a = PhysicalPoint::new(500, 400);
    let b = PhysicalPoint::new(100, 900);
    let rect = rect_from_points(a, b);
    assert_eq!(rect, PhysicalRect::new(100, 400, 400, 500));
    assert_eq!(rect.right(), 500);
    assert_eq!(rect.bottom(), 900);
}

#[test]
fn intersection_with_negative_coordinates() {
    let a = PhysicalRect::new(-100, -50, 300, 200);
    let b = PhysicalRect::new(0, 0, 300, 200);
    assert_eq!(a.intersection(&b), Some(PhysicalRect::new(0, 0, 200, 150)));
    let far = PhysicalRect::new(5000, 5000, 10, 10);
    assert_eq!(a.intersection(&far), None);
}

#[test]
fn local_rect_from_physical_clips_to_monitor() {
    let m = monitor(-1920, 0, 1920, 1080, 1.5, false);
    // Rectángulo que empieza en el monitor de la izquierda y sigue en el primario.
    let crossing = PhysicalRect::new(-100, 100, 300, 50);
    let local = m.local_rect_from_physical(&crossing).expect("se solapan");
    assert!((local.x - (1820.0 / 1.5)).abs() < 0.01);
    assert!((local.width - (100.0 / 1.5)).abs() < 0.01);
}

#[test]
fn union_of_monitors_spans_negative_origin() {
    let primary = PhysicalRect::new(0, 0, 1920, 1080);
    let left = PhysicalRect::new(-1920, 0, 1920, 1080);
    let bounds = primary.union(&left);
    assert_eq!(bounds, PhysicalRect::new(-1920, 0, 3840, 1080));
    assert!(bounds.contains(PhysicalPoint::new(-1920, 0)));
    assert!(!bounds.contains(PhysicalPoint::new(1920, 0)));
}
