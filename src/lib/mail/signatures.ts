// Saved signatures and their per-account defaults (settings, not mail).
import { api } from "../api";
import { userMessage } from "../errors";
import { tr } from "#lib/locale.svelte";
import { toasts } from "../toast.svelte";
import { SIGNATURE_UNDO_SECONDS } from "../signatures";
import type { OptimizeSummary, SavedSignature, Signature, SignatureDefaultKind } from "../types";
import type { MailStore } from "../store.svelte";

/** Loads the saved signatures once; later calls reuse the result. */
export function ensureSignatures(s: MailStore): Promise<void> {
  s.signaturesLoading ??= loadSignatures(s);
  return s.signaturesLoading;
}

export async function loadSignatures(s: MailStore) {
  try {
    const data = await api.listSignatures();
    s.signatures = data.signatures;
    s.signatureDefaults = data.defaults;
    s.signatureReplyDefaults = data.replyDefaults ?? data.defaults;
  } catch (e) {
    s.signaturesLoading = null;
    toasts.error(tr(`Could not load signatures: ${userMessage(e)}`, `No se pudieron cargar las firmas: ${userMessage(e)}`));
  }
}

/** The account's default signature for a new message, or for a reply/forward. */
export function defaultSignature(s: MailStore, accountId: string, kind: SignatureDefaultKind = "new"): Signature | null {
  const id = (kind === "reply" ? s.signatureReplyDefaults : s.signatureDefaults)[accountId];
  return s.signatures.find((x) => x.id === id) ?? null;
}

/** Saves a signature. The result carries the canonical HTML (images embedded) and any image failures. */
export async function saveSignature(s: MailStore, signature: Signature, skipImages?: string[]): Promise<SavedSignature> {
  const result = await api.saveSignature(signature, skipImages);
  const saved: Signature = { id: result.id, name: result.name, html: result.html };
  const i = s.signatures.findIndex((x) => x.id === saved.id);
  if (i >= 0) s.signatures[i] = saved;
  else s.signatures.push(saved);
  return result;
}

/** Embeds and optimizes the images of every saved signature, then refreshes the list. */
export async function optimizeSignatures(s: MailStore): Promise<OptimizeSummary> {
  const summary = await api.optimizeSignatures();
  s.signatures = (await api.listSignatures()).signatures;
  return summary;
}

export async function deleteSignature(s: MailStore, id: string) {
  await api.deleteSignature(id);
  s.signatures = s.signatures.filter((x) => x.id !== id);
  for (const [accountId, signatureId] of Object.entries(s.signatureDefaults)) {
    if (signatureId === id) delete s.signatureDefaults[accountId];
  }
  for (const [accountId, signatureId] of Object.entries(s.signatureReplyDefaults)) {
    if (signatureId === id) delete s.signatureReplyDefaults[accountId];
  }
}

/**
 * Hides a signature and deletes it for real after the undo window, unless
 * the toast's Undo is used. Its defaults are cleared by the real delete.
 */
export function softDeleteSignature(s: MailStore, signature: Signature, seconds = SIGNATURE_UNDO_SECONDS) {
  const id = signature.id;
  if (s.pendingSignatureDeletes.includes(id)) return;
  s.pendingSignatureDeletes.push(id);
  const release = () => {
    s.pendingSignatureDeletes = s.pendingSignatureDeletes.filter((p) => p !== id);
  };
  // The timer is ours, not the toast's: dismissing the toast must not strand the delete.
  const timer = setTimeout(() => {
    deleteSignature(s, id).then(release, (e) => {
      release();
      toasts.error(tr(`Could not delete signature: ${userMessage(e)}`, `No se pudo eliminar la firma: ${userMessage(e)}`));
    });
  }, seconds * 1000);
  toasts.countdown(
    () => tr(`Deleted “${signature.name}”`, `Se eliminó “${signature.name}”`),
    seconds,
    { label: tr("Undo", "Deshacer"), run: () => { clearTimeout(timer); release(); } },
  );
}

export async function setDefaultSignature(s: MailStore, accountId: string, signatureId: string | null, kind: SignatureDefaultKind) {
  await api.setDefaultSignature(accountId, signatureId, kind);
  const map = kind === "reply" ? s.signatureReplyDefaults : s.signatureDefaults;
  if (signatureId) map[accountId] = signatureId;
  else delete map[accountId];
}
