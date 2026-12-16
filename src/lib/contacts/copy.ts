// Copies a value (an address, a phone) to the clipboard, with a short confirmation or an error toast.
import { t } from "../i18n";
import { toasts } from "../toast.svelte";

export async function copyText(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    toasts.success(t("contacts.copied"));
    return true;
  } catch {
    toasts.error(t("contacts.copyFailed"));
    return false;
  }
}
