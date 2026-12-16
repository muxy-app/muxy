use super::{Effect, Effects, Epoch, Msg, S, messages::EditError};
use crate::desktop::Desktop;
use muxy_app_core::{PaneId, ProjectId, ServerId};
use muxy_client::{Client, ClientError};
use muxy_core::tr;
use muxy_desktop_core::opener::open_with_default_app;
use muxy_protocol::{ChannelId, ErrorCode, MAX_UPLOAD_BYTES, ServerPath, SessionId};
use rune::{ClipboardContent, PopupItem, PopupMenu, Tx};
use std::{
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

type Owner = (Epoch, ChannelId);
type Uploaded = Result<Vec<PathBuf>, String>;

fn read(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    #[cfg(unix)]
    let file = {
        use rustix::fs::{Mode, OFlags, open};
        let flags = OFlags::RDONLY | OFlags::NONBLOCK | OFlags::CLOEXEC;
        std::fs::File::from(open(path, flags, Mode::empty())?)
    };
    #[cfg(windows)]
    let file = std::fs::File::open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() {
        return Err(io::Error::other("not a regular file"));
    }
    if meta.len() <= limit {
        let mut bytes = Vec::new();
        file.take(limit + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 <= limit {
            return Ok(bytes);
        }
    }
    Err(io::ErrorKind::FileTooLarge.into())
}

fn upload(c: &Client, session: SessionId, server: &str, content: &ClipboardContent) -> Uploaded {
    let send = |name: &str, bytes: &[u8]| {
        c.upload(session, name, bytes)
            .map(PathBuf::from)
            .map_err(|e| match e {
                ClientError::Server(e) if e.code == ErrorCode::Unsupported => {
                    tr!("Muxy on %@ can't receive files. Update Muxy there.", server).into()
                }
                e => tr!("Could not send %@ to %@: %@", name, server, e.to_string()).to_string(),
            })
    };
    if content.files().is_empty()
        && let Some(image) = content.image()
    {
        return Ok(vec![send("pasted-image.png", image.png())?]);
    }
    content
        .files()
        .iter()
        .map(|path| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let data = read(path, MAX_UPLOAD_BYTES).map_err(|e| match e.kind() {
                io::ErrorKind::FileTooLarge => tr!(
                    "%@ is larger than 100 MiB, the most Muxy sends to %@.",
                    name.as_ref(),
                    server
                )
                .to_string(),
                _ => tr!("Could not read %@: %@", name.as_ref(), e.to_string()).to_string(),
            })?;
            send(&name, &data)
        })
        .collect()
}

fn save(bytes: &[u8], path: &Path, server: &str) -> io::Result<PathBuf> {
    let mut builder = tempfile::Builder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(std::fs::Permissions::from_mode(0o700));
    }
    let dir = builder.prefix("Muxy Copy ").tempdir()?;
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let (stem, ext) = name
        .rfind('.')
        .filter(|&i| i > 0)
        .map_or((name.as_ref(), ""), |i| name.split_at(i));
    let name = format!("{stem} (copy from {server}){ext}").replace(['/', '\\', '\0'], "-");
    let file = dir.path().join(name);
    let mut options = muxy_core::files::private_file();
    let mut f = options.write(true).create_new(true).open(&file)?;
    f.write_all(bytes)?;
    let mut permissions = f.metadata()?.permissions();
    permissions.set_readonly(true);
    f.set_permissions(permissions)?;
    let _ = dir.keep();
    Ok(file)
}

pub(super) struct Roots(Vec<(ProjectId, PathBuf)>);

impl Roots {
    pub(super) fn new(s: &S, server: ServerId) -> Self {
        let projects = s.state.projects().iter().filter(|p| p.server_id == server);
        Self(projects.map(|p| (p.id, p.directory.clone())).collect())
    }

    pub(super) fn locate(&self, path: &Path) -> Option<(ProjectId, ServerPath)> {
        let (id, root) = self
            .0
            .iter()
            .filter(|(_, r)| path.starts_with(r))
            .max_by_key(|(_, r)| r.as_os_str().len())?;
        Some((*id, path.strip_prefix(root).ok()?.into()))
    }
}

impl S {
    pub(super) fn transfer(
        &self,
        id: PaneId,
        owner: Owner,
        data: ClipboardContent,
    ) -> Option<Effect> {
        let (server, session) = self.state.pane_session(id)?;
        let name = self
            .settings
            .server(server)
            .filter(|s| s.id == owner.0.server)?
            .name
            .clone();
        let send = move |client: Result<Client, String>| {
            let paths = client.and_then(|c| upload(&c, session, &name, &data));
            Some(Msg::Uploaded(id, owner, paths))
        };
        Some(Effect::Files(owner.0, Box::new(send)))
    }

    pub(super) fn uploaded(
        &mut self,
        id: PaneId,
        owner: Owner,
        paths: Uploaded,
        out: &mut Effects,
    ) {
        if let Some(p) = self.pane_runtime.get(&id)
            && p.live() == Some(owner)
        {
            match paths {
                Ok(paths) => p.paste_paths(id, &paths, out),
                Err(message) => self.fail(message, out),
            }
        }
    }

    pub(super) fn remote_menu(&self, server: ServerId, path: &Path, [x, y]: [f32; 2], tx: &mut Tx) {
        let (Some(entry), Some(s)) = (self.settings.server(server), self.servers.get(&server))
        else {
            return;
        };
        let epoch = s.epoch(server);
        let name = entry.name.clone();
        let path = path.to_owned();
        let file = Roots::new(self, server).locate(&path);
        let allow_open = !rune::is_headless() && !cfg!(test);
        let menu = PopupMenu::new().items([
            PopupItem::new("open", tr!("Open a Copy")).enabled(file.is_some()),
            PopupItem::new("copy", tr!("Copy Path")),
        ]);
        let text = path.to_string_lossy().into_owned();
        let job = move |client: Result<Client, String>| {
            let (project, relative) = file?;
            let result = client.and_then(|c| {
                let data = c
                    .read_file_bytes(project, relative)
                    .map_err(|e| e.to_string())?;
                let copy = save(&data.bytes, &path, &name).map_err(|e| e.to_string())?;
                open_with_default_app(&copy).map_err(|e| e.to_string())
            });
            let e = result.err()?;
            Some(Msg::EditFailed(EditError::Change(
                tr!("Could not open a copy: %@", e).into(),
            )))
        };
        tx.popup_menu(menu, (x, y), move |d: &mut Desktop, action, tx| {
            if action == Some("copy") {
                tx.copy(text);
            } else if allow_open
                && action == Some("open")
                && let Some(msg) = d.runner.files(&d.model, epoch, Box::new(job))
            {
                crate::desktop::dispatch(d, msg, tx);
            }
        });
    }
}

#[cfg(unix)]
#[test]
fn copies_are_private_and_uploads_reject_special_or_oversized_files() -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let copy = save(b"data", Path::new("/srv/file.txt"), "dev/box")?;
    let dir = copy.parent().ok_or(io::ErrorKind::NotFound)?;
    assert_eq!(dir.metadata()?.permissions().mode() & 0o077, 0);
    assert!(copy.metadata()?.permissions().readonly());
    assert_eq!(read(&copy, 4)?, b"data");
    assert!(read(&copy, 3).is_err() && read(dir, 4).is_err());
    let fifo = dir.join("pipe");
    let made = std::process::Command::new("mkfifo").arg(&fifo).status()?;
    assert!(made.success());
    assert!(read(&fifo, 4).is_err());
    std::fs::remove_dir_all(dir)
}
