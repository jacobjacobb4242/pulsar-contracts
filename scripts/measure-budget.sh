#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Simulate one contract call and print its Soroban resource usage.
# Nothing is submitted to the network. See docs/RESOURCE_BUDGETS.md.
#
# Usage: CONTRACT_ID=C... SOURCE=key [NETWORK=testnet] \
#          scripts/measure-budget.sh <function> [--arg value ...]
set -euo pipefail

: "${CONTRACT_ID:?set CONTRACT_ID}"
: "${SOURCE:?set SOURCE to a stellar key name}"
NETWORK="${NETWORK:-testnet}"
[ $# -ge 1 ] || { echo "usage: $0 <function> [--arg value ...]" >&2; exit 2; }

stellar contract invoke --id "$CONTRACT_ID" --source-account "$SOURCE" \
  --network "$NETWORK" --build-only -- "$@" \
  | stellar tx simulate --source-account "$SOURCE" --network "$NETWORK" \
  | stellar tx decode --output json \
  | jq '.tx.tx.ext.v1 | {resource_fee, resources}'
