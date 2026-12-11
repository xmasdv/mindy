/** Name shown in the chip: no bidi/format or control characters (they can fake an extension).
 *  Purely informational: the backend classifies the name chosen in the save dialog. */
export function displayAttachmentName(name: string): string {
  return name.replace(/[\p{Cf}\p{Cc}]/gu, "").trim();
}
