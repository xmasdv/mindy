/** Risk of saving an attachment, as reported by the backend (`attachment_risk`). */
export type AttachmentRisk =
  | { kind: "safe" }
  | { kind: "dangerous"; ext: string }
  | { kind: "doubleExtension"; shown: string; real: string };

export interface RiskWarning {
  title: { en: string; es: string };
  message: { en: string; es: string };
  confirm: { en: string; es: string };
}

/** The warning to show before saving, or null when the file needs none. */
export function riskWarning(risk: AttachmentRisk): RiskWarning | null {
  if (risk.kind === "safe") return null;
  const title = { en: "This file may be dangerous", es: "Este archivo puede ser peligroso" };
  const confirm = { en: "Save anyway", es: "Guardar igual" };
  if (risk.kind === "doubleExtension") {
    return {
      title,
      confirm,
      message: {
        en: `It looks like a .${risk.shown} but is actually a .${risk.real}. Only save it if you trust the sender.`,
        es: `Parece un .${risk.shown} pero en realidad es un .${risk.real}. Guárdalo solo si confías en quien lo envía.`,
      },
    };
  }
  return {
    title,
    confirm,
    message: {
      en: `This is a .${risk.ext} file, a type that can run code on your computer. Only save it if you trust the sender.`,
      es: `Es un archivo .${risk.ext}, un tipo que puede ejecutar código en tu equipo. Guárdalo solo si confías en quien lo envía.`,
    },
  };
}

/** Name shown in the chip: no bidi/format or control characters (they can fake an extension). */
export function displayAttachmentName(name: string): string {
  return name.replace(/[\p{Cf}\p{Cc}]/gu, "").trim();
}

/** Frontend mirror used by the browser mock only; the real classification is in Rust. */
export function classifyForMock(name: string): AttachmentRisk {
  const dangerous = ["exe", "scr", "com", "pif", "bat", "cmd", "ps1", "vbs", "js", "hta", "lnk", "msi", "iso"];
  const docs = ["pdf", "doc", "docx", "xls", "xlsx", "jpg", "png", "txt", "zip"];
  const parts = displayAttachmentName(name).toLowerCase().split(".");
  const real = parts[parts.length - 1];
  if (parts.length < 2 || !dangerous.includes(real)) return { kind: "safe" };
  const shown = parts[parts.length - 2];
  if (parts.length >= 3 && docs.includes(shown)) return { kind: "doubleExtension", shown, real };
  return { kind: "dangerous", ext: real };
}
