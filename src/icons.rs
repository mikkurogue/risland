//! Vector glyphs painted with GPUI quads and paths, so the island needs no
//! icon theme. Every glyph fits a `size` × `size` box centred on `c`.

use gpui::{
    Bounds, Hsla, PathBuilder, Pixels, Point, Window, fill, point, px, quad, size,
    transparent_black,
};

mod rex;

pub use rex::rex;

fn pt(x: f32, y: f32) -> Point<Pixels> {
    point(px(x), px(y))
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
    Bounds::new(pt(x, y), size(px(w), px(h)))
}

/// A filled rectangle with rounded corners.
pub fn rounded_rect(window: &mut Window, b: Bounds<Pixels>, radius: f32, color: Hsla) {
    window.paint_quad(fill(b, color).corner_radii(px(radius)));
}

fn circle(window: &mut Window, cx: f32, cy: f32, r: f32, color: Hsla) {
    rounded_rect(window, rect(cx - r, cy - r, 2.0 * r, 2.0 * r), r, color);
}

fn polygon(window: &mut Window, points: &[(f32, f32)], color: Hsla) {
    let mut b = PathBuilder::fill();
    let points: Vec<_> = points.iter().map(|&(x, y)| pt(x, y)).collect();
    b.add_polygon(&points, true);
    if let Ok(path) = b.build() {
        window.paint_path(path, color);
    }
}

fn line(window: &mut Window, from: (f32, f32), to: (f32, f32), width: f32, color: Hsla) {
    let mut b = PathBuilder::stroke(px(width));
    b.move_to(pt(from.0, from.1));
    b.line_to(pt(to.0, to.1));
    if let Ok(path) = b.build() {
        window.paint_path(path, color);
    }
}

pub fn play(window: &mut Window, c: Point<Pixels>, s: f32, color: Hsla) {
    let (cx, cy) = (f32::from(c.x), f32::from(c.y));
    // Shifted right a little so the triangle looks centred.
    let h = s * 0.5;
    polygon(
        window,
        &[
            (cx - h * 0.75, cy - h),
            (cx + h, cy),
            (cx - h * 0.75, cy + h),
        ],
        color,
    );
}

pub fn pause(window: &mut Window, c: Point<Pixels>, s: f32, color: Hsla) {
    let (cx, cy) = (f32::from(c.x), f32::from(c.y));
    let w = s * 0.28;
    let gap = s * 0.2;
    rounded_rect(
        window,
        rect(cx - gap / 2.0 - w, cy - s / 2.0, w, s),
        s * 0.06,
        color,
    );
    rounded_rect(
        window,
        rect(cx + gap / 2.0, cy - s / 2.0, w, s),
        s * 0.06,
        color,
    );
}

/// Two triangles: forward points right, backward points left.
pub fn skip(window: &mut Window, c: Point<Pixels>, s: f32, forward: bool, color: Hsla) {
    let (cx, cy) = (f32::from(c.x), f32::from(c.y));
    let dir = if forward { 1.0 } else { -1.0 };
    let half_h = s * 0.34;
    let w = s * 0.5;
    for start in [-w, 0.0] {
        let base = cx + dir * start;
        let tip = cx + dir * (start + w);
        polygon(
            window,
            &[(base, cy - half_h), (tip, cy), (base, cy + half_h)],
            color,
        );
    }
}

pub fn speaker(
    window: &mut Window,
    c: Point<Pixels>,
    s: f32,
    level: f32,
    muted: bool,
    color: Hsla,
) {
    let (cx, cy) = (f32::from(c.x), f32::from(c.y));
    polygon(
        window,
        &[
            (cx - 0.5 * s, cy - 0.17 * s),
            (cx - 0.3 * s, cy - 0.17 * s),
            (cx - 0.06 * s, cy - 0.4 * s),
            (cx - 0.06 * s, cy + 0.4 * s),
            (cx - 0.3 * s, cy + 0.17 * s),
            (cx - 0.5 * s, cy + 0.17 * s),
        ],
        color,
    );
    let width = 0.09 * s;
    if muted {
        line(
            window,
            (cx + 0.14 * s, cy - 0.14 * s),
            (cx + 0.42 * s, cy + 0.14 * s),
            width,
            color,
        );
        line(
            window,
            (cx + 0.42 * s, cy - 0.14 * s),
            (cx + 0.14 * s, cy + 0.14 * s),
            width,
            color,
        );
        return;
    }
    let waves = [(0.0, 0.22), (0.5, 0.42)];
    for (threshold, radius) in waves {
        if level <= threshold {
            continue;
        }
        let r = radius * s;
        let k = std::f32::consts::FRAC_1_SQRT_2;
        let ox = cx - 0.06 * s;
        let mut b = PathBuilder::stroke(px(width));
        b.move_to(pt(ox + r * k, cy - r * k));
        b.arc_to(
            point(px(r), px(r)),
            px(0.0),
            false,
            true,
            pt(ox + r * k, cy + r * k),
        );
        if let Ok(path) = b.build() {
            window.paint_path(path, color);
        }
    }
}

pub fn sun(window: &mut Window, c: Point<Pixels>, s: f32, color: Hsla) {
    let (cx, cy) = (f32::from(c.x), f32::from(c.y));
    circle(window, cx, cy, s * 0.2, color);
    for i in 0..8 {
        let (sin, cos) = (i as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
        line(
            window,
            (cx + cos * s * 0.33, cy + sin * s * 0.33),
            (cx + cos * s * 0.46, cy + sin * s * 0.46),
            s * 0.08,
            color,
        );
    }
}

pub fn bolt(window: &mut Window, c: Point<Pixels>, s: f32, color: Hsla) {
    let (cx, cy) = (f32::from(c.x), f32::from(c.y));
    let pts = [
        (0.1, -0.5),
        (-0.3, 0.08),
        (-0.02, 0.08),
        (-0.1, 0.5),
        (0.3, -0.08),
        (0.02, -0.08),
    ];
    polygon(window, &pts.map(|(x, y)| (cx + x * s, cy + y * s)), color);
}

pub fn music_note(window: &mut Window, c: Point<Pixels>, s: f32, color: Hsla) {
    let (cx, cy) = (f32::from(c.x), f32::from(c.y));
    circle(window, cx - 0.08 * s, cy + 0.26 * s, 0.16 * s, color);
    rounded_rect(
        window,
        rect(cx, cy - 0.42 * s, 0.08 * s, 0.68 * s),
        0.0,
        color,
    );
    polygon(
        window,
        &[
            (cx + 0.04 * s, cy - 0.42 * s),
            (cx + 0.36 * s, cy - 0.3 * s),
            (cx + 0.36 * s, cy - 0.14 * s),
            (cx + 0.04 * s, cy - 0.26 * s),
        ],
        color,
    );
}

pub fn keyboard(window: &mut Window, c: Point<Pixels>, s: f32, color: Hsla) {
    let (cx, cy) = (f32::from(c.x), f32::from(c.y));
    let frame = rect(cx - 0.46 * s, cy - 0.3 * s, 0.92 * s, 0.6 * s);
    window.paint_quad(quad(
        frame,
        px(0.1 * s),
        transparent_black(),
        px(0.07 * s),
        color,
        gpui::BorderStyle::Solid,
    ));
    let k = 0.1 * s;
    for row in 0..2 {
        for col in 0..4 {
            let x = cx - 0.3 * s + col as f32 * 0.2 * s - k / 2.0;
            let y = cy - 0.15 * s + row as f32 * 0.15 * s - k / 2.0;
            rounded_rect(window, rect(x, y, k, k), k * 0.2, color);
        }
    }
    rounded_rect(
        window,
        rect(cx - 0.2 * s, cy + 0.13 * s, 0.4 * s, 0.07 * s),
        0.03 * s,
        color,
    );
}

pub fn workspaces(window: &mut Window, c: Point<Pixels>, s: f32, color: Hsla) {
    let (cx, cy) = (f32::from(c.x), f32::from(c.y));
    let cell = s * 0.38;
    let gap = s * 0.12;
    for (dx, dy) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
        let x = cx - cell - gap / 2.0 + dx * (cell + gap);
        let y = cy - cell - gap / 2.0 + dy * (cell + gap);
        rounded_rect(window, rect(x, y, cell, cell), cell * 0.25, color);
    }
}

/// A battery outline with its fill at `level` (0 to 1).
pub fn battery(
    window: &mut Window,
    c: Point<Pixels>,
    s: f32,
    level: f32,
    outline: Hsla,
    fill_color: Hsla,
) {
    let (cx, cy) = (f32::from(c.x), f32::from(c.y));
    let w = 0.86 * s;
    let h = 0.44 * s;
    let x = cx - 0.5 * s;
    let y = cy - h / 2.0;
    let border = 0.06 * s;
    window.paint_quad(quad(
        rect(x, y, w, h),
        px(0.12 * s),
        transparent_black(),
        px(border),
        outline,
        gpui::BorderStyle::Solid,
    ));
    rounded_rect(
        window,
        rect(x + w + border * 0.5, cy - 0.09 * s, 0.07 * s, 0.18 * s),
        0.03 * s,
        outline,
    );
    let pad = border * 2.0;
    let inner_w = (w - 2.0 * pad) * level.clamp(0.0, 1.0);
    if inner_w > 0.5 {
        rounded_rect(
            window,
            rect(x + pad, y + pad, inner_w, h - 2.0 * pad),
            0.05 * s,
            fill_color,
        );
    }
}

/// An arc of radius `r` around `(cx, cy)` from angle `a0` to `a1` (radians,
/// clockwise from the top), stroked `width` wide.
fn arc(
    window: &mut Window,
    (cx, cy): (f32, f32),
    r: f32,
    (a0, a1): (f32, f32),
    width: f32,
    color: Hsla,
) {
    let at = |a: f32| pt(cx + r * a.sin(), cy - r * a.cos());
    let mut b = PathBuilder::stroke(px(width));
    b.move_to(at(a0));
    let large = (a1 - a0).abs() > std::f32::consts::PI;
    b.arc_to(point(px(r), px(r)), px(0.0), large, a1 > a0, at(a1));
    if let Ok(path) = b.build() {
        window.paint_path(path, color);
    }
}

/// The IEC power symbol: an open ring with a bar through the gap.
pub fn power(window: &mut Window, c: Point<Pixels>, s: f32, color: Hsla) {
    let (cx, cy) = (f32::from(c.x), f32::from(c.y));
    let width = 0.11 * s;
    let gap = 0.75;
    arc(
        window,
        (cx, cy + 0.04 * s),
        0.36 * s,
        (gap, std::f32::consts::TAU - gap),
        width,
        color,
    );
    line(
        window,
        (cx, cy - 0.46 * s),
        (cx, cy - 0.02 * s),
        width,
        color,
    );
}

/// A bell with its clapper.
pub fn bell(window: &mut Window, c: Point<Pixels>, s: f32, color: Hsla) {
    let (cx, cy) = (f32::from(c.x), f32::from(c.y));
    let mut b = PathBuilder::fill();
    b.move_to(pt(cx - 0.4 * s, cy + 0.24 * s));
    b.line_to(pt(cx - 0.3 * s, cy + 0.08 * s));
    b.line_to(pt(cx - 0.3 * s, cy - 0.08 * s));
    b.arc_to(
        point(px(0.3 * s), px(0.32 * s)),
        px(0.0),
        false,
        true,
        pt(cx + 0.3 * s, cy - 0.08 * s),
    );
    b.line_to(pt(cx + 0.3 * s, cy + 0.08 * s));
    b.line_to(pt(cx + 0.4 * s, cy + 0.24 * s));
    b.close();
    if let Ok(path) = b.build() {
        window.paint_path(path, color);
    }
    circle(window, cx, cy + 0.34 * s, 0.1 * s, color);
}

/// A crescent moon, open towards the top right.
pub fn moon(window: &mut Window, c: Point<Pixels>, s: f32, color: Hsla) {
    let (cx, cy) = (f32::from(c.x), f32::from(c.y));
    // The moon is a circle of radius `outer` minus one of radius `inner`
    // whose centre sits `d` towards the top right. Both edges meet where
    // the circles cross, `a` along that direction and `h` to either side.
    let (outer, inner, d) = (0.4 * s, 0.32 * s, 0.26 * s);
    let a = (outer * outer - inner * inner + d * d) / (2.0 * d);
    let h = (outer * outer - a * a).sqrt();
    let k = std::f32::consts::FRAC_1_SQRT_2;
    let (mx, my) = (cx + a * k, cy - a * k);
    let p1 = pt(mx + h * k, my + h * k);
    let p2 = pt(mx - h * k, my - h * k);
    let mut b = PathBuilder::fill();
    b.move_to(p1);
    b.arc_to(point(px(outer), px(outer)), px(0.0), true, true, p2);
    b.arc_to(point(px(inner), px(inner)), px(0.0), false, false, p1);
    b.close();
    if let Ok(path) = b.build() {
        window.paint_path(path, color);
    }
}

/// A stopwatch: a ring with a button on top and one hand.
pub fn timer(window: &mut Window, c: Point<Pixels>, s: f32, color: Hsla) {
    let (cx, cy) = (f32::from(c.x), f32::from(c.y) + 0.06 * s);
    let r = 0.34 * s;
    let width = 0.1 * s;
    let pi = std::f32::consts::PI;
    arc(window, (cx, cy), r, (0.0, pi), width, color);
    arc(window, (cx, cy), r, (pi, 2.0 * pi), width, color);
    line(window, (cx, cy - r), (cx, cy - r - 0.1 * s), width, color);
    line(
        window,
        (cx - 0.12 * s, cy - r - 0.12 * s),
        (cx + 0.12 * s, cy - r - 0.12 * s),
        width,
        color,
    );
    line(
        window,
        (cx, cy),
        (cx + 0.14 * s, cy - 0.14 * s),
        width,
        color,
    );
}

/// A microphone: a capsule in a cradle on a stem.
pub fn mic(window: &mut Window, c: Point<Pixels>, s: f32, color: Hsla) {
    let (cx, cy) = (f32::from(c.x), f32::from(c.y));
    let width = 0.1 * s;
    rounded_rect(
        window,
        rect(cx - 0.15 * s, cy - 0.46 * s, 0.3 * s, 0.56 * s),
        0.15 * s,
        color,
    );
    let pi = std::f32::consts::PI;
    arc(
        window,
        (cx, cy - 0.06 * s),
        0.27 * s,
        (pi / 2.0, 1.5 * pi),
        width,
        color,
    );
    line(
        window,
        (cx, cy + 0.21 * s),
        (cx, cy + 0.42 * s),
        width,
        color,
    );
}

/// A video camera: a body with a lens hood on the right.
pub fn camera(window: &mut Window, c: Point<Pixels>, s: f32, color: Hsla) {
    let (cx, cy) = (f32::from(c.x), f32::from(c.y));
    rounded_rect(
        window,
        rect(cx - 0.46 * s, cy - 0.26 * s, 0.6 * s, 0.52 * s),
        0.1 * s,
        color,
    );
    polygon(
        window,
        &[
            (cx + 0.18 * s, cy - 0.06 * s),
            (cx + 0.46 * s, cy - 0.24 * s),
            (cx + 0.46 * s, cy + 0.24 * s),
            (cx + 0.18 * s, cy + 0.06 * s),
        ],
        color,
    );
}

/// A monitor on a stand.
pub fn screen(window: &mut Window, c: Point<Pixels>, s: f32, color: Hsla) {
    let (cx, cy) = (f32::from(c.x), f32::from(c.y));
    rounded_rect(
        window,
        rect(cx - 0.46 * s, cy - 0.38 * s, 0.92 * s, 0.6 * s),
        0.08 * s,
        color,
    );
    let width = 0.1 * s;
    line(
        window,
        (cx, cy + 0.22 * s),
        (cx, cy + 0.38 * s),
        width,
        color,
    );
    line(
        window,
        (cx - 0.2 * s, cy + 0.4 * s),
        (cx + 0.2 * s, cy + 0.4 * s),
        width,
        color,
    );
}

/// The Bluetooth rune.
pub fn bluetooth(window: &mut Window, c: Point<Pixels>, s: f32, color: Hsla) {
    let (cx, cy) = (f32::from(c.x), f32::from(c.y));
    let mut b = PathBuilder::stroke(px(0.09 * s));
    b.move_to(pt(cx - 0.22 * s, cy - 0.2 * s));
    b.line_to(pt(cx + 0.2 * s, cy + 0.2 * s));
    b.line_to(pt(cx, cy + 0.42 * s));
    b.line_to(pt(cx, cy - 0.42 * s));
    b.line_to(pt(cx + 0.2 * s, cy - 0.2 * s));
    b.line_to(pt(cx - 0.22 * s, cy + 0.2 * s));
    if let Ok(path) = b.build() {
        window.paint_path(path, color);
    }
}

/// A pair of headphones: a solid arched headband with two ear cups.
pub fn headphones(window: &mut Window, c: Point<Pixels>, s: f32, color: Hsla) {
    let (cx, cy) = (f32::from(c.x), f32::from(c.y));
    // The band is a half-annulus, filled as a polygon so it stays crisp at
    // chip size; the cups are rounded rectangles where the band ends.
    let cy = cy + 0.02 * s;
    let (outer, inner) = (0.40 * s, 0.25 * s);
    let steps = 24;
    let mut points = Vec::with_capacity(steps * 2 + 2);
    for i in 0..=steps {
        let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * i as f32 / steps as f32;
        points.push((cx + outer * a.sin(), cy - outer * a.cos()));
    }
    for i in (0..=steps).rev() {
        let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * i as f32 / steps as f32;
        points.push((cx + inner * a.sin(), cy - inner * a.cos()));
    }
    polygon(window, &points, color);

    let (w, h, r) = (0.19 * s, 0.36 * s, 0.08 * s);
    rounded_rect(window, rect(cx - 0.44 * s, cy - 0.02 * s, w, h), r, color);
    rounded_rect(window, rect(cx + 0.25 * s, cy - 0.02 * s, w, h), r, color);
}

/// A game controller: a filled body with a d-pad and buttons cut out.
pub fn gamepad(window: &mut Window, c: Point<Pixels>, s: f32, color: Hsla) {
    let (cx, cy) = (f32::from(c.x), f32::from(c.y));
    let at = |x: f32, y: f32| pt(cx + x * s, cy + y * s);
    let mut b = PathBuilder::fill();
    // The body: two shoulders, two grips and a shallow waist between them.
    b.move_to(at(0.0, -0.29));
    b.cubic_bezier_to(at(0.44, -0.08), at(0.19, -0.29), at(0.34, -0.22));
    b.cubic_bezier_to(at(0.40, 0.26), at(0.53, 0.06), at(0.53, 0.30));
    b.cubic_bezier_to(at(0.12, 0.14), at(0.30, 0.35), at(0.22, 0.22));
    b.line_to(at(-0.12, 0.14));
    b.cubic_bezier_to(at(-0.40, 0.26), at(-0.22, 0.22), at(-0.30, 0.35));
    b.cubic_bezier_to(at(-0.44, -0.08), at(-0.53, 0.30), at(-0.53, 0.06));
    b.cubic_bezier_to(at(0.0, -0.29), at(-0.34, -0.22), at(-0.19, -0.29));
    b.close();

    // D-pad: a plus-shaped hole on the left.
    let (dx, dy, arm, half) = (-0.23, 0.01, 0.11, 0.035);
    let cross = [
        (dx - half, dy - arm),
        (dx + half, dy - arm),
        (dx + half, dy - half),
        (dx + arm, dy - half),
        (dx + arm, dy + half),
        (dx + half, dy + half),
        (dx + half, dy + arm),
        (dx - half, dy + arm),
        (dx - half, dy + half),
        (dx - arm, dy + half),
        (dx - arm, dy - half),
        (dx - half, dy - half),
    ];
    b.move_to(at(cross[0].0, cross[0].1));
    for &(x, y) in &cross[1..] {
        b.line_to(at(x, y));
    }
    b.close();

    // Two round button holes on the right, as cubic circles so even-odd
    // fill cuts them out of the body.
    let k = 0.552_284_8;
    for (bx, by) in [(0.15, -0.06), (0.28, 0.05)] {
        let r = 0.05;
        b.move_to(at(bx, by - r));
        b.cubic_bezier_to(
            at(bx + r, by),
            at(bx + k * r, by - r),
            at(bx + r, by - k * r),
        );
        b.cubic_bezier_to(
            at(bx, by + r),
            at(bx + r, by + k * r),
            at(bx + k * r, by + r),
        );
        b.cubic_bezier_to(
            at(bx - r, by),
            at(bx - k * r, by + r),
            at(bx - r, by + k * r),
        );
        b.cubic_bezier_to(
            at(bx, by - r),
            at(bx - r, by - k * r),
            at(bx - k * r, by - r),
        );
        b.close();
    }
    if let Ok(path) = b.build() {
        window.paint_path(path, color);
    }
}

/// A diagonal cross.
pub fn close(window: &mut Window, c: Point<Pixels>, s: f32, color: Hsla) {
    let (cx, cy) = (f32::from(c.x), f32::from(c.y));
    let h = 0.32 * s;
    let width = 0.12 * s;
    line(window, (cx - h, cy - h), (cx + h, cy + h), width, color);
    line(window, (cx + h, cy - h), (cx - h, cy + h), width, color);
}

/// A chevron: pointing right, or left when `back`.
pub fn chevron(window: &mut Window, c: Point<Pixels>, s: f32, back: bool, color: Hsla) {
    let (cx, cy) = (f32::from(c.x), f32::from(c.y));
    let d = if back { -1.0 } else { 1.0 };
    let width = 0.13 * s;
    line(
        window,
        (cx - 0.15 * s * d, cy - 0.3 * s),
        (cx + 0.15 * s * d, cy),
        width,
        color,
    );
    line(
        window,
        (cx + 0.15 * s * d, cy),
        (cx - 0.15 * s * d, cy + 0.3 * s),
        width,
        color,
    );
}

/// A check mark.
pub fn check(window: &mut Window, c: Point<Pixels>, s: f32, color: Hsla) {
    let (cx, cy) = (f32::from(c.x), f32::from(c.y));
    let width = 0.13 * s;
    line(
        window,
        (cx - 0.32 * s, cy),
        (cx - 0.08 * s, cy + 0.24 * s),
        width,
        color,
    );
    line(
        window,
        (cx - 0.08 * s, cy + 0.24 * s),
        (cx + 0.34 * s, cy - 0.26 * s),
        width,
        color,
    );
}

/// A filled dot.
pub fn dot(window: &mut Window, c: Point<Pixels>, s: f32, color: Hsla) {
    circle(window, f32::from(c.x), f32::from(c.y), s / 2.0, color);
}
