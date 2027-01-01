// TypeScript mirrors of the Rust wire contracts (crates/roomlab-core/src/contracts.rs).
// JSON Schema files generated from the Rust types live in /contracts.

export type OriginKind = "HUMAN" | "AGENT" | "NARRATOR" | "WORLD" | "TOOL" | "SYSTEM";
export type AudienceScope = "ROOM_MEMBERS" | "DIRECT" | "PARENT_ONLY" | "LOCATION" | "OPERATOR_ONLY" | "ACTOR_ONLY" | "PUBLIC";
export type RoomKind = "COMMONS" | "GUILD" | "STORY" | "CRUCIBLE";
export type Confidence = "COMMIT" | "LEAN" | "HELD_OPEN";
export type LaneOwner = "SOMA_EXPRESSION" | "CHARACTER" | "READER_HYPOTHETICAL";
export type SomaMode = "OFF" | "LIGHT" | "STANDARD" | "EXPRESSIVE";
export type Cognition = "L0_SCRIPTED" | "L1_REACTIVE" | "L2_AGENTIC" | "L3_CONTINUOUS";
export type ProviderKind = "DEMO" | "LOCAL_CONNECTED" | "MANAGED_LOCAL" | "CLOUD_OPT_IN";
export type ViewRole = "OPERATOR" | "PARTICIPANT";
export type ActionKind =
  | "LOOK" | "INSPECT" | "MOVE" | "SPEAK" | "WHISPER" | "TAKE" | "DROP" | "USE" | "WAIT" | "ASK"
  | "REQUEST_SPAWN" | "NO_OP" | "SUMMON" | "TOOL" | "REPORT_PROGRESS" | "REPORT_FINAL" | "ASK_PARENT"
  | "ASSIGN_TASK" | "UPDATE_TASK" | "KNOCK" | "SHOUT" | "LOOK_UP" | "SEARCH_WEB";
export const ALL_ACTIONS: ActionKind[] = [
  "SPEAK", "ASK", "WHISPER", "NO_OP", "WAIT", "TOOL", "LOOK", "INSPECT", "MOVE", "TAKE", "DROP", "USE",
  "SUMMON", "REQUEST_SPAWN", "ASSIGN_TASK", "UPDATE_TASK", "REPORT_PROGRESS", "REPORT_FINAL", "ASK_PARENT", "KNOCK", "SHOUT",
];

export interface ReactionLane { owner: LaneOwner; owner_name?: string | null; steps: string[] }

export interface MessageView {
  message_id: string; room_id: string; channel_id: string; author_id: string; author_kind: OriginKind;
  recipient_ids: string[]; visibility: AudienceScope; text: string; attachments: string[]; modality: string;
  source_event_id: string; render_status: "DRAFT" | "FINAL"; reaction_lane?: ReactionLane | null;
  confidence?: Confidence | null; is_demo: boolean; model_id?: string | null; seq: number;
  author_name: string; author_icon: string; recipient_names: string[]; private: boolean; chain_depth: number;
  /** Written, but not shown until everyone has answered. */
  held: boolean;
  /** When it was posted, in UTC. */
  at?: string | null;
  made?: { ms: number; thinking: Thinking; thinking_tokens?: number | null } | null;
}

export interface DeletedRoom { id: string; kind: RoomKind; name: string; deleted_at: string }

export interface MemberInfo {
  agent_id: string; display_name: string; icon: string; kind: string; role: string; status: string;
  post_scope: string; cognition: Cognition; model_route: string; parent_agent_id?: string | null;
}

export interface RoomSettings {
  spawn_policy: "DISABLED" | "APPROVAL_REQUIRED" | "UNIVERSAL_CAPPED" | "DELEGATED" | "WORLD_GATED";
  max_active_children: number; max_children_per_parent: number; child_max_turns: number; child_ttl_seconds: number;
  child_max_output_tokens: number; plain_text_as_speak: boolean; narrative_resolution: "MINIMAL" | "BALANCED" | "CINEMATIC";
  unavailable_policy: string; org_mode: "MANUAL" | "ASSISTED" | "SELF_ORGANIZING"; default_model_route: string;
  soma_enabled: boolean; read_only: boolean; private_info_policy: "BLOCK" | "TRUSTED_DISCRETION"; open_chat: boolean;
  /** How long agents go on among themselves until the person writes again. */
  talk_length: "SHORT" | "LONG" | "UNTIL_PAUSED";
  blind_first: boolean; shuffle_order: boolean; copy_check: boolean; fact_check: boolean;
  recall: boolean; memory_card: boolean; memory_everywhere: boolean; memory_ask: boolean; follow_up: boolean;
}

export interface RoomInfo { id: string; kind: RoomKind; name: string; settings: RoomSettings; rule_revision: number; members: MemberInfo[] }

/** An attachment as the chat shows it: `text` for a text file, `url` for a picture. */
/** The web page a text came from. Cited: a source an agent named, with the part it read. */
export interface PageSource { asked: string; url: string; title: string; read_at: string; cited: boolean; cut: boolean }
export interface ShownAttachment { name: string; mime: string; text?: string | null; url?: string | null; source?: PageSource | null }
export interface WebAsked { at: string; kind: "LINK" | "SEARCH" | "PAGE"; what: string; who: string; room: string; result: string | null }

export interface AgentSummary {
  id: string; display_name: string; icon: string; kind: string; cognition: Cognition; model_route: string; status: string;
  soma_mode: SomaMode; parent_agent_id?: string | null; spawn_type?: string | null; role: string; queued_jobs: number;
  running_jobs: number; calls: number; output_tokens: number; demo_turns: number; model_id?: string | null;
  /** A character of a story, which can't be added to other rooms. */
  in_story: boolean;
}

export interface AgentProfile {
  schema_version: string; agent_id: string; display_name: string; icon: string; model_route: string;
  cognition: Cognition; soma_mode: SomaMode; persona: string; directive: string;
  character: {
    role: string; motivation_core: string; motivation_lock: string; secondary_drives: string[]; role_rigidity: string;
    description_detail: string; expressive_style: string; social_axes: { sociability: number; skepticism: number; expressivity: number };
    belief_update_policy: string; temperament_variance: number;
  };
  knowledge: { private_namespace: string; readable_mounts: string[]; initial_beliefs: { claim: string; status: string; source_ref: string }[] };
  autonomy: { policy: string; may_propose_new_goals: boolean; may_choose_silence: boolean; allowed_actions: ActionKind[] };
  limits: { turn_output_tokens: number; max_queued_calls: number };
  demo_policy?: string | null;
  thinking?: Thinking | null;
  /** The agent's own model. Left out: the one chosen in Settings. */
  model_id?: string | null;
  /** Looks things up when asked, instead of taking part in the talk. */
  researcher?: boolean;
  /** May neither search the web nor have Scout look things up. */
  no_lookups?: boolean;
}

export interface Track { id: string; name: string; icon: string }
export type ClipState = "SAID" | "QUIET" | "FAILED" | "DROPPED" | "WAITING" | "WRITING";
export interface Clip {
  id: string; track: string; asked_ms?: number | null; start_ms?: number | null; end_ms?: number | null; state: ClipState;
  message_id?: string | null; text?: string | null; private: boolean; blind: boolean; because?: string | null;
  reason?: string | null; outcome?: string | null; model?: string | null; thinking?: Thinking | null;
}
export interface Timeline { tracks: Track[]; clips: Clip[]; now_ms: number; more: boolean }

export type BenchSetting = "NONE" | "THINKING" | "BLIND_FIRST" | "COPY_CHECK" | "SOMA" | "MODEL" | "RECALL" | "MEMORY_CARD" | "FACT_CHECK";
export type BenchMark = "RIGHT" | "PARTLY" | "UNSURE" | "WRONG" | "CHECK";
export type BenchStatus = "RUNNING" | "DONE" | "STOPPED" | "FAILED" | "INTERRUPTED";
export interface BenchPlan { set: string; setting: BenchSetting; agents: number; repeats: number; other_model?: string | null }
export interface BenchListed { id: string; created_at: string; status: BenchStatus; plan: BenchPlan; arms: string[]; done: number; total: number; revealed: boolean; to_judge: number }
export interface BenchOverview { sets: { id: string; name: string; about: string; cases: number }[]; tests: BenchListed[]; live?: string | null }
export interface BenchAnswer {
  agent_id: string; agent: string; text?: string | null; ms?: number | null; write_ms?: number | null; tokens?: number | null; thinking_tokens?: number | null;
  model?: string | null; saw_others: number; had_it_in_view?: boolean | null; copied_words?: number | null; auto: BenchMark; mark?: BenchMark | null;
}
export interface BenchTrial { n: number; case: string; arm?: number | null; round: number; answers: BenchAnswer[] }
export interface BenchArm {
  name: string; expected: number; right: number; partly: number; unsure: number; wrong: number; unjudged: number; silent: number; copied: number;
  first_ms?: number | null; all_ms?: number | null;
}
export interface BenchView {
  id: string; plan: BenchPlan; app_version: string; created_at: string; finished_at?: string | null; status: BenchStatus; why?: string | null; arms: string[];
  fixed: Record<string, unknown>; total: number; trials: BenchTrial[]; revealed: boolean; to_judge: number; summary: BenchArm[];
  verdict?: { first_better: number; second_better: number; same: number; chance: number } | null;
  cases: { id: string; about: string; before: string[]; filler: number; question: string }[];
}

export type Thinking = "ON" | "OFF";

export interface ProviderConfig {
  provider_kind: ProviderKind; base_url: string; model_id?: string | null; remote_acknowledged: boolean;
  timeout_secs: number; temperature: number; reasoning_allowance_tokens: number; pictures?: "AUTO" | "ON" | "OFF";
  thinking?: Thinking; parallel_replies?: number;
}

export interface Settings {
  first_run_complete: boolean; mode: string; settings_mode: "SIMPLE" | "ADVANCED"; active_run_id?: string | null;
  provider: ProviderConfig; demo_turn_delay_ms: number; reduced_motion: string; spawn_mode: "OFF" | "ASK" | "AUTO_WITH_CAP";
  max_children: number; soma_default: SomaMode; pause_cancels_inflight: boolean;
  managed_llama_exe?: string | null; managed_model_path?: string | null;
}

export interface Boot {
  app_version: string; exe?: string | null; schema_version: string; settings: Settings; data_dir: string; exports_dir: string;
  notice?: string | null; portable: boolean; view_role: ViewRole; webview_version?: string | null; secret_set: boolean; web_access: boolean;
}

export interface ModelInfo { id: string; loaded?: boolean | null; vision?: boolean | null; context?: number | null }
/** A reply you are still waiting for because no model answered. */
export interface LostTurn { job_id: string; agent_id: string; agent_name: string; room_id: string; why: string }
export interface ProviderHealth { ok: boolean; base_url: string; is_loopback: boolean; models: ModelInfo[]; diagnosis: string; latency_ms?: number | null }

export interface RuntimeStatus {
  status: {
    run_id: string; run_name: string; session_type: string; mode: string; contaminated: boolean; paused: boolean;
    identities_active: number; identities_dormant: number; children_active: number; queued_jobs: number; running_jobs: number;
    failed_jobs: number; spawn_pending_approval: number; used_turns: number; budget_turns: number; used_output_tokens: number;
    budget_output_tokens: number; last_seq: number; sim_time_ms: number; errors: number; lost_turns: LostTurn[]; notes_waiting: { agent_id: string; notes: number }[];
  };
  provider_kind: ProviderKind; model_id?: string | null; endpoint: string; endpoint_loopback: boolean;
  model_loaded?: boolean | null; provider_reachable?: boolean | null; concurrency: number; view_role: ViewRole;
}

export interface RunSummary { id: string; name: string; scenario_id?: string | null; session_type: string; mode: string; contaminated: boolean; created_at: string; events: number; parent_run_id?: string | null }
export interface ScenarioDef { id: string; room: RoomKind; title: string; question: string; how_to_run: string; requires?: string | null }

export interface SpawnRow {
  request_id: string; parent_agent_id: string; parent_name: string; room_id: string; spawn_type: string; state: string;
  reason_code: string; display_name: string; objective: string; child_agent_id?: string | null; effective?: Record<string, unknown> | null;
  turns_used?: number | null; max_turns?: number | null; expires_wall_ms?: number | null; end_reason?: string | null;
}

export interface EventEnvelope {
  schema_version: string; event_id: string; run_id: string; room_id?: string | null; seq: number; sim_time_ms: number;
  wall_time_utc: string; event_type: string; origin: { kind: OriginKind; id: string }; audience_scope: AudienceScope;
  payload: Record<string, unknown>; parent_event_ids: string[];
}

export interface DraftUpdate { run_id: string; job_id: string; agent_id: string; agent_name: string; room_id: string; text: string; done: boolean; held: boolean }

export interface Memory {
  id: string; agent_id: string; room_id: string; kind: "NOTE" | "QUESTION" | "PROMISE"; text: string; message_id: string | null;
  author_id: string; author_name: string; about_id: string | null; private: boolean; status: string; pinned: boolean; made_by: string;
  replaces: string | null; seq: number; at: string;
}
export interface MemoryChange { text?: string; pinned?: boolean; private?: boolean; status?: string }

export interface SawFile { id: string; name: string; shown: number; total: number }
export interface SawPicture { id: string; name: string; status: string }
export interface CopiedFrom { message_id: string; author_id: string; words: number; outcome: string }
export interface Receipt {
  audience: string; template: string; rule_revision: number;
  saw: { messages: string[]; items: number; files: SawFile[]; notes: { id: string; title: string; version: number }[]; blind: boolean; recalled: string[]; remembered: string[]; reminded: string | null; doubts: { question: string; said: string; known: string }[] };
  pictures: SawPicture[];
  sent: { why: string; at_ms: number; max_tokens: number; fingerprint: string; result: string | null }[];
  copied: CopiedFrom | null;
  looked_up: { kind: "SHARED" | "SEARCH" | "PAGE" | "LEFT_OUT"; what: string; result: string }[];
}
export interface SeenLine { message_id: string; seq: number; author: string; start: string }
export interface ReplyReceipt {
  receipt: Receipt | null; model: string | null; requested_model: string | null; started_ms: number | null; ms: number | null;
  prompt_tokens: number | null; sampling: unknown; seen: SeenLine[]; recalled: SeenLine[]; earlier: number;
}
export interface ActionResult { request_id: string; accepted: boolean; executed: boolean; reason_code: string; result_event_ids: string[]; resolved_at_seq: number; detail?: string | null }

export interface OrgEdge { id: string; room_id: string; from_id: string; to_id: string; relation: string }
export interface TaskCluster {
  cluster_id: string; room_id: string; goal: string; owner_agent_id: string; status: string; assignees: string[]; priority: number;
  dependencies: string[]; verification_criteria: string[]; human_action_needed: boolean; notes: { by: string; note: string; seq: number }[];
}

export interface IntentCard { intended_stance: string; intended_lane: string; load_bearing_cue: string; predicted_misread: string; what_counts_as_hit: string }

export interface CompiledPrompt { agent_id: string; segments: { label: string; text: string }[]; resource_refs: string[]; observation_count: number; token_estimate: number; template_hash: string; rule_revision: number; audience: string; withheld: number }
