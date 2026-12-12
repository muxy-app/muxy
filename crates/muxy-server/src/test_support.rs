use std::path::{Path, PathBuf};

pub(crate) fn shell() -> PathBuf {
    if cfg!(windows) {
        let system = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
        Path::new(&system).join(r"System32\cmd.exe")
    } else {
        PathBuf::from("/bin/sh")
    }
}

pub(crate) fn folder() -> PathBuf {
    if cfg!(windows) {
        muxy_core::files::canonicalize(&std::env::temp_dir())
            .unwrap_or_else(|_| std::env::temp_dir())
    } else {
        PathBuf::from("/tmp")
    }
}

pub(crate) fn add_project(registry: &crate::Registry) -> muxy_protocol::ProjectId {
    let project = muxy_protocol::ProjectDescriptor::new(
        muxy_protocol::ServerPath::from(folder().as_path()),
        [],
    );
    let id = project.id;
    registry
        .mutate_project(&muxy_protocol::ProjectIntent {
            operation: muxy_protocol::OperationId::new(),
            mutation: muxy_protocol::ProjectMutation::Create(project),
        })
        .expect("test project");
    id
}
