"""Maintainer-only reconstruction check. Normal builds do not need old feature commits."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile
import tomllib


ROOT = Path(__file__).resolve().parent
INDEX = ROOT / "apps.json"
EDITORS = ROOT.parent / "editors"

# Already consumed directly from their shared owning directories; don't
# project the old copies of these files alongside an editor.
ASSETS = {
    ("gridcraft", "assets/wingman/artcraft-ai.ico"): ROOT.parent / "all/source/assets/artcraft-ai.ico",
    ("soundcraft", "examples/muz/windowlight.muz"): EDITORS / "soundcraft/examples/windowlight.muz",
    ("soundcraft", "docs/muz-profile.md"): EDITORS / "soundcraft/docs/muz-profile.md",
}

# Ordinary documentation and historical per-host copies of the shared crate's
# licence/artwork are not compile inputs. Fail on unknown paths: a new build
# input outside apps/crates/xtask must be reviewed, never silently dropped.
DOCUMENTS = {
    "ASSETS.md", "ATTRIBUTION.md", "ATTRIBUTION.toml", "LICENSES.toml",
    "NOTICE", "README.md", "docs/control-protocol.md", "docs/file-format-parity.md",
    "docs/gaps.md", "docs/hardware-parity.md", "docs/ui-parity.md",
    "docs/wingman-commands.md", "docs/wingman-parity.md", "docs/wingman.md",
}
LEGACY_VENDOR = {"vendor/craft-wingman/" + name for name in (
    "LICENSE-APACHE", "LICENSE-MIT", "LICENSE-MIT-GridCraft", "NOTICE",
    "artcraft-ai-256.png", "artcraft-ai-256.png.attribution",
)}


def native(app, path):
    if (app, path) in ASSETS or Path(path).name in {"Cargo.toml", "Cargo.lock"} or (app == "pdfcraft" and path == "deny.toml"):
        return False
    if path.startswith(("apps/", "crates/", "xtask/")):
        return True
    if app == "gridcraft":
        if path == "assets/wingman/artcraft-ai-256.png":
            return False  # the UI embeds the copy owned by the shared panel runtime
    if path in DOCUMENTS or path in LEGACY_VENDOR:
        return False
    raise ValueError(f"{app}: classify new overlay input: {path}")


def git(repo, *args, data=None, env=None):
    return subprocess.run(
        ["git", "-C", str(repo), *args], input=data, stdout=subprocess.PIPE,
        check=True, env=env,
    ).stdout


def nulpaths(data):
    return [p.decode("utf-8") for p in data.split(b"\0") if p]


def verify(repo, base, feature, payload, paths):
    # Use a private index AND object directory. No checkout, staged file, Git
    # object, ref or configuration in a historical source repository is changed.
    objects = git(repo, "rev-parse", "--path-format=absolute", "--git-path", "objects").decode().strip()
    with tempfile.TemporaryDirectory(prefix="wingman-check-") as directory:
        temp = Path(directory)
        (temp / "objects").mkdir()
        env = {**os.environ, "GIT_INDEX_FILE": str(temp / "index"),
               "GIT_OBJECT_DIRECTORY": str(temp / "objects"), "GIT_ALTERNATE_OBJECT_DIRECTORIES": objects}
        git(repo, "read-tree", base, env=env)
        git(repo, "apply", "--cached", "--whitespace=nowarn", "-", data=payload, env=env)
        git(repo, "diff", "--cached", "--quiet", "--no-ext-diff", feature, "--", *paths, env=env)
        changed = nulpaths(git(repo, "diff", "--cached", "--name-only", "--no-renames", "-z", base, env=env))
        if set(changed) != set(paths):
            raise ValueError(f"{repo.name}: native patch added or omitted an input")


def verify_session_format(soundcraft):
    # Two revisions of craft-libs yield incompatible audio and time types.
    with (soundcraft / "Cargo.toml").open("rb") as manifest:
        host = tomllib.load(manifest)["workspace"]["dependencies"]["craft-scraft-format"]
    with (EDITORS / "soundcraft/session-format/Cargo.toml").open("rb") as manifest:
        bundled = tomllib.load(manifest)
    for section in ("dependencies", "dev-dependencies"):
        for name, dependency in bundled[section].items():
            if name.startswith("craft-") and any(dependency.get(k) != host[k] for k in ("git", "rev")):
                raise ValueError(f"soundcraft: align session-format {name} with {host['git']} at {host['rev']}")


SELECTORS = {
    "editor.toml": ("craft-ai-integrations", "craft-ai-agents", "bridge/agents"),
    "soundcraft.toml": ("craft-libs", "craft-scraft-format", "editors/soundcraft/session-format"),
}


def verify_selector(selector):
    source, package, relative = SELECTORS[selector.name]
    expected = {"patch": {f"https://github.com/storytold/{source}": {package: {"path": relative}}}}
    with selector.open("rb") as stream:
        if tomllib.load(stream) != expected:
            raise ValueError(f"{selector}: expected only the local {package} patch")
    panel = selector.parent.parent.resolve()
    manifest = (panel / relative / "Cargo.toml").resolve(strict=True)
    if not manifest.is_relative_to(panel):
        raise ValueError(f"{selector}: selector leaves the panel")
    with manifest.open("rb") as stream:
        if tomllib.load(stream)["package"]["name"] != package:
            raise ValueError(f"{selector}: wrong package at {manifest}")


def verify_bridge(repo):
    # Cargo quietly skips a stale optional include. A patch can still project
    # perfectly in that state, but an ordinary editor build would be stock.
    config = repo / ".cargo/config.toml"
    with config.open("rb") as source:
        includes = tomllib.load(source).get("include", [])
    optional = {(config.parent / item["path"]).resolve() for item in includes
                if isinstance(item, dict) and item.get("optional") is True}
    selectors = ["editor.toml"]
    if repo.name == "soundcraft":
        selectors.append("soundcraft.toml")
    for name in selectors:
        selector = ROOT.parent / "bridge" / name
        if selector not in optional or not selector.is_file():
            raise ValueError(f"{config}: missing optional include for {selector}")
        verify_selector(selector)
    manifest = repo / "apps" / repo.name / "Cargo.toml"
    with manifest.open("rb") as source:
        features = tomllib.load(source)["features"]
    if "wingman" not in features.get("default", []) or f"{repo.name}-ui-egui/wingman" not in features.get("wingman", []):
        raise ValueError(f"{manifest}: expected a default wingman feature forwarding to the UI")


def run(apps_dir):
    verify_session_format(apps_dir / "soundcraft")
    metadata = json.loads(INDEX.read_text(encoding="utf-8"))
    for app, record in metadata["apps"].items():
        repo = apps_dir / app
        verify_bridge(repo)
        base, feature = record["base"], record["feature"]
        git(repo, "merge-base", "--is-ancestor", base, feature)
        changed = nulpaths(git(repo, "diff", "--name-only", "--no-renames", "-z", base, feature))
        paths = [p for p in changed if native(app, p)]
        if not paths:
            raise ValueError(f"{app}: unexpectedly empty native patch")
        dest = EDITORS / app / f"{app}.patch"
        payload = git(repo, "-c", "core.quotePath=true", "-c", "diff.suppressBlankEmpty=false", "diff", "--no-ext-diff", "--no-textconv",
                      "--diff-algorithm=myers", "--no-indent-heuristic", "--no-renames", "--binary", "-O", os.devnull,
                      "--full-index", "--unified=3", "--inter-hunk-context=0", "--no-color", "--src-prefix=a/", "--dst-prefix=b/",
                      base, feature, "--", *paths)
        if hashlib.sha256(payload).hexdigest() != record["sha256"]:
            raise ValueError(f"{app}: original capture changed")
        if hashlib.sha256(dest.read_bytes()).hexdigest() != record.get("integration_sha256", record["sha256"]):
            raise ValueError(f"{app}: current integration digest mismatch: {dest}")
        verify(repo, base, feature, payload, paths)
        maintained = record.get("integration_assets_sha256", {})
        if set(maintained) - {original for owner, original in ASSETS if owner == app}:
            raise ValueError(f"{app}: unknown maintained asset")
        for (owner, original), asset in ASSETS.items():
            if app == owner:
                captured = git(repo, "cat-file", "blob", f"{feature}:{original}")
                expected = maintained.get(original, hashlib.sha256(captured).hexdigest())
                if hashlib.sha256(asset.read_bytes()).hexdigest() != expected:
                    raise ValueError(f"{app}: shared asset digest mismatch: {asset}")
        print(f"{app}: verified {len(paths)} native paths")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("apps_dir", type=Path, help="directory containing the eight historical app repositories")
    args = parser.parse_args()
    run(args.apps_dir.resolve())
