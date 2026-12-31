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
    assert_eq!((w, h), (350, 75));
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
fn compview_cards_capture() {
    let theme = HostSettings::default().cpui_theme();
    let mut ctx = Context::new(theme);
    let mut target = Offscreen::new(W, H, 1.0).unwrap();
    let mut fields = Fields::default();

    settle(&mut ctx, &mut target, &mut fields);
    assert_eq!(fields.last, "none");
    capture("before", &target);

    // Each card's hit rect is its own drawn bounds.
    let expected = [
        (8.0, 4.0, 100.0, 64.0),
        (240.0, 4.0, 100.0, 16.0),
        (222.0, 20.0, 118.0, 48.0),
    ];
    for (i, (x, y, w, h)) in expected.iter().enumerate() {
        let r = fields.rects[i];
        assert_eq!((r.x, r.y, r.w, r.h), (*x, *y, *w, *h), "card {i}");
    }

    // Outside clicks fire nothing: the scrollbar track, the gap between
    // the left card and the track, the panel margins, and the strip
    // below the cards. (The old x-only press fired on the y-margins.)
    for (x, y) in [
        (170.0, 40.0), // track
        (120.0, 40.0), // gap between left card and track
        (280.0, 2.0),  // top margin
        (349.0, 70.0), // right margin
        (5.0, 40.0),   // left margin
        (200.0, 70.0), // bottom margin
    ] {
        click(&mut ctx, &mut target, &mut fields, x, y);
        assert_eq!(fields.fires, [0; 3], "click ({x},{y}) must not fire");
    }
    assert_eq!(fields.last, "none");

    // One click per card, inside its artwork area.
    let before_pixels = target.snapshot().pixels.clone();
    click(&mut ctx, &mut target, &mut fields, 58.0, 35.0);
    assert_eq!(fields.last, "preset_left");
    assert_eq!(fields.fires, [1, 0, 0]);
    assert_eq!(fields.selected, Some(0));
    // Selection is a visual state: the card's border turns accent.
    let mut changed = false;
    for y in 3..10usize {
        for x in 8..108usize {
            let i = y * W as usize + x;
            if target.snapshot().pixels[i] != before_pixels[i] {
                changed = true;
            }
        }
    }
    assert!(changed, "selected card must paint a different border");

    click(&mut ctx, &mut target, &mut fields, 280.0, 14.0);
    assert_eq!(fields.last, "preset_right_top");
    assert_eq!(fields.fires, [1, 1, 0]);
    assert_eq!(fields.selected, Some(1), "selection moves, not adds");

    click(&mut ctx, &mut target, &mut fields, 280.0, 48.0);
    assert_eq!(fields.last, "preset_right_bottom");
    assert_eq!(fields.fires, [1, 1, 1]);
    assert_eq!(fields.selected, Some(2));

    // Clicking the selected card again deselects it.
    click(&mut ctx, &mut target, &mut fields, 280.0, 48.0);
    assert_eq!(fields.selected, None);
    assert_eq!(fields.fires, [1, 1, 2]);

    // Re-select card 0 for the boundary checks below.
    click(&mut ctx, &mut target, &mut fields, 58.0, 35.0);
    assert_eq!(fields.selected, Some(0));
    assert_eq!(fields.fires, [2, 1, 2]);

    // Boundary clicks just inside each card still fire; just outside
    // the bottom edge does not.
    click(&mut ctx, &mut target, &mut fields, 50.0, 66.0);
    assert_eq!(fields.fires[0], 3);
    click(&mut ctx, &mut target, &mut fields, 50.0, 69.0);
    assert_eq!(fields.fires[0], 3, "below left card must not fire");
    click(&mut ctx, &mut target, &mut fields, 10.0, 30.0);
    assert_eq!(fields.fires[0], 4, "left border of card must fire");

    capture("after", &target);
}
