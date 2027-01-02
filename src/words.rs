//! Numbers and times as a person says them.

use crate::podman::{Container, Health, Port, State};

pub fn memory(bytes: u64) -> String {
    let mb = bytes as f64 / 1048576.;
    match mb {
        m if m >= 10235. => format!("{:.0} GB", m / 1024.),
        m if m >= 999.5 => format!("{:.1} GB", m / 1024.),
        m if m > 0. && m < 0.5 => "under 1 MB".into(),
        m => format!("{m:.0} MB"),
    }
}

/// A short time, as exactly as it says something: 0.3 ms, 12 ms, 1.2 s.
pub fn quick(t: std::time::Duration) -> String {
    match t.as_secs_f64() * 1000. {
        ms if ms < 9.95 => format!("{ms:.1} ms"),
        ms if ms < 999.5 => format!("{ms:.0} ms"),
        ms => format!("{:.1} s", ms / 1000.),
    }
}

/// Processor time: seconds with a part of one, and from a minute on as any other time.
pub fn spent(t: std::time::Duration) -> String {
    if t.as_secs() < 60 { format!("{:.1} s", t.as_secs_f32()) } else { long(t.as_secs() as i64) }
}

/// A length of time, by its two largest parts at most.
pub fn long(seconds: i64) -> String {
    let s = seconds.max(0);
    let (m, h, d) = (s / 60, s / 3600, s / 86400);
    match (d, h, m) {
        (2.., ..) => format!("{d} days"),
        (1, ..) => "1 day".into(),
        (_, 1.., _) if m % 60 > 0 => format!("{h} h {} min", m % 60),
        (_, 1.., _) => format!("{h} h"),
        (.., 1..) => format!("{m} min"),
        _ => format!("{s} s"),
    }
}

/// The same by its largest part alone.
pub fn about(seconds: i64) -> String {
    match seconds {
        3600..86400 => format!("{} h", seconds / 3600),
        _ => long(seconds),
    }
}

/// How a container is, and whether that needs a look.
pub fn state(c: &Container, now: i64) -> (String, bool) {
    match (c.state, c.health) {
        (State::Paused, _) => ("paused".into(), false),
        (State::Moving, _) => ("changing".into(), false),
        (State::Running, Health::Bad) => ("fails its check".into(), true),
        (State::Running, Health::Starting) => ("starting".into(), false),
        (State::Running, _) => (long(now - c.started), false),
        // systemd forgets when it last ran as soon as it is itself started anew.
        (State::Stopped, _) if c.ended <= 0 && crate::units::only_unit(c) => ("not running".into(), false),
        (State::Stopped, _) if c.ended <= 0 => ("never started".into(), false),
        // Told to stop, a program ends with one of these.
        (State::Stopped, _) if matches!(c.exit, 0 | 130 | 137 | 143) => {
            (format!("stopped {} ago", about(now - c.ended)), false)
        }
        (State::Stopped, _) => (format!("error {}, {} ago", c.exit, about(now - c.ended)), true),
    }
}

/// `mongo:9.0.9` of `docker.io/library/mongo:9.0.9`.
pub fn image(name: &str) -> &str {
    let name = name.split('@').next().unwrap_or(name);
    name.rsplit('/').next().unwrap_or(name)
}

/// Whether a path of Windows begins with its drive: `C:\x`, `C:/x`.
fn drive(path: &str) -> bool {
    matches!(path.as_bytes(), [d, b':', b'/' | b'\\', ..] if d.is_ascii_alphabetic())
}

/// A path of Windows with `/` between its parts, which Windows takes as well. Any other path is left as it is.
pub fn slashes(path: &str) -> String {
    if drive(path) { path.replace('\\', "/") } else { path.to_owned() }
}

/// Whether a path, with `/` between its parts, says all of where it leads.
pub fn absolute(path: &str) -> bool {
    path.starts_with('/') || drive(path)
}

/// Where Podman's machine has a path of Windows: `/mnt/c/x` for `C:/x`.
pub fn in_machine(path: &str) -> String {
    if !drive(path) {
        return path.to_owned();
    }
    format!("/mnt/{}{}", path[..1].to_ascii_lowercase(), path[2..].replace('\\', "/"))
}

/// A name as it is, and one that is only a long number by its beginning.
pub fn short_id(name: &str) -> &str {
    if name.len() == 64 && name.bytes().all(|b| b.is_ascii_hexdigit()) { &name[..12] } else { name }
}

/// How long ago, by its largest part: days, months, years.
pub fn ago(seconds: i64) -> String {
    let d = seconds / 86400;
    match d {
        ..1 => format!("{} ago", about(seconds)),
        1 => "yesterday".into(),
        2..60 => format!("{d} days ago"),
        60..730 => format!("{} months ago", d / 30),
        _ => format!("{} years ago", d / 365),
    }
}

/// So many bytes in a second.
pub fn rate(bytes: f32) -> String {
    match bytes / 1024. {
        k if k >= 1000. => format!("{:.1} MB/s", k / 1024.),
        k if k >= 10. => format!("{k:.0} KB/s"),
        k if k >= 0.05 => format!("{k:.1} KB/s"),
        _ => "0 KB/s".into(),
    }
}

/// What holds a database, as far as names tell.
pub fn database(name: &str) -> bool {
    const SIGNS: [&str; 14] = [
        "postgres",
        "pgdata",
        "pgvector",
        "mongo",
        "mysql",
        "maria",
        "influx",
        "redis",
        "valkey",
        "sqlite",
        "clickhouse",
        "opensearch",
        "elastic",
        "database",
    ];
    let name = name.to_lowercase();
    SIGNS.iter().any(|s| name.contains(s))
        || name.split(|c: char| !c.is_alphanumeric()).any(|w| matches!(w, "db" | "pg"))
}

/// Most likely something for a browser.
pub fn web(p: &Port) -> bool {
    p.tcp && matches!(p.inside, 80 | 443 | 3000..=3010 | 4000 | 4200 | 5000 | 5173 | 8000..=8999 | 9000 | 9090 | 9443)
}

/// Where a port is found from this computer: at `host`, unless it answers only at home.
pub fn address(p: &Port, host: Option<&str>) -> String {
    format!("{}:{}", if p.open { host.unwrap_or("localhost") } else { "localhost" }, p.host)
}

/// A line of a log that tells of trouble.
pub fn trouble(text: &str) -> bool {
    const SIGNS: [&str; 7] = ["error", "fatal", "panic", "critical", "exception", "warn", "warning"];
    text.split(|c: char| !c.is_ascii_alphabetic())
        .take(60)
        .any(|w| (4..=9).contains(&w.len()) && SIGNS.iter().any(|s| w.eq_ignore_ascii_case(s)))
}

/// The time of a line, to the millisecond: of today by the clock, of another day with its date.
pub fn clock(ms: i64, zone: &jiff::tz::TimeZone, today: jiff::civil::Date) -> String {
    let Ok(t) = jiff::Timestamp::from_millisecond(ms) else { return String::new() };
    let t = t.to_zoned_datetime(zone.clone());
    t.strftime(if t.date() == today { "%H:%M:%S%.3f" } else { "%Y-%m-%d %H:%M:%S%.3f" }).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_is_short() {
        let mb = |m: f64| memory((m * 1048576.) as u64);
        assert_eq!(
            [mb(0.), mb(0.2), mb(14.), mb(684.4), mb(1300.), mb(12500.)],
            ["0 MB", "under 1 MB", "14 MB", "684 MB", "1.3 GB", "12 GB"]
        );
        assert_eq!(mb(999.9), "1.0 GB");
    }

    #[test]
    fn short_times_are_exact_and_long_ones_are_not() {
        let t = |us| quick(std::time::Duration::from_micros(us));
        assert_eq!([t(340), t(9_960), t(12_400), t(1_240_000)], ["0.3 ms", "10 ms", "12 ms", "1.2 s"]);
        assert_eq!(spent(std::time::Duration::from_millis(4_260)), "4.3 s");
        assert_eq!(spent(std::time::Duration::from_secs(3_720)), "1 h 2 min");
    }

    #[test]
    fn time_is_told_by_its_largest_parts() {
        let all = [-5, 42, 60, 3600, 8040, 90000, 86400 * 5].map(long);
        assert_eq!(all, ["0 s", "42 s", "1 min", "1 h", "2 h 14 min", "1 day", "5 days"]);
    }

    #[test]
    fn the_past_is_told_in_days_months_and_years() {
        let d = 86400;
        assert_eq!(
            [50, d, 5 * d, 200 * d, 800 * d].map(ago),
            ["50 s ago", "yesterday", "5 days ago", "6 months ago", "2 years ago"]
        );
        assert_eq!([0., 900., 38_000., 2_500_000.].map(rate), ["0 KB/s", "0.9 KB/s", "37 KB/s", "2.4 MB/s"]);
    }

    #[test]
    fn databases_are_known_by_their_names() {
        assert!(database("bakery_pgdata") && database("app-db") && database("docker.io/library/mongo:9"));
        assert!(!database("bakery_models") && !database("feedback"));
    }

    #[test]
    fn only_real_trouble_is_marked() {
        assert!(trouble(r#"{"level":"ERROR","msg":"x"}"#));
        assert!(trouble("WARN slow query"));
        assert!(!trouble("GET /errors 200"));
        assert!(!trouble("finished, all good"));
    }

    #[test]
    fn an_image_is_known_by_its_last_name() {
        assert_eq!(image("docker.io/library/mongo:9.0.9"), "mongo:9.0.9");
        assert_eq!(image("quay.io/x/y@sha256:abc"), "y");
    }

    #[test]
    fn a_port_open_to_the_network_is_found_at_the_computers_name() {
        let p = |open| Port { host: 3000, inside: 3000, tcp: true, open };
        assert_eq!(address(&p(true), Some("attic")), "attic:3000");
        assert_eq!(address(&p(false), Some("attic")), "localhost:3000");
        assert_eq!(address(&p(true), None), "localhost:3000");
    }

    #[test]
    fn a_line_of_another_day_has_its_date() {
        let zone = jiff::tz::TimeZone::UTC;
        let day = |d| jiff::civil::date(2026, 12, d);
        assert_eq!(clock(1798167324042, &zone, day(25)), "02:55:24.042");
        assert_eq!(clock(1798167324000, &zone, day(28)), "2026-12-25 02:55:24.000");
    }

    #[test]
    fn paths_of_windows_are_read_like_any_other() {
        assert_eq!(slashes(r"C:\Users\me\shop"), "C:/Users/me/shop");
        // On Linux it may be part of a name.
        assert_eq!(slashes(r"/home/me/a\b"), r"/home/me/a\b");
        assert!(absolute("/x") && absolute("c:/x") && !absolute("x/y") && !absolute("c:x") && !absolute("~/x"));
        assert_eq!(in_machine("C:/Users/me"), "/mnt/c/Users/me");
        assert_eq!(in_machine("/home/me"), "/home/me");
    }
}
