# ADR 0030: A conversation is typed inputs, in order

- **Status:** proposed 01/01/2027
- **Source:** the module `chat` of `craft-ai-core`, asked for by [wordcraft#10606](https://github.com/storytold/wordcraft/pull/10606)

## Context

An assistant works in steps: the model asks for a tool, the app runs it, and the model reads the answer. A request could carry only prompts, and a tool call reached the app without the id its answer must name, so no app could send a second step. [#65](https://github.com/storytold/craft-ai-integrations/pull/65) solves it inside one adapter by carrying raw OpenAI messages, which no other adapter can read.

## Decision

Two input roles join `prompt`: `assistant` holds an `AssistantTurn` (text and tool calls) and `tool-result` holds a `ToolResult`. Both are our own JSON types, sent as `application/json` and counted as text. `Event::ToolCall` gains an `id`. `Request::validate` checks the order, so every adapter refuses the same broken conversation before sending. The model's spec lists which of the two roles it takes. An adapter maps the types to its own service and makes up an id when the service gives none.

They are inputs, not a new field on `Request`, because consent, run records and model checks already read inputs. A new field would be missed by any of them that was not changed.

## Consequences

- Nothing is stored in this layer. The app keeps the conversation, runs the tools and asks the person before a tool changes anything.
- A yes to sending text for `text.complete` also covers tool results, because they are text under the same capability. An app whose tools read more than the person can see should say so itself.
- A connection saved before this change does not list the new roles until its models are read again. Until then a second step is refused, with nothing sent.
- Only the OpenAI-compatible adapter maps conversations so far. Pictures and files inside a conversation are not covered.
