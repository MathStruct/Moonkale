//! `LspSession` — one connection to one language server.

use crate::transport::LspTransport;
use futures_channel::{mpsc, oneshot};
use futures_util::StreamExt;
use lsp_types as lsp;
use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    /// 0-based line and UTF-16 column, as LSP defines them.
    pub line: u32,
    pub col: u32,
    pub end_line: u32,
    pub end_col: u32,
    /// `"error" | "warning" | "info" | "hint"`.
    pub severity: &'static str,
    pub message: String,
    /// Original server payload, including fix identifiers and opaque data.
    pub raw: Option<Value>,
}

impl Diagnostic {
    /// This diagnostic after an edit; `None` when the edit deleted all of its text.
    pub fn moved(&self, change: &TextChange) -> Option<Self> {
        let (start, end) = change.map((self.line, self.col), (self.end_line, self.end_col))?;
        let mut moved = self.clone();
        (moved.line, moved.col) = start;
        (moved.end_line, moved.end_col) = end;
        // Code actions send the original payload back, so it moves along.
        if let Some(range) = moved.raw.as_mut().and_then(|raw| raw.get_mut("range")) {
            *range = json!({
                "start": { "line": start.0, "character": start.1 },
                "end": { "line": end.0, "character": end.1 }
            });
        }
        Some(moved)
    }
}

/// One replaced range, in 0-based lines and UTF-16 columns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextChange {
    pub start: (u32, u32),
    pub old_end: (u32, u32),
    pub new_end: (u32, u32),
}

impl TextChange {
    /// Where the range `start..end` of the old text lies in the new text. Text typed
    /// right before or after it stays outside. `None` when it was deleted, or when it
    /// was inside a replacement that changed the number of lines.
    fn map(&self, start: (u32, u32), end: (u32, u32)) -> Option<((u32, u32), (u32, u32))> {
        let after = |(line, col): (u32, u32)| {
            if line == self.old_end.0 {
                (self.new_end.0, self.new_end.1 + (col - self.old_end.1))
            } else {
                (line - self.old_end.0 + self.new_end.0, col)
            }
        };
        // Disjoint edits (a rename) arrive as one replacement around everything between
        // them. With the same number of lines, a range in there most likely didn't move.
        let replaced = self.start != self.old_end && start < self.old_end;
        if replaced
            && start >= self.start
            && end <= self.old_end
            && (start, end) != (self.start, self.old_end)
        {
            let kept = self.old_end.0 == self.new_end.0 && start < self.new_end;
            return kept.then(|| (start, end.min(self.new_end)));
        }
        let new_start = if start >= self.old_end {
            after(start)
        } else {
            start.min(self.start)
        };
        let new_end = if end <= self.start {
            end
        } else if end >= self.old_end {
            after(end)
        } else {
            self.new_end
        };
        if start != end && new_start >= new_end {
            return None;
        }
        Some((new_start, new_end.max(new_start)))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Location {
    pub uri: String,
    pub line: u32,
    pub col: u32,
}

/// A completion proposal, feature-neutral (Milestone 7).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CompletionItem {
    pub label: String,
    /// LSP `CompletionItemKind` as a lower-case word (`function`, `struct`…).
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// What to insert (defaults to the label). Snippet syntax is stripped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub insert: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_edit: Option<TextEdit>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub additional_edits: Vec<TextEdit>,
}

/// One text edit in LSP coordinates (0-based line, UTF-16 column).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TextEdit {
    pub line: u32,
    pub col: u32,
    pub end_line: u32,
    pub end_col: u32,
    pub new_text: String,
}

/// Edits grouped per file URI (a `WorkspaceEdit` without the version dance).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct WorkspaceEdit {
    pub changes: Vec<(String, Vec<TextEdit>)>,
    /// Non-null server document versions to validate before applying edits.
    #[serde(default)]
    pub versions: Vec<(String, i32)>,
}

impl WorkspaceEdit {
    /// Parse a rename edit without silently dropping malformed or resource edits.
    pub fn from_lsp_checked(v: &Value) -> Result<Self, String> {
        if v.is_null() {
            return Ok(Self::default());
        }
        if !v.is_object() {
            return Err("invalid workspace edit".into());
        }
        let mut versions = Vec::new();
        let validate = |edits: &Value| -> Result<(), String> {
            let edits = edits.as_array().ok_or("invalid text edits")?;
            if edits.iter().any(|edit| text_edit(edit).is_none()) {
                return Err("invalid text edit".into());
            }
            Ok(())
        };
        if let Some(changes) = v.get("changes") {
            for edits in changes.as_object().ok_or("invalid changes")?.values() {
                validate(edits)?;
            }
        }
        if let Some(docs) = v.get("documentChanges") {
            for doc in docs.as_array().ok_or("invalid documentChanges")? {
                if doc.get("kind").is_some() {
                    return Err("rename resource operations are unsupported".into());
                }
                let uri = doc
                    .pointer("/textDocument/uri")
                    .and_then(Value::as_str)
                    .ok_or("invalid document URI")?;
                validate(doc.get("edits").ok_or("missing edits")?)?;
                if let Some(version) = doc
                    .pointer("/textDocument/version")
                    .filter(|v| !v.is_null())
                {
                    let version =
                        i32::try_from(version.as_i64().ok_or("invalid document version")?)
                            .map_err(|_| "invalid document version")?;
                    versions.push((uri.to_string(), version));
                }
            }
        }
        let mut edit = Self::from_lsp(v);
        edit.versions = versions;
        Ok(edit)
    }

    /// Parse the LSP shape: `changes` and/or `documentChanges` (text
    /// document edits only; file create/rename/delete are ignored).
    pub fn from_lsp(v: &Value) -> Self {
        let mut out = WorkspaceEdit::default();
        let mut push = |uri: &str, edits: &Value| {
            let list: Vec<TextEdit> = edits
                .as_array()
                .map(|a| a.iter().filter_map(text_edit).collect())
                .unwrap_or_default();
            if list.is_empty() {
                return;
            }
            match out.changes.iter_mut().find(|(u, _)| u == uri) {
                Some((_, existing)) => existing.extend(list),
                None => out.changes.push((uri.to_string(), list)),
            }
        };
        if let Some(changes) = v.get("changes").and_then(Value::as_object) {
            for (uri, edits) in changes {
                push(uri, edits);
            }
        }
        if let Some(docs) = v.get("documentChanges").and_then(Value::as_array) {
            for d in docs {
                if let (Some(uri), Some(edits)) = (
                    d.pointer("/textDocument/uri").and_then(Value::as_str),
                    d.get("edits"),
                ) {
                    push(uri, edits);
                }
            }
        }
        out
    }

    /// Apply one file's edits to `text` (edits are applied last-to-first so
    /// earlier positions stay valid). Overlapping edits are applied in the
    /// order given.
    pub fn apply_to_text(text: &str, edits: &[TextEdit]) -> String {
        let mut sorted: Vec<&TextEdit> = edits.iter().collect();
        sorted.sort_by_key(|e| std::cmp::Reverse((e.line, e.col)));
        let mut chars: Vec<char> = text.chars().collect();
        for e in sorted {
            let start = char_offset(&chars, e.line, e.col);
            let end = char_offset(&chars, e.end_line, e.end_col).max(start);
            chars.splice(start..end, e.new_text.chars());
        }
        chars.into_iter().collect()
    }
}

// A single replacement also covers disjoint edits. Prefix/suffix boundaries
// are Unicode scalar boundaries, never half a surrogate. Treat CRLF as one
// line ending so the range never points between its two bytes.
fn text_change<'a>(old: &str, new: &'a str) -> (TextChange, &'a str) {
    let mut start = old
        .chars()
        .zip(new.chars())
        .take_while(|(a, b)| a == b)
        .map(|(c, _)| c.len_utf8())
        .sum::<usize>();
    if start > 0
        && old.as_bytes().get(start - 1) == Some(&b'\r')
        && (old.as_bytes().get(start) == Some(&b'\n') || new.as_bytes().get(start) == Some(&b'\n'))
    {
        start -= 1;
    }
    let suffix = old[start..]
        .chars()
        .rev()
        .zip(new[start..].chars().rev())
        .take_while(|(a, b)| a == b)
        .map(|(c, _)| c.len_utf8())
        .sum::<usize>();
    let mut old_end = old.len() - suffix;
    let mut new_end = new.len() - suffix;
    let splits_crlf = |text: &str, end: usize| {
        end > start
            && text.as_bytes().get(end - 1) == Some(&b'\r')
            && text.as_bytes().get(end) == Some(&b'\n')
    };
    if splits_crlf(old, old_end) || splits_crlf(new, new_end) {
        old_end += 1;
        new_end += 1;
    }
    // The position after `text` when `from` is the one before it.
    fn advance(from: (u32, u32), text: &str) -> (u32, u32) {
        let (mut line, mut column) = from;
        let mut chars = text.chars().peekable();
        while let Some(ch) = chars.next() {
            match ch {
                '\r' | '\n' => {
                    if ch == '\r' && chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    line += 1;
                    column = 0;
                }
                _ => column += ch.len_utf16() as u32,
            }
        }
        (line, column)
    }
    let at = advance((0, 0), &old[..start]);
    let change = TextChange {
        start: at,
        old_end: advance(at, &old[start..old_end]),
        new_end: advance(at, &new[start..new_end]),
    };
    (change, &new[start..new_end])
}

/// Char index of an LSP position (line, UTF-16 column) in `chars`; clamps
/// to the line end and to the document end.
pub fn char_offset(chars: &[char], line: u32, col: u32) -> usize {
    let mut i = 0usize;
    let mut l = 0u32;
    while l < line && i < chars.len() {
        if chars[i] == '\n' {
            l += 1;
        }
        i += 1;
    }
    let mut units = 0u32;
    while i < chars.len() && chars[i] != '\n' && units < col {
        units += chars[i].len_utf16() as u32;
        i += 1;
    }
    i
}

fn text_edit(v: &Value) -> Option<TextEdit> {
    let r = v.get("range")?;
    Some(TextEdit {
        line: u32::try_from(r.pointer("/start/line")?.as_u64()?).ok()?,
        col: u32::try_from(r.pointer("/start/character")?.as_u64()?).ok()?,
        end_line: u32::try_from(r.pointer("/end/line")?.as_u64()?).ok()?,
        end_col: u32::try_from(r.pointer("/end/character")?.as_u64()?).ok()?,
        new_text: v.get("newText")?.as_str()?.to_string(),
    })
}

/// A code action as offered to the user: the title, and either a ready
/// edit or the raw action to resolve.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CodeAction {
    pub title: String,
    pub kind: String,
    /// Reason supplied by the server when the action cannot be applied.
    #[serde(default)]
    pub disabled: Option<String>,
    /// Preferred quick fix/refactoring from the server.
    #[serde(default)]
    pub preferred: bool,
    pub edit: Option<WorkspaceEdit>,
    /// The action as the server sent it (for `codeAction/resolve`).
    pub raw: Value,
}

/// Things the session reports to whoever owns it (the editor extension).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LspEvent {
    Initialized {
        server: String,
    },
    Diagnostics {
        uri: String,
        version: Option<i32>,
        diagnostics: Vec<Diagnostic>,
    },
    /// `$/progress` / `window/showMessage`, for the status bar.
    Status(String),
    Closed,
}

/// Preserve JSON-RPC error codes internally; callers retain the string API.
#[derive(Debug)]
struct RequestError {
    code: Option<i64>,
    message: String,
}

struct Inner {
    transport: Box<dyn LspTransport>,
    next_id: i64,
    pending: HashMap<i64, oneshot::Sender<Result<Value, RequestError>>>,
    initialized: bool,
    sync_kind: u8,
    /// How many text changes were sent, for any document.
    edits: u64,
    closing: bool,
    closed: bool,
}

#[derive(Clone)]
pub struct LspSession {
    inner: Rc<RefCell<Inner>>,
    events: mpsc::UnboundedSender<LspEvent>,
}

struct PendingRequest<'a> {
    session: &'a LspSession,
    id: i64,
}
impl Drop for PendingRequest<'_> {
    fn drop(&mut self) {
        let pending = self
            .session
            .inner
            .borrow_mut()
            .pending
            .remove(&self.id)
            .is_some();
        if pending {
            self.session
                .notify("$/cancelRequest", json!({"id": self.id}));
        }
    }
}

impl LspSession {
    /// Wrap a transport; incoming messages are dispatched by [`pump`] which
    /// the caller must drive (spawn it).
    ///
    /// [`pump`]: LspSession::pump
    pub fn new(transport: Box<dyn LspTransport>) -> (Self, mpsc::UnboundedReceiver<LspEvent>) {
        let (tx, rx) = mpsc::unbounded();
        let s = Self {
            inner: Rc::new(RefCell::new(Inner {
                transport,
                next_id: 1,
                pending: HashMap::new(),
                initialized: false,
                sync_kind: 1,
                edits: 0,
                closing: false,
                closed: false,
            })),
            events: tx,
        };
        (s, rx)
    }

    /// Read incoming messages until the transport closes. Responses resolve
    /// pending requests; notifications become [`LspEvent`]s; server→client
    /// requests get the minimal reply that keeps servers happy.
    pub async fn pump(self) {
        let incoming = self.inner.borrow_mut().transport.take_incoming();
        let Some(mut incoming) = incoming else {
            self.finish_closed();
            return;
        };
        while let Some(text) = incoming.next().await {
            if self.inner.borrow().closed {
                break;
            }
            let Ok(msg) = serde_json::from_str::<Value>(&text) else {
                continue;
            };
            self.handle(msg);
        }
        self.finish_closed();
    }

    fn finish_closed(&self) {
        let mut inner = self.inner.borrow_mut();
        if inner.closed {
            return;
        }
        inner.closed = true;
        inner.closing = true;
        inner.initialized = false;
        inner.pending.clear();
        drop(inner);
        let _ = self.events.unbounded_send(LspEvent::Closed);
    }

    /// Invalidate requests immediately and return an owned forced-close future.
    pub fn close(&self) -> crate::LspCloseFuture {
        self.finish_closed();
        self.inner.borrow().transport.close()
    }

    /// Gracefully shut down an initialized server, then force transport closure.
    /// `grace` bounds the protocol handshake and the forced-close future separately.
    pub async fn shutdown(&self, grace: std::time::Duration) {
        use futures_util::future::select;
        let initialized = {
            let mut inner = self.inner.borrow_mut();
            if inner.closing || inner.closed {
                false
            } else {
                inner.closing = true;
                inner.pending.clear();
                inner.initialized
            }
        };
        if initialized {
            let protocol = async {
                if self.request("shutdown", Value::Null).await.is_ok() {
                    self.notify("exit", Value::Null);
                    while !self.inner.borrow().closed {
                        futures_timer::Delay::new(std::time::Duration::from_millis(1)).await;
                    }
                }
            };
            let _ = select(
                Box::pin(protocol),
                Box::pin(futures_timer::Delay::new(grace)),
            )
            .await;
        }
        let _ = select(self.close(), Box::pin(futures_timer::Delay::new(grace))).await;
    }

    fn handle(&self, msg: Value) {
        let id = msg.get("id").cloned();
        let method = msg
            .get("method")
            .and_then(Value::as_str)
            .map(str::to_string);
        match (id, method) {
            // Response to one of ours.
            (Some(id), None) => {
                if let Some(id) = id.as_i64() {
                    if let Some(tx) = self.inner.borrow_mut().pending.remove(&id) {
                        let result = match msg.get("error") {
                            Some(e) => Err(RequestError {
                                code: e.get("code").and_then(Value::as_i64),
                                message: e
                                    .get("message")
                                    .and_then(Value::as_str)
                                    .unwrap_or("error")
                                    .to_string(),
                            }),
                            None => Ok(msg.get("result").cloned().unwrap_or(Value::Null)),
                        };
                        let _ = tx.send(result);
                    }
                }
            }
            // Server → client request: answer what we can, refuse the rest politely.
            (Some(id), Some(method)) => {
                let result = match method.as_str() {
                    "window/workDoneProgress/create"
                    | "client/registerCapability"
                    | "client/unregisterCapability" => json!(null),
                    "workspace/configuration" => {
                        let n = msg
                            .pointer("/params/items")
                            .and_then(Value::as_array)
                            .map(|a| a.len())
                            .unwrap_or(1);
                        json!(vec![Value::Null; n])
                    }
                    _ => {
                        self.send(json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": "unsupported" } }));
                        return;
                    }
                };
                self.send(json!({ "jsonrpc": "2.0", "id": id, "result": result }));
            }
            // Notification.
            (None, Some(method)) => match method.as_str() {
                "textDocument/publishDiagnostics" => {
                    if let Ok(p) = serde_json::from_value::<lsp::PublishDiagnosticsParams>(
                        msg.get("params").cloned().unwrap_or(Value::Null),
                    ) {
                        let originals =
                            msg.pointer("/params/diagnostics").and_then(Value::as_array);
                        let diagnostics = p
                            .diagnostics
                            .into_iter()
                            .enumerate()
                            .map(|(index, value)| {
                                let mut diagnostic = convert_diag(value);
                                diagnostic.raw =
                                    originals.and_then(|values| values.get(index)).cloned();
                                diagnostic
                            })
                            .collect();
                        let _ = self.events.unbounded_send(LspEvent::Diagnostics {
                            uri: p.uri.to_string(),
                            version: p.version,
                            diagnostics,
                        });
                    }
                }
                "$/progress" => {
                    let title = msg.pointer("/params/value/title").and_then(Value::as_str);
                    let message = msg.pointer("/params/value/message").and_then(Value::as_str);
                    let kind = msg
                        .pointer("/params/value/kind")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    // Progress messages can be long paths; keep the status bar short.
                    let short = |m: &str| m.split(": ").next().unwrap_or(m).to_string();
                    let text = match (kind, title, message) {
                        ("end", _, _) => "ready".to_string(),
                        (_, Some(t), Some(m)) => format!("{t}: {}", short(m)),
                        (_, Some(t), None) => t.to_string(),
                        (_, None, Some(m)) => short(m),
                        _ => return,
                    };
                    let _ = self.events.unbounded_send(LspEvent::Status(text));
                }
                "window/showMessage" | "window/logMessage" if method == "window/showMessage" => {
                    if let Some(m) = msg.pointer("/params/message").and_then(Value::as_str) {
                        let _ = self.events.unbounded_send(LspEvent::Status(m.to_string()));
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }

    fn send(&self, msg: Value) {
        if self.inner.borrow().closed {
            return;
        }
        self.inner.borrow().transport.send(msg.to_string());
    }

    fn notify(&self, method: &str, params: Value) {
        if self.inner.borrow().closing && method != "exit" {
            return;
        }
        if method == "textDocument/didChange" {
            self.inner.borrow_mut().edits += 1;
        }
        self.send(json!({ "jsonrpc": "2.0", "method": method, "params": params }));
    }

    async fn request(&self, method: &str, params: Value) -> Result<Value, String> {
        // ContentModified is transient for fresh read-only queries. Opaque resolve
        // payloads and mutating requests must not be replayed automatically.
        // A rename only returns its edits. People don't repeat it as casually as a
        // hover, so it gets about 3.5 s: servers refuse it while they index (issue 64).
        let retries = match method {
            "textDocument/hover"
            | "textDocument/definition"
            | "textDocument/references"
            | "textDocument/completion"
            | "textDocument/codeAction" => 3,
            "textDocument/rename" => 12,
            _ => 0,
        };
        let edits = self.inner.borrow().edits;
        for attempt in 0..=retries {
            let (tx, rx) = oneshot::channel();
            let id = {
                let mut inner = self.inner.borrow_mut();
                if inner.closed || (inner.closing && method != "shutdown") {
                    return Err("session closed".into());
                }
                let id = inner.next_id;
                inner.next_id += 1;
                inner.pending.insert(id, tx);
                id
            };
            self.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
            let result = {
                let _pending = PendingRequest { session: self, id };
                rx.await.unwrap_or_else(|_| {
                    Err(RequestError {
                        code: None,
                        message: "session closed".into(),
                    })
                })
            };
            match result {
                Err(error) if error.code == Some(-32801) && attempt < retries => {
                    futures_timer::Delay::new(std::time::Duration::from_millis(
                        25 * (1 << attempt.min(4)),
                    ))
                    .await;
                    // After an edit the position may name another symbol.
                    if method == "textDocument/rename" && self.inner.borrow().edits != edits {
                        return Err(error.message);
                    }
                }
                Err(error) if error.code == Some(-32801) && method == "textDocument/rename" => {
                    return Err("the language server is still busy, try again".into());
                }
                result => return result.map_err(|error| error.message),
            }
        }
        unreachable!("the last attempt always returns")
    }

    /// The handshake. `root` is an absolute path.
    pub async fn initialize(&self, root: &str) -> Result<String, String> {
        let root_uri = format!("file://{root}");
        let params = json!({
            "processId": null,
            "rootUri": root_uri,
            "workspaceFolders": [{ "uri": root_uri, "name": "workspace" }],
            "capabilities": {
                "textDocument": {
                    "synchronization": { "didSave": true },
                    "publishDiagnostics": { "relatedInformation": false },
                    "hover": { "contentFormat": ["markdown", "plaintext"] },
                    "definition": { "linkSupport": true },
                    "completion": { "completionItem": { "snippetSupport": false, "insertReplaceSupport": false }, "contextSupport": false },
                    "rename": { "prepareSupport": false },
                    "codeAction": { "codeActionLiteralSupport": { "codeActionKind": { "valueSet": ["quickfix", "refactor", "refactor.extract", "refactor.inline", "refactor.rewrite", "source"] } }, "resolveSupport": { "properties": ["edit"] }, "dataSupport": true },
                    "references": {}
                },
                "window": { "workDoneProgress": true },
                "workspace": { "configuration": true, "workspaceFolders": true }
            },
            "clientInfo": { "name": "moonkale", "version": "0.1" }
        });
        let result = self.request("initialize", params).await?;
        let server = result
            .pointer("/serverInfo/name")
            .and_then(Value::as_str)
            .unwrap_or("language server")
            .to_string();
        self.notify("initialized", json!({}));
        {
            let mut inner = self.inner.borrow_mut();
            if inner.closed || inner.closing {
                return Err("session closed".into());
            }
            inner.sync_kind = result
                .pointer("/capabilities/textDocumentSync")
                .and_then(|sync| sync.as_u64().or_else(|| sync.get("change")?.as_u64()))
                .and_then(|kind| u8::try_from(kind).ok())
                .filter(|kind| *kind <= 2)
                .unwrap_or(0);
            inner.initialized = true;
        }
        let _ = self.events.unbounded_send(LspEvent::Initialized {
            server: server.clone(),
        });
        Ok(server)
    }

    /// True only for handles to the same server connection.
    pub fn same_connection(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.inner, &other.inner)
    }

    pub fn is_initialized(&self) -> bool {
        let inner = self.inner.borrow();
        inner.initialized && !inner.closing && !inner.closed
    }

    pub fn did_open(&self, uri: &str, language: &str, version: i32, text: &str) {
        self.notify("textDocument/didOpen", json!({ "textDocument": { "uri": uri, "languageId": language, "version": version, "text": text } }));
    }

    /// Full-document sync (`TextDocumentSyncKind::Full`).
    /// Sync two canonical snapshots using the server's negotiated change mode.
    /// Incremental servers receive one UTF-16 range replacement; full-sync
    /// servers receive the new snapshot. A disabled sync mode sends nothing.
    /// Returns what changed, to move ranges of the old text along.
    pub fn did_change_from(
        &self,
        uri: &str,
        version: i32,
        old: &str,
        text: &str,
    ) -> Option<TextChange> {
        if old == text {
            return None;
        }
        let (change, inserted) = text_change(old, text);
        let content = match self.inner.borrow().sync_kind {
            0 => return Some(change),
            2 => json!({
                "range": {
                    "start": { "line": change.start.0, "character": change.start.1 },
                    "end": { "line": change.old_end.0, "character": change.old_end.1 }
                },
                "text": inserted
            }),
            _ => json!({ "text": text }),
        };
        self.notify("textDocument/didChange", json!({ "textDocument": { "uri": uri, "version": version }, "contentChanges": [content] }));
        Some(change)
    }

    pub fn did_change(&self, uri: &str, version: i32, text: &str) {
        self.notify("textDocument/didChange", json!({ "textDocument": { "uri": uri, "version": version }, "contentChanges": [{ "text": text }] }));
    }

    pub fn did_save(&self, uri: &str) {
        self.notify(
            "textDocument/didSave",
            json!({ "textDocument": { "uri": uri } }),
        );
    }

    pub fn did_close(&self, uri: &str) {
        self.notify(
            "textDocument/didClose",
            json!({ "textDocument": { "uri": uri } }),
        );
    }

    /// Hover text (markdown) at a position, if any.
    pub async fn hover(&self, uri: &str, line: u32, col: u32) -> Result<Option<String>, String> {
        let r = self.request("textDocument/hover", json!({ "textDocument": { "uri": uri }, "position": { "line": line, "character": col } })).await?;
        if r.is_null() {
            return Ok(None);
        }
        let hover: lsp::Hover = serde_json::from_value(r).map_err(|e| e.to_string())?;
        Ok(Some(hover_text(hover.contents)))
    }

    /// First definition location, if any.
    pub async fn definition(
        &self,
        uri: &str,
        line: u32,
        col: u32,
    ) -> Result<Option<Location>, String> {
        let r = self.request("textDocument/definition", json!({ "textDocument": { "uri": uri }, "position": { "line": line, "character": col } })).await?;
        Ok(first_location(r))
    }
}

impl LspSession {
    /// Completion proposals at a position (Milestone 7). Snippet
    /// placeholders (`$0`, `${1:x}`) are stripped from insert texts.
    pub async fn completion(
        &self,
        uri: &str,
        line: u32,
        col: u32,
    ) -> Result<Vec<CompletionItem>, String> {
        let r = self
            .request(
                "textDocument/completion",
                json!({ "textDocument": { "uri": uri }, "position": { "line": line, "character": col } }),
            )
            .await?;
        let items = match &r {
            Value::Array(a) => a.clone(),
            Value::Object(o) => o
                .get("items")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default(),
            _ => Vec::new(),
        };
        Ok(items
            .iter()
            .filter_map(|it| {
                let label = it.get("label")?.as_str()?.to_string();
                let kind = it
                    .get("kind")
                    .and_then(Value::as_u64)
                    .map(kind_name)
                    .unwrap_or("text")
                    .to_string();
                let snippet = it.get("insertTextFormat").and_then(Value::as_u64) == Some(2);
                let insertion = |text: &str| {
                    if snippet {
                        strip_snippet(text)
                    } else {
                        text.to_string()
                    }
                };
                let mut edit = it.get("textEdit").and_then(text_edit).or_else(|| {
                    let edit = it.get("textEdit")?;
                    text_edit(
                        &json!({"range":edit.get("replace")?, "newText":edit.get("newText")?}),
                    )
                });
                if it.get("textEdit").is_some_and(|value| !value.is_null()) && edit.is_none() {
                    return None;
                }
                let additional_edits = if let Some(edits) = it
                    .get("additionalTextEdits")
                    .filter(|value| !value.is_null())
                {
                    edits
                        .as_array()?
                        .iter()
                        .map(text_edit)
                        .collect::<Option<Vec<_>>>()?
                } else {
                    Vec::new()
                };
                if let Some(edit) = &mut edit {
                    edit.new_text = insertion(&edit.new_text);
                }
                let insert = it
                    .pointer("/textEdit/newText")
                    .or_else(|| it.get("insertText"))
                    .and_then(Value::as_str)
                    .map(insertion)
                    .filter(|t| t != &label);
                Some(CompletionItem {
                    label,
                    kind,
                    detail: it.get("detail").and_then(Value::as_str).map(str::to_string),
                    insert,
                    filter: it
                        .get("filterText")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    text_edit: edit,
                    additional_edits,
                    sort: it
                        .get("sortText")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                })
            })
            .take(200)
            .collect())
    }

    /// Rename the symbol at a position everywhere the server knows about.
    pub async fn rename(
        &self,
        uri: &str,
        line: u32,
        col: u32,
        new_name: &str,
    ) -> Result<WorkspaceEdit, String> {
        let r = self
            .request(
                "textDocument/rename",
                json!({ "textDocument": { "uri": uri }, "position": { "line": line, "character": col }, "newName": new_name }),
            )
            .await?;
        WorkspaceEdit::from_lsp_checked(&r)
    }

    /// Code actions for a range (quick fixes and refactors with an edit).
    pub async fn code_actions(
        &self,
        uri: &str,
        line: u32,
        col: u32,
        end_line: u32,
        end_col: u32,
    ) -> Result<Vec<CodeAction>, String> {
        self.code_actions_with_diagnostics(uri, line, col, end_line, end_col, &[])
            .await
    }

    /// Code actions with the published diagnostics intersecting the range.
    pub async fn code_actions_with_diagnostics(
        &self,
        uri: &str,
        line: u32,
        col: u32,
        end_line: u32,
        end_col: u32,
        diagnostics: &[Diagnostic],
    ) -> Result<Vec<CodeAction>, String> {
        let diagnostics: Vec<_> = diagnostics.iter().map(|diagnostic| diagnostic.raw.clone().unwrap_or_else(|| json!({
            "range": {"start":{"line":diagnostic.line,"character":diagnostic.col},"end":{"line":diagnostic.end_line,"character":diagnostic.end_col}},
            "severity": match diagnostic.severity { "error"=>1,"warning"=>2,"hint"=>4,_=>3 },
            "message": diagnostic.message,
        }))).collect();
        let response = self.request("textDocument/codeAction", json!({
            "textDocument":{"uri":uri},
            "range":{"start":{"line":line,"character":col},"end":{"line":end_line,"character":end_col}},
            "context":{"diagnostics":diagnostics},
        })).await?;
        if response.is_null() {
            return Ok(Vec::new());
        }
        let mut actions = Vec::new();
        for value in response.as_array().ok_or("invalid code action response")? {
            if let Ok(Some(action)) = parse_code_action(value) {
                actions.push(action);
            }
        }
        actions.sort_by_key(|action| !action.preferred);
        Ok(actions)
    }

    /// The edit of a code action, resolving it with the server when it was
    /// sent without one.
    pub async fn resolve_code_action(&self, action: &CodeAction) -> Result<WorkspaceEdit, String> {
        if let Some(reason) = &action.disabled {
            return Err(reason.clone());
        }
        if let Some(e) = &action.edit {
            return Ok(e.clone());
        }
        let r = self
            .request("codeAction/resolve", action.raw.clone())
            .await?;
        if let Some(reason) = r.pointer("/disabled/reason").and_then(Value::as_str) {
            return Err(reason.into());
        }
        match r.get("edit") {
            Some(e) => WorkspaceEdit::from_lsp_checked(e),
            None => Err("the server returned no edit".into()),
        }
    }

    /// Every reference to the symbol at a position (including the declaration).
    pub async fn references(
        &self,
        uri: &str,
        line: u32,
        col: u32,
    ) -> Result<Vec<Location>, String> {
        let r = self
            .request(
                "textDocument/references",
                json!({ "textDocument": { "uri": uri }, "position": { "line": line, "character": col }, "context": { "includeDeclaration": true } }),
            )
            .await?;
        Ok(r.as_array()
            .map(|a| a.iter().filter_map(|l| first_location(l.clone())).collect())
            .unwrap_or_default())
    }
}

fn parse_code_action(value: &Value) -> Result<Option<CodeAction>, String> {
    // Command-only actions remain unsupported. For edit+command actions,
    // preserve the declared edit (legacy behavior); never execute server commands.
    if value
        .get("command")
        .is_some_and(|command| !command.is_null())
        && value.get("edit").is_none_or(Value::is_null)
        && value.get("data").is_none_or(Value::is_null)
    {
        return Ok(None);
    }
    let disabled = value
        .pointer("/disabled/reason")
        .and_then(Value::as_str)
        .map(str::to_string);
    if value.get("edit").is_none() && value.get("data").is_none() && disabled.is_none() {
        return Ok(None);
    }
    Ok(Some(CodeAction {
        title: value
            .get("title")
            .and_then(Value::as_str)
            .ok_or("invalid action title")?
            .into(),
        kind: value
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("")
            .into(),
        disabled,
        preferred: value
            .get("isPreferred")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        edit: value
            .get("edit")
            .filter(|edit| !edit.is_null())
            .map(WorkspaceEdit::from_lsp_checked)
            .transpose()?,
        raw: value.clone(),
    }))
}

fn kind_name(k: u64) -> &'static str {
    match k {
        1 => "text",
        2 => "method",
        3 => "function",
        4 => "constructor",
        5 => "field",
        6 => "variable",
        7 => "class",
        8 => "interface",
        9 => "module",
        10 => "property",
        11 => "unit",
        12 => "value",
        13 => "enum",
        14 => "keyword",
        15 => "snippet",
        16 => "color",
        17 => "file",
        18 => "reference",
        19 => "folder",
        20 => "enumMember",
        21 => "constant",
        22 => "struct",
        23 => "event",
        24 => "operator",
        25 => "typeParameter",
        _ => "text",
    }
}

/// `foo($0)` → `foo()`, `${1:name}` → `name`, `\$` → `$`.
pub fn strip_snippet(t: &str) -> String {
    let mut out = String::new();
    let mut chars = t.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                if let Some(n) = chars.next() {
                    out.push(n);
                }
            }
            '$' => match chars.peek() {
                Some('{') => {
                    chars.next();
                    let mut inner = String::new();
                    let mut depth = 1;
                    for n in chars.by_ref() {
                        if n == '{' {
                            depth += 1;
                        } else if n == '}' {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        inner.push(n);
                    }
                    // `${1:text}` keeps the text; `${1}` keeps nothing.
                    if let Some((_, text)) = inner.split_once(':') {
                        out.push_str(&strip_snippet(text));
                    }
                }
                Some(d) if d.is_ascii_digit() => {
                    while matches!(chars.peek(), Some(d) if d.is_ascii_digit()) {
                        chars.next();
                    }
                }
                _ => out.push('$'),
            },
            _ => out.push(c),
        }
    }
    out
}

fn convert_diag(d: lsp::Diagnostic) -> Diagnostic {
    let raw = serde_json::to_value(&d).ok();
    Diagnostic {
        raw,
        line: d.range.start.line,
        col: d.range.start.character,
        end_line: d.range.end.line,
        end_col: d.range.end.character,
        severity: match d.severity {
            Some(lsp::DiagnosticSeverity::ERROR) => "error",
            Some(lsp::DiagnosticSeverity::WARNING) => "warning",
            Some(lsp::DiagnosticSeverity::HINT) => "hint",
            _ => "info",
        },
        message: d.message,
    }
}

/// Hover contents as plain text: the tooltip is a `<div>`, so markdown code
/// fences are stripped and blank lines collapsed. Rendering markdown is M4.
fn hover_text(contents: lsp::HoverContents) -> String {
    use lsp::{HoverContents, MarkedString};
    let marked = |m: MarkedString| match m {
        MarkedString::String(s) => s,
        MarkedString::LanguageString(l) => l.value,
    };
    let raw = match contents {
        HoverContents::Scalar(m) => marked(m),
        HoverContents::Array(v) => v.into_iter().map(marked).collect::<Vec<_>>().join("\n\n"),
        HoverContents::Markup(m) => m.value,
    };
    let mut out = String::new();
    let mut blank = true;
    for line in raw.lines() {
        if line.trim_start().starts_with("```") || line.trim() == "---" {
            continue;
        }
        if line.trim().is_empty() {
            if !blank {
                out.push('\n');
            }
            blank = true;
            continue;
        }
        out.push_str(line);
        out.push('\n');
        blank = false;
    }
    out.trim_end().to_string()
}

fn first_location(v: Value) -> Option<Location> {
    let one = |l: &Value| {
        let uri = l
            .get("uri")
            .or_else(|| l.get("targetUri"))?
            .as_str()?
            .to_string();
        let range = l
            .get("range")
            .or_else(|| l.get("targetSelectionRange"))
            .or_else(|| l.get("targetRange"))?;
        Some(Location {
            uri,
            line: u32::try_from(range.pointer("/start/line")?.as_u64()?).ok()?,
            col: u32::try_from(range.pointer("/start/character")?.as_u64()?).ok()?,
        })
    };
    match &v {
        Value::Array(a) => a.first().and_then(one),
        Value::Object(_) => one(&v),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::FutureExt;

    /// A transport that records what the client sends and lets the test
    /// inject server messages.
    struct Fake {
        sent: Rc<RefCell<Vec<Value>>>,
        incoming: Option<mpsc::UnboundedReceiver<String>>,
    }
    impl LspTransport for Fake {
        fn send(&self, message: String) {
            self.sent
                .borrow_mut()
                .push(serde_json::from_str(&message).unwrap());
        }
        fn take_incoming(&mut self) -> Option<mpsc::UnboundedReceiver<String>> {
            self.incoming.take()
        }
    }

    #[tokio::test]
    async fn content_modified_retries_only_read_queries_with_a_bounded_budget() {
        tokio::task::LocalSet::new().run_until(async {
            for (method, code, failures, expected) in [
                ("textDocument/hover", -32801, 2, 3),
                ("textDocument/definition", -32801, 1, 2),
                ("textDocument/references", -32801, 1, 2),
                ("textDocument/completion", -32801, 1, 2),
                ("textDocument/codeAction", -32801, 1, 2),
                ("textDocument/hover", -32801, 10, 4),
                ("textDocument/hover", -32800, 1, 1),
                ("textDocument/rename", -32801, 5, 6),
                ("textDocument/rename", -32801, 20, 13),
                ("textDocument/rename", -32800, 1, 1),
                ("codeAction/resolve", -32801, 1, 1),
                ("initialize", -32801, 1, 1),
            ] {
                let sent = Rc::new(RefCell::new(Vec::new()));
                let (sender, receiver) = mpsc::unbounded();
                let (session, _) = LspSession::new(Box::new(Fake {
                    sent: sent.clone(), incoming: Some(receiver),
                }));
                let pump = tokio::task::spawn_local(session.clone().pump());
                let copy = session.clone();
                let params = json!({"textDocument":{"uri":"file:///test.rs"},"position":{"line":1,"character":7}});
                let original = params.clone();
                let request = tokio::task::spawn_local(async move { copy.request(method, params).await });
                for attempt in 0..expected {
                    tokio::time::timeout(std::time::Duration::from_secs(2), async {
                        while sent.borrow().len() <= attempt {
                            tokio::task::yield_now().await;
                        }
                    }).await.unwrap();
                    let message = sent.borrow()[attempt].clone();
                    assert_eq!(message["params"], original);
                    if attempt > 0 { assert_ne!(message["id"], sent.borrow()[attempt-1]["id"]); }
                    let response = if attempt < failures {
                        json!({"id":message["id"],"error":{"code":code,"message":"server state changed"}})
                    } else {
                        json!({"id":message["id"],"result":{"ok":true}})
                    };
                    sender.unbounded_send(response.to_string()).unwrap();
                }
                let result = request.await.unwrap();
                if failures < expected { assert_eq!(result.unwrap(), json!({"ok":true})); }
                else if expected == 13 { assert!(result.unwrap_err().contains("busy")); }
                else { assert_eq!(result.unwrap_err(), "server state changed"); }
                assert_eq!(sent.borrow().len(), expected);
                assert!(session.inner.borrow().pending.is_empty());
                pump.abort();
            }
        }).await;
    }

    #[tokio::test]
    async fn rename_is_not_repeated_after_an_edit() {
        tokio::task::LocalSet::new()
            .run_until(async {
                let sent = Rc::new(RefCell::new(Vec::new()));
                let (sender, receiver) = mpsc::unbounded();
                let (session, _) = LspSession::new(Box::new(Fake {
                    sent: sent.clone(),
                    incoming: Some(receiver),
                }));
                let pump = tokio::task::spawn_local(session.clone().pump());
                let copy = session.clone();
                let request = tokio::task::spawn_local(async move {
                    copy.rename("file:///a.rs", 0, 0, "x").await
                });
                while sent.borrow().is_empty() {
                    tokio::task::yield_now().await;
                }
                session.did_change_from("file:///a.rs", 2, "a", "ba");
                let id = sent.borrow()[0]["id"].clone();
                let refusal = json!({"id":id,"error":{"code":-32801,"message":"content modified"}});
                sender.unbounded_send(refusal.to_string()).unwrap();
                assert_eq!(request.await.unwrap().unwrap_err(), "content modified");
                let renames = |m: &&Value| m["method"] == "textDocument/rename";
                assert_eq!(sent.borrow().iter().filter(renames).count(), 1);
                pump.abort();
            })
            .await;
    }

    struct ClosingTransport {
        sent: Rc<RefCell<Vec<Value>>>,
        incoming: Option<mpsc::UnboundedReceiver<String>>,
        reply: mpsc::UnboundedSender<String>,
        closes: Rc<std::cell::Cell<usize>>,
        responsive: bool,
        close_on_initialize: bool,
    }
    impl LspTransport for ClosingTransport {
        fn send(&self, text: String) {
            let msg: Value = serde_json::from_str(&text).unwrap();
            self.sent.borrow_mut().push(msg.clone());
            if msg["method"] == "initialize" && self.close_on_initialize {
                let _ = self.reply.unbounded_send(
                    json!({"jsonrpc":"2.0", "id":msg["id"], "result":{"capabilities":{}}})
                        .to_string(),
                );
                self.reply.close_channel();
            }
            if msg["method"] == "shutdown" && self.responsive {
                let _ = self.reply.unbounded_send(
                    json!({"jsonrpc":"2.0", "id":msg["id"], "result":null}).to_string(),
                );
            }
            if msg["method"] == "exit" && self.responsive {
                self.reply.close_channel();
            }
        }
        fn take_incoming(&mut self) -> Option<mpsc::UnboundedReceiver<String>> {
            self.incoming.take()
        }
        fn close(&self) -> crate::LspCloseFuture {
            self.closes.set(self.closes.get() + 1);
            self.reply.close_channel();
            Box::pin(async {})
        }
    }
    #[tokio::test]
    async fn shutdown_fails_pending_requests_and_closes_responsive_or_stalled_transports() {
        tokio::task::LocalSet::new()
            .run_until(async {
                for responsive in [true, false] {
                    let (tx, rx) = mpsc::unbounded();
                    let sent = Rc::new(RefCell::new(Vec::new()));
                    let closes = Rc::new(std::cell::Cell::new(0));
                    let (session, mut events) = LspSession::new(Box::new(ClosingTransport {
                        sent: sent.clone(),
                        incoming: Some(rx),
                        reply: tx,
                        closes: closes.clone(),
                        responsive,
                        close_on_initialize: false,
                    }));
                    session.inner.borrow_mut().initialized = true;
                    let pump = tokio::task::spawn_local(session.clone().pump());
                    let s = session.clone();
                    let pending =
                        tokio::task::spawn_local(
                            async move { s.hover("file:///main.rs", 0, 0).await },
                        );
                    tokio::task::yield_now().await;
                    session.shutdown(std::time::Duration::from_millis(20)).await;
                    assert!(pending.await.unwrap().is_err());
                    pump.await.unwrap();
                    assert!(!session.is_initialized());
                    assert_eq!(closes.get(), 1);
                    assert_eq!(events.next().await, Some(LspEvent::Closed));
                    assert!(events.next().now_or_never().is_none());
                    let before = sent.borrow().len();
                    assert!(session.initialize("/tmp").await.is_err());
                    assert_eq!(sent.borrow().len(), before);
                    assert!(sent.borrow().iter().any(|msg| msg["method"] == "shutdown"));
                    assert_eq!(
                        sent.borrow().iter().any(|msg| msg["method"] == "exit"),
                        responsive
                    );
                }
            })
            .await;
    }
    #[tokio::test]
    async fn initialize_response_followed_by_eof_cannot_resurrect_the_session() {
        tokio::task::LocalSet::new()
            .run_until(async {
                let (tx, rx) = mpsc::unbounded();
                let (session, _) = LspSession::new(Box::new(ClosingTransport {
                    sent: Rc::new(RefCell::new(Vec::new())),
                    incoming: Some(rx),
                    reply: tx,
                    closes: Rc::new(std::cell::Cell::new(0)),
                    responsive: false,
                    close_on_initialize: true,
                }));
                let pump = tokio::task::spawn_local(session.clone().pump());
                assert!(session.initialize("/tmp").await.is_err());
                pump.await.unwrap();
                assert!(!session.is_initialized());
            })
            .await;
    }

    #[test]
    fn code_actions_preserve_resolve_metadata_disabled_and_preferred() {
        let action = parse_code_action(
            &json!({"title":"Fix <safe>","kind":"quickfix","data":{"id":9},"isPreferred":true}),
        )
        .unwrap()
        .unwrap();
        assert!(action.edit.is_none());
        assert!(action.preferred);
        assert_eq!(action.raw["data"]["id"], 9);
        let disabled =
            parse_code_action(&json!({"title":"Unavailable","disabled":{"reason":"Cannot fix"}}))
                .unwrap()
                .unwrap();
        assert_eq!(disabled.disabled.as_deref(), Some("Cannot fix"));
        assert!(
            parse_code_action(&json!({"title":"Command","command":"run"}))
                .unwrap()
                .is_none()
        );
        assert!(parse_code_action(
            &json!({"title":"Partial command","command":{"command":"run"},"edit":{}})
        )
        .unwrap()
        .is_some());
        assert!(parse_code_action(
            &json!({"title":"Broken","edit":{"changes":{"file:///a.rs":[{"newText":"x"}]}}})
        )
        .is_err());
    }

    #[test]
    fn rename_parser_rejects_partial_edits_and_preserves_versions() {
        let edit = json!({"range":{"start":{"line":0,"character":2},"end":{"line":0,"character":5}},"newText":"name"});
        let parsed = WorkspaceEdit::from_lsp_checked(&json!({"documentChanges":[{"textDocument":{"uri":"file:///a.rs","version":7},"edits":[edit.clone()]}]})).unwrap();
        assert_eq!(parsed.versions, vec![("file:///a.rs".into(), 7)]);
        assert_eq!(parsed.changes[0].1.len(), 1);
        for invalid in [
            json!({"changes":{"file:///a.rs":[edit.clone(),{"newText":"broken"}]}}),
            json!({"documentChanges":[{"kind":"rename","oldUri":"a","newUri":"b"}]}),
            json!({"changes":{"file:///a.rs":[{"range":{"start":{"line":4294967296u64,"character":0},"end":{"line":0,"character":0}},"newText":"x"}]}}),
            json!({"changes":[]}),
        ] {
            assert!(WorkspaceEdit::from_lsp_checked(&invalid).is_err());
        }
        assert!(WorkspaceEdit::from_lsp_checked(&Value::Null)
            .unwrap()
            .changes
            .is_empty());
    }

    #[test]
    fn definition_locations_and_links_use_the_selection_range() {
        let location = json!({"uri":"file:///a.rs","range":{"start":{"line":2,"character":7},"end":{"line":2,"character":10}}});
        assert_eq!(first_location(location.clone()).unwrap().col, 7);
        assert_eq!(first_location(json!([location])).unwrap().line, 2);
        let link = json!({"targetUri":"file:///b.rs","targetRange":{"start":{"line":0,"character":0}},"targetSelectionRange":{"start":{"line":3,"character":4}}});
        assert_eq!(
            first_location(json!([link])).unwrap(),
            Location {
                uri: "file:///b.rs".into(),
                line: 3,
                col: 4
            }
        );
        assert_eq!(first_location(Value::Null), None);
        assert_eq!(first_location(json!([])), None);
        assert_eq!(
            first_location(
                json!({"uri":"file:///bad.rs","range":{"start":{"line":4294967296u64,"character":0}}})
            ),
            None
        );
    }

    #[tokio::test]
    async fn completion_preserves_edits_and_only_strips_declared_snippets() {
        tokio::task::LocalSet::new().run_until(async {
            let sent = Rc::new(RefCell::new(Vec::new()));
            let (sender, receiver) = mpsc::unbounded();
            let (session, _) = LspSession::new(Box::new(Fake { sent: sent.clone(), incoming: Some(receiver) }));
            let pump = tokio::task::spawn_local(session.clone().pump());
            let copy = session.clone();
            let request = tokio::task::spawn_local(async move { copy.completion("file:///test.rs", 1, 7).await });
            tokio::task::yield_now().await;
            let id = sent.borrow()[0]["id"].clone();
            sender.unbounded_send(json!({"jsonrpc":"2.0","id":id,"result":{"items":[
                {"label":"plain", "insertText":"$literal", "textEdit":{"range":{"start":{"line":1,"character":4},"end":{"line":1,"character":7}},"newText":"$literal"}, "filterText":"prefix", "additionalTextEdits":[{"range":{"start":{"line":0,"character":0},"end":{"line":0,"character":0}},"newText":"import\n"}]},
                {"label":"snippet", "insertTextFormat":2, "insertText":"call(${1:value})$0"},
                {"label":"replace", "textEdit":{"insert":{"start":{"line":1,"character":4},"end":{"line":1,"character":7}}, "replace":{"start":{"line":1,"character":4},"end":{"line":1,"character":9}},"newText":"new"}},
                {"label":"bad additional", "additionalTextEdits":[{"newText":"missing range"}]},
                {"label":"bad primary", "textEdit":{"newText":"missing range"}},
                {"label":"nullable", "textEdit":null,"additionalTextEdits":null}
            ]}}).to_string()).unwrap();
            let items = request.await.unwrap().unwrap();
            assert_eq!(items.len(), 4);
            assert_eq!(items[0].insert.as_deref(), Some("$literal"));
            assert_eq!(items[0].text_edit.as_ref().unwrap().col, 4);
            assert_eq!(items[0].additional_edits.len(), 1);
            assert_eq!(items[0].filter.as_deref(), Some("prefix"));
            assert_eq!(items[1].insert.as_deref(), Some("call(value)"));
            assert_eq!(items[2].text_edit.as_ref().unwrap().end_col, 9);
            assert_eq!(items[3].label, "nullable");
            assert!(items[3].text_edit.is_none());
            assert!(items[3].additional_edits.is_empty());
            drop(sender);
            pump.await.unwrap();
        }).await;
    }

    #[tokio::test]
    async fn canceled_hover_is_removed_and_server_close_finishes_requests() {
        tokio::task::LocalSet::new()
            .run_until(async {
                let sent = Rc::new(RefCell::new(Vec::new()));
                let (sender, receiver) = mpsc::unbounded();
                let (session, mut events) = LspSession::new(Box::new(Fake {
                    sent: sent.clone(),
                    incoming: Some(receiver),
                }));
                session.inner.borrow_mut().initialized = true;
                let pump = tokio::task::spawn_local(session.clone().pump());
                let copy = session.clone();
                let hover =
                    tokio::task::spawn_local(
                        async move { copy.hover("file:///test.rs", 1, 7).await },
                    );
                tokio::task::yield_now().await;
                let id = sent.borrow()[0]["id"].clone();
                hover.abort();
                assert!(hover.await.unwrap_err().is_cancelled());
                assert!(session.inner.borrow().pending.is_empty());
                assert_eq!(sent.borrow()[1]["method"], "$/cancelRequest");
                assert_eq!(sent.borrow()[1]["params"]["id"], id);
                sender
                    .unbounded_send(
                        json!({"jsonrpc":"2.0", "id":id, "result":{"contents":"late"}}).to_string(),
                    )
                    .unwrap();
                let copy = session.clone();
                let hover =
                    tokio::task::spawn_local(
                        async move { copy.hover("file:///test.rs", 2, 0).await },
                    );
                tokio::task::yield_now().await;
                drop(sender);
                pump.await.unwrap();
                assert!(
                    tokio::time::timeout(std::time::Duration::from_secs(1), hover)
                        .await
                        .unwrap()
                        .unwrap()
                        .is_err()
                );
                assert!(!session.is_initialized());
                assert!(session.inner.borrow().pending.is_empty());
                assert_eq!(events.next().await, Some(LspEvent::Closed));
            })
            .await;
    }

    #[tokio::test]
    async fn code_actions_keep_raw_diagnostics_and_valid_siblings() {
        let sent = Rc::new(RefCell::new(Vec::new()));
        let (sender, incoming) = mpsc::unbounded();
        let (session, _) = LspSession::new(Box::new(Fake {
            sent: sent.clone(),
            incoming: Some(incoming),
        }));
        session.inner.borrow_mut().initialized = true;
        let local = tokio::task::LocalSet::new();
        local.spawn_local(session.clone().pump());
        local.run_until(async move {
            let raw = json!({"range":{"start":{"line":0,"character":0},"end":{"line":0,"character":1}},"message":"fix","code":"E42","source":"server","data":{"token":9},"custom":"retained"});
            let diagnostic = Diagnostic { line: 0, col: 0, end_line: 0, end_col: 1, severity: "error", message: "fix".into(), raw: Some(raw.clone()) };
            let copy = session.clone();
            let request = tokio::task::spawn_local(async move { copy.code_actions_with_diagnostics("file:///a.rs", 0, 0, 0, 1, &[diagnostic]).await });
            tokio::task::yield_now().await;
            let message = sent.borrow()[0].clone();
            assert_eq!(message["params"]["context"]["diagnostics"][0], raw);
            sender.unbounded_send(json!({"jsonrpc":"2.0","id":message["id"],"result":[
                {"title":"Malformed","edit":{"changes":{"file:///a.rs":[{"newText":"x"}]}}},
                {"title":"Unsupported","edit":{"documentChanges":[{"kind":"create","uri":"file:///new.rs"}]}},
                {"title":"Valid","edit":{}},
                {"title":"Preferred","data":{"id":1},"isPreferred":true}
            ]}).to_string()).unwrap();
            let actions = request.await.unwrap().unwrap();
            assert_eq!(actions.iter().map(|action| action.title.as_str()).collect::<Vec<_>>(), ["Preferred", "Valid"]);
        }).await;
    }
    #[test]
    fn incremental_ranges_replay_unicode_crlf_and_disjoint_changes_exactly() {
        for (old, new) in [
            ("😀old\r\ncat", "😀new\r\ncat"),
            ("😀", "😁"),
            ("猫", "狗"),
            ("", "猫\n😀"),
            ("😀猫", ""),
            ("one\r\ntwo\r\n", "one\ntwo\n"),
            ("one\ntwo\n", "one\r\ntwo\r\n"),
            ("first\n😀middle\nlast", "FIRST\n😀middle\nLAST"),
            ("same", "same"),
        ] {
            let (change, text) = text_change(old, new);
            let edit = text_edit(&json!({
                "range": {
                    "start": { "line": change.start.0, "character": change.start.1 },
                    "end": { "line": change.old_end.0, "character": change.old_end.1 }
                },
                "newText": text
            }))
            .unwrap();
            assert_eq!(
                WorkspaceEdit::apply_to_text(old, &[edit]),
                new,
                "{change:?}"
            );
        }
        let (change, text) = text_change("a\rb", "a\rc");
        assert_eq!((change.start, change.old_end), ((1, 0), (1, 1)));
        assert_eq!(text, "c");
        let old = format!("{}😀tail", "x".repeat(3_000_000));
        let new = format!("{}😀TAIL", "x".repeat(3_000_000));
        let (change, text) = text_change(&old, &new);
        assert_eq!(change.start, (0, 3_000_002));
        assert_eq!(text, "TAIL");
    }

    #[test]
    fn diagnostics_move_with_the_text() {
        // `[` and `]` mark the diagnostic before and after; None: it is gone.
        fn split(marked: &str) -> (String, (u32, u32), (u32, u32)) {
            let at = |byte: usize| {
                let before = marked[..byte].replace(['[', ']'], "");
                let line = before.matches('\n').count() as u32;
                let tail = before.rsplit('\n').next().unwrap();
                (line, tail.encode_utf16().count() as u32)
            };
            let (start, end) = (marked.find('[').unwrap(), marked.find(']').unwrap());
            (marked.replace(['[', ']'], ""), at(start), at(end))
        }
        for (old, new) in [
            ("a [bad]\n", "a [bad]\n// x"),            // typing below
            ("a [bad]\n", "// x\na [bad]\n"),          // a line above
            ("a [bad]\r\n", "😀 a [bad]\r\n"),         // UTF-16 columns
            ("one\ntwo [bad]", "one two [bad]"),       // lines joined
            ("a [bad] b", "a x[bad] b"),               // right before
            ("a [bad] b", "a [bad]x b"),               // right after
            ("a [bad] b", "a [baXd] b"),               // inside
            ("a [bad] b", "a [good] b"),               // replaced
            ("f; [bad]; f", "gg; [bad]; gg"),          // a rename around it, see below
            ("a [bad\nmore] b", "a [bad\nx\nmore] b"), // a line inside
        ] {
            let ((old_text, start, end), (new_text, new_start, new_end)) = (split(old), split(new));
            let raw = Some(json!({ "code": "E1", "range": {
                "start": { "line": start.0, "character": start.1 },
                "end": { "line": end.0, "character": end.1 } } }));
            let diagnostic = Diagnostic {
                line: start.0,
                col: start.1,
                end_line: end.0,
                end_col: end.1,
                severity: "error",
                message: "bad".into(),
                raw,
            };
            let moved = diagnostic
                .moved(&text_change(&old_text, &new_text).0)
                .unwrap_or_else(|| panic!("{old:?} -> {new:?}: gone"));
            if old.starts_with("f;") {
                // Kept in place, at most off by what changed before it on that line.
                assert_eq!((moved.line, moved.col), start);
                continue;
            }
            assert_eq!((moved.line, moved.col), new_start, "{old:?} -> {new:?}");
            assert_eq!(
                (moved.end_line, moved.end_col),
                new_end,
                "{old:?} -> {new:?}"
            );
            let raw = moved.raw.unwrap();
            assert_eq!(raw["range"]["start"]["character"], new_start.1);
            assert_eq!(raw["range"]["end"]["line"], new_end.0);
            assert_eq!(raw["code"], "E1");
        }
        let gone = |old: &str, new: &str| {
            let (text, start, end) = split(old);
            text_change(&text, new).0.map(start, end).is_none()
        };
        assert!(gone("a [bad] b", "a  b"));
        assert!(gone("a\n[bad]\nc", "a\nc"));
        assert!(gone("x\n[bad]\ny", "completely different"));
        // A point stays a point.
        let (change, _) = text_change("ab", "aXb");
        assert_eq!(change.map((0, 1), (0, 1)), Some(((0, 2), (0, 2))));
    }

    #[tokio::test]
    async fn initialize_negotiates_numeric_and_object_sync_modes() {
        for (capability, kind) in [
            (json!(2), 2),
            (json!({"change": 2}), 2),
            (json!(1), 1),
            (json!(0), 0),
            (json!({}), 0),
            (json!(99), 0),
        ] {
            let sent = Rc::new(RefCell::new(Vec::new()));
            let (tx, rx) = mpsc::unbounded::<String>();
            let (session, _) = LspSession::new(Box::new(Fake {
                sent: sent.clone(),
                incoming: Some(rx),
            }));
            tokio::task::LocalSet::new().run_until(async {
                tokio::task::spawn_local(session.clone().pump());
                let init_session = session.clone();
                let init = tokio::task::spawn_local(async move { init_session.initialize("/tmp").await });
                tokio::task::yield_now().await;
                tx.unbounded_send(json!({"jsonrpc":"2.0", "id":1, "result":{"capabilities":{"textDocumentSync":capability}}}).to_string()).unwrap();
                init.await.unwrap().unwrap();
                session.did_change_from("file:///tmp/a", 2, "😀old", "😀new");
                let messages = sent.borrow();
                let change = messages.iter().find(|message| message["method"] == "textDocument/didChange");
                if kind == 0 { assert!(change.is_none()); }
                else {
                    let change = &change.unwrap()["params"]["contentChanges"][0];
                    assert_eq!(change.get("range").is_some(), kind == 2);
                    assert_eq!(change["text"], if kind == 2 { "new" } else { "😀new" });
                }
            }).await;
        }
    }

    #[tokio::test]
    async fn initialize_handshake_and_diagnostics() {
        let sent = Rc::new(RefCell::new(Vec::new()));
        let (server_tx, server_rx) = mpsc::unbounded::<String>();
        let (session, mut events) = LspSession::new(Box::new(Fake {
            sent: sent.clone(),
            incoming: Some(server_rx),
        }));
        let local = tokio::task::LocalSet::new();
        local.spawn_local(session.clone().pump());
        local
            .run_until(async move {
                let s2 = session.clone();
                let init = tokio::task::spawn_local(async move { s2.initialize("/tmp/proj").await });
                tokio::task::yield_now().await;
                // The client sent `initialize` with id 1; answer it.
                let first = sent.borrow()[0].clone();
                assert_eq!(first["method"], "initialize");
                assert_eq!(first["params"]["rootUri"], "file:///tmp/proj");
                server_tx.unbounded_send(json!({ "jsonrpc": "2.0", "id": 1, "result": { "capabilities": {}, "serverInfo": { "name": "fake-ls" } } }).to_string()).unwrap();
                assert_eq!(init.await.unwrap().unwrap(), "fake-ls");
                assert_eq!(sent.borrow()[1]["method"], "initialized");
                assert!(matches!(events.next().await, Some(LspEvent::Initialized { .. })));

                // A diagnostics notification becomes an event.
                server_tx
                    .unbounded_send(json!({ "jsonrpc": "2.0", "method": "textDocument/publishDiagnostics", "params": { "uri": "file:///tmp/proj/src/main.rs", "version": 7, "diagnostics": [{ "range": { "start": { "line": 2, "character": 4 }, "end": { "line": 2, "character": 9 } }, "severity": 1, "message": "boom" }] } }).to_string())
                    .unwrap();
                match events.next().await {
                    Some(LspEvent::Diagnostics { uri, version, diagnostics }) => {
                        assert!(uri.ends_with("main.rs"));
                        assert_eq!(version, Some(7));
                        assert_eq!(diagnostics[0], Diagnostic { line: 2, col: 4, end_line: 2, end_col: 9, severity: "error", message: "boom".into(), raw: Some(json!({"range":{"start":{"line":2,"character":4},"end":{"line":2,"character":9}},"severity":1,"message":"boom"})) });
                    }
                    other => panic!("{other:?}"),
                }
                // Server → client request gets an answer.
                server_tx.unbounded_send(json!({ "jsonrpc": "2.0", "id": 77, "method": "workspace/configuration", "params": { "items": [{}, {}] } }).to_string()).unwrap();
                tokio::task::yield_now().await;
                let reply = sent.borrow().iter().find(|m| m["id"] == 77).cloned().expect("reply");
                assert_eq!(reply["result"], json!([null, null]));
                // Hover round trip.
                let s3 = session.clone();
                let h = tokio::task::spawn_local(async move { s3.hover("file:///tmp/proj/src/main.rs", 0, 0).await });
                tokio::task::yield_now().await;
                let req = sent.borrow().iter().find(|m| m["method"] == "textDocument/hover").cloned().unwrap();
                server_tx.unbounded_send(json!({ "jsonrpc": "2.0", "id": req["id"], "result": { "contents": { "kind": "markdown", "value": "fn main()" } } }).to_string()).unwrap();
                assert_eq!(h.await.unwrap().unwrap(), Some("fn main()".to_string()));
            })
            .await;
    }
}

#[cfg(test)]
mod m7_tests {
    use super::*;

    #[test]
    fn snippets_are_stripped() {
        assert_eq!(strip_snippet("foo($0)"), "foo()");
        assert_eq!(strip_snippet("${1:name}.len()"), "name.len()");
        assert_eq!(strip_snippet("a\\$b ${2}"), "a$b ");
    }

    #[test]
    fn workspace_edit_parses_both_shapes_and_applies_in_order() {
        let v = json!({
            "changes": { "file:///a.rs": [
                { "range": { "start": { "line": 0, "character": 3 }, "end": { "line": 0, "character": 6 } }, "newText": "bar" },
                { "range": { "start": { "line": 1, "character": 0 }, "end": { "line": 1, "character": 3 } }, "newText": "bar" }
            ] },
            "documentChanges": [ { "textDocument": { "uri": "file:///b.rs", "version": 3 }, "edits": [
                { "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 0, "character": 0 } }, "newText": "// " }
            ] } ]
        });
        let e = WorkspaceEdit::from_lsp(&v);
        assert_eq!(e.changes.len(), 2);
        let a = &e
            .changes
            .iter()
            .find(|(u, _)| u == "file:///a.rs")
            .unwrap()
            .1;
        assert_eq!(
            WorkspaceEdit::apply_to_text("fn foo() {}\nfoo();\n", a),
            "fn bar() {}\nbar();\n"
        );
        // UTF-16 columns: an emoji is two units.
        assert_eq!(char_offset(&"a😀b".chars().collect::<Vec<_>>(), 0, 3), 2);
        assert_eq!(char_offset(&"x\ny".chars().collect::<Vec<_>>(), 1, 1), 3);
    }
}
