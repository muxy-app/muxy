use std::io::{self, Write};
use std::path::{Path, PathBuf};

use muxy_app_core::project_selector::{Mismatch, pick, same_name};
use muxy_app_core::settings::{Settings, WorktreeSettings};
use muxy_client::{AddedWorktree, Client};
use muxy_core::files::canonicalize;
use muxy_core::paths::path_eq;
use muxy_protocol::{
    Feature, GitWorktree, OperationId, ProjectDescriptor, ProjectId, ProjectIntent,
    ProjectMutation, ProjectPatch, ServerPath, WorktreeAction, WorktreeHook, WorktreeIntent,
    WorktreeOptions,
};
use serde_json::{Value, json};

use super::args::{Project, Worktree};
use super::{Output, Paths, Result, absolute, path_text};

pub(super) fn resolve(client: &Client, selector: &str, paths: Paths) -> Result<ProjectDescriptor> {
    select(client.catalog()?.projects, selector, paths)
}

fn select(
    projects: Vec<ProjectDescriptor>,
    selector: &str,
    paths: Paths,
) -> Result<ProjectDescriptor> {
    if let Ok(id) = selector.parse::<ProjectId>() {
        return projects
            .into_iter()
            .find(|project| project.id == id)
            .ok_or_else(|| format!("project not found: {selector}").into());
    }
    let (path, canonical) = match paths {
        Paths::Local => {
            let path = absolute(Path::new(selector))?;
            let canonical = canonicalize(&path).ok();
            (path, canonical)
        }
        Paths::Remote => (PathBuf::from(selector), None),
    };
    let exact = |project: &ProjectDescriptor| {
        let directory = project.directory.as_path().to_path_buf();
        project.name == selector
            || path_eq(&directory, &path)
            || canonical
                .as_ref()
                .is_some_and(|path| canonicalize(&directory).ok().as_ref() == Some(path))
    };
    let loose = |project: &ProjectDescriptor| same_name(&project.name, selector);
    match pick(&projects, exact, loose) {
        Ok(project) => Ok(project.clone()),
        Err(Mismatch::NotFound) => Err(format!("project not found: {selector}").into()),
        Err(Mismatch::Ambiguous) => {
            Err(format!("ambiguous project: {selector}; use its ID").into())
        }
    }
}

pub(super) fn record(project: &ProjectDescriptor) -> Value {
    json!({"id":project.id, "name":project.name, "directory":path_text(&project.directory),
        "directory_bytes":project.directory.0, "parent_id":project.parent_id,
        "kind":project.kind, "color":project.color, "icon":project.icon,
        "hidden":project.hidden})
}

pub(super) fn run(command: Project, client: &Client, output: &Output, paths: Paths) -> Result {
    match command {
        Project::List => {
            let (hidden, shown): (Vec<_>, Vec<_>) = client
                .catalog()?
                .projects
                .into_iter()
                .partition(|project| project.hidden);
            output.list(
                &shown.iter().map(record).collect::<Vec<_>>(),
                &["id", "name", "directory"],
                "No projects. Add one with muxy project add <directory>.",
            )?;
            report_hidden(
                &mut io::stderr(),
                hidden.len(),
                "List them with muxy worktree list <project> --hidden.",
            )
        }
        Project::Inspect(selector) => output.inspect(
            &record(&resolve(client, &selector, paths)?),
            &[
                "id",
                "name",
                "directory",
                "parent_id",
                "kind",
                "color",
                "icon",
                "hidden",
            ],
        ),
        Project::Add {
            directory,
            name,
            create,
            reuse,
        } => {
            let mut directory = paths.directory(&directory)?;
            if create {
                make_directory(client, &directory, paths)?;
            }
            if paths == Paths::Local {
                directory = canonicalize(&directory)?;
                if !directory.is_dir() {
                    return Err("project directory must exist".into());
                }
            }
            let catalog = client.catalog()?;
            if reuse && let Some(existing) = existing(&catalog.projects, &directory, paths) {
                return output.record(&record(existing), &["id", "name"]);
            }
            let mut project = new_project(&catalog, &directory, paths);
            if let Some(name) = name {
                project.name = name.trim().into();
            }
            mutate(client, ProjectMutation::Create(project.clone()))?;
            output.record(&record(&project), &["id", "name"])
        }
        Project::Delete(selector) => {
            mutate(
                client,
                ProjectMutation::Delete(resolve(client, &selector, paths)?.id),
            )?;
            output.ok()
        }
        Project::Rename { project, name } => {
            patch(client, &project, ProjectPatch::Name(name), output, paths)
        }
        Project::Color { project, color } => {
            patch(client, &project, ProjectPatch::Color(color), output, paths)
        }
        Project::Icon { project, icon } => {
            patch(client, &project, ProjectPatch::Icon(icon), output, paths)
        }
        Project::SetDirectory { project, directory } => {
            if !client.supports(Feature::PROJECT_DIRECTORY) {
                return Err(
                    "changing a project's directory needs a newer muxy-server; update Muxy there"
                        .into(),
                );
            }
            let directory = paths.directory(&directory)?;
            let directory = if paths == Paths::Local {
                canonicalize(&directory)?
            } else {
                directory
            };
            let project = resolve(client, &project, paths)?;
            if project.home {
                return Err("the Home project's folder cannot be changed".into());
            }
            client.set_project_directory(project.id, directory.as_path().into())?;
            output.ok()
        }
    }
}

pub(crate) fn folder_project(client: &Client, folder: &Path) -> Result<ProjectId> {
    let catalog = client.catalog()?;
    if let Some(project) = existing(&catalog.projects, folder, Paths::Local) {
        return Ok(project.id);
    }
    let project = new_project(&catalog, folder, Paths::Local);
    mutate(client, ProjectMutation::Create(project.clone()))?;
    Ok(project.id)
}

fn new_project(
    catalog: &muxy_protocol::CatalogPage,
    directory: &Path,
    paths: Paths,
) -> ProjectDescriptor {
    let home = catalog.home_directory.as_path();
    let directory = if paths == Paths::Local
        && canonicalize(home).is_ok_and(|path| path_eq(&path, directory))
    {
        home
    } else {
        directory
    };
    ProjectDescriptor::new(
        ServerPath::from(directory),
        catalog
            .projects
            .iter()
            .map(|project| project.color.as_str()),
    )
}

fn make_directory(client: &Client, directory: &Path, paths: Paths) -> Result {
    if paths == Paths::Local {
        std::fs::create_dir_all(directory)?;
        return Ok(());
    }
    let result = client.exec(muxy_protocol::ExecRequest {
        job: 1,
        project: client.catalog_page(None, None)?.home,
        argv: vec![
            "mkdir".into(),
            "-p".into(),
            "--".into(),
            directory.to_str().ok_or("directory must be UTF-8")?.into(),
        ],
        shell: None,
        cwd: None,
        env: std::collections::BTreeMap::new(),
        stdin: Vec::new(),
        timeout_ms: 30_000,
    })?;
    if result.exit_code != 0 || result.timed_out || result.cancelled {
        return Err(format!(
            "could not create {}: {}",
            directory.display(),
            result.stderr.trim()
        )
        .into());
    }
    Ok(())
}

fn existing<'a>(
    projects: &'a [ProjectDescriptor],
    directory: &Path,
    paths: Paths,
) -> Option<&'a ProjectDescriptor> {
    projects
        .iter()
        .filter(|project| {
            let path = project.directory.as_path();
            path_eq(path, directory)
                || (paths == Paths::Local && canonicalize(path).ok().as_deref() == Some(directory))
        })
        .min_by_key(|project| project.parent_id.is_some())
}

fn mutate(client: &Client, mutation: ProjectMutation) -> Result {
    mutation
        .validate()
        .map_err(|code| format!("invalid project: {code:?}"))?;
    client.mutate_project(ProjectIntent {
        operation: OperationId::new(),
        mutation,
    })?;
    Ok(())
}
fn patch(
    client: &Client,
    selector: &str,
    patch: ProjectPatch,
    output: &Output,
    paths: Paths,
) -> Result {
    mutate(
        client,
        ProjectMutation::Patch {
            project: resolve(client, selector, paths)?.id,
            patch,
        },
    )?;
    output.ok()
}

fn list_worktrees(
    client: &Client,
    project: &str,
    hidden: bool,
    output: &Output,
    paths: Paths,
) -> Result {
    let root = root(client, project, paths)?;
    let worktrees = client.git_worktrees(root.id)?;
    let (concealed, shown) = split_hidden(root.id, worktrees, &client.catalog()?.projects);
    let fields = ["project_id", "branch", "directory"];
    if hidden {
        return output.list(&concealed, &fields, "No hidden worktrees.");
    }
    output.list(&shown, &fields, "No worktrees.")?;
    report_hidden(
        &mut io::stderr(),
        concealed.len(),
        "Add --hidden to list them instead.",
    )
}

pub(super) fn worktree(
    command: Worktree,
    client: &Client,
    output: &Output,
    paths: Paths,
) -> Result {
    match command {
        Worktree::List { project, hidden } => {
            list_worktrees(client, &project, hidden, output, paths)
        }
        Worktree::Hide(selector) => set_hidden(client, &selector, true, output, paths),
        Worktree::Unhide(selector) => set_hidden(client, &selector, false, output, paths),
        Worktree::Create {
            project,
            name,
            branch,
            base,
            directory,
            hooks,
        } => {
            let root = root(client, &project, paths)?;
            let directory = match directory {
                Some(directory) => paths.directory(&directory)?,
                None => default_directory(client, &root, &name, &branch, paths)?,
            };
            create(
                client,
                &root,
                WorktreeAction::Create {
                    project: ProjectId::new(),
                    directory: ServerPath::from(&directory),
                    branch,
                    base,
                },
                Some(name),
                hooks,
                output,
            )
        }
        Worktree::CheckoutPullRequest {
            project,
            number,
            name,
            directory,
            hooks,
        } => {
            let root = root(client, &project, paths)?;
            let folder = name.clone().unwrap_or_else(|| format!("pr-{number}"));
            let directory = match directory {
                Some(directory) => paths.directory(&directory)?,
                None => default_directory(client, &root, &folder, &folder, paths)?,
            };
            create(
                client,
                &root,
                WorktreeAction::CheckoutPullRequest {
                    project: ProjectId::new(),
                    directory: ServerPath::from(&directory),
                    number,
                },
                name,
                hooks,
                output,
            )
        }
        Worktree::Register { project, directory } => {
            let root = root(client, &project, paths)?;
            let added = client.git_add_worktree(
                root.id,
                intent(
                    WorktreeAction::Register {
                        project: ProjectId::new(),
                        directory: ServerPath::from(&paths.directory(&directory)?),
                    },
                    None,
                ),
            )?;
            output.record(&record(&added.project), &["id", "name", "directory"])
        }
        Worktree::Remove {
            worktree,
            force,
            hooks,
        } => {
            remove(client, &resolve(client, &worktree, paths)?, force, hooks)?;
            output.ok()
        }
    }
}

fn remove(client: &Client, project: &ProjectDescriptor, force: bool, hooks: bool) -> Result {
    if project.parent_id.is_none() {
        return Err("project is not a worktree".into());
    }
    let expected = client.git_inspect_removal(project.id)?;
    if expected.dirty && !force {
        return Err("worktree has uncommitted changes; use --force to discard them".into());
    }
    let hooks = if hooks {
        Some(approve(client, project.id, true)?)
    } else {
        None
    };
    client.git_remove_worktree(project.id, expected, hooks)?;
    Ok(())
}

fn root(client: &Client, selector: &str, paths: Paths) -> Result<ProjectDescriptor> {
    let projects = client.catalog()?.projects;
    let project = select(projects.clone(), selector, paths)?;
    match project.parent_id {
        None => Ok(project),
        Some(parent) => projects
            .into_iter()
            .find(|project| project.id == parent)
            .ok_or_else(|| format!("the parent of {selector} no longer exists").into()),
    }
}

fn default_directory(
    client: &Client,
    root: &ProjectDescriptor,
    name: &str,
    branch: &str,
    paths: Paths,
) -> Result<PathBuf> {
    let settings = WorktreeSettings::load(&Settings::default_path()?)?;
    let location = settings.projects.get(&root.id).cloned().unwrap_or_default();
    let home = match paths {
        Paths::Local => None,
        Paths::Remote => Some(client.catalog()?.home_directory.as_path().to_path_buf()),
    };
    Ok(settings.directory_in(
        &root.name,
        root.directory.as_path(),
        &location,
        name,
        branch,
        home.as_deref(),
    )?)
}

fn create(
    client: &Client,
    root: &ProjectDescriptor,
    action: WorktreeAction,
    name: Option<String>,
    hooks: bool,
    output: &Output,
) -> Result {
    let requested = requested_name(&action, name.clone());
    let options = WorktreeOptions {
        name: requested.clone(),
        hooks: if hooks {
            Some(approve(client, root.id, false)?)
        } else {
            None
        },
    };
    let AddedWorktree {
        mut project,
        setup_failure,
    } = client.git_add_worktree(root.id, intent(action, Some(options)))?;
    if let Some(name) = name.filter(|name| requested.is_none() && *name != project.name) {
        mutate(
            client,
            ProjectMutation::Patch {
                project: project.id,
                patch: ProjectPatch::Name(name.clone()),
            },
        )?;
        project.name = name;
    }
    output.record(&record(&project), &["id", "name", "directory"])?;
    match setup_failure {
        Some(message) => Err(format!("worktree created, but setup failed: {message}").into()),
        None => Ok(()),
    }
}

fn requested_name(action: &WorktreeAction, name: Option<String>) -> Option<String> {
    match action {
        WorktreeAction::CheckoutPullRequest { .. } => None,
        _ => name,
    }
}

fn approve(client: &Client, project: ProjectId, teardown: bool) -> Result<Vec<WorktreeHook>> {
    let hooks = client.git_worktree_hooks(project, teardown)?;
    let stage = if teardown { "teardown" } else { "setup" };
    let mut stderr = io::stderr().lock();
    for hook in &hooks {
        writeln!(stderr, "{stage}: {}", hook.command)?;
    }
    Ok(hooks)
}

fn set_hidden(
    client: &Client,
    selector: &str,
    hidden: bool,
    output: &Output,
    paths: Paths,
) -> Result {
    if !client.supports(Feature::HIDDEN_WORKTREES) {
        return Err("hiding worktrees needs a newer muxy-server; update Muxy there".into());
    }
    client.set_worktree_hidden(resolve(client, selector, paths)?.id, hidden)?;
    output.ok()
}

fn split_hidden(
    root: ProjectId,
    mut worktrees: Vec<GitWorktree>,
    projects: &[ProjectDescriptor],
) -> (Vec<Value>, Vec<Value>) {
    let hidden: Vec<_> = projects
        .iter()
        .filter(|project| project.hidden && project.parent_id == Some(root))
        .collect();
    for project in &hidden {
        if !worktrees
            .iter()
            .any(|worktree| worktree.registered == Some(project.id))
        {
            worktrees.push(GitWorktree {
                directory: project.directory.clone(),
                head: None,
                branch: None,
                primary: false,
                locked: false,
                bare: false,
                detached: false,
                prunable: false,
                registered: Some(project.id),
            });
        }
    }
    let mut split = (Vec::new(), Vec::new());
    for worktree in &worktrees {
        let concealed = hidden
            .iter()
            .any(|project| worktree.registered == Some(project.id));
        let mut record = worktree_record(worktree);
        record["hidden"] = concealed.into();
        if concealed {
            split.0.push(record);
        } else {
            split.1.push(record);
        }
    }
    split
}

fn report_hidden(errors: &mut impl Write, count: usize, hint: &str) -> Result {
    if count > 0 {
        let noun = if count == 1 { "worktree" } else { "worktrees" };
        writeln!(errors, "{count} hidden {noun} left out. {hint}")?;
    }
    Ok(())
}

fn worktree_record(worktree: &GitWorktree) -> Value {
    json!({"project_id":worktree.registered, "branch":worktree.branch,
        "directory":path_text(&worktree.directory), "directory_bytes":worktree.directory.0,
        "head":worktree.head, "primary":worktree.primary, "locked":worktree.locked,
        "detached":worktree.detached, "prunable":worktree.prunable})
}

fn intent(action: WorktreeAction, options: Option<WorktreeOptions>) -> WorktreeIntent {
    WorktreeIntent {
        options,
        operation: OperationId::new(),
        action,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(name: &str, directory: &str) -> ProjectDescriptor {
        ProjectDescriptor {
            id: ProjectId::new(),
            home: false,
            name: name.into(),
            directory: ServerPath::from(Path::new(directory)),
            icon: None,
            logo: None,
            color: "#808080".into(),
            kind: None,
            parent_id: None,
            hidden: false,
        }
    }

    #[test]
    fn hidden_worktrees_are_listed_apart_and_counted_on_standard_error() -> Result {
        let root = ProjectId::new();
        let [mut concealed, mut lost, mut elsewhere] = ["/code/login", "/code/lost", "/other/x"]
            .map(|directory| project("Worktree", directory));
        for worktree in [&mut concealed, &mut lost, &mut elsewhere] {
            worktree.hidden = true;
            worktree.parent_id = Some(root);
        }
        elsewhere.parent_id = Some(ProjectId::new());
        let shown = project("Main", "/code/main");
        let worktree = |registered: Option<ProjectId>| GitWorktree {
            directory: ServerPath::from(Path::new("/code")),
            head: None,
            branch: None,
            primary: false,
            locked: false,
            bare: false,
            detached: false,
            prunable: false,
            registered,
        };
        let ids = |values: &[Value]| {
            values
                .iter()
                .map(|value| (value["project_id"].clone(), value["hidden"].clone()))
                .collect::<Vec<_>>()
        };
        let worktrees = vec![
            worktree(Some(shown.id)),
            worktree(Some(concealed.id)),
            worktree(None),
        ];
        let projects = [shown.clone(), concealed.clone(), lost.clone(), elsewhere];
        let (left_out, listed) = split_hidden(root, worktrees, &projects);
        assert_eq!(
            ids(&left_out),
            [
                (json!(concealed.id), json!(true)),
                (json!(lost.id), json!(true))
            ]
        );
        assert_eq!(left_out[1]["directory"], json!("/code/lost"));
        assert_eq!(
            ids(&listed),
            [(json!(shown.id), json!(false)), (Value::Null, json!(false))]
        );
        let mut errors = Vec::new();
        report_hidden(&mut errors, 0, "Hint")?;
        assert_eq!(errors, b"");
        report_hidden(&mut errors, left_out.len(), "Hint")?;
        let note = String::from_utf8(errors)?;
        assert!(note.starts_with("2 hidden worktrees "), "{note}");
        Ok(())
    }

    #[test]
    fn pull_request_worktrees_are_named_only_after_checkout() {
        let directory = ServerPath::from(Path::new("/tmp/w"));
        let checkout = WorktreeAction::CheckoutPullRequest {
            project: ProjectId::new(),
            directory: directory.clone(),
            number: 12,
        };
        assert_eq!(requested_name(&checkout, Some("review".into())), None);
        let create = WorktreeAction::Create {
            project: ProjectId::new(),
            directory,
            branch: "login".into(),
            base: None,
        };
        assert_eq!(
            requested_name(&create, Some("login".into())),
            Some("login".into())
        );
    }

    #[test]
    fn remote_project_reuse_does_not_follow_local_symlinks() -> Result {
        let directory = tempfile::tempdir()?;
        let target = canonicalize(directory.path())?;
        let alias = directory.path().join("alias");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&target, &alias)?;
        #[cfg(windows)]
        std::os::windows::fs::symlink_dir(&target, &alias)?;
        let projects = [
            project("Alias", alias.to_str().ok_or("alias path")?),
            project("Target", target.to_str().ok_or("target path")?),
        ];
        assert_eq!(
            existing(&projects, &target, Paths::Remote),
            Some(&projects[1])
        );
        assert_eq!(
            existing(&projects[..1], &target, Paths::Local),
            Some(&projects[0])
        );
        assert!(existing(&projects[..1], &target, Paths::Remote).is_none());
        let catalog = muxy_protocol::CatalogPage {
            server: muxy_protocol::ServerIdentity::new(),
            revision: 1,
            home_directory: ServerPath::from(&alias),
            projects: Vec::new(),
            next: None,
        };
        assert_eq!(
            new_project(&catalog, &target, Paths::Local)
                .directory
                .as_path(),
            alias
        );
        assert_eq!(
            new_project(&catalog, &target, Paths::Remote)
                .directory
                .as_path(),
            target
        );
        Ok(())
    }

    #[test]
    fn exact_names_win_over_ones_that_differ_in_case() -> Result {
        let upper = project("App", "/tmp/upper");
        let lower = project("app", "/tmp/lower");
        let projects = vec![upper.clone(), lower.clone()];
        for paths in [Paths::Local, Paths::Remote] {
            assert_eq!(select(projects.clone(), "app", paths)?, lower);
            assert_eq!(select(projects.clone(), "App", paths)?, upper);
            assert_eq!(
                select(projects.clone(), "APP", paths)
                    .map_err(|error| error.to_string())
                    .unwrap_err(),
                "ambiguous project: APP; use its ID"
            );
            assert_eq!(select(vec![upper.clone()], "app", paths)?, upper);
        }
        Ok(())
    }

    #[test]
    fn ids_win_and_duplicate_names_or_paths_are_rejected() -> Result {
        let project = project("Example", "/tmp");
        let second = ProjectDescriptor {
            id: ProjectId::new(),
            ..project.clone()
        };
        let projects = vec![project.clone(), second];
        for paths in [Paths::Local, Paths::Remote] {
            assert!(select(projects.clone(), "example", paths).is_err());
            assert!(select(projects.clone(), "/tmp", paths).is_err());
            assert_eq!(
                select(projects.clone(), &project.id.to_string(), paths)?,
                project
            );
        }
        Ok(())
    }
}
