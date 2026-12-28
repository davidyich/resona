# Release notes

Write every GitHub release and its source file in `releases/v<version>.md` in English first, followed by the same text in Russian. Use the headings `## English` and `## Русский`. Keep the same changes, caveats, links, version numbers and order in both sections. Check both versions before publishing.

Keep changelogs focused on user-facing changes. Exclude sensitive operational details, analytics, installation counts, internal service configuration and diagnostics from GitHub release notes, in-app What’s New and update panels, and both README change lists. Document data handling and available controls accurately in the English and Russian user guides. Before packaging, review both languages and the embedded notes against this rule.

Keep the English and Russian installation instructions and user guides in sync. Publish only reviewed source files and packages built from that exact public revision. Never copy a developer's Git history, local paths, private library, credentials, test profiles or logs into a public snapshot.

## Interface consistency

Controls that share a row must have the same outer height. Use one size token for the row and verify actual button, picker and input heights in both languages and themes, including narrow windows.
