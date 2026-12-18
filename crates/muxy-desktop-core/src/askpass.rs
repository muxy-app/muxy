use std::collections::HashMap;
use std::io::{self, Read, Write};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use muxy_app_core::{ServerId, settings::ServerEntry};
use muxy_protocol::transport::{LocalListener, LocalStream};

pub const SOCKET: &str = "MUXY_ASKPASS_SOCKET";
const TOKEN: &str = "MUXY_ASKPASS_TOKEN";

#[derive(Default)]
struct Answer {
    destination: Option<String>,
    password: Option<String>,
    login: Option<String>,
    host_key: Option<HostKeyAnswer>,
}

#[derive(Default)]
struct HostKeyAnswer {
    approved: Option<String>,
    offered: Option<String>,
}

pub struct Answers(Arc<Mutex<HashMap<String, Answer>>>);

pub struct Passwords {
    socket: PathBuf,
    listening: bool,
    tokens: HashMap<ServerId, String>,
    answers: Arc<Mutex<HashMap<String, Answer>>>,
}

impl std::fmt::Debug for Answers {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Answers").finish_non_exhaustive()
    }
}

impl std::fmt::Debug for Passwords {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Passwords").finish_non_exhaustive()
    }
}

impl Passwords {
    pub fn new(socket: PathBuf) -> Self {
        Self {
            socket,
            listening: false,
            tokens: HashMap::new(),
            answers: Arc::default(),
        }
    }

    #[cfg(all(feature = "test-support", unix))]
    pub fn set_socket(&mut self, socket: PathBuf) {
        assert!(!self.listening, "the socket already listens");
        self.socket = socket;
    }

    fn answers(&self) -> MutexGuard<'_, HashMap<String, Answer>> {
        self.answers.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn token(&mut self, server: ServerId) -> String {
        self.tokens
            .entry(server)
            .or_insert_with(|| ServerId::new().to_string())
            .clone()
    }

    pub fn askpass(&mut self, server: ServerId, login: String) -> io::Result<muxy_client::Askpass> {
        let token = self.token(server);
        self.answers().entry(token.clone()).or_default().login = Some(login);
        self.program(token)
    }

    fn program(&self, token: String) -> io::Result<muxy_client::Askpass> {
        Ok(muxy_client::Askpass {
            program: std::env::current_exe()?,
            environment: vec![
                (SOCKET.into(), self.socket.clone().into_os_string()),
                (TOKEN.into(), token.into()),
            ],
        })
    }

    pub fn has(&self, server: ServerId) -> bool {
        self.tokens.get(&server).is_some_and(|token| {
            self.answers()
                .get(token)
                .is_some_and(|answer| answer.password.is_some())
        })
    }

    pub fn password(&self, entry: &ServerEntry) -> Option<String> {
        let token = self.tokens.get(&entry.id)?;
        let answers = self.answers();
        let answer = answers.get(token)?;
        if answer.destination.as_deref() != Some(&entry.ssh) {
            return None;
        }
        answer.password.clone()
    }

    pub fn retain_for(&mut self, entry: &ServerEntry) {
        let Some(token) = self.tokens.get(&entry.id) else {
            return;
        };
        let changed = self
            .answers()
            .get(token)
            .and_then(|answer| answer.destination.as_ref())
            .is_some_and(|destination| destination != &entry.ssh);
        if !entry.password_login || changed {
            self.revoke(entry.id);
        }
    }

    pub fn for_test(
        &mut self,
        password: Option<String>,
        login: Option<String>,
        approved: Option<String>,
    ) -> io::Result<(String, muxy_client::Askpass)> {
        self.listen()?;
        let token = ServerId::new().to_string();
        let askpass = self.program(token.clone())?;
        self.answers().insert(
            token.clone(),
            Answer {
                destination: None,
                password,
                login,
                host_key: Some(HostKeyAnswer {
                    approved,
                    offered: None,
                }),
            },
        );
        Ok((token, askpass))
    }

    pub fn finish_test(answers: &Answers, token: &str) -> Option<String> {
        answers
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(token)?
            .host_key?
            .offered
    }

    pub fn set(&mut self, entry: &ServerEntry, password: String) {
        self.retain_for(entry);
        let token = self.token(entry.id);
        let mut answers = self.answers();
        let answer = answers.entry(token).or_default();
        answer.destination = Some(entry.ssh.clone());
        answer.password = Some(password);
    }

    pub fn forget(&mut self, server: ServerId) {
        if let Some(token) = self.tokens.get(&server)
            && let Some(answer) = self.answers().get_mut(token)
        {
            answer.password = None;
        }
    }

    pub fn shared(&self) -> Answers {
        Answers(Arc::clone(&self.answers))
    }

    pub fn revoke(&mut self, server: ServerId) {
        if let Some(token) = self.tokens.remove(&server) {
            self.answers().remove(&token);
        }
    }

    pub fn listen(&mut self) -> io::Result<()> {
        if self.listening {
            return Ok(());
        }
        let _ = std::fs::remove_file(&self.socket);
        let listener = LocalListener::bind(&self.socket)?;
        #[cfg(unix)]
        std::fs::set_permissions(&self.socket, std::fs::Permissions::from_mode(0o600))?;
        let answers = Arc::clone(&self.answers);
        std::thread::Builder::new()
            .name("muxy-askpass".into())
            .spawn(move || {
                for stream in listener.incoming().flatten() {
                    let _ = respond(stream, &answers);
                }
            })?;
        self.listening = true;
        Ok(())
    }
}

impl Drop for Passwords {
    fn drop(&mut self) {
        if self.listening {
            let _ = std::fs::remove_file(&self.socket);
        }
    }
}

fn respond(mut stream: LocalStream, answers: &Mutex<HashMap<String, Answer>>) -> io::Result<()> {
    let mut request = Vec::new();
    Read::by_ref(&mut stream)
        .take(16 * 1024)
        .read_to_end(&mut request)?;
    let request = String::from_utf8_lossy(&request);
    let (token, prompt) = request.split_once('\n').unwrap_or((&request, ""));
    let answer = answers
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get_mut(token)
        .and_then(|answer| answer_for(answer, prompt))
        .unwrap_or_default();
    stream.write_all(answer.as_bytes())
}

fn answer_for(answer: &mut Answer, prompt: &str) -> Option<String> {
    if let Some(host_key) = &mut answer.host_key
        && host_key_prompt(prompt)
    {
        if host_key.approved.as_deref() == Some(prompt) {
            host_key.approved = None;
            return Some("yes".into());
        }
        host_key.offered = Some(prompt.into());
        return None;
    }
    let wanted = prompt.starts_with("Enter passphrase for key '")
        || answer
            .login
            .as_deref()
            .is_some_and(|login| asks_password_of(prompt, login));
    answer.password.clone().filter(|_| wanted)
}

fn host_key_prompt(prompt: &str) -> bool {
    prompt.starts_with("The authenticity of host '")
        && prompt.lines().any(|line| {
            line.split_once(" key fingerprint is")
                .is_some_and(|(_, fingerprint)| {
                    fingerprint
                        .trim_start_matches(':')
                        .trim()
                        .starts_with("SHA256:")
                })
        })
        && prompt
            .trim_end()
            .ends_with("Are you sure you want to continue connecting (yes/no/[fingerprint])?")
}

fn asks_password_of(prompt: &str, login: &str) -> bool {
    if prompt.strip_prefix(login).map(str::trim_end) == Some("'s password:") {
        return true;
    }
    prompt
        .strip_prefix('(')
        .and_then(|rest| rest.strip_prefix(login))
        .and_then(|rest| rest.strip_prefix(") "))
        .is_some_and(|words| words.to_lowercase().contains("password"))
}

pub fn run(socket: &std::ffi::OsStr, prompt: &str) -> ExitCode {
    let token = std::env::var(TOKEN).unwrap_or_default();
    let answer = LocalStream::connect(socket).and_then(|mut stream| {
        stream.write_all(format!("{token}\n{prompt}").as_bytes())?;
        stream.shutdown(std::net::Shutdown::Write)?;
        let mut answer = String::new();
        stream.read_to_string(&mut answer)?;
        Ok(answer)
    });
    match answer {
        Ok(answer) if !answer.is_empty() && writeln!(io::stdout(), "{answer}").is_ok() => {
            ExitCode::SUCCESS
        }
        _ => ExitCode::FAILURE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOST_PROMPT: &str = "The authenticity of host 'box (192.0.2.1)' can't be established.\nED25519 key fingerprint is SHA256:original.\nAre you sure you want to continue connecting (yes/no/[fingerprint])? ";

    #[test]
    fn only_complete_new_host_prompts_are_offered() {
        assert!(host_key_prompt(HOST_PROMPT));
        assert!(host_key_prompt(
            &HOST_PROMPT.replace("fingerprint is ", "fingerprint is: ")
        ));
        for prompt in [
            "Are you sure you want to continue connecting (yes/no)? ",
            "WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED!",
            "(dev@box) Enter your password: ",
            "The authenticity of host 'box' can't be established.",
        ] {
            assert!(!host_key_prompt(prompt));
        }
    }

    #[test]
    fn only_prompts_for_the_destinations_own_login_get_its_password() {
        let mut answer = Answer {
            password: Some("hunter2".into()),
            login: Some("dev@box".into()),
            ..Answer::default()
        };
        for prompt in [
            "dev@box's password: ",
            "(dev@box) Password: ",
            "Enter passphrase for key '/Users/dev/.ssh/id_ed25519': ",
        ] {
            assert_eq!(answer_for(&mut answer, prompt).as_deref(), Some("hunter2"));
        }
        for prompt in [
            "dev@box-jump's password: ",
            "otherdev@box's password: ",
            "Dev@box's password: ",
            "(dev@box-jump) Password: ",
            "(otherdev@box) Password: ",
            "(jump@gateway) dev@box's password: ",
            "(jump@gateway) Enter passphrase for key 'id': ",
            "(dev@box) Verification code: ",
            "Enter dev@box's new password: ",
        ] {
            assert_eq!(answer_for(&mut answer, prompt), None, "{prompt}");
        }
    }
}
