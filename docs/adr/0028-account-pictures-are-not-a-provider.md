# ADR 0028: Pictures for account credits are not a provider

- **Status:** accepted 28/12/2026
- **Source:** the module `account` of `craft-ai-artcraft`

## Context

A picture that a signed-in person makes with ArtCraft spends that person's credits. Everything that is registered in `ProviderFactory` can be started through `AiClient`, which a script, a workflow or an assistant can reach. A `Job` also ends with the app, while a picture that was paid for has to be finished after a restart.

## Decision

The route is a module of its own in `craft-ai-artcraft`, behind the feature `account`. It does not implement `Provider`, and `ProviderFactory` does not know it. Only `Actor::Person` can approve a request, and an approval sends at most one. The app gives the session through the trait `AccountSession`, so the module does not depend on a way to sign in. The person's permission uses the shared `Disclosure`, `ConsentTerm` and consent file.

## Consequences

An app calls the module directly, and a tool binding cannot select it. Its models are not in the shared model picker. A new way to sign in needs only another implementation of `AccountSession`. Guide: [Pictures with an ArtCraft account, and AI Enlarge](../adopting/account-pictures.md).
