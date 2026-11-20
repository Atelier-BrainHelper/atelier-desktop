@../atelier-docs/CLAUDE.md

# atelier-desktop specifics

- This app never contains editing rules: it calls `atelier-core` (in `../atelier-core`)
  and draws the result. If a rule is missing, it goes in the core first.
- Colors and sizes only come from `src/theme.rs` (design tokens).
- User-facing text is in English for now; keep it easy to find for i18n.
