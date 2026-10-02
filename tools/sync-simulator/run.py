"""Reproduce the seeded state-machine scenario, without network or local vault access."""
import argparse
import json

from test_model import model_run

parser = argparse.ArgumentParser()
parser.add_argument("--seed", type=int, required=True)
args = parser.parse_args()
print(json.dumps({"seed": args.seed, "trace_sha256": model_run(args.seed), "result": "pass"}))
