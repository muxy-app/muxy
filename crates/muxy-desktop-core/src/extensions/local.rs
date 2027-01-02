use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::pin::Pin;
use std::sync::mpsc::{SyncSender, TrySendError, channel, sync_channel};

use muxy_app_core::extensions::{Grants, Registry, Scope, Secrets, Settings, Storage, Vault};
use serde_json::{Map, Value};

pub type Reply<T> = Pin<Box<dyn Future<Output = Result<T, String>> + Send>>;

pub struct State {
    revision: u64,
    pub registry: Registry,
    pub grants: Result<Grants, String>,
    pub storage: Storage,
    pub secrets: Keyring,
    pub settings: Settings,
    pub removing: BTreeSet<String>,
    cleanups: Vec<Reply<()>>,
}

impl std::fmt::Debug for State {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("State").finish_non_exhaustive()
    }
}

impl State {
    pub fn forget_secrets(&mut self, owner: &str) {
        let owner = owner.to_owned();
        let cleanup = self
            .secrets
            .submit(move |secrets| secrets.forget(Scope::Extension(&owner)));
        self.cleanups.push(cleanup);
    }

    pub fn take_cleanups(&mut self) -> impl Future<Output = Result<(), String>> + Send + use<> {
        let cleanups = std::mem::take(&mut self.cleanups);
        async move {
            let mut result = Ok(());
            for cleanup in cleanups {
                let outcome = cleanup.await;
                if result.is_ok() {
                    result = outcome;
                }
            }
            result
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            revision: self.revision,
            registry: self.registry.clone(),
            grants: self.grants.clone(),
            settings: self
                .registry
                .extensions
                .keys()
                .filter_map(|name| Some((name.clone(), self.settings.values(name).ok()?)))
                .collect(),
        }
    }
}

pub struct Snapshot {
    pub revision: u64,
    pub registry: Registry,
    pub grants: Result<Grants, String>,
    pub settings: BTreeMap<String, Map<String, Value>>,
}

impl std::fmt::Debug for Snapshot {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Snapshot").finish_non_exhaustive()
    }
}

type Job<S> = Box<dyn FnOnce(&mut S) + Send>;
type Sender<S> = Result<SyncSender<Job<S>>, String>;
type Forwarder<S> = std::sync::mpsc::Sender<Job<S>>;

fn worker<S: 'static>(name: &str, start: impl FnOnce() -> S + Send + 'static) -> Sender<S> {
    let (sender, jobs) = sync_channel::<Job<S>>(64);
    std::thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            let mut state = start();
            for job in jobs {
                job(&mut state);
            }
        })
        .map(|_| sender)
        .map_err(|error| error.to_string())
}

fn queue<S: 'static, T: Send + 'static>(
    sender: &Sender<S>,
    busy: &'static str,
    stopped: &'static str,
    job: impl FnOnce(&mut S) -> Result<T, String> + Send + 'static,
) -> Reply<T> {
    dispatch(stopped, job, |job| {
        sender
            .as_ref()
            .map_err(Clone::clone)?
            .try_send(job)
            .map_err(|error| match error {
                TrySendError::Full(_) => busy.to_owned(),
                TrySendError::Disconnected(_) => stopped.to_owned(),
            })
    })
}

fn dispatch<S: 'static, T: Send + 'static>(
    stopped: &'static str,
    job: impl FnOnce(&mut S) -> Result<T, String> + Send + 'static,
    send: impl FnOnce(Job<S>) -> Result<(), String>,
) -> Reply<T> {
    let (reply, result) = async_channel::bounded(1);
    let failed = reply.clone();
    if let Err(error) = send(Box::new(move |state| {
        let _ = reply.try_send(job(state));
    })) {
        let _ = failed.try_send(Err(error));
    }
    Box::pin(async move { result.recv().await.unwrap_or_else(|_| Err(stopped.into())) })
}

fn forwarder<S: 'static>(sender: &Sender<S>) -> Result<Forwarder<S>, String> {
    let worker = sender.clone()?;
    let (forward, jobs) = channel::<Job<S>>();
    std::thread::Builder::new()
        .name("extension-queue".into())
        .spawn(move || {
            for job in jobs {
                if worker.send(job).is_err() {
                    break;
                }
            }
        })
        .map(|_| forward)
        .map_err(|error| error.to_string())
}

#[derive(Clone)]
pub struct Keyring {
    sender: Sender<Secrets>,
}

impl std::fmt::Debug for Keyring {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Keyring").finish_non_exhaustive()
    }
}

impl Keyring {
    pub fn submit<T: Send + 'static>(
        &self,
        job: impl FnOnce(&Secrets) -> Result<T, String> + Send + 'static,
    ) -> Reply<T> {
        queue(
            &self.sender,
            "the keyring is busy; try again in a moment",
            "keyring worker stopped",
            move |secrets| job(secrets),
        )
    }
}

#[derive(Clone)]
pub struct Local {
    sender: Sender<State>,
    waiting: Result<Forwarder<State>, String>,
}

impl std::fmt::Debug for Local {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Local").finish_non_exhaustive()
    }
}

impl Local {
    pub fn new(profile: &Path) -> Self {
        Self::with_vault(profile, Box::new(super::vault::SystemVault))
    }

    pub fn with_vault(profile: &Path, vault: Box<dyn Vault>) -> Self {
        let profile = profile.to_owned();
        let keyring_profile = profile.clone();
        let secrets = Keyring {
            sender: worker("extension-secrets", move || {
                Secrets::new(&keyring_profile, vault)
            }),
        };
        let sender = worker("extension-storage", move || State {
            revision: 0,
            registry: Registry::load(&profile),
            grants: Grants::load(&profile),
            storage: Storage::new(&profile),
            secrets,
            settings: Settings::new(&profile),
            removing: BTreeSet::new(),
            cleanups: Vec::new(),
        });
        let waiting = forwarder(&sender);
        Self { sender, waiting }
    }

    pub fn submit<
        T: Send + 'static,
        F: FnOnce(&mut State) -> Result<T, String> + Send + 'static,
    >(
        &self,
        job: F,
    ) -> impl Future<Output = Result<T, String>> + use<T, F> {
        queue(
            &self.sender,
            "extensions are busy; try again in a moment",
            STOPPED,
            counted(job),
        )
    }

    pub fn submit_waiting<
        T: Send + 'static,
        F: FnOnce(&mut State) -> Result<T, String> + Send + 'static,
    >(
        &self,
        job: F,
    ) -> impl Future<Output = Result<T, String>> + use<T, F> {
        dispatch(STOPPED, counted(job), |job| {
            self.waiting
                .as_ref()
                .map_err(Clone::clone)?
                .send(job)
                .map_err(|_| STOPPED.to_owned())
        })
    }
}

const STOPPED: &str = "extension worker stopped";

fn counted<T>(
    job: impl FnOnce(&mut State) -> Result<T, String> + Send + 'static,
) -> impl FnOnce(&mut State) -> Result<T, String> + Send + 'static {
    move |state| {
        state.revision += 1;
        job(state)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::{Arc, Mutex, mpsc};
    use std::time::Duration;

    use muxy_app_core::extensions::{Vault, VaultError};
    use serde_json::json;

    use super::Local;

    type Entries = Arc<Mutex<BTreeMap<(String, String), Vec<u8>>>>;

    struct PromptingVault {
        entries: Entries,
        answer: Mutex<mpsc::Receiver<()>>,
    }

    impl Vault for PromptingVault {
        fn get(&self, service: &str, account: &str) -> Result<Option<Vec<u8>>, VaultError> {
            Ok(self
                .entries
                .lock()
                .unwrap()
                .get(&(service.into(), account.into()))
                .cloned())
        }

        fn set(&self, service: &str, account: &str, secret: &[u8]) -> Result<(), VaultError> {
            let _ = self.answer.lock().unwrap().recv();
            self.entries
                .lock()
                .unwrap()
                .insert((service.into(), account.into()), secret.to_vec());
            Ok(())
        }

        fn delete(&self, service: &str, account: &str) -> Result<(), VaultError> {
            self.entries
                .lock()
                .unwrap()
                .remove(&(service.into(), account.into()));
            Ok(())
        }
    }

    fn within<T: Send + 'static>(future: impl Future<Output = T> + Send + 'static) -> Option<T> {
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(futures_lite::future::block_on(future));
        });
        receiver.recv_timeout(Duration::from_secs(10)).ok()
    }

    #[test]
    fn muxy_changes_wait_for_a_full_storage_queue_instead_of_being_dropped() {
        let root = tempfile::tempdir().unwrap();
        let (_answer, prompt) = mpsc::channel();
        let local = Local::with_vault(
            root.path(),
            Box::new(PromptingVault {
                entries: Entries::default(),
                answer: Mutex::new(prompt),
            }),
        );
        let (started, parked) = mpsc::channel();
        let (release, held) = mpsc::channel::<()>();
        let _parking = local.submit(move |_| {
            let _ = started.send(());
            let _ = held.recv();
            Ok(())
        });
        parked.recv_timeout(Duration::from_secs(10)).unwrap();
        let _filling: Vec<_> = (0..64).map(|_| local.submit(|_| Ok(()))).collect();
        let order = Arc::new(Mutex::new(Vec::new()));
        let [first, second] = [1, 2].map(|number| {
            let order = order.clone();
            local.submit_waiting(move |_| {
                order.lock().unwrap().push(number);
                Ok(())
            })
        });
        let busy = within(local.submit(|_| Ok(())));
        assert_eq!(
            busy,
            Some(Err("extensions are busy; try again in a moment".to_owned()))
        );
        release.send(()).unwrap();
        assert_eq!(within(first), Some(Ok(())));
        assert_eq!(within(second), Some(Ok(())));
        assert_eq!(*order.lock().unwrap(), [1, 2]);
    }

    #[test]
    fn a_full_or_stopped_worker_says_so_in_words() {
        let (full, _jobs) = mpsc::sync_channel::<super::Job<()>>(0);
        let busy = super::queue(&Ok(full), "busy", "stopped", |()| Ok(()));
        assert_eq!(within(busy), Some(Err("busy".to_owned())));
        let (gone, jobs) = mpsc::sync_channel::<super::Job<()>>(1);
        drop(jobs);
        let stopped = super::queue(&Ok(gone), "busy", "stopped", |()| Ok(()));
        assert_eq!(within(stopped), Some(Err("stopped".to_owned())));
    }

    #[test]
    fn an_unanswered_keyring_prompt_does_not_hold_up_storage_and_uninstall_waits_for_queued_writes()
    {
        let root = tempfile::tempdir().unwrap();
        let entries = Entries::default();
        let (answer, prompt) = mpsc::channel();
        let local = Local::with_vault(
            root.path(),
            Box::new(PromptingVault {
                entries: entries.clone(),
                answer: Mutex::new(prompt),
            }),
        );

        let write = within(local.submit(|state| {
            Ok(state.secrets.submit(|secrets| {
                secrets.call(
                    "first",
                    "secrets.set",
                    &json!({"key":"token","value":"abc"}),
                )
            }))
        }))
        .expect("storage worker stuck")
        .unwrap();
        within(local.submit(|_| Ok(())))
            .expect("storage worker stuck behind the keyring")
            .unwrap();
        let cleanup = within(local.submit(|state| {
            state.forget_secrets("first");
            Ok(state.take_cleanups())
        }))
        .expect("storage worker stuck")
        .unwrap();

        answer.send(()).unwrap();
        within(write).unwrap().unwrap();
        within(cleanup).unwrap().unwrap();
        assert!(entries.lock().unwrap().is_empty());
    }
}
