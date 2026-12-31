use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex, PoisonError};

use muxy_app_core::extensions::{Extension, Vault, VaultError};
use muxy_ui::runtime::{Entity, TestAppContext, VisualTestContext};

use super::*;
use crate::model::tests::{launch, pump_until, stub_boot};

type Entries = BTreeMap<(String, String), Vec<u8>>;

enum Trouble {
    FailingDeletes,
    HeldDeletes(Receiver<Result<(), VaultError>>),
}

static ENTRIES: Mutex<Entries> = Mutex::new(BTreeMap::new());
static TROUBLE: Mutex<Vec<(String, Trouble)>> = Mutex::new(Vec::new());

pub(in crate::model::extensions) struct TestVault;

fn profile_of(service: &str) -> &str {
    service
        .rsplit_once("/extension/")
        .map_or(service, |(profile, _)| profile)
}

impl Vault for TestVault {
    fn get(&self, service: &str, account: &str) -> Result<Option<Vec<u8>>, VaultError> {
        Ok(ENTRIES
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&(service.into(), account.into()))
            .cloned())
    }

    fn set(&self, service: &str, account: &str, secret: &[u8]) -> Result<(), VaultError> {
        ENTRIES
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert((service.into(), account.into()), secret.to_vec());
        Ok(())
    }

    fn delete(&self, service: &str, account: &str) -> Result<(), VaultError> {
        let held = {
            let mut trouble = TROUBLE.lock().unwrap_or_else(PoisonError::into_inner);
            let index = trouble
                .iter()
                .position(|(profile, _)| profile == profile_of(service));
            match index.map(|index| &trouble[index].1) {
                Some(Trouble::FailingDeletes) => {
                    return Err(VaultError::Failed("the keyring is locked".into()));
                }
                Some(Trouble::HeldDeletes(_)) => match trouble.remove(index.unwrap()).1 {
                    Trouble::HeldDeletes(answer) => Some(answer),
                    Trouble::FailingDeletes => None,
                },
                None => None,
            }
        };
        if let Some(answer) = held {
            answer.recv().unwrap_or(Ok(()))?;
        }
        ENTRIES
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&(service.into(), account.into()));
        Ok(())
    }
}

fn keyring_name(profile: &Path) -> String {
    std::fs::canonicalize(profile)
        .unwrap()
        .to_string_lossy()
        .into_owned()
}

fn set_trouble(profile: &Path, trouble: Option<Trouble>) {
    let name = keyring_name(profile);
    let mut list = TROUBLE.lock().unwrap_or_else(PoisonError::into_inner);
    list.retain(|(profile, _)| *profile != name);
    if let Some(trouble) = trouble {
        list.push((name, trouble));
    }
}

fn stored(profile: &Path) -> usize {
    let name = keyring_name(profile);
    ENTRIES
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .keys()
        .filter(|(service, _)| profile_of(service) == name)
        .count()
}

type Outcome = Arc<Mutex<Option<Result<(), String>>>>;

fn start(
    model: &Entity<AppModel>,
    cx: &mut VisualTestContext,
    work: impl FnOnce(&mut AppModel, &mut Context<AppModel>) -> runtime::Task<Result<(), String>>,
) -> Outcome {
    let outcome = Outcome::default();
    let filled = outcome.clone();
    model.update(cx, |model, cx| {
        let task = work(model, cx);
        cx.spawn(async move |_, _| {
            *filled.lock().unwrap() = Some(task.await);
        })
        .detach();
    });
    outcome
}

fn finish(outcome: &Outcome, cx: &mut VisualTestContext) -> Result<(), String> {
    pump_until(cx, |_| outcome.lock().unwrap().is_some());
    outcome.lock().unwrap().take().unwrap()
}

fn save_secret(model: &Entity<AppModel>, cx: &mut VisualTestContext, owner: &'static str) {
    let saving = start(model, cx, |model, cx| {
        let queued = model.extensions.local.submit(move |state| {
            Ok(state.secrets.submit(move |secrets| {
                secrets.call(owner, "secrets.set", &json!({"key":"token","value":"old"}))
            }))
        });
        cx.spawn(async move |_, _| queued.await?.await.map(|_| ()))
    });
    finish(&saving, cx).unwrap();
}

fn open(cx: &mut TestAppContext) -> (Entity<AppModel>, &mut VisualTestContext, PathBuf) {
    let (boot, _requests) = stub_boot(AppState::bootstrap().expect("state"));
    let (model, cx) = launch(boot, cx);
    let profile = model.read_with(cx, |model, _| {
        model
            .extensions
            .registry
            .directory()
            .parent()
            .unwrap()
            .to_owned()
    });
    std::fs::create_dir_all(&profile).unwrap();
    (model, cx, profile)
}

fn folder(name: &str) -> tempfile::TempDir {
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(
        folder.path().join("package.json"),
        json!({"name": name, "version": "1.0.0", "muxy": {"permissions": ["secrets:read"]}})
            .to_string(),
    )
    .unwrap();
    folder
}

#[muxy_ui::test]
fn a_folder_whose_old_secrets_cannot_be_cleared_is_not_loaded_until_they_are(
    cx: &mut TestAppContext,
) {
    let (model, cx, profile) = open(cx);
    save_secret(&model, cx, "mine");
    let source = folder("mine");
    let path = source.path().to_owned();

    set_trouble(&profile, Some(Trouble::FailingDeletes));
    let loading = path.clone();
    let refused = start(&model, cx, move |model, cx| {
        model.load_unpacked_extension(loading, cx)
    });
    assert!(finish(&refused, cx).is_err());
    assert!(model.read_with(cx, |model, _| {
        !model.extensions.registry.extensions.contains_key("mine")
    }));
    assert_eq!(stored(&profile), 1);

    set_trouble(&profile, None);
    let loaded = start(&model, cx, move |model, cx| {
        model.load_unpacked_extension(path, cx)
    });
    finish(&loaded, cx).unwrap();
    assert!(model.read_with(cx, |model, _| {
        model.extensions.registry.extensions.contains_key("mine")
    }));
    assert_eq!(stored(&profile), 0);
}

#[muxy_ui::test]
fn an_extension_being_removed_cannot_be_turned_back_on(cx: &mut TestAppContext) {
    let (model, cx, profile) = open(cx);
    let source = folder("mine");
    let path = source.path().to_owned();
    let loaded = start(&model, cx, move |model, cx| {
        model.load_unpacked_extension(path, cx)
    });
    finish(&loaded, cx).unwrap();
    let enabled = start(&model, cx, |model, cx| {
        model.set_extension_enabled("mine", true, cx)
    });
    finish(&enabled, cx).unwrap();
    save_secret(&model, cx, "mine");

    let (answer, held) = channel();
    set_trouble(&profile, Some(Trouble::HeldDeletes(held)));
    let removing = start(&model, cx, |model, cx| model.remove_extension("mine", cx));
    pump_until(cx, |cx| {
        model.read_with(cx, |model, _| {
            model.extensions.registry.enabled("mine").is_none()
        })
    });
    let reenabled = start(&model, cx, |model, cx| {
        model.set_extension_enabled("mine", true, cx)
    });
    assert!(finish(&reenabled, cx).is_err());

    answer.send(Ok(())).unwrap();
    finish(&removing, cx).unwrap();
    assert!(model.read_with(cx, |model, _| {
        !model.extensions.registry.extensions.contains_key("mine")
    }));
    assert_eq!(stored(&profile), 0);
    set_trouble(&profile, None);
}

#[muxy_ui::test]
fn a_second_removal_is_refused_while_the_first_is_still_clearing_secrets(cx: &mut TestAppContext) {
    let (model, cx, profile) = open(cx);
    let source = folder("mine");
    let path = source.path().to_owned();
    let loaded = start(&model, cx, move |model, cx| {
        model.load_unpacked_extension(path, cx)
    });
    finish(&loaded, cx).unwrap();
    save_secret(&model, cx, "mine");

    let (answer, held) = channel();
    set_trouble(&profile, Some(Trouble::HeldDeletes(held)));
    let first = start(&model, cx, |model, cx| model.remove_extension("mine", cx));
    pump_until(cx, |cx| {
        model.read_with(cx, |model, _| {
            model.extensions.registry.enabled("mine").is_none()
        })
    });
    let second = start(&model, cx, |model, cx| model.remove_extension("mine", cx));
    assert!(finish(&second, cx).is_err());
    let reenabled = start(&model, cx, |model, cx| {
        model.set_extension_enabled("mine", true, cx)
    });
    assert!(finish(&reenabled, cx).is_err());

    answer
        .send(Err(VaultError::Failed("the keyring is locked".into())))
        .unwrap();
    assert!(finish(&first, cx).is_err());
    assert!(model.read_with(cx, |model, _| {
        model.extensions.registry.extensions.contains_key("mine")
    }));
    assert_eq!(stored(&profile), 1);

    let removed = start(&model, cx, |model, cx| model.remove_extension("mine", cx));
    finish(&removed, cx).unwrap();
    assert!(model.read_with(cx, |model, _| {
        !model.extensions.registry.extensions.contains_key("mine")
    }));
    assert_eq!(stored(&profile), 0);
}

fn settle(model: &Entity<AppModel>, cx: &mut VisualTestContext) {
    let settled = start(model, cx, |model, cx| {
        let done = model.extension_writes_done();
        cx.spawn(async move |_, _| {
            done.await;
            Ok(())
        })
    });
    finish(&settled, cx).unwrap();
}

fn send_secret(model: &Entity<AppModel>, cx: &mut VisualTestContext, owner: &str) {
    model.update_in(cx, |model, window, cx| {
        let (reply, _replies) = std::sync::mpsc::sync_channel(1);
        let call = Call {
            owner: owner.into(),
            epoch: model.extensions.epoch_for(owner),
            generation: 0,
            project: ProjectId::new(),
            verb: "secrets.set".into(),
            args: json!({"key":"token","value":"new"}),
            reply: Reply::Script(1, reply),
            approved: true,
        };
        model.dispatch_extension(call, window, cx);
    });
}

#[muxy_ui::test]
fn an_extension_being_removed_cannot_save_secrets_even_if_turned_back_on(cx: &mut TestAppContext) {
    let (model, cx, profile) = open(cx);
    let source = folder("mine");
    let path = source.path().to_owned();
    let loaded = start(&model, cx, move |model, cx| {
        model.load_unpacked_extension(path, cx)
    });
    finish(&loaded, cx).unwrap();
    save_secret(&model, cx, "mine");

    let (answer, held) = channel();
    set_trouble(&profile, Some(Trouble::HeldDeletes(held)));
    let removing = start(&model, cx, |model, cx| model.remove_extension("mine", cx));
    settle(&model, cx);
    let reenabled = start(&model, cx, |model, cx| {
        let queued = model
            .extensions
            .local
            .submit(|state| state.registry.set_enabled("mine", true));
        cx.spawn(async move |_, _| queued.await)
    });
    finish(&reenabled, cx).unwrap();
    send_secret(&model, cx, "mine");
    settle(&model, cx);

    answer.send(Ok(())).unwrap();
    finish(&removing, cx).unwrap();
    let settled = start(&model, cx, |model, cx| {
        let queued = model
            .extensions
            .local
            .submit(|state| Ok(state.secrets.submit(|_| Ok(()))));
        cx.spawn(async move |_, _| queued.await?.await)
    });
    finish(&settled, cx).unwrap();
    assert_eq!(stored(&profile), 0);
}

#[muxy_ui::test]
fn a_folder_cannot_be_loaded_again_while_its_removal_is_clearing_secrets(cx: &mut TestAppContext) {
    let (model, cx, profile) = open(cx);
    let source = folder("mine");
    let path = source.path().to_owned();
    let loading = path.clone();
    let loaded = start(&model, cx, move |model, cx| {
        model.load_unpacked_extension(loading, cx)
    });
    finish(&loaded, cx).unwrap();
    save_secret(&model, cx, "mine");
    let manifest = std::fs::read(path.join("package.json")).unwrap();
    std::fs::write(path.join("package.json"), "not json").unwrap();
    let reloaded = start(&model, cx, |model, cx| {
        model.refresh_installed_extensions_task(cx)
    });
    finish(&reloaded, cx).unwrap();
    assert!(model.read_with(cx, |model, _| {
        !model.extensions.registry.extensions.contains_key("mine")
    }));

    let (answer, held) = channel();
    set_trouble(&profile, Some(Trouble::HeldDeletes(held)));
    let removing = start(&model, cx, |model, cx| model.remove_extension("mine", cx));
    settle(&model, cx);
    std::fs::write(path.join("package.json"), manifest).unwrap();
    let again = start(&model, cx, move |model, cx| {
        model.load_unpacked_extension(path, cx)
    });
    assert!(finish(&again, cx).is_err());

    answer.send(Ok(())).unwrap();
    finish(&removing, cx).unwrap();
    assert!(model.read_with(cx, |model, _| {
        !model.extensions.registry.extensions.contains_key("mine")
    }));
    assert_eq!(stored(&profile), 0);
}

#[test]
fn an_update_finishing_during_removal_does_not_turn_the_extension_back_on() {
    let source = folder("mine");
    let extension = Extension::load(source.path()).unwrap();
    let mut removing = std::collections::BTreeSet::new();
    assert!(updates::restores(&removing, &extension, &extension, false));
    removing.insert("mine".to_owned());
    assert!(!updates::restores(&removing, &extension, &extension, false));
    assert!(!updates::restores(&removing, &extension, &extension, true));
}

#[muxy_ui::test]
fn a_load_waiting_on_old_secrets_is_refused_when_a_removal_starts_meanwhile(
    cx: &mut TestAppContext,
) {
    let (model, cx, profile) = open(cx);
    let recorded = folder("mine");
    let recorded_path = recorded.path().to_owned();
    let loaded = start(&model, cx, move |model, cx| {
        model.load_unpacked_extension(recorded_path, cx)
    });
    finish(&loaded, cx).unwrap();
    std::fs::write(recorded.path().join("package.json"), "not json").unwrap();
    let reloaded = start(&model, cx, |model, cx| {
        model.refresh_installed_extensions_task(cx)
    });
    finish(&reloaded, cx).unwrap();
    save_secret(&model, cx, "mine");

    let (answer, held) = channel();
    set_trouble(&profile, Some(Trouble::HeldDeletes(held)));
    let other = folder("mine");
    let other_path = other.path().to_owned();
    let loading = start(&model, cx, move |model, cx| {
        model.load_unpacked_extension(other_path, cx)
    });
    let (release, parked) = channel::<()>();
    let blocker = start(&model, cx, move |model, cx| {
        let queued = model.extensions.local.submit(move |state| {
            Ok(state.secrets.submit(move |_| {
                let _ = parked.recv();
                Ok(())
            }))
        });
        cx.spawn(async move |_, _| queued.await?.await)
    });
    let removing = start(&model, cx, |model, cx| model.remove_extension("mine", cx));

    answer.send(Ok(())).unwrap();
    assert!(finish(&loading, cx).is_err());
    release.send(()).unwrap();
    finish(&blocker, cx).unwrap();
    finish(&removing, cx).unwrap();
    assert!(model.read_with(cx, |model, _| {
        !model.extensions.registry.extensions.contains_key("mine")
            && !model.extensions.registry.is_unpacked("mine")
    }));
    assert_eq!(stored(&profile), 0);
}

#[muxy_ui::test]
fn a_fresh_install_does_not_clear_secrets_of_a_folder_loaded_under_its_name(
    cx: &mut TestAppContext,
) {
    let (model, cx, profile) = open(cx);
    let source = folder("mine");
    let path = source.path().to_owned();
    let loaded = start(&model, cx, move |model, cx| {
        model.load_unpacked_extension(path, cx)
    });
    finish(&loaded, cx).unwrap();
    save_secret(&model, cx, "mine");

    let installing = start(&model, cx, |model, cx| {
        let cleared = model.clear_secrets_for_fresh_install("mine");
        cx.spawn(async move |_, _| cleared.await)
    });
    assert!(finish(&installing, cx).is_err());
    assert_eq!(stored(&profile), 1);
}

#[muxy_ui::test]
fn a_fresh_install_does_not_clear_secrets_of_an_installed_package_muxy_cannot_read(
    cx: &mut TestAppContext,
) {
    let (model, cx, profile) = open(cx);
    let installed = model.read_with(cx, |model, _| {
        model.extensions.registry.directory().join("mine")
    });
    std::fs::create_dir_all(&installed).unwrap();
    std::fs::write(installed.join("package.json"), "{").unwrap();
    save_secret(&model, cx, "mine");

    let installing = start(&model, cx, |model, cx| {
        let cleared = model.clear_secrets_for_fresh_install("mine");
        cx.spawn(async move |_, _| cleared.await)
    });
    assert!(finish(&installing, cx).is_err());
    assert_eq!(stored(&profile), 1);
}

#[muxy_ui::test]
fn saving_before_exit_waits_for_changes_still_queued_behind_a_full_worker(cx: &mut TestAppContext) {
    let (model, cx, _profile) = open(cx);
    let (started, parked) = channel();
    let (release, held) = channel::<()>();
    let _parking = model.update(cx, |model, _| {
        model.extensions.local.submit(move |_| {
            let _ = started.send(());
            let _ = held.recv();
            Ok(())
        })
    });
    parked.recv().unwrap();
    let _filling: Vec<_> = model.update(cx, |model, _| {
        (0..64)
            .map(|_| model.extensions.local.submit(|_| Ok(())))
            .collect()
    });
    let changed = Arc::new(AtomicBool::new(false));
    let marking = changed.clone();
    let _change = start(&model, cx, move |model, cx| {
        model.change_extensions(
            move |_| {
                marking.store(true, Ordering::SeqCst);
                Ok(())
            },
            cx,
        )
    });
    let flushed = start(&model, cx, move |model, cx| {
        let done = model.extension_writes_done();
        cx.spawn(async move |_, _| {
            done.await;
            if changed.load(Ordering::SeqCst) {
                Ok(())
            } else {
                Err("the flush finished before the change".into())
            }
        })
    });
    release.send(()).unwrap();
    finish(&flushed, cx).unwrap();
}

#[muxy_ui::test]
fn a_fresh_install_is_not_recorded_over_a_folder_loaded_under_its_name(cx: &mut TestAppContext) {
    let (model, cx, _profile) = open(cx);
    let source = folder("mine");
    let path = source.path().to_owned();
    let loaded = start(&model, cx, move |model, cx| {
        model.load_unpacked_extension(path, cx)
    });
    finish(&loaded, cx).unwrap();
    let installed = model.read_with(cx, |model, _| {
        model.extensions.registry.directory().join("mine")
    });
    std::fs::create_dir_all(&installed).unwrap();

    let recording = start(&model, cx, |model, cx| {
        model.change_extensions(
            |state| {
                installs::record_fresh_install(
                    state,
                    "mine",
                    &muxy_app_core::extensions::Marketplace::official(),
                )
            },
            cx,
        )
    });
    assert!(finish(&recording, cx).is_err());
    assert!(!installed.exists());
    assert!(model.read_with(cx, |model, _| {
        model.extensions.registry.is_unpacked("mine")
            && model.extensions.registry.extensions.contains_key("mine")
    }));
}

#[cfg(unix)]
#[muxy_ui::test]
fn a_rejected_install_that_cannot_be_removed_does_not_replace_the_loaded_folder(
    cx: &mut TestAppContext,
) {
    use std::os::unix::fs::PermissionsExt;

    let (model, cx, _profile) = open(cx);
    let source = folder("mine");
    let path = source.path().to_owned();
    let loaded = start(&model, cx, move |model, cx| {
        model.load_unpacked_extension(path, cx)
    });
    finish(&loaded, cx).unwrap();
    let installed = model.read_with(cx, |model, _| {
        model.extensions.registry.directory().join("mine")
    });
    std::fs::create_dir_all(&installed).unwrap();
    std::fs::write(
        installed.join("package.json"),
        json!({"name": "mine", "version": "9.9.9", "muxy": {"permissions": ["secrets:read"]}})
            .to_string(),
    )
    .unwrap();
    std::fs::set_permissions(&installed, std::fs::Permissions::from_mode(0o555)).unwrap();

    let recording = start(&model, cx, |model, cx| {
        model.change_extensions(
            |state| {
                installs::record_fresh_install(
                    state,
                    "mine",
                    &muxy_app_core::extensions::Marketplace::official(),
                )
            },
            cx,
        )
    });
    let result = finish(&recording, cx);
    std::fs::set_permissions(&installed, std::fs::Permissions::from_mode(0o755)).unwrap();

    let error = result.unwrap_err();
    assert!(error.contains("could not be removed"), "{error}");
    assert!(installed.join("package.json").exists());
    model.read_with(cx, |model, _| {
        let registered = &model.extensions.registry.extensions["mine"];
        assert_eq!(registered.version, "1.0.0");
        assert_ne!(registered.directory, installed);
    });
}
