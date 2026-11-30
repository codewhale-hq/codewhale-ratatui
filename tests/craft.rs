use std::time::Duration;

use codewhale_ratatui::{
    DataDisplay, DataSparkline, DataTrend, Depth, Dialog, DialogWidth, MeterSegment, MicroBadge,
    MotionMode, MotionPolicy, OceanColumn, OceanPhase, OceanRamp, Ombre, Paint, Panel, Role,
    SegmentedMeter, WaterPalette,
    color::{
        ColorDepth, contrast_ratio, depth_shade, mix_oklab, oklab_ramp,
        paint_sculpted_border_colors, paint_translucent_shadow, relative_luminance, rgb,
        specular_lift, tint_keeping_luminance_oklab,
    },
    ocean::{OceanCausticFacts, OceanPaintFacts, ocean_volumetric_caustic},
    paint_border_shimmer, paint_drop_shadow, paint_specular_border, paint_working_glow_oklab,
    testing::{self, Profile},
};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
};

#[test]
fn oklab_mixing_preserves_endpoints_and_avoids_muddy_midtones() {
    let cyan = rgb(0x1e8fd8);
    let coral = rgb(0xe85d4a);
    assert_eq!(mix_oklab(cyan, coral, 0.0), cyan);
    assert_eq!(mix_oklab(cyan, coral, 1.0), coral);
    assert_eq!(mix_oklab(cyan, coral, -0.5), cyan);
    assert_eq!(mix_oklab(cyan, coral, 1.5), coral);
    assert_eq!(mix_oklab(cyan, coral, f32::NAN), cyan);

    let mid = mix_oklab(cyan, coral, 0.5);
    assert_ne!(mid, cyan);
    assert_ne!(mid, coral);
    assert!(relative_luminance(mid).unwrap() > 0.15);

    assert_eq!(oklab_ramp(&[], 0.5), Color::Reset);
    assert_eq!(oklab_ramp(&[cyan], 0.5), cyan);
    assert_eq!(oklab_ramp(&[cyan, coral], 0.0), cyan);
    assert_eq!(oklab_ramp(&[cyan, coral], 1.0), coral);

    let lifted = specular_lift(rgb(0x102a45), rgb(0xe6f1ff), 0.5);
    assert!(relative_luminance(lifted).unwrap() > relative_luminance(rgb(0x102a45)).unwrap());

    let shaded = depth_shade(rgb(0x102a45), 0.5);
    assert!(relative_luminance(shaded).unwrap() < relative_luminance(rgb(0x102a45)).unwrap());
    assert_eq!(depth_shade(Color::Reset, 0.5), Color::Reset);
    assert_eq!(specular_lift(Color::Reset, cyan, 0.5), Color::Reset);
}

#[test]
fn oklab_ombre_preserves_audited_luminance_and_contrast_floors() {
    for profile in [Profile::DarkTrue, Profile::LightTrue] {
        let theme = profile.theme();
        let area = Rect::new(0, 0, 40, 10);
        let mut buf = Buffer::empty(area);
        buf.set_style(area, theme.bg(Role::Background));
        let before_lum = relative_luminance(buf[(0, 0)].bg).unwrap();

        let tinted = tint_keeping_luminance_oklab(0x102a45, 0x1e8fd8, 0.5);
        let tinted_lum = relative_luminance(rgb(tinted)).unwrap();
        let base_lum = relative_luminance(rgb(0x102a45)).unwrap();
        assert!((tinted_lum - base_lum).abs() <= 0.005);

        Ombre::new(WaterPalette::Lagoon)
            .perceptual(true)
            .apply(area, &mut buf, &theme);
        let after_lum = relative_luminance(buf[(20, 5)].bg).unwrap();
        assert!((after_lum - before_lum).abs() <= 0.005);
        let fg = theme.color(Role::Foreground).unwrap();
        assert!(contrast_ratio(fg, buf[(20, 5)].bg).unwrap() >= 4.5);
    }
}

#[test]
fn volumetric_ocean_caustics_respect_motion_size_protection_and_contrast() {
    let theme = Profile::DarkTrue.theme();
    let ramp = OceanRamp::for_theme(&theme).unwrap();
    assert_eq!(
        ramp.color_at_context_oklab(0, 24, 0),
        ramp.color_at_context(0, 24, 0)
    );
    assert_eq!(
        ramp.color_at_context_oklab(23, 24, 0),
        ramp.color_at_context(23, 24, 0)
    );

    let area = Rect::new(0, 0, 60, 20);
    let mut active = Buffer::empty(area);
    active.set_style(area, theme.bg(Role::Background));
    active[(5, 2)]
        .set_symbol("A")
        .set_style(theme.fg(Role::Foreground).patch(theme.bg(Role::Background)));
    active[(10, 2)].modifier.insert(Modifier::REVERSED);

    let column = OceanColumn::new(Duration::from_millis(3_200), MotionMode::Full)
        .phase(OceanPhase::Working)
        .oklab_depth(true);
    column.apply(area, &mut active, &theme);

    let protected = [Rect::new(20, 0, 8, 6)];
    let before_caustics = active.clone();
    let facts = OceanCausticFacts {
        paint: OceanPaintFacts {
            protected: &protected,
            ..OceanPaintFacts::new(theme.color(Role::Background).unwrap())
        },
        elapsed: Duration::from_millis(3_200),
        band_rows: 10,
    };
    column.apply_volumetric_caustics(area, &mut active, &theme, &facts);

    let mut changed = 0usize;
    for y in 0..10 {
        for x in 0..60 {
            if active[(x, y)].bg != before_caustics[(x, y)].bg {
                changed += 1;
                let fg = theme.color(Role::Foreground).unwrap();
                assert!(contrast_ratio(fg, active[(x, y)].bg).unwrap() >= 4.5);
            }
        }
    }
    assert!(changed > 0, "volumetric caustics should shimmer open water");
    assert_eq!(
        active[(5, 2)],
        before_caustics[(5, 2)],
        "text cell stays untouched"
    );
    assert_eq!(
        active[(10, 2)],
        before_caustics[(10, 2)],
        "reversed cell stays untouched"
    );
    for y in 0..6 {
        for x in 20..28 {
            assert_eq!(
                active[(x, y)],
                before_caustics[(x, y)],
                "protected rect stays untouched"
            );
        }
    }

    for mode in [MotionMode::Reduced, MotionMode::Still] {
        let mut quiet = before_caustics.clone();
        OceanColumn::new(Duration::from_millis(3_200), mode)
            .oklab_depth(true)
            .apply_volumetric_caustics(area, &mut quiet, &theme, &facts);
        assert_eq!(quiet, before_caustics, "{mode:?} must not animate caustics");
    }

    let narrow = Rect::new(0, 0, 30, 8);
    let mut small = Buffer::empty(narrow);
    small.set_style(narrow, theme.bg(Role::Background));
    let before_small = small.clone();
    column.apply_volumetric_caustics(narrow, &mut small, &theme, &facts);
    assert_eq!(small, before_small);

    assert_eq!(ocean_volumetric_caustic(Duration::ZERO, 0, 10, 60, 10), 0.0);
}

#[test]
fn specular_borders_and_translucent_shadows_compose_over_water_and_degrade_cleanly() {
    let dark = Profile::DarkTrue.theme();
    let area = Rect::new(0, 0, 60, 18);
    let mut buf = Buffer::empty(area);
    buf.set_style(area, dark.bg(Role::Background));
    OceanColumn::new(Duration::ZERO, MotionMode::Still)
        .oklab_depth(true)
        .apply(area, &mut buf, &dark);

    let dialog = Dialog::new()
        .title("Confirm")
        .width(DialogWidth::Narrow)
        .body_rows(2)
        .specular(true)
        .shadow(true);
    let popup = dialog.rect(area, &dark);
    let under_right_bg = buf[(popup.right(), popup.y + 2)].bg;
    let under_bottom_bg = buf[(popup.x + 2, popup.bottom())].bg;
    dialog.draw(area, &mut buf, &dark);

    let top_mid = buf[(popup.x + popup.width / 2, popup.y)].fg;
    let bottom_mid = buf[(popup.x + popup.width / 2, popup.bottom() - 1)].fg;
    assert_ne!(
        top_mid, bottom_mid,
        "specular top rail must differ from shaded bottom rail"
    );

    let right_shadow_bg = buf[(popup.right(), popup.y + 2)].bg;
    assert_ne!(right_shadow_bg, under_right_bg);
    assert!(
        relative_luminance(right_shadow_bg).unwrap() < relative_luminance(under_right_bg).unwrap()
    );
    let penumbra_bg = buf[(popup.right() + 1, popup.y + 2)].bg;
    assert!(
        relative_luminance(penumbra_bg).unwrap() > relative_luminance(right_shadow_bg).unwrap()
            && relative_luminance(penumbra_bg).unwrap()
                < relative_luminance(under_right_bg).unwrap()
    );
    assert_eq!(buf[(popup.right(), popup.y)].symbol(), "▄");
    assert_eq!(buf[(popup.x + 2, popup.bottom())].symbol(), "▀");
    assert_eq!(buf[(popup.x + 2, popup.bottom())].bg, under_bottom_bg);

    for profile in [
        Profile::Dark256,
        Profile::Ansi16,
        Profile::NoColor,
        Profile::Ascii,
    ] {
        let theme = profile.theme();
        let mut fallback = Buffer::empty(area);
        fallback.set_style(area, theme.bg(Role::Background));
        let before = fallback.clone();
        paint_drop_shadow(popup, area, &mut fallback, &theme);
        assert_eq!(
            fallback,
            before,
            "{} must no-op drop shadow",
            profile.name()
        );
        paint_specular_border(popup, &mut fallback, &theme, true);
        assert_eq!(
            fallback,
            before,
            "{} must no-op specular border",
            profile.name()
        );
    }

    let mut reset_buf = Buffer::empty(area);
    let before_reset = reset_buf.clone();
    paint_translucent_shadow(popup, area, &mut reset_buf, ColorDepth::TrueColor, false);
    assert_eq!(
        reset_buf, before_reset,
        "Reset ground must never paint solid black shadows"
    );

    let mut ascii_buf = Buffer::empty(area);
    ascii_buf.set_style(area, Style::default().bg(rgb(0x102a45)));
    paint_translucent_shadow(popup, area, &mut ascii_buf, ColorDepth::TrueColor, true);
    assert_eq!(ascii_buf[(popup.x + 2, popup.bottom())].symbol(), " ");
    assert!(
        relative_luminance(ascii_buf[(popup.x + 2, popup.bottom())].bg).unwrap()
            < relative_luminance(rgb(0x102a45)).unwrap()
    );

    let mut border_buf = Buffer::empty(Rect::new(0, 0, 20, 6));
    let panel = Panel::new(Depth::Overlay).title("Glass").specular(true);
    panel.draw(Rect::new(0, 0, 20, 6), &mut border_buf, &dark);
    paint_sculpted_border_colors(
        Rect::new(0, 0, 20, 6),
        &mut border_buf,
        rgb(0x305070),
        rgb(0x70b8ff),
        rgb(0x0c1824),
        false,
    );
    assert!(testing::text(&border_buf).contains("Glass"));
}

#[test]
fn micro_badge_bevels_in_truecolor_and_degrades_across_all_profiles() {
    testing::assert_rules(1, |area, buf, theme| {
        MicroBadge::new("Live")
            .role(Role::Live)
            .dot(true)
            .paint(area, buf, theme);
    });

    let dark = Profile::DarkTrue.theme();
    let buf = testing::render(20, 1, |area, buf| {
        MicroBadge::new("OKLab")
            .role(Role::Accent)
            .paint(area, buf, &dark);
    });
    let rendered = testing::text(&buf);
    assert!(rendered.contains("▐OKLab▌"), "{rendered}");
    let body_cell = &buf[(1, 0)];
    assert!(contrast_ratio(body_cell.fg, body_cell.bg).unwrap() >= 4.5);

    for profile in [
        Profile::Dark256,
        Profile::Ansi16,
        Profile::NoColor,
        Profile::Ascii,
    ] {
        let theme = profile.theme();
        let buf = testing::render(20, 1, |area, buf| {
            MicroBadge::new("OKLab")
                .role(Role::Accent)
                .paint(area, buf, &theme);
        });
        assert!(
            testing::text(&buf).contains("[OKLab]"),
            "{}",
            profile.name()
        );
    }
}

#[test]
fn segmented_meter_supports_subpixel_segments_thresholds_and_all_profiles() {
    let segments = [
        MeterSegment::new("System", 20.0, Role::Accent),
        MeterSegment::new("History", 45.0, Role::Live),
        MeterSegment::new("Tools", 15.0, Role::Attention),
    ];

    for pressure in [false, true] {
        testing::assert_rules(2, |area, buf, theme| {
            SegmentedMeter::new(&segments, 100.0)
                .label("Context")
                .threshold(0.80)
                .pressure_gradient(pressure)
                .show_legend(true)
                .paint(area, buf, theme);
        });
    }

    let meter = SegmentedMeter::new(&segments, 100.0)
        .label("Context")
        .threshold(0.80);
    assert!((meter.used() - 80.0).abs() < 1e-6);
    assert!((meter.ratio() - 0.80).abs() < 1e-6);
    assert_eq!(
        meter.describe(),
        "Context: 80% (System 20%, History 45%, Tools 15%)"
    );

    let ascii = Profile::Ascii.theme();
    let buf = testing::render(50, 2, |area, buf| {
        SegmentedMeter::new(&segments, 100.0)
            .label("Context")
            .threshold(0.90)
            .show_legend(true)
            .paint(area, buf, &ascii);
    });
    let text = testing::text(&buf);
    assert!(
        text.contains("Context") && text.contains("80%") && text.contains('|'),
        "{text}"
    );
    assert!(text.is_ascii(), "{text}");

    let narrow = testing::render(14, 1, |area, buf| {
        SegmentedMeter::new(&segments, 100.0)
            .label("Context")
            .paint(area, buf, &Profile::DarkTrue.theme());
    });
    assert!(testing::text(&narrow).contains("80%"));
}

#[test]
fn area_fill_charts_keep_rules_and_paint_translucent_gradient_on_truecolor() {
    let values: Vec<f64> = (0..40)
        .map(|i| 30.0 + 20.0 * (f64::from(i) / 4.0).sin())
        .collect();

    testing::assert_rules(6, |area, buf, theme| {
        DataTrend::new("Latency", &values)
            .unit("ms")
            .rows(6)
            .area_fill(true)
            .paint(area, buf, theme);
    });
    testing::assert_rules(1, |area, buf, theme| {
        DataSparkline::new("Requests", &values)
            .unit("rpm")
            .area_fill(true)
            .paint(area, buf, theme);
    });

    let dark = Profile::DarkTrue.theme();
    let base_bg = dark.color(Role::Background).unwrap();
    let buf = testing::render(60, 6, |area, buf| {
        buf.set_style(area, dark.bg(Role::Background));
        DataTrend::new("Latency", &values)
            .rows(6)
            .area_fill(true)
            .paint(area, buf, &dark);
    });
    let mut shaded_cells = 0usize;
    for y in 1..6 {
        for x in 10..60 {
            if buf[(x, y)].bg != base_bg {
                shaded_cells += 1;
                if buf[(x, y)].symbol() != " " {
                    assert!(contrast_ratio(buf[(x, y)].fg, buf[(x, y)].bg).unwrap() >= 4.5);
                }
            }
        }
    }
    assert!(
        shaded_cells > 10,
        "expected translucent gradient area fill cells"
    );

    let display = DataDisplay::Trend {
        label: "Throughput".into(),
        unit: "tok/s".into(),
        values,
        rows: Some(5),
    };
    let via_view = testing::render(50, 5, |area, buf| {
        buf.set_style(area, dark.bg(Role::Background));
        display.view().area_fill(true).paint(area, buf, &dark);
    });
    assert!(testing::text(&via_view).contains("Throughput"));
}

#[test]
fn border_shimmer_and_oklab_working_glow_respect_motion_policy_and_preserve_titles() {
    let dark = Profile::DarkTrue.theme();
    let area = Rect::new(0, 0, 32, 6);
    let mut buf = Buffer::empty(area);
    Panel::new(Depth::Overlay)
        .title("Active Turn")
        .draw(area, &mut buf, &dark);

    let before = buf.clone();
    let full = MotionPolicy::new(MotionMode::Full, &dark);
    let reduced = MotionPolicy::new(MotionMode::Reduced, &dark);
    let base = dark.color(Role::BorderStrong).unwrap();
    let accent = dark.color(Role::Accent).unwrap();
    let fg = dark.color(Role::Foreground).unwrap();

    paint_border_shimmer(
        &mut buf,
        area,
        Duration::from_millis(100),
        full,
        base,
        accent,
        fg,
    );
    assert_eq!(buf, before, "shimmer must rest during EARN_DELAY");

    paint_border_shimmer(
        &mut buf,
        area,
        Duration::from_millis(2_000),
        reduced,
        base,
        accent,
        fg,
    );
    assert_eq!(buf, before, "shimmer must no-op under Reduced motion");

    paint_border_shimmer(
        &mut buf,
        area,
        Duration::from_millis(2_000),
        full,
        base,
        accent,
        fg,
    );
    assert_ne!(
        buf, before,
        "shimmer must illuminate border under Full motion"
    );
    assert!(testing::text(&buf).contains("Active Turn"));

    let mut glow_buf = Buffer::empty(Rect::new(0, 0, 20, 1));
    let bg = dark.color(Role::Background).unwrap();
    let live = dark.color(Role::Live).unwrap();
    glow_buf.set_stringn(0, 0, "Working 12s", 11, Style::default().fg(live).bg(bg));
    let before_glow = glow_buf.clone();
    paint_working_glow_oklab(
        &mut glow_buf,
        Rect::new(0, 0, 20, 1),
        "Working 12s",
        Duration::from_millis(1_100),
        full,
        fg,
        bg,
    );
    assert_ne!(glow_buf, before_glow);
    for x in 0..11 {
        let cell = &glow_buf[(x, 0)];
        if cell.symbol() != " " {
            assert!(contrast_ratio(cell.fg, bg).unwrap() >= 4.5);
        }
    }
}
