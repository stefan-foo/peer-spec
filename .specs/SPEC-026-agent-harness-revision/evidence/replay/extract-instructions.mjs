// Extracts the stable instructions text verbatim from design.md ("Stable instructions" code block).
// Usage: node extract-instructions.mjs > instructions-026.txt
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
const HERE = path.dirname(fileURLToPath(import.meta.url));
const design = fs.readFileSync(path.join(HERE, "../../design.md"), "utf8");
const section = design.slice(design.indexOf("## Stable instructions"));
const m = section.match(/```text\n([\s\S]*?)\n```/);
if (!m) throw new Error("code block not found");
process.stdout.write(m[1]);
