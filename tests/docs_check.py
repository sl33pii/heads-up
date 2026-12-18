import glob, os, re, subprocess as sp, tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

sources = {os.path.basename(path): open(path).read() for path in glob.glob(f"{ROOT}/src/**/*.rs", recursive=True)}
for page in glob.glob(f"{ROOT}/docs/*.md") + [f"{ROOT}/README.md"] + glob.glob(f"{ROOT}/adapters/*/README.md"):
    text = open(page).read()
    for name in re.findall(r"\b([a-z_]+\.rs)\b", text):
        assert name in sources, f"{page} names {name}, which is not in src/"
    for owner, function in re.findall(r"`(?:[a-z_]+::)?([A-Za-z_]+)::([a-z_]+)`", text):
        source = sources.get(f"{owner}.rs") or next((code for code in sources.values() if f"impl {owner} " in code), "")
        assert re.search(rf"\bfn {function}\b", source), f"{page} names {owner}::{function}, which src/ does not define"

with open(f"{ROOT}/docs/install.md") as page:
    after = page.read().split("Save this as `lan.sh`:\n\n", 1)[1]
block = after.split("\n\nRun it from the repository root", 1)[0]
recipe = "".join(line[4:] + "\n" for line in block.splitlines())
recipe = recipe.replace("target/release/heads-up", "target/debug/heads-up").replace("/tmp/hu-", "$WORK/hu-")

with tempfile.TemporaryDirectory() as work:
    script = f"{work}/lan.sh"
    with open(script, "w") as f:
        f.write(recipe)
    done = sp.run(["unshare", "-r", "-n", "-m", "-p", "-f", "--mount-proc", "bash", script], cwd=ROOT, env=dict(os.environ, WORK=work), capture_output=True, text=True, timeout=60)
    assert done.returncode == 0 and '"event":"received"' in done.stdout, f"the recipe in docs/install.md failed:\n{done.stdout}{done.stderr}"

print("docs: ok")
