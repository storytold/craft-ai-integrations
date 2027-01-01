"""Deliberate-bug cases for group `ch`: conversations with tool results
(`ai-core/src/chat.rs`, the OpenAI-compatible adapter and the client around them).

Loaded by mutation_check.py. Each case breaks one rule and names the test that should notice.
Format: (name, file, old, new, package, test target, test filter).
"""
K = 'crates/foundation/ai-core/src/chat.rs'
M = 'craft-ai-core'
A = 'crates/api/ai-openai/src/chat.rs'
S = 'crates/api/ai-openai/src/stream.rs'
OA = 'craft-ai-openai'
CL = 'craft-ai-client'

CH = [
    ('order-not-checked', 'crates/foundation/ai-core/src/request.rs', '        crate::chat::check(self, limits)?;\n', '', M, 'lib', 'out_of_order'),
    ('model-may-speak-first', K, 'if !person_spoke {', 'if false {', M, 'lib', 'out_of_order'),
    ('open-call-may-be-skipped', K, '_ if !waiting.is_empty() => return Err(unanswered()),', '_ if false => return Err(unanswered()),', M, 'lib', 'out_of_order'),
    ('open-call-may-end-it', K, '    if !waiting.is_empty() {\n        return Err(unanswered());', '    if false {\n        return Err(unanswered());', M, 'lib', 'out_of_order'),
    ('call-answered-twice', K, 'waiting.swap_remove(at);', 'let _ = at;', M, 'lib', 'out_of_order'),
    ('model-may-speak-last', K, 'if model_spoke_last {', 'if false {', M, 'lib', 'out_of_order'),
    ('turn-text-unbounded', K, 'is_none_or(|n| n > most)', 'is_none_or(|_| false)', M, 'lib', 'text_limit'),
    ('repeated-id-accepted', K, '!usable_id(&call.id) || !ids.insert(call.id.as_str())', '!usable_id(&call.id) || (!ids.insert(call.id.as_str()) && false)', M, 'lib', 'unusable_reply'),
    ('unusable-id-accepted', K, '!usable_id(&call.id) || !ids.insert(call.id.as_str())', '!ids.insert(call.id.as_str())', M, 'lib', 'unusable_reply'),
    ('parse-error-quotes-the-words', K, '.map_err(|_| AiError::invalid("a conversation input could not be read"))', '.map_err(|e| AiError::invalid(e.to_string()))', M, 'lib', 'unusable_reply'),
    ('made-up-id-repeats', K, '!usable_id(&call.id) || taken.contains(&call.id)', '!usable_id(&call.id)', M, 'lib', 'made_up_ids'),
    ('tool-call-id-dropped', A, 'call.get("id").and_then(Value::as_str).unwrap_or_default()', '""', OA, 'conversation', 'goes_back'),
    ('streamed-id-dropped', S, 'id.clone_into(&mut slot.id);', '', OA, 'conversation', 'streamed_tool_calls'),
    ('tool-only-reply-fails-as-json', A, 'if structured && !only_tools {', 'if structured {', OA, 'conversation', 'ask_for_a_tool_first'),
    ('conversation-words-in-record', 'crates/app/ai-client/src/run_record.rs', 'prompts.extend(said.iter().map(String::as_str));', '', CL, 'run_record', 'words_of_a_conversation'),
    ('tool-arguments-in-record', 'crates/app/ai-client/src/run_record.rs', 'Event::ToolCall { arguments, .. } => results.push(arguments),', 'Event::ToolCall { .. } => {}', CL, 'run_record', 'words_of_a_conversation'),
]
