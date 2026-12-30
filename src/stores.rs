//! What lies on the disk: reading images and volumes, deleting the ones that were chosen, and
//! saving copies of volumes.

use std::{
    fs, io,
    os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _},
    path::{Path, PathBuf},
    time::Duration,
};

use crate::podman::{self, API, Disk, Image, Volume, http};

const LONG: Duration = Duration::from_secs(600);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Images,
    Volumes,
}

#[derive(Clone, Debug, Default)]
pub struct Stores {
    pub images: Vec<Image>,
    pub volumes: Vec<Volume>,
    pub disk: Option<Disk>,
    /// Volume, and the containers that have it, by their ids. Those that are stopped too.
    pub users: Vec<(String, String)>,
}

/// Images and volumes; then, a moment later, how large they are.
pub fn read(socket: &Path, containers: &[String], tell: impl Fn(io::Result<Stores>)) {
    let lists = || -> io::Result<Stores> {
        let mut s = Stores {
            images: podman::fetch(socket, "/images/json", podman::images)?,
            volumes: podman::fetch(socket, "/volumes/json", podman::volumes)?,
            ..Stores::default()
        };
        for id in containers {
            // One that has gone meanwhile has nothing.
            if let Ok(d) = crate::act::details(socket, id) {
                s.users.extend(d.mounts.into_iter().filter_map(|m| Some((m.volume?, id.clone()))));
            }
        }
        Ok(s)
    };
    let mut s = match lists() {
        Ok(s) => s,
        Err(e) => return tell(Err(e)),
    };
    tell(Ok(s.clone()));
    if let Ok(disk) = podman::fetch(socket, "/system/df", podman::disk) {
        for v in &mut s.volumes {
            v.size = disk.volumes.get(&v.name).copied();
        }
        s.disk = Some(disk);
        tell(Ok(s));
    }
}

impl Stores {
    /// Until Podman has counted anew, what it said last time.
    pub fn sized_as(mut self, was: Stores) -> Stores {
        if self.disk.is_none()
            && let Some(disk) = was.disk
        {
            for v in &mut self.volumes {
                v.size = disk.volumes.get(&v.name).copied();
            }
            self.disk = Some(disk);
        }
        self
    }
}

/// Deletes what was chosen, and nothing that is in use: Podman is not told to insist. Gives what
/// went, and why the rest did not.
pub fn delete(socket: &Path, kind: Kind, chosen: &[String]) -> (Vec<String>, Vec<(String, String)>) {
    let mut gone = Vec::new();
    let mut left: Vec<(String, String)> = chosen.iter().map(|c| (c.clone(), String::new())).collect();
    // An image can stand on another that is chosen too, and only then go: so as long as it helps.
    loop {
        let before = left.len();
        left.retain_mut(|(name, why)| match one(socket, kind, name) {
            Ok(()) => {
                gone.push(name.clone());
                false
            }
            Err(e) => {
                *why = e.to_string();
                true
            }
        });
        if left.is_empty() || left.len() == before || kind == Kind::Volumes {
            return (gone, left);
        }
    }
}

fn one(socket: &Path, kind: Kind, name: &str) -> io::Result<()> {
    let name = http::part(name);
    match kind {
        Kind::Volumes => http::tell(socket, "DELETE", &format!("{API}/volumes/{name}"), LONG).map(drop),
        Kind::Images => {
            let said = http::tell(socket, "DELETE", &format!("{API}/images/remove?images={name}"), LONG)?;
            #[derive(serde::Deserialize)]
            struct Report {
                #[serde(rename = "Errors", default)]
                errors: Option<Vec<String>>,
            }
            let r: Report = serde_json::from_slice(&said)?;
            match r.errors.into_iter().flatten().next() {
                Some(e) => Err(io::Error::other(e)),
                None => Ok(()),
            }
        }
    }
}

/// Where copies go: a folder of the home that can be seen, one for each computer.
pub fn copies(computer: &str) -> Option<PathBuf> {
    let here = if computer.is_empty() { "this-computer" } else { computer };
    Some(PathBuf::from(std::env::var_os("HOME")?).join("berth-copies").join(here.replace(['/', ':'], "-")))
}

/// Saves a volume as a tar file that only its owner can read. It has its name only when it is
/// whole, and never takes the place of an older one.
pub fn copy(socket: &Path, name: &str, folder: &Path) -> io::Result<PathBuf> {
    fs::DirBuilder::new().recursive(true).mode(0o700).create(folder)?;
    let when = jiff::ZonedDateTime::now().strftime("%Y-%m-%d-%H%M%S").to_string();
    let short = if name.len() == 64 { &name[..12] } else { name };
    let to = folder.join(format!("{}-{when}.tar", short.replace('/', "-")));
    let part = to.with_extension("tar.part");
    let write = || -> io::Result<()> {
        let asked = http::ask(socket, &format!("{API}/volumes/{}/export", http::part(name)), Some(LONG))?;
        let mut file = fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&part)?;
        if io::copy(&mut asked.answer()?, &mut file)? == 0 {
            return Err(io::Error::other("Podman sent nothing"));
        }
        file.sync_all()?;
        fs::rename(&part, &to)
    };
    write().inspect_err(|_| {
        let _ = fs::remove_file(&part);
    })?;
    Ok(to)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "needs the Podman of tools/test-podman.sh"]
    fn real_volumes_are_copied_and_only_the_free_ones_deleted() {
        let socket = PathBuf::from(std::env::var_os("BERTH_TEST_SOCKET").expect("tools/test-podman.sh"));
        // Their own container, so that the other test, which may run at the same time, changes nothing.
        let list = podman::fetch(&socket, "/containers/json?all=true", podman::containers).unwrap();
        let kiln = list.iter().find(|c| c.name == "kiln-broken").unwrap();
        let seen = std::cell::RefCell::new(Vec::new());
        read(&socket, std::slice::from_ref(&kiln.id), |s| seen.borrow_mut().push(s.unwrap()));
        let seen = seen.into_inner();
        assert_eq!(seen.len(), 2, "the lists, and then the sizes");
        assert!(seen[0].disk.is_none() && seen[1].disk.is_some());
        assert!(seen[1].volumes.iter().any(|v| v.name == "loose_data" && v.size == Some(6)), "{:?}", seen[1].volumes);

        let dir = std::env::temp_dir().join(format!("berth-copy-{}", std::process::id()));
        let tar = copy(&socket, "loose_data", &dir).unwrap();
        let bytes = fs::read(&tar).unwrap();
        assert!(bytes.windows(6).any(|w| w == b"hello\n"));
        assert!(copy(&socket, "no_such", &dir).is_err());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1, "no half copy is left");
        fs::remove_dir_all(&dir).unwrap();

        let (gone, left) = delete(&socket, Kind::Volumes, &["loose_data".into(), "no_such".into()]);
        assert_eq!((gone.as_slice(), left.len()), (["loose_data".to_owned()].as_slice(), 1));
        // By name: another test may be fetching images meanwhile.
        let image = seen[0].images.iter().find(|i| i.id == kiln.image_id).unwrap().names[0].clone();
        let (gone, left) = delete(&socket, Kind::Images, &[image]);
        assert!(gone.is_empty() && left[0].1.contains("in use"), "{left:?}");
    }
}
