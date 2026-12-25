/** Tipe data yang dicerminkan dari backend Rust (serde camelCase). */

export type Protocol = "openai" | "anthropic";

export interface ModelDto {
  id: string;
  providerId: string;
  modelId: string;
  displayName: string;
  contextWindow: number;
  maxOutput: number;
  supportsVision: boolean;
  isDefault: boolean;
}

export interface ProviderDto {
  id: string;
  name: string;
  protocol: Protocol;
  baseUrl: string;
  apiKeyHint: string | null;
  hasApiKey: boolean;
  models: ModelDto[];
  createdAt: string;
  updatedAt: string;
}

export interface ModelInput {
  id?: string | null;
  modelId: string;
  displayName?: string | null;
  contextWindow: number;
  maxOutput: number;
  supportsVision?: boolean;
}

export interface ProviderInput {
  id?: string | null;
  name: string;
  protocol: Protocol;
  baseUrl: string;
  apiKey?: string | null;
  models: ModelInput[];
}

export interface ConnectionInput {
  providerId?: string | null;
  protocol: Protocol;
  baseUrl: string;
  apiKey?: string | null;
}

export interface TestInput extends ConnectionInput {
  modelId: string;
  maxOutput?: number | null;
}

export interface TestResult {
  latencyMs: number;
  reply: string;
}

export interface ProviderStatus {
  providerCount: number;
  hasProvider: boolean;
  modelCount: number;
  defaultModelId: string | null;
}

export interface AppErrorShape {
  code: string;
  message: string;
}

export const PROTOCOL_LABEL: Record<Protocol, string> = {
  openai: "OpenAI-compatible",
  anthropic: "Anthropic",
};

/** Format angka dengan pemisah ribuan Indonesia: 128000 -> "128.000". */
export function formatNumber(n: number): string {
  return n.toLocaleString("id-ID");
}

/** 128000 -> "128k", 8192 -> "8,2k", 204800 -> "205k" */
export function formatTokensShort(n: number): string {
  if (n < 1000) return String(n);
  const k = n / 1000;
  const rounded = k >= 100 ? Math.round(k) : Math.round(k * 10) / 10;
  return `${String(rounded).replace(".", ",")}k`;
}
