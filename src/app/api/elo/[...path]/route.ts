import { NextRequest, NextResponse } from "next/server";
import {
  authContextErrorResponse,
  withOrgContext,
  type OrgContext,
} from "@/lib/auth/context";
import {
  eloCoreProxy,
  getEloStatus,
  isEloCoreError,
} from "@/lib/elo/client";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

const MAX_BODY_BYTES = 20 * 1024 * 1024;
const DEFAULT_PROXY_TIMEOUT_MS = 30_000;
const IMPORT_TIMEOUT_MS = 120_000;
const AGENT_TIMEOUT_MS = 60_000;

type RouteContext = {
  params: Promise<{ path?: string[] }>;
};

type RouteRule = {
  pattern: RegExp;
  methods: ReadonlySet<string>;
};

function methods(...values: string[]): ReadonlySet<string> {
  return new Set(values);
}

/**
 * Explicit allowlist of Elo Core `/api/v1/*` routes reachable from the browser.
 * Anything outside this list is never proxied.
 */
const ROUTE_RULES: readonly RouteRule[] = [
  { pattern: /^config$/, methods: methods("GET", "PUT") },
  { pattern: /^dashboard\/metrics$/, methods: methods("GET") },

  { pattern: /^knowledge$/, methods: methods("GET", "POST") },
  {
    pattern:
      /^knowledge\/[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$/,
    methods: methods("DELETE"),
  },

  { pattern: /^leads$/, methods: methods("GET", "POST") },
  {
    pattern:
      /^leads\/[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$/,
    methods: methods("GET"),
  },
  {
    pattern:
      /^leads\/[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}\/(qualify|optout)$/,
    methods: methods("POST"),
  },
  {
    pattern:
      /^leads\/[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}\/memory$/,
    methods: methods("GET"),
  },

  { pattern: /^prospecting\/brasilapi\/[0-9]{14}$/, methods: methods("GET") },
  { pattern: /^prospecting\/search$/, methods: methods("POST") },
  { pattern: /^prospecting\/import$/, methods: methods("POST") },
  { pattern: /^prospecting\/quotas$/, methods: methods("GET") },

  { pattern: /^agent\/tools$/, methods: methods("GET") },
  { pattern: /^agent\/run$/, methods: methods("POST") },
  { pattern: /^messages\/draft$/, methods: methods("POST") },
  { pattern: /^messages\/send$/, methods: methods("POST") },
  { pattern: /^followups$/, methods: methods("GET", "POST") },
  { pattern: /^whatsapp\/wuzapi\/status$/, methods: methods("GET") },
  { pattern: /^whatsapp\/wuzapi\/(qr|disconnect)$/, methods: methods("POST") },
];

function errorResponse(status: number, code: string, message: string): NextResponse {
  return NextResponse.json(
    { ok: false, error: { code, message } },
    { status, headers: { "cache-control": "no-store" } },
  );
}

function parseSegments(raw: string[] | undefined): string[] | null {
  if (!Array.isArray(raw) || raw.length === 0 || raw.length > 8) return null;
  const segments: string[] = [];
  for (const segment of raw) {
    if (typeof segment !== "string") return null;
    if (segment.length === 0 || segment.length > 120) return null;
    if (segment === "." || segment === "..") return null;
    if (!/^[A-Za-z0-9._~-]+$/.test(segment)) return null;
    segments.push(segment);
  }
  return segments;
}

function matchRoute(
  method: string,
  segments: string[],
): "allowed" | "method_not_allowed" | "not_allowed" {
  const joined = segments.join("/");
  let pathExists = false;
  for (const rule of ROUTE_RULES) {
    if (!rule.pattern.test(joined)) continue;
    pathExists = true;
    if (rule.methods.has(method)) return "allowed";
  }
  return pathExists ? "method_not_allowed" : "not_allowed";
}

function asRecord(value: unknown): Record<string, unknown> | null {
  return typeof value === "object" && value !== null && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null;
}

function parseJsonBody(buffer: ArrayBuffer | null): unknown {
  if (!buffer || buffer.byteLength === 0) return undefined;
  try {
    return JSON.parse(new TextDecoder().decode(buffer)) as unknown;
  } catch {
    return undefined;
  }
}

function sanitizeCoreErrorBody(
  body: unknown,
  fallbackMessage: string,
): { ok: false; error: { code: string; message: string } } {
  const record = asRecord(body);
  const rawError = record?.error;
  if (typeof rawError === "string" && rawError.trim()) {
    return {
      ok: false,
      error: { code: "elo_core_error", message: rawError.trim().slice(0, 500) },
    };
  }
  const nested = asRecord(rawError);
  if (nested) {
    const code =
      typeof nested.code === "string" && nested.code.trim()
        ? nested.code.trim().slice(0, 100)
        : "elo_core_error";
    const message =
      typeof nested.message === "string" && nested.message.trim()
        ? nested.message.trim().slice(0, 500)
        : fallbackMessage;
    return { ok: false, error: { code, message } };
  }
  return {
    ok: false,
    error: { code: "elo_core_error", message: fallbackMessage },
  };
}

async function handleHealth(ctx: OrgContext): Promise<NextResponse> {
  try {
    const status = await getEloStatus(ctx.organizationId);
    const simulation =
      typeof status.simulation_mode === "boolean" ? status.simulation_mode : null;
    const online = typeof status.online === "boolean" ? status.online : status.ok !== false;
    return NextResponse.json(
      {
        ok: true,
        online,
        simulation_mode: simulation,
        auto_send_enabled:
          typeof status.auto_send_enabled === "boolean"
            ? status.auto_send_enabled
            : null,
        ai_configured:
          typeof status.ai_configured === "boolean"
            ? status.ai_configured
            : null,
        worker_enabled:
          typeof status.worker_enabled === "boolean" ? status.worker_enabled : null,
        database_ok:
          typeof status.database_ok === "boolean" ? status.database_ok : null,
        version: typeof status.version === "string" ? status.version : null,
        checked_at: new Date().toISOString(),
      },
      { status: online ? 200 : 503, headers: { "cache-control": "no-store" } },
    );
  } catch (error) {
    const code = isEloCoreError(error) ? error.code : "elo_core_unavailable";
    const message =
      isEloCoreError(error) && error.offline
        ? error.message
        : isEloCoreError(error) && error.code === "ELO_CORE_AUTH_ERROR"
          ? "O servidor não conseguiu autenticar com o Elo Core."
          : "Não foi possível consultar o status do Elo Core.";
    console.error(
      "[api/elo/health] falha ao consultar o Elo Core:",
      isEloCoreError(error) ? error.code : error instanceof Error ? error.message : "erro desconhecido",
    );
    return NextResponse.json(
      {
        ok: false,
        online: false,
        error: { code, message, offline: true },
        checked_at: new Date().toISOString(),
      },
      { status: 503, headers: { "cache-control": "no-store" } },
    );
  }
}

async function proxyToCore(
  request: NextRequest,
  ctx: OrgContext,
  method: string,
  segments: string[],
): Promise<NextResponse> {
  let body: ArrayBuffer | undefined;
  if (method !== "GET" && method !== "DELETE" && method !== "HEAD") {
    const contentLength = Number(request.headers.get("content-length") ?? "0");
    if (Number.isFinite(contentLength) && contentLength > MAX_BODY_BYTES) {
      return errorResponse(
        413,
        "payload_too_large",
        "Arquivo ou payload muito grande (limite de 20 MB).",
      );
    }
    const buffer = await request.arrayBuffer();
    if (buffer.byteLength > MAX_BODY_BYTES) {
      return errorResponse(
        413,
        "payload_too_large",
        "Arquivo ou payload muito grande (limite de 20 MB).",
      );
    }
    if (buffer.byteLength > 0) body = buffer;
  }

  const headers = new Headers();
  const accept = request.headers.get("accept");
  if (accept) headers.set("Accept", accept);
  const contentType = request.headers.get("content-type");
  if (contentType) headers.set("Content-Type", contentType);

  const routePath = segments.join("/");
  const isImport = method === "POST" && routePath === "prospecting/import";
  const isLongRunning =
    method === "POST" &&
    (routePath === "agent/run" || routePath === "prospecting/search");
  const timeoutMs = isImport
    ? IMPORT_TIMEOUT_MS
    : isLongRunning
      ? AGENT_TIMEOUT_MS
      : DEFAULT_PROXY_TIMEOUT_MS;

  const upstream = await eloCoreProxy(ctx.organizationId, routePath, {
    method,
    query: request.nextUrl.search,
    headers,
    body,
    timeoutMs,
  });

  const upstreamContentType = upstream.headers.get("content-type") ?? "";
  const hasBody = upstream.status !== 204 && upstream.status !== 304;
  const payload = hasBody ? await upstream.arrayBuffer() : null;

  // Core authentication problems are a server-side configuration issue; never
  // echo them to the browser as an invitation to retry with other credentials.
  if (upstream.status === 401 || upstream.status === 403) {
    console.error(`[api/elo] Elo Core recusou a autenticação (status ${upstream.status})`);
    return errorResponse(
      502,
      "elo_core_auth_error",
      "O servidor não conseguiu autenticar com o Elo Core.",
    );
  }

  // Internal failures may carry database or upstream details; keep them server-side.
  if (upstream.status >= 500) {
    console.error(`[api/elo] Elo Core respondeu com erro ${upstream.status}`);
    return errorResponse(
      502,
      "elo_core_upstream_error",
      "O Elo Core encontrou um erro interno. Tente novamente em instantes.",
    );
  }

  if (!upstream.ok) {
    const fallback = `O Elo Core rejeitou a requisição (erro ${upstream.status}).`;
    const safeBody = sanitizeCoreErrorBody(parseJsonBody(payload), fallback);
    return NextResponse.json(safeBody, {
      status: upstream.status,
      headers: { "cache-control": "no-store" },
    });
  }

  const responseHeaders = new Headers({ "cache-control": "no-store" });
  responseHeaders.set(
    "content-type",
    upstreamContentType || "application/json; charset=utf-8",
  );
  const disposition = upstream.headers.get("content-disposition");
  if (disposition) responseHeaders.set("content-disposition", disposition);

  return new NextResponse(payload, {
    status: upstream.status,
    headers: responseHeaders,
  });
}

async function handleRequest(
  request: NextRequest,
  context: RouteContext,
  method: string,
): Promise<Response> {
  try {
    return await withOrgContext(request, async (ctx) => {
      const params = await context.params;
      const segments = parseSegments(params.path);
      if (!segments) {
        return errorResponse(400, "invalid_path", "Caminho Elo inválido.");
      }

      // /api/elo/health — summarized status only, never raw core output.
      if (segments.length === 1 && segments[0] === "health") {
        if (method !== "GET") {
          return errorResponse(405, "method_not_allowed", "Método não permitido.");
        }
        return handleHealth(ctx);
      }

      const match = matchRoute(method, segments);
      if (match === "not_allowed") {
        return errorResponse(404, "not_found", "Rota Elo não permitida.");
      }
      if (match === "method_not_allowed") {
        return errorResponse(
          405,
          "method_not_allowed",
          "Método não permitido para esta rota.",
        );
      }

      return proxyToCore(request, ctx, method, segments);
    });
  } catch (error) {
    const authResponse = authContextErrorResponse(error);
    if (authResponse) return authResponse;

    if (isEloCoreError(error)) {
      const status = error.status >= 400 && error.status <= 599 ? error.status : 503;
      return NextResponse.json(error.toJSON(), {
        status,
        headers: { "cache-control": "no-store" },
      });
    }

    console.error(
      "[api/elo] erro inesperado:",
      error instanceof Error ? error.message : "erro desconhecido",
    );
    return errorResponse(
      500,
      "internal_error",
      "Não foi possível processar a requisição.",
    );
  }
}

export async function GET(request: NextRequest, context: RouteContext): Promise<Response> {
  return handleRequest(request, context, "GET");
}

export async function POST(request: NextRequest, context: RouteContext): Promise<Response> {
  return handleRequest(request, context, "POST");
}

export async function PUT(request: NextRequest, context: RouteContext): Promise<Response> {
  return handleRequest(request, context, "PUT");
}

export async function PATCH(request: NextRequest, context: RouteContext): Promise<Response> {
  return handleRequest(request, context, "PATCH");
}

export async function DELETE(request: NextRequest, context: RouteContext): Promise<Response> {
  return handleRequest(request, context, "DELETE");
}
