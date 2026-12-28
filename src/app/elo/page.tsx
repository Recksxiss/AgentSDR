"use client";

import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ChangeEvent,
  type ComponentType,
  type FormEvent,
  type ReactNode,
} from "react";
import {
  Activity,
  AlertCircle,
  BookOpen,
  Bot,
  Building2,
  CheckCircle2,
  Database,
  FileSpreadsheet,
  Gauge,
  History,
  Loader2,
  MapPin,
  Plus,
  RefreshCw,
  Save,
  Search,
  Settings,
  ShieldCheck,
  Sparkles,
  Trash2,
  Upload,
  UserX,
  Users,
  X,
  Zap,
} from "lucide-react";
import { WuzapiPanel } from "./WuzapiPanel";

// ---------------------------------------------------------------------------
// Constants & styles
// ---------------------------------------------------------------------------

type TabId = "overview" | "config" | "knowledge" | "leads" | "quotas";

type TabDefinition = {
  id: TabId;
  label: string;
  icon: ComponentType<{ className?: string }>;
};

const TABS: readonly TabDefinition[] = [
  { id: "overview", label: "Visão Geral", icon: Activity },
  { id: "config", label: "Configuração IA & Agente", icon: Settings },
  { id: "knowledge", label: "Base de Conhecimento", icon: BookOpen },
  { id: "leads", label: "Prospecção & Leads", icon: Users },
  { id: "quotas", label: "Cotas & Auditoria", icon: ShieldCheck },
];

const CARD = "rounded-xl border border-stroke-soft-200 bg-bg-white-0 shadow-sm";
const INPUT =
  "w-full rounded-lg border border-stroke-soft-200 bg-bg-white-0 px-3 py-2 text-sm text-text-strong-950 outline-none transition placeholder:text-text-soft-400 focus:border-primary-base focus:ring-2 focus:ring-primary-alpha-10 disabled:cursor-not-allowed disabled:opacity-60";
const TEXTAREA = `${INPUT} min-h-[96px] resize-y`;
const BTN_PRIMARY =
  "inline-flex items-center justify-center gap-2 rounded-lg bg-primary-base px-3.5 py-2 text-sm font-medium text-white shadow-sm transition hover:bg-primary-dark disabled:cursor-not-allowed disabled:opacity-50";
const BTN_SECONDARY =
  "inline-flex items-center justify-center gap-2 rounded-lg border border-stroke-soft-200 bg-bg-white-0 px-3.5 py-2 text-sm font-medium text-text-strong-950 transition hover:bg-bg-weak-50 disabled:cursor-not-allowed disabled:opacity-50";
const BTN_GHOST =
  "inline-flex items-center justify-center gap-1.5 rounded-md px-2 py-1.5 text-xs font-medium text-text-sub-600 transition hover:bg-bg-weak-50 hover:text-text-strong-950 disabled:cursor-not-allowed disabled:opacity-40";
const BTN_DANGER_GHOST =
  "inline-flex items-center justify-center gap-1.5 rounded-md px-2 py-1.5 text-xs font-medium text-red-600 transition hover:bg-red-50 disabled:cursor-not-allowed disabled:opacity-40";

// ---------------------------------------------------------------------------
// Types (mirroring the Elo Core payloads used by the panel)
// ---------------------------------------------------------------------------

type AutonomyMode = "manual" | "semi_auto" | "auto";

interface HealthState {
  online: boolean | null;
  simulation_mode: boolean | null;
  auto_send_enabled: boolean | null;
  ai_configured: boolean | null;
  worker_enabled: boolean | null;
  database_ok: boolean | null;
  version: string | null;
  checked_at: string | null;
  error: string | null;
}

const EMPTY_HEALTH: HealthState = {
  online: null,
  simulation_mode: null,
  auto_send_enabled: null,
  ai_configured: null,
  worker_enabled: null,
  database_ok: null,
  version: null,
  checked_at: null,
  error: null,
};

interface MetricsSnapshot {
  total_leads?: number;
  qualified_leads?: number;
  hot_leads?: number;
  opt_out_leads?: number;
  pending_followups?: number;
  messages_simulated?: number;
  messages_sent?: number;
  ai_tokens_today?: number;
  ai_cost_today_usd?: number;
  ai_cache_hits_today?: number;
  ai_requests_today?: number;
  [key: string]: unknown;
}

interface ConfigForm {
  primary_provider: string;
  primary_model: string;
  fallback_provider: string;
  fallback_model: string;
  openai_compat_base_url: string;
  personality: string;
  goals: string;
  autonomy_mode: AutonomyMode;
  max_message_chars: string;
  max_tokens_per_msg: string;
  daily_token_limit: string;
  daily_cost_limit_usd: string;
  simulation_mode: boolean;
}

const DEFAULT_CONFIG_FORM: ConfigForm = {
  primary_provider: "groq",
  primary_model: "openai/gpt-oss-20b",
  fallback_provider: "cloudflare",
  fallback_model: "@cf/openai/gpt-oss-20b",
  openai_compat_base_url: "",
  personality: "",
  goals: "",
  autonomy_mode: "semi_auto",
  max_message_chars: "180",
  max_tokens_per_msg: "400",
  daily_token_limit: "500000",
  daily_cost_limit_usd: "5",
  simulation_mode: true,
};

interface KnowledgeDocument {
  id: string;
  title: string;
  category?: string | null;
  content: string;
  tags?: string[] | null;
  verified?: boolean | null;
  active?: boolean | null;
  created_at?: string | null;
  updated_at?: string | null;
  [key: string]: unknown;
}

interface Lead {
  id: string;
  person_type?: string | null;
  full_name?: string | null;
  company_name?: string | null;
  cnpj?: string | null;
  creci?: string | null;
  cnae?: string | null;
  city?: string | null;
  state?: string | null;
  email?: string | null;
  phone?: string | null;
  whatsapp?: string | null;
  registration_status?: string | null;
  source?: string | null;
  score?: number | null;
  stage?: string | null;
  intent?: string | null;
  do_not_contact?: boolean | null;
  opt_out_reason?: string | null;
  opt_out_at?: string | null;
  created_at?: string | null;
  updated_at?: string | null;
  agent_memory?: unknown;
  [key: string]: unknown;
}

interface LeadFiltersState {
  query: string;
  cnaes: string[];
  city: string;
  state: string;
  personType: string;
}

const INITIAL_LEAD_FILTERS: LeadFiltersState = {
  query: "",
  cnaes: ["6821801", "6821802"],
  city: "",
  state: "",
  personType: "",
};

const CNAE_OPTIONS = [
  { value: "6821801", label: "6821801 — Administração de imóveis" },
  { value: "6821802", label: "6821802 — Corretagem de imóveis" },
] as const;

interface AuditLog {
  id: string;
  lead_id?: string | null;
  tool_name?: string | null;
  input_json?: unknown;
  output_json?: unknown;
  status?: string | null;
  duration_ms?: number | null;
  actor?: string | null;
  created_at?: string | null;
  [key: string]: unknown;
}

type LeadModalState =
  | { kind: "memory"; lead: Lead; data: unknown }
  | { kind: "agent"; lead: Lead; data: unknown };

interface Notice {
  tone: "success" | "error";
  message: string;
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function asRecord(value: unknown): Record<string, unknown> | null {
  return isRecord(value) ? value : null;
}

function cn(...classes: Array<string | false | null | undefined>): string {
  return classes.filter(Boolean).join(" ");
}

function errorMessageFrom(cause: unknown): string {
  if (cause instanceof Error && cause.message.trim()) return cause.message;
  if (typeof cause === "string" && cause.trim()) return cause;
  return "Não foi possível concluir a operação.";
}

function extractErrorMessage(body: unknown, status: number): string {
  const record = asRecord(body);
  if (record) {
    const error = record.error;
    if (typeof error === "string" && error.trim()) return error;
    const nested = asRecord(error);
    if (nested && typeof nested.message === "string" && nested.message.trim()) {
      return nested.message;
    }
    if (typeof record.message === "string" && record.message.trim()) return record.message;
  }
  return `Erro ${status} ao falar com o Elo Core.`;
}

function extractList<T>(value: unknown, keys: readonly string[]): T[] {
  if (Array.isArray(value)) return value as T[];
  if (isRecord(value)) {
    for (const key of keys) {
      const candidate = value[key];
      if (Array.isArray(candidate)) return candidate as T[];
    }
    if ("data" in value && value.data !== undefined) {
      return extractList<T>(value.data, keys);
    }
  }
  return [];
}

function firstRecord(
  value: unknown,
  keys: readonly string[],
): Record<string, unknown> | null {
  if (isRecord(value)) {
    for (const key of keys) {
      const nested = value[key];
      if (isRecord(nested)) return nested;
    }
    return value;
  }
  return null;
}

function readString(
  source: Record<string, unknown> | null,
  keys: readonly string[],
  fallback = "",
): string {
  if (!source) return fallback;
  for (const key of keys) {
    const value = source[key];
    if (typeof value === "string") return value;
  }
  return fallback;
}

function readOptionalNumber(
  source: Record<string, unknown> | null,
  keys: readonly string[],
): number | null {
  if (!source) return null;
  for (const key of keys) {
    const value = source[key];
    if (typeof value === "number" && Number.isFinite(value)) return value;
    if (typeof value === "string" && value.trim()) {
      const parsed = Number(value.replace(",", "."));
      if (Number.isFinite(parsed)) return parsed;
    }
  }
  return null;
}

function readBool(
  source: Record<string, unknown> | null,
  keys: readonly string[],
  fallback = false,
): boolean {
  if (!source) return fallback;
  for (const key of keys) {
    const value = source[key];
    if (typeof value === "boolean") return value;
  }
  return fallback;
}

function readNumberString(
  source: Record<string, unknown> | null,
  keys: readonly string[],
  fallback: string,
): string {
  if (!source) return fallback;
  for (const key of keys) {
    const value = source[key];
    if (typeof value === "number" && Number.isFinite(value)) return String(value);
    if (typeof value === "string" && value.trim()) return value;
  }
  return fallback;
}

function formatNumber(value: unknown): string {
  if (typeof value === "number" && Number.isFinite(value)) {
    return value.toLocaleString("pt-BR");
  }
  if (typeof value === "string" && value.trim()) {
    const parsed = Number(value);
    if (Number.isFinite(parsed)) return parsed.toLocaleString("pt-BR");
  }
  return "—";
}

function formatUsd(value: unknown): string {
  if (typeof value === "number" && Number.isFinite(value)) {
    return value.toLocaleString("pt-BR", {
      style: "currency",
      currency: "USD",
      minimumFractionDigits: 2,
      maximumFractionDigits: 4,
    });
  }
  return "—";
}

function formatBytes(value: number): string {
  if (!Number.isFinite(value) || value < 0) return "—";
  const units = ["B", "KB", "MB", "GB", "TB"] as const;
  let remaining = value;
  let unitIndex = 0;
  while (remaining >= 1024 && unitIndex < units.length - 1) {
    remaining /= 1024;
    unitIndex += 1;
  }
  const formatted = remaining.toLocaleString("pt-BR", { maximumFractionDigits: 2 });
  return `${formatted} ${units[unitIndex]}`;
}

function formatDateTime(value: unknown): string {
  if (typeof value !== "string" || !value.trim()) return "—";
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return value;
  return new Intl.DateTimeFormat("pt-BR", {
    dateStyle: "short",
    timeStyle: "medium",
  }).format(date);
}

function formatDuration(value: unknown): string {
  if (typeof value !== "number" || !Number.isFinite(value)) return "—";
  if (value < 1000) return `${Math.round(value)} ms`;
  const seconds = value / 1000;
  return `${seconds.toLocaleString("pt-BR", { maximumFractionDigits: 2 })} s`;
}

function humanizeKey(key: string): string {
  const spaced = key.replace(/[_-]+/g, " ").trim();
  if (!spaced) return key;
  return spaced.charAt(0).toUpperCase() + spaced.slice(1);
}

function leadLabel(lead: Lead): string {
  const fullName = typeof lead.full_name === "string" ? lead.full_name.trim() : "";
  const companyName = typeof lead.company_name === "string" ? lead.company_name.trim() : "";
  const email = typeof lead.email === "string" ? lead.email.trim() : "";
  const phone = typeof lead.phone === "string" ? lead.phone.trim() : "";
  return fullName || companyName || email || phone || "Lead sem nome";
}

const STAGE_LABELS: Record<string, string> = {
  new: "Novo",
  contacted: "Contatado",
  qualified: "Qualificado",
  hot: "Quente",
  warm: "Morno",
  cold: "Frio",
  opted_out: "Opt-out",
  opt_out: "Opt-out",
  won: "Ganho",
  lost: "Perdido",
};

function stageLabel(stage: unknown): string {
  if (typeof stage !== "string" || !stage.trim()) return "—";
  return STAGE_LABELS[stage.toLowerCase()] ?? humanizeKey(stage);
}

// ---------------------------------------------------------------------------
// Browser-side API helper (talks only to the authenticated Next.js proxy)
// ---------------------------------------------------------------------------

async function apiRequest<T>(path: string, init: RequestInit = {}): Promise<T> {
  const headers = new Headers(init.headers);
  if (
    init.body !== undefined &&
    !(typeof FormData !== "undefined" && init.body instanceof FormData) &&
    !headers.has("Content-Type")
  ) {
    headers.set("Content-Type", "application/json");
  }
  if (!headers.has("Accept")) headers.set("Accept", "application/json");

  const response = await fetch(`/api/elo${path}`, {
    ...init,
    headers,
    cache: "no-store",
  });

  const text = await response.text();
  let body: unknown = null;
  if (text.trim()) {
    try {
      body = JSON.parse(text) as unknown;
    } catch {
      body = text;
    }
  }

  if (!response.ok) {
    throw new Error(extractErrorMessage(body, response.status));
  }

  if (isRecord(body) && body.ok === true && "data" in body) {
    return body.data as T;
  }
  return body as T;
}

// ---------------------------------------------------------------------------
// UI primitives
// ---------------------------------------------------------------------------

function Spinner({ className }: { className?: string }) {
  return <Loader2 className={cn("size-4 animate-spin", className)} aria-hidden="true" />;
}

const BADGE_TONES = {
  gray: "border-stroke-soft-200 bg-bg-weak-50 text-text-sub-600",
  green: "border-green-200 bg-green-50 text-green-700",
  red: "border-red-200 bg-red-50 text-red-700",
  yellow: "border-yellow-200 bg-yellow-50 text-yellow-800",
  blue: "border-blue-200 bg-blue-50 text-blue-700",
} as const;

function Badge({
  tone = "gray",
  children,
}: {
  tone?: keyof typeof BADGE_TONES;
  children: ReactNode;
}) {
  return (
    <span
      className={cn(
        "inline-flex items-center gap-1 rounded-full border px-2 py-0.5 text-xs font-medium",
        BADGE_TONES[tone],
      )}
    >
      {children}
    </span>
  );
}

function ErrorBanner({ message, onRetry }: { message: string; onRetry?: () => void }) {
  return (
    <div className="flex items-start justify-between gap-3 rounded-lg border border-red-200 bg-red-50 px-3.5 py-3 text-sm text-red-700">
      <div className="flex items-start gap-2">
        <AlertCircle className="mt-0.5 size-4 shrink-0" aria-hidden="true" />
        <span>{message}</span>
      </div>
      {onRetry && (
        <button
          type="button"
          onClick={onRetry}
          className="shrink-0 font-medium underline underline-offset-2 hover:text-red-800"
        >
          Tentar novamente
        </button>
      )}
    </div>
  );
}

function SuccessBanner({ message }: { message: string }) {
  return (
    <div className="flex items-start gap-2 rounded-lg border border-green-200 bg-green-50 px-3.5 py-3 text-sm text-green-700">
      <CheckCircle2 className="mt-0.5 size-4 shrink-0" aria-hidden="true" />
      <span>{message}</span>
    </div>
  );
}

function NoticeBanner({ notice }: { notice: Notice }) {
  return notice.tone === "success" ? (
    <SuccessBanner message={notice.message} />
  ) : (
    <ErrorBanner message={notice.message} />
  );
}

function EmptyState({ title, description }: { title: string; description?: string }) {
  return (
    <div className="flex flex-col items-center justify-center rounded-lg border border-dashed border-stroke-soft-200 px-4 py-10 text-center">
      <div className="flex size-10 items-center justify-center rounded-full bg-bg-weak-50 text-text-sub-600">
        <Database className="size-5" aria-hidden="true" />
      </div>
      <p className="mt-3 text-sm font-medium text-text-strong-950">{title}</p>
      {description && <p className="mt-1 max-w-md text-sm text-text-sub-600">{description}</p>}
    </div>
  );
}

function Card({
  title,
  description,
  actions,
  children,
  className,
}: {
  title?: ReactNode;
  description?: ReactNode;
  actions?: ReactNode;
  children: ReactNode;
  className?: string;
}) {
  return (
    <section className={cn(CARD, "p-5", className)}>
      {(title || actions) && (
        <div className="mb-4 flex flex-wrap items-start justify-between gap-3">
          <div className="min-w-0">
            {title && (
              <h2 className="text-base font-semibold text-text-strong-950">{title}</h2>
            )}
            {description && (
              <p className="mt-0.5 text-sm text-text-sub-600">{description}</p>
            )}
          </div>
          {actions && <div className="flex flex-wrap items-center gap-2">{actions}</div>}
        </div>
      )}
      {children}
    </section>
  );
}

function Field({
  label,
  hint,
  htmlFor,
  children,
  className,
}: {
  label: ReactNode;
  hint?: ReactNode;
  htmlFor?: string;
  children: ReactNode;
  className?: string;
}) {
  return (
    <div className={cn("space-y-1.5", className)}>
      <label
        htmlFor={htmlFor}
        className="block text-sm font-medium text-text-strong-950"
      >
        {label}
      </label>
      {children}
      {hint && <p className="text-xs leading-relaxed text-text-sub-600">{hint}</p>}
    </div>
  );
}

function Modal({
  title,
  subtitle,
  onClose,
  children,
}: {
  title: string;
  subtitle?: string;
  onClose: () => void;
  children: ReactNode;
}) {
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [onClose]);

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/45 p-4"
      role="presentation"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-label={title}
        className="flex max-h-[85vh] w-full max-w-3xl flex-col overflow-hidden rounded-xl border border-stroke-soft-200 bg-bg-white-0 shadow-xl"
      >
        <div className="flex items-start justify-between gap-4 border-b border-stroke-soft-200 px-5 py-4">
          <div className="min-w-0">
            <h2 className="truncate text-base font-semibold text-text-strong-950">{title}</h2>
            {subtitle && <p className="mt-0.5 truncate text-xs text-text-sub-600">{subtitle}</p>}
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label="Fechar"
            className="rounded-md p-1 text-text-sub-600 transition hover:bg-bg-weak-50 hover:text-text-strong-950"
          >
            <X className="size-4" aria-hidden="true" />
          </button>
        </div>
        <div className="overflow-y-auto px-5 py-4">{children}</div>
      </div>
    </div>
  );
}

function JsonBlock({ value }: { value: unknown }) {
  const text = useMemo(() => {
    if (value === undefined) return "null";
    try {
      return JSON.stringify(value, null, 2);
    } catch {
      return String(value);
    }
  }, [value]);

  return (
    <pre className="max-h-80 overflow-auto whitespace-pre-wrap break-words rounded-lg border border-stroke-soft-200 bg-bg-weak-50 p-3 text-xs leading-relaxed text-text-sub-600">
      {text}
    </pre>
  );
}

function StatCard({
  label,
  value,
  hint,
  icon: Icon,
  tone = "blue",
}: {
  label: string;
  value: string;
  hint?: string;
  icon: ComponentType<{ className?: string }>;
  tone?: "blue" | "green" | "yellow" | "red";
}) {
  const tones = {
    blue: "bg-blue-50 text-blue-600",
    green: "bg-green-50 text-green-600",
    yellow: "bg-yellow-50 text-yellow-700",
    red: "bg-red-50 text-red-600",
  } as const;

  return (
    <div className={cn(CARD, "p-4")}>
      <div className="flex items-center justify-between gap-2">
        <p className="text-xs font-medium uppercase tracking-wide text-text-sub-600">
          {label}
        </p>
        <span
          className={cn(
            "flex size-8 shrink-0 items-center justify-center rounded-lg",
            tones[tone],
          )}
        >
          <Icon className="size-4" aria-hidden="true" />
        </span>
      </div>
      <p className="mt-2 text-2xl font-semibold tabular-nums text-text-strong-950">
        {value}
      </p>
      {hint && <p className="mt-1 text-xs text-text-sub-600">{hint}</p>}
    </div>
  );
}

// ---------------------------------------------------------------------------
// Visão Geral
// ---------------------------------------------------------------------------

function OverviewTab({
  health,
  healthLoading,
  onRefreshHealth,
}: {
  health: HealthState;
  healthLoading: boolean;
  onRefreshHealth: () => Promise<void>;
}) {
  const [metrics, setMetrics] = useState<MetricsSnapshot | null>(null);
  const [configRecord, setConfigRecord] = useState<Record<string, unknown> | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");

  const load = useCallback(async () => {
    setLoading(true);
    setError("");
    const [metricsResult, configResult] = await Promise.allSettled([
      apiRequest<unknown>("/dashboard/metrics"),
      apiRequest<unknown>("/config"),
    ]);
    if (metricsResult.status === "fulfilled") {
      const record = firstRecord(metricsResult.value, ["metrics", "snapshot"]);
      setMetrics(record as MetricsSnapshot | null);
    } else {
      setMetrics(null);
      setError(errorMessageFrom(metricsResult.reason));
    }
    setConfigRecord(
      configResult.status === "fulfilled"
        ? firstRecord(configResult.value, ["config"])
        : null,
    );
    setLoading(false);
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const configSimulation =
    configRecord && typeof configRecord.simulation_mode === "boolean"
      ? configRecord.simulation_mode
      : null;
  const simulationMode = health.simulation_mode ?? configSimulation;
  const refreshing = loading || healthLoading;

  const refreshAll = () => {
    void onRefreshHealth();
    void load();
  };

  return (
    <div className="space-y-5">
      <WuzapiPanel />
      <Card
        title="Status do Elo Core"
        description="Conexão com o motor Rust e modo de operação do agente."
        actions={
          <button
            type="button"
            className={BTN_SECONDARY}
            onClick={refreshAll}
            disabled={refreshing}
          >
            {refreshing ? (
              <Spinner />
            ) : (
              <RefreshCw className="size-4" aria-hidden="true" />
            )}
            Atualizar
          </button>
        }
      >
        <div className="flex flex-wrap items-center gap-2">
          {healthLoading && health.online === null ? (
            <Badge tone="yellow">
              <Spinner className="size-3" /> Verificando conexão...
            </Badge>
          ) : health.online ? (
            <Badge tone="green">
              <span className="size-1.5 rounded-full bg-green-500" aria-hidden="true" />
              Online
            </Badge>
          ) : (
            <Badge tone="red">
              <span className="size-1.5 rounded-full bg-red-500" aria-hidden="true" />
              Offline
            </Badge>
          )}

          {simulationMode === true && <Badge tone="yellow">Simulação ativa</Badge>}
          {simulationMode === false && <Badge tone="green">Produção (simulação inativa)</Badge>}
          {health.ai_configured === true && <Badge tone="green">IA configurada</Badge>}
          {health.ai_configured === false && (
            <Badge tone="yellow">IA sem chave (modo simulação)</Badge>
          )}

          {health.worker_enabled !== null && (
            <Badge tone={health.worker_enabled ? "green" : "gray"}>
              Worker {health.worker_enabled ? "ativo" : "inativo"}
            </Badge>
          )}
          {health.database_ok !== null && (
            <Badge tone={health.database_ok ? "green" : "red"}>
              Banco {health.database_ok ? "OK" : "indisponível"}
            </Badge>
          )}
          {health.version && <Badge tone="blue">v{health.version}</Badge>}
        </div>

        <div className="mt-3 flex flex-wrap gap-x-5 gap-y-1 text-xs text-text-sub-600">
          {health.checked_at && <span>Última verificação: {formatDateTime(health.checked_at)}</span>}
          {configRecord && (
            <span>
              Modelo primário:{" "}
              <span className="font-medium text-text-strong-950">
                {readString(configRecord, ["primary_model"], "—")}
              </span>
            </span>
          )}
        </div>

        {health.error && (
          <div className="mt-4">
            <ErrorBanner message={health.error} onRetry={() => void onRefreshHealth()} />
          </div>
        )}
      </Card>

      {error && (
        <ErrorBanner message={error} onRetry={() => void load()} />
      )}

      <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-4">
        <StatCard
          label="Leads totais"
          value={formatNumber(metrics?.total_leads)}
          icon={Users}
          tone="blue"
        />
        <StatCard
          label="Qualificados"
          value={formatNumber(metrics?.qualified_leads)}
          icon={CheckCircle2}
          tone="green"
        />
        <StatCard
          label="Leads quentes"
          value={formatNumber(metrics?.hot_leads)}
          icon={Zap}
          tone="yellow"
        />
        <StatCard
          label="Opt-outs (LGPD)"
          value={formatNumber(metrics?.opt_out_leads)}
          icon={UserX}
          tone="red"
        />
        <StatCard
          label="Economia de chamadas de IA"
          value={formatNumber(metrics?.ai_cache_hits_today)}
          hint={
            metrics?.messages_simulated !== undefined
              ? `${formatNumber(metrics.messages_simulated)} mensagens simuladas`
              : "Cache hits hoje"
          }
          icon={Sparkles}
          tone="green"
        />
        <StatCard
          label="Tokens de IA hoje"
          value={formatNumber(metrics?.ai_tokens_today)}
          hint={`${formatNumber(metrics?.ai_requests_today)} requisições de IA`}
          icon={Bot}
          tone="blue"
        />
        <StatCard
          label="Custo de IA hoje"
          value={formatUsd(metrics?.ai_cost_today_usd)}
          hint="Limite diário configurável"
          icon={Gauge}
          tone="yellow"
        />
        <StatCard
          label="Follow-ups pendentes"
          value={formatNumber(metrics?.pending_followups)}
          hint={`${formatNumber(metrics?.messages_sent)} mensagens enviadas`}
          icon={History}
          tone="blue"
        />
      </div>
    </div>
  );
}

// ---------------------------------------------------------------------------
// Configuração IA & Agente
// ---------------------------------------------------------------------------

function configFormFromRecord(record: Record<string, unknown>): ConfigForm {
  const autonomy = record.autonomy_mode;
  const autonomyMode: AutonomyMode =
    autonomy === "manual" || autonomy === "semi_auto" || autonomy === "auto"
      ? autonomy
      : "semi_auto";

  return {
    primary_provider: readString(
      record,
      ["primary_provider"],
      DEFAULT_CONFIG_FORM.primary_provider,
    ),
    primary_model: readString(record, ["primary_model"], DEFAULT_CONFIG_FORM.primary_model),
    fallback_provider: readString(
      record,
      ["fallback_provider"],
      DEFAULT_CONFIG_FORM.fallback_provider,
    ),
    fallback_model: readString(
      record,
      ["fallback_model"],
      DEFAULT_CONFIG_FORM.fallback_model,
    ),
    openai_compat_base_url: readString(record, ["openai_compat_base_url"], ""),
    personality: readString(record, ["personality"], ""),
    goals: readString(record, ["goals"], ""),
    autonomy_mode: autonomyMode,
    max_message_chars: readNumberString(
      record,
      ["max_message_chars"],
      DEFAULT_CONFIG_FORM.max_message_chars,
    ),
    max_tokens_per_msg: readNumberString(
      record,
      ["max_tokens_per_msg"],
      DEFAULT_CONFIG_FORM.max_tokens_per_msg,
    ),
    daily_token_limit: readNumberString(
      record,
      ["daily_token_limit"],
      DEFAULT_CONFIG_FORM.daily_token_limit,
    ),
    daily_cost_limit_usd: readNumberString(
      record,
      ["daily_cost_limit_usd"],
      DEFAULT_CONFIG_FORM.daily_cost_limit_usd,
    ),
    simulation_mode: readBool(record, ["simulation_mode"], true),
  };
}

function ConfigTab() {
  const [form, setForm] = useState<ConfigForm>(DEFAULT_CONFIG_FORM);
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");

  const loadConfig = useCallback(async () => {
    setLoading(true);
    setError("");
    try {
      const body = await apiRequest<unknown>("/config");
      const record = firstRecord(body, ["config"]);
      if (record) setForm(configFormFromRecord(record));
    } catch (cause) {
      setError(errorMessageFrom(cause));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadConfig();
  }, [loadConfig]);

  const update = <K extends keyof ConfigForm>(key: K, value: ConfigForm[K]) => {
    setForm((previous) => ({ ...previous, [key]: value }));
  };

  const handleSubmit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    setError("");
    setNotice("");

    const maxMessageChars = Number(form.max_message_chars);
    const maxTokensPerMsg = Number(form.max_tokens_per_msg);
    const dailyTokenLimit = Number(form.daily_token_limit);
    const dailyCostLimit = Number(form.daily_cost_limit_usd.replace(",", "."));

    if (!form.primary_model.trim()) {
      setError("Informe o modelo primário.");
      return;
    }
    if (!Number.isFinite(maxMessageChars) || maxMessageChars < 20 || maxMessageChars > 2000) {
      setError("O limite de caracteres deve estar entre 20 e 2000.");
      return;
    }
    if (!Number.isFinite(maxTokensPerMsg) || maxTokensPerMsg < 50 || maxTokensPerMsg > 100000) {
      setError("O limite de tokens por mensagem deve estar entre 50 e 100000.");
      return;
    }
    if (!Number.isFinite(dailyTokenLimit) || dailyTokenLimit < 1) {
      setError("Informe um limite diário de tokens válido.");
      return;
    }
    if (!Number.isFinite(dailyCostLimit) || dailyCostLimit < 0) {
      setError("Informe um limite diário de custo válido (USD).");
      return;
    }

    setSaving(true);
    try {
      const payload = {
        primary_provider: form.primary_provider.trim() || "groq",
        primary_model: form.primary_model.trim(),
        fallback_provider: form.fallback_provider.trim() || null,
        fallback_model: form.fallback_model.trim() || null,
        openai_compat_base_url: form.openai_compat_base_url.trim() || null,
        personality: form.personality,
        goals: form.goals,
        autonomy_mode: form.autonomy_mode,
        max_message_chars: Math.trunc(maxMessageChars),
        max_tokens_per_msg: Math.trunc(maxTokensPerMsg),
        daily_token_limit: Math.trunc(dailyTokenLimit),
        daily_cost_limit_usd: dailyCostLimit,
        simulation_mode: form.simulation_mode,
      };
      const updated = await apiRequest<unknown>("/config", {
        method: "PUT",
        body: JSON.stringify(payload),
      });
      const record = firstRecord(updated, ["config"]);
      if (record) setForm(configFormFromRecord(record));
      setNotice("Configuração salva com sucesso.");
    } catch (cause) {
      setError(errorMessageFrom(cause));
    } finally {
      setSaving(false);
    }
  };

  return (
    <form onSubmit={handleSubmit} className="space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div>
          <h2 className="text-base font-semibold text-text-strong-950">
            Configuração IA & Agente
          </h2>
          <p className="mt-0.5 text-sm text-text-sub-600">
            Modelos, personalidade, autonomia, limites e modo de simulação do agente SDR.
          </p>
        </div>
        <button
          type="button"
          className={BTN_SECONDARY}
          onClick={() => void loadConfig()}
          disabled={loading || saving}
        >
          {loading ? <Spinner /> : <RefreshCw className="size-4" aria-hidden="true" />}
          Recarregar
        </button>
      </div>

      {loading && (
        <div className="flex items-center gap-2 text-sm text-text-sub-600">
          <Spinner /> Carregando configuração...
        </div>
      )}
      {error && <ErrorBanner message={error} />}
      {notice && <SuccessBanner message={notice} />}

      <Card
        title="Provedores e modelos"
        description="Prioridade: modelo primário (Groq) → fallback (Cloudflare Workers AI) → base OpenAI-compatible."
      >
        <div className="grid gap-4 md:grid-cols-2">
          <Field
            label="Provedor primário"
            htmlFor="cfg-primary-provider"
            hint="Padrão: Groq."
          >
            <input
              id="cfg-primary-provider"
              className={INPUT}
              value={form.primary_provider}
              onChange={(event) => update("primary_provider", event.target.value)}
              placeholder="groq"
            />
          </Field>
          <Field
            label="Modelo primário"
            htmlFor="cfg-primary-model"
            hint="Padrão Groq: openai/gpt-oss-20b."
          >
            <input
              id="cfg-primary-model"
              className={INPUT}
              value={form.primary_model}
              onChange={(event) => update("primary_model", event.target.value)}
              placeholder="openai/gpt-oss-20b"
            />
          </Field>
          <Field
            label="Provedor de fallback"
            htmlFor="cfg-fallback-provider"
            hint="Padrão: Cloudflare Workers AI."
          >
            <input
              id="cfg-fallback-provider"
              className={INPUT}
              value={form.fallback_provider}
              onChange={(event) => update("fallback_provider", event.target.value)}
              placeholder="cloudflare"
            />
          </Field>
          <Field
            label="Modelo de fallback"
            htmlFor="cfg-fallback-model"
            hint="Padrão Cloudflare: @cf/openai/gpt-oss-20b."
          >
            <input
              id="cfg-fallback-model"
              className={INPUT}
              value={form.fallback_model}
              onChange={(event) => update("fallback_model", event.target.value)}
              placeholder="@cf/openai/gpt-oss-20b"
            />
          </Field>
          <Field
            label="Base URL OpenAI-compatible"
            htmlFor="cfg-openai-base-url"
            hint="Opcional. Deixe em branco para não usar um provedor compatível adicional."
            className="md:col-span-2"
          >
            <input
              id="cfg-openai-base-url"
              className={INPUT}
              value={form.openai_compat_base_url}
              onChange={(event) => update("openai_compat_base_url", event.target.value)}
              placeholder="https://api.openai.com/v1"
              type="url"
            />
          </Field>
        </div>
      </Card>

      <Card
        title="Comportamento do agente"
        description="Como o SDR se apresenta, o que busca e quanto pode fazer sozinho."
      >
        <div className="grid gap-4">
          <Field
            label="Personalidade"
            htmlFor="cfg-personality"
            hint="Tom de voz, papel e limites do agente nas conversas."
          >
            <textarea
              id="cfg-personality"
              className={TEXTAREA}
              value={form.personality}
              onChange={(event) => update("personality", event.target.value)}
              placeholder="Ex.: consultor(a) imobiliário(a) consultivo(a), objetivo(a) e cordial..."
            />
          </Field>
          <Field
            label="Objetivos"
            htmlFor="cfg-goals"
            hint="O que o agente deve qualificar, descobrir ou agendar."
          >
            <textarea
              id="cfg-goals"
              className={TEXTAREA}
              value={form.goals}
              onChange={(event) => update("goals", event.target.value)}
              placeholder="Ex.: qualificar corretores e agências imobiliárias, identificar interesse no Elo e agendar demonstração..."
            />
          </Field>
          <div className="grid gap-4 md:grid-cols-2">
            <Field
              label="Nível de autonomia"
              htmlFor="cfg-autonomy"
              hint="Controla o que o agente pode executar sem aprovação humana."
            >
              <select
                id="cfg-autonomy"
                className={INPUT}
                value={form.autonomy_mode}
                onChange={(event) =>
                  update("autonomy_mode", event.target.value as AutonomyMode)
                }
              >
                <option value="manual">Manual — apenas sugere rascunhos</option>
                <option value="semi_auto">
                  Semi-automático — age com aprovação em ações sensíveis
                </option>
                <option value="auto">Automático — executa dentro dos limites</option>
              </select>
            </Field>
            <Field
              label="Limite de caracteres por mensagem"
              htmlFor="cfg-max-chars"
              hint="Padrão 180 caracteres."
            >
              <input
                id="cfg-max-chars"
                className={INPUT}
                type="number"
                min={20}
                max={2000}
                value={form.max_message_chars}
                onChange={(event) => update("max_message_chars", event.target.value)}
              />
            </Field>
          </div>
        </div>
      </Card>

      <Card
        title="Limites e segurança"
        description="Orçamento diário de IA e modo de simulação (sem envio real de mensagens)."
      >
        <div className="grid gap-4 md:grid-cols-3">
          <Field
            label="Máx. tokens por mensagem"
            htmlFor="cfg-max-tokens-msg"
            hint="Teto de geração por resposta."
          >
            <input
              id="cfg-max-tokens-msg"
              className={INPUT}
              type="number"
              min={50}
              max={100000}
              value={form.max_tokens_per_msg}
              onChange={(event) => update("max_tokens_per_msg", event.target.value)}
            />
          </Field>
          <Field
            label="Limite diário de tokens"
            htmlFor="cfg-daily-tokens"
            hint="Soma de tokens de IA por dia."
          >
            <input
              id="cfg-daily-tokens"
              className={INPUT}
              type="number"
              min={1}
              value={form.daily_token_limit}
              onChange={(event) => update("daily_token_limit", event.target.value)}
            />
          </Field>
          <Field
            label="Limite diário de custo (USD)"
            htmlFor="cfg-daily-cost"
            hint="Orçamento diário máximo em dólares."
          >
            <input
              id="cfg-daily-cost"
              className={INPUT}
              type="number"
              min={0}
              step="0.01"
              value={form.daily_cost_limit_usd}
              onChange={(event) => update("daily_cost_limit_usd", event.target.value)}
            />
          </Field>
        </div>

        <div className="mt-5 flex items-start justify-between gap-4 rounded-lg border border-stroke-soft-200 bg-bg-weak-50 p-4">
          <div>
            <p className="text-sm font-medium text-text-strong-950">Modo de simulação</p>
            <p className="mt-0.5 text-xs leading-relaxed text-text-sub-600">
              Quando ativado, o agente executa qualificação e gera mensagens sem enviar
              comunicações reais. Mantenha ativo durante testes.
            </p>
          </div>
          <button
            type="button"
            role="switch"
            aria-checked={form.simulation_mode}
            aria-label="Modo de simulação"
            onClick={() => update("simulation_mode", !form.simulation_mode)}
            className={cn(
              "relative inline-flex h-6 w-11 shrink-0 items-center rounded-full border transition",
              form.simulation_mode
                ? "border-yellow-500 bg-yellow-500"
                : "border-stroke-soft-200 bg-bg-soft-200",
            )}
          >
            <span
              className={cn(
                "inline-block size-4 rounded-full bg-white shadow transition",
                form.simulation_mode ? "translate-x-6" : "translate-x-1",
              )}
            />
          </button>
        </div>
      </Card>

      <div className="flex items-center justify-end gap-3">
        <button type="submit" className={BTN_PRIMARY} disabled={saving || loading}>
          {saving ? <Spinner /> : <Save className="size-4" aria-hidden="true" />}
          {saving ? "Salvando..." : "Salvar configuração"}
        </button>
      </div>
    </form>
  );
}

// ---------------------------------------------------------------------------
// Base de Conhecimento
// ---------------------------------------------------------------------------

interface KnowledgeFormState {
  title: string;
  category: string;
  content: string;
  tags: string;
  verified: boolean;
}

const INITIAL_KNOWLEDGE_FORM: KnowledgeFormState = {
  title: "",
  category: "produto",
  content: "",
  tags: "",
  verified: true,
};

function KnowledgeTab() {
  const [documents, setDocuments] = useState<KnowledgeDocument[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [form, setForm] = useState<KnowledgeFormState>(INITIAL_KNOWLEDGE_FORM);
  const [submitting, setSubmitting] = useState(false);
  const [deletingId, setDeletingId] = useState<string | null>(null);

  const loadDocuments = useCallback(async () => {
    setLoading(true);
    setError("");
    try {
      const body = await apiRequest<unknown>("/knowledge");
      setDocuments(extractList<KnowledgeDocument>(body, ["documents", "knowledge", "items"]));
    } catch (cause) {
      setDocuments([]);
      setError(errorMessageFrom(cause));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadDocuments();
  }, [loadDocuments]);

  const handleSubmit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    setError("");
    setNotice("");

    const title = form.title.trim();
    const content = form.content.trim();
    if (!title || !content) {
      setError("Informe o título e o conteúdo do documento.");
      return;
    }

    setSubmitting(true);
    try {
      const payload = {
        title,
        category: form.category.trim() || "produto",
        content,
        tags: form.tags
          .split(",")
          .map((tag) => tag.trim())
          .filter(Boolean),
        verified: form.verified,
      };
      await apiRequest<unknown>("/knowledge", {
        method: "POST",
        body: JSON.stringify(payload),
      });
      setForm((previous) => ({ ...previous, title: "", content: "", tags: "" }));
      setNotice("Documento adicionado à base de conhecimento.");
      await loadDocuments();
    } catch (cause) {
      setError(errorMessageFrom(cause));
    } finally {
      setSubmitting(false);
    }
  };

  const handleDelete = async (document: KnowledgeDocument) => {
    const confirmed = window.confirm(
      `Remover o documento "${document.title || "sem título"}" da base de conhecimento?`,
    );
    if (!confirmed) return;
    setDeletingId(document.id);
    setError("");
    setNotice("");
    try {
      await apiRequest<unknown>(`/knowledge/${encodeURIComponent(document.id)}`, {
        method: "DELETE",
      });
      setNotice("Documento removido da base de conhecimento.");
      await loadDocuments();
    } catch (cause) {
      setError(errorMessageFrom(cause));
    } finally {
      setDeletingId(null);
    }
  };

  return (
    <div className="grid gap-5 lg:grid-cols-[minmax(0,380px)_minmax(0,1fr)]">
      <Card
        title="Adicionar documento"
        description="Conteúdo verificado sobre o aplicativo Elo usado como base pelo agente."
      >
        <form onSubmit={handleSubmit} className="space-y-4">
          <Field label="Título" htmlFor="kb-title">
            <input
              id="kb-title"
              className={INPUT}
              value={form.title}
              onChange={(event) =>
                setForm((previous) => ({ ...previous, title: event.target.value }))
              }
              placeholder="Ex.: Planos e preços do Elo"
              disabled={submitting}
            />
          </Field>
          <div className="grid gap-4 sm:grid-cols-2">
            <Field label="Categoria" htmlFor="kb-category">
              <input
                id="kb-category"
                className={INPUT}
                value={form.category}
                onChange={(event) =>
                  setForm((previous) => ({ ...previous, category: event.target.value }))
                }
                placeholder="produto"
                disabled={submitting}
              />
            </Field>
            <Field label="Tags" htmlFor="kb-tags" hint="Separadas por vírgula.">
              <input
                id="kb-tags"
                className={INPUT}
                value={form.tags}
                onChange={(event) =>
                  setForm((previous) => ({ ...previous, tags: event.target.value }))
                }
                placeholder="preço, planos, vendas"
                disabled={submitting}
              />
            </Field>
          </div>
          <Field label="Conteúdo" htmlFor="kb-content">
            <textarea
              id="kb-content"
              className={cn(TEXTAREA, "min-h-[180px]")}
              value={form.content}
              onChange={(event) =>
                setForm((previous) => ({ ...previous, content: event.target.value }))
              }
              placeholder="Descreva o fato, processo ou resposta oficial do Elo..."
              disabled={submitting}
            />
          </Field>
          <label className="flex items-center gap-2 text-sm text-text-strong-950">
            <input
              type="checkbox"
              className="size-4 accent-blue-600"
              checked={form.verified}
              onChange={(event) =>
                setForm((previous) => ({ ...previous, verified: event.target.checked }))
              }
              disabled={submitting}
            />
            Documento verificado
          </label>
          <button type="submit" className={BTN_PRIMARY} disabled={submitting}>
            {submitting ? <Spinner /> : <Plus className="size-4" aria-hidden="true" />}
            {submitting ? "Adicionando..." : "Adicionar documento"}
          </button>
        </form>
      </Card>

      <Card
        title={`Documentos (${formatNumber(documents.length)})`}
        description="Documentos ativos na base de conhecimento desta organização."
        actions={
          <button
            type="button"
            className={BTN_SECONDARY}
            onClick={() => void loadDocuments()}
            disabled={loading}
          >
            {loading ? <Spinner /> : <RefreshCw className="size-4" aria-hidden="true" />}
            Atualizar
          </button>
        }
      >
        <div className="space-y-4">
          {error && (
            <ErrorBanner message={error} onRetry={() => void loadDocuments()} />
          )}
          {notice && <SuccessBanner message={notice} />}

          {loading ? (
            <div className="flex items-center justify-center gap-2 py-10 text-sm text-text-sub-600">
              <Spinner /> Carregando documentos...
            </div>
          ) : documents.length === 0 ? (
            <EmptyState
              title="Nenhum documento cadastrado"
              description="Adicione informações verificadas sobre o aplicativo Elo para orientar o agente."
            />
          ) : (
            <ul className="space-y-3">
              {documents.map((document) => {
                const tags = Array.isArray(document.tags) ? document.tags : [];
                const deleting = deletingId === document.id;
                return (
                  <li
                    key={document.id}
                    className="rounded-lg border border-stroke-soft-200 p-4 transition hover:border-stroke-sub-300"
                  >
                    <div className="flex flex-wrap items-start justify-between gap-3">
                      <div className="min-w-0">
                        <div className="flex flex-wrap items-center gap-2">
                          <h3 className="text-sm font-semibold text-text-strong-950">
                            {document.title || "Documento sem título"}
                          </h3>
                          <Badge tone="blue">
                            {document.category ? humanizeKey(document.category) : "Produto"}
                          </Badge>
                          {document.verified ? (
                            <Badge tone="green">
                              <CheckCircle2 className="size-3" aria-hidden="true" />
                              Verificado
                            </Badge>
                          ) : (
                            <Badge tone="yellow">Não verificado</Badge>
                          )}
                          {document.active === false && <Badge tone="gray">Inativo</Badge>}
                        </div>
                        {document.updated_at && (
                          <p className="mt-1 text-xs text-text-sub-600">
                            Atualizado em {formatDateTime(document.updated_at)}
                          </p>
                        )}
                      </div>
                      <button
                        type="button"
                        className={BTN_DANGER_GHOST}
                        onClick={() => void handleDelete(document)}
                        disabled={deleting || deletingId !== null}
                        aria-label={`Remover ${document.title || "documento"}`}
                      >
                        {deleting ? (
                          <Spinner />
                        ) : (
                          <Trash2 className="size-3.5" aria-hidden="true" />
                        )}
                        Remover
                      </button>
                    </div>
                    <p className="mt-3 max-h-24 overflow-hidden whitespace-pre-wrap text-sm leading-relaxed text-text-sub-600">
                      {document.content || "—"}
                    </p>
                    {tags.length > 0 && (
                      <div className="mt-3 flex flex-wrap gap-1.5">
                        {tags.map((tag, index) => (
                          <span
                            key={`${document.id}-tag-${index}`}
                            className="rounded-md bg-bg-weak-50 px-2 py-0.5 text-xs text-text-sub-600"
                          >
                            #{String(tag)}
                          </span>
                        ))}
                      </div>
                    )}
                  </li>
                );
              })}
            </ul>
          )}
        </div>
      </Card>
    </div>
  );
}

// ---------------------------------------------------------------------------
// Lead modals & result helpers
// ---------------------------------------------------------------------------

function readScalarString(
  source: Record<string, unknown> | null,
  keys: readonly string[],
): string {
  if (!source) return "";
  for (const key of keys) {
    const value = source[key];
    if (typeof value === "string" && value.trim()) return value.trim();
    if (typeof value === "number" && Number.isFinite(value)) return String(value);
  }
  return "";
}

function cnpjCompanyRecord(result: Record<string, unknown>): Record<string, unknown> {
  // Elo Core returns a normalized NewLeadInput-like object and keeps the
  // original BrasilAPI JSON under `raw_metadata`. Prefer the richer raw JSON.
  const raw = asRecord(result.raw_metadata);
  if (raw) return { ...result, ...raw };
  return firstRecord(result, ["company", "empresa", "result", "data"]) ?? result;
}

function CnpjResultCard({
  result,
  onImport,
  importing,
}: {
  result: Record<string, unknown>;
  onImport: () => void;
  importing: boolean;
}) {
  const company = cnpjCompanyRecord(result);
  const city = readScalarString(company, ["municipio", "city"]);
  const state = readScalarString(company, ["uf", "state"]);
  const cnaeDescription = readScalarString(company, ["cnae_fiscal_descricao", "cnae_description"]);
  const cnaeCode = readScalarString(company, ["cnae_fiscal", "cnae"]);
  const cnae = [cnaeCode, cnaeDescription].filter(Boolean).join(" — ");
  const rows = [
    { label: "Razão social", value: readScalarString(company, ["razao_social", "company_name"]) },
    { label: "Nome fantasia", value: readScalarString(company, ["nome_fantasia"]) },
    { label: "CNPJ", value: readScalarString(company, ["cnpj"]) },
    {
      label: "Situação cadastral",
      value: readScalarString(company, [
        "descricao_situacao_cadastral",
        "registration_status",
      ]),
    },
    { label: "CNAE principal", value: cnae },
    {
      label: "Localização",
      value: [city, state].filter(Boolean).join(" / "),
    },
    {
      label: "Telefone",
      value: readScalarString(company, ["ddd_telefone_1", "telefone", "phone"]),
    },
    { label: "E-mail", value: readScalarString(company, ["email"]) },
  ].filter((row) => row.value);

  return (
    <div className="mt-4 rounded-lg border border-stroke-soft-200 bg-bg-weak-50 p-4">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="flex items-center gap-2">
          <Building2 className="size-4 text-primary-base" aria-hidden="true" />
          <h3 className="text-sm font-semibold text-text-strong-950">
            {readScalarString(company, ["razao_social", "nome_fantasia", "company_name"]) ||
              "Resultado da consulta"}
          </h3>
        </div>
        <button
          type="button"
          className={BTN_SECONDARY}
          onClick={onImport}
          disabled={importing}
        >
          {importing ? <Spinner /> : <Plus className="size-4" aria-hidden="true" />}
          Importar como lead
        </button>
      </div>
      {rows.length > 0 && (
        <dl className="mt-3 grid gap-3 sm:grid-cols-2">
          {rows.map((row) => (
            <div key={row.label}>
              <dt className="text-xs text-text-sub-600">{row.label}</dt>
              <dd className="mt-0.5 break-words text-sm font-medium text-text-strong-950">
                {row.value}
              </dd>
            </div>
          ))}
        </dl>
      )}
      <details className="mt-3">
        <summary className="cursor-pointer text-xs font-medium text-text-sub-600">
          Ver resposta completa da BrasilAPI
        </summary>
        <div className="mt-2">
          <JsonBlock value={result} />
        </div>
      </details>
    </div>
  );
}

function ImportSummary({ result }: { result: unknown }) {
  const summary = firstRecord(result, ["summary", "result"]);
  const errorsList =
    summary && Array.isArray(summary.errors)
      ? summary.errors.filter((item): item is string => typeof item === "string")
      : [];
  const stats = summary
    ? [
        { label: "Total de linhas", value: readOptionalNumber(summary, ["total_rows", "total"]) },
        { label: "Importados", value: readOptionalNumber(summary, ["imported", "created"]) },
        { label: "Ignorados", value: readOptionalNumber(summary, ["skipped", "duplicates"]) },
        { label: "Erros", value: errorsList.length || readOptionalNumber(summary, ["errors_count"]) },
      ].filter((item): item is { label: string; value: number } => item.value !== null)
    : [];

  return (
    <div className="rounded-lg border border-green-200 bg-green-50 p-3 text-sm text-green-800">
      <p className="font-medium">Importação concluída</p>
      {stats.length > 0 && (
        <dl className="mt-2 grid grid-cols-2 gap-2 sm:grid-cols-4">
          {stats.map((item) => (
            <div key={item.label}>
              <dt className="text-xs text-green-700/80">{item.label}</dt>
              <dd className="font-semibold tabular-nums">{formatNumber(item.value)}</dd>
            </div>
          ))}
        </dl>
      )}
      {errorsList.length > 0 && (
        <div className="mt-2">
          <p className="text-xs font-medium text-green-800">Ocorrências</p>
          <ul className="mt-1 list-disc space-y-0.5 pl-5 text-xs text-green-800">
            {errorsList.map((message, index) => (
              <li key={index}>{message}</li>
            ))}
          </ul>
        </div>
      )}
      <details className="mt-2">
        <summary className="cursor-pointer text-xs font-medium">
          Ver detalhes da importação
        </summary>
        <div className="mt-2">
          <JsonBlock value={result} />
        </div>
      </details>
    </div>
  );
}

function LeadMemoryView({ data }: { data: unknown }) {
  const record = asRecord(data) ?? {};
  const nested = firstRecord(record, ["memory", "result"]);
  const memory =
    record.memory ?? record.agent_memory ?? nested?.agent_memory ?? null;
  const dataRecord = asRecord(record.data);
  const rawMessages = Array.isArray(record.messages)
    ? record.messages
    : dataRecord && Array.isArray(dataRecord.messages)
      ? dataRecord.messages
      : [];
  const messages = rawMessages.filter(isRecord);
  const rawFollowups = Array.isArray(record.followups)
    ? record.followups
    : dataRecord && Array.isArray(dataRecord.followups)
      ? dataRecord.followups
      : [];

  return (
    <div className="space-y-5">
      <div>
        <h3 className="mb-2 text-sm font-semibold text-text-strong-950">
          Mensagens ({formatNumber(messages.length)})
        </h3>
        {messages.length === 0 ? (
          <p className="text-sm text-text-sub-600">Nenhuma mensagem registrada.</p>
        ) : (
          <ul className="space-y-2">
            {messages.map((message, index) => {
              const direction = readString(message, ["direction"], "");
              const channel = readString(message, ["channel"], "");
              const createdAt = readString(message, ["created_at"], "");
              return (
                <li
                  key={typeof message.id === "string" ? message.id : String(index)}
                  className="rounded-lg border border-stroke-soft-200 p-3"
                >
                  <div className="flex flex-wrap items-center gap-2 text-xs text-text-sub-600">
                    {direction && (
                      <Badge tone={direction === "outbound" ? "blue" : "green"}>
                        {direction === "outbound" ? "Enviado" : direction === "inbound" ? "Recebido" : direction}
                      </Badge>
                    )}
                    {channel && <span>{channel}</span>}
                    {createdAt && <span>{formatDateTime(createdAt)}</span>}
                    {typeof message.ai_model === "string" && message.ai_model && (
                      <span>{message.ai_model}</span>
                    )}
                  </div>
                  <p className="mt-2 whitespace-pre-wrap text-sm text-text-strong-950">
                    {readString(message, ["body", "content"], "—")}
                  </p>
                </li>
              );
            })}
          </ul>
        )}
      </div>

      <div>
        <h3 className="mb-2 text-sm font-semibold text-text-strong-950">Memória do agente</h3>
        <JsonBlock value={memory} />
      </div>

      {rawFollowups.length > 0 && (
        <div>
          <h3 className="mb-2 text-sm font-semibold text-text-strong-950">Follow-ups</h3>
          <JsonBlock value={rawFollowups} />
        </div>
      )}
    </div>
  );
}

function AgentResultView({ result }: { result: unknown }) {
  const record = asRecord(result) ?? firstRecord(result, ["result"]);
  const responseText = record
    ? readString(record, ["response", "message", "draft_message", "outbound_message"])
    : "";
  const provider = record ? readString(record, ["provider"]) : "";
  const model = record ? readString(record, ["model", "ai_model"]) : "";
  const tokensUsed = record
    ? readOptionalNumber(record, ["tokens_used", "total_tokens"])
    : null;
  const costUsd = record ? readOptionalNumber(record, ["cost_usd"]) : null;
  const toolCalls = record && Array.isArray(record.tool_calls) ? record.tool_calls : [];
  const summary = [
    provider || model
      ? { label: "Provedor / modelo", value: [provider, model].filter(Boolean).join(" · ") }
      : null,
    tokensUsed !== null ? { label: "Tokens usados", value: formatNumber(tokensUsed) } : null,
    costUsd !== null ? { label: "Custo estimado", value: formatUsd(costUsd) } : null,
  ].filter((item): item is { label: string; value: string } => item !== null);

  return (
    <div className="space-y-4">
      {provider === "simulation" && (
        <Badge tone="yellow">Execução simulada (sem provedor de IA configurado)</Badge>
      )}
      {responseText && (
        <div className="rounded-lg border border-stroke-soft-200 p-3">
          <h3 className="text-xs font-medium uppercase tracking-wide text-text-sub-600">
            Resposta do agente
          </h3>
          <p className="mt-2 whitespace-pre-wrap text-sm leading-relaxed text-text-strong-950">
            {responseText}
          </p>
        </div>
      )}
      {summary.length > 0 && (
        <dl className="grid gap-2 sm:grid-cols-3">
          {summary.map((item) => (
            <div key={item.label} className="rounded-lg border border-stroke-soft-200 p-3">
              <dt className="text-xs font-medium uppercase tracking-wide text-text-sub-600">
                {item.label}
              </dt>
              <dd className="mt-1 break-words text-sm font-semibold tabular-nums text-text-strong-950">
                {item.value}
              </dd>
            </div>
          ))}
        </dl>
      )}
      <div>
        <h3 className="mb-2 text-sm font-semibold text-text-strong-950">
          Ferramentas executadas ({formatNumber(toolCalls.length)})
        </h3>
        {toolCalls.length === 0 ? (
          <p className="text-sm text-text-sub-600">
            Nenhuma ferramenta executada nesta rodada.
          </p>
        ) : (
          <ul className="space-y-2">
            {toolCalls.map((call, index) => {
              const callRecord = asRecord(call);
              const toolName = callRecord
                ? readString(callRecord, ["tool", "name"], `Ferramenta ${index + 1}`)
                : `Ferramenta ${index + 1}`;
              return (
                <li
                  key={`${toolName}-${index}`}
                  className="rounded-lg border border-stroke-soft-200 p-3"
                >
                  <p className="text-sm font-medium text-text-strong-950">{toolName}</p>
                  {callRecord && "result" in callRecord && (
                    <details className="mt-2">
                      <summary className="cursor-pointer text-xs font-medium text-text-sub-600">
                        Ver resultado
                      </summary>
                      <div className="mt-2">
                        <JsonBlock value={callRecord.result} />
                      </div>
                    </details>
                  )}
                </li>
              );
            })}
          </ul>
        )}
      </div>
      <div>
        <h3 className="mb-2 text-sm font-semibold text-text-strong-950">Resposta completa</h3>
        <JsonBlock value={result} />
      </div>
    </div>
  );
}

// ---------------------------------------------------------------------------
// Prospecção & Leads
// ---------------------------------------------------------------------------

function buildLeadQuery(filters: LeadFiltersState, cnae?: string | null): string {
  const params = new URLSearchParams();
  if (filters.query.trim()) params.set("q", filters.query.trim());
  if (cnae) params.set("cnae", cnae);
  if (filters.state.trim()) params.set("state", filters.state.trim().toUpperCase());
  if (filters.personType) params.set("person_type", filters.personType);
  params.set("limit", "50");
  params.set("offset", "0");
  return params.toString();
}

function LeadsTab() {
  const [filters, setFilters] = useState<LeadFiltersState>(INITIAL_LEAD_FILTERS);
  const [leads, setLeads] = useState<Lead[]>([]);
  const [total, setTotal] = useState(0);
  const [loadingLeads, setLoadingLeads] = useState(true);
  const [leadsError, setLeadsError] = useState("");
  const [notice, setNotice] = useState<Notice | null>(null);
  const [rowBusy, setRowBusy] = useState<string | null>(null);
  const [modal, setModal] = useState<LeadModalState | null>(null);

  const [cnpjInput, setCnpjInput] = useState("");
  const [cnpjLoading, setCnpjLoading] = useState(false);
  const [cnpjResult, setCnpjResult] = useState<Record<string, unknown> | null>(null);
  const [cnpjError, setCnpjError] = useState("");
  const [cnpjNotice, setCnpjNotice] = useState("");

  const fileInputRef = useRef<HTMLInputElement | null>(null);
  const [importing, setImporting] = useState(false);
  const [importResult, setImportResult] = useState<unknown>(null);
  const [importError, setImportError] = useState("");

  const loadLeads = useCallback(async (nextFilters: LeadFiltersState) => {
    setLoadingLeads(true);
    setLeadsError("");
    try {
      // Elo Core accepts a single exact CNAE per request. When both priority
      // CNAEs are selected, fetch each bucket and merge by lead id.
      const cnaeBuckets: Array<string | null> =
        nextFilters.cnaes.length > 0 ? nextFilters.cnaes : [null];
      const bucketResults = await Promise.all(
        cnaeBuckets.map(async (cnae) => {
          const query = buildLeadQuery(nextFilters, cnae);
          const body = await apiRequest<unknown>(`/leads?${query}`);
          return extractList<Lead>(body, ["leads", "items", "results"]);
        }),
      );
      const merged: Lead[] = [];
      const seen = new Set<string>();
      for (const bucket of bucketResults) {
        for (const lead of bucket) {
          if (!lead || typeof lead.id !== "string" || seen.has(lead.id)) continue;
          seen.add(lead.id);
          merged.push(lead);
        }
      }
      // The backend has no `city` query param, so refine by city locally.
      const cityQuery = nextFilters.city.trim().toLowerCase();
      const filtered = cityQuery
        ? merged.filter(
            (lead) =>
              typeof lead.city === "string" &&
              lead.city.toLowerCase().includes(cityQuery),
          )
        : merged;
      filtered.sort((a, b) => {
        const scoreDiff =
          (typeof b.score === "number" ? b.score : 0) -
          (typeof a.score === "number" ? a.score : 0);
        if (scoreDiff !== 0) return scoreDiff;
        return String(b.updated_at ?? "").localeCompare(String(a.updated_at ?? ""));
      });
      setLeads(filtered);
      setTotal(filtered.length);
    } catch (cause) {
      setLeads([]);
      setTotal(0);
      setLeadsError(errorMessageFrom(cause));
    } finally {
      setLoadingLeads(false);
    }
  }, []);

  useEffect(() => {
    void loadLeads(INITIAL_LEAD_FILTERS);
  }, [loadLeads]);

  const toggleCnae = (code: string) => {
    setFilters((previous) => ({
      ...previous,
      cnaes: previous.cnaes.includes(code)
        ? previous.cnaes.filter((item) => item !== code)
        : [...previous.cnaes, code],
    }));
  };

  const handleSearch = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    setNotice(null);
    void loadLeads(filters);
  };

  const handleProspect = async () => {
    setNotice(null);
    setRowBusy("prospect");
    try {
      const body = await apiRequest<unknown>("/prospecting/search", {
        method: "POST",
        body: JSON.stringify({
          cnaes: filters.cnaes,
          city: filters.city.trim() || null,
          state: filters.state.trim().toUpperCase() || null,
          limit: 50,
        }),
      });
      const record = firstRecord(body, ["result"]);
      const totalRows = record
        ? readOptionalNumber(record, ["totalRows", "total_rows"])
        : null;
      const rowsCount =
        record && Array.isArray(record.rows) ? record.rows.length : null;
      const rowCount = totalRows ?? rowsCount;
      setNotice({
        tone: "success",
        message:
          rowCount !== null
            ? `Consulta BigQuery executada: ${formatNumber(rowCount)} linha(s) retornada(s).`
            : "Consulta BigQuery executada com sucesso.",
      });
    } catch (cause) {
      setNotice({ tone: "error", message: errorMessageFrom(cause) });
    } finally {
      setRowBusy(null);
    }
  };

  const handleCnpjLookup = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    setCnpjError("");
    setCnpjNotice("");
    setCnpjResult(null);
    const digits = cnpjInput.replace(/\D+/g, "");
    if (digits.length !== 14) {
      setCnpjError("Informe um CNPJ válido com 14 dígitos.");
      return;
    }
    setCnpjLoading(true);
    try {
      const body = await apiRequest<unknown>(
        `/prospecting/brasilapi/${encodeURIComponent(digits)}`,
      );
      const record = firstRecord(body, ["company", "empresa", "result", "data"]);
      setCnpjResult(record ?? asRecord(body) ?? { value: body });
    } catch (cause) {
      setCnpjError(errorMessageFrom(cause));
    } finally {
      setCnpjLoading(false);
    }
  };

  const handleImportCnpjLead = async () => {
    if (!cnpjResult) return;
    const company = cnpjCompanyRecord(cnpjResult);
    const companyName = readScalarString(company, [
      "razao_social",
      "nome_fantasia",
      "company_name",
    ]);
    if (!companyName) {
      setCnpjError("A consulta não retornou razão social para importar.");
      return;
    }
    setCnpjLoading(true);
    setCnpjError("");
    setCnpjNotice("");
    try {
      const digits = cnpjInput.replace(/\D+/g, "");
      const phone = readScalarString(company, ["ddd_telefone_1", "telefone", "phone"]);
      const cnae = readScalarString(company, ["cnae_fiscal", "cnae"]);
      const payload = {
        person_type: "pj",
        full_name: readScalarString(company, ["full_name", "nome_socio"]) || null,
        company_name: companyName,
        cnpj: digits,
        cnae: cnae || null,
        city: readScalarString(company, ["municipio", "city"]) || null,
        state: readScalarString(company, ["uf", "state"]) || null,
        neighborhood:
          readScalarString(company, ["bairro", "neighborhood"]) || null,
        email: readScalarString(company, ["email"]) || null,
        phone: phone || null,
        whatsapp: phone || null,
        registration_status:
          readScalarString(company, [
            "descricao_situacao_cadastral",
            "registration_status",
          ]) || null,
        source: "brasilapi",
      };
      await apiRequest<unknown>("/leads", {
        method: "POST",
        body: JSON.stringify(payload),
      });
      setCnpjNotice("CNPJ importado como lead com sucesso.");
      await loadLeads(filters);
    } catch (cause) {
      setCnpjError(errorMessageFrom(cause));
    } finally {
      setCnpjLoading(false);
    }
  };

  const handleFileUpload = async (event: ChangeEvent<HTMLInputElement>) => {
    const file = event.target.files?.[0];
    if (!file) return;
    setImporting(true);
    setImportError("");
    setImportResult(null);
    try {
      const formData = new FormData();
      formData.append("file", file, file.name);
      const body = await apiRequest<unknown>("/prospecting/import", {
        method: "POST",
        body: formData,
      });
      setImportResult(body);
      setNotice({ tone: "success", message: "Arquivo importado. Lista de leads atualizada." });
      await loadLeads(filters);
    } catch (cause) {
      setImportError(errorMessageFrom(cause));
    } finally {
      setImporting(false);
      if (fileInputRef.current) fileInputRef.current.value = "";
    }
  };

  const handleQualify = async (lead: Lead) => {
    setNotice(null);
    setRowBusy(`${lead.id}:qualify`);
    try {
      const result = await apiRequest<unknown>(
        `/leads/${encodeURIComponent(lead.id)}/qualify`,
        { method: "POST" },
      );
      const record = firstRecord(result, ["qualification", "result"]);
      const score = record ? readOptionalNumber(record, ["score"]) : null;
      const stage = record ? readString(record, ["stage"]) : "";
      setNotice({
        tone: "success",
        message: `Lead qualificado${score !== null ? ` — score ${formatNumber(score)}` : ""}${stage ? `, estágio ${stageLabel(stage)}` : ""}.`,
      });
      await loadLeads(filters);
    } catch (cause) {
      setNotice({ tone: "error", message: errorMessageFrom(cause) });
    } finally {
      setRowBusy(null);
    }
  };

  const handleRunAgent = async (lead: Lead) => {
    setNotice(null);
    setRowBusy(`${lead.id}:agent`);
    try {
      const result = await apiRequest<unknown>("/agent/run", {
        method: "POST",
        body: JSON.stringify({ lead_id: lead.id }),
      });
      setModal({ kind: "agent", lead, data: result });
      setNotice({ tone: "success", message: "Agente SDR executado. Resultado aberto para revisão." });
      await loadLeads(filters);
    } catch (cause) {
      setNotice({ tone: "error", message: errorMessageFrom(cause) });
    } finally {
      setRowBusy(null);
    }
  };

  const handleMemory = async (lead: Lead) => {
    setNotice(null);
    setRowBusy(`${lead.id}:memory`);
    try {
      const leadId = encodeURIComponent(lead.id);
      const [memoryResult, detailResult] = await Promise.allSettled([
        apiRequest<unknown>(`/leads/${leadId}/memory`),
        apiRequest<unknown>(`/leads/${leadId}`),
      ]);
      if (memoryResult.status === "rejected" && detailResult.status === "rejected") {
        throw memoryResult.reason;
      }
      const memoryRecord =
        memoryResult.status === "fulfilled" ? asRecord(memoryResult.value) ?? {} : {};
      const detailRecord =
        detailResult.status === "fulfilled" ? asRecord(detailResult.value) ?? {} : {};
      const messages = Array.isArray(detailRecord.messages) ? detailRecord.messages : [];
      const data = {
        ...memoryRecord,
        lead_id:
          typeof memoryRecord.lead_id === "string" ? memoryRecord.lead_id : lead.id,
        lead: detailRecord.lead ?? null,
        messages,
      };
      setModal({ kind: "memory", lead, data });
    } catch (cause) {
      setNotice({ tone: "error", message: errorMessageFrom(cause) });
    } finally {
      setRowBusy(null);
    }
  };

  const handleOptOut = async (lead: Lead) => {
    const reason = window.prompt(
      `Registrar opt-out LGPD para "${leadLabel(lead)}".\nInforme o motivo:`,
      "Solicitação do titular",
    );
    if (reason === null) return;
    setNotice(null);
    setRowBusy(`${lead.id}:optout`);
    try {
      await apiRequest<unknown>(
        `/leads/${encodeURIComponent(lead.id)}/optout`,
        {
          method: "POST",
          body: JSON.stringify({
            reason: reason.trim() || "Solicitação do titular (LGPD)",
          }),
        },
      );
      setNotice({
        tone: "success",
        message: "Opt-out LGPD registrado. O lead não receberá novos contatos.",
      });
      await loadLeads(filters);
    } catch (cause) {
      setNotice({ tone: "error", message: errorMessageFrom(cause) });
    } finally {
      setRowBusy(null);
    }
  };

  return (
    <div className="space-y-5">
      <div className="grid gap-5 lg:grid-cols-2">
        <Card
          title="Consulta rápida por CNPJ"
          description="Busca dados cadastrais na BrasilAPI e permite importar como lead."
        >
          <form onSubmit={handleCnpjLookup} className="flex flex-col gap-2 sm:flex-row">
            <input
              aria-label="CNPJ"
              className={INPUT}
              value={cnpjInput}
              onChange={(event) => setCnpjInput(event.target.value)}
              placeholder="00.000.000/0000-00"
              inputMode="numeric"
              disabled={cnpjLoading}
            />
            <button type="submit" className={BTN_PRIMARY} disabled={cnpjLoading}>
              {cnpjLoading ? <Spinner /> : <Search className="size-4" aria-hidden="true" />}
              Consultar
            </button>
          </form>
          {cnpjError && (
            <div className="mt-3">
              <ErrorBanner message={cnpjError} />
            </div>
          )}
          {cnpjNotice && (
            <div className="mt-3">
              <SuccessBanner message={cnpjNotice} />
            </div>
          )}
          {cnpjResult && (
            <CnpjResultCard
              result={cnpjResult}
              onImport={() => void handleImportCnpjLead()}
              importing={cnpjLoading}
            />
          )}
        </Card>

        <Card
          title="Importar CSV ou XLSX"
          description="Até 20 MB por arquivo. O Elo Core faz a leitura e deduplicação."
        >
          <div className="flex flex-col gap-3">
            <label
              className={cn(
                BTN_SECONDARY,
                "cursor-pointer self-start",
                importing && "pointer-events-none opacity-50",
              )}
            >
              {importing ? (
                <Spinner />
              ) : (
                <Upload className="size-4" aria-hidden="true" />
              )}
              {importing ? "Importando..." : "Selecionar arquivo"}
              <input
                ref={fileInputRef}
                type="file"
                accept=".csv,.xlsx,.xls,text/csv,application/vnd.openxmlformats-officedocument.spreadsheetml.sheet,application/vnd.ms-excel"
                className="sr-only"
                onChange={(event) => void handleFileUpload(event)}
                disabled={importing}
              />
            </label>
            <p className="flex items-center gap-1.5 text-xs text-text-sub-600">
              <FileSpreadsheet className="size-3.5" aria-hidden="true" />
              Formatos aceitos: .csv, .xlsx e .xls.
            </p>
            {importError && <ErrorBanner message={importError} />}
            {importResult !== null && <ImportSummary result={importResult} />}
          </div>
        </Card>
      </div>

      <Card
        title="Buscar e filtrar leads"
        description="Filtre por CNAEs de imobiliárias, cidade/UF e tipo de pessoa. CNAE, UF, tipo e busca livre são aplicados pelo Elo Core; a cidade é refinada localmente."
      >
        <form onSubmit={handleSearch} className="space-y-4">
          <div className="grid gap-4 lg:grid-cols-12">
            <Field label="Busca livre" htmlFor="lead-query" className="lg:col-span-4">
              <input
                id="lead-query"
                className={INPUT}
                value={filters.query}
                onChange={(event) =>
                  setFilters((previous) => ({ ...previous, query: event.target.value }))
                }
                placeholder="Nome, empresa, cidade ou e-mail"
              />
            </Field>
            <Field label="Cidade" htmlFor="lead-city" className="lg:col-span-3">
              <input
                id="lead-city"
                className={INPUT}
                value={filters.city}
                onChange={(event) =>
                  setFilters((previous) => ({ ...previous, city: event.target.value }))
                }
                placeholder="Ex.: São Paulo"
              />
            </Field>
            <Field label="UF" htmlFor="lead-state" className="lg:col-span-2">
              <input
                id="lead-state"
                className={INPUT}
                value={filters.state}
                onChange={(event) =>
                  setFilters((previous) => ({ ...previous, state: event.target.value }))
                }
                placeholder="SP"
                maxLength={2}
              />
            </Field>
            <Field label="Tipo de pessoa" htmlFor="lead-person-type" className="lg:col-span-3">
              <select
                id="lead-person-type"
                className={INPUT}
                value={filters.personType}
                onChange={(event) =>
                  setFilters((previous) => ({
                    ...previous,
                    personType: event.target.value,
                  }))
                }
              >
                <option value="">Todos</option>
                <option value="pj">PJ — empresa / imobiliária</option>
                <option value="pf">PF — autônomo / corretor</option>
              </select>
            </Field>
          </div>

          <div>
            <p className="mb-2 text-sm font-medium text-text-strong-950">CNAEs</p>
            <div className="flex flex-wrap gap-2">
              {CNAE_OPTIONS.map((option) => {
                const checked = filters.cnaes.includes(option.value);
                return (
                  <label
                    key={option.value}
                    className={cn(
                      "inline-flex cursor-pointer items-center gap-2 rounded-lg border px-3 py-2 text-sm transition",
                      checked
                        ? "border-primary-base bg-primary-alpha-10 text-text-strong-950"
                        : "border-stroke-soft-200 bg-bg-white-0 text-text-sub-600 hover:bg-bg-weak-50",
                    )}
                  >
                    <input
                      type="checkbox"
                      className="size-4 accent-blue-600"
                      checked={checked}
                      onChange={() => toggleCnae(option.value)}
                    />
                    {option.label}
                  </label>
                );
              })}
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-2">
            <button type="submit" className={BTN_PRIMARY} disabled={loadingLeads}>
              {loadingLeads ? <Spinner /> : <Search className="size-4" aria-hidden="true" />}
              Buscar leads
            </button>
            <button
              type="button"
              className={BTN_SECONDARY}
              onClick={() => void handleProspect()}
              disabled={rowBusy === "prospect" || filters.cnaes.length === 0}
            >
              {rowBusy === "prospect" ? (
                <Spinner />
              ) : (
                <Database className="size-4" aria-hidden="true" />
              )}
              Prospectar via BigQuery
            </button>
            <button
              type="button"
              className={BTN_SECONDARY}
              onClick={() => {
                setFilters(INITIAL_LEAD_FILTERS);
                setNotice(null);
              }}
              disabled={loadingLeads}
            >
              Limpar filtros
            </button>
          </div>
          <p className="text-xs text-text-sub-600">
            A prospecção via BigQuery respeita o limite diário de consultas configurado no Elo Core.
          </p>
        </form>
      </Card>

      {notice && <NoticeBanner notice={notice} />}

      <Card
        title={`Leads (${formatNumber(total)})`}
        description="Ações do agente SDR, memória e conformidade LGPD por lead."
        actions={
          <button
            type="button"
            className={BTN_SECONDARY}
            onClick={() => void loadLeads(filters)}
            disabled={loadingLeads}
          >
            {loadingLeads ? (
              <Spinner />
            ) : (
              <RefreshCw className="size-4" aria-hidden="true" />
            )}
            Atualizar
          </button>
        }
      >
        {leadsError && (
          <div className="mb-4">
            <ErrorBanner
              message={leadsError}
              onRetry={() => void loadLeads(filters)}
            />
          </div>
        )}

        {loadingLeads ? (
          <div className="flex items-center justify-center gap-2 py-10 text-sm text-text-sub-600">
            <Spinner /> Carregando leads...
          </div>
        ) : leads.length === 0 ? (
          <EmptyState
            title="Nenhum lead encontrado"
            description="Ajuste os filtros, consulte um CNPJ ou importe uma base CSV/XLSX."
          />
        ) : (
          <div className="overflow-x-auto">
            <table className="w-full min-w-[1040px] text-left text-sm">
              <thead>
                <tr className="border-b border-stroke-soft-200 text-xs uppercase tracking-wide text-text-sub-600">
                  <th className="px-3 py-2 font-medium">Lead</th>
                  <th className="px-3 py-2 font-medium">Contato</th>
                  <th className="px-3 py-2 font-medium">Localização</th>
                  <th className="px-3 py-2 font-medium">Score / estágio</th>
                  <th className="px-3 py-2 font-medium">Status</th>
                  <th className="px-3 py-2 font-medium">Ações</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-stroke-soft-200">
                {leads.map((lead) => {
                  const blocked = Boolean(lead.do_not_contact);
                  const busy = rowBusy !== null;
                  const qualifying = rowBusy === `${lead.id}:qualify`;
                  const runningAgent = rowBusy === `${lead.id}:agent`;
                  const loadingMemory = rowBusy === `${lead.id}:memory`;
                  const optingOut = rowBusy === `${lead.id}:optout`;
                  const email = typeof lead.email === "string" ? lead.email.trim() : "";
                  const phone =
                    (typeof lead.whatsapp === "string" && lead.whatsapp.trim()) ||
                    (typeof lead.phone === "string" && lead.phone.trim()) ||
                    "";
                  const location = [lead.city, lead.state]
                    .filter((part): part is string => typeof part === "string" && part.trim().length > 0)
                    .join("/");
                  const stageValue = typeof lead.stage === "string" ? lead.stage : "";
                  const stageTone =
                    stageValue === "hot" || stageValue === "quente"
                      ? "red"
                      : stageValue === "qualified" || stageValue === "qualificado"
                        ? "green"
                        : "gray";
                  return (
                    <tr key={lead.id} className="align-top transition hover:bg-bg-weak-50/60">
                      <td className="px-3 py-3">
                        <div className="flex flex-col gap-1">
                          <span className="font-medium text-text-strong-950">
                            {leadLabel(lead)}
                          </span>
                          <div className="flex flex-wrap items-center gap-1.5">
                            {lead.person_type && (
                              <Badge tone="blue">
                                {String(lead.person_type).toUpperCase()}
                              </Badge>
                            )}
                            {lead.source && (
                              <span className="text-xs text-text-sub-600">{lead.source}</span>
                            )}
                          </div>
                          {lead.cnpj && (
                            <span className="text-xs text-text-sub-600">CNPJ {lead.cnpj}</span>
                          )}
                        </div>
                      </td>
                      <td className="px-3 py-3">
                        <div className="flex flex-col gap-0.5 text-xs text-text-sub-600">
                          {email && <span className="max-w-[190px] truncate">{email}</span>}
                          {phone && <span>{phone}</span>}
                          {!email && !phone && <span>—</span>}
                        </div>
                      </td>
                      <td className="px-3 py-3">
                        <div className="flex flex-col gap-0.5 text-xs text-text-sub-600">
                          <span className="inline-flex items-center gap-1 text-text-strong-950">
                            <MapPin className="size-3 shrink-0" aria-hidden="true" />
                            {location || "—"}
                          </span>
                          {lead.cnae && <span>CNAE {lead.cnae}</span>}
                        </div>
                      </td>
                      <td className="px-3 py-3">
                        <div className="flex flex-col gap-1">
                          <div className="flex items-center gap-1.5">
                            <span className="rounded-md bg-bg-weak-50 px-1.5 py-0.5 text-xs font-semibold tabular-nums text-text-strong-950">
                              {typeof lead.score === "number" ? lead.score : "—"}
                            </span>
                            <Badge tone={stageTone}>{stageLabel(lead.stage)}</Badge>
                          </div>
                          {lead.intent && (
                            <span className="text-xs text-text-sub-600">{lead.intent}</span>
                          )}
                        </div>
                      </td>
                      <td className="px-3 py-3">
                        {blocked ? (
                          <div className="flex flex-col gap-1">
                            <Badge tone="red">
                              <UserX className="size-3" aria-hidden="true" />
                              Opt-out LGPD
                            </Badge>
                            {lead.opt_out_reason && (
                              <span
                                className="max-w-[160px] truncate text-xs text-text-sub-600"
                                title={lead.opt_out_reason}
                              >
                                {lead.opt_out_reason}
                              </span>
                            )}
                          </div>
                        ) : (
                          <Badge tone="green">
                            <CheckCircle2 className="size-3" aria-hidden="true" />
                            Ativo
                          </Badge>
                        )}
                      </td>
                      <td className="px-3 py-3">
                        <div className="flex flex-wrap items-center gap-1">
                          <button
                            type="button"
                            className={BTN_GHOST}
                            onClick={() => void handleQualify(lead)}
                            disabled={busy || blocked}
                            title="Qualificar lead"
                          >
                            {qualifying ? (
                              <Spinner />
                            ) : (
                              <Zap className="size-3.5" aria-hidden="true" />
                            )}
                            Qualificar
                          </button>
                          <button
                            type="button"
                            className={BTN_GHOST}
                            onClick={() => void handleRunAgent(lead)}
                            disabled={busy || blocked}
                            title="Rodar agente SDR"
                          >
                            {runningAgent ? (
                              <Spinner />
                            ) : (
                              <Bot className="size-3.5" aria-hidden="true" />
                            )}
                            Agente SDR
                          </button>
                          <button
                            type="button"
                            className={BTN_GHOST}
                            onClick={() => void handleMemory(lead)}
                            disabled={busy}
                            title="Ver histórico e memória"
                          >
                            {loadingMemory ? (
                              <Spinner />
                            ) : (
                              <History className="size-3.5" aria-hidden="true" />
                            )}
                            Memória
                          </button>
                          <button
                            type="button"
                            className={BTN_DANGER_GHOST}
                            onClick={() => void handleOptOut(lead)}
                            disabled={busy || blocked}
                            title="Registrar opt-out LGPD"
                          >
                            {optingOut ? (
                              <Spinner />
                            ) : (
                              <UserX className="size-3.5" aria-hidden="true" />
                            )}
                            Opt-out
                          </button>
                        </div>
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        )}
      </Card>

      {modal?.kind === "memory" && (
        <Modal
          title="Histórico e memória do lead"
          subtitle={leadLabel(modal.lead)}
          onClose={() => setModal(null)}
        >
          <LeadMemoryView data={modal.data} />
        </Modal>
      )}
      {modal?.kind === "agent" && (
        <Modal
          title="Resultado do agente SDR"
          subtitle={leadLabel(modal.lead)}
          onClose={() => setModal(null)}
        >
          <AgentResultView result={modal.data} />
        </Modal>
      )}
    </div>
  );
}

// ---------------------------------------------------------------------------
// Cotas & Auditoria
// ---------------------------------------------------------------------------

const QUOTA_LABELS: Record<string, string> = {
  bigquery_queries_today: "Consultas hoje",
  bigquery_daily_query_limit: "Limite diário de consultas",
  bigquery_daily_limit: "Limite diário de consultas",
  bigquery_max_bytes_billed: "Bytes máximos por consulta",
  bigquery_bytes_billed_today: "Bytes processados hoje",
  bigquery_used_today: "Consultas usadas hoje",
  bigquery_limit: "Limite diário",
  brasilapi_requests_today: "Requisições hoje",
  brasilapi_daily_limit: "Limite diário",
  brasilapi_used_today: "Requisições usadas hoje",
  brasilapi_cache_hits_today: "Cache hits hoje",
  ai_tokens_today: "Tokens usados hoje",
  ai_daily_token_limit: "Limite diário de tokens",
  ai_cost_today_usd: "Custo hoje",
  ai_daily_cost_limit_usd: "Limite diário de custo",
  ai_cache_hits_today: "Economia (cache hits)",
  ai_requests_today: "Requisições de IA hoje",
  requests_today: "Requisições hoje",
  used_today: "Usado hoje",
  queries_today: "Consultas hoje",
  tokens_today: "Tokens hoje",
  cost_today_usd: "Custo hoje",
  cache_hits_today: "Cache hits hoje",
  daily_limit: "Limite diário",
  limit: "Limite",
  used: "Usado",
  remaining: "Restante",
  max_bytes_billed: "Bytes máximos",
};

function formatQuotaValue(key: string, value: unknown): string {
  if (typeof value === "boolean") return value ? "Sim" : "Não";
  if (typeof value === "number" && Number.isFinite(value)) {
    const lower = key.toLowerCase();
    if (lower.includes("usd") || lower.includes("cost")) return formatUsd(value);
    if (lower.includes("bytes")) return formatBytes(value);
    return formatNumber(value);
  }
  if (typeof value === "string") return value;
  return String(value);
}

function QuotaGroupCard({
  title,
  groupKey,
  entries,
}: {
  title: string;
  groupKey: string;
  entries: Array<[string, unknown]>;
}) {
  if (entries.length === 0) return null;
  return (
    <div className={cn(CARD, "p-4")}>
      <h3 className="text-sm font-semibold text-text-strong-950">{title}</h3>
      <dl className="mt-3 grid gap-x-6 gap-y-3 sm:grid-cols-2 lg:grid-cols-3">
        {entries.map(([key, value]) => (
          <div key={key}>
            <dt className="text-xs text-text-sub-600">
              {QUOTA_LABELS[key] ??
                QUOTA_LABELS[`${groupKey}_${key}`.toLowerCase()] ??
                humanizeKey(key)}
            </dt>
            <dd className="mt-0.5 break-words text-sm font-semibold tabular-nums text-text-strong-950">
              {formatQuotaValue(key, value)}
            </dd>
          </div>
        ))}
      </dl>
    </div>
  );
}

function formatDateOnly(value: unknown): string {
  if (typeof value !== "string" || !value.trim()) return "—";
  const date = new Date(value.length === 10 ? `${value}T00:00:00` : value);
  if (Number.isNaN(date.getTime())) return value;
  return new Intl.DateTimeFormat("pt-BR", { dateStyle: "short" }).format(date);
}

function QuotasView({ data }: { data: unknown }) {
  const record = asRecord(data);
  const limits = record ? asRecord(record.limits) : null;
  const limitEntries = limits
    ? Object.entries(limits).filter(
        ([, value]) =>
          value !== null &&
          value !== undefined &&
          !isRecord(value) &&
          !Array.isArray(value),
      )
    : [];
  const quotaRows =
    record && Array.isArray(record.quotas) ? record.quotas.filter(isRecord) : [];

  if (limitEntries.length === 0 && quotaRows.length === 0) {
    return (
      <EmptyState
        title="Sem dados de cotas"
        description="O Elo Core ainda não retornou informações de consumo ou limites."
      />
    );
  }

  return (
    <div className="space-y-4">
      {limitEntries.length > 0 && (
        <QuotaGroupCard
          title="Limites configurados"
          groupKey="limits"
          entries={limitEntries}
        />
      )}

      <div>
        <h3 className="mb-2 text-sm font-semibold text-text-strong-950">
          Consumo diário por fonte
        </h3>
        {quotaRows.length === 0 ? (
          <EmptyState
            title="Sem consumo registrado"
            description="Consultas ao BigQuery e à BrasilAPI aparecerão aqui conforme forem realizadas."
          />
        ) : (
          <div className="overflow-x-auto">
            <table className="w-full min-w-[680px] text-left text-sm">
              <thead>
                <tr className="border-b border-stroke-soft-200 text-xs uppercase tracking-wide text-text-sub-600">
                  <th className="px-3 py-2 font-medium">Data</th>
                  <th className="px-3 py-2 font-medium">Fonte</th>
                  <th className="px-3 py-2 font-medium">Consultas</th>
                  <th className="px-3 py-2 font-medium">Bytes faturados</th>
                  <th className="px-3 py-2 font-medium">Atualizado em</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-stroke-soft-200">
                {quotaRows.map((row, index) => {
                  const source = readString(row, ["source"], "—");
                  const normalizedSource = source.toLowerCase();
                  const sourceTone: "blue" | "green" | "gray" = normalizedSource.includes(
                    "bigquery",
                  )
                    ? "blue"
                    : normalizedSource.includes("brasil")
                      ? "green"
                      : "gray";
                  const sourceLabel =
                    normalizedSource === "bigquery"
                      ? "BigQuery"
                      : normalizedSource === "brasilapi"
                        ? "BrasilAPI"
                        : humanizeKey(source);
                  return (
                    <tr
                      key={`${source}-${String(row.quota_date ?? index)}-${index}`}
                      className="transition hover:bg-bg-weak-50/60"
                    >
                      <td className="whitespace-nowrap px-3 py-2.5 text-text-sub-600">
                        {formatDateOnly(row.quota_date)}
                      </td>
                      <td className="px-3 py-2.5">
                        <Badge tone={sourceTone}>{sourceLabel}</Badge>
                      </td>
                      <td className="px-3 py-2.5 tabular-nums text-text-strong-950">
                        {formatNumber(readOptionalNumber(row, ["queries_count"]) ?? 0)}
                      </td>
                      <td className="px-3 py-2.5 tabular-nums text-text-strong-950">
                        {formatBytes(readOptionalNumber(row, ["bytes_billed"]) ?? 0)}
                      </td>
                      <td className="whitespace-nowrap px-3 py-2.5 text-xs text-text-sub-600">
                        {formatDateTime(row.updated_at)}
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        )}
      </div>

      {record && (
        <details className="rounded-lg border border-stroke-soft-200 bg-bg-weak-50 p-3">
          <summary className="cursor-pointer text-xs font-medium text-text-sub-600">
            Ver resposta completa
          </summary>
          <div className="mt-2">
            <JsonBlock value={record} />
          </div>
        </details>
      )}
    </div>
  );
}

function AuditStatusBadge({ status }: { status: unknown }) {
  const value = typeof status === "string" ? status.toLowerCase() : "";
  const tone = ["ok", "success", "completed", "done", "sent", "allowed"].includes(value)
    ? "green"
    : ["error", "failed", "failure", "blocked", "denied"].includes(value)
      ? "red"
      : "yellow";
  return <Badge tone={tone}>{value || "—"}</Badge>;
}

function QuotasAuditTab() {
  const [quotas, setQuotas] = useState<unknown>(null);
  const [audit, setAudit] = useState<AuditLog[]>([]);
  const [loading, setLoading] = useState(true);
  const [quotasError, setQuotasError] = useState("");
  const [auditError, setAuditError] = useState("");
  const [selectedLog, setSelectedLog] = useState<AuditLog | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    setQuotasError("");
    setAuditError("");
    const [quotasResult, auditResult] = await Promise.allSettled([
      apiRequest<unknown>("/prospecting/quotas"),
      apiRequest<unknown>("/agent/tools"),
    ]);
    if (quotasResult.status === "fulfilled") {
      setQuotas(quotasResult.value);
    } else {
      setQuotas(null);
      setQuotasError(errorMessageFrom(quotasResult.reason));
    }
    if (auditResult.status === "fulfilled") {
      setAudit(
        extractList<AuditLog>(auditResult.value, [
          "audit_logs",
          "logs",
          "audit",
          "items",
        ]),
      );
    } else {
      setAudit([]);
      setAuditError(errorMessageFrom(auditResult.reason));
    }
    setLoading(false);
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  return (
    <div className="space-y-5">
      <Card
        title="Consumo e cotas"
        description="Uso diário de BigQuery, BrasilAPI e provedores de IA dentro dos limites configurados."
        actions={
          <button
            type="button"
            className={BTN_SECONDARY}
            onClick={() => void load()}
            disabled={loading}
          >
            {loading ? <Spinner /> : <RefreshCw className="size-4" aria-hidden="true" />}
            Atualizar
          </button>
        }
      >
        {quotasError && (
          <div className="mb-4">
            <ErrorBanner message={quotasError} onRetry={() => void load()} />
          </div>
        )}
        {loading ? (
          <div className="flex items-center justify-center gap-2 py-10 text-sm text-text-sub-600">
            <Spinner /> Carregando cotas...
          </div>
        ) : (
          <QuotasView data={quotas} />
        )}
      </Card>

      <Card
        title="Auditoria de ferramentas"
        description="Últimas ferramentas executadas pelo agente SDR, com duração e payload."
      >
        {auditError && (
          <div className="mb-4">
            <ErrorBanner message={auditError} onRetry={() => void load()} />
          </div>
        )}
        {loading ? (
          <div className="flex items-center justify-center gap-2 py-10 text-sm text-text-sub-600">
            <Spinner /> Carregando auditoria...
          </div>
        ) : audit.length === 0 ? (
          <EmptyState
            title="Nenhuma execução registrada"
            description="Quando o agente executar ferramentas (qualificação, busca, mensagens), o log aparecerá aqui."
          />
        ) : (
          <div className="overflow-x-auto">
            <table className="w-full min-w-[860px] text-left text-sm">
              <thead>
                <tr className="border-b border-stroke-soft-200 text-xs uppercase tracking-wide text-text-sub-600">
                  <th className="px-3 py-2 font-medium">Data / hora</th>
                  <th className="px-3 py-2 font-medium">Ferramenta</th>
                  <th className="px-3 py-2 font-medium">Status</th>
                  <th className="px-3 py-2 font-medium">Lead</th>
                  <th className="px-3 py-2 font-medium">Duração</th>
                  <th className="px-3 py-2 font-medium">Ator</th>
                  <th className="px-3 py-2 font-medium">Payload</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-stroke-soft-200">
                {audit.map((log) => (
                  <tr key={log.id} className="transition hover:bg-bg-weak-50/60">
                    <td className="whitespace-nowrap px-3 py-2.5 text-xs text-text-sub-600">
                      {formatDateTime(log.created_at)}
                    </td>
                    <td className="px-3 py-2.5 font-medium text-text-strong-950">
                      {typeof log.tool_name === "string" && log.tool_name.trim()
                        ? log.tool_name
                        : "—"}
                    </td>
                    <td className="px-3 py-2.5">
                      <AuditStatusBadge status={log.status} />
                    </td>
                    <td className="px-3 py-2.5 text-xs text-text-sub-600">
                      {typeof log.lead_id === "string" && log.lead_id ? log.lead_id.slice(0, 8) : "—"}
                    </td>
                    <td className="whitespace-nowrap px-3 py-2.5 tabular-nums text-text-sub-600">
                      {formatDuration(log.duration_ms)}
                    </td>
                    <td className="px-3 py-2.5 text-text-sub-600">
                      {typeof log.actor === "string" && log.actor ? log.actor : "—"}
                    </td>
                    <td className="px-3 py-2.5">
                      <button
                        type="button"
                        className={BTN_GHOST}
                        onClick={() => setSelectedLog(log)}
                      >
                        Ver payload
                      </button>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </Card>

      {selectedLog && (
        <Modal
          title="Payload da ferramenta"
          subtitle={`${selectedLog.tool_name ?? "ferramenta"} · ${formatDateTime(selectedLog.created_at)}`}
          onClose={() => setSelectedLog(null)}
        >
          <div className="space-y-4">
            <div>
              <h3 className="mb-2 text-sm font-semibold text-text-strong-950">Entrada</h3>
              <JsonBlock value={selectedLog.input_json ?? null} />
            </div>
            <div>
              <h3 className="mb-2 text-sm font-semibold text-text-strong-950">Saída</h3>
              <JsonBlock value={selectedLog.output_json ?? null} />
            </div>
          </div>
        </Modal>
      )}
    </div>
  );
}

// ---------------------------------------------------------------------------
// Page
// ---------------------------------------------------------------------------

export default function EloPage() {
  const [tab, setTab] = useState<TabId>("overview");
  const [health, setHealth] = useState<HealthState>(EMPTY_HEALTH);
  const [healthLoading, setHealthLoading] = useState(true);

  const loadHealth = useCallback(async () => {
    setHealthLoading(true);
    try {
      const response = await fetch("/api/elo/health", { cache: "no-store" });
      const body: unknown = await response.json().catch(() => null);
      const record = asRecord(body);
      const online = response.ok && record?.online !== false;
      setHealth({
        online,
        simulation_mode:
          record && typeof record.simulation_mode === "boolean"
            ? record.simulation_mode
            : null,
        auto_send_enabled:
          record && typeof record.auto_send_enabled === "boolean"
            ? record.auto_send_enabled
            : null,
        ai_configured:
          record && typeof record.ai_configured === "boolean"
            ? record.ai_configured
            : null,
        worker_enabled:
          record && typeof record.worker_enabled === "boolean"
            ? record.worker_enabled
            : null,
        database_ok:
          record && typeof record.database_ok === "boolean"
            ? record.database_ok
            : null,
        version: record && typeof record.version === "string" ? record.version : null,
        checked_at:
          record && typeof record.checked_at === "string" ? record.checked_at : null,
        error: response.ok ? null : extractErrorMessage(body, response.status),
      });
    } catch (cause) {
      setHealth({
        ...EMPTY_HEALTH,
        online: false,
        error: errorMessageFrom(cause),
      });
    } finally {
      setHealthLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadHealth();
  }, [loadHealth]);

  return (
    <div className="min-h-screen bg-bg-weak-50">
      <div className="mx-auto w-full max-w-[1440px] px-4 py-6 sm:px-6 lg:px-8">
        <header className="flex flex-col gap-4 sm:flex-row sm:items-start sm:justify-between">
          <div className="flex items-start gap-3">
            <div className="flex size-11 shrink-0 items-center justify-center rounded-xl bg-primary-base text-white shadow-sm">
              <Sparkles className="size-5" aria-hidden="true" />
            </div>
            <div>
              <div className="flex flex-wrap items-center gap-2">
                <h1 className="text-2xl font-semibold tracking-tight text-text-strong-950">
                  Elo Sales
                </h1>
                <Badge tone="blue">Elo Core · Rust</Badge>
              </div>
              <p className="mt-1 max-w-2xl text-sm text-text-sub-600">
                Painel de prospecção, agente SDR autônomo e governança de IA para o aplicativo
                Elo.
              </p>
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-2">
            {healthLoading && health.online === null ? (
              <Badge tone="yellow">
                <Spinner className="size-3" /> Verificando...
              </Badge>
            ) : health.online ? (
              <Badge tone="green">
                <span className="size-1.5 rounded-full bg-green-500" aria-hidden="true" />
                Online
              </Badge>
            ) : (
              <Badge tone="red">
                <span className="size-1.5 rounded-full bg-red-500" aria-hidden="true" />
                Offline
              </Badge>
            )}
            {health.simulation_mode === true && <Badge tone="yellow">Simulação ativa</Badge>}
            {health.simulation_mode === false && (
              <Badge tone="green">Simulação inativa</Badge>
            )}
            <button
              type="button"
              className={BTN_SECONDARY}
              onClick={() => void loadHealth()}
              disabled={healthLoading}
            >
              {healthLoading ? (
                <Spinner />
              ) : (
                <RefreshCw className="size-4" aria-hidden="true" />
              )}
              Verificar status
            </button>
          </div>
        </header>

        <nav
          role="tablist"
          aria-label="Seções do Elo Sales"
          className="mt-6 flex gap-1 overflow-x-auto border-b border-stroke-soft-200"
        >
          {TABS.map((item) => {
            const Icon = item.icon;
            const active = item.id === tab;
            return (
              <button
                key={item.id}
                type="button"
                role="tab"
                aria-selected={active}
                onClick={() => setTab(item.id)}
                className={cn(
                  "relative flex shrink-0 items-center gap-2 px-3 pb-3 pt-2 text-sm font-medium transition",
                  active
                    ? "text-text-strong-950"
                    : "text-text-sub-600 hover:text-text-strong-950",
                )}
              >
                <Icon className="size-4" aria-hidden="true" />
                {item.label}
                {active && (
                  <span
                    className="absolute inset-x-2 bottom-0 h-0.5 rounded-full bg-primary-base"
                    aria-hidden="true"
                  />
                )}
              </button>
            );
          })}
        </nav>

        <div className="mt-5" role="tabpanel">
          {tab === "overview" && (
            <OverviewTab
              health={health}
              healthLoading={healthLoading}
              onRefreshHealth={loadHealth}
            />
          )}
          {tab === "config" && <ConfigTab />}
          {tab === "knowledge" && <KnowledgeTab />}
          {tab === "leads" && <LeadsTab />}
          {tab === "quotas" && <QuotasAuditTab />}
        </div>
      </div>
    </div>
  );
}

