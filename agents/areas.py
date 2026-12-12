"""The product areas an issue can be labelled with, written once.

`docs/development/labelling-issues.md` describes each area. To add one, add its name to `NAMES` and a
row to that table. The scripts that label issues load this file by path, the way they load
`work_dir.py`: `review_pipeline.py` exports `LABELS` as its `AREAS`, and `peer-advisories.py` and
`security-audit/draft-issues.py` export `NAMES` as theirs.
"""

# The area names without the `area/` prefix.
NAMES = (
    "trust", "sandbox", "tools", "mcp", "browser", "connectors", "turns", "background", "delegation",
    "plugins", "backends", "skus", "interface", "desktop", "acp", "remote", "cli", "release", "i18n",
    "caching",
)

# The labels as the tracker holds them, derived from `NAMES`.
LABELS = tuple(f"area/{name}" for name in NAMES)

# The build and the tracker rather than the product. There is no `area/` for it, so it is not in
# `NAMES` or `LABELS`.
INFRASTRUCTURE = "infrastructure"
