---
name: release
description: Use when changing Ask's changelog or preparing a release, or when asked which version to release.
---

# Releasing Ask

Read `docs/contributing/development.md` and the comment at the top of `CHANGELOG.md` before editing.

## Changelog

- Add each change under `## Unreleased` in the `### New`, `### Improved` or `### Fixed` list. The first line is the release title; a short paragraph may follow.
- Keep a bullet to one sentence where you can. Give it at most one link, at its end, and only when the reader needs the page to act. Link each page once per release.
- Start a breaking change with `**Breaking:**`. Leave out empty headings. The site rejects other formats.

## Release

Never choose a version number or release on your own. Ask the owner which version to release and wait for their answer before running `gh workflow run release.yml -f tag=vX.Y.Z` or merging the pull request it opens. Merging that pull request is the release. Only the owner authorizes the publish job in the `Release` environment. Never move or delete a tag, and never publish by hand.
