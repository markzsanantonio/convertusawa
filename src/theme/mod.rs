pub mod canvas;
pub mod color;
pub mod fonts;
pub mod palettes;
pub mod pyrandom;
pub mod shapes;
pub mod skins;
pub mod tokens;

#[cfg(test)]
mod smoke {
    use super::canvas::*;
    use super::color::*;
    use super::fonts::*;
    use super::shapes::*;

    #[test]
    #[ignore]
    fn render_smoke_png() {
        let mut c = Canvas::new(400.0, 260.0, 1.0);
        c.fill_rect(rect(0.0, 0.0, 400.0, 260.0), hex(0x101020));
        let heart = heart_path(60.0, 60.0, 40.0);
        sticker_shadow(&mut c, &heart, 5.0, 120);
        c.fill_path(&heart, hex(0xff6699));
        c.stroke_path(&heart, &outline(2.4, hex(0xffffff), 255));
        c.fill_path(&blossom_path(160.0, 60.0, 30.0, 0.0), hex(0xffb7c5));
        c.fill_path(&puff_path(220.0, 20.0, 90.0, 60.0), hex(0xddeeff));
        let ch = chamfer_path(rect(20.0, 120.0, 160.0, 80.0), 12.0, 0.0, 12.0, 0.0);
        c.fill_path(
            &ch,
            linear(
                pt(20.0, 120.0),
                pt(180.0, 200.0),
                &[(0.0, hex(0x00ffff)), (1.0, hex(0xff00ff))],
                90,
            ),
        );
        neon_stroke(
            &mut c,
            &ch,
            hex(0x00ffff),
            2.0,
            8.0,
            4,
            120,
            Cap::Square,
            Join::Miter,
        );
        c.fill_path(
            &hatch_path(rect(200.0, 120.0, 80.0, 20.0), 8.0, 4.0),
            hex(0xffd400),
        );
        c.draw_arc(
            rect(300.0, 110.0, 60.0, 60.0),
            45.0,
            90.0,
            &Pen::round(hex(0xffffff), 3.0),
        );
        let f = FontSpec::new("Segoe UI", 14.0).with_bold(true);
        c.draw_text(
            rect(20.0, 210.0, 360.0, 40.0),
            Align::LEFT,
            &f,
            Brush::Solid(hex(0xffffff)),
            "Convertusawa \u{e930} gq",
        );
        let p = std::env::temp_dir().join("convertusawa_smoke.png");
        c.into_pixmap().save_png(&p).unwrap();
    }
}
