#!/usr/bin/env bash
set -euo pipefail
umask 077

test_dir=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
repo_dir=$(dirname "$test_dir")
runtime="$test_dir/.runtime"
target="$runtime/target.json"
sample="$test_dir/order-sample.json"
url=https://localhost:17473

LB_NEO4J_RUN_AS="$(id -u):$(id -g)"
export LB_NEO4J_RUN_AS
export LB_NEO4J_BIND_IP=127.0.0.1 LB_NEO4J_HTTPS_PORT=17473
export LB_NEO4J_AUTH_FILE="$runtime/auth.txt"
export LB_NEO4J_TLS_DIR="$runtime/https" LB_NEO4J_BACKUP_DIR="$runtime/backups"

compose() {
  docker compose --project-name light-bringer-neo4j-test --project-directory "$test_dir" \
    -f "$repo_dir/docker/neo4j-compose.yml" -f "$test_dir/compose.yml" "$@"
}

case "${1:-check}" in
  check) ;;
  down) compose down; exit ;;
  logs) compose logs --tail 100 neo4j; exit ;;
  *) printf '使い方: %s [check|down|logs]\n' "$0" >&2; exit 2 ;;
esac

for tool in docker cargo openssl jq uuidgen; do
  if ! command -v "$tool" >/dev/null; then
    printf '%s をインストールしてください。\n' "$tool" >&2
    exit 1
  fi
done

mkdir -p "$runtime/https/"{trusted,revoked} "$runtime/backups" "$runtime/runs"
chmod 700 "$runtime"
if [[ ! -s "$LB_NEO4J_AUTH_FILE" ]]; then
  password=$(openssl rand -hex 24)
  printf 'neo4j/%s\n' "$password" > "$LB_NEO4J_AUTH_FILE"
fi

if [[ ! -s "$LB_NEO4J_TLS_DIR/public.crt" ]]; then
  openssl req -x509 -newkey rsa:2048 -nodes -days 365 \
    -subj '/CN=Light Bringer Neo4j Test CA' \
    -addext 'basicConstraints=critical,CA:TRUE' \
    -addext 'keyUsage=critical,keyCertSign,cRLSign' \
    -addext 'subjectKeyIdentifier=hash' \
    -keyout "$runtime/ca.key" -out "$runtime/ca.crt"
  openssl req -new -newkey rsa:2048 -nodes -subj '/CN=localhost' \
    -keyout "$LB_NEO4J_TLS_DIR/private.key" -out "$runtime/server.csr"
  cat > "$runtime/server.ext" <<'EXTENSIONS'
basicConstraints=critical,CA:FALSE
keyUsage=critical,digitalSignature,keyEncipherment
extendedKeyUsage=serverAuth
subjectAltName=DNS:localhost,IP:127.0.0.1
subjectKeyIdentifier=hash
authorityKeyIdentifier=keyid:always
EXTENSIONS
  openssl x509 -req -days 365 -in "$runtime/server.csr" -extfile "$runtime/server.ext" \
    -CA "$runtime/ca.crt" -CAkey "$runtime/ca.key" -CAcreateserial \
    -out "$runtime/server.crt"
  mv "$runtime/server.crt" "$LB_NEO4J_TLS_DIR/public.crt"
fi
# Docker Desktop can remap bind mount owners. The private parent still limits host access.
chmod 755 "$LB_NEO4J_TLS_DIR" "$LB_NEO4J_TLS_DIR/"{trusted,revoked}
chmod 644 "$LB_NEO4J_AUTH_FILE" "$LB_NEO4J_TLS_DIR/"{private.key,public.crt}

manifest="$repo_dir/apps/desktop/Cargo.toml"
build_dir="${CARGO_TARGET_DIR:-$repo_dir/apps/desktop/target}"
lb="$build_dir/debug/light-bringer"
cargo build --locked --manifest-path "$manifest" --target-dir "$build_dir"

neo4j() { "$lb" neo4j --target "$target" "$@"; }

if [[ ! -e "$target" ]]; then
  neo4j register --url "$url" --database neo4j
fi
if ! jq -e --arg url "$url" '.url == $url and .database == "neo4j"' "$target" >/dev/null; then
  printf '%s の公開先に %s の neo4j データベースを指定してください。\n' "$target" "$url" >&2
  exit 1
fi
neo4j inspect "$sample"

compose up -d --wait --wait-timeout 120

export NEO4J_CA_CERT="$runtime/ca.crt"
export NEO4J_ADMIN_USER=neo4j NEO4J_PUBLISH_USER=neo4j NEO4J_READ_USER=neo4j
NEO4J_ADMIN_PASSWORD=$(cut -d / -f 2- "$LB_NEO4J_AUTH_FILE")
export NEO4J_ADMIN_PASSWORD
export NEO4J_PUBLISH_PASSWORD="$NEO4J_ADMIN_PASSWORD" NEO4J_READ_PASSWORD="$NEO4J_ADMIN_PASSWORD"

neo4j init
revision=$(neo4j status | jq -er '.result.revision')
request_id=$(uuidgen)
neo4j publish "$sample" --expected-revision "$revision" --request-id "$request_id"
neo4j verify "$sample"

command_id=$(jq -er '.nodes[] | select(.event_storming_kind == "command") | .id' "$sample")
search=$(neo4j search "$command_id" --depth 3)
jq -e '
  .result.paths
  | length == 1 and
    (.[0].nodes | length == 4) and
    ([.[0].edges[].event_storming_relation] == ["handled_by", "emits", "triggers"])
' <<< "$search" >/dev/null || { printf '注文サンプルの DDD 経路が一致しません。\n' >&2; exit 1; }
jq -r '.result.paths[0].nodes | map(.name) | join(" → ")' <<< "$search"

run_dir=$(mktemp -d "$runtime/runs/run.XXXXXX")
neo4j export "$run_dir/from-neo4j.json"
project_id=$(jq -er '.project_id' "$target")
sed "s/PROJECT_ID_HERE/$project_id/" "$test_dir/visualize.cypher" > "$run_dir/visualize.cypher"
printf "\nNeo4j Browser  http://localhost:17474/browser/\n"
printf "接続先  neo4j://localhost:17687\n"
printf "Browser に貼り付ける Cypher  %s/visualize.cypher\n" "$run_dir"
printf "Light Bringer に取り込む JSON  %s/from-neo4j.json\n" "$run_dir"
