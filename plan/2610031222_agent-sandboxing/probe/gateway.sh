#!/bin/sh
# Start a throwaway OpenShell gateway with mTLS and the Docker driver under
# the directory given. The binary comes out of the gateway image.
set -eu
dir=$(mkdir -p "$1" && cd "$1" && pwd)
image=ghcr.io/nvidia/openshell/gateway@sha256:1fd9e1e807990e66c9486a28d3ce9d649fd7528df48d0e830d2de2148b52dfe5
box=$(docker create "$image")
docker cp "$box:/usr/local/bin/openshell-gateway" "$dir/"
docker rm "$box" >/dev/null
"$dir/openshell-gateway" generate-certs --output-dir "$dir/tls" --server-san host.openshell.internal
cat >"$dir/gateway.toml" <<TOML
[openshell]
version = 2
[openshell.gateway]
bind_address = "127.0.0.1:17670"
compute_driver = "docker"
guest_tls_ca = "$dir/tls/ca.crt"
[openshell.gateway.tls]
cert_path = "$dir/tls/server/tls.crt"
key_path = "$dir/tls/server/tls.key"
client_ca_path = "$dir/tls/ca.crt"
[openshell.gateway.mtls_auth]
enabled = true
[openshell.gateway.gateway_jwt]
signing_key_path = "$dir/tls/jwt/signing.pem"
public_key_path = "$dir/tls/jwt/public.pem"
kid_path = "$dir/tls/jwt/kid"
gateway_id = "probe"
[openshell.drivers.docker]
image_pull_policy = "if_not_present"
TOML
HOME="$dir" XDG_STATE_HOME="$dir/state" exec "$dir/openshell-gateway" --config "$dir/gateway.toml"
