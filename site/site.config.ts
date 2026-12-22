// What is particular to Moonkale (including the Sophia vault under sophia/); everything the
// MathStruct sites share is in the engine (https://github.com/MathStruct/Icosahedrite, whose
// engine/src/lib/site.ts documents the options).
export default {
  pageTitle: "Moonkale",
  baseUrl: "mathstruct.org/Moonkale",
  // `Prompt*` are the working prompts that drove the design sessions; kept in the vault for
  // provenance, not published. Source/manifest files under `sophia/` are ignored so only
  // `sophia/Sophia.md`, `sophia/vault/**` and the per-file `.md` sibling notes are published.
  ignorePatterns: [
    "Prompt*",
    "prompts",
    "templates",
    "**/templates",
    "sophia/README.md",
    "sophia/AGENTS.md",
    "sophia/CLAUDE.md",
    "sophia/CONTRIBUTING.md",
    "sophia/LICENSE",
    "sophia/meta",
    "sophia/target",
    "sophia/**/*.rs",
    "sophia/**/*.jl",
    "sophia/**/*.py",
    "sophia/**/*.sh",
    "sophia/**/*.lean",
    "sophia/**/*.toml",
    "sophia/**/*.lock",
    "sophia/**/*.txt",
    "sophia/**/*.mm",
    "sophia/**/Cargo.lock",
  ],
  // notes may mix Typst and LaTeX: each formula is tried with Typst first, anything Typst
  // rejects falls through to KaTeX. Pin a page with `math: typst` or `math: latex`.
  math: ["typst", "katex"],
  footerLinks: {
    GitHub: "https://github.com/MathStruct/Moonkale",
    MathStruct: "https://mathstruct.org/",
  },
  // the app icon next to the title (site/static/icon.png, from assets/Moonkale512.png)
  icon: "static/icon.png",
  // a giscus comment thread on every page (GitHub Discussions, category Announcements)
  comments: {
    repo: "MathStruct/Moonkale",
    repoId: "R_kgDOUeDr7g",
    category: "Announcements",
    categoryId: "DIC_kwDOUeDr7s4DJXDC",
  },
}
