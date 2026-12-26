# Upstream skill snapshots

Source: https://github.com/mattpocock/skills (MIT License, Copyright (c) 2026
Matt Pocock; see `LICENSE` beside this file).

Each snapshot under this directory stores the upstream `SKILL.md` verbatim
below a one-line HTML attribution header: strip that first line (`tail -n +2`)
to compare the body with the live upstream file.

| Skill | Upstream path | Pinned commit | Fetched |
| --- | --- | --- | --- |
| `code-review` | `skills/engineering/code-review/SKILL.md` | `5c89081d4bbeb3d039a42093653f90bb698d780e` | 2026-12-26 |
| `implement-spec` | `skills/engineering/implement-spec/SKILL.md` | `c612defa9e5cf9372262d0279eb124993ba77b71` | 2026-12-26 |

The snapshots are adapted locally under `.opencode/skill/` (the local files
carry their own origin header and `metadata.upstream` pointer) and are kept
only so `/upgrade-skills` can diff the upstream changes since the last fold.
