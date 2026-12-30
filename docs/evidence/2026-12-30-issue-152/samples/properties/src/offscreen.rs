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

    // Content rows record their region; outside clicks are ignored.
    click(&mut ctx, &mut target, &mut fields, 18.0, 51.0);
    assert_eq!(fields.last, "align");

    click(&mut ctx, &mut target, &mut fields, 30.0, 72.0);
    assert_eq!(fields.last, "audio");

    click(&mut ctx, &mut target, &mut fields, 60.0, 93.0);
    assert_eq!(fields.last, "effects_presets");

    click(&mut ctx, &mut target, &mut fields, 200.0, 20.0);
    assert_eq!(fields.last, "outside");

    capture("after", &target);
}
