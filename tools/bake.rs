// Orthographic near side. Two bytes per pixel: reflectance and east-west slope.
use std::{f64::consts::PI, fs};
fn main() {
    let c = fs::read("target/color.raw").unwrap();
    let h = fs::read("target/dem.raw").unwrap();
    assert_eq!(c.len(), 2048 * 1024);
    assert_eq!(h.len(), 5760 * 2880 * 2);
    let mut out = Vec::new();
    for y in 0..640 {
        for x in 0..640 {
            let a = (x as f64 - 319.5) / 320.;
            let b = (y as f64 - 319.5) / 320.;
            let z = (1. - a * a - b * b).max(0.).sqrt();
            if z == 0. {
                out.extend([0, 128]);
                continue;
            }
            let u = 0.5 + a.atan2(z) / (2. * PI);
            let v = 0.5 + b.asin() / PI;
            let idx = (v * 2880.) as usize * 5760 + (u * 5760.) as usize;
            let height = |i: usize| u16::from_le_bytes([h[2 * i], h[2 * i + 1]]) as f64 * 0.5;
            let slope = (height(idx + 1) - height(idx - 1)) / (3790. * (1. - b * b).sqrt());
            let i = (v * 1024.) as usize * 2048 + (u * 2048.) as usize;
            out.extend([c[i], (128. + slope * 375.).clamp(0., 255.) as u8]);
        }
    }
    fs::write("assets/moon.bin", out).unwrap();
}
