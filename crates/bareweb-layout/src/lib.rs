//! Minimal CPU-only layout engine, RGBA8 software framebuffer with built-in
//! 8x16 ASCII bitmap font, hit-testing, and zero-dependency PNG/PPM encoders.

pub mod font;
pub mod framebuffer;
pub mod layout;

pub use font::{glyph, FALLBACK_GLYPH, GLYPH_HEIGHT, GLYPH_WIDTH};
pub use framebuffer::{draw_chrome_bar, Framebuffer, CHROME_BAR_HEIGHT};
pub use layout::{
    layout_document, render_layout, DisplayList, HitRegion, LayoutBox, LayoutResult, RenderCommand,
};

#[cfg(test)]
mod tests {
    use super::*;
    use bareweb_dom::{apply_styles, parse_html, Color};

    use crate::framebuffer::{adler32, crc32};

    fn parse_and_style(html: &str) -> bareweb_dom::Document {
        let mut doc = parse_html(html);
        apply_styles(&mut doc, &[]);
        doc
    }

    fn text_commands(layout: &LayoutResult) -> Vec<(i32, i32, &str, u32, bool, bool)> {
        layout
            .commands
            .iter()
            .filter_map(|cmd| match cmd {
                RenderCommand::DrawText {
                    x,
                    y,
                    text,
                    scale,
                    bold,
                    underline,
                    ..
                } => Some((*x, *y, text.as_str(), *scale, *bold, *underline)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn font_covers_printable_ascii_and_fallback() {
        assert!(font::glyph(' ').iter().all(|&b| b == 0));
        for code in 33u8..=126u8 {
            let ch = code as char;
            let g = font::glyph(ch);
            assert!(
                g.iter().any(|&b| b != 0),
                "glyph for ASCII {} ('{}') should not be blank",
                code,
                ch
            );
        }
        assert_eq!(font::glyph('é'), &FALLBACK_GLYPH);
        assert_eq!(font::glyph('\u{1F600}'), &FALLBACK_GLYPH);
    }

    #[test]
    fn framebuffer_alpha_blending_and_bounds_safety() {
        let mut fb = Framebuffer::new(10, 10);
        fb.clear(Color { r: 200, g: 100, b: 0, a: 255 });

        // Transparent pixel must be a no-op.
        fb.set_pixel(2, 2, Color { r: 0, g: 0, b: 255, a: 0 });
        assert_eq!(fb.get_pixel(2, 2), Some(Color { r: 200, g: 100, b: 0, a: 255 }));

        // Semi-transparent blue (~50%) over opaque orange (200, 100, 0).
        fb.set_pixel(3, 3, Color { r: 0, g: 0, b: 255, a: 128 });
        let p = fb.get_pixel(3, 3).unwrap();
        assert_eq!(p.a, 255);
        assert!((98..=102).contains(&p.r), "unexpected r={}", p.r);
        assert!((48..=52).contains(&p.g), "unexpected g={}", p.g);
        assert!((126..=130).contains(&p.b), "unexpected b={}", p.b);

        // Out-of-bounds and extreme coordinates must never panic.
        fb.set_pixel(-5, 0, Color { r: 255, g: 0, b: 0, a: 255 });
        fb.set_pixel(10, 10, Color { r: 255, g: 0, b: 0, a: 255 });
        fb.fill_rect(-100, -100, 50, 50, Color { r: 1, g: 2, b: 3, a: 255 });
        fb.fill_rect(i32::MAX - 2, i32::MAX - 2, 100, 100, Color { r: 1, g: 2, b: 3, a: 255 });
        fb.draw_rect_outline(-2, -2, 20, 20, Color { r: 50, g: 50, b: 50, a: 255 });
        fb.draw_line(-10, -10, 25, 25, Color { r: 0, g: 255, b: 0, a: 255 });
        fb.draw_text(-4, -2, "Hello\nWorld", Color { r: 0, g: 0, b: 0, a: 255 }, 2);
        assert_eq!(fb.get_pixel(-1, 0), None);
        assert_eq!(fb.get_pixel(10, 0), None);
    }

    #[test]
    fn framebuffer_primitives_and_chrome_bar() {
        let mut fb = Framebuffer::new(320, 80);
        fb.clear(Color { r: 255, g: 255, b: 255, a: 255 });
        fb.draw_rect_outline(10, 40, 20, 10, Color { r: 0, g: 0, b: 0, a: 255 });
        assert_eq!(fb.get_pixel(10, 40), Some(Color { r: 0, g: 0, b: 0, a: 255 }));
        assert_eq!(fb.get_pixel(29, 49), Some(Color { r: 0, g: 0, b: 0, a: 255 }));
        // Interior stays white.
        assert_eq!(fb.get_pixel(15, 45), Some(Color { r: 255, g: 255, b: 255, a: 255 }));

        draw_chrome_bar(&mut fb, "https://example.org/very/long/path/page.html", "200 OK", 4);
        // Divider line at bottom of chrome bar should be darker than white.
        let div = fb.get_pixel(10, CHROME_BAR_HEIGHT as i32 - 1).unwrap();
        assert!(div.r < 220);
        // Shield badge area on right should have green-ish fill.
        let badge = fb.get_pixel(300, 7).unwrap();
        assert!(badge.g > badge.r && badge.g > badge.b);
    }

    #[test]
    fn ppm_output_is_valid_p6() {
        let mut fb = Framebuffer::new(2, 2);
        fb.set_pixel(0, 0, Color { r: 255, g: 0, b: 0, a: 255 });
        fb.set_pixel(1, 0, Color { r: 0, g: 255, b: 0, a: 255 });
        fb.set_pixel(0, 1, Color { r: 0, g: 0, b: 255, a: 255 });
        fb.set_pixel(1, 1, Color { r: 10, g: 20, b: 30, a: 128 });

        let ppm = fb.to_ppm();
        let header = b"P6\n2 2\n255\n";
        assert!(ppm.starts_with(header));
        assert_eq!(ppm.len(), header.len() + 2 * 2 * 3);
        assert_eq!(&ppm[header.len()..header.len() + 9], &[255, 0, 0, 0, 255, 0, 0, 0, 255]);
    }

    fn verify_png_structure(png: &[u8], expected_w: u32, expected_h: u32, expected_rgba: &[u8]) {
        const SIG: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];
        assert!(png.len() > 8, "PNG too short");
        assert_eq!(&png[..8], &SIG, "invalid PNG signature");

        let mut pos = 8usize;
        let mut seen_ihdr = false;
        let mut seen_iend = false;
        let mut idat_bytes = Vec::new();

        while pos < png.len() {
            let len = u32::from_be_bytes(png[pos..pos + 4].try_into().unwrap()) as usize;
            let ctype = &png[pos + 4..pos + 8];
            let data = &png[pos + 8..pos + 8 + len];
            let stored_crc =
                u32::from_be_bytes(png[pos + 8 + len..pos + 12 + len].try_into().unwrap());
            let mut crc_input = Vec::with_capacity(4 + len);
            crc_input.extend_from_slice(ctype);
            crc_input.extend_from_slice(data);
            let calc_crc = crc32(&crc_input);
            assert_eq!(
                stored_crc,
                calc_crc,
                "CRC32 mismatch on chunk {}",
                String::from_utf8_lossy(ctype)
            );

            match ctype {
                b"IHDR" => {
                    assert_eq!(len, 13);
                    assert_eq!(u32::from_be_bytes(data[0..4].try_into().unwrap()), expected_w);
                    assert_eq!(u32::from_be_bytes(data[4..8].try_into().unwrap()), expected_h);
                    assert_eq!(data[8], 8); // 8-bit depth
                    assert_eq!(data[9], 6); // RGBA color type
                    assert_eq!(data[10], 0); // deflate
                    assert_eq!(data[11], 0); // filter method 0
                    assert_eq!(data[12], 0); // non-interlaced
                    seen_ihdr = true;
                }
                b"IDAT" => {
                    idat_bytes.extend_from_slice(data);
                }
                b"IEND" => {
                    assert_eq!(len, 0);
                    seen_iend = true;
                }
                _ => {}
            }
            pos += 12 + len;
        }

        assert!(seen_ihdr, "missing IHDR");
        assert!(seen_iend, "missing IEND");
        assert_eq!(pos, png.len(), "trailing bytes after IEND");

        // Verify zlib header (CMF=0x78, FLG=0x01, check % 31 == 0).
        assert!(idat_bytes.len() >= 2 + 5 + 4);
        assert_eq!(idat_bytes[0], 0x78);
        assert_eq!(idat_bytes[1], 0x01);
        assert_eq!(((idat_bytes[0] as u16) * 256 + idat_bytes[1] as u16) % 31, 0);

        // Decode stored DEFLATE blocks and verify framing & content.
        let mut p = 2usize;
        let mut raw = Vec::new();
        let mut bfinal = false;
        while !bfinal {
            let hdr = idat_bytes[p];
            bfinal = (hdr & 0x01) != 0;
            let btype = (hdr >> 1) & 0x03;
            assert_eq!(btype, 0, "expected stored DEFLATE block");
            let blen = u16::from_le_bytes(idat_bytes[p + 1..p + 3].try_into().unwrap());
            let nlen = u16::from_le_bytes(idat_bytes[p + 3..p + 5].try_into().unwrap());
            assert_eq!(blen, !nlen, "invalid stored block LEN/NLEN");
            p += 5;
            raw.extend_from_slice(&idat_bytes[p..p + blen as usize]);
            p += blen as usize;
        }
        let stored_adler = u32::from_be_bytes(idat_bytes[p..p + 4].try_into().unwrap());
        assert_eq!(p + 4, idat_bytes.len());
        assert_eq!(stored_adler, adler32(&raw), "Adler-32 mismatch");

        let row_bytes = (expected_w as usize) * 4;
        assert_eq!(raw.len(), (expected_h as usize) * (1 + row_bytes));
        for y in 0..(expected_h as usize) {
            let row_off = y * (1 + row_bytes);
            assert_eq!(raw[row_off], 0, "expected filter type None");
            assert_eq!(
                &raw[row_off + 1..row_off + 1 + row_bytes],
                &expected_rgba[y * row_bytes..(y + 1) * row_bytes]
            );
        }
    }

    #[test]
    fn png_encoder_small_and_multiblock_valid() {
        // Small image (single DEFLATE block)
        let mut fb = Framebuffer::new(3, 2);
        fb.clear(Color { r: 12, g: 34, b: 56, a: 255 });
        fb.set_pixel(1, 1, Color { r: 250, g: 240, b: 230, a: 255 });
        let png = fb.to_png();
        verify_png_structure(&png, 3, 2, &fb.pixels);

        // Image > 65535 raw bytes (forces multiple stored DEFLATE blocks!)
        let mut big = Framebuffer::new(200, 100); // 200*(1+800) = 160200 bytes (3 blocks)
        big.fill_rect(10, 10, 80, 40, Color { r: 99, g: 150, b: 210, a: 255 });
        let big_png = big.to_png();
        verify_png_structure(&big_png, 200, 100, &big.pixels);
    }

    #[test]
    fn layout_word_wraps_on_word_boundaries() {
        let doc = parse_and_style("<p>alpha beta gamma delta epsilon</p>");
        // Narrow viewport so words must wrap across multiple lines.
        let layout = layout_document(&doc, 100, 200);
        let texts = text_commands(&layout);
        assert!(texts.len() >= 4, "expected words to wrap, got {:?}", texts);

        let distinct_ys: std::collections::BTreeSet<i32> = texts.iter().map(|t| t.1).collect();
        assert!(
            distinct_ys.len() >= 2,
            "expected multiple wrapped lines, got ys={:?}",
            distinct_ys
        );
        // Every word should stay within viewport width.
        for (x, _y, text, scale, _, _) in texts {
            let w = (text.chars().count() as i32) * GLYPH_WIDTH as i32 * scale as i32;
            assert!(x + w <= 100, "word '{}' overflowed viewport: x={} w={}", text, x, w);
        }
    }

    #[test]
    fn layout_skips_display_none_and_non_visual_elements() {
        let html = r#"
            <html>
              <head><title>HiddenTitle</title><style>.hide { display: none; }</style></head>
              <body>
                <script>var secret = "NOPE";</script>
                <p class="hide">InvisibleClass</p>
                <div style="display: none;"><span>InvisibleInline</span></div>
                <p>VisibleText</p>
              </body>
            </html>
        "#;
        let doc = parse_and_style(html);
        let layout = layout_document(&doc, 600, 400);
        let joined: String = text_commands(&layout)
            .into_iter()
            .map(|t| t.2)
            .collect::<Vec<_>>()
            .join(" ");
        assert!(joined.contains("VisibleText"));
        assert!(!joined.contains("HiddenTitle"));
        assert!(!joined.contains("secret"));
        assert!(!joined.contains("NOPE"));
        assert!(!joined.contains("InvisibleClass"));
        assert!(!joined.contains("InvisibleInline"));
    }

    #[test]
    fn layout_headings_links_lists_hr_and_hit_testing() {
        let html = r#"
            <h1>Heading</h1>
            <p>Go to <a href="/next">NextPage</a> now.</p>
            <ul><li>First</li><li>Second</li></ul>
            <hr>
            <input type="text" value="hello">
            <input type="hidden" value="secret">
            <button>Submit</button>
        "#;
        let doc = parse_and_style(html);
        let layout = layout_document(&doc, 640, 480);
        let texts = text_commands(&layout);

        // h1 should be rendered at scale >= 2
        let h1 = texts.iter().find(|t| t.2 == "Heading").expect("missing Heading");
        assert!(h1.3 >= 2, "expected scaled heading, got scale={}", h1.3);

        // Link should be underlined and hit-testable back to the <a> DOM node
        let link = texts.iter().find(|t| t.2 == "NextPage").expect("missing NextPage");
        assert!(link.5, "link should be underlined");
        let link_node = layout
            .hit_test(link.0 + 2, link.1 + 4, 0)
            .expect("expected hit region on link");
        assert_eq!(doc.tag(link_node), Some("a"));

        // With scroll_y applied, hit_test at adjusted viewport y resolves to the same node.
        assert_eq!(layout.hit_test(link.0 + 2, link.1 + 4 - 20, 20), Some(link_node));

        // Horizontal rule emitted a DrawLine command
        assert!(layout
            .commands
            .iter()
            .any(|c| matches!(c, RenderCommand::DrawLine { .. })));

        // Hidden input is excluded; text input and button have HitRegions
        assert!(!texts.iter().any(|t| t.2 == "secret"));
        assert!(layout.hits.iter().any(|h| doc.tag(h.node_id) == Some("input")));
        assert!(layout.hits.iter().any(|h| doc.tag(h.node_id) == Some("button")));

        // Rasterize and confirm non-blank output
        let bg = Color { r: 255, g: 255, b: 255, a: 255 };
        let fb = render_layout(&layout, 0, bg);
        assert_eq!(fb.width, 640);
        assert_eq!(fb.height, 480);
        let non_white = fb.pixels.chunks_exact(4).any(|p| p[0] != 255 || p[1] != 255 || p[2] != 255);
        assert!(non_white, "rendered framebuffer should contain drawn pixels");
    }

    #[test]
    fn layout_forms_preformatted_backgrounds_and_img_placeholder() {
        let html = r#"
            <div style="background: #eeeeee; padding: 8px; margin-top: 10px;">
              <pre>line1
line2</pre>
              <textarea placeholder="notes">hi</textarea>
              <select><option>One</option><option selected>Two</option></select>
              <input type="checkbox" checked>
              <img alt="logo">
            </div>
        "#;
        let doc = parse_and_style(html);
        let layout = layout_document(&doc, 400, 400);
        let texts = text_commands(&layout);

        // Preformatted lines keep separate vertical positions.
        let l1 = texts.iter().find(|t| t.2 == "line1").expect("missing line1");
        let l2 = texts.iter().find(|t| t.2 == "line2").expect("missing line2");
        assert!(l2.1 > l1.1, "expected pre lines on separate rows");

        // Select shows selected option, img shows alt placeholder.
        assert!(texts.iter().any(|t| t.2 == "Two"));
        assert!(texts.iter().any(|t| t.2 == "[img: logo]"));

        // Textarea, select, and checkbox all emit hit regions.
        assert!(layout.hits.iter().any(|h| doc.tag(h.node_id) == Some("textarea")));
        assert!(layout.hits.iter().any(|h| doc.tag(h.node_id) == Some("select")));
        assert!(layout.hits.iter().any(|h| doc.tag(h.node_id) == Some("input")));

        // Div background FillRect is emitted with expected gray color.
        assert!(layout.commands.iter().any(|c| matches!(
            c,
            RenderCommand::FillRect { color, h, .. }
            if *color == Color { r: 0xee, g: 0xee, b: 0xee, a: 255 } && *h > 20
        )));
    }

    #[test]
    fn layout_breaks_oversized_word_and_scrolls() {
        let long_word = "abcdefghij".repeat(4); // 40 chars = 320px at scale 1
        let html = format!("<p>{}</p>", long_word);
        let doc = parse_and_style(&html);
        let layout = layout_document(&doc, 100, 60);
        let texts = text_commands(&layout);
        assert!(texts.len() >= 4, "expected oversized word to split across lines");
        assert!(layout.content_height > 60, "content should exceed short viewport");

        let bg = Color { r: 255, g: 255, b: 255, a: 255 };
        let fb_top = render_layout(&layout, 0, bg);
        let fb_scrolled = render_layout(&layout, 30, bg);
        assert_ne!(fb_top.pixels, fb_scrolled.pixels, "scrolling should change framebuffer");
    }
}
