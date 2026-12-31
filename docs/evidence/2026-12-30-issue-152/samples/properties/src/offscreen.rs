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
    assert_eq!((w, h), (253, 104));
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
fn properties_panel_capture() {
    let theme = HostSettings::default().cpui_theme();
    let mut ctx = Context::new(theme);
    let mut target = Offscreen::new(W, H, 1.0).unwrap();
    let mut fields = Fields::default();

    settle(&mut ctx, &mut target, &mut fields);
    assert_eq!(fields.last, "none");
    capture("before", &target);

    // Row rects are the drawn bands: align y43..60, audio y64..81,
    // effects y85..101, all stopping at x240 before the strip.
    let (align, audio, fx) = (fields.rects[0], fields.rects[1], fields.rects[2]);
    assert_eq!(
        (align.y, align.y + align.h),
        (43.0, 60.0),
        "align row band"
    );
    assert_eq!(
        (audio.y, audio.y + audio.h),
        (64.0, 81.0),
        "audio row band"
    );
    assert_eq!((fx.y, fx.y + fx.h), (85.0, 101.0), "fx row band");
    for rect in [align, audio, fx] {
        assert_eq!(rect.x, 0.0);
        assert_eq!(rect.x + rect.w, ROW_W);
    }

    // Same x, different y: x=15 hits whichever row band contains y.
    click(&mut ctx, &mut target, &mut fields, 15.0, 51.0);
    assert_eq!(fields.last, "align");
    assert_eq!(fields.fires, [1, 0, 0]);

    click(&mut ctx, &mut target, &mut fields, 15.0, 72.0);
    assert_eq!(fields.last, "audio");
    assert_eq!(fields.fires, [1, 1, 0]);

    click(&mut ctx, &mut target, &mut fields, 15.0, 93.0);
    assert_eq!(fields.last, "effects_presets");
    assert_eq!(fields.fires, [1, 1, 1]);

    // Margins and non-row bands fire nothing: tab strip area, the
    // gaps between rows, separator blocks, the strip column and the
    // area right of the last row's text.
    for (x, y) in [
        (15.0, 20.0),  // tab strip / header margin
        (100.0, 30.0), // header margin
        (15.0, 62.0),  // separator block between row 1 and 2
        (200.0, 42.0), // separator block 1 right side
        (245.0, 72.0), // right-edge strip over the audio row
        (245.0, 51.0), // right-edge strip over the align row
        (120.0, 102.0), // bottom edge band
        (15.0, 59.0),  // last row-1 row still fires align (boundary)
    ] {
        let before = fields.fires;
        click(&mut ctx, &mut target, &mut fields, x, y);
        if (x, y) == (15.0, 59.0) {
            assert_eq!(fields.fires[0], before[0] + 1, "row edge y59");
        } else {
            assert_eq!(fields.fires, before, "click ({x},{y}) fired a row");
        }
    }
    assert_eq!(fields.fires[0], 2, "align fired once per row-band click");

    // A second click on the same row fires exactly once more — no
    // double-counting inside one press.
    click(&mut ctx, &mut target, &mut fields, 20.0, 50.0);
    assert_eq!(fields.fires[0], 3);

    capture("after", &target);
}
