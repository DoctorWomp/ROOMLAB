# Security and epistemic boundaries

| Boundary | Enforcement (file) | Test evidence |
|---|---|---|
| Model output is untrusted data | `actions.rs` parse → `apply_in_tx` (schema, actor ACTIVE, membership, capability, state) | T23, T36, T56 |
| Only delivered observations reach a prompt | `comms.rs` delivery → `observations`; `context.rs` joins reader's observations only | T04, T14, T28 |
| Knowledge ACL deny-by-default, filtered inside SQL | `knowledge.rs` `AUTH_SQL` | T28, T29, T38 |
| DM replies stay private; public prompts carry no private material | `audience.rs` (Gate), `scheduler.rs` `private_with`, `actions.rs` `keep_private` | `p1_private_audience.rs` |
| Pictures follow the same rule; copies sent to a model lose hidden data (EXIF/GPS); remote servers get them only on *Always send* | `context.rs` `compile`, `attachments.rs` `for_model`, `runner.rs` `can_see` | `p2_pictures.rs` |
| Permission taken back while a reply is being written stops that reply | `actions.rs` `outdated`, `runner.rs` requeue, `audience.rs` `allows_action_result` | `p4_review.rs`, `p4_runner.rs` |
| A picture stays with its room and message until shared; an unsent message stays in its room | `comms.rs` `check_attachments`, `src/lib/drafts.ts` | `p4_review.rs`, `drafts.test.ts`, GUI smoke |
| After Cancel nothing from a turn under way is committed | `lib.rs` `request_cancel`, `actions.rs` `submit_action` | `p4_runner.rs` |
| Unauthorized == nonexistent | `knowledge::read_resource` | T38 |
| World truth / sealed keys never to agents | `KnowledgeKind::WorldTruth`, `HiddenTestKey` + `Sealed/OperatorOnly` excluded from `AUTH_SQL` | T29, T42, T49 |
| Narrator cannot add facts | `narrative::validate_grounding`; deterministic renderer receives observable facts only | T43 |
| Spawn is a request; depth 1; caps; explicit handoff only | `spawn.rs` | T30–T35, T60 |
| Org rank ≠ permissions | capabilities from profile `allowed_actions`; org edges only gate ASSIGN_TASK routing | T35 |
| No shell/code/network/file tools for agents (S1 only) | `tools.rs` allowlist; unknown ⇒ UNSAFE_TOOL_DISABLED | T56 |
| Nothing is fetched while web access is off (the default); each request is written down before it goes out | `webaccess.rs` `fetch`, the only caller of `web.rs` | `p16_web.rs`, `web.mjs` |
| Only public web addresses: no IP numbers, home network, other ports, sign-ins or the model server, checked again on each redirect and after the name is looked up | `web.rs` `check`, `PublicOnly` | `web::tests`, `p16_web.rs` |
| Agents can't have an address opened. Only the person's links and what a Wikipedia search returned | `webaccess.rs` `read_link`, `runner/lookup.rs` | `p16_web.rs` |
| A search is written from what the whole room has read; no DMs, notes, memories or withheld answers. In a room on *Trusted discretion* only the person can ask, and agents' words are left out. `LOOK_UP` and `SEARCH_WEB` are refused from a private turn, and an agent's own search is given nothing but its question | `scout.rs` `brief`, `own_brief`, `wanted`, `actions.rs` `ask_for_lookup`, `check_search` | `p16_web.rs`, `p15_random_rules.rs` |
| Pages are data: they can't close their block, invisible text is removed, and Scout's answer is posted as words only, without addresses or mentions | `web.rs` `parse`, `scout.rs` `inside`, `tidy` | `p16_web.rs`, `scout::tests` |
| Path traversal, symlinks, junctions | `knowledge::safe_join` (component walk, reparse-point check, canonical prefix) | T37 |
| Transactions roll back fully on rejection | `Engine::tx` + `submit_action` two-phase journaling | T60 |
| Backend-enforced operator vs participant view | `Engine::view_role`, `require_operator()` on truth commands | GUI smoke, T55 |
| No cloud call without acknowledgement | `providers::authorize_endpoint` before any request | T24 |
| Secrets never in prompts/exports/settings | `ProviderConfig.api_key` `serde(skip)`, memory store, `redact.rs` | T12, T58 |
| Managed sidecar loopback-only + ephemeral key; kill only own child | `managed_llama.rs` | T57, T62 |
| Rich text cannot execute or load remote content | `src/lib/text.tsx` (no innerHTML, no links); CSP blocks remote images/frames | T07 |
| Budgets and loop caps | `scheduler.rs` chain depth, turn/token budgets checked at enqueue and claim | T17, T25 |
| Resource limits | message 4000 chars, image 8 MB / 8192 px with magic sniffing, text file 500 KB, tool rate limit, at most 8 separate questions queued per agent and room, 4 model calls at once | T59 |

## Not provided in this beta
- S2 OS sandbox and S3 VM workers (no executable tools exist to sandbox).
- OS credential storage for cloud keys (keys are session-memory only).
- Signed binaries / installer; clean-machine validation (see KNOWN_LIMITATIONS).
- Formal red-team of prompt-injection against real models: the tests prove injected text cannot change
  permissions or reach trusted segments; they do not measure how often a model *follows* injected prose.

## Limits of the private-information rule
- An agent's persona, directive and starting beliefs are always in its prompt. Don't put secrets there.
- The rule controls what an agent is shown, not what it makes of it. A model may still guess, or paraphrase something it
  was allowed to see. The text of a reply is not checked before it is posted.
- Sharing can't be undone: agents that already saw a shared message may repeat it.
- Whispers sent in Story rooms before this change were stored as nearby speech and are not reclassified.
