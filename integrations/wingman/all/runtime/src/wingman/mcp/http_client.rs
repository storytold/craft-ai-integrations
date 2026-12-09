//! Keep HTTP POST bodies bounded across the SDK versions used by the editors.
//! Negotiation, session state, resumed GET streams and shutdown still belong to rmcp.
use std::{collections::HashMap, io, sync::Arc};

use futures_util::{StreamExt, stream};
use http::{HeaderName, HeaderValue, StatusCode, header};
use rmcp::{
    model::{ClientJsonRpcMessage, ClientRequest, ErrorData, ServerJsonRpcMessage},
    transport::{
        common::client_side_sse::BoxedSseResponse,
        streamable_http_client::{StreamableHttpClient, StreamableHttpError, StreamableHttpPostResponse},
    },
};

pub(super) const RESPONSE_LIMIT: usize = 4 * 1024 * 1024;
const ERROR_LIMIT: usize = 16 * 1024;
type Failure = StreamableHttpError<reqwest::Error>;
type Headers = HashMap<HeaderName, HeaderValue>;

#[derive(Clone)]
pub(super) struct BoundedClient(pub(super) reqwest::Client);

fn rejected(message: &'static str) -> Failure {
    Failure::UnexpectedServerResponse(message.into())
}

async fn bounded_body(mut response: reqwest::Response, limit: usize) -> Result<Vec<u8>, Failure> {
    if response.content_length().is_some_and(|n| n > limit as u64) {
        return Err(rejected("MCP response exceeds its size limit."));
    }
    let mut out = Vec::new();
    while let Some(part) = response.chunk().await? {
        if part.len() > limit - out.len() {
            return Err(rejected("MCP response exceeds its size limit."));
        }
        out.extend_from_slice(&part);
    }
    Ok(out)
}

// Count one event before handing bytes to the SSE parser. A CRLF split between
// chunks is one delimiter; comment keepalives are discarded when their line ends.
#[derive(Default)]
struct EventSize {
    retained: usize,
    line: usize,
    comment: bool,
    cr: bool,
}
impl EventSize {
    fn accepts(&mut self, part: &[u8], limit: usize) -> bool {
        for &byte in part {
            let cr = std::mem::replace(&mut self.cr, byte == b'\r');
            if cr && byte == b'\n' {
                continue;
            }
            if matches!(byte, b'\r' | b'\n') {
                if self.line == 0 {
                    self.retained = 0;
                } else if !self.comment {
                    self.retained = self.retained.saturating_add(self.line).saturating_add(1);
                }
                self.line = 0;
            } else {
                if self.line == 0 {
                    self.comment = byte == b':';
                }
                self.line = self.line.saturating_add(1);
            }
            if self.line.saturating_add(self.retained) > limit {
                return false;
            }
        }
        true
    }
}
fn sse(response: reqwest::Response) -> BoxedSseResponse {
    let bytes = stream::try_unfold((response, EventSize::default()), |(mut response, mut size)| async move {
        let Some(chunk) = response.chunk().await.map_err(io::Error::other)? else { return Ok(None) };
        if !size.accepts(&chunk, RESPONSE_LIMIT) {
            return Err(io::Error::other("MCP event exceeds its size limit."));
        }
        Ok(Some((chunk, (response, size))))
    });
    sse_stream::SseStream::from_bytes_stream(bytes).boxed()
}

impl StreamableHttpClient for BoundedClient {
    type Error = reqwest::Error;

    async fn delete_session(&self, uri: Arc<str>, session: Arc<str>, auth: Option<String>, headers: Headers) -> Result<(), Failure> {
        self.0.delete_session(uri, session, auth, headers).await
    }
    async fn get_stream(
        &self,
        uri: Arc<str>,
        session: Option<Arc<str>>,
        last: Option<String>,
        auth: Option<String>,
        headers: Headers,
    ) -> Result<BoxedSseResponse, Failure> {
        self.0.get_stream_with_max_sse_event_size(uri, session, last, auth, headers, RESPONSE_LIMIT).await
    }
    async fn post_message(
        &self,
        uri: Arc<str>,
        message: ClientJsonRpcMessage,
        session: Option<Arc<str>>,
        auth: Option<String>,
        headers: Headers,
    ) -> Result<StreamableHttpPostResponse, Failure> {
        let mut request = self.0.post(uri.as_ref()).header(header::ACCEPT, "text/event-stream, application/json");
        for (k, v) in headers {
            if matches!(k.as_str(), "accept" | "last-event-id" | "mcp-session-id") {
                return Err(Failure::ReservedHeaderConflict(k.to_string()));
            }
            request = request.header(k, v);
        }
        if let Some(id) = &session {
            request = request.header("mcp-session-id", id.as_ref());
        }
        if let Some(auth) = auth {
            request = request.bearer_auth(auth);
        }
        let response = request.json(&message).send().await?;
        let status = response.status();
        if matches!(status, StatusCode::ACCEPTED | StatusCode::NO_CONTENT) {
            return Ok(StreamableHttpPostResponse::Accepted);
        }
        if status == StatusCode::NOT_FOUND && session.is_some() {
            return Err(Failure::SessionExpired);
        }
        if !status.is_success() {
            if status.is_redirection() || matches!(status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) {
                return Err(rejected("The MCP endpoint refused the request."));
            }
            let discovery = matches!(&message, ClientJsonRpcMessage::Request(r) if matches!(r.request, ClientRequest::DiscoverRequest(_)))
                && session.is_none()
                && status.is_client_error();
            let body = match bounded_body(response, ERROR_LIMIT).await {
                Ok(body) => body,
                Err(_) if discovery => Vec::new(),
                Err(error) => return Err(error),
            };
            let error = serde_json::from_slice::<ServerJsonRpcMessage>(&body).ok().and_then(|reply| match reply {
                ServerJsonRpcMessage::Error(e) => Some(e),
                _ => None,
            });
            // Older endpoints reject server/discover with an empty HTTP 4xx.
            // Only a control-plane discovery request gets this fallback, never tools/call.
            if let ClientJsonRpcMessage::Request(r) = &message
                && discovery
            {
                let error = error.map_or_else(|| ErrorData::invalid_request("Server does not support discovery.", None), |e| e.error);
                return Ok(StreamableHttpPostResponse::Json(ServerJsonRpcMessage::error(error, Some(r.id.clone())), None));
            }
            return error
                .filter(|e| matches!(&message, ClientJsonRpcMessage::Request(r) if e.id.as_ref() == Some(&r.id)))
                .map(|e| StreamableHttpPostResponse::Json(ServerJsonRpcMessage::Error(e), None))
                .ok_or_else(|| rejected("The MCP endpoint returned an HTTP error."));
        }
        let is_request = matches!(message, ClientJsonRpcMessage::Request(_));
        if !is_request && response.content_length() == Some(0) {
            return Ok(StreamableHttpPostResponse::Accepted);
        }
        let session = response
            .headers()
            .get("mcp-session-id")
            .map(|v| v.to_str().map(str::to_owned))
            .transpose()
            .map_err(|_| rejected("Invalid MCP session ID."))?;
        let media = response.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("").split(';').next().unwrap_or("").trim();
        if media.eq_ignore_ascii_case("text/event-stream") {
            return Ok(StreamableHttpPostResponse::Sse(sse(response), session));
        }
        if !media.eq_ignore_ascii_case("application/json") {
            return Err(rejected("Expected an MCP JSON or event-stream response."));
        }
        let bytes = bounded_body(response, RESPONSE_LIMIT).await?;
        match serde_json::from_slice(&bytes) {
            Ok(reply) => Ok(StreamableHttpPostResponse::Json(reply, session)),
            Err(_) if !is_request => Ok(StreamableHttpPostResponse::Accepted),
            Err(_) => Err(rejected("Invalid MCP JSON reply.")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{BoundedClient, EventSize, Failure, StreamableHttpClient, StreamableHttpPostResponse};
    use futures_util::StreamExt;
    use serde_json::json;

    async fn fixture(method: &str, reply: &str) -> Result<StreamableHttpPostResponse, Failure> {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let reply = reply.to_owned();
        let server = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut request = [0; 8192];
            assert_ne!(sock.read(&mut request).await.unwrap(), 0);
            sock.write_all(reply.as_bytes()).await.unwrap();
            sock.shutdown().await.unwrap();
        });
        let request = serde_json::from_value(json!({"jsonrpc":"2.0","id":7,"method":method,"params":{}})).unwrap();
        let client = BoundedClient(reqwest::Client::builder().no_proxy().retry(reqwest::retry::never()).build().unwrap());
        let reply = client.post_message(url.into(), request, None, None, Default::default()).await;
        server.await.unwrap();
        reply
    }

    #[test]
    fn http_receipts_are_bounded_before_parsing_and_only_discovery_falls_back() {
        use rmcp::model::ServerJsonRpcMessage;
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
            let json = "HTTP/1.1 200 OK\r\nContent-Type: Application/JSON; charset=utf-8\r\nMcp-Session-Id: test\r\nConnection: close\r\n\r\n{\"jsonrpc\":\"2.0\",\"id\":7,\"result\":{\"tools\":[]}}";
            assert!(matches!(fixture("tools/list", json).await, Ok(StreamableHttpPostResponse::Json(_,Some(id))) if id=="test"));
            let oversized = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 4194305\r\nConnection: close\r\n\r\n";
            assert!(fixture("tools/list", oversized).await.unwrap_err().to_string().contains("size limit"));
            let refused = "HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            assert!(matches!(fixture("server/discover", refused).await, Ok(StreamableHttpPostResponse::Json(ServerJsonRpcMessage::Error(_), None))));
            assert!(fixture("tools/list", refused).await.is_err());
            let oversized_error = "HTTP/1.1 404 Not Found\r\nContent-Length: 16385\r\nConnection: close\r\n\r\n";
            assert!(matches!(fixture("server/discover", oversized_error).await, Ok(StreamableHttpPostResponse::Json(ServerJsonRpcMessage::Error(_), None))));
            assert!(fixture("tools/list", oversized_error).await.is_err());
            for id in ["null", "8", "7"] {
                let reply = format!("HTTP/1.1 400 Bad Request\r\nConnection: close\r\n\r\n{{\"jsonrpc\":\"2.0\",\"id\":{id},\"error\":{{\"code\":-32600,\"message\":\"invalid\"}}}}");
                assert_eq!(fixture("tools/list", &reply).await.is_ok(), id == "7");
            }
            let sse = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\ndata: hello\n\n";
            let StreamableHttpPostResponse::Sse(mut stream, _) = fixture("tools/list", sse).await.unwrap() else { panic!("expected an event stream"); };
            assert!(stream.next().await.unwrap().is_ok());
        });
    }
    #[test]
    fn sse_budget_tracks_events_across_chunks_without_accumulating_heartbeats() {
        let mut s = EventSize::default();
        for part in [b"data:a\r".as_slice(), b"\n\r", b"\ndata:b\n\n", b":alive\n:alive\n"] {
            assert!(s.accepts(part, 8));
        }
        assert!(s.accepts(b"data:123", 8));
        assert!(!s.accepts(b"4", 8));
    }
}
