Historical design record; superseded by [the current documentation](../../../../../README.md).

<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali -->
# Card 10: robustness corpus

Goal: hostile inputs. Files: `bench/corpora/hostile/` (empty repo, binary, non-UTF8, CRLF, 50 MB generated file, symlink loop, nested `.gitignore`, `.git` worktree), `tests/hostile.rs`. Gate: all commands exit 0/1, never 101, within time budget.
