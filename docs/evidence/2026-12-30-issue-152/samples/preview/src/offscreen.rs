use super::*;
use cpui::{Context, Offscreen};

fn settle(ctx: &mut Context, target: &mut Offscreen, fields: &mut Fields) {
    for _ in 0..4 {
        ctx.frame(target, fields);
    }
}

fn click(ctx: &mut Context, target: &mut Offscreen, fields: &mut Fields, x: f32, y: f32) {
    ctx.input.pointer = Some((x, y));
    ctx.input.down = true;
    ctx.input.pressed = true;
    ctx.frame(target, fields);
    ctx.input.down = false;
    ctx.input.released = true;
    ctx.frame(target, fields);
    settle(ctx, target, fields);
}

fn capture(name: &str, target: &Offscreen) {
    let image = target.snapshot();
    let (w, h) = (image.width, image.height);
    assert_eq!((w, h), (253, 47));
    assert!(image.pixels.iter().all(|argb| argb >> 24 == 0xff));
    let mut data = b"BM".to_vec();
    for field in [
        54 + w * h * 4,
        0,
        54,
        40,
        w,
        (-(h as i32)) as u32,
        32 << 16 | 1,
        0,
        w * h * 4,
        0,
        0,
        0,
        0,
    ] {
        data.extend(field.to_le_bytes());
    }
    for px in &image.pixels {
        data.extend(px.to_le_bytes());
    }
    std::fs::write(format!("{name}.bmp"), data).unwrap();
    println!("{name}: {w}x{h} opaque");
}

#[test]
fn preview_header_capture() {
    let theme = HostSettings::default().cpui_theme();
    let mut ctx = Context::new(theme);
    let mut target = Offscreen::new(W, H, 1.0).unwrap();
    let mut fields = Fields::default();

    settle(&mut ctx, &mut target, &mut fields);
    assert!(!fields.playing);
    capture("before", &target);

    // Each button's hit rect is its own drawn canvas: y22..42, on the
    // 19.25 px pitch starting at x32.
    let expected = [
        (32.0, 51.0),
        (51.25, 70.25),
        (70.5, 89.5),
        (89.75, 108.75),
        (109.0, 128.0),
    ];
    for (i, (x0, x1)) in expected.iter().enumerate() {
        let r = fields.rects[i];
        assert_eq!((r.x, r.w), (*x0, x1 - x0));
        assert_eq!((r.y, r.h), (22.0, 20.0));
    }

    // Header area (old bug: (80,10) counted as play) and separators
    // fire nothing.
    for (x, y) in [
        (80.0, 10.0),  // heading strip
        (20.0, 1.0),   // top separator
        (150.0, 44.0), // bottom separator
        (51.1, 32.0),  // 0.15 px gap between buttons
        (200.0, 32.0), // empty transport area right of last button
    ] {
        click(&mut ctx, &mut target, &mut fields, x, y);
        assert_eq!(fields.fires, [0; 5], "click ({x},{y}) must not fire");
    }
    assert_eq!(fields.last, "none");

    // One click per button, at its measured center.
    let centers = [41.5, 60.75, 80.0, 99.25, 118.5];
    for (i, cx) in centers.iter().enumerate() {
        click(&mut ctx, &mut target, &mut fields, *cx, 32.0);
        assert_eq!(fields.fires[i], 1, "button {i} must fire once");
    }
    assert!(fields.playing);
    assert_eq!(fields.last, "last_frame");
    capture("playing", &target);

    // Same button clicked again fires exactly once more.
    click(&mut ctx, &mut target, &mut fields, 41.5, 32.0);
    assert_eq!(fields.fires[0], 2);
    click(&mut ctx, &mut target, &mut fields, 41.5, 32.0);
    assert_eq!(fields.fires[0], 3);

    // Back to the stopped state: the capture must match `before`.
    click(&mut ctx, &mut target, &mut fields, 80.0, 32.0);
    assert!(!fields.playing);
    capture("after", &target);

    let before = std::fs::read("before.bmp").unwrap();
    let after = std::fs::read("after.bmp").unwrap();
    assert_eq!(before, after, "stopped state must render identically");
}
