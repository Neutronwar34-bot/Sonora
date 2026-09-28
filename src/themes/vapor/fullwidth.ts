// Full-width text (U+FF01–U+FF5E) for Vaporwave headings: "sonora" → "ｓｏｎｏｒａ".
// Only for decoration: readable text and `aria-label` keep the original.

const memo = new Map<string, string>();
const MEMO_LIMIT = 500;

/** ASCII `!`…`~` shift to their full-width forms; spaces become ideographic spaces. */
export function toFullWidth(text: string): string {
  const hit = memo.get(text);
  if (hit !== undefined) return hit;
  let out = "";
  for (const ch of text) {
    const code = ch.codePointAt(0) ?? 0;
    if (code >= 0x21 && code <= 0x7e) out += String.fromCodePoint(code + 0xfee0);
    else if (ch === " ") out += "　";
    else out += ch;
  }
  if (memo.size >= MEMO_LIMIT) memo.clear();
  memo.set(text, out);
  return out;
}
