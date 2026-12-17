import argparse, hashlib, json, os, re, subprocess as sp, sys, time, uuid

import via

HERE = os.path.dirname(os.path.abspath(__file__))


def run(args, run_dir):
    os.makedirs(run_dir)
    node_home = f"{run_dir}/server"
    sp.run([args.node, "--home", node_home, "id"], check=True, capture_output=True)
    config = f"{run_dir}/template.json"
    ask = [f"{HERE}/examples/ask-model", args.url, args.model, args.facts, args.node, node_home]
    agent = {"name": "assistant", "topics": ["model-server"], "peers": ["*"], "max_bytes": 8000, "timeout_secs": 600,
             "command": [f"{HERE}/examples/record-stdin", "{run}/stdin.sha", *ask]}
    json.dump({"agents": [agent]}, open(config, "w"))
    adapters = via.start(run_dir, config)
    text = open(f"{args.case}/item.txt").read().strip() + f" (ref-{uuid.uuid4().hex[:8]})"
    published = via.publish(run_dir, text)
    result = {"method": "ask-model", "run": os.path.basename(run_dir)}
    reply_log = f"{node_home}/log.jsonl"
    deadline = time.time() + 600
    while time.time() < deadline and not os.path.exists(reply_log):
        time.sleep(0.05)
    if os.path.exists(reply_log):
        result["seen_ms"] = int(time.time() * 1000) - published
        reply = json.loads(open(reply_log).readline())["item"]
        result["reply"] = reply["text"]
        result["kind"] = reply["kind"]
        result["in_reply_to"] = reply["in_reply_to"]
        result["correct"] = bool(re.search(open(f"{args.case}/correct.txt").read().strip(), reply["text"], re.I))
    else:
        result["error"] = "no reply within 600 s"
    adapters.terminate()
    return result


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("case")
    parser.add_argument("runs", type=int)
    parser.add_argument("results")
    parser.add_argument("--node", required=True)
    parser.add_argument("--url", required=True)
    parser.add_argument("--model", required=True)
    parser.add_argument("--facts", required=True)
    args = parser.parse_args()
    stamp = time.strftime("%H%M%S")
    for i in range(args.runs):
        result = run(args, f"{args.results}/ask-model-{stamp}-{i}")
        with open(f"{args.results}/results.jsonl", "a") as f:
            f.write(json.dumps(result) + "\n")
        print(json.dumps(result), flush=True)


if __name__ == "__main__":
    main()
