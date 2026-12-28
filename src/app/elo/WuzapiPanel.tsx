"use client";

import { useCallback, useEffect, useState } from "react";
import { Loader2, QrCode, RefreshCw, Smartphone, Unplug } from "lucide-react";

interface WuzapiStatus {
  configured: boolean;
  connected: boolean;
  logged_in: boolean;
  error?: string | null;
}

export function WuzapiPanel() {
  const [status, setStatus] = useState<WuzapiStatus | null>(null);
  const [qrCode, setQrCode] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [qrLoading, setQrLoading] = useState(false);
  const [message, setMessage] = useState<string | null>(null);

  const loadStatus = useCallback(async () => {
    setLoading(true);
    setMessage(null);
    try {
      const res = await fetch("/api/elo/whatsapp/wuzapi/status", {
        cache: "no-store",
      });
      const json = await res.json();
      if (!res.ok || !json.ok) {
        setStatus({
          configured: false,
          connected: false,
          logged_in: false,
          error: json?.error?.message || `HTTP ${res.status}`,
        });
        return;
      }
      setStatus({
        configured: Boolean(json.configured),
        connected: Boolean(json.connected),
        logged_in: Boolean(json.logged_in),
        error: json.error ?? null,
      });
      if (json.logged_in) {
        setQrCode(null);
      }
    } catch (err) {
      setStatus({
        configured: false,
        connected: false,
        logged_in: false,
        error: err instanceof Error ? err.message : "Erro ao consultar WuzAPI",
      });
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadStatus();
  }, [loadStatus]);

  async function handleGenerateQr() {
    setQrLoading(true);
    setMessage(null);
    try {
      const res = await fetch("/api/elo/whatsapp/wuzapi/qr", {
        method: "POST",
        cache: "no-store",
      });
      const json = await res.json();
      if (!res.ok || !json.ok) {
        setMessage(json?.error?.message || "Não foi possível gerar o QR Code.");
        return;
      }
      if (json.logged_in) {
        setQrCode(null);
        setMessage("WhatsApp já está conectado!");
      } else if (json.qr_code) {
        setQrCode(json.qr_code);
        setMessage("Escaneie o QR Code no WhatsApp → Aparelhos conectados.");
      } else {
        setMessage("Sessão conectando — clique novamente em alguns segundos.");
      }
      await loadStatus();
    } catch (err) {
      setMessage(err instanceof Error ? err.message : "Falha ao gerar QR Code.");
    } finally {
      setQrLoading(false);
    }
  }

  async function handleDisconnect() {
    setQrLoading(true);
    setMessage(null);
    try {
      const res = await fetch("/api/elo/whatsapp/wuzapi/disconnect", {
        method: "POST",
        cache: "no-store",
      });
      const json = await res.json();
      if (!res.ok || !json.ok) {
        setMessage(json?.error?.message || "Falha ao desconectar.");
        return;
      }
      setQrCode(null);
      setMessage("Sessão desconectada.");
      await loadStatus();
    } catch (err) {
      setMessage(err instanceof Error ? err.message : "Falha ao desconectar.");
    } finally {
      setQrLoading(false);
    }
  }

  const badge = status?.logged_in
    ? { label: "Conectado", cls: "bg-emerald-100 text-emerald-800" }
    : status?.connected
      ? { label: "Aguardando QR", cls: "bg-amber-100 text-amber-800" }
      : status?.configured
        ? { label: "Desconectado", cls: "bg-slate-100 text-slate-700" }
        : { label: "Não configurado", cls: "bg-red-100 text-red-700" };

  return (
    <div className="rounded-xl border border-stroke-soft-200 bg-bg-white-0 p-5 shadow-sm">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-2.5">
          <Smartphone className="h-5 w-5 text-primary-base" />
          <div>
            <h3 className="text-sm font-semibold text-text-strong-950">
              WhatsApp leve (WuzAPI / Go)
            </h3>
            <p className="text-xs text-text-sub-600">
              Conecte o número escaneando o QR Code direto por aqui.
            </p>
          </div>
        </div>
        <span className={`rounded-full px-2.5 py-1 text-xs font-medium ${badge.cls}`}>
          {loading ? "Verificando…" : badge.label}
        </span>
      </div>

      {status?.error && (
        <p className="mt-3 rounded-lg bg-red-50 px-3 py-2 text-xs text-red-700">
          {status.error}
        </p>
      )}
      {message && (
        <p className="mt-3 rounded-lg bg-bg-weak-50 px-3 py-2 text-xs text-text-strong-950">
          {message}
        </p>
      )}

      <div className="mt-4 flex flex-wrap items-center gap-2">
        <button
          type="button"
          onClick={() => void handleGenerateQr()}
          disabled={qrLoading || loading}
          className="inline-flex items-center justify-center gap-2 rounded-lg bg-primary-base px-3.5 py-2 text-sm font-medium text-white shadow-sm transition hover:bg-primary-dark disabled:opacity-50"
        >
          {qrLoading ? (
            <Loader2 className="h-4 w-4 animate-spin" />
          ) : (
            <QrCode className="h-4 w-4" />
          )}
          {status?.logged_in ? "Verificar sessão" : "Gerar QR Code"}
        </button>

        <button
          type="button"
          onClick={() => void loadStatus()}
          disabled={loading}
          className="inline-flex items-center justify-center gap-2 rounded-lg border border-stroke-soft-200 bg-bg-white-0 px-3.5 py-2 text-sm font-medium text-text-strong-950 transition hover:bg-bg-weak-50 disabled:opacity-50"
        >
          <RefreshCw className={`h-4 w-4 ${loading ? "animate-spin" : ""}`} />
          Atualizar
        </button>

        {status?.connected && (
          <button
            type="button"
            onClick={() => void handleDisconnect()}
            disabled={qrLoading}
            className="inline-flex items-center justify-center gap-2 rounded-lg border border-red-200 bg-bg-white-0 px-3.5 py-2 text-sm font-medium text-red-600 transition hover:bg-red-50 disabled:opacity-50"
          >
            <Unplug className="h-4 w-4" />
            Desconectar
          </button>
        )}
      </div>

      {qrCode && (
        <div className="mt-4 flex flex-col items-center rounded-lg border border-stroke-soft-200 bg-bg-weak-50 p-4">
          <img
            src={qrCode}
            alt="QR Code do WhatsApp (WuzAPI)"
            className="h-56 w-56 rounded-md bg-white p-2 shadow-sm"
          />
          <p className="mt-2 text-xs text-text-sub-600">
            Abra o WhatsApp no celular → Aparelhos conectados → Conectar aparelho.
          </p>
        </div>
      )}
    </div>
  );
}
