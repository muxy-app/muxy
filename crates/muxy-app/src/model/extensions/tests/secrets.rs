use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};

use muxy_app_core::extensions::{Vault, VaultError};
use muxy_ui::runtime::{Entity, TestAppContext, VisualTestContext};

use super::*;
use crate::model::tests::{launch, pump_until, stub_boot};

type Entries = BTreeMap<(String, String), Vec<u8>>;

enum Trouble {
    FailingDeletes,
    HeldDeletes(Receiver<()>),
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
            .unwrap()
            .get(&(service.into(), account.into()))
            .cloned())
    }

    fn set(&self, service: &str, account: &str, secret: &[u8]) -> Result<(), VaultError> {
        ENTRIES
            .lock()
            .unwrap()
            .insert((service.into(), account.into()), secret.to_vec());
        Ok(())
    }

    fn delete(&self, service: &str, account: &str) -> Result<(), VaultError> {
        let held = {
            let mut trouble = TROUBLE.lock().unwrap();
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
            let _ = answer.recv();
        }
        ENTRIES
            .lock()
            .unwrap()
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
    let mut list = TROUBLE.lock().unwrap();
    list.retain(|(profile, _)| *profile != name);
    if let Some(trouble) = trouble {
        list.push((name, trouble));
    }
}

fn stored(profile: &Path) -> usize {
    let name = keyring_name(profile);
    ENTRIES
        .lock()
        .unwrap()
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

    answer.send(()).unwrap();
    finish(&removing, cx).unwrap();
    assert!(model.read_with(cx, |model, _| {
        !model.extensions.registry.extensions.contains_key("mine")
    }));
    assert_eq!(stored(&profile), 0);
    set_trouble(&profile, None);
}
