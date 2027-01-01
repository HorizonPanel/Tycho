//! Approximate geocentric positions. Angles in degrees, times in UTC Unix seconds.
//! Orbital elements and perturbations: https://stjarnhimlen.se/comp/ppcomp.html
fn sin(x: f64) -> f64 {
    x.to_radians().sin()
}
fn cos(x: f64) -> f64 {
    x.to_radians().cos()
}
fn atan(y: f64, x: f64) -> f64 {
    y.atan2(x).to_degrees()
}

fn orbit(m: f64, e: f64) -> (f64, f64) {
    let mut a = m.to_radians();
    for _ in 0..5 {
        a = m.to_radians() + e * a.sin();
    }
    (
        atan((1. - e * e).sqrt() * a.sin(), a.cos() - e),
        1. - e * a.cos(),
    )
}

struct Sky {
    sun: f64,
    moon: f64,
    lat: f64,
    radius: f64,
    tilt: f64,
    sidereal: f64,
}
fn sky(t: i64) -> Sky {
    let d = t as f64 / 86400. - 10956.;
    let s = 356.047 + 0.9856002585 * d;
    let w = 282.9404 + 0.0000470935 * d;
    let sun = orbit(s, 0.016709 - 1.151e-9 * d).0 + w;
    let n = 125.1228 - 0.0529538083 * d;
    let p = 318.0634 + 0.1643573223 * d;
    let m = 115.3654 + 13.0649929509 * d;
    let f = m + p;
    let a = n + f - s - w;
    let (v, r) = orbit(m, 0.0549);
    let u = v + p;
    let moon = n + atan(sin(u) * cos(5.1454), cos(u)) - 1.274 * sin(m - 2. * a)
        + 0.658 * sin(2. * a)
        - 0.186 * sin(s)
        - 0.059 * sin(2. * m - 2. * a)
        - 0.057 * sin(m - 2. * a + s)
        + 0.053 * sin(m + 2. * a)
        + 0.046 * sin(2. * a - s)
        + 0.041 * sin(m - s)
        - 0.035 * sin(a)
        - 0.031 * sin(m + s)
        - 0.015 * sin(2. * f - 2. * a)
        + 0.011 * sin(m - 4. * a);
    let lat = (sin(u) * sin(5.1454)).asin().to_degrees()
        - 0.173 * sin(f - 2. * a)
        - 0.055 * sin(m - f - 2. * a)
        - 0.046 * sin(m + f - 2. * a)
        + 0.033 * sin(f + 2. * a)
        + 0.017 * sin(2. * m + f);
    let radius = 60.2666 * r - 0.58 * cos(m - 2. * a) - 0.46 * cos(2. * a);
    Sky {
        sun,
        moon,
        lat,
        radius,
        tilt: 23.4393 - 3.563e-7 * d,
        sidereal: 280.46061837 + 360.98564736629 * (d - 1.5),
    }
}
fn angle(t: i64) -> f64 {
    let s = sky(t);
    (s.moon - s.sun).rem_euclid(360.)
}

/// Illuminated fraction and elongation in degrees (waxing before 180°).
pub fn light(t: i64) -> (f64, f64) {
    let s = sky(t);
    let a = (s.moon - s.sun).rem_euclid(360.);
    ((1. - cos(a) * cos(s.lat)) / 2., a)
}

pub fn phase(t: i64) -> (usize, f64, f64, [(usize, i64); 4]) {
    let (k, a) = light(t);
    // Unwrap around each target within a bracket narrower than a lunation.
    let crossing = |target: f64| {
        let estimate = t + ((target - a) * 7087.) as i64;
        let (mut lo, mut hi) = (estimate - 4 * 86400, estimate + 4 * 86400);
        while hi - lo > 1 {
            let mid = (hi + lo) / 2;
            if (angle(mid) - target + 180.).rem_euclid(360.) >= 180. {
                hi = mid
            } else {
                lo = mid
            }
        }
        hi
    };
    let next = std::array::from_fn(|i| {
        let j = (a / 90.) as usize + 1 + i;
        (j % 4, crossing(j as f64 * 90.))
    });
    (
        ((a + 22.5) / 45.) as usize % 8,
        k,
        (t - crossing(0.0)) as f64 / 86400.,
        next,
    )
}

fn altitude(t: i64, lat: f64, lon: f64, lunar: bool) -> f64 {
    let s = sky(t);
    let (l, b) = if lunar { (s.moon, s.lat) } else { (s.sun, 0.) };
    let x = cos(l) * cos(b);
    let y = sin(l) * cos(b) * cos(s.tilt) - sin(b) * sin(s.tilt);
    let z = sin(l) * cos(b) * sin(s.tilt) + sin(b) * cos(s.tilt);
    let h = s.sidereal + lon;
    let alt = (sin(lat) * z + cos(lat) * (x * cos(h) + y * sin(h)))
        .clamp(-1., 1.)
        .asin()
        .to_degrees();
    // Parallax minus apparent lunar radius, plus standard horizon refraction.
    if lunar {
        alt - 0.7275 * (1. / s.radius).asin().to_degrees() + 0.5667
    } else {
        alt
    }
}

#[derive(Default, Debug)]
pub struct Events {
    pub rise: Option<i64>,
    pub set: Option<i64>,
    pub above: i64,
}
pub fn events(start: i64, end: i64, lat: f64, lon: f64, lunar: bool, limit: f64) -> Events {
    let up = |t| altitude(t, lat, lon, lunar) >= limit;
    let mut result = Events::default();
    let mut t = start;
    let mut visible = up(t);
    while t < end {
        let until = (t + 300).min(end);
        if up(until) != visible {
            let (mut lo, mut hi) = (t, until);
            while hi - lo > 1 {
                let mid = (lo + hi) / 2;
                if up(mid) == visible {
                    lo = mid
                } else {
                    hi = mid
                }
            }
            if visible {
                result.set = Some(hi);
                result.above += hi - t
            } else {
                result.rise = Some(hi);
                result.above += until - hi
            }
            visible = !visible;
        } else if visible {
            result.above += until - t
        }
        t = until;
    }
    result
}

#[test]
fn eclipse_and_quarters() {
    let t = 1712600460; // 8 April 2024, 18:21 UTC
    let (index, k, age, next) = phase(t + 3600);
    assert_eq!(index, 0);
    assert!(k < 0.001 && age < 0.1);
    assert_eq!(next.map(|p| p.0), [1, 2, 3, 0]);
    assert!(next.windows(2).all(|p| p[0].1 < p[1].1));
}
#[test]
fn solar_events() {
    let day = 86400;
    let june = 1718928000;
    for (lat, expected) in [(80., day), (-80., 0)] {
        let e = events(june, june + day, lat, 0., false, -0.833);
        assert_eq!((e.above, e.rise, e.set), (expected, None, None));
    }
    let e = events(june, june + day, 51.48, 0., false, -0.833);
    assert!((e.rise.unwrap() - june - 3 * 3600 - 43 * 60).abs() < 300);
    assert!((e.set.unwrap() - june - 20 * 3600 - 21 * 60).abs() < 300);
}
