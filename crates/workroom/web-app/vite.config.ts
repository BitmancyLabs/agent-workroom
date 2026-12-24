// Builds the page's React program into ../web/ui.js and ../web/ui.css, and two parts that the page fetches later
// (src/lib/later.ts): ../web/ui-pages.js, what a visit does not start with, and ../web/ui-graph.js, the workflow graph.
// Fixed names the Rust program embeds; another lazy import fails the build until it has a name here. git ignores
// what is built: two changes to the page would clash in it every time. `make web` and scripts/build_page.sh run this.
import { createHash } from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { defineConfig, type Plugin } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

// The licence of every package whose code is in ui.js, ui-pages.js, ui-graph.js or ui.css, written beside them as ui-licences.txt and served too.
function licences(): Plugin {
  return {
    name: "workroom-licences",
    generateBundle(_, bundle) {
      const dirs = new Set<string>();
      for (const out of Object.values(bundle)) {
        if (out.type !== "chunk") continue;
        for (const id of Object.keys(out.modules)) {
          const at = id.lastIndexOf("/node_modules/");
          if (at < 0) continue;
          const rest = id.slice(at + "/node_modules/".length).split("/");
          dirs.add(id.slice(0, at) + "/node_modules/" + rest.slice(0, rest[0].startsWith("@") ? 2 : 1).join("/"));
        }
      }
      const name = (dir: string) => dir.slice(dir.lastIndexOf("/node_modules/") + "/node_modules/".length);
      const parts = [...dirs].sort((a, b) => name(a).localeCompare(name(b), "en") || a.localeCompare(b, "en")).map((dir) => {
        const pkg = JSON.parse(fs.readFileSync(path.join(dir, "package.json"), "utf8"));
        const file = fs.readdirSync(dir).find((f) => /^(licen[cs]e|copying)(\.(md|txt))?$/i.test(f));
        const text = file ? fs.readFileSync(path.join(dir, file), "utf8").trim() : `${pkg.license} (the package carries no licence file)`;
        return `${pkg.name} ${pkg.version} (${pkg.license})\n\n${text}\n`;
      });
      this.emitFile({ type: "asset", fileName: "ui-licences.txt",
        source: `ui.js, ui-pages.js, ui-graph.js and ui.css hold code from these packages, each under the licence that follows its name.\n\n${parts.join("\n" + "-".repeat(72) + "\n\n")}` });
    },
  };
}

// What the page was built from and what was written, beside it as ui-source.txt: the SHA-256 and the path of every file, as
// `sha256sum` prints them, from the folder crates/workroom. By it the program's build (build.rs) and
// scripts/build_page.sh tell a page that is older than its source, or cut off while it was written. The source is read
// before the build, so a file edited during it leaves the page out of date; the list is written last of all.
// The sum of that list is in each file of the page as PAGE_SOURCE (src/lib/pageSource.ts).
const top = path.resolve(import.meta.dirname, "..");
const files = (dir: string): string[] => fs.readdirSync(path.join(top, dir), { withFileTypes: true }).flatMap((f) =>
  f.name === "node_modules" ? [] : f.isDirectory() ? files(`${dir}/${f.name}`) : f.isFile() ? [`${dir}/${f.name}`] : []);
const lines = (names: string[]) => names.map((f) => `${createHash("sha256").update(fs.readFileSync(path.join(top, f))).digest("hex")}  ${f}`);
// In an order of its own: a folder is not listed in the same one everywhere.
const read = lines([...files("web-app"), ...files("web/design")].sort());
function source(): Plugin {
  return {
    name: "workroom-source",
    writeBundle(_, bundle) {
      const name = (line: string) => Buffer.from(line.slice(66)); // behind the sum and two spaces
      const all = [...read, ...lines(Object.keys(bundle).map((f) => `web/${f}`))].sort((a, b) => Buffer.compare(name(a), name(b)));
      fs.writeFileSync(path.join(top, "web/ui-source.txt"), `${all.join("\n")}\n`);
    },
  };
}

// The name of each file beside ui.js: the graph's, and rolldown's own helpers, which it puts in ui.js when, as here, one
// lazy import shares them (the name is asked for and never written: \`make test-web\` fails on a file it does not know).
function lazyFile(c: { name: string }): string {
  if (c.name === "Graph") return "ui-graph.js";
  if (c.name === "registry") return "ui-pages.js";
  if (c.name === "rolldown-runtime") return "ui-runtime.js";
  throw new Error(`a lazy file the server does not serve: ${c.name}`);
}

// A file that failed to load is fetched again under another address (src/lib/later.ts). A late file that took something
// from another late file would ask for that one by its plain address, which failed, or run it a second time. So each takes
// what it shares from ui.js alone, which is always there: what the graph would share with the pages is in ui-graph.js
// once more, as its own copy (`?graph`). Only for modules that keep nothing between calls: two copies must not matter.
const COPIED = /\/(components\/workbench\/agent-avatar\.tsx|lib\/workflowModel\.ts|pages\/workflows\/layout\.ts|lucide-react\/dist\/esm\/(lucide-react|icons\/(lock|flag))\.m?js)$/;
const GRAPHS = /\/pages\/workflows\/(Graph|Flowing|arrows|moving)\.tsx?$|\?graph$/;
function alone(): Plugin {
  return {
    name: "workroom-late-files-alone",
    enforce: "pre",
    resolveId: {
      filter: { id: /agent-avatar|workflowModel|layout|lucide-react|icons\/(lock|flag)\./ },
      async handler(source, importer, options) {
        if (!importer || !GRAPHS.test(importer)) return null;
        const to = await this.resolve(source, importer.replace(/\?graph$/, ""), { ...options, skipSelf: true });
        return to && !to.external && COPIED.test(to.id) ? { ...to, id: `${to.id}?graph` } : to;
      },
    },
    generateBundle(_, bundle) {
      for (const out of Object.values(bundle)) {
        if (out.type !== "chunk" || out.isEntry) continue;
        const from = out.imports.filter((f) => f !== "ui.js");
        if (from.length) this.error(`${out.fileName} takes something from ${from.join(", ")}, and may take from ui.js alone: see COPIED in vite.config.ts`);
        // Fetched again it is read by these names, with nothing of the build between (src/lib/later.ts).
        if (!out.exports.includes("builtFrom")) this.error(`${out.fileName} does not say what it was built from (builtFrom)`);
      }
    },
  };
}

export default defineConfig({
  define: { PAGE_SOURCE: JSON.stringify(createHash("sha256").update(read.join("\n")).digest("hex").slice(0, 16)) },
  plugins: [alone(), react(), tailwindcss(), licences(), source()],
  // `@/` is the app's src, as shadcn/ui and the design kit write their imports. "sonner" is Workroom's own toast strip
  // (src/lib/sonner-shim.ts), so the kit's toasts and the page's are one.
  resolve: { alias: { "@": path.resolve(import.meta.dirname, "src"), sonner: path.resolve(import.meta.dirname, "src/lib/sonner-shim.ts"),
    // The page reads Markdown and never writes it: remark-gfm's writing half gets stand-ins (src/lib/no-markdown-writer.ts).
    "mdast-util-to-markdown": path.resolve(import.meta.dirname, "src/lib/no-markdown-writer.ts"),
    "markdown-table": path.resolve(import.meta.dirname, "src/lib/no-markdown-writer.ts") } },
  build: { outDir: "../web", emptyOutDir: false, cssCodeSplit: false, chunkSizeWarningLimit: 1200, sourcemap: false, modulePreload: false,
    rolldownOptions: { input: "src/main.tsx", output: { format: "es", entryFileNames: "ui.js", chunkFileNames: lazyFile, assetFileNames: (a) => (a.names?.[0]?.endsWith(".css") ? "ui.css" : "[name][extname]") } } },
});
