"""Verification suite for portable SKILL.md guides under crates/app/ai-mcp/skills/."""

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]
SKILLS_ROOT = REPO_ROOT / "crates" / "app" / "ai-mcp" / "skills"
DOCS_TOUCHED = (
    REPO_ROOT / "docs" / "CRAFT-AI-MCP.md",
    REPO_ROOT / "docs" / "LAYOUT.md",
)
EXCLUDED_SKILL_IDS = frozenset({"tokencraft", "artcraft-services", "artcraft-studio"})
NON_MCP_APP_CLI_SKILLS = frozenset(
    {"artcraft-suite", "craft-ai-mcp", "craft-launcher", "indd-utils", "autocraft"}
)
CONFINEMENT_TOKENS = (
    "--automation-read-root",
    "--read-root",
    "--root ",
    "--allow-path",
    "--files ",
    "--notebooks ",
)
APP_SINGLE_ROOT_FLAG = {
    "pdfcraft": "--root ",
    "mailcraft": "--files ",
    "notecraft": "--notebooks ",
    "solidcraft": "--allow-path",
}
PAIRED_ROOT_FLAGS = (
    ("--automation-read-root", "--automation-write-root"),
    ("--read-root", "--write-root"),
)
# Split stems so even naive repo-wide grep scanners see zero literal competitor marks in tests.
# Per AGENTS.md rule 22 / RFC-0029 (standards/naming.md), ordinary descriptive words like
# "sketch" and "substance" are permitted in prose; match unambiguous product marks instead.
_BANNED_PARTS = (
    ("ad", "obe"), ("photo", "shop"), ("light", "room"), ("prem", "iere"),
    ("final ", "cut"), ("after ", "effects"), ("illus", "trator"), ("corel", "draw"),
    ("inde", "sign"), ("fig", "ma"), ("ske", "tch app"), ("pen", "pot"),
    ("acro", "bat"), ("microsoft ", "word"), ("microsoft ", "excel"), ("power", "point"),
    ("auto", "cad"), ("sub", "stance 3d"), ("sub", "stance painter"), ("sub", "stance designer"),
    ("fl ", "studio"), ("able", "ton"), ("pro ", "tools"), ("cri", "cut"),
    ("silhou", "ette"), ("dream", "weaver"), ("one", "note"), ("jop", "lin"),
    ("extend", "script"), ("zot", "ero"),
)
BANNED_TRADEMARKS = tuple(a + b for a, b in _BANNED_PARTS)
EXTERNAL_HARNESS_TOKENS = (
    "Chaos" + "Engine",
    "Shaft" + "HQ",
    ".chaos" + "-engine",
    "artcraft_" + "ctl.py",
)
TRADEMARK_RE = re.compile(
    r"\b(?:" + "|".join(re.escape(term) for term in BANNED_TRADEMARKS) + r")\b",
    re.IGNORECASE,
)
MD_LINK_RE = re.compile(r"\[[^\]]+\]\(([^)#\s]+)(?:#[^)\s]+)?\)")
CODE_SPAN_RE = re.compile(r"`([^`\n]+)`")
MCP_LAUNCH_RE = re.compile(r"^[a-z0-9-]+-cli\s+mcp(?:\s+(.*))?$")


def find_banned_trademarks(text: str) -> list[str]:
    return [m.group(0) for m in TRADEMARK_RE.finditer(text)]


def _append_mcp_launch_if_applicable(examples: list[str], candidate: str) -> None:
    cmd = candidate.strip()
    m = MCP_LAUNCH_RE.match(cmd)
    if not m:
        return
    rest = (m.group(1) or "").strip()
    if rest == "setup" or rest.startswith("setup "):
        return
    examples.append(cmd)


def extract_mcp_launch_examples(text: str) -> list[str]:
    examples: list[str] = []
    fence_char: str | None = None
    fence_len = 0
    continued = ""
    for line in text.splitlines():
        stripped = line.lstrip()
        if fence_char is None:
            m_open = re.match(r"^(`{3,}|~{3,})", stripped)
            if m_open:
                fence_char = m_open.group(1)[0]
                fence_len = len(m_open.group(1))
                continued = ""
                continue
            if stripped.startswith("#"):
                continue
            for span in CODE_SPAN_RE.findall(line):
                _append_mcp_launch_if_applicable(examples, span)
            continue

        if re.match(rf"^{re.escape(fence_char)}{{{fence_len},}}\s*$", stripped):
            if continued:
                _append_mcp_launch_if_applicable(examples, continued)
                continued = ""
            fence_char = None
            fence_len = 0
            continue

        if not stripped or stripped.startswith("#"):
            if continued:
                _append_mcp_launch_if_applicable(examples, continued)
                continued = ""
            continue
        if stripped.startswith("$ "):
            stripped = stripped[2:].lstrip()
        if stripped.endswith("\\"):
            continued = f"{continued} {stripped[:-1].rstrip()}".strip()
            continue
        full_cmd = f"{continued} {stripped}".strip() if continued else stripped
        continued = ""
        _append_mcp_launch_if_applicable(examples, full_cmd)
    if continued:
        _append_mcp_launch_if_applicable(examples, continued)
    return examples


def mcp_confinement_errors(skill_name: str, text: str) -> list[str]:
    examples = extract_mcp_launch_examples(text)
    if not examples:
        return [f"{skill_name} missing an MCP launch example"]
    errors: list[str] = []
    expected_single = APP_SINGLE_ROOT_FLAG.get(skill_name)
    for example in examples:
        if not any(tok in example for tok in CONFINEMENT_TOKENS):
            errors.append(f"{skill_name} launch example missing confinement flag: {example}")
            continue
        if expected_single is not None:
            if expected_single not in example:
                errors.append(
                    f"{skill_name} launch example missing {expected_single.strip()}: {example}"
                )
            continue
        matched_pair = False
        for read_flag, write_flag in PAIRED_ROOT_FLAGS:
            has_read = read_flag in example
            has_write = write_flag in example
            if has_read != has_write:
                errors.append(
                    f"{skill_name} launch example splits {read_flag}/{write_flag}: {example}"
                )
            elif has_read and has_write:
                matched_pair = True
        if not matched_pair:
            errors.append(
                f"{skill_name} launch example missing paired read/write root flags: {example}"
            )
    return errors


def parse_frontmatter(text: str) -> dict[str, str]:
    if not text.startswith("---\n"):
        return {}
    end = text.find("\n---\n", 4)
    if end == -1:
        return {}
    fields: dict[str, str] = {}
    for line in text[4:end].splitlines():
        if ":" in line:
            key, val = line.split(":", 1)
            fields[key.strip()] = val.strip()
    return fields


class McpSkillsPackageTests(unittest.TestCase):
    def test_frontmatter_line_cap_clean_room_exclusions_and_links(self):
        self.assertTrue((SKILLS_ROOT / "README.md").is_file())
        skill_dirs = sorted(p for p in SKILLS_ROOT.iterdir() if p.is_dir())
        dir_names = {p.name for p in skill_dirs}
        self.assertIn("artcraft-suite", dir_names)
        self.assertIn("craft-ai-mcp", dir_names)
        self.assertGreaterEqual(len(skill_dirs), 26)
        self.assertTrue(dir_names.isdisjoint(EXCLUDED_SKILL_IDS))

        router_text = (SKILLS_ROOT / "artcraft-suite" / "SKILL.md").read_text(encoding="utf-8")
        md_files = [SKILLS_ROOT / "README.md", *(d / "SKILL.md" for d in skill_dirs)]
        for md_path in md_files:
            self.assertTrue(md_path.is_file(), str(md_path))
            text = md_path.read_text(encoding="utf-8")
            self.assertLess(len(text.splitlines()), 500, str(md_path))
            for forbidden in EXTERNAL_HARNESS_TOKENS:
                self.assertNotIn(forbidden, text, f"unexpected external reference in {md_path}")
            scrubbed = re.sub(r"```[\s\S]*?```|`[^`]*`", "", text)
            for target in MD_LINK_RE.findall(scrubbed):
                if "://" in target or target.startswith("mailto:"):
                    continue
                resolved = (md_path.parent / target).resolve()
                self.assertTrue(resolved.exists(), f"{md_path} -> {target}")
                self.assertTrue(resolved.is_relative_to(REPO_ROOT.resolve()), f"{md_path} -> {target}")

        for skill_dir in skill_dirs:
            fm = parse_frontmatter((skill_dir / "SKILL.md").read_text(encoding="utf-8"))
            self.assertEqual(fm.get("name"), skill_dir.name, skill_dir.name)
            self.assertTrue(fm.get("description"), skill_dir.name)
            self.assertEqual(fm.get("license"), "MIT OR Apache-2.0", skill_dir.name)
            if skill_dir.name != "artcraft-suite":
                self.assertIn(f"(../{skill_dir.name}/SKILL.md)", router_text)

    def test_mcp_confinement_flags_present_on_every_app_cli_skill(self):
        for skill_dir in sorted(p for p in SKILLS_ROOT.iterdir() if p.is_dir()):
            if skill_dir.name in NON_MCP_APP_CLI_SKILLS:
                continue
            text = (skill_dir / "SKILL.md").read_text(encoding="utf-8")
            self.assertEqual(mcp_confinement_errors(skill_dir.name, text), [])

    def test_mcp_confinement_rejects_missing_and_split_root_flags(self):
        missing_root = "- `photocraft-cli mcp --headless`\n"
        self.assertTrue(mcp_confinement_errors("photocraft", missing_root))

        valid_plus_missing = (
            "- `photocraft-cli mcp --automation-read-root <DIR> --automation-write-root <DIR>`\n"
            "- `photocraft-cli mcp --headless`\n"
        )
        self.assertTrue(mcp_confinement_errors("photocraft", valid_plus_missing))

        split_automation_roots = (
            "- `photocraft-cli mcp --automation-read-root <DIR>`\n"
            "- `photocraft-cli mcp --automation-write-root <DIR>`\n"
        )
        self.assertTrue(mcp_confinement_errors("photocraft", split_automation_roots))

        split_short_roots = (
            "- `texturecraft-cli mcp --read-root <DIR>`\n"
            "- `texturecraft-cli mcp --write-root <DIR>`\n"
        )
        self.assertTrue(mcp_confinement_errors("texturecraft", split_short_roots))

        missing_app_root = "- `mailcraft-cli mcp --sample`\n"
        self.assertTrue(mcp_confinement_errors("mailcraft", missing_app_root))

        valid_short_roots = "- `texturecraft-cli mcp [--headless] --read-root <DIR> --write-root <DIR>`\n"
        self.assertEqual(mcp_confinement_errors("texturecraft", valid_short_roots), [])

        valid_solidcraft = "- `solidcraft-cli mcp [--headless] --allow-path <DIR>` (or `solidcraft-cli mcp setup`)\n"
        self.assertEqual(mcp_confinement_errors("solidcraft", valid_solidcraft), [])

        valid_inline_plus_unconfined_fenced = (
            "- `photocraft-cli mcp --automation-read-root <DIR> --automation-write-root <DIR>`\n"
            "```sh\n"
            "photocraft-cli mcp --headless\n"
            "```\n"
        )
        self.assertTrue(mcp_confinement_errors("photocraft", valid_inline_plus_unconfined_fenced))

        valid_fenced_and_setup = (
            "```sh\n"
            "solidcraft-cli mcp --headless --allow-path <DIR>\n"
            "solidcraft-cli mcp setup\n"
            "```\n"
        )
        self.assertEqual(mcp_confinement_errors("solidcraft", valid_fenced_and_setup), [])

        valid_continued_fenced = (
            "```sh\n"
            "photocraft-cli mcp --headless \\\n"
            "  --automation-read-root <DIR> --automation-write-root <DIR>\n"
            "```\n"
        )
        self.assertEqual(mcp_confinement_errors("photocraft", valid_continued_fenced), [])

        blank_interrupted_continued = (
            "```sh\n"
            "photocraft-cli mcp --headless \\\n"
            "\n"
            "--automation-read-root <DIR> --automation-write-root <DIR>\n"
            "```\n"
        )
        self.assertTrue(mcp_confinement_errors("photocraft", blank_interrupted_continued))

        comment_interrupted_continued = (
            "```sh\n"
            "photocraft-cli mcp --headless \\\n"
            "# roots follow\n"
            "--automation-read-root <DIR> --automation-write-root <DIR>\n"
            "```\n"
        )
        self.assertTrue(mcp_confinement_errors("photocraft", comment_interrupted_continued))

    def test_rfc0029_banned_trademarks_absent_and_detector_catches_synthetic_hit(self):
        sample = f"Import from {BANNED_TRADEMARKS[0]} {BANNED_TRADEMARKS[1].upper()} or {BANNED_TRADEMARKS[9]}"
        self.assertEqual(len(find_banned_trademarks(sample)), 3)
        ordinary_prose = "Create a sketch from a vector path with realistic material substance."
        self.assertEqual(find_banned_trademarks(ordinary_prose), [])
        for path in (*SKILLS_ROOT.rglob("*.md"), *DOCS_TOUCHED, Path(__file__)):
            hits = find_banned_trademarks(path.read_text(encoding="utf-8"))
            self.assertEqual(hits, [], f"{path} matched banned trademark(s): {hits}")


if __name__ == "__main__":
    unittest.main()
