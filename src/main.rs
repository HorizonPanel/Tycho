#![cfg_attr(not(test), windows_subsystem = "windows")]
mod astro;
mod client;
mod moon;
mod platform;
use client::{Button, Client, ServerMessage, Widget};
use platform::{data_dir, now, to_local, DAY};
#[derive(serde::Deserialize, PartialEq)]
struct Town {
    name: String,
    lat: f64,
    lon: f64,
}
use std::{io, time::Duration};

const ID: &str = "org.horizon.tycho";
const PHASES: [&str; 8] = [
    "Новолуние",
    "Молодая Луна",
    "Первая четверть",
    "Растущая Луна",
    "Полнолуние",
    "Убывающая Луна",
    "Последняя четверть",
    "Старая Луна",
];
const ICONS: [&str; 8] = ["🌑", "🌒", "🌓", "🌔", "🌕", "🌖", "🌗", "🌘"];

// Keep the main phase names within three degrees of each crossing.
// The panel icon independently approximates the silhouette in eight steps.
fn phase_name(angle: f64) -> &'static str {
    let nearest = (angle / 90.).round();
    let index = if (angle - 90. * nearest).abs() <= 3. {
        2 * nearest as usize % 8
    } else {
        2 * (angle / 90.) as usize + 1
    };
    PHASES[index]
}
#[test]
fn phase_labels() {
    for (a, i) in [
        (359., 0),
        (38., 1),
        (90., 2),
        (111., 3),
        (180., 4),
        (248., 5),
        (270., 6),
        (321., 7),
    ] {
        assert_eq!(phase_name(a), PHASES[i]);
    }
}
fn location() -> Option<Town> {
    let bytes = std::fs::read(data_dir().join("tycho-location.json")).ok()?;
    let t: Town = serde_json::from_slice(&bytes).ok()?;
    ((-90.0..=90.0).contains(&t.lat) && (-180.0..=180.0).contains(&t.lon)).then_some(t)
}

fn clock(t: i64) -> String {
    let m = to_local(t).rem_euclid(DAY) / 60;
    format!("{:02}:{:02}", m / 60, m % 60)
}

// Find civil day boundaries independently, including 23/25 hour days.
fn midnight(local: i64) -> i64 {
    let (mut a, mut b) = (local - DAY, local + DAY);
    while b - a > 1 {
        let mid = (a + b) / 2;
        if to_local(mid) < local {
            a = mid
        } else {
            b = mid
        }
    }
    b
}
fn pair(e: &astro::Events) -> String {
    if e.rise.is_none() && e.set.is_none() {
        return if e.above > 0 {
            "весь день выше"
        } else {
            "весь день ниже"
        }
        .into();
    }
    let time = |t: Option<i64>| t.map(clock).unwrap_or_else(|| "—".into());
    format!("↑ {}    ↓ {}", time(e.rise), time(e.set))
}
fn event_rows(t: i64, place: &Town) -> [(&'static str, String); 6] {
    let day = to_local(t).div_euclid(DAY) * DAY;
    let (a, b, c) = (midnight(day - DAY), midnight(day), midnight(day + DAY));
    let calc = |moon, limit| astro::events(b, c, place.lat, place.lon, moon, limit);
    let sun = calc(false, -0.833);
    let prev = astro::events(a, b, place.lat, place.lon, false, -0.833);
    let mins = (sun.above + 30) / 60;
    let diff = mins - (prev.above + 30) / 60;
    [
        ("Солнце", pair(&sun)),
        ("Луна", pair(&calc(true, 0.))),
        (
            "Световой день",
            format!("{} ч {:02} мин ({diff:+} мин)", mins / 60, mins % 60),
        ),
        ("Гражданские", pair(&calc(false, -6.))),
        ("Навигационные", pair(&calc(false, -12.))),
        ("Астрономические", pair(&calc(false, -18.))),
    ]
}
fn local_events(t: i64, place: &Town) -> String {
    let mut body = format!("{} · время компьютера", place.name);
    for (i, (name, value)) in event_rows(t, place).into_iter().enumerate() {
        if i == 3 {
            body.push_str("\n\nГраницы сумерек");
        }
        body.push_str(&format!("\n{name}   {value}"));
    }
    body
}

fn widget(t: i64, place: Option<&Town>, local: bool) -> Widget {
    let (i, k, age, next) = astro::phase(t);
    let body = if local {
        place.map(|p| local_events(t, p)).unwrap_or_else(|| "Для восходов и сумерек выберите местоположение в «Погода и аккаунты» и включите «Координаты для Tycho».".into())
    } else {
        let mut body = format!(
            "{} · {:.1} сут. от новолуния\nОсвещено {:.1}%\n\nБлижайшие фазы · время компьютера",
            phase_name(astro::light(t).1),
            age,
            k * 100.
        );
        for (j, time) in next {
            let date = platform::local(time);
            body.push_str(&format!(
                "\n{:02}.{:02}   {}    {}",
                date.wDay,
                date.wMonth,
                clock(time),
                PHASES[2 * j]
            ));
        }
        body
    };
    Widget {
        canvas: None,
        id: ID.into(),
        title: "Tycho".into(),
        icon: ICONS[i].into(),
        image: Some(moon::thumbnail(t)),
        value: format!("{:.0}%", 100. * k),
        body,
        color: Some("#B5BCFF".into()),
        buttons: vec![
            Button {
                id: "toggle".into(),
                label: if local {
                    "Фазы Луны"
                } else {
                    "Восходы и сумерки"
                }
                .into(),
            },
            Button {
                id: "moon".into(),
                label: "Лунный цикл".into(),
            },
        ],
    }
}

fn run(pipe: &str) -> io::Result<()> {
    let mut panel = moon::Panel::new();
    let result = serve(pipe, &mut panel);
    panel.finish_detached();
    result
}

fn serve(pipe: &str, panel: &mut moon::Panel) -> io::Result<()> {
    let mut window = moon::Launcher::default();
    let mut local = false;
    let mut t = now();
    let mut place = location();
    let mut client = Client::connect(pipe, panel.widget(widget(t, place.as_ref(), local)))?;
    let mut check = std::time::Instant::now();
    loop {
        let mut change = false;
        for _ in 0..64 {
            let Some(message) = client.try_recv()? else {
                break;
            };
            match message {
                ServerMessage::Event { action, .. } if action == "toggle" => {
                    local = !local;
                    change = true;
                }
                ServerMessage::Event { action, text } if action == "moon" => {
                    if text.is_empty() {
                        let _ = window.open();
                    } else {
                        panel.event(&text);
                    }
                }
                ServerMessage::Error { .. } => return Ok(()),
                _ => (),
            }
        }
        panel.pump();
        if change || check.elapsed() >= Duration::from_secs(5) {
            check = std::time::Instant::now();
            let current = location();
            let time = now();
            if change || current != place || time / 60 != t / 60 {
                t = time;
                place = current;
                client.update(panel.widget(widget(t, place.as_ref(), local)))?;
            }
        }
        std::thread::sleep(Duration::from_millis(panel.delay()));
    }
}

fn manifest(exe: &std::path::Path) -> io::Result<Vec<u8>> {
    let bytes = serde_json::to_vec_pretty(&serde_json::json!({
        "schema":1,"id":ID,"name":"Tycho","version":env!("CARGO_PKG_VERSION"),"api":1,"icon":"☾","executable":exe,"args":[],
        "updates":{"provider":"github","repository":"HorizonPanel/Tycho","asset":"horizon-tycho.exe","channel":"stable"},
        "widgets":[{"id":ID,"title":"Tycho","actions":["toggle","moon"]}]
    }))?;
    if !exe.is_absolute() || exe.starts_with(r"\\") {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(bytes)
}
fn main() -> io::Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    match args.as_slice() {
        [] => run(client::PIPE),
        [flag] if flag == "--moon" => moon::run(),
        [flag] if flag == "--version" => {
            use io::Write;
            writeln!(io::stdout(), "Tycho {}", env!("CARGO_PKG_VERSION"))
        }
        [flag] if flag == "--register" || flag == "--register-horizon" => {
            let bytes = manifest(&std::env::current_exe()?)?;
            platform::write_atomic(
                &data_dir().join("extensions").join(format!("{ID}.json")),
                &bytes,
            )
        }
        [flag, name] if flag == "--pipe" => {
            let name = name.to_str().ok_or(io::ErrorKind::InvalidInput)?;
            let valid = name.strip_prefix(r"\\.\pipe\").is_some_and(|id| {
                !id.is_empty()
                    && id
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
            });
            if !valid {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            run(name)
        }
        _ => Err(io::ErrorKind::InvalidInput.into()),
    }
}

#[test]
fn widget_contract() {
    let bytes = manifest(std::path::Path::new(r"C:\Apps\horizon-tycho.exe")).unwrap();
    let data: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(
        data["widgets"][0]["actions"],
        serde_json::json!(["toggle", "moon"])
    );
    let town = Town {
        name: "Гринвич".into(),
        lat: 51.48,
        lon: 0.,
    };
    for local in [true, false] {
        for place in [None, Some(&town)] {
            let w = widget(1718928000, place, local);
            assert_eq!(w.buttons[0].id, "toggle");
            assert_eq!(w.buttons[1].id, "moon");
            assert_eq!(w.body.contains("Гринвич"), local && place.is_some());
        }
    }
}

#[test]
fn live_image() {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let t = 1712604060;
    let (_, _, _, next) = astro::phase(t);
    let mut previous = Vec::new();
    for (phase, time) in next {
        let w = widget(time, None, false);
        let img = w.image.as_ref().unwrap();
        let data = STANDARD.decode(&img.rgba).unwrap();
        assert_eq!(data.len(), 64 * 64 * 4);
        assert_ne!(data, previous);
        assert_eq!(data[3], 0);
        let pixel = |x: usize| data[4 * (64 * 32 + x)];
        match phase {
            0 => assert!(pixel(16) < 90 && pixel(48) < 90),
            1 => assert!(pixel(16) < 90 && pixel(48) > 90),
            2 => assert!(pixel(16) > 90 && pixel(48) > 90),
            _ => assert!(pixel(16) > 90 && pixel(48) < 90),
        }
        previous = data;
        if let Some(dir) = std::env::var_os("TYCHO_FIXTURES") {
            std::fs::write(
                std::path::PathBuf::from(dir).join(format!("phase-{phase}.json")),
                serde_json::to_vec(&w).unwrap(),
            )
            .unwrap();
        }
    }
}
