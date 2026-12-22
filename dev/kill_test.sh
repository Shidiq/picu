#!/bin/bash
# Creates N tasks offline, SIGKILLs the sync 8 times, then requires exactly N pages in the
# test database. The pages it made are moved to trash afterwards. Usage: dev/kill_test.sh [N]
set -u
cd "$(dirname "$0")/.." || exit 1
N=${1:-100}
RUN="Kill$(date +%s)"
DIR=$(mktemp -d)
export PICU_DB="$DIR/kill.db"
trap 'rm -rf "$DIR"' EXIT
cargo build -q --release -p picu-cli || exit 1
P=target/release/picu-cli
for i in $(seq "$N"); do "$P" add "$RUN $i" >/dev/null || exit 1; done
for t in 3.1 2.4 4.3 1.7 3.6 2.9 5.2 0.9; do
  "$P" sync >/dev/null 2>&1 &
  pid=$!
  sleep "$t"
  kill -9 "$pid" 2>/dev/null && echo "killed: $("$P" status | head -1)"
  wait "$pid" 2>/dev/null
done
"$P" sync || exit 1
python3 -B - "$RUN" "$N" <<'PY'
import json, sys
from concurrent.futures import ThreadPoolExecutor
sys.path.insert(0, "dev")
import notion_probe as notion
run, wanted = sys.argv[1] + " ", int(sys.argv[2])
tasks = json.load(open("dev/test-ids.json"))["tasks"]
rows = notion.query(tasks, {"property": "Nama Task", "title": {"starts_with": run}})
titles = {r["properties"]["Nama Task"]["title"][0]["plain_text"] for r in rows}
print(f"{len(rows)} pages, {len(titles)} unique titles, {wanted} wanted")
with ThreadPoolExecutor(3) as pool:
    list(pool.map(lambda r: notion.api("PATCH", f"pages/{r['id']}", {"in_trash": True}), rows))
sys.exit(not len(rows) == len(titles) == wanted)
PY
