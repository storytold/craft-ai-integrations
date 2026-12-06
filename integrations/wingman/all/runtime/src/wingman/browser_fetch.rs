//! Browser transport for the same provider envelopes and streaming parser used on desktop.
use js_sys::{Reflect, Uint8Array};
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    AbortController, Headers, ReadableStreamDefaultReader, ReferrerPolicy, RequestCache, RequestCredentials, RequestInit, RequestMode,
    RequestRedirect, Window,
};

use super::Agent;

pub(super) struct Client(Window);

pub(super) fn client(_: &Agent) -> Result<Client, String> {
    web_sys::window().map(Client).ok_or_else(|| "Wingman requires a browser window.".into())
}

struct Timer {
    window: Window,
    handle: i32,
    _callback: Closure<dyn FnMut()>,
}

impl Timer {
    fn arm(window: &Window, controller: &AbortController, seconds: u64) -> Result<Self, String> {
        let c = controller.clone();
        let callback = Closure::wrap(Box::new(move || c.abort()) as Box<dyn FnMut()>);
        let ms = i32::try_from(seconds.saturating_mul(1000)).unwrap_or(i32::MAX);
        let handle = window
            .set_timeout_with_callback_and_timeout_and_arguments_0(callback.as_ref().unchecked_ref(), ms)
            .map_err(|_| "Cannot start the provider deadline.")?;
        Ok(Self { window: window.clone(), handle, _callback: callback })
    }
}

impl Drop for Timer {
    fn drop(&mut self) {
        self.window.clear_timeout_with_handle(self.handle);
    }
}

struct Flight(AbortController);
impl Drop for Flight {
    fn drop(&mut self) {
        self.0.abort();
    }
}

pub(super) struct Response {
    pub(super) content_type: String,
    code: http::StatusCode,
    reader: Option<ReadableStreamDefaultReader>,
    flight: Flight,
    deadline: Timer,
    idle: u64,
}

impl Response {
    pub(super) fn status(&self) -> http::StatusCode {
        self.code
    }
}

fn fetch_error(flight: &Flight) -> String {
    if flight.0.signal().aborted() {
        "Provider timed out.".into()
    } else {
        "Browser could not reach the provider. Check the endpoint, HTTPS and CORS; redirects are not followed.".into()
    }
}

pub(super) async fn open(client: &Client, agent: &Agent, url: &str, body: Option<Vec<u8>>) -> Result<Response, String> {
    let window = &client.0;
    let flight = Flight(AbortController::new().map_err(|_| "This browser does not support cancellable fetch.")?);
    let init = RequestInit::new();
    init.set_mode(RequestMode::Cors);
    init.set_redirect(RequestRedirect::Error);
    init.set_credentials(RequestCredentials::Omit);
    init.set_referrer_policy(ReferrerPolicy::NoReferrer);
    init.set_cache(RequestCache::NoStore);
    init.set_signal(Some(&flight.0.signal()));
    let headers = Headers::new().map_err(|_| "Could not create provider headers.")?;
    let discovery = body.is_none();
    if let Some(encoded) = body {
        init.set_method("POST");
        init.set_body_opt_u8_array(Some(&Uint8Array::from(encoded.as_slice())));
        headers.set("content-type", "application/json").map_err(|_| "Could not set request content type.")?;
    } else {
        init.set_method("GET");
    }
    for (key, value) in agent.headers.iter() {
        headers.set(key.as_str(), value.to_str().map_err(|_| "Invalid provider header.")?).map_err(|_| "Browser rejected a provider header.")?;
    }
    init.set_headers_headers(&headers);
    let deadline = Timer::arm(window, &flight.0, if discovery { 10 } else { 1800 })?;
    let initial_idle = Timer::arm(window, &flight.0, agent.idle_secs)?;
    let response: web_sys::Response = JsFuture::from(window.fetch_with_str_and_init(url, &init))
        .await
        .map_err(|_| fetch_error(&flight))?
        .dyn_into()
        .map_err(|_| "Invalid fetch response.")?;
    drop(initial_idle);
    let code = http::StatusCode::from_u16(response.status()).map_err(|_| "Browser did not expose the provider response.")?;
    let content_type = response.headers().get("content-type").map_err(|_| "Cannot read response headers.")?.unwrap_or_default();
    let reader = response
        .body()
        .map(|s| s.get_reader().dyn_into::<ReadableStreamDefaultReader>())
        .transpose()
        .map_err(|_| "This browser does not support streaming provider replies.")?;
    Ok(Response { content_type, code, reader, flight, deadline, idle: agent.idle_secs })
}

pub(super) async fn next(response: &mut Response, remaining: usize) -> Result<Option<Vec<u8>>, String> {
    let Some(reader) = &response.reader else { return Ok(None) };
    let _idle = Timer::arm(&response.deadline.window, &response.flight.0, response.idle)?;
    let part = JsFuture::from(reader.read()).await.map_err(|_| fetch_error(&response.flight))?;
    let done =
        Reflect::get(&part, &JsValue::from_str("done")).map_err(|_| "Invalid provider stream.")?.as_bool().ok_or("Invalid provider stream.")?;
    if done {
        response.reader = None;
        return Ok(None);
    }
    let data: Uint8Array = Reflect::get(&part, &JsValue::from_str("value"))
        .map_err(|_| "Invalid provider data.")?
        .dyn_into()
        .map_err(|_| "Provider stream did not return bytes.")?;
    if data.length() as usize > remaining {
        return Err("Provider response exceeds the size limit.".into());
    }
    Ok(Some(data.to_vec()))
}
