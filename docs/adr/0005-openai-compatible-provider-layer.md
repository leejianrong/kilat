# ADR-0005: One OpenAI-compatible provider interface, with a JSON-in-text fallback

- Status: Accepted
- Date: 2026-12-27
- Deciders: Jian

## Context

The core promise is "any model with vision". Most hosted vendors and local runners (Ollama, llama.cpp server, vLLM)
expose an OpenAI-compatible chat endpoint with image parts. Tool-calling support varies, especially in small local models.

## Decision

The provider client speaks OpenAI-compatible chat completions with image input. Config is a base URL, a model
name and an optional key. Actions are requested as tool calls. If a model does not support tools, the client asks for
a single JSON object in the reply, validates it against the action schema, and re-prompts on failure. Native
adapters for other APIs are added only when a model cannot be reached through a compatible endpoint.

## Alternatives considered

| Option | Why not |
|--------|---------|
| LiteLLM or a vendor SDK | Adds a Python dependency to a Rust core and hides wire behaviour we need to control |
| One native adapter per vendor | Many adapters to maintain before knowing which are needed |
| Tool calls only | Excludes many local models |

## Consequences

Any compatible endpoint works with a config edit. Vendors with non-compatible APIs need a gateway or a later
adapter. Small models using the JSON fallback will fail more often, and the eval suite makes that visible per model.
