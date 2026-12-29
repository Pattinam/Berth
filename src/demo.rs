//! `berth --demo`: two computers that do not exist, for pictures, for tests, and to try berth
//! without Podman. Nothing of yours is read or written, and what is started, stopped or deleted in
//! it is only on screen.

use std::{
    sync::OnceLock,
    time::{Duration, Instant},
};

use gpui_kit::{Context, Task};

use crate::{
    act::{Phase, Step, What},
    app::{Berth, Point, Wire},
    build_image::Recipe,
    machine::News,
    podman::{Container, Details, Disk, Health, Image, Mount, Port, Room, Said, Sample, State, Volume},
    prefs::Computer,
    pull::{Far, Fetched, Looked, Word},
    quadlet::{Kind as Makes, Now, Unit},
    run_image::{self, Wants},
    stores::{Kind, Stores},
};

pub const OTHER: &str = "attic";

/// Name, image, memory in MB, processor in percent, its port outside and inside, and whether that
/// is open to the network.
type Made = (&'static str, &'static str, u64, f32, Option<(u16, u16, bool)>);

struct Set {
    project: &'static str,
    /// Compose made it, in this folder.
    folder: Option<&'static str>,
    net: &'static str,
    up: bool,
    boxes: &'static [Made],
}

const HERE: &[Set] = &[
    Set {
        project: "bakery",
        folder: Some("/home/you/src/bakery"),
        net: "bakery",
        up: true,
        boxes: &[
            ("keycloak", "quay.io/keycloak/keycloak:26.8", 684, 1.1, Some((8180, 8080, false))),
            ("mongodb", "docker.io/library/mongo:9.0", 318, 0.8, Some((27017, 27017, true))),
            ("web", "localhost/bakery:latest", 212, 3.4, Some((8000, 8000, false))),
            ("postgres", "docker.io/library/postgres:18-alpine", 96, 0.3, None),
            ("docs", "localhost/bakery-docs:latest", 14, 0.0, None),
        ],
    },
    Set {
        project: "printer",
        folder: None,
        net: "printer-net",
        up: true,
        boxes: &[
            ("printer", "docker.io/library/cups:2.4", 402, 0.6, Some((8010, 8000, false))),
            ("printer-queue", "docker.io/library/redis:8", 188, 0.2, None),
        ],
    },
    Set {
        project: "observatory",
        folder: Some("/home/you/src/observatory/deploy"),
        net: "observatory",
        up: false,
        boxes: &[
            ("camera", "localhost/camera:0.9", 655, 14.2, Some((18080, 8080, false))),
            ("catalogue", "docker.io/library/postgres:18", 290, 1.9, None),
            ("dome", "localhost/dome:0.9", 164, 0.4, None),
            ("weather", "localhost/weather:0.9", 61, 0.1, None),
        ],
    },
];

const THERE: &[Set] = &[
    Set {
        project: "library",
        folder: Some("/home/you/library"),
        net: "library",
        up: true,
        boxes: &[
            ("search", "docker.io/opensearchproject/opensearch:3", 1240, 6.2, None),
            ("web", "localhost/library:4", 380, 2.1, Some((8080, 8080, true))),
            ("covers", "docker.io/library/nginx:1.29", 44, 0.0, Some((8081, 80, true))),
        ],
    },
    Set {
        project: "music",
        folder: None,
        net: "music",
        up: true,
        boxes: &[
            ("music", "docker.io/deluan/navidrome:0.60", 150, 0.4, Some((4533, 4533, true))),
            ("music-scan", "localhost/scan:1", 96, 0.1, None),
        ],
    },
];

fn made(set: &Set, up: bool, now: i64) -> impl Iterator<Item = Container> {
    set.boxes.iter().map(move |(name, image, _, _, port)| Container {
        id: format!("{}/{name}", set.project),
        name: if set.folder.is_some() { format!("{}-{name}-1", set.project) } else { (*name).into() },
        image: (*image).into(),
        image_id: image_id(image),
        state: if up { State::Running } else { State::Stopped },
        health: if up && *name == "postgres" { Health::Good } else { Health::None },
        started: now - 8040,
        ended: if up { 0 } else { now - 2 * 86400 },
        exit: 0,
        ports: port
            .iter()
            .map(|(host, inside, open)| Port { host: *host, inside: *inside, tcp: true, open: *open })
            .collect(),
        networks: vec![set.net.into()],
        pod: String::new(),
        project: set.folder.map(|_| set.project.into()),
        folder: set.folder.map(Into::into),
        service: set.folder.map(|_| (*name).into()),
        files: Vec::new(),
        unit: set.folder.is_none().then(|| format!("{name}.service")),
    })
}

/// The units of the demo's containers that belong to systemd.
pub fn units(key: &str) -> Vec<Unit> {
    let root = "/home/you/.config/containers/systemd";
    let unit = |file: String, folder: &str, text: String| {
        let (stem, kind) = file.rsplit_once('.').unwrap_or((&file, ""));
        let net = kind == "network";
        Unit {
            path: format!("{root}/{folder}/{file}"),
            kind: if net { Makes::Network } else { Makes::Container },
            service: format!("{stem}{}.service", if net { "-network" } else { "" }),
            root: root.into(),
            own: true,
            mark: String::new(),
            changed: 0,
            more: 0,
            now: Now::Up,
            exit: 0,
            ended: 0,
            known: true,
            old: false,
            file,
            text,
        }
    };
    let mut out = Vec::new();
    for s in sets(key).iter().filter(|s| s.folder.is_none()) {
        out.push(unit(format!("{}.network", s.project), s.project, format!("[Network]\nNetworkName={}\n", s.net)));
        for (name, image, _, _, port) in s.boxes {
            let mut text = format!(
                "[Unit]\nDescription={name}, for everyone at home\n\n[Container]\nImage={image}\nContainerName={name}\n\
                 Network={}.network\n",
                s.project
            );
            match port {
                Some((host, inside, open)) => {
                    let on = if *open { "" } else { "127.0.0.1:" };
                    text += &format!("PublishPort={on}{host}:{inside}\nVolume={name}-data:/data\n");
                    text += "Environment=TZ=UTC\nEnvironment=ADMIN_PASSWORD=only-for-the-demo\n";
                }
                None => text += &format!("Volume={name}-data:/data\n"),
            }
            text += "\n[Service]\nRestart=always\n\n[Install]\nWantedBy=default.target\n";
            out.push(unit(format!("{name}.container"), s.project, text));
        }
    }
    out
}

fn image_id(name: &str) -> String {
    let sum = name.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
    format!("{sum:016x}").repeat(4)
}

/// When the demo's first look was, in nanoseconds since 1970: 45 looks before it began.
fn begun() -> u64 {
    static AT: OnceLock<u64> = OnceLock::new();
    *AT.get_or_init(|| (jiff::Timestamp::now().as_nanosecond() as u64).saturating_sub(90_000_000_000))
}

pub fn details(c: &Container) -> Details {
    let data = |name: &str, to: &str| Mount {
        volume: Some(name.into()),
        from: format!("/home/you/.local/share/containers/storage/volumes/{name}/_data"),
        to: to.into(),
        writes: true,
    };
    let (project, name) = c.id.split_once('/').unwrap_or(("", &c.id));
    let base = c.image.contains("postgres");
    let mut env = vec![("PATH".into(), "/usr/local/bin:/usr/bin:/bin".into()), ("TZ".into(), "UTC".into())];
    if base {
        env.push(("POSTGRES_DB".into(), project.into()));
        env.push(("POSTGRES_PASSWORD".into(), "only-for-the-demo".into()));
    } else if name == "web" {
        env.push(("DATABASE_URL".into(), format!("postgres://{project}:only-for-the-demo@postgres:5432/{project}")));
        env.push(("LOG_LEVEL".into(), "info".into()));
        env.push(("SESSION_SECRET".into(), "only-for-the-demo".into()));
    }
    env.sort();
    Details {
        id: c.id.clone(),
        image: c.image.clone(),
        command: if base { vec!["docker-entrypoint.sh".into(), "postgres".into()] } else { vec![format!("/{name}")] },
        folder: if name == "web" { "/app".into() } else { "/".into() },
        user: String::new(),
        restart: "unless-stopped".into(),
        env,
        mounts: match () {
            () if base => vec![data(&format!("{project}_pgdata"), "/var/lib/postgresql")],
            () if c.image.contains("mongo") => vec![data(&format!("{project}_mongo"), "/data/db")],
            () if name == "web" => vec![Mount {
                volume: None,
                from: format!("/home/you/src/{project}/recipes"),
                to: "/app/recipes".into(),
                writes: false,
            }],
            () => Vec::new(),
        },
        networks: c.networks.iter().map(|n| (n.clone(), "10.89.0.6".into())).collect(),
        needs: Vec::new(),
        running: c.up(),
        exit: c.exit,
        health: String::new(),
    }
}

/// What an image of the demo says of itself.
pub fn wants(image: &str) -> Wants {
    let (ports, places): (&[u16], &[&str]) = match () {
        () if image.contains("postgres") => (&[5432], &["/var/lib/postgresql/data"]),
        () if image.contains("mongo") => (&[27017], &["/data/configdb", "/data/db"]),
        () if image.contains("nginx") || image.contains("caddy") => (&[80], &[]),
        () if image.starts_with("localhost/bakery") => (&[8000], &[]),
        () => (&[], &[]),
    };
    let places = places.iter().map(|p| (*p).to_owned()).collect();
    Wants { ports: ports.iter().map(|p| (*p, false)).collect(), places }
}

/// The files to build from, on computers that do not exist.
pub fn recipes(key: &str) -> Vec<Recipe> {
    let all: &[&str] = if key.is_empty() {
        &[
            "bakery/Containerfile",
            "bakery/docs.Containerfile",
            "greenhouse/Dockerfile",
            "observatory/camera/Containerfile",
        ]
    } else {
        &["library/Containerfile"]
    };
    let root = if key.is_empty() { "/home/you/src" } else { "/home/you" };
    all.iter().map(|p| Recipe { path: format!("{root}/{p}") }).collect()
}

/// What a build of the demo says.
pub const BUILDS: [&str; 16] = [
    "[1/2] STEP 1/4: FROM docker.io/library/node:22 AS build",
    "[1/2] STEP 2/4: WORKDIR /src",
    "--> Using cache 3f0a2c6d91be",
    "[1/2] STEP 3/4: COPY . .",
    "[1/2] STEP 4/4: RUN npm ci && npm run build",
    "added 214 packages in 6s",
    "vite v8.1.0 building for production...",
    "transforming (611) src/ovens/timer.ts",
    "dist/index.html                 1.42 kB",
    "dist/assets/bakery.js         182.06 kB",
    "built in 2.31s",
    "[2/2] STEP 1/3: FROM docker.io/library/nginx:1.29",
    "[2/2] STEP 2/3: COPY --from=build /src/dist /usr/share/nginx/html",
    "[2/2] STEP 3/3: EXPOSE 8000",
    "[2/2] COMMIT",
    "Successfully tagged",
];

/// What lies on the disks of computers that do not exist.
pub fn stores(key: &str) -> Stores {
    let now = jiff::Timestamp::now().as_second();
    let day = 86400;
    let mut images: Vec<Image> = Vec::new();
    for (i, (name, ..)) in sets(key).iter().flat_map(|s| s.boxes).map(|b| (b.1, b.2)).enumerate() {
        if images.iter().all(|x| x.names[0] != name) {
            let size = [482, 911, 236, 288, 74, 610, 139][i % 7] << 20;
            images.push(Image {
                id: image_id(name),
                names: vec![name.into()],
                size,
                made: now - (9 + i as i64 * 11) * day,
                used: 1,
                digests: Vec::new(),
            });
        }
    }
    for (name, mb, days) in [
        ("docker.io/library/postgres:17-alpine", 276, 201),
        ("localhost/bakery:before-the-move", 233, 64),
        ("docker.io/library/node:22", 1126, 118),
        ("", 1840, 31),
        ("", 912, 33),
        ("", 907, 47),
    ] {
        images.push(Image {
            id: image_id(&format!("{name}{mb}")),
            names: if name.is_empty() { Vec::new() } else { vec![name.into()] },
            size: mb << 20,
            made: now - days * day,
            used: 0,
            digests: Vec::new(),
        });
    }
    let long = image_id("a volume without a name");
    let volumes: Vec<Volume> = [
        ("bakery_mongo", "bakery", 840, 96),
        ("bakery_pgdata", "bakery", 610, 96),
        ("observatory_pgdata", "observatory", 1130, 210),
        ("greenhouse_models", "greenhouse", 6960, 122),
        ("greenhouse_pgdata", "greenhouse", 2660, 122),
        ("tide-table_influx", "tide-table", 1740, 43),
        (long.as_str(), "", 4200, 214),
        ("old-photographs", "", 590, 390),
    ]
    .iter()
    .map(|(name, project, mb, days)| Volume {
        name: (*name).into(),
        nameless: name.len() == 64,
        project: (!project.is_empty()).then(|| (*project).into()),
        made: now - days * day,
        size: Some(mb << 20),
    })
    .collect();
    let users = [
        ("bakery_mongo", "bakery/mongodb"),
        ("bakery_pgdata", "bakery/postgres"),
        ("observatory_pgdata", "observatory/catalogue"),
    ];
    let disk = Disk {
        images: images.iter().map(|i| i.size * 3 / 4).sum(),
        own: images.iter().map(|i| (i.id.clone(), i.size * 3 / 5)).collect(),
        volumes: volumes.iter().map(|v| (v.name.clone(), v.size.unwrap_or(0))).collect(),
    };
    let here = key.is_empty();
    Stores {
        images,
        volumes: if here { volumes } else { Vec::new() },
        disk: Some(disk),
        users: users.iter().filter(|_| here).map(|(v, c)| ((*v).into(), (*c).into())).collect(),
    }
}

fn sets(key: &str) -> &'static [Set] {
    if key.is_empty() { HERE } else { THERE }
}

pub fn listing(key: &str, all_up: bool, now: i64) -> News {
    News::Listing {
        all: sets(key).iter().flat_map(|s| made(s, s.up || all_up, now)).collect(),
        empty: if key.is_empty() { vec!["greenhouse".into(), "tide-table".into()] } else { Vec::new() },
    }
}

/// The figures after so many looks, two seconds apart.
pub fn figures(key: &str, all_up: bool, look: u64) -> News {
    // A walk that is the same each time.
    let wave = |seed: u64, t: u64| {
        let x = (t as f32 * 0.37 + seed as f32 * 1.7).sin() * 0.35 + (t as f32 * 0.11 + seed as f32).sin() * 0.3;
        1. + x + if (t * 7 + seed * 13).is_multiple_of(23) { 0.9 } else { 0. }
    };
    let second = 1_000_000_000u64;
    News::Figures(
        sets(key)
            .iter()
            .filter(|s| s.up || all_up)
            .flat_map(|s| s.boxes.iter().map(move |b| (s, b)))
            .enumerate()
            .map(|(i, (s, (name, _, mb, cpu, _)))| {
                let spent: f64 = (0..=look).map(|t| f64::from(cpu * wave(i as u64, t)) / 100. * 2e9).sum();
                Sample {
                    id: format!("{}/{name}", s.project),
                    memory: mb << 20,
                    cpu: spent as u64,
                    at: begun() + look * 2 * second,
                    came: look * 2 * (900 + 40_000 * cpu.max(0.05) as u64),
                    went: look * 2 * (300 + 21_000 * cpu.max(0.05) as u64),
                }
            })
            .collect(),
    )
}

pub fn room(key: &str) -> News {
    News::Room(if key.is_empty() {
        Room { memory: 31 << 30, free: 12 << 30, processors: 8 }
    } else {
        Room { memory: 23 << 30, free: 17 << 30, processors: 8 }
    })
}

/// Which of the bakery's containers wrote it, and what. The order of the containers is that of
/// their memory, as berth puts them.
const SAID: [(usize, &str); 10] = [
    (2, "GET /orders/today 200 in 12 ms"),
    (3, "checkpoint complete: wrote 41 buffers (0.3%)"),
    (2, "order 1184 sent to the second oven"),
    (1, "connection accepted from 10.89.0.6, 14 now open"),
    (0, "LOGIN realm=bakery client=web"),
    (2, "warning: loaves by oven took 840 ms"),
    (2, "GET /recipes?oven=2 200 in 861 ms"),
    (4, "GET /setup/printers 200"),
    (2, "order 1184 finished in 17 s"),
    (3, "automatic vacuum of table \"orders\""),
];

pub fn said(nth: usize, at: i64) -> (usize, Said) {
    let (who, text) = SAID[nth % SAID.len()];
    (who, Said { at, text: text.into() })
}

impl Berth {
    /// The demo's containers as they were made, and as they were left since.
    fn demo_listing(&self, key: &str) -> News {
        let now = jiff::Timestamp::now().as_second();
        let News::Listing { mut all, empty } = listing(key, false, now) else { unreachable!() };
        all.extend(self.demo_new.iter().filter(|(k, _)| k == key).map(|(_, c)| c.clone()));
        all.retain(|c| !self.demo_gone.contains(&c.id));
        for c in &mut all {
            if let Some(image) = self.demo_images.get(&c.id) {
                c.image_id.clone_from(image);
            }
            let Some(state) = self.demo_state.get(&c.id) else { continue };
            // What berth knows already keeps its times.
            let was = self.sites.iter().find(|s| s.key == key).and_then(|s| {
                let (p, b) = s.find(&c.id)?;
                Some(&s.projects[p].boxes[b])
            });
            let same = was.filter(|w| w.state == *state);
            (c.started, c.ended) =
                same.map_or((now, if *state == State::Stopped { now } else { 0 }), |w| (w.started, w.ended));
            c.state = *state;
        }
        News::Listing { all, empty }
    }

    /// One more look at this computer.
    #[cfg(test)]
    pub fn demo_look(&mut self, look: u64, cx: &mut Context<Self>) {
        let news = [self.demo_listing(""), self.demo_figures("", look)];
        self.hear(news.into_iter().map(|n| Wire::News(String::new(), n)).collect(), cx);
    }

    fn demo_figures(&self, key: &str, look: u64) -> News {
        let News::Figures(mut all) = figures(key, true, look) else { unreachable!() };
        let News::Listing { all: boxes, .. } = self.demo_listing(key) else { unreachable!() };
        all.retain(|f| boxes.iter().any(|c| c.id == f.id && c.up()));
        News::Figures(all)
    }

    /// An hour that was before the demo began.
    pub fn demo_past(&mut self) {
        for s in &mut self.sites {
            for (seed, (_, u)) in s.uses.iter_mut().filter(|(_, u)| u.memory > 0).enumerate() {
                let Some(first) = u.past.front().copied() else { continue };
                let peak = 0.62 + seed as f32 * 0.03;
                for i in 1..=1750i64 {
                    let t = i as f32;
                    let x = (t * 0.013 + seed as f32).sin() * 0.12 + (t * 0.17 + seed as f32 * 1.7).sin() * 0.16;
                    let far = (1. - t / 1750. - peak) / 0.022;
                    let hill = 9. * (-far * far).exp() + 7. * (-((t - 165.) / 34.).powi(2)).exp();
                    u.past.push_front(Point {
                        at: first.at - i * 2000,
                        cpu: first.cpu.max(0.2) * (0.9 + x + hill),
                        memory: (first.memory as f32 * (0.94 + x * 0.2)) as u64,
                        came: first.came * (0.9 + x + hill * 0.4),
                        went: first.went * (0.9 + x + hill * 0.6),
                    });
                }
            }
        }
    }

    /// What `act::run` does, with containers that do not exist.
    pub fn demo_run(&mut self, job: u64, what: What, ids: Vec<String>, cx: &mut Context<Self>) {
        let key = self.site().key.clone();
        let pace = self.demo_pace;
        // As compose would have it: the database first.
        let mut ids = ids;
        ids.sort_by_key(|id| {
            let of = self.site().find(id).map(|(p, b)| &self.site().projects[p].boxes[b]);
            !of.is_some_and(|c| crate::words::database(&c.image))
        });
        let end = match what {
            What::Pause => State::Paused,
            What::Stop | What::Delete => State::Stopped,
            _ => State::Running,
        };
        // Things that need each other stop and start one after another.
        let step = move |this: &mut Self, id: &str, phase: Phase, cx: &mut Context<Self>| {
            this.hear(vec![Wire::Step(job, Step::Phase(id.to_owned(), phase))], cx);
        };
        let set = move |this: &mut Self, id: &str, state: State, gone: bool, cx: &mut Context<Self>| {
            this.demo_state.insert(id.to_owned(), state);
            if gone {
                this.demo_gone.insert(id.to_owned());
            }
            let news = this.demo_listing(&key);
            this.hear(vec![Wire::News(key.clone(), news)], cx);
        };
        if pace.is_zero() {
            for id in &ids {
                set(self, id, end, what == What::Delete, cx);
            }
            return self.hear(vec![Wire::Step(job, Step::Over)], cx);
        }
        cx.spawn(async move |this, cx| {
            let mut turns = Vec::new();
            if matches!(what, What::Stop | What::Restart | What::Delete) {
                turns.extend(ids.iter().rev().map(|id| (id, Phase::Stopping, State::Stopped)));
            }
            if matches!(what, What::Start | What::Restart) {
                turns.extend(ids.iter().map(|id| (id, Phase::Starting, State::Running)));
            }
            if matches!(what, What::Pause | What::Resume) {
                turns.extend(ids.iter().map(|id| (id, Phase::Still, end)));
            }
            for (k, (id, phase, state)) in turns.iter().enumerate() {
                let begun = Instant::now();
                let up = *phase == Phase::Starting;
                let _ = this.update(cx, |this, cx| {
                    if up {
                        for (later, ..) in &turns[k + 1..] {
                            step(this, later, Phase::Waits((*id).clone()), cx);
                        }
                    }
                    step(this, id, phase.clone(), cx);
                });
                cx.background_executor().timer(if up { pace } else { pace / 4 }).await;
                let done = this.update(cx, |this, cx| {
                    set(this, id, *state, what == What::Delete, cx);
                    let end = if up { Phase::Ready(begun.elapsed(), Instant::now()) } else { Phase::Still };
                    step(this, id, end, cx);
                });
                if done.is_err() {
                    return;
                }
            }
            let _ = this.update(cx, |this, cx| this.hear(vec![Wire::Step(job, Step::Over)], cx));
        })
        .detach();
    }

    /// What `quadlet::save` does, with files that do not exist.
    pub fn demo_save(&mut self, key: &str, unit: &Unit, text: &str) -> Result<Option<String>, String> {
        if unit.kind == Makes::Container && !text.lines().any(|l| l.starts_with("Image=")) {
            return Err("No Image or Rootfs key specified".into());
        }
        let all = self.demo_units.entry(key.to_owned()).or_insert_with(|| units(key));
        if let Some(u) = all.iter_mut().find(|u| u.path == unit.path) {
            u.text = text.to_owned();
        }
        Ok(None)
    }

    /// Of these the demo's registry has a newer one.
    fn demo_newer(name: &str) -> bool {
        name.contains("mongo") || name.contains("postgres:18-alpine") || name.contains("nginx:1.29")
    }

    /// What `pull` does, with images that do not exist.
    pub fn demo_fetch(&mut self, nth: u64, cx: &mut Context<Self>) {
        let Some((key, names, looking)) = self.fetching(nth) else { return };
        let (key, names) = (key.to_owned(), names.to_vec());
        let pace = self.demo_pace;
        let end = move |this: &mut Self, cx: &mut Context<Self>| {
            let Some(i) = this.sites.iter().position(|s| s.key == key) else { return };
            let s = this.sites[i].stores.get_or_insert_with(|| Ok(stores(&key)));
            let Ok(s) = s else { return };
            let known = crate::pull::names(&s.images);
            let id = |n: &str| image_id(&format!("{n}, newer"));
            let is_new = |n: &String| known.get(n).is_none_or(|old| Self::demo_newer(n) && *old != id(n));
            let (new, same): (Vec<String>, Vec<String>) = names.into_iter().partition(is_new);
            let word = if looking {
                Word::Looked(Looked { newer: new, same: same.len(), ..Looked::default() })
            } else {
                for n in &new {
                    for old in &mut s.images {
                        old.names.retain(|x| x != n);
                    }
                    let made = jiff::Timestamp::now().as_second() - 2 * 86400;
                    let name = vec![n.clone()];
                    s.images.push(Image {
                        id: id(n),
                        names: name,
                        size: 254 << 20,
                        made,
                        used: 0,
                        digests: Vec::new(),
                    });
                }
                Word::Fetched(Fetched { new, same, images: Some(s.images.clone()), ..Fetched::default() })
            };
            this.hear(vec![Wire::Fetch(nth, word)], cx);
        };
        if pace.is_zero() {
            return end(self, cx);
        }
        let n = self.fetching(nth).map_or(0, |f| f.1.len());
        cx.spawn(async move |this, cx| {
            for i in 0..n {
                for part in 0..=8u64 {
                    if looking && part > 0 {
                        break;
                    }
                    let far = Far { done: (part * 14) << 20, of: 112 << 20, bytes: true };
                    let on = this.update(cx, |this, cx| {
                        this.hear(vec![Wire::Fetch(nth, Word::At(i, far))], cx);
                        this.fetching(nth).is_some()
                    });
                    if !matches!(on, Ok(true)) {
                        return;
                    }
                    cx.background_executor().timer(pace / 6).await;
                }
            }
            let _ = this.update(cx, end);
        })
        .detach();
    }

    /// The containers that run an older image have the newest, and run.
    pub fn demo_anew(&mut self, i: usize, project: &str, cx: &mut Context<Self>) {
        let s = &self.sites[i];
        let Some(p) = s.projects.iter().find(|p| p.name == project) else { return };
        let new: Vec<_> = s.behind(p).iter().map(|c| (c.id.clone(), s.newest[&c.image].clone())).collect();
        let (key, all) = (s.key.clone(), p.boxes.iter().map(|c| c.id.clone()).collect::<Vec<_>>());
        self.demo_images.extend(new);
        self.demo_state.extend(all.into_iter().map(|id| (id, State::Running)));
        let news = self.demo_listing(&key);
        self.hear(vec![Wire::News(key, news)], cx);
        self.say(format!("{project} runs the newest images"), String::new(), false, None, cx);
    }

    /// What `run_image::run` does, with a container that does not exist.
    pub fn demo_container(
        &mut self,
        i: usize,
        plan: &run_image::Plan,
        cx: &mut Context<Self>,
    ) -> Result<String, String> {
        let s = &self.sites[i];
        let mut boxes = s.projects.iter().flat_map(|p| &p.boxes);
        let name = if plan.name.is_empty() { "kind_baker" } else { plan.name.as_str() };
        if boxes.clone().any(|c| c.name == name) {
            return Err("another container has that name".into());
        }
        let has = |n: u16| move |c: &&Container| c.up() && c.ports.iter().any(|p| p.host == n);
        if let Some(p) = plan.ports.iter().find(|p| boxes.any(|c| has(p.host)(&c))) {
            return Err(format!("port {} is taken by another program", p.host));
        }
        let (id, key, now) = (format!("new/{name}"), s.key.clone(), jiff::Timestamp::now().as_second());
        let port = |p: &run_image::Port| Port { host: p.host, inside: p.inside, tcp: !p.udp, open: p.open() };
        let made = Container {
            id: id.clone(),
            name: name.into(),
            image: plan.image.clone(),
            image_id: s.newest.get(&plan.image).cloned().unwrap_or_else(|| image_id(&plan.image)),
            state: State::Running,
            health: Health::None,
            started: now,
            ended: 0,
            exit: 0,
            ports: plan.ports.iter().map(port).collect(),
            networks: Vec::new(),
            pod: String::new(),
            project: None,
            folder: None,
            service: None,
            files: Vec::new(),
            unit: None,
        };
        self.demo_new.push((key.clone(), made));
        let news = self.demo_listing(&key);
        self.hear(vec![Wire::News(key, news)], cx);
        Ok(id)
    }

    /// What `build_image::build` does, with an image that does not exist.
    pub fn demo_build(&mut self, nth: u64, cx: &mut Context<Self>) {
        let pace = self.demo_pace;
        let end = move |this: &mut Self, cx: &mut Context<Self>| {
            let Some((key, plan)) = this.building_now(nth) else { return };
            let (key, image) = (key.to_owned(), plan.image.clone());
            let Some(s) = this.sites.iter_mut().find(|s| s.key == key) else { return };
            let Ok(s) = s.stores.get_or_insert_with(|| Ok(stores(&key))) else { return };
            for old in &mut s.images {
                old.names.retain(|n| *n != image);
            }
            s.images.push(Image {
                id: image_id(&format!("{image}, build {nth}")),
                names: vec![image],
                size: 205 << 20,
                made: jiff::Timestamp::now().as_second(),
                used: 0,
                digests: Vec::new(),
            });
            let images = s.images.clone();
            this.hear(vec![Wire::Built(nth, Ok(Some(images)))], cx);
        };
        if pace.is_zero() {
            let all = BUILDS.map(str::to_owned).to_vec();
            self.hear(vec![Wire::Building(nth, all)], cx);
            return end(self, cx);
        }
        cx.spawn(async move |this, cx| {
            for line in BUILDS {
                let on = this.update(cx, |this, cx| {
                    this.hear(vec![Wire::Building(nth, vec![line.to_owned()])], cx);
                    this.building_now(nth).is_some()
                });
                if !matches!(on, Ok(true)) {
                    return;
                }
                cx.background_executor().timer(pace / 3).await;
            }
            let _ = this.update(cx, end);
        })
        .detach();
    }

    pub fn demo_delete(&mut self, kind: Kind, names: &[String]) {
        let at = self.at;
        let Some(Ok(s)) = &mut self.sites[at].stores else { return };
        match kind {
            Kind::Images => s.images.retain(|i| !names.contains(&i.id) && !i.names.iter().any(|n| names.contains(n))),
            Kind::Volumes => s.volumes.retain(|v| !names.contains(&v.name)),
        }
    }

    /// The first look at both computers, so many looks at the figures, and the logs.
    pub fn demo(&mut self, looks: u64, cx: &mut Context<Self>) {
        self.prefs.computers = vec![Computer { ssh: OTHER.into(), connect: true }];
        self.match_sites();
        self.link(cx);
        let now = jiff::Timestamp::now().as_second();
        for key in ["", OTHER] {
            let mut news = vec![News::Found { home: "/home/you".into() }, room(key), listing(key, false, now)];
            news.extend((0..looks).map(|i| figures(key, false, i)));
            self.hear(news.into_iter().map(|n| Wire::News(key.into(), n)).collect(), cx);
        }
        for (key, all) in &self.seen.folders.clone() {
            // Of the two that were never filled, berth has seen one before.
            if key.is_empty() && !all.contains_key("greenhouse") {
                let of = self.seen.folders.entry(String::new()).or_default();
                of.insert("greenhouse".into(), "/home/you/src/greenhouse".into());
            }
        }
        self.demo_past();
        if let Some(name) = self.site().projects.first().map(|p| p.name.clone()) {
            self.choose_project(&name, cx);
        }
    }

    /// What the containers of the project on screen wrote in the last minute.
    pub fn demo_logs(&mut self) {
        let first = jiff::Timestamp::now().as_millisecond() - 60_000;
        self.anew = false;
        if self.site().project.as_deref() == Some("bakery") {
            for i in 0..30 {
                let (who, said) = said(i, first + i as i64 * 1900);
                self.line(who, said);
            }
        }
        self.sift();
    }

    /// It goes on by itself, and after a few seconds the project that was stopped starts, unless
    /// something was done before.
    pub fn demo_goes_on(cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            for look in 45u64.. {
                cx.background_executor().timer(Duration::from_secs(2)).await;
                let now = jiff::Timestamp::now();
                let done = this.update(cx, |this, cx| {
                    let mut heard = Vec::new();
                    if look == 47 && this.last_job == 0 && this.at == 0 && this.ask.is_none() {
                        this.want(0, What::Start, crate::doing::Of::Project("observatory".into()), cx);
                    }
                    for key in ["", OTHER] {
                        heard.push(Wire::News(key.into(), this.demo_figures(key, look)));
                    }
                    if this.site().here() && this.site().project.as_deref() == Some("bakery") {
                        let (who, said) = said(look as usize, now.as_millisecond());
                        heard.push(Wire::Said(this.reading, who, said));
                    }
                    this.hear(heard, cx);
                });
                if done.is_err() {
                    return;
                }
            }
        })
    }
}
