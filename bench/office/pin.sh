# Sourced by install.sh and shard.sh: `pin tools pandoc version` prints a value of tools.json.
PIN_DIR=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
pin() {
  python3 -I -c 'import json, sys
value = json.load(open(sys.argv[1]))
for key in sys.argv[2:]:
    value = value[key]
print(value)' "$PIN_DIR/tools.json" "$@"
}
