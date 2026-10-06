// Generates renderer markup shaped like the core's (crates/peer-spec-core/src/reader.rs): every text run is a
// <span data-ps-source>, code blocks are <pre data-ps-source><code class="language-x">, headings carry an
// offset id and a trailing slug span. Deterministic.
let seed = 42;
const random = () => ((seed = (seed * 1103515245 + 12345) & 0x7fffffff) / 0x7fffffff);
const words = "specification renderer document heading anchor discussion selection source span diagram table code highlight scroll viewport frame host core module lane persistence journal recovery digest catalog watch provider agent proposal review accept reject revision baseline schema version upgrade".split(" ");
const sentence = n => Array.from({ length: n }, () => words[Math.floor(random() * words.length)]).join(" ");
const escape = s => s.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;");

export function generate({ sections = 400, diagrams = 50 } = {}) {
  let span = 0;
  let offset = 0;
  let markdownBytes = 0;
  const out = [];
  const text = t => { markdownBytes += t.length; return `<span data-ps-source="${span++}">${escape(t)}</span>`; };
  const code = t => { markdownBytes += t.length + 2; return `<code data-ps-source="${span++}">${escape(t)}</code>`; };
  const heading = (level, title) => {
    offset += 200;
    const slug = title.toLowerCase().replace(/[^a-z0-9]+/g, "-");
    out.push(`<h${level} id="h-${offset}">${text(title)}<span id="md-${slug}-${offset}"></span></h${level}>\n`);
  };
  const diagramEvery = Math.max(1, Math.floor(sections / diagrams));
  let diagramCount = 0;
  out.push(`<h1 id="h-0">${text("Large synthetic specification")}<span id="md-large"></span></h1>\n`);
  for (let s = 0; s < sections; s++) {
    heading(2, `Section ${s} ${sentence(3)}`);
    for (let p = 0; p < 4; p++) {
      out.push(`<p>${text(sentence(25) + " ")}${code("Workbench::open")}${text(" " + sentence(30) + ".")}</p>\n`);
    }
    heading(3, `Details ${s}`);
    out.push("<ul>\n" + Array.from({ length: 5 }, () => `<li>${text(sentence(12) + " ")}${code("value")}</li>\n`).join("") + "</ul>\n");
    if (s % 3 === 0) {
      const head = "<thead><tr>" + Array.from({ length: 5 }, (_, c) => `<th>${text("Column " + c)}</th>`).join("") + "</tr></thead>";
      const rows = Array.from({ length: 30 }, () => "<tr>" + Array.from({ length: 5 }, () => `<td>${text(sentence(4))}</td>`).join("") + "</tr>").join("\n");
      out.push(`<table>${head}<tbody>\n${rows}</tbody></table>\n`);
    }
    if (s % 2 === 0) {
      const language = s % 10 === 0 ? "swift" : "rust";
      const lines = Array.from({ length: 25 }, (_, i) => language === "swift"
        ? `    let value${i}: Int = compute("${sentence(2)}", ${i}) // ${sentence(4)}`
        : `    let value${i}: u64 = compute("${sentence(2)}", ${i}); // ${sentence(4)}`).join("\n");
      const body = (language === "swift" ? "func example() {\n" : "fn example() {\n") + lines + "\n}\n";
      markdownBytes += body.length;
      out.push(`<pre data-ps-source="${span++}"><code class="language-${language}">${escape(body)}</code></pre>\n`);
    }
    if (s % diagramEvery === 0 && diagramCount < diagrams) {
      diagramCount++;
      const nodes = 6 + (s % 7);
      const definition = "flowchart TD\n" + Array.from({ length: nodes }, (_, i) =>
        `  N${i}[${words[(i + s) % words.length]} ${i}] --> N${i + 1}[${words[(i + s + 3) % words.length]} ${i + 1}]`).join("\n") + "\n";
      markdownBytes += definition.length;
      out.push(`<pre data-ps-source="${span++}"><code class="language-mermaid">${escape(definition)}</code></pre>\n`);
    }
  }
  return { markup: out.join(""), spans: span, markdownBytes, diagrams: diagramCount };
}

if (process.argv[1]?.endsWith("generate.mjs")) {
  const result = generate();
  console.log({ htmlBytes: result.markup.length, spans: result.spans, markdownBytes: result.markdownBytes, diagrams: result.diagrams });
}
