use super::*;
const SURFACE: &[u8; 640 * 640 * 2] = include_bytes!("../../assets/moon.bin");
pub const W: usize = 520;
pub const H: usize = 676;
const GOLD: u32 = 0xffd497;
const WHITE: u32 = 0xf6f7ff;
const DIM: u32 = 0xa4b4cd;
fn rgb(r: f32, g: f32, b: f32) -> u32 {
    ((r.min(255.) as u8 as u32) << 16)
        | ((g.min(255.) as u8 as u32) << 8)
        | b.min(255.) as u8 as u32
}
pub fn sky() -> Vec<u32> {
    let mut pixels = vec![0; W * H];
    let mut seed = 5247u32;
    for (i, p) in pixels.iter_mut().enumerate() {
        let x = (i % W) as f32 - 260.;
        let y = (i / W) as f32 - 210.;
        let radius = x.hypot(y);
        let glow = (-(radius - 138.).abs() / 67.).exp();
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let star = if seed % 417 == 0 && y < 146. {
            ((seed >> 24) as f32) * 0.63
        } else {
            0.
        };
        let ring = if (radius - 154.).abs() < 0.45 {
            19.
        } else {
            0.
        };
        let v = star + ring;
        *p = rgb(
            9. + glow * 22. + v,
            16. + glow * 39. + v,
            31. + glow * 62. + v,
        );
    }
    pixels
}
// Orthographic projection, Sun in the horizontal plane. The texture stores
// the slope along longitude, which tilts the normal near the terminator.
fn disk(buf: &mut [u32], stride: usize, cx: i32, cy: i32, r: i32, k: f32, waxing: bool) {
    let front = 2. * k - 1.;
    let side = (1. - front * front).max(0.).sqrt() * if waxing { 1. } else { -1. };
    for j in -r..r {
        for i in -r..r {
            let x = (i as f32 + 0.5) / r as f32;
            let y = (j as f32 + 0.5) / r as f32;
            let rr = 1. - x * x - y * y;
            if rr <= 0. {
                continue;
            }
            let z = rr.sqrt();
            let q = ((1. + y) * 320.) as usize * 640 + ((1. + x) * 320.) as usize;
            let albedo = (SURFACE[2 * q] as f32 / 190.).clamp(0.35, 1.3);
            let slope = (SURFACE[2 * q + 1] as f32 - 128.) / 200.;
            let mu = side * x + front * z;
            let incidence = (mu - slope * (side * z - front * x)).max(0.);
            let sunlight = (incidence / (incidence + z + 0.015) * 1.9).sqrt()
                * (mu * 24. + 0.65).clamp(0., 1.);
            let light = sunlight * albedo * 178.;
            let dark = albedo * (0.78 + 0.22 * z);
            let edge = (rr * r as f32 * 0.5).clamp(0., 1.);
            let rim = (1. - edge) * if r < 20 { 115. } else { 46. };
            buf[(cy + j) as usize * stride + (cx + i) as usize] = rgb(
                20. * dark + light * 1.065 * edge + rim * 0.7,
                32. * dark + light * 1.015 * edge + rim * 0.8,
                51. * dark + light * 0.94 * edge + rim,
            );
        }
    }
}
/// Downsample a 2x disk with separate coverage to avoid dark alpha fringes.
pub fn thumbnail(t: i64) -> crate::client::Image {
    use base64::{engine::general_purpose::STANDARD, Engine};
    const N: usize = 64;
    let (k, a) = astro::light(t);
    let mut pixels = vec![0; 4 * N * N];
    disk(
        &mut pixels,
        2 * N,
        N as i32,
        N as i32,
        63,
        k as f32,
        a < 180.,
    );
    let mut rgba = Vec::with_capacity(N * N * 4);
    for y in 0..N {
        for x in 0..N {
            let mut sum = [0u32; 3];
            let mut count = 0;
            for v in 2 * y..2 * y + 2 {
                for u in 2 * x..2 * x + 2 {
                    let c = pixels[v * 2 * N + u];
                    if c == 0 {
                        continue;
                    }
                    count += 1;
                    // Boost earthshine and draw a fine rim for dark taskbars.
                    let rim = if (u as f32 - 63.5).hypot(v as f32 - 63.5) > 59.5 {
                        88
                    } else {
                        0
                    };
                    for (i, total) in sum.iter_mut().enumerate() {
                        let channel = (c >> (16 - 8 * i)) & 255;
                        let lift = [28, 32, 34][i] * channel.min(32) * (140 - channel.min(140))
                            / (32 * 120);
                        *total += (channel + lift).max(rim);
                    }
                }
            }
            for total in sum {
                rgba.push((total / count.max(1)) as u8);
            }
            rgba.push(((255 * count + 2) / 4) as u8);
        }
    }
    crate::client::Image {
        width: N,
        height: N,
        rgba: STANDARD.encode(rgba),
    }
}
unsafe fn label(dc: HDC, x: i32, y: i32, size: i32, weight: i32, color: u32, s: &str) {
    if s.is_empty() {
        return;
    }
    let font = CreateFontW(
        -size,
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        1,
        0,
        0,
        4,
        0,
        w!("Segoe UI"),
    );
    let old = SelectObject(dc, font);
    SetTextColor(dc, color.swap_bytes() >> 8);
    let text: Vec<_> = s.encode_utf16().collect();
    let mut area = RECT {
        left: x - 260,
        right: x + 260,
        top: y - 24,
        bottom: y + 24,
    };
    DrawTextW(
        dc,
        text.as_ptr(),
        text.len() as i32,
        &mut area,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );
    SelectObject(dc, old);
    DeleteObject(font);
}
unsafe fn pill(dc: HDC, x: i32, y: i32, width: i32, h: i32, color: u32) {
    let brush = CreateSolidBrush(color.swap_bytes() >> 8);
    let old = SelectObject(dc, brush);
    let pen = SelectObject(dc, GetStockObject(NULL_PEN));
    RoundRect(dc, x, y, x + width, y + h, h, h);
    SelectObject(dc, old);
    SelectObject(dc, pen);
    DeleteObject(brush);
}
pub unsafe fn paint(dc: HDC, buf: &mut [u32], m: &Model) {
    let t = m.time();
    let (k, a) = astro::light(t);
    buf.copy_from_slice(&m.bg);
    if m.tab == 0 {
        disk(buf, W, 260, 210, 137, k as f32, a < 180.);
        for (i, &time) in m.stops.iter().enumerate() {
            let (k, a) = astro::light(time);
            disk(buf, W, 52 + i as i32 * 104, 484, 13, k as f32, a < 180.);
        }
    } else {
        for y in 0..H {
            for p in &mut buf[y * W..(y + 1) * W] {
                *p = (*p & 0xfefefe) >> 1;
            }
        }
        if m.tab == 1 {
            for (i, (_, time)) in astro::phase(t).3.into_iter().enumerate() {
                let (light, angle) = astro::light(time);
                disk(
                    buf,
                    W,
                    90,
                    176 + 112 * i as i32,
                    36,
                    light as f32,
                    angle < 180.,
                );
            }
        }
    }
    SetBkMode(dc, TRANSPARENT as i32);
    let date = platform::local(t);
    label(
        dc,
        99,
        32,
        14,
        700,
        GOLD,
        ["ЛУННЫЙ ЦИКЛ", "ФАЗЫ ЛУНЫ", "ВОСХОДЫ"][m.tab],
    );
    label(
        dc,
        386,
        32,
        15,
        500,
        DIM,
        &format!(
            "{:02}.{:02}.{}   ·   {}",
            date.wDay,
            date.wMonth,
            date.wYear,
            clock(t)
        ),
    );
    for (i, title) in ["Цикл", "Фазы", "Восходы"].into_iter().enumerate() {
        let x = 110 + 150 * i as i32;
        if i == m.tab {
            pill(dc, x - 68, 623, 136, 38, 0x1c2a42);
        }
        label(
            dc,
            x,
            641,
            16,
            600,
            if i == m.tab { GOLD } else { DIM },
            title,
        );
    }
    if m.tab == 1 {
        label(dc, 260, 89, 21, 600, GOLD, "Ближайшие фазы");
        for (i, (j, time)) in astro::phase(t).3.into_iter().enumerate() {
            let y = 176 + 112 * i as i32;
            let date = platform::local(time);
            label(dc, 300, y - 14, 21, 600, WHITE, crate::PHASES[2 * j]);
            label(
                dc,
                300,
                y + 16,
                17,
                500,
                DIM,
                &format!("{:02}.{:02}   ·   {}", date.wDay, date.wMonth, clock(time)),
            );
        }
        label(dc, 260, 588, 15, 400, DIM, "Время компьютера");
        return;
    }
    if m.tab == 2 {
        if let Some(place) = crate::location() {
            label(
                dc,
                260,
                93,
                18,
                600,
                GOLD,
                &format!(
                    "{}  ·  время компьютера",
                    place.name.chars().take(24).collect::<String>()
                ),
            );
            label(dc, 260, 357, 20, 600, GOLD, "Границы сумерек");
            for (i, (name, value)) in crate::event_rows(t, &place).into_iter().enumerate() {
                let y = 157 + i as i32 * 67 + if i >= 3 { 67 } else { 0 };
                pill(dc, 26, y - 27, 468, 54, 0x142036);
                label(dc, 130, y, 17, 500, DIM, name);
                label(dc, 352, y, 17, 600, WHITE, &value);
            }
        } else {
            label(dc, 260, 265, 23, 600, GOLD, "Восходы и сумерки");
            label(
                dc,
                260,
                325,
                17,
                500,
                WHITE,
                "Выберите город в «Погода и аккаунты»",
            );
            label(
                dc,
                260,
                355,
                17,
                500,
                DIM,
                "и включите «Координаты для Tycho»",
            );
        }
        return;
    }
    label(dc, 260, 387, 30, 600, WHITE, phase_name(a));
    let age = if t >= m.stops[4] {
        0.
    } else {
        (t - m.stops[0]) as f64 / 86400.
    };
    label(
        dc,
        260,
        425,
        17,
        400,
        DIM,
        &format!(
            "Освещено {:.1}%     ·     Возраст {:.1} сут.",
            k * 100.,
            age
        ),
    );
    let pos = 52 + (m.position() * 416.).round() as i32;
    pill(dc, 52, 510, 417, 4, 0x33445e);
    pill(dc, 52, 510, pos - 51, 4, GOLD);
    pill(dc, pos - 7, 505, 15, 15, GOLD);
    for (i, &time) in m.stops.iter().enumerate() {
        let d = platform::local(time);
        label(
            dc,
            52 + i as i32 * 104,
            535,
            13,
            500,
            DIM,
            &format!("{:02}.{:02}", d.wDay, d.wMonth),
        );
    }
    pill(dc, 46, 564, 208, 42, GOLD);
    label(
        dc,
        150,
        584,
        16,
        600,
        0x111a2b,
        if m.playing {
            "Ⅱ   Пауза"
        } else {
            "▷   Воспроизвести"
        },
    );
    pill(dc, 266, 564, 208, 42, 0x1c2a42);
    label(
        dc,
        370,
        584,
        16,
        600,
        WHITE,
        if m.live {
            "Сейчас  •"
        } else {
            "Сейчас"
        },
    );
}
