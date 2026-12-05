//! Which tools the player allowed to use the tool API, and those that ask to be.
//!
//! A tool says who it is (`tool.register`). NosVibeBOT finds out by itself which program
//! asks, and the player decides, once, in NosVibeBOT's own window. The tool is then given a
//! token, which lets it in the next time without asking: for as long as it is the same
//! program and wants no more than it was allowed. Of the token only a hash is kept
//! (`tools.json` in the data folder).
//!
//! This keeps one program from using another one's permission, and the player in the
//! know. It is not a wall against a program that runs as the player already: that one
//! could read the token another tool keeps. The API itself offers nothing but the game.

use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use nosvibebot_clients::peer::{self, Peer};
use nosvibebot_tool_api::{ApiError, Permission, Register, Registered, code};
// Lock order: the book (`ToolBook::known`) before the connections of the hub, never the other way.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::sync::oneshot;

use super::hub::{Granted, Page};
use crate::{
    runtime::Runtime,
    views::{ToolRequest, ToolView, Update},
};

/// How long the player has to answer a tool that asks.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(120);
/// How many tools may wait for an answer at once.
const MAX_ASKING: usize = 8;
/// How many of the tools that wait for an answer may be one program: a program cannot
/// fill the queue by itself.
const ASKING_PER_PROGRAM: usize = 2;
/// How long a program the player said no to is refused without asking again, whatever
/// id it asks as: a tool that asks until the answer is yes gets nowhere, and does not
/// keep the window.
const REFUSED_FOR: Duration = Duration::from_secs(60);
const FILE: &str = "tools.json";

/// A tool the player allowed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Known {
    id: String,
    name: String,
    /// The program it was when the player allowed it.
    path: String,
    /// The SHA-256 of that program's file: another file there is another program.
    program: String,
    /// The SHA-256 of its token.
    token: String,
    permissions: Vec<Permission>,
}

#[derive(Default, Serialize, Deserialize)]
struct Kept {
    #[serde(default)]
    tools: Vec<Known>,
}

/// The player's answer: whether the tool is allowed, and how many tools the player had
/// removed by then (`ToolBook::forgotten`).
type Answer = (bool, u64);

/// A tool that waits for the player's answer, or that was answered and is not through yet.
struct Asking {
    connection: u64,
    request: ToolRequest,
    /// None once the player answered: the question is no longer shown, but its tool id is
    /// held until what the answer led to is kept, so that nobody asks as it meanwhile.
    answer: Option<oneshot::Sender<Answer>>,
}

pub struct ToolBook {
    file: PathBuf,
    known: Mutex<Vec<Known>>,
    asking: Mutex<HashMap<u64, Asking>>,
    /// The tools the player said no to, by program and id, and when.
    refused: Mutex<HashMap<String, Instant>>,
    /// The connections that register right now: one registration each, at a time.
    registering: Mutex<HashSet<u64>>,
    /// How many times the player removed a tool: an approval given before the latest
    /// removal is not kept after it.
    forgotten: AtomicU64,
    requests: AtomicU64,
    /// How many subscriptions show the player what tools ask.
    answering: AtomicUsize,
    /// Held while the tools are announced, so that what is told last is how things are.
    announcing: Mutex<()>,
}

impl ToolBook {
    /// The tools allowed so far, as a data folder keeps them. A file that cannot be read
    /// allows nobody: every tool asks again.
    pub fn open(data: &Path) -> Self {
        let file = data.join(FILE);
        let kept: Kept = match fs::read(&file) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
                tracing::warn!("{} cannot be read, so every tool asks again: {e}", file.display());
                Kept::default()
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Kept::default(),
            Err(e) => {
                tracing::warn!("{} cannot be read, so every tool asks again: {e}", file.display());
                Kept::default()
            }
        };
        Self {
            file,
            known: Mutex::new(kept.tools),
            asking: Mutex::default(),
            refused: Mutex::default(),
            registering: Mutex::default(),
            forgotten: AtomicU64::new(0),
            requests: AtomicU64::new(0),
            answering: AtomicUsize::new(0),
            announcing: Mutex::default(),
        }
    }

    /// Forgets whom the player said no to, as time does.
    #[cfg(test)]
    pub(crate) fn forgive(&self) {
        self.refused.lock().unwrap().clear();
    }

    fn save(&self, known: &[Known]) -> Result<()> {
        // Written whole or not at all: a file half written would allow nobody.
        let draft = self.file.with_extension("json.tmp");
        fs::write(&draft, serde_json::to_vec_pretty(&Kept { tools: known.to_vec() })?)
            .with_context(|| format!("cannot write {}", draft.display()))?;
        fs::rename(&draft, &self.file).with_context(|| format!("cannot write {}", self.file.display()))
    }
}

/// Somebody who shows the player what tools ask, for as long as it is kept.
pub(crate) struct Answering(Arc<Runtime>);

impl Drop for Answering {
    fn drop(&mut self) {
        self.0.tool_book.answering.fetch_sub(1, Ordering::SeqCst);
    }
}

/// A registration under way on a connection: over when it is dropped, however it ends.
struct Registering<'a> {
    book: &'a ToolBook,
    connection: u64,
}

impl Drop for Registering<'_> {
    fn drop(&mut self) {
        self.book.registering.lock().unwrap().remove(&self.connection);
    }
}

/// A tool's wait for the player's answer, and for what follows it to be kept: over when
/// it is dropped, however it ends.
struct Waiting<'a> {
    runtime: &'a Runtime,
    request: u64,
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        if self.runtime.tool_book.asking.lock().unwrap().remove(&self.request).is_some() {
            self.runtime.announce_tools();
        }
    }
}

impl Runtime {
    /// Says that the player is shown what tools ask, until what is answered is dropped.
    pub(crate) fn answer_tools(self: &Arc<Self>) -> Answering {
        self.tool_book.answering.fetch_add(1, Ordering::SeqCst);
        Answering(self.clone())
    }

    /// The tools the player allowed, and those that ask to be.
    pub(crate) fn tools_update(&self) -> Update {
        let connected = self.tools.registered();
        let known = self.tool_book.known.lock().unwrap();
        let tools = known.iter().map(|tool| ToolView {
            id: tool.id.clone(),
            name: tool.name.clone(),
            path: tool.path.clone(),
            permissions: names(&tool.permissions),
            connected: connected.contains(&tool.id),
            page: self.tools.page(&tool.id).map(|(connection, _)| connection),
        });
        let asking = self.tool_book.asking.lock().unwrap();
        let mut requests: Vec<ToolRequest> =
            asking.values().filter(|asking| asking.answer.is_some()).map(|asking| asking.request.clone()).collect();
        drop(asking);
        requests.sort_by_key(|request| request.request);
        Update::Tools { tools: tools.collect(), requests }
    }

    pub(crate) fn announce_tools(&self) {
        // Read and told as one: of two announcements, the later one says what is later.
        let _in_order = self.tool_book.announcing.lock().unwrap();
        self.announce(None, self.tools_update());
    }

    /// The player's answer to a tool that asks. Fails if it no longer does.
    pub fn answer_tool(&self, request: u64, allow: bool) -> Result<()> {
        {
            let mut asking = self.tool_book.asking.lock().unwrap();
            let asked = asking.get_mut(&request).context("that tool no longer asks")?;
            let answer = asked.answer.take().context("that tool was answered already")?;
            if !allow {
                // Before anybody can ask as it again.
                let mut refused = self.tool_book.refused.lock().unwrap();
                refused.retain(|_, when| when.elapsed() < REFUSED_FOR);
                refused.insert(asked.request.path.clone(), Instant::now());
            }
            // The tool may be gone by now, and then nobody waits for the answer.
            let _ = answer.send((allow, self.tool_book.forgotten.load(Ordering::SeqCst)));
        }
        self.announce_tools();
        Ok(())
    }

    /// Takes back what the player allowed a tool: its token is worth nothing any more,
    /// and what it does right now ends.
    pub fn forget_tool(&self, id: &str) -> Result<()> {
        let kept = {
            let mut known = self.tool_book.known.lock().unwrap();
            anyhow::ensure!(known.iter().any(|tool| tool.id == id), "there is no tool `{id}`");
            // Under the lock of the book, as a grant is given: none is given after this,
            // not even by an approval the player gave before.
            self.tool_book.forgotten.fetch_add(1, Ordering::SeqCst);
            self.tools.revoke(id);
            let rest: Vec<Known> = known.iter().filter(|tool| tool.id != id).cloned().collect();
            let kept = self.tool_book.save(&rest);
            match &kept {
                Ok(()) => *known = rest,
                // Still on disk, so still listed, for the player to remove again. Its token
                // lets nobody in meanwhile: whoever comes with it is asked about.
                Err(_) => known.iter_mut().filter(|tool| tool.id == id).for_each(|tool| tool.token.clear()),
            }
            kept
        };
        self.announce_tools();
        tracing::info!("tool {id}: no longer allowed");
        kept.context("its connections are closed, but it could not be removed from the list for the next time: try again")
    }

    /// What a tool the player allowed calls itself.
    pub fn tool_name(&self, id: &str) -> Option<String> {
        self.tool_book.known.lock().unwrap().iter().find(|tool| tool.id == id).map(|tool| tool.name.clone())
    }

    /// Where the page of a tool is, for the window to show it, and the connection it is
    /// of: asked anew every time, and only if the process that registered it still serves it.
    pub fn tool_page(&self, id: &str) -> Result<(String, u64)> {
        let (connection, page) =
            self.tools.page(id).with_context(|| format!("`{id}` shows no page right now: it is not connected, or did not register one"))?;
        let listener = peer::listener(page.port).context("cannot tell who listens on the port of its page")?;
        anyhow::ensure!(listener == peer::Listener::One(page.pid), "the page of `{id}` is not served by the tool alone any more");
        Ok((page.url, connection))
    }

    /// A connection ended: its tool no longer asks, and is no longer connected.
    pub(crate) fn tool_gone(&self, connection: u64) {
        {
            // Under the lock `ask_player` checks the connection under: what it adds after
            // this saw that the connection is gone.
            let mut asking = self.tool_book.asking.lock().unwrap();
            self.tools.disconnect(connection);
            // Dropping what they wait on tells them that nobody answers.
            asking.retain(|_, asking| asking.connection != connection);
        }
        self.announce_tools();
    }

    /// The SHA-256 of a program's file, read each time: a file that was replaced is
    /// another program, however alike its size and dates.
    async fn program_hash(&self, file: &Path) -> Option<String> {
        let owned = file.to_owned();
        tokio::task::spawn_blocking(move || hash_file(&owned)).await.ok()?.ok()
    }

    /// Lets a tool in (`tool.register`): with its token if that still stands for what it
    /// is and wants, with the player's word otherwise.
    pub(crate) async fn register_tool(&self, connection: u64, peer: &Peer, register: Register) -> Result<Registered, ApiError> {
        // Reserved first, then looked at: a registration that ends meanwhile has granted
        // what it grants before it lets the connection go.
        if !self.tool_book.registering.lock().unwrap().insert(connection) {
            return Err(ApiError::invalid("this connection registers right now"));
        }
        let _registering = Registering { book: &self.tool_book, connection };
        if self.tools.granted(connection).is_some() {
            return Err(ApiError::invalid("this connection is registered already"));
        }
        let Register { id, name, version, mut permissions, token, ui } = register;
        check(&id, &name, &version)?;
        permissions.sort_unstable();
        permissions.dedup();
        let page = match ui {
            Some(ui) if !permissions.contains(&Permission::UiEmbed) => {
                return Err(ApiError::invalid(format!("`ui` takes the permission `ui.embed`, which {ui:?} was sent without")));
            }
            Some(ui) => Some(page_of(&ui, peer)?),
            None => None,
        };

        let path = peer.path.display().to_string();
        let program =
            self.program_hash(&peer.path).await.ok_or_else(|| ApiError::new(code::FAILED, format!("NosVibeBOT cannot read {path}")))?;

        let again = {
            let book = self.tool_book.known.lock().unwrap();
            match book.iter().find(|tool| tool.id == id) {
                None => None,
                Some(known) if known.path != path || known.program != program => Some("It is not the program that was allowed.".to_owned()),
                Some(known) if !token.as_deref().is_some_and(|token| same(&hash(token), &known.token)) => {
                    Some("It does not have the token it was given.".to_owned())
                }
                Some(known) if permissions.iter().any(|wanted| !known.permissions.contains(wanted)) => {
                    Some("It asks for more than it was allowed.".to_owned())
                }
                // The token stands: it is let in with what it asks for, which may be less than it could have.
                Some(_) => {
                    if !self.tools.grant(connection, Granted { tool: id.clone(), permissions: permissions.clone(), page }) {
                        return Err(ApiError::new(code::DENIED, "this connection cannot be let in any more"));
                    }
                    drop(book);
                    self.announce_tools();
                    return Ok(Registered { permissions, token: None });
                }
            }
        };

        let request = ToolRequest {
            request: 0,
            id: id.clone(),
            name: name.clone(),
            version,
            path: path.clone(),
            pid: peer.pid,
            permissions: names(&permissions),
            again,
        };
        // Held until what the answer led to is kept: nobody asks as this tool meanwhile.
        let (allowed, forgotten, _waiting) = self.ask_player(connection, request).await?;
        if !allowed {
            return Err(ApiError::new(code::DENIED, "the player did not allow this tool"));
        }

        let token = new_token().map_err(|e| ApiError::new(code::INTERNAL, format!("no token could be made: {e:#}")))?;
        let allowed = Known { id: id.clone(), name, path, program, token: hash(&token), permissions: permissions.clone() };
        {
            let mut known = self.tool_book.known.lock().unwrap();
            if !self.tools.is_connected(connection) {
                return Err(ApiError::new(code::DENIED, "the tool left before it was allowed"));
            }
            if self.tool_book.forgotten.load(Ordering::SeqCst) != forgotten {
                return Err(ApiError::new(code::DENIED, "the player removed a tool after allowing this one: ask again"));
            }
            let mut kept: Vec<Known> = known.iter().filter(|tool| tool.id != id).cloned().collect();
            kept.push(allowed);
            kept.sort_by(|a, b| a.id.cmp(&b.id));
            // What is not kept would not be known the next time: it is not taken as allowed now either.
            self.tool_book
                .save(&kept)
                .map_err(|e| ApiError::new(code::FAILED, format!("what the player allowed could not be kept: {e:#}")))?;
            *known = kept;
            // Whoever was let in as this tool before was let in with what no longer stands.
            self.tools.revoke(&id);
            if !self.tools.grant(connection, Granted { tool: id.clone(), permissions: permissions.clone(), page }) {
                return Err(ApiError::new(code::DENIED, "the tool left before it was allowed"));
            }
        }
        tracing::info!("tool {id}: allowed {}", names(&permissions).join(", "));
        self.announce_tools();
        Ok(Registered { permissions, token: Some(token) })
    }

    /// Asks the player whether a tool is allowed, and waits for the answer: whether it is,
    /// and the wait, which holds the tool's id until it is dropped.
    async fn ask_player(&self, connection: u64, mut request: ToolRequest) -> Result<(bool, u64, Waiting<'_>), ApiError> {
        let book = &self.tool_book;
        let (answer, answered) = oneshot::channel();
        let waiting = {
            let mut asking = book.asking.lock().unwrap();
            if book.answering.load(Ordering::SeqCst) == 0 {
                let why = "NosVibeBOT cannot ask the player: its window is not open. Open it, and register again";
                return Err(ApiError::new(code::DENIED, why));
            }
            // Checked under the lock `tool_gone` takes to drop what a connection asks:
            // a connection that is gone by now does not leave a question behind.
            if !self.tools.is_connected(connection) {
                return Err(ApiError::new(code::DENIED, "the tool left before it was asked about"));
            }
            if book.refused.lock().unwrap().get(&request.path).is_some_and(|when| when.elapsed() < REFUSED_FOR) {
                return Err(ApiError::new(code::DENIED, "the player did not allow this program a moment ago: ask again in a minute"));
            }
            if asking.values().any(|asking| asking.request.id == request.id) {
                return Err(ApiError::new(code::DENIED, "a tool of this id waits for the player's answer already"));
            }
            if asking.values().filter(|asking| asking.request.path == request.path).count() >= ASKING_PER_PROGRAM {
                return Err(ApiError::new(code::DENIED, "this program waits for the player's answer already"));
            }
            if asking.len() >= MAX_ASKING {
                return Err(ApiError::new(code::DENIED, "too many tools are waiting for the player's answer"));
            }
            request.request = book.requests.fetch_add(1, Ordering::Relaxed) + 1;
            let waiting = Waiting { runtime: self, request: request.request };
            asking.insert(request.request, Asking { connection, request, answer: Some(answer) });
            waiting
        };
        self.announce_tools();
        match tokio::time::timeout(ANSWER_TIMEOUT, answered).await {
            Ok(Ok((allowed, forgotten))) => Ok((allowed, forgotten, waiting)),
            // The connection ended meanwhile: nobody reads this.
            Ok(Err(_)) => Err(ApiError::new(code::DENIED, "the tool no longer asks")),
            Err(_) => Err(ApiError::new(code::DENIED, "the player did not answer in time")),
        }
    }
}

/// The page a tool says it shows (`ui` of `tool.register`), if it may be shown: on
/// `http://127.0.0.1`, at a port the very process that registers listens on. Never a
/// `localhost` name, which is what the window's own pages are served from, and never a
/// port of another program: a tool shows its own page or none.
fn page_of(ui: &str, peer: &Peer) -> Result<Page, ApiError> {
    let invalid = |why: &str| ApiError::invalid(format!("`ui` {why} (docs/EMBEDDING.md)"));
    if ui.len() > 2048 {
        return Err(invalid("is longer than 2048 characters"));
    }
    let url = url::Url::parse(ui).map_err(|_| invalid("is not a URL"))?;
    let local = url.scheme() == "http" && url.host() == Some(url::Host::Ipv4(std::net::Ipv4Addr::LOCALHOST));
    if !local || !url.username().is_empty() || url.password().is_some() {
        return Err(invalid("must be a page at http://127.0.0.1:<port>/"));
    }
    // `:80` is the default of http, which the URL no longer names once read.
    let port = url.port_or_known_default().ok_or_else(|| invalid("must name its port"))?;
    // Asked of Windows: the port could be any program's.
    let listener =
        peer::listener(port).map_err(|e| ApiError::new(code::FAILED, format!("NosVibeBOT cannot tell who listens on {port}: {e:#}")))?;
    match listener {
        peer::Listener::One(pid) if pid == peer.pid => {}
        peer::Listener::Several(pids) => {
            return Err(invalid(&format!("must be served by the process that registers alone, but {pids:?} listen on port {port}")));
        }
        _ => {
            return Err(invalid(&format!(
                "must be served by the process that registers ({}), which does not listen on 127.0.0.1:{port}",
                peer.pid
            )));
        }
    }
    static REGISTERED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let registered = REGISTERED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    Ok(Page { url: url.to_string(), port, pid: peer.pid, registered })
}

/// Fails unless a tool says about itself what a tool can say.
fn check(id: &str, name: &str, version: &str) -> Result<(), ApiError> {
    let letters = id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    if id.is_empty() || id.len() > 64 || !letters || !id.as_bytes()[0].is_ascii_lowercase() {
        return Err(ApiError::invalid("`id` is small letters, digits and dashes, starting with a letter, 64 at most"));
    }
    // What the player is shown: a line of text and no more.
    let shown = |text: &str, most: usize| text.chars().count() <= most && !text.chars().any(|c| c.is_control() || reorders(c));
    if name.trim().is_empty() || !shown(name, 64) {
        return Err(ApiError::invalid("`name` is a line of text, 64 characters at most"));
    }
    if !shown(version, 32) {
        return Err(ApiError::invalid("`version` is a line of text, 32 characters at most"));
    }
    Ok(())
}

/// Characters that break a line, or change the order in which what follows is shown.
fn reorders(c: char) -> bool {
    matches!(c, '\u{2028}' | '\u{2029}' | '\u{200E}' | '\u{200F}' | '\u{061C}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

fn names(permissions: &[Permission]) -> Vec<String> {
    permissions.iter().map(|permission| permission.name().to_owned()).collect()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Whether two hashes are the same, taking as long whatever they differ in.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |differing, (a, b)| differing | (a ^ b)) == 0
}

fn hash(text: &str) -> String {
    hex(&Sha256::digest(text.as_bytes()))
}

fn hash_file(file: &Path) -> Result<String> {
    let mut hasher = Sha256::new();
    let mut file = fs::File::open(file)?;
    let mut chunk = vec![0u8; 64 * 1024];
    loop {
        let read = std::io::Read::read(&mut file, &mut chunk)?;
        if read == 0 {
            return Ok(hex(&hasher.finalize()));
        }
        hasher.update(&chunk[..read]);
    }
}

/// A token nobody can guess: 32 bytes of the system's randomness.
fn new_token() -> Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| anyhow::anyhow!("the system gave no random bytes: {e}"))?;
    Ok(hex(&bytes))
}
