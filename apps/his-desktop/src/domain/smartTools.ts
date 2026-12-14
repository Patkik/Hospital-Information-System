export interface SmartLinkContext {
  fullName: string;
  ageYears: number;
  mrn: string;
  latestVitals: string;
  allergies: readonly string[];
}

export const DEFAULT_SMART_PHRASES: Record<string, string> = {
  ".cap_progress":
    "CAP Progress (@NAME@, @AGE@y, @MRN@): Vitals @VITALS@. Continue IV cefTRIAXone; follow-up in *** days.",
  ".sepsis_note":
    "Sepsis Evaluation (@NAME@, @MRN@): Allergies @ALLERGIES@. Time Zero bundles reviewed; lactate trending ***.",
  ".discharge_avs":
    "Discharge AVS (@NAME@): Return to ER immediately if fever > 38.5C or SpO2 drops. Clinic follow-up in ***.",
};

export const SMART_LIST_OPTIONS: Record<string, readonly string[]> = {
  "Respiratory Status": [
    "afebrile / normotensive on room air",
    "weaning 2L NC O2 cleanly",
    "mild dyspnea, close monitoring",
  ],
  "Follow-Up Interval": ["3 days", "7 days", "14 days"],
};

function escapeRegex(raw: string): string {
  return raw.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

export function expandSmartTools(
  text: string,
  ctx: SmartLinkContext,
  phrases: Record<string, string> = DEFAULT_SMART_PHRASES,
): string {
  let out = text;
  for (const [dotKey, expansion] of Object.entries(phrases)) {
    const pattern = new RegExp(`(^|[\\s\\n(])${escapeRegex(dotKey)}(?=$|[\\s.,;:!?)\\n])`, "g");
    out = out.replace(pattern, (_m, prefix: string) => `${prefix}${expansion}`);
  }

  const replacements: Record<string, string> = {
    "@NAME@": ctx.fullName,
    "@AGE@": String(ctx.ageYears),
    "@MRN@": ctx.mrn,
    "@VITALS@": ctx.latestVitals,
    "@ALLERGIES@": ctx.allergies.length > 0 ? ctx.allergies.join("; ") : "NKDA",
  };

  for (const [token, value] of Object.entries(replacements)) {
    if (out.includes(token)) {
      out = out.split(token).join(value);
    }
  }
  return out;
}

export interface WildcardSpan {
  start: number;
  end: number;
}

export function findWildcardSpans(text: string): WildcardSpan[] {
  const spans: WildcardSpan[] = [];
  let idx = 0;
  while (idx <= text.length - 3) {
    const found = text.indexOf("***", idx);
    if (found === -1) break;
    spans.push({ start: found, end: found + 3 });
    idx = found + 3;
  }
  return spans;
}

export function replaceWildcardAt(
  text: string,
  selStart: number,
  selEnd: number,
  replacement: string,
): { text: string; cursorOffset: number } {
  const spans = findWildcardSpans(text);
  if (spans.length === 0) {
    const next = text.length > 0 ? `${text} ${replacement}` : replacement;
    return { text: next, cursorOffset: next.length };
  }
  const target =
    spans.find((s) => s.start === selStart && s.end === selEnd) ??
    spans.find((s) => s.start >= Math.max(0, selStart - 3)) ??
    spans[0];
  const nextText = text.slice(0, target.start) + replacement + text.slice(target.end);
  return { text: nextText, cursorOffset: target.start + replacement.length };
}

export function canSignClinicalNote(text: string): {
  allowed: boolean;
  unresolvedWildcards: number;
  reason: string;
} {
  const spans = findWildcardSpans(text);
  if (spans.length > 0) {
    return {
      allowed: false,
      unresolvedWildcards: spans.length,
      reason: `Blocked: ${spans.length} unresolved '***' wildcard(s) remain (first at offset ${spans[0].start}). Press F2 to jump.`,
    };
  }
  if (text.trim().length === 0) {
    return {
      allowed: false,
      unresolvedWildcards: 0,
      reason: "Clinical note body cannot be empty before signing.",
    };
  }
  return {
    allowed: true,
    unresolvedWildcards: 0,
    reason: "All SmartTool wildcards resolved; ready for legal signature.",
  };
}
