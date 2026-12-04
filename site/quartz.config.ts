import { siteConfig } from "./mathstruct/config"

// The plugins, theme and fixes shared by all MathStruct sites are in the preset
// (https://github.com/MathStruct/quartz, mathstruct/config.ts); this file only says what is
// particular to Moonkale (including the Sophia vault under sophia/).
export default siteConfig({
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
})
