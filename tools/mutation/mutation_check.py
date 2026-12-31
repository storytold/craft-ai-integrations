"""Deliberate-bug check for the connection, model-source, node-pack, declarative and client crates,
after `sam3_mutation_check.py`.

Each case breaks one safety rule in the source, runs the one test that should notice, and puts the
source back. A case is CAUGHT only if the mutated code compiled and the test run failed; a case that
does not compile counts as NOT CAUGHT (a bad mutant), so every survivor is either a test gap or a
mutant to fix. Cargo runs serially, targeted with -p, honouring CARGO_BUILD_JOBS.

Usage: mutation_check.py <group> [name-substring]. The groups are the keys of `GROUPS` below and are
described in README.md (for example `rt` for the rten engine and `seg` for the selection contract);
an unknown group lists them all.
Saved logs pass through scrub.py so no Windows account name is written. Run it from anywhere;
logs land in tools/mutation/verification/, which is not committed.
"""
import json
import os
import signal
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(Path(__file__).resolve().parent))
from scrub import scrub  # noqa: E402
from outcome import proves_nothing  # noqa: E402

OUT = Path(__file__).resolve().parent / 'verification'
OUT.mkdir(exist_ok=True)
C = 'crates/'
CRLF, LF = '\r\n', '\n'
CONN = C + 'foundation/ai-core/src/connection.rs'
CUSTOM = C + 'foundation/ai-core/src/draft/custom.rs'
DRAFT = C + 'foundation/ai-core/src/draft.rs'
HTTP = C + 'api/ai-openai/src/http.rs'
PROBE_O = C + 'api/ai-openai/src/probe.rs'
CATALOG = C + 'api/ai-openai/src/catalog.rs'
PROBE_C = C + 'app/ai-client/src/manage/probe.rs'
MANAGE = C + 'app/ai-client/src/manage.rs'
FACTORY = C + 'app/ai-client/src/factory.rs'
CHAT = C + 'api/ai-openai/src/chat.rs'
STREAM = C + 'api/ai-openai/src/stream.rs'
JOBS = C + 'api/ai-openai/src/jobs.rs'

PACK = C + 'local/ai-comfy-env/src/source/pack/mod.rs'
PACK_RESOLVE = C + 'local/ai-comfy-env/src/source/pack/resolve.rs'
PACK_INSTALL = C + 'local/ai-comfy-env/src/source/pack/install.rs'
PACK_ARCHIVE = C + 'local/ai-comfy-env/src/source/pack/archive.rs'
HOSTS = C + 'local/ai-comfy-env/src/source/hosts.rs'
FORMAT = C + 'local/ai-comfy-env/src/source/format.rs'
SPEC = C + 'local/ai-comfy-env/src/source/spec.rs'
DOWNLOAD = C + 'local/ai-comfy-env/src/download.rs'
SAM21 = C + 'local/ai-comfyui/src/sam21_session.rs'
DETECTOR = C + 'local/ai-comfyui/src/detector.rs'
CU = 'craft-ai-comfyui'
SCAN = C + 'local/ai-comfy-env/src/scan.rs'
TRANSPORT = C + 'local/ai-comfy-env/src/download/transport.rs'
HF = C + 'local/ai-comfy-env/src/source/resolve/hf.rs'
GH = C + 'local/ai-comfy-env/src/source/resolve/github.rs'
CIV = C + 'local/ai-comfy-env/src/source/resolve/civitai.rs'
API = C + 'local/ai-comfy-env/src/source/resolve/api.rs'
RESOLVE = C + 'local/ai-comfy-env/src/source/resolve/mod.rs'
REGISTRY = C + 'local/ai-comfy-env/src/source/registry.rs'
INSTALL = C + 'local/ai-comfy-env/src/source/install.rs'
LICENCES = C + 'local/ai-comfy-env/src/source/registry/licences.rs'

M = 'craft-ai-core'
O = 'craft-ai-openai'
CL = 'craft-ai-client'
# (name, file, old, new, package, test target, test filter)
U1 = [
    ('header-length-unchecked', CONN, 'if name.is_empty() || name.len() > MAX_KEY_HEADER_BYTES {', 'if false {', M, 'custom_connection', 'header_names_that'),
    ('header-length-loosened', CONN, 'pub const MAX_KEY_HEADER_BYTES: usize = 64;', 'pub const MAX_KEY_HEADER_BYTES: usize = 65;', M, 'custom_connection', 'header_names_that'),
    ('header-chars-unrestricted', CONN, ".all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))", '.all(|_| true)', M, 'custom_connection', 'header_names_that'),
    ('proxy-headers-allowed', CONN, 'if lower.starts_with("proxy-") || lower.starts_with("sec-") {', 'if lower.starts_with("sec-") {', M, 'custom_connection', 'header_names_that'),
    ('transport-headers-allowed', CONN, 'if RESERVED_HEADERS.contains(&lower.as_str()) {', 'if false {', M, 'custom_connection', 'header_names_that'),
    ('stored-header-not-validated', CONN, 'check_key_header(name).map_err(ConnectionError::KeyHeader)?;', 'let _ = name;', M, 'custom_connection', 'stored_file'),
    ('stored-header-without-key-allowed', CONN, 'if self.auth.secret_ref().is_none() {\n                return Err(ConnectionError::KeyHeader(', 'if false {\n                return Err(ConnectionError::KeyHeader(', M, 'custom_connection', 'stored_file'),
    ('form-header-without-key-allowed', CUSTOM, 'if !self.uses_key {', 'if false {', M, 'custom_connection', 'without_a_key'),
    ('form-header-not-trimmed', CUSTOM, 'let name = self.key_header.trim();', 'let name = self.key_header.as_str();', M, 'custom_connection', 'named_header_is_kept'),
    ('form-header-dropped', DRAFT, 'enabled: self.enabled,\n            key_header,\n        };', 'enabled: self.enabled,\n            key_header: None,\n        };', M, 'custom_connection', 'named_header_is_kept'),
    ('edit-loses-header', DRAFT, 'key_header: c.key_header.clone().unwrap_or_default(),', 'key_header: String::new(),', M, 'custom_connection', 'named_header_is_kept'),
    ('custom-test-wrong-provider', CUSTOM, 'self.provider.trim() == "openai-compatible"', 'self.provider.trim() == "openai"', M, 'custom_connection', 'starts_from_the_other'),
    ('custom-billing-assumed-free', C + 'foundation/ai-core/src/draft/presets.rs', 'billing: Billing::Unknown,\n        needs_key: true,\n        note: "Any server that speaks the OpenAI API.",', 'billing: Billing::Free,\n        needs_key: true,\n        note: "Any server that speaks the OpenAI API.",', M, 'custom_connection', 'starts_from_the_other'),
    ('named-key-sent-as-bearer', HTTP, 'Some(name) => (name.clone(), key.expose().to_owned()),', 'Some(_) => ("Authorization".to_owned(), format!("Bearer {}", key.expose())),', O, 'custom', 'named_header_carries'),
    ('named-key-value-prefixed', HTTP, 'Some(name) => (name.clone(), key.expose().to_owned()),', 'Some(name) => (name.clone(), format!("Bearer {}", key.expose())),', O, 'custom', 'named_header_carries'),
    ('redirects-followed', HTTP, '.max_redirects(0)', '.max_redirects(5)', O, 'custom', 'redirect_never_carries'),
    ('error-text-not-redacted', HTTP, 'let mut e = scrub(AiError::new(kind, message), key);', 'let mut e = AiError::new(kind, message);', O, 'custom', 'echoes_a_named_key'),
    ('list-cut-disabled', PROBE_O, 'if ids.len() >= MAX_LISTED && !ids.contains(id) {', 'if false {', O, 'custom', 'huge_list'),
    ('list-cut-off-by-one', PROBE_O, 'if ids.len() >= MAX_LISTED && !ids.contains(id) {', 'if ids.len() > MAX_LISTED && !ids.contains(id) {', O, 'custom', 'huge_list'),
    ('list-keeps-unusable-ids', PROBE_O, '.filter(|id| ModelId::new(*id).is_ok());', '.filter(|_| true);', O, 'custom', 'raw_list_keeps'),
    ('list-error-unreadable', PROBE_O, "the server's reply has no model list (expected", "the server's reply is odd (expected", O, 'custom', 'without_a_data_list'),
    ('declared-chat-gets-features', CATALOG, 'Kind::Chat => plain_text_spec(),', 'Kind::Chat => text_spec(),', O, 'custom', 'declared_chat_model'),
    ('declared-image-many-outputs', CATALOG, 'Kind::ImageGenerate => generate_spec(1),', 'Kind::ImageGenerate => generate_spec(10),', O, 'custom', 'image_kinds_map'),
    ('declared-inpaint-without-mask', CATALOG, 'Kind::ImageInpaint => edit_spec("image.inpaint", 1, 0),', 'Kind::ImageInpaint => edit_spec("image.edit", 1, 0),', O, 'custom', 'image_kinds_map'),
    ('declared-nothing-accepted', CATALOG, 'if specs.is_empty() || specs.len() != kinds.len() {', 'if specs.len() != kinds.len() {', O, 'custom', 'nothing_is_declared'),
    ('declared-repeats-kept', CATALOG, 'kinds.sort();\n    kinds.dedup();\n    let specs', 'kinds.sort();\n    let specs', O, 'custom', 'image_kinds_map'),
    ('declared-order-unfixed', CATALOG, 'kinds.sort();\n    kinds.dedup();\n    let specs', 'kinds.dedup();\n    let specs', O, 'custom', 'image_kinds_map'),
    ('control-request-carries-key', PROBE_C, 'match list_models(&config) {', 'match list_models(&keyed) {', CL, 'custom', 'control_request_none'),
    ('key-credited-on-any-failure', PROBE_C, 'Err(e) if e.kind == ErrorKind::Auth => confirmed.push(Confirmed::KeyAccepted),', 'Err(_) => confirmed.push(Confirmed::KeyAccepted),', CL, 'custom', 'fails_for_another_reason'),
    ('open-server-credited', PROBE_C, 'Ok(_) => unconfirmed.push(Unconfirmed::KeyNotEnforced),', 'Ok(_) => {}', CL, 'custom', 'answers_without_the_key'),
    ('capabilities-forgotten', PROBE_C, 'let mut unconfirmed = vec![Unconfirmed::Capabilities];', 'let mut unconfirmed = vec![];', CL, 'custom', 'probe_confirms'),
    ('billing-always-unconfirmed', PROBE_C, 'if connection.billing == Billing::Unknown {', 'if true {', CL, 'custom', 'stated_billing'),
    ('billing-never-unconfirmed', PROBE_C, 'if connection.billing == Billing::Unknown {', 'if false {', CL, 'custom', 'probe_confirms'),
    ('cut-list-not-reported', PROBE_C, 'if listing.truncated {', 'if false {', CL, 'custom', 'cut_list'),
    ('probe-ignores-header-name', PROBE_C, 'config = config.with_key_header(name.clone());', 'let _ = name;', CL, 'custom', 'probe_confirms'),
    ('declared-repeats-allowed', PROBE_C, 'if !seen.insert(choice.id.as_str()) {', 'if !seen.insert(choice.id.as_str()) && false {', CL, 'custom', 'declared_models_are_checked'),
    ('declared-limit-loosened', PROBE_C, 'pub const MAX_DECLARED: usize = 200;', 'pub const MAX_DECLARED: usize = 201;', CL, 'custom', 'declared_models_are_checked'),
    ('declared-limit-unchecked', PROBE_C, 'if choices.len() > MAX_DECLARED {', 'if false {', CL, 'custom', 'declared_models_are_checked'),
    ('test-replaces-declared-models', MANAGE, 'if remember && report.probe.is_none() {', 'if remember {', CL, 'custom', 'never_replaces_declared'),
    ('factory-drops-header', FACTORY, 'config.key_header = connection.key_header.clone();', 'config.key_header = None;', CL, 'custom', 'named_header_from_the_saved'),
    # C5 of the 2026-10-17 audit: a streamed reply is bounded twice - by the bytes it may keep
    # (stream.rs, the same total as a whole reply) and by the events one job may hold unpollled
    # (jobs.rs) - and the worker stops reading a stream whose job is dead.
    ('stream-total-unchecked', STREAM, 'if self.kept() > self.cap {', 'if false {', O, 'lib', 'past_its_total'),
    ('stream-total-cap-unlimited', STREAM, 'cap: MAX_STREAM_TOTAL,', 'cap: usize::MAX,', O, 'lib', 'past_its_total'),
    ('event-backlog-unchecked', JOBS, 'if g.events.len() >= MAX_EVENTS {', 'if false {', O, 'lib', 'backlog_past_the_cap'),
    ('event-backlog-cap-loosened', JOBS, 'const MAX_EVENTS: usize = 65_536;', 'const MAX_EVENTS: usize = 65_537;', O, 'lib', 'backlog_past_the_cap'),
    ('event-backlog-kept-on-failure', JOBS, 'g.events.clear();\n            return;', 'return;', O, 'lib', 'backlog_past_the_cap'),
    ('dead-cell-still-read', JOBS, 'if cell.is_terminal() {', 'if false {', O, 'provider', 'unpolled_firehose'),
]

E = 'craft-ai-comfy-env'
U3 = [
    ('host-suffix-by-text', HOSTS, 'host.len() > rest.len() + 1 && host.ends_with(&format!(".{rest}"))', 'host.ends_with(rest)', E, 'source_basics', 'host_pattern_matches'),
    ('host-exact-by-suffix', HOSTS, 'None => host == pattern,', 'None => host.ends_with(&pattern),', E, 'source_basics', 'host_pattern_matches'),
    ('subdomain-pattern-matches-apex', HOSTS, 'host.len() > rest.len() + 1 && host.ends_with(&format!(".{rest}"))', 'host == rest || host.ends_with(&format!(".{rest}"))', E, 'source_basics', 'host_pattern_matches'),
    ('github-gets-a-token-host', HOSTS, 'download: &["api.github.com", "github.com", ".githubusercontent.com"],\n                token_host: None,', 'download: &["api.github.com", "github.com", ".githubusercontent.com"],\n                token_host: Some("github.com"),', E, 'source_basics', 'names_its_own_hosts'),
    ('github-release-api-host-missing', HOSTS, 'download: &["api.github.com", "github.com", ".githubusercontent.com"],', 'download: &["github.com", ".githubusercontent.com"],', E, 'lib', 'github_release_api_uses_the_default_host'),
    ('github-release-api-host-widened', HOSTS, 'download: &["api.github.com", "github.com", ".githubusercontent.com"],', 'download: &[".github.com", "github.com", ".githubusercontent.com"],', E, 'lib', 'github_release_api_does_not_trust'),
    ('hugging-face-token-host-widened', HOSTS, 'download: &["huggingface.co", ".huggingface.co", ".hf.co"],\n                token_host: Some("huggingface.co"),', 'download: &["huggingface.co", ".huggingface.co", ".hf.co"],\n                token_host: Some(".hf.co"),', E, 'source_basics', 'names_its_own_hosts'),
    ('pickle-runs-no-code', FORMAT, 'self == Self::Pickle', 'false', E, 'source_basics', 'extension_and_pickle'),
    ('bin-not-pickle', FORMAT, '"ckpt" | "pt" | "pth" | "bin" | "pkl" | "pickle"', '"ckpt" | "pt" | "pth" | "pkl" | "pickle"', E, 'source_basics', 'extension_and_pickle'),
    ('zip-not-sniffed', FORMAT, 'if head.starts_with(b"PK\\x03\\x04") ||', 'if false ||', E, 'source_basics', 'bytes_are_read'),
    ('safetensors-header-unbounded', FORMAT, '<= MAX_SAFETENSORS_HEADER', '<= u64::MAX', E, 'source_basics', 'bytes_are_read'),
    ('mislabel-unchecked', FORMAT, 'Self::Safetensors | Self::Gguf if found != claims =>', 'Self::Safetensors | Self::Gguf if false =>', E, 'source_basics', 'what_its_name_says'),
    ('onnx-pickle-allowed', FORMAT, 'Self::Onnx if found != Self::Unknown =>', 'Self::Onnx if false =>', E, 'source_basics', 'what_its_name_says'),
    ('plain-http-accepted', SPEC, '"http" => return Err(SpecError::Insecure),', '"http" => {}', E, 'source_basics', 'could_point_somewhere'),
    ('user-info-accepted', SPEC, 'if !url.username().is_empty() || url.password().is_some() {', 'if false {', E, 'source_basics', 'could_point_somewhere'),
    ('host-matched-by-suffix', SPEC, 'Some("huggingface.co") => hugging_face(&parts),', 'Some(h) if h.ends_with("huggingface.co") => hugging_face(&parts),', E, 'source_basics', 'could_point_somewhere'),
    ('path-not-decoded', SPEC, 'let decoded = percent_decode_str(piece)\n                .decode_utf8()\n                .map_err(|_| SpecError::BadName)?;', 'let decoded = std::borrow::Cow::Borrowed(piece);', E, 'source_basics', 'could_point_somewhere'),
    ('dotfiles-accepted', SPEC, '&& !segment.starts_with(\'.\')', '&& true', E, 'source_basics', 'could_point_somewhere'),
    ('path-characters-unchecked', SPEC, '.any(|c| c.is_control() || "/\\\\:*?\\"<>|".contains(c))', '.any(|_| false)', E, 'source_basics', 'could_point_somewhere'),
    ('local-parent-dir-accepted', SPEC, 'if path.components().any(|c| c == Component::ParentDir) {\n            return Err(SpecError::BadName);\n        }\n        return Ok(SourceSpec::Local', 'if false {\n            return Err(SpecError::BadName);\n        }\n        return Ok(SourceSpec::Local', E, 'source_basics', 'absolute_path'),
    ('revision-unchecked', SPEC, 'if !revision_ok(revision) {', 'if false {', E, 'source_basics', 'could_point_somewhere'),
    ('download-hosts-unchecked', TRANSPORT, 'if !allowed.iter().any(|pattern| host_matches(pattern, host)) {', 'if false {', E, 'download_sources', 'allowed_hosts'),
    ('size-probe-asks-for-more', TRANSPORT, 'Some("bytes=0-0".to_owned())', 'Some("bytes=0-1".to_owned())', E, 'download_sources', 'one_byte_range'),
    ('size-probe-accepts-zero', TRANSPORT, '.filter(|s| *s > 0)', '.filter(|_| true)', E, 'download_sources', 'one_byte_range'),
    # The original oversized-part bug recursed until the stack gave out; that shape aborts the
    # test binary before it can print a summary, so the two halves are pinned separately: the
    # discarded clear failure (caught by the read-only-folder test on Unix) and the missing
    # size reset (caught by the throw-away-and-start-again test everywhere).
    ('download-unclearable-part-discarded', DOWNLOAD, 'std::fs::remove_file(part).map_err(|_| {\n                AiError::new(\n                    ErrorKind::Internal,\n                    "could not clear the oversized unfinished download; delete the .part file manually or check the model folder",\n                )\n            })?;\n            have = 0;', 'let _ = std::fs::remove_file(part);\n            have = 0;', E, 'download', 'read_only_folder'),
    ('download-part-size-not-reset', DOWNLOAD, '})?;\n            have = 0;\n        }', '})?;\n        }', E, 'download', 'bigger_than_the_model'),
    ('commit-not-required', HF, '.filter(|s| is_hex(s, 40) && s.bytes().all(|b| !b.is_ascii_uppercase()))', '.filter(|_| true)', E, 'source_resolve', 'asked_file_are_refused'),
    ('lfs-size-mismatch-ignored', HF, '.is_some_and(|s| s != size)', '.is_some_and(|s| s == 0)', E, 'source_resolve', 'host_got_wrong'),
    ('lfs-checksum-unchecked', HF, '.filter(|o| is_hex(o, 64))', '.filter(|_| true)', E, 'source_resolve', 'host_got_wrong'),
    ('gated-ignored', HF, 'Some(Value::String(mode)) => mode != "false",', 'Some(Value::String(_)) => false,', E, 'source_resolve', 'gated_repo_needs'),
    ('gate-alone-needs-no-acceptance', HF, 'accept_required: gated || licence_needs_accepting(&licence_name),', 'accept_required: licence_needs_accepting(&licence_name),', E, 'source_resolve', 'gated_repo_needs'),
    ('directory-accepted-as-file', HF, '&& e.get("type").and_then(Value::as_str) == Some("file")', '&& true', E, 'source_resolve', 'asked_file_are_refused'),
    ('other-path-accepted', HF, 'e.get("path").and_then(Value::as_str) == Some(file)', 'true', E, 'source_resolve', 'asked_file_are_refused'),
    ('token-sent-to-any-host', API, '.is_some_and(|t| host_matches(&t, host))', '.is_some()', E, 'source_resolve', 'token_goes_only'),
    ('listing-host-unchecked', API, 'if !allowed.iter().any(|pattern| host_matches(pattern, host)) {', 'if false {', E, 'source_resolve', 'obey_the_hosts'),
    ('listing-reply-unbounded', API, 'if bytes.len() as u64 > MAX_REPLY_BYTES {', 'if false {', E, 'source_resolve', 'enormous_reply'),
    ('listing-follows-redirects', API, '.max_redirects(0)', '.max_redirects(5)', E, 'source_resolve', 'redirect_from_the_host'),
    ('unfinished-asset-accepted', GH, 'if entry.get("state").and_then(Value::as_str) != Some("uploaded") {', 'if false {', E, 'source_resolve', 'missing_or_unfinished'),
    ('other-digest-algorithm-accepted', GH, '.and_then(|d| d.strip_prefix("sha256:"))', '.and_then(|d| d.split_once(\':\').map(|x| x.1))', E, 'source_resolve', 'without_a_usable_digest'),
    ('civitai-size-crosscheck-removed', CIV, 'if (exact as f64 - approximate).abs() > 2048.0_f64.max(exact as f64 / 100.0) {', 'if false {', E, 'source_resolve', 'pickle_file_is_flagged'),
    ('civitai-download-path-unchecked', CIV, 'u.path().starts_with(DOWNLOAD_PATH)\n                && u.host_str()', 'true\n                && u.host_str()', E, 'source_resolve', 'pickle_file_is_flagged'),
    ('civitai-checksum-unchecked', CIV, 'Some(Value::String(hex)) if is_hex(hex, 64) =>', 'Some(Value::String(hex)) =>', E, 'source_resolve', 'pickle_file_is_flagged'),
    ('civitai-name-unchecked', CIV, '.filter(|n| plain_name(n))', '.filter(|_| true)', E, 'source_resolve', 'pickle_file_is_flagged'),
    ('unsupported-type-resolved', RESOLVE, '&& Format::from_name(name) == Format::Unknown\n        {\n            return Err(unsupported(name));', '&& false\n        {\n            return Err(unsupported(name));', E, 'source_resolve', 'unsupported_file_type'),
    ('directory-taken-as-local-file', RESOLVE, 'if !meta.is_file() {', 'if false {', E, 'source_resolve', 'this_computer_is_described'),
    ('licence-record-ignores-version', LICENCES, '&& self.pin == c.pin\n', '\n', E, 'source_install', 'licence_is_accepted_once'),
    ('licence-record-ignores-link', LICENCES, '&& self.url == c.licence.url\n', '\n', E, 'source_install', 'licence_is_accepted_once'),
    ('licence-record-ignores-kind', LICENCES, 'self.kind == c.kind\n', 'true\n', E, 'source_install', 'licence_is_accepted_once'),
    ('local-files-share-a-licence', LICENCES, '&& (c.kind != SourceKind::Local || self.filename.as_deref() == Some(&c.filename))', '', E, 'source_install', 'copied_and_the_original'),
    ('pickle-consent-ignored', INSTALL, 'if needs.pickle && !consents.pickle {', 'if false {', E, 'source_install', 'pickle_formats_are_refused'),
    ('licence-consent-ignored', INSTALL, 'if needs.licence\n', 'if false\n', E, 'source_install', 'licence_is_accepted_once'),
    ('unverified-consent-ignored', INSTALL, 'if needs.unverified && !consents.unverified {', 'if false {', E, 'source_install', 'no_published_checksum'),
    ('gated-without-token-allowed', INSTALL, 'if needs.token && !has_token {', 'if false {', E, 'source_install', 'gated_file_needs'),
    ('existing-file-overwritten', INSTALL, 'if std::fs::symlink_metadata(target_dir.join(&candidate.filename)).is_ok() {', 'if false {', E, 'source_install', 'never_overwritten'),
    ('space-margin-dropped', INSTALL, 'let needed = candidate.size_bytes.saturating_add(MARGIN_BYTES);', 'let needed = candidate.size_bytes;', E, 'source_install', 'disk_space_is_checked'),
    ('space-boundary-off-by-one', INSTALL, 'available < needed', 'available <= needed', E, 'source_install', 'disk_space_is_checked'),
    ('space-reads-the-roomier-folder', INSTALL, '.min();', '.max();', E, 'source_install', 'both_the_staging'),
    ('size-limit-loosened', INSTALL, 'candidate.size_bytes > MAX_FILE_BYTES', 'candidate.size_bytes > MAX_FILE_BYTES + 1', E, 'source_install', 'absurd_size'),
    ('empty-file-accepted', INSTALL, 'candidate.size_bytes == 0 ||', '', E, 'source_install', 'absurd_size'),
    ('format-bytes-unread', INSTALL, 'Format::check(name, &head).map_err(|problem| {', 'Ok::<Format, FormatProblem>(Format::from_name(name)).map_err(|problem| {', E, 'source_install', 'pickle_bytes_under_a_safe_name'),
    ('disguised-file-kept-in-staging', INSTALL, 'let _ = std::fs::remove_file(&staged_file);\n                return Err(refusal);', 'return Err(refusal);', E, 'source_install', 'pickle_bytes_under_a_safe_name'),
    ('observed-called-published', INSTALL, 'Ok((observed, Checksum::Observed))', 'Ok((observed, Checksum::Published))', E, 'source_install', 'no_published_checksum'),
    ('staging-shared-between-sources', INSTALL, 'self.staging.join(name)', 'self.staging.clone()', E, 'source_install', 'do_not_share_a_partial'),
    ('staged-leftover-trusted', INSTALL, '        let _ = std::fs::remove_file(&staged_file);\n\n        let (digest', '        let (digest', E, 'source_install', 'leftover_file_in_staging'),
    ('local-copy-size-unchecked', INSTALL, 'if size != candidate.size_bytes {', 'if false {', E, 'source_install', 'copied_and_the_original'),
    ('folder-unchecked', INSTALL, 'let target_dir = self.comfy.models_dir_for(folder).ok_or(Refusal::Folder)?;', 'let target_dir = self.comfy.base.join("models").join(folder);', E, 'source_install', 'cannot_leave_the_models'),
    ('settings-hosts-not-passed-on', C + 'local/ai-comfy-env/src/source/settings.rs', 'allowed_hosts: Some(self.download_hosts(kind)),', 'allowed_hosts: None,', E, 'source_install', 'reach_the_downloader'),
    ('registry-overwrites-damage', REGISTRY, 'serde_json::from_str(&text).map_err(|_| unreadable())', 'Ok(serde_json::from_str(&text).unwrap_or_default())', E, 'source_install', 'read_with_care'),
    ('bundle-path-allows-dot-names', DOWNLOAD, "&& !part.starts_with('.')", '&& true', E, 'download', 'file_names_that_could_escape'),
    ('bundle-path-depth-unbounded', DOWNLOAD, 'if parts.len() > 3 {', 'if parts.len() > 3000 {', E, 'download', 'file_names_that_could_escape'),
    ('bundle-path-allows-empty-parts', DOWNLOAD, '!part.is_empty()', 'true', E, 'download', 'file_names_that_could_escape'),
    ('bundle-parent-link-followed', DOWNLOAD, 'if !actual.starts_with(&root) {', 'if false {', E, 'download', 'links_outside_the_destination'),
    ('scan-lists-huge-text-files', SCAN, 'meta.len() <= SMALL_FILE_LIMIT', 'true', E, 'detect', 'the_scan_lists'),
    ('scan-ignores-bundle-config-files', SCAN, 'const SMALL_EXTENSIONS: &[&str] = &["json", "py", "txt"];', 'const SMALL_EXTENSIONS: &[&str] = &[];', E, 'detect', 'the_scan_lists'),
    ('model-paths-file-size-unchecked', C + 'local/ai-comfy-env/src/detect.rs', 'if !meta.is_file() || meta.len() > MAX_CONFIG_BYTES {', 'if !meta.is_file() {', E, 'detect', 'a_model_paths_file_that_cannot_be_used_adds_nothing'),
    ('model-paths-file-cap-unchecked', C + 'local/ai-comfy-env/src/detect.rs', 'if self.model_dirs.len() < MAX_EXTRA_DIRS && !self.model_dirs.contains(&entry) {', 'if !self.model_dirs.contains(&entry) {', E, 'detect', 'the_folder_cap_counts'),
]
# `..` is also stopped by the trailing-dot rule, so this mutant lifts both checks for `..` alone.
DOT_DOT_OLD = """if part.is_empty() || part == "." || part == ".." || part.len() > 255 {
        return false;
    }
    if part.ends_with('.') || part.ends_with(' ') {"""
DOT_DOT_NEW = """if part.is_empty() || part.len() > 255 {
        return false;
    }
    if (part.ends_with('.') && part != "..") || part.ends_with(' ') {"""
U4 = [
    ('pack-plain-http-accepted', PACK, '"http" => return Err(SpecError::Insecure),', '"http" => {}', E, 'nodepack', 'not_a_plain_https'),
    ('pack-user-info-accepted', PACK, 'if !url.username().is_empty() || url.password().is_some() {', 'if false {', E, 'nodepack', 'not_a_plain_https'),
    ('pack-any-host-accepted', PACK, 'if url.host_str() != Some("github.com") || url.port().is_some() {', 'if url.port().is_some() {', E, 'nodepack', 'not_a_plain_https'),
    ('pack-port-accepted', PACK, 'if url.host_str() != Some("github.com") || url.port().is_some() {', 'if url.host_str() != Some("github.com") {', E, 'nodepack', 'not_a_plain_https'),
    ('pack-ref-unchecked', PACK, 'if reference.is_some_and(|r| !revision_ok(r)) {', 'if false {', E, 'nodepack', 'not_a_plain_https'),
    ('pack-names-unchecked', PACK, 'if !simple_name(owner) || !simple_name(repo) {', 'if false {', E, 'nodepack', 'not_a_plain_https'),
    ('pack-private-repo-allowed', PACK_RESOLVE, 'if info.get("private").and_then(Value::as_bool) != Some(false) {', 'if false {', E, 'nodepack', 'private_repository'),
    ('pack-commit-unchecked', PACK_RESOLVE, '.filter(|s| is_hex(s, 40) && s.bytes().all(|b| !b.is_ascii_uppercase()))', '.filter(|_| true)', E, 'nodepack', 'private_repository'),
    ('pack-subject-unclean', PACK_RESOLVE, 'let clean: String = line.chars().filter(|c| !c.is_control()).take(120).collect();', 'let clean: String = line.chars().take(120).collect();', E, 'nodepack', 'one_short_clean_line'),
    ('pack-subject-unbounded', PACK_RESOLVE, '.take(120)', '.take(1200)', E, 'nodepack', 'one_short_clean_line'),
    ('pack-archive-unpinned', PACK_RESOLVE, '&format!("{sha}.tar.gz")', '&format!("{}.tar.gz", spec.reference.as_deref().unwrap_or("main"))', E, 'nodepack', 'pinned_to_a_commit'),
    ('pack-commit-not-compared', PACK_RESOLVE, 'if !matches!(comparison.status.as_str(), "behind" | "identical") {', 'if false {', E, 'nodepack_commit', 'does_not_contain'),
    ('pack-commit-ahead-accepted', PACK_RESOLVE, '"behind" | "identical"', '"behind" | "identical" | "ahead" | "diverged"', E, 'nodepack_commit', 'does_not_contain'),
    ('pack-every-ref-trusted', PACK_RESOLVE, 'Some(r) => names_own_ref(', 'Some(r) => r.is_empty() || !r.is_empty() || names_own_ref(', E, 'nodepack_commit', 'other_spelling'),
    ('pack-ref-sha-unchecked', PACK_RESOLVE, '&& target.get("sha").and_then(Value::as_str) == Some(sha)', '', E, 'nodepack_commit', 'points_at_another_commit'),
    ('pack-ref-lookup-error-ignored', PACK_RESOLVE, 'api.get_if_found(SourceKind::NodePack, &address, token)? else {', 'api.get_if_found(SourceKind::NodePack, &address, token).ok().flatten() else {', E, 'nodepack_commit', 'failed_branch_lookup'),
    ('pack-tag-not-peeled', PACK_RESOLVE, 'for _ in 0..MAX_TAG_DEPTH {', 'for _ in 0..0 {', E, 'nodepack_commit', 'need_no_comparison'),
    ('pack-compare-overflow-accepted', API, 'if limited.limit() == 0 {', 'if false {', E, 'nodepack_commit', 'longer_than_the_limit'),
    ('pack-compare-read-small', PACK_RESOLVE, 'const MAX_COMPARE_BYTES: u64 = 32 * 1024 * 1024;', 'const MAX_COMPARE_BYTES: u64 = 2 * 1024 * 1024;', E, 'nodepack_commit', 'long_comparison'),
    ('pack-consent-for-any-commit', PACK_INSTALL, 'if !consent.is_some_and(|c| c.commit == candidate.commit) {', 'if consent.is_none() {', E, 'nodepack', 'consent_to_run_code'),
    ('pack-consent-not-needed', PACK_INSTALL, 'if !consent.is_some_and(|c| c.commit == candidate.commit) {', 'if false {', E, 'nodepack', 'consent_to_run_code'),
    ('pack-folder-checked-after-download', PACK_INSTALL, 'if std::fs::symlink_metadata(&target).is_ok() {\n            return Err(PackError::Refused(PackRefusal::FolderTaken));\n        }\n        if cancel', 'if false {\n            return Err(PackError::Refused(PackRefusal::FolderTaken));\n        }\n        if cancel', E, 'nodepack', 'existing_folder_is_never'),
    ('pack-staging-kept-on-refusal', PACK_INSTALL, 'let _ = std::fs::remove_dir_all(&stage);\n                return Err(e);', 'return Err(e);', E, 'nodepack_archive', 'hostile_archives'),
    ('pack-requirements-not-flagged', PACK_INSTALL, '.any(|n| n == "requirements.txt")', '.any(|n| n == "requirements.tx")', E, 'nodepack', 'unpacked_exactly_as_shipped'),
    ('pack-install-script-not-flagged', PACK_INSTALL, '.any(|n| n == "install.py" || n == "setup.py")', '.any(|n| n == "setup.py")', E, 'nodepack', 'unpacked_exactly_as_shipped'),
    ('pack-removes-what-it-did-not-install', PACK_INSTALL, 'if !self.registry.packs()?.iter().any(|p| p.folder == folder) {', 'if false {', E, 'nodepack', 'recorded_pack_can_be_removed'),
    ('pack-follows-links-on-removal', PACK_INSTALL, 'Ok(meta) if meta.file_type().is_symlink() => {', 'Ok(meta) if false => {', E, 'nodepack', 'folder_that_is_a_link'),
    ('archive-links-and-devices-accepted', PACK_ARCHIVE, "b'0' | 0 | b'5' => {}", "b'0' | 0 | b'5' | b'1' | b'2' | b'3' => {}", E, 'nodepack_archive', 'hostile_archives'),
    ('archive-dot-dot-accepted', PACK_ARCHIVE, DOT_DOT_OLD, DOT_DOT_NEW, E, 'nodepack_archive', 'hostile_archives'),
    ('archive-backslash-accepted', PACK_ARCHIVE, r'"\\:<>\"|?*".contains(c)', r'":<>\"|?*".contains(c)', E, 'nodepack_archive', 'hostile_archives'),
    ('archive-drive-letter-accepted', PACK_ARCHIVE, r'"\\:<>\"|?*".contains(c)', r'"\\<>\"|?*".contains(c)', E, 'nodepack_archive', 'hostile_archives'),
    ('archive-device-names-accepted', PACK_ARCHIVE, '!RESERVED.contains(&stem.as_str())', 'true', E, 'nodepack_archive', 'hostile_archives'),
    ('archive-trailing-dot-accepted', PACK_ARCHIVE, "if part.ends_with('.') || part.ends_with(' ') {", 'if false {', E, 'nodepack_archive', 'hostile_archives'),
    ('archive-case-duplicates-accepted', PACK_ARCHIVE, 'Entry::Occupied(_) => Err(same_in_any_case()),', 'Entry::Occupied(_) => Ok(()),', E, 'nodepack_archive', 'hostile_archives'),
    ('archive-case-folders-accepted', PACK_ARCHIVE, 'Entry::Occupied(_) => return Err(same_in_any_case()),', 'Entry::Occupied(_) => {}', E, 'nodepack_archive', 'hostile_archives'),
    ('archive-case-folders-compared-whole', PACK_ARCHIVE, 'let path = parts[..end].join("/");', 'let path = parts[..end].join("/").to_lowercase();', E, 'nodepack_archive', 'hostile_archives'),
    ('archive-second-top-folder-accepted', PACK_ARCHIVE, 'Some(_) => return Err(unsafe_archive("the archive has more than one top folder")),', 'Some(_) => {}', E, 'nodepack_archive', 'hostile_archives'),
    ('archive-checksum-unchecked', PACK_ARCHIVE, 'if sum == stored {', 'if true {', E, 'nodepack_archive', 'hostile_archives'),
    ('archive-entry-limit-unchecked', PACK_ARCHIVE, 'if entries > limits.max_entries {', 'if false {', E, 'nodepack_archive', 'size_limits'),
    ('archive-size-limits-unchecked', PACK_ARCHIVE, 'if size > limits.max_file || bytes.saturating_add(size) > limits.max_expanded {', 'if false {', E, 'nodepack_archive', 'size_limits'),
    ('archive-pax-size-accepted', PACK_ARCHIVE, '"size" | "linkpath" => {', '"linkpath" => {', E, 'nodepack_archive', 'hostile_archives'),
    ('archive-empty-accepted', PACK_ARCHIVE, 'if files == 0 {', 'if false {', E, 'nodepack_archive', 'hostile_archives'),
    ('download-body-unbounded', TRANSPORT, 'if bytes.len() as u64 > max_bytes {', 'if false {', E, 'download_sources', 'only_up_to_its_limit'),
]

CF = 'craft-ai-comfyui'
CF_OUT = C + 'local/ai-comfyui/src/output.rs'
CF_IN = C + 'local/ai-comfyui/src/input.rs'
CF_PROV = C + 'local/ai-comfyui/src/provider.rs'
CF_FLOW = C + 'local/ai-comfyui/src/workflow.rs'
UPLOAD_ORDER_OLD = """let source = self.read_role(request, InputRole::Source)?;
            let mask = self.read_role(request, InputRole::Mask)?;
            let source = self.upload(InputRole::Source, &source)?;
            let mask = self.upload(InputRole::Mask, &mask)?;"""
UPLOAD_ORDER_NEW = """let source = self.read_role(request, InputRole::Source)?;
            let source = self.upload(InputRole::Source, &source)?;
            let mask = self.read_role(request, InputRole::Mask)?;
            let mask = self.upload(InputRole::Mask, &mask)?;"""
MASK_JPEG_OLD = """|| (role == InputRole::Source
                                && h.media_type.as_str() == "image/jpeg") => {}"""
MASK_JPEG_NEW = """|| h.media_type.as_str() == "image/jpeg" => {}"""
START_IMAGE_OLD = """let source = self.read_role(request, InputRole::Source)?;
            let source = self.upload(InputRole::Source, &source)?;"""
# A video workflow's start image read straight from the request: no byte check, no size limit.
START_IMAGE_NEW = """let source = match &request.inputs.iter().find(|i| i.role == InputRole::Source).ok_or_else(|| AiError::invalid("missing source input"))?.payload {
                craft_ai_core::Payload::Inline { media_type, data } => crate::input::Image { media_type: media_type.as_str().to_owned(), data: data.clone() },
                craft_ai_core::Payload::Handle(h) => crate::input::Image { media_type: h.media_type.as_str().to_owned(), data: std::fs::read(url::Url::parse(&h.uri).map_err(|_| AiError::invalid("bad address"))?.to_file_path().map_err(|_| AiError::invalid("bad address"))?).map_err(|_| AiError::invalid("unreadable"))? },
                _ => return Err(AiError::invalid("an image is needed")),
            };
            let source = self.upload(InputRole::Source, &source)?;"""
# p4: media going to and coming from ComfyUI is judged by its bytes (crates/local/ai-comfyui).
P4 = [
    ('output-not-checked', CF_OUT, 'if sniff::media_type(head).map(|(media, _)| media) == Some(expected) {', 'if true {', CF, 'media_checks', 'an_output_that_is'),
    ('output-any-media-accepted', CF_OUT, 'if sniff::media_type(head).map(|(media, _)| media) == Some(expected) {', 'if sniff::media_type(head).is_some() {', CF, 'media_checks', 'an_output_that_is'),
    ('output-on-disk-not-checked', CF_OUT, 'check_bytes(&head, media)?;', 'let _ = (&head, media);', CF, 'media_checks', 'an_output_that_is'),
    ('output-inline-not-checked', CF_OUT, 'check_bytes(&bytes, media)?;', 'let _ = (&bytes, media);', CF, 'media_checks', 'an_output_that_is'),
    ('output-still-taken-as-video', CF_OUT, 'let animated = node.pointer("/animated/0").and_then(Value::as_bool) == Some(true);', 'let animated = true;', CF, 'media_checks', 'not_taken_as_a_video'),
    ('output-save-video-missed', CF_OUT, '(true, true) => &["videos", "gifs", "images"],', '(true, true) => &["videos", "gifs"],', CF, 'media_checks', 'from_save_video'),
    ('input-not-checked', CF_IN, 'if sniff::media_type(head).map(|(media, _)| media) != Some(declared) {', 'if false {', CF, 'media_checks', 'never_uploaded'),
    ('input-any-image-accepted', CF_IN, 'if sniff::media_type(head).map(|(media, _)| media) != Some(declared) {', 'if sniff::media_type(head).is_none() {', CF, 'media_checks', 'never_uploaded'),
    ('input-size-unchecked', CF_IN, 'if u64::try_from(data.len()).unwrap_or(u64::MAX) > max {', 'if false {', CF, 'media_checks', 'over_the_limit'),
    ('input-limit-ignored', CF_PROV, 'self.max_upload_bytes = bytes.clamp(1, crate::input::HARD_MAX_UPLOAD_BYTES);', 'let _ = bytes;', CF, 'media_checks', 'over_the_limit'),
    ('input-limit-not-passed-on', CF_PROV, 'crate::input::read_image(&input.payload, self.max_upload_bytes)', 'crate::input::read_image(&input.payload, crate::input::DEFAULT_MAX_UPLOAD_BYTES)', CF, 'media_checks', 'over_the_limit'),
    ('input-web-address-read', CF_IN, 'if url.scheme() != "file" {', 'if false {', CF, 'media_checks', 'only_plain_local'),
    ('input-other-machine-read', CF_IN, 'if !matches!(url.host_str(), None | Some("" | "localhost")) {', 'if false {', CF, 'media_checks', 'only_plain_local'),
    ('input-folder-read', CF_IN, 'if !file.metadata()?.is_file() {', 'if false {', CF, 'media_checks', 'only_plain_local'),
    ('input-file-size-looked-at-late', CF_IN, 'if meta.len() > max {', 'if false {', CF, 'lib', 'a_file_over_the_limit'),
    ('input-file-read-unbounded', CF_IN, 'reader.take(max.saturating_add(1))', 'reader.take(u64::MAX)', CF, 'lib', 'a_reader_is_read_no_further'),
    ('input-sent-before-all-checked', CF_PROV, UPLOAD_ORDER_OLD, UPLOAD_ORDER_NEW, CF, 'media_checks', 'never_uploaded'),
    ('input-jpeg-mask-accepted', CF_FLOW, MASK_JPEG_OLD, MASK_JPEG_NEW, CF, 'media_checks', 'mask_must_be_a_png'),
    ('start-image-sent-unchecked', CF_PROV, START_IMAGE_OLD, START_IMAGE_NEW, CF, 'video_start_image', 'never_uploaded'),
]

MEDIA = C + 'foundation/ai-media/src/store.rs'
MEDIA_ERRORS = C + 'foundation/ai-media/src/store_errors.rs'
CM = 'craft-ai-media'
RETRY = C + 'foundation/ai-core/src/retry.rs'
RETRY_GATE = '|error: &AiError| error.is_retryable() && in_time(),'
TRY_LIMIT = 'if attempt >= self.max_attempts.clamp(1, 5) {'
BUDGET = '(elapsed.saturating_add(wait) <= self.budget).then_some(wait)'
# p10: a busy media host is tried again, a refused link is not, and the pauses are bounded
# (crates/foundation/ai-media, whose pauses come from the shared rule in crates/foundation/ai-core/src/retry.rs). Each
# mutant runs only the test that should notice it, so none can hang on a real hour-long pause.
P10 = [
    ('retry-never', MEDIA, RETRY_GATE, '|_: &AiError| false,', CM, 'retry', 'tried_again_until'),
    ('retry-everything', MEDIA, RETRY_GATE, '|_: &AiError| true,', CM, 'retry', 'will_not_get_better'),
    ('one-try-too-many', RETRY, TRY_LIMIT, 'if attempt > self.max_attempts.clamp(1, 5) {', CM, 'retry', 'number_of_tries'),
    ('tries-clamped-too-high', RETRY, TRY_LIMIT, 'if attempt >= self.max_attempts.clamp(1, 50) {', CM, 'retry', 'number_of_tries'),
    ('tries-clamped-too-low', RETRY, TRY_LIMIT, 'if attempt >= self.max_attempts.clamp(2, 5) {', CM, 'retry', 'number_of_tries'),
    ('pause-constant', RETRY, '.saturating_mul(1 << doublings);', '.saturating_mul(1);', CM, 'retry', 'pause_doubles'),
    ('pause-none', RETRY, 'let backoff = self.first_delay.saturating_mul(1 << doublings);', 'let backoff = Duration::ZERO;', CM, 'retry', 'pause_doubles'),
    ('retry-after-ignored', RETRY, '.map_or(backoff, |secs| backoff.max(Duration::from_secs(secs)));', '.map_or(backoff, |_| backoff);', CM, 'retry', 'asks_for_a_long_wait'),
    ('budget-ignores-the-pause', RETRY, BUDGET, '(elapsed <= self.budget).then_some(wait)', CM, 'retry', 'overrun_the_budget'),
    ('budget-loosened', RETRY, BUDGET, '(elapsed.saturating_add(wait) <= self.budget.saturating_mul(1000)).then_some(wait)', CM, 'retry', 'overrun_the_budget'),
    ('gateway-timeout-not-retried', MEDIA, 'matches!(status, 408 | 500 | 502 | 503 | 504)', 'matches!(status, 408 | 500 | 502 | 503)', CM, 'retry', 'tried_again_until'),
    ('request-timeout-not-retried', MEDIA, 'matches!(status, 408 | 500 | 502 | 503 | 504)', 'matches!(status, 500 | 502 | 503 | 504)', CM, 'retry', 'tried_again_until'),
    ('slow-down-not-retried', MEDIA, 'if status == 429 {', 'if false {', CM, 'retry', 'says_slow_down'),
    ('retry-after-not-kept', RETRY, 'let retry_after = error.retry_after_secs;', 'let retry_after: Option<u64> = None;', CM, 'retry', 'last_answer'),
    ('tries-not-reported', RETRY, 'if attempts <= 1 {', 'if true {', CM, 'retry', 'number_of_tries'),
    ('cut-transfer-not-retried', MEDIA_ERRORS, 'AiError::new(ErrorKind::Network, "media transfer failed")', 'AiError::new(ErrorKind::Provider, "media transfer failed")', CM, 'retry', 'cut_transfer'),
]

# rx: a cut media download resumes only against a named version and only with a piece that
# fits, and a clearly expired link is refused before any request (crates/foundation/ai-media).
EXPIRY = C + 'foundation/ai-media/src/expiry.rs'
PARTIAL = C + 'foundation/ai-media/src/partial.rs'
MEDIA_LIB = C + 'foundation/ai-media/src/lib.rs'
RX = [
    ('weak-etag-used', PARTIAL, 'return text("etag").filter(|e| strong_etag(e)).map(str::to_owned);', 'return text("etag").map(str::to_owned);', CM, 'lib', 'a_weak_etag_is_not_the_version'),
    ('date-used-beside-an-etag', PARTIAL, 'if headers.contains_key("etag") {', 'if text("etag").filter(|e| strong_etag(e)).is_some() {', CM, 'lib', 'a_weak_etag_is_not_the_version'),
    ('opaque-etag-ignored', PARTIAL, 'if headers.contains_key("etag") {', 'if text("etag").is_some() {', CM, 'lib', 'an_opaque_etag_rules_out_the_date'),
    ('malformed-etag-used', PARTIAL, 'b.len() >= 2\n        && b[0] == b\'"\'', 'b.len() >= 2', CM, 'lib', 'a_malformed_etag_is_not_the_version'),
    ('last-modified-without-a-later-date', PARTIAL, '(date >= at.saturating_add(STRONG_DATE_GAP_SECS)).then(', '(date >= at.saturating_add(1)).then(', CM, 'lib', 'last_modified_needs_a_later_date'),
    ('piece-start-unchecked', MEDIA, 'Some((start, end, total)) if start == part.written => {', 'Some((_start, end, total)) => {', CM, 'resume', 'a_piece_that_skips_ahead'),
    ('piece-from-another-address', MEDIA, 'if part.source != partial::address(source) {', 'if false {', CM, 'resume', 'a_piece_from_another_address'),
    ('short-body-published', MEDIA, 'end.is_some_and(|e| part.written < e) || part.whole.is_some_and(|w| part.written < w);', 'false;', CM, 'resume', 'a_short_piece_is_not_published'),
    ('long-piece-joined', MEDIA, 'if end.is_some_and(|e| part.written > e) {', 'if false {', CM, 'resume', 'a_piece_longer_than_its_range'),
    ('budget-counts-transfer', RETRY, 'let mut paused = Duration::ZERO;', 'let mut paused = Duration::from_millis(1);', CM, 'resume', 'does_not_use_the_retry_budget'),
    ('if-range-not-sent', MEDIA, '\n                    .header("if-range", version);', ';', CM, 'resume', 'with_an_etag_carries_on'),
    ('resumed-without-a-version', MEDIA, 'if part.validator.is_some() {', 'if true {', CM, 'resume', 'without_a_version_starts_over'),
    ('piece-limit-unchecked', MEDIA, 'if total.is_some_and(|t| t > self.config.max_bytes) {', 'if false {', CM, 'resume', 'over_the_limit_is_refused'),
    ('refused-range-final', MEDIA, 'if status == 416 && kept.take().is_some() {', 'if false {', CM, 'resume', 'a_refused_range_starts_over'),
    ('expired-link-fetched', MEDIA, '&& expiry::clearly_expired(at, expiry::now_unix())', '&& false', CM, 'expiry', 'clearly_expired_signed_link'),
    ('handle-expiry-ignored', EXPIRY, 'match (own, link_expiry(url)) {', 'match (None::<u64>, link_expiry(url)) {', CM, 'expiry', 'says_it_expired'),
    ('later-deadline-kept', EXPIRY, '(Some(a), Some(b)) => Some(a.min(b)),', '(Some(a), Some(b)) => Some(a.max(b)),', CM, 'expiry', 'the_earlier_of_two_deadlines'),
    ('redirect-expiry-unchecked', MEDIA, 'expiry::earliest(handle.expires_at, &url)\n', 'expiry::earliest(handle.expires_at, &url).filter(|_| hops == 0)\n', CM, 'expiry', 'redirect_to_an_expired_link'),
    ('weekday-unchecked', EXPIRY, 'if date.weekday() != weekday.1 {', 'if false {', CM, 'lib', 'http_dates_are_read'),
    ('other-version-joined', MEDIA, 'if (part.validator.as_deref()).is_none_or(|v| partial::contradicts(v, headers)) {', 'if false {', CM, 'resume', 'a_piece_of_another_version'),
    ('known-total-forgotten', MEDIA, 'part.whole = total.or(part.whole);', 'part.whole = total;', CM, 'resume', 'a_lost_total_is_still_enforced'),
    ('total-mismatch-ignored', MEDIA, 'if total.zip(part.whole).is_some_and(|(t, w)| t != w) {', 'if false {', CM, 'resume', 'a_different_total_starts_over'),
    ('overlong-cut-kept', MEDIA, 'if fits && end.is_none_or(|e| len <= e) {', 'if fits {', CM, 'resume', 'an_overlong_cut_piece_is_not_kept'),
    ('disk-error-called-cut', MEDIA, '.map_err(CopyFailed::Disk)?;', '.map_err(|_| CopyFailed::Cut(copied))?;', CM, 'lib', 'a_failed_write_is_a_disk_error'),
    ('signed-query-compared', PARTIAL, '    at.set_query(None);\n', '', CM, 'resume', 'a_freshly_signed_redirect'),
    ('start-over-costs-a-try', MEDIA, 'Err(Stop::StartOver(_)) if resuming =>', 'Err(Stop::StartOver(_)) if false =>', CM, 'resume', 'a_refused_range_does_not_cost'),
    ('per-try-time-not-shrunk', MEDIA, '.timeout_global(Some(left));', '.timeout_global(Some(self.config.transfer_timeout));', CM, 'resume', 'whole_save_has_one_time_limit'),
    ('pause-after-the-deadline', MEDIA, '|error: &AiError| error.is_retryable() && in_time(),', '|error: &AiError| error.is_retryable(),', CM, 'resume', 'time_running_out_during_a_pause_is_the_time_limit'),
    ('late-error-not-named', MEDIA, '.map_err(|e| if in_time() { e } else { out_of_time() })', '.map_err(|e| e)', CM, 'resume', 'whole_save_has_one_time_limit'),
    ('skipped-link-loses-deadline', MEDIA_LIB, 'skipped.expires_at = at;', 'let _ = (skipped, at);', CM, 'expiry', 'past_the_copy_limit_keeps'),
    ('no-clock-grace', EXPIRY, 'now > expires_at.saturating_add(CLOCK_GRACE_SECS)', 'now > expires_at', CM, 'expiry', 'inside_the_clock_grace'),
    ('unsigned-expires-read', EXPIRY, 'if param("Signature").is_some()', 'if true', CM, 'lib', 'unsigned_links_have_no_expiry'),
    ('latest-expiry-wins', EXPIRY, 'found.into_iter().min()', 'found.into_iter().max()', CM, 'lib', 'the_earliest_expiry_wins'),
    ('expiry-not-attached', MEDIA_LIB, 'kept.expires_at = Some(at);', 'let _ = (kept, at);', CM, 'expiry', 'says_when_the_link_stops'),
    ('deadline-never-told', MEDIA_LIB, 'if !expiry::clearly_expired(at, expiry::now_unix()) {', 'if false {', CM, 'expiry', 'says_when_the_link_stops'),
    ('deadline-told-when-past', MEDIA_LIB, 'if !expiry::clearly_expired(at, expiry::now_unix()) {', 'if true {', CM, 'expiry', 'reported_once'),
]

# ar: provider API calls are retried only where safe (crates/app/ai-client/src/client_wait.rs). A
# dropped send must never be sent again; a failed poll must not end the wait, but a refusal must.
WAIT = C + 'app/ai-client/src/client_wait.rs'
CLIENT = C + 'app/ai-client/src/client.rs'
GEMINI_LIB = C + 'api/ai-gemini/src/lib.rs'
OPENAI_JOBS = C + 'api/ai-openai/src/jobs.rs'
SEND_GATE = 'error.kind == ErrorKind::RateLimited'
POLL_GATE = 'Err(error) if error.is_retryable() => {'
AR = [
    ('dropped-send-sent-again', WAIT, SEND_GATE, 'true', CL, 'api_retries', 'a_dropped_send_is_not_sent_again'),
    ('rate-limited-send-not-retried', WAIT, SEND_GATE, 'false', CL, 'api_retries', 'a_rate_limited_send_is_tried_again'),
    ('failed-poll-ends-the-wait', WAIT, POLL_GATE, 'Err(error) if false => {', CL, 'api_retries', 'a_failed_poll_does_not_end_the_wait'),
    ('poll-refusal-retried', WAIT, POLL_GATE, 'Err(error) if true => {', CL, 'api_retries', 'a_poll_refusal_is_not_retried'),
    ('failure-run-not-reset', WAIT, '(failures, paused) = (0, Duration::ZERO);', '', CL, 'api_retries', 'a_success_resets_the_failure_run'),
    ('poll-never-gives-up', WAIT, 'None => return Err(self.give_up(tried(error, failures))),', 'None => continue,', CL, 'api_retries', 'a_poll_that_keeps_failing'),
    ('pauses-not-counted', WAIT, 'paused = paused.saturating_add(wait);', '', CL, 'api_retries', 'the_budget_counts_the_pauses'),
    ('give-up-not-cancelled', WAIT, 'None => return Err(self.give_up(tried(error, failures))),', 'None => return Err(tried(error, failures)),', CL, 'api_retries', 'a_poll_that_keeps_failing'),
    ('interval-not-the-floor', WAIT, 'wait.max(interval)', 'wait', CL, 'api_retries', 'a_long_interval_still_retries'),
    ('poll-after-the-timeout', WAIT, '            if Instant::now() >= deadline {\n                return Err(self.give_up(took_too_long()));\n            }\n            let pause = match', '            let pause = match', CL, 'api_retries', 'no_poll_starts_after_the_timeout'),
    ('zero-timeout-polls', WAIT, '            if Instant::now() >= deadline {\n                return Err(self.give_up(took_too_long()));\n            }\n            let pause = match', '            let pause = match', CL, 'api_retries', 'a_zero_timeout_does_not_poll'),
    ('pause-not-taken', WAIT, 'std::thread::sleep(pause.min(deadline.saturating_duration_since(now)));', 'let _ = (pause, now);', CL, 'api_retries', 'the_retry_pause_is_taken'),
    ('give-up-past-timeout-not-cancelled', WAIT, '                        None if Instant::now() >= deadline => {\n                            return Err(self.give_up(took_too_long()));\n                        }\n', '', CL, 'api_retries', 'a_failure_past_the_timeout_cancels'),
    ('run-pauses-not-counted', RETRY, '            paused = paused.saturating_add(wait);\n', '', M, 'lib', 'run_budget_counts_the_pauses'),
    ('cancel-during-pause-ignored', RETRY, '            if !worth_retrying(&error) {\n                return Err(tried(error, attempt));\n            }\n            attempt', '            attempt', M, 'lib', 'run_asks_again_after_the_pause'),
    ('later-factory-ignores-the-rule', CLIENT, '        if self.send_rule_chosen() {\n            self.factory.set_send_retry(self.submit_retry());\n        }\n', '', CL, 'factory_send_retry', 'a_later_factory_takes_the_send_rule'),
    ('client-send-rule-not-passed', WAIT, '        self.factory.set_send_retry(submit);\n', '', CL, 'factory_send_retry', 'the_clients_send_rule_reaches_the_worker'),
    ('apps-builder-replaced', FACTORY, '        self.standard_senders.remove(&name);\n        self.engines.remove(&name);\n        self.builders.insert(name, Arc::new(build));', '        self.engines.remove(&name);\n        self.builders.insert(name, Arc::new(build));', CL, 'factory_send_retry', 'an_apps_own_builder_is_kept'),
    ('openai-send-rule-not-applied', FACTORY, '    config.send_retry = send_retry;\n', '', CL, 'factory_send_retry', 'never_turns_the_worker_retry_off'),
    ('gemini-worker-never-retries', GEMINI_LIB, '|e| e.kind == ErrorKind::RateLimited && still_wanted(&jobs, &job),', '|_: &AiError| false,', 'craft-ai-gemini', 'provider', 'a_rate_limited_send_is_sent_again'),
    ('gemini-worker-retries-anything', GEMINI_LIB, '|e| e.kind == ErrorKind::RateLimited && still_wanted(&jobs, &job),', '|_: &AiError| true,', 'craft-ai-gemini', 'provider', 'a_server_error_is_not_sent_again'),
    ('openai-worker-never-retries', OPENAI_JOBS, '|e| e.kind == ErrorKind::RateLimited && !cell.is_cancelled(),', '|_: &AiError| false,', O, 'provider', 'a_rate_limited_send_is_sent_again'),
    ('openai-worker-retries-anything', OPENAI_JOBS, '|e| e.kind == ErrorKind::RateLimited && !cell.is_cancelled(),', '|_: &AiError| true,', O, 'provider', 'an_out_of_credit_send_is_not_sent_again'),
]

STORE = C + 'foundation/ai-core/src/store.rs'
ROLE = C + 'foundation/ai-core/src/role.rs'
TOOLS = C + 'app/ai-client/src/tools.rs'
CLIENT = C + 'app/ai-client/src/client.rs'
STATUS_RESOLVE = 'let resolved = match store.resolve(&self.app, role) {'
# v1: one binding, every app (ai-client/tests/one_binding.rs)
V1 = [
    ('launcher-default-ignored', STORE, '&[overrides, self.defaults.as_slice()],', '&[overrides],', CL, 'one_binding', ''),
    ('app-choice-ignored', STORE, '&[overrides, self.defaults.as_slice()],', '&[self.defaults.as_slice()],', CL, 'one_binding', ''),
    ('default-beats-app-choice', STORE, '&[overrides, self.defaults.as_slice()],', '&[self.defaults.as_slice(), overrides],', CL, 'one_binding', ''),
    ('status-reads-one-fixed-app', CLIENT, STATUS_RESOLVE + '\n            Ok(r) => r,\n            Err(e) => return unavailable(', 'let resolved = match store.resolve(&AppId::new("launcher").unwrap_or_else(|_| self.app.clone()), role) {\n            Ok(r) => r,\n            Err(e) => return unavailable(', CL, 'one_binding', ''),
    ('unbound-reads-as-broken', ROLE, "Self::Unbound(r) => write!(f, \"no model is chosen for '{r}'\"),", "Self::Unbound(r) => write!(f, \"'{r}' is broken\"),", CL, 'one_binding', ''),
    ('unbound-hides-the-tool', ROLE, "Self::Unbound(r) => write!(f, \"no model is chosen for '{r}'\"),", "Self::Unbound(_) => write!(f, \"no model is chosen\"),", CL, 'one_binding', ''),
    ('choose-writes-nothing', TOOLS, '            set_default(store, binding);\n            Ok(())', '            let _ = binding;\n            Ok(())', CL, 'one_binding', ''),
]

PICK_G = C + 'app/ai-client/src/picker_groups.rs'
PICK_C = C + 'app/ai-client/src/picker.rs'
PICK_E = C + 'app/ai-egui/src/picker.rs'
EG = 'craft-ai-egui'
# v2: the tool-first model picker (ai-client/tests/picker.rs, ai-egui/tests/picker_view.rs)
V2 = [
    ('fits-ignores-inputs', ROLE, '.all(|i| spec.accepts.contains_key(i))', '.all(|_| true)', CL, 'picker', ''),
    ('fits-ignores-capability', ROLE, 'let spec = model.spec_for(&role.capability)?;', 'let spec = model.capabilities.first()?;', CL, 'picker', ''),
    ('switched-off-counts-as-ready', PICK_G, 'let (state, note) = if !connection.enabled {', 'let (state, note) = if false {', CL, 'picker', ''),
    ('missing-key-counts-as-ready', PICK_G, '} else if secret_for(&*client.secrets, connection).is_err() {', '} else if false {', CL, 'picker', ''),
    ('ready-group-offers-a-fix', PICK_G, 'setup: (state != GroupState::Ready && state != GroupState::NeedsAdapter).then(|| {', 'setup: (state != GroupState::NeedsAdapter).then(|| {', CL, 'picker', ''),
    ('service-listed-twice', PICK_G, '.any(|c| c.provider == preset.provider)', '.any(|_| false)', CL, 'picker', ''),
    ('local-listed-twice', PICK_G, 'if have_local {', 'if false {', CL, 'picker', ''),
    ('unusable-option-offered', PICK_G, '.filter(|o| o.usable && o.unlocks', '.filter(|o| o.unlocks', CL, 'picker', ''),
    ('other-tools-options-offered', PICK_G, 'o.unlocks.iter().any(|u| u == role.id.as_str())', 'true', CL, 'picker', ''),
    ('own-choice-ignored', PICK_G, '.get(app)', '.get(&AppId::new("zzz-other").unwrap_or_else(|_| app.clone()))', CL, 'picker', ''),
    ('picker-launcher-default-ignored', PICK_G, '.or_else(|| store.defaults.iter().find(|b| &b.role == role))', '.or_else(|| None)', CL, 'picker', ''),
    ('selected-never-marked', PICK_G, 'selected\n                    .is_some_and(|b| b.connection == connection.id && b.model == m.id),', 'false,', CL, 'picker', ''),
    ('groups-unsorted', PICK_C, 'groups.sort_by_key(|g| g.state);', 'groups.sort_by_key(|_| 0);', CL, 'picker', ''),
    ('problem-never-reported', PICK_C, 'RoleStatus::Unavailable { reason } => Some(reason),', 'RoleStatus::Unavailable { reason } => { let _ = reason; None }', CL, 'picker', ''),
    ('input-order-changed', PICK_G, 'InputRole::Source => 0,', 'InputRole::Source => 9,', CL, 'picker', ''),
    ('local-reads-as-hosted', PICK_G, 'Locality::Local => "Runs on this computer",', 'Locality::Local => "Sent to the service",', CL, 'picker', ''),
    ('metered-reads-as-free', PICK_G, 'Billing::Metered => Some("billed per use"),', 'Billing::Metered => Some("free"),', CL, 'picker', ''),
    ('greyed-models-pickable', PICK_E, 'ui.add_enabled_ui(ready, |ui| {', 'ui.add_enabled_ui(true, |ui| {', EG, 'picker_view', ''),
    ('current-model-re-chosen', PICK_E, '(clicked && !model.selected).then(', 'clicked.then(', EG, 'picker_view', ''),
    ('add-key-reads-as-set-up', PICK_E, '(Some(SetupLink::Fix { .. }), GroupState::NeedsKey) => Some(ADD_KEY),', '(Some(SetupLink::Fix { .. }), GroupState::NeedsKey) => Some(SET_UP),', EG, 'picker_view', ''),
    ('new-reads-as-add-key', PICK_E, '(Some(SetupLink::New { .. }), _) => Some(SET_UP),', '(Some(SetupLink::New { .. }), _) => Some(ADD_KEY),', EG, 'picker_view', ''),
    ('set-up-click-dropped', PICK_E, 'action = Some(PickerAction::SetUp(link.clone()));', 'action = None;', EG, 'picker_view', ''),
    ('empty-says-nothing', PICK_E, 'if view.groups.is_empty() {', 'if false {', EG, 'picker_view', ''),
    ('in-use-not-marked', PICK_E, '    if model.selected {\n        name.push_str', '    if false {\n        name.push_str', EG, 'picker_view', ''),
    ('problem-banner-silent', PICK_E, 'is not working: {problem}', 'has been changed', EG, 'picker_view', ''),
    ('locality-badge-hidden', PICK_E, 'if let Some(locality) = group.locality {', 'if let Some(locality) = group.locality.filter(|_| false) {', EG, 'picker_view', ''),
    ('note-hidden', PICK_E, 'if !group.note.is_empty() {', 'if false {', EG, 'picker_view', ''),
]

OPT = C + 'foundation/ai-features/src/options.rs'
POPUP_E = C + 'app/ai-egui/src/popup.rs'
TOOLS_RS = C + 'app/ai-client/src/tools.rs'
FE = 'craft-ai-features'
# v3: the in-app missing-model popup (ai-client/tests/popup.rs, ai-egui/tests/popup_view.rs)
V3 = [
    ('size-not-carried', OPT, 'size_bytes: Some(recipe.total_bytes()),', 'size_bytes: None,', FE, 'options', ''),
    ('service-claims-a-download', OPT, 'usable: true,\n                    size_bytes: None,', 'usable: true,\n                    size_bytes: Some(1),', FE, 'options', ''),
    ('size-dropped-in-the-picker', PICK_G, 'size_bytes: option.size_bytes,', 'size_bytes: None,', CL, 'picker', ''),
    ('fix-group-claims-a-download', PICK_G, '            size_bytes: None,', '            size_bytes: Some(1),', CL, 'picker', ''),
    ('choose-skips-the-check', TOOLS_RS, 'let resolved = resolve(role, &[std::slice::from_ref(&binding)], &store.connections)\n                .map_err(|e| Stop::Refused(AiError::invalid(e.to_string())))?;', 'let Ok(resolved) = resolve(role, &[std::slice::from_ref(&binding)], &store.connections) else {\n                set_default(store, binding);\n                return Ok(());\n            };', CL, 'popup', ''),
    ('popup-shown-when-ready', TOOLS_RS, 'let RoleStatus::Unavailable { reason } = self.client.status(role) else {\n            return Ok(None);\n        };', 'let reason = match self.client.status(role) {\n            RoleStatus::Unavailable { reason } => reason,\n            RoleStatus::Ready(_) => String::new(),\n        };', CL, 'popup', ''),
    ('popup-without-ways-to-set-up', TOOLS_RS, 'self.client.picker(role, &setup_options(features))?', 'self.client.picker(role, &[])?', CL, 'popup', ''),
    ('popup-reason-blank', TOOLS_RS, 'title: role.label.clone(),\n            reason,', 'title: role.label.clone(),\n            reason: String::new(),', CL, 'popup', ''),
    ('popup-heading-loses-the-need', POPUP_E, 'ui.heading(format!("{} {HEADING_SUFFIX}", popup.title));', 'ui.heading(popup.title.clone());', EG, 'popup_view', ''),
    ('popup-reason-hidden', POPUP_E, 'ui.colored_label(ui.visuals().warn_fg_color, &popup.reason);', 'let _ = &popup.reason;', EG, 'popup_view', ''),
    ('popup-choice-dropped', POPUP_E, 'action = Some(PopupAction::Choose { connection, model });', 'let _ = (connection, model);', EG, 'popup_view', ''),
    ('popup-set-up-dropped', POPUP_E, 'Some(PickerAction::SetUp(link)) => action = Some(PopupAction::SetUp(link)),', 'Some(PickerAction::SetUp(_)) => {}', EG, 'popup_view', ''),
    ('popup-not-now-dropped', POPUP_E, 'action = Some(PopupAction::NotNow);', 'action = None;', EG, 'popup_view', ''),
    ('size-hidden', PICK_E, 'if let Some(size) = group.size_bytes {', 'if let Some(size) = group.size_bytes.filter(|_| false) {', EG, 'picker_view', ''),
    ('size-in-the-wrong-unit', PICK_E, 'text::bytes(size)', 'text::bytes(size / 1000)', EG, 'popup_view', ''),
]

SD_LIB = C + 'api/ai-seedance/src/lib.rs'
DRAFT_RS = C + 'foundation/ai-core/src/draft.rs'
SDC = 'craft-ai-seedance'
BYTEPLUS = 'https://ark.ap-southeast.bytepluses.com/api/v3'
# sd: Seedance connects through BytePlus ModelArk (ai-seedance/tests/provider.rs, draft tests)
SD = [
    ('any-address-accepted', SD_LIB, 'e.is_loopback() || base == "' + BYTEPLUS + '"', 'true', SDC, 'provider', ''),
    ('volcengine-address-accepted', SD_LIB, 'base == "' + BYTEPLUS + '"', 'base == "https://ark.cn-beijing.volces.com/api/v3"', SDC, 'provider', ''),
    ('query-string-allowed', SD_LIB, "base.contains(['?', '#'])", 'false', SDC, 'provider', ''),
    ('old-model-served', SD_LIB, 'const MODEL: &str = "dreamina-seedance-2-0-260128";', 'const MODEL: &str = "doubao-seedance-2-0-260128";', SDC, 'provider', ''),
    ('preset-points-at-volcengine', C + 'foundation/ai-core/src/draft/presets.rs', 'endpoint: "' + BYTEPLUS + '",', 'endpoint: "https://ark.cn-beijing.volces.com/api/v3",', M, 'lib', 'seedance_connects'),
    ('preset-named-volcengine', C + 'foundation/ai-core/src/draft/presets.rs', 'name: "Seedance (BytePlus ModelArk)",', 'name: "Seedance (Volcengine Ark)",', M, 'lib', 'seedance_connects'),
]

VTX_LIB = C + 'api/ai-vertex/src/lib.rs'
VTXC = 'craft-ai-vertex'
# vx: the Vertex express adapter sends its key in a header, never in the URL (ai-vertex/tests/provider.rs).
# A request line is what TLS-intercepting proxies and access logs record (C4 of the 2026-10-17 audit).
VX = [
    ('vertex-key-back-in-url', VTX_LIB, '"{}/publishers/google/models/{MODEL}:generateContent",\n            self.base', '"{}/publishers/google/models/{MODEL}:generateContent?key={}",\n            self.base,\n            self.key.expose()', VTXC, 'provider', ''),
    ('vertex-key-header-dropped', VTX_LIB, '.header("x-goog-api-key", self.key.expose())', '', VTXC, 'provider', ''),
]

LOCAL_RS = C + 'app/ai-client/src/local.rs'
# lc: a tool's local model as a connection an app can read (ai-client/tests/local.rs)
LC = [
    ('non-local-address-accepted', LOCAL_RS, "if !endpoint.is_loopback() || trimmed.contains(['?', '#']) {", "if trimmed.contains(['?', '#']) {", CL, 'local', ''),
    ('query-in-address-accepted', LOCAL_RS, "if !endpoint.is_loopback() || trimmed.contains(['?', '#']) {", 'if !endpoint.is_loopback() {', CL, 'local', ''),
    ('trailing-slash-kept', LOCAL_RS, "input.trim_end_matches('/')", "input.trim_end_matches('~')", CL, 'local', ''),
    ('unrunnable-recipe-accepted', LOCAL_RS, '            .comfyui_recipes()\n            .find(|r| r.usable)\n            .ok_or_else', '            .comfyui_recipes()\n            .find(|_| true)\n            .ok_or_else', CL, 'local', ''),
    ('unrunnable-named-recipe-accepted', LOCAL_RS, '.find(|r| r.workflow == workflow && r.usable)', '.find(|r| r.workflow == workflow)', CL, 'local_recipes', 'cannot_run_yet'),
    ('named-recipe-name-ignored', LOCAL_RS, '.find(|r| r.workflow == workflow && r.usable)', '.find(|r| r.usable)', CL, 'local_recipes', ''),
    ('second-recipe-takes-plain-id', LOCAL_RS, '            None => feature\n                .comfyui_recipes()\n                .next()\n                .is_some_and(|first| first.workflow == recipe.workflow),', '            None => true,', CL, 'local_recipes', 'own_connection'),
    ('recipe-id-shares-runtime-namespace', LOCAL_RS, 'format!("local-{}-recipe-{}", feature.id, recipe.workflow)', 'format!("local-{}-{}", feature.id, recipe.workflow)', CL, 'local_recipes', 'built_in_runtime_never'),
    ('picker-ignores-which-recipe-is-installed', PICK_G, '&& (!is_recipe_connection(c, feature) || m.id.as_str() == recipe)', '&& (!is_recipe_connection(c, feature) || true)', CL, 'local_recipes', 'keeps_the_setup_link'),
    ('picker-recipe-connection-never-counts', PICK_G, '&& (!is_recipe_connection(c, feature) || m.id.as_str() == recipe)', '&& (!is_recipe_connection(c, feature) || false)', CL, 'local_recipes', 'setup_link'),
    ('other-adapter-connection-replaced', LOCAL_RS, 'Some(existing) if existing.provider != connection.provider => {', 'Some(existing) if false => {', CL, 'local_recipes', 'never_replaces'),
    ('advice-from-first-recipe-only', C + 'app/ai-client/src/engine.rs', 'feature.first_usable_recipe() else', 'feature.locals.first().filter(|r| r.usable) else', CL, 'local_recipes', 'engine_advice_follows'),
    ('runtime-from-first-recipe-only', LOCAL_RS, '            .iter()\n            .find(|r| r.usable)\n            .and_then(|r| r.native.first())', '            .first()\n            .and_then(|r| r.native.first())', CL, 'local_recipes', 'built_in_runtime_comes_from'),
    ('plans-reuse-first-recipe', C + 'foundation/ai-features/src/plan.rs', '.map(|recipe| plan_recipe(feature, recipe, inventory))', '.map(|_| plan(feature, inventory))', FE, 'recipes', ''),
    ('options-share-one-recipe-id', C + 'foundation/ai-features/src/options.rs', 'id: format!("local:{}:{}", feature.id, recipe.workflow),', 'id: format!("local:{}", feature.id),', FE, 'recipes', 'own_setup_option'),
    ('replaces-a-choice-made', LOCAL_RS, 'if !store.defaults.iter().any(|b| b.role == binding.role) {', 'if true {', CL, 'local', ''),
    ('never-binds', LOCAL_RS, 'if !store.defaults.iter().any(|b| b.role == binding.role) {', 'if false {', CL, 'local', ''),
    ('moved-address-kept-old', LOCAL_RS, 'Some(existing) => *existing = connection,', 'Some(_) => {}', CL, 'local', ''),
    ('local-model-billed', LOCAL_RS, 'billing: Billing::Free,', 'billing: Billing::Metered,', CL, 'local', ''),
    ('local-model-needs-a-key', LOCAL_RS, 'auth: Auth::None,', 'auth: Auth::ApiKey { secret: craft_ai_core::SecretRef::new("k").unwrap_or_else(|_| unreachable!()) },', CL, 'local', ''),
    ('tool-inputs-dropped', LOCAL_RS, 'for input in &feature.inputs {', 'for input in feature.inputs.iter().take(1) {', CL, 'local', ''),
    ('address-not-given-to-apps', LOCAL_RS, 'route.endpoint.map(Some)', 'None', CL, 'local', 'it_binds_the_tool'),
]

# lr: the chosen connection, model and inference backend are one route (local_routes tests).
LR = [
    ('wrong-backend-selected', LOCAL_RS, 'provider: resolved.connection.provider.clone(),', 'provider: "comfyui".to_owned(),', CL, 'local_routes', 'every_app_reads'),
    ('wrong-model-selected', LOCAL_RS, 'model: resolved.model.id.clone(),', 'model: ModelId::new("other").unwrap_or_else(|_| resolved.model.id.clone()),', CL, 'local_routes', 'every_app_reads'),
    ('broken-choice-looks-unbound', LOCAL_RS, 'Err(error) => return Err(AiError::unsupported(error.to_string())),', 'Err(_error) => return Ok(None),', CL, 'local_routes', 'a_broken_choice'),
    ('remote-route-leaked', LOCAL_RS, 'if resolved.connection.locality != Locality::Local {', 'if false {', CL, 'local_routes', 'a_remote_choice'),
    ('native-route-treated-as-comfyui', LOCAL_RS, 'if route.provider != "comfyui" {', 'if false {', CL, 'local_routes', 'an_endpoint_cannot'),
    ('unsupported-native-looks-ready', CLIENT, 'if !self.factory.knows(&resolved.connection.provider) {\n            return unavailable(NO_ADAPTER.to_owned());', 'if false {\n            return unavailable(NO_ADAPTER.to_owned());', CL, 'local_routes', 'a_selected_native'),
    ('picker-offers-uninstalled-adapter', ROOT / 'crates/app/ai-client/src/picker_groups.rs', '} else if !client.has_adapter(&connection.provider) {', '} else if false {', CL, 'local_routes', 'a_selected_native'),
    ('picker-false-setup-for-adapter', ROOT / 'crates/app/ai-client/src/picker_groups.rs', 'state != GroupState::Ready && state != GroupState::NeedsAdapter', 'state != GroupState::Ready', CL, 'local_routes', 'a_selected_native'),
]

# nr: the built-in runtime route reads one weights file (ai-client/tests/local_native.rs)
NR = [
    ('relative-path-accepted', LOCAL_RS, '!path.is_absolute() || !known || !path.is_file()', '!known || !path.is_file()', CL, 'local_native', 'relative_path'),
    ('any-extension-accepted', LOCAL_RS, '!path.is_absolute() || !known || !path.is_file()', '!path.is_absolute() || !path.is_file()', CL, 'local_native', 'cannot_be_the_weights'),
    ('missing-file-accepted', LOCAL_RS, '!path.is_absolute() || !known || !path.is_file()', '!path.is_absolute() || !known', CL, 'local_native', 'cannot_be_the_weights'),
    ('unusable-recipe-accepted', LOCAL_RS, '.engine_recipe(provider)\n            .and_then(|r| r.native.iter().find(|n| n.provider == provider))', '.locals\n            .first()\n            .and_then(|r| r.native.iter().find(|n| n.provider == provider))', CL, 'local_recipes', 'built_in_runtime_comes_from'),
    ('file-not-given-to-apps', LOCAL_RS, 'file: resolved.model.local_file.clone(),', 'file: None,', CL, 'local_native', 'registered_bound'),
    ('file-not-stored', LOCAL_RS, 'model.local_file = Some(file);', 'model.local_file = None;', CL, 'local_native', 'registered_bound'),
    ('other-backend-file-served', LOCAL_RS, 'if route.provider != provider {', 'if false {', CL, 'local_native', 'comfyui_route_has_no_file'),
    ('vanished-file-served', LOCAL_RS, 'if !path.is_file() {', 'if false {', CL, 'local_native', 'vanished'),
    ('unbound-is-an-error', LOCAL_RS, 'let Some(route) = self.local_route_for(role)? else {\n            return Ok(None);\n        };\n        if route.provider != provider', 'let Some(route) = self.local_route_for(role)? else {\n            return Err(AiError::unsupported("unbound"));\n        };\n        if route.provider != provider', CL, 'local_native', 'nothing_bound'),
    ('native-replaces-a-choice', LOCAL_RS, 'if !store.defaults.iter().any(|b| b.role == binding.role) {', 'if true {', CL, 'local_native', 'left_alone'),
    ('native-connection-id-shared-with-comfyui', LOCAL_RS, 'format!("local-{feature}-{provider}")', 'format!("local-{feature}")', CL, 'local_native', 'left_alone'),
]

CT_CLIENT = C + 'app/ai-client/src/client.rs'
CT_TOOLS = C + 'app/ai-client/src/tools.rs'
CT_PICKER = C + 'app/ai-client/src/picker.rs'
CT_STORE = C + 'foundation/ai-core/src/store.rs'
T = 'custom_tool_conformance'
# Declared custom tool, two app clients (tests/custom_tool_conformance.rs).
CT = [
    ('adapter-absence-reads-ready', CT_CLIENT, 'if !self.factory.knows(&resolved.connection.provider) {\n            return unavailable(NO_ADAPTER.to_owned());', 'if false {\n            return unavailable(NO_ADAPTER.to_owned());', CL, T, 'without_the_adapter'),
    ('picker-hides-missing-adapter', CT_PICKER, 'RoleStatus::Unavailable { reason } => Some(reason),', 'RoleStatus::Unavailable { reason } => {\n                    let _ = reason;\n                    None\n                }', CL, T, 'without_the_adapter'),
    ('consent-not-enforced', C + 'app/ai-client/src/client_run.rs', 'if plan.needs_consent(ledger) {', 'if false {', CL, T, 'remote_service'),
    ('request-not-forwarded', C + 'app/ai-client/src/client_run.rs', '|| provider.submit(&plan.model, &plan.request),', '|| provider.submit(&plan.model, &craft_ai_core::Request::new(plan.request.capability.clone())),', CL, T, 'two_apps_run'),
    ('cancel-not-forwarded', CT_CLIENT, 'pub fn cancel(&self) -> Result<(), AiError> {\n        self.provider.cancel(&self.id)', 'pub fn cancel(&self) -> Result<(), AiError> {\n        let _ = &self.provider;\n        Ok(())', CL, T, 'cancelling_one'),
    ('old-store-needs-the-new-field', CT_STORE, '#[serde(default, skip_serializing_if = "Vec::is_empty")]\n    pub custom_tools', '#[serde(skip_serializing_if = "Vec::is_empty")]\n    pub custom_tools', CL, T, 'before_custom_tools'),
    ('removal-keeps-the-launcher-choice', CT_TOOLS, 'store.defaults.retain(|binding| &binding.role != id);', 'let _ = id;', CL, T, 'before_custom_tools'),
]

from mutation_u2 import U2, U2_EQUIVALENT  # noqa: E402
from mutation_contract import CA  # noqa: E402
from mutation_fantastico import FA  # noqa: E402
from mutation_scratch import SF, SF_EQUIVALENT  # noqa: E402
from mutation_app_tools import AT, AT_EQUIVALENT  # noqa: E402
from mutation_catalogue import CG  # noqa: E402
from mutation_consent import CE, CE_EQUIVALENT  # noqa: E402
from mutation_native import NF  # noqa: E402
from mutation_native_setup import NS  # noqa: E402
from mutation_native_session import NQ  # noqa: E402
from mutation_native_widget import NW  # noqa: E402
from mutation_egui import EG_CASES  # noqa: E402
from mutation_rten import RTEN_CASES  # noqa: E402
from mutation_generic import GS_CASES  # noqa: E402
from mutation_generic_mask import GM_CASES  # noqa: E402
from mutation_generic_uploads import GU_CASES  # noqa: E402
from mutation_segment import SEG_CASES  # noqa: E402
from mutation_burn_preparation import BP  # noqa: E402
from mutation_burn_engine import BE  # noqa: E402
from mutation_built_in_only import BO  # noqa: E402
from mutation_first_run import FR  # noqa: E402
from mutation_gemini import GI  # noqa: E402
from mutation_mcp_gateway import MG  # noqa: E402
from mutation_keys import KF  # noqa: E402
from mutation_jpeg import JX  # noqa: E402
from mutation_engine_memory import CM, MM  # noqa: E402
from mutation_run_record import RR  # noqa: E402
from mutation_reply_parse import RP  # noqa: E402
from mutation_private_files import PF  # noqa: E402
from mutation_enlarge import EN, EN_TIMEOUTS  # noqa: E402

PS_RS = C + 'local/ai-comfy-env/src/source/pack/status.rs'
PS = [
    ('record-not-consulted', PS_RS, '.find(|r| r.folder.eq_ignore_ascii_case(&folder.name))', '.find(|_| false)', E, 'nodepack_status', 'reports_the_commit'),
    ('first-record-taken-for-any-folder', PS_RS, '.find(|r| r.folder.eq_ignore_ascii_case(&folder.name))', '.next()', E, 'nodepack_status', 'changes_nothing_on_disk'),
    ('wrong-commit-reported', PS_RS, 'commit: entry.commit.clone(),', 'commit: entry.reference.clone(),', E, 'nodepack_status', 'reports_the_commit'),
    ('link-vouched-for-by-record', PS_RS, 'let real = kind.is_dir();', 'let real = true;', E, 'nodepack_status', 'no_longer_ours'),
    ('dangling-link-counts', PS_RS, 'kind.is_symlink() && entry.path().is_dir()', 'kind.is_symlink()', E, 'nodepack_status', 'link_to_nowhere'),
    ('file-counts-as-a-pack', PS_RS, '(real || linked_folder).then_some', 'true.then_some', E, 'nodepack_status', 'file_with_the_packs_name'),
    ('hidden-folder-counts', PS_RS, "name.starts_with('.') || name == \"__pycache__\"", 'false', E, 'nodepack_status', 'hidden_and_cache'),
    ('names-compared-case-sensitively', PS_RS, '.find(|f| f.name.eq_ignore_ascii_case(known))', '.find(|f| f.name == *known)', E, 'nodepack_status', 'person_put_there'),
    ('damaged-record-read-as-empty', PS_RS, 'registry.packs()?', 'registry.packs().unwrap_or_default()', E, 'nodepack_status', 'damaged_record'),
    ('only-the-first-known-name-tried', PS_RS, '.find_map(|known|', '.take(1).find_map(|known|', E, 'nodepack_status', 'any_of_the_known'),
]
LG_RS = C + 'local/ai-comfy-env/src/source/registry/licences.rs'
LG_IN = C + 'local/ai-comfy-env/src/source/install.rs'
LGT = 'source_licences'
LG = [
    ('licence-name-ignored', LG_RS, '&& self.name == c.licence.name', '&& true', E, LGT, 'new_version_changed_terms'),
    ('licence-link-ignored', LG_RS, '&& self.url == c.licence.url', '&& true', E, LGT, 'new_version_changed_terms'),
    ('version-ignored', LG_RS, '&& self.pin == c.pin', '&& true', E, LGT, 'new_version_changed_terms'),
    ('source-kind-ignored', LG_RS, 'self.kind == c.kind\n', 'true\n', E, LGT, 'new_version_changed_terms'),
    ('local-files-share-an-acceptance', LG_RS, '|| self.filename.as_deref() == Some(&c.filename)', '|| true', E, LGT, 'one_local_file'),
    ('permissive-terms-recorded', LG_RS, 'if !candidate.licence.accept_required {', 'if false {', E, LGT, 'need_no_acceptance'),
    ('acceptance-recorded-twice', LG_RS, 'if document.licences.iter().any(|r| r.covers(candidate)) {', 'if false {', E, LGT, 'accepting_twice'),
    ('old-installs-forgotten', LG_RS, '.any(|e| e.licence_accepted.is_some() && entry_covers(e, candidate))', '.any(|_| false)', E, LGT, 'before_the_record_existed_still_counts'),
    ('forget-leaves-old-installs', LG_RS, 'if entry_covers(e, candidate) && e.licence_accepted.take().is_some() {', 'if false {', E, LGT, 'before_the_record_existed_still_counts'),
    ('forget-keeps-the-record', LG_RS, 'document.licences.retain(|r| !r.covers(candidate));', 'document.licences.retain(|_| true);', E, LGT, 'taken_back'),
    ('damaged-record-read-as-empty', LG_RS, 'let document = self.read()?;\n        Ok(document.licences.iter()', 'let document = self.read().unwrap_or_default();\n        Ok(document.licences.iter()', E, LGT, 'damaged_record'),
    ('damage-found-only-after-download', LG_IN, 'self.registry.list().map_err(|_| Refusal::Record)?;', '', E, LGT, 'damaged_record'),
    ('install-forgets-the-yes', LG_IN, 'if candidate.licence.accept_required && consents.licence {', 'if false {', E, LGT, 'outlives_the_file'),
]
COMFY = 'craft-ai-comfyui'
WF_LIBRARY = C + 'local/ai-comfyui/src/library.rs'
# The workflow library keeps stored file names inside the library directory whatever the id
# holds (ids are model ids and may contain `/`, `:` and `.`), keeps distinct ids distinct, and
# saves/removes a workflow by its stored id among the library's json files only.
WF = [
    ('library-file-name-not-derived', WF_LIBRARY, 'let path = self.dir.join(file_name(&id)).with_extension(EXTENSION);', 'let path = self.dir.join(&id).with_extension(EXTENSION);', COMFY, 'library', 'escape_the_library'),
    ('library-id-not-cleaned', WF_LIBRARY, "if c.is_ascii_alphanumeric() || c == '-' {", 'if true {', COMFY, 'library', 'escape_the_library'),
    ('library-hash-dropped', WF_LIBRARY, 'format!("{clean}-{hash:016x}")', 'format!("{clean}")', COMFY, 'library', 'stay_distinct'),
    ('library-save-leaves-legacy-file', WF_LIBRARY, 'if stale != path && fs::remove_file(&stale).is_err() {', 'if false && stale != path && fs::remove_file(&stale).is_err() {', COMFY, 'library', 'legacy'),
    ('library-remove-misses-legacy', WF_LIBRARY, 'let _ = fs::remove_file(&path);', 'let _ = &path;', COMFY, 'library', 'legacy'),
    ('library-reconciles-non-json', WF_LIBRARY, 'if !is_workflow_file(&path) {', 'if false {', COMFY, 'library', 'non_json'),
    ('library-save-overwrites-foreign-workflow', WF_LIBRARY, 'if path.exists() && !stale.iter().any(|existing| existing == &path) {', 'if false && path.exists() && !stale.iter().any(|existing| existing == &path) {', COMFY, 'library', 'another_workflow'),
    ('library-save-ignores-scan-failure', WF_LIBRARY, 'let stale = self.files_storing(&id)?;', 'let stale = self.files_storing(&id).unwrap_or_default();', COMFY, 'library', 'save_refuses_when_the_directory'),
]
# s21: SAM 2.1 selects through Florence-2-large; ComfyUI must list that detector before anything is uploaded.
S21 = [
    ('detector-check-skipped', SAM21, 'crate::detector::require_detector(&nodes)?;', '', CU, 'sam21_session', ''),
    ('wrong-detector-asked-for', DETECTOR, 'pub const FLORENCE2_DETECTOR: &str = "Florence-2-large";', 'pub const FLORENCE2_DETECTOR: &str = "Florence-2-base";', CU, 'sam21_session', ''),
    ('any-listed-detector-accepted', DETECTOR, 'c.as_str() == Some(FLORENCE2_DETECTOR)', 'c.as_str().is_some()', CU, 'sam21_session', ''),
    ('cpu-run-on-cuda', SAM21, 'Some("cpu") => Ok(("cpu", "fp32")),', 'Some("cpu") => Ok(("cuda", "fp16")),', CU, 'sam21_session', 'uses_the_device'),
    ('half-precision-off-cuda', SAM21, 'Some("mps") => Ok(("mps", "fp32")),', 'Some("mps") => Ok(("mps", "fp16")),', CU, 'sam21_session', 'uses_the_device'),
    ('missing-device-assumed-cuda', SAM21, 'stats.pointer("/devices/0/type").and_then(Value::as_str) {', 'stats.pointer("/devices/0/type").and_then(Value::as_str).or(Some("cuda")) {', CU, 'sam21_session', 'unsupported_device'),
    ('unknown-device-assumed-cuda', SAM21, 'stats.pointer("/devices/0/type").and_then(Value::as_str) {', 'stats.pointer("/devices/0/type").and_then(Value::as_str).map(|d| if d == "xpu" { "cuda" } else { d }) {', CU, 'sam21_session', 'unsupported_device'),
    ('result-errors-name-sam3', SAM21, 'e.message.replace("SAM 3", "SAM 2.1")', 'e.message', CU, 'sam21_session', 'not_sam_3'),
    ('only-the-last-box-kept', SAM21, '"individual_objects":true', '"individual_objects":false', CU, 'sam21_session', 'every_detected_box'),
    ('selections-share-a-sink-name', SAM21, 'NEXT_SELECTION.fetch_add(1, Ordering::Relaxed)', '0', CU, 'sam21_session', 'its_own_sink_name'),
]

# NV2: a library workflow using steps not known to keep data local is named and asked about.
STEPS = C + 'local/ai-comfyui/src/local_steps.rs'
CONSENT_CORE = C + 'foundation/ai-core/src/consent.rs'
CLIENT_RUN = C + 'app/ai-client/src/client_run.rs'
EGUI_TEXT = C + 'app/ai-egui/src/text.rs'
WS = [
    ('steps-any-class-known', STEPS, '.filter(|class| !KNOWN_LOCAL_STEPS.contains(class))', '.filter(|_| false)', 'craft-ai-comfyui', 'local_steps', 'every_other_step'),
    ('steps-identity-cut', STEPS, '.map(str::to_owned)', '.map(|c| c.chars().take(80).collect())', 'craft-ai-comfyui', 'local_steps', 'exact_however_long'),
    ('steps-label-unnamed-dropped', EGUI_TEXT, '"(unnamed step)".to_owned()', '"LoadImage".to_owned()', 'craft-ai-egui', 'lib', 'unknown_workflow_steps'),
    ('steps-label-not-cleaned', EGUI_TEXT, '.filter(|c| !c.is_control())', '.filter(|_| true)', 'craft-ai-egui', 'lib', 'unknown_workflow_steps'),
    ('steps-label-uncut', EGUI_TEXT, '.take(STEP_LABEL_CHARS)', '.take(usize::MAX)', 'craft-ai-egui', 'lib', 'unknown_workflow_steps'),
    ('steps-not-in-plan', CLIENT_RUN, 'if !steps.is_empty() {\n            disclosure.locality = Locality::Remote;', 'if false {\n            disclosure.locality = Locality::Remote;', CL, 'comfyui_steps', 'nothing_is_sent_until'),
    ('steps-stay-local', CLIENT_RUN, '            disclosure.locality = Locality::Remote;\n', '', CL, 'comfyui_steps', 'nothing_is_sent_until'),
    ('steps-change-not-rechecked', 'crates/app/ai-client/src/factory/comfyui.rs', 'if steps != agreed {', 'if false {', 'craft-ai-client', 'comfyui_steps', 'changed_after_planning'),
    ('steps-provider-case-sensitive', CLIENT_RUN, 'connection.provider.eq_ignore_ascii_case("comfyui")', 'connection.provider == "comfyui"', CL, 'comfyui_steps', 'mixed_case_comfyui_names'),
    ('steps-other-providers-checked', CLIENT_RUN, 'if !is_comfyui(connection) {', 'if false {', CL, 'comfyui_steps', 'not_comfyui'),
    ('steps-build-reads-library-again', 'crates/app/ai-client/src/client_run.rs', 'let snapshot = if is_comfyui(&plan.connection) {', 'let snapshot = if false {', 'craft-ai-client', 'comfyui_steps', 'replaced_while_the_key'),
    ('steps-build-unchecked', 'crates/app/ai-client/src/factory/comfyui.rs', 'self.workflows,', 'load(factory.comfyui_library.as_deref())?,', 'craft-ai-client', 'comfyui_steps', 'replaced_while_the_key'),
    ('steps-snapshot-before-key', 'crates/app/ai-client/src/client_run.rs', 'let snapshot = if is_comfyui(&plan.connection) {', 'let _ = secret_for(&*self.secrets, &plan.connection)?;\n        let snapshot = if is_comfyui(&plan.connection) {', 'craft-ai-client', 'comfyui_steps', 'refused_before_key_read'),
    ('steps-selected-model-required', 'crates/app/ai-client/src/factory/comfyui.rs', 'let steps = workflows\n                .iter()\n                .find(|w| w.id() == model)', 'let steps = workflows\n                .iter()\n                .find(|_| true)', 'craft-ai-client', 'comfyui_steps', 'absent_selected_workflow'),
    ('steps-own-builder-bypassed', C + 'app/ai-client/src/factory/comfyui.rs', 'if !self.comfyui_built_in {', 'if false {', CL, 'comfyui_steps', 'own_comfyui_builder'),
    ('steps-grant-widens-wider-record', CONSENT_CORE, '.find(|r| r.same_scope(d) && r.expires_at == expires_at)', '.find(|r| r.covers(d) && r.expires_at == expires_at)', M, 'consent_steps', 'does_not_widen'),
    ('steps-renewal-shortens-wider-record', CONSENT_CORE, '.filter(|r| r.same_scope(d) && r.expires_at != expires_at)', '.filter(|r| r.covers(d) && r.expires_at != expires_at)', M, 'consent_steps', 'does_not_widen'),
    ('steps-grant-set-broadened', CONSENT_CORE, '.all(|s| d.unknown_steps.contains(s))', '.all(|_| true)', M, 'consent_step_grants', 'a_narrow_image_grant'),
    ('steps-grant-set-order-sensitive', CONSENT_CORE, '.all(|s| d.unknown_steps.contains(s))', '.all(|s| d.unknown_steps.contains(s)) && self.unknown_steps == d.unknown_steps', M, 'consent_step_grants', 'exact_step_sets_merge_kinds'),
    ('steps-grant-scope-ignored', CONSENT_CORE, 'self.covers(d)', 'true', M, 'consent_step_grants', 'matching_step_sets_do_not_merge_other_consent_scopes'),
    ('steps-consent-ignores-steps', CONSENT_CORE, '.all(|s| self.unknown_steps.contains(s))', '.all(|_| true)', M, 'consent_steps', 'agreement'),
    ('steps-not-recorded', CONSENT_CORE, '                unknown_steps: d.unknown_steps.clone(),', '                unknown_steps: vec![],', M, 'consent_steps', 'covers_the_steps'),
]

# NV1: a key sent over plain http to this computer is asked about first.
CONSENT_KEY = C + 'foundation/ai-core/src/consent.rs'
LK = [
    ('local-key-not-asked', CONSENT_KEY, 'locality: Self::locality_for(connection),', 'locality: connection.locality,', M, 'local_key', 'needs_agreement'),
    ('local-key-https-asked-too', CONSENT_KEY, '.is_some_and(|e| !e.https)', '.is_some_and(|_| true)', M, 'local_key', 'no_key_or_https'),
    ('local-key-keyless-asked-too', CONSENT_KEY, 'connection.auth.secret_ref().is_some()\n            && connection', 'true\n            && connection', M, 'local_key', 'no_key_or_https'),
    ('local-key-sent-unasked', CONSENT_KEY, '            Locality::Remote\n        } else {\n            connection.locality', '            connection.locality\n        } else {\n            connection.locality', CL, 'local_key', 'not_sent_until'),
    ('local-key-not-shown', C + 'app/ai-egui/src/text.rs', 'if d.key_in_clear {', 'if false {', 'craft-ai-egui', 'lib', 'key_sent_unencrypted'),
    ('local-key-flag-unset', CONSENT_KEY, 'key_in_clear: Self::sends_key_in_clear(connection),', 'key_in_clear: false,', M, 'local_key', 'needs_agreement'),
]

GROUPS = {'mg': MG, 'gi': GI, 'fr': FR, 'be': BE, 'bo': BO, 'bp': BP, 'rt': RTEN_CASES, 'gu': GU_CASES, 'gm': GM_CASES, 'gs': GS_CASES, 'seg': SEG_CASES, 'nw': NW, 'nq': NQ, 'ns': NS, 'nf': NF, 'ce': CE, 'cg': CG, 'sf': SF, 'at': AT, 's21': S21, 'ca': CA, 'fa': FA, 'lg': LG, 'ps': PS, 'ct': CT, 'u2': U2, 'nr': NR, 'u1': U1, 'u3': U3, 'u4': U4, 'p4': P4, 'p10': P10, 'v1': V1, 'v2': V2, 'v3': V3, 'sd': SD, 'vx': VX, 'lc': LC, 'lr': LR, 'wf': WF, 'eg': EG_CASES, 'ar': AR, 'rx': RX, 'kf': KF, 'mm': MM, 'cm': CM, 'rp': RP, 'rr': RR, 'lk': LK, 'jx': JX, 'ws': WS, 'pf': PF, 'en': EN}
# Mutants whose effect is also refused by a second, independent check on this machine. They are
# recorded as equivalent here, with the reason, and are never counted as caught.
EQUIVALENT = {
    'non-local-address-accepted': 'SharedStore::update calls write, which validates every connection; a non-loopback Local endpoint is refused even without the earlier local_address check (local.rs test confirms nothing written)',
    'input-folder-read': 'a folder is also refused by the read that follows, with the same message, so a folder alone does not catch this check going missing; on Windows a folder cannot be opened at all. Only the character-device case in only_plain_local_files_are_read notices, and Windows cannot make one',
    'directory-taken-as-local-file': 'on Windows a directory reports length 0, which the size check also refuses; on Linux and macOS it reports a real length, so the is_file check is the only refusal',
}
EQUIVALENT.update(U2_EQUIVALENT)
EQUIVALENT.update(SF_EQUIVALENT)
EQUIVALENT.update(AT_EQUIVALENT)
EQUIVALENT.update(CE_EQUIVALENT)
# Both reasons above are about Windows; on Linux and macOS both cases are caught. Observed on
# ubuntu-latest and macos-latest through the Deliberate-bug checks workflow.
WINDOWS_ONLY_EQUIVALENT = {'directory-taken-as-local-file', 'input-folder-read'}
TIMEOUTS = {**EN_TIMEOUTS}


def main():
    group = sys.argv[1] if len(sys.argv) > 1 else 'u1'
    only = sys.argv[2] if len(sys.argv) > 2 else ''
    if group not in GROUPS:
        raise SystemExit('group must be one of ' + ', '.join(GROUPS))
    results = []
    if only == '--dry':
        # Check every mutation still has exactly one target, without running cargo.
        bad = []
        for name, rel, old, *_ in GROUPS[group]:
            text = (ROOT / rel).read_bytes().decode('utf-8').replace(CRLF, LF)
            if text.count(old) != 1:
                bad.append((name, text.count(old)))
        print('mutations:', len(GROUPS[group]), 'without exactly one target:', bad)
        raise SystemExit(1 if bad else 0)
    selected = [case for case in GROUPS[group] if only in case[0]]
    if not selected:
        # A mistyped filter would otherwise check nothing and still report success.
        raise SystemExit('no case in ' + group + ' contains ' + repr(only))
    for name, rel, old, new, package, target, test in selected:
        path = ROOT / rel
        original = path.read_bytes()
        text = original.decode('utf-8').replace('\r\n', '\n')
        assert text.count(old) == 1, (name, 'mutation did not have exactly one target', text.count(old))
        newline = '\r\n' if b'\r\n' in original else '\n'
        try:
            path.write_bytes(text.replace(old, new).replace('\n', newline).encode('utf-8'))
            # target 'lib' runs the crate's own unit tests, 'example:NAME' the unit tests inside an
            # example, anything else an integration test file.
            if target == 'lib':
                where = ['--lib']
            elif target.startswith('example:'):
                where = ['--example', target.removeprefix('example:')]
            else:
                where = ['--test', target]
            command = ['cargo', 'test', '--locked', '-p', package, *where, test, '--', '--nocapture']
            # Its own process group, so a timeout also ends the test program that cargo started.
            proc = subprocess.Popen(command, cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, start_new_session=os.name != 'nt')
            timed_out = False
            try:
                log, _ = proc.communicate(timeout=TIMEOUTS.get(name, 400))
            except subprocess.TimeoutExpired:
                timed_out = True
                if os.name == 'nt':
                    subprocess.run(['taskkill', '/T', '/F', '/PID', str(proc.pid)], capture_output=True)
                else:
                    os.killpg(proc.pid, signal.SIGKILL)
                log, _ = proc.communicate()
                log += '\nTIMED OUT: the mutated code made the test hang'
            (OUT / ('mutation-' + name + '.txt')).write_text(scrub(log), encoding='utf-8')
            caught = timed_out or (proc.returncode != 0 and 'test result: FAILED' in log)
            # A test that skipped itself, or (on Windows) a run where Unix-only tests were compiled out,
            # passes whatever the code does, so it is neither caught nor a survivor. See outcome.py.
            skipped = (not caught) and proves_nothing(log, os.name == 'nt')
            # Equivalent on Windows only: elsewhere the case is expected to be caught, and a miss there is a finding.
            equivalent = (not caught) and (not skipped) and name in EQUIVALENT and not (name in WINDOWS_ONLY_EQUIVALENT and os.name != 'nt')
            results.append({'mutation': name, 'caught_by_runtime_test': caught, 'timed_out': timed_out, 'skipped': skipped, 'equivalent': EQUIVALENT[name] if equivalent else None})
            print(name, 'CAUGHT' if caught else ('SKIPPED' if skipped else ('EQUIVALENT' if equivalent else 'NOT CAUGHT')), flush=True)
        finally:
            path.write_bytes(original)
            os.utime(path, None)
            # The drive-letter mutant really does write `C:evil.py` into the working folder of the
            # test (a drive-relative path), which is what the check exists to stop. Tidy it away.
            (ROOT / 'crates/local/ai-comfy-env/evil.py').unlink(missing_ok=True)
    saved = OUT / (group + '-mutations.json')
    if only and saved.exists():
        # A filtered rerun updates its own entries and keeps the rest.
        merged = {r['mutation']: r for r in json.loads(saved.read_text(encoding='utf-8'))}
        merged.update({r['mutation']: r for r in results})
        results = list(merged.values())
    saved.write_text(json.dumps(results, indent=2), encoding='utf-8')
    survivors = [r['mutation'] for r in results if not r['caught_by_runtime_test'] and not r.get('equivalent') and not r.get('skipped')]
    skipped = [r['mutation'] for r in results if r.get('skipped')]
    equivalent = [r['mutation'] for r in results if r.get('equivalent')]
    print(json.dumps({'mutations': len(results), 'caught': sum(r['caught_by_runtime_test'] for r in results), 'equivalent': equivalent, 'skipped': skipped, 'survivors': survivors}))
    if survivors:
        raise SystemExit(1)


main()
