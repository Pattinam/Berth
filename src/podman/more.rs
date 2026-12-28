//! What Podman says when it is asked about one container, about images and about volumes.

use std::collections::HashMap;

use serde::Deserialize;

use super::list;

/// One container, looked at closely.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Details {
    pub id: String,
    pub image: String,
    pub command: Vec<String>,
    pub folder: String,
    pub user: String,
    pub restart: String,
    pub env: Vec<(String, String)>,
    pub mounts: Vec<Mount>,
    /// Name and address.
    pub networks: Vec<(String, String)>,
    /// The containers that have to run before it, by their ids.
    pub needs: Vec<String>,
    pub running: bool,
    pub exit: i32,
    /// `healthy`, `unhealthy`, `starting`, or nothing if it is never checked.
    pub health: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Mount {
    /// The volume's name; none for a folder of the computer.
    pub volume: Option<String>,
    pub from: String,
    pub to: String,
    pub writes: bool,
}

/// What should not be read over a shoulder: by its name, or an address with a password in it.
pub fn secret(name: &str, value: &str) -> bool {
    const SIGNS: [&str; 10] =
        ["PASS", "SECRET", "TOKEN", "KEY", "CREDENTIAL", "PRIVATE", "AUTH", "DSN", "SALT", "COOKIE"];
    let name = name.to_uppercase();
    let within = value.split_once("://").and_then(|(_, r)| r.split('/').next()?.rsplit_once('@'));
    !value.is_empty() && (SIGNS.iter().any(|s| name.contains(s)) || within.is_some_and(|(who, _)| who.contains(':')))
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawDetails {
    id: String,
    #[serde(default)]
    image_name: String,
    #[serde(default)]
    path: String,
    #[serde(default, deserialize_with = "list")]
    args: Vec<String>,
    #[serde(default, deserialize_with = "list")]
    dependencies: Vec<String>,
    #[serde(default, deserialize_with = "list")]
    mounts: Vec<RawMount>,
    config: RawConfig,
    #[serde(default)]
    host_config: RawHost,
    #[serde(default)]
    network_settings: RawNets,
    state: RawState,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawMount {
    #[serde(default)]
    r#type: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    source: String,
    #[serde(default)]
    destination: String,
    #[serde(rename = "RW", default)]
    writes: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawConfig {
    #[serde(default, deserialize_with = "list")]
    env: Vec<String>,
    #[serde(default)]
    working_dir: String,
    #[serde(default)]
    user: String,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct RawHost {
    restart_policy: RawRestart,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct RawRestart {
    name: String,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct RawNets {
    networks: Option<HashMap<String, RawNet>>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct RawNet {
    #[serde(rename = "IPAddress")]
    address: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawState {
    #[serde(default)]
    running: bool,
    #[serde(default)]
    exit_code: i32,
    health: Option<RawHealth>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct RawHealth {
    status: String,
}

pub fn details(json: &[u8]) -> serde_json::Result<Details> {
    let r: RawDetails = serde_json::from_slice(json)?;
    let mut env: Vec<(String, String)> = r
        .config
        .env
        .into_iter()
        .map(|e| e.split_once('=').map(|(n, v)| (n.to_owned(), v.to_owned())).unwrap_or((e, String::new())))
        .collect();
    env.sort();
    let mut networks: Vec<(String, String)> =
        r.network_settings.networks.unwrap_or_default().into_iter().map(|(n, v)| (n, v.address)).collect();
    networks.sort();
    Ok(Details {
        id: r.id,
        image: r.image_name,
        command: std::iter::once(r.path).chain(r.args).filter(|a| !a.is_empty()).collect(),
        folder: r.config.working_dir,
        user: r.config.user,
        restart: r.host_config.restart_policy.name,
        env,
        mounts: r
            .mounts
            .into_iter()
            .map(|m| Mount {
                volume: (m.r#type == "volume").then_some(m.name),
                from: m.source,
                to: m.destination,
                writes: m.writes,
            })
            .collect(),
        networks,
        needs: r.dependencies,
        running: r.state.running,
        exit: r.state.exit_code,
        health: r.state.health.unwrap_or_default().status,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub id: String,
    pub names: Vec<String>,
    pub size: u64,
    /// Seconds since 1970.
    pub made: i64,
    /// So many containers are made from it.
    pub used: u32,
    /// The numbers by which registries know it.
    pub digests: Vec<String>,
}

pub fn images(json: &[u8]) -> serde_json::Result<Vec<Image>> {
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Raw {
        id: String,
        #[serde(default, deserialize_with = "list")]
        repo_tags: Vec<String>,
        #[serde(default, deserialize_with = "list")]
        repo_digests: Vec<String>,
        #[serde(default)]
        size: u64,
        #[serde(default)]
        created: i64,
        #[serde(default)]
        containers: i64,
    }
    let raw: Option<Vec<Raw>> = serde_json::from_slice(json)?;
    let one = |r: Raw| Image {
        id: r.id,
        names: r.repo_tags.into_iter().filter(|n| !n.contains("<none>")).collect(),
        size: r.size,
        made: r.created,
        used: r.containers.max(0) as u32,
        digests: r.repo_digests.iter().filter_map(|d| Some(d.split_once('@')?.1.to_owned())).collect(),
    };
    Ok(raw.into_iter().flatten().map(one).collect())
}

#[derive(Clone, Debug, PartialEq)]
pub struct Volume {
    pub name: String,
    /// Podman made up the name.
    pub nameless: bool,
    pub project: Option<String>,
    pub made: i64,
    /// Known a moment after the list.
    pub size: Option<u64>,
}

pub fn volumes(json: &[u8]) -> serde_json::Result<Vec<Volume>> {
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Raw {
        name: String,
        #[serde(default)]
        created_at: String,
        #[serde(default)]
        anonymous: bool,
        #[serde(default)]
        labels: Option<HashMap<String, String>>,
    }
    let raw: Option<Vec<Raw>> = serde_json::from_slice(json)?;
    let one = |r: Raw| {
        let mut labels = r.labels.unwrap_or_default();
        let project =
            ["com.docker.compose.project", "io.podman.compose.project"].iter().find_map(|l| labels.remove(*l));
        Volume {
            nameless: r.anonymous || (r.name.len() == 64 && r.name.bytes().all(|b| b.is_ascii_hexdigit())),
            name: r.name,
            project,
            made: r.created_at.parse::<jiff::Timestamp>().map_or(0, |t| t.as_second()),
            size: None,
        }
    };
    Ok(raw.into_iter().flatten().map(one).collect())
}

/// How much is on the disk.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Disk {
    /// All images together: what they share is counted once.
    pub images: u64,
    /// Image, and how much would go with it.
    pub own: HashMap<String, u64>,
    pub volumes: HashMap<String, u64>,
}

pub fn disk(json: &[u8]) -> serde_json::Result<Disk> {
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Raw {
        #[serde(default)]
        images_size: i64,
        #[serde(default, deserialize_with = "list")]
        images: Vec<RawImage>,
        #[serde(default, deserialize_with = "list")]
        volumes: Vec<RawVolume>,
    }
    #[derive(Deserialize)]
    struct RawImage {
        #[serde(rename = "ImageID")]
        id: String,
        #[serde(rename = "UniqueSize", default)]
        own: i64,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct RawVolume {
        volume_name: String,
        #[serde(default)]
        size: i64,
    }
    let r: Raw = serde_json::from_slice(json)?;
    Ok(Disk {
        images: r.images_size.max(0) as u64,
        own: r.images.into_iter().map(|i| (i.id, i.own.max(0) as u64)).collect(),
        volumes: r.volumes.into_iter().map(|v| (v.volume_name, v.size.max(0) as u64)).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_container_is_looked_at_closely() {
        let d = details(
            br#"{"Id":"a","ImageName":"docker.io/library/alpine:3","Path":"sh","Args":["-c","x"],"Dependencies":["b"],
            "Mounts":[{"Type":"volume","Name":"data","Source":"/v/data","Destination":"/data","RW":true},
                      {"Type":"bind","Source":"/src","Destination":"/app","RW":false}],
            "Config":{"Env":["B=2","A=x=y","C"],"WorkingDir":"/w","User":""},
            "HostConfig":{"RestartPolicy":{"Name":"always"}},
            "NetworkSettings":{"Networks":{"net":{"IPAddress":"10.0.0.2"}}},
            "State":{"Running":true,"ExitCode":0,"Health":{"Status":"starting"}}}"#,
        )
        .unwrap();
        assert_eq!(d.command, ["sh", "-c", "x"]);
        assert_eq!(d.env, [("A", "x=y"), ("B", "2"), ("C", "")].map(|(a, b)| (a.to_owned(), b.to_owned())));
        assert_eq!(d.mounts[0].volume.as_deref(), Some("data"));
        assert_eq!((d.mounts[1].volume.as_deref(), d.mounts[1].writes), (None, false));
        assert_eq!((d.health.as_str(), d.needs.len(), d.restart.as_str()), ("starting", 1, "always"));
        // Little is said of a container that was never started.
        assert!(details(br#"{"Id":"a","Mounts":null,"Config":{"Env":null},"State":{}}"#).is_ok());
    }

    #[test]
    fn secrets_are_known_by_name_and_by_look() {
        for (n, v) in [("DB_PASSWORD", "x"), ("api_key", "x"), ("URL", "postgres://me:pw@db/x")] {
            assert!(secret(n, v), "{n}");
        }
        for (n, v) in [("PATH", "/bin"), ("URL", "http://db:80/a@b"), ("DB_PASSWORD", "")] {
            assert!(!secret(n, v), "{n}");
        }
    }

    #[test]
    fn stores_are_read() {
        let i = images(br#"[{"Id":"a","RepoTags":["x:1","<none>:<none>"],"Size":5,"Created":9,"Containers":-1},{"Id":"b","RepoTags":null}]"#).unwrap();
        assert_eq!((i[0].names.len(), i[0].used, i[1].names.len()), (1, 0, 0));
        let v = volumes(br#"[{"Name":"data","CreatedAt":"2026-12-28T07:36:53.82-08:00","Labels":{"com.docker.compose.project":"p"}},{"Name":"x","Anonymous":true}]"#).unwrap();
        assert_eq!((v[0].project.as_deref(), v[0].made, v[1].nameless), (Some("p"), 1798472213, true));
        let d = disk(
            br#"{"ImagesSize":9,"Images":[{"ImageID":"a","UniqueSize":4}],"Volumes":[{"VolumeName":"data","Size":7}]}"#,
        )
        .unwrap();
        assert_eq!((d.images, d.own["a"], d.volumes["data"]), (9, 4, 7));
        assert!(images(b"null").unwrap().is_empty() && disk(b"{}").unwrap() == Disk::default());
    }
}
