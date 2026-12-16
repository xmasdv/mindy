// Phone numbers for tel: and WhatsApp links. Pure: no store, no DOM.
// A number is kept as E.164 ("+5491112345678") or refused (null). National numbers take the default
// country from Settings (contacts-settings.json, `defaultCountry`, Argentina by default).
// Argentina follows WhatsApp's rule: a mobile is written +54 9 <area> <number>, with the "15" of a
// local mobile dropped; a landline is +54 <area> <number>.

/** Countries a default can be picked for, with their calling code. */
export const PHONE_COUNTRIES: Readonly<Record<string, string>> = {
  AR: "54",
  BO: "591",
  BR: "55",
  CL: "56",
  CO: "57",
  DE: "49",
  ES: "34",
  FR: "33",
  GB: "44",
  IT: "39",
  MX: "52",
  PE: "51",
  PY: "595",
  US: "1",
  UY: "598",
};

export const DEFAULT_PHONE_COUNTRY = "AR";

const E164 = /^\d{8,15}$/;

/** Normalises a phone as typed to E.164, or null when it cannot be a number. */
export function normalizePhone(raw: string, country: string = DEFAULT_PHONE_COUNTRY): string | null {
  const code = PHONE_COUNTRIES[country];
  if (!code) return null;
  const text = raw.trim();
  const international = text.startsWith("+") || text.startsWith("00");
  // "00" is the international prefix of a typed number, not a digit of it.
  const typed = text.replace(/\D/g, "");
  const digits = text.startsWith("00") ? typed.slice(2) : typed;
  if (!digits) return null;
  if (country === "AR") return normalizeArgentina(digits, international);
  if (international) return E164.test(digits) ? `+${digits}` : null;
  const national = digits.replace(/^0+/, "");
  return E164.test(code + national) ? `+${code}${national}` : null;
}

/** Argentina. An international number that is not +54 is kept as typed; +54 and national numbers are read here. */
function normalizeArgentina(digits: string, international: boolean): string | null {
  if (!international) return argentineNumber(digits.replace(/^0+/, ""));
  if (!digits.startsWith("54")) return E164.test(digits) ? `+${digits}` : null;
  return argentineNumber(digits.slice(2));
}

/** The digits after the country code (or the national digits), with the WhatsApp rule for mobiles. */
function argentineNumber(rest: string): string | null {
  // Already +54 9 ... (a mobile with its 9): 11 digits starting with 9.
  if (rest.length === 11 && rest.startsWith("9")) return E164.test(`54${rest}`) ? `+54${rest}` : null;
  // Local mobile with the 15 after the area code (011 15 1234-5678): 12 digits, 15 at area length 2, 3 or 4.
  if (rest.length === 12) {
    for (const area of [2, 3, 4]) {
      if (rest.slice(area, area + 2) === "15") return `+549${rest.slice(0, area)}${rest.slice(area + 2)}`;
    }
  }
  // A landline (10 digits).
  return E164.test(`54${rest}`) ? `+54${rest}` : null;
}

/** The wa.me link for a normalised number (digits only, as WhatsApp wants). */
export function whatsappUrl(e164: string): string {
  return `https://wa.me/${e164.replace(/\D/g, "")}`;
}

/** The tel: link for a normalised number. */
export function telUrl(e164: string): string {
  return `tel:${e164}`;
}

/**
 * A number as people read it, for display only (the links keep E.164): "+54 9 11 4444-0199" for an Argentine
 * mobile, "+54 11 4444-0199" for a landline, "+34 612 345 678" elsewhere (digits in blocks of three, a short
 * last block joins the one before). Text that is not a number is shown as typed.
 */
export function displayPhone(raw: string, country: string = DEFAULT_PHONE_COUNTRY): string {
  const e164 = normalizePhone(raw, country);
  if (!e164) return raw.trim();
  if (e164.startsWith("+54")) return displayArgentina(e164.slice(3));
  const code = Object.values(PHONE_COUNTRIES).find((c) => e164.startsWith(`+${c}`));
  const rest = code ? e164.slice(code.length + 1) : e164.slice(1);
  return `+${code ?? ""} ${groupDigits(rest)}`.trim();
}

/** Argentina: area code (two digits for Buenos Aires, otherwise three), then the subscriber number split with a dash. */
function displayArgentina(rest: string): string {
  const mobile = rest.startsWith("9");
  const digits = mobile ? rest.slice(1) : rest;
  const area = digits.startsWith("11") ? 2 : 3;
  const subscriber = digits.slice(area);
  const split = subscriber.length > 4 ? `${subscriber.slice(0, -4)}-${subscriber.slice(-4)}` : subscriber;
  return `+54 ${mobile ? "9 " : ""}${digits.slice(0, area)} ${split}`;
}

function groupDigits(digits: string): string {
  const blocks: string[] = [];
  for (let i = 0; i < digits.length; i += 3) blocks.push(digits.slice(i, i + 3));
  if (blocks.length > 1 && blocks[blocks.length - 1].length < 3) {
    const last = blocks.pop() ?? "";
    blocks[blocks.length - 1] += last;
  }
  return blocks.join(" ");
}
