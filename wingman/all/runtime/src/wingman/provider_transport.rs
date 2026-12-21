#[path = "provider_transport/discovery.rs"]
mod discovery;
pub use discovery::{Discovery, discover};
#[cfg(test)]
use discovery::{ListingCache, merge_alias_limits, reconcile_listing, served_context};
#[path = "provider_transport/framing.rs"]
mod framing;
use framing::unlabelled_sse;
use std::collections::HashMap;
use std::future::Future;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
#[cfg(not(target_arch = "wasm32"))]
use std::time::Duration;

use futures_util::future::{AbortHandle, Abortable};
#[cfg(not(target_arch = "wasm32"))]
use reqwest::{Client, Response};
#[cfg(target_arch = "wasm32")]
#[path = "browser_fetch.rs"]
mod browser_fetch;
#[cfg(target_arch = "wasm32")]
use browser_fetch::{Client, Response, client, open};
use serde_json::{Value, json};

use super::settings::{self, Agent, Protocol};
use super::stream::{Assembly, Completion, Delta, Frames, Lines, Reply, decode};

const REPLY_LIMIT: usize = 16 * 1024 * 1024;
const REQUEST_LIMIT: usize = 8 * 1024 * 1024;

struct Task<T> {
    abort: AbortHandle,
    rx: Receiver<Result<T, String>>,
    finished: bool,
}
impl<T> Task<T> {
    fn poll(&mut self) -> Option<Result<T, String>> {
        if self.finished {
            return None;
        }
        let value = match self.rx.try_recv() {
            Ok(value) => value,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err("The provider worker stopped.".into()),
        };
        self.finished = true;
        Some(value)
    }
}
impl<T> Drop for Task<T> {
    fn drop(&mut self) {
        self.abort.abort();
    }
}
#[cfg(not(target_arch = "wasm32"))]
fn spawn<T, F>(ctx: egui::Context, work: F) -> Result<Task<T>, String>
where
    T: Send + 'static,
    F: Future<Output = Result<T, String>> + Send + 'static,
{
    let (tx, rx) = mpsc::sync_channel(1);
    let (abort, registration) = AbortHandle::new_pair();
    let viewport = ctx.viewport_id();
    std::thread::Builder::new()
        .name("craft-wingman".into())
        .spawn(move || {
            let result = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|_| "Cannot start the provider worker.".to_string())
                .and_then(|runtime| {
                    let done = runtime.block_on(Abortable::new(work, registration));
                    runtime.shutdown_timeout(Duration::from_millis(100));
                    done.unwrap_or_else(|_| Err("Request cancelled.".into()))
                });
            let _ = tx.send(result);
            ctx.request_repaint_of(viewport);
        })
        .map_err(|_| "Cannot spawn the provider worker.".to_string())?;
    Ok(Task { abort, rx, finished: false })
}
#[cfg(target_arch = "wasm32")]
fn spawn<T: 'static>(ctx: egui::Context, work: impl Future<Output = Result<T, String>> + 'static) -> Result<Task<T>, String> {
    let (tx, rx) = mpsc::sync_channel(1);
    let (abort, registration) = AbortHandle::new_pair();
    let viewport = ctx.viewport_id();
    wasm_bindgen_futures::spawn_local(async move {
        if let Ok(result) = Abortable::new(work, registration).await {
            let _ = tx.try_send(result);
            ctx.request_repaint_of(viewport);
        }
    });
    Ok(Task { abort, rx, finished: false })
}
pub enum Event {
    FindingFinal { thinking: String, content: String },
    Text(String),
    Thinking(String),
    Done(Result<Reply, String>),
}
#[derive(Default)]
struct Progress {
    finding_final: Option<(String, String)>,
    text: String,
    thinking: String,
}
pub struct Job {
    task: Task<Reply>,
    progress: Arc<Mutex<Progress>>,
}
impl Job {
    pub fn poll(&mut self) -> Option<Event> {
        let mut progress = self.progress.lock().ok()?;
        if let Some((thinking, content)) = progress.finding_final.take() {
            return Some(Event::FindingFinal { thinking, content });
        }
        if !progress.thinking.is_empty() {
            return Some(Event::Thinking(std::mem::take(&mut progress.thinking)));
        }
        if !progress.text.is_empty() {
            return Some(Event::Text(std::mem::take(&mut progress.text)));
        }
        self.task.poll().map(Event::Done)
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn client(a: &Agent) -> Result<Client, String> {
    Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .connect_timeout(Duration::from_secs(10))
        .read_timeout(Duration::from_secs(a.idle_secs))
        .timeout(Duration::from_secs(1800))
        .build()
        .map_err(|_| "Cannot initialize the HTTP client.".into())
}
#[cfg(not(target_arch = "wasm32"))]
async fn open(client: &Client, a: &Agent, url: &str, body: Option<Vec<u8>>) -> Result<Response, String> {
    let req = match body {
        Some(bytes) => client.post(url).header("content-type", "application/json").body(bytes),
        None => client.get(url).timeout(Duration::from_secs(10)),
    };
    req.headers((*a.headers).clone()).send().await.map_err(network_error)
}
fn header_destination(endpoint: &str, url: &str) -> Result<(), String> {
    let parse = |s: &str| url::Url::parse(s).map_err(|_| "Invalid provider URL.");
    let destination = parse(url)?;
    if destination.origin() != parse(endpoint)?.origin() {
        return Err("Provider headers cannot be sent to a different origin.".into());
    }
    let host = destination.host_str().unwrap_or_default().trim_matches(['[', ']']);
    let loopback = host == "localhost" || host.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback());
    if destination.scheme() != "https" && !(destination.scheme() == "http" && loopback) {
        return Err("Use HTTPS to send API keys or custom headers outside loopback.".into());
    }
    Ok(())
}
async fn send(client: &Client, a: &Agent, url: &str, body: Option<Vec<u8>>) -> Result<Response, String> {
    if !a.headers.is_empty() {
        header_destination(&a.endpoint, url)?;
    }
    let r = open(client, a, url, body).await?;
    let status = r.status();
    if status.is_success() {
        Ok(r)
    } else if status.is_redirection() {
        Err(format!("HTTP {}: redirects are disabled. Configure the final API address.", status.as_u16()))
    } else {
        // Response bodies may echo prompts, headers, or keys. Surface the status,
        // never the raw body (or a reqwest error containing its request URL).
        if matches!(status.as_u16(), 400 | 413 | 422)
            && let Ok(raw) = bytes(r, 16 * 1024).await
            && let Ok(body) = serde_json::from_slice::<Value>(&raw)
            && super::stream::context_overflow(&body["error"])
        {
            return Err(super::super::compact::OVERFLOW.into());
        }
        Err(format!("Provider returned HTTP {} {}.", status.as_u16(), status.canonical_reason().unwrap_or("")))
    }
}
#[cfg(not(target_arch = "wasm32"))]
fn network_error(e: reqwest::Error) -> String {
    if e.is_timeout() {
        "Provider timed out.".into()
    } else if e.is_connect() {
        "Cannot connect to the provider; check the URL, server and TLS certificate.".into()
    } else {
        "The provider request could not be completed.".into()
    }
}
#[cfg(not(target_arch = "wasm32"))]
async fn next(r: &mut Response, _remaining: usize) -> Result<Option<impl AsRef<[u8]>>, String> {
    r.chunk().await.map_err(network_error)
}
#[cfg(target_arch = "wasm32")]
use browser_fetch::next;

async fn bytes(mut r: Response, limit: usize) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    while let Some(chunk) = next(&mut r, limit - out.len()).await? {
        let chunk: &[u8] = chunk.as_ref();
        if chunk.len() > limit - out.len() {
            return Err("Provider response exceeds the size limit.".into());
        }
        out.extend_from_slice(chunk);
    }
    Ok(out)
}
fn native_history(messages: &mut [Value]) -> Result<(), String> {
    let mut names = HashMap::new();
    for m in messages {
        if m["role"] == "user" && m["content"].is_array() {
            let parts = std::mem::take(&mut m["content"]);
            let mut text = Vec::new();
            let mut images = Vec::new();
            for part in parts.as_array().ok_or("Expected multimodal content.")? {
                match part["type"].as_str() {
                    Some("text") => text.push(part["text"].as_str().ok_or("Invalid visual caption.")?),
                    Some("image_url") => {
                        let url = part["image_url"]["url"].as_str().ok_or("Missing visual data.")?;
                        let data = url
                            .strip_prefix("data:image/png;base64,")
                            .or_else(|| url.strip_prefix("data:image/jpeg;base64,"))
                            .ok_or("Only local PNG and JPEG data can be sent as visual input.")?;
                        images.push(data);
                    }
                    _ => return Err("Unsupported multimodal input.".into()),
                }
            }
            m["content"] = text.join("\n").into();
            if !images.is_empty() {
                m["images"] = json!(images);
            }
        }
        if let Some(r) = m.as_object_mut().and_then(|o| o.remove("reasoning_content")) {
            m["thinking"] = r;
        }
        if let Some(calls) = m.get_mut("tool_calls").and_then(Value::as_array_mut) {
            for c in calls {
                let id = c["id"].as_str().ok_or("Missing tool call id.")?.to_string();
                let name = c["function"]["name"].as_str().ok_or("Missing tool call name.")?.to_string();
                names.insert(id, name.clone());
                let args = decode(c["function"]["arguments"].as_str().ok_or("Missing tool arguments.")?.as_bytes())?;
                *c = json!({"function":{"name":name,"arguments":args}});
            }
        }
        if m["role"] == "tool" {
            let id = m["tool_call_id"].as_str().ok_or("Missing tool response id.")?;
            let name = names.get(id).ok_or("No preceding function call for this response.")?;
            *m = json!({"role":"tool","tool_name":name,"content":m["content"]});
        }
    }
    Ok(())
}
// This private marker is held only in the in-memory transcript. Preserve reasoning for
// tool continuations that require it, never forward provider state from a different mode.
const THINKING_TAG: &str = "_wingman_thinking";
pub(super) fn prepare_reasoning(messages: &mut [Value], choice: &Value, retain: bool, protocol: Protocol) {
    let off = match protocol {
        Protocol::Completions => choice.as_str() == Some("none"),
        Protocol::Ollama => choice.as_bool() == Some(false),
    };
    let current = messages.iter().rposition(|m| m["role"] == "user").unwrap_or(messages.len());
    for (i, m) in messages.iter_mut().enumerate() {
        if let Some(obj) = m.as_object_mut() {
            let previous = obj.remove(THINKING_TAG);
            obj.remove("_wingman_separate_reasoning");
            if !retain || previous.as_ref() != Some(choice) || (i < current && off) {
                obj.remove("reasoning_content");
            }
        }
    }
}
pub(super) fn payload(a: &Agent, mut messages: Vec<Value>, tools: Vec<Value>) -> Result<Value, String> {
    if !a.supports_images && messages.iter().any(|m| m["content"].as_array().is_some_and(|parts| parts.iter().any(|p| p["type"] == "image_url"))) {
        return Err("Image input is disabled for this model.".into());
    }
    if a.input_token_budget() == 0 {
        return Err("The model's context limit leaves no room for input. Lower max_output_tokens in wingman.json and reload.".into());
    }
    let thinking = a.thinking.wire(a.protocol);
    prepare_reasoning(&mut messages, &thinking, a.retain_reasoning(), a.protocol);
    if a.protocol == Protocol::Ollama {
        native_history(&mut messages)?;
    }
    let mut body = json!({"model":a.model,"messages":messages,"stream":true});
    if a.supports_tools && !tools.is_empty() {
        body["tools"] = Value::Array(tools);
        if a.parallel && a.protocol == Protocol::Completions {
            body["parallel_tool_calls"] = true.into();
        }
    }
    if a.protocol == Protocol::Ollama {
        // Zed documents 4096 as the Ollama default when neither per-model
        // max_tokens nor the provider's context_window is configured.
        let mut options = json!({"num_ctx":a.context_tokens()});
        if let Some(n) = a.output_limit() {
            options["num_predict"] = n.into();
        }
        body["options"] = options;
    } else {
        if let Some(n) = a.output_limit() {
            body[if a.legacy_limit { "max_tokens" } else { "max_completion_tokens" }] = n.into();
        }
    }
    if !thinking.is_null() {
        body[if a.protocol == Protocol::Ollama { "think" } else { "reasoning_effort" }] = thinking;
    }
    Ok(body)
}
// Keep the original request's evidence and settings, not the empty assistant reply.
// This instruction exists on the wire only: no synthetic user turn enters chat history.
pub(super) fn final_only(body: &mut Value) -> Result<(), String> {
    let body = body.as_object_mut().ok_or("Invalid provider request.")?;
    body.remove("tools");
    body.remove("parallel_tool_calls");
    let system = body
        .get_mut("messages")
        .and_then(Value::as_array_mut)
        .and_then(|m| m.first_mut())
        .filter(|m| m["role"] == "system")
        .and_then(|m| m.get_mut("content"));
    let Some(Value::String(prompt)) = system else { return Err("Missing Wingman system message.".into()) };
    prompt.push_str("\nGive the user a final text answer now, using only the information and tool receipts already available. Identify unfinished work. Do not issue or repeat any actions.");
    Ok(())
}

type Projection = Option<(Arc<Mutex<super::super::snap::Cache>>, usize)>;
async fn chat(
    a: Agent,
    messages: Vec<Value>,
    tools: Vec<Value>,
    projection: Projection,
    recover_final: bool,
    notify: impl Fn(Delta<'_>),
    finding_final: impl Fn(),
) -> Result<Reply, String> {
    let native = a.protocol == Protocol::Ollama;
    let url = a.chat_url();
    let mut body = payload(&a, messages, tools)?;
    if a.snap_tool_results
        && a.supports_images
        && let Some((cache, needed)) = projection
    {
        let mut locked = cache.lock().ok();
        let saved = super::super::snap::project_saving(&mut body, native, REQUEST_LIMIT, &a.model, locked.as_deref_mut(), needed);
        if saved < needed {
            return Err(super::super::compact::SNAP_INSUFFICIENT.into());
        }
    }
    let client = client(&a)?;
    let mut recovering = false;
    loop {
        let encoded = serde_json::to_vec(&body).map_err(|_| "Cannot encode the request.")?;
        if encoded.len() > REQUEST_LIMIT {
            return Err("Conversation exceeds the 8 MiB request limit. Start a new thread or attach a smaller range.".into());
        }
        let response = send(&client, &a, &url, Some(encoded)).await?;
        match receive(response, native, a.retain_reasoning(), &notify).await? {
            Completion::Answer(mut reply) => {
                if recovering && !reply.tool_calls.is_empty() {
                    return Err("The final-answer follow-up returned a tool call instead of an answer. No new action was taken.".into());
                }
                if reply.message.get("reasoning_content").is_some() {
                    reply.message[THINKING_TAG] = a.thinking.wire(a.protocol);
                }
                return Ok(reply);
            }
            Completion::MissingFinal if !recover_final => return Err("No handoff arrived; the original conversation was kept.".into()),
            Completion::MissingFinal if recovering => return Err("No final answer arrived after the automatic follow-up.".into()),
            Completion::MissingFinal => {
                final_only(&mut body)?;
                recovering = true;
                finding_final();
            }
        }
    }
}

async fn receive(mut r: Response, native: bool, reasoning: bool, notify: impl Fn(Delta<'_>)) -> Result<Completion, String> {
    #[cfg(not(target_arch = "wasm32"))]
    let content_type = r.headers().get("content-type").and_then(|h| h.to_str().ok()).unwrap_or("");
    #[cfg(target_arch = "wasm32")]
    let content_type = &r.content_type;
    let media = content_type.split(';').next().unwrap_or("").trim();
    let frames = if media.eq_ignore_ascii_case("text/event-stream") {
        Some(Frames::Sse)
    } else if native || media.eq_ignore_ascii_case("application/x-ndjson") || media.eq_ignore_ascii_case("application/ndjson") {
        Some(Frames::JsonLines)
    } else {
        None
    };
    let mut a = Assembly::default();
    let mut size = 0;
    let mut lines = frames.map(|f| Lines::new(f, native));
    let mut raw = Vec::new();
    let mut scanned = 0;
    let mut json = false;
    while let Some(chunk) = next(&mut r, REPLY_LIMIT - size).await? {
        let chunk: &[u8] = chunk.as_ref();
        if chunk.len() > REPLY_LIMIT - size {
            return Err("Provider response exceeds 16 MiB.".into());
        }
        size += chunk.len();
        if let Some(lines) = &mut lines {
            lines.push(chunk, &mut a, &notify)?;
            if lines.done() {
                break;
            }
        } else {
            raw.extend_from_slice(chunk);
            if !json {
                match unlabelled_sse(&raw, &mut scanned) {
                    Some(true) => {
                        let mut detected = Lines::new(Frames::Sse, false);
                        detected.push(&raw, &mut a, &notify)?;
                        raw.clear();
                        let done = detected.done();
                        lines = Some(detected);
                        if done {
                            break;
                        }
                    }
                    Some(false) => json = true,
                    None => {}
                }
            }
        }
    }
    match lines {
        Some(lines) => {
            let done = lines.end(&mut a, &notify)?;
            a.reply(done, reasoning)
        }
        None => {
            a.completion(&decode(&raw)?, &notify)?;
            a.reply(true, reasoning)
        }
    }
}

pub fn start(a: &Agent, messages: Vec<Value>, tools: Vec<Value>, ctx: egui::Context, projection: Projection) -> Result<Job, String> {
    launch(a, messages, tools, ctx, projection, true)
}

fn launch(
    a: &Agent,
    messages: Vec<Value>,
    tools: Vec<Value>,
    ctx: egui::Context,
    projection: Projection,
    recover_final: bool,
) -> Result<Job, String> {
    if a.protocol == Protocol::Completions && !a.completions {
        return Err(format!("{} requires the Responses API. Select a Chat Completions model.", a.name));
    }
    let progress = Arc::new(Mutex::new(Progress::default()));
    let pending = Arc::clone(&progress);
    let retry = Arc::clone(&progress);
    let paint = ctx.clone();
    let viewport = ctx.viewport_id();
    let a = a.clone();
    let repaint = paint.clone();
    let run = chat(
        a,
        messages,
        tools,
        projection,
        recover_final,
        move |delta| {
            if let Ok(mut p) = pending.lock() {
                match delta {
                    Delta::Text(s) => p.text.push_str(s),
                    Delta::Thinking(s) => p.thinking.push_str(s),
                }
            }
            paint.request_repaint_of(viewport);
        },
        move || {
            if let Ok(mut p) = retry.lock() {
                p.finding_final = Some((std::mem::take(&mut p.thinking), std::mem::take(&mut p.text)));
            }
            repaint.request_repaint_of(viewport);
        },
    );
    Ok(Job { task: spawn(ctx, run)?, progress })
}

pub fn summarize(a: &Agent, messages: Vec<Value>, limit: u32, ctx: egui::Context) -> Result<Job, String> {
    let mut a = a.clone();
    a.max_output_tokens = Some(a.max_output_for_summary(limit));
    launch(&a, messages, Vec::new(), ctx, None, false)
}
#[cfg(test)]
#[path = "provider_transport/tests.rs"]
mod vision_tests;
