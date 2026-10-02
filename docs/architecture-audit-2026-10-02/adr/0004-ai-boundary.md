# ADR-0004: AI as an explicit, replaceable capability

- Status: Proposed
- Date: 2026-10-02
- Scope: Web/Cloud/AI and optional Desktop AI

## Решение
The AI service stays stateless and owns model adapters/inference only. Cloud AI requests flow through authenticated FastAPI. Desktop local analysis remains independent; any future cloud AI call requires the separate `cloudAiAllowed` permission. Responses are versioned suggestions with model/version metadata and do not mutate confirmed user state.

## Причины
The current boundary isolates model runtime from user persistence and keeps Web out of direct model access. Adapter packaging and readiness checks already provide a safe extension point.

## Альтернативы и отказ
- AI service owns Materials/users: rejected because it duplicates Cloud identity and durable state.
- Browser or Desktop directly calls AI: rejected because it bypasses backend auth/model policy and complicates secrets.
- Describe mock vectors as semantic quality: rejected; current adapters are infrastructure fixtures only.

## Последствия
Before production claims, integrate a real adapter, model resource limits, quality evaluation, latency/failure policy and observability. Ensure deployment keeps current unauthenticated AI endpoints private. Model/version/dimensions must be recorded with embeddings.

## Нельзя случайно нарушать
AI output is never user-confirmed state; local-only content never reaches AI; API tokens/credentials are not embedded in model packages; mock output is not advertised as production semantic retrieval.