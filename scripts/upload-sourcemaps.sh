#!/usr/bin/env bash

set -euo pipefail

cd "$(dirname "$0")/.."

if [ "$#" -eq 0 ]; then
  echo "usage: $0 <asset origin>..." >&2
  exit 1
fi

: "${APPSIGNAL_PUSH_API_KEY:?APPSIGNAL_PUSH_API_KEY is not set}"
: "${APPSIGNAL_APP_NAME:?APPSIGNAL_APP_NAME is not set}"
: "${APPSIGNAL_APP_ENV:?APPSIGNAL_APP_ENV is not set}"
: "${APPSIGNAL_REVISION:?APPSIGNAL_REVISION is not set}"

for map in static/js/*.js.map; do
  file="$(basename "$map" .map)"
  names=()

  for origin in "$@"; do
    names+=(--form-string "name[]=${origin%/}/assets/js/$file")
  done

  curl --fail --silent --show-error \
    --form-string "push_api_key=$APPSIGNAL_PUSH_API_KEY" \
    --form-string "app_name=$APPSIGNAL_APP_NAME" \
    --form-string "environment=$APPSIGNAL_APP_ENV" \
    --form-string "revision=$APPSIGNAL_REVISION" \
    "${names[@]}" \
    -F "file=@$map" \
    https://appsignal.com/api/sourcemaps >/dev/null
done
