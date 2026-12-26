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

/* --------------------------------- Chat ----------------------------------- */

export interface SessionDto {
  id: string;
  title: string;
  modelId: string | null;
  status: "active" | "archived";
  parentSessionId: string | null;
  compactedInto: string | null;
  createdAt: string;
  updatedAt: string;
  messageCount: number;
  lastMessage: string | null;
  workDir: string | null;
}

export interface PartDto {
  id: string;
  kind: "text" | "reasoning" | "tool_call" | "tool_result";
  content: string;
  toolCallId: string | null;
  toolName: string | null;
  toolStatus: string | null;
}

export interface ChatMessageDto {
  id: string;
  sessionId: string;
  role: "user" | "assistant";
  createdAt: string;
  inputTokens: number | null;
  outputTokens: number | null;
  feedback: number | null;
  feedbackNote: string | null;
  parts: PartDto[];
}

export interface SendInput {
  sessionId: string;
  text?: string;
  regenerateFrom?: string | null;
}

export interface SendAck {
  sessionId: string;
  userMessageId: string | null;
  assistantMessageId: string;
}

export interface TodoItem {
  text: string;
  status: "pending" | "in_progress" | "done" | "cancelled";
}

export interface ActivityDto {
  id: string;
  sessionId: string | null;
  sessionTitle: string | null;
  ts: string;
  tool: string;
  argsJson: string;
  ok: boolean;
  summary: string;
  durationMs: number;
}

export interface ApprovalRequest {
  requestId: string;
  sessionId: string | null;
  action: string;
  target: string;
}

export interface ContextStatus {
  used: number;
  total: number;
  reservedOutput: number;
  /** "estimate" (tokenizer lokal) atau "usage" (angka asli dari provider). */
  source: string;
  blocked: boolean;
  percent: number;
  lastActualInput: number | null;
  modelId: string | null;
  encoding: string;
  messageCount: number;
  summaryTokens: number | null;
}

export interface CompactAck {
  oldSessionId: string;
  newSessionId: string;
  summaryTokens: number;
  steps: number;
}

/* --------------------------------- Memory --------------------------------- */

export type MemoryKind = "fact" | "preference" | "correction" | "project";

export interface MemoryDto {
  id: string;
  kind: MemoryKind;
  content: string;
  pinned: boolean;
  source: string;
  createdAt: string;
  updatedAt: string;
  lastUsedAt: string | null;
  useCount: number;
}

export interface MemoryInput {
  id?: string | null;
  kind: MemoryKind;
  content: string;
  pinned?: boolean | null;
}

export interface ProfileDto {
  body: string;
  updatedAt: string;
}

export interface ProfileVersionDto {
  id: number;
  body: string;
  reason: string;
  source: string;
  createdAt: string;
}

export interface EvalAck {
  profileChanged: boolean;
  memoriesSaved: number;
  profileReason: string | null;
  savedMemoryContents: string[];
  feedbackCount: number;
}

/** Penanda pesan pertama sesi lanjutan yang berisi ringkasan compact. */
export const COMPACT_PART_STATUS = "compact";
export const COMPACT_PART_NAME = "__compact_summary__";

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
