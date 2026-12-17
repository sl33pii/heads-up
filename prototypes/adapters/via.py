import json, os, subprocess as sp, time

HERE = os.path.dirname(os.path.abspath(__file__))
ADAPTERS = f"{HERE}/target/debug/adapters"
LAPTOP = "a1" * 32


def start(run_dir, config_template):
    os.makedirs(f"{run_dir}/node/peers")
    text = open(config_template).read().replace("{run}", run_dir).replace("{inbox}", f"{run_dir}/inbox")
    with open(f"{run_dir}/adapters.json", "w") as f:
        f.write(text)
    return sp.Popen([ADAPTERS, "--home", f"{run_dir}/node", "--config", f"{run_dir}/adapters.json"],
                    stdout=open(f"{run_dir}/adapters.log", "w"))


def publish(run_dir, text):
    item = {"stated_at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()), "by": "laptop", "topic": "model-server",
            "kind": "fact", "key": "laptop/client/sampling", "replaces": [], "text": text}
    line = json.dumps({"from": LAPTOP, "seq": 1, "item": item}) + "\n"
    published = int(time.time() * 1000)
    with open(f"{run_dir}/node/peers/{LAPTOP}.jsonl", "a") as f:
        f.write(line)
    return published
