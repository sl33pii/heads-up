import os, subprocess as sp, tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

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
