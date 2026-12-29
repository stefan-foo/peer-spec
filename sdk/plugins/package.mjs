#!/usr/bin/env node
// Packages a Peer Spec extension folder into a .zip.
//
//   node sdk/plugins/package.mjs <plugin-folder> [out.zip]
//
// Validates plugin.toml and the package against the rules Peer Spec applies when it installs one
// (crates/peer-spec-core/src/plugins/manifest.rs and package.rs are the authority), refuses symlinks and packages over
// the limits, then writes a zip with plugin.toml at its root. Uses only Node's built-in modules. Exit status is
// non-zero when anything is wrong; nothing is written in that case.

import { createHash } from "node:crypto";
import { lstatSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, relative, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { deflateRawSync } from "node:zlib";

const MAX_ZIP_BYTES = 32 * 1024 * 1024;
const MAX_ENTRIES = 2000;
const MAX_UNCOMPRESSED_BYTES = 64 * 1024 * 1024;
const BUILT_IN_SUFFIXES = [".md", ".markdown", ".png", ".jpg", ".jpeg", ".gif", ".webp"];
const MAX_MANIFEST_BYTES = 64 * 1024;
const MAX_TEXT_CHARACTERS = 128;
const MAX_DESCRIPTION_CHARACTERS = 1024;
const MAX_SUFFIX_LENGTH = 64;
const ID_PATTERN = /^[a-z0-9][a-z0-9-]{0,63}$/;
// Each part is at most nine digits without a leading zero, as in the core.
const VERSION_PATTERN = /^(0|[1-9]\d{0,8})\.(0|[1-9]\d{0,8})\.(0|[1-9]\d{0,8})$/;
const SUFFIX_PATTERN = /^\.[a-z0-9._-]+$/;
const CONTROL_CHARACTER = /\p{Cc}/u;
const LONE_SURROGATE = /[\uD800-\uDBFF](?![\uDC00-\uDFFF])|(?<![\uD800-\uDBFF])[\uDC00-\uDFFF]/;
const TOP_LEVEL_KEYS = ["schema_version", "id", "name", "version", "publisher", "description", "kind"];
const VIEWER_KEYS = ["suffix", "entry", "requests", "preview_methods", "edits", "request_snapshots", "reveal_artifacts", "private_state", "import_label", "import_file", "import_entry"];
// As the core: valid request methods, at most 16, none twice.
const METHOD_PATTERN = /^[a-z][a-z0-9_.-]{0,63}$/;
const MAX_PREVIEW_METHODS = 16;
const VALIDATOR_KEYS = ["suffix"];
const AGENT_NOTE_KEYS = ["text"];
const MAX_AGENT_NOTE_CHARACTERS = 1000;
// The [program] keys, each `<os>-<arch>` as the core names this computer (std::env::consts).
const PROGRAM_SYSTEMS = ["windows-x86_64", "macos-aarch64", "linux-x86_64"];
// [[contributes.<point>]] arrays and [contributes.<point>] tables.
const ARRAY_POINTS = ["viewers", "validators", "commands"];
const TABLE_POINTS = ["agent_tools", "agent_notes"];

class PackageError extends Error {
  constructor(problems) {
    super(problems.join("\n"));
    this.problems = problems;
  }
}

// ---------------------------------------------------------------------------------------------------------------
// plugin.toml: the subset the manifest uses.

/**
 * Parses top-level `key = "string"` / `key = 123` / `key = true` / `key = ["a", "b"]` (a one-line array of strings) pairs, `[[contributes.<point>]]` array-of-tables
 * headers and the `[program]` and `[contributes.<point>]` table headers. Comments (`#`) and blank lines are skipped.
 * Anything else is refused with its line number. Returns `{ top, tables }` where `tables` is a list of
 * `{ name, array, line, values }`: `name` is the header (`program` or `contributes.<point>`), `array` whether it was
 * written `[[...]]`.
 */
export function parseManifest(text) {
  const problems = [];
  const top = new Map();
  const tables = [];
  let current = null;
  const lines = text.replace(/^﻿/, "").split(/\r\n|\n|\r/);
  lines.forEach((raw, index) => {
    const lineNumber = index + 1;
    const line = raw.trim();
    if (line === "" || line.startsWith("#")) return;
    const header = /^(\[\[?)([A-Za-z0-9_.-]+)(\]\]?)\s*(#.*)?$/.exec(line);
    if (header) {
      const array = header[1] === "[[";
      if (array !== (header[3] === "]]")) {
        problems.push(`plugin.toml line ${lineNumber}: unbalanced table header`);
        current = null;
        return;
      }
      const name = header[2];
      const parts = name.split(".");
      const known = name === "program" || (parts.length === 2 && parts[0] === "contributes");
      if (!known) {
        problems.push(`plugin.toml line ${lineNumber}: unknown table ${header[1]}${name}${header[3]}`);
        current = null;
        return;
      }
      if (!array && tables.some((table) => !table.array && table.name === name)) {
        problems.push(`plugin.toml line ${lineNumber}: the table [${name}] appears twice`);
        current = null;
        return;
      }
      current = { name, array, line: lineNumber, values: new Map() };
      tables.push(current);
      return;
    }
    if (line.startsWith("[")) {
      problems.push(`plugin.toml line ${lineNumber}: unsupported table header`);
      return;
    }
    const pair = /^([A-Za-z0-9_-]+)\s*=\s*(.*)$/.exec(line);
    if (!pair) {
      problems.push(`plugin.toml line ${lineNumber}: expected "key = value"`);
      return;
    }
    const [, key, rest] = pair;
    const value = parseValue(rest, lineNumber, problems);
    if (value === undefined) return;
    const target = current ? current.values : top;
    if (target.has(key)) {
      problems.push(`plugin.toml line ${lineNumber}: duplicate key "${key}"`);
      return;
    }
    target.set(key, value);
  });
  if (problems.length > 0) throw new PackageError(problems);
  return { top, tables };
}

function parseValue(rest, lineNumber, problems) {
  const text = rest.trim();
  if (text.startsWith("[")) {
    const array = /^\[((?:\s*"[^"\\]*"\s*(?:,\s*"[^"\\]*"\s*)*)?)\]\s*(#.*)?$/.exec(text);
    if (!array) {
      problems.push(`plugin.toml line ${lineNumber}: an array must be written on one line as ["a", "b"], with plain strings`);
      return undefined;
    }
    return [...array[1].matchAll(/"([^"]*)"/g)].map((item) => item[1]);
  }
  if (text.startsWith('"')) {
    let result = "";
    for (let i = 1; i < text.length; i++) {
      const c = text[i];
      if (c === '"') {
        const tail = text.slice(i + 1).trim();
        if (tail !== "" && !tail.startsWith("#")) {
          problems.push(`plugin.toml line ${lineNumber}: unexpected text after the string`);
          return undefined;
        }
        return result;
      }
      if (c !== "\\") {
        result += c;
        continue;
      }
      i++;
      const escapes = { '"': '"', "\\": "\\", n: "\n", t: "\t", r: "\r" };
      if (text[i] in escapes) {
        result += escapes[text[i]];
      } else if (text[i] === "u" && /^[0-9A-Fa-f]{4}$/.test(text.slice(i + 1, i + 5))) {
        const code = parseInt(text.slice(i + 1, i + 5), 16);
        if (code >= 0xd800 && code <= 0xdfff) {
          problems.push(`plugin.toml line ${lineNumber}: \\u escapes must be Unicode scalar values, not surrogates`);
          return undefined;
        }
        result += String.fromCharCode(code);
        i += 4;
      } else {
        problems.push(`plugin.toml line ${lineNumber}: unsupported escape in string`);
        return undefined;
      }
    }
    problems.push(`plugin.toml line ${lineNumber}: unterminated string`);
    return undefined;
  }
  const integer = /^(\d+)\s*(#.*)?$/.exec(text);
  if (integer) return Number(integer[1]);
  const boolean = /^(true|false)\s*(#.*)?$/.exec(text);
  if (boolean) return boolean[1] === "true";
  problems.push(`plugin.toml line ${lineNumber}: only strings, integers and true or false are supported`);
  return undefined;
}

// ---------------------------------------------------------------------------------------------------------------
// Manifest rules.

/**
 * Checks a package-relative path the way the core's entry-name rule does: UTF-8, forward slashes, nothing empty, `.`
 * or `..` between slashes, no absolute path, backslash, colon (drive prefix) or NUL, and nothing Windows cannot create
 * as a file name (a device name such as `con` or `aux.js`, one of `<>"|?*` or a control character, a trailing dot or
 * space).
 */
function pathProblem(path) {
  if (path === "") return "is empty";
  if (LONE_SURROGATE.test(path)) return "is not valid UTF-8";
  if (path.includes("\\")) return "contains a backslash";
  if (path.startsWith("/")) return "is absolute";
  if (path.includes(":")) return 'contains ":" (drive prefix)';
  if (path.includes("\0")) return "contains a NUL character";
  const parts = path.split("/");
  if (parts.some((part) => part === ".." || part === "." || part === "")) {
    return 'has an empty, "." or ".." part';
  }
  // eslint-disable-next-line no-control-regex
  if (parts.some((part) => /[<>"|?*\u0000-\u001f\u007f-\u009f]/.test(part))) {
    return 'contains one of <>"|?* or a control character';
  }
  if (parts.some((part) => /[. ]$/.test(part))) return "has a part ending in a dot or space";
  if (parts.some((part) => WINDOWS_DEVICE.test(part.split(".")[0].trimEnd()))) {
    return "uses a name Windows reserves for a device";
  }
  return null;
}

/** Windows device names, refused with or without an extension. */
const WINDOWS_DEVICE = /^(con|prn|aux|nul|com[1-9]|lpt[1-9])$/i;

/** Validates the parsed manifest; returns the normalized manifest or throws with every problem found. */
export function validateManifest(parsed, packagePaths) {
  const problems = [];
  const { top, tables } = parsed;
  for (const key of top.keys()) {
    if (!TOP_LEVEL_KEYS.includes(key)) problems.push(`unknown key "${key}"`);
  }
  // A text value is non-empty, at most `limit` characters (Unicode code points) and has no control characters.
  // For a value already known to be non-empty.
  const textProblem = (key, value, limit) => {
    if ([...value].length > limit) return `"${key}" is longer than ${limit} characters`;
    if (CONTROL_CHARACTER.test(value)) return `"${key}" contains control characters`;
    return null;
  };
  const requireString = (key, limit = null) => {
    const value = top.get(key);
    if (typeof value !== "string" || value.trim() === "") {
      problems.push(`"${key}" is required and must be a non-empty string`);
      return null;
    }
    const problem = limit === null ? null : textProblem(key, value, limit);
    if (problem) {
      problems.push(problem);
      return null;
    }
    return value;
  };

  if (!top.has("schema_version")) problems.push('"schema_version" is required');
  else if (top.get("schema_version") !== 1) problems.push(`schema_version ${top.get("schema_version")} is not supported (only 1)`);

  const id = requireString("id");
  if (id !== null && !ID_PATTERN.test(id)) problems.push(`id "${id}" must match ${ID_PATTERN.source}`);
  const name = requireString("name", MAX_TEXT_CHARACTERS);
  const version = requireString("version");
  if (version !== null && !VERSION_PATTERN.test(version)) problems.push(`version "${version}" must be major.minor.patch`);
  const publisher = requireString("publisher", MAX_TEXT_CHARACTERS);
  if (top.has("description")) {
    const description = top.get("description");
    if (typeof description !== "string") {
      problems.push('"description" must be a string when present');
    } else if (description.trim() === "") {
      problems.push('"description" is empty');
    } else {
      const problem = textProblem("description", description, MAX_DESCRIPTION_CHARACTERS);
      if (problem) problems.push(problem);
    }
  }
  const kind = requireString("kind");
  if (kind !== null && kind !== "view" && kind !== "program") {
    problems.push(`kind "${kind}" is not supported (only "view" or "program")`);
  }
  const isProgram = kind === "program";

  // Each table in its place: [program], [[contributes.viewers]], [[contributes.validators]],
  // [contributes.agent_tools] and [contributes.agent_notes].
  const unknownKeys = (table, known, place) => {
    for (const key of table.values.keys()) {
      if (!known.includes(key)) problems.push(`unknown key "${key}" in ${place} (line ${table.line})`);
    }
  };
  const viewerTables = [];
  const validatorTables = [];
  const commandTables = [];
  let programTable = null;
  let agentTools = null;
  let agentNotes = null;
  for (const table of tables) {
    if (table.name === "program") {
      if (table.array) problems.push(`program must be a [program] table (line ${table.line})`);
      else programTable = table;
      continue;
    }
    const point = table.name.slice("contributes.".length);
    if (ARRAY_POINTS.includes(point)) {
      if (!table.array) problems.push(`contributes.${point} must be written [[contributes.${point}]] (line ${table.line})`);
      else if (point === "viewers") viewerTables.push(table);
      else if (point === "validators") validatorTables.push(table);
      else commandTables.push(table);
    } else if (TABLE_POINTS.includes(point)) {
      if (table.array) problems.push(`contributes.${point} must be written [contributes.${point}] (line ${table.line})`);
      else if (point === "agent_tools") agentTools = table;
      else agentNotes = table;
    } else {
      problems.push(`unknown contribution point "contributes.${point}" (line ${table.line})`);
    }
  }
  if (kind !== null && !isProgram) {
    const programOnly =
      programTable !== null
        ? "program"
        : viewerTables.some((table) => table.values.get("requests") === true)
          ? "requests"
          : validatorTables.length > 0
            ? "contributes.validators"
            : agentTools !== null
              ? "contributes.agent_tools"
              : agentNotes !== null
                ? "contributes.agent_notes"
                : null;
    if (programOnly !== null) problems.push(`"${programOnly}" needs kind = "program"; a view extension has no program`);
  }

  let program = null;
  if (programTable !== null) {
    unknownKeys(programTable, [...PROGRAM_SYSTEMS, "request_mode"], "[program]");
    if (programTable.values.has("request_mode") && programTable.values.get("request_mode") !== "session") {
      problems.push('program.request_mode must be "session" when present');
    }
    const programs = [...programTable.values].filter(([system]) => PROGRAM_SYSTEMS.includes(system));
    if (programs.length === 0) {
      problems.push(`[program] needs a program for at least one of ${PROGRAM_SYSTEMS.join(", ")}`);
    }
    for (const [system, path] of programs) {
      if (typeof path !== "string") {
        problems.push(`program.${system} must be a path string`);
        continue;
      }
      const badPath = pathProblem(path);
      if (badPath) problems.push(`program.${system} "${path}" ${badPath}`);
    }
    program = Object.fromEntries(programs);
  } else if (isProgram) {
    problems.push("a program extension needs a [program] table naming its program");
  }

  const viewers = [];
  const seenSuffixes = new Set();
  for (const table of viewerTables) {
    unknownKeys(table, VIEWER_KEYS, "[[contributes.viewers]]");
    const suffix = table.values.get("suffix");
    const entry = table.values.get("entry");
    if (typeof suffix !== "string" || typeof entry !== "string") {
      problems.push(`[[contributes.viewers]] (line ${table.line}) needs string "suffix" and "entry"`);
      continue;
    }
    if (table.values.get("private_state") === true && (isProgram || table.values.get("request_snapshots") === true)) {
      problems.push("private_state needs a view extension without request_snapshots.");
    }
    if (table.values.has("private_state") && typeof table.values.get("private_state") !== "boolean") {
      problems.push(`"private_state" in [[contributes.viewers]] (line ${table.line}) must be true or false`);
    }
    if (["import_label", "import_file", "import_entry"].some((key) => table.values.has(key))) {
      const page = table.values.get("import_entry");
      if (typeof page !== "string" || pathProblem(page) || !page.toLowerCase().endsWith(".html") ||
          !packagePaths.includes(page) || viewerTables.some((v) => String(v.values.get("entry")).toLowerCase() === page.toLowerCase())) {
        problems.push("Declare import_entry as a separate packaged HTML page.");
      }
      const file = table.values.get("import_file");
      const label = table.values.get("import_label");
      if (typeof label !== "string" || !label.trim()) {
        problems.push("Declare a non-empty import_label and import_file together.");
      } else {
        const problem = textProblem("import_label", label, 64);
        if (problem) problems.push(problem);
      }
      if (typeof file !== "string" || !/^\.[a-z][a-z0-9_-]*\.json$/.test(suffix) ||
          !file.endsWith(suffix) || !/^[a-zA-Z0-9][a-zA-Z0-9_-]{0,63}$/.test(file.slice(0, -suffix.length)) ||
          /^(con|prn|aux|nul|com[0-9]|lpt[0-9])\./i.test(file) || pathProblem(file)) {
        problems.push("Use a single portable import_file with this viewer's .format.json suffix.");
      }
    }
    if (table.values.has("requests") && typeof table.values.get("requests") !== "boolean") {
      problems.push(`"requests" in [[contributes.viewers]] (line ${table.line}) must be true or false`);
    }
    if (table.values.has("request_snapshots") && typeof table.values.get("request_snapshots") !== "boolean") {
      problems.push(`"request_snapshots" in [[contributes.viewers]] (line ${table.line}) must be true or false`);
    }
    if (table.values.has("reveal_artifacts") && typeof table.values.get("reveal_artifacts") !== "boolean") {
      problems.push(`"reveal_artifacts" in [[contributes.viewers]] (line ${table.line}) must be true or false`);
    } else if (table.values.get("reveal_artifacts") === true && table.values.get("requests") !== true) {
      problems.push(`"reveal_artifacts" in [[contributes.viewers]] (line ${table.line}) needs requests = true`);
    }
    if (table.values.has("edits") && typeof table.values.get("edits") !== "boolean") {
      problems.push(`"edits" in [[contributes.viewers]] (line ${table.line}) must be true or false`);
    } else if (table.values.get("edits") === true && table.values.get("requests") !== true) {
      problems.push(`"edits" in [[contributes.viewers]] (line ${table.line}) needs requests = true`);
    }
    const previewMethods = table.values.get("preview_methods") ?? [];
    if (!Array.isArray(previewMethods)) {
      problems.push(`"preview_methods" in [[contributes.viewers]] (line ${table.line}) must be an array of strings`);
    } else if (previewMethods.length > 0 && table.values.get("requests") !== true) {
      problems.push(`"preview_methods" in [[contributes.viewers]] (line ${table.line}) needs requests = true`);
    } else if (previewMethods.length > MAX_PREVIEW_METHODS) {
      problems.push(`"preview_methods" in [[contributes.viewers]] (line ${table.line}) names more than ${MAX_PREVIEW_METHODS} methods`);
    } else {
      previewMethods.forEach((method, index) => {
        if (!METHOD_PATTERN.test(method)) {
          problems.push(`preview method "${method}" is not valid: use 1 to 64 lowercase letters, digits, dots, hyphens and underscores, starting with a letter`);
        } else if (previewMethods.indexOf(method) !== index) {
          problems.push(`preview method "${method}" is named twice`);
        }
      });
    }
    if (!SUFFIX_PATTERN.test(suffix) || suffix.length > MAX_SUFFIX_LENGTH || suffix.endsWith(".")) {
      problems.push(
        `suffix "${suffix}" must start with ".", use only lowercase letters, digits, ".", "-" and "_", ` +
          `be at most ${MAX_SUFFIX_LENGTH} characters and not end with "."`,
      );
    } else if (BUILT_IN_SUFFIXES.includes(suffix)) {
      problems.push(`suffix "${suffix}" is built in and cannot be claimed`);
    } else if (seenSuffixes.has(suffix)) {
      problems.push(`suffix "${suffix}" is claimed twice`);
    }
    seenSuffixes.add(suffix);
    const badPath = pathProblem(entry);
    if (badPath) problems.push(`entry "${entry}" ${badPath}`);
    else if (!entry.toLowerCase().endsWith(".html")) problems.push(`entry "${entry}" must be an .html file`);
    else if (!packagePaths.includes(entry)) problems.push(`entry "${entry}" does not exist in the package`);
    viewers.push({
      suffix,
      entry,
      requests: table.values.get("requests") === true,
      previewMethods: Array.isArray(previewMethods) ? previewMethods : [],
    });
  }
  if (!isProgram && viewers.length === 0 && problems.length === 0) {
    problems.push('a "view" extension needs at least one [[contributes.viewers]] table');
  }

  const validators = [];
  for (const table of validatorTables) {
    unknownKeys(table, VALIDATOR_KEYS, "[[contributes.validators]]");
    const suffix = table.values.get("suffix");
    if (typeof suffix !== "string") {
      problems.push(`[[contributes.validators]] (line ${table.line}) needs a string "suffix"`);
    } else if (!viewers.some((viewer) => viewer.suffix === suffix)) {
      problems.push(`validator suffix "${suffix}" is not claimed by a viewer of this extension`);
    } else if (validators.includes(suffix)) {
      problems.push(`suffix "${suffix}" is validated twice`);
    } else {
      validators.push(suffix);
    }
  }
  if (agentTools !== null) unknownKeys(agentTools, [], "[contributes.agent_tools]");
  let agentNote = null;
  if (agentNotes !== null) {
    unknownKeys(agentNotes, AGENT_NOTE_KEYS, "[contributes.agent_notes]");
    const text = agentNotes.values.get("text");
    if (typeof text !== "string" || text.trim() === "") {
      problems.push('[contributes.agent_notes] needs a non-empty string "text"');
    } else {
      const problem = textProblem("contributes.agent_notes.text", text, MAX_AGENT_NOTE_CHARACTERS);
      if (problem) problems.push(problem);
      else agentNote = text;
    }
  }

  const commands = [];
  const names = new Set();
  for (const table of commandTables) {
    unknownKeys(table, ["name", "description", "instructions"], "[[contributes.commands]]");
    const name = table.values.get("name");
    const description = table.values.get("description");
    const instructions = table.values.get("instructions");
    if (typeof name !== "string" || !ID_PATTERN.test(name)) {
      problems.push("contributes.commands.name must use 1 to 64 lowercase letters, digits and hyphens, starting with a letter or digit");
    } else if (names.has(name)) {
      problems.push(`command "${name}" is declared twice`);
    }
    names.add(name);
    for (const [field, value, limit] of [["description", description, MAX_DESCRIPTION_CHARACTERS], ["instructions", instructions, 8000]]) {
      if (typeof value !== "string" || value.trim() === "") problems.push(`contributes.commands.${field} needs a non-empty string`);
      else {
        const problem = textProblem(`contributes.commands.${field}`, value, limit);
        if (problem) problems.push(problem);
      }
    }
    commands.push({ name, description, instructions });
  }

  // Like the core, only this computer's program must be in the package; another system's is checked when the package
  // is installed there.
  const system = currentSystem();
  if (program !== null && typeof program[system] === "string" && !pathProblem(program[system])) {
    if (!packagePaths.includes(program[system])) {
      problems.push(`the program ${program[system]} for this computer (${system}) does not exist in the package`);
    }
  }
  if (problems.length > 0) throw new PackageError(problems);
  return { id, name, version, publisher, viewers, program, validators, agentTools: agentTools !== null, agentNote, commands };
}

/** This computer's [program] key as the core names it (`std::env::consts::OS`-`ARCH`), such as `windows-x86_64`. */
export function currentSystem() {
  const os = { win32: "windows", darwin: "macos" }[process.platform] ?? process.platform;
  const arch = { x64: "x86_64", arm64: "aarch64" }[process.arch] ?? process.arch;
  return `${os}-${arch}`;
}

// ---------------------------------------------------------------------------------------------------------------
// Folder walk and zip writer.

/** Lists every file in the folder as `{ name, file }`, refusing symlinks and over-limit packages. */
function collectFiles(folder) {
  const found = [];
  const problems = [];
  const lowercased = new Map();
  let total = 0;
  const walk = (directory) => {
    for (const child of readdirSync(directory).sort()) {
      const full = join(directory, child);
      const name = relative(folder, full).split(sep).join("/");
      const stat = lstatSync(full);
      if (stat.isSymbolicLink()) {
        problems.push(`"${name}" is a symlink, which packages cannot contain`);
      } else if (stat.isDirectory()) {
        walk(full);
      } else if (stat.isFile()) {
        const badPath = pathProblem(name);
        if (badPath) problems.push(`path "${name}" ${badPath}`);
        // The core refuses two entries whose names differ only by case, since they collide on some file systems.
        const sameName = lowercased.get(name.toLowerCase());
        if (sameName !== undefined) problems.push(`"${sameName}" and "${name}" differ only by case`);
        else lowercased.set(name.toLowerCase(), name);
        total += stat.size;
        found.push({ name, file: full, size: stat.size });
      } else {
        problems.push(`"${name}" is not a regular file`);
      }
    }
  };
  walk(folder);
  if (found.length > MAX_ENTRIES) problems.push(`${found.length} files exceed the limit of ${MAX_ENTRIES}`);
  if (total > MAX_UNCOMPRESSED_BYTES) problems.push(`${total} bytes uncompressed exceed the limit of ${MAX_UNCOMPRESSED_BYTES}`);
  if (problems.length > 0) throw new PackageError(problems);
  return found;
}

const CRC_TABLE = (() => {
  const table = new Uint32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    table[n] = c >>> 0;
  }
  return table;
})();

function crc32(buffer) {
  let c = 0xffffffff;
  for (const byte of buffer) c = CRC_TABLE[(c ^ byte) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}

// Fixed timestamp (1980-01-01 00:00) so the same folder always gives the same zip and checksum.
const DOS_TIME = 0;
// Year 0 since 1980 (bits 9-15), month 1 (bits 5-8), day 1 (bits 0-4).
const DOS_DATE = 33;

/** Builds a zip (deflate, local headers, central directory, end record) from `{ name, data }` entries. */
export function buildZip(entries) {
  const chunks = [];
  const central = [];
  let offset = 0;
  for (const { name, data } of entries) {
    const nameBytes = Buffer.from(name, "utf8");
    const flags = nameBytes.length === name.length ? 0 : 0x0800; // bit 11: UTF-8 name
    const compressed = deflateRawSync(data);
    const crc = crc32(data);

    const local = Buffer.alloc(30);
    local.writeUInt32LE(0x04034b50, 0);
    local.writeUInt16LE(20, 4); // version needed
    local.writeUInt16LE(flags, 6);
    local.writeUInt16LE(8, 8); // deflate
    local.writeUInt16LE(DOS_TIME, 10);
    local.writeUInt16LE(DOS_DATE, 12);
    local.writeUInt32LE(crc, 14);
    local.writeUInt32LE(compressed.length, 18);
    local.writeUInt32LE(data.length, 22);
    local.writeUInt16LE(nameBytes.length, 26);
    local.writeUInt16LE(0, 28);
    chunks.push(local, nameBytes, compressed);

    const header = Buffer.alloc(46);
    header.writeUInt32LE(0x02014b50, 0);
    header.writeUInt16LE(20, 4); // version made by
    header.writeUInt16LE(20, 6); // version needed
    header.writeUInt16LE(flags, 8);
    header.writeUInt16LE(8, 10);
    header.writeUInt16LE(DOS_TIME, 12);
    header.writeUInt16LE(DOS_DATE, 14);
    header.writeUInt32LE(crc, 16);
    header.writeUInt32LE(compressed.length, 20);
    header.writeUInt32LE(data.length, 24);
    header.writeUInt16LE(nameBytes.length, 28);
    header.writeUInt32LE(offset, 42);
    central.push(header, nameBytes);

    offset += local.length + nameBytes.length + compressed.length;
  }
  const centralBytes = Buffer.concat(central);
  const end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50, 0);
  end.writeUInt16LE(entries.length, 8);
  end.writeUInt16LE(entries.length, 10);
  end.writeUInt32LE(centralBytes.length, 12);
  end.writeUInt32LE(offset, 16);
  return Buffer.concat([...chunks, centralBytes, end]);
}

// ---------------------------------------------------------------------------------------------------------------

function packageFolder(folderArgument, outArgument) {
  const folder = resolve(folderArgument);
  let stat;
  try {
    stat = lstatSync(folder);
  } catch {
    throw new PackageError([`"${folderArgument}" does not exist`]);
  }
  if (!stat.isDirectory()) throw new PackageError([`"${folderArgument}" is not a folder`]);

  const files = collectFiles(folder);
  const manifestFile = files.find((f) => f.name === "plugin.toml");
  if (!manifestFile) throw new PackageError(["plugin.toml is missing at the root of the folder"]);
  if (manifestFile.size > MAX_MANIFEST_BYTES) {
    throw new PackageError([`plugin.toml is larger than ${MAX_MANIFEST_BYTES / 1024} KiB`]);
  }
  let manifestText;
  try {
    manifestText = new TextDecoder("utf-8", { fatal: true }).decode(readFileSync(manifestFile.file));
  } catch {
    throw new PackageError(["plugin.toml cannot be read as UTF-8 text"]);
  }
  const manifest = validateManifest(parseManifest(manifestText), files.map((f) => f.name));
  // Another system's program is checked only when the package is installed there, as the core does.
  for (const [system, path] of Object.entries(manifest.program ?? {})) {
    if (system !== currentSystem() && !files.some((f) => f.name === path)) {
      console.warn(`warning: ${path} (the program for ${system}) is not in the package, so ${system} refuses to install it`);
    }
  }

  const output = resolve(outArgument ?? join(folder, "..", `${manifest.id}-${manifest.version}.zip`));
  if (output === folder || output.startsWith(folder + sep)) {
    throw new PackageError(["the output file must be outside the plugin folder"]);
  }

  // SDK files an extension copies into its package; a differing copy is warned about, not refused.
  const sdkFolder = dirname(fileURLToPath(import.meta.url));
  const sdkCopies = new Map(["viewer.js", "peer-spec.css"].map((name) => [name, readFileSync(join(sdkFolder, name))]));
  const entries = files.map(({ name, file }) => ({ name, data: readFileSync(file) }));
  // plugin.toml first, so it is easy to find at the start of the archive.
  entries.sort((a, b) => (a.name === "plugin.toml" ? -1 : b.name === "plugin.toml" ? 1 : 0));
  for (const entry of entries) {
    const base = entry.name.split("/").pop();
    if (sdkCopies.has(base) && !entry.data.equals(sdkCopies.get(base))) {
      console.warn(`warning: ${entry.name} differs from sdk/plugins/${base}; copy the SDK file if that is not intended`);
    }
  }

  const zip = buildZip(entries);
  if (zip.length > MAX_ZIP_BYTES) throw new PackageError([`the zip is ${zip.length} bytes, over the limit of ${MAX_ZIP_BYTES}`]);
  writeFileSync(output, zip);
  return { output, checksum: createHash("sha256").update(zip).digest("hex") };
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [folder, out, ...extra] = process.argv.slice(2);
  if (!folder || extra.length > 0) {
    console.error("usage: node sdk/plugins/package.mjs <plugin-folder> [out.zip]");
    process.exit(2);
  }
  try {
    const result = packageFolder(folder, out);
    console.log(result.output);
    console.log(`sha256 ${result.checksum}`);
  } catch (error) {
    if (!(error instanceof PackageError)) throw error;
    console.error(`cannot package "${folder}":`);
    for (const problem of error.problems) console.error(`  - ${problem}`);
    process.exit(1);
  }
}
