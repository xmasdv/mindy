// Special folders (Trash, Junk, Drafts, Sent, Archive): manual mapping helpers
// and the ask-and-retry flow used when an action needs a role nobody resolved.
import { tr } from "#lib/locale.svelte";
import type { Folder, SpecialFolders, SpecialRole } from "./types";

export const SPECIAL_ROLES: readonly SpecialRole[] = ["trash", "junk", "drafts", "sent", "archive"];

export function isSpecialRole(value: unknown): value is SpecialRole {
  return typeof value === "string" && (SPECIAL_ROLES as readonly string[]).includes(value);
}

/** Short role name, as shown in the dialog. */
export function roleLabel(role: SpecialRole): string {
  switch (role) {
    case "trash": return tr("Trash", "Papelera");
    case "junk": return tr("Junk", "Correo no deseado");
    case "drafts": return tr("Drafts", "Borradores");
    case "sent": return tr("Sent", "Enviados");
    case "archive": return tr("Archive", "Archivo");
  }
}

/** Why the user is asked, e.g. "No encontramos la Papelera de ana@x.com. Elegí cuál es." */
export function roleQuestion(role: SpecialRole, email: string): string {
  switch (role) {
    case "trash": return tr(`We could not find the Trash folder of ${email}. Choose which one it is.`, `No encontramos la Papelera de ${email}. Elegí cuál es.`);
    case "junk": return tr(`We could not find the Junk folder of ${email}. Choose which one it is.`, `No encontramos la carpeta de Correo no deseado de ${email}. Elegí cuál es.`);
    case "drafts": return tr(`We could not find the Drafts folder of ${email}. Choose which one it is.`, `No encontramos la carpeta de Borradores de ${email}. Elegí cuál es.`);
    case "sent": return tr(`We could not find the Sent folder of ${email}. Choose which one it is.`, `No encontramos la carpeta de Enviados de ${email}. Elegí cuál es.`);
    case "archive": return tr(`We could not find the Archive folder of ${email}. Choose which one it is.`, `No encontramos la carpeta de Archivo de ${email}. Elegí cuál es.`);
  }
}

/** The role named by a backend "special-folder-missing:<role>" error, or null for any other error. */
export function missingRole(error: unknown): SpecialRole | null {
  const text = error instanceof Error ? error.message : typeof error === "string" ? error : "";
  const match = /special-folder-missing:([a-z]+)/.exec(text);
  return match && isSpecialRole(match[1]) ? match[1] : null;
}

/** The user closed the "choose the folder" question: the action was not performed. */
export class RolePromptCancelled extends Error {
  readonly role: SpecialRole;
  constructor(role: SpecialRole) {
    super(tr(`Cancelled: no ${roleLabel(role)} folder was chosen.`, `Cancelado: no se eligió la carpeta de ${roleLabel(role)}.`));
    this.name = "RolePromptCancelled";
    this.role = role;
  }
}

/**
 * Runs an action; when the backend reports that a special folder is unresolved,
 * asks the user (`ask` resolves true once a folder was saved) and retries the
 * action exactly once. Cancelling throws {@link RolePromptCancelled}.
 */
export async function withRolePrompt<T>(run: () => Promise<T>, ask: (role: SpecialRole) => Promise<boolean>): Promise<T> {
  try {
    return await run();
  } catch (error) {
    const role = missingRole(error);
    if (!role) throw error;
    if (!(await ask(role))) throw new RolePromptCancelled(role);
    return await run();
  }
}

/** The folder carrying `role` (selectable), if any. */
export function folderForRole(folders: Folder[] | undefined, role: SpecialRole): Folder | undefined {
  return folders?.find((f) => f.role === role && f.selectable);
}

/**
 * Applies a manual mapping over a folder list the way the backend does
 * (manual > SPECIAL-USE > name): the chosen folder takes the role away from any
 * other one. Unknown, unselectable and INBOX targets are ignored.
 */
export function applyMapping(folders: Folder[], mapping: SpecialFolders): Folder[] {
  const next = folders.map((f) => ({ ...f }));
  for (const role of SPECIAL_ROLES) {
    const path = mapping[role];
    const target = path ? next.find((f) => f.path === path && f.selectable && f.role !== "inbox") : undefined;
    if (!target) continue;
    for (const f of next) if (f.role === role) f.role = null;
    target.role = role;
  }
  return next;
}

/** Folders a role may be mapped to: real, selectable and not the INBOX. */
export function mappableFolders(folders: Folder[]): Folder[] {
  return folders.filter((f) => f.selectable && f.role !== "inbox");
}

/** The mapping with `role` set to `path` ("" = automatic), keeping only chosen roles. */
export function withRole(mapping: SpecialFolders, role: SpecialRole, path: string): SpecialFolders {
  const next: SpecialFolders = { ...mapping };
  if (path) next[role] = path;
  else delete next[role];
  return next;
}

/** Folders chosen for more than one role: `[{ path, roles }]`. Such a mapping is never saved. */
export function duplicateChoices(mapping: SpecialFolders): { path: string; roles: SpecialRole[] }[] {
  const byPath = new Map<string, SpecialRole[]>();
  for (const role of SPECIAL_ROLES) {
    const path = mapping[role];
    if (path) byPath.set(path, [...(byPath.get(path) ?? []), role]);
  }
  return [...byPath].filter(([, roles]) => roles.length > 1).map(([path, roles]) => ({ path, roles }));
}

/** The inline message for the first duplicate, or null when every role has its own folder. */
export function duplicateError(mapping: SpecialFolders): string | null {
  const first = duplicateChoices(mapping)[0];
  if (!first) return null;
  const names = first.roles.map(roleLabel).join(", ");
  return tr(`“${first.path}” cannot be used for more than one role (${names}). Choose a different folder for each.`, `«${first.path}» no puede usarse para más de una función (${names}). Elegí una carpeta distinta para cada una.`);
}
