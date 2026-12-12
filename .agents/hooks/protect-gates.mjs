#!/usr/bin/env node
// Antigravity PreToolUse guard blocking agent modifications to verification gates.
import fs from "node:fs";

const PROTECTED_PATTERNS = [
  /(^|[\\/])\.githooks([\\/]|$)/i,
  /(^|[\\/])\.github[\\/]workflows([\\/]|$)/i,
  /(^|[\\/])\.agents[\\/]hooks(\.json|[\\/]|$)/i,
];

const SHELL_WRITE_HINTS =
  /(>|>>|\b(tee|sed\s+-i|mv|rm|del|erase|ri|remove-item|set-content|add-content|out-file|chmod|attrib|icacls|cp|copy|copy-item|truncate|git\s+checkout\s+--|git\s+restore)\b)/i;

function isProtectedPath(value) {
  if (typeof value !== "string" || value.trim() === "") return false;
  return PROTECTED_PATTERNS.some((pattern) => pattern.test(value));
}

function collectStrings(node, out = []) {
  if (typeof node === "string") {
    out.push(node);
  } else if (Array.isArray(node)) {
    for (const item of node) collectStrings(item, out);
  } else if (node && typeof node === "object") {
    for (const val of Object.values(node)) collectStrings(val, out);
  }
  return out;
}

function main() {
  const raw = fs.readFileSync(0, "utf8");
  let payload;
  try {
    payload = JSON.parse(raw);
  } catch {
    process.stdout.write(JSON.stringify({ decision: "allow" }));
    return;
  }

  const toolCall = payload?.toolCall ?? {};
  const toolName = String(toolCall.name ?? "").toLowerCase();
  const args = toolCall.args ?? {};

  const isFileMutator = [
    "write_file",
    "edit_file",
    "write_to_file",
    "replace_file_content",
    "multi_replace_file_content",
  ].includes(toolName);

  if (isFileMutator) {
    const candidatePaths = [args.Path, args.path, args.TargetFile, args.targetFile].filter(
      Boolean,
    );
    if (candidatePaths.some(isProtectedPath)) {
      process.stdout.write(
        JSON.stringify({
          decision: "deny",
          reason:
            "Non-bypassable verification gate: agents cannot modify .githooks/, .github/workflows/, or .agents/hooks*.",
        }),
      );
      return;
    }
  }

  if (toolName === "run_command") {
    const cmd = String(args.CommandLine ?? args.commandLine ?? "");
    const touchesProtected = isProtectedPath(cmd);
    const bypassesHooks = /\bgit\s+(commit|push)\b.*--no-verify\b/i.test(cmd);
    if (bypassesHooks) {
      process.stdout.write(
        JSON.stringify({
          decision: "deny",
          reason: "Non-bypassable verification gate: --no-verify is forbidden.",
        }),
      );
      return;
    }
    if (touchesProtected && SHELL_WRITE_HINTS.test(cmd)) {
      process.stdout.write(
        JSON.stringify({
          decision: "deny",
          reason:
            "Non-bypassable verification gate: shell commands cannot modify or delete .githooks/, .github/workflows/, or .agents/hooks*.",
        }),
      );
      return;
    }
  }

  // Defensive check for any nested path references on unknown mutating tools.
  if (isFileMutator && collectStrings(args).some(isProtectedPath)) {
    process.stdout.write(
      JSON.stringify({
        decision: "deny",
        reason: "Non-bypassable verification gate: protected path detected in write operation.",
      }),
    );
    return;
  }

  process.stdout.write(JSON.stringify({ decision: "allow" }));
}

main();
