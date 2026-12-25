import "server-only";

/**
 * Server-side client for the Rust Elo Core service (`services/elo-core`).
 *
 * This module is intentionally server-only: it reads `ELO_INTERNAL_SECRET`
 * and sends it as `X-Elo-Internal-Secret` alongside the organization from the
 * authenticated session. Never import it from a Client Component.
 *
 * Route reference: `services/elo-core/src/api/mod.rs`.
 */

export type AutonomyMode = "manual" | "semi_auto" | "auto";

export interface EloStatus {
  ok?: boolean;
  service?: string;
  version?: string;
  simulation_mode?: boolean;
  auto_send_enabled?: boolean;
  ai_configured?: boolean;
  online?: boolean;
  [key: string]: unknown;
}

export interface EloAgentConfig {
  organization_id: string;
  personality: string;
  goals: string;
  autonomy_mode: AutonomyMode | string;
  primary_provider: string;
  primary_model: string;
  fallback_provider: string | null;
  fallback_model: string | null;
  openai_compat_base_url: string | null;
  max_tokens_per_msg: number;
  daily_token_limit: number;
  daily_cost_limit_usd: number;
  max_message_chars: number;
  simulation_mode: boolean;
  active: boolean;
  updated_at: string;
}

export type UpdateEloAgentConfig = Partial<{
  personality: string;
  goals: string;
  autonomy_mode: AutonomyMode | string;
  primary_provider: string;
  primary_model: string;
  fallback_provider: string | null;
  fallback_model: string | null;
  openai_compat_base_url: string | null;
  max_tokens_per_msg: number;
  daily_token_limit: number;
  daily_cost_limit_usd: number;
  max_message_chars: number;
  simulation_mode: boolean;
  active: boolean;
}>;

export interface EloKnowledgeDocument {
  id: string;
  organization_id: string;
  title: string;
  category: string;
  content: string;
  tags: string[];
  verified: boolean;
  active: boolean;
  created_at: string;
  updated_at: string;
}

export interface CreateEloKnowledgeInput {
  title: string;
  category?: string;
  content: string;
  tags?: string[];
  verified?: boolean;
}

export interface EloLead {
  id: string;
  organization_id: string;
  person_type: string;
  full_name: string | null;
  company_name: string | null;
  cnpj: string | null;
  cpf_hash: string | null;
  creci: string | null;
  cnae: string | null;
  city: string | null;
  state: string | null;
  neighborhood: string | null;
  email: string | null;
  phone: string | null;
  whatsapp: string | null;
  registration_status: string | null;
  source: string;
  dedup_key: string;
  score: number;
  stage: string;
  intent: string;
  do_not_contact: boolean;
  opt_out_reason: string | null;
  opt_out_at: string | null;
  raw_metadata: unknown;
  agent_memory: unknown;
  external_crm_id: string | null;
  created_at: string;
  updated_at: string;
}

export interface NewEloLeadInput {
  person_type?: string | null;
  full_name?: string | null;
  company_name?: string | null;
  cnpj?: string | null;
  cpf?: string | null;
  creci?: string | null;
  cnae?: string | null;
  city?: string | null;
  state?: string | null;
  neighborhood?: string | null;
  email?: string | null;
  phone?: string | null;
  whatsapp?: string | null;
  registration_status?: string | null;
  source?: string | null;
  raw_metadata?: unknown;
}

export interface EloConversationMessage {
  id: string;
  organization_id?: string;
  lead_id?: string;
  direction: string;
  channel: string;
  body: string;
  status: string;
  idempotency_key?: string | null;
  external_message_id?: string | null;
  ai_model?: string | null;
  tokens_used?: number | null;
  cost_usd?: number | null;
  metadata?: unknown;
  created_at: string;
}

export interface EloLeadDetail {
  lead: EloLead;
  messages: EloConversationMessage[];
}

export interface EloLeadMemory {
  lead_id?: string;
  memory?: unknown;
}

export interface EloQualificationResult {
  score: number;
  stage: string;
  reasons: string[];
  is_broker_cnae: boolean;
  has_contact_channel: boolean;
  person_type: string;
}

export interface EloOptOutResult {
  opted_out: boolean;
  lead_id: string;
  reason: string;
}

export interface EloAgentToolCall {
  tool: string;
  result: unknown;
}

export interface EloAgentRunResult {
  provider?: string;
  model?: string;
  tokens_used?: number;
  cost_usd?: number;
  tool_calls?: EloAgentToolCall[];
  response?: string;
}

export interface EloImportSummary {
  total_rows: number;
  imported: number;
  skipped: number;
  errors: string[];
}

/**
 * Normalized CNPJ payload returned by Elo Core (built from the BrasilAPI
 * response). The original BrasilAPI JSON is preserved in `raw_metadata`.
 */
export interface EloCnpjLookup {
  person_type?: string;
  full_name?: string | null;
  company_name?: string | null;
  cnpj?: string | null;
  cnae?: string | null;
  city?: string | null;
  state?: string | null;
  neighborhood?: string | null;
  email?: string | null;
  phone?: string | null;
  registration_status?: string | null;
  source?: string | null;
  raw_metadata?: Record<string, unknown> | null;
}

export interface EloProspectingFilters {
  cnaes?: string[];
  city?: string | null;
  state?: string | null;
  limit?: number;
  dry_run?: boolean;
}

export interface EloProspectingResult {
  kind?: string;
  totalRows?: string;
  rows?: Array<{ f?: Array<{ v?: unknown }> }>;
  [key: string]: unknown;
}

export interface EloMetrics {
  total_leads: number;
  qualified_leads: number;
  hot_leads: number;
  opt_out_leads: number;
  pending_followups: number;
  messages_simulated: number;
  messages_sent: number;
  ai_tokens_today: number;
  ai_cost_today_usd: number;
  ai_cache_hits_today: number;
  ai_requests_today: number;
}

export interface EloQuotaLimits {
  bigquery_max_bytes_billed: number;
  bigquery_daily_query_limit: number;
  ai_daily_token_limit: number;
  ai_daily_cost_limit_usd: number;
}

export interface EloQuotaUsageRow {
  quota_date: string;
  source: string;
  queries_count: number;
  bytes_billed: number;
  updated_at: string;
}

export interface EloQuotas {
  limits: Partial<EloQuotaLimits>;
  quotas: EloQuotaUsageRow[];
}

export interface EloToolAuditLog {
  id: string;
  organization_id?: string;
  lead_id: string | null;
  tool_name: string;
  input_json: unknown;
  output_json: unknown;
  status: string;
  duration_ms: number;
  actor: string;
  created_at: string;
}

export interface EloToolDefinition {
  type?: string;
  function?: {
    name?: string;
    description?: string;
    parameters?: unknown;
  };
}

export interface EloAgentToolsAndAudit {
  tools: EloToolDefinition[];
  audit_logs: EloToolAuditLog[];
}

export interface EloLeadFilters {
  q?: string;
  cnae?: string;
  state?: string;
  stage?: string;
  person_type?: string;
  limit?: number;
  offset?: number;
}

export interface EloLeadListResult {
  leads: EloLead[];
  total: number;
}

export type EloCoreErrorCode =
  | "ELO_CORE_UNAVAILABLE"
  | "ELO_CORE_TIMEOUT"
  | "ELO_CORE_ABORTED"
  | "ELO_CORE_HTTP_ERROR"
  | "ELO_CORE_AUTH_ERROR"
  | "ELO_CORE_INVALID_REQUEST";

export interface EloCoreErrorOptions {
  code: EloCoreErrorCode | string;
  status?: number;
  offline?: boolean;
  cause?: unknown;
}

/** Structured, browser-safe error raised by this client. Contains no secrets. */
export class EloCoreError extends Error {
  readonly code: EloCoreErrorCode | string;
  readonly status: number;
  readonly offline: boolean;

  constructor(message: string, options: EloCoreErrorOptions) {
    super(message);
    this.name = "EloCoreError";
    this.code = options.code;
    this.status = options.status ?? 502;
    this.offline = options.offline ?? false;
    if (options.cause !== undefined) {
      (this as Error & { cause?: unknown }).cause = options.cause;
    }
  }

  /** Safe payload for route handlers; never includes the internal URL or secret. */
  toJSON(): { ok: false; error: { code: string; message: string; offline: boolean } } {
    return {
      ok: false,
      error: {
        code: this.code,
        message: this.message,
        offline: this.offline,
      },
    };
  }
}

export function isEloCoreError(error: unknown): error is EloCoreError {
  return error instanceof EloCoreError;
}

export const ELO_CORE_DEFAULT_URL = "http://127.0.0.1:8080";

const DEFAULT_TIMEOUT_MS = 15_000;
const MIN_TIMEOUT_MS = 1_000;
const MAX_TIMEOUT_MS = 120_000;

function eloCoreBaseUrl(): string {
  const raw = process.env.ELO_CORE_URL?.trim();
  return (raw || ELO_CORE_DEFAULT_URL).replace(/\/+$/, "");
}

function defaultTimeoutMs(): number {
  const parsed = Number(process.env.ELO_CORE_TIMEOUT_MS);
  if (!Number.isFinite(parsed)) return DEFAULT_TIMEOUT_MS;
  return Math.min(MAX_TIMEOUT_MS, Math.max(MIN_TIMEOUT_MS, Math.trunc(parsed)));
}

function buildCoreUrl(path: string): string {
  const normalized = path.startsWith("/") ? path : `/${path}`;
  if (normalized.startsWith("//") || /[\r\n]/.test(normalized)) {
    throw new EloCoreError("Caminho inválido para o Elo Core.", {
      code: "ELO_CORE_INVALID_REQUEST",
      status: 400,
    });
  }
  return `${eloCoreBaseUrl()}${normalized}`;
}

function buildCoreHeaders(organizationId?: string, input?: HeadersInit): Headers {
  const headers = new Headers(input);
  headers.delete("x-elo-internal-secret");
  headers.delete("x-elo-organization-id");
  if (!headers.has("accept")) headers.set("Accept", "application/json");
  headers.set("X-Elo-Internal-Secret", process.env.ELO_INTERNAL_SECRET ?? "");
  if (organizationId) headers.set("X-Elo-Organization-Id", organizationId);
  return headers;
}

export interface EloCoreRequestInit {
  method?: string;
  headers?: HeadersInit;
  body?: BodyInit | null;
  organizationId?: string;
  timeoutMs?: number;
  signal?: AbortSignal;
}

/**
 * Low-level fetch against Elo Core. Returns the raw Response (including
 * non-2xx) and throws EloCoreError only for transport/timeout failures.
 */
async function rawCoreFetch(path: string, init: EloCoreRequestInit = {}): Promise<Response> {
  const url = buildCoreUrl(path);
  const timeoutMs = init.timeoutMs ?? defaultTimeoutMs();
  const controller = new AbortController();
  let timedOut = false;
  const timer = setTimeout(() => {
    timedOut = true;
    controller.abort();
  }, timeoutMs);
  const abortListener = () => controller.abort();
  if (init.signal) {
    if (init.signal.aborted) controller.abort();
    else init.signal.addEventListener("abort", abortListener, { once: true });
  }

  try {
    return await fetch(url, {
      method: init.method ?? "GET",
      headers: buildCoreHeaders(init.organizationId, init.headers),
      body: init.body ?? undefined,
      signal: controller.signal,
      cache: "no-store",
      redirect: "error",
    });
  } catch (error) {
    if (timedOut) {
      throw new EloCoreError("O Elo Core demorou para responder. Tente novamente em instantes.", {
        code: "ELO_CORE_TIMEOUT",
        status: 504,
        offline: true,
        cause: error,
      });
    }
    if (init.signal?.aborted) {
      throw new EloCoreError("Requisição cancelada.", {
        code: "ELO_CORE_ABORTED",
        status: 499,
        cause: error,
      });
    }
    console.warn(
      "[elo-core] serviço indisponível:",
      error instanceof Error ? error.message : "erro desconhecido",
    );
    throw new EloCoreError(
      "O serviço Elo Core está indisponível. Verifique se está em execução e tente novamente.",
      { code: "ELO_CORE_UNAVAILABLE", status: 503, offline: true, cause: error },
    );
  } finally {
    clearTimeout(timer);
    init.signal?.removeEventListener("abort", abortListener);
  }
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

async function readResponseBody(response: Response): Promise<unknown> {
  const text = await response.text();
  if (!text.trim()) return undefined;
  const contentType = response.headers.get("content-type") ?? "";
  const trimmed = text.trim();
  if (
    contentType.toLowerCase().includes("json") ||
    trimmed.startsWith("{") ||
    trimmed.startsWith("[")
  ) {
    try {
      return JSON.parse(text) as unknown;
    } catch {
      return text;
    }
  }
  return text;
}

function extractCoreError(body: unknown): { code?: string; message?: string } {
  if (!isRecord(body)) return {};
  const error = body.error;
  if (typeof error === "string") return { message: error };
  if (isRecord(error)) {
    return {
      code:
        typeof error.code === "string"
          ? error.code
          : typeof error.type === "string"
            ? error.type
            : undefined,
      message:
        typeof error.message === "string"
          ? error.message
          : typeof error.detail === "string"
            ? error.detail
            : undefined,
    };
  }
  if (typeof body.message === "string") return { message: body.message };
  return {};
}

function unwrapEnvelope<T>(body: unknown, status: number): T {
  if (isRecord(body)) {
    if (body.ok === false) {
      const info = extractCoreError(body);
      throw new EloCoreError(info.message ?? "O Elo Core retornou um erro.", {
        code: info.code ?? "ELO_CORE_HTTP_ERROR",
        status,
      });
    }
    if (body.ok === true && "data" in body) {
      return body.data as T;
    }
  }
  return body as T;
}

/** Typed JSON call against Elo Core, with envelope unwrapping and sanitized errors. */
async function eloCoreFetch<T>(path: string, init: EloCoreRequestInit = {}): Promise<T> {
  const response = await rawCoreFetch(path, init);
  const body = await readResponseBody(response);

  if (!response.ok) {
    const info = extractCoreError(body);
    if (response.status === 401 || response.status === 403) {
      throw new EloCoreError(
        "Não foi possível autenticar a requisição com o Elo Core.",
        { code: "ELO_CORE_AUTH_ERROR", status: response.status },
      );
    }
    if (response.status >= 500) {
      console.error(`[elo-core] erro ${response.status} em ${path}`);
      throw new EloCoreError("O Elo Core encontrou um erro interno. Tente novamente em instantes.", {
        code: "ELO_CORE_HTTP_ERROR",
        status: 502,
      });
    }
    throw new EloCoreError(
      info.message ?? `O Elo Core respondeu com erro ${response.status}.`,
      { code: info.code ?? "ELO_CORE_HTTP_ERROR", status: response.status },
    );
  }

  return unwrapEnvelope<T>(body, response.status);
}

function extractList<T>(body: unknown, keys: readonly string[]): T[] {
  if (Array.isArray(body)) return body as T[];
  if (isRecord(body)) {
    for (const key of keys) {
      const candidate = body[key];
      if (Array.isArray(candidate)) return candidate as T[];
    }
    if ("data" in body && body.data !== undefined) {
      return extractList<T>(body.data, keys);
    }
  }
  return [];
}

function extractTotal(body: unknown, fallback: number): number {
  if (isRecord(body)) {
    for (const key of ["total", "count"]) {
      if (typeof body[key] === "number") return body[key] as number;
    }
    if ("data" in body && body.data !== undefined) {
      return extractTotal(body.data, fallback);
    }
  }
  return fallback;
}

/** Returns the value of a named envelope field (`{ ok, <key> }`), else the body. */
function unwrapField<T>(body: unknown, key: string): T {
  if (isRecord(body) && key in body) return body[key] as T;
  return body as T;
}

/** Copies a record without the transport-level `ok` flag. */
function withoutOk<T>(body: unknown): T {
  if (!isRecord(body)) return body as T;
  const result: Record<string, unknown> = {};
  for (const [key, value] of Object.entries(body)) {
    if (key !== "ok") result[key] = value;
  }
  return result as T;
}

function buildLeadQuery(filters: EloLeadFilters): string {
  const params = new URLSearchParams();
  if (filters.q?.trim()) params.set("q", filters.q.trim());
  if (filters.cnae?.trim()) params.set("cnae", filters.cnae.trim());
  if (filters.state?.trim()) params.set("state", filters.state.trim().toUpperCase());
  if (filters.stage?.trim()) params.set("stage", filters.stage.trim());
  if (filters.person_type?.trim()) params.set("person_type", filters.person_type.trim());
  params.set("limit", String(filters.limit ?? 50));
  params.set("offset", String(filters.offset ?? 0));
  return params.toString();
}

function jsonInit(body: unknown): Pick<EloCoreRequestInit, "headers" | "body"> {
  return {
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  };
}

// ---------------------------------------------------------------------------
// Status & configuration
// ---------------------------------------------------------------------------

/** Reads the Elo Core `/health` endpoint (outside `/api/v1`). */
export function getEloStatus(
  organizationId?: string,
  signal?: AbortSignal,
): Promise<EloStatus> {
  return eloCoreFetch<EloStatus>("/health", {
    organizationId,
    signal,
    timeoutMs: 5_000,
  });
}

export async function getEloConfig(organizationId: string): Promise<EloAgentConfig> {
  const body = await eloCoreFetch<unknown>("/api/v1/config", { organizationId });
  return unwrapField<EloAgentConfig>(body, "config");
}

export async function updateEloConfig(
  organizationId: string,
  patch: UpdateEloAgentConfig,
): Promise<EloAgentConfig> {
  const body = await eloCoreFetch<unknown>("/api/v1/config", {
    organizationId,
    method: "PUT",
    ...jsonInit(patch),
  });
  return unwrapField<EloAgentConfig>(body, "config");
}

// ---------------------------------------------------------------------------
// Knowledge base
// ---------------------------------------------------------------------------

export async function listKnowledge(
  organizationId: string,
): Promise<EloKnowledgeDocument[]> {
  const body = await eloCoreFetch<unknown>("/api/v1/knowledge", { organizationId });
  return extractList<EloKnowledgeDocument>(body, ["documents"]);
}

export async function createKnowledge(
  organizationId: string,
  input: CreateEloKnowledgeInput,
): Promise<EloKnowledgeDocument> {
  const body = await eloCoreFetch<unknown>("/api/v1/knowledge", {
    organizationId,
    method: "POST",
    ...jsonInit(input),
  });
  return unwrapField<EloKnowledgeDocument>(body, "document");
}

export async function deleteKnowledge(
  organizationId: string,
  id: string,
): Promise<{ deleted: string }> {
  const body = await eloCoreFetch<unknown>(
    `/api/v1/knowledge/${encodeURIComponent(id)}`,
    { organizationId, method: "DELETE" },
  );
  const deleted = isRecord(body) && typeof body.deleted === "string" ? body.deleted : id;
  return { deleted };
}

// ---------------------------------------------------------------------------
// Leads, prospecting & agent actions
// ---------------------------------------------------------------------------

export async function listLeads(
  organizationId: string,
  filters: EloLeadFilters = {},
): Promise<EloLeadListResult> {
  const body = await eloCoreFetch<unknown>(
    `/api/v1/leads?${buildLeadQuery(filters)}`,
    { organizationId },
  );
  const leads = extractList<EloLead>(body, ["leads"]);
  return { leads, total: extractTotal(body, leads.length) };
}

export async function getLead(
  organizationId: string,
  id: string,
): Promise<EloLeadDetail> {
  const body = await eloCoreFetch<unknown>(
    `/api/v1/leads/${encodeURIComponent(id)}`,
    { organizationId },
  );
  return {
    lead: unwrapField<EloLead>(body, "lead"),
    messages: extractList<EloConversationMessage>(body, ["messages"]),
  };
}

export async function createLead(
  organizationId: string,
  input: NewEloLeadInput,
): Promise<EloLead> {
  const body = await eloCoreFetch<unknown>("/api/v1/leads", {
    organizationId,
    method: "POST",
    ...jsonInit(input),
  });
  return unwrapField<EloLead>(body, "lead");
}

export async function qualifyLead(
  organizationId: string,
  id: string,
): Promise<EloQualificationResult> {
  const body = await eloCoreFetch<unknown>(
    `/api/v1/leads/${encodeURIComponent(id)}/qualify`,
    { organizationId, method: "POST" },
  );
  return unwrapField<EloQualificationResult>(body, "qualification");
}

export async function runAgentOnLead(
  organizationId: string,
  leadId: string,
  prompt?: string,
): Promise<EloAgentRunResult> {
  const payload: { lead_id: string; prompt?: string } = { lead_id: leadId };
  if (prompt?.trim()) payload.prompt = prompt.trim();
  const body = await eloCoreFetch<unknown>("/api/v1/agent/run", {
    organizationId,
    method: "POST",
    ...jsonInit(payload),
    timeoutMs: 60_000,
  });
  return withoutOk<EloAgentRunResult>(body);
}

export async function getLeadMemory(
  organizationId: string,
  id: string,
): Promise<EloLeadMemory> {
  const body = await eloCoreFetch<unknown>(
    `/api/v1/leads/${encodeURIComponent(id)}/memory`,
    { organizationId },
  );
  return withoutOk<EloLeadMemory>(body);
}

export async function registerLeadOptOut(
  organizationId: string,
  id: string,
  reason: string,
): Promise<EloOptOutResult> {
  const body = await eloCoreFetch<unknown>(
    `/api/v1/leads/${encodeURIComponent(id)}/optout`,
    {
      organizationId,
      method: "POST",
      ...jsonInit({ reason }),
    },
  );
  return unwrapField<EloOptOutResult>(body, "result");
}

export async function importLeads(
  organizationId: string,
  file: File | Blob,
  filename?: string,
): Promise<EloImportSummary> {
  const formData = new FormData();
  if (typeof File !== "undefined" && file instanceof File) {
    formData.append("file", file, file.name);
  } else {
    formData.append("file", file, filename ?? "leads.csv");
  }
  const body = await eloCoreFetch<unknown>("/api/v1/prospecting/import", {
    organizationId,
    method: "POST",
    body: formData,
    timeoutMs: MAX_TIMEOUT_MS,
  });
  return unwrapField<EloImportSummary>(body, "summary");
}

export async function lookupCnpj(
  organizationId: string,
  cnpj: string,
): Promise<EloCnpjLookup> {
  const digits = cnpj.replace(/\D+/g, "");
  if (digits.length !== 14) {
    throw new EloCoreError("CNPJ inválido: informe 14 dígitos.", {
      code: "ELO_CORE_INVALID_REQUEST",
      status: 400,
    });
  }
  return eloCoreFetch<EloCnpjLookup>(
    `/api/v1/prospecting/brasilapi/${encodeURIComponent(digits)}`,
    { organizationId, timeoutMs: 20_000 },
  );
}

export async function prospectLeads(
  organizationId: string,
  filters: EloProspectingFilters,
): Promise<EloProspectingResult> {
  const payload = {
    state: filters.state ?? null,
    city: filters.city ?? null,
    cnaes: filters.cnaes ?? [],
    limit: filters.limit ?? 25,
    dry_run: filters.dry_run ?? false,
  };
  const body = await eloCoreFetch<unknown>("/api/v1/prospecting/search", {
    organizationId,
    method: "POST",
    ...jsonInit(payload),
    timeoutMs: 60_000,
  });
  return unwrapField<EloProspectingResult>(body, "result");
}

// ---------------------------------------------------------------------------
// Quotas, metrics & audit
// ---------------------------------------------------------------------------

export async function getMetrics(organizationId: string): Promise<EloMetrics> {
  const body = await eloCoreFetch<unknown>("/api/v1/dashboard/metrics", {
    organizationId,
  });
  return unwrapField<EloMetrics>(body, "metrics");
}

export async function getQuotas(organizationId: string): Promise<EloQuotas> {
  const body = await eloCoreFetch<unknown>("/api/v1/prospecting/quotas", {
    organizationId,
  });
  const limits =
    isRecord(body) && isRecord(body.limits)
      ? (body.limits as Partial<EloQuotaLimits>)
      : {};
  return {
    limits,
    quotas: extractList<EloQuotaUsageRow>(body, ["quotas"]),
  };
}

export async function getAgentToolsAndAudit(
  organizationId: string,
): Promise<EloAgentToolsAndAudit> {
  const body = await eloCoreFetch<unknown>("/api/v1/agent/tools", {
    organizationId,
  });
  return {
    tools: extractList<EloToolDefinition>(body, ["tools"]),
    audit_logs: extractList<EloToolAuditLog>(body, ["audit_logs"]),
  };
}

export async function listAuditLogs(
  organizationId: string,
): Promise<EloToolAuditLog[]> {
  const { audit_logs } = await getAgentToolsAndAudit(organizationId);
  return audit_logs;
}

// ---------------------------------------------------------------------------
// Raw proxy helper for the Next.js route handler
// ---------------------------------------------------------------------------

export interface EloProxyOptions {
  method: string;
  query?: string;
  headers?: HeadersInit;
  body?: BodyInit | null;
  timeoutMs?: number;
}

/**
 * Forwards a request straight to Elo Core and returns the upstream Response
 * untouched (including 4xx). Transport failures still raise EloCoreError.
 * `path` is relative to `/api/v1`, e.g. `leads/123/qualify`.
 */
export async function eloCoreProxy(
  organizationId: string,
  path: string,
  options: EloProxyOptions,
): Promise<Response> {
  const cleanPath = `/${path.replace(/^\/+/, "")}`;
  const query = options.query
    ? options.query.startsWith("?")
      ? options.query
      : `?${options.query}`
    : "";
  const method = options.method.toUpperCase();
  return rawCoreFetch(`/api/v1${cleanPath}${query}`, {
    organizationId,
    method,
    headers: options.headers,
    body: method === "GET" || method === "HEAD" ? undefined : options.body,
    timeoutMs: options.timeoutMs,
  });
}
